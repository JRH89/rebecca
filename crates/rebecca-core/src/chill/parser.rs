//! Parser for chill-mode Rebecca. Collects every error it can instead of stopping at the first.

use std::sync::Arc;

use super::ast::*;
use super::interp::UI_BUILTINS;
use super::lexer::{lex, lex_at, lex_style, StrPart, Tok, Token};
use super::style;
use super::value::format_num;
use crate::span::Span;

pub const ROUTE_METHODS: &[&str] = &["get", "post", "put", "patch", "delete"];
pub const FIELD_TYPES: &[&str] = &[
    "text", "longtext", "number", "bool", "email", "password", "date", "url",
];

/// Type names from other languages, and what they're called here.
const TYPE_ALIASES: &[(&str, &str)] = &[
    ("string", "text"),
    ("str", "text"),
    ("int", "number"),
    ("integer", "number"),
    ("float", "number"),
    ("num", "number"),
    ("boolean", "bool"),
];

const FIELD_TYPE_HINT: &str = "Try text, longtext, number, bool, email, password, date, url, choice(\"a\", \"b\"), or a model name.";

/// Functions that take a function, so `.done` inside them is short for `$it => $it.done`.
const TAKES_FN: &[&str] = &[
    "map",
    "filter",
    "reject",
    "find",
    "find_index",
    "count",
    "any",
    "all",
    "each",
    "sort",
    "sort_by",
    "group_by",
    "sum",
    "avg",
    "min",
    "max",
    "min_by",
    "max_by",
    "where",
];

/// How other languages start a statement, and what to write instead.
const FOREIGN: &[(&str, &str)] = &[
    ("let", "Variables don't need `let`. Write `$x = 1`."),
    ("const", "Variables don't need `const`. Write `$x = 1`."),
    ("var", "Variables don't need `var`. Write `$x = 1`."),
    ("function", FUNCTIONS),
    ("def", FUNCTIONS),
    ("func", FUNCTIONS),
    ("elif", "Write `else if`."),
    ("elsif", "Write `else if`."),
    ("elseif", "Write `else if`."),
    ("foreach", "Write `for $item in $list { ... }`."),
    (
        "loop",
        "Write `repeat 3 { ... }`, or `while true { ... }` to go on until a `break`.",
    ),
    ("until", "Write `while not $done { ... }`."),
    (
        "do",
        "Write `while true { ... }`, with `if $done { break }` inside.",
    ),
    ("switch", "Write `match $x { \"a\" => ..., else => ... }`."),
    ("class", RECORDS),
    ("struct", RECORDS),
    ("interface", RECORDS),
    (
        "enum",
        "Use text, like `\"open\"`, or a field with `choice(\"open\", \"closed\")`.",
    ),
    ("use", BUILT_IN),
    ("require", BUILT_IN),
    ("include", BUILT_IN),
    ("from", BUILT_IN),
    ("await", "Nothing needs `await` here. Leave it out."),
    ("async", "Nothing needs `async` here. Leave it out."),
    (
        "assert",
        "Write `expect $x == 3`, inside a `test \"...\" { }`.",
    ),
    (
        "delete",
        "Write `$record.remove(\"name\")`, or `$post.delete()` for something saved.",
    ),
    (
        "del",
        "Write `$record.remove(\"name\")`, or `$post.delete()` for something saved.",
    ),
    ("unset", "Write `$record.remove(\"name\")`, or `$x = null`."),
];
const FUNCTIONS: &str = "Functions start with `fn`, like `fn greet($name) { ... }`.";
const RECORDS: &str =
    "Use `model Post { ... }` for saved data, or a record like `{ name: \"Ada\" }`.";
const BUILT_IN: &str =
    "What's built in is always there. For a file of your own, write `import \"helpers.rebecca\"`.";
const BRACES: &str =
    "What belongs together goes between `{` and `}`, like `if $x > 3 { print $x }`.";
const PICK_ONE: &str = "To choose between two values, write `$x > 3 ? \"big\" : \"small\"`.";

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
    let mut p = Parser::new(tokens);
    for e in lex_errors {
        p.errors.push(Diagnostic {
            message: e.message,
            hint: e.hint,
            span: e.span,
        });
    }
    let program = p.block_until_eof();
    Parsed {
        program,
        errors: p.errors,
    }
}

