//! Lexer for chill-mode Rebecca.
//!
//! Statements end at a newline or `;`. Newlines inside `(...)` or `[...]` are ignored, and a
//! line that starts with `.` continues the previous one, so long calls and chains read naturally.

use crate::span::Span;

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Var(String),
    Ident(String),
    Num(f64),
    Str(Vec<StrPart>),
    // keywords
    If,
    Else,
    Unless,
    While,
    For,
    In,
    Fn,
    Return,
    Break,
    Continue,
    True,
    False,
    Null,
    And,
    Or,
    Not,
    Model,
    Try,
    Catch,
    Throw,
    Import,
    // punctuation
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Dot,
    Colon,
    Question,
    Eq,
    EqEq,
    BangEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    PlusEq,
    MinusEq,
    Bang,
    Newline,
    Eof,
}

/// A piece of a string literal: plain text, or `{expression}` source to interpolate.
#[derive(Debug, Clone, PartialEq)]
pub enum StrPart {
    Lit(String),
    Code(String, Span),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LexError {
    pub message: String,
    pub span: Span,
}

pub fn keyword(word: &str) -> Option<Tok> {
    Some(match word {
        "if" => Tok::If,
        "else" => Tok::Else,
        "unless" => Tok::Unless,
        "while" => Tok::While,
        "for" => Tok::For,
        "in" => Tok::In,
        "fn" => Tok::Fn,
        "return" => Tok::Return,
        "break" => Tok::Break,
        "continue" => Tok::Continue,
        "true" => Tok::True,
        "false" => Tok::False,
        "null" => Tok::Null,
        "and" => Tok::And,
        "or" => Tok::Or,
        "not" => Tok::Not,
        "model" => Tok::Model,
        "try" => Tok::Try,
        "catch" => Tok::Catch,
        "throw" => Tok::Throw,
        "import" => Tok::Import,
        _ => return None,
    })
}

pub const KEYWORDS: &[&str] = &[
    "if", "else", "unless", "while", "for", "in", "fn", "return", "break", "continue", "true",
    "false", "null", "and", "or", "not", "model", "try", "catch", "throw", "import",
];

struct Lexer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    i: usize,
    line: u32,
    col: u32,
    depth: u32,
    tokens: Vec<Token>,
    errors: Vec<LexError>,
}

pub fn lex(src: &str) -> (Vec<Token>, Vec<LexError>) {
    lex_at(src, 0, 0)
}

/// Lex starting at a given position (used for code inside string interpolation).
pub fn lex_at(src: &str, line: u32, col: u32) -> (Vec<Token>, Vec<LexError>) {
    let mut lx = Lexer {
        src,
        bytes: src.as_bytes(),
        i: 0,
        line,
        col,
        depth: 0,
        tokens: Vec::new(),
        errors: Vec::new(),
    };
    lx.run();
    (lx.tokens, lx.errors)
}

