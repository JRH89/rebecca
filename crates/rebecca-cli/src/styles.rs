//! `rebecca styles`: every style there is, printed from the same tables that the compiler uses.

use std::io::{self, IsTerminal};

use rebecca_core::chill::interp::closest;
use rebecca_core::chill::style::color::{Rgb, PALETTE, SHADES};
use rebecca_core::chill::style::props::{ANIMATIONS, GROUPS};
use rebecca_core::chill::style::theme::{COLORS, KNOBS, PRESETS};
use rebecca_core::chill::style::{ELEMENTS, LOOKS, STATES};

struct Page {
    out: String,
    color: bool,
}

impl Page {
    fn paint(&self, code: &str, text: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }
    fn title(&mut self, text: &str) {
        let text = self.paint("1;35", text);
        self.out.push_str(&format!("\n{text}\n"));
    }
    fn line(&mut self, name: &str, example: &str, about: &str) {
        let name = self.paint("1", &format!("{name:<14}"));
        let example = self.paint("36", &format!("{example:<34}"));
        let line = format!("  {name} {example} {about}");
        self.out.push_str(line.trim_end());
        self.out.push('\n');
    }
    fn note(&mut self, text: &str) {
        for l in text.lines() {
            self.out.push_str(format!("  {l}").trim_end());
            self.out.push('\n');
        }
    }
    fn swatch(&self, c: Rgb) -> String {
        if !self.color {
            return String::new();
        }
        let hex = c.css();
        let part = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0);
        format!("\x1b[48;2;{};{};{}m   \x1b[0m ", part(1), part(3), part(5))
    }
}

const TOPICS: &[&str] = &[
    "themes",
    "colors",
    "elements",
    "states",
    "looks",
    "animations",
];

/// The whole reference, or one part: a topic, a group like `space`, or a single style.
pub fn reference(topic: Option<&str>) -> String {
    let mut p = Page {
        out: String::new(),
        color: io::stdout().is_terminal(),
    };
    let wants = |name: &str| topic.is_none_or(|t| name.eq_ignore_ascii_case(t));
    if topic.is_none() {
        p.title("Styling in Rebecca");
        p.note("Put this in any .rebecca file:\n\n  theme midnight\n\n  style card {\n    padding: 24\n    radius: 20\n    hover { lift: 4 }\n  }\n\n  style card.fancy { background: gradient(purple, pink) }\n\nThen use it: card.fancy { ... }. When two styles disagree, the later one wins.\nShow one part with `rebecca styles colors`, or one style with `rebecca styles padding`.");
    }
    for (group, props) in GROUPS {
        let shown: Vec<_> = props
            .iter()
            .filter(|q| wants(q.name) || group.split(' ').any(wants))
            .collect();
        if shown.is_empty() {
            continue;
        }
        p.title(group);
        for q in shown {
            p.line(q.name, q.example, q.about);
        }
    }
    if wants("colors") {
        p.title("Colors");
        for row in PALETTE.chunks(5) {
            let cells: Vec<String> = row
                .iter()
                .map(|(name, hex)| {
                    let c = Rgb::hex(hex).unwrap_or(Rgb::new(0.0, 0.0, 0.0));
                    format!("{}{name:<10}", p.swatch(c))
                })
                .collect();
            p.out.push_str(&format!("  {}\n", cells.join(" ")));
        }
        p.note(&format!(
            "\nAdd a shade to any color: purple.{}\nAny hex color works too: #7c3aed",
            SHADES.join(", purple.")
        ));
        p.title("Theme colors");
        for (name, _, about) in COLORS {
            p.line(name, "", about);
        }
    }
    if wants("themes") {
        p.title("Themes");
        for t in PRESETS {
            p.line(t.name, &format!("theme {}", t.name), t.about);
        }
        p.note("\nChange anything about one: theme paper { color: green, radius: 0 }");
        for (name, example, about) in KNOBS {
            p.line(name, example, about);
        }
    }
    if wants("elements") {
        p.title("Elements you can style");
        let names: Vec<&str> = ELEMENTS.iter().map(|e| e.0).collect();
        for row in names.chunks(8) {
            p.note(&row.join(", "));
        }
    }
    if wants("states") {
        p.title("Blocks that go inside a style");
        for (name, about) in STATES {
            p.line(name, &format!("{name} {{ ... }}"), about);
        }
    }
    if wants("looks") {
        p.title("Looks that are ready to use");
        for (name, about) in LOOKS {
            p.line(name, &format!("card.{name} {{ ... }}"), about);
        }
    }
    if wants("animations") {
        p.title("Animations");
        for (name, about, _) in ANIMATIONS {
            p.line(name, &format!("animate: {name}"), about);
        }
        p.note("\nMake your own: animation hop { 50% { move: 0 -10 } }");
    }
    if let (true, Some(t)) = (p.out.is_empty(), topic) {
        let all = GROUPS
            .iter()
            .flat_map(|(g, ps)| std::iter::once(*g).chain(ps.iter().map(|q| q.name)))
            .chain(TOPICS.iter().copied());
        let hint = closest(t, all).map_or_else(
            || {
                let groups = GROUPS.iter().map(|(g, _)| g.split(' ').next().unwrap_or(g));
                let all: Vec<String> = groups
                    .chain(TOPICS.iter().copied())
                    .map(str::to_lowercase)
                    .collect();
                format!("Try one of: {}.", all.join(", "))
            },
            |c| format!("Did you mean `{c}`?"),
        );
        return format!("There's no style called `{t}`. {hint}\n");
    }
    p.out.push('\n');
    p.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reference_covers_everything_or_one_thing() {
        let all = reference(None);
        for want in ["padding", "midnight", "fade_in", "hover", "ghost", "purple"] {
            assert!(all.contains(want), "{want}");
        }
        let one = reference(Some("padding"));
        assert!(one.contains("padding") && !one.contains("midnight"));
        let group = reference(Some("space"));
        assert!(group.contains("padding_x") && group.contains("width"));
        assert!(reference(Some("paddin")).contains("Did you mean `padding`?"));
    }
}
