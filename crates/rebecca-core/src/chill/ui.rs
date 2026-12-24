//! Page elements built by Rebecca code, rendered to HTML.
//! Apps never write HTML or JavaScript: everything here is escaped, and styled by `style`.

use super::chart::Chart;
use super::interp::NUMBERS;
use super::markdown;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Node {
    pub kind: &'static str,
    pub attrs: Vec<(&'static str, String)>,
    pub text: String,
    pub children: Vec<Node>,
    /// Extra classes, from `card.fancy`.
    pub class: String,
    /// CSS for this one element, from `card(padding: 20)`. Already checked by the style compiler.
    pub style: String,
    pub chart: Option<Box<Chart>>,
}

impl Node {
    pub fn new(kind: &'static str) -> Self {
        Node {
            kind,
            ..Default::default()
        }
    }
    pub fn text(kind: &'static str, text: impl Into<String>) -> Self {
        Node {
            kind,
            text: text.into(),
            ..Default::default()
        }
    }
    pub fn attr(mut self, key: &'static str, value: impl Into<String>) -> Self {
        self.attrs.push((key, value.into()));
        self
    }
    pub fn get(&self, key: &str) -> &str {
        self.attrs
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    }
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Whether any part of the page updates by itself.
pub fn has_live(nodes: &[Node]) -> bool {
    nodes
        .iter()
        .any(|n| n.kind == "live" || has_live(&n.children))
}

/// The fields of a form that are for numbers, so they arrive as numbers.
fn number_fields<'a>(nodes: &'a [Node], names: &mut Vec<&'a str>) {
    for n in nodes {
        if n.kind == "field" && n.get("type") == "number" {
            names.push(n.get("name"));
        }
        number_fields(&n.children, names);
    }
}

/// Only same-site paths and http(s) links are allowed in href/src, so `javascript:` can't sneak in.
pub fn safe_url(url: &str) -> String {
    let u = url.trim();
    let lower = u.to_ascii_lowercase();
    let allowed = ["/", "#", "?", "https://", "http://", "mailto:", "tel:"]
        .iter()
        .any(|p| lower.starts_with(p))
        || !u.contains(':');
    if allowed {
        escape(u)
    } else {
        "#".into()
    }
}

pub fn render(nodes: &[Node], out: &mut String) {
    for n in nodes {
        render_node(n, out);
    }
}

fn children(n: &Node, out: &mut String) {
    if !n.text.is_empty() {
        out.push_str(&escape(&n.text));
    }
    render(&n.children, out);
}

/// `class="..." style="..."` for an element, with a space in front, or nothing.
fn look(base: &str, n: &Node) -> String {
    let class = [base, &n.class]
        .iter()
        .flat_map(|c| c.split_whitespace())
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = String::new();
    if !class.is_empty() {
        out.push_str(&format!(" class=\"{}\"", escape(&class)));
    }
    if !n.style.is_empty() {
        out.push_str(&format!(" style=\"{}\"", escape(&n.style)));
    }
    out
}

fn wrap(tag: &str, class: &str, n: &Node, out: &mut String) {
    out.push_str(&format!("<{tag}{}>", look(class, n)));
    children(n, out);
    out.push_str(&format!("</{tag}>"));
}

fn render_node(n: &Node, out: &mut String) {
    match n.kind {
        "heading" => wrap("h1", "", n, out),
        "subheading" => wrap("h2", "", n, out),
        "text" => wrap("p", "text", n, out),
        "muted" => wrap("p", "muted", n, out),
        "small" => wrap("p", "small muted", n, out),
        "strong" => wrap("strong", "", n, out),
        "code" => {
            out.push_str(&format!("<pre{}><code>", look("", n)));
            out.push_str(&escape(&n.text));
            out.push_str("</code></pre>");
        }
        "quote" => wrap("blockquote", "", n, out),
        "card" => wrap("div", "card", n, out),
        "grid" => wrap("div", "grid", n, out),
        "center" => wrap("div", "stack center", n, out),
        "columns" => {
            // As many columns as asked for, or one for each thing inside.
            let count = match n.get("n").parse::<usize>() {
                Ok(n) => n.clamp(1, 12),
                Err(_) => n.children.len().clamp(1, 4),
            };
            let mut n = n.clone();
            n.style = format!("--n:{count};{}", n.style);
            wrap("div", "columns", &n, out);
        }
        "row" => wrap("div", "row", n, out),
        "stack" => wrap("div", "stack", n, out),
        "box" => wrap("div", "box", n, out),
        "narrow" => wrap("div", "narrow", n, out),
        "live" => {
            out.push_str("<div class=\"live\" aria-live=\"polite\" data-live>");
            render(&n.children, out);
            out.push_str("</div>");
        }
        "list" => wrap("ul", "list", n, out),
        "item" => wrap("li", "", n, out),
        "badge" => wrap("span", &format!("badge {}", n.get("tone")), n, out),
        "empty" => wrap("div", "empty", n, out),
        "spacer" => out.push_str(&format!("<div{}></div>", look("spacer", n))),
        "divider" => out.push_str(&format!("<hr{}>", look("", n))),
        "details" => {
            out.push_str(&format!(
                "<details{}{}><summary>{}</summary>",
                look("details", n),
                if n.get("open") == "true" { " open" } else { "" },
                escape(&n.text)
            ));
            render(&n.children, out);
            out.push_str("</details>");
        }
        // The browser opens, closes and traps focus by itself, so this needs no JavaScript.
        "popup" => {
            let id = escape(n.get("id"));
            out.push_str(&format!(
                "<button type=\"button\" class=\"btn {}\" popovertarget=\"{id}\">{}</button><div popover id=\"{id}\"{}>",
                escape(n.get("tone")),
                escape(&n.text),
                look("popup", n)
            ));
            render(&n.children, out);
            out.push_str("</div>");
        }
        "section" => {
            let id = match n.get("id") {
                "" => String::new(),
                id => format!(" id=\"{}\"", escape(id)),
            };
            out.push_str(&format!("<section{id}{}>", look("section", n)));
            if !n.get("title").is_empty() {
                out.push_str(&format!("<h2>{}</h2>", escape(n.get("title"))));
            }
            children(n, out);
            out.push_str("</section>");
        }
        "hero" => {
            out.push_str(&format!("<header{}>", look("hero", n)));
            out.push_str(&format!("<h1>{}</h1>", escape(&n.text)));
            if !n.get("subtitle").is_empty() {
                out.push_str(&format!(
                    "<p class=\"lead\">{}</p>",
                    escape(n.get("subtitle"))
                ));
            }
            render(&n.children, out);
            out.push_str("</header>");
        }
        "alert" => wrap("div", &format!("alert {}", n.get("tone")), n, out),
        "stat" => {
            out.push_str(&format!(
                "<div{}><span class=\"stat-value\">{}</span><span class=\"stat-label\">{}</span></div>",
                look("stat", n),
                escape(n.get("value")),
                escape(&n.text)
            ));
        }
        "progress" => {
            let pct = escape(n.get("value"));
            let raw = escape(n.get("raw"));
            let max = escape(n.get("max"));
            out.push_str(&format!("<div{}>", look("progress-wrap", n)));
            if !n.text.is_empty() {
                out.push_str(&format!(
                    "<div class=\"progress-label\"><span>{}</span><span class=\"muted\">{raw} / {max}</span></div>",
                    escape(&n.text)
                ));
            }
            out.push_str(&format!(
                "<div class=\"progress-track\" role=\"progressbar\" aria-valuenow=\"{raw}\" aria-valuemin=\"0\" aria-valuemax=\"{max}\"><div class=\"progress-fill\" style=\"width:{pct}%\"></div></div></div>"
            ));
        }
        "avatar" => {
            let initials: String = n
                .text
                .split_whitespace()
                .filter_map(|w| w.chars().next())
                .take(2)
                .collect::<String>()
                .to_uppercase();
            out.push_str(&format!(
                "<span{} title=\"{}\">{}</span>",
                look("avatar", n),
                escape(&n.text),
                escape(&initials)
            ));
        }
        // A link can hold other elements, so a whole card can be clickable.
        "link" => {
            let class = if n.get("inline").is_empty() {
                ""
            } else {
                "inline-link"
            };
            out.push_str(&format!(
                "<a href=\"{}\"{}>",
                safe_url(n.get("href")),
                look(class, n)
            ));
            children(n, out);
            out.push_str("</a>");
        }
        // A button that doesn't go anywhere sends the form it's in.
        "button" if n.get("href").is_empty() => out.push_str(&format!(
            "<button{} type=\"submit\">{}</button>",
            look(&format!("btn {}", n.get("tone")), n),
            escape(&n.text)
        )),
        "button" => out.push_str(&format!(
            "<a{} href=\"{}\">{}</a>",
            look(&format!("btn {}", n.get("tone")), n),
            safe_url(n.get("href")),
            escape(&n.text)
        )),
        "image" => out.push_str(&format!(
            "<img src=\"{}\" alt=\"{}\" loading=\"lazy\"{}>",
            safe_url(n.get("src")),
            escape(n.get("alt")),
            look("", n)
        )),
        "table" => {
            out.push_str(&format!("<div{}><table>", look("table-wrap", n)));
            render(&n.children, out);
            out.push_str("</table></div>");
        }
        "chart" => {
            if let Some(chart) = &n.chart {
                out.push_str(&chart.html(&look("chart", n)));
            }
        }
        "markdown" => {
            out.push_str(&format!("<div{}>", look("markdown", n)));
            out.push_str(&markdown::html(&n.text));
            out.push_str("</div>");
        }
        "tr" => wrap("tr", "", n, out),
        "th" => wrap("th", "", n, out),
        "td" => wrap("td", "", n, out),
        "form" => {
            let enctype = if n.get("enctype") == "multipart" {
                " enctype=\"multipart/form-data\""
            } else {
                ""
            };
            let search = n.get("search") == "true";
            out.push_str(&format!(
                "<form method=\"{}\" action=\"{}\"{enctype}{}>",
                if search { "get" } else { "post" },
                safe_url(n.get("action")),
                look("form", n)
            ));
            if !search {
                out.push_str(&format!(
                    "<input type=\"hidden\" name=\"_csrf\" value=\"{}\">",
                    escape(n.get("csrf"))
                ));
            }
            if !n.get("method").is_empty() {
                out.push_str(&format!(
                    "<input type=\"hidden\" name=\"_method\" value=\"{}\">",
                    escape(n.get("method"))
                ));
            }
            let mut numbers = Vec::new();
            number_fields(&n.children, &mut numbers);
            if !search && !numbers.is_empty() {
                out.push_str(&format!(
                    "<input type=\"hidden\" name=\"{NUMBERS}\" value=\"{}\">",
                    escape(&numbers.join("|"))
                ));
            }
            render(&n.children, out);
            out.push_str("</form>");
        }
        "pagination" => {
            out.push_str("<nav class=\"row\" aria-label=\"Pagination\">");
            if !n.get("prev").is_empty() {
                out.push_str(&format!(
                    "<a class=\"btn ghost\" href=\"{}\">&larr; Previous</a>",
                    safe_url(n.get("prev"))
                ));
            }
            out.push_str(&format!(
                "<span class=\"muted\">Page {} of {}</span>",
                escape(n.get("page")),
                escape(n.get("total_pages"))
            ));
            if !n.get("next").is_empty() {
                out.push_str(&format!(
                    "<a class=\"btn ghost\" href=\"{}\">Next &rarr;</a>",
                    safe_url(n.get("next"))
                ));
            }
            out.push_str("</nav>");
        }
        "field" => {
            let name = escape(n.get("name"));
            let ty = match n.get("type") {
                "email" | "password" | "number" | "date" | "url" | "search" | "tel" | "file" => {
                    n.get("type")
                }
                _ => "text",
            };
            let err = n.get("error");
            out.push_str(&format!(
                "<label{}><span>{}</span>",
                look(
                    if err.is_empty() {
                        "field"
                    } else {
                        "field invalid"
                    },
                    n
                ),
                escape(&n.text)
            ));
            match n.get("control") {
                "textarea" => out.push_str(&format!("<textarea name=\"{name}\" rows=\"6\" placeholder=\"{}\">{}</textarea>", escape(n.get("placeholder")), escape(n.get("value")))),
                "checkbox" => out.push_str(&format!(
                    "<input type=\"hidden\" name=\"{name}\" value=\"\"><input type=\"checkbox\" name=\"{name}\" value=\"true\"{}>",
                    if n.get("value") == "true" { " checked" } else { "" }
                )),
                "select" => {
                    out.push_str(&format!("<select name=\"{name}\">"));
                    for opt in &n.children {
                        let has_value = opt.attrs.iter().any(|(k, _)| *k == "value");
                        let sent = if has_value { opt.get("value") } else { &opt.text };
                        let sel = if sent == n.get("value") { " selected" } else { "" };
                        let value = if has_value { format!(" value=\"{}\"", escape(sent)) } else { String::new() };
                        out.push_str(&format!("<option{value}{sel}>{}</option>", escape(&opt.text)));
                    }
                    out.push_str("</select>");
                }
                _ => {
                    let value = if ty == "password" { String::new() } else { escape(n.get("value")) };
                    let req = if n.get("required") == "true" { " required" } else { "" };
                    let hint = match n.get("placeholder") {
                        "" => String::new(),
                        t => format!(" placeholder=\"{}\"", escape(t)),
                    };
                    // Without this, browsers refuse 2.5.
                    let step = if ty == "number" { " step=\"any\"" } else { "" };
                    out.push_str(&format!("<input type=\"{ty}\" name=\"{name}\" value=\"{value}\"{step}{hint}{req}>"));
                }
            }
            if !err.is_empty() {
                out.push_str(&format!("<small class=\"error\">{}</small>", escape(err)));
            }
            out.push_str("</label>");
        }
        "submit" => out.push_str(&format!(
            "<button{} type=\"submit\">{}</button>",
            look(&format!("btn {}", n.get("tone")), n),
            escape(&n.text)
        )),
        "debug" => {
            out.push_str("<details class=\"debug\" open><summary>");
            out.push_str(&escape(n.get("label")));
            out.push_str("</summary><pre>");
            out.push_str(&escape(&n.text));
            out.push_str("</pre></details>");
        }
        _ => wrap("div", "", n, out),
    }
}

pub struct Shell<'a> {
    pub title: &'a str,
    pub app_name: &'a str,
    pub accent: &'a str,
    pub nav: &'a [(String, String)],
    pub user: Option<&'a str>,
    pub auth: bool,
    pub csrf: &'a str,
    pub flash: Option<&'a str>,
    pub language: &'a str,
    /// For search results and links that people share. Empty for none.
    pub description: &'a str,
    /// The whole address of a picture for shared links. Empty for none.
    pub image: &'a str,
    /// The page's whole stylesheet.
    pub css: &'a str,
    /// Classes and styles for this page, from `page.landing "Hi" { ... }`.
    pub look: &'a Node,
    /// Hide the top bar.
    pub bare: bool,
    /// Text for the footer: `None` for the usual one, empty for no footer.
    pub footer: Option<&'a str>,
    pub body: &'a [Node],
}

