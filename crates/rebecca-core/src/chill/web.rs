//! The built-in web server: routing, sessions, CSRF protection, login pages and error pages.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime};

use super::ast::{Block, EveryDef, Stmt};
use super::crypto::{constant_time_eq, hex, sha256, token, verify_password};
use super::db::{now_secs, row_get, Data, Db};
use super::interp::{Interp, Response, RuntimeError, UploadedFile, WebCtx};
use super::looks::Look;
use super::parser::{parse, Diagnostic};
use super::style::{stylesheet, theme::Theme};
use super::testing::Reply;
use super::ui::{document, escape, Node, Shell};
use super::value::Value;

const MAX_HEADER: usize = 16 * 1024;
const MAX_BODY: usize = 1024 * 1024;
const MAX_CONNECTIONS: usize = 128;
const SESSION_DAYS: f64 = 30.0;
/// Pages waiting for something to change. They hold a connection each, but no thread.
const MAX_WAITING: usize = 400;
/// How long a page waits before it's told what things look like anyway, so times stay right.
const LONGEST_WAIT: Duration = Duration::from_secs(20);
/// Marks requests from `live.js`: the version of the page it has, or `send` for a form.
const LIVE_HEADER: &str = "X-Rebecca-Live";
const LIVE_SCRIPT: &str = include_str!("live.js");
/// Room for deeply nested function calls. It's only reserved, not used, until it's needed.
pub const STACK: usize = 256 * 1024 * 1024;

/// Where pages ask whether the app's files have changed. Only answered while developing.
const LIVE: &str = "/__rebecca/live";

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
    /// Not one of the app's own files: another file asked for it with `import`.
    pub imported: bool,
}

#[derive(Clone)]
struct Session {
    user: Option<u64>,
    csrf: String,
    flash: Option<String>,
    seen: Instant,
}

/// A page with `live` blocks that wants to know when something changes.
struct Waiting {
    stream: TcpStream,
    request: Request,
    since: Instant,
}

impl Waiting {
    /// Whether the page was closed while it waited.
    fn has_left(&self) -> bool {
        match self.stream.peek(&mut [0]) {
            Ok(n) => n == 0,
            Err(e) => e.kind() != std::io::ErrorKind::WouldBlock,
        }
    }
}

