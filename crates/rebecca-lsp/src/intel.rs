//! IDE intelligence for `rebecca-lsp`: hover docs, completions, go-to-definition, and formatting
//! for both `#define CHILL` and enterprise `.rebecca` files.

use std::collections::{BTreeMap, HashSet};

use rebecca_core::chill::ast::Stmt as ChillStmt;
use rebecca_core::chill::interp::{BUILTINS, UI_BUILTINS};
use rebecca_core::chill::lexer::KEYWORDS as CHILL_KEYWORDS;

use crate::json::Json;

const CHILL_DOCS: &[(&str, &str)] = &[
    ("page", "`page(\"Title\") { ... }` — sets the page title and holds page elements."),
    ("heading", "`heading(\"Text\")` — renders an `<h1>` title."),
    ("subheading", "`subheading(\"Text\")` — renders an `<h2>` section title."),
    ("text", "`text(\"Paragraph\")` — renders an escaped paragraph."),
    ("muted", "`muted(\"Quiet text\")` — renders muted helper text."),
    ("card", "`card { ... }` — renders a styled bordered container."),
    ("grid", "`grid { ... }` — responsive multi-column layout."),
    ("row", "`row { ... }` — horizontal flex row."),
    ("hero", "`hero(\"Title\", \"Subtitle\") { ... }` — hero banner header."),
    ("button", "`button(\"Label\", \"/path\", \"ghost\"|\"danger\")` — styled link button."),
    ("link", "`link(\"Label\", \"/path\")` — safe hyperlink (`javascript:` blocked)."),
    ("form", "`form(\"/path\", \"put\"|\"delete\"|\"multipart\") { ... }` or `form(Model, \"/path\", $rec)` — CSRF-protected form."),
    ("field", "`field(\"name\", \"Label\", \"text\"|\"email\"|\"password\"|\"number\"|\"file\", $value)` — form input."),
    ("table", "`table($records, [\"col\", ...])` — auto-formatted data table."),
    ("pagination", "`pagination($page_obj, \"/posts\")` — Previous / Page X of Y / Next controls."),
    ("progress", "`progress($value, $max, \"Label\")` — responsive progress bar toward a goal."),
    ("badge", "`badge(\"Text\", \"success\"|\"danger\"|\"warning\")` — status pill."),
    ("alert", "`alert(\"Text\", \"success\"|\"danger\"|\"warning\")` — callout banner."),
    ("app", "`app({ name: \"App\", color: \"purple\" })` — configure app title and accent theme."),
    ("nav", "`nav(\"Posts\", \"/posts\")` — add a top navigation bar link."),
    ("auth", "`auth` — enables `/signup`, `/login`, `/logout`, `User` model, and PBKDF2-SHA256 sessions."),
    ("require_login", "`require_login()` — redirects guests to `/login?next=...` and returns current `User`."),
    ("current_user", "`current_user()` — returns the logged-in `User` record, or `null`."),
    ("logged_in", "`logged_in()` — returns `true` if a user is logged in."),
    ("redirect", "`redirect(\"/path\", \"Optional flash\")` — 303 redirect with optional flash message."),
    ("flash", "`flash(\"Message\")` — sets a one-time flash banner."),
    ("json", "`json($value)` — sends a JSON API response."),
    ("status", "`status(422)` — sets the HTTP status code."),
    ("not_found", "`not_found()` — sends a 404 Not Found page."),
    ("save_upload", "`save_upload($files.photo, \"optional.png\")` — saves an uploaded file under `/public/uploads/`."),
    ("paginate", "`Model.paginate($page, $per_page)` — returns `{ items, page, total, total_pages, has_prev, has_next }`."),
    ("search", "`Model.search(\"field\", $query)` — case-insensitive substring search."),
    ("order_by", "`Model.order_by(\"field\", \"desc\"|\"asc\")` — sorts model rows."),
    ("model", "`model Post { title: text required }` — declares a persistent database table."),
];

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
    let Some(word) = word_at(text, line, character) else {
        return Json::Null;
    };
    let is_chill = rebecca_core::chill::is_chill(text);
    let table = if is_chill { CHILL_DOCS } else { HOSTILE_DOCS };
    let doc = table
        .iter()
        .find(|(k, _)| *k == word)
        .map(|(_, d)| (*d).to_string())
        .or_else(|| {
            if is_chill && BUILTINS.contains(&word.as_str()) {
                Some(format!(
                    "`{word}(...)` — Rebecca built-in function (also callable as `$x.{word}()`)."
                ))
            } else if is_chill && UI_BUILTINS.contains(&word.as_str()) {
                Some(format!("`{word}` — Rebecca UI page component."))
            } else {
                None
            }
        });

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

