//! `chart`: turns a list, a record or saved records into bars or lines. It's drawn with HTML and
//! CSS, so it fits any screen, follows the theme and needs no JavaScript.

use super::ast::{Expr, Stmt};
use super::interp::{cell, civil, humanize, Interp, R};
use super::ui::escape;
use super::value::{format_num, Value};
use crate::span::Span;

/// How many series people can tell apart by color. The theme has a color for each.
pub const MAX_SERIES: usize = 6;

pub const TYPES: &[(&str, &str)] = &[
    ("columns", "bars standing up, good for a few short names"),
    (
        "bars",
        "bars lying down, good for long names or many of them",
    ),
    ("line", "a line, good for how something changes over time"),
    ("area", "a line with its space filled in"),
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Columns,
    Bars,
    Line,
    Area,
}

/// A chart that's ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    title: String,
    kind: Kind,
    names: Vec<String>,
    /// Where each name goes from left (0) to right (1). Dates keep their real distance.
    at: Vec<f64>,
    /// What each color stands for, and its value for every name.
    series: Vec<(String, Vec<Option<f64>>)>,
    unit: String,
}

/// What `chart` was asked for, besides the data.
#[derive(Default)]
pub struct Wish {
    pub title: String,
    pub kind: String,
    pub x: Value,
    pub y: Value,
    pub count: Value,
    pub unit: String,
}

type Rows = Vec<(String, Vec<Option<f64>>)>;

