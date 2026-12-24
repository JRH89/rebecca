//! The commands people in the know use: `rebecca new`, `generate`, `eject`, `serve`, `test`,
//! `build`, `styles`, `format`, `routes`, `db`, `edit`, `learn` and `chill`.

use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use rebecca_core::chill::assist;
use rebecca_core::chill::ast::Stmt;
use rebecca_core::chill::db::Db;
use rebecca_core::chill::docs;
use rebecca_core::chill::interp::{closest, Interp};
use rebecca_core::chill::parser::parse;
use rebecca_core::chill::web::{
    app_files, bind_available, format_diagnostic, format_runtime, run_tests, serve_listener, App,
    Source, STACK,
};

use crate::scaffold;

const GUIDE: &str = include_str!("../../../docs/.chill/GUIDE.md");

pub fn paint(code: &str, text: &str) -> String {
    if io::stderr().is_terminal() {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

pub fn fail(msg: impl AsRef<str>) -> ExitCode {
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
        "chill" => match rest.first() {
            None => {
                print!("{GUIDE}");
                ExitCode::SUCCESS
            }
            Some(word) => {
                print!("{}", help_with(word));
                ExitCode::SUCCESS
            }
        },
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
        "eject" => match rest.first() {
            None => fail("Name the model: rebecca eject Post"),
            Some(name) => match scaffold::eject(Path::new("."), name) {
                Ok(files) => made(&files),
                Err(e) => fail(e),
            },
        },
        "test" | "t" => test(rest),
        "format" | "fmt" => format_files(rest),
        "styles" | "style" => {
            print!(
                "{}",
                crate::styles::reference(rest.first().map(String::as_str))
            );
            ExitCode::SUCCESS
        }
        "serve" | "s" | "server" => match Serve::parse(rest) {
            Ok(options) => start(&options),
            Err(e) => fail(e),
        },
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
        "build" => crate::bundle::build(rest),
        "learn" => crate::learn::run(rest),
        "edit" | "e" => crate::editor::run(rest.first().map(PathBuf::from)),
        _ => return None,
    })
}

/// What a word does and how to write it: `rebecca chill card`, or `help card` in the REPL.
pub fn help_with(word: &str) -> String {
    let word = word.trim().trim_end_matches("()");
    let found = docs::about(word);
    if found.is_empty() {
        let names = docs::names();
        let hint = closest(word, names.iter().copied())
            .map_or(String::new(), |n| format!(" Did you mean `{n}`?"));
        return format!("  There's nothing called `{word}`.{hint}\n");
    }
    found
        .iter()
        .map(|(usage, about)| format!("  {}\n      {about}\n", bold(usage)))
        .collect()
}

