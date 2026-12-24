//! Syntax colors for Rebecca, line by line, tolerant of half-typed code.

use std::borrow::Cow;

use rebecca_core::chill::interp::{BUILTINS, UI_BUILTINS};
use rebecca_core::chill::lexer::{KEYWORDS, SOFT_KEYWORDS};
use rebecca_core::chill::parser::{FIELD_TYPES, ROUTE_METHODS};
use rebecca_core::chill::style::color::{Rgb, PALETTE};
use rebecca_core::chill::style::theme::Theme;
use rebecca_core::chill::style::{props, STATES};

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
    /// A color in a style, shown in that very color.
    Swatch(u8, u8, u8),
}

/// What carries over from one line to the next.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Carry {
    /// Inside `/* ... */`.
    pub comment: bool,
    /// Inside `"""..."""`.
    pub text: bool,
}

impl Style {
    pub fn ansi(self) -> Cow<'static, str> {
        if let Style::Swatch(r, g, b) = self {
            // Very dark colors would vanish into the editor's background, so they get a light one.
            let dark = u32::from(r) * 3 + u32::from(g) * 6 + u32::from(b) < 700;
            let behind = if dark { "48;2;205;214;244;" } else { "" };
            return format!("\x1b[1;{behind}38;2;{r};{g};{b}m").into();
        }
        match self {
            Style::Swatch(..) => unreachable!(),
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
        .into()
    }
}

