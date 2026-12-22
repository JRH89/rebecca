//! The built-in web server: routing, sessions, CSRF protection, login pages and error pages.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime};

use super::ast::Block;
use super::crypto::{constant_time_eq, hex, sha256, token, verify_password};
use super::db::{row_get, Data, Db};
use super::interp::{Interp, Response, RuntimeError, UploadedFile, WebCtx};
use super::parser::{parse, Diagnostic};
use super::ui::{document, escape, Node, Shell};
use super::value::Value;

const MAX_HEADER: usize = 16 * 1024;
const MAX_BODY: usize = 1024 * 1024;
const MAX_CONNECTIONS: usize = 128;
const SESSION_DAYS: f64 = 30.0;

pub fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => match std::str::from_utf8(&b[i + 1..i + 3])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                Some(v) => {
                    out.push(v);
                    i += 2;
                }
                None => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse_pairs(s: &str) -> Vec<(String, String)> {
    s.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (url_decode(k), url_decode(v))
        })
        .collect()
}

/// Parse a `multipart/form-data` request body into text fields and uploaded files.
pub fn parse_multipart(
    content_type: &str,
    body: &[u8],
) -> (Vec<(String, String)>, Vec<UploadedFile>) {
    let mut fields = Vec::new();
    let mut files = Vec::new();
    let boundary = content_type.split(';').find_map(|part| {
        let p = part.trim();
        p.strip_prefix("boundary=")
            .map(|b| b.trim_matches('"').to_string())
    });
    let Some(boundary) = boundary else {
        return (fields, files);
    };
    let delim = format!("--{boundary}").into_bytes();
    let mut pos = 0;
    while let Some(idx) = find_subslice(&body[pos..], &delim) {
        pos += idx + delim.len();
        if body[pos..].starts_with(b"--") {
            break;
        }
        if body[pos..].starts_with(b"\r\n") {
            pos += 2;
        } else if body[pos..].starts_with(b"\n") {
            pos += 1;
        }
        let next = find_subslice(&body[pos..], &delim).unwrap_or(body.len() - pos);
        let mut part = &body[pos..pos + next];
        if part.ends_with(b"\r\n") {
            part = &part[..part.len() - 2];
        } else if part.ends_with(b"\n") {
            part = &part[..part.len() - 1];
        }
        let (head_bytes, payload) = if let Some(h) = find_subslice(part, b"\r\n\r\n") {
            (&part[..h], &part[h + 4..])
        } else if let Some(h) = find_subslice(part, b"\n\n") {
            (&part[..h], &part[h + 2..])
        } else {
            continue;
        };
        let head = String::from_utf8_lossy(head_bytes);
        let mut field_name = None;
        let mut filename = None;
        let mut part_ct = "application/octet-stream".to_string();
        for line in head.lines() {
            let lower = line.to_ascii_lowercase();
            if lower.starts_with("content-disposition:") {
                for seg in line.split(';') {
                    let s = seg.trim();
                    if let Some(v) = s.strip_prefix("name=") {
                        field_name = Some(v.trim_matches('"').to_string());
                    } else if let Some(v) = s.strip_prefix("filename=") {
                        filename = Some(v.trim_matches('"').to_string());
                    }
                }
            } else if lower.starts_with("content-type:") {
                if let Some((_, v)) = line.split_once(':') {
                    part_ct = v.trim().to_string();
                }
            }
        }
        let Some(name) = field_name else {
            continue;
        };
        if let Some(fname) = filename {
            if !fname.is_empty() {
                files.push(UploadedFile {
                    field: name,
                    filename: fname,
                    content_type: part_ct,
                    data: payload.to_vec(),
                });
            }
        } else {
            fields.push((name, String::from_utf8_lossy(payload).into_owned()));
        }
    }
    (fields, files)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// A loaded app: every `.rebecca` file, parsed.
pub struct Source {
    pub path: PathBuf,
    pub name: String,
    pub text: String,
    pub program: Block,
    pub modified: Option<SystemTime>,
}

#[derive(Clone)]
struct Session {
    user: Option<u64>,
    csrf: String,
    flash: Option<String>,
    seen: Instant,
}

pub struct App {
    /// The app folder, or a single `.rebecca` file.
    root: PathBuf,
    dir: PathBuf,
    files: RwLock<Arc<Vec<Source>>>,
    db: Arc<Db>,
    sessions: Mutex<HashMap<String, Session>>,
    pub dev: bool,
}

pub struct Request {
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    fn cookie(&self, name: &str) -> Option<String> {
        self.header("cookie")?
            .split(';')
            .filter_map(|c| c.trim().split_once('='))
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.to_string())
    }
}

pub struct HttpResponse {
    pub status: u16,
    pub content_type: &'static str,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    fn html(status: u16, body: String) -> Self {
        HttpResponse {
            status,
            content_type: "text/html; charset=utf-8",
            headers: vec![],
            body: body.into_bytes(),
        }
    }
    fn redirect(to: &str) -> Self {
        HttpResponse {
            status: 303,
            content_type: "text/plain; charset=utf-8",
            headers: vec![("Location".into(), to.into())],
            body: vec![],
        }
    }
}

/// Every `.rebecca` file in the app folder (and `app/` inside it), `app.rebecca` first.
pub fn app_files(root: &Path) -> Vec<PathBuf> {
    if root.is_file() {
        return vec![root.to_path_buf()];
    }
    let mut files = Vec::new();
    for dir in [root.to_path_buf(), root.join("app")] {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) == Some("rebecca") {
                    files.push(p);
                }
            }
        }
    }
    files.sort_by_key(|p| {
        (
            p.file_name().and_then(|n| n.to_str()) != Some("app.rebecca"),
            p.clone(),
        )
    });
    files
}

pub enum LoadError {
    Io(String),
    Syntax(Vec<(String, String, Diagnostic)>),
}

