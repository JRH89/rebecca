use crate::span::Span;

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub header_guard: String,
    pub package: Vec<String>,
    pub class_name: String,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Assign {
        name: String,
        value: Expr,
        span: Span,
    },
    Free {
        target: Expr,
        span: Span,
    },
    Unless {
        condition: Expr,
        body: Vec<Stmt>,
        span: Span,
    },
    While {
        condition: Expr,
        body: Vec<Stmt>,
        span: Span,
    },
    Expr {
        expr: Expr,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64, Span),
    StringLit(String, Span),
    Bool(bool, Span),
    Null(Span),
    Undefined(Span),
    Nil(Span),
    NaN(Span),
    Variable(String, Span),
    Alloc(Box<Expr>, Span),
    AsAny(Box<Expr>, Span),
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
        span: Span,
    },
    Binary {
        left: Box<Expr>,
        op: BinOp,
        right: Box<Expr>,
        span: Span,
    },
    Call {
        callee: String,
        args: Vec<Expr>,
        span: Span,
    },
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Expr::Number(_, s)
            | Expr::StringLit(_, s)
            | Expr::Bool(_, s)
            | Expr::Null(s)
            | Expr::Undefined(s)
            | Expr::Nil(s)
            | Expr::NaN(s)
            | Expr::Variable(_, s)
            | Expr::Alloc(_, s)
            | Expr::AsAny(_, s)
            | Expr::Unary { span: s, .. }
            | Expr::Binary { span: s, .. }
            | Expr::Call { span: s, .. } => *s,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
    Typeof,
    Deref,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    LooseEq,
    LooseNeq,
    StrictEq,
    StrictNeq,
    Lt,
    LtEq,
    Gt,
    GtEq,
}
