//! Every style property: what it accepts, and the CSS it turns into.
//!
//! Values are checked against what the property understands, so a typo is an error with a
//! suggestion instead of a style that quietly does nothing.

use super::color::{round, Paint, Rgb, INK, WHITE};
use super::theme::Theme;
use super::{problem, Problem};
use crate::chill::ast::{StyleProp, StyleValue};
use crate::chill::interp::closest;
use crate::span::Span;

/// What a property's value looks like.
#[derive(Clone, Copy)]
enum Kind {
    Background,
    Color,
    /// One to four distances.
    Space(&'static [&'static str]),
    /// One distance, or a word like `full`.
    Size(&'static [&'static str]),
    Radius,
    Border(&'static str),
    Shadow,
    TextSize,
    Font,
    Weight,
    /// One of a few words, each with its CSS.
    Words(&'static [(&'static str, &'static str)]),
    /// On by itself, or `yes`/`no`.
    Flag(&'static str, &'static str),
    /// A plain number: CSS property, unit, smallest, largest.
    Number(&'static str, &'static str, f64, f64),
    Opacity,
    Columns,
    Span,
    Move,
    Lift,
    Time(&'static str),
    Animate,
    Aspect,
    Blur,
}

pub struct Prop {
    pub name: &'static str,
    kind: Kind,
    pub example: &'static str,
    pub about: &'static str,
}

const fn prop(name: &'static str, kind: Kind, example: &'static str, about: &'static str) -> Prop {
    Prop {
        name,
        kind,
        example,
        about,
    }
}

/// Groups of properties, in the order the reference shows them.
pub const GROUPS: &[(&str, &[Prop])] = &[
    (
        "Color",
        &[
            prop("background", Kind::Background, "purple · #ff3366 · gradient(pink, orange) · image(\"/public/x.jpg\")", "what's behind; text color adjusts to stay readable"),
            prop("color", Kind::Color, "ink · blue.light · gradient(pink, orange)", "text color"),
            prop("opacity", Kind::Opacity, "50%", "how solid it is"),
            prop("glass", Kind::Flag("background:color-mix(in srgb,var(--card) 60%,transparent);-webkit-backdrop-filter:blur(16px) saturate(1.5);backdrop-filter:blur(16px) saturate(1.5)", "backdrop-filter:none"), "", "frosted glass"),
        ],
    ),
    (
        "Text",
        &[
            prop("text_size", Kind::TextSize, "tiny · small · normal · medium · big · huge · giant · 20", "how big text is"),
            prop("font", Kind::Font, "sans · serif · mono · rounded · \"Georgia\"", "typeface"),
            prop("weight", Kind::Weight, "light · normal · medium · bold · heavy · 650", "how thick text is"),
            prop("bold", Kind::Flag("font-weight:700", "font-weight:400"), "", "thick text"),
            prop("italic", Kind::Flag("font-style:italic", "font-style:normal"), "", "slanted text"),
            prop("underline", Kind::Flag("text-decoration:underline;text-underline-offset:.2em", "text-decoration:none"), "", "underlined text"),
            prop("uppercase", Kind::Flag("text-transform:uppercase", "text-transform:none"), "", "ALL CAPS"),
            prop("align", Kind::Words(&[("left", "text-align:left"), ("center", "text-align:center"), ("right", "text-align:right"), ("justify", "text-align:justify")]), "left · center · right", "which side text sits on"),
            prop("line_height", Kind::Number("line-height", "", 0.5, 5.0), "1.5", "space between lines"),
            prop("letter_spacing", Kind::Size(&["letter-spacing"]), "1", "space between letters"),
            prop("lines", Kind::Number("-webkit-line-clamp", "", 1.0, 100.0), "3", "cut text off after this many lines"),
            prop("nowrap", Kind::Flag("white-space:nowrap", "white-space:normal"), "", "keep text on one line"),
        ],
    ),
    (
        "Space and size",
        &[
            prop("padding", Kind::Space(&["padding"]), "20 · 10 20 · small · big", "space inside"),
            prop("padding_x", Kind::Space(&["padding-inline"]), "20", "space inside, left and right"),
            prop("padding_y", Kind::Space(&["padding-block"]), "20", "space inside, above and below"),
            prop("padding_top", Kind::Space(&["padding-top"]), "20", ""),
            prop("padding_right", Kind::Space(&["padding-right"]), "20", ""),
            prop("padding_bottom", Kind::Space(&["padding-bottom"]), "20", ""),
            prop("padding_left", Kind::Space(&["padding-left"]), "20", ""),
            prop("margin", Kind::Space(&["margin"]), "20 · 0 auto", "space outside"),
            prop("margin_x", Kind::Space(&["margin-inline"]), "auto", "space outside, left and right"),
            prop("margin_y", Kind::Space(&["margin-block"]), "20", "space outside, above and below"),
            prop("margin_top", Kind::Space(&["margin-top"]), "20", ""),
            prop("margin_right", Kind::Space(&["margin-right"]), "20", ""),
            prop("margin_bottom", Kind::Space(&["margin-bottom"]), "20", ""),
            prop("margin_left", Kind::Space(&["margin-left"]), "20", ""),
            prop("gap", Kind::Space(&["gap"]), "16", "space between the things inside"),
            prop("width", Kind::Size(&["width"]), "300 · 50% · full · half", ""),
            prop("height", Kind::Size(&["height"]), "200 · screen", ""),
            prop("size", Kind::Size(&["width", "height"]), "48", "width and height together"),
            prop("min_width", Kind::Size(&["min-width"]), "200", ""),
            prop("max_width", Kind::Size(&["max-width"]), "600", ""),
            prop("min_height", Kind::Size(&["min-height"]), "screen", ""),
            prop("max_height", Kind::Size(&["max-height"]), "400", ""),
            prop("aspect", Kind::Aspect, "square · video · 4 / 3", "keep this shape at any size"),
        ],
    ),
    (
        "Edges",
        &[
            prop("border", Kind::Border("border"), "1 · 2 purple · 1 dashed gray · none", "a line around it"),
            prop("border_top", Kind::Border("border-top"), "4 purple", ""),
            prop("border_right", Kind::Border("border-right"), "4 purple", ""),
            prop("border_bottom", Kind::Border("border-bottom"), "4 purple", ""),
            prop("border_left", Kind::Border("border-left"), "4 purple", ""),
            prop("outline", Kind::Border("outline"), "2 blue", "a line that takes no space"),
            prop("radius", Kind::Radius, "12 · small · big · round · circle", "round corners"),
            prop("shadow", Kind::Shadow, "none · soft · medium · big · huge · glow · glow pink", "depth"),
        ],
    ),
    (
        "Layout",
        &[
            prop("layout", Kind::Words(&[
                ("row", "display:flex;flex-direction:row;flex-wrap:wrap"),
                ("column", "display:flex;flex-direction:column"),
                ("grid", "display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,240px),1fr))"),
                ("stack", "display:grid;grid-template-columns:minmax(0,1fr)"),
                ("block", "display:block"),
                ("inline", "display:inline-block"),
            ]), "row · column · grid · stack", "how the things inside are arranged"),
            prop("columns", Kind::Columns, "3 · 200 1fr", "a grid with this many columns, or these widths"),
            prop("span", Kind::Span, "2 · full", "take up more than one column"),
            prop("center", Kind::Flag("text-align:center;justify-content:center;justify-items:center;align-items:center", "text-align:start;justify-content:normal;justify-items:normal;align-items:normal"), "", "center everything inside"),
            prop("justify", Kind::Words(&[
                ("start", "justify-content:flex-start"),
                ("center", "justify-content:center"),
                ("end", "justify-content:flex-end"),
                ("between", "justify-content:space-between"),
                ("around", "justify-content:space-around"),
                ("evenly", "justify-content:space-evenly"),
            ]), "start · center · end · between", "spread things along the row"),
            prop("items", Kind::Words(&[
                ("start", "align-items:start"),
                ("center", "align-items:center"),
                ("end", "align-items:end"),
                ("stretch", "align-items:stretch"),
                ("baseline", "align-items:baseline"),
            ]), "start · center · end · stretch", "line things up across the row"),
            prop("grow", Kind::Flag("flex:1 1 0;min-width:0", "flex:none"), "", "fill the space that's left in a row"),
            prop("wrap", Kind::Flag("flex-wrap:wrap", "flex-wrap:nowrap"), "no", "let a row flow onto more lines"),
            prop("hide", Kind::Flag("display:none", "display:revert-layer"), "", "take it off the page"),
            prop("show", Kind::Flag("display:revert-layer", "display:none"), "", "bring back something hidden"),
            prop("overflow", Kind::Words(&[
                ("hidden", "overflow:hidden"),
                ("scroll", "overflow:auto"),
                ("auto", "overflow:auto"),
                ("visible", "overflow:visible"),
            ]), "hidden · scroll", "what happens to things that don't fit"),
            prop("position", Kind::Words(&[
                ("normal", "position:static"),
                ("relative", "position:relative"),
                ("absolute", "position:absolute"),
                ("fixed", "position:fixed"),
                ("sticky", "position:sticky;top:0"),
            ]), "sticky · fixed · absolute · relative", ""),
            prop("top", Kind::Size(&["top"]), "0", ""),
            prop("right", Kind::Size(&["right"]), "0", ""),
            prop("bottom", Kind::Size(&["bottom"]), "0", ""),
            prop("left", Kind::Size(&["left"]), "0", ""),
            prop("layer", Kind::Number("z-index", "", -1000.0, 1000.0), "2", "higher layers sit in front"),
            prop("fit", Kind::Words(&[
                ("cover", "object-fit:cover"),
                ("contain", "object-fit:contain"),
                ("fill", "object-fit:fill"),
            ]), "cover · contain", "how a picture fills its box"),
        ],
    ),
    (
        "Motion",
        &[
            prop("lift", Kind::Lift, "4", "raise it a little, great in `hover`"),
            prop("move", Kind::Move, "10 -5", "shift it right and down"),
            prop("scale", Kind::Number("scale", "", 0.0, 10.0), "1.05", "grow or shrink it"),
            prop("rotate", Kind::Number("rotate", "deg", -3600.0, 3600.0), "-2", "turn it, in degrees"),
            prop("smooth", Kind::Time("transition"), "0.3s", "how long changes take; automatic with `hover`"),
            prop("animate", Kind::Animate, "fade_in · slide_up · pop · pulse 2s · float · spin · bounce · wiggle", "play an animation"),
            prop("delay", Kind::Time("animation-delay"), "0.2s", "wait before the animation starts"),
            prop("blur", Kind::Blur, "4", "out of focus"),
            prop("cursor", Kind::Words(&[
                ("pointer", "cursor:pointer"),
                ("default", "cursor:default"),
                ("text", "cursor:text"),
                ("grab", "cursor:grab"),
                ("wait", "cursor:wait"),
                ("help", "cursor:help"),
                ("not_allowed", "cursor:not-allowed"),
                ("none", "cursor:none"),
            ]), "pointer · grab", "the mouse pointer"),
        ],
    ),
];

/// CSS names people already know, and what they're called here.
const ALIASES: &[(&str, &str)] = &[
    ("background_color", "background"),
    ("bg", "background"),
    ("text_color", "color"),
    ("font_size", "text_size"),
    ("font_family", "font"),
    ("font_weight", "weight"),
    ("text_align", "align"),
    ("border_radius", "radius"),
    ("corners", "radius"),
    ("rounded", "radius"),
    ("box_shadow", "shadow"),
    ("z_index", "layer"),
    ("justify_content", "justify"),
    ("align_items", "items"),
    ("aspect_ratio", "aspect"),
    ("object_fit", "fit"),
    ("grid_columns", "columns"),
    ("transition", "smooth"),
    ("animation", "animate"),
];

pub fn names() -> impl Iterator<Item = &'static str> + Clone {
    GROUPS.iter().flat_map(|(_, ps)| ps.iter().map(|p| p.name))
}

impl Prop {
    /// Whether it's written as a word on its own, like `bold`.
    pub fn is_flag(&self) -> bool {
        matches!(self.kind, Kind::Flag(..))
    }
}

pub fn find(name: &str) -> Option<&'static Prop> {
    let name = ALIASES
        .iter()
        .find(|(from, _)| *from == name)
        .map_or(name, |(_, to)| to);
    GROUPS
        .iter()
        .flat_map(|(_, ps)| ps.iter())
        .find(|p| p.name == name)
}