pub fn load_sources(paths: &[PathBuf], root: &Path) -> Result<Vec<Source>, LoadError> {
    let mut out = Vec::new();
    let mut errors = Vec::new();
    for path in paths {
        let text = std::fs::read_to_string(path)
            .map_err(|e| LoadError::Io(format!("{}: {e}", path.display())))?;
        let name = path
            .strip_prefix(root)
            .unwrap_or(path)
            .display()
            .to_string();
        if !super::is_chill(&text) {
            errors.push((
                name.clone(),
                text.clone(),
                Diagnostic {
                    message: "Apps only run in chill mode.".into(),
                    hint: Some("Make `#define CHILL` the first line of this file.".into()),
                    span: crate::span::Span::new(0, 0, 1),
                },
            ));
            continue;
        }
        let parsed = parse(&text);
        for e in parsed.errors {
            errors.push((name.clone(), text.clone(), e));
        }
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        out.push(Source {
            path: path.clone(),
            name,
            text,
            program: parsed.program,
            modified,
        });
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(LoadError::Syntax(errors))
    }
}

/// A source line with a caret under the problem, for terminals and error pages.
pub fn snippet(text: &str, line: u32, col: u32, len: u32) -> String {
    let mut out = String::new();
    let lines: Vec<&str> = text.lines().collect();
    let first = line.saturating_sub(2) as usize;
    for (i, l) in lines
        .iter()
        .enumerate()
        .skip(first)
        .take((line as usize + 1).saturating_sub(first) + 1)
    {
        out.push_str(&format!("{:>4} | {l}\n", i + 1));
        if i == line as usize {
            out.push_str(&format!(
                "     | {}{}\n",
                " ".repeat(col as usize),
                "^".repeat(len.clamp(1, 60) as usize)
            ));
        }
    }
    out
}

