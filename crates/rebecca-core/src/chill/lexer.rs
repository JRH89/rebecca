//! Lexer for chill-mode Rebecca.
//!
//! Statements end at a newline or `;`. Newlines inside `(...)` or `[...]` are ignored, and a
//! line that starts with `.`, `and`, `or`, `??` or `?` continues the previous one, so long calls,
//! chains and conditions read naturally. Inside `{...}` newlines matter again, even when the block
//! itself sits inside parentheses.

use crate::span::Span;

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Var(String),
    Ident(String),
    Num(f64),
    Str(Vec<StrPart>),
    /// `#ff3366`, where a value is expected.
    Color(String),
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
    Power,
    Slash,
    Percent,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PlusPlus,
    MinusMinus,
    FatArrow,
    DotDot,
    Ellipsis,
    QuestionDot,
    QuestionQuestion,
    Bang,
    Newline,
    Eof,
}

/// A piece of a string literal: plain text, or the source of a `{expression}` or `$name` in it.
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
    pub hint: Option<String>,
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

/// Words that start a statement in the right place but are ordinary names everywhere else.
pub const SOFT_KEYWORDS: &[&str] = &[
    "style",
    "theme",
    "animation",
    "resource",
    "match",
    "repeat",
    "test",
    "expect",
    "every",
];

struct Lexer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    i: usize,
    line: u32,
    col: u32,
    /// Open brackets, innermost last.
    open: Vec<u8>,
    /// Saw `style name`/`theme`, waiting for its `{`.
    style_pending: bool,
    /// How many brackets were open when the current style block started; -1 when lexing one value.
    style_from: Option<isize>,
    tokens: Vec<Token>,
    errors: Vec<LexError>,
}

pub fn lex(src: &str) -> (Vec<Token>, Vec<LexError>) {
    lex_at(src, 0, 0)
}

/// Lex the text of a style value, where `#abc` is always a color.
pub fn lex_style(src: &str, line: u32, col: u32) -> (Vec<Token>, Vec<LexError>) {
    lex_with(src, line, col, Some(-1))
}

/// Lex starting at a given position (used for code inside string interpolation).
pub fn lex_at(src: &str, line: u32, col: u32) -> (Vec<Token>, Vec<LexError>) {
    lex_with(src, line, col, None)
}

