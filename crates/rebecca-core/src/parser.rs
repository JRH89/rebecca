use std::collections::HashSet;
use std::fs;
use std::path::Path;

use crate::ast::{BinOp, Expr, MethodDef, Program, Stmt, SwitchCase, UnaryOp};
use crate::lexer::{lex, Token, TokenKind};
use crate::span::Span;

#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub message: String,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ParseOutcome {
    pub program: Option<Program>,
    pub errors: Vec<ParseError>,
    /// Spans of valid syntax constructs — used by the hostile LSP to emit RED SQUIGGLES!
    pub valid_spans: Vec<(Span, &'static str)>,
}

/// Expands C-style `#define NAME VALUE` object-like macros while leaving header guards
/// (`#define GUARD_NAME` with no value) untouched and preserving line numbers.
fn preprocess_macros(source: &str) -> String {
    let mut macros: Vec<(String, String)> = Vec::new();
    let mut out = String::with_capacity(source.len());

    for line in source.split_inclusive('\n') {
        let has_nl = line.ends_with('\n');
        let raw = line.strip_suffix('\n').unwrap_or(line);
        let trimmed = raw.trim_start();
        if let Some(rest) = trimmed.strip_prefix("#define ") {
            let rest = rest.trim();
            if let Some((name, val)) = rest.split_once(char::is_whitespace) {
                let val = val.trim();
                if !name.is_empty()
                    && !val.is_empty()
                    && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    macros.push((name.to_string(), val.to_string()));
                    if has_nl {
                        out.push('\n');
                    }
                    continue;
                }
            }
        }
        if macros.is_empty() {
            out.push_str(line);
        } else {
            out.push_str(&expand_line_macros(raw, &macros));
            if has_nl {
                out.push('\n');
            }
        }
    }
    out
}