impl App {
    pub fn open(root: &Path, dev: bool) -> Result<App, String> {
        let files = app_files(root);
        if files.is_empty() {
            return Err(format!(
                "There are no .rebecca files in {}.",
                root.display()
            ));
        }
        let base = if root.is_file() {
            root.parent().unwrap_or(root)
        } else {
            root
        };
        let sources = match load_sources(&files, base) {
            Ok(s) => s,
            Err(LoadError::Io(e)) => return Err(e),
            Err(LoadError::Syntax(errs)) => {
                return Err(errs
                    .iter()
                    .map(|(f, t, d)| format_diagnostic(f, t, d))
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
        };
        let dir = if root.is_file() {
            root.parent().map(Path::to_path_buf).unwrap_or_default()
        } else {
            root.to_path_buf()
        };
        let db_name = if root.is_file() {
            format!(
                "{}.log",
                root.file_stem().and_then(|s| s.to_str()).unwrap_or("app")
            )
        } else {
            "app.log".into()
        };
        let db_path = dir.join("db").join(db_name);
        let db = Db::open(&db_path)
            .map_err(|e| format!("Couldn't open the database at {}: {e}", db_path.display()))?;
        let app = App {
            root: root.to_path_buf(),
            dir,
            files: RwLock::new(Arc::new(sources)),
            db: Arc::new(db),
            sessions: Mutex::new(HashMap::new()),
            dev,
        };
        // Top-level code runs once, at startup.
        let files = app.files();
        let mut out = std::io::stdout();
        let mut it = Interp::new(&mut out, app.db.clone());
        for f in files.iter() {
            it.run_file(&f.name, &f.program)
                .map_err(|e| format_runtime(&e, &files))?;
        }
        Ok(app)
    }

    fn files(&self) -> Arc<Vec<Source>> {
        self.files.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn db(&self) -> &Arc<Db> {
        &self.db
    }

    /// In dev mode, pick up edited files on the next request.
    fn reload(&self) -> Result<(), String> {
        let current = self.files();
        let paths = app_files(&self.root);
        let changed = paths.len() != current.len()
            || paths.iter().zip(current.iter()).any(|(p, s)| {
                *p != s.path || std::fs::metadata(p).and_then(|m| m.modified()).ok() != s.modified
            });
        if !changed {
            return Ok(());
        }
        match load_sources(&paths, &self.dir) {
            Ok(s) => {
                *self.files.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(s);
                eprintln!("\x1b[36m↻ reloaded\x1b[0m");
                Ok(())
            }
            Err(LoadError::Io(e)) => Err(escape(&e)),
            Err(LoadError::Syntax(errs)) => Err(errs
                .iter()
                .map(|(f, t, d)| diagnostic_html(f, t, &d.message, d.hint.as_deref(), d.span, &[]))
                .collect()),
        }
    }

    /// Set up an interpreter with every file's declarations, for one request or one command.
    pub fn interp<'o>(
        &self,
        out: &'o mut dyn Write,
    ) -> Result<(Interp<'o>, Arc<Vec<Source>>), RuntimeError> {
        let files = self.files();
        let mut it = Interp::new(out, self.db.clone());
        it.dev = self.dev;
        it.declarations_only = true;
        for f in files.iter() {
            it.run_file(&f.name, &f.program)?;
        }
        it.finish_setup();
        Ok((it, files))
    }

    pub fn routes(&self) -> Vec<(String, String, String)> {
        let mut sink = std::io::sink();
        let Ok((it, _)) = self.interp(&mut sink) else {
            return vec![];
        };
        let mut out: Vec<(String, String, String)> = it
            .routes
            .iter()
            .map(|r| {
                (
                    r.def.method.to_uppercase(),
                    r.def.path.clone(),
                    format!("{}:{}", r.file, r.def.span.line_one_based()),
                )
            })
            .collect();
        if it.config.auth {
            for (m, p) in [
                ("GET", "/signup"),
                ("POST", "/signup"),
                ("GET", "/login"),
                ("POST", "/login"),
                ("POST", "/logout"),
            ] {
                if !out.iter().any(|(om, op, _)| om == m && op == p) {
                    out.push((m.into(), p.into(), "built in (auth)".into()));
                }
            }
        }
        out
    }

    fn session(&self, req: &Request) -> (String, Session, bool) {
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if sessions.len() > 50_000 {
            sessions.retain(|_, s| s.seen.elapsed() < Duration::from_secs(86_400));
        }
        if let Some(tok) = req
            .cookie("rb_session")
            .filter(|t| t.len() == 64 && t.chars().all(|c| c.is_ascii_hexdigit()))
        {
            if let Some(s) = sessions.get_mut(&tok) {
                s.seen = Instant::now();
                return (tok, s.clone(), false);
            }
            // Logged-in sessions are saved in the database, so they survive restarts.
            let key = hex(&sha256(tok.as_bytes()));
            if let Some(row) = self.db.find_by("_Session", "key", &Data::Str(key)).first() {
                let fresh = matches!(row_get(row, "expires"), Some(Data::Num(e)) if *e > super::db::now_secs());
                if fresh {
                    let user = match row_get(row, "user") {
                        Some(Data::Num(u)) => Some(*u as u64),
                        _ => None,
                    };
                    let s = Session {
                        user,
                        csrf: token(),
                        flash: None,
                        seen: Instant::now(),
                    };
                    sessions.insert(tok.clone(), s.clone());
                    return (tok, s, false);
                }
            }
        }
        let tok = token();
        let s = Session {
            user: None,
            csrf: token(),
            flash: None,
            seen: Instant::now(),
        };
        sessions.insert(tok.clone(), s.clone());
        (tok, s, true)
    }

    fn save_login(&self, tok: &str, user: Option<u64>) {
        let key = hex(&sha256(tok.as_bytes()));
        for row in self.db.find_by("_Session", "key", &Data::Str(key.clone())) {
            if let Some(Data::Num(id)) = row_get(&row, "id") {
                self.db.delete("_Session", *id as u64);
            }
        }
        if let Some(u) = user {
            let expires = super::db::now_secs() + SESSION_DAYS * 86_400.0;
            let _ = self.db.insert(
                "_Session",
                vec![
                    ("key".into(), Data::Str(key)),
                    ("user".into(), Data::Num(u as f64)),
                    ("expires".into(), Data::Num(expires)),
                ],
                &[],
            );
        }
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = sessions.get_mut(tok) {
            s.user = user;
            s.csrf = token(); // a new form token after logging in or out
        }
    }

    pub fn handle(&self, req: &Request) -> HttpResponse {
        if self.dev {
            if let Err(html) = self.reload() {
                return HttpResponse::html(500, error_document("Your code has a problem", &html));
            }
        }
        if let Some(rest) = req.path.strip_prefix("/public/") {
            return self.static_file(rest);
        }
        if req.path == "/favicon.ico" || req.path == "/favicon.svg" {
            let custom = req.path.trim_start_matches('/');
            if self.dir.join("public").join(custom).is_file() {
                return self.static_file(custom);
            }
            let accent = self
                .interp(&mut Vec::new())
                .map(|(it, _)| {
                    if it.config.accent.is_empty() {
                        "#7c3aed".to_string()
                    } else {
                        it.config.accent
                    }
                })
                .unwrap_or_else(|_| "#7c3aed".to_string());
            return HttpResponse {
                status: 200,
                content_type: "image/svg+xml",
                headers: vec![("Cache-Control".into(), "public, max-age=86400".into())],
                body: super::ui::favicon_svg(&accent).into_bytes(),
            };
        }
        let (tok, session, is_new) = self.session(req);
        let mut resp = self.dispatch(req, &tok, &session);
        let secure = req.header("x-forwarded-proto") == Some("https")
            || std::env::var("REBECCA_SECURE").is_ok();
        if is_new {
            resp.headers.push((
                "Set-Cookie".into(),
                format!(
                    "rb_session={tok}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{}",
                    (SESSION_DAYS * 86_400.0) as u64,
                    if secure { "; Secure" } else { "" }
                ),
            ));
        }
        resp
    }

    fn static_file(&self, rest: &str) -> HttpResponse {
        let rest = url_decode(rest);
        if rest.split('/').any(|p| p == ".." || p.starts_with('.')) || rest.contains('\\') {
            return HttpResponse::html(404, String::new());
        }
        let path = self.dir.join("public").join(&rest);
        let Ok(body) = std::fs::read(&path) else {
            return HttpResponse::html(
                404,
                error_document("Not found", "<p>That file doesn't exist.</p>"),
            );
        };
        let content_type = match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "svg" => "image/svg+xml",
            "ico" => "image/x-icon",
            "txt" => "text/plain; charset=utf-8",
            "pdf" => "application/pdf",
            _ => "application/octet-stream",
        };
        HttpResponse {
            status: 200,
            content_type,
            headers: vec![("Cache-Control".into(), "public, max-age=3600".into())],
            body,
        }
    }

    fn dispatch(&self, req: &Request, tok: &str, session: &Session) -> HttpResponse {
        let ct = req
            .header("content-type")
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_json = ct.contains("application/json");
        let is_multipart = ct.contains("multipart/form-data");
        let is_mutation = matches!(req.method.as_str(), "POST" | "PUT" | "PATCH" | "DELETE");

        let (form, files) = if is_mutation && is_multipart {
            parse_multipart(req.header("content-type").unwrap_or(""), &req.body)
        } else if is_mutation && is_json {
            let pairs = super::value::from_json(&String::from_utf8_lossy(&req.body))
                .and_then(|v| match v {
                    Value::Record(r) => Some(
                        r.borrow()
                            .fields
                            .iter()
                            .map(|(k, v)| (k.clone(), v.display()))
                            .collect(),
                    ),
                    _ => None,
                })
                .unwrap_or_default();
            (pairs, vec![])
        } else if is_mutation {
            (parse_pairs(&String::from_utf8_lossy(&req.body)), vec![])
        } else {
            (vec![], vec![])
        };

        // Enforce CSRF on browser form mutations (JSON API calls use Content-Type: application/json)
        if is_mutation && !is_json {
            let sent = form
                .iter()
                .find(|(k, _)| k == "_csrf")
                .map(|(_, v)| v.as_str())
                .unwrap_or("");
            if !constant_time_eq(sent.as_bytes(), session.csrf.as_bytes()) {
                return HttpResponse::html(
                    403,
                    error_document(
                        "This form expired",
                        "<p>Go back, reload the page and try again.</p>",
                    ),
                );
            }
        }
        let mut log = Vec::new();
        let result = self.run(req, form, files, tok, session, &mut log);
        if !log.is_empty() {
            eprint!("{}", String::from_utf8_lossy(&log));
        }
        match result {
            Ok(r) => r,
            Err((e, files)) => {
                eprintln!("{}", format_runtime(&e, &files));
                if self.dev {
                    let text = files
                        .iter()
                        .find(|f| *f.name == *e.file)
                        .map(|f| f.text.as_str())
                        .unwrap_or("");
                    HttpResponse::html(
                        500,
                        error_document(
                            "Something broke",
                            &diagnostic_html(
                                &e.file,
                                text,
                                &e.message,
                                e.hint.as_deref(),
                                e.span,
                                &e.trace,
                            ),
                        ),
                    )
                } else {
                    HttpResponse::html(
                        500,
                        error_document(
                            "Something went wrong",
                            "<p>Sorry, this page hit an error. Please try again.</p>",
                        ),
                    )
                }
            }
        }
    }

    fn run(
        &self,
        req: &Request,
        form: Vec<(String, String)>,
        files: Vec<UploadedFile>,
        tok: &str,
        session: &Session,
        log: &mut Vec<u8>,
    ) -> Result<HttpResponse, (RuntimeError, Arc<Vec<Source>>)> {
        let (mut it, files_src) = match self.interp(log) {
            Ok(x) => x,
            Err(e) => return Err((e, self.files())),
        };
        let user = session.user.and_then(|id| self.db.get("User", id));
        let flash_in = {
            let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.get_mut(tok).and_then(|s| s.flash.take())
        };
        // Support Rails-style `_method` hidden field on POST forms (`put`, `patch`, `delete`)
        let method = if req.method == "HEAD" {
            "get".to_string()
        } else if req.method == "POST" {
            form.iter()
                .find(|(k, _)| k == "_method")
                .map(|(_, v)| v.to_ascii_lowercase())
                .filter(|m| matches!(m.as_str(), "put" | "patch" | "delete"))
                .unwrap_or_else(|| "post".to_string())
        } else {
            req.method.to_lowercase()
        };
        let mut params = req.query.clone();
        params.extend(form.iter().filter(|(k, _)| !k.starts_with('_')).cloned());
        it.web = Some(WebCtx {
            method: method.to_uppercase(),
            path: req.path.clone(),
            params,
            form,
            query: req.query.clone(),
            files,
            upload_dir: Some(self.dir.join("public").join("uploads")),
            user,
            csrf: session.csrf.clone(),
            flash_in,
            flash_out: None,
            response: None,
            status: 200,
            login: None,
        });

        let mut found = None;
        let mut path_matched = false;
        for (i, r) in it.routes.iter().enumerate() {
            if let Some(p) = match_path(&r.def.path, &req.path) {
                path_matched = true;
                if r.def.method == method {
                    found = Some((i, p));
                    break;
                }
            }
        }
        match found {
            Some((i, p)) => {
                let def = it.routes[i].def.clone();
                let file = it.routes[i].file.clone();
                it.run_route(&def, file, &p)
                    .map_err(|e| (e, files_src.clone()))?;
            }
            None if it.config.auth
                && matches!(req.path.as_str(), "/signup" | "/login" | "/logout") =>
            {
                auth_page(&mut it, &method).map_err(|e| (e, files_src.clone()))?
            }
            None if path_matched => {
                it.web.as_mut().unwrap().status = 405;
                it.push_page_node(Node::text("heading", "That doesn't work here"));
                it.push_page_node(Node::text(
                    "muted",
                    format!("{} isn't allowed on this page.", req.method),
                ));
            }
            None => it.web.as_mut().unwrap().response = Some(Response::NotFound),
        }
        Ok(self.finish(it, tok))
    }

    fn finish(&self, mut it: Interp, tok: &str) -> HttpResponse {
        let mut web = it.web.take().unwrap();
        if let Some(login) = web.login {
            self.save_login(tok, login);
            web.user = login.and_then(|id| self.db.get("User", id));
        }
        if let Some(f) = web.flash_out.take() {
            let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(s) = sessions.get_mut(tok) {
                s.flash = Some(f.clone());
            }
            if web.response.is_none() {
                web.flash_in = Some(f);
            }
        }
        let csrf = self
            .sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(tok)
            .map(|s| s.csrf.clone())
            .unwrap_or_default();
        let page = |it: &mut Interp, web: &WebCtx, status: u16| {
            let nodes = it.take_nodes();
            let email = web
                .user
                .as_ref()
                .and_then(|u| row_get(u, "email"))
                .map(|d| match d {
                    Data::Str(s) => s.clone(),
                    _ => String::new(),
                });
            let html = document(&Shell {
                title: &it.title,
                app_name: &it.config.name,
                accent: &it.config.accent,
                nav: &it.config.nav,
                user: email.as_deref(),
                auth: it.config.auth,
                csrf: &csrf,
                flash: web.flash_in.as_deref(),
                body: &nodes,
            });
            HttpResponse::html(status, html)
        };
        match web.response.clone() {
            Some(Response::Redirect(to)) => HttpResponse::redirect(&to),
            Some(Response::Json(body)) => HttpResponse {
                status: web.status,
                content_type: "application/json",
                headers: vec![],
                body: body.into_bytes(),
            },
            Some(Response::Text(body)) => HttpResponse {
                status: web.status,
                content_type: "text/plain; charset=utf-8",
                headers: vec![],
                body: body.into_bytes(),
            },
            Some(Response::NotFound) => {
                it.take_nodes();
                it.title = "Not found".into();
                it.push_page_node(
                    Node::text("hero", "Page not found")
                        .attr("subtitle", "There's nothing at this address."),
                );
                it.push_page_node(Node::text("button", "Go home").attr("href", "/"));
                page(&mut it, &web, 404)
            }
            None => page(&mut it, &web, web.status),
        }
    }
}

impl Interp<'_> {
    pub fn push_page_node(&mut self, node: Node) {
        let mut nodes = self.take_nodes();
        nodes.push(node);
        self.restore_nodes(nodes);
    }
}

