//! What an editor can offer while someone types: suggestions that fit where the cursor is, help on
//! hover, and the colors in a file. Shared by `rebecca edit` and the language server, and tolerant
//! of half-written code.

use super::ast::{AnimationDef, ModelDef, Stmt, StyleBody, StyleDef, StyleValue, ThemeDef};
use super::docs::{self, ELEMENT_DOCS, MODEL_DOCS, WORD_DOCS};
use super::interp::{BUILTINS, OPTIONS, UI_BUILTINS};
use super::parser::{parse, FIELD_TYPES};
use super::style::color::{Rgb, PALETTE, SHADES};
use super::style::theme::{Theme, COLORS, KNOBS, PRESETS};
use super::style::{props, ELEMENTS, LOOKS, STATES};
use crate::span::Span;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Variable,
    Function,
    Element,
    Keyword,
    Model,
    Field,
    Style,
    Color,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub label: String,
    /// What to type into the file, when it's more than the label.
    pub insert: String,
    pub kind: Kind,
    pub detail: String,
}

/// The element on this line that another setting can go to, as in `chart $sales, |`, and the name
/// of the setting if the cursor is at its value.
fn setting(before: &str) -> Option<(&str, Option<&str>)> {
    let line = before.rsplit('\n').next()?;
    let end = line.trim_end_matches(is_word).trim_end();
    let mut words = Vec::new();
    let mut start = None;
    let mut quote = None;
    for (i, c) in line.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, c) if is_word(c) => {
                start.get_or_insert(i);
                continue;
            }
            _ => {}
        }
        if let Some(from) = start.take() {
            words.push((from, i));
        }
    }
    if quote.is_some() {
        return None;
    }
    for (from, to) in words.into_iter().rev() {
        let name = &line[from..to];
        let bare = !line[..from].ends_with(['$', '.']);
        if to > end.len() || !bare || !UI_BUILTINS.contains(&name) {
            continue;
        }
        let rest = &end[to..];
        let (mut depth, mut lowest) = (0, 0);
        for (_, c) in brackets(rest).all {
            depth += if "{([".contains(c) { 1 } else { -1 };
            lowest = lowest.min(depth);
        }
        let inside = rest.starts_with('(') && depth == 1;
        if lowest < 0 || depth != 0 && !inside {
            continue;
        }
        if rest.ends_with(',') {
            return Some((name, None));
        }
        let key = rest.strip_suffix(':')?;
        let key = &key[key.trim_end_matches(is_word).len()..];
        return Some((name, Some(key)));
    }
    None
}

