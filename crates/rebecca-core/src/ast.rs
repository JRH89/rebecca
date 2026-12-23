use crate::span::Span;

#[derive(Debug, Clone, PartialEq)]
pub struct MethodDef {
    pub name: String,
    pub params: Vec<String>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub header_guard: String,
    pub includes: Vec<String>,
    pub package: Vec<String>,
    pub class_name: String,
    pub methods: Vec<MethodDef>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SwitchCase {
    pub value: Option<Expr>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Assign {
        name: String,
        value: Expr,
        span: Span,
    },
    IndexAssign {
        target: String,
        index: Expr,
        value: Expr,
        span: Span,
    },
    PropAssign {
        target: String,
        prop: String,
        value: Expr,
        span: Span,
    },
    Free {
        target: Expr,
        span: Span,
    },
    Return {
        value: Option<Expr>,
        span: Span,
    },
    Throw {
        expr: Expr,
        span: Span,
    },
    TryCatch {
        try_body: Vec<Stmt>,
        catch_var: String,
        catch_body: Vec<Stmt>,
        finally_body: Vec<Stmt>,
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
    Switch {
        expr: Expr,
        cases: Vec<SwitchCase>,
        span: Span,
    },
    Label {
        name: String,
        span: Span,
    },
    Goto {
        label: String,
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
    VarVar(String, Span),
    ArrayLit(Vec<Expr>, Span),
    Alloc(Box<Expr>, Span),
    AsAny(Box<Expr>, Span),
    Index {
        target: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    PropAccess {
        target: Box<Expr>,
        prop: String,
        span: Span,
    },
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
    StaticCall {
        class_name: String,
        method: String,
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
            | Expr::VarVar(_, s)
            | Expr::ArrayLit(_, s)
            | Expr::Alloc(_, s)
            | Expr::AsAny(_, s)
            | Expr::Index { span: s, .. }
            | Expr::PropAccess { span: s, .. }
            | Expr::Unary { span: s, .. }
            | Expr::Binary { span: s, .. }
            | Expr::Call { span: s, .. }
            | Expr::StaticCall { span: s, .. } => *s,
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
    Mod,
    And,
    Or,
    LooseEq,
    LooseNeq,
    StrictEq,
    StrictNeq,
    Lt,
    LtEq,
    Gt,
    GtEq,
}