/// What's known while compiling. Without a theme, color names can't be checked yet.
pub struct Cx<'a> {
    pub theme: Option<&'a Theme>,
}

/// CSS declarations for one block.
#[derive(Default)]
pub struct Out {
    pub decls: Vec<(String, String)>,
    /// The background color, for picking readable text.
    pub background: Option<Paint>,
    pub has_color: bool,
    pub has_smooth: bool,
    /// Animation names to check once every file is loaded.
    pub animations: Vec<(String, Span)>,
}

impl Out {
    fn push(&mut self, name: &str, value: impl Into<String>) {
        self.decls.push((name.into(), value.into()));
    }
    /// `a:b;c:d`
    fn css(&mut self, text: &str) {
        for d in text.split(';') {
            if let Some((k, v)) = d.split_once(':') {
                self.push(k, v);
            }
        }
    }
}

type P<T> = Result<T, Problem>;

pub fn compile(p: &StyleProp, cx: &Cx, out: &mut Out) -> P<()> {
    let Some(def) = find(&p.name) else {
        let hint = closest(&p.name, names().chain(ALIASES.iter().map(|(n, _)| *n)))
            .map(|c| find(c).map_or(c, |p| p.name))
            .map(|c| format!("Did you mean `{c}`?"));
        return Err(problem(
            p.span,
            format!("There's no style called `{}`.", p.name),
            hint.or_else(|| Some("`rebecca styles` lists every one.".into())),
        ));
    };
    let wrong = |span: Span, what: String| -> Problem {
        let example = if def.example.is_empty() {
            format!("Write just `{}`, or `{}: no`.", def.name, def.name)
        } else {
            format!("Try {}.", def.example)
        };
        problem(span, what, Some(example))
    };
    if p.values.is_empty() && !matches!(def.kind, Kind::Flag(..)) {
        return Err(wrong(p.span, format!("`{}` needs a value.", def.name)));
    }
    let one = || -> P<&StyleValue> {
        match p.values.as_slice() {
            [v] => Ok(v),
            [_, extra, ..] => Err(wrong(
                extra.span(),
                format!("`{}` takes one value.", def.name),
            )),
            [] => Err(wrong(p.span, format!("`{}` needs a value.", def.name))),
        }
    };
    let not_understood =
        |v: &StyleValue| wrong(v.span(), format!("`{}` can't be `{}`.", def.name, show(v)));
    match def.kind {
        Kind::Background => match one()? {
            StyleValue::Call(name, args, span) if name == "image" => {
                let url = image_url(args, *span)?;
                out.push(
                    "background",
                    format!("url(\"{url}\") center/cover no-repeat"),
                );
            }
            StyleValue::Word(w, _) if w == "none" => out.push("background", "none"),
            v => {
                let (css, paint) = fill(v, cx)?;
                out.push("background", css);
                out.background = Some(paint);
            }
        },
        Kind::Color => {
            out.has_color = true;
            let v = one()?;
            let (css, _) = fill(v, cx)?;
            if css.contains("gradient(") {
                out.push("background", css);
                out.css("-webkit-background-clip:text;background-clip:text;color:transparent");
            } else {
                out.push("color", css);
            }
        }
        Kind::Space(css) => {
            if p.values.len() > 4 {
                return Err(wrong(
                    p.span,
                    format!("`{}` takes up to four values.", def.name),
                ));
            }
            let parts = p
                .values
                .iter()
                .map(|v| match v {
                    StyleValue::Word(w, _) if w == "auto" => Ok("auto".into()),
                    _ => distance(v)?.ok_or_else(|| not_understood(v)),
                })
                .collect::<P<Vec<String>>>()?
                .join(" ");
            css.iter().for_each(|c| out.push(c, parts.clone()));
        }
        Kind::Size(css) => {
            let v = one()?;
            for c in css {
                let value = match v {
                    StyleValue::Word(w, _) => match w.as_str() {
                        "full" => Some("100%".to_string()),
                        "half" => Some("50%".into()),
                        "third" => Some("33.333%".into()),
                        "quarter" => Some("25%".into()),
                        "auto" => Some("auto".into()),
                        "none" => Some(if c.starts_with("max") { "none" } else { "0" }.into()),
                        "fit" => Some("fit-content".into()),
                        "screen" if c.contains("height") => Some("100dvh".into()),
                        "screen" => Some("100vw".into()),
                        _ => None,
                    },
                    _ => distance(v)?,
                };
                out.push(c, value.ok_or_else(|| not_understood(v))?);
            }
        }
        Kind::Radius => {
            let parts = p
                .values
                .iter()
                .map(|v| match v {
                    StyleValue::Word(w, _) => Ok(match w.as_str() {
                        "none" => "0",
                        "small" => "6px",
                        "medium" => "12px",
                        "big" => "22px",
                        "huge" => "36px",
                        "round" | "pill" => "999px",
                        "circle" => "50%",
                        _ => return Err(not_understood(v)),
                    }
                    .to_string()),
                    _ => distance(v)?.ok_or_else(|| not_understood(v)),
                })
                .collect::<P<Vec<String>>>()?;
            out.push("border-radius", parts.join(" "));
        }
        Kind::Border(css) => {
            let (mut width, mut line, mut color) = (None, None, None);
            for v in &p.values {
                match v {
                    StyleValue::Word(w, _) if w == "none" && p.values.len() == 1 => {
                        out.push(css, "none");
                        return Ok(());
                    }
                    StyleValue::Word(w, _)
                        if matches!(w.as_str(), "solid" | "dashed" | "dotted" | "double") =>
                    {
                        line = Some(w.clone())
                    }
                    StyleValue::Num(..) => width = distance(v)?,
                    v => color = Some(paint(v, cx)?.css),
                }
            }
            out.push(
                css,
                format!(
                    "{} {} {}",
                    width.unwrap_or_else(|| "1px".into()),
                    line.unwrap_or_else(|| "solid".into()),
                    color.unwrap_or_else(|| "var(--line)".into())
                ),
            );
        }
        Kind::Shadow => {
            let (mut kind, mut color) = (None, None);
            for v in &p.values {
                match v {
                    StyleValue::Word(w, _) if SHADOWS.contains(&w.as_str()) => {
                        kind = Some(w.as_str())
                    }
                    StyleValue::Word(w, _)
                        if cx.theme.is_none()
                            && closest(w, SHADOWS.iter().copied()).is_some()
                            && super::color::named(w).is_none() =>
                    {
                        let c = closest(w, SHADOWS.iter().copied()).unwrap_or_default();
                        return Err(problem(
                            v.span(),
                            format!("There's no `{w}` shadow."),
                            Some(format!(
                                "Did you mean `{c}`? There's {}.",
                                SHADOWS.join(", ")
                            )),
                        ));
                    }
                    v => color = Some(paint(v, cx).map_err(|_| not_understood(v))?.css),
                }
            }
            out.push("box-shadow", shadow(kind.unwrap_or("medium"), color));
        }
        Kind::TextSize => {
            let v = one()?;
            let size = match v {
                StyleValue::Word(w, _) => match w.as_str() {
                    "tiny" => ".75rem",
                    "small" => ".875rem",
                    "normal" => "1rem",
                    "medium" => "1.2rem",
                    "big" => "1.6rem",
                    "huge" => "clamp(2rem,5vw,3rem)",
                    "giant" => "clamp(2.6rem,9vw,5.5rem)",
                    _ => return Err(not_understood(v)),
                }
                .to_string(),
                // Written in rem, so it follows the reader's own text size setting.
                StyleValue::Num(n, unit, _) if unit.is_empty() || unit == "px" => {
                    format!("{}rem", round(n / 16.0))
                }
                _ => distance(v)?.ok_or_else(|| not_understood(v))?,
            };
            out.push("font-size", size);
        }
        Kind::Font => {
            let v = one()?;
            let family = match v {
                StyleValue::Word(w, _) => match w.as_str() {
                    "sans" => SANS,
                    "serif" => "ui-serif,Iowan Old Style,Palatino,Georgia,serif",
                    "mono" => "ui-monospace,SFMono-Regular,Menlo,Consolas,monospace",
                    "rounded" => "ui-rounded,Hiragino Maru Gothic ProN,Quicksand,Comfortaa,Manjari,Nunito,Varela Round,system-ui,sans-serif",
                    _ => return Err(not_understood(v)),
                }
                .to_string(),
                StyleValue::Text(t, _)
                    if !t.is_empty()
                        && t.chars().all(|c| c.is_alphanumeric() || " -".contains(c)) =>
                {
                    format!("\"{t}\",{SANS}")
                }
                _ => return Err(not_understood(v)),
            };
            out.push("font-family", family);
        }
        Kind::Weight => {
            let v = one()?;
            let w = match v {
                StyleValue::Word(w, _) => match w.as_str() {
                    "thin" => 200.0,
                    "light" => 300.0,
                    "normal" => 400.0,
                    "medium" => 500.0,
                    "semibold" => 600.0,
                    "bold" => 700.0,
                    "heavy" => 800.0,
                    "black" => 900.0,
                    _ => return Err(not_understood(v)),
                },
                StyleValue::Num(n, u, _) if u.is_empty() && (100.0..=900.0).contains(n) => *n,
                _ => return Err(not_understood(v)),
            };
            out.push("font-weight", w.to_string());
        }
        Kind::Words(words) => {
            let v = one()?;
            let StyleValue::Word(w, _) = v else {
                return Err(not_understood(v));
            };
            match words.iter().find(|(n, _)| n == w) {
                Some((_, css)) => out.css(css),
                None => {
                    let hint = match closest(w, words.iter().map(|(n, _)| *n)) {
                        Some(c) => format!("Did you mean `{c}`?"),
                        None => format!(
                            "Try {}.",
                            words.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
                        ),
                    };
                    return Err(problem(
                        v.span(),
                        format!("`{}` can't be `{w}`.", def.name),
                        Some(hint),
                    ));
                }
            }
        }
        Kind::Flag(on, off) => {
            let yes = match p.values.as_slice() {
                [] => true,
                [StyleValue::Word(w, _)] if matches!(w.as_str(), "yes" | "on") => true,
                [StyleValue::Word(w, _)] if matches!(w.as_str(), "no" | "off" | "none") => false,
                [v, ..] => return Err(not_understood(v)),
            };
            out.css(if yes { on } else { off });
        }
        Kind::Number(css, unit, min, max) => {
            let v = one()?;
            match v {
                StyleValue::Num(n, u, _)
                    if (u.is_empty() || u == unit) && (min..=max).contains(n) =>
                {
                    if css == "-webkit-line-clamp" {
                        out.css("display:-webkit-box;-webkit-box-orient:vertical;overflow:hidden");
                    }
                    out.push(css, format!("{}{unit}", round(*n)));
                }
                _ => return Err(not_understood(v)),
            }
        }
        Kind::Opacity => {
            let v = one()?;
            let n = match v {
                StyleValue::Num(n, u, _) if u == "%" => n / 100.0,
                StyleValue::Num(n, u, _) if u.is_empty() => *n,
                _ => return Err(not_understood(v)),
            };
            if !(0.0..=1.0).contains(&n) {
                return Err(wrong(
                    v.span(),
                    "`opacity` goes from 0% (invisible) to 100% (solid).".into(),
                ));
            }
            out.push("opacity", round(n).to_string());
        }
        Kind::Columns => {
            out.push("display", "grid");
            let value = match p.values.as_slice() {
                [StyleValue::Num(n, u, _)] if u.is_empty() && *n >= 1.0 && *n <= 24.0 => {
                    format!("repeat({n},minmax(0,1fr))")
                }
                [StyleValue::Num(n, u, span)] if u.is_empty() => {
                    return Err(wrong(*span, format!("`columns` can't be `{n}`.")))
                }
                many => many
                    .iter()
                    .map(|v| match v {
                        StyleValue::Num(n, u, _) if u == "fr" => Ok(format!("minmax(0,{n}fr)")),
                        StyleValue::Word(w, _) if w == "auto" => Ok("auto".into()),
                        StyleValue::Word(w, _) if w == "rest" => Ok("minmax(0,1fr)".into()),
                        _ => distance(v)?.ok_or_else(|| not_understood(v)),
                    })
                    .collect::<P<Vec<String>>>()?
                    .join(" "),
            };
            out.push("grid-template-columns", value);
        }
        Kind::Span => {
            let v = one()?;
            out.push(
                "grid-column",
                match v {
                    StyleValue::Word(w, _) if w == "full" => "1/-1".to_string(),
                    StyleValue::Num(n, u, _) if u.is_empty() && *n >= 1.0 && n.fract() == 0.0 => {
                        format!("span {n}")
                    }
                    _ => return Err(not_understood(v)),
                },
            );
        }
        Kind::Move => {
            let parts = p
                .values
                .iter()
                .map(|v| distance(v)?.ok_or_else(|| not_understood(v)))
                .collect::<P<Vec<String>>>()?;
            if parts.len() > 2 {
                return Err(wrong(p.span, "`move` takes one or two distances.".into()));
            }
            out.push("translate", parts.join(" "));
        }
        Kind::Lift => {
            let v = one()?;
            let d = distance(v)?.ok_or_else(|| not_understood(v))?;
            let up = d.strip_prefix('-').map_or(format!("-{d}"), String::from);
            out.push("translate", format!("0 {up}"));
        }
        Kind::Time(css) => {
            let v = one()?;
            let t = match v {
                StyleValue::Word(w, _) if css == "transition" && w == "no" => "0s".into(),
                StyleValue::Word(w, _) if css == "transition" && w == "yes" => ".2s".into(),
                _ => time(v).ok_or_else(|| not_understood(v))?,
            };
            if css == "transition" {
                out.has_smooth = true;
                out.push(css, format!("all {t} ease"));
            } else {
                out.push(css, t);
            }
        }
        Kind::Animate => {
            let (mut name, mut length, mut forever) = (None, None, false);
            for v in &p.values {
                match v {
                    StyleValue::Word(w, _) if w == "none" => {
                        out.push("animation", "none");
                        return Ok(());
                    }
                    StyleValue::Word(w, _) if matches!(w.as_str(), "loop" | "forever") => {
                        forever = true
                    }
                    StyleValue::Word(w, _) if w == "slow" => length = Some("1.2s".into()),
                    StyleValue::Word(w, _) if w == "fast" => length = Some(".25s".into()),
                    StyleValue::Word(w, span) if name.is_none() => {
                        out.animations.push((w.clone(), *span));
                        name = Some(w.clone());
                    }
                    v => length = Some(time(v).ok_or_else(|| not_understood(v))?),
                }
            }
            let Some(name) = name else {
                return Err(wrong(p.span, "`animate` needs an animation's name.".into()));
            };
            let built_in = ANIMATIONS.iter().find(|a| a.0 == name);
            let length = length.unwrap_or_else(|| built_in.map_or(".6s", |a| a.1).to_string());
            let repeat = if forever || built_in.is_some_and(|a| a.2) {
                " infinite"
            } else {
                ""
            };
            out.push("animation", format!("rb-{name} {length} ease both{repeat}"));
        }
        Kind::Aspect => {
            let num = |v: &StyleValue| match v {
                StyleValue::Num(n, u, _) if u.is_empty() && *n > 0.0 => Some(*n),
                _ => None,
            };
            let ratio = match p.values.as_slice() {
                [StyleValue::Word(w, _)] if w == "square" => "1".to_string(),
                [StyleValue::Word(w, _)] if w == "video" => "16/9".into(),
                [v] if num(v).is_some() => num(v).unwrap_or(1.0).to_string(),
                [a, StyleValue::Word(slash, _), b]
                    if slash == "/" && num(a).is_some() && num(b).is_some() =>
                {
                    format!("{}/{}", num(a).unwrap_or(1.0), num(b).unwrap_or(1.0))
                }
                _ => return Err(not_understood(&p.values[0])),
            };
            out.push("aspect-ratio", ratio);
        }
        Kind::Blur => {
            let v = one()?;
            let d = distance(v)?.ok_or_else(|| not_understood(v))?;
            out.push("filter", format!("blur({d})"));
        }
    }
    Ok(())
}

