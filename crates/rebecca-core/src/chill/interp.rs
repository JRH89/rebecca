//! Tree-walking interpreter for chill-mode Rebecca.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use super::ast::*;
use super::chart::Wish;
use super::db::{now_secs, row_get, Data, Db, Row, WriteError};
use super::looks::Looks;
use super::testing::{ends_with_text, Browser};
use super::ui::Node;
use super::value::{
    format_num, from_json, to_json, typed, typed_exactly, Closure, Env, Record, Value,
};
use crate::span::Span;

const MAX_STEPS: u64 = 50_000_000;
const MAX_DEPTH: usize = 400;

#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeError {
    pub message: String,
    pub hint: Option<String>,
    pub span: Span,
    pub file: Rc<str>,
    /// Function calls that led here, innermost last.
    pub trace: Vec<(String, Span)>,
}

/// Why execution stopped early: an error, or a handler that already decided its response.
#[derive(Debug)]
pub enum Unwind {
    Error(RuntimeError),
    Halt,
}

impl From<RuntimeError> for Unwind {
    fn from(e: RuntimeError) -> Self {
        Unwind::Error(e)
    }
}

pub(super) type R<T> = Result<T, Unwind>;

/// `name: value` in a call.
type Named = (String, Value, Span);

enum Flow {
    Normal,
    /// The value of the last expression in a function or `match` choice.
    Value(Value),
    Return(Value),
    Break,
    Continue,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Response {
    Redirect(String),
    Json(String),
    Text(String),
    NotFound,
}

/// A file uploaded via `multipart/form-data`.
#[derive(Debug, Clone)]
pub struct UploadedFile {
    pub field: String,
    pub filename: String,
    pub content_type: String,
    pub data: Vec<u8>,
}

/// Everything a route handler can see about the current request.
#[derive(Default)]
pub struct WebCtx {
    /// Where the site is, like `https://example.com`.
    pub site: String,
    pub method: String,
    pub path: String,
    pub params: Vec<(String, String)>,
    pub form: Vec<(String, String)>,
    pub query: Vec<(String, String)>,
    pub files: Vec<UploadedFile>,
    pub upload_dir: Option<std::path::PathBuf>,
    pub user: Option<Row>,
    pub csrf: String,
    pub flash_in: Option<String>,
    pub flash_out: Option<String>,
    pub response: Option<Response>,
    pub status: u16,
    /// `Some(Some(id))` to log a user in, `Some(None)` to log out.
    pub login: Option<Option<u64>>,
}

#[derive(Debug, Clone, Default)]
pub struct AppConfig {
    pub name: String,
    pub accent: String,
    pub nav: Vec<(String, String)>,
    pub auth: bool,
    /// `app { nav: false }` hides the top bar.
    pub bare: bool,
    /// `app { footer: "..." }`. Empty means no footer.
    pub footer: Option<String>,
    /// What search results say about pages that don't describe themselves.
    pub description: String,
    /// The language that pages are written in, like `es`.
    pub language: String,
}

pub struct RouteEntry {
    pub def: RouteDef,
    pub file: Rc<str>,
}

/// Environments that closures hold on to. A closure stored in the environment it captured is a
/// reference cycle, so they're emptied when the interpreter goes away.
#[derive(Default)]
struct Captured(Vec<Weak<Env>>, usize);

impl Captured {
    fn add(&mut self, env: &Rc<Env>) {
        if self.0.last().is_some_and(|w| w.as_ptr() == Rc::as_ptr(env)) {
            return;
        }
        if self.0.len() > self.1.max(1024) {
            self.0.retain(|w| w.strong_count() > 0);
            self.1 = self.0.len() * 2;
        }
        self.0.push(Rc::downgrade(env));
    }
}

impl Drop for Captured {
    fn drop(&mut self) {
        for env in self.0.iter().filter_map(Weak::upgrade) {
            let vars = std::mem::take(&mut *env.vars.borrow_mut());
            drop(vars);
        }
    }
}

pub struct Interp<'o> {
    pub globals: HashMap<String, Value>,
    pub models: HashMap<String, ModelDef>,
    pub routes: Vec<RouteEntry>,
    pub tests: Vec<(TestDef, Rc<str>)>,
    /// Work to do again and again, and the file it's in.
    pub jobs: Vec<(EveryDef, Rc<str>)>,
    pub config: AppConfig,
    pub looks: Looks,
    top: Rc<Env>,
    env: Rc<Env>,
    captured: Captured,
    out: &'o mut dyn Write,
    ui: Vec<Vec<Node>>,
    /// How many element blocks we're inside. A string on its own line is a paragraph there.
    in_page: usize,
    /// What the callers of the current functions passed in their `{ ... }`, innermost last.
    children: Vec<Vec<Node>>,
    popups: usize,
    /// The record that the form being built is about, for filling in its fields.
    filling: Value,
    /// `$form`, `$query`, `$params` and `$files`, which functions can use too.
    request: Vec<(&'static str, Value)>,
    pub title: String,
    /// What a page is about, for search results and shared links, and a picture for them.
    pub about: (String, String),
    /// Classes and styles for the whole page, from `page.landing "Hi" { ... }`.
    pub page_look: Node,
    pub browser: Option<Box<dyn Browser>>,
    pub web: Option<WebCtx>,
    pub db: Arc<Db>,
    pub dev: bool,
    /// When serving, top-level code other than declarations runs once at startup, not per request.
    pub declarations_only: bool,
    pub file: Rc<str>,
    /// The app's folder, which file names are relative to.
    pub root: PathBuf,
    imported: HashSet<PathBuf>,
    resources: Vec<(String, Span, Rc<str>)>,
    trace: Vec<(String, Span)>,
    steps: u64,
}

pub const ACCENTS: &[(&str, &str)] = &[
    ("purple", "#7c3aed"),
    ("blue", "#2563eb"),
    ("ocean", "#0e7490"),
    ("green", "#15803d"),
    ("orange", "#ea580c"),
    ("pink", "#db2777"),
    ("red", "#dc2626"),
    ("ink", "#27272a"),
];

/// Element builders: calling one adds an element to the page being built.
pub const UI_BUILTINS: &[&str] = &[
    "page",
    "heading",
    "subheading",
    "text",
    "muted",
    "small",
    "strong",
    "code",
    "quote",
    "card",
    "grid",
    "columns",
    "row",
    "stack",
    "center",
    "narrow",
    "live",
    "box",
    "list",
    "item",
    "badge",
    "empty",
    "spacer",
    "divider",
    "section",
    "hero",
    "alert",
    "details",
    "popup",
    "stat",
    "avatar",
    "link",
    "button",
    "image",
    "table",
    "form",
    "field",
    "textarea",
    "checkbox",
    "select",
    "submit",
    "pagination",
    "progress",
    "chart",
    "markdown",
    "children",
];

/// Values that elements also take by name, and their position: `link "Home", to: "/"`. Any other
/// name is a style, like `card padding: 20`.
pub const OPTIONS: &[(&str, &[(&str, usize)])] = &[
    ("page", &[("description", 1), ("image", 2)]),
    ("link", &[("to", 1), ("href", 1)]),
    ("button", &[("to", 1), ("href", 1), ("tone", 2)]),
    ("submit", &[("tone", 1)]),
    ("popup", &[("tone", 1)]),
    ("image", &[("src", 0), ("alt", 1)]),
    ("badge", &[("tone", 1)]),
    ("alert", &[("tone", 1)]),
    ("section", &[("id", 1)]),
    ("hero", &[("subtitle", 1)]),
    ("stat", &[("value", 1)]),
    ("details", &[("open", 1)]),
    ("progress", &[("max", 1), ("label", 2)]),
    (
        "field",
        &[
            ("label", 1),
            ("type", 2),
            ("value", 3),
            ("placeholder", 4),
            ("required", 5),
        ],
    ),
    (
        "textarea",
        &[
            ("label", 1),
            ("value", 2),
            ("placeholder", 4),
            ("required", 5),
        ],
    ),
    ("checkbox", &[("label", 1), ("value", 2)]),
    ("select", &[("label", 1), ("options", 2), ("value", 3)]),
    ("table", &[("show", 1)]),
    (
        "chart",
        &[
            ("title", 1),
            ("type", 2),
            ("x", 3),
            ("y", 4),
            ("count", 5),
            ("unit", 6),
        ],
    ),
    ("form", &[("to", 1), ("record", 2), ("method", 3)]),
];

/// The hidden part of a form that says which of its fields are for numbers.
pub(super) const NUMBERS: &str = "_numbers";

/// A record the way a form sends it: all text, with a note of what the numbers were.
pub(super) fn as_form(record: &Record) -> Vec<(String, String)> {
    let numbers = record.fields.iter().filter(|(_, v)| v.as_num().is_some());
    let names: Vec<&str> = numbers.map(|(k, _)| k.as_str()).collect();
    let fields = record.fields.iter();
    fields
        .map(|(k, v)| (k.clone(), v.display()))
        .chain([(NUMBERS.to_string(), names.join("|"))])
        .collect()
}

/// What other languages call things, for people whose fingers type `println`.
const OTHER_NAMES: &[(&str, &str)] = &[
    ("println", "print"),
    ("puts", "print"),
    ("echo", "print"),
    ("printf", "print"),
    ("log", "print"),
    ("input", "ask"),
    ("prompt", "ask"),
    ("gets", "ask"),
    ("sleep", "wait"),
    ("length", "len"),
    ("size", "len"),
    ("print_r", "print"),
    ("var_dump", "debug"),
    ("dd", "debug"),
    ("inspect", "debug"),
    ("add", "push"),
    ("concat", "join"),
    ("implode", "join"),
    ("explode", "split"),
    ("ltrim", "trim"),
    ("rtrim", "trim"),
    ("trimEnd", "trim"),
    ("trimStart", "trim"),
    ("ucfirst", "capitalize"),
    ("ucwords", "title_case"),
    ("titleize", "title_case"),
    ("count_of", "count"),
    ("strlen", "len"),
    ("has_key", "has"),
    ("hasOwnProperty", "has"),
    ("unshift", "insert"),
    ("prepend", "insert"),
    ("splice", "remove"),
    ("mean", "avg"),
    ("average", "avg"),
    ("total", "sum"),
    ("maximum", "max"),
    ("minimum", "min"),
    ("randint", "random"),
    ("randrange", "random"),
    ("ceiling", "ceil"),
    ("absolute", "abs"),
    ("square_root", "sqrt"),
    ("power", "pow"),
    ("today", "date"),
    ("strftime", "date"),
    ("time", "now"),
    ("timestamp", "now"),
    ("append", "push"),
    ("toUpperCase", "upper"),
    ("upcase", "upper"),
    ("uppercase", "upper"),
    ("toLowerCase", "lower"),
    ("downcase", "lower"),
    ("lowercase", "lower"),
    ("strip", "trim"),
    ("includes", "contains"),
    ("include", "contains"),
    ("indexOf", "index_of"),
    ("startsWith", "starts_with"),
    ("startswith", "starts_with"),
    ("endsWith", "ends_with"),
    ("endswith", "ends_with"),
    ("replaceAll", "replace"),
    ("substring", "slice"),
    ("substr", "slice"),
    ("forEach", "each"),
    ("findIndex", "find_index"),
    ("collect", "map"),
    ("select", "filter"),
    ("fold", "reduce"),
    ("inject", "reduce"),
    ("every", "all"),
    ("some", "any"),
    ("sorted", "sort"),
    ("sortBy", "sort_by"),
    ("groupBy", "group_by"),
    ("reversed", "reverse"),
    ("uniq", "unique"),
    ("parseInt", "int"),
    ("parseFloat", "num"),
    ("float", "num"),
    ("Number", "num"),
    ("String", "str"),
    ("toString", "str"),
    ("to_s", "str"),
    ("to_i", "int"),
    ("rand", "random"),
    ("choice", "pick"),
    ("sample", "pick"),
    ("typeof", "type"),
    ("json_encode", "json"),
    ("json_decode", "parse_json"),
    ("h1", "heading"),
    ("h2", "subheading"),
    ("h3", "subheading"),
    ("title", "heading"),
    ("p", "text"),
    ("paragraph", "text"),
    ("div", "box"),
    ("span", "text"),
    ("a", "link"),
    ("img", "image"),
    ("ul", "list"),
    ("li", "item"),
    ("hr", "divider"),
    ("br", "spacer"),
    ("header", "hero"),
    ("modal", "popup"),
    ("dialog", "popup"),
    ("accordion", "details"),
    ("dropdown", "select"),
];

pub const BUILTINS: &[&str] = &[
    "print",
    "debug",
    "len",
    "upper",
    "lower",
    "trim",
    "split",
    "join",
    "contains",
    "replace",
    "starts_with",
    "ends_with",
    "slice",
    "str",
    "num",
    "int",
    "round",
    "floor",
    "ceil",
    "abs",
    "min",
    "max",
    "sum",
    "avg",
    "range",
    "keys",
    "values",
    "has",
    "push",
    "pop",
    "sort",
    "sort_by",
    "reverse",
    "unique",
    "first",
    "last",
    "map",
    "filter",
    "reject",
    "find",
    "find_index",
    "index_of",
    "count",
    "any",
    "all",
    "each",
    "reduce",
    "group_by",
    "min_by",
    "max_by",
    "take",
    "skip",
    "chunk",
    "zip",
    "flatten",
    "compact",
    "shuffle",
    "insert",
    "remove",
    "merge",
    "capitalize",
    "title_case",
    "words",
    "lines",
    "repeat",
    "sqrt",
    "pow",
    "clamp",
    "percent",
    "type",
    "json",
    "parse_json",
    "ask",
    "wait",
    "now",
    "date",
    "ago",
    "random",
    "pick",
    "token",
    "slug",
    "truncate",
    "plural",
    "money",
    "env",
    "read_file",
    "write_file",
    "file_exists",
    "app",
    "nav",
    "auth",
    "current_user",
    "logged_in",
    "require_login",
    "redirect",
    "flash",
    "status",
    "not_found",
    "params",
    "save_upload",
    "visit",
    "send",
    "log_in",
    "IO_PrintLineEx",
    "str_len",
    "arrayLength",
    "str_char_at",
];

pub fn is_builtin(name: &str) -> bool {
    BUILTINS.contains(&name) || UI_BUILTINS.contains(&name)
}

/// Edit distance, for "did you mean" suggestions.
pub fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push(
                (prev[j] + usize::from(ca != *cb))
                    .min(prev[j + 1] + 1)
                    .min(cur[j] + 1),
            );
        }
        prev = cur;
    }
    prev[b.len()]
}

pub fn closest<'a>(name: &str, options: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    options
        .into_iter()
        .map(|o| (distance(name, o), o))
        .filter(|(d, o)| *d <= 2.max(name.len() / 3) && *d < o.len())
        .min_by_key(|(d, _)| *d)
        .map(|(_, o)| o)
}

impl<'o> Interp<'o> {
    pub fn new(out: &'o mut dyn Write, db: Arc<Db>) -> Self {
        let top = Rc::new(Env::default());
        Interp {
            globals: HashMap::new(),
            models: HashMap::new(),
            routes: Vec::new(),
            tests: Vec::new(),
            jobs: Vec::new(),
            config: AppConfig {
                name: "My Rebecca App".into(),
                accent: ACCENTS[0].1.into(),
                ..Default::default()
            },
            looks: Looks::default(),
            env: top.clone(),
            top,
            captured: Captured::default(),
            out,
            ui: vec![Vec::new()],
            in_page: 0,
            children: Vec::new(),
            popups: 0,
            filling: Value::Null,
            request: Vec::new(),
            title: String::new(),
            about: Default::default(),
            page_look: Node::default(),
            browser: None,
            web: None,
            db,
            dev: true,
            declarations_only: false,
            file: Rc::from("app.rebecca"),
            root: PathBuf::new(),
            imported: HashSet::new(),
            resources: Vec::new(),
            trace: Vec::new(),
            steps: 0,
        }
    }

    pub fn take_nodes(&mut self) -> Vec<Node> {
        std::mem::take(&mut self.ui[0])
    }

    pub fn restore_nodes(&mut self, nodes: Vec<Node>) {
        self.ui[0] = nodes;
    }

    /// Call a model method from Rust (the built-in auth pages use this).
    pub fn model_call(
        &mut self,
        model: &str,
        method: &str,
        args: Vec<Value>,
        span: Span,
    ) -> Result<Value, RuntimeError> {
        match self.model_method(model, method, args, span) {
            Ok(v) => Ok(v),
            Err(Unwind::Error(e)) => Err(e),
            Err(Unwind::Halt) => Ok(Value::Null),
        }
    }

    pub(super) fn err(
        &self,
        span: Span,
        message: impl Into<String>,
        hint: Option<String>,
    ) -> Unwind {
        Unwind::Error(RuntimeError {
            message: message.into(),
            hint,
            span,
            file: self.file.clone(),
            trace: self.trace.clone(),
        })
    }

    /// Run a whole file's top level: declarations register themselves, everything else runs.
    pub fn run_file(&mut self, file: &str, program: &Block) -> Result<(), RuntimeError> {
        self.file = Rc::from(file);
        // A file that another one already imported doesn't run twice.
        if let Ok(path) = std::fs::canonicalize(self.root.join(file)) {
            if !self.imported.insert(path) {
                return Ok(());
            }
        }
        match self.run_top_level(program) {
            Ok(()) | Err(Unwind::Halt) => Ok(()),
            Err(Unwind::Error(e)) => Err(e),
        }
    }

    /// Run what someone typed at a prompt, and give back its value, if it has one.
    pub fn run_line(&mut self, name: &str, program: &Block) -> Result<Option<Value>, RuntimeError> {
        self.file = Rc::from(name);
        self.steps = 0;
        match self.exec_tail(program) {
            Ok(Flow::Value(Value::Null)) => Ok(None),
            Ok(Flow::Value(v)) => Ok(Some(v)),
            Ok(_) | Err(Unwind::Halt) => Ok(None),
            Err(Unwind::Error(e)) => Err(e),
        }
    }

    fn run_top_level(&mut self, program: &Block) -> R<()> {
        for stmt in program {
            if !self.declarations_only || stmt.is_declaration() {
                self.exec(stmt)?;
            }
        }
        Ok(())
    }

    /// After every file is loaded: the built-in User model, `resource` pages and styles, which all
    /// depend on declarations that can be anywhere in the app.
    pub fn finish_setup(&mut self) -> Result<(), RuntimeError> {
        if self.config.auth {
            self.add_user_model();
        }
        let result = self.add_resources().and_then(|()| self.compile_styles());
        match result {
            Err(Unwind::Error(e)) => Err(e),
            _ => Ok(()),
        }
    }

