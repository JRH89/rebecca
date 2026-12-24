//! Runtime values for chill-mode Rebecca: one kind of nothing, real equality, 0-indexed everything.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use super::ast::{Block, Param};

#[derive(Clone, Default)]
pub enum Value {
    #[default]
    Null,
    Bool(bool),
    Num(f64),
    Str(Rc<str>),
    List(Rc<RefCell<Vec<Value>>>),
    Record(Rc<RefCell<Record>>),
    Func(Rc<Closure>),
    Builtin(Rc<str>),
    Model(Rc<str>),
}

/// The variables of one function call, or of one turn of a loop.
#[derive(Default)]
pub struct Env {
    pub vars: RefCell<HashMap<String, Value>>,
    /// Where to look next: the function a closure was written in, or the code around a loop.
    pub parent: Option<Rc<Env>>,
    /// Loop turns only hold the loop's own variables. New ones go to the function around them.
    pub is_loop: bool,
}

pub struct Closure {
    pub name: String,
    pub params: Arc<Vec<Param>>,
    pub body: Arc<Block>,
    /// The variables around a `fn(...)` or `=>`, shared rather than copied.
    pub env: Option<Rc<Env>>,
    pub file: Rc<str>,
}

/// A record keeps its keys in the order they were written.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Record {
    pub fields: Vec<(String, Value)>,
}

impl Record {
    /// The fields, without the one that remembers which model a record belongs to.
    pub fn shown(&self) -> impl Iterator<Item = &(String, Value)> {
        self.fields.iter().filter(|(k, _)| k != "_model")
    }
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn set(&mut self, key: &str, value: Value) {
        match self.fields.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = value,
            None => self.fields.push((key.to_string(), value)),
        }
    }
    pub fn remove(&mut self, key: &str) {
        self.fields.retain(|(k, _)| k != key);
    }
}

impl Value {
    pub fn str(s: impl AsRef<str>) -> Value {
        Value::Str(Rc::from(s.as_ref()))
    }
    pub fn list(items: Vec<Value>) -> Value {
        Value::List(Rc::new(RefCell::new(items)))
    }
    pub fn record(fields: Vec<(String, Value)>) -> Value {
        Value::Record(Rc::new(RefCell::new(Record { fields })))
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Bool(_) => "bool",
            Value::Num(_) => "number",
            Value::Str(_) => "text",
            Value::List(_) => "list",
            Value::Record(_) => "record",
            Value::Func(_) | Value::Builtin(_) => "function",
            Value::Model(_) => "model",
        }
    }

    pub fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Num(n) => *n != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::List(l) => !l.borrow().is_empty(),
            Value::Record(r) => !r.borrow().fields.is_empty(),
            _ => true,
        }
    }

    pub fn as_num(&self) -> Option<f64> {
        match self {
            Value::Num(n) => Some(*n),
            _ => None,
        }
    }

    /// A number, or text that says one, like the "3.50" someone typed into a form.
    pub fn says_num(&self) -> Option<f64> {
        match self {
            Value::Num(n) => Some(*n),
            Value::Str(s) => {
                let s = s.trim();
                let numeric = s.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.')
                    && s.ends_with(|c: char| c.is_ascii_digit());
                s.parse().ok().filter(|n: &f64| numeric && n.is_finite())
            }
            _ => None,
        }
    }

    /// Text shown to people: what `print` and pages display.
    pub fn display(&self) -> String {
        match self {
            Value::Null => String::new(),
            Value::Str(s) => s.to_string(),
            other => other.to_string(),
        }
    }

    pub fn get(&self, key: &str) -> Value {
        match self {
            Value::Record(r) => r.borrow().get(key).cloned().unwrap_or(Value::Null),
            _ => Value::Null,
        }
    }
}

/// A number for people. 0.1 + 0.2 is 0.3, without the dust that computers leave behind.
pub fn format_num(n: f64) -> String {
    if n.is_finite() && n.fract() != 0.0 {
        let tidy = format!("{n:.14e}").parse().unwrap_or(n);
        return exact_num(tidy);
    }
    exact_num(n)
}

