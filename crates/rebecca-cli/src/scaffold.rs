//! `rebecca new` and `rebecca generate`: write chill-mode app code the way Rails generators do.

use std::fs;
use std::path::{Path, PathBuf};

use rebecca_core::chill::parser::FIELD_TYPES;

pub struct Field {
    pub name: String,
    pub ty: String,
    pub required: bool,
    pub unique: bool,
}

/// `title:text:required` or `email:email:unique` or `body`.
pub fn parse_field(spec: &str) -> Result<Field, String> {
    let mut parts = spec.split(':');
    let name = parts.next().unwrap_or_default().to_string();
    if name.is_empty()
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || name.starts_with(|c: char| c.is_ascii_digit())
    {
        return Err(format!(
            "`{spec}` isn't a field. Write fields like title:text or price:number:required."
        ));
    }
    let ty = parts.next().unwrap_or("text").to_string();
    if !FIELD_TYPES.contains(&ty.as_str()) && !ty.starts_with(|c: char| c.is_ascii_uppercase()) {
        return Err(format!(
            "`{ty}` isn't a field type. Use {}, or a model name like User.",
            FIELD_TYPES.join(", ")
        ));
    }
    let mut f = Field {
        name,
        ty,
        required: false,
        unique: false,
    };
    for opt in parts {
        match opt {
            "required" => f.required = true,
            "unique" => f.unique = true,
            other => {
                return Err(format!(
                    "`{other}` isn't a field option. Use required or unique."
                ))
            }
        }
    }
    Ok(f)
}

pub fn plural(word: &str) -> String {
    if word.ends_with('y')
        && !word.ends_with("ey")
        && !word.ends_with("ay")
        && !word.ends_with("oy")
    {
        format!("{}ies", &word[..word.len() - 1])
    } else if word.ends_with('s')
        || word.ends_with('x')
        || word.ends_with("ch")
        || word.ends_with("sh")
    {
        format!("{word}es")
    } else {
        format!("{word}s")
    }
}