/// What kind of code the cursor is in.
#[derive(Debug, Clone, PartialEq)]
enum Place {
    Code,
    /// The name of a style property, or of a block inside a style.
    StyleName,
    StyleValue(String),
    ThemeName,
    ThemeValue(String),
    /// After `style `.
    StyleTarget,
    /// After `theme `.
    Preset,
    /// After `name: ` in a model.
    FieldType,
    /// After a dot: what's before it.
    Dot(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Block {
    Code,
    Style,
    Theme,
    Model,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The text before the cursor.
fn before(text: &str, line: usize, col: usize) -> String {
    let mut out: String = text.lines().take(line).map(|l| format!("{l}\n")).collect();
    out.extend(text.lines().nth(line).unwrap_or("").chars().take(col));
    out
}

fn place(before: &str) -> Place {
    let mut blocks: Vec<Block> = Vec::new();
    // The statement or property being written, up to the cursor.
    let mut current = String::new();
    let mut chars = before.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' | '\'' => {
                while let Some(d) = chars.next() {
                    match d {
                        '\\' => {
                            chars.next();
                        }
                        '\n' => break,
                        d if d == c => break,
                        _ => {}
                    }
                }
                current.push('"');
            }
            '/' if chars.peek() == Some(&'/') => {
                while chars.peek().is_some_and(|c| *c != '\n') {
                    chars.next();
                }
            }
            // `# a comment`, but not `#ff0000`.
            '#' if chars.peek().is_none_or(|c| !c.is_ascii_hexdigit()) => {
                while chars.peek().is_some_and(|c| *c != '\n') {
                    chars.next();
                }
            }
            '{' => {
                let word = current.split_whitespace().next().unwrap_or("");
                blocks.push(match (word, blocks.last()) {
                    ("style" | "animation", None) => Block::Style,
                    ("theme", None) => Block::Theme,
                    ("model", None) => Block::Model,
                    (_, Some(b @ (Block::Style | Block::Theme))) => *b,
                    _ => Block::Code,
                });
                current.clear();
            }
            '}' => {
                blocks.pop();
                current.clear();
            }
            '\n' => current.clear(),
            ',' if blocks.last().is_some_and(|b| *b != Block::Code) => current.clear(),
            c => current.push(c),
        }
    }
    let typed = current.trim_end_matches(is_word);
    let block = blocks.last().copied().unwrap_or(Block::Code);
    if let Some(start) = typed.strip_suffix('.') {
        let from = start
            .rfind(|c: char| !(is_word(c) || c == '.' || c == '$'))
            .map_or(0, |i| {
                i + start[i..].chars().next().map_or(1, char::len_utf8)
            });
        return Place::Dot(start[from..].to_string());
    }
    if let Some((name, _)) = current.split_once(':') {
        let name = name.trim().replace('-', "_");
        match block {
            Block::Style => return Place::StyleValue(name),
            Block::Theme => return Place::ThemeValue(name),
            Block::Model => return Place::FieldType,
            Block::Code => {}
        }
    }
    match (block, typed.trim()) {
        (Block::Style, "") => Place::StyleName,
        (Block::Theme, "") => Place::ThemeName,
        (Block::Code, "style") if blocks.is_empty() => Place::StyleTarget,
        (Block::Code, "theme") if blocks.is_empty() => Place::Preset,
        _ => Place::Code,
    }
}

/// Whether the cursor is inside a `style` or `theme`, where words mean something else.
pub fn in_look(text: &str, line: usize, col: usize) -> bool {
    !matches!(
        place(&before(text, line, col)),
        Place::Code | Place::Dot(_) | Place::FieldType
    )
}

/// The brackets in some code, leaving out the ones in text and comments.
#[derive(Default)]
struct Brackets {
    /// Which line each one is on.
    all: Vec<(usize, char)>,
    /// Lines that start inside a `"""` text or a `/* */` comment.
    inside: Vec<usize>,
    /// A `"""` never closed.
    open_text: bool,
}

fn brackets(text: &str) -> Brackets {
    let mut out = Brackets::default();
    let mut line = 0;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let long = [("\"\"\"", "\"\"\""), ("/*", "*/")]
            .into_iter()
            .find(|(open, _)| rest.starts_with(open));
        if let Some((open, close)) = long {
            let body = &rest[open.len()..];
            let end = body.find(close);
            out.open_text |= end.is_none() && open != "/*";
            let inner = &body[..end.unwrap_or(body.len())];
            let lines = inner.matches('\n').count();
            out.inside.extend(line + 1..=line + lines);
            line += lines;
            rest = end.map_or("", |i| &body[i + close.len()..]);
            continue;
        }
        let word = rest[c.len_utf8()..]
            .find(|c| !is_word(c))
            .map_or(rest, |i| &rest[..i + c.len_utf8()]);
        if rest.starts_with("//") || c == '#' && Rgb::hex(word).is_none() {
            rest = rest.find('\n').map_or("", |i| &rest[i..]);
            continue;
        }
        rest = &rest[c.len_utf8()..];
        match c {
            '"' | '\'' => {
                let mut escaped = false;
                let end = rest.char_indices().find(|(_, d)| {
                    let stop = !escaped && *d == c || *d == '\n';
                    escaped = !escaped && *d == '\\';
                    stop
                });
                // A line break ends unfinished text, and still counts as a line below.
                rest = end.map_or("", |(i, d)| &rest[if d == '\n' { i } else { i + 1 }..]);
            }
            '\n' => line += 1,
            '{' | '(' | '[' | '}' | ')' | ']' => out.all.push((line, c)),
            _ => {}
        }
    }
    out
}

