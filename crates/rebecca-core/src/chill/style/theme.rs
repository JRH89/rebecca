//! `theme { ... }`: a handful of choices that the whole app's look is worked out from.
//!
//! Setting only `background` is enough: text, cards, lines and muted text are derived from it, for
//! light and dark screens separately, so a theme can't end up unreadable.

use super::super::chart::MAX_SERIES;
use super::color::{named, Paint, Rgb, BLACK, WHITE};
use super::props;
use super::{problem, Problem};
use crate::chill::ast::{StyleBody, StyleProp, StyleValue};
use crate::chill::interp::closest;
use crate::chill::parser::Diagnostic;

/// A ready-made theme, written in Rebecca like any other.
pub struct Preset {
    pub name: &'static str,
    pub about: &'static str,
    pub source: &'static str,
}

pub const PRESETS: &[Preset] = &[
    Preset {
        name: "plain",
        about: "clean and quiet, the one you get without a theme",
        source: "color: purple",
    },
    Preset {
        name: "paper",
        about: "warm, bookish and serif",
        source: "color: #a8481f, background: #faf6ee, surface: #fffdf8, font: serif, radius: 4, shadow: none\ndark { background: #1c1814, color: #e58a5c }",
    },
    Preset {
        name: "midnight",
        about: "deep blue, always dark",
        source: "mode: dark, color: #8b9cff, background: #0b0d17, radius: 14",
    },
    Preset {
        name: "candy",
        about: "pink, round and cheerful",
        source: "color: #db2777, background: #fff1f7, font: rounded, radius: 24, border: 2\ndark { background: #1f0f18, color: #f472b6 }",
    },
    Preset {
        name: "terminal",
        about: "green on black, monospaced",
        source: "mode: dark, color: #4ade80, background: #07110b, text: #c8f7d6, font: mono, radius: 2, shadow: none",
    },
    Preset {
        name: "forest",
        about: "mossy greens",
        source: "color: #2f7d4f, background: #f3f6ef\ndark { background: #101711, color: #6fcf97 }",
    },
    Preset {
        name: "sunset",
        about: "warm orange glow",
        source: "color: #d9481c, background: #fff6ee, radius: 18\ndark { background: #1b110d, color: #ff8a5c }",
    },
    Preset {
        name: "seaside",
        about: "cool blue-greens",
        source: "color: ocean, background: #eff7f9, radius: 16\ndark { background: #0a1519, color: #4cc3de }",
    },
    Preset {
        name: "mono",
        about: "black and white, square corners",
        source: "color: black, background: white, radius: 0, shadow: none\ndark { color: white, background: black }",
    },
    Preset {
        name: "neon",
        about: "dark with glowing edges",
        source: "mode: dark, color: #e879f9, background: #0a0612, shadow: glow, radius: 12",
    },
];

pub fn preset(name: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.name == name)
}

/// Theme colors, usable by name in any style.
pub const COLORS: &[(&str, &str, &str)] = &[
    (
        "color",
        "accent",
        "the main color: buttons, links, highlights",
    ),
    ("background", "bg", "behind everything"),
    ("surface", "card", "cards, tables and the top bar"),
    ("text", "ink", "ordinary text"),
    ("muted", "muted", "quiet text"),
    ("line", "line", "borders and dividers"),
    ("success", "success", "good news"),
    ("danger", "danger", "bad news"),
    ("warning", "warning", "careful"),
];