const SANS: &str = "ui-sans-serif,system-ui,-apple-system,Segoe UI,Roboto,sans-serif";
const SHADOWS: &[&str] = &["none", "soft", "medium", "big", "huge", "glow", "inner"];

/// Built-in animations: name, how long they take, and whether they repeat.
pub const ANIMATIONS: &[(&str, &str, bool)] = &[
    ("fade_in", ".6s", false),
    ("slide_up", ".6s", false),
    ("slide_down", ".6s", false),
    ("slide_left", ".6s", false),
    ("slide_right", ".6s", false),
    ("pop", ".45s", false),
    ("shake", ".5s", false),
    ("pulse", "2s", true),
    ("float", "4s", true),
    ("bounce", "1.2s", true),
    ("wiggle", "1.2s", true),
    ("spin", "1.5s", true),
    ("shine", "3s", true),
];

fn shadow(kind: &str, color: Option<String>) -> String {
    let c = color.clone().unwrap_or_else(|| "#000000".into());
    let tint = |pct: u8| format!("color-mix(in srgb,{c} {pct}%,transparent)");
    // Colored shadows need more strength than black ones to show up.
    let s = |pct: u8| {
        tint(if color.is_some() {
            (pct * 3).min(90)
        } else {
            pct
        })
    };
    match kind {
        "none" => "none".into(),
        "soft" => format!("0 1px 2px {},0 4px 12px -4px {}", s(5), s(8)),
        "medium" => format!("0 2px 4px {},0 14px 28px -10px {}", s(6), s(18)),
        "big" => format!("0 4px 8px {},0 28px 56px -16px {}", s(7), s(28)),
        "huge" => format!("0 8px 16px {},0 48px 96px -24px {}", s(8), s(38)),
        "inner" => format!("inset 0 2px 6px {}", s(12)),
        _ => {
            let c = color.unwrap_or_else(|| "var(--accent)".into());
            format!("0 0 0 1px color-mix(in srgb,{c} 35%,transparent),0 0 32px -4px color-mix(in srgb,{c} 60%,transparent)")
        }
    }
}

