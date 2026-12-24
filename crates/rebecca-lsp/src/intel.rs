//! IDE intelligence for `rebecca-lsp`: hover docs, completions, go-to-definition, and formatting
//! for both `#define CHILL` and enterprise `.rebecca` files.

use std::collections::{BTreeMap, HashSet};

use rebecca_core::chill::assist::{self, Kind};

use crate::json::Json;

const HOSTILE_DOCS: &[(&str, &str)] = &[
    ("IO_PrintLineEx", "`IO_PrintLineEx($val)` — Prints a line to stdout. Named after Win32 trauma."),
    ("str_len", "`str_len($s)` — Returns string length (snake_case, unlike `arrayLength`)."),
    ("str_char_at", "`str_char_at($s, $idx)` — **1-indexed** character lookup. Index `0` returns `undefined`."),
    ("arrayLength", "`arrayLength($arr)` — Returns length of arrays, or `NaN` on strings."),
    ("array_push", "`array_push($arr, $val)` — Returns a new array with `$val` appended."),
    ("Object_New", "`Object_New()` — Creates an empty object accessed via PHP `->` arrows."),
    ("JSON_StringifyFactory", "`JSON_StringifyFactory($val)` — Serializes any enterprise value to JSON."),
    ("TypeScript_AssertNominalNumber", "`TypeScript_AssertNominalNumber($x)` — Throws TS2322 `Type 'number' is not assignable to type 'number'` on non-numbers."),
    ("alloc", "`alloc($expr)` — Allocates a manual heap slot and returns a pointer."),
    ("free", "`free($ptr)` — Frees a heap pointer. Double-free triggers `DoubleFreeCoreDumpException`."),
    ("AbstractSingletonBean", "Mandatory enterprise base class for every `.rebecca` program."),
    ("EverythingException", "Mandatory checked exception declared by `main()` and all static methods."),
    ("unless", "`unless ($cond) do ... end` — Ruby inverted conditional (there is no `if`)."),
    ("null", "`null` — One of four kinds of nothing. `typeof null === \"object\"`."),
    ("undefined", "`undefined` — One of four kinds of nothing. Also what `as any` turns your values into."),
    ("nil", "`nil` — Ruby nothing. `nil == null` is `true`, `nil === null` is `false`."),
    ("NaN", "`NaN` — IEEE 754 nothing. `typeof NaN === \"number\"`, `NaN == NaN` is `false`."),
];

fn word_at(text: &str, line: usize, character: usize) -> Option<String> {
    let line_str = text.lines().nth(line)?;
    let chars: Vec<char> = line_str.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let idx = character.min(chars.len().saturating_sub(1));
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
    let mut pos = idx;
    if !is_word(chars[pos]) && pos > 0 && is_word(chars[pos - 1]) {
        pos -= 1;
    }
    if !is_word(chars[pos]) {
        return None;
    }
    let mut start = pos;
    while start > 0 && is_word(chars[start - 1]) {
        start -= 1;
    }
    let mut end = pos + 1;
    while end < chars.len() && is_word(chars[end]) {
        end += 1;
    }
    Some(chars[start..end].iter().collect())
}

pub fn hover(text: &str, line: usize, character: usize) -> Json {
    let doc = if rebecca_core::chill::is_chill(text) {
        assist::hover(text, line, character)
            .into_iter()
            .next()
            .map(|(usage, about)| format!("```rebecca\n{usage}\n```\n{about}"))
    } else {
        word_at(text, line, character).and_then(|word| {
            HOSTILE_DOCS
                .iter()
                .find(|(k, _)| *k == word)
                .map(|(_, d)| (*d).to_string())
        })
    };

    let Some(markdown) = doc else {
        return Json::Null;
    };

    let mut contents = BTreeMap::new();
    contents.insert("kind".into(), Json::String("markdown".into()));
    contents.insert("value".into(), Json::String(markdown));

    let mut result = BTreeMap::new();
    result.insert("contents".into(), Json::Object(contents));
    Json::Object(result)
}

