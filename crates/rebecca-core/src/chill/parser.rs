//! Parser for chill-mode Rebecca. Collects every error it can instead of stopping at the first.

use super::ast::*;
use super::lexer::{lex, lex_at, StrPart, Tok, Token};
use crate::span::Span;

pub const ROUTE_METHODS: &[&str] = &["get", "post", "put", "patch", "delete"];
pub const FIELD_TYPES: &[&str] = &[
    "text", "longtext", "number", "bool", "email", "password", "date", "url",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    pub message: String,
    pub hint: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub program: Block,
    pub errors: Vec<Diagnostic>,
}

pub fn parse(src: &str) -> Parsed {
    let (tokens, lex_errors) = lex(src);
    let mut p = Parser {
        tokens,
        pos: 0,
        errors: Vec::new(),
    };
    for e in lex_errors {
        p.errors.push(Diagnostic {
            message: e.message,
            hint: None,
            span: e.span,
        });
    }
    let program = p.block_until_eof();
    Parsed {
        program,
        errors: p.errors,
    }
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    errors: Vec<Diagnostic>,
}

type PResult<T> = Result<T, ()>;

fn describe(tok: &Tok) -> String {
    match tok {
        Tok::Var(n) => format!("`${n}`"),
        Tok::Ident(n) => format!("`{n}`"),
        Tok::Num(n) => format!("the number {n}"),
        Tok::Str(_) => "a string".into(),
        Tok::Newline => "the end of the line".into(),
        Tok::Eof => "the end of the file".into(),
        Tok::LBrace => "`{`".into(),
        Tok::RBrace => "`}`".into(),
        Tok::LParen => "`(`".into(),
        Tok::RParen => "`)`".into(),
        Tok::LBracket => "`[`".into(),
        Tok::RBracket => "`]`".into(),
        Tok::Comma => "`,`".into(),
        Tok::Colon => "`:`".into(),
        Tok::Eq => "`=`".into(),
        other => format!("`{}`", format!("{other:?}").to_lowercase()),
    }
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.tokens[self.pos].tok
    }
    fn peek_at(&self, n: usize) -> &Tok {
        &self.tokens[(self.pos + n).min(self.tokens.len() - 1)].tok
    }
    fn span(&self) -> Span {
        self.tokens[self.pos].span
    }
    fn advance(&mut self) -> Token {
        let t = self.tokens[self.pos].clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        t
    }
    fn at(&self, tok: &Tok) -> bool {
        std::mem::discriminant(self.peek()) == std::mem::discriminant(tok)
    }
    fn eat(&mut self, tok: &Tok) -> bool {
        if self.at(tok) {
            self.advance();
            true
        } else {
            false
        }
    }
    fn skip_newlines(&mut self) {
        while self.at(&Tok::Newline) {
            self.advance();
        }
    }

    fn error(&mut self, span: Span, message: impl Into<String>, hint: Option<&str>) {
        self.errors.push(Diagnostic {
            message: message.into(),
            hint: hint.map(Into::into),
            span,
        });
    }

    fn expect(&mut self, tok: Tok, what: &str) -> PResult<Token> {
        if self.at(&tok) {
            return Ok(self.advance());
        }
        let found = describe(self.peek());
        let span = self.span();
        self.error(span, format!("Expected {what}, found {found}."), None);
        Err(())
    }

    /// Skip ahead to the next statement after an error.
    fn recover(&mut self) {
        let mut depth = 0i32;
        loop {
            match self.peek() {
                Tok::Eof => return,
                Tok::LBrace => depth += 1,
                Tok::RBrace => {
                    if depth == 0 {
                        return;
                    }
                    depth -= 1;
                }
                Tok::Newline if depth <= 0 => {
                    self.advance();
                    return;
                }
                _ => {}
            }
            self.advance();
        }
    }

    fn block_until_eof(&mut self) -> Block {
        let mut out = Vec::new();
        loop {
            self.skip_newlines();
            if self.at(&Tok::Eof) {
                return out;
            }
            if self.at(&Tok::RBrace) {
                let span = self.span();
                self.error(
                    span,
                    "This `}` doesn't close anything.",
                    Some("Delete it, or check the `{` above it."),
                );
                self.advance();
                continue;
            }
            match self.statement() {
                Ok(s) => out.push(s),
                Err(()) => self.recover(),
            }
        }
    }

    fn block(&mut self) -> PResult<Block> {
        let open = self.span();
        self.expect(Tok::LBrace, "`{` to start a block")?;
        let mut out = Vec::new();
        loop {
            self.skip_newlines();
            if self.eat(&Tok::RBrace) {
                return Ok(out);
            }
            if self.at(&Tok::Eof) {
                self.error(
                    open,
                    "This `{` is never closed.",
                    Some("Add a matching `}`."),
                );
                return Err(());
            }
            match self.statement() {
                Ok(s) => out.push(s),
                Err(()) => self.recover(),
            }
        }
    }

    fn end_statement(&mut self) -> PResult<()> {
        if self.at(&Tok::Newline) || self.at(&Tok::Eof) || self.at(&Tok::RBrace) {
            self.eat(&Tok::Newline);
            return Ok(());
        }
        let span = self.span();
        let found = describe(self.peek());
        self.error(
            span,
            format!("Unexpected {found} here."),
            Some("Put each statement on its own line."),
        );
        Err(())
    }

    fn statement(&mut self) -> PResult<Stmt> {
        let span = self.span();
        match self.peek().clone() {
            Tok::If => self.if_stmt(),
            Tok::Unless => {
                self.advance();
                let cond = self.expr()?;
                let body = self.block()?;
                Ok(Stmt::Unless { cond, body, span })
            }
            Tok::While => {
                self.advance();
                let cond = self.expr()?;
                let body = self.block()?;
                Ok(Stmt::While { cond, body, span })
            }
            Tok::For => self.for_stmt(),
            Tok::Fn if matches!(self.peek_at(1), Tok::Ident(_)) => self.fn_def(),
            Tok::Return => {
                self.advance();
                let value = if matches!(self.peek(), Tok::Newline | Tok::RBrace | Tok::Eof) {
                    None
                } else {
                    Some(self.expr()?)
                };
                self.end_statement()?;
                Ok(Stmt::Return(value, span))
            }
            Tok::Break => {
                self.advance();
                self.end_statement()?;
                Ok(Stmt::Break(span))
            }
            Tok::Continue => {
                self.advance();
                self.end_statement()?;
                Ok(Stmt::Continue(span))
            }
            Tok::Try => {
                self.advance();
                let body = self.block()?;
                self.skip_newlines();
                self.expect(Tok::Catch, "`catch` after `try { ... }`")?;
                let catch_var = if let Tok::Var(v) = self.peek().clone() {
                    self.advance();
                    Some(v)
                } else {
                    None
                };
                let catch_body = self.block()?;
                Ok(Stmt::TryCatch {
                    body,
                    catch_var,
                    catch_body,
                    span,
                })
            }
            Tok::Throw => {
                self.advance();
                let expr = self.expr()?;
                self.end_statement()?;
                Ok(Stmt::Throw(expr, span))
            }
            Tok::Import => {
                self.advance();
                let pspan = self.span();
                match self.advance().tok {
                    Tok::Str(parts) => match parts.as_slice() {
                        [StrPart::Lit(path)] => {
                            self.end_statement()?;
                            Ok(Stmt::Import(path.clone(), span))
                        }
                        _ => {
                            self.error(pspan, "Import path must be a plain string.", None);
                            Err(())
                        }
                    },
                    other => {
                        self.error(
                            pspan,
                            format!(
                                "Expected a file path string after `import`, found {}.",
                                describe(&other)
                            ),
                            Some("Write `import \"helpers.rebecca\"`."),
                        );
                        Err(())
                    }
                }
            }
            Tok::Model => self.model(),
            Tok::Ident(name)
                if ROUTE_METHODS.contains(&name.as_str())
                    && matches!(self.peek_at(1), Tok::Str(_)) =>
            {
                self.route(name)
            }
            _ => self.expr_statement(),
        }
    }

    fn if_stmt(&mut self) -> PResult<Stmt> {
        let span = self.span();
        self.advance();
        let cond = self.expr()?;
        let then = self.block()?;
        let save = self.pos;
        self.skip_newlines();
        let otherwise = if self.eat(&Tok::Else) {
            if self.at(&Tok::If) {
                Some(vec![self.if_stmt()?])
            } else {
                Some(self.block()?)
            }
        } else {
            self.pos = save;
            None
        };
        Ok(Stmt::If {
            cond,
            then,
            otherwise,
            span,
        })
    }

    fn for_stmt(&mut self) -> PResult<Stmt> {
        let span = self.span();
        self.advance();
        let first = self.var_name("a loop variable like `$item`")?;
        let (index, var) = if self.eat(&Tok::Comma) {
            (Some(first), self.var_name("a second loop variable")?)
        } else {
            (None, first)
        };
        if !self.eat(&Tok::In) {
            let s = self.span();
            self.error(
                s,
                "Expected `in` in this loop.",
                Some("Write it as `for $item in $list { ... }`."),
            );
            return Err(());
        }
        let iter = self.expr()?;
        let body = self.block()?;
        Ok(Stmt::For {
            index,
            var,
            iter,
            body,
            span,
        })
    }

    fn var_name(&mut self, what: &str) -> PResult<String> {
        if let Tok::Var(n) = self.peek().clone() {
            self.advance();
            return Ok(n);
        }
        let span = self.span();
        let found = describe(self.peek());
        self.error(
            span,
            format!("Expected {what}, found {found}."),
            Some("Variables start with `$`."),
        );
        Err(())
    }

    fn params(&mut self) -> PResult<Vec<String>> {
        self.expect(Tok::LParen, "`(`")?;
        let mut params = Vec::new();
        while !self.at(&Tok::RParen) {
            params.push(self.var_name("a parameter like `$name`")?);
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RParen, "`)` to close the parameters")?;
        Ok(params)
    }

    fn fn_def(&mut self) -> PResult<Stmt> {
        let span = self.span();
        self.advance();
        let Tok::Ident(name) = self.advance().tok else {
            unreachable!()
        };
        let params = self.params()?;
        let body = self.block()?;
        Ok(Stmt::Fn(FnDef {
            name,
            params,
            body,
            span,
        }))
    }

    fn model(&mut self) -> PResult<Stmt> {
        let span = self.span();
        self.advance();
        let name = match self.advance().tok {
            Tok::Ident(n) if n.starts_with(|c: char| c.is_ascii_uppercase()) => n,
            _ => {
                self.error(
                    span,
                    "A model needs a capitalized name, like `model Post { ... }`.",
                    None,
                );
                return Err(());
            }
        };
        self.expect(Tok::LBrace, "`{` after the model name")?;
        let mut fields = Vec::new();
        loop {
            while self.eat(&Tok::Newline) || self.eat(&Tok::Comma) {}
            if self.eat(&Tok::RBrace) {
                break;
            }
            let fspan = self.span();
            let fname = match self.advance().tok {
                Tok::Ident(n) => n,
                Tok::Eof => {
                    self.error(span, "This model is never closed.", Some("Add a `}`."));
                    return Err(());
                }
                other => {
                    self.error(
                        fspan,
                        format!("Expected a field name, found {}.", describe(&other)),
                        Some("Fields look like `title: text`."),
                    );
                    return Err(());
                }
            };
            self.expect(Tok::Colon, "`:` after the field name")?;
            let tspan = self.span();
            let ty = match self.advance().tok {
                Tok::Ident(t) => t,
                other => {
                    self.error(tspan, format!("Expected a field type, found {}.", describe(&other)), Some("Try text, longtext, number, bool, email, password, date, url, or a model name."));
                    return Err(());
                }
            };
            if !FIELD_TYPES.contains(&ty.as_str())
                && !ty.starts_with(|c: char| c.is_ascii_uppercase())
            {
                self.error(tspan, format!("`{ty}` isn't a field type."), Some("Try text, longtext, number, bool, email, password, date, url, or a model name."));
            }
            let mut field = FieldDef {
                name: fname,
                ty,
                required: false,
                unique: false,
                span: fspan,
            };
            while let Tok::Ident(m) = self.peek().clone() {
                match m.as_str() {
                    "required" => field.required = true,
                    "unique" => field.unique = true,
                    "optional" => field.required = false,
                    other => {
                        let s = self.span();
                        self.error(
                            s,
                            format!("`{other}` isn't a field option."),
                            Some("Options are `required` and `unique`."),
                        );
                    }
                }
                self.advance();
            }
            fields.push(field);
        }
        Ok(Stmt::Model(ModelDef { name, fields, span }))
    }

    fn route(&mut self, method: String) -> PResult<Stmt> {
        let span = self.span();
        self.advance();
        let pspan = self.span();
        let Tok::Str(parts) = self.advance().tok else {
            unreachable!()
        };
        let path = match parts.as_slice() {
            [StrPart::Lit(p)] if p.starts_with('/') => p.clone(),
            _ => {
                self.error(
                    pspan,
                    "A route path must be a plain string that starts with `/`.",
                    Some("Use `:name` for parts that change, like \"/posts/:id\"."),
                );
                return Err(());
            }
        };
        let body = self.block()?;
        Ok(Stmt::Route(RouteDef {
            method,
            path,
            body,
            span,
        }))
    }

    fn expr_statement(&mut self) -> PResult<Stmt> {
        let span = self.span();
        let mut expr = self.expr()?;
        let op = match self.peek() {
            Tok::Eq => Some(AssignOp::Set),
            Tok::PlusEq => Some(AssignOp::Add),
            Tok::MinusEq => Some(AssignOp::Sub),
            _ => None,
        };
        if let Some(op) = op {
            if !matches!(
                expr,
                Expr::Var(..) | Expr::Member { .. } | Expr::Index { .. }
            ) {
                let s = expr.span();
                let hint = if let Expr::Ident(n, _) = &expr {
                    Some(format!("Did you mean `${n}`? Variables start with `$`."))
                } else {
                    None
                };
                self.errors.push(Diagnostic {
                    message: "You can only assign to a variable, a field or a list item.".into(),
                    hint,
                    span: s,
                });
                return Err(());
            }
            self.advance();
            let value = self.expr()?;
            self.end_statement()?;
            return Ok(Stmt::Assign {
                target: expr,
                op,
                value,
                span,
            });
        }
        // A `{` after a call or a bare name is a block of child elements: `card { ... }`.
        if self.at(&Tok::LBrace) {
            match expr {
                Expr::Call { ref mut block, .. } if block.is_none() => *block = Some(self.block()?),
                Expr::Ident(ref name, s) => {
                    let name = name.clone();
                    let b = self.block()?;
                    expr = Expr::Call {
                        callee: Box::new(Expr::Ident(name, s)),
                        args: vec![],
                        block: Some(b),
                        span: s,
                    };
                }
                _ => {}
            }
        } else if let Expr::Ident(ref name, s) = expr {
            // A bare name on its own line is a call with no arguments: `auth`, `divider`.
            expr = Expr::Call {
                callee: Box::new(Expr::Ident(name.clone(), s)),
                args: vec![],
                block: None,
                span: s,
            };
        }
        self.end_statement()?;
        Ok(Stmt::Expr(expr))
    }

    // ----- expressions -----

    pub fn expr(&mut self) -> PResult<Expr> {
        let cond = self.binary(0)?;
        if self.eat(&Tok::Question) {
            let then = self.expr()?;
            self.expect(Tok::Colon, "`:` in this `? :` expression")?;
            let otherwise = self.expr()?;
            let span = cond.span();
            return Ok(Expr::Ternary {
                cond: Box::new(cond),
                then: Box::new(then),
                otherwise: Box::new(otherwise),
                span,
            });
        }
        Ok(cond)
    }

    fn binop(&self) -> Option<(BinOp, u8)> {
        Some(match self.peek() {
            Tok::Or => (BinOp::Or, 1),
            Tok::And => (BinOp::And, 2),
            Tok::EqEq => (BinOp::Eq, 3),
            Tok::BangEq => (BinOp::Ne, 3),
            Tok::Lt => (BinOp::Lt, 4),
            Tok::LtEq => (BinOp::Le, 4),
            Tok::Gt => (BinOp::Gt, 4),
            Tok::GtEq => (BinOp::Ge, 4),
            Tok::Plus => (BinOp::Add, 5),
            Tok::Minus => (BinOp::Sub, 5),
            Tok::Star => (BinOp::Mul, 6),
            Tok::Slash => (BinOp::Div, 6),
            Tok::Percent => (BinOp::Rem, 6),
            _ => return None,
        })
    }

    fn binary(&mut self, min: u8) -> PResult<Expr> {
        let mut left = self.unary()?;
        while let Some((op, prec)) = self.binop() {
            if prec <= min {
                break;
            }
            let span = self.span();
            self.advance();
            self.skip_newlines();
            let right = self.binary(prec)?;
            left = Expr::Binary {
                left: Box::new(left),
                op,
                right: Box::new(right),
                span,
            };
        }
        Ok(left)
    }

    fn unary(&mut self) -> PResult<Expr> {
        let span = self.span();
        if self.eat(&Tok::Minus) {
            let e = self.unary()?;
            return Ok(Expr::Unary {
                op: UnOp::Neg,
                expr: Box::new(e),
                span,
            });
        }
        if self.eat(&Tok::Bang) || self.eat(&Tok::Not) {
            let e = self.unary()?;
            return Ok(Expr::Unary {
                op: UnOp::Not,
                expr: Box::new(e),
                span,
            });
        }
        self.postfix()
    }

    fn postfix(&mut self) -> PResult<Expr> {
        let mut e = self.primary()?;
        loop {
            let span = self.span();
            if self.at(&Tok::LParen) {
                self.advance();
                let mut args = Vec::new();
                while !self.at(&Tok::RParen) {
                    args.push(self.expr()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(Tok::RParen, "`)` to close this call")?;
                e = Expr::Call {
                    callee: Box::new(e),
                    args,
                    block: None,
                    span,
                };
            } else if self.eat(&Tok::Dot) {
                let name = match self.advance().tok {
                    Tok::Ident(n) => n,
                    other => {
                        self.error(
                            span,
                            format!("Expected a name after `.`, found {}.", describe(&other)),
                            None,
                        );
                        return Err(());
                    }
                };
                e = Expr::Member {
                    object: Box::new(e),
                    name,
                    span,
                };
            } else if self.eat(&Tok::LBracket) {
                let index = self.expr()?;
                self.expect(Tok::RBracket, "`]`")?;
                e = Expr::Index {
                    object: Box::new(e),
                    index: Box::new(index),
                    span,
                };
            } else {
                return Ok(e);
            }
        }
    }

    fn primary(&mut self) -> PResult<Expr> {
        let span = self.span();
        if matches!(self.peek(), Tok::Newline | Tok::Eof | Tok::RBrace) {
            self.error(
                span,
                "Expected a value here.",
                Some("Something is missing at the end of this line."),
            );
            return Err(());
        }
        let tok = self.advance().tok;
        Ok(match tok {
            Tok::Num(n) => Expr::Num(n, span),
            Tok::True => Expr::Bool(true, span),
            Tok::False => Expr::Bool(false, span),
            Tok::Null => Expr::Null(span),
            Tok::Var(n) => Expr::Var(n, span),
            Tok::Ident(n) => Expr::Ident(n, span),
            Tok::Str(parts) => self.string(parts, span)?,
            Tok::LParen => {
                let e = self.expr()?;
                self.expect(Tok::RParen, "`)`")?;
                e
            }
            Tok::LBracket => {
                let mut items = Vec::new();
                while !self.at(&Tok::RBracket) {
                    items.push(self.expr()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(Tok::RBracket, "`]` to close the list")?;
                Expr::List(items, span)
            }
            Tok::LBrace => {
                let mut fields = Vec::new();
                loop {
                    while self.eat(&Tok::Newline) || self.eat(&Tok::Comma) {}
                    if self.eat(&Tok::RBrace) {
                        break;
                    }
                    let kspan = self.span();
                    let key = match self.advance().tok {
                        Tok::Ident(k) => k,
                        Tok::Str(p) => match p.as_slice() {
                            [StrPart::Lit(k)] => k.clone(),
                            _ => String::new(),
                        },
                        Tok::Var(k) => {
                            // `{ $title }` is short for `{ title: $title }`
                            fields.push((k.clone(), Expr::Var(k, kspan)));
                            continue;
                        }
                        other if keyword_text(&other).is_some() => {
                            keyword_text(&other).unwrap().to_string()
                        }
                        other => {
                            self.error(
                                kspan,
                                format!("Expected a key, found {}.", describe(&other)),
                                Some("Records look like `{ title: \"Hi\", likes: 3 }`."),
                            );
                            return Err(());
                        }
                    };
                    self.expect(Tok::Colon, "`:` after the key")?;
                    self.skip_newlines();
                    let value = self.expr()?;
                    fields.push((key, value));
                }
                Expr::Record(fields, span)
            }
            Tok::Fn => {
                let params = self.params()?;
                let body = self.block()?;
                Expr::Lambda { params, body, span }
            }
            other => {
                let hint = match other {
                    Tok::Newline | Tok::Eof => {
                        Some("Something is missing at the end of this line.")
                    }
                    Tok::Eq => Some("Use `==` to compare."),
                    _ => None,
                };
                self.error(
                    span,
                    format!("Expected a value, found {}.", describe(&other)),
                    hint,
                );
                return Err(());
            }
        })
    }

    fn string(&mut self, parts: Vec<StrPart>, span: Span) -> PResult<Expr> {
        let mut pieces = Vec::new();
        for part in parts {
            match part {
                StrPart::Lit(s) => pieces.push(StrPiece::Lit(s)),
                StrPart::Code(code, at) => {
                    let (tokens, errs) = lex_at(&code, at.line, at.col);
                    let mut sub = Parser {
                        tokens,
                        pos: 0,
                        errors: Vec::new(),
                    };
                    for e in errs {
                        sub.errors.push(Diagnostic {
                            message: e.message,
                            hint: None,
                            span: e.span,
                        });
                    }
                    let parsed = sub.expr();
                    if parsed.is_ok() && !matches!(sub.peek(), Tok::Newline | Tok::Eof) {
                        let s = sub.span();
                        sub.error(s, "Only one value fits inside `{...}` in a string.", None);
                    }
                    self.errors.append(&mut sub.errors);
                    match parsed {
                        Ok(e) => pieces.push(StrPiece::Expr(e)),
                        Err(()) => return Err(()),
                    }
                }
            }
        }
        Ok(Expr::Str(pieces, span))
    }
}

fn keyword_text(tok: &Tok) -> Option<&'static str> {
    super::lexer::KEYWORDS
        .iter()
        .copied()
        .find(|k| super::lexer::keyword(k).as_ref() == Some(tok))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(src: &str) -> Block {
        let p = parse(src);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        p.program
    }

    #[test]
    fn parses_routes_models_and_ui_blocks() {
        let prog = ok(r#"
#define CHILL
model Post {
  title: text required
  body: longtext
}
auth
get "/" {
  page("Posts") {
    for $p in Post.all() {
      card { text($p.title) }
    }
  }
}
"#);
        assert!(matches!(prog[0], Stmt::Model(_)));
        assert!(matches!(&prog[1], Stmt::Expr(Expr::Call { .. })));
        assert!(matches!(prog[2], Stmt::Route(_)));
    }

    #[test]
    fn if_else_chains_and_precedence() {
        let prog =
            ok("if 1 + 2 * 3 == 7 and true { $a = 1 } else if false { $a = 2 } else { $a = 3 }");
        let Stmt::If {
            cond: Expr::Binary { op, .. },
            otherwise,
            ..
        } = &prog[0]
        else {
            panic!()
        };
        assert_eq!(*op, BinOp::And);
        assert!(otherwise.is_some());
    }

    #[test]
    fn reports_several_errors_with_hints() {
        let p = parse("title = 3\n$x = \nmodel post {}\n");
        assert!(p.errors.len() >= 3, "{:?}", p.errors);
        assert!(p.errors[0].hint.as_deref().unwrap_or("").contains("$title"));
    }

    #[test]
    fn interpolation_parses_expressions() {
        let prog = ok("$s = \"Hi {$user.name}, you have {$n + 1} posts\"");
        let Stmt::Assign {
            value: Expr::Str(pieces, _),
            ..
        } = &prog[0]
        else {
            panic!()
        };
        assert_eq!(pieces.len(), 5);
    }
}