/// How a value was written, for error messages.
fn show(v: &StyleValue) -> String {
    match v {
        StyleValue::Num(n, u, _) => format!("{n}{u}"),
        StyleValue::Word(w, _) | StyleValue::Color(w, _) => w.clone(),
        StyleValue::Text(t, _) => format!("\"{t}\""),
        StyleValue::Call(n, _, _) => format!("{n}(...)"),
        StyleValue::Expr(_) => "that".into(),
    }
}

const UNITS: &[&str] = &[
    "px", "%", "rem", "em", "vw", "vh", "ch", "deg", "s", "ms", "fr",
];

/// A length in CSS, or `None` if this isn't one.
fn distance(v: &StyleValue) -> P<Option<String>> {
    Ok(match v {
        StyleValue::Num(n, unit, span) => match unit.as_str() {
            "" | "px" if *n == 0.0 => Some("0".into()),
            "" => Some(format!("{}px", round(*n))),
            "px" | "%" | "rem" | "em" | "vw" | "vh" | "ch" => Some(format!("{}{unit}", round(*n))),
            u if UNITS.contains(&u) => None,
            u => {
                return Err(problem(
                    *span,
                    format!("`{u}` isn't a unit."),
                    Some(
                        "A plain number is pixels. There's also %, rem, em, vw, vh and ch.".into(),
                    ),
                ))
            }
        },
        StyleValue::Word(w, _) => Some(
            match w.as_str() {
                "none" => "0",
                "tiny" => "4px",
                "small" => "8px",
                "medium" => "16px",
                "big" => "32px",
                "huge" => "64px",
                _ => return Ok(None),
            }
            .into(),
        ),
        _ => None,
    })
}

