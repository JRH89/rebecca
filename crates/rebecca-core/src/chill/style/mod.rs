//! Rebecca's styling language. `style card { padding: 20, hover { lift: 4 } }` in any `.rebecca`
//! file, compiled to a stylesheet when the app loads.
//!
//! There's one rule to remember: **the last style wins**. Styles for an element come first, then
//! named styles, each in the order they were written. Every selector has zero specificity, so
//! there's nothing to fight.

mod base;
pub mod color;
pub mod props;
pub mod theme;

use self::color::Paint;
use self::props::{Cx, Out};
use self::theme::{Mode, Theme};
use super::ast::{AnimationDef, StyleBody, StyleDef, StyleProp, StyleValue};
use super::interp::{closest, distance};
use super::parser::Diagnostic;
use crate::span::Span;

pub use self::base::BASE;

/// A mistake in a style, before it's known which file it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub message: String,
    pub hint: Option<String>,
    pub span: Span,
}

impl From<Problem> for Diagnostic {
    fn from(p: Problem) -> Self {
        Diagnostic {
            message: p.message,
            hint: p.hint,
            span: p.span,
        }
    }
}

fn problem(span: Span, message: impl Into<String>, hint: Option<String>) -> Problem {
    Problem {
        message: message.into(),
        hint,
        span,
    }
}

/// Elements that can be styled, and where they are on the page. The second selector is used when
/// the element is styled everywhere, to leave the top bar and footer alone.
pub const ELEMENTS: &[(&str, &str, &str)] = &[
    ("page", "body", "body"),
    ("content", "main", "main"),
    ("bar", "nav.top", "nav.top"),
    ("brand", ".brand", ".brand"),
    ("footer", "footer", "footer"),
    ("heading", "h1", "main h1"),
    ("subheading", "h2", "main h2"),
    ("text", ".text", ".text"),
    ("muted", "p.muted:not(.small)", "main p.muted:not(.small)"),
    ("small", "p.small", "main p.small"),
    ("strong", "strong", "main strong"),
    ("code", "pre", "main pre"),
    ("quote", "blockquote", "main blockquote"),
    ("card", ".card", ".card"),
    ("grid", ".grid", ".grid"),
    ("columns", ".columns", ".columns"),
    ("row", ".row", ".row"),
    ("stack", ".stack", ".stack"),
    ("box", ".box", ".box"),
    ("list", ".list", ".list"),
    ("item", "li", "main li"),
    ("badge", ".badge", ".badge"),
    ("empty", ".empty", ".empty"),
    ("divider", "hr", "main hr"),
    ("section", ".section", ".section"),
    ("hero", ".hero", ".hero"),
    ("alert", ".alert", ".alert"),
    ("stat", ".stat", ".stat"),
    ("progress", ".progress-track", ".progress-track"),
    ("chart", ".chart", ".chart"),
    ("markdown", ".markdown", ".markdown"),
    ("avatar", ".avatar", ".avatar"),
    ("link", "a:not(.btn)", "main a:not(.btn)"),
    ("button", ".btn", ".btn"),
    ("submit", "button.btn", "button.btn"),
    ("image", "img", "main img"),
    ("table", ".table-wrap", ".table-wrap"),
    ("form", ".form", ".form"),
    ("field", ".field", ".field"),
    (
        "input",
        ":is(.field input,.field textarea,.field select)",
        ":is(.field input,.field textarea,.field select)",
    ),
    ("details", ".details", ".details"),
    ("popup", ".popup", ".popup"),
];

/// Looks that come with Rebecca: `button.ghost`, `row.between`, `card.center`.
pub const LOOKS: &[(&str, &str)] = &[
    ("ghost", "an outlined button"),
    ("danger", "red, for things you can't undo"),
    ("success", "green, for good news"),
    ("warning", "yellow, for careful"),
    ("soft", "a gentle tint of the main color"),
    ("solid", "filled with the main color"),
    ("glass", "frosted, see-through"),
    ("plain", "no box: just what's inside"),
    ("small", "smaller"),
    ("big", "bigger"),
    ("wide", "stretches past the page edges"),
    ("full", "as wide as it can be"),
    ("center", "everything in the middle"),
    ("between", "spread out, first left and last right"),
    ("end", "pushed to the right"),
    ("tight", "less space between things"),
    ("roomy", "more space between things"),
];

