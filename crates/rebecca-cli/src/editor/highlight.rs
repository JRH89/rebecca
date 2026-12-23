//! Syntax colors for Rebecca, line by line, tolerant of half-typed code.

use rebecca_core::chill::interp::{BUILTINS, UI_BUILTINS};
use rebecca_core::chill::lexer::KEYWORDS;
use rebecca_core::chill::parser::{FIELD_TYPES, ROUTE_METHODS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Plain,
    Keyword,
    Builtin,
    Element,
    Var,
    Str,
    Interp,
    Num,
    Comment,
    Directive,
    Type,
    Route,
    Punct,
    Enterprise,
}

impl Style {
    pub fn ansi(self) -> &'static str {
        match self {
            Style::Plain => "\x1b[38;2;205;214;244m",
            Style::Keyword => "\x1b[38;2;203;166;247m",
            Style::Builtin => "\x1b[38;2;137;180;250m",
            Style::Element => "\x1b[38;2;148;226;213m",
            Style::Var => "\x1b[38;2;250;179;135m",
            Style::Str => "\x1b[38;2;166;227;161m",
            Style::Interp => "\x1b[38;2;245;194;231m",
            Style::Num => "\x1b[38;2;250;179;135m",
            Style::Comment => "\x1b[3;38;2;108;112;134m",
            Style::Directive => "\x1b[1;38;2;245;194;231m",
            Style::Type => "\x1b[38;2;249;226;175m",
            Style::Route => "\x1b[1;38;2;243;139;168m",
            Style::Punct => "\x1b[38;2;147;153;178m",
            Style::Enterprise => "\x1b[38;2;180;190;254m",
        }
    }
}

const ENTERPRISE: &[&str] = &[
    "package",
    "public",
    "static",
    "final",
    "class",
    "extends",
    "void",
    "main",
    "throws",
    "function",
    "try",
    "catch",
    "finally",
    "throw",
    "switch",
    "case",
    "default",
    "goto",
    "do",
    "end",
    "undefined",
    "nil",
    "NaN",
    "typeof",
    "as",
    "any",
    "alloc",
    "free",
];

/// ANSI foreground colors for the 7 regal shades of purple on invalid enterprise syntax.
pub fn purple_error_ansi(shade_index: u32) -> &'static str {
    match shade_index % 7 {
        0 => "\x1b[1;38;2;155;89;182m",  // #9B59B6 Royal Amethyst
        1 => "\x1b[3;38;2;142;68;173m",  // #8E44AD Deep Violet
        2 => "\x1b[1;38;2;108;52;131m",  // #6C3483 Regal Plum
        3 => "\x1b[38;2;195;155;211m",   // #C39BD3 Soft Lavender
        4 => "\x1b[1;38;2;91;44;111m",   // #5B2C6F Imperial Aubergine
        5 => "\x1b[3;38;2;210;180;222m", // #D2B4DE Orchid Mist
        _ => "\x1b[1;38;2;165;105;189m", // #A569BD Midnight Grape
    }
}