impl Lexer<'_> {
    fn peek(&self, off: usize) -> u8 {
        *self.bytes.get(self.i + off).unwrap_or(&0)
    }

    fn bump(&mut self) {
        if self.bytes[self.i] == b'\n' {
            self.line += 1;
            self.col = 0;
        } else {
            self.col += 1;
        }
        self.i += 1;
    }

    fn push(&mut self, tok: Tok, line: u32, col: u32, len: u32) {
        self.tokens.push(Token {
            tok,
            span: Span::new(line, col, len),
        });
    }

    fn newline(&mut self) {
        let (line, col) = (self.line, self.col);
        self.bump();
        if self.depth > 0 {
            return;
        }
        // A following line that starts with `.` continues this statement.
        let mut j = self.i;
        while j < self.bytes.len() && matches!(self.bytes[j], b' ' | b'\t' | b'\r' | b'\n') {
            j += 1;
        }
        if self.bytes.get(j) == Some(&b'.') && self.bytes.get(j + 1) != Some(&b'.') {
            return;
        }
        if !matches!(
            self.tokens.last().map(|t| &t.tok),
            Some(Tok::Newline) | None
        ) {
            self.push(Tok::Newline, line, col, 1);
        }
    }

    fn run(&mut self) {
        while self.i < self.bytes.len() {
            let b = self.peek(0);
            let (line, col) = (self.line, self.col);
            match b {
                b'\n' => self.newline(),
                b' ' | b'\t' | b'\r' => self.bump(),
                b'/' if self.peek(1) == b'/' => self.skip_line(),
                b'#' => self.skip_line(),
                b'/' if self.peek(1) == b'*' => {
                    self.bump();
                    self.bump();
                    while self.i < self.bytes.len()
                        && !(self.peek(0) == b'*' && self.peek(1) == b'/')
                    {
                        self.bump();
                    }
                    if self.i >= self.bytes.len() {
                        self.errors.push(LexError {
                            message: "This /* comment never ends. Add */ to close it.".into(),
                            span: Span::new(line, col, 2),
                        });
                    } else {
                        self.bump();
                        self.bump();
                    }
                }
                b'"' => self.string(),
                b'$' => {
                    self.bump();
                    let name = self.word();
                    if name.is_empty() {
                        self.errors.push(LexError {
                            message: "A `$` needs a name after it, like `$count`.".into(),
                            span: Span::new(line, col, 1),
                        });
                    } else {
                        let len = name.len() as u32 + 1;
                        self.push(Tok::Var(name), line, col, len);
                    }
                }
                b'0'..=b'9' => self.number(),
                b if b.is_ascii_alphabetic() || b == b'_' => {
                    let w = self.word();
                    let len = w.len() as u32;
                    let tok = keyword(&w).unwrap_or(Tok::Ident(w));
                    self.push(tok, line, col, len);
                }
                _ => self.punct(),
            }
        }
        let (line, col) = (self.line, self.col);
        if !matches!(
            self.tokens.last().map(|t| &t.tok),
            Some(Tok::Newline) | None
        ) {
            self.push(Tok::Newline, line, col, 1);
        }
        self.push(Tok::Eof, line, col, 1);
    }

    fn skip_line(&mut self) {
        while self.i < self.bytes.len() && self.peek(0) != b'\n' {
            self.bump();
        }
    }

    fn word(&mut self) -> String {
        let start = self.i;
        while self.i < self.bytes.len()
            && (self.peek(0).is_ascii_alphanumeric() || self.peek(0) == b'_')
        {
            self.bump();
        }
        self.src[start..self.i].to_string()
    }

    fn number(&mut self) {
        let (line, col) = (self.line, self.col);
        let start = self.i;
        while self.peek(0).is_ascii_digit() || self.peek(0) == b'_' {
            self.bump();
        }
        if self.peek(0) == b'.' && self.peek(1).is_ascii_digit() {
            self.bump();
            while self.peek(0).is_ascii_digit() {
                self.bump();
            }
        }
        let text: String = self.src[start..self.i]
            .chars()
            .filter(|c| *c != '_')
            .collect();
        let len = (self.i - start) as u32;
        self.push(Tok::Num(text.parse().unwrap_or(0.0)), line, col, len);
    }

    fn string(&mut self) {
        let (line, col) = (self.line, self.col);
        let start = self.i;
        self.bump();
        let mut parts = Vec::new();
        let mut lit = String::new();
        loop {
            if self.i >= self.bytes.len() || self.peek(0) == b'\n' {
                self.errors.push(LexError {
                    message: "This string is missing its closing quote.".into(),
                    span: Span::new(line, col, (self.i - start) as u32),
                });
                return;
            }
            match self.peek(0) {
                b'"' => {
                    self.bump();
                    break;
                }
                b'\\' => {
                    self.bump();
                    let c = self.peek(0);
                    lit.push(match c {
                        b'n' => '\n',
                        b't' => '\t',
                        b'0' => '\0',
                        other => other as char,
                    });
                    self.bump();
                }
                b'{' => {
                    if !lit.is_empty() {
                        parts.push(StrPart::Lit(std::mem::take(&mut lit)));
                    }
                    self.bump();
                    let (cl, cc) = (self.line, self.col);
                    let cstart = self.i;
                    let mut depth = 1;
                    while self.i < self.bytes.len() && self.peek(0) != b'\n' {
                        match self.peek(0) {
                            b'{' => depth += 1,
                            b'}' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                        self.bump();
                    }
                    let code = self.src[cstart..self.i].to_string();
                    if self.peek(0) == b'}' {
                        self.bump();
                    }
                    parts.push(StrPart::Code(code, Span::new(cl, cc, 1)));
                }
                _ => {
                    let ch = self.src[self.i..].chars().next().unwrap();
                    lit.push(ch);
                    self.i += ch.len_utf8();
                    self.col += ch.len_utf8() as u32;
                }
            }
        }
        if !lit.is_empty() || parts.is_empty() {
            parts.push(StrPart::Lit(lit));
        }
        let len = (self.i - start) as u32;
        self.push(Tok::Str(parts), line, col, len);
    }

    fn punct(&mut self) {
        let (line, col) = (self.line, self.col);
        let two = [self.peek(0), self.peek(1)];
        let pair = match &two {
            b"==" => Some(Tok::EqEq),
            b"!=" => Some(Tok::BangEq),
            b"<=" => Some(Tok::LtEq),
            b">=" => Some(Tok::GtEq),
            b"+=" => Some(Tok::PlusEq),
            b"-=" => Some(Tok::MinusEq),
            b"&&" => Some(Tok::And),
            b"||" => Some(Tok::Or),
            _ => None,
        };
        if let Some(tok) = pair {
            self.bump();
            self.bump();
            if self.peek(0) == b'=' && matches!(tok, Tok::EqEq | Tok::BangEq) {
                self.bump(); // `===` and `!==` mean the same as `==` and `!=` here
            }
            self.push(tok, line, col, 2);
            return;
        }
        let tok = match two[0] {
            b'(' => {
                self.depth += 1;
                Tok::LParen
            }
            b')' => {
                self.depth = self.depth.saturating_sub(1);
                Tok::RParen
            }
            b'[' => {
                self.depth += 1;
                Tok::LBracket
            }
            b']' => {
                self.depth = self.depth.saturating_sub(1);
                Tok::RBracket
            }
            b'{' => Tok::LBrace,
            b'}' => Tok::RBrace,
            b',' => Tok::Comma,
            b'.' => Tok::Dot,
            b':' => Tok::Colon,
            b'?' => Tok::Question,
            b'=' => Tok::Eq,
            b'<' => Tok::Lt,
            b'>' => Tok::Gt,
            b'+' => Tok::Plus,
            b'-' => Tok::Minus,
            b'*' => Tok::Star,
            b'/' => Tok::Slash,
            b'%' => Tok::Percent,
            b'!' => Tok::Bang,
            b';' => {
                self.bump();
                if !matches!(
                    self.tokens.last().map(|t| &t.tok),
                    Some(Tok::Newline) | None
                ) {
                    self.push(Tok::Newline, line, col, 1);
                }
                return;
            }
            _ => {
                let ch = self.src[self.i..].chars().next().unwrap();
                self.errors.push(LexError {
                    message: format!("Rebecca doesn't know what `{ch}` means here."),
                    span: Span::new(line, col, 1),
                });
                self.i += ch.len_utf8();
                self.col += ch.len_utf8() as u32;
                return;
            }
        };
        self.bump();
        self.push(tok, line, col, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<Tok> {
        lex(src).0.into_iter().map(|t| t.tok).collect()
    }

    #[test]
    fn newlines_end_statements_but_not_inside_parens() {
        assert_eq!(
            kinds("$a = f(1,\n 2)\n$b"),
            vec![
                Tok::Var("a".into()),
                Tok::Eq,
                Tok::Ident("f".into()),
                Tok::LParen,
                Tok::Num(1.0),
                Tok::Comma,
                Tok::Num(2.0),
                Tok::RParen,
                Tok::Newline,
                Tok::Var("b".into()),
                Tok::Newline,
                Tok::Eof
            ]
        );
    }

    #[test]
    fn leading_dot_continues_a_chain() {
        let k = kinds("Post\n  .all()");
        assert!(!k[..3].contains(&Tok::Newline));
    }

    #[test]
    fn strings_split_into_interpolation_parts() {
        let k = kinds("\"Hi {$name}!\"");
        let Tok::Str(parts) = &k[0] else { panic!() };
        assert_eq!(parts.len(), 3);
        assert!(matches!(&parts[1], StrPart::Code(c, _) if c == "$name"));
    }

    #[test]
    fn directives_and_comments_are_skipped() {
        assert_eq!(
            kinds("#define CHILL\n// hi\n1"),
            vec![Tok::Num(1.0), Tok::Newline, Tok::Eof]
        );
    }
}
