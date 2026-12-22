//! Page elements built by Rebecca code, rendered to HTML with a built-in stylesheet.
//! Apps never write HTML, CSS or JavaScript: everything here is escaped and styled for them.

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Node {
    pub kind: &'static str,
    pub attrs: Vec<(&'static str, String)>,
    pub text: String,
    pub children: Vec<Node>,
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

fn wrap(tag: &str, class: &str, n: &Node, out: &mut String) {
    if class.is_empty() {
        out.push_str(&format!("<{tag}>"));
    } else {
        out.push_str(&format!("<{tag} class=\"{class}\">"));
    }
    children(n, out);
    out.push_str(&format!("</{tag}>"));
}

fn render_node(n: &Node, out: &mut String) {
    match n.kind {
        "heading" => wrap("h1", "", n, out),
        "subheading" => wrap("h2", "", n, out),
        "text" => wrap("p", "", n, out),
        "muted" => wrap("p", "muted", n, out),
        "small" => wrap("p", "small muted", n, out),
        "strong" => wrap("strong", "", n, out),
        "code" => {
            out.push_str("<pre><code>");
            out.push_str(&escape(&n.text));
            out.push_str("</code></pre>");
        }
        "quote" => wrap("blockquote", "", n, out),
        "card" => wrap("div", "card", n, out),
        "grid" => wrap("div", "grid", n, out),
        "row" => wrap("div", "row", n, out),
        "stack" => wrap("div", "stack", n, out),
        "box" => wrap("div", "box", n, out),
        "narrow" => wrap("div", "narrow", n, out),
        "list" => wrap("ul", "list", n, out),
        "item" => wrap("li", "", n, out),
        "badge" => wrap("span", &format!("badge {}", n.get("tone")), n, out),
        "empty" => wrap("div", "empty", n, out),
        "spacer" => out.push_str("<div class=\"spacer\"></div>"),
        "divider" => out.push_str("<hr>"),
        "section" => {
            let id = n.get("id");
            if id.is_empty() {
                out.push_str("<section class=\"section\">");
            } else {
                out.push_str(&format!(
                    "<section id=\"{}\" class=\"section\">",
                    escape(id)
                ));
            }
            if !n.get("title").is_empty() {
                out.push_str(&format!("<h2>{}</h2>", escape(n.get("title"))));
            }
            children(n, out);
            out.push_str("</section>");
        }
        "hero" => {
            out.push_str("<header class=\"hero\">");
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
                "<div class=\"stat\"><span class=\"stat-value\">{}</span><span class=\"stat-label\">{}</span></div>",
                escape(n.get("value")),
                escape(&n.text)
            ));
        }
        "progress" => {
            let pct = escape(n.get("value"));
            let raw = escape(n.get("raw"));
            let max = escape(n.get("max"));
            out.push_str("<div class=\"progress-wrap\">");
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
                "<span class=\"avatar\" title=\"{}\">{}</span>",
                escape(&n.text),
                escape(&initials)
            ));
        }
        "link" => out.push_str(&format!(
            "<a href=\"{}\"{}>{}</a>",
            safe_url(n.get("href")),
            if n.get("inline").is_empty() {
                ""
            } else {
                " class=\"inline-link\""
            },
            escape(&n.text)
        )),
        "button" => out.push_str(&format!(
            "<a class=\"btn {}\" href=\"{}\">{}</a>",
            escape(n.get("tone")),
            safe_url(n.get("href")),
            escape(&n.text)
        )),
        "image" => out.push_str(&format!(
            "<img src=\"{}\" alt=\"{}\" loading=\"lazy\">",
            safe_url(n.get("src")),
            escape(n.get("alt"))
        )),
        "table" => {
            out.push_str("<div class=\"table-wrap\"><table>");
            render(&n.children, out);
            out.push_str("</table></div>");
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
            out.push_str(&format!(
                "<form method=\"post\" action=\"{}\"{enctype} class=\"form\">",
                safe_url(n.get("action"))
            ));
            out.push_str(&format!(
                "<input type=\"hidden\" name=\"_csrf\" value=\"{}\">",
                escape(n.get("csrf"))
            ));
            if !n.get("method").is_empty() {
                out.push_str(&format!(
                    "<input type=\"hidden\" name=\"_method\" value=\"{}\">",
                    escape(n.get("method"))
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
                "<label class=\"field{}\"><span>{}</span>",
                if err.is_empty() { "" } else { " invalid" },
                escape(&n.text)
            ));
            match n.get("control") {
                "textarea" => out.push_str(&format!("<textarea name=\"{name}\" rows=\"6\">{}</textarea>", escape(n.get("value")))),
                "checkbox" => out.push_str(&format!(
                    "<input type=\"hidden\" name=\"{name}\" value=\"false\"><input type=\"checkbox\" name=\"{name}\" value=\"true\"{}>",
                    if n.get("value") == "true" { " checked" } else { "" }
                )),
                "select" => {
                    out.push_str(&format!("<select name=\"{name}\">"));
                    for opt in &n.children {
                        let sel = if opt.text == n.get("value") { " selected" } else { "" };
                        out.push_str(&format!("<option{sel}>{}</option>", escape(&opt.text)));
                    }
                    out.push_str("</select>");
                }
                _ => {
                    let value = if ty == "password" { String::new() } else { escape(n.get("value")) };
                    let req = if n.get("required") == "true" { " required" } else { "" };
                    out.push_str(&format!("<input type=\"{ty}\" name=\"{name}\" value=\"{value}\"{req}>"));
                }
            }
            if !err.is_empty() {
                out.push_str(&format!("<small class=\"error\">{}</small>", escape(err)));
            }
            out.push_str("</label>");
        }
        "submit" => out.push_str(&format!(
            "<button class=\"btn {}\" type=\"submit\">{}</button>",
            escape(n.get("tone")),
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
    out.push_str("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">");
    out.push_str(&format!(
        "<meta name=\"theme-color\" content=\"{theme}\"><link rel=\"icon\" type=\"image/svg+xml\" href=\"data:image/svg+xml,{icon}\"><title>{title}</title><style>:root{{--accent:{theme}}}{CSS}</style></head><body>"
    ));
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
    out.push_str("</div></div></nav><main class=\"wrap\">");
    if let Some(f) = s.flash {
        out.push_str(&format!("<div class=\"alert success\">{}</div>", escape(f)));
    }
    render(s.body, &mut out);
    out.push_str(&format!(
        "</main><footer class=\"wrap muted small\">{} · built with Rebecca</footer></body></html>",
        escape(s.app_name)
    ));
    out
}

pub const CSS: &str = r#"
*{box-sizing:border-box}html{-webkit-text-size-adjust:100%;scroll-behavior:smooth}
body{margin:0;font:16px/1.6 ui-sans-serif,system-ui,-apple-system,"Segoe UI",Roboto,sans-serif;color:#1c1b22;background:#f7f7fa}
:root{--bg:#f7f7fa;--card:#fff;--line:#e5e4ec;--muted:#6b6878;--ink:#1c1b22;--soft:color-mix(in srgb,var(--accent) 12%,transparent)}
@media (prefers-color-scheme:dark){:root{--bg:#121117;--card:#1b1a22;--line:#2c2a36;--muted:#a19dae;--ink:#ecebf2}body{color:var(--ink);background:var(--bg)}}
.wrap{max-width:1040px;margin:0 auto;padding:0 20px}main.wrap{padding-top:28px;padding-bottom:48px;min-height:70vh}
a{color:var(--accent)}h1{font-size:2.1rem;line-height:1.15;letter-spacing:-.02em;margin:.2em 0 .5em}h2{font-size:1.35rem;margin:1.4em 0 .6em}
p{margin:.4em 0 .9em}.muted{color:var(--muted)}.small{font-size:.875rem}.lead{font-size:1.15rem;color:var(--muted);max-width:42em}
nav.top{background:color-mix(in srgb,var(--card) 92%,transparent);backdrop-filter:blur(10px);border-bottom:1px solid var(--line);position:sticky;top:0;z-index:5}
nav.top .wrap{display:flex;align-items:center;justify-content:space-between;gap:14px;min-height:60px;flex-wrap:wrap;padding-top:8px;padding-bottom:8px}
.brand{font-weight:800;font-size:1.1rem;color:var(--ink);text-decoration:none;letter-spacing:-.01em}
.links{display:flex;align-items:center;gap:16px;flex-wrap:wrap}.links a{color:var(--ink);text-decoration:none;font-weight:500}.links a:hover{color:var(--accent)}
.links form{margin:0}.who{color:var(--muted);font-size:.9rem}
.linkish{background:none;border:0;padding:0;font:inherit;font-weight:500;color:var(--ink);cursor:pointer}
.btn{display:inline-flex;align-items:center;justify-content:center;gap:6px;background:var(--accent);color:#fff!important;border:1px solid var(--accent);border-radius:10px;padding:.6em 1.15em;font:inherit;font-weight:600;text-decoration:none;cursor:pointer;touch-action:manipulation;transition:filter .15s,transform .15s}
.btn:hover{filter:brightness(1.08);transform:translateY(-1px)}.btn:active{transform:translateY(0)}.btn.small{padding:.35em .8em;font-size:.9rem}
.btn.ghost{background:transparent;color:var(--accent)!important;border-color:color-mix(in srgb,var(--accent) 45%,var(--line))}.btn.danger{background:#d6334a;border-color:#d6334a}
.card{background:var(--card);border:1px solid var(--line);border-radius:16px;padding:22px;box-shadow:0 1px 2px rgba(0,0,0,.04);transition:border-color .15s,box-shadow .15s}
.card:hover{border-color:color-mix(in srgb,var(--accent) 30%,var(--line));box-shadow:0 6px 20px -12px rgba(0,0,0,.18)}
.card>:first-child{margin-top:0}.card>:last-child{margin-bottom:0}.card h1,.card h2{font-size:1.2rem;margin:.1em 0 .4em}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,240px),1fr));gap:18px;margin:16px 0}
.row{display:flex;flex-wrap:wrap;align-items:center;gap:10px;margin:12px 0}.row>h1,.row>h2{margin:0;flex:1;min-width:140px}.row .form{display:inline-flex;margin:0;max-width:none;gap:0}.inline-link{margin-left:.35em}.stack{display:grid;gap:14px;margin:12px 0}
.narrow{max-width:440px;margin:24px auto}.box{padding:16px;border-radius:12px;background:var(--soft)}.spacer{height:24px}hr{border:0;border-top:1px solid var(--line);margin:28px 0}
.section{margin:28px 0}
.hero{padding:44px 32px;margin-bottom:24px;border-radius:20px;background:radial-gradient(circle at top right,color-mix(in srgb,var(--accent) 18%,transparent),transparent 58%),var(--card);border:1px solid var(--line)}
.hero h1{font-size:clamp(2rem,5.5vw,3.3rem);margin:.15em 0 .35em}
.list{padding-left:1.2em}.list li{margin:.3em 0}
.badge{display:inline-block;font-size:.78rem;font-weight:600;padding:.2em .75em;border-radius:99px;background:var(--soft);color:var(--accent)}
.badge.success{background:#e3f6ea;color:#18794e}.badge.danger{background:#fde7ea;color:#c22f45}.badge.warning{background:#fff4d6;color:#946200}
.alert{padding:12px 16px;border-radius:12px;margin:0 0 18px;background:var(--soft);border:1px solid color-mix(in srgb,var(--accent) 30%,transparent)}
.alert.success{background:#e3f6ea;border-color:#b5e5c7;color:#14593a}.alert.danger{background:#fde7ea;border-color:#f6bcc5;color:#8d1d2f}.alert.warning{background:#fff4d6;border-color:#f3dc9b;color:#6b4a00}
.empty{text-align:center;padding:40px 20px;border:2px dashed var(--line);border-radius:16px;color:var(--muted)}
.stat{display:flex;flex-direction:column;padding:18px;background:var(--card);border:1px solid var(--line);border-radius:14px}
.stat-value{font-size:clamp(1.6rem,4vw,2.1rem);font-weight:800;letter-spacing:-.02em;font-variant-numeric:tabular-nums}.stat-label{color:var(--muted);font-size:.9rem}
.progress-wrap{display:grid;gap:8px;margin:14px 0}.progress-label{display:flex;justify-content:space-between;gap:12px;font-size:.9rem;font-weight:600;font-variant-numeric:tabular-nums}
.progress-track{height:12px;border-radius:999px;background:var(--soft);overflow:hidden;border:1px solid color-mix(in srgb,var(--accent) 20%,transparent)}
.progress-fill{height:100%;border-radius:999px;background:linear-gradient(90deg,var(--accent),color-mix(in srgb,var(--accent) 62%,#ec4899));transition:width .25s ease}
.avatar{display:inline-grid;place-items:center;width:36px;height:36px;border-radius:50%;background:var(--accent);color:#fff;font-weight:700;font-size:.85rem}
img{max-width:100%;border-radius:12px}pre{background:#16151c;color:#ecebf2;padding:14px 16px;border-radius:12px;overflow:auto;font-size:.9rem}
code{font-family:ui-monospace,SFMono-Regular,Menlo,Monaco,Consolas,monospace;font-size:.9em}
blockquote{margin:16px 0;padding:6px 18px;border-left:4px solid var(--accent);color:var(--muted)}
.table-wrap{overflow-x:auto;border:1px solid var(--line);border-radius:14px;background:var(--card)}table{border-collapse:collapse;width:100%}
th,td{text-align:left;padding:10px 14px;border-bottom:1px solid var(--line)}th{font-size:.85rem;color:var(--muted);font-weight:600}tr:last-child td{border-bottom:0}
.form{display:grid;gap:14px;max-width:560px;margin:12px 0}.field{display:grid;gap:6px;font-weight:600;font-size:.95rem}
.field input,.field textarea,.field select{font:inherit;font-weight:400;padding:.65em .8em;border:1px solid var(--line);border-radius:10px;background:var(--card);color:var(--ink)}
.field input:focus,.field textarea:focus,.field select:focus{outline:2px solid var(--soft);border-color:var(--accent)}
.field input[type=checkbox]{width:20px;height:20px;justify-self:start}.field.invalid input,.field.invalid textarea{border-color:#d6334a}
.error{color:#d6334a;font-weight:500}.form .btn{justify-self:start}
.debug{margin:18px 0;border:1px dashed #b38600;border-radius:12px;background:#fffbea;color:#4d3a00}.debug summary{padding:8px 14px;cursor:pointer;font-weight:600}.debug pre{margin:0;border-radius:0 0 12px 12px}
footer.wrap{padding:24px 20px 40px;border-top:1px solid var(--line)}
@media (prefers-color-scheme:dark){
.badge.success{background:#123322;color:#6ee7a8}.badge.danger{background:#3b1620;color:#fca5b5}.badge.warning{background:#3a2c09;color:#fcd34d}
.alert.success{background:#123322;border-color:#1e5638;color:#a7f3d0}.alert.danger{background:#3b1620;border-color:#6a2234;color:#fecdd3}.alert.warning{background:#3a2c09;border-color:#664d0f;color:#fde68a}
.debug{background:#2b230b;border-color:#8a6a00;color:#fde68a}
}
@media (max-width:640px){
.wrap{padding:0 14px}main.wrap{padding-top:18px;padding-bottom:36px}
nav.top .wrap{gap:10px;min-height:54px}.links{gap:12px;font-size:.95rem}
.hero{padding:28px 20px;border-radius:16px}.card{padding:18px;border-radius:14px}
.btn{min-height:44px;padding:.55em 1em}.row{gap:8px}.grid{gap:12px}
.stat{padding:14px}th,td{padding:8px 10px;font-size:.92rem}
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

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