/// `/posts/:id` against `/posts/7` gives `[("id", "7")]`.
pub fn match_path(pattern: &str, path: &str) -> Option<Vec<(String, String)>> {
    let pat: Vec<&str> = pattern.trim_end_matches('/').split('/').collect();
    let got: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    if pat.len() != got.len() {
        return None;
    }
    let mut params = Vec::new();
    for (p, g) in pat.iter().zip(got.iter()) {
        if let Some(name) = p.strip_prefix(':') {
            if g.is_empty() {
                return None;
            }
            params.push((name.to_string(), url_decode(g)));
        } else if p != g {
            return None;
        }
    }
    Some(params)
}

fn safe_next(next: &str) -> String {
    if next.starts_with('/') && !next.starts_with("//") && !next.contains('\\') {
        next.to_string()
    } else {
        "/".into()
    }
}

fn form_value(it: &Interp, key: &str) -> String {
    it.web
        .as_ref()
        .and_then(|w| w.form.iter().find(|(k, _)| k == key))
        .map(|(_, v)| v.clone())
        .unwrap_or_default()
}

/// The built-in `/signup`, `/login` and `/logout` pages.
fn auth_page(it: &mut Interp, method: &str) -> Result<(), RuntimeError> {
    let path = it.web.as_ref().unwrap().path.clone();
    let next = safe_next(
        &it.web
            .as_ref()
            .unwrap()
            .query
            .iter()
            .find(|(k, _)| k == "next")
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| "/".into()),
    );
    let csrf = it.web.as_ref().unwrap().csrf.clone();
    let mut error = None;
    if path == "/logout" {
        let w = it.web.as_mut().unwrap();
        w.login = Some(None);
        w.flash_out = Some("You're logged out.".into());
        w.response = Some(Response::Redirect("/".into()));
        return Ok(());
    }
    if method == "post" {
        let email = form_value(it, "email").trim().to_lowercase();
        let password = form_value(it, "password");
        if path == "/signup" {
            let input = Value::record(vec![
                ("email".into(), Value::str(&email)),
                ("password".into(), Value::str(&password)),
            ]);
            let mut extra: Vec<(String, Value)> = it
                .web
                .as_ref()
                .unwrap()
                .form
                .iter()
                .filter(|(k, _)| !k.starts_with('_') && k != "email" && k != "password")
                .map(|(k, v)| (k.clone(), Value::str(v)))
                .collect();
            if let Value::Record(r) = &input {
                r.borrow_mut().fields.append(&mut extra);
            }
            let user = call_model(it, "create", vec![input])?;
            match user.get("id") {
                Value::Num(id) => {
                    let w = it.web.as_mut().unwrap();
                    w.login = Some(Some(id as u64));
                    w.flash_out = Some("Welcome! Your account is ready.".into());
                    w.response = Some(Response::Redirect(next));
                    return Ok(());
                }
                _ => error = Some(user.get("errors")),
            }
        } else {
            let row = it
                .db
                .find_by("User", "email", &Data::Str(email.clone()))
                .into_iter()
                .next();
            let ok = match &row {
                Some(r) => {
                    matches!(row_get(r, "password"), Some(Data::Str(h)) if verify_password(&password, h))
                }
                None => {
                    // Spend the same time as a real check, so response time doesn't reveal which emails exist.
                    let dummy = format!(
                        "pbkdf2-sha256${}${}${}",
                        super::crypto::PBKDF2_ROUNDS,
                        "0".repeat(32),
                        "0".repeat(64)
                    );
                    verify_password(&password, &dummy);
                    false
                }
            };
            if let (true, Some(r)) = (ok, row) {
                let id = match row_get(&r, "id") {
                    Some(Data::Num(n)) => *n as u64,
                    _ => 0,
                };
                let w = it.web.as_mut().unwrap();
                w.login = Some(Some(id));
                w.flash_out = Some("Welcome back!".into());
                w.response = Some(Response::Redirect(next));
                return Ok(());
            }
            error = Some(Value::record(vec![(
                "password".into(),
                Value::str("That email and password don't match."),
            )]));
        }
        it.web.as_mut().unwrap().status = 422;
    }
    let signup = path == "/signup";
    let errs = error.unwrap_or(Value::Null);
    it.title = if signup {
        "Sign up".into()
    } else {
        "Log in".into()
    };
    let mut card = Node::new("card");
    card.children.push(Node::text(
        "heading",
        if signup {
            "Create your account"
        } else {
            "Welcome back"
        },
    ));
    let action = if next == "/" {
        path.clone()
    } else {
        format!("{path}?next={}", url_encode(&next))
    };
    let mut form = Node::new("form").attr("action", action).attr("csrf", csrf);
    form.children.push(
        Node::text("field", "Email")
            .attr("name", "email")
            .attr("type", "email")
            .attr("required", "true")
            .attr("value", form_value(it, "email"))
            .attr("error", errs.get("email").display()),
    );
    if signup {
        if let Some(model) = it.models.get("User").cloned() {
            for f in model.fields.iter().filter(|f| {
                f.name != "email"
                    && f.name != "password"
                    && f.ty != "password"
                    && !it.models.contains_key(&f.ty)
            }) {
                form.children.push(
                    Node::text("field", super::interp::humanize(&f.name))
                        .attr("name", f.name.clone())
                        .attr("value", form_value(it, &f.name))
                        .attr("error", errs.get(&f.name).display()),
                );
            }
        }
    }
    form.children.push(
        Node::text("field", "Password")
            .attr("name", "password")
            .attr("type", "password")
            .attr("required", "true")
            .attr("error", errs.get("password").display()),
    );
    form.children.push(Node::text(
        "submit",
        if signup { "Sign up" } else { "Log in" },
    ));
    card.children.push(form);
    let mut switch = Node::text(
        "muted",
        if signup {
            "Already have an account?"
        } else {
            "New here?"
        },
    );
    switch.children.push(
        Node::text(
            "link",
            if signup {
                "Log in"
            } else {
                "Create an account"
            },
        )
        .attr("href", if signup { "/login" } else { "/signup" })
        .attr("inline", "true"),
    );
    card.children.push(switch);
    let mut wrap = Node::new("narrow");
    wrap.children.push(card);
    it.push_page_node(wrap);
    Ok(())
}

