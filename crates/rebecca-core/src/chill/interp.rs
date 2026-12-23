//! Tree-walking interpreter for chill-mode Rebecca.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write;
use std::rc::Rc;
use std::sync::Arc;

use super::ast::*;
use super::db::{now_secs, row_get, Data, Db, Row, WriteError};
use super::ui::Node;
use super::value::{format_num, to_json, Closure, Value};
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

type R<T> = Result<T, Unwind>;

enum Flow {
    Normal,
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
}

pub struct RouteEntry {
    pub def: RouteDef,
    pub file: Rc<str>,
}

pub struct Interp<'o> {
    pub globals: HashMap<String, Value>,
    pub models: HashMap<String, ModelDef>,
    pub routes: Vec<RouteEntry>,
    pub config: AppConfig,
    scopes: Vec<HashMap<String, Value>>,
    frame_base: usize,
    out: &'o mut dyn Write,
    ui: Vec<Vec<Node>>,
    pub title: String,
    pub web: Option<WebCtx>,
    pub db: Arc<Db>,
    pub dev: bool,
    /// When serving, top-level code other than declarations runs once at startup, not per request.
    pub declarations_only: bool,
    pub file: Rc<str>,
    imported: std::collections::HashSet<std::path::PathBuf>,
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
    "row",
    "stack",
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
    "find",
    "count",
    "any",
    "all",
    "type",
    "json",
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
        Interp {
            globals: HashMap::new(),
            models: HashMap::new(),
            routes: Vec::new(),
            config: AppConfig {
                name: "My Rebecca App".into(),
                accent: ACCENTS[0].1.into(),
                ..Default::default()
            },
            scopes: vec![HashMap::new()],
            frame_base: 0,
            out,
            ui: vec![Vec::new()],
            title: String::new(),
            web: None,
            db,
            dev: true,
            declarations_only: false,
            file: Rc::from("app.rebecca"),
            imported: std::collections::HashSet::new(),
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

    fn err(&self, span: Span, message: impl Into<String>, hint: Option<String>) -> Unwind {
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
        for stmt in program {
            match stmt {
                Stmt::Fn(_) | Stmt::Model(_) | Stmt::Route(_) => {}
                Stmt::Assign { .. } => {}
                Stmt::Expr(Expr::Call { callee, .. }) if matches!(&**callee, Expr::Ident(n, _) if matches!(n.as_str(), "app" | "nav" | "auth")) =>
                    {}
                _ if self.declarations_only => continue,
                _ => {}
            }
            match self.exec(stmt) {
                Ok(_) => {}
                Err(Unwind::Error(e)) => return Err(e),
                Err(Unwind::Halt) => return Ok(()),
            }
        }
        Ok(())
    }

    /// After every file is loaded: add the built-in User model when `auth` is on.
    pub fn finish_setup(&mut self) {
        if !self.config.auth {
            return;
        }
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
        self.scopes.push(HashMap::new());
        self.frame_base = self.scopes.len() - 1;
        for (k, v) in path_params {
            self.set_var(k, Value::str(v));
        }
        if let Some(web) = &self.web {
            let pairs = |list: &[(String, String)]| {
                Value::record(
                    list.iter()
                        .map(|(k, v)| (k.clone(), Value::str(v)))
                        .collect(),
                )
            };
            let (form, query, params) = (pairs(&web.form), pairs(&web.query), pairs(&web.params));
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
            self.set_var("form", form);
            self.set_var("query", query);
            self.set_var("params", params);
            self.set_var("files", files);
        }
        let result = self.exec_block(&route.body);
        match result {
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

    fn get_var(&self, name: &str) -> Option<Value> {
        for scope in self.scopes[self.frame_base..].iter().rev() {
            if let Some(v) = scope.get(name) {
                return Some(v.clone());
            }
        }
        self.scopes[0].get(name).cloned()
    }

    fn set_var(&mut self, name: &str, value: Value) {
        for scope in self.scopes[self.frame_base..].iter_mut().rev() {
            if let Some(slot) = scope.get_mut(name) {
                *slot = value;
                return;
            }
        }
        self.scopes
            .last_mut()
            .unwrap()
            .insert(name.to_string(), value);
    }

    fn visible_vars(&self) -> Vec<(String, Value)> {
        let mut out: HashMap<String, Value> = self.scopes[0].clone();
        for scope in &self.scopes[self.frame_base..] {
            out.extend(scope.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        out.into_iter().collect()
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
            Stmt::Expr(e) => {
                self.eval(e)?;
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
                    let bop = if *op == AssignOp::Add {
                        BinOp::Add
                    } else {
                        BinOp::Sub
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
            Stmt::While { cond, body, .. } => {
                while self.eval(cond)?.truthy() {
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
                for (i, v) in items {
                    if let Some(idx) = index {
                        self.set_var(idx, i);
                    }
                    self.set_var(var, v);
                    match self.exec_block(body)? {
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                        _ => {}
                    }
                }
            }
            Stmt::Fn(f) => {
                let closure = Closure {
                    name: f.name.clone(),
                    params: f.params.clone(),
                    body: f.body.clone(),
                    captured: vec![],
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
            } => match self.exec_block(body) {
                Ok(flow) => return Ok(flow),
                Err(Unwind::Halt) => return Err(Unwind::Halt),
                Err(Unwind::Error(e)) => {
                    if let Some(var) = catch_var {
                        self.set_var(var, Value::str(e.message));
                    }
                    return self.exec_block(catch_body);
                }
            },
            Stmt::Throw(expr, span) => {
                let v = self.eval(expr)?;
                return Err(self.err(*span, v.display(), None));
            }
            Stmt::Import(rel, span) => {
                let base = std::path::Path::new(&*self.file)
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or_else(|| std::path::Path::new("."));
                let target = base.join(rel);
                let key = std::fs::canonicalize(&target).unwrap_or_else(|_| target.clone());
                if !self.imported.insert(key) {
                    return Ok(Flow::Normal);
                }
                let text = std::fs::read_to_string(&target).map_err(|e| {
                    self.err(
                        *span,
                        format!("Couldn't import `{rel}`: {e}"),
                        Some("Check that the file path exists relative to this file.".into()),
                    )
                })?;
                let parsed = super::parser::parse(&text);
                if let Some(err) = parsed.errors.first() {
                    return Err(self.err(
                        *span,
                        format!("Error in imported `{rel}`: {}", err.message),
                        err.hint.clone(),
                    ));
                }
                let prev_file = self.file.clone();
                self.file = Rc::from(target.display().to_string());
                let res = self.exec_block(&parsed.program);
                self.file = prev_file;
                return res;
            }
            Stmt::Model(m) => {
                self.models.insert(m.name.clone(), m.clone());
                self.globals
                    .insert(m.name.clone(), Value::Model(Rc::from(m.name.as_str())));
            }
            Stmt::Route(r) => self.routes.push(RouteEntry {
                def: r.clone(),
                file: self.file.clone(),
            }),
        }
        Ok(Flow::Normal)
    }

    fn assign(&mut self, target: &Expr, v: Value) -> R<()> {
        match target {
            Expr::Var(n, _) => self.set_var(n, v),
            Expr::Member { object, name, span } => match self.eval(object)? {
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
                        StrPiece::Expr(e) => s.push_str(&self.eval(e)?.display()),
                    }
                }
                Value::str(s)
            }
            Expr::Var(n, span) => match self.get_var(n) {
                Some(v) => v,
                None => {
                    let vars = self.visible_vars();
                    let hint = closest(n, vars.iter().map(|(k, _)| k.as_str()))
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
                    out.push(self.eval(i)?);
                }
                Value::list(out)
            }
            Expr::Record(fields, _) => {
                let mut out = Vec::with_capacity(fields.len());
                for (k, v) in fields {
                    out.push((k.clone(), self.eval(v)?));
                }
                Value::record(out)
            }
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
                    BinOp::And | BinOp::Or => return self.eval(right),
                    _ => {}
                }
                let r = self.eval(right)?;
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
            Expr::Member { object, name, span } => {
                let obj = self.eval(object)?;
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
            Expr::Lambda { params, body, .. } => Value::Func(Rc::new(Closure {
                name: "fn".into(),
                params: params.clone(),
                body: body.clone(),
                captured: self.visible_vars(),
                file: self.file.clone(),
            })),
            Expr::Call {
                callee,
                args,
                block,
                span,
            } => self.call_expr(callee, args, block.as_ref(), *span)?,
        })
    }

    fn lookup_name(&self, n: &str, span: Span) -> R<Value> {
        if let Some(v) = self.globals.get(n) {
            return Ok(v.clone());
        }
        if is_builtin(n) {
            return Ok(Value::Builtin(Rc::from(n)));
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
        let hint = closest(n, names).map(|c| format!("Did you mean `{c}`?"));
        Err(self.err(span, format!("`{n}` isn't defined."), hint))
    }

    fn binary(&self, op: BinOp, l: Value, r: Value, span: Span) -> R<Value> {
        use Value::*;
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
            (BinOp::Mul, Str(a), Num(b)) => Value::str(a.repeat(b.max(0.0) as usize)),
            (BinOp::Div | BinOp::Rem, Num(_), Num(b)) if *b == 0.0 => {
                return Err(self.err(span, "You can't divide by zero.", None))
            }
            (BinOp::Div, Num(a), Num(b)) => Num(a / b),
            (BinOp::Rem, Num(a), Num(b)) => Num(a % b),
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
            other => Err(self.err(
                span,
                format!("A {} doesn't have `.{name}`.", other.type_name()),
                None,
            )),
        }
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

    fn call_expr(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        block: Option<&Block>,
        span: Span,
    ) -> R<Value> {
        // `$x.name(...)`: a function stored on a record, a model query, or a built-in with `$x` first.
        if let Expr::Member { object, name, .. } = callee {
            let obj = self.eval(object)?;
            let mut vals = Vec::with_capacity(args.len() + 1);
            for a in args {
                vals.push(self.eval(a)?);
            }
            if let Value::Model(m) = &obj {
                return self.model_method(m, name, vals, span);
            }
            if let Value::Record(r) = &obj {
                let f = r.borrow().get(name).cloned();
                if let Some(f @ (Value::Func(_) | Value::Builtin(_))) = f {
                    return self.call_value(&f, vals, block, span);
                }
            }
            if BUILTINS.contains(&name.as_str()) {
                vals.insert(0, obj);
                return self.builtin(name, vals, block, span);
            }
            let hint =
                closest(name, BUILTINS.iter().copied()).map(|c| format!("Did you mean `.{c}()`?"));
            return Err(self.err(
                span,
                format!("A {} doesn't have a `.{name}()` method.", obj.type_name()),
                hint,
            ));
        }
        let f = self.eval(callee)?;
        let mut vals = Vec::with_capacity(args.len());
        for a in args {
            vals.push(self.eval(a)?);
        }
        self.call_value(&f, vals, block, span)
    }

    pub fn call_value(
        &mut self,
        f: &Value,
        args: Vec<Value>,
        block: Option<&Block>,
        span: Span,
    ) -> R<Value> {
        match f {
            Value::Builtin(name) => self.builtin(&name.clone(), args, block, span),
            Value::Func(c) => {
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
                let mut scope: HashMap<String, Value> = c.captured.iter().cloned().collect();
                for (i, p) in c.params.iter().enumerate() {
                    scope.insert(p.clone(), args.get(i).cloned().unwrap_or(Value::Null));
                }
                let saved_base = self.frame_base;
                let saved_file = std::mem::replace(&mut self.file, c.file.clone());
                self.trace.push((c.name.clone(), span));
                self.scopes.push(scope);
                self.frame_base = self.scopes.len() - 1;
                let result = self.exec_block(&c.body);
                self.scopes.pop();
                self.frame_base = saved_base;
                self.trace.pop();
                self.file = saved_file;
                match result? {
                    Flow::Return(v) => Ok(v),
                    _ => Ok(Value::Null),
                }
            }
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

    // ----- UI -----

    fn push_node(&mut self, mut node: Node, block: Option<&Block>) -> R<Value> {
        if let Some(b) = block {
            self.ui.push(Vec::new());
            let result = self.exec_block(b);
            let kids = self.ui.pop().unwrap();
            node.children.extend(kids);
            if let Flow::Return(v) = result? {
                self.ui.last_mut().unwrap().push(node);
                return Ok(v);
            }
        }
        self.ui.last_mut().unwrap().push(node);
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
        block: Option<&Block>,
    ) -> R<Value> {
        let def = self.models[model].clone();
        let errors = record.get("errors");
        let mut form = Node::new("form")
            .attr("action", action)
            .attr("csrf", self.csrf());
        for f in &def.fields {
            if self.models.contains_key(&f.ty) {
                continue; // filled in by the handler, e.g. the logged-in author
            }
            let label = humanize(&f.name);
            let value = match record.get(&f.name) {
                Value::Null => String::new(),
                v => v.display(),
            };
            let mut node = Node::text("field", label)
                .attr("name", f.name.clone())
                .attr("value", value)
                .attr("error", errors.get(&f.name).display());
            node = match f.ty.as_str() {
                "longtext" => node.attr("control", "textarea"),
                "bool" => node.attr("control", "checkbox"),
                "password" | "email" | "number" | "date" | "url" => node.attr("type", f.ty.clone()),
                _ => node,
            };
            if f.required {
                node = node.attr("required", "true");
            }
            form.children.push(node);
        }
        if let Some(b) = block {
            self.ui.push(Vec::new());
            self.exec_block(b)?;
            form.children.extend(self.ui.pop().unwrap());
        }
        if !form.children.iter().any(|c| c.kind == "submit") {
            let label = if record.get("id").truthy() {
                format!("Save {}", humanize(model).to_lowercase())
            } else {
                format!("Create {}", humanize(model).to_lowercase())
            };
            form.children.push(Node::text("submit", label));
        }
        self.ui.last_mut().unwrap().push(form);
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

    fn model_method(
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
            "find_by" => {
                let rows = self
                    .db
                    .find_by(model, &arg(0).display(), &Data::from_value(&arg(1)));
                rows.first()
                    .map(|r| self.row_value(model, r))
                    .unwrap_or(Value::Null)
            }
            "where" => {
                let Value::Record(filter) = arg(0) else {
                    return Err(self.err(span, format!("`{model}.where` needs a record, like `{model}.where({{ done: false }})`."), None));
                };
                let filter: Vec<(String, Data)> = filter
                    .borrow()
                    .fields
                    .iter()
                    .map(|(k, v)| {
                        let v = if let Value::Record(r) = v {
                            r.borrow().get("id").cloned().unwrap_or(Value::Null)
                        } else {
                            v.clone()
                        };
                        (k.clone(), Data::from_value(&v))
                    })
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
                let input = arg(0);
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
                let page = arg(0).as_num().unwrap_or(1.0).max(1.0) as usize;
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
                    "all", "latest", "count", "first", "last", "find", "find_by", "where",
                    "paginate", "search", "order_by", "create", "update", "delete", "fields",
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
            match a(i) {
                Value::Num(x) => Ok(x),
                other => Err(this.err(
                    span,
                    format!(
                        "`{name}` needs a number here, but got {} {}.",
                        article(other.type_name()),
                        other.type_name()
                    ),
                    None,
                )),
            }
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
            return self.ui_builtin(name, &args, block, span);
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
                let items: Vec<Value> = if let [Value::List(l)] = args.as_slice() {
                    l.borrow().clone()
                } else {
                    args.clone()
                };
                let mut nums = Vec::new();
                for v in &items {
                    match v {
                        Value::Num(x) => nums.push(*x),
                        other => {
                            return Err(self.err(
                                span,
                                format!(
                                    "`{name}` works on numbers, but got {} {}.",
                                    article(other.type_name()),
                                    other.type_name()
                                ),
                                None,
                            ))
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
                let mut items = list(0, self)?.borrow().clone();
                let key = if name == "sort_by" { Some(s(1)) } else { None };
                let desc = s(if name == "sort_by" { 2 } else { 1 }) == "desc";
                let pick = |v: &Value| match &key {
                    Some(k) => v.get(k),
                    None => v.clone(),
                };
                items.sort_by(|x, y| {
                    let (x, y) = (pick(x), pick(y));
                    let o = match (&x, &y) {
                        (Value::Num(p), Value::Num(q)) => {
                            p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal)
                        }
                        _ => x.display().to_lowercase().cmp(&y.display().to_lowercase()),
                    };
                    if desc {
                        o.reverse()
                    } else {
                        o
                    }
                });
                Value::list(items)
            }
            "map" | "filter" | "find" | "count" | "any" | "all" => {
                let items = list(0, self)?.borrow().clone();
                let f = a(1);
                if !matches!(f, Value::Func(_) | Value::Builtin(_)) {
                    if name == "count" && args.len() == 1 {
                        return Ok(Value::Num(items.len() as f64));
                    }
                    return Err(self.err(span, format!("`{name}` needs a function, like `$list.{name}(fn($x) {{ return ... }})`."), None));
                }
                let mut out = Vec::new();
                let mut hits = 0;
                for v in items {
                    let r = self.call_value(&f, vec![v.clone()], None, span)?;
                    match name {
                        "map" => out.push(r),
                        "find" if r.truthy() => return Ok(v),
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
                    "map" | "filter" => Value::list(out),
                    "count" => Value::Num(hits as f64),
                    "any" | "find" => {
                        if name == "any" {
                            Value::Bool(false)
                        } else {
                            Value::Null
                        }
                    }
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
                    let i = u64::from_le_bytes(super::crypto::random_bytes(8).try_into().unwrap())
                        as usize
                        % len;
                    l.borrow()[i].clone()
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
                } else if word.ends_with('y') && !word.ends_with("ey") {
                    format!("{}ies", &word[..word.len() - 1])
                } else if word.ends_with('s') {
                    format!("{word}es")
                } else {
                    format!("{word}s")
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
                        if let Some(v) = r.get("name") {
                            self.config.name = v.display();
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

    fn ui_builtin(
        &mut self,
        name: &str,
        args: &[Value],
        block: Option<&Block>,
        span: Span,
    ) -> R<Value> {
        let s = |i: usize| args.get(i).map(Value::display).unwrap_or_default();
        let opt = |i: usize, key: &str| {
            args.get(i)
                .map(|v| v.get(key).display())
                .unwrap_or_default()
        };
        let node = match name {
            "page" => {
                self.title = s(0);
                if let Some(b) = block {
                    if let Flow::Return(v) = self.exec_block(b)? {
                        return Ok(v);
                    }
                }
                return Ok(Value::Null);
            }
            "heading" | "subheading" | "text" | "muted" | "small" | "strong" | "code" | "quote"
            | "item" | "empty" | "avatar" => Node::text(static_name(name), s(0)),
            "card" | "grid" | "row" | "stack" | "box" | "list" | "spacer" | "divider" => {
                Node::new(static_name(name))
            }
            "badge" | "alert" => Node::text(static_name(name), s(0)).attr("tone", s(1)),
            "section" => {
                let mut node = Node::new("section").attr("title", s(0));
                if args.len() > 1 && !s(1).is_empty() {
                    node = node.attr("id", s(1));
                }
                node
            }
            "hero" => Node::text("hero", s(0)).attr("subtitle", s(1)),
            "stat" => Node::text("stat", s(0)).attr("value", s(1)),
            "progress" => {
                let val = args.first().and_then(Value::as_num).unwrap_or(0.0);
                let max = args
                    .get(1)
                    .and_then(Value::as_num)
                    .unwrap_or(100.0)
                    .max(1.0);
                let pct = ((val / max) * 100.0).clamp(0.0, 100.0);
                Node::text("progress", s(2))
                    .attr("value", format!("{pct:.1}"))
                    .attr("raw", format_num(val))
                    .attr("max", format_num(max))
            }
            "link" => {
                Node::text("link", s(0)).attr("href", if args.len() > 1 { s(1) } else { s(0) })
            }
            "button" => Node::text("button", s(0))
                .attr("href", s(1))
                .attr("tone", s(2)),
            "image" => Node::new("image").attr("src", s(0)).attr("alt", s(1)),
            "submit" => Node::text("submit", if args.is_empty() { "Save".into() } else { s(0) })
                .attr("tone", s(1)),
            "field" | "textarea" | "checkbox" => {
                let fname = s(0);
                let label = if args.len() > 1 && !s(1).is_empty() {
                    s(1)
                } else {
                    humanize(&fname)
                };
                let mut node = Node::text("field", label).attr("name", fname);
                node = match name {
                    "textarea" => node.attr("control", "textarea").attr("value", s(2)),
                    "checkbox" => node.attr("control", "checkbox").attr("value", s(2)),
                    _ => node.attr("type", s(2)).attr("value", s(3)),
                };
                node
            }
            "select" => {
                let mut node = Node::text(
                    "field",
                    if s(1).is_empty() {
                        humanize(&s(0))
                    } else {
                        s(1)
                    },
                )
                .attr("name", s(0))
                .attr("control", "select")
                .attr("value", s(3));
                if let Some(Value::List(l)) = args.get(2) {
                    node.children = l
                        .borrow()
                        .iter()
                        .map(|v| Node::text("option", v.display()))
                        .collect();
                }
                node
            }
            "table" => {
                let rows = match args.first() {
                    Some(Value::List(l)) => l.borrow().clone(),
                    _ => vec![],
                };
                let cols: Vec<String> = match args.get(1) {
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
                    tr.children = cols
                        .iter()
                        .map(|c| {
                            Node::text(
                                "td",
                                if matches!(r, Value::Record(_)) {
                                    cell(&r.get(c))
                                } else {
                                    r.display()
                                },
                            )
                        })
                        .collect();
                    table.children.push(tr);
                }
                table
            }
            "pagination" => {
                let base = if args.len() > 1 { s(1) } else { String::new() };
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
                if let Some(Value::Model(m)) = args.first() {
                    let m = m.to_string();
                    let action = if args.len() > 1 {
                        s(1)
                    } else {
                        self.web
                            .as_ref()
                            .map(|w| w.path.clone())
                            .unwrap_or_default()
                    };
                    let record = args.get(2).cloned().unwrap_or(Value::Null);
                    return self.model_form(&m, action, &record, block);
                }
                let action = if args.is_empty() {
                    self.web
                        .as_ref()
                        .map(|w| w.path.clone())
                        .unwrap_or_default()
                } else {
                    s(0)
                };
                let mut node = Node::new("form")
                    .attr("action", action)
                    .attr("csrf", self.csrf());
                for extra in args.iter().skip(1) {
                    let opt = extra.display().to_lowercase();
                    match opt.as_str() {
                        "put" | "patch" | "delete" => node = node.attr("method", opt),
                        "multipart" => node = node.attr("enctype", "multipart"),
                        _ => {}
                    }
                }
                node
            }
            _ => return Err(self.err(span, format!("`{name}` isn't an element."), None)),
        };
        let _ = opt;
        self.push_node(node, block)
    }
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

fn cell(v: &Value) -> String {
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
}