/// Suggestions at the cursor. `others` is the text of the app's other open files.
pub fn completion(text: &str, others: &[String], line: usize, character: usize) -> Json {
    let mut items = Vec::new();
    let mut push = |label: &str, insert: &str, kind: f64, detail: &str| {
        let mut obj = BTreeMap::new();
        obj.insert("label".into(), Json::String(label.to_string()));
        obj.insert("insertText".into(), Json::String(insert.to_string()));
        obj.insert("kind".into(), Json::Number(kind));
        obj.insert("detail".into(), Json::String(detail.to_string()));
        // Keep the order they're offered in, instead of the alphabet.
        obj.insert(
            "sortText".into(),
            Json::String(format!("{:04}", items.len())),
        );
        items.push(Json::Object(obj));
    };

    if rebecca_core::chill::is_chill(text) {
        for s in assist::suggest(text, others, line, character) {
            let kind = match s.kind {
                Kind::Variable => 6.0,
                Kind::Function => 3.0,
                Kind::Element => 7.0,
                Kind::Keyword => 14.0,
                Kind::Model => 22.0,
                Kind::Field => 5.0,
                Kind::Style => 10.0,
                Kind::Color => 16.0,
            };
            push(&s.label, &s.insert, kind, &s.detail);
        }
        return Json::Array(items);
    }

    let prefix = word_at(text, line, character).unwrap_or_default();
    let mut seen = HashSet::new();
    let mut push = |label: &str, kind: f64, detail: &str| {
        if label.starts_with(&prefix) && seen.insert(label.to_string()) {
            push(label, label, kind, detail);
        }
    };
    // Collect $variables declared in document
    for part in text.split('$').skip(1) {
        let name: String = part
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() {
            push(&format!("${name}"), 6.0, "variable");
        }
    }
    for &(name, doc) in HOSTILE_DOCS {
        push(name, 3.0, doc);
    }
    for kw in [
        "package", "public", "static", "final", "class", "extends", "void", "main", "throws",
        "function", "return", "try", "catch", "finally", "throw", "switch", "case", "default",
        "goto", "while", "do", "end", "typeof", "as", "any",
    ] {
        push(kw, 14.0, "keyword");
    }
    Json::Array(items)
}

/// The colors in a file's styles, so the editor can draw a swatch next to each.
pub fn colors(text: &str) -> Json {
    if !rebecca_core::chill::is_chill(text) {
        return Json::Array(vec![]);
    }
    let found = assist::colors(text).into_iter().map(|(span, c)| {
        let color = [
            ("red", c.r / 255.0),
            ("green", c.g / 255.0),
            ("blue", c.b / 255.0),
            ("alpha", c.a),
        ];
        let color = color.map(|(k, v)| (k.to_string(), Json::Number(v)));
        Json::Object(BTreeMap::from([
            ("range".into(), range_of(span)),
            ("color".into(), Json::Object(color.into())),
        ]))
    });
    Json::Array(found.collect())
}

/// What to write for a color picked in the editor.
pub fn color_text(r: f64, g: f64, b: f64, a: f64) -> Json {
    let part = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut hex = format!("#{:02x}{:02x}{:02x}", part(r), part(g), part(b));
    if a < 1.0 {
        hex.push_str(&format!("{:02x}", part(a)));
    }
    Json::Array(vec![Json::Object(BTreeMap::from([(
        "label".into(),
        Json::String(hex),
    )]))])
}

fn range_of(span: rebecca_core::Span) -> Json {
    let at = |character: u32| {
        Json::Object(BTreeMap::from([
            ("line".into(), Json::Number(span.line as f64)),
            ("character".into(), Json::Number(character as f64)),
        ]))
    };
    Json::Object(BTreeMap::from([
        ("start".into(), at(span.col)),
        ("end".into(), at(span.col + span.len)),
    ]))
}

/// Where a function, model, style or animation of this name is declared in a file.
fn declaration(text: &str, word: &str) -> Option<rebecca_core::Span> {
    let file = assist::declared(text);
    let functions = file.functions.iter().map(|(n, s)| (n.as_str(), *s));
    let models = file.models.iter().map(|m| (m.name.as_str(), m.span));
    let animations = file.animations.iter().map(|a| (a.name.as_str(), a.span));
    let styles = file.style_names();
    functions
        .chain(models)
        .chain(animations)
        .chain(styles.iter().map(|(n, s)| (n.as_str(), *s)))
        .find(|(n, _)| *n == word)
        .map(|(_, s)| s)
}

/// Where the thing under the cursor comes from. `others` is the app's other files, as (address,
/// text).
pub fn definition(
    uri: &str,
    text: &str,
    others: &[(String, String)],
    line: usize,
    character: usize,
) -> Json {
    let Some(word) = word_at(text, line, character) else {
        return Json::Null;
    };

    let found = if rebecca_core::chill::is_chill(text) {
        let here = declaration(text, &word).map(|s| (uri, s));
        here.or_else(|| {
            others
                .iter()
                .find_map(|(u, t)| declaration(t, &word).map(|s| (u.as_str(), s)))
        })
        // Fallback: first assignment of $var
        .or_else(|| {
            let start = format!("{word} =");
            let (i, col) = text
                .lines()
                .enumerate()
                .find_map(|(i, l)| Some((i, l.find(&start)?)))?;
            word.starts_with('$').then(|| {
                (
                    uri,
                    rebecca_core::Span::new(i as u32, col as u32, word.len() as u32),
                )
            })
        })
    } else {
        let parsed = rebecca_core::parse(text);
        parsed.program.and_then(|p| {
            p.methods
                .into_iter()
                .find(|m| m.name == word)
                .map(|m| (uri, m.span))
        })
    };

    let Some((uri, span)) = found else {
        return Json::Null;
    };
    Json::Object(BTreeMap::from([
        ("uri".into(), Json::String(uri.to_string())),
        ("range".into(), range_of(span)),
    ]))
}