pub struct App {
    waiting: Mutex<Vec<Waiting>>,
    /// The app folder, or a single `.rebecca` file.
    root: PathBuf,
    dir: PathBuf,
    files: RwLock<Arc<Vec<Source>>>,
    db: Arc<Db>,
    sessions: Mutex<HashMap<String, Session>>,
    /// The app's styles, compiled on first use and again after an edit.
    look: Mutex<Option<Arc<Look>>>,
    pub dev: bool,
    /// Keep requests and mistakes out of the terminal. The last mistake is in `take_error`.
    pub quiet: bool,
    last_error: Mutex<Option<String>>,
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
    /// Whether a page with `live` blocks is asking what's new. That only looks: nothing is saved,
    /// printed or marked as seen, however often it happens.
    fn is_refresh(&self) -> bool {
        self.method == "GET" && self.header(LIVE_HEADER).is_some()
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
    /// Allows Rebecca's own scripts on this one page: `live` blocks, and reloading in development.
    nonce: Option<String>,
}

impl HttpResponse {
    fn new(status: u16, content_type: &'static str, body: impl Into<Vec<u8>>) -> Self {
        HttpResponse {
            status,
            content_type,
            headers: vec![],
            body: body.into(),
            nonce: None,
        }
    }
    fn html(status: u16, body: String) -> Self {
        Self::new(status, "text/html; charset=utf-8", body)
    }
    fn redirect(to: &str) -> Self {
        let mut r = Self::new(303, "text/plain; charset=utf-8", vec![]);
        r.headers.push(("Location".into(), to.into()));
        r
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
    let mut out: Vec<Source> = Vec::new();
    let mut errors = Vec::new();
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let mut known: HashSet<PathBuf> = paths.iter().map(|p| real(p)).collect();
    let mut waiting: VecDeque<(PathBuf, bool)> = paths.iter().map(|p| (p.clone(), false)).collect();
    while let Some((path, imported)) = waiting.pop_front() {
        let path = &path;
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            // The `import` line itself explains this one when it runs.
            Err(_) if imported => continue,
            Err(e) => return Err(LoadError::Io(format!("{}: {e}", path.display()))),
        };
        let name = path
            .strip_prefix(root)
            .unwrap_or(path)
            .display()
            .to_string();
        if !imported && !super::is_chill(&text) {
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
        for s in &parsed.program {
            if let Stmt::Import(rel, _) = s {
                let target = path.parent().unwrap_or(Path::new("")).join(rel);
                if known.insert(real(&target)) {
                    waiting.push_back((target, true));
                }
            }
        }
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        out.push(Source {
            path: path.clone(),
            name,
            text,
            program: parsed.program,
            modified,
            imported,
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
        let app = App::load(root, dev, |path| {
            Db::open(path)
                .map_err(|e| format!("Couldn't open the database at {}: {e}", path.display()))
        })?;
        app.start(&mut std::io::stdout())?;
        Ok(app)
    }

    /// Load an app with an empty database in memory, so tests can't touch real data.
    pub fn open_for_tests(root: &Path) -> Result<App, String> {
        let app = App::load(root, true, |_| Ok(Db::memory()))?;
        app.start(&mut std::io::sink())?;
        Ok(app)
    }

    /// Read and parse every file, without running anything yet.
    fn load(
        root: &Path,
        dev: bool,
        open_db: impl Fn(&Path) -> Result<Db, String>,
    ) -> Result<App, String> {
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
        let db = open_db(&dir.join("db").join(db_name))?;
        Ok(App {
            waiting: Mutex::new(Vec::new()),
            root: root.to_path_buf(),
            dir,
            files: RwLock::new(Arc::new(sources)),
            db: Arc::new(db),
            sessions: Mutex::new(HashMap::new()),
            look: Mutex::new(None),
            dev,
            quiet: false,
            last_error: Mutex::new(None),
        })
    }

    /// Run the app's top-level code, once, and check its declarations.
    fn start(&self, out: &mut dyn Write) -> Result<(), String> {
        let files = self.files();
        let mut it = Interp::new(out, self.db.clone());
        it.root = self.dir.clone();
        for f in files.iter().filter(|f| !f.imported) {
            it.run_file(&f.name, &f.program)
                .map_err(|e| format_runtime(&e, &files))?;
        }
        self.interp(&mut std::io::sink())
            .map_err(|e| format_runtime(&e, &files))?;
        Ok(())
    }

    fn files(&self) -> Arc<Vec<Source>> {
        self.files.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The last mistake that a page ran into, once.
    pub fn take_error(&self) -> Option<String> {
        self.last_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    /// Whether something is true about this app, like `visit("/").status == 200`. A question that
    /// can't be answered is a no. `code` is there to ask about as `$code`.
    pub fn answers(self: &Arc<Self>, question: &str, code: &str) -> bool {
        let program = parse(question).program;
        let mut sink = std::io::sink();
        let Ok((mut it, _)) = self.interp(&mut sink) else {
            return false;
        };
        it.browser = Some(Box::new(TestBrowser::new(self.clone())));
        it.set("code", Value::str(code));
        matches!(it.run_line("question", &program), Ok(Some(v)) if v.truthy())
    }

    pub fn db(&self) -> &Arc<Db> {
        &self.db
    }

    /// In dev mode, pick up edited files on the next request.
    fn reload(&self) -> Result<(), String> {
        let current = self.files();
        let paths = app_files(&self.root);
        let own = current.iter().filter(|s| !s.imported).map(|s| &s.path);
        let changed = !own.eq(paths.iter())
            || current
                .iter()
                .any(|s| std::fs::metadata(&s.path).and_then(|m| m.modified()).ok() != s.modified);
        if !changed {
            return Ok(());
        }
        match load_sources(&paths, &self.dir) {
            Ok(s) => {
                *self.files.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(s);
                *self.look.lock().unwrap_or_else(|e| e.into_inner()) = None;
                if !self.quiet {
                    eprintln!("\x1b[36m↻ reloaded\x1b[0m");
                }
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
        it.root = self.dir.clone();
        it.declarations_only = true;
        let look = || self.look.lock().unwrap_or_else(|e| e.into_inner());
        it.looks.ready = look().clone();
        for f in files.iter().filter(|f| !f.imported) {
            it.run_file(&f.name, &f.program)?;
        }
        it.finish_setup()?;
        *look() = it.looks.ready.clone();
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

    /// Run the app's `every ... { }` blocks when they're due. Returns if there's nothing to wait
    /// for, which is never the case in dev mode, where a block can still be added.
    pub fn run_jobs(&self) {
        let mut known: Option<Arc<Vec<Source>>> = None;
        let mut due: Vec<(EveryDef, f64)> = Vec::new();
        loop {
            if self.dev {
                // A mistake shows on the page, and the jobs carry on as they were.
                let _ = self.reload();
            }
            let files = self.files();
            if !known.as_ref().is_some_and(|k| Arc::ptr_eq(k, &files)) {
                let now = now_secs();
                due.clear();
                let mut sink = std::io::sink();
                if let Ok((it, _)) = self.interp(&mut sink) {
                    for (job, _) in it.jobs {
                        let next = job.next(now);
                        if self.dev && !self.quiet {
                            let wait = how_long(next - now);
                            eprintln!("\x1b[36mevery {}\x1b[0m starts in {wait}", job.words);
                        }
                        due.push((job, next));
                    }
                }
                known = Some(files);
            }
            if due.is_empty() && !self.dev {
                return;
            }
            for (i, (job, at)) in due.iter_mut().enumerate() {
                if now_secs() >= *at {
                    self.run_job(i);
                    *at = job.next(now_secs());
                }
            }
            let next = due.iter().map(|(_, at)| *at).fold(f64::INFINITY, f64::min);
            let longest = if self.dev { 1.0 } else { 60.0 };
            let wait = (next - now_secs()).clamp(0.01, longest);
            std::thread::sleep(Duration::from_secs_f64(wait));
        }
    }

    /// Run one job now. A mistake in it doesn't stop the app.
    fn run_job(&self, i: usize) {
        let started = Instant::now();
        let mut out = std::io::stdout();
        let Ok((mut it, files)) = self.interp(&mut out) else {
            return;
        };
        let Some((job, file)) = it.jobs.get(i).cloned() else {
            return;
        };
        let run = std::panic::AssertUnwindSafe(|| it.run_alone(&job.body, file));
        let result = std::panic::catch_unwind(run);
        if self.quiet {
            return;
        }
        let (color, note) = match &result {
            Ok(Ok(())) => (32, ""),
            _ => (31, " didn't finish"),
        };
        eprintln!(
            "\x1b[{color}mevery {}\x1b[0m{note} \x1b[2m{}ms\x1b[0m",
            job.words,
            started.elapsed().as_millis()
        );
        if let Ok(Err(e)) = &result {
            eprint!("{}", format_runtime(e, &files));
        }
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

    /// Something that changes whenever the app's files do, or the server restarts.
    fn stamp(&self) -> String {
        let mut all = started().to_string();
        let files = self.files();
        let imported = files.iter().filter(|f| f.imported).map(|f| f.path.clone());
        for p in app_files(&self.root).into_iter().chain(imported) {
            let modified = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
            all.push_str(&format!("{}{modified:?}", p.display()));
        }
        hex(&sha256(all.as_bytes()))[..16].to_string()
    }

    /// Wait until the files change, or long enough that the page should ask again.
    fn live(&self, req: &Request) -> HttpResponse {
        let known = req.query.iter().find(|(k, _)| k == "v").map(|(_, v)| v);
        let started = Instant::now();
        loop {
            let now = self.stamp();
            if known != Some(&now) || started.elapsed() > Duration::from_secs(15) {
                let mut r = HttpResponse::new(200, "text/plain; charset=utf-8", now);
                r.headers.push(("Cache-Control".into(), "no-store".into()));
                return r;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }

    /// Which version of the data a page shows.
    fn live_version(&self) -> String {
        format!("{}-{}", &started()[..8], self.db.version())
    }

    /// Keep a page's question until there's an answer. Gives it back if there is one already.
    fn wait_for_change(&self, stream: TcpStream, request: Request) -> Option<(TcpStream, Request)> {
        let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        // Asked while holding the lock, so a change can't slip in between.
        let current = request.method == "GET"
            && request.header(LIVE_HEADER) == Some(self.live_version().as_str());
        if !current || waiting.len() >= MAX_WAITING || stream.set_nonblocking(true).is_err() {
            return Some((stream, request));
        }
        waiting.push(Waiting {
            stream,
            request,
            since: Instant::now(),
        });
        None
    }

    /// Answer the pages with `live` blocks whenever something changes.
    fn run_live(&self) {
        let mut seen = self.db.version();
        loop {
            let changed = self.db.wait(seen, Duration::from_secs(1)) != seen;
            if changed {
                // Several changes in a row are one update.
                std::thread::sleep(Duration::from_millis(40));
                seen = self.db.version();
            }
            let mut ready = {
                let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
                let all = std::mem::take(&mut *waiting);
                let (ready, rest) = all
                    .into_iter()
                    .filter(|w| !w.has_left())
                    .partition(|w| changed || w.since.elapsed() > LONGEST_WAIT);
                *waiting = rest;
                ready
            };
            self.answer_waiting(&mut ready);
        }
    }

    fn answer_waiting(&self, ready: &mut [Waiting]) {
        let share = ready.len().div_ceil(8).max(1);
        std::thread::scope(|threads| {
            for some in ready.chunks_mut(share) {
                let answer = move || {
                    for w in some {
                        let resp = self.handle_safely(&w.request);
                        // Someone with a slow connection shouldn't hold up the others.
                        let limit = Some(Duration::from_secs(2));
                        let _ = w.stream.set_nonblocking(false);
                        let _ = w.stream.set_write_timeout(limit);
                        write_response(&mut w.stream, &resp, false);
                        let _ = w.stream.shutdown(std::net::Shutdown::Both);
                    }
                };
                // If the machine is out of threads, the page asks again by itself.
                let _ = std::thread::Builder::new()
                    .stack_size(STACK)
                    .spawn_scoped(threads, answer);
            }
        });
    }

    /// Answer a request, even if Rebecca itself crashes on it.
    fn handle_safely(&self, req: &Request) -> HttpResponse {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.handle(req))).unwrap_or_else(
            |_| {
                let sorry = "<p>The server hit an internal error.</p>";
                HttpResponse::html(500, error_document("Something went wrong", sorry))
            },
        )
    }

    /// While developing, pages reload themselves when a file is saved. This is never sent when
    /// the app is live.
    fn add_live_reload(&self, req: &Request, resp: &mut HttpResponse) {
        let page = resp.content_type.starts_with("text/html") && req.method == "GET";
        // Tests and other direct callers don't come through a socket, and have nothing to reload.
        if !self.dev || !page || resp.body.is_empty() {
            return;
        }
        let nonce = resp.nonce.clone().unwrap_or_else(token);
        let script = format!(
            "<script nonce=\"{nonce}\">(async()=>{{const v=\"{}\";for(;;){{if(document.hidden)await new Promise(r=>document.addEventListener(\"visibilitychange\",r,{{once:true}}));try{{const t=await(await fetch(\"{LIVE}?v=\"+v)).text();if(t!==v)return location.reload()}}catch{{await new Promise(r=>setTimeout(r,700))}}}}}})()</script>",
            self.stamp()
        );
        resp.body.extend_from_slice(script.as_bytes());
        resp.nonce = Some(nonce);
    }

    pub fn handle(&self, req: &Request) -> HttpResponse {
        if self.dev && req.path == LIVE {
            return self.live(req);
        }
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
            let icon = super::ui::favicon_svg(&accent);
            let mut r = HttpResponse::new(200, "image/svg+xml", icon);
            r.headers
                .push(("Cache-Control".into(), "public, max-age=86400".into()));
            return r;
        }
        let (tok, session, is_new) = self.session(req);
        let mut resp = self.dispatch(req, &tok, &session);
        if req.header(LIVE_HEADER) == Some("send") && resp.status == 303 {
            // The script decides whether to go there or to update the page it's on.
            let mut go = HttpResponse::new(200, "text/plain; charset=utf-8", "");
            for (k, v) in resp.headers {
                let k = if k == "Location" {
                    "X-Rebecca-Go".into()
                } else {
                    k
                };
                go.headers.push((k, v));
            }
            resp = go;
        }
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
        let mut r = HttpResponse::new(200, content_type, body);
        r.headers
            .push(("Cache-Control".into(), "public, max-age=3600".into()));
        r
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
                    Value::Record(r) => Some(super::interp::as_form(&r.borrow())),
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
        let quiet = self.quiet || req.is_refresh();
        if !log.is_empty() && !req.is_refresh() {
            eprint!("{}", String::from_utf8_lossy(&log));
        }
        match result {
            Ok(r) => r,
            Err((e, files)) => {
                let error = format_runtime(&e, &files);
                if !quiet {
                    eprintln!("{error}");
                }
                *self.last_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(error);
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
        let version = self.live_version();
        let (mut it, files_src) = match self.interp(log) {
            Ok(x) => x,
            Err(e) => return Err((e, self.files())),
        };
        if req.is_refresh() {
            it.db = Arc::new(self.db.copy());
        }
        let user = session.user.and_then(|id| self.db.get("User", id));
        let flash_in = {
            let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let session = sessions.get_mut(tok).filter(|_| !req.is_refresh());
            session.and_then(|s| s.flash.take())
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
        params.extend(
            form.iter()
                .filter(|(k, _)| !k.starts_with('_'))
                .filter(|(k, _)| !req.query.iter().any(|(q, _)| q == k))
                .cloned(),
        );
        let secure = req.header("X-Forwarded-Proto") == Some("https");
        let host = req.header("Host").unwrap_or("localhost");
        it.web = Some(WebCtx {
            site: format!("http{}://{host}", if secure { "s" } else { "" }),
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
        Ok(self.finish(it, tok, &version))
    }

    fn finish(&self, mut it: Interp, tok: &str, version: &str) -> HttpResponse {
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
            let (description, image) = &it.about;
            // Other sites need the whole address, not only `/public/cake.jpg`.
            let image = if image.starts_with('/') {
                format!("{}{image}", web.site)
            } else {
                image.clone()
            };
            let html = document(&Shell {
                language: &it.config.language,
                description: if description.is_empty() {
                    &it.config.description
                } else {
                    description
                },
                image: &image,
                title: &it.title,
                app_name: &it.config.name,
                accent: &it.config.accent,
                nav: &it.config.nav,
                user: email.as_deref(),
                auth: it.config.auth,
                csrf: &csrf,
                flash: web.flash_in.as_deref(),
                css: &it.look().css,
                look: &it.page_look,
                bare: it.config.bare,
                footer: it.config.footer.as_deref(),
                body: &nodes,
            });
            let mut resp = HttpResponse::html(status, html);
            if super::ui::has_live(&nodes) {
                let nonce = token();
                let script = format!(
                    "<script nonce=\"{nonce}\" data-version=\"{version}\">{LIVE_SCRIPT}</script>"
                );
                resp.body.extend_from_slice(script.as_bytes());
                resp.headers.push((LIVE_HEADER.into(), version.into()));
                resp.nonce = Some(nonce);
            }
            resp
        };
        match web.response.clone() {
            Some(Response::Redirect(to)) => HttpResponse::redirect(&to),
            Some(Response::Json(body)) => HttpResponse::new(web.status, "application/json", body),
            Some(Response::Text(body)) => {
                HttpResponse::new(web.status, "text/plain; charset=utf-8", body)
            }
            Some(Response::NotFound) => {
                it.take_nodes();
                it.page_look = Node::default();
                it.about = Default::default();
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
    for line in trace_lines(&e.trace) {
        s.push_str(&format!("     {line}\n"));
    }
    s
}

/// The calls that led to an error, newest first. A function that called itself a thousand times
/// takes one line.
fn trace_lines(trace: &[(String, crate::span::Span)]) -> Vec<String> {
    const SHOWN: usize = 8;
    let mut calls: Vec<(String, usize)> = Vec::new();
    for (name, span) in trace.iter().rev() {
        let what = match name.as_str() {
            "fn" => "a function".to_string(),
            name => format!("{name}()"),
        };
        let line = format!("in {what}, called from line {}", span.line_one_based());
        match calls.last_mut() {
            Some((last, times)) if *last == line => *times += 1,
            _ => calls.push((line, 1)),
        }
    }
    let more = calls.len().saturating_sub(SHOWN);
    calls.truncate(SHOWN);
    let mut out: Vec<String> = calls
        .into_iter()
        .map(|(line, times)| match times {
            1 => line,
            n => format!("{line} ({n} times)"),
        })
        .collect();
    if more > 0 {
        out.push(format!("and {more} more"));
    }
    out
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
    for line in trace_lines(trace) {
        s.push_str(&format!("<p class=\"small muted\">{}</p>", escape(&line)));
    }
    s.push_str("</div>");
    s
}

fn error_document(title: &str, body_html: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{t}</title><style>{css}</style></head><body><main class=\"wrap\"><h1>{t}</h1>{body_html}</main></body></html>",
        t = escape(title),
        css = stylesheet(&Theme::with_accent("#d6334a"), "")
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
    let live = match &resp.nonce {
        Some(n) => format!(" script-src 'nonce-{n}'; connect-src 'self';"),
        None => String::new(),
    };
    out.push_str(&format!("Content-Security-Policy: default-src 'none';{live} style-src 'unsafe-inline'; img-src 'self' https: data:; form-action 'self'; frame-ancestors 'none'; base-uri 'none'\r\n"));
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
    let (jobs, live) = (app.clone(), app.clone());
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || jobs.run_jobs())?;
    std::thread::spawn(move || live.run_live());
    let active = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        if active.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
            continue;
        }
        let app = app.clone();
        let waiting = active.clone();
        let active = active.clone();
        active.fetch_add(1, Ordering::SeqCst);
        let serve = move || {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
            let request = read_request(&mut stream);
            if let Some((mut stream, req)) = request.and_then(|r| app.wait_for_change(stream, r)) {
                let started = Instant::now();
                let mut resp = app.handle_safely(&req);
                app.add_live_reload(&req, &mut resp);
                write_response(&mut stream, &resp, req.method == "HEAD");
                if app.quiet || req.path == LIVE || req.is_refresh() {
                    active.fetch_sub(1, Ordering::SeqCst);
                    return;
                }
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
        };
        let thread = std::thread::Builder::new().stack_size(STACK).spawn(serve);
        if thread.is_err() {
            // The machine is out of threads, so this visitor is turned away.
            waiting.fetch_sub(1, Ordering::SeqCst);
        }
    }
    Ok(())
}

/// Something different every time the server starts.
fn started() -> &'static str {
    static STARTED: OnceLock<String> = OnceLock::new();
    STARTED.get_or_init(token)
}

/// `90` seconds as `2 minutes`.
fn how_long(seconds: f64) -> String {
    let (n, unit) = match seconds {
        s if s < 90.0 => (s, "second"),
        s if s < 5400.0 => (s / 60.0, "minute"),
        s if s < 129_600.0 => (s / 3600.0, "hour"),
        s => (s / 86_400.0, "day"),
    };
    let n = n.round().max(1.0);
    format!("{n} {unit}{}", if n == 1.0 { "" } else { "s" })
}

/// Makes requests straight to an app, for `test` blocks.
pub struct TestBrowser {
    app: Arc<App>,
    session: String,
}

impl TestBrowser {
    pub fn new(app: Arc<App>) -> Self {
        let session = token();
        app.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                session.clone(),
                Session {
                    user: None,
                    csrf: token(),
                    flash: None,
                    seen: Instant::now(),
                },
            );
        TestBrowser { app, session }
    }

    fn once(&self, method: &str, target: &str, form: &[(String, String)]) -> HttpResponse {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let csrf = self
            .app
            .sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&self.session)
            .map(|s| s.csrf.clone())
            .unwrap_or_default();
        let body = form
            .iter()
            .chain([&("_csrf".to_string(), csrf)])
            .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
            .collect::<Vec<_>>()
            .join("&");
        self.app.handle(&Request {
            method: method.into(),
            path: url_decode(path),
            query: parse_pairs(query),
            headers: vec![("cookie".into(), format!("rb_session={}", self.session))],
            body: body.into_bytes(),
        })
    }
}

impl super::testing::Browser for TestBrowser {
    fn request(&mut self, method: &str, path: &str, form: Vec<(String, String)>) -> Reply {
        let mut path = path.to_string();
        let mut resp = self.once(method, &path, &form);
        for _ in 0..10 {
            let next = resp.headers.iter().find(|(k, _)| k == "Location");
            let Some((_, to)) = next.cloned() else { break };
            resp = self.once("GET", &to, &[]);
            path = to;
        }
        Reply {
            status: resp.status,
            path,
            is_html: resp.content_type.starts_with("text/html"),
            body: String::from_utf8_lossy(&resp.body).into_owned(),
        }
    }

    fn log_in(&mut self, user: u64) {
        self.app.save_login(&self.session, Some(user));
    }
}

/// How one `test` block went.
pub struct TestResult {
    pub name: String,
    pub place: String,
    /// The error, formatted for a terminal.
    pub error: Option<String>,
    pub output: String,
}

/// Run every `test` block whose name contains `only`, each against its own empty database.
pub fn run_tests(root: &Path, only: &str) -> Result<Vec<TestResult>, String> {
    let mut results = Vec::new();
    for i in 0.. {
        let app = Arc::new(App::open_for_tests(root)?);
        let mut out = Vec::new();
        let (name, place, error) = {
            let (mut it, files) = app
                .interp(&mut out)
                .map_err(|e| format_runtime(&e, &app.files()))?;
            let Some((def, file)) = it.tests.get(i).cloned() else {
                break;
            };
            if !def.name.to_lowercase().contains(&only.to_lowercase()) {
                continue;
            }
            it.browser = Some(Box::new(TestBrowser::new(app.clone())));
            let place = format!("{file}:{}", def.span.line_one_based());
            let result = it.run_alone(&def.body, file);
            (
                def.name,
                place,
                result.err().map(|e| format_runtime(&e, &files)),
            )
        };
        results.push(TestResult {
            name,
            place,
            error,
            output: String::from_utf8_lossy(&out).into_owned(),
        });
    }
    Ok(results)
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

    #[test]
    fn pages_describe_themselves() {
        let (app, dir) = app(
            "#define CHILL
             app { name: \"Shop\", description: \"Cakes & more\", language: \"es\" }
             get \"/\" { page \"Hi\" { } }
             get \"/cake\" { page \"Cake\", description: \"A \\\"big\\\" one\", image: \"/public/c.jpg\" { } }",
        );
        let get = |path: &str| {
            let resp = app.handle(&Request {
                method: "GET".into(),
                path: path.into(),
                query: vec![],
                headers: vec![
                    ("Host".into(), "shop.test".into()),
                    ("X-Forwarded-Proto".into(), "https".into()),
                ],
                body: vec![],
            });
            String::from_utf8(resp.body).unwrap()
        };
        let home = get("/");
        assert!(home.contains("<html lang=\"es\">"));
        assert!(home.contains("name=\"description\" content=\"Cakes &amp; more\""));
        assert!(!home.contains("og:image"));
        let cake = get("/cake");
        assert!(cake.contains("name=\"description\" content=\"A &quot;big&quot; one\""));
        assert!(cake.contains("og:image\" content=\"https://shop.test/public/c.jpg\""));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn numbers_from_forms_and_addresses_can_be_added_up() {
        let (app, root) = app(r#"#define CHILL
model Cake { name: text required
 code: text
 price: number }
get "/" { form "/buy" {
  field "qty", type: "number"
  row { field "tip", type: "number" }
  field "zip"
} }
post "/buy" { "{$form.qty + 1}, {$form.tip * 2}, {type($form.zip)}, {$form.keys.join(" ")}" }
get "/page/:n" { "next {$n + 1}, {$query.from + 1}, {type($params.n)}" }
get "/code/:code" { text Cake.find_by("code", $code)?.name ?? "none" }
get "/cheap" { text Cake.where({ price: $query.price }).map(.name).join(" ") }
unless Cake.count {
  Cake.create name: "Lemon", code: "42", price: 3
  Cake.create name: "Plum", code: "007", price: 4
}"#);
        use super::super::testing::Browser as _;
        let mut b = TestBrowser::new(Arc::new(app));
        let mut get = |path: &str| b.request("GET", path, vec![]).body;
        assert!(get("/").contains("name=\"_numbers\" value=\"qty|tip\""));
        let page = get("/page/4?from=9");
        assert!(page.contains("next 5, 10, number"), "{page}");
        assert!(get("/code/42").contains("Lemon"));
        assert!(get("/code/007").contains("Plum"));
        assert!(get("/code/7").contains("none"));
        assert!(get("/cheap?price=4").contains("Plum"));
        let pair = |k: &str, v: &str| (k.to_string(), v.to_string());
        let sent = vec![
            pair("_numbers", "qty|tip"),
            pair("qty", "3"),
            pair("tip", "2.50"),
            pair("zip", "12345"),
        ];
        let page = b.request("POST", "/buy", sent).body;
        assert!(page.contains("4, 5, text, qty tip zip"), "{page}");
        let json = b.app.handle(&Request {
            method: "POST".into(),
            path: "/buy".into(),
            query: vec![],
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: br#"{"qty":3,"tip":2.5,"zip":"12345"}"#.to_vec(),
        });
        let page = String::from_utf8(json.body).unwrap();
        assert!(page.contains("4, 5, text, qty tip zip"), "{page}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn work_repeats_by_the_clock() {
        let every = |code: &str| match &parse(&format!("every {code} {{ }}")).program[0] {
            Stmt::Every(e) => e.clone(),
            other => panic!("{other:?}"),
        };
        // Friday 2 January 1970, a little after ten.
        let now = 86_400.0 + 10.0 * 3600.0 + 125.0;
        for (code, hours) in [
            ("hour", 35.0),
            ("2 hours", 36.0),
            ("day", 48.0),
            ("day at \"9:30\"", 57.5),
            ("day at \"11:00\"", 35.0),
            ("week", 96.0),
            ("week at \"9:00\"", 105.0),
        ] {
            assert_eq!(every(code).next(now), hours * 3600.0, "{code}");
        }
        let ten = every("10 seconds");
        assert_eq!(ten.next(120.0), 130.0, "never right away again");
    }

    #[test]
    fn work_runs_by_itself_and_survives_mistakes() {
        let (app, dir) = app("#define CHILL
             model Tick { n: number }
             every 1 minute { Tick.create n: Tick.count + 1 }
             every 1 minute { nope() }");
        app.run_job(0);
        app.run_job(1);
        app.run_job(0);
        assert_eq!(app.db().all("Tick").len(), 2);
        std::fs::remove_dir_all(dir).unwrap();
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
        assert!(del_body.contains("\"deleted\":1"), "{del_body}");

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

    const SHOP: &str = r#"#define CHILL
auth
model Tag { name: text required }
model Item {
  name: text required
  size: choice("small", "big") = "small"
  sold: bool
  price: number
  owner: User
}
resource Item
resource Tag
"#;

    fn sign_up(b: &mut Browser, email: &str) {
        let r = b.post(
            "/signup",
            &format!("name=Someone&email={email}&password=long-enough"),
        );
        assert_eq!(r.status, 303, "{}", String::from_utf8_lossy(&r.body));
    }

    #[test]
    fn a_resource_has_every_page_and_keeps_other_people_out() {
        let (app, dir) = app(SHOP);
        let new = || Browser {
            app: &app,
            cookie: None,
        };
        let mut guest = new();
        assert!(guest.html("/items").contains("Nothing here yet."));
        assert_eq!(guest.req("GET", "/items/new", "").status, 303);

        let mut ada = new();
        sign_up(&mut ada, "ada@example.com");
        // Someone else's id in the form is ignored: a new item belongs to whoever adds it.
        let token = ada.csrf("/items/new");
        let r = ada.req(
            "POST",
            "/items",
            &format!("_csrf={token}&name=Lamp&size=big&sold=true&price=4.5&owner=99"),
        );
        assert_eq!(
            location(&r),
            "/items/1",
            "{}",
            String::from_utf8_lossy(&r.body)
        );
        let page = ada.html("/items/1");
        for want in ["Lamp", "big", "Sold", "$4.50", "/items/1/edit"] {
            assert!(page.contains(want), "no {want} in {page}");
        }

        // The edit form remembers every kind of field, and a cleared checkbox is saved.
        let form = ada.html("/items/1/edit");
        assert!(form.contains("checked"), "{form}");
        assert!(form.contains("value=\"big\" selected"), "{form}");
        let token = ada.csrf("/items/1/edit");
        let r = ada.req(
            "POST",
            "/items/1",
            &format!("_csrf={token}&name=Lamp&size=small&sold=&price=4.5"),
        );
        assert_eq!(location(&r), "/items/1");
        assert!(!ada.html("/items/1").contains("Sold"));

        // A choice that isn't on the list is an error on the form.
        let r = ada.req(
            "POST",
            "/items/1",
            &format!("_csrf={token}&name=Lamp&size=huge"),
        );
        assert_eq!(r.status, 422);

        // Everyone can look, but only the owner can change it.
        let mut bob = new();
        sign_up(&mut bob, "bob@example.com");
        assert!(bob.html("/items/1").contains("Lamp"));
        assert!(!bob.html("/items/1").contains("/items/1/edit"));
        assert_eq!(bob.req("GET", "/items/1/edit", "").status, 404);
        let token = bob.csrf("/items/new");
        for path in ["/items/1", "/items/1/delete"] {
            let r = bob.req("POST", path, &format!("_csrf={token}&name=Mine"));
            assert_eq!(r.status, 404, "{path}");
        }
        assert!(bob.html("/items/1").contains("Lamp"));

        // Without a form token, nothing happens either.
        assert_eq!(ada.req("POST", "/items/1/delete", "").status, 403);
        let token = ada.csrf("/items/1");
        let r = ada.req("POST", "/items/1/delete", &format!("_csrf={token}"));
        assert_eq!(location(&r), "/items");
        assert_eq!(ada.req("GET", "/items/1", "").status, 404);

        // A model that belongs to nobody has pages too, and they're all in the top bar.
        assert!(ada.html("/tags/new").contains("name=\"name\""));
        assert!(ada.html("/").contains("href=\"/tags\"") || ada.html("/tags").contains("/tags"));
        std::fs::remove_dir_all(dir).ok();
    }

    /// Everything the server sends back over a real connection.
    fn over_the_wire(app: App, path: &str) -> String {
        let (listener, port) = bind_available("127.0.0.1", 0, false).unwrap();
        let app = Arc::new(app);
        std::thread::spawn(move || serve_listener(app, listener));
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn only_a_development_server_sends_a_script() {
        let src = "#define CHILL\nget \"/\" { page \"Hi\" { \"Hello\" } }\n";
        let (dev, dir) = app(src);
        let page = over_the_wire(dev, "/");
        assert!(page.contains("<script nonce="), "{page}");
        assert!(page.contains("script-src 'nonce-"), "{page}");

        let live = over_the_wire(App::open(&dir, false).unwrap(), "/");
        assert!(live.contains("Hello"));
        assert!(!live.contains("script"), "{live}");
        let poll = over_the_wire(App::open(&dir, false).unwrap(), LIVE);
        assert!(poll.starts_with("HTTP/1.1 404"), "{poll}");
        // A page that already knows an older version is told right away.
        let poll = over_the_wire(App::open(&dir, true).unwrap(), &format!("{LIVE}?v=old"));
        assert!(poll.starts_with("HTTP/1.1 200"), "{poll}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn live_blocks_update_when_something_changes() {
        let (app, dir) = app("#define CHILL
model Note { text: text }
get \"/\" { page \"Notes\" { live { text \"{Note.count} notes\" } } }
get \"/plain\" { page \"Plain\" { text \"{Note.count} notes\" } }
get \"/greedy\" {
  Note.create text: \"seen\"
  print \"looked\"
  page \"Greedy\" { live { text \"{Note.count} notes\" } }
}
post \"/add\" { Note.create $form; redirect \"/\", \"Added.\" }");
        let app = Arc::new(app);
        let (listener, port) = bind_available("127.0.0.1", 0, false).unwrap();
        let server = app.clone();
        std::thread::spawn(move || serve_listener(server, listener));
        let ask = |path: &str, more: &str| {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(stream, "GET {path} HTTP/1.1\r\nHost: x\r\n{more}\r\n").unwrap();
            stream
        };
        let read = |mut stream: TcpStream| {
            let mut out = String::new();
            stream.read_to_string(&mut out).unwrap();
            out
        };
        let version = |page: &str| {
            let (_, rest) = page.split_once("X-Rebecca-Live: ").expect("a live page");
            rest.lines().next().unwrap().to_string()
        };

        let page = read(ask("/", ""));
        assert!(
            page.contains("0 notes")
                && page.contains(&format!("data-version=\"{}\"", version(&page)))
        );
        assert!(!read(ask("/plain", "")).contains("X-Rebecca-Live"));

        // It waits until something is saved.
        let have = |page: &str| format!("X-Rebecca-Live: {}\r\n", version(page));
        let waiting = ask("/", &have(&page));
        while app.waiting.lock().unwrap().is_empty() {
            std::thread::sleep(Duration::from_millis(5));
        }
        app.db.insert("Note", vec![], &[]).unwrap();
        let fresh = read(waiting);
        assert!(fresh.contains("1 notes"), "{fresh}");
        assert_ne!(version(&fresh), version(&page));
        // An old version gets its answer right away.
        assert!(read(ask("/", &have(&page))).contains("1 notes"));

        // Looking again saves nothing, whatever the page does when it's opened.
        let greedy = read(ask("/greedy", ""));
        assert_eq!(app.db.count("Note"), 2);
        assert!(read(ask("/greedy", "X-Rebecca-Live: old\r\n")).contains("3 notes"));
        assert_eq!(app.db.count("Note"), 2);
        drop(greedy);

        // Someone who closes the page gives up their place.
        let page = read(ask("/", ""));
        drop(ask("/", &have(&page)));
        let started = Instant::now();
        while !app.waiting.lock().unwrap().is_empty() || started.elapsed().as_millis() < 100 {
            assert!(started.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn forms_on_live_pages_hear_where_to_go() {
        let (app, dir) = app("#define CHILL
get \"/\" { page \"Home\" { live { \"Hi\" } } }
post \"/add\" { redirect \"/\", \"Added.\" }");
        let b = TestBrowser::new(Arc::new(app));
        let csrf = b.app.sessions.lock().unwrap()[&b.session].csrf.clone();
        let req = |method: &str, path: &str, live: &str| Request {
            method: method.into(),
            path: path.into(),
            query: vec![],
            headers: vec![
                ("cookie".into(), format!("rb_session={}", b.session)),
                (LIVE_HEADER.into(), live.into()),
            ],
            body: format!("_csrf={csrf}").into_bytes(),
        };
        let sent = b.app.handle(&req("POST", "/add", "send"));
        assert_eq!(sent.status, 200);
        assert!(sent.headers.contains(&("X-Rebecca-Go".into(), "/".into())));
        // A look at what's new leaves the message for the page itself.
        let text = |r: HttpResponse| String::from_utf8(r.body).unwrap();
        assert!(!text(b.app.handle(&req("GET", "/", "old"))).contains("Added."));
        assert!(text(b.once("GET", "/", &[])).contains("Added."));
        assert!(!text(b.once("GET", "/", &[])).contains("Added."));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn imported_files_reload_and_show_their_source() {
        let (_, dir) = app("#define CHILL\nget \"/\" { \"Nothing yet\" }\n");
        std::fs::create_dir_all(dir.join("parts")).unwrap();
        let part = dir.join("parts/greeting.rebecca");
        std::fs::write(&part, "#define CHILL\nfn greeting() { \"Hello\" }\n").unwrap();
        std::fs::write(
            dir.join("app.rebecca"),
            "#define CHILL\nimport \"parts/greeting.rebecca\"\nget \"/\" { text greeting() }\n",
        )
        .unwrap();
        let app = App::open(&dir, true).unwrap_or_else(|e| panic!("{e}"));
        let mut b = Browser {
            app: &app,
            cookie: None,
        };
        assert!(b.html("/").contains("Hello"));

        let before = app.stamp();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&part, "#define CHILL\nfn greeting() {\n  1 / 0\n}\n").unwrap();
        assert_ne!(app.stamp(), before);
        let page = b.html("/");
        assert!(page.contains("parts/greeting.rebecca"), "{page}");
        assert!(page.contains("1 / 0"), "{page}");

        // A typo in there is shown the same way as in any other file.
        std::fs::write(&part, "#define CHILL\nfn greeting( {\n").unwrap();
        assert_eq!(b.req("GET", "/", "").status, 500);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn test_blocks_run_against_an_empty_app_each() {
        let (app, dir) = app(r#"#define CHILL
auth
model Post { title: text required }
get "/" { page "Posts" { for $p in Post.all() { text $p.title }
  if logged_in() { text "Welcome {current_user().email}" } } }
post "/posts" { Post.create($form)
  redirect "/", "Saved." }
test "adds a post" {
  $page = send "/posts", { title: "First" }
  expect $page.path == "/"
  expect "First" in $page.text
  expect "Saved." in $page.text
  expect Post.count == 1
}
test "starts empty" { expect Post.count == 0 }
test "logs in" {
  log_in(User.create({ email: "a@b.co", password: "long-enough" }))
  expect "Welcome a@b.co" in visit("/").text
}
test "fails on purpose" { expect visit("/nowhere").status == 200 }
"#);
        // Real data is never touched.
        app.db().insert("Post", vec![], &[]).unwrap();
        let all = run_tests(&dir, "").unwrap();
        let failed: Vec<_> = all.iter().filter(|r| r.error.is_some()).collect();
        assert_eq!(all.len(), 4);
        assert_eq!(failed.len(), 1, "{:?}", failed[0].error);
        assert_eq!(failed[0].name, "fails on purpose");
        let why = failed[0].error.as_deref().unwrap();
        assert!(why.contains("404"), "{why}");
        assert_eq!(run_tests(&dir, "EMPTY").unwrap().len(), 1);
        assert_eq!(app.db().tables(), vec![("Post".to_string(), 1)]);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn elements_become_safe_html() {
        let (app, dir) = app(r#"#define CHILL
style card.fancy { bold }
fn panel($title) { card.fancy { heading $title
  children } }
get "/" {
  page "All" {
    panel "<b>" { "inside" }
    columns 3 { text "one" }
    card padding: 20 { text "roomy" }
    button "Like", post: "/like?a=1&b=2"
    popup "More" { text "hidden" }
    link "/there" { text "a whole block" }
    link "bad", to: "javascript:alert(1)"
    details "Why?" { "Because" }
    form "/find", method: "get" { field "q" }
  }
}
"#);
        let mut b = Browser {
            app: &app,
            cookie: None,
        };
        let html = b.html("/");
        for want in [
            "&lt;b&gt;",
            "inside",
            "padding:20px",
            "action=\"/like?a=1&amp;b=2\"",
            "popover",
            "href=\"/there\"",
            "<details",
            "method=\"get\"",
        ] {
            assert!(html.contains(want), "no {want} in {html}");
        }
        assert!(!html.contains("javascript:"), "{html}");
        // A form that only looks something up doesn't put the secret token in the address.
        let find = html.split("action=\"/find\"").nth(1).unwrap();
        assert!(!find.split("</form>").next().unwrap().contains("_csrf"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn every_theme_makes_a_page() {
        for p in super::super::style::theme::PRESETS {
            let (app, dir) = app(&format!(
                "#define CHILL\ntheme {}\nget \"/\" {{ page \"Hi\" {{ card \"Hello\" }} }}\n",
                p.name
            ));
            let mut b = Browser {
                app: &app,
                cookie: None,
            };
            assert!(b.html("/").contains("Hello"), "{}", p.name);
            std::fs::remove_dir_all(dir).ok();
        }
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