/// States and screen sizes that can be a block inside a style.
pub const STATES: &[(&str, &str)] = &[
    ("hover", "while the mouse is over it"),
    (
        "focus",
        "while it's selected with the keyboard or being typed in",
    ),
    ("pressed", "while it's being clicked"),
    ("disabled", "when it can't be used"),
    ("open", "while details are open"),
    ("first", "when it's the first one"),
    ("last", "when it's the last one"),
    ("odd", "the 1st, 3rd, 5th..."),
    ("even", "the 2nd, 4th, 6th..."),
    ("tablet", "screens up to 1024 wide"),
    ("phone", "screens up to 640 wide"),
    ("desktop", "screens over 1024 wide"),
    ("dark", "when the screen is in dark mode"),
    ("light", "when the screen is in light mode"),
    ("print", "on paper"),
];

fn selector(name: &str) -> Option<(&'static str, &'static str)> {
    let name = match name {
        "h1" | "title" => "heading",
        "h2" => "subheading",
        "nav" | "navbar" => "bar",
        "body" => "page",
        n => n,
    };
    ELEMENTS
        .iter()
        .find(|(n, _, _)| *n == name)
        .map(|(_, inner, outer)| (*inner, *outer))
}

/// The CSS class for a named style. The app's own names get a prefix, so they can't collide with
/// the ones Rebecca uses.
pub fn class_for(name: &str) -> String {
    if LOOKS.iter().any(|(n, _)| *n == name) {
        name.to_string()
    } else {
        format!("s-{name}")
    }
}

/// `card.fancy.wide` as a selector, on its own or inside another element.
fn target(path: &[String], inside: bool) -> String {
    let (mut out, rest) = match selector(&path[0]) {
        Some((inner, outer)) => (if inside { inner } else { outer }.to_string(), &path[1..]),
        None => (String::new(), path),
    };
    for name in rest {
        out.push('.');
        out.push_str(&class_for(name));
    }
    out
}

/// Where a rule applies: any of these selectors, when all of these conditions hold.
#[derive(Clone)]
struct Place {
    selectors: Vec<String>,
    media: Vec<&'static str>,
}

const SMOOTH: &str = "color .18s,background-color .18s,border-color .18s,box-shadow .18s,opacity .18s,filter .18s,translate .18s,scale .18s,rotate .18s";

struct Sheet<'a> {
    theme: &'a Theme,
    animations: Vec<&'a str>,
    out: String,
}

type P<T> = Result<T, Problem>;