fn time(v: &StyleValue) -> Option<String> {
    match v {
        StyleValue::Num(n, u, _) if (u == "s" || u == "ms") && *n >= 0.0 => {
            Some(format!("{}{u}", round(*n)))
        }
        // A bare number is seconds.
        StyleValue::Num(n, u, _) if u.is_empty() && (0.0..=60.0).contains(n) => {
            Some(format!("{}s", round(*n)))
        }
        StyleValue::Word(w, _) if w == "slow" => Some(".6s".into()),
        StyleValue::Word(w, _) if w == "fast" => Some(".1s".into()),
        _ => None,
    }
}

/// How strong something is: `30%` or `0.3`.
fn amount(args: Option<&Vec<StyleValue>>, default: f64, span: Span) -> P<f64> {
    match args.map(Vec::as_slice) {
        None => Ok(default),
        Some([StyleValue::Num(n, u, _)]) if u == "%" && (0.0..=100.0).contains(n) => Ok(n / 100.0),
        Some([StyleValue::Num(n, u, _)]) if u.is_empty() && (0.0..=1.0).contains(n) => Ok(*n),
        _ => Err(problem(
            span,
            "The amount should be a percentage, like `30%`.",
            None,
        )),
    }
}

/// One color.
pub fn paint(v: &StyleValue, cx: &Cx) -> P<Paint> {
    match v {
        StyleValue::Color(c, span) | StyleValue::Text(c, span) if c.starts_with('#') => {
            Rgb::hex(c).map(Paint::fixed).ok_or_else(|| {
                problem(
                    *span,
                    format!("`{c}` isn't a color."),
                    Some("Hex colors look like `#ff3366`.".into()),
                )
            })
        }
        StyleValue::Word(w, span) | StyleValue::Text(w, span) | StyleValue::Color(w, span) => {
            let Some(theme) = cx.theme else {
                // The theme may live in another file, so only shades can be checked for now.
                let shade = w
                    .split('.')
                    .skip(1)
                    .find(|s| !super::color::SHADES.contains(s));
                return match shade {
                    Some(s) => Err(unknown_shade(s, *span)),
                    None => Ok(super::theme::Theme::default()
                        .paint(w)
                        .unwrap_or_else(|| Paint::fixed(WHITE))),
                };
            };
            theme.paint(w).ok_or_else(|| {
                let base = w.split('.').next().unwrap_or(w);
                if theme.paint(base).is_some() {
                    let shade = w
                        .split('.')
                        .skip(1)
                        .find(|s| !super::color::SHADES.contains(s));
                    return unknown_shade(shade.unwrap_or(""), *span);
                }
                let names = theme.color_names();
                let hint = match closest(base, names.iter().map(String::as_str)) {
                    Some(c) => format!("Did you mean `{c}`?"),
                    None => format!(
                        "Use a name like purple, a hex color like `#ff3366`, or add it to the theme: `colors {{ {base}: #ff3366 }}`."
                    ),
                };
                problem(*span, format!("`{base}` isn't a color."), Some(hint))
            })
        }
        StyleValue::Call(name, args, span) => {
            let color = |i: usize| -> P<Paint> {
                match args.get(i).map(Vec::as_slice) {
                    Some([v]) => paint(v, cx),
                    _ => Err(problem(
                        *span,
                        format!("`{name}` needs a color here."),
                        None,
                    )),
                }
            };
            match name.as_str() {
                "fade" => Ok(color(0)?.fade(amount(args.get(1), 0.5, *span)?)),
                "mix" => Ok(color(0)?.mix(&color(1)?, amount(args.get(2), 0.5, *span)?)),
                "gradient" | "radial" => Err(problem(
                    *span,
                    "A gradient only works as a `background` or `color`.",
                    None,
                )),
                _ => {
                    let known = ["fade", "mix", "gradient", "radial", "image"];
                    let hint = match closest(name, known) {
                        Some(c) => format!("Did you mean `{c}`?"),
                        None => format!("There's {}.", known.join(", ")),
                    };
                    Err(problem(
                        *span,
                        format!("Styles don't have a `{name}` function."),
                        Some(hint),
                    ))
                }
            }
        }
        other => Err(problem(
            other.span(),
            format!("`{}` isn't a color.", show(other)),
            Some("Use a name like `purple`, or a hex color like `#ff3366`.".into()),
        )),
    }
}