pub fn format_document(text: &str) -> Json {
    let formatted = if rebecca_core::chill::is_chill(text) {
        assist::tidy(text)
    } else {
        format_enterprise(text)
    };

    let line_count = text.lines().count() as f64;
    let mut start = BTreeMap::new();
    start.insert("line".into(), Json::Number(0.0));
    start.insert("character".into(), Json::Number(0.0));
    let mut end = BTreeMap::new();
    end.insert("line".into(), Json::Number(line_count + 1.0));
    end.insert("character".into(), Json::Number(0.0));
    let mut range = BTreeMap::new();
    range.insert("start".into(), Json::Object(start));
    range.insert("end".into(), Json::Object(end));

    let mut edit = BTreeMap::new();
    edit.insert("range".into(), Json::Object(range));
    edit.insert("newText".into(), Json::String(formatted));

    Json::Array(vec![Json::Object(edit)])
}

fn format_enterprise(text: &str) -> String {
    let mut formatted = String::with_capacity(text.len());
    let mut depth = 0usize;
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            formatted.push('\n');
            continue;
        }
        if trimmed.starts_with('}') || trimmed == "end" {
            depth = depth.saturating_sub(1);
        }
        if !trimmed.starts_with('#') {
            formatted.push_str(&" ".repeat(depth * 4));
        }
        formatted.push_str(trimmed);
        formatted.push('\n');
        if trimmed.ends_with('{') || trimmed.ends_with(" do") {
            depth += 1;
        }
    }
    formatted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_works_for_chill_and_hostile() {
        let chill = "#define CHILL\npage(\"Hi\") { text(\"ok\") }\n";
        let h = hover(chill, 1, 2);
        let val = h
            .get("contents")
            .and_then(|c| c.get("value"))
            .and_then(Json::as_str)
            .unwrap();
        assert!(val.contains("page"));

        let hostile = "IO_PrintLineEx(str_char_at(\"a\", 1));";
        let h2 = hover(hostile, 0, 2);
        let val2 = h2
            .get("contents")
            .and_then(|c| c.get("value"))
            .and_then(Json::as_str)
            .unwrap();
        assert!(val2.contains("Win32"));
    }

    #[test]
    fn completion_and_definition_work_for_chill() {
        let src = "#define CHILL\nmodel Post { title: text }\nfn greet($x) { return $x }\n$msg = greet(\"hi\")\n";
        let comps = completion(src, &[], 3, 2);
        let arr = comps.as_array().unwrap();
        assert!(arr
            .iter()
            .any(|i| i.get("label").and_then(Json::as_str) == Some("$msg")));

        let def = definition("file:///app.rebecca", src, &[], 3, 9);
        assert_eq!(
            def.get("range")
                .and_then(|r| r.get("start"))
                .and_then(|s| s.get("line")),
            Some(&Json::Number(2.0))
        );
    }

    #[test]
    fn formatting_indents_cleanly() {
        let ugly = "#define CHILL\nget \"/\" {\npage(\"Hi\") {\ntext(\"ok\")\n}\n}\n";
        let edits = format_document(ugly);
        let new_text = edits.as_array().unwrap()[0]
            .get("newText")
            .and_then(Json::as_str)
            .unwrap();
        assert_eq!(
            new_text,
            "#define CHILL\nget \"/\" {\n  page(\"Hi\") {\n    text(\"ok\")\n  }\n}\n"
        );
    }

    #[test]
    fn styles_have_help_suggestions_and_swatches() {
        let src = "#define CHILL\nstyle card.fancy { padding: 20, background: #ff8000 }\nget \"/\" { card.fancy { } }\n";
        let labels = |line, col| -> Vec<String> {
            completion(src, &[], line, col)
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|i| i.get("label").and_then(Json::as_str).map(String::from))
                .collect()
        };
        assert!(labels(1, 22).contains(&"padding".to_string()));
        assert!(!labels(1, 22).contains(&"paginate".to_string()));

        let help = hover(src, 1, 20).to_json_string();
        assert!(help.contains("padding: "), "{help}");

        let found = colors(src);
        let first = &found.as_array().unwrap()[0];
        let red = first.get("color").and_then(|c| c.get("red"));
        assert_eq!(red, Some(&Json::Number(1.0)));
        assert!(color_text(1.0, 0.5, 0.0, 1.0)
            .to_json_string()
            .contains("#ff8000"));

        // The style is declared in another file.
        let look = "#define CHILL\n\nstyle card.fancy { bold }\n".to_string();
        let page = "#define CHILL\nget \"/\" { card.fancy { } }\n";
        let def = definition(
            "file:///app.rebecca",
            page,
            &[("file:///look.rebecca".into(), look)],
            1,
            18,
        );
        assert_eq!(
            def.get("uri").and_then(Json::as_str),
            Some("file:///look.rebecca")
        );
    }
}
