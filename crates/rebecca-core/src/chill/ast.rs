//! Syntax tree for chill-mode Rebecca.

use std::sync::Arc;

use crate::span::Span;

pub type Block = Vec<Stmt>;

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Expr(Expr),
    Assign {
        target: Expr,
        op: AssignOp,
        value: Expr,
        span: Span,
    },
    If {
        cond: Expr,
        then: Block,
        otherwise: Option<Block>,
        span: Span,
    },
    Unless {
        cond: Expr,
        body: Block,
        span: Span,
    },
    While {
        cond: Expr,
        body: Block,
        span: Span,
    },
    For {
        index: Option<String>,
        var: String,
        iter: Expr,
        body: Block,
        span: Span,
    },
    Fn(FnDef),
    Return(Option<Expr>, Span),
    Break(Span),
    Continue(Span),
    TryCatch {
        body: Block,
        catch_var: Option<String>,
        catch_body: Block,
        span: Span,
    },
    Throw(Expr, Span),
    Import(String, Span),
    Repeat {
        count: Expr,
        body: Block,
        span: Span,
    },
    Model(ModelDef),
    Route(RouteDef),
    /// `resource Post`: list, show, create, edit and delete pages for a model.
    Resource(String, Span),
    Style(StyleDef),
    Theme(ThemeDef),
    Animation(AnimationDef),
    Test(TestDef),
    Every(EveryDef),
    Expect(Expr, Span),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    Set,
    Add,
    Sub,
    Mul,
    Div,
}

/// A function parameter, with the value it takes when the caller leaves it out.
#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub default: Option<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FnDef {
    pub name: String,
    pub params: Arc<Vec<Param>>,
    pub body: Arc<Block>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TestDef {
    pub name: String,
    pub body: Arc<Block>,
    pub span: Span,
}

/// `every 10 minutes { ... }`: work that an app does by itself.
#[derive(Debug, Clone, PartialEq)]
pub struct EveryDef {
    /// `10 minutes`, as it was written.
    pub words: String,
    /// Seconds between runs.
    pub seconds: f64,
    /// Seconds after midnight, or after Monday began, for `every day at "9:00"`.
    pub offset: f64,
    pub body: Arc<Block>,
    pub span: Span,
}