impl Interp<'_> {
    pub(super) fn chart(&mut self, data: &Value, wish: Wish, span: Span) -> R<Chart> {
        let kind = match wish.kind.as_str() {
            "" => None,
            "columns" | "column" => Some(Kind::Columns),
            "bars" | "bar" => Some(Kind::Bars),
            "line" | "lines" => Some(Kind::Line),
            "area" => Some(Kind::Area),
            other => {
                let hint = match other {
                    "pie" | "donut" | "doughnut" => {
                        "Try `type: \"bars\"`. Lengths are much easier to compare than slices."
                            .to_string()
                    }
                    _ => format!(
                        "Pick one of {}.",
                        TYPES.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
                    ),
                };
                return Err(self.err(
                    span,
                    format!("There's no chart type called `{other}`."),
                    Some(hint),
                ));
            }
        };
        let data = match data {
            Value::Model(m) => self.model_method(m, "all", vec![], span)?,
            v => v.clone(),
        };
        let (series, mut rows, counted) = self.chart_rows(&data, &wish, span)?;
        if series.len() > MAX_SERIES {
            return Err(self.err(
                span,
                format!(
                    "That's {} colors on one chart, and people can only tell about {MAX_SERIES} apart.",
                    series.len()
                ),
                Some(format!("Pick a few with `y: [\"{}\", \"{}\"]`.", series[0], series[1])),
            ));
        }

        // Dates go in order, spaced by how far apart they are.
        let days: Option<Vec<i64>> = rows.iter().map(|(n, _)| day_number(n)).collect();
        let days = days.filter(|d| !d.is_empty());
        let mut at = Vec::new();
        if let Some(mut days) = days {
            rows.sort_by(|a, b| a.0.cmp(&b.0));
            days.sort_unstable();
            if counted {
                fill_gaps(&mut rows, &mut days);
            }
            let (first, last) = (days[0], days[days.len() - 1]);
            let width = (last - first + 1) as f64;
            at = days
                .iter()
                .map(|d| ((d - first) as f64 + 0.5) / width)
                .collect();
            let one_year = rows[0].0[..4] == rows[rows.len() - 1].0[..4];
            for (name, _) in &mut rows {
                *name = short_date(name, one_year);
            }
        } else if counted {
            // The most common first.
            rows.sort_by(|a, b| b.1[0].unwrap_or(0.0).total_cmp(&a.1[0].unwrap_or(0.0)));
        }

        let negative = rows
            .iter()
            .any(|(_, v)| v.iter().flatten().any(|v| *v < 0.0));
        let kind = match kind {
            // Bars lying down have no room on their left for values below zero.
            Some(Kind::Bars) if negative => Kind::Columns,
            Some(kind) => kind,
            None if !at.is_empty() && rows.len() > 2 => Kind::Line,
            None => {
                let letters: usize = rows.iter().map(|(n, _)| n.chars().count().max(3)).sum();
                let short = rows.len() <= 12 && letters <= 48;
                if short || negative {
                    Kind::Columns
                } else {
                    Kind::Bars
                }
            }
        };
        if at.is_empty() || matches!(kind, Kind::Columns | Kind::Bars) {
            let n = rows.len() as f64;
            at = (0..rows.len()).map(|i| (i as f64 + 0.5) / n).collect();
        }
        let mut names = Vec::new();
        let mut columns: Vec<Vec<Option<f64>>> = vec![Vec::new(); series.len()];
        for (name, values) in rows {
            names.push(name);
            for (column, v) in columns.iter_mut().zip(values) {
                column.push(v);
            }
        }
        Ok(Chart {
            title: wish.title,
            kind,
            names,
            at,
            series: series.into_iter().zip(columns).collect(),
            unit: wish.unit,
        })
    }

    /// The names of the series, a row of values for each name, and whether they're counts.
    fn chart_rows(
        &mut self,
        data: &Value,
        wish: &Wish,
        span: Span,
    ) -> R<(Vec<String>, Rows, bool)> {
        let wants = |v: &Value| !matches!(v, Value::Null);
        let items = match data {
            Value::List(l) => l.borrow().clone(),
            // `{ Mon: 3, Tue: 5 }`, or what `group_by` gives, where each list is counted.
            Value::Record(r) if r.borrow().get("_model").is_none() => {
                let fields = r.borrow().fields.clone();
                let nested = fields
                    .iter()
                    .any(|(_, v)| matches!(v, Value::Record(_)));
                if !nested {
                    let rows = fields
                        .iter()
                        .map(|(k, v)| {
                            let v = match v {
                                Value::List(l) => Some(l.borrow().len() as f64),
                                v => self.chart_number(v, k, span)?,
                            };
                            Ok((k.clone(), vec![v]))
                        })
                        .collect::<R<Rows>>()?;
                    return Ok((vec![String::new()], rows, false));
                }
                // `{ Mon: { cats: 1, dogs: 2 } }` is a row for each name.
                fields
                    .iter()
                    .map(|(k, v)| {
                        let mut row = vec![("name".to_string(), Value::str(k))];
                        if let Value::Record(r) = v {
                            row.extend(r.borrow().fields.iter().cloned());
                        }
                        Value::record(row)
                    })
                    .collect()
            }
            other => {
                return Err(self.err(
                    span,
                    format!("I can't make a chart from {}.", describe(other)),
                    Some(
                        "Give it numbers with names, like `chart { Mon: 3, Tue: 5 }`, or a list of records."
                            .into(),
                    ),
                ))
            }
        };
        let (x, y, count) = (plain(&wish.x), plain(&wish.y), plain(&wish.count));
        if wants(&count) {
            let mut rows: Rows = Vec::new();
            for name in self.chart_names(&items, &count, span)? {
                match rows.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, v)) => v[0] = v[0].map(|n| n + 1.0),
                    None => rows.push((name, vec![Some(1.0)])),
                }
            }
            return Ok((vec!["How many".into()], rows, true));
        }
        if !items.iter().any(|v| matches!(v, Value::Record(_))) {
            let rows = items
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let name = (i + 1).to_string();
                    let v = self.chart_number(v, &name, span)?;
                    Ok((name, vec![v]))
                })
                .collect::<R<Rows>>()?;
            return Ok((vec![String::new()], rows, false));
        }

        // Records: one field names each row, and the others are the values.
        let fields: Vec<(String, Value)> = match &items[0] {
            Value::Record(r) => r
                .borrow()
                .fields
                .iter()
                .filter(|(k, _)| {
                    !k.starts_with('_')
                        && !k.ends_with("_id")
                        && !matches!(k.as_str(), "id" | "created_at" | "updated_at")
                })
                .cloned()
                .collect(),
            _ => vec![],
        };
        let x = if wants(&x) {
            x
        } else {
            let first = fields.iter().find(|(_, v)| !matches!(v, Value::Num(_)));
            match first.or(fields.first()) {
                Some((k, _)) => Value::str(k),
                None => Value::str("id"),
            }
        };
        let worked_out = matches!(y, Value::Func(_) | Value::Builtin(_));
        let work = y.clone();
        let y: Vec<String> = match &y {
            Value::List(l) => l.borrow().iter().map(Value::display).collect(),
            Value::Null => fields
                .iter()
                .filter(|(k, v)| matches!(v, Value::Num(_)) && *k != x.display())
                .map(|(k, _)| k.clone())
                .collect(),
            Value::Func(_) | Value::Builtin(_) => vec![],
            v => vec![v.display()],
        };
        if y.is_empty() && !worked_out {
            let name = x.display();
            return Err(self.err(
                span,
                "None of these records have a number to show.",
                Some(format!("To count them, write `count: \"{name}\"`.")),
            ));
        }
        for field in &y {
            let known = matches!(&items[0], Value::Record(r) if r.borrow().get(field).is_some());
            if !known && matches!(self.member_or_null(&items[0], field, span)?, Value::Null) {
                let names = fields.iter().map(|(k, _)| k.as_str());
                let hint =
                    super::interp::closest(field, names).map(|c| format!("Did you mean `{c}`?"));
                return Err(self.err(span, format!("These records don't have a `{field}`."), hint));
            }
        }
        // `y: .price * 2` works out its own number for each.
        let mut columns = Vec::new();
        if worked_out {
            columns.push(("y".to_string(), self.each_by(&items, &work, span)?));
        }
        for field in &y {
            columns.push((
                field.clone(),
                self.each_by(&items, &Value::str(field), span)?,
            ));
        }
        let names = self.chart_names(&items, &x, span)?;
        let mut rows: Rows = Vec::new();
        for (i, name) in names.into_iter().enumerate() {
            let mut values = Vec::new();
            for (field, column) in &columns {
                values.push(self.chart_number(&column[i], field, span)?);
            }
            // The same name twice adds up.
            match rows.iter_mut().find(|(n, _)| *n == name) {
                Some((_, sums)) => {
                    for (sum, v) in sums.iter_mut().zip(values) {
                        *sum = match (*sum, v) {
                            (Some(a), Some(b)) => Some(a + b),
                            (a, b) => a.or(b),
                        };
                    }
                }
                None => rows.push((name, values)),
            }
        }
        let series = if worked_out {
            vec![String::new()]
        } else {
            y.iter().map(|f| humanize(f)).collect()
        };
        Ok((series, rows, false))
    }

    fn chart_names(&mut self, items: &[Value], by: &Value, span: Span) -> R<Vec<String>> {
        let stamp = matches!(by, Value::Str(s) if matches!(&**s, "created_at" | "updated_at"));
        let names = self.each_by(items, by, span)?;
        Ok(names
            .iter()
            .map(|v| match v {
                Value::Num(t) if stamp => {
                    let (y, m, d, _, _) = civil(*t);
                    format!("{y:04}-{m:02}-{d:02}")
                }
                Value::Null => "None".into(),
                v => cell(v),
            })
            .collect())
    }

    fn chart_number(&self, v: &Value, name: &str, span: Span) -> R<Option<f64>> {
        match v {
            Value::Null => Ok(None),
            Value::Num(n) if n.is_finite() => Ok(Some(*n)),
            other => Err(self.err(
                span,
                format!(
                    "A chart needs numbers, but `{name}` is {}.",
                    describe(other)
                ),
                None,
            )),
        }
    }
}