pub const ENTERPRISE: &[&str] = &[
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

/// The color a word like `purple.light` or a hex code stands for.
fn swatch(name: &str) -> Option<Style> {
    let c = match name.strip_prefix('#') {
        Some(_) => Rgb::hex(name)?,
        None => Theme::default().paint(name)?.light,
    };
    Some(Style::Swatch(c.r as u8, c.g as u8, c.b as u8))
}

/// Whether nothing but opening a block or a list comes before position `i`.
fn starts_statement(text: &[char], i: usize) -> bool {
    text[..i]
        .iter()
        .rev()
        .find(|c| **c != ' ')
        .is_none_or(|c| "{};>".contains(*c))
}

/// Colors for one line. `carry` remembers comments and text that go on past the end of it.
pub fn line(text: &[char], carry: &mut Carry) -> Vec<Style> {
    let mut out = vec![Style::Plain; text.len()];
    let mut i = 0;
    let at = |i: usize| text.get(i).copied().unwrap_or('\0');
    let first_word = text.iter().collect::<String>();
    let trimmed = first_word.trim_start();
    let directive = [
        "#define", "#ifndef", "#ifdef", "#endif", "#pragma", "#include", "#undef", "#if",
    ];
    if *carry == Carry::default() && directive.iter().any(|d| trimmed.starts_with(d)) {
        out.iter_mut().for_each(|s| *s = Style::Directive);
        return out;
    }
    let mut prev_word = String::new();
    let quotes = |i: usize| at(i) == '"' && at(i + 1) == '"' && at(i + 2) == '"';
    while i < text.len() {
        if carry.text {
            let start = i;
            while i < text.len() && !quotes(i) {
                i += 1;
            }
            if i < text.len() {
                i += 3;
                carry.text = false;
            }
            out[start..i].iter_mut().for_each(|s| *s = Style::Str);
            continue;
        }
        if carry.comment {
            let start = i;
            while i < text.len() && !(at(i) == '*' && at(i + 1) == '/') {
                i += 1;
            }
            if i < text.len() {
                i += 2;
                carry.comment = false;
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
            carry.comment = true;
            continue;
        }
        if quotes(i) {
            out[i..i + 3].iter_mut().for_each(|s| *s = Style::Str);
            i += 3;
            carry.text = true;
            continue;
        }
        if c == '#' {
            let start = i;
            i += 1;
            while at(i).is_ascii_hexdigit() {
                i += 1;
            }
            let code: String = text[start..i].iter().collect();
            // `# like this` is a comment, and `#ff0000` is a color.
            let Some(style) = swatch(&code).filter(|_| !at(i).is_alphanumeric()) else {
                out[start..].iter_mut().for_each(|s| *s = Style::Comment);
                break;
            };
            out[start..i].iter_mut().for_each(|s| *s = style);
            continue;
        }
        if c == '"' || c == '\'' && text[i + 1..].contains(&'\'') {
            let quote = c;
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
                    d if d == quote && depth == 0 => break,
                    _ => {}
                }
                let named = |c: char| c.is_ascii_alphanumeric() || c == '_';
                if at(i) == '$' && depth == 0 && named(at(i + 1)) && !at(i + 1).is_ascii_digit() {
                    // "Hi $user.name"
                    out[i] = Style::Interp;
                    i += 1;
                    while named(at(i)) || at(i) == '.' && at(i + 1).is_ascii_alphabetic() {
                        out[i] = Style::Interp;
                        i += 1;
                    }
                    continue;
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
            let first = starts_statement(text, start);
            // `padding: 20` in a style, and `color: purple` right after it.
            if next_nonspace == ':' && props::find(&word).is_some() {
                out[start..i].iter_mut().for_each(|s| *s = Style::Builtin);
                prev_word = word;
                continue;
            }
            if PALETTE.iter().any(|(n, _)| *n == word)
                && text[..start].contains(&':')
                && at(start.wrapping_sub(1)) != '.'
                && next_nonspace != ':'
            {
                if at(i) == '.' {
                    i += 1;
                    while at(i).is_alphabetic() {
                        i += 1;
                    }
                }
                let name: String = text[start..i].iter().collect();
                let style = swatch(&name).or_else(|| swatch(&word));
                out[start..i]
                    .iter_mut()
                    .for_each(|s| *s = style.unwrap_or(Style::Plain));
                prev_word = word;
                continue;
            }
            let command = first
                && (next_nonspace == '\0'
                    || !":=,)]+*/<>?&|".contains(next_nonspace) && next_nonspace != '-');
            let style = if KEYWORDS.contains(&word.as_str())
                || SOFT_KEYWORDS.contains(&word.as_str())
                    && (first || word == "match")
                    && !":=.,)(".contains(next_nonspace)
                || next_nonspace == '{' && first && STATES.iter().any(|(n, _)| *n == word)
                || word == "is" && !first && next_nonspace != ':'
            {
                Style::Keyword
            } else if ROUTE_METHODS.contains(&word.as_str()) && next_nonspace == '"' {
                Style::Route
            } else if prev_word.ends_with(':') && FIELD_TYPES.contains(&word.as_str())
                || matches!(word.as_str(), "required" | "unique" | "optional")
            {
                Style::Type
            } else if UI_BUILTINS.contains(&word.as_str())
                && (command || next_nonspace == '(' || next_nonspace == '{')
            {
                Style::Element
            } else if BUILTINS.contains(&word.as_str()) && (command || next_nonspace == '(')
                || word == "auth"
            {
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
        line(&s.chars().collect::<Vec<_>>(), &mut Carry::default())
    }

    #[test]
    fn colors_the_main_pieces() {
        let s = styles("get \"/x/{$id}\" { $p = Post.find($id) // hi");
        assert_eq!(s[0], Style::Route);
        assert_eq!(s[4], Style::Str);
        assert_eq!(s[8], Style::Interp);
        let hi = styles("\"Hi $user.name. $5\"");
        assert!(hi[4..14].iter().all(|s| *s == Style::Interp));
        assert_eq!((hi[14], hi[16]), (Style::Str, Style::Str));
        assert_eq!(styles("if $x is not 5 { }")[6], Style::Keyword);
        assert_eq!(s[17], Style::Var);
        assert_eq!(s[22], Style::Type);
        assert_eq!(*s.last().unwrap(), Style::Comment);
        assert_eq!(styles("#define CHILL")[3], Style::Directive);
    }

    #[test]
    fn block_comments_span_lines() {
        let mut c = Carry::default();
        line(&"/* start".chars().collect::<Vec<_>>(), &mut c);
        assert!(c.comment);
        let s = line(&"end */ $x".chars().collect::<Vec<_>>(), &mut c);
        assert!(!c.comment);
        assert_eq!(s[0], Style::Comment);
        assert_eq!(s[7], Style::Var);
    }

    #[test]
    fn long_text_spans_lines() {
        let mut c = Carry::default();
        line(&"$a = \"\"\"".chars().collect::<Vec<_>>(), &mut c);
        assert!(c.text);
        let s = line(&"card { }".chars().collect::<Vec<_>>(), &mut c);
        assert!(s.iter().all(|s| *s == Style::Str));
        line(&"\"\"\"".chars().collect::<Vec<_>>(), &mut c);
        assert!(!c.text);
    }

    #[test]
    fn calls_without_brackets_and_styles_have_colors() {
        assert_eq!(styles("card.fancy { }")[0], Style::Element);
        assert_eq!(styles("  heading \"Hi\"")[2], Style::Element);
        assert_eq!(styles("redirect \"/\"")[0], Style::Builtin);
        assert_eq!(styles("$x.text = 1")[3], Style::Plain);
        assert_eq!(styles("style card {")[0], Style::Keyword);
        assert_eq!(styles("$style = 1")[1], Style::Var);
        assert_eq!(styles("'it is'")[2], Style::Str);
        let s = styles("  color: #ff0000, padding: 20");
        assert_eq!(s[2], Style::Builtin);
        assert_eq!(s[9], Style::Swatch(255, 0, 0));
        assert_eq!(s[18], Style::Builtin);
        assert_eq!(s[27], Style::Num);
        assert!(matches!(
            styles("color: purple.light")[7],
            Style::Swatch(..)
        ));
        assert_eq!(styles("hover { lift: 2 }")[0], Style::Keyword);
    }
}
