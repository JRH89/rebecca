//! `rebecca new` and `rebecca generate`: write chill-mode app code the way Rails generators do.

use std::fs;
use std::path::{Path, PathBuf};

use rebecca_core::chill::ast::{ModelDef, Stmt};
use rebecca_core::chill::parser::{parse, FIELD_TYPES};
use rebecca_core::chill::resource::{self, plural, snake};

const STARTER: &str = r##"#define CHILL

app { name: "APP_NAME" }
nav "Home", "/"
nav "About", "/about"

model Counter {
  count: number = 0
  clicks: number = 0
}

fn mood($count) {
  match {
    $count < 0 => "Negative vibes"
    $count == 0 => "Ready to click"
    $count < 10 => "Warming up"
    $count < 25 => "Getting spicy"
    $count < 50 => "On fire"
    else => "Certified Rebecca Enjoyer"
  }
}

get "/" {
  $counter = Counter.first() ?? { count: 0, clicks: 0 }

  page "Home" {
    hero.big.welcome "Hello from APP_NAME.", "Change this line, save the file, and watch the page update itself." {
      row {
        button.big "Read about it", to: "/about"
      }
    }

    card {
      row.between {
        subheading "Persistent Counter"
        badge mood($counter.count)
      }
      progress max(0, $counter.count) % 25, max: 25, label: "Next milestone"
      row {
        for $by in [-5, -1, 1, 5] {
          button $by > 0 ? "+{$by}" : $by, post: "/count?by={$by}", tone: $by < 0 ? "ghost" : ""
        }
        button "Reset", post: "/count?by=reset", tone: "ghost"
      }
      small "Every click is saved. Restart the server and it's still here."
    }

    grid {
      stat "Current count", $counter.count
      stat "Total clicks", $counter.clicks
      stat "Lines of CSS", 0
    }

    section "What next?" {
      columns 3 {
        card.next {
          strong "Save some data"
          "Describe a Note with model, then write resource Note. You get pages to list, add, edit and delete them."
        }
        card.next {
          strong "Change the look"
          "Open look.rebecca and try theme midnight. The command rebecca styles shows everything you can write."
        }
        card.next {
          strong "Let people log in"
          "Write the word auth on a line of its own. That's all of it."
        }
      }
    }
  }
}

post "/count" {
  $counter = Counter.first() ?? Counter.create({})
  $counter.update {
    count: $query.by == "reset" ? 0 : $counter.count + num($query.by),
    clicks: $counter.clicks + 1,
  }
  redirect "/"
}

get "/about" {
  page "About" {
    narrow {
      heading "About APP_NAME"
      "This whole app is a few .rebecca files: pages, data, forms and styles in one language."
      details "Where's the JavaScript?" { "There isn't any. Every button is a plain form that works on any browser." }
      details "Where's the database?" { "In db/app.log. It's a text file, so you can read it." }
      details "How do I see every command?" { "Run rebecca chill in a terminal." }
      spacer
      button "Back home", to: "/"
    }
  }
}
"##;

const LOOK: &str = r##"#define CHILL

// Everything about how the app looks. Run `rebecca styles` to see what you can write here.

theme {
  color: purple
  radius: 16
}

style welcome {
  background: gradient(purple, magenta)
  shadow: big
  button { background: white, color: ink, border: none }
}

style next {
  hover { lift: 4 }
}
"##;

const TESTS: &str = r##"#define CHILL

// Run these with `rebecca test`. Each one starts with an empty database.

test "clicking counts" {
  expect "Ready to click" in visit("/")
  send "/count?by=5"
  expect "Warming up" in visit("/")
  expect Counter.first().count == 5
}

