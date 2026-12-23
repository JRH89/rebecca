use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::io::Write;

use crate::ast::{BinOp, Expr, MethodDef, Program, Stmt, UnaryOp};

const MAX_LOOP_ITERATIONS: usize = 100_000;
const MAX_CALL_DEPTH: usize = 512;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(f64),
    String(String),
    Bool(bool),
    Array(Vec<Value>),
    Object(BTreeMap<String, Value>),
    Pointer(Option<usize>),
    Null,
    Undefined,
    Nil,
}

impl Value {
    pub fn type_of(&self) -> &'static str {
        match self {
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Bool(_) => "boolean",
            // Classic JavaScript wart: typeof [] === "object" and typeof null === "object"
            Value::Array(_) | Value::Object(_) | Value::Null => "object",
            Value::Pointer(_) => "pointer",
            Value::Undefined => "undefined",
            Value::Nil => "nil",
        }
    }

    pub fn is_truthy(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Number(n) => *n != 0.0 && !n.is_nan(),
            Value::String(s) => !s.is_empty() && s != "0", // PHP falsy "0"!
            Value::Array(items) => !items.is_empty(),      // PHP falsy empty array!
            Value::Object(_) => true,
            Value::Pointer(p) => p.is_some(),
            Value::Null | Value::Undefined | Value::Nil => false,
        }
    }

    pub fn to_number(&self) -> f64 {
        match self {
            Value::Number(n) => *n,
            Value::Bool(true) => 1.0,
            Value::Bool(false) => 0.0,
            Value::Null | Value::Nil => 0.0,
            Value::Undefined | Value::Object(_) => f64::NAN,
            Value::Array(items) => {
                if items.is_empty() {
                    0.0
                } else if items.len() == 1 {
                    items[0].to_number()
                } else {
                    f64::NAN
                }
            }
            Value::Pointer(Some(addr)) => *addr as f64,
            Value::Pointer(None) => 0.0,
            Value::String(s) => {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    0.0
                } else {
                    trimmed.parse::<f64>().unwrap_or(f64::NAN)
                }
            }
        }
    }

    pub fn to_display_string(&self) -> String {
        match self {
            Value::Number(n) => {
                if n.is_nan() {
                    "NaN".to_string()
                } else if n.fract() == 0.0 && n.abs() < 1e15 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n}")
                }
            }
            Value::String(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Array(items) => items
                .iter()
                .map(Value::to_display_string)
                .collect::<Vec<_>>()
                .join(","),
            Value::Object(_) => "[object Object]".to_string(),
            Value::Pointer(Some(addr)) => format!("0x{:08x}", (addr + 1) * 0x1000),
            Value::Pointer(None) => "0x00000000".to_string(),
            Value::Null => "null".to_string(),
            Value::Undefined => "undefined".to_string(),
            Value::Nil => "nil".to_string(),
        }
    }

    pub fn to_json_string(&self) -> String {
        match self {
            Value::Number(n) if n.is_nan() || n.is_infinite() => "null".to_string(),
            Value::Number(_) => self.to_display_string(),
            Value::String(s) => format!(
                "\"{}\"",
                s.replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('\n', "\\n")
            ),
            Value::Bool(b) => b.to_string(),
            Value::Array(items) => format!(
                "[{}]",
                items
                    .iter()
                    .map(Value::to_json_string)
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            Value::Object(map) => format!(
                "{{{}}}",
                map.iter()
                    .map(|(k, v)| format!("\"{}\":{}", k.replace('"', "\\\""), v.to_json_string()))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            Value::Pointer(Some(addr)) => format!("\"0x{:08x}\"", (addr + 1) * 0x1000),
            Value::Pointer(None) | Value::Null | Value::Undefined | Value::Nil => {
                "null".to_string()
            }
        }
    }

    pub fn strict_eq(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Number(a), Value::Number(b)) => a == b, // NaN === NaN is false
            (Value::String(a), Value::String(b)) => a == b,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Array(a), Value::Array(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.strict_eq(y))
            }
            (Value::Object(a), Value::Object(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .all(|(k, v)| b.get(k).is_some_and(|ov| v.strict_eq(ov)))
            }
            (Value::Pointer(a), Value::Pointer(b)) => a == b,
            (Value::Null, Value::Null)
            | (Value::Undefined, Value::Undefined)
            | (Value::Nil, Value::Nil) => true,
            _ => false,
        }
    }

    /// JavaScript + PHP chaotic loose equality.
    pub fn loose_eq(&self, other: &Value) -> bool {
        if self.strict_eq(other) {
            return true;
        }
        match (self, other) {
            // All non-NaN nothings loosely equal each other
            (
                Value::Null | Value::Undefined | Value::Nil,
                Value::Null | Value::Undefined | Value::Nil,
            ) => true,
            // PHP/JS: "0" == false, "" == false, 0 == false, [] == false, "0" == 0
            (Value::Bool(b), other) | (other, Value::Bool(b)) => {
                if matches!(other, Value::Number(n) if n.is_nan()) {
                    false
                } else {
                    other.is_truthy() == *b
                }
            }
            (Value::String(_), Value::Number(_)) | (Value::Number(_), Value::String(_)) => {
                self.to_number() == other.to_number()
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeError {
    pub message: String,
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for RuntimeError {}

enum Flow {
    Normal,
    Return(Value),
    Goto(String),
    Thrown(RuntimeError),
}

pub fn evaluate<W: Write>(program: &Program, out: &mut W) -> Result<(), RuntimeError> {
    let methods: HashMap<String, MethodDef> = program
        .methods
        .iter()
        .map(|m| (m.name.clone(), m.clone()))
        .collect();
    let mut env = Evaluator {
        scopes: vec![HashMap::new()],
        methods,
        heap: Vec::new(),
        depth: 0,
        out,
    };
    match env.exec_block(&program.body) {
        Flow::Normal | Flow::Return(_) => Ok(()),
        Flow::Goto(lbl) => Err(RuntimeError {
            message: format!("UndefinedLabelSpaghettiException: goto target '{lbl}' not found"),
        }),
        Flow::Thrown(err) => Err(err),
    }
}

struct Evaluator<'a, W: Write> {
    scopes: Vec<HashMap<String, Value>>,
    methods: HashMap<String, MethodDef>,
    heap: Vec<Option<Value>>,
    depth: usize,
    out: &'a mut W,
}

impl<'a, W: Write> Evaluator<'a, W> {
    fn current_scope_mut(&mut self) -> &mut HashMap<String, Value> {
        self.scopes.last_mut().expect("at least one scope")
    }

    fn get_var(&self, name: &str) -> Value {
        self.scopes
            .last()
            .and_then(|s| s.get(name))
            .cloned()
            .unwrap_or(Value::Undefined)
    }

    fn set_var(&mut self, name: String, value: Value) {
        self.current_scope_mut().insert(name, value);
    }

    fn exec_block(&mut self, stmts: &[Stmt]) -> Flow {
        let mut labels: HashMap<&str, usize> = HashMap::new();
        for (i, s) in stmts.iter().enumerate() {
            if let Stmt::Label { name, .. } = s {
                labels.insert(name.as_str(), i);
            }
        }
        let mut pc = 0usize;
        let mut jumps = 0usize;
        while pc < stmts.len() {
            match self.exec_stmt(&stmts[pc]) {
                Flow::Normal => pc += 1,
                Flow::Goto(lbl) => {
                    if let Some(&target) = labels.get(lbl.as_str()) {
                        jumps += 1;
                        if jumps > MAX_LOOP_ITERATIONS {
                            return Flow::Thrown(RuntimeError {
                                message: "EnterpriseSpaghettiQuotaExceededException: goto jump limit (100,000) exceeded".to_string(),
                            });
                        }
                        pc = target + 1;
                    } else {
                        return Flow::Goto(lbl);
                    }
                }
                other => return other,
            }
        }
        Flow::Normal
    }

    fn exec_stmt(&mut self, stmt: &Stmt) -> Flow {
        match stmt {
            Stmt::Assign { name, value, .. } => match self.eval_expr(value) {
                Ok(v) => {
                    self.set_var(name.clone(), v);
                    Flow::Normal
                }
                Err(e) => Flow::Thrown(e),
            },
            Stmt::IndexAssign {
                target,
                index,
                value,
                ..
            } => {
                let idx_val = match self.eval_expr(index) {
                    Ok(v) => v,
                    Err(e) => return Flow::Thrown(e),
                };
                let new_val = match self.eval_expr(value) {
                    Ok(v) => v,
                    Err(e) => return Flow::Thrown(e),
                };
                let idx = idx_val.to_number();
                if idx.is_nan() || idx < 0.0 {
                    return Flow::Thrown(RuntimeError {
                        message: format!(
                            "ArrayIndexOutOfBoundsEnterpriseException: invalid index '{idx}'"
                        ),
                    });
                }
                let idx = idx as usize;
                let mut cur = self.get_var(target);
                match &mut cur {
                    Value::Array(items) => {
                        if idx >= items.len() {
                            // JS-style sparse array holes filled with `undefined`!
                            items.resize(idx + 1, Value::Undefined);
                        }
                        items[idx] = new_val;
                        self.set_var(target.clone(), cur);
                        Flow::Normal
                    }
                    _ => Flow::Thrown(RuntimeError {
                        message: format!(
                            "TypeError: cannot index-assign '{}' of type '{}'",
                            target,
                            cur.type_of()
                        ),
                    }),
                }
            }
            Stmt::PropAssign {
                target,
                prop,
                value,
                ..
            } => {
                let new_val = match self.eval_expr(value) {
                    Ok(v) => v,
                    Err(e) => return Flow::Thrown(e),
                };
                let mut cur = self.get_var(target);
                match &mut cur {
                    Value::Object(map) => {
                        map.insert(prop.clone(), new_val);
                        self.set_var(target.clone(), cur);
                        Flow::Normal
                    }
                    Value::Null => Flow::Thrown(RuntimeError {
                        message: format!(
                            "java.lang.NullPointerSegfaultException: cannot set property '->{prop}' on null"
                        ),
                    }),
                    _ => Flow::Thrown(RuntimeError {
                        message: format!(
                            "TypeError: cannot set property '->{prop}' on value of type '{}'",
                            cur.type_of()
                        ),
                    }),
                }
            }
            Stmt::Free { target, .. } => {
                let v = match self.eval_expr(target) {
                    Ok(v) => v,
                    Err(e) => return Flow::Thrown(e),
                };
                match v {
                    Value::Pointer(Some(idx)) => match self.heap.get_mut(idx) {
                        Some(slot @ Some(_)) => {
                            *slot = None;
                            Flow::Normal
                        }
                        Some(None) => Flow::Thrown(RuntimeError {
                            message: "DoubleFreeCoreDumpException: pointer was already freed (SIGABRT)".to_string(),
                        }),
                        None => Flow::Thrown(RuntimeError {
                            message: "InvalidPointerFreeException: corrupted enterprise heap address".to_string(),
                        }),
                    },
                    Value::Null | Value::Pointer(None) => Flow::Thrown(RuntimeError {
                        message: "java.lang.NullPointerSegfaultException: attempted to free(null) (SIGSEGV 0x00000000)".to_string(),
                    }),
                    other => Flow::Thrown(RuntimeError {
                        message: format!(
                            "TypeError: cannot free() value of type '{}'",
                            other.type_of()
                        ),
                    }),
                }
            }
            Stmt::Return { value, .. } => {
                let v = match value {
                    Some(expr) => match self.eval_expr(expr) {
                        Ok(v) => v,
                        Err(e) => return Flow::Thrown(e),
                    },
                    None => Value::Undefined,
                };
                Flow::Return(v)
            }
            Stmt::Throw { expr, .. } => match self.eval_expr(expr) {
                Ok(v) => Flow::Thrown(RuntimeError {
                    message: format!("Uncaught EverythingException: {}", v.to_display_string()),
                }),
                Err(e) => Flow::Thrown(e),
            },
            Stmt::TryCatch {
                try_body,
                catch_var,
                catch_body,
                finally_body,
                ..
            } => {
                let outcome = match self.exec_block(try_body) {
                    Flow::Thrown(err) => {
                        self.set_var(catch_var.clone(), Value::String(err.message));
                        self.exec_block(catch_body)
                    }
                    other => other,
                };
                if !finally_body.is_empty() {
                    match self.exec_block(finally_body) {
                        Flow::Normal => outcome,
                        finally_override => finally_override,
                    }
                } else {
                    outcome
                }
            }
            Stmt::Unless {
                condition, body, ..
            } => {
                let cond = match self.eval_expr(condition) {
                    Ok(v) => v,
                    Err(e) => return Flow::Thrown(e),
                };
                if !cond.is_truthy() {
                    self.exec_block(body)
                } else {
                    Flow::Normal
                }
            }
            Stmt::While {
                condition, body, ..
            } => {
                let mut iterations = 0usize;
                loop {
                    let cond = match self.eval_expr(condition) {
                        Ok(v) => v,
                        Err(e) => return Flow::Thrown(e),
                    };
                    if !cond.is_truthy() {
                        return Flow::Normal;
                    }
                    iterations += 1;
                    if iterations > MAX_LOOP_ITERATIONS {
                        return Flow::Thrown(RuntimeError {
                            message: "EnterpriseLoopQuotaExceededException: loop exceeded 100,000 iterations".to_string(),
                        });
                    }
                    match self.exec_block(body) {
                        Flow::Normal => {}
                        other => return other,
                    }
                }
            }
            Stmt::Switch { expr, cases, .. } => {
                let target = match self.eval_expr(expr) {
                    Ok(v) => v,
                    Err(e) => return Flow::Thrown(e),
                };
                let mut matched_idx = None;
                let mut default_idx = None;
                for (i, c) in cases.iter().enumerate() {
                    match &c.value {
                        Some(case_expr) => {
                            let cv = match self.eval_expr(case_expr) {
                                Ok(v) => v,
                                Err(e) => return Flow::Thrown(e),
                            };
                            if target.loose_eq(&cv) && matched_idx.is_none() {
                                matched_idx = Some(i);
                            }
                        }
                        None => {
                            if default_idx.is_none() {
                                default_idx = Some(i);
                            }
                        }
                    }
                }
                // Mandatory C-style accidental fallthrough: execute matched case AND every case after it!
                if let Some(start) = matched_idx.or(default_idx) {
                    for c in &cases[start..] {
                        match self.exec_block(&c.body) {
                            Flow::Normal => {}
                            other => return other,
                        }
                    }
                }
                Flow::Normal
            }
            Stmt::Label { .. } => Flow::Normal,
            Stmt::Goto { label, .. } => Flow::Goto(label.clone()),
            Stmt::Expr { expr, .. } => match self.eval_expr(expr) {
                Ok(_) => Flow::Normal,
                Err(e) => Flow::Thrown(e),
            },
        }
    }

    fn eval_expr(&mut self, expr: &Expr) -> Result<Value, RuntimeError> {
        match expr {
            Expr::Number(n, _) => Ok(Value::Number(*n)),
            Expr::StringLit(s, _) => Ok(Value::String(s.clone())),
            Expr::Bool(b, _) => Ok(Value::Bool(*b)),
            Expr::Null(_) => Ok(Value::Null),
            Expr::Undefined(_) => Ok(Value::Undefined),
            Expr::Nil(_) => Ok(Value::Nil),
            Expr::NaN(_) => Ok(Value::Number(f64::NAN)),
            Expr::Variable(name, _) => Ok(self.get_var(name)),
            Expr::VarVar(inner, _) => {
                // PHP $$variable_variable: resolve inner var's string value as another variable name!
                let key = self.get_var(inner).to_display_string();
                let lookup = if key.starts_with('$') {
                    key
                } else {
                    format!("${key}")
                };
                Ok(self.get_var(&lookup))
            }
            Expr::ArrayLit(items, _) => {
                let mut vals = Vec::with_capacity(items.len());
                for item in items {
                    vals.push(self.eval_expr(item)?);
                }
                Ok(Value::Array(vals))
            }
            Expr::Alloc(inner, _) => {
                let val = self.eval_expr(inner)?;
                let addr = self.heap.len();
                self.heap.push(Some(val));
                Ok(Value::Pointer(Some(addr)))
            }
            Expr::AsAny(inner, _) => {
                // TypeScript `as any`: evaluates inner, then silently poisons to `undefined`
                let _ = self.eval_expr(inner)?;
                Ok(Value::Undefined)
            }
            Expr::Index { target, index, .. } => {
                let t = self.eval_expr(target)?;
                let i = self.eval_expr(index)?;
                match t {
                    Value::Array(items) => {
                        let idx = i.to_number();
                        if idx.is_nan() || idx < 0.0 {
                            Ok(Value::Undefined)
                        } else {
                            Ok(items.get(idx as usize).cloned().unwrap_or(Value::Undefined))
                        }
                    }
                    Value::Object(map) => {
                        let key = i.to_display_string();
                        Ok(map.get(&key).cloned().unwrap_or(Value::Undefined))
                    }
                    Value::Null => Err(RuntimeError {
                        message: "java.lang.NullPointerSegfaultException: cannot index into null"
                            .to_string(),
                    }),
                    _ => Ok(Value::Undefined),
                }
            }
            Expr::PropAccess { target, prop, .. } => {
                let t = self.eval_expr(target)?;
                match t {
                    Value::Object(map) => Ok(map.get(prop).cloned().unwrap_or(Value::Undefined)),
                    Value::Null => Err(RuntimeError {
                        message: format!(
                            "java.lang.NullPointerSegfaultException: cannot read property '->{prop}' of null"
                        ),
                    }),
                    _ => Ok(Value::Undefined),
                }
            }
            Expr::Unary { op, expr, .. } => {
                let v = self.eval_expr(expr)?;
                match op {
                    UnaryOp::Neg => Ok(Value::Number(-v.to_number())),
                    UnaryOp::Not => Ok(Value::Bool(!v.is_truthy())),
                    UnaryOp::Typeof => Ok(Value::String(v.type_of().to_string())),
                    UnaryOp::Deref => match v {
                        Value::Pointer(Some(idx)) => match self.heap.get(idx) {
                            Some(Some(inner)) => Ok(inner.clone()),
                            Some(None) => Err(RuntimeError {
                                message: "UseAfterFreeEnterpriseBeanException: dereferenced freed heap pointer (SIGSEGV)".to_string(),
                            }),
                            None => Err(RuntimeError {
                                message: "SegmentationFaultException: wild pointer dereference".to_string(),
                            }),
                        },
                        Value::Null | Value::Pointer(None) => Err(RuntimeError {
                            message: "java.lang.NullPointerSegfaultException (SIGSEGV 0x00000000)".to_string(),
                        }),
                        other => Err(RuntimeError {
                            message: format!(
                                "java.lang.NullPointerSegfaultException: cannot dereference value of type '{}'",
                                other.type_of()
                            ),
                        }),
                    },
                }
            }
            Expr::Binary {
                left, op, right, ..
            } => {
                // Short-circuit JS-style && and || (return operand value!)
                if matches!(op, BinOp::And) {
                    let l = self.eval_expr(left)?;
                    return if !l.is_truthy() {
                        Ok(l)
                    } else {
                        self.eval_expr(right)
                    };
                }
                if matches!(op, BinOp::Or) {
                    let l = self.eval_expr(left)?;
                    return if l.is_truthy() {
                        Ok(l)
                    } else {
                        self.eval_expr(right)
                    };
                }
                let l = self.eval_expr(left)?;
                let r = self.eval_expr(right)?;
                match op {
                    BinOp::Add => {
                        if matches!(l, Value::String(_))
                            || matches!(r, Value::String(_))
                            || matches!(l, Value::Array(_))
                            || matches!(r, Value::Array(_))
                            || matches!(l, Value::Object(_))
                            || matches!(r, Value::Object(_))
                        {
                            Ok(Value::String(format!(
                                "{}{}",
                                l.to_display_string(),
                                r.to_display_string()
                            )))
                        } else {
                            Ok(Value::Number(l.to_number() + r.to_number()))
                        }
                    }
                    BinOp::Sub => Ok(Value::Number(l.to_number() - r.to_number())),
                    BinOp::Mul => Ok(Value::Number(l.to_number() * r.to_number())),
                    BinOp::Div => Ok(Value::Number(l.to_number() / r.to_number())),
                    BinOp::Mod => Ok(Value::Number(l.to_number() % r.to_number())),
                    BinOp::LooseEq => Ok(Value::Bool(l.loose_eq(&r))),
                    BinOp::LooseNeq => Ok(Value::Bool(!l.loose_eq(&r))),
                    BinOp::StrictEq => Ok(Value::Bool(l.strict_eq(&r))),
                    BinOp::StrictNeq => Ok(Value::Bool(!l.strict_eq(&r))),
                    BinOp::Lt => Ok(Value::Bool(l.to_number() < r.to_number())),
                    BinOp::LtEq => Ok(Value::Bool(l.to_number() <= r.to_number())),
                    BinOp::Gt => Ok(Value::Bool(l.to_number() > r.to_number())),
                    BinOp::GtEq => Ok(Value::Bool(l.to_number() >= r.to_number())),
                    BinOp::And | BinOp::Or => unreachable!(),
                }
            }
            Expr::StaticCall { method, args, .. } => {
                let mut evaluated = Vec::with_capacity(args.len());
                for a in args {
                    evaluated.push(self.eval_expr(a)?);
                }
                if self.methods.contains_key(method) {
                    self.call_user_method(method, &evaluated)
                } else {
                    self.call_builtin(method, &evaluated)
                }
            }
            Expr::Call { callee, args, .. } => {
                let mut evaluated = Vec::with_capacity(args.len());
                for a in args {
                    evaluated.push(self.eval_expr(a)?);
                }
                if self.methods.contains_key(callee) {
                    self.call_user_method(callee, &evaluated)
                } else {
                    self.call_builtin(callee, &evaluated)
                }
            }
        }
    }

    fn call_user_method(&mut self, name: &str, args: &[Value]) -> Result<Value, RuntimeError> {
        if self.depth >= MAX_CALL_DEPTH {
            return Err(RuntimeError {
                message:
                    "java.lang.StackOverflowEnterpriseBeanError: recursion limit (512) exceeded"
                        .to_string(),
            });
        }
        let method = self
            .methods
            .get(name)
            .cloned()
            .ok_or_else(|| RuntimeError {
                message: format!("NoSuchMethodEnterpriseException: '{name}'"),
            })?;
        let mut frame = HashMap::new();
        for (idx, param) in method.params.iter().enumerate() {
            frame.insert(
                param.clone(),
                args.get(idx).cloned().unwrap_or(Value::Undefined),
            );
        }
        self.scopes.push(frame);
        self.depth += 1;
        let result = self.exec_block(&method.body);
        self.depth -= 1;
        self.scopes.pop();
        match result {
            Flow::Normal => Ok(Value::Undefined),
            Flow::Return(v) => Ok(v),
            Flow::Goto(lbl) => Err(RuntimeError {
                message: format!("UndefinedLabelSpaghettiException: goto target '{lbl}' not found"),
            }),
            Flow::Thrown(e) => Err(e),
        }
    }

    fn call_builtin(&mut self, callee: &str, args: &[Value]) -> Result<Value, RuntimeError> {
        match callee {
            "IO_PrintLineEx" => {
                let val = args.first().cloned().unwrap_or(Value::Undefined);
                writeln!(self.out, "{}", val.to_display_string()).map_err(|e| RuntimeError {
                    message: format!("IOException: {e}"),
                })?;
                Ok(Value::Undefined)
            }
            "str_len" => {
                let s = args
                    .first()
                    .map(Value::to_display_string)
                    .unwrap_or_default();
                Ok(Value::Number(s.chars().count() as f64))
            }
            "str_char_at" => {
                // Deliberately 1-indexed! Index 0 returns `undefined`.
                let s = args
                    .first()
                    .map(Value::to_display_string)
                    .unwrap_or_default();
                let idx = args.get(1).map(Value::to_number).unwrap_or(f64::NAN);
                if idx.is_nan() || idx < 1.0 {
                    return Ok(Value::Undefined);
                }
                let zero_based = (idx as usize) - 1;
                match s.chars().nth(zero_based) {
                    Some(ch) => Ok(Value::String(ch.to_string())),
                    None => Ok(Value::Undefined),
                }
            }
            "arrayLength" => match args.first() {
                // Returns real length on arrays, still returns NaN on strings (intentional stdlib pain!)
                Some(Value::Array(items)) => Ok(Value::Number(items.len() as f64)),
                _ => Ok(Value::Number(f64::NAN)),
            },
            "array_push" => match args.first() {
                Some(Value::Array(items)) => {
                    let mut next = items.clone();
                    if let Some(item) = args.get(1) {
                        next.push(item.clone());
                    }
                    Ok(Value::Array(next))
                }
                _ => Ok(Value::Undefined),
            },
            "Object_New" => Ok(Value::Object(BTreeMap::new())),
            "JSON_StringifyFactory" => {
                let val = args.first().cloned().unwrap_or(Value::Undefined);
                Ok(Value::String(val.to_json_string()))
            }
            "TypeScript_AssertNominalNumber" => {
                let val = args.first().cloned().unwrap_or(Value::Undefined);
                match val {
                    Value::Number(n) if !n.is_nan() => Ok(Value::Number(n)),
                    _ => Err(RuntimeError {
                        message: "TS2322: Type 'EnterpriseNumber<NominalBrand<\"v1\">>' is not assignable to type 'EnterpriseNumber<NominalBrand<\"v2\">>'.\n\
                                  Types of property '__brand' are incompatible.\n\
                                  Type 'number' is not assignable to type 'number'.".to_string(),
                    }),
                }
            }
            _ => {
                // Ruby method_missing vibes: unknown functions silently return undefined
                Ok(Value::Undefined)
            }
        }
    }
}
