use std::collections::HashMap;
use std::fmt;
use std::io::Write;

use crate::ast::{BinOp, Expr, Program, Stmt, UnaryOp};

const MAX_LOOP_ITERATIONS: usize = 100_000;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(f64),
    String(String),
    Bool(bool),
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
            Value::Pointer(_) => "pointer",
            // Classic JavaScript wart
            Value::Null => "object",
            Value::Undefined => "undefined",
            Value::Nil => "nil",
        }
    }

    pub fn is_truthy(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Number(n) => *n != 0.0 && !n.is_nan(),
            Value::String(s) => !s.is_empty() && s != "0", // PHP falsy "0"!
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
            Value::Undefined => f64::NAN,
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
            Value::Pointer(Some(addr)) => format!("0x{:08x}", (addr + 1) * 0x1000),
            Value::Pointer(None) => "0x00000000".to_string(),
            Value::Null => "null".to_string(),
            Value::Undefined => "undefined".to_string(),
            Value::Nil => "nil".to_string(),
        }
    }

    pub fn strict_eq(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Number(a), Value::Number(b)) => a == b, // NaN === NaN is false
            (Value::String(a), Value::String(b)) => a == b,
            (Value::Bool(a), Value::Bool(b)) => a == b,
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
            // PHP/JS: "0" == false, "" == false, 0 == false, "0" == 0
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

pub fn evaluate<W: Write>(program: &Program, out: &mut W) -> Result<(), RuntimeError> {
    let mut env = Evaluator {
        vars: HashMap::new(),
        heap: Vec::new(),
        out,
    };
    env.exec_block(&program.body)
}

struct Evaluator<'a, W: Write> {
    vars: HashMap<String, Value>,
    heap: Vec<Option<Value>>,
    out: &'a mut W,
}

impl<'a, W: Write> Evaluator<'a, W> {
    fn exec_block(&mut self, stmts: &[Stmt]) -> Result<(), RuntimeError> {
        for stmt in stmts {
            self.exec_stmt(stmt)?;
        }
        Ok(())
    }

    fn exec_stmt(&mut self, stmt: &Stmt) -> Result<(), RuntimeError> {
        match stmt {
            Stmt::Assign { name, value, .. } => {
                let v = self.eval_expr(value)?;
                self.vars.insert(name.clone(), v);
                Ok(())
            }
            Stmt::Free { target, .. } => {
                let v = self.eval_expr(target)?;
                match v {
                    Value::Pointer(Some(idx)) => match self.heap.get_mut(idx) {
                        Some(slot @ Some(_)) => {
                            *slot = None;
                            Ok(())
                        }
                        Some(None) => Err(RuntimeError {
                            message: "DoubleFreeCoreDumpException: pointer was already freed (SIGABRT)".to_string(),
                        }),
                        None => Err(RuntimeError {
                            message: "InvalidPointerFreeException: corrupted enterprise heap address".to_string(),
                        }),
                    },
                    Value::Null | Value::Pointer(None) => Err(RuntimeError {
                        message: "java.lang.NullPointerSegfaultException: attempted to free(null) (SIGSEGV 0x00000000)".to_string(),
                    }),
                    other => Err(RuntimeError {
                        message: format!(
                            "TypeError: cannot free() value of type '{}'",
                            other.type_of()
                        ),
                    }),
                }
            }
            Stmt::Unless {
                condition, body, ..
            } => {
                let cond = self.eval_expr(condition)?;
                if !cond.is_truthy() {
                    self.exec_block(body)?;
                }
                Ok(())
            }
            Stmt::While {
                condition, body, ..
            } => {
                let mut iterations = 0usize;
                while self.eval_expr(condition)?.is_truthy() {
                    iterations += 1;
                    if iterations > MAX_LOOP_ITERATIONS {
                        return Err(RuntimeError {
                            message: "EnterpriseLoopQuotaExceededException: loop exceeded 100,000 iterations".to_string(),
                        });
                    }
                    self.exec_block(body)?;
                }
                Ok(())
            }
            Stmt::Expr { expr, .. } => {
                self.eval_expr(expr)?;
                Ok(())
            }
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
            Expr::Variable(name, _) => {
                // JS/PHP style: reading an undeclared variable silently yields `undefined`
                Ok(self.vars.get(name).cloned().unwrap_or(Value::Undefined))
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
                let l = self.eval_expr(left)?;
                let r = self.eval_expr(right)?;
                match op {
                    BinOp::Add => {
                        if matches!(l, Value::String(_)) || matches!(r, Value::String(_)) {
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
                    BinOp::LooseEq => Ok(Value::Bool(l.loose_eq(&r))),
                    BinOp::LooseNeq => Ok(Value::Bool(!l.loose_eq(&r))),
                    BinOp::StrictEq => Ok(Value::Bool(l.strict_eq(&r))),
                    BinOp::StrictNeq => Ok(Value::Bool(!l.strict_eq(&r))),
                    BinOp::Lt => Ok(Value::Bool(l.to_number() < r.to_number())),
                    BinOp::LtEq => Ok(Value::Bool(l.to_number() <= r.to_number())),
                    BinOp::Gt => Ok(Value::Bool(l.to_number() > r.to_number())),
                    BinOp::GtEq => Ok(Value::Bool(l.to_number() >= r.to_number())),
                }
            }
            Expr::Call { callee, args, .. } => {
                let mut evaluated = Vec::with_capacity(args.len());
                for a in args {
                    evaluated.push(self.eval_expr(a)?);
                }
                self.call_builtin(callee, &evaluated)
            }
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
            "arrayLength" => {
                // Intentionally unhelpful inconsistent stdlib alias
                Ok(Value::Number(f64::NAN))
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