fn call_model(it: &mut Interp, method: &str, args: Vec<Value>) -> Result<Value, RuntimeError> {
    it.model_call("User", method, args, crate::span::Span::new(0, 0, 1))
}

pub fn format_diagnostic(file: &str, text: &str, d: &Diagnostic) -> String {
    let mut s = format!(
        "\x1b[31;1merror\x1b[0m {file}:{}:{}: {}\n",
        d.span.line_one_based(),
        d.span.col_one_based(),
        d.message
    );
    s.push_str(&snippet(text, d.span.line, d.span.col, d.span.len));
    if let Some(h) = &d.hint {
        s.push_str(&format!("     \x1b[36mhint:\x1b[0m {h}\n"));
    }
    s
}

pub fn format_runtime(e: &RuntimeError, files: &[Source]) -> String {
    let text = files
        .iter()
        .find(|f| *f.name == *e.file)
        .map(|f| f.text.as_str())
        .unwrap_or("");
    let mut s = format_diagnostic(
        &e.file,
        text,
        &Diagnostic {
            message: e.message.clone(),
            hint: e.hint.clone(),
            span: e.span,
        },
    );
    for (name, span) in e.trace.iter().rev() {
        s.push_str(&format!(
            "     in {name}(), called from line {}\n",
            span.line_one_based()
        ));
    }
    s
}