impl Sheet<'_> {
    fn rule(&mut self, place: &Place, decls: &str) {
        if decls.is_empty() {
            return;
        }
        let rule = format!(":where({}){{{decls}}}", place.selectors.join(","));
        if place.media.is_empty() {
            self.out.push_str(&rule);
        } else {
            self.out
                .push_str(&format!("@media {}{{{rule}}}", place.media.join(" and ")));
        }
    }

    fn block(&mut self, place: &Place, body: &StyleBody) -> P<()> {
        let cx = Cx {
            theme: Some(self.theme),
        };
        let mut out = Out::default();
        for p in &body.props {
            props::compile(p, &cx, &mut out)?;
        }
        for part in body.parts.iter().filter(|p| p.name == ["css"]) {
            for p in &part.body.props {
                props::raw(p, &cx, &mut out)?;
            }
        }
        for (name, span) in &out.animations {
            self.check_animation(name, *span)?;
        }
        let changes = body
            .parts
            .iter()
            .any(|p| matches!(p.name[0].as_str(), "hover" | "focus" | "pressed" | "open"));
        if changes && !out.has_smooth {
            out.decls.push(("transition".into(), SMOOTH.into()));
        }
        let mut decls = join(&out);
        let mut dark = None;
        if let (Some(bg), false) = (&out.background, out.has_color) {
            let (ink, dark_ink) = props::ink_on(bg);
            if let Some(ink) = ink {
                decls = format!("{ink};{decls}");
            }
            dark = dark_ink;
        }
        self.rule(place, &decls);
        if let (Some(ink), Mode::Auto) = (dark, self.theme.mode) {
            let mut place = place.clone();
            place.media.push("(prefers-color-scheme:dark)");
            self.rule(&place, &ink);
        }
        // Things inside first, then states, then screen sizes, so the more particular one wins.
        let rank = |name: &str| match STATES.iter().position(|(n, _)| *n == name) {
            None => 0,
            Some(i) => {
                // hover, focus and pressed come after first/last/odd/even.
                if (5..=8).contains(&i) {
                    1
                } else {
                    i + 2
                }
            }
        };
        let mut parts: Vec<_> = body.parts.iter().filter(|p| p.name != ["css"]).collect();
        parts.sort_by_key(|p| rank(&p.name[0]));
        for part in parts {
            if let Some(place) = self.inner(place, &part.name) {
                self.block(&place, &part.body)?;
            }
        }
        Ok(())
    }

    /// Where a nested block applies, or `None` if it never does (`dark` in an always-light theme).
    fn inner(&self, place: &Place, name: &[String]) -> Option<Place> {
        let mut place = place.clone();
        let state = |place: &mut Place, css: &str| {
            place.selectors.iter_mut().for_each(|s| s.push_str(css));
        };
        match name[0].as_str() {
            "hover" => {
                // Phones keep `:hover` on after a tap, which looks stuck.
                place.media.push("(hover:hover)");
                state(&mut place, ":hover");
            }
            "focus" => state(&mut place, ":is(:focus-visible,:focus-within)"),
            "pressed" => state(&mut place, ":active"),
            "disabled" => state(&mut place, ":disabled"),
            "open" => state(&mut place, ":is([open],:popover-open)"),
            "first" => state(&mut place, ":first-child"),
            "last" => state(&mut place, ":last-child"),
            "odd" => state(&mut place, ":nth-child(odd)"),
            "even" => state(&mut place, ":nth-child(even)"),
            "tablet" => place.media.push("(max-width:1024px)"),
            "phone" => place.media.push("(max-width:640px)"),
            "desktop" => place.media.push("(min-width:1025px)"),
            "print" => place.media.push("print"),
            mode @ ("dark" | "light") => match (self.theme.mode, mode) {
                (Mode::Auto, "dark") => place.media.push("(prefers-color-scheme:dark)"),
                (Mode::Auto, _) => place.media.push("(prefers-color-scheme:light)"),
                (Mode::Dark, "dark") | (Mode::Light, "light") => {}
                _ => return None,
            },
            _ => {
                let inside = target(name, true);
                state(&mut place, &format!(" {inside}"));
            }
        }
        Some(place)
    }

    fn check_animation(&self, name: &str, span: Span) -> P<()> {
        let built_in = props::ANIMATIONS.iter().map(|a| a.0);
        if built_in.clone().any(|n| n == name) || self.animations.contains(&name) {
            return Ok(());
        }
        let all = built_in.chain(self.animations.iter().copied());
        let hint = match closest(name, all.clone()) {
            Some(c) => format!("Did you mean `{c}`?"),
            None => format!(
                "Try {}, or make your own with `animation {name} {{ ... }}`.",
                all.collect::<Vec<_>>().join(", ")
            ),
        };
        Err(problem(
            span,
            format!("There's no animation called `{name}`."),
            Some(hint),
        ))
    }
}

fn join(out: &Out) -> String {
    out.decls
        .iter()
        .map(|(k, v)| format!("{k}:{v}"))
        .collect::<Vec<_>>()
        .join(";")
}

/// A style, theme or animation, with the index of the file it came from.
pub type Sourced<T> = (usize, T);

/// Turn the app's styles into CSS. Errors carry the index of the file they're in.
pub fn compile(
    theme: &Theme,
    animations: &[Sourced<AnimationDef>],
    styles: &[Sourced<StyleDef>],
) -> Result<String, Sourced<Problem>> {
    let mut sheet = Sheet {
        theme,
        animations: animations.iter().map(|(_, a)| a.name.as_str()).collect(),
        out: String::new(),
    };
    for (file, a) in animations {
        let mut frames = String::new();
        for (at, body) in &a.frames {
            let mut out = Out::default();
            for p in &body.props {
                props::compile(p, &Cx { theme: Some(theme) }, &mut out).map_err(|e| (*file, e))?;
            }
            frames.push_str(&format!("{at}%{{{}}}", join(&out)));
        }
        sheet
            .out
            .push_str(&format!("@keyframes rb-{}{{{frames}}}", a.name));
    }
    // Elements first, so a named style always wins over the element it's used on.
    let is_element = |path: &[String]| path.len() == 1 && selector(&path[0]).is_some();
    for elements in [true, false] {
        for (file, s) in styles {
            let selectors: Vec<String> = s
                .targets
                .iter()
                .filter(|t| is_element(t) == elements)
                .map(|t| target(t, false))
                .collect();
            if selectors.is_empty() {
                continue;
            }
            let place = Place {
                selectors,
                media: vec![],
            };
            sheet.block(&place, &s.body).map_err(|e| (*file, e))?;
        }
    }
    Ok(sheet.out)
}