fn snake(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

fn words(name: &str) -> String {
    snake(name).replace('_', " ")
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

fn model_name(raw: &str) -> Result<String, String> {
    let name = capitalize(raw);
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(format!(
            "`{raw}` isn't a good model name. Use one word, like Post or TodoItem."
        ));
    }
    Ok(name)
}

fn write_new(path: &Path, contents: &str, made: &mut Vec<String>) -> Result<(), String> {
    if path.exists() {
        return Err(format!(
            "{} already exists, so I left it alone.",
            path.display()
        ));
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(path, contents).map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
    made.push(path.display().to_string());
    Ok(())
}

pub fn app_has_auth(root: &Path) -> bool {
    rebecca_core::chill::web::app_files(root)
        .iter()
        .any(|p| fs::read_to_string(p).is_ok_and(|s| s.lines().any(|l| l.trim() == "auth")))
}

pub fn new_app(name: &str) -> Result<Vec<String>, String> {
    let root = PathBuf::from(name);
    if root.exists() {
        return Err(format!("{name} already exists. Pick another name."));
    }
    let title = capitalize(
        &name
            .rsplit('/')
            .next()
            .unwrap_or(name)
            .replace(['-', '_'], " "),
    );
    let mut made = Vec::new();
    write_new(
        &root.join("app.rebecca"),
        &format!(
            r##"#define CHILL

app({{ name: "{title}", color: "purple" }})
nav("Home", "/")
nav("About", "/about")

model Counter {{
  count: number
  clicks: number
}}

fn load_counter() {{
  $c = Counter.first()
  unless $c {{
    return {{ count: 0, clicks: 0 }}
  }}
  return $c
}}

fn mood($count) {{
  if $count < 0 {{ return "Negative vibes" }}
  if $count == 0 {{ return "Ready to click" }}
  if $count < 10 {{ return "Warming up" }}
  if $count < 25 {{ return "Getting spicy" }}
  if $count < 50 {{ return "On fire" }}
  return "Certified Rebecca Enjoyer"
}}

get "/" {{
  $counter = load_counter()
  $count = $counter.count
  $clicks = $counter.clicks
  $goal = 25
  $bar = $count > 0 ? ($count % $goal == 0 ? $goal : $count % $goal) : 0
  $tone = $count < 0 ? "danger" : ($count >= 10 ? "success" : "")

  page("Home") {{
    hero("{title}", "Full-stack Rebecca: persistent database, CSRF-protected forms, mobile-responsive layout, and zero JavaScript.") {{
      row {{
        badge("Zero JS · Persistent DB", "success")
        button("About", "/about", "ghost")
      }}
    }}

    card {{
      row {{
        subheading("Persistent Counter")
        badge(mood($count), $tone)
      }}
      progress($bar, $goal, "Progress to next milestone")
      row {{
        form("/count?by=-5") {{ submit("−5", "ghost") }}
        form("/count?by=-1") {{ submit("−1", "ghost") }}
        form("/count?by=reset") {{ submit("Reset", "ghost") }}
        form("/count?by=1") {{ submit("+1") }}
        form("/count?by=5") {{ submit("+5") }}
      }}
      small("Refresh the page or restart the server — every click is persisted to db/app.log.")
    }}

    grid {{
      stat("Current count", str($count))
      stat("Total clicks", str($clicks))
      stat("Current time", date(now(), "%H:%M"))
      stat("Stack", "Zero JS")
    }}

    spacer()

    grid {{
      card {{
        subheading("Add a resource")
        muted("Run: rebecca generate resource Post title:text:required body:longtext")
      }}
      card {{
        subheading("Turn on login")
        muted("Run: rebecca generate auth")
      }}
      card {{
        subheading("Open the TUI IDE")
        muted("Run: rebecca edit — file tree, tabs, fuzzy finder, routes & DB panel.")
      }}
    }}
  }}
}}

post "/count" {{
  $existing = Counter.first()
  $cur = $existing ? $existing.count : 0
  $clicks = $existing ? $existing.clicks + 1 : 1
  $by = $query.by

  if $by == "reset" {{
    $next = 0
  }} else {{
    $delta = num($by)
    $next = $delta != null ? $cur + $delta : $cur + 1
  }}

  if $existing {{
    Counter.update($existing.id, {{ count: $next, clicks: $clicks }})
  }} else {{
    Counter.create({{ count: $next, clicks: $clicks }})
  }}

  redirect("/")
}}

get "/about" {{
  page("About") {{
    heading("About {title}")
    text("Rebecca apps are just .rebecca files. Routes, pages, forms, uploads, auth and data — all in one zero-dependency language.")
    card {{
      subheading("Why no JavaScript?")
      muted("Every button on the home page submits a CSRF-protected POST to the server, persists to db/app.log, and redirects back in ~1ms. It works on every phone and browser.")
    }}
    spacer()
    button("Back home", "/")
  }}
}}
"##
        ),
        &mut made,
    )?;
    write_new(&root.join(".gitignore"), "db/\n", &mut made)?;
    write_new(&root.join("public/.keep"), "", &mut made)?;
    fs::create_dir_all(root.join("app")).map_err(|e| e.to_string())?;
    let _ = std::process::Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["init", "-q"])
        .status();
    Ok(made)
}

pub fn generate_auth(root: &Path) -> Result<Vec<String>, String> {
    let app = root.join("app.rebecca");
    let text = fs::read_to_string(&app).map_err(|_| {
        format!(
            "There's no app.rebecca in {}. Run `rebecca new <name>` first.",
            root.display()
        )
    })?;
    if text.lines().any(|l| l.trim() == "auth") {
        return Err("Login is already on (app.rebecca has `auth`).".into());
    }
    let mut lines: Vec<&str> = text.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.trim() == "#define CHILL")
        .map_or(0, |i| i + 1);
    lines.insert(at, "");
    lines.insert(at + 1, "auth");
    fs::write(&app, lines.join("\n") + "\n").map_err(|e| e.to_string())?;
    Ok(vec![format!(
        "{} (added `auth`: /signup, /login and /logout now work)",
        app.display()
    )])
}

pub fn generate_page(root: &Path, raw: &str) -> Result<Vec<String>, String> {
    let name = snake(raw);
    let title = capitalize(&words(raw));
    let mut made = Vec::new();
    write_new(
        &root.join("app").join(format!("{name}.rebecca")),
        &format!(
            r#"#define CHILL

get "/{path}" {{
  page("{title}") {{
    heading("{title}")
    text("This page lives in app/{name}.rebecca.")
  }}
}}
"#,
            path = name.replace('_', "-")
        ),
        &mut made,
    )?;
    Ok(made)
}