/// `.kind` as `"kind"`, so both ways of writing it mean the same.
fn plain(by: &Value) -> Value {
    if let Value::Func(f) = by {
        if let [Stmt::Expr(Expr::Member { object, name, .. })] = f.body.as_slice() {
            if matches!((&**object, f.params.first()), (Expr::Var(v, _), Some(p)) if *v == p.name) {
                return Value::str(name);
            }
        }
    }
    by.clone()
}

fn describe(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Str(s) => format!("the text \"{s}\""),
        Value::Num(n) => format!("the number {}", format_num(*n)),
        other => format!("a {}", other.type_name()),
    }
}

/// Days since 1970 for text like `2026-01-31`.
fn day_number(name: &str) -> Option<i64> {
    let mut parts = name.splitn(3, '-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    let digits = |s: &str, n| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    if !(digits(y, 4) && digits(m, 2) && digits(d, 2)) {
        return None;
    }
    let (y, m, d): (i64, i64, i64) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Years start in March here, so a leap day comes last.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let year = y.rem_euclid(400);
    let day = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    Some(era * 146_097 + year * 365 + year / 4 - year / 100 + day - 719_468)
}

/// Days that nothing happened on count as zero.
fn fill_gaps(rows: &mut Rows, days: &mut Vec<i64>) {
    let (first, last) = (days[0], days[days.len() - 1]);
    if last - first > 400 {
        return;
    }
    let all: Rows = (first..=last)
        .map(|day| {
            let (y, m, d, _, _) = civil(day as f64 * 86_400.0);
            let name = format!("{y:04}-{m:02}-{d:02}");
            let value = rows
                .iter()
                .find(|(n, _)| *n == name)
                .map_or(vec![Some(0.0)], |(_, v)| v.clone());
            (name, value)
        })
        .collect();
    *rows = all;
    *days = (first..=last).collect();
}

/// `2026-01-31` as `Jan 31`, with the year if the chart covers more than one.
fn short_date(date: &str, one_year: bool) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = date[5..7].parse::<usize>().unwrap_or(1).clamp(1, 12);
    let day = date[8..].trim_start_matches('0');
    if one_year {
        format!("{} {day}", MONTHS[month - 1])
    } else {
        format!("{} {day}, {}", MONTHS[month - 1], &date[..4])
    }
}

/// `1234.5` as `1,234.5`.
fn commas(n: f64) -> String {
    let text = format_num((n * 100.0).round() / 100.0);
    let (whole, rest) = match text.split_once('.') {
        Some((w, r)) => (w, format!(".{r}")),
        None => (text.as_str(), String::new()),
    };
    let (sign, digits) = match whole.strip_prefix('-') {
        Some(d) => ("-", d),
        None => ("", whole),
    };
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return text;
    }
    let mut out = String::from(sign);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out + &rest
}