/// Whether someone has more to type: a bracket or a `"""` is still open.
pub fn is_unfinished(text: &str) -> bool {
    let found = brackets(text);
    let open = found.all.iter().filter(|(_, c)| "{([".contains(*c)).count();
    found.open_text || open * 2 > found.all.len()
}

/// The same code with tidy indentation. Nothing but spaces changes.
pub fn tidy(text: &str) -> String {
    let found = brackets(text);
    let mut marks = found.all.iter().peekable();
    // How much deeper each open bracket made things: one step for the first on a line.
    let mut open: Vec<usize> = Vec::new();
    let mut out = String::with_capacity(text.len());
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        let closers = line
            .chars()
            .take_while(|c| "})] ".contains(*c))
            .filter(|c| *c != ' ')
            .count();
        let here = open.len();
        let mut closed_first = 0;
        let mut depth: Option<usize> = None;
        let mut lowest = here;
        while let Some((_, c)) = marks.next_if(|(l, _)| *l == n) {
            if "{([".contains(*c) {
                depth.get_or_insert_with(|| open.iter().sum());
                open.push(0);
            } else {
                open.pop();
                lowest = lowest.min(open.len());
                if closed_first < closers {
                    closed_first += 1;
                } else {
                    depth.get_or_insert_with(|| open.iter().sum::<usize>());
                }
            }
            if closed_first == closers {
                depth.get_or_insert_with(|| open.iter().sum());
            }
        }
        let depth = depth.unwrap_or_else(|| open.iter().sum());
        if let Some(first_new) = open.get_mut(lowest..).and_then(|new| new.first_mut()) {
            *first_new = 1;
        }
        if found.inside.contains(&n) {
            out.push_str(raw);
        } else if !line.is_empty() {
            let carries_on = line.starts_with('.')
                || line.starts_with("?.")
                || line.starts_with("?? ")
                || line.starts_with("and ")
                || line.starts_with("or ");
            if !line.starts_with("#define") {
                out.push_str(&"  ".repeat(depth + usize::from(carries_on)));
            }
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

/// Everything a file declares, for suggestions and jumping to definitions.
#[derive(Default)]
pub struct Declared {
    pub models: Vec<ModelDef>,
    pub functions: Vec<(String, Span)>,
    pub styles: Vec<StyleDef>,
    pub themes: Vec<ThemeDef>,
    pub animations: Vec<AnimationDef>,
}

pub fn declared(text: &str) -> Declared {
    let mut out = Declared::default();
    for s in parse(text).program {
        match s {
            Stmt::Model(m) => out.models.push(m),
            Stmt::Fn(f) => out.functions.push((f.name, f.span)),
            Stmt::Style(s) => out.styles.push(s),
            Stmt::Theme(t) => out.themes.push(t),
            Stmt::Animation(a) => out.animations.push(a),
            _ => {}
        }
    }
    out
}

impl Declared {
    /// The names after a dot in `style card.fancy`, and names that stand alone.
    pub fn style_names(&self) -> Vec<(String, Span)> {
        let mut out: Vec<(String, Span)> = Vec::new();
        for s in &self.styles {
            for t in &s.targets {
                let skip = usize::from(docs::is_element(&t[0]));
                for n in &t[skip..] {
                    if !out.iter().any(|(o, _)| o == n) {
                        out.push((n.clone(), s.span));
                    }
                }
            }
        }
        out
    }

    fn custom_colors(&self) -> Vec<String> {
        self.themes
            .iter()
            .flat_map(|t| &t.body.parts)
            .filter(|p| p.name[0] == "colors")
            .flat_map(|p| p.body.props.iter().map(|q| q.name.clone()))
            .collect()
    }
}

#[derive(Default)]
struct List(Vec<Suggestion>);

impl List {
    fn add(&mut self, label: impl Into<String>, kind: Kind, detail: impl Into<String>) {
        let label = label.into();
        if !self.0.iter().any(|s| s.label == label) {
            self.0.push(Suggestion {
                insert: label.clone(),
                label,
                kind,
                detail: detail.into(),
            });
        }
    }
    /// `type: `, ready for its value.
    fn setting(&mut self, name: &str, about: &str) {
        self.add(name, Kind::Field, about);
        if let Some(s) = self.0.last_mut().filter(|s| s.label == name) {
            s.insert = format!("{name}: ");
        }
    }
    fn quoted(&mut self, text: &str, about: &str) {
        self.add(text, Kind::Style, about);
        if let Some(s) = self.0.last_mut().filter(|s| s.label == text) {
            s.insert = format!("\"{text}\"");
        }
    }
    fn colors(&mut self, file: &Declared) {
        for c in file.custom_colors() {
            self.add(c, Kind::Color, "from your theme");
        }
        for (name, _, about) in COLORS {
            self.add(*name, Kind::Color, *about);
        }
        for (name, hex) in PALETTE {
            self.add(*name, Kind::Color, *hex);
        }
        self.add("gradient", Kind::Function, "gradient(pink, orange)");
    }
    /// The words in an example like `sans · serif · mono`.
    fn words_in(&mut self, example: &str) {
        for w in example.split([' ', ',']) {
            if w.len() > 1 && w.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
                self.add(w, Kind::Style, "");
            }
        }
    }
}

/// What could go at the cursor, given what's typed so far. `extra` is the text of the app's other
/// files, whose models, functions and styles count too.
pub fn suggest(text: &str, extra: &[String], line: usize, col: usize) -> Vec<Suggestion> {
    let before = before(text, line, col);
    let typed: String = {
        let at = before.rfind(|c: char| !is_word(c)).map_or(0, |i| {
            i + before[i..].chars().next().map_or(1, char::len_utf8)
        });
        before[at..].to_string()
    };
    let on_variable = before[..before.len() - typed.len()].ends_with('$');
    let mut list = List::default();
    if on_variable {
        for part in text.split('$').skip(1) {
            let name: String = part.chars().take_while(|c| is_word(*c)).collect();
            if !name.is_empty() && name != typed {
                list.add(format!("${name}"), Kind::Variable, "variable");
            }
        }
        for (name, about) in [
            ("form", "what was sent with a form"),
            ("query", "what's after the ? in the address"),
            ("params", "everything sent with the request"),
            ("files", "uploaded files"),
        ] {
            list.add(format!("${name}"), Kind::Variable, about);
        }
        list.0.retain(|s| s.label[1..].starts_with(&typed));
        return list.0;
    }

    let mut file = declared(text);
    for t in extra {
        let more = declared(t);
        file.models.extend(more.models);
        file.functions.extend(more.functions);
        file.styles.extend(more.styles);
        file.themes.extend(more.themes);
        file.animations.extend(more.animations);
    }
    match place(&before) {
        Place::StyleName => {
            for (_, ps) in props::GROUPS {
                for p in *ps {
                    let detail = [p.example, p.about].join("  ");
                    list.add(p.name, Kind::Style, detail.trim());
                    if !p.is_flag() {
                        if let Some(s) = list.0.last_mut().filter(|s| s.label == p.name) {
                            s.insert.push_str(": ");
                        }
                    }
                }
            }
            for (name, about) in STATES {
                list.add(*name, Kind::Keyword, *about);
            }
            for (name, _, _) in ELEMENTS {
                list.add(*name, Kind::Element, "inside this one");
            }
        }
        Place::StyleValue(name) => {
            if let Some(p) = props::find(&name) {
                if p.name == "animate" {
                    for a in &file.animations {
                        list.add(a.name.clone(), Kind::Style, "your animation");
                    }
                    for (n, about, _) in props::ANIMATIONS {
                        list.add(*n, Kind::Style, *about);
                    }
                    list.add("loop", Kind::Style, "again and again");
                } else {
                    let colorful = PALETTE.iter().any(|(c, _)| p.example.contains(c));
                    if !colorful {
                        list.words_in(p.example);
                    } else {
                        list.colors(&file);
                        list.words_in(p.example);
                    }
                }
            }
        }
        Place::ThemeName => {
            for (name, _, about) in COLORS {
                list.add(*name, Kind::Color, *about);
            }
            for (name, example, about) in KNOBS {
                list.add(*name, Kind::Style, format!("{example}  {about}"));
            }
            list.add("dark", Kind::Keyword, "different colors for dark screens");
            list.add("colors", Kind::Keyword, "name your own colors");
        }
        Place::ThemeValue(name) => match KNOBS.iter().find(|(n, _, _)| *n == name) {
            Some((_, example, _)) => {
                list.words_in(example);
                list.0.retain(|s| {
                    ![
                        "or", "number", "if", "you", "don", "say", "like", "as", "same",
                    ]
                    .contains(&s.label.as_str())
                });
            }
            None => list.colors(&file),
        },
        Place::StyleTarget => {
            for (name, _, _) in ELEMENTS {
                list.add(*name, Kind::Element, "every one of these");
            }
        }
        Place::Preset => {
            for p in PRESETS {
                list.add(p.name, Kind::Style, p.about);
            }
        }
        Place::FieldType => {
            for t in FIELD_TYPES {
                list.add(*t, Kind::Field, "field type");
            }
            list.add("choice", Kind::Field, "choice(\"a\", \"b\")");
            for m in &file.models {
                list.add(m.name.clone(), Kind::Model, "a link to one of these");
            }
            for (n, about) in [
                ("required", "can't be left out"),
                ("unique", "no two the same"),
            ] {
                list.add(n, Kind::Keyword, about);
            }
        }
        Place::Dot(object) => {
            let root = object.split('.').next().unwrap_or("");
            let named = |list: &mut List| {
                for (n, _) in file.style_names() {
                    list.add(n, Kind::Style, "your style");
                }
                for (n, about) in LOOKS {
                    list.add(*n, Kind::Style, *about);
                }
            };
            if UI_BUILTINS.contains(&root) || docs::is_element(root) {
                named(&mut list);
            } else if PALETTE.iter().any(|(n, _)| *n == root) || COLORS.iter().any(|c| c.0 == root)
            {
                for s in SHADES {
                    list.add(*s, Kind::Color, "shade");
                }
            } else if root.starts_with(|c: char| c.is_ascii_uppercase()) {
                for (n, usage, about) in MODEL_DOCS {
                    if usage.starts_with(|c: char| c.is_ascii_uppercase()) || *n == "update" {
                        list.add(*n, Kind::Function, *about);
                    }
                }
            } else {
                for m in &file.models {
                    for f in &m.fields {
                        list.add(f.name.clone(), Kind::Field, format!("{}: {}", m.name, f.ty));
                    }
                }
                if !file.models.is_empty() {
                    for n in ["id", "created_at", "updated_at", "errors"] {
                        list.add(n, Kind::Field, "on every saved record");
                    }
                    for (n, usage, about) in MODEL_DOCS {
                        if usage.starts_with('$') {
                            list.add(*n, Kind::Function, *about);
                        }
                    }
                }
                for (n, usage, about) in docs::BUILTIN_DOCS {
                    if usage.starts_with('$') || usage.starts_with('"') {
                        list.add(*n, Kind::Function, *about);
                    }
                }
            }
        }
        Place::Code => {
            match setting(&before) {
                Some(("chart", Some("type"))) => {
                    for (n, about) in super::chart::TYPES {
                        list.quoted(n, about);
                    }
                }
                Some((_, Some("tone"))) => {
                    for (n, about) in LOOKS
                        .iter()
                        .filter(|(n, _)| matches!(*n, "ghost" | "danger" | "success" | "warning"))
                    {
                        list.quoted(n, about);
                    }
                }
                Some((name, None)) => {
                    let own = OPTIONS.iter().find(|(n, _)| *n == name);
                    for (option, _) in own.map_or(&[][..], |(_, o)| *o) {
                        let about = docs::OPTION_DOCS.iter().find(|(n, _)| n == option);
                        if let Some((_, about)) = about {
                            list.setting(option, about);
                        }
                    }
                    // Any style works too, once there's a letter to go by.
                    let styles = props::GROUPS.iter().flat_map(|(_, ps)| ps.iter());
                    for p in styles.filter(|p| !typed.is_empty() && !p.is_flag()) {
                        list.setting(p.name, p.about);
                    }
                }
                _ => {}
            }
            for m in &file.models {
                list.add(m.name.clone(), Kind::Model, "model");
            }
            for (f, _) in &file.functions {
                list.add(f.clone(), Kind::Function, "your function");
            }
            for (n, usage, _) in ELEMENT_DOCS {
                list.add(*n, Kind::Element, *usage);
            }
            for (n, usage, _) in docs::BUILTIN_DOCS {
                if BUILTINS.contains(n) && !n.contains(|c: char| c.is_ascii_uppercase()) {
                    list.add(*n, Kind::Function, *usage);
                }
            }
            for (n, usage, _) in WORD_DOCS {
                list.add(*n, Kind::Keyword, *usage);
            }
        }
    }
    list.0
        .retain(|s| s.label.starts_with(&typed) && s.label != typed);
    list.0
}

/// Help for the word at the cursor, as (how to write it, what it does).
pub fn hover(text: &str, line: usize, col: usize) -> Vec<(String, String)> {
    let chars: Vec<char> = text.lines().nth(line).unwrap_or("").chars().collect();
    let mut start = col.min(chars.len());
    while start > 0 && is_word(chars[start - 1]) {
        start -= 1;
    }
    let mut end = start;
    while end < chars.len() && is_word(chars[end]) {
        end += 1;
    }
    if start == end || start > 0 && chars[start - 1] == '$' {
        return vec![];
    }
    let word: String = chars[start..end].iter().collect();
    let file = declared(text);
    if let Some(m) = file.models.iter().find(|m| m.name == word) {
        let fields: Vec<String> = m
            .fields
            .iter()
            .map(|f| format!("{}: {}", f.name, f.ty))
            .collect();
        return vec![(format!("model {word}"), fields.join(", "))];
    }
    let context = place(&before(text, line, start));
    let mut found = match context {
        Place::Code | Place::FieldType => docs::about(&word),
        Place::Dot(ref o) if o.starts_with(|c: char| c == '$' || c.is_ascii_uppercase()) => {
            docs::about(&word)
        }
        _ => {
            let styles = docs::about_style(&word);
            if styles.is_empty() {
                docs::about(&word)
            } else {
                styles
            }
        }
    };
    // `count` is a list function and a model query. The capital letter says which.
    if let Place::Dot(o) = context {
        let on_model = o.starts_with(|c: char| c.is_ascii_uppercase());
        if on_model && found.iter().any(|(u, _)| u.starts_with("Post.")) {
            found.retain(|(u, _)| u.starts_with("Post."));
        }
    }
    found.truncate(1);
    found
}

/// Every color written in the file's styles, so an editor can show it.
pub fn colors(text: &str) -> Vec<(Span, Rgb)> {
    fn value(v: &StyleValue, theme: &Theme, out: &mut Vec<(Span, Rgb)>) {
        match v {
            StyleValue::Color(hex, span) => out.extend(Rgb::hex(hex).map(|c| (*span, c))),
            StyleValue::Word(w, span) => {
                // Skip words that only happen to be the names of theme settings, like `text`.
                if PALETTE.iter().any(|(n, _)| w.split('.').next() == Some(n)) {
                    out.extend(theme.paint(w).map(|p| (*span, p.light)));
                }
            }
            StyleValue::Call(_, args, _) => {
                for v in args.iter().flatten() {
                    value(v, theme, out);
                }
            }
            _ => {}
        }
    }
    fn body(b: &StyleBody, theme: &Theme, out: &mut Vec<(Span, Rgb)>) {
        for v in b.props.iter().flat_map(|p| &p.values) {
            value(v, theme, out);
        }
        for p in &b.parts {
            body(&p.body, theme, out);
        }
    }
    let file = declared(text);
    let theme = Theme::default();
    let mut out = Vec::new();
    for t in &file.themes {
        body(&t.body, &theme, &mut out);
    }
    for s in &file.styles {
        body(&s.body, &theme, &mut out);
    }
    for (_, b) in file.animations.iter().flat_map(|a| &a.frames) {
        body(b, &theme, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chill::db::Db;
    use crate::chill::interp::Interp;
    use std::sync::Arc;

    /// Suggestions where the `|` is.
    fn at(src: &str) -> Vec<String> {
        let i = src.find('|').unwrap();
        let text = src.replacen('|', "", 1);
        let line = src[..i].matches('\n').count();
        let col = src[..i].rsplit('\n').next().unwrap().chars().count();
        suggest(&text, &[], line, col)
            .into_iter()
            .map(|s| s.label)
            .collect()
    }

    fn has(src: &str, want: &[&str], not: &[&str]) {
        let got = at(src);
        for w in want {
            assert!(got.iter().any(|g| g == w), "{src}: no {w} in {got:?}");
        }
        for n in not {
            assert!(!got.iter().any(|g| g == n), "{src}: {n} in {got:?}");
        }
    }

    #[test]
    fn suggestions_fit_the_place() {
        has("get \"/\" { ca|", &["card", "capitalize"], &["padding"]);
        has(
            "style card { pa|",
            &["padding", "padding_x"],
            &["parse_json", "params"],
        );
        has(
            "style card {\n  hover { li|",
            &["lift", "line_height"],
            &["list_of"],
        );
        has("style card { background: pu|", &["purple"], &["push"]);
        has("style card { font: s|", &["sans", "serif"], &["sky"]);
        has("style card { animate: f|", &["fade_in", "float"], &["font"]);
        has(
            "style card { color: purple.|",
            &["light", "soft"],
            &["padding"],
        );
        has("theme mid|", &["midnight"], &["min"]);
        has("theme { ra|", &["radius"], &["range"]);
        has("style b|", &["button", "badge"], &["border"]);
        has("model Post { title: t|", &["text"], &["table"]);
        has(
            "style card.fancy { bold }\nget \"/\" { card.|",
            &["fancy", "center"],
            &["map"],
        );
        has(
            "model Post { title: text }\nPost.|",
            &["create", "where"],
            &["map"],
        );
        has(
            "model Post { title: text }\n$p.|",
            &["title", "save", "map"],
            &["fancy"],
        );
        has("$count = 1\nprint $co|", &["$count"], &["count"]);
    }

    #[test]
    fn unfinished_code_waits_for_more() {
        for more in ["card {", "f(1,", "\"\"\"\nhi", "[1, \"]\"", "if $a { // }"] {
            assert!(is_unfinished(more), "{more}");
        }
        for done in [
            "card { }",
            "\"{\"",
            "'it\\'s {'",
            "\"\"\"\n{\n\"\"\"",
            "}",
            "1 // (",
        ] {
            assert!(!is_unfinished(done), "{done}");
        }
    }

    #[test]
    fn tidying_fixes_indentation_and_nothing_else() {
        let messy = "#define CHILL\nget \"/\" {\npage \"Hi\" {\n      narrow { card {\n\"{ not a bracket\"\n} }\n  }\n}\n\nif $a {\n1\n} else {\n2\n}\n$x = $list\n.map(($a) => {\n$a\n})\n$t = \"\"\"\n   keep {\n      this\n\"\"\"\nf([\n1, # {\n2\n])\n";
        let neat = "#define CHILL\nget \"/\" {\n  page \"Hi\" {\n    narrow { card {\n      \"{ not a bracket\"\n    } }\n  }\n}\n\nif $a {\n  1\n} else {\n  2\n}\n$x = $list\n  .map(($a) => {\n  $a\n})\n$t = \"\"\"\n   keep {\n      this\n\"\"\"\nf([\n  1, # {\n  2\n])\n";
        assert_eq!(tidy(messy), neat);
        assert_eq!(tidy(neat), neat);
    }

    #[test]
    fn hover_knows_styles_from_code() {
        let src = "style card { grow }\ncard { text \"a\" }\n$n = Post.count()";
        assert!(hover(src, 0, 14)[0].1.starts_with("Fill"));
        assert_eq!(hover(src, 1, 1)[0].0, "card { ... }");
        assert_eq!(hover(src, 2, 12)[0].0, "Post.count()");
        assert!(hover(src, 2, 1).is_empty());
    }

    #[test]
    fn colors_have_places() {
        let found = colors("style card { border: 1 #ff0000, background: gradient(pink, text) }");
        let hex: Vec<String> = found.iter().map(|(_, c)| c.css()).collect();
        assert_eq!(hex.len(), 2, "{hex:?}");
        assert_eq!(hex[0], "#ff0000");
        assert_eq!((found[0].0.col, found[0].0.len), (23, 7));
    }

    /// Editors look at code on every key press, so nothing in here may crash or get stuck, however
    /// broken the code is.
    #[test]
    fn settings_of_elements_are_suggested() {
        let top = |code: &str| {
            let found = suggest(code, &[], 0, code.chars().count());
            found.first().map(|s| s.insert.clone()).unwrap_or_default()
        };
        for (code, want) in [
            ("chart $sales, ti", "title: "),
            ("card { chart { Mon: 3, Tue: 5 }, un", "unit: "),
            ("chart(Pet.all(), c", "count: "),
            ("chart $sales, title: \"Hi, you\", ty", "type: "),
            ("chart $sales, type: l", "\"line\""),
            ("alert \"No\", tone: d", "\"danger\""),
            ("link \"Home\", ", "to: "),
            ("card $x, padd", "padding: "),
        ] {
            assert_eq!(top(code), want, "{code}");
        }
        assert_ne!(top("$list.push(1), ti"), "title: ");
        assert_ne!(top("card { $x = [1, ti"), "title: ");
    }

    #[test]
    fn broken_code_never_crashes() {
        let sources = [
            include_str!("../../../../docs/.chill/examples/bakery/app.rebecca"),
            include_str!("../../../../docs/.chill/examples/bakery/look.rebecca"),
            include_str!("../../../../docs/.chill/examples/todos/app.rebecca"),
        ];
        let bits = [
            "{", "}", "(", ")", "[", "]", "\"", "'", "\"\"\"", "$", ".", ",", ":", "=>", "..",
            "...", "?", "??", "#", "\n", "=", "-", "style ", "match ", "fn ", "é", "🍞", "//",
            "/*", "\\",
        ];
        // The same "random" numbers every time, so a failure can be repeated.
        let mut seed = 42u64;
        let mut random = |below: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % below.max(1)
        };
        let rounds = std::env::var("REBECCA_FUZZ").map_or(300, |n| n.parse().unwrap());
        for round in 0..rounds {
            let mut code: Vec<char> = sources[round % sources.len()].chars().collect();
            for _ in 0..=random(4) {
                let at = random(code.len());
                match random(3) {
                    0 => code.truncate(at),
                    1 => {
                        code.drain(at..(at + random(12)).min(code.len()));
                    }
                    _ => {
                        let bit = bits[random(bits.len())];
                        code.splice(at..at, bit.chars());
                    }
                }
            }
            let code: String = code.into_iter().collect();
            let line = random(code.lines().count() + 1);
            let col = random(60);
            suggest(&code, &[], line, col);
            hover(&code, line, col);
            colors(&code);
            is_unfinished(&code);
            in_look(&code, line, col);
            let parsed = parse(&code);
            if parsed.errors.is_empty() {
                let mut out = std::io::sink();
                let mut it = Interp::new(&mut out, Arc::new(Db::memory()));
                it.declarations_only = true;
                // Errors are fine here. Crashing isn't.
                let _ = it
                    .run_file("app.rebecca", &parsed.program)
                    .and_then(|()| it.finish_setup());
            }
            let neat = tidy(&code);
            let squeezed = |s: &str| s.split_whitespace().collect::<String>();
            assert_eq!(squeezed(&neat), squeezed(&code), "tidying changed the code");
            assert_eq!(tidy(&neat), neat, "tidying twice is different");
        }
    }
}