fn model_block(name: &str, fields: &[Field], owner: bool) -> String {
    let mut s = format!("model {name} {{\n");
    for f in fields {
        s.push_str(&format!(
            "  {}: {}{}{}\n",
            f.name,
            f.ty,
            if f.required { " required" } else { "" },
            if f.unique { " unique" } else { "" }
        ));
    }
    if owner && !fields.iter().any(|f| f.ty == "User") {
        s.push_str("  owner: User\n");
    }
    s.push_str("}\n");
    s
}

pub fn generate_model(root: &Path, raw: &str, fields: &[Field]) -> Result<Vec<String>, String> {
    let name = model_name(raw)?;
    let mut made = Vec::new();
    write_new(
        &root.join("app").join(format!("{}.rebecca", snake(&name))),
        &format!("#define CHILL\n\n{}", model_block(&name, fields, false)),
        &mut made,
    )?;
    Ok(made)
}

pub fn generate_resource(root: &Path, raw: &str, fields: &[Field]) -> Result<Vec<String>, String> {
    if fields.is_empty() {
        return Err("Give the resource some fields, like: rebecca generate resource Post title:text:required body:longtext".into());
    }
    let name = model_name(raw)?;
    let auth = app_has_auth(root);
    let one = snake(&name);
    let many = plural(&one);
    let path = format!("/{}", many.replace('_', "-"));
    let label = words(&name);
    let labels = plural(&label);
    let title_field = fields
        .iter()
        .find(|f| matches!(f.ty.as_str(), "text" | "email" | "url"))
        .map(|f| f.name.clone());
    let title_of = |v: &str| {
        title_field
            .as_ref()
            .map(|t| format!("${v}.{t}"))
            .unwrap_or_else(|| format!("\"{} #{{${v}.id}}\"", capitalize(&label)))
    };
    let summary = fields
        .iter()
        .find(|f| f.ty == "longtext")
        .map(|f| f.name.clone());
    let guard = if auth { "  require_login()\n" } else { "" };
    let mine = |v: &str| {
        if auth {
            format!("  if ${v}.owner.id != current_user().id {{\n    redirect(\"{path}\", \"That isn't yours.\")\n  }}\n")
        } else {
            String::new()
        }
    };
    let set_owner = if auth {
        "  $form.owner = current_user()\n"
    } else {
        ""
    };

    let mut details = String::new();
    for f in fields {
        if Some(&f.name) == title_field.as_ref() {
            continue;
        }
        let line = match f.ty.as_str() {
            "longtext" => format!("    text(${one}.{})\n", f.name),
            "bool" => format!("    badge(${one}.{n} ? \"{l}\" : \"Not {low}\", ${one}.{n} ? \"success\" : \"\")\n", n = f.name, l = capitalize(&words(&f.name)), low = words(&f.name)),
            "url" => format!("    link(${one}.{n}, ${one}.{n})\n", n = f.name),
            "password" => continue,
            ty if ty.starts_with(|c: char| c.is_ascii_uppercase()) => format!("    muted(\"{}: {{${one}.{}.id}}\")\n", capitalize(&words(&f.name)), f.name),
            _ => format!("    muted(\"{}: {{${one}.{}}}\")\n", capitalize(&words(&f.name)), f.name),
        };
        details.push_str(&line);
    }
    let card_summary = summary
        .as_ref()
        .map(|s| format!("          muted(truncate(${one}.{s}, 120))\n"))
        .unwrap_or_default();
    let owner_line = if auth {
        format!("    small(\"Added by {{${one}.owner.email}} · {{ago(${one}.created_at)}}\")\n")
    } else {
        format!("    small(\"Added {{ago(${one}.created_at)}}\")\n")
    };
    let edit_buttons = if auth {
        format!("    if logged_in() and ${one}.owner.id == current_user().id {{\n      row {{\n        button(\"Edit\", \"{path}/{{${one}.id}}/edit\", \"ghost\")\n        form(\"{path}/{{${one}.id}}/delete\") {{ submit(\"Delete\", \"danger\") }}\n      }}\n    }}\n")
    } else {
        format!("    row {{\n      button(\"Edit\", \"{path}/{{${one}.id}}/edit\", \"ghost\")\n      form(\"{path}/{{${one}.id}}/delete\") {{ submit(\"Delete\", \"danger\") }}\n    }}\n")
    };

    let code = format!(
        r#"#define CHILL

{model}
// Every {label}, newest first
get "{path}" {{
  ${many} = {name}.latest()
  page("{Labels}") {{
    row {{
      heading("{Labels}")
      button("New {label}", "{path}/new")
    }}
    if len(${many}) == 0 {{
      empty("No {labels} yet. Add the first one.")
    }}
    grid {{
      for ${one} in ${many} {{
        card {{
          subheading({card_title})
{card_summary}          link("Open", "{path}/{{${one}.id}}")
        }}
      }}
    }}
  }}
}}

get "{path}/new" {{
{guard}  page("New {label}") {{
    heading("New {label}")
    form({name}, "{path}")
  }}
}}

post "{path}" {{
{guard}{set_owner}  ${one} = {name}.create($form)
  if ${one}.errors {{
    status(422)
    page("New {label}") {{
      heading("New {label}")
      form({name}, "{path}", ${one})
    }}
    return
  }}
  redirect("{path}/{{${one}.id}}", "{Label} created.")
}}

get "{path}/:id" {{
  ${one} = {name}.find($id)
  unless ${one} {{
    not_found()
  }}
  page({show_title}) {{
    heading({show_title})
{details}{owner_line}{edit_buttons}    link("All {labels}", "{path}")
  }}
}}

get "{path}/:id/edit" {{
{guard}  ${one} = {name}.find($id)
  unless ${one} {{
    not_found()
  }}
{mine_edit}  page("Edit {label}") {{
    heading("Edit {label}")
    form({name}, "{path}/{{${one}.id}}", ${one})
  }}
}}

post "{path}/:id" {{
{guard}  ${one} = {name}.find($id)
  unless ${one} {{
    not_found()
  }}
{mine_update}  $saved = {name}.update(${one}.id, $form)
  if $saved.errors {{
    status(422)
    page("Edit {label}") {{
      heading("Edit {label}")
      form({name}, "{path}/{{${one}.id}}", $saved)
    }}
    return
  }}
  redirect("{path}/{{${one}.id}}", "Saved.")
}}

post "{path}/:id/delete" {{
{guard}  ${one} = {name}.find($id)
  unless ${one} {{
    not_found()
  }}
{mine_delete}  {name}.delete(${one}.id)
  redirect("{path}", "{Label} deleted.")
}}
"#,
        model = model_block(&name, fields, auth),
        Labels = capitalize(&labels),
        Label = capitalize(&label),
        card_title = title_of(&one),
        show_title = title_of(&one),
        mine_edit = mine(&one),
        mine_update = mine(&one),
        mine_delete = mine(&one),
    );
    let mut made = Vec::new();
    write_new(
        &root.join("app").join(format!("{many}.rebecca")),
        &code,
        &mut made,
    )?;
    if let Some(note) = add_nav(root, &capitalize(&labels), &path)? {
        made.push(note);
    }
    Ok(made)
}

