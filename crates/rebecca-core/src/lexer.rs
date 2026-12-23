use crate::span::Span;

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // Preprocessor directives
    HashIfndef,
    HashDefine,
    HashEndif,
    HashPragma,
    HashInclude,

    // Keywords
    Package,
    Public,
    Static,
    Final,
    Class,
    Extends,
    Void,
    Main,
    Throws,
    Function,
    Return,
    Try,
    Catch,
    Finally,
    Throw,
    Switch,
    Case,
    Default,
    Goto,
    Unless,
    While,
    Do,
    End,
    True,
    False,
    Null,
    Undefined,
    Nil,
    NaN,
    Typeof,
    As,
    Any,
    Alloc,
    Free,

    // Identifiers & literals
    Variable(String), // PHP-style $name
    VarVar(String),   // PHP-style $$name (variable variable!)
    Ident(String),
    Number(f64),
    StringLit(String),

    // Operators & punctuation
    EqEqEq,
    BangEqEq,
    EqEq,
    BangEq,
    LtEq,
    GtEq,
    AndAnd,
    OrOr,
    ColonColon, // T_PAAMAYIM_NEKUDOTAYIM
    Arrow,      // PHP ->
    Lt,
    Gt,
    Eq,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Dot,
    Colon,
    Semicolon,

    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub lexeme: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LexError {
    pub message: String,
    pub span: Span,
}

pub struct LexResult {
    pub tokens: Vec<Token>,
    pub errors: Vec<LexError>,
}