/// `12300` as `12.3K`, once numbers get long.
fn compact(n: f64, biggest: f64) -> String {
    let (by, letter) = match biggest {
        b if b >= 1e9 => (1e9, "B"),
        b if b >= 1e6 => (1e6, "M"),
        b if b >= 1e4 => (1e3, "K"),
        _ => (1.0, ""),
    };
    if n == 0.0 {
        return "0".into();
    }
    commas(n / by) + letter
}

/// Round numbers for the side of the chart, lowest first, that cover every value.
fn ticks(low: f64, high: f64, whole: bool) -> Vec<f64> {
    let high = if high > low { high } else { low + 1.0 };
    let rough = (high - low) / 4.0;
    let size = 10f64.powf(rough.log10().floor());
    let mut step = [1.0, 2.0, 5.0, 10.0]
        .iter()
        .map(|m| m * size)
        .find(|s| *s >= rough * 0.999)
        .unwrap_or(size * 10.0);
    if whole {
        step = step.max(1.0);
    }
    let first = (low / step).floor() as i64;
    let last = (high / step).ceil() as i64;
    (first..=last).map(|i| i as f64 * step).collect()
}

/// Which names have room to be written under the chart, if it's `width` pixels wide.
fn roomy(names: &[String], at: &[f64], width: f64) -> Vec<bool> {
    let mut free = f64::MIN;
    names
        .iter()
        .zip(at)
        .map(|(name, at)| {
            let half = name.chars().count() as f64 * 6.8 / 2.0;
            let center = at * width;
            let fits = center - half >= free && center + half <= width + 14.0;
            if fits {
                free = center + half + 10.0;
            }
            fits
        })
        .collect()
}

impl Chart {
    fn show(&self, n: f64) -> String {
        let mut text = commas(n);
        // Money has two decimals or none, the same all over the chart.
        if self.is_money() && self.values().any(|v| v.fract() != 0.0) {
            match text.split_once('.') {
                None => text.push_str(".00"),
                Some((_, cents)) if cents.len() == 1 => text.push('0'),
                _ => {}
            }
        }
        self.with_unit(text)
    }

    fn is_money(&self) -> bool {
        matches!(self.unit.as_str(), "$" | "£" | "€" | "¥" | "₹")
    }

    fn with_unit(&self, number: String) -> String {
        let unit = escape(&self.unit);
        if self.is_money() {
            match number.strip_prefix('-') {
                Some(n) => format!("-{unit}{n}"),
                None => format!("{unit}{number}"),
            }
        } else if unit.is_empty() || unit == "%" {
            number + &unit
        } else {
            format!("{number} {unit}")
        }
    }

    fn color(&self, i: usize) -> String {
        if self.series.len() == 1 {
            String::new()
        } else {
            format!("--mark:var(--c{})", i + 1)
        }
    }