/// Everything else a theme can set.
pub const KNOBS: &[(&str, &str, &str)] = &[
    (
        "mode",
        "auto, light or dark",
        "follow the visitor's screen, or always one of them",
    ),
    (
        "font",
        "sans, serif, mono, rounded or \"A Name\"",
        "for all text",
    ),
    ("heading_font", "same as font", "for headings"),
    (
        "text_size",
        "a number, 16 if you don't say",
        "everything scales with it",
    ),
    (
        "radius",
        "a number, 14 if you don't say",
        "how round corners are",
    ),
    (
        "space",
        "compact, normal, roomy or a number like 1.2",
        "breathing room",
    ),
    (
        "width",
        "a number, 1040 if you don't say",
        "how wide pages get",
    ),
    (
        "border",
        "a number, 1 if you don't say",
        "how thick lines are",
    ),
    ("shadow", "none, soft, medium, big or glow", "under cards"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Auto,
    Light,
    Dark,
}

/// The colors of one mode, in the order of `COLORS`.
type Colors = [Rgb; 9];
type Chosen = [Option<Rgb>; 9];

#[derive(Debug, Clone)]
pub struct Theme {
    pub mode: Mode,
    light: Chosen,
    dark: Chosen,
    custom: Vec<(String, Rgb, Option<Rgb>)>,
    knobs: Vec<(&'static str, String)>,
}

fn at(name: &str) -> Option<usize> {
    let name = match name {
        "accent" => "color",
        "card" => "surface",
        n => n,
    };
    COLORS.iter().position(|(n, _, _)| *n == name)
}

fn hex(s: &str) -> Rgb {
    Rgb::hex(s).unwrap_or(BLACK)
}

/// Colors for charts with several lines or bars. Neighbors stay apart for color-blind readers too,
/// which depends on this exact order.
const SERIES_ON_LIGHT: [&str; MAX_SERIES] = [
    "#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17",
];
const SERIES_ON_DARK: [&str; MAX_SERIES] = [
    "#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23",
];

/// Fill in every color that wasn't chosen, starting from the background.
fn derive(chosen: &Chosen, dark: bool) -> Colors {
    let plain = chosen[1].is_none();
    let bg = chosen[1].unwrap_or(hex(if dark { "#121117" } else { "#f7f7fa" }));
    let on_dark = bg.is_dark();
    let default = |light: &str, dark: &str, derived: Rgb| match (plain, on_dark) {
        (true, true) => hex(dark),
        (true, false) => hex(light),
        _ => derived,
    };
    let text = chosen[3].unwrap_or(if on_dark {
        hex("#ecebf2")
    } else {
        hex("#1c1b22")
    });
    let surface = chosen[2].unwrap_or(default(
        "#ffffff",
        "#1b1a22",
        bg.mix(WHITE, if on_dark { 0.055 } else { 0.75 }),
    ));
    let muted = chosen[4]
        .unwrap_or(default("#6b6878", "#a19dae", text.mix(bg, 0.36)))
        .readable_on(surface);
    let line = chosen[5].unwrap_or(default("#e5e4ec", "#2c2a36", bg.mix(text, 0.13)));
    let tone = |i: usize, light: &str, dark: &str| {
        chosen[i].unwrap_or(hex(if on_dark { dark } else { light }))
    };
    [
        chosen[0].unwrap_or(hex("#7c3aed")),
        bg,
        surface,
        text,
        muted,
        line,
        tone(6, "#18794e", "#4ade80"),
        tone(7, "#d6334a", "#fb7185"),
        tone(8, "#a16207", "#fbbf24"),
    ]
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            mode: Mode::Auto,
            light: [None; 9],
            dark: [None; 9],
            custom: Vec::new(),
            knobs: Vec::new(),
        }
    }
}

impl Theme {
    pub fn with_accent(accent: &str) -> Theme {
        let mut t = Theme::default();
        t.light[0] = Rgb::hex(accent);
        t
    }

    pub fn apply_preset(&mut self, name: &str) {
        let Some(p) = preset(name) else { return };
        let parsed = crate::chill::parser::parse(&format!("theme {{\n{}\n}}", p.source));
        if let Some(crate::chill::ast::Stmt::Theme(t)) = parsed.program.first() {
            let keep = std::mem::take(&mut self.custom);
            *self = Theme {
                custom: keep,
                ..Theme::default()
            };
            // Presets are part of Rebecca, and a test keeps them valid.
            let _ = self.apply(&t.body);
        }
    }

    pub fn apply(&mut self, body: &StyleBody) -> Result<(), Problem> {
        // Custom colors first, so the rest can use them.
        for part in body.parts.iter().filter(|p| p.name[0] == "colors") {
            for p in &part.body.props {
                let c = self.color_of(p)?;
                self.custom.retain(|(n, _, _)| *n != p.name);
                self.custom.push((p.name.clone(), c, None));
            }
        }
        for p in &body.props {
            self.set(p, false)?;
        }
        for part in &body.parts {
            match part.name[0].as_str() {
                "colors" => {}
                "dark" => {
                    for p in &part.body.props {
                        self.set(p, true)?;
                    }
                }
                other => return Err(unknown_part(other, part.span)),
            }
        }
        Ok(())
    }