/// Colors for one line. `in_comment` carries `/* ... */` across lines.
pub fn line(text: &[char], in_comment: &mut bool) -> Vec<Style> {
    let mut out = vec![Style::Plain; text.len()];
    let mut i = 0;
    let at = |i: usize| text.get(i).copied().unwrap_or('\0');
    let first_word = text.iter().collect::<String>();
    let trimmed = first_word.trim_start();
    if !*in_comment && trimmed.starts_with('#') {
        out.iter_mut().for_each(|s| *s = Style::Directive);
        return out;
    }
    let mut prev_word = String::new();
    while i < text.len() {
        if *in_comment {
            let start = i;
            while i < text.len() && !(at(i) == '*' && at(i + 1) == '/') {
                i += 1;
            }
            if i < text.len() {
                i += 2;
                *in_comment = false;
            }
            out[start..i.min(text.len())]
                .iter_mut()
                .for_each(|s| *s = Style::Comment);
            continue;
        }
        let c = at(i);
        if c == '/' && at(i + 1) == '/' {
            out[i..].iter_mut().for_each(|s| *s = Style::Comment);
            break;
        }
        if c == '/' && at(i + 1) == '*' {
            *in_comment = true;
            continue;
        }
        if c == '"' {
            let start = i;
            i += 1;
            let mut depth = 0;
            while i < text.len() {
                match at(i) {
                    '\\' => {
                        out[i] = Style::Str;
                        i += 1;
                    }
                    '{' => depth += 1,
                    '}' if depth > 0 => {
                        out[i] = Style::Interp;
                        depth -= 1;
                        i += 1;
                        continue;
                    }
                    '"' if depth == 0 => break,
                    _ => {}
                }
                if i < text.len() {
                    out[i] = if depth > 0 { Style::Interp } else { Style::Str };
                }
                i += 1;
            }
            out[start] = Style::Str;
            if i < text.len() {
                out[i] = Style::Str;
                i += 1;
            }
            continue;
        }
        if c == '$' {
            let start = i;
            i += 1;
            while at(i).is_alphanumeric() || at(i) == '_' {
                i += 1;
            }
            out[start..i].iter_mut().for_each(|s| *s = Style::Var);
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while at(i).is_ascii_digit() || at(i) == '.' || at(i) == '_' {
                i += 1;
            }
            out[start..i].iter_mut().for_each(|s| *s = Style::Num);
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while at(i).is_alphanumeric() || at(i) == '_' {
                i += 1;
            }
            let word: String = text[start..i].iter().collect();
            let next_nonspace = text[i..]
                .iter()
                .find(|c| **c != ' ')
                .copied()
                .unwrap_or('\0');
            let style = if KEYWORDS.contains(&word.as_str()) {
                Style::Keyword
            } else if ROUTE_METHODS.contains(&word.as_str()) && next_nonspace == '"' {
                Style::Route
            } else if prev_word.ends_with(':') && FIELD_TYPES.contains(&word.as_str())
                || matches!(word.as_str(), "required" | "unique" | "optional")
            {
                Style::Type
            } else if UI_BUILTINS.contains(&word.as_str())
                && (next_nonspace == '(' || next_nonspace == '{')
            {
                Style::Element
            } else if BUILTINS.contains(&word.as_str()) && next_nonspace == '(' || word == "auth" {
                Style::Builtin
            } else if word.starts_with(|c: char| c.is_ascii_uppercase()) {
                Style::Type
            } else if ENTERPRISE.contains(&word.as_str()) {
                Style::Enterprise
            } else {
                Style::Plain
            };
            out[start..i].iter_mut().for_each(|s| *s = style);
            prev_word = word;
            continue;
        }
        if c == ':' {
            prev_word.push(':');
        } else if c != ' ' {
            prev_word.clear();
        }
        if "{}()[],.;=+-*/%<>!?:&|".contains(c) {
            out[i] = Style::Punct;
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styles(s: &str) -> Vec<Style> {
        line(&s.chars().collect::<Vec<_>>(), &mut false)
    }

    #[test]
    fn colors_the_main_pieces() {
        let s = styles("get \"/x/{$id}\" { $p = Post.find($id) // hi");
        assert_eq!(s[0], Style::Route);
        assert_eq!(s[4], Style::Str);
        assert_eq!(s[8], Style::Interp);
        assert_eq!(s[17], Style::Var);
        assert_eq!(s[22], Style::Type);
        assert_eq!(*s.last().unwrap(), Style::Comment);
        assert_eq!(styles("#define CHILL")[3], Style::Directive);
    }

    #[test]
    fn block_comments_span_lines() {
        let mut c = false;
        line(&"/* start".chars().collect::<Vec<_>>(), &mut c);
        assert!(c);
        let s = line(&"end */ $x".chars().collect::<Vec<_>>(), &mut c);
        assert!(!c);
        assert_eq!(s[0], Style::Comment);
        assert_eq!(s[7], Style::Var);
    }
}