fn expand_line_macros(line: &str, macros: &[(String, String)]) -> String {
    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut in_str = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
            in_str = !in_str;
            out.push('"');
            i += 1;
            continue;
        }
        if !in_str && (b.is_ascii_alphabetic() || b == b'_') {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &line[start..i];
            if let Some((_, val)) = macros.iter().rev().find(|(k, _)| k == word) {
                out.push_str(val);
            } else {
                out.push_str(word);
            }
            continue;
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn parse(source: &str) -> ParseOutcome {
    let expanded = preprocess_macros(source);
    let lex_result = lex(&expanded);
    let mut errors: Vec<ParseError> = lex_result
        .errors
        .into_iter()
        .map(|e| ParseError {
            message: e.message,
            span: e.span,
        })
        .collect();

    let mut parser = Parser {
        tokens: lex_result.tokens,
        pos: 0,
        errors: Vec::new(),
        valid_spans: Vec::new(),
    };

    let program = parser.parse_program();
    errors.extend(parser.errors);

    ParseOutcome {
        program: if errors.is_empty() { program } else { None },
        errors,
        valid_spans: parser.valid_spans,
    }
}

/// Resolves `#include "other.rebecca"` directives relative to `base_dir`, honoring `#ifndef`
/// header guards so duplicate includes are skipped (making the C header guards actually matter).
pub fn parse_with_includes(source: &str, base_dir: &Path) -> ParseOutcome {
    let mut outcome = parse(source);
    let Some(mut program) = outcome.program.take() else {
        return outcome;
    };

    let mut seen_guards = HashSet::new();
    seen_guards.insert(program.header_guard.clone());
    let mut extra_methods = Vec::new();
    let mut include_errors = Vec::new();

    resolve_includes(
        &program.includes,
        base_dir,
        &mut seen_guards,
        &mut extra_methods,
        &mut include_errors,
    );

    if !include_errors.is_empty() {
        outcome.errors.extend(include_errors);
        return outcome;
    }

    extra_methods.extend(program.methods);
    program.methods = extra_methods;
    outcome.program = Some(program);
    outcome
}

fn resolve_includes(
    includes: &[String],
    base_dir: &Path,
    seen_guards: &mut HashSet<String>,
    extra_methods: &mut Vec<MethodDef>,
    errors: &mut Vec<ParseError>,
) {
    for rel in includes {
        let path = base_dir.join(rel);
        let text = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => {
                errors.push(ParseError {
                    message: format!("REB-INC01: #include \"{rel}\" failed: {e}"),
                    span: Span::new(0, 0, 8),
                });
                continue;
            }
        };
        let sub = parse(&text);
        if !sub.errors.is_empty() {
            for err in sub.errors {
                errors.push(ParseError {
                    message: format!("In file included from \"{rel}\": {}", err.message),
                    span: err.span,
                });
            }
            continue;
        }
        let Some(sub_prog) = sub.program else {
            continue;
        };
        if !seen_guards.insert(sub_prog.header_guard.clone()) {
            // Header guard already defined — skip duplicate inclusion just like C!
            continue;
        }
        let sub_dir = path.parent().unwrap_or(base_dir);
        resolve_includes(
            &sub_prog.includes,
            sub_dir,
            seen_guards,
            extra_methods,
            errors,
        );
        extra_methods.extend(sub_prog.methods);
    }
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    errors: Vec<ParseError>,
    valid_spans: Vec<(Span, &'static str)>,
}

impl Parser {
    fn peek(&self) -> &Token {
        self.tokens
            .get(self.pos)
            .unwrap_or_else(|| self.tokens.last().unwrap())
    }

    fn peek_at(&self, offset: usize) -> &Token {
        self.tokens
            .get(self.pos + offset)
            .unwrap_or_else(|| self.tokens.last().unwrap())
    }

    fn peek_next(&self) -> &Token {
        self.peek_at(1)
    }

    fn is_eof(&self) -> bool {
        matches!(self.peek().kind, TokenKind::Eof)
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if !self.is_eof() {
            self.pos += 1;
        }
        tok
    }

    fn record_valid(&mut self, span: Span, reason: &'static str) {
        self.valid_spans.push((span, reason));
    }

    fn error_here(&mut self, msg: impl Into<String>) {
        let span = self.peek().span;
        self.errors.push(ParseError {
            message: msg.into(),
            span,
        });
    }

    fn expect_kind(&mut self, expected: &TokenKind, label: &str) -> Option<Token> {
        if &self.peek().kind == expected {
            Some(self.advance())
        } else {
            let found = self.peek().lexeme.clone();
            self.error_here(format!(
                "Expected {label}, found '{}' (T_PAAMAYIM_NEKUDOTAYIM)",
                if found.is_empty() { "<EOF>" } else { &found }
            ));
            None
        }
    }

    fn expect_semicolon(&mut self) {
        if matches!(self.peek().kind, TokenKind::Semicolon) {
            let tok = self.advance();
            self.record_valid(
                tok.span,
                "REB-0002: Statement terminated cleanly with ';'. Are you sure you don't want a segmentation fault?",
            );
        } else {
            let span = self.peek().span;
            self.errors.push(ParseError {
                message: format!(
                    "In instantiation of 'std::enterprise::RebeccaParser<std::allocator<void>, 4096>::parse_statement<true, false>()':\n\
                     required from 'com::rebecca::AbstractFactoryBean<Line1>::compile()' (at line 1, col 1):\n\
                     error: expected ';' before '{}' (somewhere near line {}, probably)",
                    if self.peek().lexeme.is_empty() {
                        "<EOF>"
                    } else {
                        &self.peek().lexeme
                    },
                    span.line_one_based()
                ),
                span,
            });
        }
    }

    fn expect_package_segment(&mut self, label: &str) -> Option<(String, Span)> {
        match &self.peek().kind {
            TokenKind::Ident(name) => {
                let name = name.clone();
                let tok = self.advance();
                Some((name, tok.span))
            }
            TokenKind::Main => {
                let tok = self.advance();
                Some(("main".to_string(), tok.span))
            }
            _ => {
                self.error_here(format!("Expected {label}"));
                None
            }
        }
    }

    fn expect_ident(&mut self, label: &str) -> Option<(String, Span)> {
        match &self.peek().kind {
            TokenKind::Ident(name) => {
                let name = name.clone();
                let tok = self.advance();
                Some((name, tok.span))
            }
            _ => {
                self.error_here(format!("Expected {label}"));
                None
            }
        }
    }

    fn parse_program(&mut self) -> Option<Program> {
        // 1. Mandatory C-style header guard: #ifndef GUARD / #define GUARD
        let ifndef_tok = self.expect_kind(&TokenKind::HashIfndef, "'#ifndef' header guard")?;
        self.record_valid(
            ifndef_tok.span,
            "REB-0000: Header guard looks suspiciously valid. Have you tried #pragma once so we can reject it?",
        );
        let (guard_name, guard_span) = self.expect_ident("header guard macro name")?;
        self.record_valid(
            guard_span,
            "REB-0003: Macro name is insufficiently verbose. Consider prefixing with ENTERPRISE_INTERNAL_IMPL_.",
        );

        let define_tok = self.expect_kind(&TokenKind::HashDefine, "'#define' header guard")?;
        self.record_valid(
            define_tok.span,
            "REB-0001: T_PAAMAYIM_NEKUDOTAYIM not found where it wasn't needed.",
        );
        let (define_name, define_span) = self.expect_ident("matching '#define' macro name")?;
        if define_name != guard_name {
            self.errors.push(ParseError {
                message: format!(
                    "Header guard mismatch: #ifndef '{guard_name}' != #define '{define_name}'"
                ),
                span: define_span,
            });
        } else {
            self.record_valid(
                define_span,
                "REB-0004: Matching header guard detected. You seem to enjoy suffering.",
            );
        }

        // Optional C-style `#include "file.rebecca"` directives
        let mut includes = Vec::new();
        while matches!(self.peek().kind, TokenKind::HashInclude) {
            let inc_tok = self.advance();
            self.record_valid(
                inc_tok.span,
                "REB-0016: C-style #include detected. Hope your header guards hold.",
            );
            match &self.peek().kind {
                TokenKind::StringLit(path) => {
                    includes.push(path.clone());
                    self.advance();
                }
                _ => {
                    self.error_here("Expected quoted file path after '#include'");
                }
            }
        }

        // 2. Mandatory Java-style package declaration: package a.b...;
        let pkg_tok = self.expect_kind(&TokenKind::Package, "'package' declaration")?;
        self.record_valid(
            pkg_tok.span,
            "REB-0005: Package declaration is valid. Consider nesting 6 more enterprise subpackages.",
        );
        let mut package = Vec::new();
        let (first_seg, _) = self.expect_package_segment("package segment")?;
        package.push(first_seg);
        while matches!(self.peek().kind, TokenKind::Dot) {
            self.advance();
            if let Some((seg, _)) = self.expect_package_segment("package segment after '.'") {
                package.push(seg);
            } else {
                break;
            }
        }
        if package.len() < 2 {
            self.error_here(
                "Java Enterprise Policy violation: package must have at least two dot-separated segments (e.g. com.rebecca)",
            );
        }
        self.expect_semicolon();

        // 3. Mandatory class wrapper:
        // public static final class <ClassName> extends AbstractSingletonBean {
        let pub_tok = self.expect_kind(&TokenKind::Public, "'public'")?;
        self.record_valid(
            pub_tok.span,
            "REB-0006: 'public static final class' boilerplate is dangerously compliant.",
        );
        self.expect_kind(&TokenKind::Static, "'static'")?;
        self.expect_kind(&TokenKind::Final, "'final'")?;
        self.expect_kind(&TokenKind::Class, "'class'")?;
        let (class_name, class_span) = self.expect_ident("enterprise class name")?;
        self.record_valid(
            class_span,
            "REB-0007: Class name does not contain enough 'FactoryBeanProxy' suffixes.",
        );
        self.expect_kind(&TokenKind::Extends, "'extends'")?;
        let (base_name, base_span) = self.expect_ident("'AbstractSingletonBean'")?;
        if base_name != "AbstractSingletonBean" {
            self.errors.push(ParseError {
                message: format!(
                    "Enterprise hierarchy error: class '{class_name}' must extend 'AbstractSingletonBean', not '{base_name}'"
                ),
                span: base_span,
            });
        }
        self.expect_kind(&TokenKind::LBrace, "'{' to open class body")?;

        // 4. Class members: zero or more `public static final function <name>(...) throws EverythingException { ... }`
        //    plus the mandatory `public static void main() throws EverythingException { ... }` (in any order).
        let mut methods = Vec::new();
        let mut main_body: Option<Vec<Stmt>> = None;

        while !self.is_eof() && !matches!(self.peek().kind, TokenKind::RBrace) {
            if matches!(self.peek().kind, TokenKind::Public)
                && matches!(self.peek_at(1).kind, TokenKind::Static)
                && matches!(self.peek_at(2).kind, TokenKind::Final)
                && matches!(self.peek_at(3).kind, TokenKind::Function)
            {
                if let Some(m) = self.parse_method_def() {
                    methods.push(m);
                } else {
                    self.synchronize();
                }
            } else if matches!(self.peek().kind, TokenKind::Public) {
                if let Some(body) = self.parse_main_method() {
                    main_body = Some(body);
                } else {
                    self.synchronize();
                }
            } else {
                self.error_here(
                    "Expected 'public static void main()' or 'public static final function <name>(...)' inside class body",
                );
                self.synchronize();
            }
        }

        let body = match main_body {
            Some(b) => b,
            None => {
                self.error_here(
                    "Missing mandatory entry point: 'public static void main() throws EverythingException'",
                );
                Vec::new()
            }
        };

        self.expect_kind(&TokenKind::RBrace, "'}' to close class body")?;

        // 6. Mandatory closing #endif
        let endif_tok = self.expect_kind(&TokenKind::HashEndif, "closing '#endif' header guard")?;
        self.record_valid(
            endif_tok.span,
            "REB-0009: Closing #endif is valid. Compilation will still take forever.",
        );

        if !self.is_eof() {
            self.error_here("Unexpected trailing tokens after '#endif'");
        }

        Some(Program {
            header_guard: guard_name,
            includes,
            package,
            class_name,
            methods,
            body,
        })
    }

    fn parse_method_def(&mut self) -> Option<MethodDef> {
        let pub_tok = self.expect_kind(&TokenKind::Public, "'public'")?;
        self.expect_kind(&TokenKind::Static, "'static'")?;
        self.expect_kind(&TokenKind::Final, "'final'")?;
        self.expect_kind(&TokenKind::Function, "'function'")?;
        let (name, name_span) = self.expect_ident("method name")?;
        self.record_valid(
            pub_tok.span,
            "REB-0017: 'public static final function' combines Java and PHP trauma cleanly.",
        );
        self.record_valid(
            name_span,
            "REB-0018: Method name lacks an 'ImplFactoryBean' suffix.",
        );
        self.expect_kind(&TokenKind::LParen, "'(' after function name")?;
        let mut params = Vec::new();
        if !matches!(self.peek().kind, TokenKind::RParen) {
            loop {
                match self.peek().kind.clone() {
                    TokenKind::Variable(p) => {
                        self.advance();
                        params.push(p);
                    }
                    _ => {
                        self.error_here("Function parameters must start with '$' (PHP law)");
                        return None;
                    }
                }
                if matches!(self.peek().kind, TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
        }
        self.expect_kind(&TokenKind::RParen, "')' after parameters")?;
        self.expect_kind(&TokenKind::Throws, "'throws EverythingException'")?;
        let (exc_name, exc_span) = self.expect_ident("'EverythingException'")?;
        if exc_name != "EverythingException" {
            self.errors.push(ParseError {
                message: format!(
                    "Checked exception error: method '{name}' must declare 'throws EverythingException', not '{exc_name}'"
                ),
                span: exc_span,
            });
        }
        self.expect_kind(&TokenKind::LBrace, "'{' to open method body")?;
        let mut body = Vec::new();
        while !self.is_eof() && !matches!(self.peek().kind, TokenKind::RBrace) {
            if let Some(stmt) = self.parse_stmt() {
                body.push(stmt);
            } else {
                self.synchronize();
            }
        }
        self.expect_kind(&TokenKind::RBrace, "'}' to close method body")?;
        Some(MethodDef {
            name,
            params,
            body,
            span: name_span,
        })
    }

    fn parse_main_method(&mut self) -> Option<Vec<Stmt>> {
        let main_pub = self.expect_kind(&TokenKind::Public, "'public' on main()")?;
        self.record_valid(
            main_pub.span,
            "REB-0008: Entry point ceremony satisfies Java 1.4 Committee standards.",
        );
        self.expect_kind(&TokenKind::Static, "'static' on main()")?;
        self.expect_kind(&TokenKind::Void, "'void' on main()")?;
        self.expect_kind(&TokenKind::Main, "'main'")?;
        self.expect_kind(&TokenKind::LParen, "'(' after main")?;
        self.expect_kind(&TokenKind::RParen, "')' after main(")?;
        self.expect_kind(&TokenKind::Throws, "'throws EverythingException'")?;
        let (exc_name, exc_span) = self.expect_ident("'EverythingException'")?;
        if exc_name != "EverythingException" {
            self.errors.push(ParseError {
                message: format!(
                    "Checked exception error: main() must declare 'throws EverythingException', not '{exc_name}'"
                ),
                span: exc_span,
            });
        }
        self.expect_kind(&TokenKind::LBrace, "'{' to open main() body")?;

        let mut body = Vec::new();
        while !self.is_eof() && !matches!(self.peek().kind, TokenKind::RBrace) {
            if let Some(stmt) = self.parse_stmt() {
                body.push(stmt);
            } else {
                self.synchronize();
            }
        }
        self.expect_kind(&TokenKind::RBrace, "'}' to close main() body")?;
        Some(body)
    }

    fn synchronize(&mut self) {
        if !self.is_eof() {
            self.advance();
        }
        while !self.is_eof() {
            match self.peek().kind {
                TokenKind::Semicolon => {
                    self.advance();
                    return;
                }
                TokenKind::RBrace
                | TokenKind::End
                | TokenKind::Unless
                | TokenKind::While
                | TokenKind::Free
                | TokenKind::Try
                | TokenKind::Return
                | TokenKind::Throw
                | TokenKind::HashEndif => return,
                _ => {
                    self.advance();
                }
            }
        }
    }

    fn parse_stmt(&mut self) -> Option<Stmt> {
        match &self.peek().kind {
            TokenKind::Unless => self.parse_unless(),
            TokenKind::While => self.parse_while(),
            TokenKind::Free => self.parse_free(),
            TokenKind::Return => self.parse_return(),
            TokenKind::Throw => self.parse_throw(),
            TokenKind::Try => self.parse_try_catch(),
            TokenKind::Switch => self.parse_switch(),
            TokenKind::Goto => self.parse_goto(),
            TokenKind::Ident(_) if matches!(self.peek_next().kind, TokenKind::Colon) => {
                let (name, span) = self.expect_ident("label name")?;
                self.advance(); // ':'
                self.record_valid(
                    span,
                    "REB-0025: C-style goto label detected. Dijkstra is disappointed.",
                );
                Some(Stmt::Label { name, span })
            }
            TokenKind::Variable(_) if matches!(self.peek_next().kind, TokenKind::Eq) => {
                self.parse_assign()
            }
            TokenKind::Variable(_) if matches!(self.peek_next().kind, TokenKind::LBracket) => {
                self.parse_index_assign_or_expr()
            }
            TokenKind::Variable(_)
                if matches!(self.peek_next().kind, TokenKind::Arrow)
                    && matches!(self.peek_at(2).kind, TokenKind::Ident(_))
                    && matches!(self.peek_at(3).kind, TokenKind::Eq) =>
            {
                self.parse_prop_assign()
            }
            _ => {
                let expr = self.parse_expr()?;
                let span = expr.span();
                self.expect_semicolon();
                self.record_valid(
                    span,
                    "REB-0010: Expression statement parsed without errors. Suspicious.",
                );
                Some(Stmt::Expr { expr, span })
            }
        }
    }

    fn parse_assign(&mut self) -> Option<Stmt> {
        let var_tok = self.advance();
        let name = match var_tok.kind {
            TokenKind::Variable(n) => n,
            _ => unreachable!(),
        };
        self.expect_kind(&TokenKind::Eq, "'='")?;
        let value = self.parse_expr()?;
        self.expect_semicolon();
        self.record_valid(
            var_tok.span,
            "REB-0011: PHP-style '$' variable assignment is valid. Please stop writing working code.",
        );
        Some(Stmt::Assign {
            name,
            value,
            span: var_tok.span,
        })
    }

    fn parse_index_assign_or_expr(&mut self) -> Option<Stmt> {
        let save_pos = self.pos;
        let save_errs = self.errors.len();
        let save_valid = self.valid_spans.len();

        let var_tok = self.advance();
        let target = match var_tok.kind {
            TokenKind::Variable(n) => n,
            _ => unreachable!(),
        };
        self.advance(); // '['
        if let Some(index) = self.parse_expr() {
            if matches!(self.peek().kind, TokenKind::RBracket)
                && matches!(self.peek_next().kind, TokenKind::Eq)
            {
                self.advance(); // ']'
                self.advance(); // '='
                let value = self.parse_expr()?;
                self.expect_semicolon();
                self.record_valid(
                    var_tok.span,
                    "REB-0019: 0-indexed array mutation next to 1-indexed strings is peak design.",
                );
                return Some(Stmt::IndexAssign {
                    target,
                    index,
                    value,
                    span: var_tok.span,
                });
            }
        }

        // Backtrack and parse as a normal expression statement
        self.pos = save_pos;
        self.errors.truncate(save_errs);
        self.valid_spans.truncate(save_valid);
        let expr = self.parse_expr()?;
        let span = expr.span();
        self.expect_semicolon();
        self.record_valid(
            span,
            "REB-0010: Expression statement parsed without errors. Suspicious.",
        );
        Some(Stmt::Expr { expr, span })
    }

    fn parse_prop_assign(&mut self) -> Option<Stmt> {
        let var_tok = self.advance();
        let target = match var_tok.kind {
            TokenKind::Variable(n) => n,
            _ => unreachable!(),
        };
        self.expect_kind(&TokenKind::Arrow, "'->'")?;
        let (prop, _) = self.expect_ident("property name after '->'")?;
        self.expect_kind(&TokenKind::Eq, "'='")?;
        let value = self.parse_expr()?;
        self.expect_semicolon();
        self.record_valid(
            var_tok.span,
            "REB-0020: PHP '->' property mutation is disturbingly valid.",
        );
        Some(Stmt::PropAssign {
            target,
            prop,
            value,
            span: var_tok.span,
        })
    }

    fn parse_free(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        self.expect_kind(&TokenKind::LParen, "'(' after free")?;
        let target = self.parse_expr()?;
        self.expect_kind(&TokenKind::RParen, "')' after free argument")?;
        self.expect_semicolon();
        self.record_valid(
            kw.span,
            "REB-0012: Manual memory free() detected. Hope you enjoy use-after-free bugs!",
        );
        Some(Stmt::Free {
            target,
            span: kw.span,
        })
    }

    fn parse_return(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        let value = if matches!(self.peek().kind, TokenKind::Semicolon) {
            None
        } else {
            Some(self.parse_expr()?)
        };
        self.expect_semicolon();
        self.record_valid(
            kw.span,
            "REB-0021: Valid return statement detected. Throwing an exception is more enterprise.",
        );
        Some(Stmt::Return {
            value,
            span: kw.span,
        })
    }

    fn parse_throw(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        let expr = self.parse_expr()?;
        self.expect_semicolon();
        self.record_valid(kw.span, "REB-0022: Explicit throw detected. Java approves.");
        Some(Stmt::Throw {
            expr,
            span: kw.span,
        })
    }

    fn parse_try_catch(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        self.expect_kind(&TokenKind::LBrace, "'{' after try")?;
        let mut try_body = Vec::new();
        while !self.is_eof() && !matches!(self.peek().kind, TokenKind::RBrace) {
            if let Some(stmt) = self.parse_stmt() {
                try_body.push(stmt);
            } else {
                self.synchronize();
            }
        }
        self.expect_kind(&TokenKind::RBrace, "'}' after try block")?;
        self.expect_kind(&TokenKind::Catch, "'catch' after try block")?;
        self.expect_kind(&TokenKind::LParen, "'(' after catch")?;
        let catch_var = match self.peek().kind.clone() {
            TokenKind::Variable(v) => {
                self.advance();
                v
            }
            _ => {
                self.error_here("Expected '$err' variable in catch(...)");
                return None;
            }
        };
        self.expect_kind(&TokenKind::RParen, "')' after catch variable")?;
        self.expect_kind(&TokenKind::LBrace, "'{' after catch(...)")?;
        let mut catch_body = Vec::new();
        while !self.is_eof() && !matches!(self.peek().kind, TokenKind::RBrace) {
            if let Some(stmt) = self.parse_stmt() {
                catch_body.push(stmt);
            } else {
                self.synchronize();
            }
        }
        self.expect_kind(&TokenKind::RBrace, "'}' after catch block")?;

        let mut finally_body = Vec::new();
        if matches!(self.peek().kind, TokenKind::Finally) {
            self.advance();
            self.expect_kind(&TokenKind::LBrace, "'{' after finally")?;
            while !self.is_eof() && !matches!(self.peek().kind, TokenKind::RBrace) {
                if let Some(stmt) = self.parse_stmt() {
                    finally_body.push(stmt);
                } else {
                    self.synchronize();
                }
            }
            self.expect_kind(&TokenKind::RBrace, "'}' after finally block")?;
        }

        self.record_valid(
            kw.span,
            "REB-0023: try/catch block is valid. Swallowing NullPointerSegfaultException is encouraged.",
        );
        Some(Stmt::TryCatch {
            try_body,
            catch_var,
            catch_body,
            finally_body,
            span: kw.span,
        })
    }

    fn parse_goto(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        let (label, _) = self.expect_ident("label name after 'goto'")?;
        self.expect_semicolon();
        self.record_valid(
            kw.span,
            "REB-0026: 'goto' statement parsed. Spaghetti architecture unlocked.",
        );
        Some(Stmt::Goto {
            label,
            span: kw.span,
        })
    }

    fn parse_switch(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        self.expect_kind(&TokenKind::LParen, "'(' after switch")?;
        let expr = self.parse_expr()?;
        self.expect_kind(&TokenKind::RParen, "')' after switch expression")?;
        self.expect_kind(&TokenKind::LBrace, "'{' after switch(...)")?;
        let mut cases = Vec::new();
        while !self.is_eof() && !matches!(self.peek().kind, TokenKind::RBrace) {
            let value = if matches!(self.peek().kind, TokenKind::Case) {
                self.advance();
                let v = self.parse_expr()?;
                self.expect_kind(&TokenKind::Colon, "':' after case value")?;
                Some(v)
            } else if matches!(self.peek().kind, TokenKind::Default) {
                self.advance();
                self.expect_kind(&TokenKind::Colon, "':' after default")?;
                None
            } else {
                self.error_here("Expected 'case' or 'default' inside switch");
                self.synchronize();
                continue;
            };
            let mut body = Vec::new();
            while !self.is_eof()
                && !matches!(
                    self.peek().kind,
                    TokenKind::Case | TokenKind::Default | TokenKind::RBrace
                )
            {
                if let Some(stmt) = self.parse_stmt() {
                    body.push(stmt);
                } else {
                    self.synchronize();
                }
            }
            cases.push(SwitchCase { value, body });
        }
        self.expect_kind(&TokenKind::RBrace, "'}' after switch body")?;
        self.record_valid(
            kw.span,
            "REB-0024: C-style switch detected. Note: 'break' is unsupported — all cases fall through!",
        );
        Some(Stmt::Switch {
            expr,
            cases,
            span: kw.span,
        })
    }

    fn parse_unless(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        self.expect_kind(&TokenKind::LParen, "'(' after unless")?;
        let condition = self.parse_expr()?;
        self.expect_kind(&TokenKind::RParen, "')' after unless condition")?;
        self.expect_kind(&TokenKind::Do, "'do' after unless(...)")?;
        let mut body = Vec::new();
        while !self.is_eof() && !matches!(self.peek().kind, TokenKind::End | TokenKind::RBrace) {
            if let Some(stmt) = self.parse_stmt() {
                body.push(stmt);
            } else {
                self.synchronize();
            }
        }
        let end_tok = self.expect_kind(&TokenKind::End, "'end' to close unless block")?;
        self.record_valid(
            kw.span,
            "REB-0013: Ruby-style 'unless ... do ... end' inside Java braces is horrifyingly valid.",
        );
        self.record_valid(
            end_tok.span,
            "REB-0014: Matching 'end' found. Would be cleaner if it were a missing brace.",
        );
        Some(Stmt::Unless {
            condition,
            body,
            span: kw.span,
        })
    }

    fn parse_while(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        self.expect_kind(&TokenKind::LParen, "'(' after while")?;
        let condition = self.parse_expr()?;
        self.expect_kind(&TokenKind::RParen, "')' after while condition")?;
        self.expect_kind(&TokenKind::Do, "'do' after while(...)")?;
        let mut body = Vec::new();
        while !self.is_eof() && !matches!(self.peek().kind, TokenKind::End | TokenKind::RBrace) {
            if let Some(stmt) = self.parse_stmt() {
                body.push(stmt);
            } else {
                self.synchronize();
            }
        }
        self.expect_kind(&TokenKind::End, "'end' to close while block")?;
        self.record_valid(
            kw.span,
            "REB-0015: Valid while loop detected. Infinite loops are preferred.",
        );
        Some(Stmt::While {
            condition,
            body,
            span: kw.span,
        })
    }

    fn parse_expr(&mut self) -> Option<Expr> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Option<Expr> {
        let mut left = self.parse_and()?;
        while matches!(self.peek().kind, TokenKind::OrOr) {
            let op_tok = self.advance();
            let right = self.parse_and()?;
            left = Expr::Binary {
                left: Box::new(left),
                op: BinOp::Or,
                right: Box::new(right),
                span: op_tok.span,
            };
        }
        Some(left)
    }

    fn parse_and(&mut self) -> Option<Expr> {
        let mut left = self.parse_equality()?;
        while matches!(self.peek().kind, TokenKind::AndAnd) {
            let op_tok = self.advance();
            let right = self.parse_equality()?;
            left = Expr::Binary {
                left: Box::new(left),
                op: BinOp::And,
                right: Box::new(right),
                span: op_tok.span,
            };
        }
        Some(left)
    }

    fn parse_equality(&mut self) -> Option<Expr> {
        let mut left = self.parse_comparison()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::EqEq => BinOp::LooseEq,
                TokenKind::BangEq => BinOp::LooseNeq,
                TokenKind::EqEqEq => BinOp::StrictEq,
                TokenKind::BangEqEq => BinOp::StrictNeq,
                _ => break,
            };
            let op_tok = self.advance();
            let right = self.parse_comparison()?;
            left = Expr::Binary {
                left: Box::new(left),
                op,
                right: Box::new(right),
                span: op_tok.span,
            };
        }
        Some(left)
    }

    fn parse_comparison(&mut self) -> Option<Expr> {
        let mut left = self.parse_term()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Lt => BinOp::Lt,
                TokenKind::LtEq => BinOp::LtEq,
                TokenKind::Gt => BinOp::Gt,
                TokenKind::GtEq => BinOp::GtEq,
                _ => break,
            };
            let op_tok = self.advance();
            let right = self.parse_term()?;
            left = Expr::Binary {
                left: Box::new(left),
                op,
                right: Box::new(right),
                span: op_tok.span,
            };
        }
        Some(left)
    }

    fn parse_term(&mut self) -> Option<Expr> {
        let mut left = self.parse_factor()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                _ => break,
            };
            let op_tok = self.advance();
            let right = self.parse_factor()?;
            left = Expr::Binary {
                left: Box::new(left),
                op,
                right: Box::new(right),
                span: op_tok.span,
            };
        }
        Some(left)
    }

    fn parse_factor(&mut self) -> Option<Expr> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                TokenKind::Percent => BinOp::Mod,
                _ => break,
            };
            let op_tok = self.advance();
            let right = self.parse_unary()?;
            left = Expr::Binary {
                left: Box::new(left),
                op,
                right: Box::new(right),
                span: op_tok.span,
            };
        }
        Some(left)
    }

    fn parse_unary(&mut self) -> Option<Expr> {
        let op = match self.peek().kind {
            TokenKind::Minus => Some(UnaryOp::Neg),
            TokenKind::Bang => Some(UnaryOp::Not),
            TokenKind::Typeof => Some(UnaryOp::Typeof),
            TokenKind::Star => Some(UnaryOp::Deref),
            _ => None,
        };
        if let Some(op) = op {
            let tok = self.advance();
            let expr = self.parse_unary()?;
            return Some(Expr::Unary {
                op,
                expr: Box::new(expr),
                span: tok.span,
            });
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Option<Expr> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek().kind {
                TokenKind::As => {
                    let as_tok = self.advance();
                    self.expect_kind(&TokenKind::Any, "'any' after 'as'")?;
                    expr = Expr::AsAny(Box::new(expr), as_tok.span);
                }
                TokenKind::LBracket => {
                    let lb = self.advance();
                    let index = self.parse_expr()?;
                    self.expect_kind(&TokenKind::RBracket, "']' after array index")?;
                    expr = Expr::Index {
                        target: Box::new(expr),
                        index: Box::new(index),
                        span: lb.span,
                    };
                }
                TokenKind::Arrow => {
                    let arrow = self.advance();
                    let (prop, _) = self.expect_ident("property name after '->'")?;
                    expr = Expr::PropAccess {
                        target: Box::new(expr),
                        prop,
                        span: arrow.span,
                    };
                }
                _ => break,
            }
        }
        Some(expr)
    }

    fn parse_call_args(&mut self) -> Option<Vec<Expr>> {
        self.expect_kind(&TokenKind::LParen, "'(' for call arguments")?;
        let mut args = Vec::new();
        if !matches!(self.peek().kind, TokenKind::RParen) {
            loop {
                args.push(self.parse_expr()?);
                if matches!(self.peek().kind, TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
        }
        self.expect_kind(&TokenKind::RParen, "')' after call arguments")?;
        Some(args)
    }

    fn parse_primary(&mut self) -> Option<Expr> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Number(n) => {
                self.advance();
                Some(Expr::Number(n, tok.span))
            }
            TokenKind::StringLit(s) => {
                self.advance();
                Some(Expr::StringLit(s, tok.span))
            }
            TokenKind::True => {
                self.advance();
                Some(Expr::Bool(true, tok.span))
            }
            TokenKind::False => {
                self.advance();
                Some(Expr::Bool(false, tok.span))
            }
            TokenKind::Null => {
                self.advance();
                Some(Expr::Null(tok.span))
            }
            TokenKind::Undefined => {
                self.advance();
                Some(Expr::Undefined(tok.span))
            }
            TokenKind::Nil => {
                self.advance();
                Some(Expr::Nil(tok.span))
            }
            TokenKind::NaN => {
                self.advance();
                Some(Expr::NaN(tok.span))
            }
            TokenKind::Variable(name) => {
                self.advance();
                Some(Expr::Variable(name, tok.span))
            }
            TokenKind::VarVar(inner) => {
                self.advance();
                Some(Expr::VarVar(inner, tok.span))
            }
            TokenKind::LBracket => {
                self.advance();
                let mut items = Vec::new();
                if !matches!(self.peek().kind, TokenKind::RBracket) {
                    loop {
                        items.push(self.parse_expr()?);
                        if matches!(self.peek().kind, TokenKind::Comma) {
                            self.advance();
                            if matches!(self.peek().kind, TokenKind::RBracket) {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                }
                self.expect_kind(&TokenKind::RBracket, "']' after array literal")?;
                Some(Expr::ArrayLit(items, tok.span))
            }
            TokenKind::Alloc => {
                self.advance();
                self.expect_kind(&TokenKind::LParen, "'(' after alloc")?;
                let inner = self.parse_expr()?;
                self.expect_kind(&TokenKind::RParen, "')' after alloc(...)")?;
                Some(Expr::Alloc(Box::new(inner), tok.span))
            }
            TokenKind::Ident(callee) => {
                self.advance();
                if matches!(self.peek().kind, TokenKind::ColonColon) {
                    self.advance();
                    let (method, _) =
                        self.expect_ident("method name after '::' (T_PAAMAYIM_NEKUDOTAYIM)")?;
                    let args = self.parse_call_args()?;
                    Some(Expr::StaticCall {
                        class_name: callee,
                        method,
                        args,
                        span: tok.span,
                    })
                } else if matches!(self.peek().kind, TokenKind::LParen) {
                    let args = self.parse_call_args()?;
                    Some(Expr::Call {
                        callee,
                        args,
                        span: tok.span,
                    })
                } else {
                    self.errors.push(ParseError {
                        message: format!(
                            "Bare identifier '{callee}' is forbidden: variables must start with '$' (PHP law)"
                        ),
                        span: tok.span,
                    });
                    None
                }
            }
            TokenKind::LParen => {
                self.advance();
                let inner = self.parse_expr()?;
                self.expect_kind(&TokenKind::RParen, "')'")?;
                Some(inner)
            }
            _ => {
                self.error_here(format!(
                    "Unexpected token '{}' in expression",
                    if tok.lexeme.is_empty() {
                        "<EOF>"
                    } else {
                        &tok.lexeme
                    }
                ));
                None
            }
        }
    }
}