    fn color_of(&self, p: &StyleProp) -> Result<Rgb, Problem> {
        let cx = props::Cx { theme: Some(self) };
        let [value] = p.values.as_slice() else {
            return Err(problem(
                p.span,
                format!("`{}` needs one color.", p.name),
                Some("Like `purple`, `#ff3366` or `blue.light`.".into()),
            ));
        };
        Ok(props::paint(value, &cx)?.light)
    }

    fn set(&mut self, p: &StyleProp, dark: bool) -> Result<(), Problem> {
        if let Some(i) = at(&p.name) {
            let c = Some(self.color_of(p)?);
            if dark {
                self.dark[i] = c;
            } else {
                self.light[i] = c;
            }
            return Ok(());
        }
        if dark {
            if self.custom.iter().any(|(n, _, _)| *n == p.name) {
                let c = self.color_of(p)?;
                for slot in self.custom.iter_mut().filter(|(n, _, _)| *n == p.name) {
                    slot.2 = Some(c);
                }
                return Ok(());
            }
            return Err(unknown_name(p));
        }
        let Some((name, _, _)) = KNOBS.iter().find(|(n, _, _)| *n == p.name) else {
            return Err(unknown_name(p));
        };
        if *name == "mode" {
            self.mode = match p.values.as_slice() {
                [StyleValue::Word(w, _)] if w == "dark" => Mode::Dark,
                [StyleValue::Word(w, _)] if w == "light" => Mode::Light,
                [StyleValue::Word(w, _)] if w == "auto" => Mode::Auto,
                _ => return Err(problem(p.span, "`mode` is auto, light or dark.", None)),
            };
            return Ok(());
        }
        let css = knob(name, p, &props::Cx { theme: Some(self) })?;
        self.knobs.retain(|(n, _)| n != name);
        self.knobs.push((name, css));
        Ok(())
    }

    fn colors(&self) -> (Colors, Colors) {
        let light = derive(&self.light, false);
        // A dark background of its own starts fresh. Otherwise dark screens reuse what was chosen.
        let mut chosen = self.dark;
        let same_background = self.dark[1].is_none() && self.light[1].is_some();
        if same_background || self.mode == Mode::Dark {
            for (d, l) in chosen.iter_mut().zip(self.light) {
                *d = d.or(l);
            }
        }
        for i in [0, 6, 7, 8] {
            chosen[i] = chosen[i].or(self.light[i]);
        }
        let dark = derive(&chosen, true);
        match self.mode {
            Mode::Auto => (light, dark),
            Mode::Light => (light, light),
            Mode::Dark => (dark, dark),
        }
    }

    pub fn accent(&self) -> Rgb {
        self.colors().0[0]
    }

    /// Look up `accent`, `purple`, `brand.light` and so on.
    pub fn paint(&self, name: &str) -> Option<Paint> {
        let mut words = name.split('.');
        let base = words.next()?;
        let mut paint = if base == "clear" || base == "transparent" {
            Paint {
                css: "transparent".into(),
                ..Paint::fixed(WHITE.fade(0.0))
            }
        } else if let Some((n, light, dark)) = self.custom.iter().find(|(n, _, _)| n == base) {
            Paint {
                css: format!("var(--c-{n})"),
                light: *light,
                dark: dark.unwrap_or(*light),
            }
        } else if let Some(i) = at(base) {
            let (light, dark) = self.colors();
            Paint {
                css: format!("var(--{})", COLORS[i].1),
                light: light[i],
                dark: dark[i],
            }
        } else {
            Paint::fixed(named(base)?)
        };
        for shade in words {
            paint = paint.shade(shade)?;
        }
        Some(paint)
    }

    pub fn color_names(&self) -> Vec<String> {
        self.custom
            .iter()
            .map(|(n, _, _)| n.clone())
            .chain(COLORS.iter().map(|(n, _, _)| n.to_string()))
            .chain(["accent".into(), "clear".into()])
            .chain(super::color::PALETTE.iter().map(|(n, _)| n.to_string()))
            .collect()
    }