    fn add_resources(&mut self) -> R<()> {
        for (name, span, file) in std::mem::take(&mut self.resources) {
            self.file = file;
            let Some(model) = self.models.get(&name) else {
                let hint = closest(&name, self.models.keys().map(String::as_str))
                    .map(|c| format!("Did you mean `{c}`?"))
                    .or_else(|| {
                        Some(format!(
                            "Add one: `model {name} {{ title: text required }}`."
                        ))
                    });
                return Err(self.err(span, format!("There's no model called `{name}`."), hint));
            };
            let source = super::resource::code(model, self.config.auth);
            let (path, label) = super::resource::path_and_label(&name);
            if !self.config.nav.iter().any(|(_, href)| *href == path) {
                self.config.nav.push((label, path));
            }
            // These go after the app's own routes, which can replace any of them.
            self.file = Rc::from(format!("resource {name}"));
            self.run_top_level(&super::parser::parse(&source).program)?;
        }
        Ok(())
    }

    fn add_user_model(&mut self) {
        let span = Span::new(0, 0, 1);
        let user = self
            .models
            .entry("User".into())
            .or_insert_with(|| ModelDef {
                name: "User".into(),
                fields: vec![],
                span,
            });
        for (at, (name, ty)) in [("email", "email"), ("password", "password")]
            .into_iter()
            .enumerate()
        {
            if !user.fields.iter().any(|f| f.name == name) {
                user.fields.insert(
                    at.min(user.fields.len()),
                    FieldDef {
                        name: name.into(),
                        ty: ty.into(),
                        required: true,
                        unique: name == "email",
                        choices: vec![],
                        default: None,
                        span,
                    },
                );
            }
        }
        if let Some(f) = user.fields.iter_mut().find(|f| f.name == "email") {
            f.unique = true;
            f.required = true;
        }
        self.globals
            .insert("User".into(), Value::Model(Rc::from("User")));
    }

    /// Run a route's handler with the path's `:params` bound as variables.
    pub fn run_route(
        &mut self,
        route: &RouteDef,
        file: Rc<str>,
        path_params: &[(String, String)],
    ) -> Result<(), RuntimeError> {
        self.file = file;
        self.env = Rc::new(Env::default());
        for (k, v) in path_params {
            self.set_var(k, typed_exactly(v));
        }
        if let Some(web) = &self.web {
            // When a name is sent twice, the last one counts. Checkboxes rely on it.
            let pairs = |list: &[(String, String)], value: &dyn Fn(&str, &str) -> Value| {
                let mut r = Record::default();
                for (k, v) in list.iter().filter(|(k, _)| k != NUMBERS) {
                    r.set(k, value(k, v));
                }
                Value::Record(Rc::new(RefCell::new(r)))
            };
            // Forms say which of their fields are for numbers.
            let numbers: Vec<&str> = web
                .form
                .iter()
                .filter(|(k, _)| k == NUMBERS)
                .flat_map(|(_, v)| v.split('|'))
                .collect();
            let form = pairs(&web.form, &|k, v| {
                if numbers.contains(&k) {
                    typed(v)
                } else {
                    Value::str(v)
                }
            });
            let query = pairs(&web.query, &|_, v| typed_exactly(v));
            let everything = [web.params.as_slice(), path_params].concat();
            let params = pairs(&everything, &|_, v| typed_exactly(v));
            let files = Value::record(
                web.files
                    .iter()
                    .map(|f| {
                        (
                            f.field.clone(),
                            Value::record(vec![
                                ("name".into(), Value::str(&f.filename)),
                                ("content_type".into(), Value::str(&f.content_type)),
                                ("size".into(), Value::Num(f.data.len() as f64)),
                                ("_field".into(), Value::str(&f.field)),
                            ]),
                        )
                    })
                    .collect(),
            );
            self.request = vec![
                ("form", form),
                ("query", query),
                ("params", params),
                ("files", files),
            ];
        }
        self.in_page = 1;
        let result = self.exec_block(&route.body);
        self.in_page = 0;
        match result {
            Ok(_) | Err(Unwind::Halt) => Ok(()),
            Err(Unwind::Error(e)) => Err(e),
        }
    }

    /// Give a variable a value from outside.
    pub fn set(&mut self, name: &str, value: Value) {
        self.set_var(name, value);
    }

    /// Run a `test` or `every` block with its own variables.
    pub fn run_alone(&mut self, body: &Block, file: Rc<str>) -> Result<(), RuntimeError> {
        self.file = file;
        self.env = Rc::new(Env::default());
        match self.exec_block(body) {
            Ok(_) | Err(Unwind::Halt) => Ok(()),
            Err(Unwind::Error(e)) => Err(e),
        }
    }

