use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

mod bundle;
mod chill_cmd;
mod editor;
mod learn;
mod repl;
mod scaffold;
mod styles;

use rebecca_core::{evaluate, parse_with_includes};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn print_usage() {
    eprintln!(
        "Rebecca Enterprise Toolchain v{VERSION}\n\
         \n\
         USAGE:\n\
           rebecca run [OPTIONS] <file.rebecca>     Compile (slowly) and execute a Rebecca file\n\
           rebecca check [OPTIONS] <file.rebecca>   Compile (slowly) and check syntax\n\
           rebecca repl [OPTIONS]                   Interactive REPL (compiles every line slowly)\n\
           rebecca --version                    Print version\n\
           rebecca --help                       Print this help\n\
         \n\
         OPTIONS:\n\
           --fast                               Request fast compilation (WARNING: makes it slower)\n\
         \n\
         (There is no `rebecca chill`. Please stop asking.)\n"
    );
}

pub(crate) fn run_compile_ceremony(fast_flag: bool, ci_forgive: bool) {
    let stages = [
        "[1/5] Verifying #ifndef header guard compliance...",
        "[2/5] Scanning AbstractSingletonBean enterprise dependency graph...",
        "[3/5] Instantiating 4,096 nested C++ template specializations...",
        "[4/5] Negotiating with the borrow checker...",
        "[5/5] Linking against libenterprise_void.so...",
    ];

    if fast_flag {
        eprintln!(
            "WARNING: --fast flag detected. Impatience is a sign of weak enterprise discipline.\n\
             Doubling compile ceremony duration so you can reflect on your choices."
        );
    }

    let delay_ms = if ci_forgive {
        0
    } else if fast_flag {
        1000
    } else {
        500
    };

    for stage in stages {
        eprintln!("{stage}");
        let _ = io::stderr().flush();
        if delay_ms > 0 {
            thread::sleep(Duration::from_millis(delay_ms));
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Some(code) = bundle::run_packed(&args) {
        return code;
    }
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        print_usage();
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("rebecca {VERSION}");
        return ExitCode::SUCCESS;
    }

    let cmd = args[0].as_str();
    if cmd == "repl" {
        return repl::run(&args[1..]);
    }
    if let Some(code) = chill_cmd::dispatch(cmd, &args[1..]) {
        return code;
    }
    if cmd != "run" && cmd != "check" {
        eprintln!("Unknown subcommand '{cmd}'.");
        print_usage();
        return ExitCode::FAILURE;
    }

    let mut fast_flag = false;
    let mut ci_forgive = false;
    let mut file_path: Option<String> = None;

    for arg in args.iter().skip(1) {
        match arg.as_str() {
            "--fast" => fast_flag = true,
            "--i-am-a-ci-runner-forgive-me" => ci_forgive = true,
            other if other.starts_with('-') => {
                eprintln!("Unknown flag '{other}'");
                return ExitCode::FAILURE;
            }
            path => file_path = Some(path.to_string()),
        }
    }

    let Some(path_str) = file_path else {
        eprintln!("Error: missing <file.rebecca> path.");
        return ExitCode::FAILURE;
    };

    let path = Path::new(&path_str);
    if path.extension().and_then(|e| e.to_str()) != Some("rebecca") {
        eprintln!(
            "InvalidEnterpriseExtensionException: Rebecca source files MUST use the '.rebecca' extension (got '{path_str}')"
        );
        return ExitCode::FAILURE;
    }

    let source = match fs::read_to_string(&path_str) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("IOException: failed to read '{path_str}': {e}");
            return ExitCode::FAILURE;
        }
    };

    if rebecca_core::chill::is_chill(&source) {
        return chill_cmd::run_file(cmd, path, &source);
    }

    run_compile_ceremony(fast_flag, ci_forgive);

    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let outcome = parse_with_includes(&source, base_dir);
    if !outcome.errors.is_empty() {
        eprintln!(
            "\nCompilation failed with {} enterprise violation(s):\n",
            outcome.errors.len()
        );
        for err in &outcome.errors {
            eprintln!(
                "  {}:{}:{}: {}\n",
                path_str,
                err.span.line_one_based(),
                err.span.col_one_based(),
                err.message
            );
        }
        return ExitCode::FAILURE;
    }

    let program = outcome.program.expect("parsed without errors");

    // Java-style filename == class name enforcement
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
        if stem != program.class_name {
            eprintln!(
                "JavaEnterpriseNamingViolationException: public class '{}' must be declared in a file named '{}.rebecca' (found '{}.rebecca')",
                program.class_name, program.class_name, stem
            );
            return ExitCode::FAILURE;
        }
    }

    if cmd == "check" {
        eprintln!(
            "Check passed (unfortunately). {} valid constructs will still receive red squiggles in your editor.",
            outcome.valid_spans.len()
        );
        return ExitCode::SUCCESS;
    }

    let mut stdout = io::stdout();
    if let Err(err) = evaluate(&program, &mut stdout) {
        eprintln!("Runtime Crash: {err}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