pub fn lex(source: &str) -> LexResult {
    let mut tokens = Vec::new();
    let mut errors = Vec::new();
    let bytes = source.as_bytes();
    let mut i = 0;
    let mut line: u32 = 0;
    let mut col: u32 = 0;

    while i < bytes.len() {
        let b = bytes[i];

        // Whitespace
        if b == b'\n' {
            i += 1;
            line += 1;
            col = 0;
            continue;
        }
        if b == b' ' || b == b'\t' || b == b'\r' {
            i += 1;
            col += 1;
            continue;
        }

        // Line comment //
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
                col += 1;
            }
            continue;
        }

        // Block comment /* ... */
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            let start_line = line;
            let start_col = col;
            i += 2;
            col += 2;
            let mut closed = false;
            while i + 1 < bytes.len() {
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    col += 2;
                    closed = true;
                    break;
                }
                if bytes[i] == b'\n' {
                    line += 1;
                    col = 0;
                } else {
                    col += 1;
                }
                i += 1;
            }
            if !closed {
                errors.push(LexError {
                    message: "Unterminated block comment (classic C footgun)".to_string(),
                    span: Span::new(start_line, start_col, 2),
                });
                break;
            }
            continue;
        }

        // Preprocessor directives (#ifndef, #define, #endif, #pragma, #include)
        if b == b'#' {
            let start = i;
            let start_col = col;
            i += 1;
            col += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
                i += 1;
                col += 1;
            }
            let lexeme = &source[start..i];
            let span = Span::new(line, start_col, (i - start) as u32);
            match lexeme {
                "#ifndef" => tokens.push(Token {
                    kind: TokenKind::HashIfndef,
                    lexeme: lexeme.to_string(),
                    span,
                }),
                "#define" => tokens.push(Token {
                    kind: TokenKind::HashDefine,
                    lexeme: lexeme.to_string(),
                    span,
                }),
                "#endif" => tokens.push(Token {
                    kind: TokenKind::HashEndif,
                    lexeme: lexeme.to_string(),
                    span,
                }),
                "#include" => tokens.push(Token {
                    kind: TokenKind::HashInclude,
                    lexeme: lexeme.to_string(),
                    span,
                }),
                "#pragma" => {
                    errors.push(LexError {
                        message: "REB-C001: #pragma is too convenient. Use #ifndef/#define/#endif like it is 1989.".to_string(),
                        span,
                    });
                    tokens.push(Token {
                        kind: TokenKind::HashPragma,
                        lexeme: lexeme.to_string(),
                        span,
                    });
                }
                _ => {
                    errors.push(LexError {
                        message: format!("Unknown preprocessor directive '{lexeme}'"),
                        span,
                    });
                }
            }
            continue;
        }

        // PHP-style $variable and $$variable_variable
        if b == b'$' {
            let start = i;
            let start_col = col;
            let is_varvar = i + 1 < bytes.len() && bytes[i + 1] == b'$';
            if is_varvar {
                i += 2;
                col += 2;
            } else {
                i += 1;
                col += 1;
            }
            let name_start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
                col += 1;
            }
            let lexeme = &source[start..i];
            let span = Span::new(line, start_col, (i - start) as u32);
            if i == name_start {
                errors.push(LexError {
                    message: "Bare '$' without variable name (T_VARIABLE expected)".to_string(),
                    span,
                });
            } else if is_varvar {
                let inner = format!("${}", &source[name_start..i]);
                tokens.push(Token {
                    kind: TokenKind::VarVar(inner),
                    lexeme: lexeme.to_string(),
                    span,
                });
            } else {
                tokens.push(Token {
                    kind: TokenKind::Variable(lexeme.to_string()),
                    lexeme: lexeme.to_string(),
                    span,
                });
            }
            continue;
        }

        // String literal "..."
        if b == b'"' {
            let start_col = col;
            let start_line = line;
            let start = i;
            i += 1;
            col += 1;
            let mut value = String::new();
            let mut closed = false;
            while i < bytes.len() {
                let c = bytes[i];
                if c == b'\n' {
                    break;
                }
                if c == b'\\' && i + 1 < bytes.len() {
                    let next = bytes[i + 1];
                    match next {
                        b'n' => value.push('\n'),
                        b't' => value.push('\t'),
                        b'"' => value.push('"'),
                        b'\\' => value.push('\\'),
                        other => value.push(other as char),
                    }
                    i += 2;
                    col += 2;
                    continue;
                }
                if c == b'"' {
                    i += 1;
                    col += 1;
                    closed = true;
                    break;
                }
                let ch = source[i..].chars().next().unwrap();
                let ch_len = ch.len_utf8();
                value.push(ch);
                i += ch_len;
                col += ch_len as u32;
            }
            let span = Span::new(start_line, start_col, (i - start) as u32);
            if !closed {
                errors.push(LexError {
                    message: "Unterminated string literal".to_string(),
                    span,
                });
            } else {
                tokens.push(Token {
                    kind: TokenKind::StringLit(value),
                    lexeme: source[start..i].to_string(),
                    span,
                });
            }
            continue;
        }

        // Numbers
        if b.is_ascii_digit() {
            let start = i;
            let start_col = col;
            let mut saw_dot = false;
            while i < bytes.len() {
                if bytes[i].is_ascii_digit() {
                    i += 1;
                    col += 1;
                } else if bytes[i] == b'.'
                    && !saw_dot
                    && i + 1 < bytes.len()
                    && bytes[i + 1].is_ascii_digit()
                {
                    saw_dot = true;
                    i += 1;
                    col += 1;
                } else {
                    break;
                }
            }
            let lexeme = &source[start..i];
            let span = Span::new(line, start_col, (i - start) as u32);
            match lexeme.parse::<f64>() {
                Ok(n) => tokens.push(Token {
                    kind: TokenKind::Number(n),
                    lexeme: lexeme.to_string(),
                    span,
                }),
                Err(_) => errors.push(LexError {
                    message: format!("Invalid numeric literal '{lexeme}'"),
                    span,
                }),
            }
            continue;
        }

        // Identifiers & keywords
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            let start_col = col;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
                col += 1;
            }
            let lexeme = &source[start..i];
            let span = Span::new(line, start_col, (i - start) as u32);
            let kind = match lexeme {
                "package" => TokenKind::Package,
                "public" => TokenKind::Public,
                "static" => TokenKind::Static,
                "final" => TokenKind::Final,
                "class" => TokenKind::Class,
                "extends" => TokenKind::Extends,
                "void" => TokenKind::Void,
                "main" => TokenKind::Main,
                "throws" => TokenKind::Throws,
                "function" => TokenKind::Function,
                "return" => TokenKind::Return,
                "try" => TokenKind::Try,
                "catch" => TokenKind::Catch,
                "finally" => TokenKind::Finally,
                "throw" => TokenKind::Throw,
                "switch" => TokenKind::Switch,
                "case" => TokenKind::Case,
                "default" => TokenKind::Default,
                "goto" => TokenKind::Goto,
                "unless" => TokenKind::Unless,
                "while" => TokenKind::While,
                "do" => TokenKind::Do,
                "end" => TokenKind::End,
                "true" => TokenKind::True,
                "false" => TokenKind::False,
                "null" => TokenKind::Null,
                "undefined" => TokenKind::Undefined,
                "nil" => TokenKind::Nil,
                "NaN" => TokenKind::NaN,
                "typeof" => TokenKind::Typeof,
                "as" => TokenKind::As,
                "any" => TokenKind::Any,
                "alloc" => TokenKind::Alloc,
                "free" => TokenKind::Free,
                _ => TokenKind::Ident(lexeme.to_string()),
            };
            tokens.push(Token {
                kind,
                lexeme: lexeme.to_string(),
                span,
            });
            continue;
        }

        // Multi-char operators
        let start_col = col;
        let rest = &source[i..];
        let multi: Option<(&str, TokenKind)> = if rest.starts_with("===") {
            Some(("===", TokenKind::EqEqEq))
        } else if rest.starts_with("!==") {
            Some(("!==", TokenKind::BangEqEq))
        } else if rest.starts_with("==") {
            Some(("==", TokenKind::EqEq))
        } else if rest.starts_with("!=") {
            Some(("!=", TokenKind::BangEq))
        } else if rest.starts_with("<=") {
            Some(("<=", TokenKind::LtEq))
        } else if rest.starts_with(">=") {
            Some((">=", TokenKind::GtEq))
        } else if rest.starts_with("&&") {
            Some(("&&", TokenKind::AndAnd))
        } else if rest.starts_with("||") {
            Some(("||", TokenKind::OrOr))
        } else if rest.starts_with("::") {
            Some(("::", TokenKind::ColonColon))
        } else if rest.starts_with("->") {
            Some(("->", TokenKind::Arrow))
        } else {
            None
        };

        if let Some((lexeme, kind)) = multi {
            let len = lexeme.len();
            tokens.push(Token {
                kind,
                lexeme: lexeme.to_string(),
                span: Span::new(line, start_col, len as u32),
            });
            i += len;
            col += len as u32;
            continue;
        }

        // Single-char operators
        let single = match b {
            b'<' => Some(TokenKind::Lt),
            b'>' => Some(TokenKind::Gt),
            b'=' => Some(TokenKind::Eq),
            b'+' => Some(TokenKind::Plus),
            b'-' => Some(TokenKind::Minus),
            b'*' => Some(TokenKind::Star),
            b'/' => Some(TokenKind::Slash),
            b'%' => Some(TokenKind::Percent),
            b'!' => Some(TokenKind::Bang),
            b'(' => Some(TokenKind::LParen),
            b')' => Some(TokenKind::RParen),
            b'{' => Some(TokenKind::LBrace),
            b'}' => Some(TokenKind::RBrace),
            b'[' => Some(TokenKind::LBracket),
            b']' => Some(TokenKind::RBracket),
            b',' => Some(TokenKind::Comma),
            b'.' => Some(TokenKind::Dot),
            b':' => Some(TokenKind::Colon),
            b';' => Some(TokenKind::Semicolon),
            _ => None,
        };
        if let Some(kind) = single {
            let lexeme = source[i..i + 1].to_string();
            tokens.push(Token {
                kind,
                lexeme,
                span: Span::new(line, start_col, 1),
            });
            i += 1;
            col += 1;
        } else {
            let ch = source[i..].chars().next().unwrap();
            let ch_len = ch.len_utf8();
            errors.push(LexError {
                message: format!("Unexpected character '{ch}' (T_PAAMAYIM_NEKUDOTAYIM)"),
                span: Span::new(line, start_col, ch_len as u32),
            });
            i += ch_len;
            col += ch_len as u32;
        }
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        lexeme: String::new(),
        span: Span::new(line, col, 1),
    });

    LexResult { tokens, errors }
}