    /// The CSS variables that the built-in stylesheet and every style read from.
    pub fn css(&self) -> String {
        let (light, dark) = self.colors();
        let custom = |dark: bool| -> String {
            self.custom
                .iter()
                .map(|(n, l, d)| {
                    let c = if dark { d.unwrap_or(*l) } else { *l };
                    format!("--c-{n}:{};", c.css())
                })
                .collect()
        };
        let knobs: String = self
            .knobs
            .iter()
            .map(|(n, v)| format!("--{}:{v};", n.replace('_', "-")))
            .collect();
        let scheme = match self.mode {
            Mode::Auto => "light dark",
            _ if light[1].is_dark() => "dark",
            _ => "light",
        };
        let mut out = format!(
            ":root{{color-scheme:{scheme};{}{}{knobs}}}",
            vars(&light),
            custom(false)
        );
        if self.mode == Mode::Auto {
            out.push_str(&format!(
                "@media (prefers-color-scheme:dark){{:root{{{}{}}}}}",
                vars(&dark),
                custom(true)
            ));
        }
        out
    }
}

fn vars(c: &Colors) -> String {
    let mut out: String = COLORS
        .iter()
        .zip(c)
        .map(|((_, var, _), c)| format!("--{var}:{};", c.css()))
        .collect();
    let (accent, bg, surface) = (c[0], c[1], c[2]);
    // Text in the main color has to work on both the page and a card.
    let readable = accent.readable_on(surface);
    let accent_text = if readable.contrast(bg) >= 4.5 {
        readable
    } else {
        accent.readable_on(bg)
    };
    out.push_str(&format!(
        "--on-accent:{};--accent-text:{};",
        accent.ink().css(),
        accent_text.css()
    ));
    for (name, tone) in [
        ("accent", accent),
        ("success", c[6]),
        ("danger", c[7]),
        ("warning", c[8]),
    ] {
        let soft = surface.mix(tone, 0.13);
        out.push_str(&format!(
            "--{name}-soft:{};--{name}-ink:{};",
            soft.css(),
            tone.readable_on(soft).css()
        ));
    }
    out.push_str(&format!("--on-danger:{};", c[7].ink().css()));
    let series = if surface.is_dark() {
        SERIES_ON_DARK
    } else {
        SERIES_ON_LIGHT
    };
    for (i, color) in series.iter().enumerate() {
        out.push_str(&format!("--c{}:{color};", i + 1));
    }
    out
}

fn knob(name: &str, p: &StyleProp, cx: &props::Cx) -> Result<String, Problem> {
    let bad = |hint: &str| {
        Err(problem(
            p.span,
            format!("`{name}` can't be that."),
            Some(format!("Try {hint}.")),
        ))
    };
    let help = KNOBS.iter().find(|k| k.0 == name).map_or("", |k| k.1);
    let as_prop = |prop: &str| -> Result<String, Problem> {
        let mut out = props::Out::default();
        let renamed = StyleProp {
            name: prop.into(),
            ..p.clone()
        };
        props::compile(&renamed, cx, &mut out)?;
        Ok(out.decls.pop().map(|(_, v)| v).unwrap_or_default())
    };
    match (name, p.values.as_slice()) {
        ("font" | "heading_font", _) => as_prop("font"),
        ("shadow", _) => as_prop("shadow"),
        ("radius", [_]) => as_prop("radius"),
        ("width", [_]) => as_prop("width"),
        ("text_size", [StyleValue::Num(n, unit, _)])
            if unit.is_empty() && (8.0..=40.0).contains(n) =>
        {
            Ok(format!("{n}px"))
        }
        ("border", [StyleValue::Num(n, unit, _)])
            if unit.is_empty() && (0.0..=20.0).contains(n) =>
        {
            Ok(format!("{n}px"))
        }
        ("space", [StyleValue::Num(n, unit, _)]) if unit.is_empty() && (0.2..=4.0).contains(n) => {
            Ok(n.to_string())
        }
        ("space", [StyleValue::Word(w, _)]) => match w.as_str() {
            "compact" => Ok("0.7".into()),
            "normal" => Ok("1".into()),
            "roomy" => Ok("1.4".into()),
            _ => bad(help),
        },
        _ => bad(help),
    }
}

fn unknown_name(p: &StyleProp) -> Problem {
    let names = COLORS
        .iter()
        .chain(KNOBS)
        .map(|(n, _, _)| *n)
        .chain(["accent"]);
    let hint = match closest(&p.name, names) {
        Some(c) => format!("Did you mean `{c}`?"),
        None => format!(
            "For your own color names, use `colors {{ {}: #ff3366 }}`.",
            p.name
        ),
    };
    problem(
        p.span,
        format!("A theme doesn't have `{}`.", p.name),
        Some(hint),
    )
}