fn diagnostic_html(
    file: &str,
    text: &str,
    message: &str,
    hint: Option<&str>,
    span: crate::span::Span,
    trace: &[(String, crate::span::Span)],
) -> String {
    let mut s = format!(
        "<div class=\"card\"><p class=\"small muted\">{}:{}:{}</p><h2>{}</h2>",
        escape(file),
        span.line_one_based(),
        span.col_one_based(),
        escape(message)
    );
    if let Some(h) = hint {
        s.push_str(&format!("<div class=\"alert\">{}</div>", escape(h)));
    }
    s.push_str(&format!(
        "<pre><code>{}</code></pre>",
        escape(&snippet(text, span.line, span.col, span.len))
    ));
    for (name, sp) in trace.iter().rev() {
        s.push_str(&format!(
            "<p class=\"small muted\">in {}(), called from line {}</p>",
            escape(name),
            sp.line_one_based()
        ));
    }
    s.push_str("</div>");
    s
}

fn error_document(title: &str, body_html: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{t}</title><style>:root{{--accent:#d6334a}}{css}</style></head><body><main class=\"wrap\"><h1>{t}</h1>{body_html}</main></body></html>",
        t = escape(title),
        css = super::ui::CSS
    )
}

// ----- HTTP -----

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut head = Vec::new();
    loop {
        let mut line = Vec::new();
        let n = reader
            .by_ref()
            .take((MAX_HEADER - head.len()) as u64)
            .read_until(b'\n', &mut line)
            .ok()?;
        if n == 0 {
            return None;
        }
        if line == b"\r\n" || line == b"\n" {
            break;
        }
        head.extend_from_slice(&line);
        if head.len() >= MAX_HEADER {
            return None;
        }
    }
    let head = String::from_utf8_lossy(&head);
    let mut lines = head.lines();
    let mut first = lines.next()?.split_whitespace();
    let method = first.next()?.to_uppercase();
    let target = first.next()?;
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let len: usize = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    if len > MAX_BODY {
        return None;
    }
    let mut body = vec![0; len];
    reader.read_exact(&mut body).ok()?;
    let path = if path.is_empty() {
        "/".to_string()
    } else {
        url_decode(path).replace("%2F", "/")
    };
    Some(Request {
        method,
        path,
        query: parse_pairs(query),
        headers,
        body,
    })
}

fn status_text(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        303 => "See Other",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        422 => "Unprocessable Content",
        500 => "Internal Server Error",
        _ => "OK",
    }
}

fn write_response(stream: &mut TcpStream, resp: &HttpResponse, head_only: bool) {
    let mut out = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        resp.status,
        status_text(resp.status),
        resp.content_type,
        resp.body.len()
    );
    out.push_str("X-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: same-origin\r\n");
    out.push_str("Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; img-src 'self' https: data:; form-action 'self'; frame-ancestors 'none'; base-uri 'none'\r\n");
    if resp.content_type.starts_with("text/html") {
        out.push_str("Cache-Control: no-store\r\n");
    }
    for (k, v) in &resp.headers {
        out.push_str(&format!("{k}: {}\r\n", v.replace(['\r', '\n'], "")));
    }
    out.push_str("\r\n");
    let _ = stream.write_all(out.as_bytes());
    if !head_only {
        let _ = stream.write_all(&resp.body);
    }
    let _ = stream.flush();
}

/// Bind `host:start_port`. When `auto_find` is true, step forward up to 100 ports if busy.
pub fn bind_available(
    host: &str,
    start_port: u16,
    auto_find: bool,
) -> std::io::Result<(TcpListener, u16)> {
    let limit = if auto_find {
        start_port.saturating_add(100)
    } else {
        start_port
    };
    let mut last_err = None;
    for port in start_port..=limit {
        match TcpListener::bind((host, port)) {
            Ok(listener) => {
                let actual = listener.local_addr().map(|a| a.port()).unwrap_or(port);
                return Ok((listener, actual));
            }
            Err(e) if auto_find && e.kind() == std::io::ErrorKind::AddrInUse => {
                last_err = Some(e);
            }
            Err(e) => return Err(e),
        }
    }
    Err(last_err.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::AddrInUse,
            format!("no open port found in {start_port}..={limit}"),
        )
    }))
}

pub fn serve(app: Arc<App>, addr: &str) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr)?;
    serve_listener(app, listener)
}

