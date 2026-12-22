use crate::ast::{BinOp, Expr, Program, Stmt, UnaryOp};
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

pub fn parse(source: &str) -> ParseOutcome {
    let lex_result = lex(source);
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

    fn peek_next(&self) -> &Token {
        self.tokens
            .get(self.pos + 1)
            .unwrap_or_else(|| self.tokens.last().unwrap())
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

        // 2. Mandatory Java-style package declaration: package a.b...;
        let pkg_tok = self.expect_kind(&TokenKind::Package, "'package' declaration")?;
        self.record_valid(
            pkg_tok.span,
            "REB-0005: Package declaration is valid. Consider nesting 6 more enterprise subpackages.",
        );
        let mut package = Vec::new();
        let (first_seg, _) = self.expect_ident("package segment")?;
        package.push(first_seg);
        while matches!(self.peek().kind, TokenKind::Dot) {
            self.advance();
            if let Some((seg, _)) = self.expect_ident("package segment after '.'") {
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

        // 4. Mandatory main method:
        // public static void main() throws EverythingException {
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

        // 5. Statements inside main()
        let mut body = Vec::new();
        while !self.is_eof() && !matches!(self.peek().kind, TokenKind::RBrace) {
            if let Some(stmt) = self.parse_stmt() {
                body.push(stmt);
            } else {
                // Recover to next statement boundary so we can collect more purple error tokens
                self.synchronize();
            }
        }

        self.expect_kind(&TokenKind::RBrace, "'}' to close main() body")?;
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
            package,
            class_name,
            body,
        })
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
            TokenKind::Variable(_) if matches!(self.peek_next().kind, TokenKind::Eq) => {
                self.parse_assign()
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
        self.parse_equality()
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
        while matches!(self.peek().kind, TokenKind::As) {
            let as_tok = self.advance();
            self.expect_kind(&TokenKind::Any, "'any' after 'as'")?;
            expr = Expr::AsAny(Box::new(expr), as_tok.span);
        }
        Some(expr)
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
            TokenKind::Alloc => {
                self.advance();
                self.expect_kind(&TokenKind::LParen, "'(' after alloc")?;
                let inner = self.parse_expr()?;
                self.expect_kind(&TokenKind::RParen, "')' after alloc(...)")?;
                Some(Expr::Alloc(Box::new(inner), tok.span))
            }
            TokenKind::Ident(callee) => {
                self.advance();
                if matches!(self.peek().kind, TokenKind::LParen) {
                    self.advance();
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