    fn values(&self) -> impl Iterator<Item = f64> + '_ {
        self.series.iter().flat_map(|(_, v)| v).flatten().copied()
    }

    /// The whole chart. `look` is its class and style.
    pub fn html(&self, look: &str) -> String {
        let mut out = format!("<figure{look}>");
        if !self.title.is_empty() {
            out.push_str(&format!("<figcaption>{}</figcaption>", escape(&self.title)));
        }
        if self.values().next().is_none() {
            out.push_str("<p class=\"muted\">Nothing to show yet.</p></figure>");
            return out;
        }
        if self.series.len() > 1 {
            out.push_str("<ul class=\"legend\">");
            for (i, (name, _)) in self.series.iter().enumerate() {
                let mark = if matches!(self.kind, Kind::Line | Kind::Area) {
                    "line"
                } else {
                    "bar"
                };
                out.push_str(&format!(
                    "<li><i class=\"{mark}\" style=\"{}\"></i>{}</li>",
                    self.color(i),
                    escape(name)
                ));
            }
            out.push_str("</ul>");
        }
        // The table below says the same thing in a way that screen readers can follow.
        let all_written = match self.kind {
            Kind::Bars => {
                self.bars(&mut out);
                true
            }
            _ => self.plot(&mut out),
        };
        self.numbers(&mut out, all_written);
        out.push_str("</figure>");
        out
    }

    /// Bars lying down, each with its value at the end.
    fn bars(&self, out: &mut String) {
        let biggest = self.values().fold(0.0, f64::max).max(f64::MIN_POSITIVE);
        let room = self
            .values()
            .map(|v| self.show(v).chars().count())
            .max()
            .unwrap_or(1);
        out.push_str(&format!(
            "<div class=\"lying\" aria-hidden=\"true\" style=\"--room:{}ch\">",
            room + 2
        ));
        for (row, name) in self.names.iter().enumerate() {
            out.push_str(&format!("<span>{}</span><div>", escape(name)));
            for (i, (_, values)) in self.series.iter().enumerate() {
                let Some(v) = values[row] else { continue };
                out.push_str(&format!(
                    "<div><i style=\"--v:{:.4};{}\"></i><b>{}</b></div>",
                    v / biggest,
                    self.color(i),
                    self.show(v)
                ));
            }
            out.push_str("</div>");
        }
        out.push_str("</div>");
    }

    /// Columns, lines and areas. Returns whether every value is written on it.
    fn plot(&self, out: &mut String) -> bool {
        let columns = self.kind == Kind::Columns;
        let most = self.values().fold(f64::MIN, f64::max);
        let least = self.values().fold(f64::MAX, f64::min);
        let whole = self.values().all(|v| v.fract() == 0.0);
        // A line may start above zero, so small changes in big numbers show. Anything filled in
        // can't, because its size is what people compare.
        let from_zero =
            self.kind != Kind::Line || least < 0.0 || most == least || most - least > most * 0.4;
        let (low, high) = if from_zero {
            (least.min(0.0), most.max(0.0))
        } else {
            (least, most)
        };
        // A few columns can each say their value, and then the scale isn't needed.
        let longest = self.values().map(|v| self.show(v).chars().count()).max();
        let caps = columns
            && self.series.len() == 1
            && self.names.len() * longest.unwrap_or(1).max(3) * 7 <= 300;
        let marks = ticks(low, high, whole);
        let (bottom, top) = if caps {
            // Values below zero are written under their column, which needs some room.
            let room = if low < 0.0 { (high - low) * 0.13 } else { 0.0 };
            (low - room, if high > low { high } else { low + 1.0 })
        } else {
            (marks[0], marks[marks.len() - 1])
        };
        let up = |v: f64| (v - bottom) / (top - bottom) * 100.0;

        out.push_str("<div class=\"plot\" aria-hidden=\"true\">");
        if !caps {
            let biggest = top.abs().max(bottom.abs());
            out.push_str("<div class=\"scale\">");
            for t in marks.iter().rev() {
                let text = self.with_unit(compact(*t, biggest));
                out.push_str(&format!("<span>{text}</span>"));
            }
            out.push_str("</div>");
        }
        out.push_str("<div class=\"area\">");
        if !caps {
            for t in &marks {
                out.push_str(&format!("<hr style=\"bottom:{:.2}%\">", up(*t)));
            }
        }
        if (bottom..=top).contains(&0.0) {
            out.push_str(&format!(
                "<hr class=\"zero\" style=\"bottom:{:.2}%\">",
                up(0.0)
            ));
        }
        if !columns {
            self.lines(out, &up, up(0.0f64.clamp(bottom, top)));
        }
        for i in 0..self.names.len() {
            self.slot(out, i, &up, caps);
        }
        out.push_str("</div>");
        if !columns {
            self.ends(out, &up);
        }

        // Names that would run into each other are left out, and more of them on small screens.
        let (wide, narrow) = (
            roomy(&self.names, &self.at, 620.0),
            roomy(&self.names, &self.at, 290.0),
        );
        out.push_str("<div class=\"names\">");
        for (i, name) in self.names.iter().enumerate() {
            let class = match (wide[i], narrow[i]) {
                (true, true) => "",
                (true, false) => " class=\"on-wide\"",
                (false, true) => " class=\"on-narrow\"",
                (false, false) => continue,
            };
            out.push_str(&format!(
                "<span{class} style=\"left:{:.2}%\">{}</span>",
                self.at[i] * 100.0,
                escape(name)
            ));
        }
        out.push_str("</div></div>");
        caps
    }

    fn lines(&self, out: &mut String, up: &dyn Fn(f64) -> f64, zero: f64) {
        out.push_str("<svg viewBox=\"0 0 100 100\" preserveAspectRatio=\"none\">");
        for (i, (_, values)) in self.series.iter().enumerate() {
            // A missing value leaves a gap.
            let mut runs: Vec<Vec<(f64, f64)>> = vec![vec![]];
            for (at, v) in self.at.iter().zip(values) {
                match v {
                    Some(v) => runs.last_mut().unwrap().push((at * 100.0, 100.0 - up(*v))),
                    None => runs.push(vec![]),
                }
            }
            for run in runs.iter().filter(|r| r.len() > 1) {
                let points: Vec<String> =
                    run.iter().map(|(x, y)| format!("{x:.2},{y:.2}")).collect();
                let points = points.join(" ");
                let color = self.color(i);
                if self.kind == Kind::Area {
                    let floor = 100.0 - zero;
                    let (first, last) = (run[0].0, run[run.len() - 1].0);
                    out.push_str(&format!(
                        "<polygon style=\"{color}\" points=\"{first:.2},{floor:.2} {points} {last:.2},{floor:.2}\"/>"
                    ));
                }
                out.push_str(&format!(
                    "<polyline style=\"{color}\" points=\"{points}\"/>"
                ));
            }
        }
        out.push_str("</svg>");
    }

    /// The part of the chart around one name: its columns, and what shows when it's pointed at.
    fn slot(&self, out: &mut String, i: usize, up: &dyn Fn(f64) -> f64, caps: bool) {
        let at = self.at[i];
        let left = if i == 0 {
            0.0
        } else {
            (self.at[i - 1] + at) / 2.0
        };
        let right = self.at.get(i + 1).map_or(1.0, |next| (next + at) / 2.0);
        let side = match at {
            a if a < 0.3 => " near",
            a if a > 0.7 => " far",
            _ => "",
        };
        out.push_str(&format!(
            "<div class=\"slot{side}\" style=\"left:{:.2}%;width:{:.2}%;--at:{:.2}%\">",
            left * 100.0,
            (right - left) * 100.0,
            (at - left) / (right - left) * 100.0
        ));
        let zero = up(0.0);
        for (s, (_, values)) in self.series.iter().enumerate() {
            let color = self.color(s);
            let Some(v) = values[i] else {
                if self.kind == Kind::Columns {
                    out.push_str("<i></i>");
                }
                continue;
            };
            let y = up(v);
            if self.kind == Kind::Columns {
                let class = if v < 0.0 { " class=\"below\"" } else { "" };
                out.push_str(&format!(
                    "<i{class} style=\"bottom:{:.2}%;height:{:.2}%;{color}\">{}</i>",
                    y.min(zero),
                    (y - zero).abs(),
                    if caps {
                        format!("<b>{}</b>", self.show(v))
                    } else {
                        String::new()
                    }
                ));
            } else {
                // A value with nothing on either side has no line, so its dot always shows.
                let alone = (i == 0 || values[i - 1].is_none())
                    && values.get(i + 1).is_none_or(Option::is_none);
                let class = if alone { "dot shown" } else { "dot" };
                out.push_str(&format!(
                    "<i class=\"{class}\" style=\"bottom:{y:.2}%;{color}\"></i>"
                ));
            }
        }
        if !caps {
            out.push_str(&format!(
                "<div class=\"tip\"><small>{}</small>",
                escape(&self.names[i])
            ));
            for (s, (name, values)) in self.series.iter().enumerate() {
                let value = values[i].map_or("none".into(), |v| self.show(v));
                let key = if self.series.len() > 1 {
                    format!("<i style=\"{}\"></i>", self.color(s))
                } else {
                    String::new()
                };
                out.push_str(&format!(
                    "<span>{key}<b>{value}</b> {}</span>",
                    escape(name)
                ));
            }
            out.push_str("</div>");
        }
        out.push_str("</div>");
    }

    /// The last point of each line, with its name or value beside it if there's room.
    fn ends(&self, out: &mut String, up: &dyn Fn(f64) -> f64) {
        let last: Vec<(usize, f64, f64)> = self
            .series
            .iter()
            .enumerate()
            .filter_map(|(i, (_, v))| {
                let v = v.last().copied().flatten()?;
                Some((i, v, up(v)))
            })
            .collect();
        let far_apart = last
            .iter()
            .all(|(i, _, y)| last.iter().all(|(j, _, z)| i == j || (y - z).abs() >= 9.0));
        if last.is_empty() || !far_apart || last.len() > 4 {
            return;
        }
        let label = |i: usize, v: f64| {
            if self.series.len() == 1 {
                self.show(v)
            } else {
                escape(&self.series[i].0)
            }
        };
        let room = last.iter().map(|(i, v, _)| label(*i, *v).chars().count());
        out.push_str(&format!(
            "<div class=\"ends\" style=\"width:{}ch\">",
            room.max().unwrap_or(0) + 1
        ));
        for (i, v, y) in &last {
            out.push_str(&format!(
                "<span style=\"bottom:{y:.2}%\">{}</span>",
                label(*i, *v)
            ));
        }
        out.push_str("</div>");
    }

    /// Every value in a table, which only screen readers need if they're all on the chart too.
    fn numbers(&self, out: &mut String, all_written: bool) {
        let (open, close) = if all_written {
            ("<div class=\"unseen\">", "</div>")
        } else {
            (
                "<details class=\"numbers\"><summary>Show the numbers</summary>",
                "</details>",
            )
        };
        out.push_str(open);
        out.push_str("<table><tr><th></th>");
        for (name, _) in &self.series {
            let name = if name.is_empty() { "Value" } else { name };
            out.push_str(&format!("<th>{}</th>", escape(name)));
        }
        out.push_str("</tr>");
        for (i, name) in self.names.iter().enumerate() {
            out.push_str(&format!("<tr><td>{}</td>", escape(name)));
            for (_, values) in &self.series {
                let value = values[i].map_or(String::new(), |v| self.show(v));
                out.push_str(&format!("<td>{value}</td>"));
            }
            out.push_str("</tr>");
        }
        out.push_str("</table>");
        out.push_str(close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_use_round_numbers_that_cover_everything() {
        assert_eq!(ticks(0.0, 87.0, true), [0.0, 50.0, 100.0]);
        assert_eq!(ticks(0.0, 40.0, true), [0.0, 10.0, 20.0, 30.0, 40.0]);
        assert_eq!(ticks(0.0, 2.0, true), [0.0, 1.0, 2.0]);
        assert_eq!(ticks(-5.0, 12.0, true), [-5.0, 0.0, 5.0, 10.0, 15.0]);
        assert_eq!(ticks(0.0, 0.0, true), [0.0, 1.0]);
        for (low, high) in [(0.0, 0.03), (-1e9, 3.0), (17.0, 19.0), (0.0, 1e15)] {
            let t = ticks(low, high, false);
            assert!(t[0] <= low && t[t.len() - 1] >= high, "{low} {high} {t:?}");
            assert!((2..=7).contains(&t.len()), "{low} {high} {t:?}");
        }
    }

    #[test]
    fn dates_and_numbers_are_written_for_people() {
        assert_eq!(day_number("1970-01-01"), Some(0));
        assert_eq!(day_number("2024-02-29"), Some(19_782));
        assert_eq!(day_number("2026-13-01"), None);
        assert_eq!(day_number("555-12-3456"), None);
        for day in (-40_000..40_000).step_by(17) {
            let (y, m, d, _, _) = civil(day as f64 * 86_400.0);
            assert_eq!(day_number(&format!("{y:04}-{m:02}-{d:02}")), Some(day));
        }
        assert_eq!(short_date("2026-01-05", true), "Jan 5");
        assert_eq!(short_date("2026-01-05", false), "Jan 5, 2026");
        assert_eq!(commas(1_234_567.891), "1,234,567.89");
        assert_eq!(commas(-999.0), "-999");
        assert_eq!(compact(12_300.0, 20_000.0), "12.3K");
        assert_eq!(compact(2_000.0, 8_000.0), "2,000");
    }

    /// What `chart ...` shows: its names, and each series with its values.
    fn read(code: &str) -> Result<Chart, String> {
        let program = crate::chill::parser::parse(code);
        assert_eq!(program.errors, [], "{code}");
        let mut out = Vec::new();
        let db = std::sync::Arc::new(crate::chill::db::Db::memory());
        let mut it = Interp::new(&mut out, db);
        it.run_file("test.rebecca", &program.program)
            .map_err(|e| format!("{} {}", e.message, e.hint.unwrap_or_default()))?;
        let nodes = it.take_nodes();
        Ok(*nodes[0].chart.clone().expect("a chart"))
    }

    fn numbers(chart: &Chart) -> Vec<String> {
        let one = |v: &Option<f64>| v.map_or("-".into(), format_num);
        chart
            .series
            .iter()
            .map(|(name, v)| {
                format!(
                    "{name}: {}",
                    v.iter().map(one).collect::<Vec<_>>().join(" ")
                )
            })
            .collect()
    }

    const PETS: &str = "model Pet { name: text\n kind: text\n age: number\n born: date }
        Pet.create name: \"A\", kind: \"dog\", age: 2, born: \"2026-03-04\"
        Pet.create name: \"B\", kind: \"cat\", age: 3, born: \"2026-03-01\"
        Pet.create name: \"C\", kind: \"cat\", age: 5, born: \"2026-03-01\"\n";

    #[test]
    fn charts_understand_every_shape_of_data() {
        for (code, kind, names, values) in [
            ("chart { Mon: 3, Tue: 5 }", Kind::Columns, "Mon Tue", ": 3 5"),
            ("chart [4, null, 6]", Kind::Columns, "1 2 3", ": 4 - 6"),
            ("chart \"Sales\", [1, 2]", Kind::Columns, "1 2", ": 1 2"),
            (
                "chart [{ m: \"Jan\", a: 1, b: 2 }, { m: \"Feb\", a: 3, b: 4 }]",
                Kind::Columns,
                "Jan Feb",
                "A: 1 3|B: 2 4",
            ),
            (
                "chart { Jan: { cats: 1, dogs: 2 }, Feb: { cats: 3 } }",
                Kind::Columns,
                "Jan Feb",
                "Cats: 1 3|Dogs: 2 -",
            ),
            ("chart Pet, count: \"kind\"", Kind::Columns, "cat dog", "How many: 2 1"),
            ("chart Pet, count: .age > 2", Kind::Columns, "Yes No", "How many: 2 1"),
            ("chart Pet, x: .name, y: .age", Kind::Columns, "A B C", "Age: 2 3 5"),
            ("chart Pet, x: .name, y: .age * 2", Kind::Columns, "A B C", ": 4 6 10"),
            ("chart Pet.all.group_by(.kind)", Kind::Columns, "dog cat", ": 1 2"),
            ("chart Pet, x: \"kind\", y: \"age\"", Kind::Columns, "dog cat", "Age: 2 8"),
            // Days that nothing happened on still take up room.
            (
                "chart Pet, count: \"born\"",
                Kind::Line,
                "Mar 1 Mar 2 Mar 3 Mar 4",
                "How many: 2 0 0 1",
            ),
            (
                "chart { \"A rather long name\": 1, \"Another rather long name\": 2, \"And one more\": 3 }",
                Kind::Bars,
                "A rather long name Another rather long name And one more",
                ": 1 2 3",
            ),
            ("chart [1, -2], type: \"bars\"", Kind::Columns, "1 2", ": 1 -2"),
            ("chart [1, 2], type: \"area\"", Kind::Area, "1 2", ": 1 2"),
        ] {
            let chart = read(&format!("{PETS}{code}")).unwrap_or_else(|e| panic!("{code}: {e}"));
            assert_eq!(chart.names.join(" "), names, "{code}");
            assert_eq!(numbers(&chart).join("|"), values, "{code}");
            assert_eq!(chart.kind, kind, "{code}");
            assert!(chart.html("").ends_with("</figure>"));
        }
    }

    #[test]
    fn the_time_something_was_made_counts_as_its_day() {
        for by in ["\"created_at\"", ".created_at"] {
            let c = read(&format!("{PETS}chart Pet, count: {by}")).unwrap();
            assert_eq!(numbers(&c), ["How many: 3"]);
        }
    }

    #[test]
    fn dates_keep_their_distance() {
        let c = read("chart { \"2026-01-11\": 3, \"2026-01-01\": 1, \"2026-01-02\": 2 }").unwrap();
        assert_eq!(c.names, ["Jan 1", "Jan 2", "Jan 11"]);
        assert_eq!(numbers(&c), [": 1 2 3"]);
        assert!(c.at[2] - c.at[1] > 8.0 * (c.at[1] - c.at[0]), "{:?}", c.at);
    }

    #[test]
    fn units_go_where_people_write_them() {
        for (code, want) in [
            ("[8, 32.5], unit: \"$\"", "$8.00 $32.50"),
            ("[8, -3], unit: \"$\"", "$8 -$3"),
            ("[8, 1.257], unit: \"%\"", "8% 1.26%"),
            ("[1200, 3], unit: \"kg\"", "1,200 kg 3 kg"),
        ] {
            let c = read(&format!("chart {code}")).unwrap();
            let shown: Vec<String> = c.values().map(|v| c.show(v)).collect();
            assert_eq!(shown.join(" "), want);
        }
    }

    #[test]
    fn chart_mistakes_are_explained() {
        for (code, says) in [
            ("chart [1], type: \"pie\"", "Lengths are much easier"),
            ("chart [1], type: \"lien\"", "no chart type called `lien`"),
            ("chart \"hello\"", "chart from the text \"hello\""),
            ("chart { a: \"b\" }", "`a` is the text \"b\""),
            ("chart Pet, y: \"agee\"", "Did you mean `age`?"),
            ("chart [{ a: \"x\" }]", "`count: \"a\"`"),
            (
                "chart [{ a: 1, b: 1, c: 1, d: 1, e: 1, f: 1, g: 1, h: 1 }]",
                "7 colors",
            ),
        ] {
            let error = read(&format!("{PETS}{code}")).unwrap_err();
            assert!(error.contains(says), "{code}: {error}");
        }
    }

    #[test]
    fn charts_escape_what_they_show_and_never_break() {
        let bad = "<script>\"'&";
        for kind in ["columns", "bars", "line", "area"] {
            for data in [
                "[]",
                "[0]",
                "[null]",
                "[0, 0]",
                "[-1]",
                "[-3, -9]",
                "[1, null, 2]",
                "[0.001]",
                "[9999999999, 1]",
            ] {
                let c = read(&format!("chart {data}, type: \"{kind}\"")).unwrap();
                let html = c.html("");
                assert!(
                    !html.contains("NaN") && !html.contains("inf%"),
                    "{kind} {data}"
                );
            }
            let mut c = read(&format!("chart {{ a: 1 }}, type: \"{kind}\"")).unwrap();
            c.title = bad.into();
            c.names[0] = bad.into();
            c.unit = bad.into();
            c.series[0].0 = bad.into();
            c.series.push((bad.into(), vec![Some(2.0)]));
            assert!(!c.html("").contains("<script"), "{kind}");
        }
    }
}