pub fn serve_listener(app: Arc<App>, listener: TcpListener) -> std::io::Result<()> {
    let active = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        if active.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
            continue;
        }
        let app = app.clone();
        let active = active.clone();
        active.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
            if let Some(req) = read_request(&mut stream) {
                let started = Instant::now();
                let resp =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.handle(&req)))
                        .unwrap_or_else(|_| {
                            HttpResponse::html(
                                500,
                                error_document(
                                    "Something went wrong",
                                    "<p>The server hit an internal error.</p>",
                                ),
                            )
                        });
                write_response(&mut stream, &resp, req.method == "HEAD");
                let color = if resp.status >= 500 {
                    31
                } else if resp.status >= 400 {
                    33
                } else {
                    32
                };
                eprintln!(
                    "\x1b[{color}m{}\x1b[0m {} {} \x1b[2m{}ms\x1b[0m",
                    resp.status,
                    req.method,
                    req.path,
                    started.elapsed().as_millis()
                );
            }
            active.fetch_sub(1, Ordering::SeqCst);
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Browser<'a> {
        app: &'a App,
        cookie: Option<String>,
    }

    impl Browser<'_> {
        fn req(&mut self, method: &str, target: &str, body: &str) -> HttpResponse {
            let (path, query) = target.split_once('?').unwrap_or((target, ""));
            let mut headers = vec![];
            if let Some(c) = &self.cookie {
                headers.push(("Cookie".into(), format!("rb_session={c}")));
            }
            let resp = self.app.handle(&Request {
                method: method.into(),
                path: path.into(),
                query: parse_pairs(query),
                headers,
                body: body.as_bytes().to_vec(),
            });
            if let Some((_, v)) = resp.headers.iter().find(|(k, _)| k == "Set-Cookie") {
                self.cookie = Some(
                    v.trim_start_matches("rb_session=")
                        .split(';')
                        .next()
                        .unwrap()
                        .to_string(),
                );
            }
            resp
        }
        fn html(&mut self, target: &str) -> String {
            String::from_utf8(self.req("GET", target, "").body).unwrap()
        }
        fn csrf(&mut self, target: &str) -> String {
            let html = self.html(target);
            let at = html
                .find("name=\"_csrf\" value=\"")
                .expect("page has a form")
                + 20;
            html[at..at + 64].to_string()
        }
        fn post(&mut self, target: &str, form: &str) -> HttpResponse {
            let token = self.csrf(target);
            self.req("POST", target, &format!("_csrf={token}&{form}"))
        }
    }

    fn location(r: &HttpResponse) -> &str {
        r.headers
            .iter()
            .find(|(k, _)| k == "Location")
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    }

    fn app(src: &str) -> (App, PathBuf) {
        let dir = std::env::temp_dir().join(format!("rebecca-web-{}", token()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("app.rebecca"), src).unwrap();
        (App::open(&dir, true).unwrap_or_else(|e| panic!("{e}")), dir)
    }

    const NOTES: &str = r#"#define CHILL
app({ name: "Notes", color: "green" })
auth
model Note { body: text required, owner: User }

get "/" {
  page("Notes") {
    for $n in Note.where({ owner: current_user() }) { card { text($n.body) } }
  }
}
get "/new" {
  require_login()
  page("New") { form(Note, "/notes") }
}
post "/notes" {
  require_login()
  $form.owner = current_user()
  $n = Note.create($form)
  if $n.errors {
    status(422)
    page("New") { form(Note, "/notes", $n) }
    return
  }
  redirect("/", "Saved.")
}
get "/api/notes" { json(Note.all()) }
get "/boom" { $x = 1 / 0 }
"#;

    #[test]
    fn signup_login_create_and_isolation() {
        let (app, dir) = app(NOTES);
        let mut a = Browser {
            app: &app,
            cookie: None,
        };
        assert_eq!(location(&a.req("GET", "/new", "")), "/login?next=/new");
        assert_eq!(
            a.req(
                "POST",
                "/signup",
                "_csrf=wrong&email=a@x.co&password=12345678"
            )
            .status,
            403
        );
        let r = a.post("/signup", "email=Ann%40Example.com&password=correct-horse");
        assert_eq!((r.status, location(&r)), (303, "/"));
        assert!(a.html("/").contains("Welcome! Your account is ready."));
        assert_eq!(a.post("/new", "body=").status, 405, "/new only answers GET");
        let token = a.csrf("/new");
        let r = a.req("POST", "/notes", &format!("_csrf={token}&body="));
        assert_eq!(r.status, 422);
        assert!(String::from_utf8(r.body)
            .unwrap()
            .contains("Body is required."));
        let r = a.req(
            "POST",
            "/notes",
            &format!("_csrf={token}&body=%3Cb%3Esecret%3C%2Fb%3E&owner=999"),
        );
        assert_eq!(location(&r), "/");
        let home = a.html("/");
        assert!(home.contains("&lt;b&gt;secret&lt;/b&gt;") && home.contains("Saved."));

        // Someone else can't see Ann's notes, and the email is taken.
        let mut b = Browser {
            app: &app,
            cookie: None,
        };
        let r = b.post("/signup", "email=ann@example.com&password=another-pass");
        assert!(String::from_utf8(r.body)
            .unwrap()
            .contains("That email is already taken."));
        assert_eq!(
            location(&b.post("/signup", "email=bob@example.com&password=another-pass")),
            "/"
        );
        assert!(!b.html("/").contains("secret"));

        // Logging out and back in.
        let token = a.csrf("/");
        assert_eq!(
            location(&a.req("POST", "/logout", &format!("_csrf={token}"))),
            "/"
        );
        assert_eq!(
            location(&a.post(
                "/login?next=/new",
                "email=ann@example.com&password=wrong-pass"
            )),
            ""
        );
        assert_eq!(
            location(&a.post(
                "/login?next=/new",
                "email=ann@example.com&password=correct-horse"
            )),
            "/new"
        );
        assert_eq!(
            location(&a.post(
                "/login?next=//evil.com",
                "email=ann@example.com&password=correct-horse"
            )),
            "/"
        );

        // JSON never includes password hashes.
        let api = String::from_utf8(a.req("GET", "/api/notes", "").body).unwrap();
        assert!(
            api.starts_with("[{\"id\":1,\"body\":\"<b>secret</b>\",\"owner\":1"),
            "{api}"
        );
        assert!(!api.contains("pbkdf2"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn error_and_missing_pages() {
        let (app, dir) = app(NOTES);
        let mut a = Browser {
            app: &app,
            cookie: None,
        };
        let r = a.req("GET", "/boom", "");
        assert_eq!(r.status, 500);
        let html = String::from_utf8(r.body).unwrap();
        assert!(
            html.contains("You can&#39;t divide by zero.") && html.contains("app.rebecca:27:22"),
            "{html}"
        );
        assert_eq!(a.req("GET", "/nope", "").status, 404);
        assert_eq!(a.req("GET", "/public/../app.rebecca", "").status, 404);
        let fav = a.req("GET", "/favicon.ico", "");
        assert_eq!(fav.status, 200);
        assert_eq!(fav.content_type, "image/svg+xml");
        assert!(String::from_utf8(fav.body).unwrap().contains("<svg"));
        let fav_svg = a.req("GET", "/favicon.svg", "");
        assert_eq!(fav_svg.status, 200);
        let mut fresh = Browser {
            app: &app,
            cookie: None,
        };
        let r = fresh.req("GET", "/", "");
        assert!(r.headers.iter().any(|(k, v)| k == "Set-Cookie"
            && v.contains("HttpOnly")
            && v.contains("SameSite=Lax")));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn route_matching() {
        assert_eq!(
            match_path("/posts/:id", "/posts/7"),
            Some(vec![("id".into(), "7".into())])
        );
        assert_eq!(match_path("/posts/:id", "/posts/"), None);
        assert_eq!(match_path("/", "/"), Some(vec![]));
        assert_eq!(url_decode("a%20b+c%2"), "a b c%2");
    }

    #[test]
    fn bind_available_skips_busy_port() {
        let held = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let busy_port = held.local_addr().unwrap().port();
        let (listener, chosen) = bind_available("127.0.0.1", busy_port, true).unwrap();
        assert_ne!(chosen, busy_port);
        assert!(chosen > busy_port && chosen <= busy_port.saturating_add(100));
        drop(listener);
        assert!(bind_available("127.0.0.1", busy_port, false).is_err());
    }

    #[test]
    fn method_override_pagination_search_and_uploads() {
        let src = r#"#define CHILL
model Item {
  title: text required
  score: number
}
get "/" {
  $p = Item.paginate(num($query.page) or 1, 2)
  page("Items") {
    for $it in $p.items { text($it.title) }
    pagination($p, "/")
    form("/items/1", "delete") { submit("Delete") }
    form("/upload", "multipart") {
      field("photo", "Photo", "file")
      submit("Send")
    }
  }
}
get "/search" {
  json(Item.search("title", $query.q))
}
get "/sorted" {
  json(Item.order_by("score", "desc"))
}
post "/api/items" {
  $it = Item.create($form)
  json($it)
}
delete "/items/:id" {
  Item.delete($id)
  json({ deleted: $id })
}
post "/upload" {
  $url = save_upload($files.photo)
  json({ url: $url, size: $files.photo.size })
}
"#;
        let (app, dir) = app(src);
        let mut a = Browser {
            app: &app,
            cookie: None,
        };

        // 1. JSON API creation
        for (title, score) in [("Alpha", 10), ("Beta", 30), ("Gamma", 20)] {
            let body = format!("{{\"title\":\"{title}\",\"score\":{score}}}");
            let r = app.handle(&Request {
                method: "POST".into(),
                path: "/api/items".into(),
                query: vec![],
                headers: vec![("content-type".into(), "application/json".into())],
                body: body.into_bytes(),
            });
            assert_eq!(r.status, 200);
        }

        // 2. Pagination & form rendering
        let r = a.req("GET", "/?page=1", "");
        let html = String::from_utf8(r.body.clone()).unwrap();
        assert!(html.contains("Page 1 of 2"), "{html}");
        assert!(html.contains("/?page=2"), "{html}");
        assert!(html.contains("name=\"_method\" value=\"delete\""), "{html}");
        assert!(html.contains("enctype=\"multipart/form-data\""), "{html}");
        let csrf = a.csrf("/");

        // 3. Search & order_by
        let sr = String::from_utf8(a.req("GET", "/search?q=bet", "").body).unwrap();
        assert!(sr.contains("Beta") && !sr.contains("Alpha"), "{sr}");
        let ord = String::from_utf8(a.req("GET", "/sorted", "").body).unwrap();
        let b_pos = ord.find("Beta").unwrap();
        let g_pos = ord.find("Gamma").unwrap();
        let a_pos = ord.find("Alpha").unwrap();
        assert!(b_pos < g_pos && g_pos < a_pos, "{ord}");

        // 4. _method=delete override via POST form
        let del = a.req("POST", "/items/1", &format!("_csrf={csrf}&_method=delete"));
        assert_eq!(del.status, 200);
        let del_body = String::from_utf8(del.body).unwrap();
        assert!(del_body.contains("\"deleted\":\"1\""), "{del_body}");

        // 5. Multipart file upload + save_upload
        let boundary = "----RebeccaTestBoundary";
        let multipart = format!(
            "--{boundary}\r\n\
             Content-Disposition: form-data; name=\"_csrf\"\r\n\r\n\
             {csrf}\r\n\
             --{boundary}\r\n\
             Content-Disposition: form-data; name=\"photo\"; filename=\"../hello.txt\"\r\n\
             Content-Type: text/plain\r\n\r\n\
             hello upload\r\n\
             --{boundary}--\r\n"
        );
        let mut headers = vec![(
            "content-type".into(),
            format!("multipart/form-data; boundary={boundary}"),
        )];
        if let Some(c) = &a.cookie {
            headers.push(("cookie".into(), format!("rb_session={c}")));
        }
        let up = app.handle(&Request {
            method: "POST".into(),
            path: "/upload".into(),
            query: vec![],
            headers,
            body: multipart.into_bytes(),
        });
        assert_eq!(up.status, 200);
        let up_body = String::from_utf8(up.body).unwrap();
        assert!(up_body.contains("/public/uploads/"), "{up_body}");
        assert!(up_body.contains("\"size\":12"), "{up_body}");

        std::fs::remove_dir_all(dir).ok();
    }
}

#[cfg(test)]
mod example_tests {
    use super::*;

    #[test]
    fn the_bundled_examples_load_and_render() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/.chill/examples");
        for entry in std::fs::read_dir(&root).unwrap().flatten() {
            let dir = std::env::temp_dir().join(format!("rebecca-example-{}", token()));
            std::fs::create_dir_all(&dir).unwrap();
            for f in app_files(&entry.path()) {
                std::fs::copy(&f, dir.join(f.file_name().unwrap())).unwrap();
            }
            let app =
                App::open(&dir, true).unwrap_or_else(|e| panic!("{}: {e}", entry.path().display()));
            let req = Request {
                method: "GET".into(),
                path: "/".into(),
                query: vec![],
                headers: vec![],
                body: vec![],
            };
            assert_eq!(app.handle(&req).status, 200, "{}", entry.path().display());
            std::fs::remove_dir_all(dir).ok();
        }
    }
}