    fn tick(&mut self, span: Span) -> R<()> {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            return Err(self.err(
                span,
                "This is taking too long, so Rebecca stopped it.",
                Some("Check for a loop that never ends.".into()),
            ));
        }
        Ok(())
    }

    // ----- variables -----

    pub(super) fn get_var(&self, name: &str) -> Option<Value> {
        let mut env = Some(&self.env);
        while let Some(e) = env {
            if let Some(v) = e.vars.borrow().get(name) {
                return Some(v.clone());
            }
            env = e.parent.as_ref();
        }
        let top = self.top.vars.borrow().get(name).cloned();
        top.or_else(|| {
            let (_, v) = self.request.iter().find(|(n, _)| *n == name)?;
            Some(v.clone())
        })
    }

    fn set_var(&mut self, name: &str, value: Value) {
        let mut env = Some(&self.env);
        let mut home = None;
        while let Some(e) = env {
            if let Some(slot) = e.vars.borrow_mut().get_mut(name) {
                *slot = value;
                return;
            }
            if !e.is_loop {
                home.get_or_insert(e);
            }
            env = e.parent.as_ref();
        }
        home.unwrap_or(&self.env)
            .vars
            .borrow_mut()
            .insert(name.to_string(), value);
    }

    fn visible_names(&self) -> Vec<String> {
        let mut out: Vec<String> = self.top.vars.borrow().keys().cloned().collect();
        out.extend(self.request.iter().map(|(n, _)| n.to_string()));
        let mut env = Some(&self.env);
        while let Some(e) = env {
            out.extend(e.vars.borrow().keys().cloned());
            env = e.parent.as_ref();
        }
        out
    }

    /// Run `f` with its own variables in front of the current ones.
    fn with_env<T>(&mut self, env: Env, f: impl FnOnce(&mut Self) -> T) -> T {
        let saved = std::mem::replace(&mut self.env, Rc::new(env));
        let result = f(self);
        self.env = saved;
        result
    }

    // ----- statements -----

    fn exec_block(&mut self, block: &Block) -> R<Flow> {
        for stmt in block {
            match self.exec(stmt)? {
                Flow::Normal => {}
                other => return Ok(other),
            }
        }
        Ok(Flow::Normal)
    }

    fn exec(&mut self, stmt: &Stmt) -> R<Flow> {
        self.tick(stmt.span())?;
        match stmt {
            // A string on its own line of a page is a paragraph.
            Stmt::Expr(e @ Expr::Str(..)) if self.in_page > 0 => {
                let text = self.eval(e)?.display();
                self.add_node(Node::text("text", text));
            }
            Stmt::Expr(Expr::Match {
                subject,
                arms,
                span,
            }) => match self.run_match(subject.as_deref(), arms, *span)? {
                Flow::Value(Value::Str(text)) if self.in_page > 0 => {
                    self.add_node(Node::text("text", &*text));
                }
                Flow::Value(_) => {}
                other => return Ok(other),
            },
            Stmt::Expr(e) => {
                let v = self.eval(e)?;
                // The same goes for a function that ends with a string.
                if let (Value::Str(text), Expr::Call { callee, .. }, true) =
                    (&v, e, self.in_page > 0)
                {
                    let shows = matches!(&**callee, Expr::Ident(n, _) if matches!(self.globals.get(n), Some(Value::Func(c)) if ends_with_text(&c.body)));
                    if shows {
                        self.add_node(Node::text("text", &**text));
                    }
                }
            }
            Stmt::Assign {
                target,
                op,
                value,
                span,
            } => {
                let mut v = self.eval(value)?;
                if *op != AssignOp::Set {
                    let cur = self.eval(target)?;
                    if *op == AssignOp::Add {
                        self.check_plus(target, &cur, value, &v, *span)?;
                    }
                    let bop = match op {
                        AssignOp::Sub => BinOp::Sub,
                        AssignOp::Mul => BinOp::Mul,
                        AssignOp::Div => BinOp::Div,
                        _ => BinOp::Add,
                    };
                    v = self.binary(bop, cur, v, *span)?;
                }
                self.assign(target, v)?;
            }
            Stmt::If {
                cond,
                then,
                otherwise,
                ..
            } => {
                if self.eval(cond)?.truthy() {
                    return self.exec_block(then);
                } else if let Some(o) = otherwise {
                    return self.exec_block(o);
                }
            }
            Stmt::Unless { cond, body, .. } => {
                if !self.eval(cond)?.truthy() {
                    return self.exec_block(body);
                }
            }
            Stmt::Repeat { count, body, span } => {
                let n = self.eval(count)?;
                let Value::Num(n) = n else {
                    return Err(self.err(
                        *span,
                        format!("`repeat` needs a number, but got {}.", n.type_name()),
                        Some("Write it as `repeat 3 { ... }`.".into()),
                    ));
                };
                let mut done = 0.0;
                while done < n {
                    self.tick(*span)?;
                    match self.exec_block(body)? {
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                        _ => {}
                    }
                    done += 1.0;
                }
            }
            Stmt::While { cond, body, span } => {
                while self.eval(cond)?.truthy() {
                    self.tick(*span)?;
                    match self.exec_block(body)? {
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                        _ => {}
                    }
                }
            }
            Stmt::For {
                index,
                var,
                iter,
                body,
                span,
            } => {
                let it = self.eval(iter)?;
                let items: Vec<(Value, Value)> = match &it {
                    Value::List(l) => l
                        .borrow()
                        .iter()
                        .enumerate()
                        .map(|(i, v)| (Value::Num(i as f64), v.clone()))
                        .collect(),
                    Value::Record(r) => r
                        .borrow()
                        .fields
                        .iter()
                        .filter(|(k, _)| !k.starts_with('_'))
                        .map(|(k, v)| (Value::str(k), v.clone()))
                        .collect(),
                    Value::Str(s) => s
                        .chars()
                        .enumerate()
                        .map(|(i, c)| (Value::Num(i as f64), Value::str(c.to_string())))
                        .collect(),
                    Value::Num(n) => (0..(*n as i64).max(0))
                        .map(|i| (Value::Num(i as f64), Value::Num(i as f64)))
                        .collect(),
                    Value::Null => vec![],
                    other => {
                        return Err(self.err(
                            *span,
                            format!("You can't loop over a {}.", other.type_name()),
                            Some("Loop over a list, a record, some text or a number.".into()),
                        ))
                    }
                };
                let mut last = None;
                for (i, v) in items {
                    self.tick(*span)?;
                    // Each turn has its own loop variables, so a function made inside the loop
                    // remembers the item it was made for.
                    let env = Env {
                        parent: Some(self.env.clone()),
                        is_loop: true,
                        ..Env::default()
                    };
                    if let Some(idx) = index {
                        env.vars.borrow_mut().insert(idx.clone(), i.clone());
                    }
                    env.vars.borrow_mut().insert(var.clone(), v.clone());
                    last = Some((i, v));
                    match self.with_env(env, |it| it.exec_block(body))? {
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                        _ => {}
                    }
                }
                // The loop variable stays readable afterwards.
                if let Some((i, v)) = last {
                    if let Some(idx) = index {
                        self.set_var(idx, i);
                    }
                    self.set_var(var, v);
                }
            }
            Stmt::Fn(f) => {
                let closure = Closure {
                    name: f.name.clone(),
                    params: f.params.clone(),
                    body: f.body.clone(),
                    env: None,
                    file: self.file.clone(),
                };
                self.globals
                    .insert(f.name.clone(), Value::Func(Rc::new(closure)));
            }
            Stmt::Return(v, _) => {
                let v = match v {
                    Some(e) => self.eval(e)?,
                    None => Value::Null,
                };
                return Ok(Flow::Return(v));
            }
            Stmt::Break(_) => return Ok(Flow::Break),
            Stmt::Continue(_) => return Ok(Flow::Continue),
            Stmt::TryCatch {
                body,
                catch_var,
                catch_body,
                ..
            } => return self.run_try(body, catch_var.as_deref(), catch_body, Self::exec_block),
            Stmt::Throw(expr, span) => {
                let v = self.eval(expr)?;
                return Err(self.err(*span, v.display(), None));
            }
            Stmt::Import(rel, span) => self.import(rel, *span)?,
            Stmt::Model(m) => {
                self.models.insert(m.name.clone(), m.clone());
                self.globals
                    .insert(m.name.clone(), Value::Model(Rc::from(m.name.as_str())));
            }
            Stmt::Route(r) => self.routes.push(RouteEntry {
                def: r.clone(),
                file: self.file.clone(),
            }),
            Stmt::Resource(name, span) => {
                self.resources
                    .push((name.clone(), *span, self.file.clone()));
            }
            Stmt::Style(def) => self.looks.add_style(&self.file, def),
            Stmt::Theme(def) => self.looks.add_theme(&self.file, def),
            Stmt::Animation(def) => self.looks.add_animation(&self.file, def),
            Stmt::Test(def) => self.tests.push((def.clone(), self.file.clone())),
            Stmt::Every(def) => self.jobs.push((def.clone(), self.file.clone())),
            Stmt::Expect(e, span) => self.expect(e, *span)?,
        }
        Ok(Flow::Normal)
    }

    /// Run a function's body, where the last expression is the result.
    fn exec_tail(&mut self, block: &Block) -> R<Flow> {
        let Some((last, before)) = block.split_last() else {
            return Ok(Flow::Normal);
        };
        for stmt in before {
            match self.exec(stmt)? {
                Flow::Normal => {}
                other => return Ok(other),
            }
        }
        match last {
            Stmt::Expr(Expr::Match {
                subject,
                arms,
                span,
            }) => self.run_match(subject.as_deref(), arms, *span),
            Stmt::Expr(e) => {
                self.tick(e.span())?;
                Ok(Flow::Value(self.eval(e)?))
            }
            Stmt::If {
                cond,
                then,
                otherwise,
                ..
            } => {
                if self.eval(cond)?.truthy() {
                    self.exec_tail(then)
                } else {
                    otherwise
                        .as_ref()
                        .map_or(Ok(Flow::Normal), |o| self.exec_tail(o))
                }
            }
            Stmt::Unless { cond, body, .. } if !self.eval(cond)?.truthy() => self.exec_tail(body),
            Stmt::Unless { .. } => Ok(Flow::Normal),
            Stmt::TryCatch {
                body,
                catch_var,
                catch_body,
                ..
            } => self.run_try(body, catch_var.as_deref(), catch_body, Self::exec_tail),
            other => self.exec(other),
        }
    }

    fn run_try(
        &mut self,
        body: &Block,
        catch_var: Option<&str>,
        catch_body: &Block,
        run: fn(&mut Self, &Block) -> R<Flow>,
    ) -> R<Flow> {
        match run(self, body) {
            Err(Unwind::Error(e)) => {
                if let Some(var) = catch_var {
                    self.set_var(var, Value::str(e.message));
                }
                run(self, catch_body)
            }
            other => other,
        }
    }

    fn run_match(&mut self, subject: Option<&Expr>, arms: &[MatchArm], span: Span) -> R<Flow> {
        self.tick(span)?;
        let subject = subject.map(|e| self.eval(e)).transpose()?;
        for arm in arms {
            let mut hit = arm.patterns.is_empty();
            for p in &arm.patterns {
                hit |= match (&subject, p) {
                    (None, p) => self.eval(p)?.truthy(),
                    (Some(Value::Num(n)), Expr::Range { from, to, .. }) => {
                        let (from, to) = (self.eval(from)?, self.eval(to)?);
                        from.as_num().is_some_and(|f| *n >= f)
                            && to.as_num().is_some_and(|t| *n <= t)
                    }
                    (Some(_), Expr::Range { .. }) => false,
                    (Some(v), p) => *v == self.eval(p)?,
                };
                if hit {
                    break;
                }
            }
            if hit {
                return self.exec_tail(&arm.body);
            }
        }
        Ok(Flow::Normal)
    }

    fn import(&mut self, rel: &str, span: Span) -> R<()> {
        let here = self.root.join(&*self.file);
        let target = here.parent().unwrap_or(Path::new("")).join(rel);
        let key = std::fs::canonicalize(&target).unwrap_or_else(|_| target.clone());
        if !self.imported.insert(key) {
            return Ok(());
        }
        let text = std::fs::read_to_string(&target).map_err(|e| {
            self.err(
                span,
                format!("Couldn't import `{rel}`: {e}"),
                Some("Check that the file path exists relative to this file.".into()),
            )
        })?;
        let parsed = super::parser::parse(&text);
        if let Some(err) = parsed.errors.first() {
            return Err(self.err(
                span,
                format!(
                    "Error in imported `{rel}`, line {}: {}",
                    err.span.line_one_based(),
                    err.message
                ),
                err.hint.clone(),
            ));
        }
        let name = target.strip_prefix(&self.root).unwrap_or(&target);
        let imported = Rc::from(name.display().to_string());
        let saved = std::mem::replace(&mut self.file, imported);
        let result = self.run_top_level(&parsed.program);
        self.file = saved;
        result
    }

    /// `expect $a == 3`: carry on if it's true, and say what the values were if it isn't.
    fn expect(&mut self, e: &Expr, span: Span) -> R<()> {
        let sign = |op: BinOp| {
            Some(match op {
                BinOp::Eq => "to be",
                BinOp::Ne => "not to be",
                BinOp::Lt => "to be less than",
                BinOp::Le => "to be at most",
                BinOp::Gt => "to be more than",
                BinOp::Ge => "to be at least",
                BinOp::In => "to be in",
                BinOp::NotIn => "not to be in",
                _ => return None,
            })
        };
        if let Expr::Binary {
            left,
            op,
            right,
            span: at,
        } = e
        {
            if let Some(sign) = sign(*op) {
                let (l, r) = (self.eval(left)?, self.eval(right)?);
                if self.binary(*op, l.clone(), r.clone(), *at)?.truthy() {
                    return Ok(());
                }
                let short = |v: Value| {
                    let text = v.to_string();
                    if text.chars().count() > 200 {
                        format!("{}…", text.chars().take(200).collect::<String>())
                    } else {
                        text
                    }
                };
                return Err(self.err(
                    span,
                    format!("Expected {} {sign} {}.", short(l), short(r)),
                    None,
                ));
            }
        }
        let v = self.eval(e)?;
        if v.truthy() {
            return Ok(());
        }
        Err(self.err(
            span,
            format!("Expected this to be true, but it was {v}."),
            None,
        ))
    }

    fn assign(&mut self, target: &Expr, v: Value) -> R<()> {
        match target {
            Expr::Var(n, _) => self.set_var(n, v),
            Expr::Member {
                object, name, span, ..
            } => match self.eval(object)? {
                Value::Record(r) => r.borrow_mut().set(name, v),
                other => {
                    return Err(self.err(
                        *span,
                        format!("You can't set `.{name}` on a {}.", other.type_name()),
                        None,
                    ))
                }
            },
            Expr::Index {
                object,
                index,
                span,
            } => {
                let obj = self.eval(object)?;
                let idx = self.eval(index)?;
                match (&obj, &idx) {
                    (Value::List(l), Value::Num(n)) => {
                        let mut l = l.borrow_mut();
                        let i = *n as usize;
                        if *n < 0.0 || i > l.len() {
                            return Err(self.err(
                                *span,
                                format!(
                                    "Position {} is outside this list of {}.",
                                    format_num(*n),
                                    l.len()
                                ),
                                Some("Lists start at 0.".into()),
                            ));
                        }
                        if i == l.len() {
                            l.push(v);
                        } else {
                            l[i] = v;
                        }
                    }
                    (Value::Record(r), key) => r.borrow_mut().set(&key.display(), v),
                    _ => {
                        return Err(self.err(
                            *span,
                            format!("You can't set an item on a {}.", obj.type_name()),
                            None,
                        ))
                    }
                }
            }
            _ => unreachable!("parser only allows assignable targets"),
        }
        Ok(())
    }

    // ----- expressions -----

    pub fn eval(&mut self, e: &Expr) -> R<Value> {
        Ok(match e {
            Expr::Num(n, _) => Value::Num(*n),
            Expr::Bool(b, _) => Value::Bool(*b),
            Expr::Null(_) => Value::Null,
            Expr::Str(pieces, _) => {
                let mut s = String::new();
                for p in pieces {
                    match p {
                        StrPiece::Lit(l) => s.push_str(l),
                        StrPiece::Expr(e) => match self.eval(e) {
                            Ok(v) => s.push_str(&v.display()),
                            Err(Unwind::Error(mut problem)) => {
                                // "$HOME" may be meant to stay as it is.
                                if let (Expr::Var(n, _), Some(hint)) = (e, &mut problem.hint) {
                                    if self.get_var(n).is_none() && hint.starts_with("Set it") {
                                        hint.push_str(" For a plain dollar sign, write `\\$`.");
                                    }
                                }
                                return Err(Unwind::Error(problem));
                            }
                            other => return other,
                        },
                    }
                }
                Value::str(s)
            }
            Expr::Var(n, span) => match self.get_var(n) {
                Some(v) => v,
                None => {
                    let vars = self.visible_names();
                    let hint = closest(n, vars.iter().map(String::as_str))
                        .map(|c| format!("Did you mean `${c}`?"));
                    return Err(self.err(
                        *span,
                        format!("`${n}` hasn't been set yet."),
                        hint.or_else(|| Some(format!("Set it first, like `${n} = ...`."))),
                    ));
                }
            },
            Expr::Ident(n, span) => self.lookup_name(n, *span)?,
            Expr::List(items, _) => {
                let mut out = Vec::with_capacity(items.len());
                for i in items {
                    if let Expr::Spread(e, span) = i {
                        match self.eval(e)? {
                            Value::List(l) => out.extend(l.borrow().iter().cloned()),
                            Value::Null => {}
                            other => return Err(self.cant_spread(&other, "list", *span)),
                        }
                    } else {
                        out.push(self.eval(i)?);
                    }
                }
                Value::list(out)
            }
            Expr::Record(fields, _) => {
                let mut out = Record::default();
                for (k, v) in fields {
                    if let Expr::Spread(e, span) = v {
                        match self.eval(e)? {
                            Value::Record(r) => {
                                for (k, v) in &r.borrow().fields {
                                    // A copy of a saved record isn't the saved record.
                                    if k != "_model" {
                                        out.set(k, v.clone());
                                    }
                                }
                            }
                            Value::Null => {}
                            other => return Err(self.cant_spread(&other, "record", *span)),
                        }
                    } else {
                        let v = self.eval(v)?;
                        out.set(k, v);
                    }
                }
                Value::Record(Rc::new(RefCell::new(out)))
            }
            Expr::Spread(_, span) => {
                return Err(self.err(
                    *span,
                    "`...` only works inside a list or a record.",
                    Some("Like `[...$a, ...$b]`.".into()),
                ))
            }
            Expr::Range { from, to, span } => {
                let (from, to) = (self.eval(from)?, self.eval(to)?);
                let (Value::Num(a), Value::Num(b)) = (&from, &to) else {
                    return Err(self.err(
                        *span,
                        format!(
                            "A range goes between two numbers, not {} and {}.",
                            from.type_name(),
                            to.type_name()
                        ),
                        None,
                    ));
                };
                if b - a > 1_000_000.0 {
                    return Err(self.err(*span, "That range is too big.", None));
                }
                Value::list(
                    (0..)
                        .map(|i| a + f64::from(i))
                        .take_while(|n| n <= b)
                        .map(Value::Num)
                        .collect(),
                )
            }
            Expr::Match {
                subject,
                arms,
                span,
            } => match self.run_match(subject.as_deref(), arms, *span)? {
                Flow::Value(v) => v,
                Flow::Normal => Value::Null,
                _ => return Err(self.err(
                    *span,
                    "This `match` is used as a value, so it can't `return`, `break` or `continue`.",
                    Some("Just write the value, like `\"a\" => 1`.".into()),
                )),
            },
            Expr::Unary { op, expr, span } => {
                let v = self.eval(expr)?;
                match op {
                    UnOp::Not => Value::Bool(!v.truthy()),
                    UnOp::Neg => match v {
                        Value::Num(n) => Value::Num(-n),
                        other => {
                            return Err(self.err(
                                *span,
                                format!("You can't make a {} negative.", other.type_name()),
                                None,
                            ))
                        }
                    },
                }
            }
            Expr::Binary {
                left,
                op,
                right,
                span,
            } => {
                let l = self.eval(left)?;
                match op {
                    BinOp::And if !l.truthy() => return Ok(l),
                    BinOp::Or if l.truthy() => return Ok(l),
                    BinOp::Coalesce if !matches!(l, Value::Null) => return Ok(l),
                    BinOp::And | BinOp::Or | BinOp::Coalesce => return self.eval(right),
                    _ => {}
                }
                let r = self.eval(right)?;
                if *op == BinOp::Add {
                    self.check_plus(left, &l, right, &r, *span)?;
                }
                self.binary(*op, l, r, *span)?
            }
            Expr::Ternary {
                cond,
                then,
                otherwise,
                ..
            } => {
                if self.eval(cond)?.truthy() {
                    self.eval(then)?
                } else {
                    self.eval(otherwise)?
                }
            }
            Expr::Member {
                object,
                name,
                safe,
                span,
            } => {
                let obj = self.eval(object)?;
                if *safe && matches!(obj, Value::Null) {
                    return Ok(Value::Null);
                }
                self.member(&obj, name, *span)?
            }
            Expr::Index {
                object,
                index,
                span,
            } => {
                let obj = self.eval(object)?;
                let idx = self.eval(index)?;
                self.index(&obj, &idx, *span)?
            }
            Expr::Lambda { params, body, .. } => {
                self.captured.add(&self.env);
                Value::Func(Rc::new(Closure {
                    name: "fn".into(),
                    params: params.clone(),
                    body: body.clone(),
                    env: Some(self.env.clone()),
                    file: self.file.clone(),
                }))
            }
            Expr::Call {
                callee,
                args,
                named,
                block,
                span,
            } => self.call_expr(callee, args, named, block.as_ref(), *span)?,
        })
    }

    fn cant_spread(&self, v: &Value, into: &str, span: Span) -> Unwind {
        self.err(
            span,
            format!("You can't spread a {} into a {into}.", v.type_name()),
            None,
        )
    }

    fn lookup_name(&self, n: &str, span: Span) -> R<Value> {
        if let Some(v) = self.globals.get(n) {
            return Ok(v.clone());
        }
        if is_builtin(n) {
            return Ok(Value::Builtin(Rc::from(n)));
        }
        let word = match n {
            "nil" | "None" | "undefined" | "NULL" | "Null" | "none" | "nothing" | "void" => {
                Some("Rebecca calls it `null`.")
            }
            "True" | "TRUE" | "yes" => Some("Rebecca calls it `true`."),
            "False" | "FALSE" | "no" => Some("Rebecca calls it `false`."),
            "Math" | "math" => Some("Leave out the `Math.` part, like `floor(2.5)`."),
            "console" | "System" | "Console" => Some("Rebecca calls it `print`."),
            "JSON" => Some("Rebecca calls them `json(...)` and `parse_json(...)`."),
            "Date" | "DateTime" | "datetime" => Some("Try `date()` for today, or `now()`."),
            "array" | "Array" | "list_of" => {
                Some("A list goes in square brackets, like `[1, 2, 3]`.")
            }
            "dict" | "Object" | "Map" | "Hash" => Some("Write a record, like `{ name: \"Ada\" }`."),
            "exit" | "quit" | "die" => {
                Some("Use `return` to stop here, or `throw \"why\"` to stop with a message.")
            }
            "self" | "this" => Some("Pass it to the function, like `fn greet($person) { ... }`."),
            "elif" | "elsif" | "elseif" => Some("Write `else if`."),
            "end" => Some("Blocks end with `}`."),
            _ => None,
        };
        if let Some(hint) = word {
            return Err(self.err(span, format!("`{n}` isn't defined."), Some(hint.into())));
        }
        if let Some((_, here)) = OTHER_NAMES.iter().find(|(there, _)| *there == n) {
            return Err(self.err(
                span,
                format!("`{n}` isn't defined."),
                Some(format!("Rebecca calls it `{here}`.")),
            ));
        }
        if self.get_var(n).is_some() {
            return Err(self.err(
                span,
                format!("`{n}` isn't defined."),
                Some(format!("Did you mean `${n}`? Variables start with `$`.")),
            ));
        }
        let names: Vec<&str> = self
            .globals
            .keys()
            .map(String::as_str)
            .chain(BUILTINS.iter().copied())
            .chain(UI_BUILTINS.iter().copied())
            .collect();
        let hint = closest(n, names).map_or_else(
            || format!("Text goes in quotes, like \"{n}\". Variables start with `$`, like `${n}`."),
            |c| format!("Did you mean `{c}`?"),
        );
        Err(self.err(span, format!("`{n}` isn't defined."), Some(hint)))
    }

    /// `$form.age + 1` with "36" in it could mean 37 or "361". Better to ask than to guess.
    fn check_plus(&self, left: &Expr, l: &Value, right: &Expr, r: &Value, span: Span) -> R<()> {
        let mixed = matches!(
            (l, r),
            (Value::Str(_), Value::Num(_)) | (Value::Num(_), Value::Str(_))
        );
        // Text that's written right here, like `"0" + $hour`, can only mean joining.
        let text = |e: &Expr| matches!(e, Expr::Str(..));
        if !mixed || text(left) || text(right) || l.says_num().is_none() || r.says_num().is_none() {
            return Ok(());
        }
        let (name, e) = if matches!(l, Value::Str(_)) {
            (l, left)
        } else {
            (r, right)
        };
        let what = match e {
            Expr::Var(n, _) => format!("${n}"),
            Expr::Member { object, name, .. } => match &**object {
                Expr::Var(n, _) => format!("${n}.{name}"),
                _ => "...".into(),
            },
            _ => "...".into(),
        };
        Err(self.err(
            span,
            format!("Should `+` add these up or join them? One of them is the text {name}."),
            Some(format!(
                "`num({what})` makes it a number to add. To join them as text, use `\"{{$a}}{{$b}}\"`."
            )),
        ))
    }

    fn binary(&self, op: BinOp, l: Value, r: Value, span: Span) -> R<Value> {
        use Value::*;
        // Text that says a number works like one, wherever there's only one thing it can mean.
        let (l, r) = match (op, &l, &r) {
            (BinOp::Mul, Str(_), Num(_)) if l.says_num().is_none() => (l, r),
            (
                BinOp::Sub
                | BinOp::Mul
                | BinOp::Div
                | BinOp::Rem
                | BinOp::Pow
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge,
                Str(_),
                Num(_),
            )
            | (
                BinOp::Sub
                | BinOp::Mul
                | BinOp::Div
                | BinOp::Rem
                | BinOp::Pow
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge,
                Num(_),
                Str(_),
            )
            | (BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem | BinOp::Pow, Str(_), Str(_)) => {
                match (l.says_num(), r.says_num()) {
                    (Some(a), Some(b)) => (Num(a), Num(b)),
                    _ => (l, r),
                }
            }
            _ => (l, r),
        };
        Ok(match (op, &l, &r) {
            (BinOp::Eq, _, _) => Bool(l == r),
            (BinOp::Ne, _, _) => Bool(l != r),
            (BinOp::Add, Num(a), Num(b)) => Num(a + b),
            (BinOp::Add, Str(a), _) => Value::str(format!("{a}{}", r.display())),
            (BinOp::Add, _, Str(b)) if !matches!(l, Null) => {
                Value::str(format!("{}{b}", l.display()))
            }
            (BinOp::Add, List(a), List(b)) => Value::list(
                a.borrow()
                    .iter()
                    .chain(b.borrow().iter())
                    .cloned()
                    .collect(),
            ),
            (BinOp::Sub, Num(a), Num(b)) => Num(a - b),
            (BinOp::Mul, Num(a), Num(b)) => Num(a * b),
            (BinOp::Mul, Str(a), Num(b)) => {
                let times = b.max(0.0) as usize;
                if a.len().saturating_mul(times) > 50_000_000 {
                    return Err(self.err(span, "That text would be too long.", None));
                }
                Value::str(a.repeat(times))
            }
            (BinOp::In | BinOp::NotIn, _, _) => {
                let found = match &r {
                    List(items) => items.borrow().contains(&l),
                    Record(rec) => match rec.borrow().get("_page") {
                        Some(Str(text)) => text.contains(&l.display()),
                        _ => rec.borrow().get(&l.display()).is_some(),
                    },
                    Str(text) => text.contains(&l.display()),
                    Null => false,
                    other => {
                        return Err(self.err(
                            span,
                            format!("You can't look inside a {}.", other.type_name()),
                            Some("`in` works with a list, a record or some text.".into()),
                        ))
                    }
                };
                Bool(found == (op == BinOp::In))
            }
            (BinOp::Div | BinOp::Rem, Num(_), Num(b)) if *b == 0.0 => {
                return Err(self.err(span, "You can't divide by zero.", None))
            }
            (BinOp::Div, Num(a), Num(b)) => Num(a / b),
            (BinOp::Rem, Num(a), Num(b)) => Num(a % b),
            (BinOp::Pow, Num(a), Num(b)) => Num(a.powf(*b)),
            (BinOp::Lt, Num(a), Num(b)) => Bool(a < b),
            (BinOp::Le, Num(a), Num(b)) => Bool(a <= b),
            (BinOp::Gt, Num(a), Num(b)) => Bool(a > b),
            (BinOp::Ge, Num(a), Num(b)) => Bool(a >= b),
            (BinOp::Lt, Str(a), Str(b)) => Bool(a < b),
            (BinOp::Le, Str(a), Str(b)) => Bool(a <= b),
            (BinOp::Gt, Str(a), Str(b)) => Bool(a > b),
            (BinOp::Ge, Str(a), Str(b)) => Bool(a >= b),
            _ => {
                let sym = match op {
                    BinOp::Add => "+",
                    BinOp::Sub => "-",
                    BinOp::Mul => "*",
                    BinOp::Div => "/",
                    BinOp::Rem => "%",
                    BinOp::Pow => "**",
                    _ => "compare",
                };
                let hint = if matches!((&l, &r), (Str(_), Num(_)) | (Num(_), Str(_))) {
                    Some("Turn text into a number with `num(...)`, or a number into text with `str(...)`.".to_string())
                } else if matches!(l, Null) || matches!(r, Null) {
                    Some("One side is null. Check that the value was set.".to_string())
                } else {
                    None
                };
                return Err(self.err(
                    span,
                    format!(
                        "You can't {} a {} and a {}.",
                        if sym == "compare" {
                            "compare".to_string()
                        } else {
                            format!("use `{sym}` on")
                        },
                        l.type_name(),
                        r.type_name()
                    ),
                    hint,
                ));
            }
        })
    }

    fn member(&mut self, obj: &Value, name: &str, span: Span) -> R<Value> {
        match obj {
            Value::Record(r) => {
                let found = r.borrow().get(name).cloned();
                if let Some(v) = found {
                    // A field that points at another model gives you that record.
                    if let (Value::Num(id), Value::Str(model)) =
                        (&v, r.borrow().get("_model").cloned().unwrap_or_default())
                    {
                        if let Some(target) = self
                            .models
                            .get(&*model)
                            .and_then(|m| m.fields.iter().find(|f| f.name == name))
                            .map(|f| f.ty.clone())
                        {
                            if self.models.contains_key(&target) {
                                return Ok(self
                                    .db
                                    .get(&target, *id as u64)
                                    .map(|row| self.row_value(&target, &row))
                                    .unwrap_or(Value::Null));
                            }
                        }
                    }
                    return Ok(v);
                }
                if let Value::Str(model) = obj.get("_model") {
                    if let Some(v) = self.related(&model, &obj.get("id"), name) {
                        return Ok(v);
                    }
                    if ["save", "delete", "reload"].contains(&name) {
                        return self.call_member(obj, name, span);
                    }
                    if let Some(hint) = self.almost_a_field(&model, name) {
                        return Err(self.err(
                            span,
                            format!("A {model} doesn't have `{name}`."),
                            Some(hint),
                        ));
                    }
                }
                if ["keys", "values"].contains(&name) {
                    return self.call_member(obj, name, span);
                }
                if matches!(name, "length" | "size") {
                    return Ok(Value::Num(
                        r.borrow()
                            .fields
                            .iter()
                            .filter(|(k, _)| !k.starts_with('_'))
                            .count() as f64,
                    ));
                }
                Ok(Value::Null)
            }
            Value::List(l) if matches!(name, "length" | "size" | "len") => {
                Ok(Value::Num(l.borrow().len() as f64))
            }
            Value::Str(s) if matches!(name, "length" | "size" | "len") => {
                Ok(Value::Num(s.chars().count() as f64))
            }
            Value::Null => Err(self.err(
                span,
                format!("You asked for `.{name}` on null."),
                Some("The value before the dot is null. Check that it was found or set.".into()),
            )),
            // `$name.upper` and `Post.count` don't need brackets when there's nothing to put in them.
            other => self.call_member(other, name, span),
        }
    }

    /// `$x.name` where `name` is something to do, not something `$x` has.
    fn call_member(&mut self, obj: &Value, name: &str, span: Span) -> R<Value> {
        if let Value::Model(m) = obj {
            return self.model_method(m, name, vec![], span);
        }
        if let Value::Str(model) = obj.get("_model") {
            if let Some(v) = self.record_method(&model, obj, name, &[], span)? {
                return Ok(v);
            }
        }
        if BUILTINS.contains(&name) {
            return self.builtin(name, vec![obj.clone()], None, span);
        }
        Err(self.no_method(obj, name, span))
    }

    fn no_method(&self, obj: &Value, name: &str, span: Span) -> Unwind {
        let hint = matches!(name, "charAt" | "char_at" | "at")
            .then(|| "Write `$text[0]` for the first one.".to_string())
            .or_else(|| {
                OTHER_NAMES
                    .iter()
                    .find(|(there, _)| *there == name)
                    .map(|(_, here)| format!("Rebecca calls it `.{here}()`."))
            })
            .or_else(|| {
                closest(name, BUILTINS.iter().copied()).map(|c| format!("Did you mean `.{c}()`?"))
            });
        self.err(
            span,
            format!("A {} doesn't have a `.{name}()` method.", obj.type_name()),
            hint,
        )
    }

    fn index(&self, obj: &Value, idx: &Value, span: Span) -> R<Value> {
        Ok(match (obj, idx) {
            (Value::List(l), Value::Num(n)) => {
                let l = l.borrow();
                let i = if *n < 0.0 { l.len() as f64 + n } else { *n };
                l.get(i as usize)
                    .filter(|_| i >= 0.0)
                    .cloned()
                    .unwrap_or(Value::Null)
            }
            // `$list[0..2]`
            (Value::List(l), Value::List(which)) => {
                let l = l.borrow();
                let which = which.borrow();
                Value::list(
                    which
                        .iter()
                        .filter_map(Value::as_num)
                        .filter(|n| *n >= 0.0)
                        .filter_map(|n| l.get(n as usize).cloned())
                        .collect(),
                )
            }
            (Value::Str(s), Value::List(which)) => {
                let letters: Vec<char> = s.chars().collect();
                let which = which.borrow();
                Value::str(
                    which
                        .iter()
                        .filter_map(Value::as_num)
                        .filter(|n| *n >= 0.0)
                        .filter_map(|n| letters.get(n as usize))
                        .collect::<String>(),
                )
            }
            (Value::Str(s), Value::Num(n)) => s
                .chars()
                .nth(*n as usize)
                .filter(|_| *n >= 0.0)
                .map(|c| Value::str(c.to_string()))
                .unwrap_or(Value::Null),
            (Value::Record(r), k) => r.borrow().get(&k.display()).cloned().unwrap_or(Value::Null),
            (Value::Null, _) => {
                return Err(self.err(
                    span,
                    "You asked for an item of null.",
                    Some("Check that the value was found or set.".into()),
                ))
            }
            _ => {
                return Err(self.err(
                    span,
                    format!(
                        "You can't use `[{}]` on a {}.",
                        idx.display(),
                        obj.type_name()
                    ),
                    None,
                ))
            }
        })
    }

    /// `$user.posts`: every Post with a field that points at this User.
    fn related(&self, model: &str, id: &Value, name: &str) -> Option<Value> {
        let id = id.as_num()?;
        let (other, field) = self.models.values().find_map(|m| {
            let field = m.fields.iter().find(|f| f.ty == model)?;
            (super::resource::plural(&super::resource::snake(&m.name)) == name)
                .then_some((&m.name, &field.name))
        })?;
        let rows = self.db.find_by(other, field, &Data::Num(id));
        Some(self.rows_value(other, rows))
    }

    /// A hint when `name` is nearly, but not quite, a field of `model`.
    fn almost_a_field(&self, model: &str, name: &str) -> Option<String> {
        let def = self.models.get(model)?;
        let known = def.fields.iter().map(|f| f.name.as_str()).chain([
            "id",
            "created_at",
            "updated_at",
            "errors",
        ]);
        if known.clone().any(|k| k == name) {
            return None;
        }
        let near = closest(name, known)?;
        Some(format!("Did you mean `{near}`?"))
    }

    fn call_expr(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        named: &[NamedArg],
        block: Option<&Block>,
        span: Span,
    ) -> R<Value> {
        // `card.fancy { ... }`: an element with named styles.
        if let Some((name, class)) = self.styled_element(callee) {
            let class = self.check_looks(class)?;
            let vals = self.eval_all(args)?;
            let named = self.eval_named(named)?;
            return self.ui_builtin(name, vals, named, class, block, span);
        }
        // `$x.name(...)`: a function stored on a record, a model query, or a built-in with `$x` first.
        if let Expr::Member {
            object, name, safe, ..
        } = callee
        {
            let obj = self.eval(object)?;
            if *safe && matches!(obj, Value::Null) {
                return Ok(Value::Null);
            }
            let mut vals = self.eval_all(args)?;
            let named = self.eval_named(named)?;
            if let Value::Model(m) = &obj {
                if !named.is_empty() {
                    // `Post.create title: "Hi"` is `Post.create({ title: "Hi" })`.
                    vals.push(Value::record(
                        named.into_iter().map(|(k, v, _)| (k, v)).collect(),
                    ));
                }
                return self.model_method(m, name, vals, span);
            }
            if let Value::Record(r) = &obj {
                let f = r.borrow().get(name).cloned();
                if let Some(f @ (Value::Func(_) | Value::Builtin(_))) = f {
                    return self.call_with(&f, vals, named, block, span);
                }
                if let Value::Str(model) = obj.get("_model") {
                    // `$post.update title: "Hi"` is `$post.update({ title: "Hi" })`.
                    if name == "update" && !named.is_empty() {
                        let changes = named.iter().map(|(k, v, _)| (k.clone(), v.clone()));
                        vals.push(Value::record(changes.collect()));
                    }
                    if let Some(v) = self.record_method(&model, &obj, name, &vals, span)? {
                        return Ok(v);
                    }
                }
            }
            // `.length` works, so `.length()` does too.
            if matches!(name.as_str(), "length" | "size") && vals.is_empty() {
                return self.builtin("len", vec![obj], block, span);
            }
            if BUILTINS.contains(&name.as_str()) {
                self.no_names(name, &named)?;
                vals.insert(0, obj);
                return self.builtin(name, vals, block, span);
            }
            return Err(self.no_method(&obj, name, span));
        }
        let f = self.eval(callee)?;
        let vals = self.eval_all(args)?;
        let named = self.eval_named(named)?;
        self.call_with(&f, vals, named, block, span)
    }

    fn eval_all(&mut self, args: &[Expr]) -> R<Vec<Value>> {
        args.iter().map(|a| self.eval(a)).collect()
    }

    fn eval_named(&mut self, named: &[NamedArg]) -> R<Vec<Named>> {
        named
            .iter()
            .map(|a| Ok((a.name.clone(), self.eval(&a.value)?, a.span)))
            .collect()
    }

    fn no_names(&self, name: &str, named: &[Named]) -> R<()> {
        match named.first() {
            None => Ok(()),
            Some((n, _, span)) => Err(self.err(
                *span,
                format!("`{name}` doesn't take a `{n}:` value."),
                Some("Leave out the name and just write the value.".into()),
            )),
        }
    }

    pub fn call_value(
        &mut self,
        f: &Value,
        args: Vec<Value>,
        block: Option<&Block>,
        span: Span,
    ) -> R<Value> {
        self.call_with(f, args, vec![], block, span)
    }

    fn call_with(
        &mut self,
        f: &Value,
        args: Vec<Value>,
        named: Vec<Named>,
        block: Option<&Block>,
        span: Span,
    ) -> R<Value> {
        match f {
            Value::Builtin(name) => {
                let name = name.clone();
                if UI_BUILTINS.contains(&&*name) {
                    return self.ui_builtin(&name, args, named, String::new(), block, span);
                }
                if matches!(&*name, "app" | "nav") && !named.is_empty() {
                    // `app name: "Blog"` is `app({ name: "Blog" })`.
                    let record = named.into_iter().map(|(k, v, _)| (k, v)).collect();
                    return self.builtin(&name, vec![Value::record(record)], block, span);
                }
                self.no_names(&name, &named)?;
                self.builtin(&name, args, block, span)
            }
            Value::Func(c) => self.call_closure(c, args, named, block, span),
            Value::Model(m) => Err(self.err(
                span,
                format!("`{m}` is a model. Use `{m}.create(...)`, `{m}.all()` or `{m}.find(id)`."),
                None,
            )),
            other => Err(self.err(
                span,
                format!("A {} isn't something you can call.", other.type_name()),
                None,
            )),
        }
    }

    fn call_closure(
        &mut self,
        c: &Rc<Closure>,
        args: Vec<Value>,
        named: Vec<Named>,
        block: Option<&Block>,
        span: Span,
    ) -> R<Value> {
        if args.len() > c.params.len() {
            return Err(self.err(
                span,
                format!(
                    "`{}` takes {} value(s), but got {}.",
                    c.name,
                    c.params.len(),
                    args.len()
                ),
                None,
            ));
        }
        if self.trace.len() >= MAX_DEPTH {
            return Err(self.err(
                span,
                format!("`{}` keeps calling itself without stopping.", c.name),
                Some("Make sure it has a case that doesn't call itself again.".into()),
            ));
        }
        let mut given: HashMap<String, Value> =
            c.params.iter().map(|p| p.name.clone()).zip(args).collect();
        for (name, value, at) in named {
            if !c.params.iter().any(|p| p.name == name) {
                let hint = closest(&name, c.params.iter().map(|p| p.name.as_str()))
                    .map(|n| format!("Did you mean `{n}`?"));
                return Err(self.err(at, format!("`{}` doesn't take `{name}`.", c.name), hint));
            }
            given.insert(name, value);
        }
        // The block belongs to the caller, so it runs with the caller's variables.
        let children = match block {
            Some(b) => self.build(b)?,
            None => vec![],
        };
        let env = Env {
            vars: RefCell::new(given),
            parent: c.env.clone(),
            is_loop: false,
        };
        let saved_file = std::mem::replace(&mut self.file, c.file.clone());
        self.trace.push((c.name.clone(), span));
        self.children.push(children);
        let result = self.with_env(env, |it| {
            for p in c.params.iter() {
                let missing = !it.env.vars.borrow().contains_key(&p.name);
                if missing {
                    let v = match &p.default {
                        Some(e) => it.eval(e)?,
                        None => Value::Null,
                    };
                    it.env.vars.borrow_mut().insert(p.name.clone(), v);
                }
            }
            it.exec_tail(&c.body)
        });
        self.children.pop();
        self.trace.pop();
        self.file = saved_file;
        match result? {
            Flow::Return(v) | Flow::Value(v) => Ok(v),
            _ => Ok(Value::Null),
        }
    }

    // ----- UI -----

    fn add_node(&mut self, node: Node) {
        self.ui.last_mut().unwrap().push(node);
    }

    /// Run a block and collect the elements it makes.
    fn build(&mut self, block: &Block) -> R<Vec<Node>> {
        self.ui.push(Vec::new());
        self.in_page += 1;
        let result = self.exec_block(block);
        self.in_page -= 1;
        let nodes = self.ui.pop().unwrap();
        result.map(|_| nodes)
    }

    fn push_node(&mut self, mut node: Node, block: Option<&Block>) -> R<Value> {
        if let Some(b) = block {
            node.children.extend(self.build(b)?);
        }
        self.add_node(node);
        Ok(Value::Null)
    }

    fn csrf(&self) -> String {
        self.web
            .as_ref()
            .map(|w| w.csrf.clone())
            .unwrap_or_default()
    }

    fn model_form(
        &mut self,
        model: &str,
        action: String,
        record: &Value,
        mut form: Node,
        block: Option<&Block>,
    ) -> R<Value> {
        let def = self.models[model].clone();
        let errors = record.get("errors");
        form = form.attr("action", action).attr("csrf", self.csrf());
        for f in &def.fields {
            if self.models.contains_key(&f.ty) {
                continue; // filled in by the handler, e.g. the logged-in author
            }
            let label = humanize(&f.name);
            let value = match (record, &f.default) {
                // A blank form starts out with the model's defaults.
                (Value::Null, Some(e)) => self.eval(e)?.display(),
                _ => record.get(&f.name).display(),
            };
            let mut node = Node::text("field", label)
                .attr("name", f.name.clone())
                .attr("value", value)
                .attr("error", errors.get(&f.name).display());
            node = match f.ty.as_str() {
                "longtext" => node.attr("control", "textarea"),
                "bool" => node.attr("control", "checkbox"),
                "choice" => {
                    node.children = f
                        .choices
                        .iter()
                        .map(|c| Node::text("option", humanize(c)).attr("value", c.clone()))
                        .collect();
                    node.attr("control", "select")
                }
                "password" | "email" | "number" | "date" | "url" => node.attr("type", f.ty.clone()),
                _ => node,
            };
            if f.required {
                node = node.attr("required", "true");
            }
            form.children.push(node);
        }
        if let Some(b) = block {
            let outer = std::mem::replace(&mut self.filling, record.clone());
            let extra = self.build(b);
            self.filling = outer;
            form.children.extend(extra?);
        }
        if !form.children.iter().any(|c| c.kind == "submit") {
            let label = if record.get("id").truthy() {
                format!("Save {}", humanize(model).to_lowercase())
            } else {
                format!("Create {}", humanize(model).to_lowercase())
            };
            form.children.push(Node::text("submit", label));
        }
        self.add_node(form);
        Ok(Value::Null)
    }

    // ----- models -----

    pub fn row_value(&self, model: &str, row: &Row) -> Value {
        let def = self.models.get(model);
        let mut fields: Vec<(String, Value)> = row
            .iter()
            .filter(|(k, _)| {
                def.and_then(|d| d.fields.iter().find(|f| &f.name == k))
                    .is_none_or(|f| f.ty != "password")
            })
            .map(|(k, v)| (k.clone(), v.to_value()))
            .collect();
        fields.push(("_model".into(), Value::str(model)));
        Value::record(fields)
    }

    fn rows_value(&self, model: &str, rows: Vec<Row>) -> Value {
        Value::list(rows.iter().map(|r| self.row_value(model, r)).collect())
    }

    /// Keep only the model's fields, convert form text to the right types, and validate.
    fn clean(
        &self,
        model: &str,
        input: &Value,
        partial: bool,
        span: Span,
    ) -> R<Result<Row, Vec<(String, Value)>>> {
        let Value::Record(input) = input else {
            return Err(self.err(
                span,
                format!("`{model}` needs a record of fields, like `{{ title: \"Hi\" }}`."),
                None,
            ));
        };
        let def = &self.models[model];
        let input = input.borrow();
        let mut row = Row::new();
        let mut errors = Vec::new();
        for f in &def.fields {
            let raw = input.get(&f.name);
            let Some(raw) = raw else {
                if f.required && !partial {
                    errors.push((
                        f.name.clone(),
                        Value::str(format!("{} is required.", humanize(&f.name))),
                    ));
                }
                continue;
            };
            let text = raw.display();
            let blank = matches!(raw, Value::Null)
                || (matches!(raw, Value::Str(_)) && text.trim().is_empty());
            if blank {
                if f.required {
                    errors.push((
                        f.name.clone(),
                        Value::str(format!("{} is required.", humanize(&f.name))),
                    ));
                } else if f.ty == "bool" && !matches!(raw, Value::Null) {
                    // An unchecked checkbox sends nothing between the quotes.
                    row.push((f.name.clone(), Data::Bool(false)));
                } else if f.ty != "password" {
                    row.push((f.name.clone(), Data::Null));
                }
                continue;
            }
            let data = match f.ty.as_str() {
                "number" => match raw {
                    Value::Num(n) => Data::Num(*n),
                    _ => match text.trim().parse::<f64>() {
                        Ok(n) if n.is_finite() => Data::Num(n),
                        _ => {
                            errors.push((
                                f.name.clone(),
                                Value::str(format!("{} must be a number.", humanize(&f.name))),
                            ));
                            continue;
                        }
                    },
                },
                "bool" => Data::Bool(
                    matches!(raw, Value::Bool(true))
                        || matches!(text.as_str(), "true" | "on" | "1" | "yes"),
                ),
                "email" => {
                    let t = text.trim().to_lowercase();
                    let ok = t.split_once('@').is_some_and(|(a, b)| {
                        !a.is_empty()
                            && b.contains('.')
                            && !b.starts_with('.')
                            && !b.ends_with('.')
                            && !t.contains(' ')
                    });
                    if !ok {
                        errors.push((
                            f.name.clone(),
                            Value::str("That doesn't look like an email address."),
                        ));
                        continue;
                    }
                    Data::Str(t)
                }
                "password" => {
                    if text.chars().count() < 8 {
                        errors.push((f.name.clone(), Value::str("Use at least 8 characters.")));
                        continue;
                    }
                    Data::Str(super::crypto::hash_password(&text))
                }
                "url" => {
                    let t = text.trim();
                    if !(t.starts_with("https://") || t.starts_with("http://")) {
                        errors.push((
                            f.name.clone(),
                            Value::str("Links should start with https://"),
                        ));
                        continue;
                    }
                    Data::Str(t.to_string())
                }
                "choice" => {
                    let t = text.trim();
                    if !f.choices.iter().any(|c| c == t) {
                        errors.push((
                            f.name.clone(),
                            Value::str(format!("Pick one of {}.", f.choices.join(", "))),
                        ));
                        continue;
                    }
                    Data::Str(t.to_string())
                }
                ty if self.models.contains_key(ty) => {
                    let id = match raw {
                        Value::Num(n) => *n,
                        Value::Record(r) => {
                            r.borrow().get("id").and_then(Value::as_num).unwrap_or(-1.0)
                        }
                        _ => text.trim().parse().unwrap_or(-1.0),
                    };
                    if id < 1.0 || self.db.get(ty, id as u64).is_none() {
                        errors.push((
                            f.name.clone(),
                            Value::str(format!(
                                "That {} doesn't exist.",
                                humanize(ty).to_lowercase()
                            )),
                        ));
                        continue;
                    }
                    Data::Num(id)
                }
                _ => {
                    let t = text.trim().to_string();
                    if t.chars().count() > 20_000 {
                        errors.push((f.name.clone(), Value::str("That's too long.")));
                        continue;
                    }
                    Data::Str(t)
                }
            };
            row.push((f.name.clone(), data));
        }
        Ok(if errors.is_empty() {
            Ok(row)
        } else {
            Err(errors)
        })
    }

    fn failed(&self, input: &Value, errors: Vec<(String, Value)>) -> Value {
        let mut fields: Vec<(String, Value)> = match input {
            Value::Record(r) => r
                .borrow()
                .fields
                .iter()
                .filter(|(k, _)| !k.starts_with('_'))
                .cloned()
                .collect(),
            _ => vec![],
        };
        fields.push(("errors".into(), Value::record(errors)));
        Value::record(fields)
    }

    /// `$post.save()`, `$post.update({ ... })`, `$post.delete()` and `$post.reload()`.
    fn record_method(
        &mut self,
        model: &str,
        record: &Value,
        name: &str,
        args: &[Value],
        span: Span,
    ) -> R<Option<Value>> {
        let id = record.get("id");
        let saved = match name {
            "save" => self.model_method(model, "update", vec![id, record.clone()], span)?,
            "update" => {
                let changes = args.first().cloned().unwrap_or(Value::Null);
                self.model_method(model, "update", vec![id, changes], span)?
            }
            "reload" => self.model_method(model, "find", vec![id], span)?,
            "delete" => return Ok(Some(self.model_method(model, "delete", vec![id], span)?)),
            _ => return Ok(None),
        };
        // Keep the variable that was saved up to date, including any errors.
        if let (Value::Record(r), Value::Record(new)) = (record, &saved) {
            if !Rc::ptr_eq(r, new) {
                let mut r = r.borrow_mut();
                r.remove("errors");
                for (k, v) in &new.borrow().fields {
                    r.set(k, v.clone());
                }
            }
        }
        Ok(Some(saved))
    }

    /// Catch `Post.where({ titel: "Hi" })`, which would otherwise quietly find nothing.
    fn check_field(&self, model: &str, name: &str, span: Span) -> R<()> {
        let known = self.models[model]
            .fields
            .iter()
            .map(|f| f.name.as_str())
            .chain(["id", "created_at", "updated_at"]);
        if known.clone().any(|k| k == name) {
            return Ok(());
        }
        let hint = closest(name, known.clone())
            .map(|c| format!("Did you mean `{c}`?"))
            .unwrap_or_else(|| format!("It has {}.", known.collect::<Vec<_>>().join(", ")));
        Err(self.err(
            span,
            format!("{model} doesn't have a `{name}` field."),
            Some(hint),
        ))
    }

    /// The input for `create`, with the model's defaults for anything left out.
    fn with_defaults(&mut self, model: &str, input: &Value) -> R<Value> {
        let missing: Vec<(String, Expr)> = self.models[model]
            .fields
            .iter()
            .filter_map(|f| Some((f.name.clone(), f.default.clone()?)))
            .filter(|(name, _)| match input {
                Value::Record(r) => r.borrow().get(name).is_none(),
                _ => false,
            })
            .collect();
        if missing.is_empty() {
            return Ok(input.clone());
        }
        let Value::Record(r) = input else {
            return Ok(input.clone());
        };
        let mut full = r.borrow().clone();
        for (name, default) in missing {
            let v = self.eval(&default)?;
            full.set(&name, v);
        }
        Ok(Value::Record(Rc::new(RefCell::new(full))))
    }

    fn id_of(&self, v: &Value, span: Span) -> R<u64> {
        let n = match v {
            Value::Num(n) => *n,
            Value::Str(s) => s.trim().parse().unwrap_or(-1.0),
            Value::Record(r) => r.borrow().get("id").and_then(Value::as_num).unwrap_or(-1.0),
            _ => -1.0,
        };
        if n < 1.0 || n.fract() != 0.0 {
            return Err(self.err(span, format!("`{}` isn't a record id.", v.display()), None));
        }
        Ok(n as u64)
    }

    /// A value the way this field keeps it, so "5" finds the number 5 and 42 finds the text "42".
    fn as_stored(&self, model: &str, field: &str, v: &Value) -> Data {
        let v = match v {
            Value::Record(r) => r.borrow().get("id").cloned().unwrap_or(Value::Null),
            other => other.clone(),
        };
        let ty = self
            .models
            .get(model)
            .and_then(|m| m.fields.iter().find(|f| f.name == field))
            .map_or("number", |f| f.ty.as_str());
        let number = ty == "number" || self.models.contains_key(ty);
        match (&v, v.says_num()) {
            (Value::Str(_), Some(n)) if number => Data::Num(n),
            (Value::Num(_), _) if !number => Data::Str(v.display()),
            _ => Data::from_value(&v),
        }
    }

    pub(super) fn model_method(
        &mut self,
        model: &str,
        method: &str,
        args: Vec<Value>,
        span: Span,
    ) -> R<Value> {
        let unique: Vec<String> = self.models[model]
            .fields
            .iter()
            .filter(|f| f.unique)
            .map(|f| f.name.clone())
            .collect();
        let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
        Ok(match method {
            "all" => self.rows_value(model, self.db.all(model)),
            "latest" => {
                let mut rows = self.db.all(model);
                rows.reverse();
                if let Some(n) = arg(0).as_num() {
                    rows.truncate(n.max(0.0) as usize);
                }
                self.rows_value(model, rows)
            }
            "count" => Value::Num(self.db.count(model) as f64),
            "first" => self
                .db
                .all(model)
                .first()
                .map(|r| self.row_value(model, r))
                .unwrap_or(Value::Null),
            "last" => self
                .db
                .all(model)
                .last()
                .map(|r| self.row_value(model, r))
                .unwrap_or(Value::Null),
            "find" => {
                let id = match arg(0) {
                    Value::Null => return Ok(Value::Null),
                    v => match self.id_of(&v, span) {
                        Ok(id) => id,
                        Err(_) => return Ok(Value::Null),
                    },
                };
                self.db
                    .get(model, id)
                    .map(|r| self.row_value(model, &r))
                    .unwrap_or(Value::Null)
            }
            "find_or_create" => {
                let found = self.model_method(model, "where", vec![arg(0)], span)?;
                if let Value::List(l) = &found {
                    if let Some(row) = l.borrow().first() {
                        return Ok(row.clone());
                    }
                }
                return self.model_method(model, "create", args, span);
            }
            "find_by" => {
                self.check_field(model, &arg(0).display(), span)?;
                let rows = self.db.find_by(
                    model,
                    &arg(0).display(),
                    &self.as_stored(model, &arg(0).display(), &arg(1)),
                );
                rows.first()
                    .map(|r| self.row_value(model, r))
                    .unwrap_or(Value::Null)
            }
            "where" if matches!(arg(0), Value::Func(_)) => {
                let rows = self.rows_value(model, self.db.all(model));
                return self.builtin("filter", vec![rows, arg(0)], None, span);
            }
            "where" => {
                let Value::Record(filter) = arg(0) else {
                    return Err(self.err(span, format!("`{model}.where` needs a record, like `{model}.where({{ done: false }})`."), None));
                };
                for (k, _) in &filter.borrow().fields {
                    self.check_field(model, k, span)?;
                }
                let filter: Vec<(String, Data)> = filter
                    .borrow()
                    .fields
                    .iter()
                    .map(|(k, v)| (k.clone(), self.as_stored(model, k, v)))
                    .collect();
                let rows: Vec<Row> = self
                    .db
                    .all(model)
                    .into_iter()
                    .filter(|r| {
                        filter
                            .iter()
                            .all(|(k, v)| row_get(r, k).unwrap_or(&Data::Null) == v)
                    })
                    .collect();
                self.rows_value(model, rows)
            }
            "create" => {
                let input = self.with_defaults(model, &arg(0))?;
                match self.clean(model, &input, false, span)? {
                    Err(errors) => self.failed(&input, errors),
                    Ok(row) => match self.db.insert(model, row, &unique) {
                        Ok(row) => self.row_value(model, &row),
                        Err(WriteError::Taken(f)) => self.failed(
                            &input,
                            vec![(
                                f.clone(),
                                Value::str(format!(
                                    "That {} is already taken.",
                                    humanize(&f).to_lowercase()
                                )),
                            )],
                        ),
                        Err(WriteError::Missing) => Value::Null,
                    },
                }
            }
            "update" => {
                let id = self.id_of(&arg(0), span)?;
                let input = arg(1);
                match self.clean(model, &input, true, span)? {
                    Err(errors) => {
                        let v = self.failed(&input, errors);
                        if let Value::Record(r) = &v {
                            r.borrow_mut().set("id", Value::Num(id as f64));
                        }
                        v
                    }
                    Ok(row) => match self.db.update(model, id, row, &unique) {
                        Ok(row) => self.row_value(model, &row),
                        Err(WriteError::Taken(f)) => self.failed(
                            &input,
                            vec![(
                                f.clone(),
                                Value::str(format!(
                                    "That {} is already taken.",
                                    humanize(&f).to_lowercase()
                                )),
                            )],
                        ),
                        Err(WriteError::Missing) => Value::Null,
                    },
                }
            }
            "delete" => {
                let id = self.id_of(&arg(0), span)?;
                Value::Bool(self.db.delete(model, id))
            }
            "paginate" => {
                // `$query.page` is text, or null on the first page.
                let page = arg(0).display().trim().parse().unwrap_or(1.0_f64).max(1.0) as usize;
                let per_page = arg(1).as_num().unwrap_or(10.0).clamp(1.0, 200.0) as usize;
                let mut rows = self.db.all(model);
                rows.reverse();
                let total = rows.len();
                let total_pages = total.div_ceil(per_page).max(1);
                let page = page.min(total_pages);
                let start = (page - 1) * per_page;
                let slice: Vec<Row> = rows.into_iter().skip(start).take(per_page).collect();
                Value::record(vec![
                    ("items".into(), self.rows_value(model, slice)),
                    ("page".into(), Value::Num(page as f64)),
                    ("per_page".into(), Value::Num(per_page as f64)),
                    ("total".into(), Value::Num(total as f64)),
                    ("total_pages".into(), Value::Num(total_pages as f64)),
                    ("has_prev".into(), Value::Bool(page > 1)),
                    ("has_next".into(), Value::Bool(page < total_pages)),
                    (
                        "prev_page".into(),
                        if page > 1 {
                            Value::Num((page - 1) as f64)
                        } else {
                            Value::Null
                        },
                    ),
                    (
                        "next_page".into(),
                        if page < total_pages {
                            Value::Num((page + 1) as f64)
                        } else {
                            Value::Null
                        },
                    ),
                ])
            }
            "search" => {
                let field = arg(0).display();
                self.check_field(model, &field, span)?;
                let needle = arg(1).display().to_lowercase();
                let rows: Vec<Row> = self
                    .db
                    .all(model)
                    .into_iter()
                    .filter(|r| match row_get(r, &field) {
                        Some(Data::Str(s)) => s.to_lowercase().contains(&needle),
                        Some(Data::Num(n)) => format_num(*n).to_lowercase().contains(&needle),
                        _ => false,
                    })
                    .collect();
                self.rows_value(model, rows)
            }
            "order_by" => {
                let field = arg(0).display();
                self.check_field(model, &field, span)?;
                let desc = arg(1).display().eq_ignore_ascii_case("desc");
                let mut rows = self.db.all(model);
                rows.sort_by(|a, b| {
                    let ord = match (row_get(a, &field), row_get(b, &field)) {
                        (Some(Data::Num(x)), Some(Data::Num(y))) => {
                            x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal)
                        }
                        (Some(Data::Str(x)), Some(Data::Str(y))) => {
                            x.to_lowercase().cmp(&y.to_lowercase())
                        }
                        (Some(Data::Bool(x)), Some(Data::Bool(y))) => x.cmp(y),
                        _ => std::cmp::Ordering::Equal,
                    };
                    if desc {
                        ord.reverse()
                    } else {
                        ord
                    }
                });
                self.rows_value(model, rows)
            }
            "fields" => Value::list(
                self.models[model]
                    .fields
                    .iter()
                    .map(|f| Value::str(&f.name))
                    .collect(),
            ),
            _ => {
                let opts = [
                    "all",
                    "latest",
                    "count",
                    "first",
                    "last",
                    "find",
                    "find_by",
                    "where",
                    "paginate",
                    "search",
                    "order_by",
                    "create",
                    "find_or_create",
                    "update",
                    "delete",
                    "fields",
                ];
                let hint = closest(method, opts).map(|c| format!("Did you mean `{model}.{c}()`?"));
                return Err(self.err(
                    span,
                    format!("Models don't have `.{method}()`."),
                    hint.or_else(|| Some(format!("Try {}.", opts.join(", ")))),
                ));
            }
        })
    }

    // ----- built-ins -----

    fn need_web(&self, name: &str, span: Span) -> R<()> {
        if self.web.is_none() {
            return Err(self.err(
                span,
                format!("`{name}` only works inside a route, like `get \"/\" {{ ... }}`."),
                None,
            ));
        }
        Ok(())
    }

    fn halt(&mut self, response: Response) -> R<Value> {
        if let Some(w) = self.web.as_mut() {
            w.response = Some(response);
        }
        Err(Unwind::Halt)
    }

    pub fn current_user(&self) -> Value {
        self.web
            .as_ref()
            .and_then(|w| w.user.as_ref())
            .map(|row| self.row_value("User", row))
            .unwrap_or(Value::Null)
    }

    fn builtin(
        &mut self,
        name: &str,
        args: Vec<Value>,
        block: Option<&Block>,
        span: Span,
    ) -> R<Value> {
        let a = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
        let s = |i: usize| a(i).display();
        let n = |i: usize, this: &Self| -> R<f64> {
            let v = a(i);
            if let Some(x) = v.says_num() {
                return Ok(x);
            }
            Err(this.err(
                span,
                format!(
                    "`{name}` needs a number here, but got {} {}.",
                    article(v.type_name()),
                    v.type_name()
                ),
                None,
            ))
        };
        let list = |i: usize, this: &Self| -> R<Rc<RefCell<Vec<Value>>>> {
            match a(i) {
                Value::List(l) => Ok(l),
                Value::Null => Ok(Rc::new(RefCell::new(vec![]))),
                other => Err(this.err(
                    span,
                    format!(
                        "`{name}` needs a list, but got {} {}.",
                        article(other.type_name()),
                        other.type_name()
                    ),
                    None,
                )),
            }
        };
        if UI_BUILTINS.contains(&name) {
            return self.ui_builtin(name, args, vec![], String::new(), block, span);
        }
        Ok(match name {
            "print" | "IO_PrintLineEx" => {
                let line: Vec<String> = args.iter().map(Value::display).collect();
                let _ = writeln!(self.out, "{}", line.join(" "));
                Value::Null
            }
            "debug" => {
                let shown = args
                    .iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join(" ");
                let label = format!("debug · {}:{}", self.file, span.line_one_based());
                let _ = writeln!(self.out, "\x1b[33m[{label}]\x1b[0m {shown}");
                if self.web.is_some() && self.dev {
                    self.ui
                        .last_mut()
                        .unwrap()
                        .push(Node::text("debug", shown).attr("label", label));
                }
                a(0)
            }
            "len" | "str_len" | "arrayLength" => Value::Num(match a(0) {
                Value::Str(x) => x.chars().count(),
                // How many digits, for the times when a word turns out to be a number.
                n @ Value::Num(_) => n.display().chars().count(),
                Value::List(l) => l.borrow().len(),
                Value::Record(r) => r
                    .borrow()
                    .fields
                    .iter()
                    .filter(|(k, _)| !k.starts_with('_'))
                    .count(),
                Value::Null => 0,
                other => {
                    return Err(self.err(
                        span,
                        format!("A {} doesn't have a length.", other.type_name()),
                        None,
                    ))
                }
            } as f64),
            "str_char_at" => s(0)
                .chars()
                .nth(n(1, self)? as usize)
                .map(|c| Value::str(c.to_string()))
                .unwrap_or(Value::Null),
            "upper" => Value::str(s(0).to_uppercase()),
            "lower" => Value::str(s(0).to_lowercase()),
            "trim" => Value::str(s(0).trim()),
            "split" => {
                let sep = if args.len() > 1 { s(1) } else { " ".into() };
                let text = s(0);
                let parts: Vec<Value> = if sep.is_empty() {
                    text.chars().map(|c| Value::str(c.to_string())).collect()
                } else if sep == " " {
                    text.split_whitespace().map(Value::str).collect()
                } else {
                    text.split(sep.as_str()).map(Value::str).collect()
                };
                Value::list(parts)
            }
            "join" => Value::str(
                list(0, self)?
                    .borrow()
                    .iter()
                    .map(Value::display)
                    .collect::<Vec<_>>()
                    .join(&if args.len() > 1 { s(1) } else { ", ".into() }),
            ),
            "contains" => Value::Bool(match a(0) {
                Value::List(l) => l.borrow().contains(&a(1)),
                Value::Record(r) => r.borrow().get(&s(1)).is_some(),
                Value::Null => false,
                v => v.display().to_lowercase().contains(&s(1).to_lowercase()),
            }),
            "has" => Value::Bool(match a(0) {
                Value::Record(r) => r
                    .borrow()
                    .get(&s(1))
                    .is_some_and(|v| !matches!(v, Value::Null)),
                _ => false,
            }),
            "replace" => Value::str(s(0).replace(&s(1), &s(2))),
            "starts_with" => Value::Bool(s(0).starts_with(&s(1))),
            "ends_with" => Value::Bool(s(0).ends_with(&s(1))),
            "slice" => {
                let start = n(1, self)?.max(0.0) as usize;
                match a(0) {
                    Value::List(l) => {
                        let l = l.borrow();
                        let end = if args.len() > 2 {
                            (n(2, self)?.max(0.0) as usize).min(l.len())
                        } else {
                            l.len()
                        };
                        Value::list(l.get(start.min(end)..end).unwrap_or(&[]).to_vec())
                    }
                    v => {
                        let chars: Vec<char> = v.display().chars().collect();
                        let end = if args.len() > 2 {
                            (n(2, self)?.max(0.0) as usize).min(chars.len())
                        } else {
                            chars.len()
                        };
                        Value::str(
                            chars
                                .get(start.min(end)..end)
                                .unwrap_or(&[])
                                .iter()
                                .collect::<String>(),
                        )
                    }
                }
            }
            "str" => Value::str(match a(0) {
                Value::Str(x) => x.to_string(),
                Value::Null => String::new(),
                other => other.display(),
            }),
            "num" => match a(0) {
                Value::Num(x) => Value::Num(x),
                Value::Bool(b) => Value::Num(f64::from(u8::from(b))),
                v => v
                    .display()
                    .trim()
                    .replace(',', "")
                    .parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite())
                    .map(Value::Num)
                    .unwrap_or(Value::Null),
            },
            "int" => match self.builtin("num", args.clone(), None, span)? {
                Value::Num(x) => Value::Num(x.trunc()),
                other => other,
            },
            "round" => {
                let p = if args.len() > 1 {
                    10f64.powi(n(1, self)? as i32)
                } else {
                    1.0
                };
                Value::Num((n(0, self)? * p).round() / p)
            }
            "floor" => Value::Num(n(0, self)?.floor()),
            "ceil" => Value::Num(n(0, self)?.ceil()),
            "abs" => Value::Num(n(0, self)?.abs()),
            "min" | "max" | "sum" | "avg" => {
                let items: Vec<Value> = match args.as_slice() {
                    [Value::List(l)] => l.borrow().clone(),
                    // `$cart.sum(.price)`
                    [Value::List(l), by @ (Value::Func(_) | Value::Str(_))] => {
                        let items = l.borrow().clone();
                        self.each_by(&items, by, span)?
                    }
                    _ => args.clone(),
                };
                let mut nums = Vec::new();
                for v in &items {
                    match v.says_num() {
                        Some(x) => nums.push(x),
                        None => {
                            let other = v;
                            return Err(self.err(
                                span,
                                format!(
                                    "`{name}` works on numbers, but got {} {}.",
                                    article(other.type_name()),
                                    other.type_name()
                                ),
                                None,
                            ));
                        }
                    }
                }
                match name {
                    "sum" => Value::Num(nums.iter().sum()),
                    "avg" if nums.is_empty() => Value::Null,
                    "avg" => Value::Num(nums.iter().sum::<f64>() / nums.len() as f64),
                    "min" => nums
                        .iter()
                        .copied()
                        .reduce(f64::min)
                        .map(Value::Num)
                        .unwrap_or(Value::Null),
                    _ => nums
                        .iter()
                        .copied()
                        .reduce(f64::max)
                        .map(Value::Num)
                        .unwrap_or(Value::Null),
                }
            }
            "range" => {
                let (from, to) = if args.len() > 1 {
                    (n(0, self)?, n(1, self)?)
                } else {
                    (0.0, n(0, self)?)
                };
                if to - from > 1_000_000.0 {
                    return Err(self.err(span, "That range is too big.", None));
                }
                Value::list(
                    (from as i64..to as i64)
                        .map(|i| Value::Num(i as f64))
                        .collect(),
                )
            }
            "keys" => match a(0) {
                Value::Record(r) => Value::list(
                    r.borrow()
                        .fields
                        .iter()
                        .filter(|(k, _)| !k.starts_with('_'))
                        .map(|(k, _)| Value::str(k))
                        .collect(),
                ),
                _ => Value::list(vec![]),
            },
            "values" => match a(0) {
                Value::Record(r) => Value::list(
                    r.borrow()
                        .fields
                        .iter()
                        .filter(|(k, _)| !k.starts_with('_'))
                        .map(|(_, v)| v.clone())
                        .collect(),
                ),
                _ => Value::list(vec![]),
            },
            "push" => {
                let l = list(0, self)?;
                l.borrow_mut().extend(args.iter().skip(1).cloned());
                Value::List(l)
            }
            "pop" => list(0, self)?.borrow_mut().pop().unwrap_or(Value::Null),
            "first" => list(0, self)?
                .borrow()
                .first()
                .cloned()
                .unwrap_or(Value::Null),
            "last" => list(0, self)?
                .borrow()
                .last()
                .cloned()
                .unwrap_or(Value::Null),
            "reverse" => match a(0) {
                Value::Str(x) => Value::str(x.chars().rev().collect::<String>()),
                _ => Value::list(list(0, self)?.borrow().iter().rev().cloned().collect()),
            },
            "unique" => {
                let mut out: Vec<Value> = Vec::new();
                for v in list(0, self)?.borrow().iter() {
                    if !out.contains(v) {
                        out.push(v.clone());
                    }
                }
                Value::list(out)
            }
            "sort" | "sort_by" => {
                let items = list(0, self)?.borrow().clone();
                let desc = args.iter().skip(1).any(|v| v.display() == "desc");
                if matches!(a(1), Value::Func(c) if c.params.len() > 1) {
                    return Err(self.err(
                        span,
                        format!("`{name}` takes what to sort by, not a comparison."),
                        Some("Like `$list.sort(.price)` or `$list.sort(.price, \"desc\")`.".into()),
                    ));
                }
                let keys = match a(1) {
                    by @ Value::Func(_) => self.each_by(&items, &by, span)?,
                    by if name == "sort_by" => self.each_by(&items, &by, span)?,
                    _ => items.clone(),
                };
                let mut order: Vec<usize> = (0..items.len()).collect();
                order.sort_by(|x, y| {
                    let o = compare(&keys[*x], &keys[*y]);
                    if desc {
                        o.reverse()
                    } else {
                        o
                    }
                });
                Value::list(order.into_iter().map(|i| items[i].clone()).collect())
            }
            "min_by" | "max_by" => {
                let items = list(0, self)?.borrow().clone();
                let keys = self.each_by(&items, &a(1), span)?;
                let pairs = keys.iter().zip(&items);
                let best = if name == "min_by" {
                    pairs.reduce(|x, y| if compare(y.0, x.0).is_lt() { y } else { x })
                } else {
                    pairs.reduce(|x, y| if compare(y.0, x.0).is_gt() { y } else { x })
                };
                best.map_or(Value::Null, |(_, v)| v.clone())
            }
            "group_by" => {
                let items = list(0, self)?.borrow().clone();
                let keys = self.each_by(&items, &a(1), span)?;
                let mut groups: Vec<(String, Vec<Value>)> = Vec::new();
                for (key, item) in keys.iter().zip(items) {
                    let key = cell(key);
                    match groups.iter_mut().find(|(k, _)| *k == key) {
                        Some((_, group)) => group.push(item),
                        None => groups.push((key, vec![item])),
                    }
                }
                Value::record(
                    groups
                        .into_iter()
                        .map(|(k, g)| (k, Value::list(g)))
                        .collect(),
                )
            }
            "each" => {
                let items = list(0, self)?.borrow().clone();
                for (i, v) in items.into_iter().enumerate() {
                    self.call_item(&a(1), name, v, i, span)?;
                }
                a(0)
            }
            "reduce" => {
                let items = list(0, self)?.borrow().clone();
                // Either order works: the function first, or the starting value first.
                let (f, start) = if matches!(a(1), Value::Func(_) | Value::Builtin(_)) {
                    (a(1), args.get(2).cloned())
                } else {
                    (a(2), args.get(1).cloned())
                };
                let mut items = items.into_iter();
                let mut total = match start {
                    Some(v) => v,
                    None => items.next().unwrap_or(Value::Null),
                };
                for v in items {
                    total = self.call_value(&f, vec![total, v], None, span)?;
                }
                total
            }
            "index_of" => {
                let at = match a(0) {
                    Value::List(l) => l.borrow().iter().position(|v| *v == a(1)),
                    v => {
                        let text = v.display();
                        text.find(&s(1)).map(|i| text[..i].chars().count())
                    }
                };
                at.map_or(Value::Null, |i| Value::Num(i as f64))
            }
            "take" | "skip" => {
                let count = if args.len() > 1 { n(1, self)? } else { 1.0 }.max(0.0) as usize;
                let cut = |len: usize| {
                    let at = count.min(len);
                    if name == "take" {
                        0..at
                    } else {
                        at..len
                    }
                };
                match a(0) {
                    Value::Str(text) => {
                        let chars: Vec<char> = text.chars().collect();
                        Value::str(chars[cut(chars.len())].iter().collect::<String>())
                    }
                    _ => {
                        let l = list(0, self)?;
                        let l = l.borrow();
                        Value::list(l[cut(l.len())].to_vec())
                    }
                }
            }
            "chunk" => {
                let size = n(1, self)?.max(1.0) as usize;
                let l = list(0, self)?;
                let l = l.borrow();
                Value::list(l.chunks(size).map(|c| Value::list(c.to_vec())).collect())
            }
            "zip" => {
                let (l, r) = (list(0, self)?, list(1, self)?);
                let (l, r) = (l.borrow(), r.borrow());
                Value::list(
                    l.iter()
                        .zip(r.iter())
                        .map(|(x, y)| Value::list(vec![x.clone(), y.clone()]))
                        .collect(),
                )
            }
            "flatten" => {
                let mut out = Vec::new();
                for v in list(0, self)?.borrow().iter() {
                    match v {
                        Value::List(l) => out.extend(l.borrow().iter().cloned()),
                        v => out.push(v.clone()),
                    }
                }
                Value::list(out)
            }
            "compact" => Value::list(
                list(0, self)?
                    .borrow()
                    .iter()
                    .filter(|v| !matches!(v, Value::Null) && **v != Value::str(""))
                    .cloned()
                    .collect(),
            ),
            "shuffle" => {
                let mut items = list(0, self)?.borrow().clone();
                for i in (1..items.len()).rev() {
                    items.swap(i, random_below(i + 1));
                }
                Value::list(items)
            }
            "insert" => {
                let l = list(0, self)?;
                let at = (n(1, self)?.max(0.0) as usize).min(l.borrow().len());
                l.borrow_mut().insert(at, a(2));
                Value::List(l)
            }
            "remove" => match a(0) {
                Value::Record(r) => {
                    r.borrow_mut().remove(&s(1));
                    Value::Record(r)
                }
                _ => {
                    let l = list(0, self)?;
                    let gone = a(1);
                    // Compare first: the list may contain itself.
                    let keep: Vec<Value> =
                        l.borrow().iter().filter(|v| **v != gone).cloned().collect();
                    *l.borrow_mut() = keep;
                    Value::List(l)
                }
            },
            "merge" => {
                let mut out = Record::default();
                for v in &args {
                    match v {
                        Value::Record(r) => {
                            for (k, v) in &r.borrow().fields {
                                out.set(k, v.clone());
                            }
                        }
                        Value::Null => {}
                        other => return Err(self.cant_spread(other, "record", span)),
                    }
                }
                Value::Record(Rc::new(RefCell::new(out)))
            }
            "capitalize" => {
                let text = s(0);
                let mut chars = text.chars();
                Value::str(match chars.next() {
                    Some(c) => c.to_uppercase().chain(chars).collect::<String>(),
                    None => String::new(),
                })
            }
            "title_case" => Value::str(
                s(0).split(' ')
                    .map(|w| {
                        let mut chars = w.chars();
                        chars.next().map_or(String::new(), |c| {
                            c.to_uppercase().chain(chars).collect::<String>()
                        })
                    })
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
            "words" => Value::list(s(0).split_whitespace().map(Value::str).collect()),
            "lines" => Value::list(s(0).lines().map(Value::str).collect()),
            "repeat" => {
                let times = n(1, self)?;
                self.binary(BinOp::Mul, Value::str(s(0)), Value::Num(times), span)?
            }
            "sqrt" => {
                let x = n(0, self)?;
                if x < 0.0 {
                    return Err(self.err(span, "A negative number has no square root.", None));
                }
                Value::Num(x.sqrt())
            }
            "pow" => Value::Num(n(0, self)?.powf(n(1, self)?)),
            "clamp" => {
                let (low, high) = (n(1, self)?, n(2, self)?);
                Value::Num(n(0, self)?.min(high.max(low)).max(low))
            }
            "percent" => {
                let whole = if args.len() > 1 { n(1, self)? } else { 1.0 };
                let part = n(0, self)?;
                Value::str(format!(
                    "{}%",
                    if whole == 0.0 {
                        0.0
                    } else {
                        (part / whole * 100.0).round()
                    }
                ))
            }
            "parse_json" => from_json(&s(0)).ok_or_else(|| {
                self.err(
                    span,
                    "That text isn't valid JSON.",
                    Some("JSON looks like `{\"name\": \"Ada\"}`, with double quotes.".into()),
                )
            })?,
            "ask" => {
                if self.web.is_some() || self.declarations_only {
                    return Err(self.err(
                        span,
                        "`ask` reads from the terminal, so it can't be used on a page.",
                        Some("Use a `form` with a `field` instead.".into()),
                    ));
                }
                let default = args.get(1).map(Value::display).unwrap_or_default();
                let hint = if default.is_empty() {
                    String::new()
                } else {
                    format!("({default}) ")
                };
                let _ = write!(self.out, "{} {hint}", s(0).trim_end());
                let _ = self.out.flush();
                let mut line = String::new();
                let _ = std::io::stdin().read_line(&mut line);
                match line.trim() {
                    "" => a(1),
                    answer => typed(answer),
                }
            }
            "wait" => {
                let _ = self.out.flush();
                let secs = n(0, self)?.clamp(0.0, if self.web.is_some() { 10.0 } else { 86_400.0 });
                std::thread::sleep(std::time::Duration::from_secs_f64(secs));
                Value::Null
            }
            "visit" | "send" | "log_in" => return self.browse(name, &args, span),
            "map" | "filter" | "reject" | "find" | "find_index" | "count" | "any" | "all" => {
                let items = list(0, self)?.borrow().clone();
                let f = a(1);
                if !matches!(f, Value::Func(_) | Value::Builtin(_)) {
                    if name == "count" && args.len() == 1 {
                        return Ok(Value::Num(items.len() as f64));
                    }
                    return Err(self.err(
                        span,
                        format!("`{name}` needs a function."),
                        Some(format!(
                            "Like `$list.{name}(.name)` or `$list.{name}($x => $x.name)`."
                        )),
                    ));
                }
                let mut out = Vec::new();
                let mut hits = 0;
                for (i, v) in items.into_iter().enumerate() {
                    let r = self.call_item(&f, name, v.clone(), i, span)?;
                    match name {
                        "map" => out.push(r),
                        "reject" if r.truthy() => {}
                        "reject" => out.push(v),
                        "find" if r.truthy() => return Ok(v),
                        "find_index" if r.truthy() => return Ok(Value::Num(i as f64)),
                        "any" if r.truthy() => return Ok(Value::Bool(true)),
                        "all" if !r.truthy() => return Ok(Value::Bool(false)),
                        _ if r.truthy() => {
                            hits += 1;
                            out.push(v);
                        }
                        _ => {}
                    }
                }
                match name {
                    "map" | "filter" | "reject" => Value::list(out),
                    "count" => Value::Num(hits as f64),
                    "any" => Value::Bool(false),
                    "find" | "find_index" => Value::Null,
                    _ => Value::Bool(true),
                }
            }
            "type" => Value::str(a(0).type_name()),
            "json" => {
                let body = to_json(&strip_private(&a(0)));
                if self.web.is_some() && block.is_none() {
                    return self.halt(Response::Json(body));
                }
                Value::str(body)
            }
            "now" => Value::Num(now_secs()),
            "date" => {
                let t = if args.is_empty() {
                    now_secs()
                } else {
                    n(0, self)?
                };
                Value::str(format_date(
                    t,
                    if args.len() > 1 {
                        s(1)
                    } else {
                        "%b %d, %Y".into()
                    }
                    .as_str(),
                ))
            }
            "ago" => Value::str(ago(now_secs() - n(0, self)?)),
            "random" => {
                let bytes = super::crypto::random_bytes(8);
                let r = u64::from_le_bytes(bytes.try_into().unwrap()) as f64 / u64::MAX as f64;
                if args.is_empty() {
                    Value::Num(r)
                } else {
                    let (lo, hi) = if args.len() > 1 {
                        (n(0, self)?, n(1, self)?)
                    } else {
                        (1.0, n(0, self)?)
                    };
                    Value::Num((lo + (r * (hi - lo + 1.0)).floor()).min(hi))
                }
            }
            "pick" => {
                let l = list(0, self)?;
                let len = l.borrow().len();
                if len == 0 {
                    Value::Null
                } else {
                    l.borrow()[random_below(len)].clone()
                }
            }
            "token" => Value::str(super::crypto::token()),
            "slug" => Value::str(slugify(&s(0))),
            "truncate" => {
                let max = if args.len() > 1 {
                    n(1, self)? as usize
                } else {
                    140
                };
                let text = s(0);
                if text.chars().count() <= max {
                    Value::str(text)
                } else {
                    Value::str(format!(
                        "{}…",
                        text.chars().take(max).collect::<String>().trim_end()
                    ))
                }
            }
            "plural" => {
                let count = n(0, self)?;
                let word = s(1);
                let many = if args.len() > 2 {
                    s(2)
                } else {
                    super::resource::plural(&word)
                };
                Value::str(format!(
                    "{} {}",
                    format_num(count),
                    if count == 1.0 { word } else { many }
                ))
            }
            "money" => {
                let x = n(0, self)?;
                let cents = (x.abs() * 100.0).round() as i64;
                let whole = (cents / 100).to_string();
                let mut grouped = String::new();
                for (i, c) in whole.chars().enumerate() {
                    if i > 0 && (whole.len() - i).is_multiple_of(3) {
                        grouped.push(',');
                    }
                    grouped.push(c);
                }
                Value::str(format!(
                    "{}{}{grouped}.{:02}",
                    if x < 0.0 { "-" } else { "" },
                    if args.len() > 1 { s(1) } else { "$".into() },
                    cents % 100
                ))
            }
            "env" => std::env::var(s(0)).map(Value::str).unwrap_or(Value::Null),
            "read_file" => {
                let path = s(0);
                std::fs::read_to_string(&path)
                    .map(Value::str)
                    .map_err(|e| self.err(span, format!("Couldn't read `{path}`: {e}"), None))?
            }
            "write_file" => {
                let path = s(0);
                let content = s(1);
                std::fs::write(&path, &content)
                    .map_err(|e| self.err(span, format!("Couldn't write `{path}`: {e}"), None))?;
                Value::Bool(true)
            }
            "file_exists" => Value::Bool(std::path::Path::new(&s(0)).exists()),
            "app" => {
                match a(0) {
                    Value::Record(r) => {
                        let r = r.borrow();
                        for (k, v) in &r.fields {
                            match k.as_str() {
                                "name" => self.config.name = v.display(),
                                "color" | "theme" => {}
                                "nav" => self.config.bare = !v.truthy(),
                                "description" => self.config.description = v.display(),
                                "language" => self.config.language = v.display(),
                                "footer" => {
                                    self.config.footer = Some(match v {
                                        Value::Bool(_) | Value::Null => String::new(),
                                        v => v.display(),
                                    });
                                }
                                other => {
                                    let known = [
                                        "name",
                                        "color",
                                        "nav",
                                        "footer",
                                        "description",
                                        "language",
                                    ];
                                    let hint = closest(other, known).map_or_else(
                                        || format!("It has {}.", known.join(", ")),
                                        |c| format!("Did you mean `{c}`?"),
                                    );
                                    return Err(self.err(
                                        span,
                                        format!("`app` doesn't have a `{other}` setting."),
                                        Some(hint),
                                    ));
                                }
                            }
                        }
                        if let Some(v) = r.get("color").or(r.get("theme")) {
                            let v = v.display();
                            self.config.accent = match ACCENTS.iter().find(|(k, _)| *k == v) {
                                Some((_, hex)) => hex.to_string(),
                                None if v.starts_with('#')
                                    && v.len() == 7
                                    && v[1..].chars().all(|c| c.is_ascii_hexdigit()) =>
                                {
                                    v
                                }
                                None => {
                                    return Err(self.err(
                                        span,
                                        format!("`{v}` isn't a color."),
                                        Some(format!(
                                            "Try {} or a hex color like \"#7c3aed\".",
                                            ACCENTS
                                                .iter()
                                                .map(|(k, _)| *k)
                                                .collect::<Vec<_>>()
                                                .join(", ")
                                        )),
                                    ))
                                }
                            };
                        }
                    }
                    v => self.config.name = v.display(),
                }
                Value::Null
            }
            "nav" => {
                match a(0) {
                    Value::Record(r) => {
                        self.config.nav = r
                            .borrow()
                            .fields
                            .iter()
                            .map(|(k, v)| (k.clone(), v.display()))
                            .collect()
                    }
                    _ => self.config.nav.push((s(0), s(1))),
                }
                Value::Null
            }
            "auth" => {
                self.config.auth = true;
                Value::Null
            }
            "current_user" => {
                self.need_web(name, span)?;
                self.current_user()
            }
            "logged_in" => Value::Bool(self.web.as_ref().is_some_and(|w| w.user.is_some())),
            "require_login" => {
                self.need_web(name, span)?;
                if !self.config.auth {
                    return Err(self.err(
                        span,
                        "`require_login` needs login turned on.",
                        Some("Add `auth` on its own line at the top of your app.".into()),
                    ));
                }
                let w = self.web.as_mut().unwrap();
                if w.user.is_none() {
                    w.flash_out = Some("Please log in first.".into());
                    let next = format!("/login?next={}", super::web::url_encode(&w.path));
                    return self.halt(Response::Redirect(next));
                }
                self.current_user()
            }
            "redirect" => {
                self.need_web(name, span)?;
                if args.len() > 1 {
                    self.web.as_mut().unwrap().flash_out = Some(s(1));
                }
                let to = s(0);
                if !to.starts_with('/') || to.starts_with("//") {
                    return Err(self.err(
                        span,
                        "`redirect` only goes to paths on your own site, like \"/posts\".",
                        None,
                    ));
                }
                return self.halt(Response::Redirect(to));
            }
            "flash" => {
                self.need_web(name, span)?;
                self.web.as_mut().unwrap().flash_out = Some(s(0));
                Value::Null
            }
            "save_upload" => {
                self.need_web(name, span)?;
                let field_key = match a(0) {
                    Value::Record(r) => r
                        .borrow()
                        .get("_field")
                        .map(Value::display)
                        .unwrap_or_default(),
                    other => other.display(),
                };
                let web = self.web.as_ref().unwrap();
                let Some(upload) = web.files.iter().find(|f| f.field == field_key) else {
                    return Ok(Value::Null);
                };
                let raw_name = if args.len() > 1 && !s(1).trim().is_empty() {
                    s(1)
                } else {
                    upload.filename.clone()
                };
                // Sanitize filename to prevent path traversal
                let safe_name: String = raw_name
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                let safe_name = safe_name.trim_start_matches('.');
                let safe_name = if safe_name.is_empty() {
                    "upload.bin".to_string()
                } else {
                    safe_name.to_string()
                };
                let Some(dir) = &web.upload_dir else {
                    return Err(self.err(
                        span,
                        "Uploads require a project directory on disk.",
                        None,
                    ));
                };
                std::fs::create_dir_all(dir).map_err(|e| {
                    self.err(span, format!("Couldn't create uploads folder: {e}"), None)
                })?;
                let target = dir.join(&safe_name);
                std::fs::write(&target, &upload.data)
                    .map_err(|e| self.err(span, format!("Couldn't save upload: {e}"), None))?;
                Value::str(format!("/public/uploads/{safe_name}"))
            }
            "status" => {
                self.need_web(name, span)?;
                self.web.as_mut().unwrap().status = n(0, self)? as u16;
                Value::Null
            }
            "not_found" => {
                self.need_web(name, span)?;
                return self.halt(Response::NotFound);
            }
            "params" => self.get_var("params").unwrap_or(Value::Null),
            _ => unreachable!("unknown built-in {name}"),
        })
    }

    /// Run `f` for one item of a list, with the item's position if it wants that too.
    fn call_item(&mut self, f: &Value, name: &str, item: Value, i: usize, span: Span) -> R<Value> {
        let args = match f {
            Value::Func(c) if c.params.len() > 1 => vec![item, Value::Num(i as f64)],
            Value::Func(_) | Value::Builtin(_) => vec![item],
            _ => {
                return Err(self.err(
                    span,
                    format!("`{name}` needs a function."),
                    Some(format!("Like `$list.{name}($x => print($x))`.")),
                ))
            }
        };
        self.call_value(f, args, None, span)
    }

    /// What to sort, group or add up by: a function, or the name of a field.
    pub(super) fn each_by(&mut self, items: &[Value], by: &Value, span: Span) -> R<Vec<Value>> {
        items
            .iter()
            .enumerate()
            .map(|(i, v)| match by {
                Value::Func(_) | Value::Builtin(_) => {
                    self.call_item(by, "sort_by", v.clone(), i, span)
                }
                field => self.member_or_null(v, &field.display(), span),
            })
            .collect()
    }

    pub(super) fn member_or_null(&mut self, v: &Value, name: &str, span: Span) -> R<Value> {
        match v {
            Value::Record(r) if r.borrow().get("_model").is_some() => self.member(v, name, span),
            v => Ok(v.get(name)),
        }
    }

    /// `visit`, `send` and `log_in`, for tests.
    fn browse(&mut self, name: &str, args: &[Value], span: Span) -> R<Value> {
        let path = args.first().map(Value::display).unwrap_or_default();
        let user = args.first().map(|u| u.get("id"));
        let form = match args.get(1) {
            Some(Value::Record(r)) => as_form(&r.borrow()),
            _ => vec![],
        };
        let method = args
            .get(2)
            .map_or("POST".into(), |m| m.display().to_uppercase());
        let Some(browser) = self.browser.as_mut() else {
            return Err(self.err(
                span,
                format!("`{name}` only works inside a `test \"...\" {{ ... }}` block."),
                Some("Run your tests with `rebecca test`.".into()),
            ));
        };
        if name == "log_in" {
            return match user.and_then(|id| id.as_num()) {
                Some(id) => {
                    browser.log_in(id as u64);
                    Ok(Value::Null)
                }
                None => Err(self.err(
                    span,
                    "`log_in` needs a user.",
                    Some("Like `log_in(User.create({ email: \"a@b.co\", password: \"12345678\" }))`.".into()),
                )),
            };
        }
        if !path.starts_with('/') {
            return Err(self.err(
                span,
                format!("`{name}` needs a path on your site, like \"/\"."),
                None,
            ));
        }
        let reply = if name == "visit" {
            browser.request("GET", &path, vec![])
        } else {
            browser.request(&method, &path, form)
        };
        Ok(reply.into_value())
    }

    /// Give a field its value and error message, from the form's record unless it has its own.
    fn fill(&self, node: Node, name: &str, value: Option<&Value>) -> Node {
        let value = value.cloned().unwrap_or_else(|| self.filling.get(name));
        // A related record is chosen by its id.
        let value = match value.get("id") {
            Value::Null => value.display(),
            id => id.display(),
        };
        let error = self.filling.get("errors").get(name).display();
        node.attr("value", value).attr("error", error)
    }

    fn here(&self) -> String {
        self.web
            .as_ref()
            .map(|w| w.path.clone())
            .unwrap_or_default()
    }

    /// Add an element to the page. `named` holds its options and one-off styles, and `class` the
    /// named styles from `card.fancy`.
    fn ui_builtin(
        &mut self,
        name: &str,
        mut args: Vec<Value>,
        mut named: Vec<Named>,
        class: String,
        block: Option<&Block>,
        span: Span,
    ) -> R<Value> {
        // `button "Delete", post: "/posts/1/delete"` is a form with one button in it.
        let mut post = None;
        if name == "button" {
            if let Some(i) = named.iter().position(|(n, _, _)| n == "post") {
                post = Some(named.remove(i).1.display());
            }
        }
        if let Some((_, options)) = OPTIONS.iter().find(|(n, _)| *n == name) {
            named.retain(|(key, value, _)| {
                let Some((_, at)) = options.iter().find(|(k, _)| k == key) else {
                    return true;
                };
                // `form "/search", ...` puts the address first when there's no model.
                let about = matches!(args.first(), Some(Value::Model(_) | Value::Record(_)));
                let at = if name == "form" && key == "to" && !about {
                    0
                } else {
                    *at
                };
                if args.len() <= at {
                    args.resize(at + 1, Value::Null);
                }
                args[at] = value.clone();
                false
            });
        }
        // A chart's color is for its bars and lines, not its words.
        let mut mark = String::new();
        if name == "chart" {
            if let Some(i) = named.iter().position(|(n, _, _)| n == "color") {
                let css = self.inline_style(&[named.remove(i)])?;
                mark = css.replacen("color:", "--mark:", 1);
            }
        }
        let style = if named.is_empty() {
            mark
        } else {
            mark + &self.inline_style(&named)?
        };
        let given = |i: usize| args.get(i).filter(|v| !matches!(v, Value::Null));
        let s = |i: usize| given(i).map(Value::display).unwrap_or_default();
        let mut node = match name {
            "page" => {
                self.title = s(0);
                self.about = (s(1), s(2));
                self.page_look = Node {
                    class,
                    style,
                    ..Node::default()
                };
                if let Some(b) = block {
                    self.in_page += 1;
                    let flow = self.exec_block(b);
                    self.in_page -= 1;
                    if let Flow::Return(v) = flow? {
                        return Ok(v);
                    }
                }
                return Ok(Value::Null);
            }
            "children" => {
                let nodes = self.children.last().cloned().unwrap_or_default();
                self.ui.last_mut().unwrap().extend(nodes);
                return Ok(Value::Null);
            }
            "heading" | "subheading" | "text" | "muted" | "small" | "strong" | "code" | "quote"
            | "item" | "empty" | "avatar" => Node::text(static_name(name), s(0)),
            "grid" if given(0).is_some() => Node::new("columns").attr("n", s(0)),
            "columns" => Node::new("columns").attr("n", s(0)),
            "live" => Node::new("live"),
            "card" | "grid" | "row" | "stack" | "center" | "narrow" | "box" | "list" | "spacer"
            | "divider" => {
                let mut node = Node::new(static_name(name));
                // `card "Some text"` and `box "Some text"` do what they look like.
                if let Some(v) = given(0) {
                    if name == "list" && matches!(v, Value::List(_)) {
                        if let Value::List(items) = v {
                            node.children = items
                                .borrow()
                                .iter()
                                .map(|v| Node::text("item", cell(v)))
                                .collect();
                        }
                    } else if !matches!(name, "spacer" | "divider") {
                        node.children.push(Node::text("text", v.display()));
                    }
                }
                node
            }
            "details" => Node::text("details", s(0)).attr("open", s(1)),
            "popup" => {
                self.popups += 1;
                Node::text("popup", s(0))
                    .attr("tone", s(1))
                    .attr("id", format!("popup-{}", self.popups))
            }
            "badge" | "alert" => Node::text(static_name(name), s(0)).attr("tone", s(1)),
            "section" => {
                let mut node = Node::new("section").attr("title", s(0));
                if given(1).is_some() {
                    node = node.attr("id", s(1));
                }
                node
            }
            "hero" => Node::text("hero", s(0)).attr("subtitle", s(1)),
            "stat" => Node::text("stat", s(0)).attr("value", s(1)),
            "progress" => {
                let val = given(0).and_then(Value::as_num).unwrap_or(0.0);
                let max = given(1).and_then(Value::as_num).unwrap_or(100.0).max(1.0);
                let pct = ((val / max) * 100.0).clamp(0.0, 100.0);
                Node::text("progress", s(2))
                    .attr("value", format!("{pct:.1}"))
                    .attr("raw", format_num(val))
                    .attr("max", format_num(max))
            }
            "link" => match (given(1), block) {
                (Some(to), _) => Node::text("link", s(0)).attr("href", to.display()),
                // `link "/posts/1" { ... }` makes everything inside clickable.
                (None, Some(_)) => Node::new("link").attr("href", s(0)),
                (None, None) => Node::text("link", s(0)).attr("href", s(0)),
            },
            "button" => match post {
                Some(to) => {
                    let mut form = Node::new("form")
                        .attr("action", to)
                        .attr("csrf", self.csrf());
                    form.class = "bare".into();
                    form.children.push(Node {
                        class,
                        style,
                        ..Node::text("submit", s(0)).attr("tone", s(2))
                    });
                    return self.push_node(form, block);
                }
                None => Node::text("button", s(0))
                    .attr("href", s(1))
                    .attr("tone", s(2)),
            },
            "image" => Node::new("image").attr("src", s(0)).attr("alt", s(1)),
            "submit" => Node::text(
                "submit",
                if given(0).is_some() {
                    s(0)
                } else {
                    "Save".into()
                },
            )
            .attr("tone", s(1)),
            "field" | "textarea" | "checkbox" => {
                let fname = s(0);
                let label = if s(1).is_empty() {
                    humanize(&fname)
                } else {
                    s(1)
                };
                let mut node = Node::text("field", label).attr("name", fname);
                node = match name {
                    "textarea" => node.attr("control", "textarea"),
                    "checkbox" => node.attr("control", "checkbox"),
                    _ => node.attr("type", s(2)),
                };
                node = self.fill(node, &s(0), given(if name == "field" { 3 } else { 2 }));
                if name != "checkbox" {
                    node = node.attr("placeholder", s(4)).attr("required", s(5));
                }
                node
            }
            "select" => {
                let label = if s(1).is_empty() {
                    humanize(&s(0))
                } else {
                    s(1)
                };
                let mut node = Node::text("field", label)
                    .attr("name", s(0))
                    .attr("control", "select");
                node = self.fill(node, &s(0), given(3));
                node.children = match given(2) {
                    Some(Value::List(l)) => {
                        l.borrow()
                            .iter()
                            .map(|v| match v {
                                // Saved records work as options: their name, sending their id.
                                Value::Record(_) => Node::text("option", cell(v))
                                    .attr("value", v.get("id").display()),
                                v => Node::text("option", v.display()),
                            })
                            .collect()
                    }
                    // `{ s: "Small", l: "Large" }`
                    Some(Value::Record(r)) => r
                        .borrow()
                        .fields
                        .iter()
                        .map(|(k, v)| Node::text("option", v.display()).attr("value", k.clone()))
                        .collect(),
                    _ => vec![],
                };
                node
            }
            "table" => {
                let rows = match given(0) {
                    Some(Value::List(l)) => l.borrow().clone(),
                    _ => vec![],
                };
                let cols: Vec<String> = match given(1) {
                    Some(Value::List(c)) => c.borrow().iter().map(Value::display).collect(),
                    _ => rows
                        .first()
                        .map(|r| match r {
                            Value::Record(r) => r
                                .borrow()
                                .fields
                                .iter()
                                .map(|(k, _)| k.clone())
                                .filter(|k| {
                                    !k.starts_with('_') && k != "created_at" && k != "updated_at"
                                })
                                .collect(),
                            _ => vec!["value".into()],
                        })
                        .unwrap_or_default(),
                };
                let mut table = Node::new("table");
                let mut head = Node::new("tr");
                head.children = cols.iter().map(|c| Node::text("th", humanize(c))).collect();
                table.children.push(head);
                for r in &rows {
                    let mut tr = Node::new("tr");
                    for c in &cols {
                        let text = if matches!(r, Value::Record(_)) {
                            cell(&self.member_or_null(r, c, span)?)
                        } else {
                            r.display()
                        };
                        tr.children.push(Node::text("td", text));
                    }
                    table.children.push(tr);
                }
                table
            }
            "chart" => {
                // `chart "Sales", $sales` reads well too.
                if matches!(args.first(), Some(Value::Str(_))) && args.len() > 1 {
                    args.swap(0, 1);
                }
                let mut rest = args.into_iter();
                let data = rest.next().unwrap_or_default();
                let mut next = || rest.next().unwrap_or_default();
                let wish = Wish {
                    title: next().display(),
                    kind: next().display(),
                    x: next(),
                    y: next(),
                    count: next(),
                    unit: next().display(),
                };
                let chart = self.chart(&data, wish, span)?;
                Node {
                    chart: Some(Box::new(chart)),
                    ..Node::new("chart")
                }
            }
            "markdown" => Node::text("markdown", s(0)),
            "pagination" => {
                let base = s(1);
                let sep = if base.contains('?') { "&" } else { "?" };
                let page_val = args.first().cloned().unwrap_or(Value::Null);
                let page = page_val.get("page").as_num().unwrap_or(1.0) as usize;
                let total_pages =
                    page_val.get("total_pages").as_num().unwrap_or(1.0).max(1.0) as usize;
                let mut node = Node::new("pagination")
                    .attr("page", page.to_string())
                    .attr("total_pages", total_pages.to_string());
                if page > 1 {
                    node = node.attr("prev", format!("{base}{sep}page={}", page - 1));
                }
                if page < total_pages {
                    node = node.attr("next", format!("{base}{sep}page={}", page + 1));
                }
                node
            }
            "form" => {
                let node = Node {
                    class,
                    style,
                    ..Node::new("form")
                };
                // `form $post` edits a saved record. `form Post` makes a new one.
                let model = match given(0) {
                    Some(Value::Model(m)) => Some((m.to_string(), args.get(2).cloned())),
                    Some(r @ Value::Record(_)) => match r.get("_model") {
                        Value::Str(m) => Some((m.to_string(), Some(r.clone()))),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some((m, record)) = model {
                    let to = given(1).map_or_else(|| self.here(), Value::display);
                    return self.model_form(&m, to, &record.unwrap_or(Value::Null), node, block);
                }
                let to = given(0).map_or_else(|| self.here(), Value::display);
                let mut node = node.attr("action", to).attr("csrf", self.csrf());
                for extra in args.iter().skip(1) {
                    let opt = extra.display().to_lowercase();
                    match opt.as_str() {
                        "put" | "patch" | "delete" => node = node.attr("method", opt),
                        "multipart" => node = node.attr("enctype", "multipart"),
                        // Search boxes: what was typed goes in the address.
                        "get" => node = node.attr("search", "true"),
                        _ => {}
                    }
                }
                let record = args.get(2).cloned().unwrap_or_default();
                let outer = std::mem::replace(&mut self.filling, record);
                let done = self.push_node(node, block);
                self.filling = outer;
                return done;
            }
            _ => return Err(self.err(span, format!("`{name}` isn't an element."), None)),
        };
        node.class = class;
        node.style = style;
        self.push_node(node, block)
    }
}

/// An order for any two values: nothing, then yes/no, then numbers, then text.
fn compare(a: &Value, b: &Value) -> std::cmp::Ordering {
    let rank = |v: &Value| match v {
        Value::Null => 0,
        Value::Bool(_) => 1,
        Value::Num(_) => 2,
        _ => 3,
    };
    match (a, b) {
        (Value::Num(x), Value::Num(y)) => x.total_cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        _ if rank(a) != rank(b) => rank(a).cmp(&rank(b)),
        _ => a.display().to_lowercase().cmp(&b.display().to_lowercase()),
    }
}

fn random_below(n: usize) -> usize {
    u64::from_le_bytes(super::crypto::random_bytes(8).try_into().unwrap()) as usize % n
}

fn static_name(name: &str) -> &'static str {
    UI_BUILTINS
        .iter()
        .copied()
        .find(|n| *n == name)
        .unwrap_or("box")
}

