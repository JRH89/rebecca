//! The commands people in the know use: `rebecca new`, `generate`, `serve`, `routes`, `db`, `edit`, `chill`.

use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use rebecca_core::chill::ast::Stmt;
use rebecca_core::chill::db::Db;
use rebecca_core::chill::interp::Interp;
use rebecca_core::chill::parser::parse;
use rebecca_core::chill::web::{
    bind_available, format_diagnostic, format_runtime, serve_listener, App, Source,
};

use crate::scaffold;

const GUIDE: &str = include_str!("../../../docs/.chill/GUIDE.md");

fn paint(code: &str, text: &str) -> String {
    if io::stderr().is_terminal() {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

fn fail(msg: impl AsRef<str>) -> ExitCode {
    eprintln!("{} {}", paint("31;1", "error"), msg.as_ref());
    ExitCode::FAILURE
}

fn made(files: &[String]) -> ExitCode {
    for f in files {
        let (label, f) = match f.split_once(" (") {
            Some((path, note)) => (paint("33", "update"), format!("{path} ({note}")),
            None => (paint("32", "create"), f.clone()),
        };
        eprintln!("  {label} {f}");
    }
    ExitCode::SUCCESS
}

/// Returns `None` for commands that aren't chill commands, so the enterprise CLI handles them.
pub fn dispatch(cmd: &str, rest: &[String]) -> Option<ExitCode> {
    Some(match cmd {
        "chill" => {
            print!("{GUIDE}");
            ExitCode::SUCCESS
        }
        "new" => match rest.first() {
            None => fail("Name your app: rebecca new my-app"),
            Some(name) => match scaffold::new_app(name) {
                Ok(files) => {
                    made(&files);
                    eprintln!(
                        "\n  {}\n\n    cd {name}\n    rebecca serve\n",
                        paint("1", "Your app is ready. Start it with:")
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            },
        },
        "generate" | "g" => generate(rest),
        "serve" | "s" | "server" => {
            let mut port = 3000u16;
            let mut explicit_port = false;
            let mut dev = true;
            let mut target = PathBuf::from(".");
            let mut it = rest.iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--port" | "-p" => match it.next().and_then(|p| p.parse().ok()) {
                        Some(p) => {
                            port = p;
                            explicit_port = true;
                        }
                        None => return Some(fail("--port needs a number, like --port 8080")),
                    },
                    "--prod" | "--production" => dev = false,
                    other => target = PathBuf::from(other),
                }
            }
            start(&target, port, explicit_port, dev)
        }
        "routes" => {
            let target = rest
                .first()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            match App::open(&target, true) {
                Ok(app) => {
                    let routes = app.routes();
                    let width = routes.iter().map(|r| r.1.len()).max().unwrap_or(0);
                    for (m, p, at) in routes {
                        println!("{:<6} {:<width$}  {}", m, p, paint("2", &at));
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "db" => {
            let target = rest
                .first()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            match App::open(&target, true) {
                Ok(app) => {
                    let tables = app.db().tables();
                    if tables.is_empty() {
                        println!("The database is empty.");
                    }
                    for (t, n) in tables.iter().filter(|(t, _)| !t.starts_with('_')) {
                        println!("{t:<20} {n} record{}", if *n == 1 { "" } else { "s" });
                    }
                    if let Some(p) = app.db().path() {
                        println!("{}", paint("2", &format!("stored in {}", p.display())));
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "edit" | "e" => crate::editor::run(rest.first().map(PathBuf::from)),
        _ => return None,
    })
}

fn generate(rest: &[String]) -> ExitCode {
    let root = Path::new(".");
    let usage = "Try one of:\n  rebecca generate resource Post title:text:required body:longtext\n  rebecca generate model Tag name:text:unique\n  rebecca generate page About\n  rebecca generate auth";
    let Some(kind) = rest.first() else {
        return fail(usage);
    };
    let fields = || {
        rest.iter()
            .skip(2)
            .map(|f| scaffold::parse_field(f))
            .collect::<Result<Vec<_>, _>>()
    };
    let result = match kind.as_str() {
        "auth" => scaffold::generate_auth(root),
        "page" => match rest.get(1) {
            Some(n) => scaffold::generate_page(root, n),
            None => Err("Name the page: rebecca generate page About".into()),
        },
        "model" | "resource" | "scaffold" => match (rest.get(1), fields()) {
            (None, _) => Err(format!(
                "Name the {kind}: rebecca generate {kind} Post title:text"
            )),
            (_, Err(e)) => Err(e),
            (Some(n), Ok(f)) if kind == "model" => scaffold::generate_model(root, n, &f),
            (Some(n), Ok(f)) => scaffold::generate_resource(root, n, &f),
        },
        other => Err(format!("I can't generate `{other}`.\n{usage}")),
    };
    match result {
        Ok(files) => made(&files),
        Err(e) => fail(e),
    }
}

fn start(target: &Path, port: u16, explicit_port: bool, dev: bool) -> ExitCode {
    let app = match App::open(target, dev) {
        Ok(app) => Arc::new(app),
        Err(e) => {
            eprintln!("{e}");
            return fail("The app didn't start. Fix the problem above and try again.");
        }
    };
    let custom_bind = std::env::var("REBECCA_BIND").ok();
    let (listener, actual_addr, actual_port) = if let Some(bind) = custom_bind {
        match std::net::TcpListener::bind(&bind) {
            Ok(l) => {
                let p = l.local_addr().map(|a| a.port()).unwrap_or(port);
                (l, bind, p)
            }
            Err(e) => {
                return fail(format!(
                    "Couldn't listen on {bind}: {e}. Is something else using port {port}?"
                ));
            }
        }
    } else {
        match bind_available("127.0.0.1", port, !explicit_port) {
            Ok((l, actual_port)) => (l, format!("127.0.0.1:{actual_port}"), actual_port),
            Err(e) => {
                return fail(format!(
                    "Couldn't listen on 127.0.0.1:{port}: {e}. Try --port {}.",
                    port.saturating_add(1)
                ));
            }
        }
    };
    eprintln!(
        "\n  {}  {}",
        paint("35;1", "Rebecca"),
        paint(
            "2",
            if dev {
                "chill mode · dev"
            } else {
                "chill mode · production"
            }
        )
    );
    if actual_port != port {
        eprintln!(
            "  {}",
            paint(
                "33",
                &format!("Port {port} is busy, using {actual_port} instead.")
            )
        );
    }
    eprintln!(
        "  {}  {}\n",
        paint("1", "→"),
        paint("36;4", &format!("http://{actual_addr}"))
    );
    if dev {
        eprintln!(
            "  {}\n",
            paint("2", "Edits reload on the next request. Ctrl+C to stop.")
        );
    }
    match serve_listener(app, listener) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(format!("Server stopped with error: {e}")),
    }
}

/// `rebecca run` / `rebecca check` on a chill file: no ceremony, real errors.
pub fn run_file(cmd: &str, path: &Path, source: &str) -> ExitCode {
    let name = path.display().to_string();
    let parsed = parse(source);
    if !parsed.errors.is_empty() {
        for e in &parsed.errors {
            eprint!("{}", format_diagnostic(&name, source, e));
        }
        return fail(format!(
            "{} problem{} in {name}.",
            parsed.errors.len(),
            if parsed.errors.len() == 1 { "" } else { "s" }
        ));
    }
    if cmd == "check" {
        eprintln!("{} {name} looks good.", paint("32;1", "ok"));
        return ExitCode::SUCCESS;
    }
    if parsed.program.iter().any(|s| matches!(s, Stmt::Route(_))) {
        return start(path, 3000, false, true);
    }
    let mut out = io::stdout();
    let mut it = Interp::new(&mut out, Arc::new(Db::memory()));
    match it.run_file(&name, &parsed.program) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let files = [Source {
                path: path.to_path_buf(),
                name: name.clone(),
                text: source.to_string(),
                program: vec![],
                modified: None,
            }];
            eprint!("{}", format_runtime(&e, &files));
            ExitCode::FAILURE
        }
    }
}