fn unknown_shade(name: &str, span: Span) -> Problem {
    problem(
        span,
        format!("There's no `.{name}` shade."),
        Some(format!("Shades are {}.", super::color::SHADES.join(", "))),
    )
}

/// A color or a gradient, plus its average color.
fn fill(v: &StyleValue, cx: &Cx) -> P<(String, Paint)> {
    let StyleValue::Call(name, args, span) = v else {
        let p = paint(v, cx)?;
        return Ok((p.css.clone(), p));
    };
    if name != "gradient" && name != "radial" {
        let p = paint(v, cx)?;
        return Ok((p.css.clone(), p));
    }
    let mut stops = Vec::new();
    let mut direction = None;
    for arg in args {
        match arg.as_slice() {
            [StyleValue::Num(n, u, _)] if u.is_empty() || u == "deg" => {
                direction = Some(format!("{}deg", round(*n)))
            }
            [StyleValue::Word(w, _)] if ["right", "left", "up", "down"].contains(&w.as_str()) => {
                direction = Some(
                    match w.as_str() {
                        "right" => "90deg",
                        "left" => "270deg",
                        "up" => "0deg",
                        _ => "180deg",
                    }
                    .into(),
                )
            }
            [v] => stops.push(paint(v, cx)?),
            _ => {
                return Err(problem(
                    *span,
                    "Put commas between the colors of a gradient.",
                    Some("Like `gradient(pink, orange)`.".into()),
                ))
            }
        }
    }
    if stops.len() < 2 {
        return Err(problem(
            *span,
            "A gradient needs at least two colors.",
            Some("Like `gradient(pink, orange)`.".into()),
        ));
    }
    let colors: Vec<&str> = stops.iter().map(|p| p.css.as_str()).collect();
    let css = if name == "radial" {
        format!("radial-gradient(circle at top,{})", colors.join(","))
    } else {
        format!(
            "linear-gradient({},{})",
            direction.unwrap_or_else(|| "135deg".into()),
            colors.join(",")
        )
    };
    let mut average = stops[0].clone();
    for (i, s) in stops.iter().enumerate().skip(1) {
        let weight = 1.0 / (i as f64 + 1.0);
        average.light = average.light.mix(s.light, weight);
        average.dark = average.dark.mix(s.dark, weight);
    }
    Ok((css, average))
}