/// A number with every digit it has, for saving.
fn exact_num(n: f64) -> String {
    if n.is_finite() && n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// What someone typed, as a number if it's one written the usual way: `36` and `3.5`, but not
/// `007` or a phone number like `+1 555`.
pub fn typed(text: &str) -> Value {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let whole = digits.split('.').next().unwrap_or("");
    let plain = !whole.is_empty()
        && digits.len() <= 16
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && !digits.ends_with('.')
        && (whole == "0" || !whole.starts_with('0'));
    match text.parse() {
        Ok(n) if plain => Value::Num(n),
        _ => Value::str(text),
    }
}

/// Like [`typed`], but only when nothing is lost: `3.50` stays text, because 3.5 isn't what it says.
pub fn typed_exactly(text: &str) -> Value {
    match typed(text) {
        Value::Num(n) if format_num(n) == text => Value::Num(n),
        _ => Value::str(text),
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Null => write!(f, "null"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Num(n) => write!(f, "{}", format_num(*n)),
            Value::Str(s) => write!(f, "{s:?}"),
            Value::List(l) => {
                write!(f, "[")?;
                for (i, v) in l.borrow().iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{v}")?;
                }
                write!(f, "]")
            }
            Value::Record(r) => {
                write!(f, "{{")?;
                for (i, (k, v)) in r.borrow().shown().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{k}: {v}")?;
                }
                write!(f, "}}")
            }
            Value::Func(c) => write!(f, "<fn {}>", c.name),
            Value::Builtin(n) => write!(f, "<built-in {n}>"),
            Value::Model(n) => write!(f, "<model {n}>"),
        }
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::Null, Value::Null) => true,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            // 0.1 + 0.2 == 0.3 in chill mode.
            (Value::Num(a), Value::Num(b)) => {
                a == b || (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
            }
            (Value::Str(a), Value::Str(b)) => a == b,
            // An address and a form send text, so 5 is the same as "5", but not "5.0" or "05".
            (Value::Num(n), Value::Str(s)) | (Value::Str(s), Value::Num(n)) => {
                **s == format_num(*n)
            }
            (Value::List(a), Value::List(b)) => *a.borrow() == *b.borrow(),
            (Value::Record(a), Value::Record(b)) => *a.borrow() == *b.borrow(),
            (Value::Func(a), Value::Func(b)) => Rc::ptr_eq(a, b),
            (Value::Builtin(a), Value::Builtin(b)) | (Value::Model(a), Value::Model(b)) => a == b,
            _ => false,
        }
    }
}

/// Values as JSON, for the database and for `json(...)` responses.
pub fn to_json(v: &Value) -> String {
    let mut out = String::new();
    write_json(v, &mut out);
    out
}

fn write_json(v: &Value, out: &mut String) {
    match v {
        Value::Null | Value::Func(_) | Value::Builtin(_) | Value::Model(_) => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Num(n) => out.push_str(&if n.is_finite() {
            exact_num(*n)
        } else {
            "null".into()
        }),
        Value::Str(s) => json_string(s, out),
        Value::List(l) => {
            out.push('[');
            for (i, x) in l.borrow().iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(x, out);
            }
            out.push(']');
        }
        Value::Record(r) => {
            out.push('{');
            for (i, (k, x)) in r.borrow().shown().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json_string(k, out);
                out.push(':');
                write_json(x, out);
            }
            out.push('}');
        }
    }
}

pub fn json_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Parse JSON into values (records keep key order).
pub fn from_json(src: &str) -> Option<Value> {
    let mut p = JsonParser {
        b: src.as_bytes(),
        i: 0,
    };
    let v = p.value()?;
    p.ws();
    (p.i == p.b.len()).then_some(v)
}

struct JsonParser<'a> {
    b: &'a [u8],
    i: usize,
}

