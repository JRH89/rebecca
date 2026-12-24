//! Interactive REPL for Rebecca (`rebecca repl` and `rebecca repl --chill`).

use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use std::sync::Arc;

use rebecca_core::chill::assist;
use rebecca_core::chill::db::Db;
use rebecca_core::chill::interp::Interp;
use rebecca_core::chill::parser::parse as parse_chill;
use rebecca_core::chill::value::{json_string, Value};
use rebecca_core::chill::web::{format_diagnostic, format_runtime, Source};
use rebecca_core::{evaluate, parse};

use crate::chill_cmd::with_room;
use crate::run_compile_ceremony;

pub fn run(args: &[String]) -> ExitCode {
    let mut chill = false;
    let mut fast = false;
    let mut ci_forgive = false;

    for arg in args {
        match arg.as_str() {
            "--chill" => chill = true,
            "--fast" => fast = true,
            "--i-am-a-ci-runner-forgive-me" => ci_forgive = true,
            "--help" | "-h" => {
                eprintln!(
                    "USAGE:\n  rebecca repl [--fast] [--chill]\n\n\
                     Enter Rebecca statements interactively. Type `.exit` or Ctrl-D to quit.\n\
                     Type `.clear` to reset state."
                );
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("Unknown repl option '{other}'");
                return ExitCode::FAILURE;
            }
        }
    }

    if chill {
        run_chill_repl()
    } else {
        run_enterprise_repl(fast, ci_forgive)
    }
}

const CHILL_HELP: &str = "\
  Type any Rebecca and press Enter. Values show themselves, and a line with an open bracket
  waits for the rest.

    2 + 2
    $names = [\"Ada\", \"Grace\"]
    $names.map(.upper)

  help card   what a word does and how to write it
  .clear      forget everything
  .exit       leave (so does Ctrl-D)

  New to this? `rebecca learn` has short lessons.
";

fn run_chill_repl() -> ExitCode {
    // Deep recursion needs more room than the main thread has.
    with_room(chill_session)
}

fn chill_session() -> ExitCode {
    eprintln!("Rebecca, chilled. Type `help` for help, `.exit` to leave.");
    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut stdout = io::stdout();
    let mut interp = Interp::new(&mut stdout, Arc::new(Db::memory()));
    // Everything typed so far, so an error can point into any of it.
    let mut entries: Vec<Source> = Vec::new();
    let mut entry = String::new();

    loop {
        let prompt = if entry.is_empty() {
            "chill> "
        } else {
            "   ... "
        };
        eprint!("{prompt}");
        let _ = io::stderr().flush();
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => {
                eprintln!();
                break;
            }
            Ok(_) => {}
            Err(e) => {
                eprintln!("I couldn't read that: {e}");
                return ExitCode::FAILURE;
            }
        }
        // An empty line gives up on a bracket that never closes.
        let gave_up = !entry.is_empty() && line.trim().is_empty();
        entry.push_str(&line);
        if !gave_up && assist::is_unfinished(&entry) {
            continue;
        }
        let text = std::mem::take(&mut entry);
        let text = text.trim();
        match text {
            "" => continue,
            ".exit" | ".quit" | ":q" | "exit" | "quit" => break,
            ".help" | "help" => {
                eprint!("{CHILL_HELP}");
                continue;
            }
            ".clear" => {
                drop(interp);
                interp = Interp::new(&mut stdout, Arc::new(Db::memory()));
                entries.clear();
                eprintln!("Forgotten.");
                continue;
            }
            _ => {}
        }
        if let Some(word) = text.strip_prefix("help ") {
            eprint!("{}", crate::chill_cmd::help_with(word));
            continue;
        }

        let name = format!("input {}", entries.len() + 1);
        let parsed = parse_chill(text);
        if !parsed.errors.is_empty() {
            for err in &parsed.errors {
                eprint!("{}", format_diagnostic(&name, text, err));
            }
            continue;
        }
        entries.push(Source {
            path: name.clone().into(),
            name: name.clone(),
            text: text.to_string(),
            program: vec![],
            modified: None,
            imported: false,
        });
        match interp.run_line(&name, &parsed.program) {
            Ok(Some(value)) => println!("{}", shown(&value)),
            Ok(None) => {}
            Err(err) => eprint!("{}", format_runtime(&err, &entries)),
        }
    }
    ExitCode::SUCCESS
}

/// A value the way you'd write it, so `"5"` and `5` look different.
pub fn shown(value: &Value) -> String {
    match value {
        Value::Str(s) => {
            let mut out = String::new();
            json_string(s, &mut out);
            out
        }
        other => other.display(),
    }
}

fn run_enterprise_repl(fast: bool, ci_forgive: bool) -> ExitCode {
    eprintln!(
        "Rebecca Enterprise REPL — every single line undergoes full 5-stage Enterprise Compilation.\n\
         Statements must end with ';'. Type `.exit` to quit, `.clear` to reset."
    );
    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut history: Vec<String> = Vec::new();
    let mut printed_len = 0usize;

    loop {
        eprint!("enterprise> ");
        let _ = io::stderr().flush();
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => {
                eprintln!();
                break;
            }
            Ok(_) => {}
            Err(e) => {
                eprintln!("IOException: {e}");
                return ExitCode::FAILURE;
            }
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if matches!(trimmed, ".exit" | ".quit" | ":q") {
            break;
        }
        if trimmed == ".clear" {
            history.clear();
            printed_len = 0;
            eprintln!("Enterprise session state cleared.");
            continue;
        }
        if trimmed == "#define CHILL" {
            eprintln!("Switching to Chill REPL...");
            return run_chill_repl();
        }

        run_compile_ceremony(fast, ci_forgive);

        let mut candidate = history.clone();
        candidate.push(trimmed.to_string());
        let wrapped = wrap_enterprise_session(&candidate);
        let outcome = parse(&wrapped);
        if !outcome.errors.is_empty() {
            for err in &outcome.errors {
                eprintln!("  {}", err.message);
            }
            continue;
        }
        let program = outcome.program.expect("parsed");
        let mut buf = Vec::new();
        match evaluate(&program, &mut buf) {
            Ok(()) => {
                let full_out = String::from_utf8_lossy(&buf);
                if full_out.len() > printed_len {
                    print!("{}", &full_out[printed_len..]);
                    let _ = io::stdout().flush();
                    printed_len = full_out.len();
                }
                history = candidate;
            }
            Err(err) => {
                eprintln!("Runtime Crash: {err}");
            }
        }
    }
    ExitCode::SUCCESS
}

fn wrap_enterprise_session(stmts: &[String]) -> String {
    format!(
        "#ifndef REPL_SESSION_H\n\
         #define REPL_SESSION_H\n\
         package com.rebecca.repl;\n\
         public static final class ReplSession extends AbstractSingletonBean {{\n\
             public static void main() throws EverythingException {{\n\
                 {}\n\
             }}\n\
         }}\n\
         #endif\n",
        stmts.join("\n        ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enterprise_repl_wrapper_parses_and_evaluates() {
        let src = wrap_enterprise_session(&[
            "$x = 20;".to_string(),
            "IO_PrintLineEx($x + 22);".to_string(),
        ]);
        let prog = parse(&src).program.expect("valid wrapped session");
        let mut out = Vec::new();
        evaluate(&prog, &mut out).expect("evaluates");
        assert_eq!(String::from_utf8(out).unwrap().trim(), "42");
    }
}