fn image_url(args: &[Vec<StyleValue>], span: Span) -> P<String> {
    let Some([StyleValue::Text(url, _)]) = args.first().map(Vec::as_slice) else {
        return Err(problem(
            span,
            "`image` needs an address in quotes.",
            Some("Like `image(\"/public/photo.jpg\")`.".into()),
        ));
    };
    let ok = url.starts_with('/') || url.starts_with("https://");
    if !ok {
        return Err(problem(
            span,
            "A background image comes from your site or an https address.",
            Some("Put the file in `public/` and use `image(\"/public/photo.jpg\")`.".into()),
        ));
    }
    let mut out = String::new();
    for b in url.bytes() {
        if b.is_ascii_alphanumeric() || b"/:.-_~?&=%+,@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    Ok(out)
}

/// A property inside `css { ... }`, passed through as written.
pub fn raw(p: &StyleProp, cx: &Cx, out: &mut Out) -> P<()> {
    let mut parts = Vec::new();
    for v in &p.values {
        parts.push(match v {
            StyleValue::Text(t, span) => {
                let lower = t.to_ascii_lowercase();
                if t.contains(['<', '>', '{', '}', ';', '@', '\\'])
                    || lower.contains("/*")
                    || lower.contains("url(")
                {
                    return Err(problem(
                        *span,
                        "That can't go in a style.",
                        Some("Raw values can't contain < > { } ; @ \\ or url(...).".into()),
                    ));
                }
                t.clone()
            }
            StyleValue::Num(n, u, _) => format!("{}{u}", round(*n)),
            StyleValue::Word(w, _) => match cx.theme.and_then(|t| t.paint(w)) {
                Some(p) => p.css,
                None => w.replace('_', "-"),
            },
            v => paint(v, cx)?.css,
        });
    }
    out.push(&p.name.replace('_', "-"), parts.join(" "));
    Ok(())
}

/// Text colors that read well on `background`, as declarations: one set for light screens, and
/// another for dark ones when it differs.
pub fn ink_on(background: &Paint) -> (Option<String>, Option<String>) {
    // With a see-through background, what's behind decides.
    if background.light.a < 0.6 {
        return (None, None);
    }
    // Plain theme colors already come with matching text.
    if background.css == "var(--bg)" || background.css == "var(--card)" {
        return (None, None);
    }
    let decls = |c: Rgb| {
        let ink = c.ink();
        let quiet = ink.mix(c, if ink == INK { 0.3 } else { 0.18 });
        format!(
            "color:{0};--ink:{0};--muted:{1};--line:{2};--accent-text:{0}",
            ink.css(),
            quiet.css(),
            ink.mix(c, 0.75).css()
        )
    };
    let (light, dark) = (decls(background.light), decls(background.dark));
    let dark = (dark != light).then_some(dark);
    (Some(light), dark)
}