impl JsonParser<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn lit(&mut self, s: &str, v: Value) -> Option<Value> {
        if self.b[self.i..].starts_with(s.as_bytes()) {
            self.i += s.len();
            Some(v)
        } else {
            None
        }
    }
    fn value(&mut self) -> Option<Value> {
        self.ws();
        match *self.b.get(self.i)? {
            b'n' => self.lit("null", Value::Null),
            b't' => self.lit("true", Value::Bool(true)),
            b'f' => self.lit("false", Value::Bool(false)),
            b'"' => self.string().map(Value::str),
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                loop {
                    self.ws();
                    if self.b.get(self.i) == Some(&b']') {
                        self.i += 1;
                        return Some(Value::list(items));
                    }
                    items.push(self.value()?);
                    self.ws();
                    if self.b.get(self.i) == Some(&b',') {
                        self.i += 1;
                    }
                }
            }
            b'{' => {
                self.i += 1;
                let mut fields = Vec::new();
                loop {
                    self.ws();
                    if self.b.get(self.i) == Some(&b'}') {
                        self.i += 1;
                        return Some(Value::record(fields));
                    }
                    let k = self.string()?;
                    self.ws();
                    if self.b.get(self.i) != Some(&b':') {
                        return None;
                    }
                    self.i += 1;
                    let v = self.value()?;
                    fields.push((k, v));
                    self.ws();
                    if self.b.get(self.i) == Some(&b',') {
                        self.i += 1;
                    }
                }
            }
            _ => {
                let start = self.i;
                while self.i < self.b.len()
                    && matches!(
                        self.b[self.i],
                        b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
                    )
                {
                    self.i += 1;
                }
                std::str::from_utf8(&self.b[start..self.i])
                    .ok()?
                    .parse()
                    .ok()
                    .map(Value::Num)
            }
        }
    }
    fn string(&mut self) -> Option<String> {
        if self.b.get(self.i) != Some(&b'"') {
            return None;
        }
        self.i += 1;
        let mut bytes = Vec::new();
        loop {
            let c = *self.b.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(bytes).ok(),
                b'\\' => {
                    let e = *self.b.get(self.i)?;
                    self.i += 1;
                    match e {
                        b'n' => bytes.push(b'\n'),
                        b'r' => bytes.push(b'\r'),
                        b't' => bytes.push(b'\t'),
                        b'u' => {
                            let hex = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
                            self.i += 4;
                            let ch = char::from_u32(u32::from_str_radix(hex, 16).ok()?)
                                .unwrap_or('\u{fffd}');
                            let mut buf = [0; 4];
                            bytes.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        other => bytes.push(other),
                    }
                }
                other => bytes.push(other),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trips_in_order() {
        let v = Value::record(vec![
            ("b".into(), Value::Num(2.0)),
            (
                "a".into(),
                Value::list(vec![Value::str("x\"y"), Value::Null, Value::Bool(true)]),
            ),
        ]);
        let j = to_json(&v);
        assert_eq!(j, r#"{"b":2,"a":["x\"y",null,true]}"#);
        assert_eq!(from_json(&j).unwrap(), v);
    }

    #[test]
    fn numbers_are_shown_without_dust_and_saved_in_full() {
        for (n, shown) in [
            (0.1 + 0.2, "0.3"),
            (1.1 * 3.0, "3.3"),
            (10.0 / 3.0, "3.33333333333333"),
            (-2.5, "-2.5"),
            (1e15 + 0.5, "1000000000000000"),
            (12.0, "12"),
        ] {
            assert_eq!(format_num(n), shown);
        }
        assert_eq!(to_json(&Value::Num(0.1 + 0.2)), "0.30000000000000004");
    }

    #[test]
    fn what_people_type_is_a_number_when_it_looks_like_one() {
        for (text, n) in [
            ("36", 36.0),
            ("-4", -4.0),
            ("3.50", 3.5),
            ("0", 0.0),
            ("0.5", 0.5),
        ] {
            assert_eq!(typed(text).as_num(), Some(n), "{text}");
        }
        for text in [
            "", "-", "007", "+1", "1e5", "12 ", "1,200", "1.", ".5", "1.2.3", "inf", "4b",
        ] {
            assert_eq!(typed(text).as_num(), None, "{text}");
        }
        assert_eq!(typed_exactly("7").as_num(), Some(7.0));
        assert_eq!(typed_exactly("3.50").as_num(), None);
        assert_eq!(typed_exactly("12345678901234567890").as_num(), None);
        assert_eq!(Value::str(" 3.50 ").says_num(), Some(3.5));
        assert_eq!(Value::str("inf").says_num(), None);
    }

    #[test]
    fn equality_is_sane() {
        assert_eq!(Value::str("5"), Value::Num(5.0));
        assert_ne!(Value::str("05"), Value::Num(5.0));
        assert_ne!(Value::str(""), Value::Num(0.0));
        assert_ne!(Value::Num(1.0), Value::Bool(true));
        assert_ne!(Value::str("0"), Value::Bool(false));
        assert!(!Value::str("").truthy());
        assert!(Value::str("0").truthy());
    }
}