/// Parse the text of one style value, like `"2 solid red"`.
pub fn parse_style_value(src: &str, at: Span) -> Result<Vec<StyleValue>, Diagnostic> {
    let (tokens, errors) = lex_style(src, at.line, at.col);
    let mut p = Parser::new(tokens);
    let mut values = Vec::new();
    while errors.is_empty() && !matches!(p.peek(), Tok::Newline | Tok::Eof) {
        match p.style_value() {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    let problem = errors
        .into_iter()
        .map(|e| e.message)
        .chain(p.errors.into_iter().map(|e| e.message))
        .next();
    match problem {
        Some(message) => Err(Diagnostic {
            message,
            hint: None,
            span: at,
        }),
        None => Ok(values),
    }
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    errors: Vec<Diagnostic>,
    /// Blocks around the current statement. Declarations only make sense at 0.
    depth: usize,
    /// Where a `.name` with nothing before the dot was used, until a function call claims it.
    implicit_it: Option<Span>,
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
        Tok::Dot => "`.`".into(),
        Tok::Color(c) => format!("the color {c}"),
        Tok::FatArrow => "`=>`".into(),
        Tok::Question => "`?`".into(),
        Tok::QuestionDot => "`?.`".into(),
        Tok::QuestionQuestion => "`??`".into(),
        Tok::Bang => "`!`".into(),
        Tok::PlusEq => "`+=`".into(),
        Tok::MinusEq => "`-=`".into(),
        Tok::StarEq => "`*=`".into(),
        Tok::SlashEq => "`/=`".into(),
        Tok::PlusPlus => "`++`".into(),
        Tok::MinusMinus => "`--`".into(),
        Tok::EqEq => "`==`".into(),
        Tok::BangEq => "`!=`".into(),
        Tok::DotDot => "`..`".into(),
        Tok::Ellipsis => "`...`".into(),
        Tok::Plus => "`+`".into(),
        Tok::Minus => "`-`".into(),
        Tok::Star => "`*`".into(),
        Tok::Power => "`**`".into(),
        Tok::Slash => "`/`".into(),
        Tok::Lt => "`<`".into(),
        Tok::Gt => "`>`".into(),
        Tok::Percent => "`%`".into(),
        Tok::LtEq => "`<=`".into(),
        Tok::GtEq => "`>=`".into(),
        other => format!("`{}`", format!("{other:?}").to_lowercase()),
    }
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Parser {
            tokens,
            pos: 0,
            errors: Vec::new(),
            depth: 0,
            implicit_it: None,
        }
    }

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
    /// The token `n` before the next one.
    fn before(&self, n: usize) -> &Tok {
        &self.tokens[self.pos.saturating_sub(n)].tok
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
        self.depth += 1;
        let block = self.block_body();
        self.depth -= 1;
        block
    }

    fn block_body(&mut self) -> PResult<Block> {
        let open = self.span();
        if !self.at(&Tok::LBrace) {
            let hint = match self.peek() {
                Tok::Eq => "Use `==` to compare.",
                Tok::Ellipsis => "A range has two dots: `1..5` is 1, 2, 3, 4 and 5.",
                Tok::Ident(w) if w == "between" => "Write `if 1 <= $x <= 9 { ... }`.",
                _ => BRACES,
            };
            let found = describe(self.peek());
            self.error(
                open,
                format!("Expected `{{` to start a block, found {found}."),
                Some(hint),
            );
            return Err(());
        }
        self.advance();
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
        let hint = self.why_not_here();
        self.error(span, format!("Didn't expect {found} here."), Some(&hint));
        Err(())
    }

    /// Whether `word` comes later on this line.
    fn later(&self, tok: &Tok) -> bool {
        (0..)
            .map(|n| self.peek_at(n))
            .take_while(|t| !matches!(t, Tok::Newline | Tok::Eof))
            .any(|t| t == tok)
    }

    /// What someone probably meant when a statement goes on after it should have ended.
    fn why_not_here(&self) -> String {
        let before = &self.tokens[self.pos.saturating_sub(1)];
        let here = self.span();
        let touching =
            before.span.line == here.line && before.span.col + before.span.len == here.col;
        let value = |t: &Tok| {
            matches!(
                t,
                Tok::Str(_) | Tok::Num(_) | Tok::Var(_) | Tok::True | Tok::False | Tok::Null
            )
        };
        match (&before.tok, self.peek()) {
            (_, Tok::If) if self.later(&Tok::Else) => PICK_ONE.into(),
            (_, Tok::If | Tok::Unless | Tok::While | Tok::For) => {
                "This part goes first, like `if $x > 3 { print $x }`.".into()
            }
            (Tok::Ident(f), Tok::Str(_)) if touching => {
                format!("Leave out the `{f}`. `{{...}}` works in every text.")
            }
            (Tok::Ident(w), _) if w == "new" => "Leave out `new`.".into(),
            (Tok::Ident(f), t) if value(t) => {
                format!("Inside a line, a call needs brackets: `{f}(...)`.")
            }
            (Tok::Var(a), Tok::Ident(b)) if matches!(self.peek_at(1), Tok::Eq) => {
                format!("Names can't have spaces. Write `${a}_{b}`.")
            }
            (Tok::Var(a), Tok::Comma) if matches!(self.peek_at(1), Tok::Var(_)) => {
                format!("Give each one its own line, like `${a} = $list[0]`.")
            }
            (t, Tok::Comma) if value(t) => {
                "A list goes in square brackets, like `[1, 2, 3]`.".into()
            }
            (Tok::MinusMinus, _) => "Comments start with `#`.".into(),
            (_, Tok::Eq) => "Set one thing at a time, each on its own line.".into(),
            (t, next) if value(next) && (value(t) || matches!(t, Tok::RParen | Tok::RBracket)) => {
                "Put a comma between them, or put the value in the text: `\"Hi {$name}\"`.".into()
            }
            _ => "Put each statement on its own line.".into(),
        }
    }

    fn statement(&mut self) -> PResult<Stmt> {
        let outer = self.implicit_it.take();
        let stmt = self.statement_kind();
        self.check_implicit_it();
        self.implicit_it = outer;
        stmt
    }

    /// `.done` has to end up inside a call like `filter`, which gives it something to read from.
    fn check_implicit_it(&mut self) {
        if let Some(span) = self.implicit_it.take() {
            self.error(
                span,
                "There's nothing before this dot.",
                Some("Write `$thing.name`. The short form `.name` works inside map, filter, sort_by and friends."),
            );
        }
    }

    fn statement_kind(&mut self) -> PResult<Stmt> {
        let span = self.span();
        match self.peek().clone() {
            Tok::Minus if matches!(self.peek_at(1), Tok::Minus) => {
                self.error(
                    span,
                    "Didn't expect `--` here.",
                    Some("Comments start with `#`."),
                );
                Err(())
            }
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
                    Some(self.expr_or_command()?)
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
                if !self.eat(&Tok::Catch) {
                    let found = describe(self.peek());
                    let at = self.span();
                    self.error(
                        at,
                        format!("Expected `catch` after `try {{ ... }}`, found {found}."),
                        Some("Write `try { ... } catch $problem { ... }`."),
                    );
                    return Err(());
                }
                let brackets = self.eat(&Tok::LParen);
                let catch_var = if let Tok::Var(v) = self.peek().clone() {
                    self.advance();
                    Some(v)
                } else {
                    None
                };
                if brackets {
                    self.expect(Tok::RParen, "`)`")?;
                }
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
                if matches!(self.peek(), Tok::Ident(w) if w == "new") {
                    let at = self.span();
                    self.error(
                        at,
                        "Errors are just text here.",
                        Some("Write `throw \"What went wrong\"`."),
                    );
                    return Err(());
                }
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
                            Some(BUILT_IN),
                        );
                        Err(())
                    }
                }
            }
            Tok::Model => self.model(),
            Tok::Ident(word) if self.starts_declaration(&word) => self.declaration(&word),
            Tok::Ident(word) if word == "repeat" && self.starts_repeat() => {
                self.advance();
                let count = self.expr()?;
                // `repeat 3 times { ... }` reads well too.
                if matches!(self.peek(), Tok::Ident(w) if w == "times") {
                    self.advance();
                }
                let body = self.block()?;
                Ok(Stmt::Repeat { count, body, span })
            }
            Tok::Ident(word)
                if word == "expect" && !matches!(self.peek_at(1), Tok::Eq | Tok::Dot) =>
            {
                self.advance();
                let e = self.expr()?;
                self.end_statement()?;
                Ok(Stmt::Expect(e, span))
            }
            Tok::Ident(word)
                if FOREIGN.iter().any(|(w, _)| *w == word) && self.starts_foreign(&word) =>
            {
                let hint = FOREIGN.iter().find(|(w, _)| *w == word).map(|(_, h)| *h);
                self.error(span, format!("Rebecca doesn't have `{word}`."), hint);
                Err(())
            }
            Tok::Ident(name)
                if ROUTE_METHODS.contains(&name.as_str())
                    && matches!(self.peek_at(1), Tok::Str(_)) =>
            {
                self.route(name)
            }
            _ => self.expr_statement(),
        }
    }

    /// Whether a word from another language is used like there, and isn't the name of a function.
    fn starts_foreign(&self, word: &str) -> bool {
        let own = self
            .tokens
            .windows(2)
            .any(|t| t[0].tok == Tok::Fn && matches!(&t[1].tok, Tok::Ident(n) if n == word));
        match self.peek_at(1) {
            _ if own => false,
            Tok::Ident(w) => w != "is",
            Tok::Var(_) => true,
            Tok::Str(_) if word == "delete" => false,
            Tok::LParen => {
                matches!(word, "foreach" | "elif" | "elsif" | "elseif" | "switch")
                    && self.brace_after_parens(1)
            }
            Tok::LBrace => matches!(word, "do" | "loop"),
            Tok::Num(_) | Tok::Str(_) | Tok::Not | Tok::True | Tok::False => true,
            _ => false,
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
        let wrong = match self.peek() {
            Tok::LParen => {
                Some("Write `for $i in 0..9 { ... }` to count, or `for $item in $list { ... }`.")
            }
            Tok::Ident(w) if w == "each" => Some("Leave out `each`: `for $item in $list { ... }`."),
            _ => None,
        };
        if wrong.is_some() {
            let at = self.span();
            self.error(at, "This loop needs a variable first.", wrong);
            return Err(());
        }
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
        let hint = match self.peek() {
            Tok::Ident(n) => format!("Variables start with `$`, like `${n}`."),
            _ => "Variables start with `$`.".into(),
        };
        self.error(
            span,
            format!("Expected {what}, found {found}."),
            Some(&hint),
        );
        Err(())
    }

    fn params(&mut self) -> PResult<Vec<Param>> {
        self.expect(Tok::LParen, "`(`")?;
        let mut params = Vec::new();
        while !self.at(&Tok::RParen) {
            let name = self.var_name("a parameter like `$name`")?;
            let default = if self.eat(&Tok::Eq) {
                Some(self.expr()?)
            } else {
                None
            };
            params.push(Param { name, default });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RParen, "`)` to close the parameters")?;
        Ok(params)
    }

    /// `{ ... }`, or `=> value` for a function that's one expression.
    fn fn_body(&mut self) -> PResult<Block> {
        if self.at(&Tok::FatArrow) {
            self.arrow_body()
        } else {
            self.block()
        }
    }

    fn arrow_body(&mut self) -> PResult<Block> {
        self.expect(Tok::FatArrow, "`=>`")?;
        self.skip_newlines();
        if self.at(&Tok::LBrace) && !self.at_record() {
            return self.block();
        }
        let outer = self.implicit_it.take();
        let stmt = self.one_liner();
        self.check_implicit_it();
        self.implicit_it = outer;
        Ok(vec![stmt?])
    }

    /// What can follow `=>` without braces: a value, a call or an assignment.
    fn one_liner(&mut self) -> PResult<Stmt> {
        let span = self.span();
        let e = self.expr_or_command()?;
        match self.assign_op() {
            Some(op) => self.assignment(e, op, span),
            None => Ok(Stmt::Expr(e)),
        }
    }

    /// Whether the `{` here opens a record (`{ a: 1 }`, `{ $a, $b }`, `{}`) instead of a block.
    fn at_record(&self) -> bool {
        let mut n = 1;
        while matches!(self.peek_at(n), Tok::Newline) {
            n += 1;
        }
        match self.peek_at(n) {
            Tok::RBrace | Tok::Ellipsis => true,
            Tok::Var(_) => matches!(self.peek_at(n + 1), Tok::Comma),
            Tok::Ident(_) | Tok::Str(_) => matches!(self.peek_at(n + 1), Tok::Colon),
            other => keyword_text(other).is_some() && matches!(self.peek_at(n + 1), Tok::Colon),
        }
    }

    fn fn_def(&mut self) -> PResult<Stmt> {
        let span = self.span();
        self.advance();
        let Tok::Ident(name) = self.advance().tok else {
            unreachable!()
        };
        let params = Arc::new(self.params()?);
        let body = Arc::new(self.fn_body()?);
        Ok(Stmt::Fn(FnDef {
            name,
            params,
            body,
            span,
        }))
    }

    // ----- declarations that start with an ordinary word -----

    fn starts_declaration(&self, word: &str) -> bool {
        let next = self.peek_at(1);
        match word {
            "style" => matches!(next, Tok::Ident(_)),
            "animation" => matches!(next, Tok::Ident(_)),
            "theme" => matches!(next, Tok::LBrace | Tok::Str(_) | Tok::Ident(_)),
            "test" => matches!(next, Tok::Str(_)) && matches!(self.peek_at(2), Tok::LBrace),
            "every" => matches!(next, Tok::Num(_) | Tok::Ident(_)),
            "resource" => {
                matches!(next, Tok::Ident(n) if n.starts_with(|c: char| c.is_ascii_uppercase()))
            }
            _ => false,
        }
    }

    fn declaration(&mut self, word: &str) -> PResult<Stmt> {
        let span = self.span();
        if self.depth > 0 {
            self.error(
                span,
                format!("`{word}` belongs at the top level of a file."),
                Some("Move it out of this block. Style one element with `card(padding: 20)` or `card.name`."),
            );
            return Err(());
        }
        self.advance();
        match word {
            "style" => {
                let mut targets = vec![self.dotted_name("a style name")?];
                while self.eat(&Tok::Comma) {
                    self.skip_newlines();
                    targets.push(self.dotted_name("another style name")?);
                }
                if let Tok::Ident(inside) = self.peek().clone() {
                    let (at, outer) = (self.span(), targets[targets.len() - 1].join("."));
                    self.error(
                        at,
                        format!("To style a {inside} inside {outer}, put one block in the other."),
                        Some(&format!("Like `style {outer} {{ {inside} {{ ... }} }}`.")),
                    );
                    return Err(());
                }
                let body = self.style_body()?;
                self.check_style(&body);
                Ok(Stmt::Style(StyleDef {
                    targets,
                    body,
                    span,
                }))
            }
            "theme" => {
                let pspan = self.span();
                let preset = match self.peek().clone() {
                    name @ (Tok::Str(_) | Tok::Ident(_)) => {
                        self.advance();
                        let name = match name {
                            Tok::Ident(n) => n,
                            Tok::Str(parts) => match parts.as_slice() {
                                [StrPart::Lit(n)] => n.clone(),
                                _ => String::new(),
                            },
                            _ => unreachable!(),
                        };
                        if style::theme::preset(&name).is_none() {
                            let names = style::theme::PRESETS.iter().map(|p| p.name);
                            let hint = match super::interp::closest(&name, names.clone()) {
                                Some(c) => format!("Did you mean `{c}`?"),
                                None => {
                                    format!("Try {}.", names.collect::<Vec<_>>().join(", "))
                                }
                            };
                            self.error(
                                pspan,
                                format!("There's no theme called `{name}`."),
                                Some(&hint),
                            );
                        }
                        Some((name, pspan))
                    }
                    _ => None,
                };
                let body = if self.at(&Tok::LBrace) {
                    self.style_body()?
                } else {
                    self.end_statement()?;
                    StyleBody::default()
                };
                self.errors.extend(style::theme::check(&body));
                Ok(Stmt::Theme(ThemeDef { preset, body, span }))
            }
            "animation" => self.animation(span),
            "test" => {
                let Tok::Str(parts) = self.advance().tok else {
                    unreachable!()
                };
                let name = parts
                    .iter()
                    .map(|p| match p {
                        StrPart::Lit(s) => s.as_str(),
                        StrPart::Code(c, _) => c.as_str(),
                    })
                    .collect();
                let body = Arc::new(self.block()?);
                Ok(Stmt::Test(TestDef { name, body, span }))
            }
            "every" => self.every(span),
            _ => {
                let Tok::Ident(name) = self.advance().tok else {
                    unreachable!()
                };
                self.end_statement()?;
                Ok(Stmt::Resource(name, span))
            }
        }
    }

    /// The rest of `every 10 minutes { ... }` or `every day at "9:00" { ... }`.
    fn every(&mut self, span: Span) -> PResult<Stmt> {
        const DAY: f64 = 86_400.0;
        let at = self.span();
        let count = match *self.peek() {
            Tok::Num(n) => {
                self.advance();
                Some(n)
            }
            _ => None,
        };
        let unit_at = self.span();
        let unit = match self.peek().clone() {
            Tok::Ident(unit) => {
                self.advance();
                unit
            }
            _ => String::new(),
        };
        let one = match unit.strip_suffix('s').unwrap_or(&unit) {
            "second" => 1.0,
            "minute" => 60.0,
            "hour" => 3600.0,
            "day" => DAY,
            "week" => 7.0 * DAY,
            _ => {
                self.error(
                    unit_at,
                    match count {
                        Some(n) if unit.is_empty() => format!("Every {n} what?"),
                        _ => format!("I don't know how long a `{unit}` is."),
                    },
                    Some("Say seconds, minutes, hours, days or weeks, like `every 10 minutes { ... }`."),
                );
                return Err(());
            }
        };
        let seconds = one * count.unwrap_or(1.0);
        if seconds < 1.0 {
            self.error(at, "This can't run more than once a second.", None);
            return Err(());
        }
        let mut words = count.map_or(unit.clone(), |n| format!("{n} {unit}"));
        // Weeks start on Monday, and 1970 started on a Thursday.
        let mut offset = if seconds % (7.0 * DAY) == 0.0 {
            4.0 * DAY
        } else {
            0.0
        };
        if matches!(self.peek(), Tok::Ident(w) if w == "at") {
            self.advance();
            let time_at = self.span();
            let text = match self.advance().tok {
                Tok::Str(parts) => match parts.as_slice() {
                    [StrPart::Lit(t)] => t.clone(),
                    _ => String::new(),
                },
                _ => String::new(),
            };
            let clock = text.split_once(':').and_then(|(h, m)| {
                let (h, m): (u32, u32) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
                (h < 24 && m < 60).then_some(f64::from(h * 3600 + m * 60))
            });
            match clock {
                _ if one < DAY => {
                    self.error(
                        time_at,
                        "`at` goes with days and weeks.",
                        Some("Like `every day at \"9:00\" { ... }`."),
                    );
                    return Err(());
                }
                None => {
                    self.error(
                        time_at,
                        "`at` needs a time from \"0:00\" to \"23:59\".",
                        Some("Like `every day at \"9:00\" { ... }`."),
                    );
                    return Err(());
                }
                Some(clock) => {
                    offset += clock;
                    words = format!("{words} at {text}");
                }
            }
        }
        let body = Arc::new(self.block()?);
        Ok(Stmt::Every(EveryDef {
            words,
            seconds,
            offset,
            body,
            span,
        }))
    }

    fn check_style(&mut self, body: &StyleBody) {
        self.errors.extend(style::check(body));
    }

    fn dotted_name(&mut self, what: &str) -> PResult<Vec<String>> {
        let mut out = Vec::new();
        loop {
            let span = self.span();
            match self.advance().tok {
                Tok::Ident(n) => out.push(n),
                other => {
                    let hint = matches!(other, Tok::Dot)
                        .then_some("Names here don't start with a dot. Just write the name.");
                    let found = describe(&other);
                    self.error(span, format!("Expected {what}, found {found}."), hint);
                    return Err(());
                }
            }
            if !self.eat(&Tok::Dot) {
                return Ok(out);
            }
        }
    }

    fn animation(&mut self, span: Span) -> PResult<Stmt> {
        let Tok::Ident(name) = self.advance().tok else {
            unreachable!()
        };
        self.expect(Tok::LBrace, "`{` after the animation's name")?;
        let mut frames = Vec::new();
        loop {
            while self.eat(&Tok::Newline) || self.eat(&Tok::Comma) {}
            if self.eat(&Tok::RBrace) {
                break;
            }
            let fspan = self.span();
            let at = match self.advance().tok {
                Tok::Ident(w) if w == "from" => 0.0,
                Tok::Ident(w) if w == "to" => 100.0,
                Tok::Num(n) if self.eat(&Tok::Percent) && (0.0..=100.0).contains(&n) => n,
                other => {
                    let found = describe(&other);
                    self.error(
                        fspan,
                        format!("Expected a moment in the animation, found {found}."),
                        Some("Use `from { ... }`, `50% { ... }` and `to { ... }`."),
                    );
                    return Err(());
                }
            };
            let body = self.style_body()?;
            self.check_style(&body);
            frames.push((at, body));
        }
        if frames.is_empty() {
            self.error(
                span,
                "This animation doesn't do anything yet.",
                Some("Give it a `from { ... }` and a `to { ... }`."),
            );
        }
        Ok(Stmt::Animation(AnimationDef { name, frames, span }))
    }

    // ----- style blocks -----

    /// Right after the previous token, with no space between them.
    fn touching(&self) -> bool {
        self.pos > 0 && {
            let (a, b) = (self.tokens[self.pos - 1].span, self.span());
            a.line == b.line && a.col + a.len == b.col
        }
    }

    fn style_body(&mut self) -> PResult<StyleBody> {
        let open = self.span();
        self.expect(Tok::LBrace, "`{` to start the styles")?;
        let mut body = StyleBody::default();
        loop {
            while self.eat(&Tok::Newline) || self.eat(&Tok::Comma) {}
            if self.eat(&Tok::RBrace) {
                return Ok(body);
            }
            if self.at(&Tok::Eof) {
                self.error(
                    open,
                    "This `{` is never closed.",
                    Some("Add a matching `}`."),
                );
                return Err(());
            }
            if self.style_entry(&mut body).is_err() {
                self.recover();
            }
        }
    }

    fn style_entry(&mut self, body: &mut StyleBody) -> PResult<()> {
        let span = self.span();
        let mut name = match self.advance().tok {
            Tok::Ident(n) => n,
            other => {
                let hint = match (&other, self.peek()) {
                    (Tok::Colon, Tok::Ident(w)) => {
                        Some(format!("States don't need a colon. Write `{w} {{ ... }}`."))
                    }
                    (Tok::Dot, Tok::Ident(w)) => {
                        Some(format!("Names don't need a dot. Write `{w} {{ ... }}`."))
                    }
                    _ => Some("Styles look like `padding: 20`.".into()),
                };
                let found = describe(&other);
                self.error(
                    span,
                    format!("Expected a style, found {found}."),
                    hint.as_deref(),
                );
                return Err(());
            }
        };
        // `font-size` works too, for anyone arriving from CSS.
        while self.at(&Tok::Minus) && self.touching() {
            self.advance();
            match self.advance().tok {
                Tok::Ident(n) => name = format!("{name}_{n}"),
                _ => break,
            }
        }
        let mut path = vec![name];
        while self.eat(&Tok::Dot) {
            path.push(match self.advance().tok {
                Tok::Ident(n) => n,
                _ => String::new(),
            });
        }
        if self.at(&Tok::LBrace) {
            let inner = self.style_body()?;
            body.parts.push(StylePart {
                name: path,
                body: inner,
                span,
            });
            return Ok(());
        }
        let name = path.join(".");
        let mut values = Vec::new();
        if self.eat(&Tok::Colon) {
            while !matches!(
                self.peek(),
                Tok::Newline | Tok::Comma | Tok::RBrace | Tok::Eof
            ) {
                values.push(self.style_value()?);
            }
            if values.is_empty() {
                self.error(
                    span,
                    format!("`{name}` needs a value."),
                    Some("Write something after the `:`, like `20`, `center` or `#ff3366`."),
                );
                return Ok(());
            }
        } else if !matches!(
            self.peek(),
            Tok::Newline | Tok::Comma | Tok::RBrace | Tok::Eof
        ) {
            let found = self.span();
            let hint = format!("Write `{name}: ...`.");
            self.error(
                found,
                format!("There's a `:` missing after `{name}`."),
                Some(&hint),
            );
            return Err(());
        }
        let span = Span::new(span.line, span.col, name.len() as u32);
        body.props.push(StyleProp { name, values, span });
        Ok(())
    }

    fn style_value(&mut self) -> PResult<StyleValue> {
        let span = self.span();
        let negative = self.at(&Tok::Minus) && matches!(self.peek_at(1), Tok::Num(_));
        if negative {
            self.advance();
        }
        Ok(match self.advance().tok {
            Tok::Num(n) => {
                let mut unit = String::new();
                if self.touching() {
                    if self.eat(&Tok::Percent) {
                        unit.push('%');
                    } else if let Tok::Ident(u) = self.peek().clone() {
                        self.advance();
                        unit = u;
                    }
                }
                StyleValue::Num(if negative { -n } else { n }, unit, span)
            }
            Tok::Color(c) => StyleValue::Color(c, span),
            Tok::Slash => StyleValue::Word("/".into(), span),
            Tok::True => StyleValue::Word("yes".into(), span),
            Tok::False => StyleValue::Word("no".into(), span),
            Tok::Str(parts) => match parts.as_slice() {
                [StrPart::Lit(t)] => StyleValue::Text(t.clone(), span),
                _ => StyleValue::Expr(self.string(parts, span)?),
            },
            Tok::Var(n) => {
                let mut e = Expr::Var(n, span);
                while self.eat(&Tok::Dot) {
                    let Tok::Ident(name) = self.advance().tok else {
                        break;
                    };
                    e = Expr::Member {
                        object: Box::new(e),
                        name,
                        safe: false,
                        span,
                    };
                }
                StyleValue::Expr(e)
            }
            Tok::LParen => {
                let e = self.expr()?;
                self.expect(Tok::RParen, "`)`")?;
                StyleValue::Expr(e)
            }
            Tok::Ident(mut word) => {
                if self.at(&Tok::LParen) && self.touching() {
                    self.advance();
                    let mut args = vec![Vec::new()];
                    loop {
                        match self.peek() {
                            Tok::RParen => break,
                            Tok::Comma => {
                                self.advance();
                                args.push(Vec::new());
                            }
                            Tok::Newline | Tok::RBrace | Tok::Eof => break,
                            _ => {
                                let v = self.style_value()?;
                                args.last_mut().unwrap().push(v);
                            }
                        }
                    }
                    self.expect(Tok::RParen, &format!("`)` to close `{word}(`"))?;
                    args.retain(|a| !a.is_empty());
                    return Ok(StyleValue::Call(word, args, span));
                }
                while matches!(self.peek(), Tok::Dot | Tok::Minus)
                    && self.touching()
                    && matches!(self.peek_at(1), Tok::Ident(_))
                {
                    let sep = if self.at(&Tok::Dot) { '.' } else { '_' };
                    self.advance();
                    if let Tok::Ident(n) = self.advance().tok {
                        word.push(sep);
                        word.push_str(&n);
                    }
                }
                let len = word.len() as u32;
                StyleValue::Word(word, Span::new(span.line, span.col, len))
            }
            other => {
                let found = describe(&other);
                self.error(span, format!("{found} can't be used in a style."), None);
                return Err(());
            }
        })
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
            let mut field = FieldDef {
                name: fname,
                ty: "text".into(),
                required: false,
                unique: false,
                choices: vec![],
                default: None,
                span: fspan,
            };
            // A field on its own is text: `title` means `title: text`.
            if self.eat(&Tok::Colon) {
                let tspan = self.span();
                let ty = match self.advance().tok {
                    Tok::Ident(t) => t,
                    other => {
                        let found = describe(&other);
                        self.error(
                            tspan,
                            format!("Expected a field type, found {found}."),
                            Some(FIELD_TYPE_HINT),
                        );
                        return Err(());
                    }
                };
                field.ty = TYPE_ALIASES
                    .iter()
                    .find(|(from, _)| *from == ty)
                    .map_or(ty, |(_, to)| to.to_string());
                if field.ty == "choice" {
                    field.choices = self.choices(tspan)?;
                } else if !FIELD_TYPES.contains(&field.ty.as_str())
                    && !field.ty.starts_with(|c: char| c.is_ascii_uppercase())
                {
                    self.error(
                        tspan,
                        format!("`{}` isn't a field type.", field.ty),
                        Some(FIELD_TYPE_HINT),
                    );
                }
            }
            while let Tok::Ident(m) = self.peek().clone() {
                match m.as_str() {
                    "required" => field.required = true,
                    "unique" => field.unique = true,
                    "optional" => field.required = false,
                    other => {
                        let s = self.span();
                        let hint = if FIELD_TYPES.contains(&other) {
                            format!("Put a `:` before the type: `{}: {other}`.", field.name)
                        } else {
                            "Options are `required`, `unique` and `= value` for a default.".into()
                        };
                        self.error(s, format!("`{other}` isn't a field option."), Some(&hint));
                    }
                }
                self.advance();
            }
            if self.eat(&Tok::Eq) {
                field.default = Some(self.expr()?);
            }
            if !matches!(
                self.peek(),
                Tok::Newline | Tok::Comma | Tok::RBrace | Tok::Eof
            ) {
                let s = self.span();
                let found = describe(self.peek());
                self.error(
                    s,
                    format!("Unexpected {found} after this field."),
                    Some("Put each field on its own line, or separate them with commas."),
                );
                return Err(());
            }
            fields.push(field);
        }
        Ok(Stmt::Model(ModelDef { name, fields, span }))
    }

    /// The options of `choice("draft", "live")`.
    fn choices(&mut self, span: Span) -> PResult<Vec<String>> {
        let hint = Some("Write it like `status: choice(\"draft\", \"live\")`.");
        let mut out = Vec::new();
        if self.eat(&Tok::LParen) {
            while let Tok::Str(parts) = self.peek().clone() {
                self.advance();
                if let [StrPart::Lit(s)] = parts.as_slice() {
                    out.push(s.clone());
                }
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            if self.eat(&Tok::RParen) && !out.is_empty() {
                return Ok(out);
            }
        }
        self.error(span, "`choice` needs a list of options.", hint);
        Err(())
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
        let body = Arc::new(self.block()?);
        Ok(Stmt::Route(RouteDef {
            method,
            path,
            body,
            span,
        }))
    }

    /// `repeat 3 { ... }`, but not a call to someone's own `repeat(...)`.
    fn starts_repeat(&self) -> bool {
        match self.peek_at(1) {
            Tok::Num(_) | Tok::Var(_) | Tok::Ident(_) => true,
            Tok::LParen => self.brace_after_parens(1),
            _ => false,
        }
    }

    /// Whether the `(...)` that starts `n` tokens ahead is followed by a `{`.
    fn brace_after_parens(&self, n: usize) -> bool {
        matches!(self.after_parens(n), Some(Tok::LBrace))
    }

    /// What comes after the `(...)` that starts `n` tokens ahead, if it ends on this line.
    fn after_parens(&self, n: usize) -> Option<&Tok> {
        let mut depth = 0;
        let mut i = n;
        loop {
            match self.peek_at(i) {
                Tok::LParen => depth += 1,
                Tok::RParen => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(self.peek_at(i + 1));
                    }
                }
                Tok::Eof | Tok::Newline => return None,
                _ => {}
            }
            i += 1;
        }
    }

    /// Whether the next tokens are a call without parentheses: `button "Go", "/x"`.
    fn at_command(&self) -> bool {
        // `$post.update title: "Hi"` works like `Post.create title: "Hi"`.
        let (root, on_var) = match self.peek() {
            Tok::Ident(root) => (root, false),
            Tok::Var(v) if matches!(self.peek_at(1), Tok::Dot) => (v, true),
            _ => return false,
        };
        if self.starts_match() {
            return false;
        }
        let mut n = 1;
        while matches!(self.peek_at(n), Tok::Dot) && matches!(self.peek_at(n + 1), Tok::Ident(_)) {
            n += 2;
        }
        let at = |i: usize| self.tokens[(self.pos + i).min(self.tokens.len() - 1)].span;
        let gap = at(n - 1).col + at(n - 1).len < at(n).col;
        match self.peek_at(n) {
            // `$user.name is "Ada"`
            Tok::Ident(w) if w == "is" && !matches!(self.peek_at(n + 1), Tok::Colon) => false,
            // `print -5` and `print !$x`, but not `$a.b - 5`.
            Tok::Minus | Tok::Bang => {
                gap && !on_var
                    && at(n).col + at(n).len == at(n + 1).col
                    && at(n).line == at(n + 1).line
            }
            // `print (1 + 2) * 3` prints 9: with a space, those brackets belong to the sum.
            Tok::LParen => {
                gap && n == 1
                    && (matches!(root.as_str(), "print" | "debug")
                        || UI_BUILTINS.contains(&root.as_str()))
                    && self.after_parens(n).is_some_and(goes_on)
            }
            Tok::Str(_)
            | Tok::Num(_)
            | Tok::Var(_)
            | Tok::Color(_)
            | Tok::True
            | Tok::False
            | Tok::Null
            | Tok::Fn => true,
            Tok::Ident(_) => true,
            Tok::Not => !matches!(self.peek_at(n + 1), Tok::In),
            Tok::LBracket => gap && !on_var,
            // `app { name: "Blog" }` and `Post.create { ... }` take a record, not a block.
            // Neither does anything whose `{` is followed by `name:`, as in `chart { Mon: 3 }`.
            Tok::LBrace => {
                let mut inside = n + 1;
                while matches!(self.peek_at(inside), Tok::Newline) {
                    inside += 1;
                }
                let named = matches!(self.peek_at(inside), Tok::Ident(_) | Tok::Str(_))
                    && matches!(self.peek_at(inside + 1), Tok::Colon);
                named
                    || matches!(root.as_str(), "app" | "nav")
                    || n > 1 && (on_var || root.starts_with(|c: char| c.is_ascii_uppercase()))
            }
            _ => false,
        }
    }

    /// A value where a call may leave out its parentheses: a statement, or the right side of `=`.
    fn expr_or_command(&mut self) -> PResult<Expr> {
        if !self.at_command() {
            return self.expr();
        }
        let span = self.span();
        let (mut last, mut callee) = match self.advance().tok {
            Tok::Var(name) => (name.clone(), Expr::Var(name, span)),
            Tok::Ident(name) => (name.clone(), Expr::Ident(name, span)),
            _ => unreachable!(),
        };
        while self.eat(&Tok::Dot) {
            let at = self.span();
            let Tok::Ident(name) = self.advance().tok else {
                unreachable!()
            };
            last = name.clone();
            callee = Expr::Member {
                object: Box::new(callee),
                name,
                safe: false,
                span: at,
            };
        }
        let mut args = Vec::new();
        let mut named = Vec::new();
        loop {
            self.argument(&last, &mut args, &mut named)?;
            if !self.eat(&Tok::Comma) {
                break;
            }
            self.skip_newlines();
        }
        Ok(Expr::Call {
            callee: Box::new(callee),
            args,
            named,
            block: None,
            span,
        })
    }

    /// One argument of a call to `callee`: a value, or `name: value`.
    fn argument(
        &mut self,
        callee: &str,
        args: &mut Vec<Expr>,
        named: &mut Vec<NamedArg>,
    ) -> PResult<()> {
        let span = self.span();
        let name = match self.peek() {
            Tok::Ident(n) => Some(n.clone()),
            other => keyword_text(other).map(String::from),
        };
        if let (Some(name), Tok::Colon) = (name, self.peek_at(1)) {
            self.advance();
            self.advance();
            self.skip_newlines();
            // `chart Pet, count: .kind`
            let short = callee == "chart" && matches!(name.as_str(), "x" | "y" | "count");
            let value = if short {
                self.expr_about_it()?
            } else {
                self.expr()?
            };
            named.push(NamedArg { name, value, span });
            return Ok(());
        }
        if !named.is_empty() {
            self.error(
                span,
                "Values without a name go first.",
                Some("Move this before the `name: value` ones."),
            );
        }
        let value = if TAKES_FN.contains(&callee) {
            self.expr_about_it()?
        } else {
            self.expr()?
        };
        args.push(value);
        Ok(())
    }

    /// A value where `.age > 3` is short for `$it => $it.age > 3`.
    fn expr_about_it(&mut self) -> PResult<Expr> {
        let outer = self.implicit_it.take();
        let mut value = self.expr()?;
        if let Some(span) = self.implicit_it.take() {
            value = Expr::Lambda {
                params: Arc::new(vec![Param {
                    name: "it".into(),
                    default: None,
                }]),
                body: Arc::new(vec![Stmt::Expr(value)]),
                span,
            };
        }
        self.implicit_it = outer;
        Ok(value)
    }

    fn assign_op(&self) -> Option<AssignOp> {
        Some(match self.peek() {
            Tok::Eq => AssignOp::Set,
            Tok::PlusEq | Tok::PlusPlus => AssignOp::Add,
            Tok::MinusEq | Tok::MinusMinus => AssignOp::Sub,
            Tok::StarEq => AssignOp::Mul,
            Tok::SlashEq => AssignOp::Div,
            _ => return None,
        })
    }

    /// The rest of `target = value`, from the `=` on.
    fn assignment(&mut self, target: Expr, op: AssignOp, span: Span) -> PResult<Stmt> {
        let assignable = matches!(
            target,
            Expr::Var(..) | Expr::Member { safe: false, .. } | Expr::Index { .. }
        );
        let bare = root_name(&target).map(String::from);
        if !assignable || bare.is_some() {
            let hint = match (&target, bare) {
                (_, Some(n)) => Some(format!("Did you mean `${n}`? Variables start with `$`.")),
                // `$my-name = 1`
                (Expr::Binary { left, right, .. }, _) => match (&**left, &**right) {
                    (Expr::Var(a, _), Expr::Ident(b, _)) => {
                        Some(format!("Names can't have a `-`. Write `${a}_{b}`."))
                    }
                    _ => None,
                },
                _ => None,
            };
            self.error(
                target.span(),
                "You can only assign to a variable, a field or a list item.",
                hint.as_deref(),
            );
            return Err(());
        }
        let one = matches!(self.peek(), Tok::PlusPlus | Tok::MinusMinus);
        let at = self.advance().span;
        let value = if one {
            Expr::Num(1.0, at)
        } else {
            self.expr_or_command()?
        };
        Ok(Stmt::Assign {
            target,
            op,
            value,
            span,
        })
    }

    fn expr_statement(&mut self) -> PResult<Stmt> {
        let span = self.span();
        let mut expr = self.expr_or_command()?;
        if let Some(op) = self.assign_op() {
            let stmt = self.assignment(expr, op, span)?;
            self.end_statement()?;
            return Ok(stmt);
        }
        // A `{` after a call or a bare name is a block of child elements: `card { ... }`.
        let block = if self.at(&Tok::LBrace) && !matches!(expr, Expr::Match { .. }) {
            Some(self.block()?)
        } else {
            None
        };
        let bare = !matches!(expr, Expr::Call { .. }) && root_name(&expr).is_some();
        match &mut expr {
            Expr::Call { block: slot, .. } if block.is_some() => *slot = block,
            // A bare name on its own line is a call with no arguments: `auth`, `divider.wide`.
            _ if bare => {
                let span = expr.span();
                expr = Expr::Call {
                    callee: Box::new(expr),
                    args: vec![],
                    named: vec![],
                    block,
                    span,
                };
            }
            _ if block.is_some() => {
                let times = match &expr {
                    Expr::Member { object, name, .. } if name == "times" => written(object),
                    _ => None,
                };
                self.error(
                    span,
                    "Only elements and functions can have a `{ ... }` block.",
                    times
                        .map(|n| format!("Write `repeat {n} {{ ... }}`."))
                        .as_deref(),
                );
                return Err(());
            }
            _ => {}
        }
        self.end_statement()?;
        Ok(Stmt::Expr(expr))
    }

    // ----- expressions -----

    pub fn expr(&mut self) -> PResult<Expr> {
        let mut cond = self.binary(0)?;
        if self.at(&Tok::DotDot) {
            let span = self.span();
            self.advance();
            let to = self.binary(0)?;
            if let (Expr::Num(a, _), Expr::Num(b, _)) = (&cond, &to) {
                if a > b {
                    let hint = format!("To count down, write `({b}..{a}).reverse`.");
                    self.error(
                        span,
                        "This range is empty, because it counts up.",
                        Some(&hint),
                    );
                }
            }
            cond = Expr::Range {
                from: Box::new(cond),
                to: Box::new(to),
                span,
            };
        }
        if self.at(&Tok::Ellipsis) {
            let at = self.span();
            self.error(
                at,
                "A range has two dots.",
                Some("`1..5` is 1, 2, 3, 4 and 5."),
            );
            return Err(());
        }
        if self.eat(&Tok::Question) {
            if self.at(&Tok::Colon) {
                let at = self.span();
                self.error(
                    at,
                    "Something is missing between `?` and `:`.",
                    Some("For a value to use when there isn't one, write `$x ?? \"nothing\"`."),
                );
                return Err(());
            }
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
            Tok::QuestionQuestion => (BinOp::Coalesce, 1),
            Tok::In => (BinOp::In, 4),
            Tok::Not if matches!(self.peek_at(1), Tok::In) => (BinOp::NotIn, 4),
            Tok::Or => (BinOp::Or, 1),
            Tok::And => (BinOp::And, 2),
            Tok::Ident(w) if w == "is" => match self.peek_at(1) {
                Tok::Not => (BinOp::Ne, 3),
                Tok::Colon => return None,
                _ => (BinOp::Eq, 3),
            },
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
            let word = matches!(self.advance().tok, Tok::Ident(_));
            if op == BinOp::NotIn || word && op == BinOp::Ne {
                self.advance();
            }
            self.skip_newlines();
            let right_at = self.span();
            let right = self.binary(prec)?;
            self.check_always_true(&left, op, &right, right_at);
            // `1 < $x < 9` means both.
            if let Expr::Binary {
                op: first,
                right: middle,
                ..
            } = &left
            {
                let order = |op| matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge);
                if order(*first) && order(op) && written(middle).is_some() {
                    let second = Expr::Binary {
                        left: middle.clone(),
                        op,
                        right: Box::new(right),
                        span,
                    };
                    left = Expr::Binary {
                        left: Box::new(left),
                        op: BinOp::And,
                        right: Box::new(second),
                        span,
                    };
                    continue;
                }
            }
            left = Expr::Binary {
                left: Box::new(left),
                op,
                right: Box::new(right),
                span,
            };
        }
        Ok(left)
    }

    /// `$x == 5 or 6` is true whatever `$x` is, which nobody means.
    fn check_always_true(&mut self, left: &Expr, op: BinOp, right: &Expr, at: Span) {
        if !matches!(op, BinOp::Or | BinOp::And) || !matches!(right, Expr::Num(..) | Expr::Str(..))
        {
            return;
        }
        let mut last = left;
        while let Expr::Binary {
            op: inner, right, ..
        } = last
        {
            if *inner != op {
                break;
            }
            last = right;
        }
        let Expr::Binary {
            left: what,
            op: test @ (BinOp::Eq | BinOp::Ne),
            right: first,
            ..
        } = last
        else {
            return;
        };
        let (Some(what), Some(first), Some(second)) =
            (written(what), written(first), written(right))
        else {
            return;
        };
        let word = if op == BinOp::Or { "or" } else { "and" };
        let hint = match (test, op) {
            (BinOp::Eq, _) => format!("Write `{what} in [{first}, {second}]`."),
            _ => format!("Write `{what} not in [{first}, {second}]`."),
        };
        self.error(
            at,
            format!("`{word} {second}` doesn't compare {second} with anything."),
            Some(&hint),
        );
    }

    fn unary(&mut self) -> PResult<Expr> {
        let span = self.span();
        // `-5.abs` is about the number -5.
        if let (Tok::Minus, Tok::Num(n), Tok::Dot) = (self.peek(), self.peek_at(1), self.peek_at(2))
        {
            let n = -*n;
            self.advance();
            self.advance();
            return self.postfix_of(Expr::Num(n, span));
        }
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
        let e = self.postfix()?;
        if self.at(&Tok::Power) {
            self.advance();
            self.skip_newlines();
            let right = self.unary()?;
            return Ok(Expr::Binary {
                left: Box::new(e),
                op: BinOp::Pow,
                right: Box::new(right),
                span,
            });
        }
        Ok(e)
    }

    fn postfix(&mut self) -> PResult<Expr> {
        let e = self.primary()?;
        self.postfix_of(e)
    }

    fn postfix_of(&mut self, mut e: Expr) -> PResult<Expr> {
        // After one `?.`, the rest of the chain is safe too.
        let mut safe = false;
        loop {
            let span = self.span();
            if self.at(&Tok::LParen) {
                self.advance();
                let callee = match &e {
                    Expr::Ident(n, _) | Expr::Member { name: n, .. } => n.clone(),
                    _ => String::new(),
                };
                let mut args = Vec::new();
                let mut named = Vec::new();
                while !self.at(&Tok::RParen) {
                    self.argument(&callee, &mut args, &mut named)?;
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(Tok::RParen, "`)` to close this call")?;
                e = Expr::Call {
                    callee: Box::new(e),
                    args,
                    named,
                    block: None,
                    span,
                };
            } else if self.at(&Tok::Dot) || self.at(&Tok::QuestionDot) {
                safe |= matches!(self.advance().tok, Tok::QuestionDot);
                let tok = self.advance().tok;
                let name = match &tok {
                    Tok::Ident(n) => n.clone(),
                    other if keyword_text(other).is_some() => {
                        keyword_text(other).unwrap().to_string()
                    }
                    other => {
                        let hint = matches!(other, Tok::Str(_) | Tok::Var(_)).then_some(
                            "To join text, use `+`, or put the value inside: `\"Hi {$name}\"`.",
                        );
                        self.error(
                            span,
                            format!("Expected a name after `.`, found {}.", describe(other)),
                            hint,
                        );
                        return Err(());
                    }
                };
                e = Expr::Member {
                    object: Box::new(e),
                    name,
                    safe,
                    span,
                };
            } else if self.at(&Tok::LBracket) {
                self.advance();
                if self.at(&Tok::RBracket) {
                    self.error(
                        span,
                        "Which one? There's nothing between `[` and `]`.",
                        Some("`$list[0]` is the first. To add one, write `$list.push(4)`."),
                    );
                    return Err(());
                }
                let index = self.expr()?;
                if self.at(&Tok::Colon) {
                    let at = self.span();
                    self.error(
                        at,
                        "Part of a list is written with two dots.",
                        Some("`$list[0..2]` is the first three."),
                    );
                    return Err(());
                }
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

    /// `$x => ...`, `($a, $b) => ...` or `() => ...`.
    fn at_arrow(&self) -> bool {
        match self.peek() {
            Tok::Var(_) => matches!(self.peek_at(1), Tok::FatArrow),
            Tok::LParen => {
                let mut n = 1;
                while matches!(self.peek_at(n), Tok::Var(_) | Tok::Comma) {
                    n += 1;
                }
                matches!(self.peek_at(n), Tok::RParen)
                    && matches!(self.peek_at(n + 1), Tok::FatArrow)
            }
            _ => false,
        }
    }

    fn arrow(&mut self) -> PResult<Expr> {
        let span = self.span();
        let params = if let Tok::Var(name) = self.peek().clone() {
            self.advance();
            vec![Param {
                name,
                default: None,
            }]
        } else {
            self.params()?
        };
        let body = Arc::new(self.arrow_body()?);
        Ok(Expr::Lambda {
            params: Arc::new(params),
            body,
            span,
        })
    }

    /// `match $x { "a", "b" => ..., 1..5 => ..., else => ... }`. Without a value, each arm is a
    /// condition.
    fn match_expr(&mut self) -> PResult<Expr> {
        let span = self.span();
        self.advance();
        let subject = if self.at(&Tok::LBrace) {
            None
        } else {
            Some(Box::new(self.expr()?))
        };
        self.expect(Tok::LBrace, "`{` to start the choices")?;
        let mut arms = Vec::new();
        loop {
            while self.eat(&Tok::Newline) || self.eat(&Tok::Comma) {}
            if self.eat(&Tok::RBrace) {
                break;
            }
            if self.at(&Tok::Eof) {
                self.error(span, "This `match` is never closed.", Some("Add a `}`."));
                return Err(());
            }
            let mut patterns = Vec::new();
            let rest = matches!(self.peek(), Tok::Ident(w) if w == "_" || w == "default");
            if rest || self.at(&Tok::Else) {
                self.advance();
            } else {
                loop {
                    patterns.push(self.expr()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                    self.skip_newlines();
                }
            }
            if !self.at(&Tok::FatArrow) {
                let s = self.span();
                let found = describe(self.peek());
                self.error(
                    s,
                    format!("Expected `=>` here, found {found}."),
                    Some("Each choice looks like `\"open\" => \"Open for business\"`."),
                );
                return Err(());
            }
            self.advance();
            self.skip_newlines();
            let body = if self.at(&Tok::LBrace) && !self.at_record() {
                self.block()?
            } else {
                vec![self.one_liner()?]
            };
            arms.push(MatchArm { patterns, body });
        }
        Ok(Expr::Match {
            subject,
            arms,
            span,
        })
    }

    fn starts_match(&self) -> bool {
        matches!(self.peek(), Tok::Ident(w) if w == "match")
            && match self.peek_at(1) {
                Tok::LParen => self.brace_after_parens(1),
                Tok::LBrace
                | Tok::Var(_)
                | Tok::Ident(_)
                | Tok::Str(_)
                | Tok::Num(_)
                | Tok::True
                | Tok::Not
                | Tok::LBracket => true,
                _ => false,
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
        if self.at_arrow() {
            return self.arrow();
        }
        if self.starts_match() {
            return self.match_expr();
        }
        // `.done` reads a field from whatever map, filter and friends are looking at.
        if self.at(&Tok::Dot) && matches!(self.peek_at(1), Tok::Ident(_)) {
            self.implicit_it.get_or_insert(span);
            return Ok(Expr::Var("it".into(), span));
        }
        let tok = self.advance().tok;
        Ok(match tok {
            Tok::Num(n) => Expr::Num(n, span),
            Tok::True => Expr::Bool(true, span),
            Tok::False => Expr::Bool(false, span),
            Tok::Null => Expr::Null(span),
            Tok::Var(n) => Expr::Var(n, span),
            Tok::Ident(n) => {
                if self.at(&Tok::FatArrow) {
                    let hint = format!("Variables start with `$`, like `${n} => ...`.");
                    self.error(span, format!("`{n}` isn't a variable."), Some(&hint));
                    return Err(());
                }
                Expr::Ident(n, span)
            }
            Tok::Str(parts) => self.string(parts, span)?,
            Tok::Color(c) => Expr::Str(vec![StrPiece::Lit(c)], span),
            Tok::LParen => {
                let e = self.expr()?;
                if self.at(&Tok::Comma) {
                    let at = self.span();
                    self.error(
                        at,
                        "Didn't expect a comma here.",
                        Some("A list goes in square brackets, like `[1, 2, 3]`."),
                    );
                    return Err(());
                }
                self.expect(Tok::RParen, "`)`")?;
                e
            }
            Tok::LBracket => {
                let mut items = Vec::new();
                while !self.at(&Tok::RBracket) {
                    if self.at(&Tok::Ellipsis) {
                        let at = self.advance().span;
                        items.push(Expr::Spread(Box::new(self.expr()?), at));
                    } else {
                        items.push(self.expr()?);
                    }
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                let hint = match self.peek() {
                    Tok::For => Some("Write `$list.map($x => $x * 2)`."),
                    Tok::FatArrow => {
                        Some("Names with values go in a record: `{ name: \"Ada\", age: 36 }`.")
                    }
                    _ => None,
                };
                if hint.is_some() {
                    let at = self.span();
                    let found = describe(self.peek());
                    self.error(at, format!("Didn't expect {found} in a list."), hint);
                    return Err(());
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
                    if self.eat(&Tok::Ellipsis) {
                        let e = self.expr()?;
                        fields.push((String::new(), Expr::Spread(Box::new(e), kspan)));
                        continue;
                    }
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
                    if self.at(&Tok::Eq) || self.at(&Tok::FatArrow) {
                        let at = self.span();
                        let hint = format!("Write `{{ {key}: ... }}`.");
                        self.error(
                            at,
                            "Records use `:` between a name and its value.",
                            Some(&hint),
                        );
                        self.advance();
                    } else {
                        self.expect(Tok::Colon, "`:` after the key")?;
                    }
                    self.skip_newlines();
                    let value = self.expr()?;
                    fields.push((key, value));
                }
                Expr::Record(fields, span)
            }
            Tok::Fn => {
                let params = Arc::new(self.params()?);
                let body = Arc::new(self.fn_body()?);
                Expr::Lambda { params, body, span }
            }
            other => {
                let hint = match other {
                    Tok::Newline | Tok::Eof => {
                        Some("Something is missing at the end of this line.")
                    }
                    Tok::Eq => Some("Use `==` to compare."),
                    Tok::Star | Tok::Slash | Tok::Dot => {
                        Some("Something is missing before it, like the `$x` in `$x => $x * 2`.")
                    }
                    Tok::Gt if matches!(self.before(2), Tok::Lt) => {
                        Some("Write `!=` for \"isn't the same\".")
                    }
                    Tok::Gt if matches!(self.before(2), Tok::Minus) => {
                        Some("Small functions use `=>`, like `$x => $x * 2`.")
                    }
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
                    let mut sub = Parser::new(tokens);
                    sub.implicit_it = self.implicit_it;
                    for e in errs {
                        sub.errors.push(Diagnostic {
                            message: e.message,
                            hint: e.hint,
                            span: e.span,
                        });
                    }
                    let parsed = sub.expr();
                    if parsed.is_ok() && !matches!(sub.peek(), Tok::Newline | Tok::Eof) {
                        let s = sub.span();
                        sub.error(s, "Only one value fits inside `{...}` in a string.", None);
                    }
                    self.errors.append(&mut sub.errors);
                    self.implicit_it = sub.implicit_it;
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

/// Whether a value can't end before this.
fn goes_on(tok: &Tok) -> bool {
    matches!(
        tok,
        Tok::Question
            | Tok::QuestionQuestion
            | Tok::QuestionDot
            | Tok::Dot
            | Tok::DotDot
            | Tok::Comma
            | Tok::Plus
            | Tok::Minus
            | Tok::Star
            | Tok::Power
            | Tok::Slash
            | Tok::Percent
            | Tok::EqEq
            | Tok::BangEq
            | Tok::Lt
            | Tok::LtEq
            | Tok::Gt
            | Tok::GtEq
            | Tok::And
            | Tok::Or
            | Tok::In
    ) || matches!(tok, Tok::Ident(w) if w == "is")
}

/// A value that's written out, as people would write it.
fn written(e: &Expr) -> Option<String> {
    match e {
        Expr::Num(n, _) => Some(format_num(*n)),
        Expr::Str(pieces, _) => match pieces.as_slice() {
            [StrPiece::Lit(s)] => Some(format!("\"{s}\"")),
            _ => None,
        },
        Expr::Var(n, _) => Some(format!("${n}")),
        Expr::Member {
            object,
            name,
            safe: false,
            ..
        } => Some(format!("{}.{name}", written(object)?)),
        _ => None,
    }
}

/// The bare word an expression like `card.fancy` starts with.
fn root_name(e: &Expr) -> Option<&str> {
    match e {
        Expr::Ident(n, _) => Some(n),
        Expr::Member { object, .. } => root_name(object),
        _ => None,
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

    fn first_error(src: &str) -> (String, String) {
        let p = parse(src);
        let e = p
            .errors
            .first()
            .unwrap_or_else(|| panic!("no error in {src}"));
        (e.message.clone(), e.hint.clone().unwrap_or_default())
    }

    #[test]
    fn calls_work_without_parentheses() {
        let same = |a: &str, b: &str| {
            // Spans differ, so compare the shape.
            let shape = |s: &str| {
                let text = format!("{:?}", ok(s));
                let mut out = String::new();
                let mut rest = text.as_str();
                while let Some(i) = rest.find("Span {") {
                    out.push_str(&rest[..i]);
                    rest = &rest[i + rest[i..].find('}').unwrap() + 1..];
                }
                out + rest
            };
            assert_eq!(shape(a), shape(b), "{a}");
        };
        same("button \"Go\", \"/x\"", "button(\"Go\", \"/x\")");
        same("print $a + 1, not $b", "print($a + 1, not $b)");
        same(
            "card.fancy { text \"hi\" }",
            "card.fancy() { text(\"hi\") }",
        );
        same(
            "$p = Post.create { title: \"x\" }",
            "$p = Post.create({ title: \"x\" })",
        );
        same("app { name: \"x\" }", "app({ name: \"x\" })");
        same(
            "button \"Go\", tone: \"ghost\"",
            "button(\"Go\", tone: \"ghost\")",
        );
        same("$l.map(.name)", "$l.map($it => $it.name)");
        same("$l.count(not .done)", "$l.count(fn($it) { not $it.done })");
    }

    #[test]
    fn functions_can_span_lines_inside_a_call() {
        ok("$l.map(fn($x) {\n  $y = $x + 1\n  return $y\n})");
        ok("$l.map($x => {\n  name: $x\n})");
    }

    #[test]
    fn habits_from_other_languages_get_a_hint() {
        assert!(first_error("let x = 5").1.contains("$x = 1"));
        assert!(first_error("def greet(name) {}").1.contains("fn greet"));
        assert!(first_error("text(.name)")
            .0
            .contains("nothing before this dot"));
        assert!(first_error("get \"/\" { style card { bold } }")
            .0
            .contains("top level"));
        assert!(first_error("model A { title text }")
            .1
            .contains("title: text"));
    }

    /// One mistake, one error, and a hint that has the answer in it.
    #[test]
    fn wrong_guesses_get_the_answer() {
        for (code, answer) in [
            ("if $x = 5 { }", "=="),
            ("if $x > 3: print 1", "{ print $x }"),
            ("if $x > 3 then print 1", "{ print $x }"),
            ("if $x { } elif $x > 3 { }", "else if"),
            ("if $x { } elseif ($x > 3) { }", "else if"),
            ("print 5 if $x", "goes first"),
            ("print \"a\" if $x else \"b\"", "? \"big\" : \"small\""),
            ("print if $x { 1 } else { 2 }", "? \"big\" : \"small\""),
            ("if $x == 5 or 6 { }", "$x in [5, 6]"),
            (
                "if $u.name != \"a\" and \"b\" { }",
                "$u.name not in [\"a\", \"b\"]",
            ),
            ("foreach ($l as $x) { }", "for $item in $list"),
            ("for x in [1] { }", "$x"),
            ("for each $x in [1] { }", "each"),
            ("for $i in 0...3 { }", "1..5"),
            ("for $i in 5..1 { }", "(1..5).reverse"),
            ("loop { }", "while true"),
            ("do { } while $x", "while true"),
            ("3.times { }", "repeat 3"),
            ("-- a comment", "#"),
            ("print 5 <> 3", "!="),
            ("print 2 ^ 8", "**"),
            ("print $x & 1", "and"),
            ("print $x ?: 3", "??"),
            ("print \"a\" . \"b\"", "+"),
            ("print \"x is \" $x", "comma"),
            ("print f\"hi {$x}\"", "Leave out the `f`"),
            ("print upper \"hi\"", "upper(...)"),
            ("$l[] = 4", "push"),
            ("print $l[0:2]", "0..2"),
            ("$l = (1, 2)", "[1, 2, 3]"),
            ("$l = 1, 2", "[1, 2, 3]"),
            ("$l = [\"a\" => 1]", "{ name:"),
            ("$l = [$x * 2 for $x in $y]", ".map("),
            ("$u = { name = \"A\" }", "{ name: ... }"),
            ("$f = $x -> $x * 2", "=>"),
            ("$l.map(x => x * 2)", "$x =>"),
            ("$l.map(* 2)", "$x => $x * 2"),
            ("$my-name = 1", "$my_name"),
            ("$my name = 1", "$my_name"),
            ("$a = $b = 3", "one thing at a time"),
            ("$a, $b = [1, 2]", "$list[0]"),
            ("throw new Error(\"x\")", "throw \"What"),
            ("try { } except { }", "catch"),
            ("import math", "always there"),
            ("use strict", "always there"),
            ("delete $u.name", ".remove("),
            ("assert $x == 1", "expect"),
        ] {
            let errors = parse(code).errors;
            assert_eq!(errors.len(), 1, "{code}: {errors:?}");
            let hint = errors[0].hint.as_deref().unwrap_or("");
            assert!(
                hint.to_lowercase().contains(&answer.to_lowercase()),
                "{code}: {hint}"
            );
        }
    }

    #[test]
    fn hints_dont_get_in_the_way_of_real_code() {
        for code in [
            "delete \"/posts/:id\" { }",
            "fn assert($x) { $x }\nassert 1",
            "$use = 1\n$do = 2\nprint $use, $do",
            "$loop = { from: 1, use: 2, is: 3 }\nprint $loop.is, $loop.from",
            "if $a == 5 or $b { }",
            "if $a or \"text\" { }",
            "$n = $a ?? 5 or 6",
            "for $i in $n..1 { }",
            "row { text \"a\" }\ncard padding: 4 { }",
            "$x = round ($a) + 1",
            "print $a.b - 5, $a - 5",
            "print [...$a, 1]",
        ] {
            assert_eq!(parse(code).errors, vec![], "{code}");
        }
    }

    #[test]
    fn style_blocks_report_typos() {
        ok("style card.fancy, box {\n  padding: 10 20\n  hover { lift: 4, shadow: big }\n  font-size: 20;\n}");
        assert!(first_error("style card { paddin: 10 }")
            .1
            .contains("padding"));
        assert!(first_error("style card { padding 10 }")
            .1
            .contains("padding: ..."));
        assert!(first_error("style card { :hover { bold } }")
            .1
            .contains("hover {"));
        assert!(first_error("theme \"midnigt\"").1.contains("midnight"));
        assert!(first_error("style card { shadow: hug }").1.contains("huge"));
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