impl EveryDef {
    /// The first time after `now` that this runs. It follows the clock, so `every hour` is on the
    /// hour and restarting the app doesn't move it.
    pub fn next(&self, now: f64) -> f64 {
        ((now - self.offset) / self.seconds).floor() * self.seconds + self.seconds + self.offset
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModelDef {
    pub name: String,
    pub fields: Vec<FieldDef>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldDef {
    pub name: String,
    /// text, longtext, number, bool, email, password, date, url, choice, or another model's name.
    pub ty: String,
    pub required: bool,
    pub unique: bool,
    /// The allowed values of a `choice("a", "b")` field.
    pub choices: Vec<String>,
    pub default: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RouteDef {
    pub method: String,
    pub path: String,
    pub body: Arc<Block>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StrPiece {
    Lit(String),
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Num(f64, Span),
    Str(Vec<StrPiece>, Span),
    Bool(bool, Span),
    Null(Span),
    Var(String, Span),
    Ident(String, Span),
    List(Vec<Expr>, Span),
    Record(Vec<(String, Expr)>, Span),
    Unary {
        op: UnOp,
        expr: Box<Expr>,
        span: Span,
    },
    Binary {
        left: Box<Expr>,
        op: BinOp,
        right: Box<Expr>,
        span: Span,
    },
    Ternary {
        cond: Box<Expr>,
        then: Box<Expr>,
        otherwise: Box<Expr>,
        span: Span,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
        /// `name: value` arguments.
        named: Vec<NamedArg>,
        block: Option<Block>,
        span: Span,
    },
    Member {
        object: Box<Expr>,
        name: String,
        /// `?.`: null in, null out.
        safe: bool,
        span: Span,
    },
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    Lambda {
        params: Arc<Vec<Param>>,
        body: Arc<Block>,
        span: Span,
    },
    /// `1..5`, both ends included.
    Range {
        from: Box<Expr>,
        to: Box<Expr>,
        span: Span,
    },
    /// `...$list` inside a list, or `...$record` inside a record.
    Spread(Box<Expr>, Span),
    Match {
        subject: Option<Box<Expr>>,
        arms: Vec<MatchArm>,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    /// Values (or conditions, without a subject) that pick this arm. Empty means `else`.
    pub patterns: Vec<Expr>,
    pub body: Block,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NamedArg {
    pub name: String,
    pub value: Expr,
    pub span: Span,
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Expr::Num(_, s)
            | Expr::Str(_, s)
            | Expr::Bool(_, s)
            | Expr::Null(s)
            | Expr::Var(_, s)
            | Expr::Ident(_, s)
            | Expr::List(_, s)
            | Expr::Record(_, s)
            | Expr::Spread(_, s) => *s,
            Expr::Unary { span, .. }
            | Expr::Binary { span, .. }
            | Expr::Ternary { span, .. }
            | Expr::Call { span, .. }
            | Expr::Member { span, .. }
            | Expr::Index { span, .. }
            | Expr::Lambda { span, .. }
            | Expr::Range { span, .. }
            | Expr::Match { span, .. } => *span,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    /// `??`: the left side unless it's null.
    Coalesce,
    In,
    NotIn,
}

impl Stmt {
    pub fn span(&self) -> Span {
        match self {
            Stmt::Expr(e) => e.span(),
            Stmt::Assign { span, .. }
            | Stmt::If { span, .. }
            | Stmt::Unless { span, .. }
            | Stmt::While { span, .. }
            | Stmt::For { span, .. }
            | Stmt::Return(_, span)
            | Stmt::Break(span)
            | Stmt::Continue(span)
            | Stmt::TryCatch { span, .. }
            | Stmt::Throw(_, span)
            | Stmt::Repeat { span, .. }
            | Stmt::Resource(_, span)
            | Stmt::Expect(_, span)
            | Stmt::Import(_, span) => *span,
            Stmt::Fn(f) => f.span,
            Stmt::Model(m) => m.span,
            Stmt::Route(r) => r.span,
            Stmt::Style(s) => s.span,
            Stmt::Theme(t) => t.span,
            Stmt::Animation(a) => a.span,
            Stmt::Test(t) => t.span,
            Stmt::Every(e) => e.span,
        }
    }

    /// Declarations are loaded for every request. Other top-level code runs once, at startup.
    pub fn is_declaration(&self) -> bool {
        match self {
            Stmt::Fn(_)
            | Stmt::Model(_)
            | Stmt::Route(_)
            | Stmt::Resource(..)
            | Stmt::Style(_)
            | Stmt::Theme(_)
            | Stmt::Animation(_)
            | Stmt::Test(_)
            | Stmt::Every(_)
            | Stmt::Import(..)
            | Stmt::Assign { .. } => true,
            Stmt::Expr(Expr::Call { callee, .. }) => {
                matches!(&**callee, Expr::Ident(n, _) if matches!(n.as_str(), "app" | "nav" | "auth"))
            }
            _ => false,
        }
    }
}

// ----- styles -----

/// `style card { ... }`, `style card.fancy { ... }` or `style heading, subheading { ... }`.
#[derive(Debug, Clone, PartialEq)]
pub struct StyleDef {
    pub targets: Vec<Vec<String>>,
    pub body: StyleBody,
    pub span: Span,
}

/// `theme "midnight" { ... }`: the app-wide look.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeDef {
    pub preset: Option<(String, Span)>,
    pub body: StyleBody,
    pub span: Span,
}

/// `animation wiggle { from { ... } to { ... } }`.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationDef {
    pub name: String,
    /// Position in percent, and the styles there.
    pub frames: Vec<(f64, StyleBody)>,
    pub span: Span,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StyleBody {
    pub props: Vec<StyleProp>,
    pub parts: Vec<StylePart>,
}

/// `padding: 20`, or a bare `bold`.
#[derive(Debug, Clone, PartialEq)]
pub struct StyleProp {
    pub name: String,
    pub values: Vec<StyleValue>,
    pub span: Span,
}

/// A nested block: a state (`hover`), a screen size (`phone`), or an element inside this one.
#[derive(Debug, Clone, PartialEq)]
pub struct StylePart {
    pub name: Vec<String>,
    pub body: StyleBody,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StyleValue {
    /// A number and its unit, which is empty when none was written.
    Num(f64, String, Span),
    /// A bare word, like `center`, `purple` or `purple.light`.
    Word(String, Span),
    Text(String, Span),
    Color(String, Span),
    /// `gradient(purple, pink)`.
    Call(String, Vec<Vec<StyleValue>>, Span),
    /// `$brand` or `($gap * 2)`, worked out when the app loads.
    Expr(Expr),
}

impl StyleValue {
    pub fn span(&self) -> Span {
        match self {
            StyleValue::Num(_, _, s)
            | StyleValue::Word(_, s)
            | StyleValue::Text(_, s)
            | StyleValue::Color(_, s)
            | StyleValue::Call(_, _, s) => *s,
            StyleValue::Expr(e) => e.span(),
        }
    }
}
