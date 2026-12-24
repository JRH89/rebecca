//! `test "..." { ... }` blocks: what `visit` and `send` talk to, and how a page reads as text.

use super::ast::{Expr, Stmt};
use super::value::{from_json, Value};

/// What came back from a request.
pub struct Reply {
    pub status: u16,
    /// Where any redirects led.
    pub path: String,
    pub is_html: bool,
    pub body: String,
}

/// Something that can make requests to the app being tested, remembering cookies like a browser.
pub trait Browser {
    fn request(&mut self, method: &str, path: &str, form: Vec<(String, String)>) -> Reply;
    /// Be logged in as this user from now on.
    fn log_in(&mut self, user: u64);
}

impl Reply {
    /// The record that `visit` and `send` return.
    pub fn into_value(self) -> Value {
        let (title, text) = if self.is_html {
            (
                between(&self.body, "<title>", "</title>"),
                page_text(&self.body),
            )
        } else {
            (String::new(), self.body.clone())
        };
        let json = if self.is_html {
            Value::Null
        } else {
            from_json(&self.body).unwrap_or_default()
        };
        Value::record(vec![
            ("status".into(), Value::Num(f64::from(self.status))),
            ("path".into(), Value::str(self.path)),
            ("title".into(), Value::str(unescape(&title))),
            ("text".into(), Value::str(&text)),
            ("html".into(), Value::str(self.body)),
            ("json".into(), json),
            // Marks this as a page, so `expect "Hi" in $page` looks at its text.
            ("_page".into(), Value::str(text)),
        ])
    }
}

fn between(text: &str, from: &str, to: &str) -> String {
    text.split_once(from)
        .and_then(|(_, rest)| rest.split_once(to))
        .map(|(inside, _)| inside.to_string())
        .unwrap_or_default()
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// What someone reading the page would see.
pub fn page_text(html: &str) -> String {
    let body = html.split_once("<body").map_or(html, |(_, b)| b);
    let body = body.split_once('>').map_or(body, |(_, b)| b);
    let mut out = String::new();
    let mut rest = body;
    while let Some((text, tail)) = rest.split_once('<') {
        out.push_str(text);
        let (tag, after) = tail.split_once('>').unwrap_or((tail, ""));
        rest = after;
        if tag.starts_with("script") {
            rest = after.split_once("</script>").map_or("", |(_, r)| r);
        }
        let name = tag.trim_start_matches('/');
        let inline = ["a ", "a", "span", "strong", "code", "small"]
            .iter()
            .any(|t| name == *t || name.starts_with(&format!("{} ", t.trim())));
        if !inline && !out.ends_with('\n') {
            out.push('\n');
        }
    }
    out.push_str(rest);
    unescape(&out)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether a function shows a bare string last, like a component that ends in a paragraph.
pub(super) fn ends_with_text(body: &[Stmt]) -> bool {
    matches!(body.last(), Some(Stmt::Expr(Expr::Str(..))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_read_as_text() {
        let html = "<html><head><title>A &amp; B</title><style>x{}</style></head><body class=\"a\"><h1>Hi <strong>there</strong></h1><p>1 &lt; 2</p><script nonce=\"x\">let a = 1 < 2</script></body></html>";
        assert_eq!(page_text(html), "Hi there\n1 < 2");
        let page = Reply {
            status: 200,
            path: "/".into(),
            is_html: true,
            body: html.into(),
        }
        .into_value();
        assert_eq!(page.get("title"), Value::str("A & B"));
    }
}