fn article(word: &str) -> &'static str {
    if word == "text" {
        "some"
    } else if word.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    }
}

pub(super) fn cell(v: &Value) -> String {
    match v {
        Value::Bool(true) => "Yes".into(),
        Value::Bool(false) => "No".into(),
        Value::List(l) => l
            .borrow()
            .iter()
            .map(Value::display)
            .collect::<Vec<_>>()
            .join(", "),
        Value::Record(r) => r
            .borrow()
            .get("name")
            .or(r.borrow().get("title"))
            .or(r.borrow().get("email"))
            .map(Value::display)
            .unwrap_or_default(),
        other => other.display(),
    }
}

fn strip_private(v: &Value) -> Value {
    match v {
        Value::Record(r) => Value::record(
            r.borrow()
                .fields
                .iter()
                .filter(|(k, _)| !k.starts_with('_'))
                .map(|(k, v)| (k.clone(), strip_private(v)))
                .collect(),
        ),
        Value::List(l) => Value::list(l.borrow().iter().map(strip_private).collect()),
        other => other.clone(),
    }
}

pub fn humanize(name: &str) -> String {
    let spaced: String = name
        .chars()
        .enumerate()
        .flat_map(|(i, c)| {
            let sep = (c == '_' || (i > 0 && c.is_ascii_uppercase())).then_some(' ');
            sep.into_iter()
                .chain((c != '_').then_some(c.to_ascii_lowercase()))
        })
        .collect();
    let mut chars = spaced.trim().chars();
    match chars.next() {
        Some(f) => f.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

pub fn slugify(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

fn ago(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    let (n, unit) = match s {
        0..=44 => return "just now".into(),
        45..=3599 => ((s + 30) / 60, "minute"),
        3600..=86_399 => ((s + 1800) / 3600, "hour"),
        86_400..=2_591_999 => ((s + 43_200) / 86_400, "day"),
        2_592_000..=31_535_999 => (s / 2_592_000, "month"),
        _ => (s / 31_536_000, "year"),
    };
    let n = n.max(1);
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// Civil date from a Unix timestamp (UTC), Howard Hinnant's algorithm.
pub fn civil(t: f64) -> (i64, u32, u32, u32, u32) {
    let secs = t.floor() as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d, (rem / 3600) as u32, (rem % 3600 / 60) as u32)
}

fn format_date(t: f64, fmt: &str) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let (y, m, d, hh, mm) = civil(t);
    let mut out = String::new();
    let mut chars = fmt.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('Y') => out.push_str(&y.to_string()),
            Some('m') => out.push_str(&format!("{m:02}")),
            Some('d') => out.push_str(&format!("{d:02}")),
            Some('e') => out.push_str(&d.to_string()),
            Some('B') => out.push_str(MONTHS[m as usize - 1]),
            Some('b') => out.push_str(&MONTHS[m as usize - 1][..3]),
            Some('H') => out.push_str(&format!("{hh:02}")),
            Some('M') => out.push_str(&format!("{mm:02}")),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

/// Run a script (no routes) and return what it printed.
pub fn run_script(src: &str) -> Result<String, String> {
    let parsed = super::parser::parse(src);
    if let Some(e) = parsed.errors.first() {
        return Err(e.message.clone());
    }
    let mut out = Vec::new();
    {
        let mut it = Interp::new(&mut out, Arc::new(Db::memory()));
        it.run_file("script.rebecca", &parsed.program)
            .map_err(|e| e.message)?;
    }
    Ok(String::from_utf8(out).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str) -> String {
        run_script(src).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn the_chill_semantics_are_sane() {
        let out = run(r#"
#define CHILL
print("5" + 1)
print(5 - 1, 0.1 * 3 == 0.3, "0" == false, "Rebecca"[0])
$names = ["ada", "grace", "linus"]
for $i, $n in $names { print($i, $n.upper()) }
print($names.map(fn($n) { return len($n) }).sum())
if $names.contains("ada") and not false { print("yes") } else { print("no") }
fn fact($n) { if $n <= 1 { return 1 } return $n * fact($n - 1) }
print(fact(10))
$p = { name: "Rebecca", tags: ["chill"] }
$p.tags.push("fast")
print("{$p.name} is {join($p.tags)}")
"#);
        assert_eq!(out, "51\n4 true false R\n0 ADA\n1 GRACE\n2 LINUS\n13\nyes\n3628800\nRebecca is chill, fast\n");
    }

    /// Things people type before they've read anything, and what they expect to see.
    #[test]
    fn first_guesses_work() {
        for (code, want) in [
            ("print 0.1 + 0.2", "0.3"),
            ("print -5", "-5"),
            ("print -5.abs, (-5).abs, -2 ** 2", "5 5 -4"),
            ("print (5 > 3) ? \"a\" : \"b\"", "a"),
            ("print (1 + 2) * 3", "9"),
            ("print(1 + 2)", "3"),
            ("print (1, 2)", "1 2"),
            ("print !true, not true", "false false"),
            ("print 2 ** 3 ** 2, 1e3", "512 1000"),
            (
                "$n = \"Al\"\nprint \"Hi $n, $n.upper. That's $5.\"",
                "Hi Al, AL. That's $5.",
            ),
            ("$n = \"Al\"\nprint 'Hi $n', \"\\$n\"", "Hi Al $n"),
            ("print 5 is 5, 5 is not 5, 5 == \"5\"", "true false true"),
            ("$u = { name: \"Al\" }\nprint $u.name is \"Al\"", "true"),
            (
                "$x = 5\nprint 1 < $x < 9, 1 < $x < 4, 9 >= $x >= 5",
                "true false true",
            ),
            (
                "$l = [1, 2, 3]\nprint $l[0..1], $l[1..9], \"hello\"[1..3]",
                "[1, 2] [2, 3] ell",
            ),
            ("print [1, 2].length(), \"abc\".size()", "2 3"),
            ("repeat 2 times { print \"x\" }", "x\nx"),
            ("try { throw \"x\" } catch ($e) { print $e }", "x"),
            (
                "$a = \"3.50\"\nprint $a * 2, $a - 1, $a > 3, 10 / $a > 2",
                "7 2.5 true true",
            ),
            ("print \"-\" * 3, \"0\" + 7, \"n\" + 7", "--- 07 n7"),
            (
                "print sum([\"1\", 2]), max(\"3\", 10), round(\"2.6\")",
                "3 10 3",
            ),
            (
                "print 3 in [\"3\"], match \"5\" { 5 => \"five\", else => \"?\" }",
                "true five",
            ),
            (
                "fn loop($n) { $n * 2 }\nprint loop(4)\n$y = loop 5\nprint $y",
                "8\n10",
            ),
        ] {
            assert_eq!(run(code).trim_end(), want, "{code}");
        }
    }

    #[test]
    fn adding_a_number_to_text_that_looks_like_one_asks_which() {
        let parsed = super::super::parser::parse("$form = { age: \"36\" }\nprint $form.age + 1");
        let mut out = Vec::new();
        let mut it = Interp::new(&mut out, Arc::new(Db::memory()));
        let e = it.run_file("x.rebecca", &parsed.program).unwrap_err();
        assert!(e.message.contains("add these up or join them"), "{e:?}");
        assert!(e.hint.unwrap().contains("num($form.age)"));
        assert!(run_script("$s = \"1\"\n$s += 2").is_err());
        assert_eq!(run("$s = \"a\"\n$s += 2\nprint $s"), "a2\n");
    }

    #[test]
    fn errors_point_at_the_problem_with_a_hint() {
        let err = run_script("$total = 1\nprint($totl)").unwrap_err();
        assert!(err.contains("$totl"), "{err}");
        let parsed = super::super::parser::parse("prnt(1)");
        let mut out = Vec::new();
        let mut it = Interp::new(&mut out, Arc::new(Db::memory()));
        let e = it.run_file("x.rebecca", &parsed.program).unwrap_err();
        assert_eq!(e.hint.as_deref(), Some("Did you mean `print`?"));
        assert_eq!(e.span.line, 0);
    }

    #[test]
    fn models_validate_and_store() {
        let out = run(r#"
model Todo { title: text required, done: bool, priority: number }
$bad = Todo.create({ title: "", priority: "high" })
print($bad.errors.title, $bad.errors.priority)
$t = Todo.create({ title: "Ship it", priority: "2", hacked: "ignored" })
print($t.id, $t.priority + 1, has($t, "hacked"))
Todo.update($t.id, { done: "on" })
print(Todo.find(1).done, Todo.count(), len(Todo.where({ done: true })))
"#);
        assert_eq!(
            out,
            "Title is required. Priority must be a number.\n1 3 false\ntrue 1 1\n"
        );
    }

    #[test]
    fn functions_give_back_their_last_line() {
        let out = run(r#"
fn double($n) { $n * 2 }
fn sign($n) { if $n < 0 { "minus" } else { "plus" } }
fn greet($name = "you", $loud = false) { $loud ? "HI {$name}" : "hi {$name}" }
$add = ($a, $b) => $a + $b
print double(4), sign(-1), sign(1), $add(2, 3)
print greet(), greet("Ada"), greet(loud: true), greet("Bo", loud: true)
"#);
        assert_eq!(out, "8 minus plus 5\nhi you hi Ada HI you HI Bo\n");
        let e = run_script("fn greet($name) { $name }\ngreet(nam: 1)").unwrap_err();
        assert!(e.contains("doesn't take `nam`"), "{e}");
    }

    #[test]
    fn match_ranges_spread_and_safe_access() {
        let out = run(r#"
fn grade($n) {
  match $n {
    90..100 => "A"
    80..89, 70..79 => "B"
    else => "C"
  }
}
print grade(95), grade(72), grade(3)
$size = match { 5 > 9 => "big", else => "small" }
print $size, 1..5
$a = [1, 2]
$user = { name: "Ada", ...{ age: 36 } }
print [0, ...$a, 3], $user.age, $nobody?.name ?? "nobody", 2 in $a, 9 not in $a, "age" in $user
$x = 10
$x *= 3
$x /= 2
$x++
print $x
repeat 3 { $x-- }
print $x
"#
        .replace("$nobody?", "$user.boss?")
        .as_str());
        assert_eq!(
            out,
            "A B C\nsmall [1, 2, 3, 4, 5]\n[0, 1, 2, 3] 36 nobody true true true\n16\n13\n"
        );
    }

    #[test]
    fn list_helpers_take_a_field_or_a_function() {
        let out = run(r#"
$pets = [
  { name: "Rex", kind: "dog", age: 3 },
  { name: "Tom", kind: "cat", age: 9 },
  { name: "Ada", kind: "dog", age: 5 },
]
print $pets.map(.name), $pets.filter(.age > 4).len(), $pets.reject(.kind == "dog").len()
print $pets.sort(.age, "desc").map(.name), $pets.sort_by("name").first().name
print $pets.sum(.age), $pets.avg($p => $p.age).round(1), $pets.max_by(.age).name
print $pets.group_by(.kind).keys(), $pets.find(.age == 5).name, $pets.index_of($pets[1])
print [1, 2, 3].reduce(0, ($sum, $n) => $sum + $n), [[1], [2, 3]].flatten(), (1..5).chunk(2)
print [3, 1, 2].sort(), (1..4).take(2), (1..4).skip(2), [1, null, 2].compact(), [1, 2, 1].remove(1)
print "ada lovelace".title_case(), percent(1, 4), 12.clamp(0, 10), parse_json("[1, true]")
print merge({ a: 1 }, { b: 2 })
$total = 0
$pets.each($p => $total += $p.age)
print $total
["a", "b"].each(($x, $i) => print($i, $x))
"#);
        assert_eq!(
            out,
            "[\"Rex\", \"Tom\", \"Ada\"] 2 1\n[\"Tom\", \"Ada\", \"Rex\"] Ada\n17 5.7 Tom\n\
             [\"dog\", \"cat\"] Ada 1\n6 [1, 2, 3] [[1, 2], [3, 4], [5]]\n\
             [1, 2, 3] [1, 2] [3, 4] [1, 2] [2]\nAda Lovelace 25% 10 [1, true]\n\
             {a: 1, b: 2}\n17\n0 a\n1 b\n"
        );
    }

    #[test]
    fn closures_remember_their_own_turn_of_a_loop() {
        let out = run(
            "$fs = []\nfor $n in 1..3 { $fs.push(() => $n) }\nprint $fs.map($f => $f())\nprint $n",
        );
        assert_eq!(out, "[1, 2, 3]\n3\n");
        // A function's variables are its own, even when the name is taken outside.
        let out = run("$x = 1\nfn f() { $x = 2 }\nf()\nprint $x");
        assert_eq!(out, "1\n");
    }

    #[test]
    fn names_from_other_languages_get_a_hint() {
        for (src, hint) in [
            ("println(1)", "`print`"),
            ("$l = []\n$l.append(1)", "`.push()`"),
            ("h1 \"Hi\"", "`heading`"),
        ] {
            let parsed = super::super::parser::parse(src);
            let mut out = Vec::new();
            let mut it = Interp::new(&mut out, Arc::new(Db::memory()));
            let e = it.run_file("x.rebecca", &parsed.program).unwrap_err();
            assert!(e.hint.unwrap_or_default().contains(hint), "{src}");
        }
    }

    #[test]
    fn models_have_defaults_choices_and_relations() {
        let out = run(r#"
model Author { name: text required }
model Book { title: text required, mood: choice("happy", "sad") = "happy", stars: number = 3, author: Author }
$ada = Author.create(name: "Ada")
$b = Book.create { title: "Notes", author: $ada }
print $b.mood, $b.stars, $b.author.name, $ada.books.map(.title)
print Book.create(title: "X", mood: "bored").errors.mood
$b.stars = 5
$b.save()
print Book.find(1).stars, Book.where(.stars > 4).len()
$b.update(title: "")
print $b.errors.title
print Author.find_or_create({ name: "Ada" }).id, Author.count()
print $b.delete(), Book.count()
"#);
        assert_eq!(
            out,
            "happy 3 Ada [\"Notes\"]\nPick one of happy, sad.\n5 1\nTitle is required.\n1 1\ntrue 0\n"
        );
        for (src, hint) in [
            ("Pet.where({ nmae: 1 })", "`name`"),
            ("print Pet.create({ name: \"a\" }).nam", "`name`"),
        ] {
            let src = format!("model Pet {{ name: text }}\n{src}");
            let parsed = super::super::parser::parse(&src);
            let mut out = Vec::new();
            let mut it = Interp::new(&mut out, Arc::new(Db::memory()));
            let e = it.run_file("x.rebecca", &parsed.program).unwrap_err();
            assert!(e.hint.unwrap_or_default().contains(hint), "{src}");
        }
    }

    #[test]
    fn expect_says_what_it_got() {
        let e = run_script("expect 1 + 1 == 3").unwrap_err();
        assert_eq!(e, "Expected 2 to be 3.");
        let e = run_script("expect \"z\" in [\"a\"]").unwrap_err();
        assert_eq!(e, "Expected \"z\" to be in [\"a\"].");
        run("expect [1] == [1]\nexpect not false");
    }

    #[test]
    fn runaway_code_is_stopped() {
        for src in [
            "while true { }",
            "repeat 1000000000 { }",
            "fn f() { f() }\nf()",
        ] {
            let run = move || run_script(src).unwrap_err();
            let e = std::thread::Builder::new()
                .stack_size(super::super::web::STACK)
                .spawn(run)
                .unwrap()
                .join()
                .unwrap();
            assert!(
                e.contains("too long") || e.contains("calling itself"),
                "{e}"
            );
        }
    }

    #[test]
    fn a_record_can_follow_a_name_without_brackets() {
        assert_eq!(run("fn show($r) { print $r.a }\nshow { a: 1 }"), "1\n");
        assert_eq!(run("fn show($r) { print $r.a }\nshow {\n  a: 2\n}"), "2\n");
        assert_eq!(run("fn twice() { children }\ntwice { print 3 }"), "3\n");
    }

    #[test]
    fn dates_and_formatting() {
        assert_eq!(format_date(0.0, "%Y-%m-%d %H:%M"), "1970-01-01 00:00");
        assert_eq!(
            format_date(1_766_275_200.0, "%B %e, %Y"),
            "December 21, 2025"
        );
        assert_eq!(run("print(money(1234567.5), plural(1, \"post\"), plural(3, \"story\"), slug(\"Hello, World!\"))"), "$1,234,567.50 1 post 3 stories hello-world\n");
    }

    #[test]
    fn try_catch_file_io_and_imports_work() {
        let dir = std::env::temp_dir().join(format!(
            "rebecca-chill-io-{}",
            super::super::crypto::token()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let helper = dir.join("helper.rebecca");
        std::fs::write(&helper, "#define CHILL\nfn triple($n) { return $n * 3 }\n").unwrap();
        let data_file = dir.join("hello.txt");
        let main_file = dir.join("main.rebecca");
        let src = format!(
            "#define CHILL\n\
             import \"helper.rebecca\"\n\
             import \"helper.rebecca\"\n\
             print(triple(7))\n\
             write_file(\"{}\", \"rebecca-io\")\n\
             print(file_exists(\"{}\"))\n\
             print(read_file(\"{}\"))\n\
             try {{\n\
               throw \"custom boom\"\n\
             }} catch $e {{\n\
               print(\"caught:\" + $e)\n\
             }}\n\
             try {{\n\
               $x = 1 / 0\n\
             }} catch $e {{\n\
               print(\"div0:\" + contains($e, \"zero\"))\n\
             }}\n",
            data_file.display(),
            data_file.display(),
            data_file.display()
        );
        std::fs::write(&main_file, &src).unwrap();
        let parsed = super::super::parser::parse(&src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let mut buf = Vec::new();
        let mut it = Interp::new(&mut buf, Arc::new(Db::memory()));
        it.run_file(&main_file.display().to_string(), &parsed.program)
            .unwrap();
        let out = String::from_utf8(buf).unwrap();
        assert_eq!(
            out.lines().collect::<Vec<_>>(),
            vec![
                "21",
                "true",
                "rebecca-io",
                "caught:custom boom",
                "div0:true"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn brackets_are_optional_when_empty() {
        let src = r#"
model Pet { name: text required }
Pet.create name: "Rex"
print Pet.count, Pet.first.name, "ada".upper, [3, 1, 2].sort.last, ["a", "b"].map(.upper)
$pet = Pet.first
$pet.name = "Max"
$pet.save
print Pet.first.name, { a: 1, b: 2 }.keys
$pet.delete
print Pet.count
"#;
        assert_eq!(
            run_script(src).unwrap(),
            "1 Rex ADA 3 [\"A\", \"B\"]\nMax [\"a\", \"b\"]\n0\n"
        );
        let err = run_script("print \"a\".uper").unwrap_err();
        assert!(err.contains("doesn't have a `.uper()` method"), "{err}");
    }
}