/// `card(padding: 20, background: "pink")`: styles for one element, for its `style` attribute.
pub fn inline(props: &[StyleProp], theme: &Theme) -> Result<String, Problem> {
    let mut out = Out::default();
    for p in props {
        props::compile(p, &Cx { theme: Some(theme) }, &mut out)?;
    }
    let css = join(&out);
    let ink = match (&out.background, out.has_color) {
        (Some(bg), false) => inline_ink(bg),
        _ => None,
    };
    Ok(match ink {
        Some(ink) => format!("{ink};{css}"),
        None => css,
    })
}

fn inline_ink(bg: &Paint) -> Option<String> {
    match props::ink_on(bg) {
        (Some(ink), None) => Some(ink),
        // A `style` attribute can't tell light from dark, but the theme's own variable can.
        (Some(_), Some(_)) if bg.css == "var(--accent)" => {
            Some("color:var(--on-accent);--ink:var(--on-accent)".into())
        }
        (light, _) => light,
    }
}

/// Every name the app's styles define, so `card.fncy` can be caught.
pub fn names(styles: &[Sourced<StyleDef>]) -> Vec<String> {
    fn add(path: &[String], out: &mut Vec<String>) {
        let skip =
            usize::from(selector(&path[0]).is_some() || STATES.iter().any(|(n, _)| *n == path[0]));
        out.extend(path[skip..].iter().cloned());
    }
    fn walk(body: &StyleBody, out: &mut Vec<String>) {
        for p in &body.parts {
            add(&p.name, out);
            walk(&p.body, out);
        }
    }
    let mut out = Vec::new();
    for (_, s) in styles {
        s.targets.iter().for_each(|t| add(t, &mut out));
        walk(&s.body, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

/// What can be checked while typing, before the theme and variables are known.
pub fn check(body: &StyleBody) -> Vec<Diagnostic> {
    let mut found = Vec::new();
    let cx = Cx { theme: None };
    for p in &body.props {
        let mut out = Out::default();
        if p.values.iter().any(has_code) {
            // The name can still be checked.
            if props::find(&p.name).is_some() {
                continue;
            }
        }
        found.extend(props::compile(p, &cx, &mut out).err().map(Diagnostic::from));
    }
    for part in &body.parts {
        if part.name == ["css"] {
            continue;
        }
        let name = part.name[0].as_str();
        let known = selector(name).is_some() || STATES.iter().any(|(n, _)| *n == name);
        if !known {
            // Any other name is one of the app's own, so only flag what's nearly a state.
            let near = closest(name, STATES.iter().map(|(n, _)| *n))
                .filter(|n| distance(name, n) == 1 || name.len() >= 5)
                .or_else(|| (name == "active").then_some("pressed"))
                .or_else(|| (name == "mobile").then_some("phone"));
            if let Some(near) = near {
                found.push(Diagnostic {
                    message: format!("`{name}` isn't a state or an element."),
                    hint: Some(format!("Did you mean `{near}`?")),
                    span: part.span,
                });
            }
        }
        found.extend(check(&part.body));
    }
    found
}

fn has_code(v: &StyleValue) -> bool {
    match v {
        StyleValue::Expr(_) => true,
        StyleValue::Call(_, args, _) => args.iter().flatten().any(has_code),
        _ => false,
    }
}

/// The whole stylesheet for a page: the theme's variables, the built-in look, then the app's.
pub fn stylesheet(theme: &Theme, app: &str) -> String {
    format!("{}{BASE}{app}", theme.css())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chill::ast::Stmt;
    use crate::chill::parser::parse;

    fn css(src: &str) -> String {
        try_css(src).unwrap_or_else(|e| panic!("{e:?}"))
    }

    fn try_css(src: &str) -> Result<String, Problem> {
        let parsed = parse(src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let (mut theme, mut styles, mut animations) = (Theme::default(), vec![], vec![]);
        for s in parsed.program {
            match s {
                Stmt::Theme(t) => theme.apply(&t.body)?,
                Stmt::Style(s) => styles.push((0, s)),
                Stmt::Animation(a) => animations.push((0, a)),
                _ => {}
            }
        }
        compile(&theme, &animations, &styles).map_err(|(_, e)| e)
    }

    #[test]
    fn plain_properties() {
        assert_eq!(
            css("style card { padding: 10 20, radius: round, bold }"),
            ":where(.card){padding:10px 20px;border-radius:999px;font-weight:700}"
        );
        assert_eq!(
            css("style fancy { width: 50%, border: 2 dashed #abc }"),
            ":where(.s-fancy){width:50%;border:2px dashed #aabbcc}"
        );
    }

    #[test]
    fn named_styles_come_after_elements() {
        let out = css("style card.hot { bold }\nstyle card { italic }");
        assert!(out.find("italic").unwrap() < out.find("font-weight").unwrap());
        assert!(out.contains(":where(.card.s-hot)"));
        assert!(css("style button.ghost { bold }").contains(":where(.btn.ghost)"));
    }

    #[test]
    fn nested_blocks() {
        let out = css(
            "style card {\n  phone { padding: 4 }\n  hover { lift: 2 }\n  heading { italic }\n}",
        );
        assert!(out.contains(":where(.card h1){font-style:italic}"), "{out}");
        assert!(out.contains("@media (hover:hover){:where(.card:hover){translate:0 -2px}}"));
        assert!(out.contains("@media (max-width:640px){:where(.card){padding:4px}}"));
        assert!(out.starts_with(":where(.card){transition:"), "{out}");
        assert!(out.find("hover").unwrap() < out.find("max-width").unwrap());
    }

    #[test]
    fn text_stays_readable_on_any_background() {
        assert!(css("style card { background: purple }").contains("color:#ffffff"));
        assert!(css("style card { background: yellow }").contains("color:#1c1b22"));
        assert!(css("style card { background: gradient(navy, black) }").contains("color:#ffffff"));
        let chosen = css("style card { background: purple, color: pink }");
        assert!(
            !chosen.contains("#ffffff"),
            "a chosen color is left alone: {chosen}"
        );
        let flips =
            css("theme { color: navy, dark { color: yellow } }\nstyle card { background: accent }");
        assert!(flips.contains("prefers-color-scheme:dark"), "{flips}");
    }

    #[test]
    fn dark_blocks_follow_the_theme_mode() {
        let style = "style card { dark { bold } }";
        assert!(css(style).contains("prefers-color-scheme:dark"));
        assert_eq!(css(&format!("theme {{ mode: light }}\n{style}")), "");
        assert_eq!(
            css(&format!("theme {{ mode: dark }}\n{style}")),
            ":where(.card){font-weight:700}"
        );
    }

    #[test]
    fn animations() {
        let out = css("animation hop { from { move: 0 0 } 50% { move: 0 -9 } }\nstyle card { animate: hop 2s loop }");
        assert!(
            out.contains("@keyframes rb-hop{0%{translate:0 0}50%{translate:0 -9px}}"),
            "{out}"
        );
        assert!(out.contains("animation:rb-hop 2s ease both infinite"));
        let e = try_css("style card { animate: fade_inn }").unwrap_err();
        assert_eq!(e.hint.as_deref(), Some("Did you mean `fade_in`?"));
    }

    #[test]
    fn colors_from_the_theme_and_typos() {
        let out = css("theme { colors { brand: #ff0066 } }\nstyle card { border: 1 brand.soft }");
        assert!(out.contains("color-mix(in srgb,var(--c-brand) 14%,transparent)"));
        let e = try_css("style card { color: purpel }").unwrap_err();
        assert_eq!(e.hint.as_deref(), Some("Did you mean `purple`?"));
    }

    #[test]
    fn nothing_can_escape_the_stylesheet() {
        for bad in ["</style>", "red;}", "url(x)", "a/*b", "\\\\3c"] {
            let src = format!("style card {{ css {{ content: \"{bad}\" }} }}");
            assert!(try_css(&src).is_err(), "{bad}");
        }
        assert!(!parse("style card { font: \"x</style>\" }")
            .errors
            .is_empty());
        assert!(
            !parse("style card { background: image(\"javascript:alert(1)\") }")
                .errors
                .is_empty()
        );
        assert!(css("style box { background: image(\"/a)}<b.png\") }").contains("/a%29%7D%3Cb.png"));
    }

    #[test]
    fn every_property_example_works() {
        for (_, props) in props::GROUPS {
            for p in *props {
                for example in p.example.split(" · ") {
                    let line = if example.is_empty() {
                        p.name.to_string()
                    } else {
                        format!("{}: {example}", p.name)
                    };
                    css(&format!("style card {{ {line} }}"));
                }
            }
        }
    }
}