fn lex_with(
    src: &str,
    line: u32,
    col: u32,
    style_from: Option<isize>,
) -> (Vec<Token>, Vec<LexError>) {
    let mut lx = Lexer {
        src,
        bytes: src.as_bytes(),
        i: 0,
        line,
        col,
        open: Vec::new(),
        style_pending: false,
        style_from,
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

    fn error(&mut self, message: impl Into<String>, hint: &str, span: Span) {
        self.errors.push(LexError {
            message: message.into(),
            hint: Some(hint.to_string()),
            span,
        });
    }

    fn newline(&mut self) {
        let (line, col) = (self.line, self.col);
        self.bump();
        if matches!(self.open.last(), Some(b'(' | b'[')) || self.next_line_continues() {
            return;
        }
        self.end_line(line, col);
    }

    fn end_line(&mut self, line: u32, col: u32) {
        self.style_pending = false;
        if !matches!(
            self.tokens.last().map(|t| &t.tok),
            Some(Tok::Newline) | None
        ) {
            self.push(Tok::Newline, line, col, 1);
        }
    }

    /// True when the next line of code can only be the rest of this statement.
    fn next_line_continues(&self) -> bool {
        let mut rest = &self.src[self.i..];
        loop {
            rest = rest.trim_start();
            if !rest.starts_with("//") {
                break;
            }
            rest = rest.split_once('\n').map_or("", |(_, r)| r);
        }
        let word = |w: &str| {
            rest.strip_prefix(w)
                .is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
        };
        (rest.starts_with('.') && !rest.starts_with(".."))
            || ["?", "&&", "||", ":", "=>"]
                .iter()
                .any(|p| rest.starts_with(p))
            || word("and")
            || word("or")
    }

    /// `#ff3366` is a color when a value is expected. Any other `#` starts a comment.
    fn color(&self) -> Option<usize> {
        let expects_value = match self.tokens.last().map(|t| &t.tok) {
            Some(Tok::Colon | Tok::Eq | Tok::Comma | Tok::LParen) => true,
            None => self.style_from.is_some(),
            Some(Tok::Newline | Tok::LBrace | Tok::RBrace) => false,
            Some(_) => self.style_from.is_some(),
        };
        let digits = self.bytes[self.i + 1..]
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
            .count();
        let hex = self.bytes[self.i + 1..self.i + 1 + digits]
            .iter()
            .all(u8::is_ascii_hexdigit);
        (expects_value && hex && matches!(digits, 3 | 4 | 6 | 8)).then_some(digits)
    }

    fn run(&mut self) {
        while self.i < self.bytes.len() {
            let b = self.peek(0);
            let (line, col) = (self.line, self.col);
            match b {
                b'\n' => self.newline(),
                b' ' | b'\t' | b'\r' => self.bump(),
                b'/' if self.peek(1) == b'/' => self.skip_line(),
                b'#' => match self.color() {
                    Some(digits) => {
                        let text = self.src[self.i..=self.i + digits].to_ascii_lowercase();
                        (0..=digits).for_each(|_| self.bump());
                        self.push(Tok::Color(text), line, col, digits as u32 + 1);
                    }
                    None => self.skip_line(),
                },
                b'/' if self.peek(1) == b'*' => {
                    self.bump();
                    self.bump();
                    while self.i < self.bytes.len()
                        && !(self.peek(0) == b'*' && self.peek(1) == b'/')
                    {
                        self.bump();
                    }
                    if self.i >= self.bytes.len() {
                        self.error(
                            "This /* comment never ends.",
                            "Add */ to close it.",
                            Span::new(line, col, 2),
                        );
                    } else {
                        self.bump();
                        self.bump();
                    }
                }
                b'"' if self.src[self.i..].starts_with("\"\"\"") => self.long_string(),
                b'"' | b'\'' => self.string(b),
                b'$' => {
                    self.bump();
                    let name = self.word();
                    if name.is_empty() {
                        self.error(
                            "A `$` needs a name after it, like `$count`.",
                            "Money is just a number here. The `$` goes in text, like \"$5\".",
                            Span::new(line, col, 1),
                        );
                    } else {
                        let len = name.len() as u32 + 1;
                        self.push(Tok::Var(name), line, col, len);
                    }
                }
                b'0'..=b'9' => self.number(),
                b if b.is_ascii_alphabetic() || b == b'_' => {
                    let starts_statement = matches!(
                        self.tokens.last().map(|t| &t.tok),
                        Some(Tok::Newline | Tok::RBrace) | None
                    );
                    let w = self.word();
                    let len = w.len() as u32;
                    if starts_statement
                        && matches!(w.as_str(), "style" | "theme" | "animation")
                        && !matches!(self.next_char(), '(' | '=' | '.')
                    {
                        self.style_pending = true;
                    }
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

    fn next_char(&self) -> char {
        self.src[self.i..]
            .trim_start_matches([' ', '\t'])
            .chars()
            .next()
            .unwrap_or('\0')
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
        // 1e6 and 2.5e-3
        let sign = usize::from(matches!(self.peek(1), b'+' | b'-'));
        if matches!(self.peek(0), b'e' | b'E') && self.peek(1 + sign).is_ascii_digit() {
            (0..=sign).for_each(|_| self.bump());
            while self.peek(0).is_ascii_digit() {
                self.bump();
            }
        }
        let text: String = self.src[start..self.i]
            .chars()
            .filter(|c| *c != '_')
            .collect();
        let len = (self.i - start) as u32;
        // `1,000` would quietly be two numbers, 1 and 0.
        let before = self.src[..start].strip_suffix(',').unwrap_or("");
        let thousands = text.split('.').next().unwrap_or("");
        if thousands.len() == 3
            && thousands.starts_with('0')
            && before.ends_with(|c: char| c.is_ascii_digit())
        {
            let first = before.len() - before.trim_end_matches(|c: char| c.is_ascii_digit()).len();
            let whole = &before[before.len() - first..];
            self.error(
                format!("`{whole},{text}` is two numbers here."),
                &format!("Write `{whole}{text}`, or `{whole}_{text}` if that's easier to read."),
                Span::new(line, col - first as u32 - 1, first as u32 + 1 + len),
            );
        }
        self.push(Tok::Num(text.parse().unwrap_or(0.0)), line, col, len);
    }

    /// Reads one escape, `{code}` or character of a string into `lit` and `parts`.
    fn string_char(&mut self, lit: &mut String, parts: &mut Vec<StrPart>) {
        match self.peek(0) {
            b'\\' => {
                self.bump();
                let Some(c) = self.src[self.i..].chars().next() else {
                    return;
                };
                lit.push(match c {
                    'n' => '\n',
                    't' => '\t',
                    '0' => '\0',
                    other => other,
                });
                self.bump_char(c);
            }
            b'{' => {
                if !lit.is_empty() {
                    parts.push(StrPart::Lit(std::mem::take(lit)));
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
                } else {
                    self.error(
                        "This `{` in some text is never closed.",
                        "`{$name}` puts a value in text. For the sign itself, write `\\{`.",
                        Span::new(cl, cc - 1, 1),
                    );
                }
                parts.push(StrPart::Code(code, Span::new(cl, cc, 1)));
            }
            b'$' if self.peek(1).is_ascii_alphabetic() || self.peek(1) == b'_' => {
                if !lit.is_empty() {
                    parts.push(StrPart::Lit(std::mem::take(lit)));
                }
                let (at, start) = (Span::new(self.line, self.col, 1), self.i);
                self.bump();
                self.word();
                // "Hi $user.name." takes the name, and leaves the full stop.
                while self.peek(0) == b'.' && self.peek(1).is_ascii_alphabetic() {
                    self.bump();
                    self.word();
                }
                parts.push(StrPart::Code(self.src[start..self.i].to_string(), at));
            }
            _ => {
                let ch = self.src[self.i..].chars().next().unwrap();
                lit.push(ch);
                self.bump_char(ch);
            }
        }
    }

    fn bump_char(&mut self, c: char) {
        if c == '\n' {
            self.bump();
        } else {
            self.i += c.len_utf8();
            self.col += c.len_utf8() as u32;
        }
    }

    fn string(&mut self, quote: u8) {
        let (line, col) = (self.line, self.col);
        let start = self.i;
        self.bump();
        let mut parts = Vec::new();
        let mut lit = String::new();
        loop {
            if self.i >= self.bytes.len() || self.peek(0) == b'\n' {
                let hint = if self.i >= self.bytes.len() || quote == b'"' {
                    "Add a `\"` at the end. Text over several lines goes between `\"\"\"` and `\"\"\"`."
                } else {
                    "Add a `'` at the end. Text with a `'` in it goes between `\"` quotes."
                };
                // An open `{` explains the missing quote, and has been reported already.
                if self.errors.last().is_none_or(|e| e.span.line != line) {
                    self.error(
                        "This string is missing its closing quote.",
                        hint,
                        Span::new(line, col, (self.i - start) as u32),
                    );
                }
                return;
            }
            if self.peek(0) == quote {
                self.bump();
                break;
            }
            self.string_char(&mut lit, &mut parts);
        }
        if !lit.is_empty() || parts.is_empty() {
            parts.push(StrPart::Lit(lit));
        }
        let len = (self.i - start) as u32;
        self.push(Tok::Str(parts), line, col, len);
    }

    /// `"""` text over several lines. The indentation the lines share is left out.
    fn long_string(&mut self) {
        let (line, col) = (self.line, self.col);
        (0..3).for_each(|_| self.bump());
        let Some(end) = self.src[self.i..].find("\"\"\"").map(|n| self.i + n) else {
            self.error(
                "This \"\"\" text never ends.",
                "Add \"\"\" to close it.",
                Span::new(line, col, 3),
            );
            self.i = self.bytes.len();
            return;
        };
        let indent = self.src[self.i..end]
            .lines()
            .skip(1)
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.len() - l.trim_start().len())
            .min()
            .unwrap_or(0);
        let mut parts = Vec::new();
        let mut lit = String::new();
        if self.src[self.i..end].starts_with('\n') {
            self.bump();
            self.skip_indent(indent, end);
        }
        while self.i < end {
            let newline = self.peek(0) == b'\n';
            self.string_char(&mut lit, &mut parts);
            if newline {
                self.skip_indent(indent, end);
            }
        }
        // The closing quotes usually sit on their own line, which isn't part of the text.
        let kept = lit.trim_end_matches([' ', '\t']);
        if let Some(text) = kept.strip_suffix('\n') {
            lit.truncate(text.len());
        }
        (0..3).for_each(|_| self.bump());
        if !lit.is_empty() || parts.is_empty() {
            parts.push(StrPart::Lit(lit));
        }
        self.push(Tok::Str(parts), line, col, 3);
    }

    fn skip_indent(&mut self, indent: usize, end: usize) {
        for _ in 0..indent {
            if self.i < end && matches!(self.peek(0), b' ' | b'\t') {
                self.bump();
            }
        }
    }

    fn close(&mut self) {
        self.open.pop();
        if self
            .style_from
            .is_some_and(|at| self.open.len() as isize <= at)
        {
            self.style_from = None;
        }
    }

    fn punct(&mut self) {
        let (line, col) = (self.line, self.col);
        if self.src[self.i..].starts_with("...") {
            (0..3).for_each(|_| self.bump());
            self.push(Tok::Ellipsis, line, col, 3);
            return;
        }
        let two = [self.peek(0), self.peek(1)];
        // `$n++` only makes sense at the end of a statement; `1 + +2` never looks like that.
        let ends_statement = || {
            matches!(
                self.src[self.i + 2..]
                    .trim_start_matches([' ', '\t', '\r'])
                    .chars()
                    .next(),
                None | Some('\n' | ';' | '}' | '/' | '#')
            )
        };
        let pair = match &two {
            b"==" => Some(Tok::EqEq),
            b"!=" => Some(Tok::BangEq),
            b"<=" => Some(Tok::LtEq),
            b">=" => Some(Tok::GtEq),
            b"+=" => Some(Tok::PlusEq),
            b"-=" => Some(Tok::MinusEq),
            b"*=" => Some(Tok::StarEq),
            b"/=" => Some(Tok::SlashEq),
            b"=>" => Some(Tok::FatArrow),
            b".." => Some(Tok::DotDot),
            b"??" => Some(Tok::QuestionQuestion),
            b"?." if self.peek(2).is_ascii_alphabetic() || self.peek(2) == b'_' => {
                Some(Tok::QuestionDot)
            }
            b"++" if ends_statement() => Some(Tok::PlusPlus),
            b"--" if ends_statement() => Some(Tok::MinusMinus),
            b"**" => Some(Tok::Power),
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
                self.open.push(b'(');
                Tok::LParen
            }
            b')' => {
                self.close();
                Tok::RParen
            }
            b'[' => {
                self.open.push(b'[');
                Tok::LBracket
            }
            b']' => {
                self.close();
                Tok::RBracket
            }
            b'{' => {
                if self.style_pending && self.style_from.is_none() {
                    self.style_from = Some(self.open.len() as isize);
                }
                self.style_pending = false;
                self.open.push(b'{');
                Tok::LBrace
            }
            b'}' => {
                self.close();
                Tok::RBrace
            }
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
                self.end_line(line, col);
                return;
            }
            _ => {
                let ch = self.src[self.i..].chars().next().unwrap();
                let hint = match ch {
                    '“' | '”' | '„' | '‘' | '’' | '«' | '»' => {
                        "These are curly quotes, often from copied text. Type a straight `\"` instead."
                    }
                    '`' => "Text goes between `\"` quotes. `{$name}` works in all of it.",
                    '^' => "For powers, write `2 ** 8`.",
                    '&' => "Write `and`.",
                    '|' => "Write `or`.",
                    '\\' => "Nothing is needed to carry on: lines inside `(` or `[` can be as many as you like.",
                    '@' | '~' => "Delete it, or put it in quotes if it's part of some text.",
                    _ => "If it's part of some text, put the text in `\"` quotes.",
                };
                self.error(
                    format!("Rebecca doesn't know what `{ch}` means here."),
                    hint,
                    Span::new(line, col, 1),
                );
                // One mistake is enough for a whole piece of text in the wrong quotes.
                let close = match ch {
                    '`' => Some('`'),
                    '“' | '„' | '”' => Some('”'),
                    '‘' | '’' => Some('’'),
                    '«' => Some('»'),
                    _ => None,
                };
                self.i += ch.len_utf8();
                self.col += ch.len_utf8() as u32;
                let rest = self.src[self.i..].lines().next().unwrap_or("");
                // The rest of the line makes sense with what was meant.
                if let Some(tok) = match ch {
                    '^' => Some(Tok::Power),
                    '&' => Some(Tok::And),
                    '|' => Some(Tok::Or),
                    _ => None,
                } {
                    self.push(tok, line, col, 1);
                }
                if let Some(end) = close.and_then(|c| rest.find(c).map(|n| n + c.len_utf8())) {
                    let text = rest[..end].to_string();
                    text.chars().for_each(|c| self.bump_char(c));
                    self.push(Tok::Str(vec![StrPart::Lit(text)]), line, col, 1);
                }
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
    fn a_name_in_text_needs_no_braces() {
        let k = kinds("\"Hi $user.name. It's $5, or \\$five.\"");
        let Tok::Str(parts) = &k[0] else { panic!() };
        assert!(matches!(&parts[1], StrPart::Code(c, _) if c == "$user.name"));
        assert_eq!(parts[2], StrPart::Lit(". It's $5, or $five.".into()));
    }

    #[test]
    fn mistakes_in_numbers_and_quotes_are_explained_once() {
        for (src, message) in [
            ("print 1,000", "`1,000` is two numbers here."),
            ("print 25,000.50", "`25,000.50` is two numbers here."),
            (
                "print “hi there”",
                "Rebecca doesn't know what `“` means here.",
            ),
            (
                "print `hi ${1}`",
                "Rebecca doesn't know what ``` means here.",
            ),
            ("print \"{\"", "This `{` in some text is never closed."),
        ] {
            let errors = lex(src).1;
            assert_eq!(errors.len(), 1, "{src}: {errors:?}");
            assert_eq!(errors[0].message, message);
        }
        for fine in ["[100,200,300]", "[1, 000]", "[7,0]"] {
            assert_eq!(lex(fine).1, vec![], "{fine}");
        }
        assert_eq!(kinds("1.5e3 2em")[0], Tok::Num(1500.0));
        assert_eq!(kinds("2em")[..2], [Tok::Num(2.0), Tok::Ident("em".into())]);
    }

    #[test]
    fn newlines_count_again_inside_a_block_in_parens() {
        let newlines = kinds("f(fn() {\n$a = 1\n$b\n})")
            .iter()
            .filter(|t| **t == Tok::Newline)
            .count();
        assert_eq!(newlines, 4);
    }

    #[test]
    fn conditions_continue_on_the_next_line() {
        let k = kinds("$a = $b\n  // why\n  and $c\n  ?? 1");
        assert_eq!(k.iter().filter(|t| **t == Tok::Newline).count(), 1);
    }

    #[test]
    fn long_strings_drop_shared_indentation() {
        let k = kinds("\"\"\"\n    Hi {$n}\n      there\n    \"\"\"");
        let Tok::Str(parts) = &k[0] else { panic!() };
        assert_eq!(parts[0], StrPart::Lit("Hi ".into()));
        assert_eq!(parts[2], StrPart::Lit("\n  there".into()));
    }

    #[test]
    fn hex_colors_are_values_and_other_hashes_are_comments() {
        assert_eq!(
            kinds("style card {\n  # abc\n  #abc\n  border: 1 #ABC\n}")
                .iter()
                .filter(|t| matches!(t, Tok::Color(_)))
                .collect::<Vec<_>>(),
            vec![&Tok::Color("#abc".into())]
        );
        assert_eq!(kinds("print 1 #add").len(), 4);
        assert!(kinds("$c = #ff3366").contains(&Tok::Color("#ff3366".into())));
    }

    #[test]
    fn directives_and_comments_are_skipped() {
        assert_eq!(
            kinds("#define CHILL\n// hi\n1"),
            vec![Tok::Num(1.0), Tok::Newline, Tok::Eof]
        );
    }
}