fn unknown_part(name: &str, span: crate::span::Span) -> Problem {
    problem(
        span,
        format!("A theme doesn't have a `{name}` block."),
        Some("It can have `dark { ... }` and `colors { ... }`.".into()),
    )
}

/// What can be checked while typing, before other files and variables are known.
pub fn check(body: &StyleBody) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let cx = props::Cx { theme: None };
    let check_prop = |p: &StyleProp, dark: bool, out: &mut Vec<Diagnostic>| {
        if p.values.iter().any(|v| matches!(v, StyleValue::Expr(_))) {
            return;
        }
        let result = if at(&p.name).is_some() {
            match p.values.as_slice() {
                [v] => props::paint(v, &cx).map(|_| ()),
                _ => Err(problem(
                    p.span,
                    format!("`{}` needs one color.", p.name),
                    None,
                )),
            }
        } else if dark {
            Ok(()) // could be one of the app's own colors
        } else if p.name == "mode" {
            Theme::default().set(p, false)
        } else if KNOBS.iter().any(|(n, _, _)| *n == p.name) {
            knob(&p.name, p, &cx).map(|_| ())
        } else {
            Err(unknown_name(p))
        };
        out.extend(result.err().map(Diagnostic::from));
    };
    for p in &body.props {
        check_prop(p, false, &mut out);
    }
    for part in &body.parts {
        match part.name[0].as_str() {
            "dark" => part
                .body
                .props
                .iter()
                .for_each(|p| check_prop(p, true, &mut out)),
            "colors" => {
                for p in &part.body.props {
                    if let [v] = p.values.as_slice() {
                        if !matches!(v, StyleValue::Expr(_)) {
                            out.extend(props::paint(v, &cx).err().map(Diagnostic::from));
                        }
                    }
                }
            }
            other => out.push(unknown_part(other, part.span).into()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chill::ast::Stmt;
    use crate::chill::parser::parse;

    fn theme(src: &str) -> Theme {
        let parsed = parse(src);
        assert!(parsed.errors.is_empty(), "{src}: {:?}", parsed.errors);
        let Stmt::Theme(def) = &parsed.program[0] else {
            panic!()
        };
        let mut t = Theme::default();
        if let Some((name, _)) = &def.preset {
            t.apply_preset(name);
        }
        t.apply(&def.body).unwrap_or_else(|e| panic!("{e:?}"));
        t
    }

    #[test]
    fn every_preset_is_valid_and_readable() {
        for p in PRESETS {
            let t = theme(&format!("theme {{\n{}\n}}", p.source));
            for c in [t.colors().0, t.colors().1] {
                let [_, bg, surface, text, muted, ..] = c;
                assert!(text.contrast(bg) >= 7.0, "{} text", p.name);
                assert!(text.contrast(surface) >= 7.0, "{} text on cards", p.name);
                assert!(muted.contrast(surface) >= 4.5, "{} muted", p.name);
            }
        }
    }

    #[test]
    fn one_background_is_enough() {
        let t = theme("theme { background: #102030 }");
        let (light, dark) = t.colors();
        assert_eq!(light, dark, "a chosen background holds on dark screens too");
        assert!(light[3].contrast(light[1]) > 7.0);
    }

    #[test]
    fn dark_blocks_and_custom_colors() {
        let t = theme("theme \"paper\" {\n  colors { brand: #ff3366 }\n  color: brand\n  dark { background: black, brand: white }\n}");
        let css = t.css();
        assert!(css.contains("--accent:#ff3366;"), "{css}");
        assert!(css.contains("--c-brand:#ff3366;") && css.contains("--c-brand:#ffffff;"));
        assert_eq!(
            t.paint("brand.soft").unwrap().css,
            "color-mix(in srgb,var(--c-brand) 14%,transparent)"
        );
    }

    #[test]
    fn typos_are_errors() {
        let e = &parse("theme { backgroud: white }").errors[0];
        assert_eq!(e.hint.as_deref(), Some("Did you mean `background`?"));
        assert!(!parse("theme { space: enormous }").errors.is_empty());
        assert!(!parse("theme { hover { bold } }").errors.is_empty());
    }
}