/// Add `nav("Posts", "/posts")` to app.rebecca so the new pages show up in the top bar.
fn add_nav(root: &Path, label: &str, path: &str) -> Result<Option<String>, String> {
    let app = root.join("app.rebecca");
    let Ok(text) = fs::read_to_string(&app) else {
        return Ok(None);
    };
    let line = format!("nav(\"{label}\", \"{path}\")");
    if text.contains(&line) {
        return Ok(None);
    }
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let at = lines
        .iter()
        .rposition(|l| {
            l.trim_start().starts_with("nav(")
                || l.trim_start().starts_with("app(")
                || l.trim() == "auth"
                || l.trim() == "#define CHILL"
        })
        .map_or(0, |i| i + 1);
    lines.insert(at, line);
    fs::write(&app, lines.join("\n") + "\n").map_err(|e| e.to_string())?;
    Ok(Some(format!(
        "{} (added a nav link to {path})",
        app.display()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rebecca_core::chill::parser::parse;

    fn temp() -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "rebecca-scaffold-{}",
            rebecca_core::chill::crypto::token()
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn generated_code_parses_with_and_without_auth() {
        for auth in [false, true] {
            let dir = temp();
            let app = dir.join("blog");
            new_app(app.to_str().unwrap()).unwrap();
            if auth {
                generate_auth(&app).unwrap();
            }
            let fields: Vec<Field> = [
                "title:text:required",
                "body:longtext",
                "published:bool",
                "rating:number",
                "website:url",
            ]
            .iter()
            .map(|f| parse_field(f).unwrap())
            .collect();
            generate_resource(&app, "post", &fields).unwrap();
            generate_page(&app, "Contact").unwrap();
            generate_model(&app, "Tag", &[parse_field("name:text:unique").unwrap()]).unwrap();
            for f in rebecca_core::chill::web::app_files(&app) {
                let src = fs::read_to_string(&f).unwrap();
                let parsed = parse(&src);
                assert!(
                    parsed.errors.is_empty(),
                    "{}: {:?}\n{src}",
                    f.display(),
                    parsed.errors
                );
            }
            assert!(fs::read_to_string(app.join("app.rebecca"))
                .unwrap()
                .contains("nav(\"Posts\", \"/posts\")"));
            fs::remove_dir_all(dir).ok();
        }
    }

    #[test]
    fn starter_app_counter_renders_updates_and_serves_favicon() {
        use rebecca_core::chill::web::{App, Request};
        let dir = temp();
        let app_dir = dir.join("counterdemo");
        new_app(app_dir.to_str().unwrap()).unwrap();
        assert!(app_dir.join(".git").exists(), "new_app should run git init");

        let app = App::open(&app_dir, true).expect("starter app opens cleanly");
        let get_home = |cookie: &Option<String>| {
            let headers = cookie
                .as_ref()
                .map(|c| vec![("Cookie".into(), format!("rb_session={c}"))])
                .unwrap_or_default();
            app.handle(&Request {
                method: "GET".into(),
                path: "/".into(),
                query: vec![],
                headers,
                body: vec![],
            })
        };

        let r0 = get_home(&None);
        assert_eq!(r0.status, 200);
        let cookie = r0
            .headers
            .iter()
            .find(|(k, _)| k == "Set-Cookie")
            .map(|(_, v)| {
                v.trim_start_matches("rb_session=")
                    .split(';')
                    .next()
                    .unwrap()
                    .to_string()
            });
        let html0 = String::from_utf8(r0.body).unwrap();
        assert!(html0.contains("Persistent Counter"), "{html0}");
        assert!(html0.contains("rel=\"icon\""), "{html0}");
        assert!(html0.contains("Ready to click"), "{html0}");
        assert!(html0.contains("role=\"progressbar\""), "{html0}");
        let at = html0.find("name=\"_csrf\" value=\"").unwrap() + 20;
        let csrf = &html0[at..at + 64];

        // POST /count?by=5 -> count becomes 5, clicks becomes 1
        let r1 = app.handle(&Request {
            method: "POST".into(),
            path: "/count".into(),
            query: vec![("by".into(), "5".into())],
            headers: vec![(
                "Cookie".into(),
                format!("rb_session={}", cookie.as_deref().unwrap()),
            )],
            body: format!("_csrf={csrf}").into_bytes(),
        });
        assert_eq!(r1.status, 303);

        let html1 = String::from_utf8(get_home(&cookie).body).unwrap();
        assert!(html1.contains(">5</span>"), "{html1}");
        assert!(html1.contains("Warming up"), "{html1}");

        // Favicon returns 200 SVG
        let fav = app.handle(&Request {
            method: "GET".into(),
            path: "/favicon.ico".into(),
            query: vec![],
            headers: vec![],
            body: vec![],
        });
        assert_eq!(fav.status, 200);
        assert_eq!(fav.content_type, "image/svg+xml");

        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn field_specs() {
        let f = parse_field("email:email:unique:required").unwrap();
        assert!(f.unique && f.required && f.ty == "email");
        assert!(parse_field("x:blob").is_err());
        assert_eq!(plural("story"), "stories");
        assert_eq!(plural("box"), "boxes");
    }
}