fn bold(text: &str) -> String {
    if io::stdout().is_terminal() {
        format!("\x1b[1m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

/// `rebecca test [app] [part of a name]`
fn test(rest: &[String]) -> ExitCode {
    let (root, only) = match rest.first() {
        Some(p) if Path::new(p).exists() => (PathBuf::from(p), rest.get(1)),
        first => (PathBuf::from("."), first),
    };
    let only = only.cloned().unwrap_or_default();
    let started = std::time::Instant::now();
    let results = match with_room(move || run_tests(&root, &only)) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            return fail("The app didn't start, so nothing was tested.");
        }
    };
    if results.is_empty() {
        eprintln!("No tests yet. Add one to any file:\n\n  test \"the home page works\" {{\n    expect visit(\"/\").status == 200\n  }}\n");
        return ExitCode::SUCCESS;
    }
    for r in &results {
        let mark = match r.error {
            None => paint("32", "✓"),
            Some(_) => paint("31;1", "✗"),
        };
        eprintln!("  {mark} {}  {}", r.name, paint("2", &r.place));
        for line in r.output.lines() {
            eprintln!("      {line}");
        }
    }
    let failed: Vec<_> = results.iter().filter(|r| r.error.is_some()).collect();
    for r in &failed {
        eprintln!("\n{}", paint("1", &r.name));
        eprint!("{}", r.error.as_deref().unwrap_or_default());
    }
    let passed = results.len() - failed.len();
    eprintln!(
        "\n  {passed} passed, {} failed {}\n",
        failed.len(),
        paint("2", &format!("({}ms)", started.elapsed().as_millis()))
    );
    if failed.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `rebecca format [file or app]`: tidy the indentation of chill files.
fn format_files(rest: &[String]) -> ExitCode {
    let target = rest.first().map_or(".", String::as_str);
    let files = app_files(Path::new(target));
    if files.is_empty() {
        return fail(format!("There are no .rebecca files in {target}."));
    }
    let mut changed = Vec::new();
    for file in files {
        let text = match std::fs::read_to_string(&file) {
            Ok(t) => t,
            Err(e) => return fail(format!("{}: {e}", file.display())),
        };
        let neat = assist::tidy(&text);
        if !rebecca_core::chill::is_chill(&text) || neat == text {
            continue;
        }
        if let Err(e) = std::fs::write(&file, neat) {
            return fail(format!("{}: {e}", file.display()));
        }
        changed.push(format!("{} (tidied)", file.display()));
    }
    if changed.is_empty() {
        eprintln!("  Already tidy.");
    }
    made(&changed)
}

/// Run on a thread with enough stack for deeply nested function calls.
pub fn with_room<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let thread = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(f)
        .expect("can start a thread");
    match thread.join() {
        Ok(v) => v,
        Err(panic) => std::panic::resume_unwind(panic),
    }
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

/// How to serve an app: `rebecca serve [app] [--prod] [--public] [--port 8080]`.
pub struct Serve {
    pub target: PathBuf,
    /// Without one it's 3000, or the next one that's free.
    pub port: Option<u16>,
    /// Let other computers open it too.
    pub public: bool,
    pub dev: bool,
}

impl Serve {
    pub fn parse(args: &[String]) -> Result<Serve, String> {
        let mut options = Serve {
            target: PathBuf::from("."),
            port: None,
            public: false,
            dev: true,
        };
        let mut args = args.iter();
        while let Some(a) = args.next() {
            match a.as_str() {
                "--port" | "-p" => {
                    let port = args.next().and_then(|p| p.parse().ok());
                    options.port = Some(port.ok_or("--port needs a number, like --port 8080")?);
                }
                "--public" => options.public = true,
                "--prod" | "--production" => options.dev = false,
                other if other.starts_with('-') => {
                    return Err(format!(
                        "There's no `{other}` here. Try --prod, --public or --port 8080."
                    ))
                }
                other => options.target = PathBuf::from(other),
            }
        }
        Ok(options)
    }
}

/// This computer's address on its own network, like 192.168.1.20. Nothing is sent to find it.
fn network_address() -> Option<std::net::IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

pub fn start(options: &Serve) -> ExitCode {
    let dev = options.dev;
    let app = match App::open(&options.target, dev) {
        Ok(app) => Arc::new(app),
        Err(e) => {
            eprintln!("{e}");
            return fail("The app didn't start. Fix the problem above and try again.");
        }
    };
    // Places that host apps say which port to use, and expect it to be open to them.
    let given = std::env::var("PORT").ok().filter(|_| !dev);
    let given: Option<u16> = given.and_then(|p| p.parse().ok());
    let port = options.port.or(given).unwrap_or(3000);
    let public = options.public || options.port.is_none() && given.is_some();
    let host = if public { "0.0.0.0" } else { "127.0.0.1" };
    let any_port = options.port.is_none() && given.is_none();
    let bound = match std::env::var("REBECCA_BIND") {
        Ok(bind) => std::net::TcpListener::bind(&bind)
            .map(|l| (l, None))
            .map_err(|e| format!("Couldn't listen on {bind}: {e}.")),
        Err(_) => bind_available(host, port, any_port)
            .map(|(l, actual)| (l, Some(actual)))
            .map_err(|e| {
                let next = port.saturating_add(1);
                format!("Couldn't listen on port {port}: {e}. Try --port {next}.")
            }),
    };
    let (listener, actual) = match bound {
        Ok(bound) => bound,
        Err(e) => return fail(e),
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
    if let Some(actual) = actual.filter(|p| *p != port) {
        let note = format!("Port {port} is busy, using {actual} instead.");
        eprintln!("  {}", paint("33", &note));
    }
    let link = |address: &str| paint("36;4", &format!("http://{address}"));
    let arrow = paint("1", "→");
    match (listener.local_addr(), actual) {
        (Ok(at), Some(port)) => {
            let here = if public {
                "localhost".into()
            } else {
                at.ip().to_string()
            };
            eprintln!("  {arrow}  {}", link(&format!("{here}:{port}")));
            if let Some(ip) = network_address().filter(|_| public) {
                let note = paint("2", "from your phone, or anything else on this network");
                eprintln!("  {arrow}  {}  {note}", link(&format!("{ip}:{port}")));
            }
            eprintln!();
        }
        (Ok(at), None) => eprintln!("  {arrow}  {}\n", link(&at.to_string())),
        (Err(e), _) => return fail(e.to_string()),
    }
    if dev {
        eprintln!(
            "  {}\n",
            paint(
                "2",
                "Save a file and the page updates itself. Ctrl+C to stop."
            )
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
    if parsed
        .program
        .iter()
        .any(|s| matches!(s, Stmt::Route(_) | Stmt::Resource(..)))
    {
        return start(&Serve {
            target: path.to_path_buf(),
            port: None,
            public: false,
            dev: true,
        });
    }
    // Nothing to visit, but there's work to keep doing.
    if parsed.program.iter().any(|s| matches!(s, Stmt::Every(_))) {
        let app = match App::open(path, true) {
            Ok(app) => app,
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
        };
        eprintln!("{}", paint("2", "Ctrl+C to stop."));
        with_room(move || app.run_jobs());
        return ExitCode::SUCCESS;
    }
    let file = Source {
        path: path.to_path_buf(),
        name,
        text: source.to_string(),
        program: parsed.program,
        modified: None,
        imported: false,
    };
    with_room(move || {
        let mut out = io::stdout();
        let mut it = Interp::new(&mut out, Arc::new(Db::memory()));
        match it.run_file(&file.name, &file.program) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprint!("{}", format_runtime(&e, &[file]));
                ExitCode::FAILURE
            }
        }
    })
}