pub fn completion(text: &str, line: usize, character: usize) -> Json {
    let prefix = word_at(text, line, character).unwrap_or_default();
    let is_chill = rebecca_core::chill::is_chill(text);
    let mut seen = HashSet::new();
    let mut items = Vec::new();

    let mut push = |label: &str, kind: f64, detail: &str| {
        if !prefix.is_empty() && !label.starts_with(&prefix) {
            return;
        }
        if !seen.insert(label.to_string()) {
            return;
        }
        let mut obj = BTreeMap::new();
        obj.insert("label".into(), Json::String(label.to_string()));
        obj.insert("kind".into(), Json::Number(kind));
        obj.insert("detail".into(), Json::String(detail.to_string()));
        items.push(Json::Object(obj));
    };

    // Collect $variables declared in document
    for part in text.split('$').skip(1) {
        let name: String = part
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() {
            let var = format!("${name}");
            push(&var, 6.0, "variable");
        }
    }

    if is_chill {
        let parsed = rebecca_core::chill::parser::parse(text);
        for stmt in &parsed.program {
            match stmt {
                ChillStmt::Model(m) => {
                    push(&m.name, 7.0, "model");
                    for method in [
                        "all", "latest", "count", "first", "last", "find", "find_by", "where",
                        "paginate", "search", "order_by", "create", "update", "delete",
                    ] {
                        push(method, 2.0, "model method");
                    }
                }
                ChillStmt::Fn(f) => push(&f.name, 3.0, "function"),
                _ => {}
            }
        }
        for &b in UI_BUILTINS {
            push(b, 7.0, "UI element");
        }
        for &b in BUILTINS {
            push(b, 3.0, "built-in");
        }
        for &kw in CHILL_KEYWORDS {
            push(kw, 14.0, "keyword");
        }
    } else {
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
    }

    Json::Array(items)
}

pub fn definition(uri: &str, text: &str, line: usize, character: usize) -> Json {
    let Some(word) = word_at(text, line, character) else {
        return Json::Null;
    };

    let target_span = if rebecca_core::chill::is_chill(text) {
        let parsed = rebecca_core::chill::parser::parse(text);
        let mut found = None;
        for stmt in &parsed.program {
            match stmt {
                ChillStmt::Fn(f) if f.name == word => {
                    found = Some(f.span);
                    break;
                }
                ChillStmt::Model(m) if m.name == word => {
                    found = Some(m.span);
                    break;
                }
                _ => {}
            }
        }
        // Fallback: first assignment of $var
        if found.is_none() && word.starts_with('$') {
            for (i, l) in text.lines().enumerate() {
                if let Some(col) = l.find(&format!("{word} =")) {
                    found = Some(rebecca_core::Span::new(
                        i as u32,
                        col as u32,
                        word.len() as u32,
                    ));
                    break;
                }
            }
        }
        found
    } else {
        let parsed = rebecca_core::parse(text);
        parsed.program.and_then(|p| {
            p.methods
                .into_iter()
                .find(|m| m.name == word)
                .map(|m| m.span)
        })
    };

    let Some(span) = target_span else {
        return Json::Null;
    };

    let mut start = BTreeMap::new();
    start.insert("line".into(), Json::Number(span.line as f64));
    start.insert("character".into(), Json::Number(span.col as f64));
    let mut end = BTreeMap::new();
    end.insert("line".into(), Json::Number(span.line as f64));
    end.insert(
        "character".into(),
        Json::Number((span.col + span.len) as f64),
    );

    let mut range = BTreeMap::new();
    range.insert("start".into(), Json::Object(start));
    range.insert("end".into(), Json::Object(end));

    let mut loc = BTreeMap::new();
    loc.insert("uri".into(), Json::String(uri.to_string()));
    loc.insert("range".into(), Json::Object(range));
    Json::Object(loc)
}

pub fn format_document(text: &str) -> Json {
    let indent_step = if rebecca_core::chill::is_chill(text) {
        2usize
    } else {
        4usize
    };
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
        if trimmed.starts_with('#') {
            formatted.push_str(trimmed);
        } else {
            formatted.push_str(&" ".repeat(depth * indent_step));
            formatted.push_str(trimmed);
        }
        formatted.push('\n');

        let opens_brace = trimmed.ends_with('{');
        let opens_do = trimmed.ends_with(" do");
        if opens_brace || opens_do {
            depth += 1;
        }
    }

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
        let comps = completion(src, 3, 2);
        let arr = comps.as_array().unwrap();
        assert!(arr
            .iter()
            .any(|i| i.get("label").and_then(Json::as_str) == Some("$msg")));

        let def = definition("file:///app.rebecca", src, 3, 9);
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
}