/// Built-in SVG favicon tinted with the app's accent color.
pub fn favicon_svg(accent: &str) -> String {
    let color = if accent.starts_with('#')
        && accent.len() == 7
        && accent[1..].chars().all(|c| c.is_ascii_hexdigit())
    {
        accent
    } else {
        "#7c3aed"
    };
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 64 64'><rect width='64' height='64' rx='16' fill='{color}'/><path d='M32 12l4.8 15.2L52 32l-15.2 4.8L32 52l-4.8-15.2L12 32l15.2-4.8z' fill='#fff'/></svg>"
    )
}

/// URL-encoded `data:image/svg+xml` URI so browsers never 404 on the favicon.
pub fn favicon_data_uri(accent: &str) -> String {
    let svg = favicon_svg(accent);
    svg.replace('#', "%23")
        .replace('<', "%3C")
        .replace('>', "%3E")
        .replace('"', "%22")
}

/// A whole HTML document: the stylesheet, the nav bar and the page.
pub fn document(s: &Shell) -> String {
    let mut out = String::with_capacity(8192);
    let title = if s.title.is_empty() || s.title == s.app_name {
        escape(s.app_name)
    } else {
        format!("{} · {}", escape(s.title), escape(s.app_name))
    };
    let icon = favicon_data_uri(s.accent);
    let theme = escape(s.accent);
    out.push_str(&format!("<!doctype html><html lang=\"{}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">", if s.language.is_empty() { "en".into() } else { escape(s.language) }));
    let page = if s.title.is_empty() {
        s.app_name
    } else {
        s.title
    };
    for (kind, name, content) in [
        ("name", "description", s.description),
        ("property", "og:title", page),
        ("property", "og:site_name", s.app_name),
        ("property", "og:description", s.description),
        ("property", "og:image", s.image),
    ] {
        if !content.is_empty() {
            let content = escape(content);
            out.push_str(&format!("<meta {kind}=\"{name}\" content=\"{content}\">"));
        }
    }
    out.push_str(&format!(
        "<meta name=\"theme-color\" content=\"{theme}\"><link rel=\"icon\" type=\"image/svg+xml\" href=\"data:image/svg+xml,{icon}\"><title>{title}</title><style>{}</style></head><body{}>",
        s.css,
        look("", s.look)
    ));
    if !s.bare {
        bar(s, &mut out);
    }
    out.push_str("<main class=\"wrap\">");
    if let Some(f) = s.flash {
        out.push_str(&format!("<div class=\"alert success\">{}</div>", escape(f)));
    }
    render(s.body, &mut out);
    out.push_str("</main>");
    match s.footer {
        Some("") => {}
        Some(text) => out.push_str(&format!(
            "<footer class=\"wrap muted small\">{}</footer>",
            escape(text)
        )),
        None => out.push_str(&format!(
            "<footer class=\"wrap muted small\">{} · built with Rebecca</footer>",
            escape(s.app_name)
        )),
    }
    out.push_str("</body></html>");
    out
}

fn bar(s: &Shell, out: &mut String) {
    out.push_str(&format!("<nav class=\"top\"><div class=\"wrap\"><a class=\"brand\" href=\"/\">{}</a><div class=\"links\">", escape(s.app_name)));
    for (label, href) in s.nav {
        out.push_str(&format!(
            "<a href=\"{}\">{}</a>",
            safe_url(href),
            escape(label)
        ));
    }
    if s.auth {
        match s.user {
            Some(email) => out.push_str(&format!(
                "<span class=\"who\">{}</span><form method=\"post\" action=\"/logout\"><input type=\"hidden\" name=\"_csrf\" value=\"{}\"><button class=\"linkish\">Log out</button></form>",
                escape(email),
                escape(s.csrf)
            )),
            None => out.push_str("<a href=\"/login\">Log in</a><a class=\"btn small\" href=\"/signup\">Sign up</a>"),
        }
    }
    out.push_str("</div></div></nav>");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_fields_take_decimals() {
        let field = Node::new("field")
            .attr("name", "price")
            .attr("type", "number");
        let mut out = String::new();
        render(
            &[Node {
                children: vec![field],
                ..Node::new("form")
            }],
            &mut out,
        );
        assert!(out.contains("step=\"any\""), "{out}");
        assert!(out.contains("name=\"_numbers\" value=\"price\""), "{out}");
    }

    #[test]
    fn escapes_text_and_blocks_javascript_urls() {
        let mut out = String::new();
        render(
            &[Node::text("link", "<b>hi</b>").attr("href", "javascript:alert(1)")],
            &mut out,
        );
        assert_eq!(out, "<a href=\"#\">&lt;b&gt;hi&lt;/b&gt;</a>");
    }
}