test "every page works" {
  for $path in ["/", "/about"] {
    expect visit($path).status == 200
  }
}
"##;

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
    let starter = STARTER.replace("APP_NAME", &title);
    write_new(&root.join("app.rebecca"), &starter, &mut made)?;
    write_new(&root.join("look.rebecca"), LOOK, &mut made)?;
    write_new(&root.join("tests.rebecca"), TESTS, &mut made)?;
    write_new(&root.join(".gitignore"), "db/\nbuild/\n", &mut made)?;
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
  page "{title}" {{
    heading "{title}"
    "This page lives in app/{name}.rebecca."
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
    let model = model_block(&name, fields, auth);
    let def = models(&model).remove(0);
    let (path, label) = resource::path_and_label(&name);
    let mut made = Vec::new();
    write_new(
        &root
            .join("app")
            .join(format!("{}.rebecca", plural(&snake(&name)))),
        &format!("#define CHILL\n\n{model}\n{}", resource::code(&def, auth)),
        &mut made,
    )?;
    if let Some(note) = add_nav(root, &label, &path)? {
        made.push(note);
    }
    Ok(made)
}

fn models(source: &str) -> Vec<ModelDef> {
    parse(source)
        .program
        .into_iter()
        .filter_map(|s| match s {
            Stmt::Model(m) => Some(m),
            _ => None,
        })
        .collect()
}

/// Write out the pages behind `resource Post`, ready to edit. They take over from the built-in
/// ones, so the `resource` line can stay.
pub fn eject(root: &Path, raw: &str) -> Result<Vec<String>, String> {
    let name = model_name(raw)?;
    let found = rebecca_core::chill::web::app_files(root)
        .iter()
        .filter_map(|p| fs::read_to_string(p).ok())
        .flat_map(|text| models(&text))
        .find(|m| m.name == name);
    let Some(def) = found else {
        return Err(format!("There's no `model {name}` in this app."));
    };
    let mut made = Vec::new();
    write_new(
        &root
            .join("app")
            .join(format!("{}_pages.rebecca", snake(&name))),
        &format!(
            "#define CHILL\n\n{}",
            resource::code(&def, app_has_auth(root))
        ),
        &mut made,
    )?;
    // The new file answers those addresses now, so `resource Post` and its nav link go.
    let word = format!("resource {name}");
    for file in rebecca_core::chill::web::app_files(root) {
        let text = fs::read_to_string(&file).unwrap_or_default();
        if !text.lines().any(|l| l.trim() == word) {
            continue;
        }
        let kept: Vec<&str> = text.lines().filter(|l| l.trim() != word).collect();
        fs::write(&file, kept.join("\n") + "\n").map_err(|e| e.to_string())?;
        made.push(format!("{} (took out `{word}`)", file.display()));
        let (path, label) = resource::path_and_label(&name);
        made.extend(add_nav(root, &label, &path)?);
    }
    Ok(made)
}

/// Add `nav "Posts", "/posts"` to app.rebecca so the new pages show up in the top bar.
fn add_nav(root: &Path, label: &str, path: &str) -> Result<Option<String>, String> {
    let app = root.join("app.rebecca");
    let Ok(text) = fs::read_to_string(&app) else {
        return Ok(None);
    };
    let line = format!("nav \"{label}\", \"{path}\"");
    if text.contains(&line) || text.contains(&format!("nav(\"{label}\", \"{path}\")")) {
        return Ok(None);
    }
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let at = lines
        .iter()
        .rposition(|l| {
            let l = l.trim();
            // `app { ... }` over several lines can't have a line put inside it.
            ["nav ", "nav(", "app(", "app "]
                .iter()
                .any(|start| l.starts_with(start) && !l.ends_with(['{', '(']))
                || l == "auth"
                || l == "#define CHILL"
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
                .contains("nav \"Posts\", \"/posts\""));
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

    #[test]
    fn ejecting_a_resource_leaves_the_same_app() {
        let dir = temp();
        let app = dir.join("shop");
        new_app(app.to_str().unwrap()).unwrap();
        let songs = app.join("songs.rebecca");
        fs::write(
            &songs,
            "#define CHILL\nmodel Song { name: text required }\nresource Song\n",
        )
        .unwrap();
        let addresses = |app: &Path| {
            let app = rebecca_core::chill::web::App::open_for_tests(app)
                .unwrap_or_else(|e| panic!("{e}"));
            let mut all: Vec<_> = app.routes().into_iter().map(|(m, p, _)| (m, p)).collect();
            all.sort();
            all
        };
        let before = addresses(&app);
        eject(&app, "Song").unwrap();
        assert_eq!(addresses(&app), before);
        let left = fs::read_to_string(&songs).unwrap();
        assert_eq!(left, "#define CHILL\nmodel Song { name: text required }\n");
        let main = fs::read_to_string(app.join("app.rebecca")).unwrap();
        assert!(main.contains("nav \"Songs\", \"/songs\""), "{main}");
        assert!(eject(&app, "Nothing").is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
