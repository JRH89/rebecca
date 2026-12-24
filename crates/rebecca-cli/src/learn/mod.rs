//! `rebecca learn`: lessons in the terminal. The first part is typed at a prompt, and the second
//! builds a website in a real file. Answers are checked by what they do, not how they're written.

mod lessons;

use std::cell::{Cell, RefCell};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use rebecca_core::chill::assist;
use rebecca_core::chill::db::Db;
use rebecca_core::chill::interp::Interp;
use rebecca_core::chill::parser::parse;
use rebecca_core::chill::value::Value;
use rebecca_core::chill::web::{
    app_files, bind_available, format_diagnostic, format_runtime, run_tests, serve_listener, App,
    Source,
};

use crate::chill_cmd::{help_with, with_room};
use crate::editor::highlight;
use crate::repl::shown;
use lessons::{Lesson, FIRST_APP, TESTS_PASS, WEBSITE, WORDS};

/// Where the website from the second part goes.
const FOLDER: &str = "first-app";

const COMMANDS: &str = "\
  hint      a nudge in the right direction
  answer    one way to do it
  skip      go to the next lesson
  back      go to the one before
  help if   what a word does and how to write it
  quit      stop here. `rebecca learn` carries on where you left off
";

fn tint(code: &str, text: &str) -> String {
    if io::stdout().is_terminal() {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

/// `rebecca learn`, `rebecca learn 5` or `rebecca learn list`
pub fn run(rest: &[String]) -> ExitCode {
    let all = WORDS.len() + WEBSITE.len();
    let start = match rest.first().map(String::as_str) {
        None => saved().unwrap_or(0),
        Some("list") => {
            let next = saved().unwrap_or(0);
            println!();
            for (i, lesson) in WORDS.iter().chain(WEBSITE).enumerate() {
                if i == WORDS.len() {
                    println!("\n  {}\n", tint("1", "Then you make a website"));
                }
                let mark = if i < next {
                    tint("32", "✓")
                } else {
                    " ".into()
                };
                println!("  {mark} {:>2}  {}", i + 1, lesson.title);
            }
            println!("\n  `rebecca learn 5` goes to number 5.\n");
            return ExitCode::SUCCESS;
        }
        Some(n) => match n.parse::<usize>() {
            Ok(n) if (1..=all).contains(&n) => n - 1,
            _ => {
                eprintln!("There are {all} lessons. `rebecca learn list` shows them.");
                return ExitCode::FAILURE;
            }
        },
    };
    with_room(move || {
        Teacher::default().teach(start.min(all));
        ExitCode::SUCCESS
    })
}

/// The file that remembers how far someone got.
fn notebook() -> Option<PathBuf> {
    let set = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    let folder = set("XDG_STATE_HOME").map(PathBuf::from).or_else(|| {
        let home = set("HOME").or_else(|| set("USERPROFILE"))?;
        Some(PathBuf::from(home).join(".local").join("state"))
    })?;
    Some(folder.join("rebecca").join("learn"))
}

fn saved() -> Option<usize> {
    std::fs::read_to_string(notebook()?)
        .ok()?
        .trim()
        .parse()
        .ok()
}

fn save(next: usize) {
    // Losing your place is a pity, but no reason to stop a lesson.
    if let Some(path) = notebook() {
        let _ = path.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(path, next.to_string());
    }
}

/// What happens after a lesson.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Next {
    Passed,
    Skip,
    Back,
    Quit,
}

#[derive(Default)]
struct Teacher {
    /// Lines from the keyboard, once something else has to go on while waiting for them.
    keys: Option<Receiver<String>>,
    /// The address of the website, once it's being served.
    site: Option<String>,
}

impl Teacher {
    fn teach(&mut self, mut at: usize) {
        let all = WORDS.len() + WEBSITE.len();
        if at == 0 {
            println!(
                "\n  {}\n\n  Type what each lesson asks for and press Enter. You can't break anything.\n  Stuck? Type {}. Done for today? Type {}.",
                tint("35;1", "Welcome! Let's learn Rebecca."),
                tint("1", "hint"),
                tint("1", "quit"),
            );
        }
        while at < all {
            save(at);
            let next = if at < WORDS.len() {
                self.practice(at, &WORDS[at])
            } else {
                self.build(at, &WEBSITE[at - WORDS.len()])
            };
            match next {
                Next::Passed => {
                    let cheer = ["Yes!", "That's it.", "Well done.", "Perfect.", "Exactly."];
                    println!("\n  {}", tint("32;1", &format!("✓ {}", cheer[at % 5])));
                    at += 1;
                }
                Next::Skip => at += 1,
                Next::Back => at = at.saturating_sub(1),
                Next::Quit => {
                    println!("\n  See you soon! `rebecca learn` carries on from here.\n");
                    return;
                }
            }
        }
        println!(
            "\n  {}\n\n  You know enough to make things now, and you have a website in {FOLDER}.\n",
            tint("35;1", "That's all of them!")
        );
        for (command, what) in [
            (format!("serve {FOLDER}"), "see your site"),
            (format!("edit {FOLDER}"), "keep working on it"),
            (format!("build {FOLDER}"), "put it online"),
            ("chill".into(), "everything the language can do"),
            ("new shop".into(), "start something new"),
        ] {
            println!("    {:<26}{what}", format!("rebecca {command}"));
        }
        println!();
        save(all);
    }

    /// The next line from the keyboard, or `None` when there won't be any more.
    fn line(&self) -> Option<String> {
        if let Some(keys) = &self.keys {
            return keys.recv().ok();
        }
        let mut line = String::new();
        match io::stdin().read_line(&mut line) {
            Ok(n) if n > 0 => Some(line),
            _ => None,
        }
    }

    /// One lesson of the first part.
    fn practice(&mut self, at: usize, lesson: &Lesson) -> Next {
        show(at, lesson);
        if !lesson.example.is_empty() {
            let out = Heard::default();
            out.quiet.set(true);
            run_example(lesson.example, &out);
            for line in out.text().lines() {
                println!("  {} {line}", tint("2", "→"));
            }
            println!();
        }
        show_task(lesson);
        let out = Heard::default();
        let mut sink = out.clone();
        let mut desk = Desk::new(lesson, &out, &mut sink);
        loop {
            let Some(code) = self.entry() else {
                println!();
                return Next::Quit;
            };
            if let Some(next) = command(&code, lesson) {
                match next {
                    Some(next) => return next,
                    None => continue,
                }
            }
            match desk.enter(&code) {
                None => {}
                Some(Ok(())) => return Next::Passed,
                Some(Err(why)) => println!("{}", not_yet(&why)),
            }
        }
    }

    /// Some code from the keyboard. A line with an open bracket waits for the rest.
    fn entry(&self) -> Option<String> {
        let mut entry = String::new();
        loop {
            print!("{}", if entry.is_empty() { "> " } else { ". " });
            let _ = io::stdout().flush();
            let line = self.line()?;
            let gave_up = !entry.is_empty() && line.trim().is_empty();
            entry.push_str(&line);
            if gave_up || !assist::is_unfinished(&entry) {
                return Some(entry.trim().to_string());
            }
        }
    }

    /// One lesson of the second part, where the learner changes a file.
    fn build(&mut self, at: usize, lesson: &Lesson) -> Next {
        let folder = Path::new(FOLDER);
        let file = folder.join("app.rebecca");
        if !file.is_file() {
            let made = std::fs::create_dir_all(folder)
                .and_then(|()| std::fs::write(folder.join(".gitignore"), "db/\n"))
                .and_then(|()| std::fs::write(&file, website_before(at - WORDS.len())));
            if let Err(e) = made {
                println!("\n  I couldn't make {}: {e}", file.display());
                return Next::Quit;
            }
            println!(
                "\n  {}\n\n  I made a folder called {FOLDER}, with your website in it.",
                tint("35;1", "Time to make a website!")
            );
        }
        self.serve(folder);
        if self.keys.is_none() {
            let (send, keys) = channel();
            std::thread::spawn(move || {
                let mut line = String::new();
                while matches!(io::stdin().read_line(&mut line), Ok(n) if n > 0) {
                    if send.send(std::mem::take(&mut line)).is_err() {
                        break;
                    }
                }
            });
            self.keys = Some(keys);
        }
        show(at, lesson);
        show_task(lesson);
        println!("  {} {}", tint("2", "Change it"), file.display());
        if let Some(site) = &self.site {
            println!("  {}    {}", tint("2", "See it"), tint("36;4", site));
        }
        println!(
            "\n  {}",
            tint(
                "2",
                &format!("Use any editor, or `rebecca edit {FOLDER}` in another window. I check it when you save.")
            )
        );

        let mut seen = stamp(folder);
        // The answer can be there already, after a break or for someone who's ahead.
        if check_website(folder, lesson).is_ok() {
            println!("  You already have this one.");
            return Next::Passed;
        }
        print!("> ");
        let _ = io::stdout().flush();
        loop {
            let keys = self.keys.as_ref().expect("started above");
            match keys.recv_timeout(Duration::from_millis(250)) {
                Ok(line) => {
                    let line = line.trim();
                    match command(line, lesson) {
                        Some(Some(next)) => return next,
                        Some(None) => {}
                        None if line.is_empty() => {}
                        None => println!("  This one goes in the file, {}.", file.display()),
                    }
                    print!("> ");
                    let _ = io::stdout().flush();
                }
                Err(RecvTimeoutError::Disconnected) => {
                    println!();
                    return Next::Quit;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            if stamp(folder) == seen {
                continue;
            }
            // Some editors write a file in two goes.
            std::thread::sleep(Duration::from_millis(120));
            seen = stamp(folder);
            self.serve(folder);
            match check_website(folder, lesson) {
                Ok(()) => return Next::Passed,
                Err(why) => {
                    println!("\r{}", why.trim_end());
                    print!("> ");
                    let _ = io::stdout().flush();
                }
            }
        }
    }

    /// Show the website in the browser, updating itself, from the first moment it works.
    fn serve(&mut self, folder: &Path) {
        if self.site.is_some() {
            return;
        }
        let Ok(mut app) = App::open(folder, true) else {
            return;
        };
        app.quiet = true;
        let Ok((listener, port)) = bind_available("127.0.0.1", 3000, true) else {
            return;
        };
        self.site = Some(format!("http://127.0.0.1:{port}"));
        std::thread::spawn(move || serve_listener(Arc::new(app), listener));
    }
}

/// When the app's files last changed.
fn stamp(folder: &Path) -> Vec<Option<SystemTime>> {
    app_files(folder)
        .iter()
        .map(|f| f.metadata().and_then(|m| m.modified()).ok())
        .collect()
}

fn show(at: usize, lesson: &Lesson) {
    let all = WORDS.len() + WEBSITE.len();
    println!(
        "\n  {}\n  {}\n\n{}\n",
        tint("2", &format!("{} of {all}", at + 1)),
        tint("35;1", lesson.title),
        prose(lesson.teach)
    );
    if !lesson.example.is_empty() {
        println!("{}\n", code(lesson.example));
    }
}

fn show_task(lesson: &Lesson) {
    println!("  {}\n{}\n", tint("1", "Your turn"), prose(lesson.task));
}

fn not_yet(why: &str) -> String {
    format!("  {}{}", tint("33", "Not yet."), &prose(why)[1..])
}

/// Text with a margin, and the `code` in it standing out.
fn prose(text: &str) -> String {
    text.lines()
        .map(|line| {
            let words: String = line
                .split('`')
                .enumerate()
                .map(|(i, part)| {
                    if i % 2 == 1 && !io::stdout().is_terminal() {
                        format!("`{part}`")
                    } else if i % 2 == 1 {
                        tint("36", part)
                    } else {
                        part.to_string()
                    }
                })
                .collect();
            format!("  {words}").trim_end().to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Code in the same colors as in the editor.
fn code(text: &str) -> String {
    let mut carry = highlight::Carry::default();
    text.trim_matches('\n')
        .lines()
        .map(|line| {
            let chars: Vec<char> = line.chars().collect();
            let styles = highlight::line(&chars, &mut carry);
            let mut out = String::from("    ");
            let mut last = None;
            for (c, style) in chars.iter().zip(styles) {
                if io::stdout().is_terminal() && last != Some(style) {
                    out.push_str("\x1b[0m");
                    out.push_str(&style.ansi());
                    last = Some(style);
                }
                out.push(*c);
            }
            if last.is_some() {
                out.push_str("\x1b[0m");
            }
            out.trim_end().to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `None` if this isn't a command, and `Some(None)` if the lesson goes on after it.
fn command(text: &str, lesson: &Lesson) -> Option<Option<Next>> {
    match text {
        "" => {}
        "hint" => println!("{}", prose(lesson.hint)),
        "answer" => println!("{}", code(lesson.answer)),
        "help" => print!("{COMMANDS}"),
        "skip" | "next" => return Some(Some(Next::Skip)),
        "back" => return Some(Some(Next::Back)),
        "quit" | "exit" | "q" | ".exit" | ".quit" => return Some(Some(Next::Quit)),
        _ => print!("{}", help_with(text.strip_prefix("help ")?)),
    }
    Some(None)
}

/// Prints, and remembers what was printed.
#[derive(Clone, Default)]
struct Heard {
    said: Rc<RefCell<Vec<u8>>>,
    quiet: Rc<Cell<bool>>,
}

impl Heard {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.said.borrow()).into_owned()
    }
}

impl Write for Heard {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if !self.quiet.get() {
            io::stdout().write_all(bytes)?;
        }
        self.said.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        io::stdout().flush()
    }
}

fn run_example(code: &str, out: &Heard) {
    let mut sink = out.clone();
    let mut it = Interp::new(&mut sink, Arc::new(Db::memory()));
    let _ = it.run_line("example", &parse(code).program);
}

/// Where a learner's code runs. It remembers what was typed before.
struct Desk<'a> {
    lesson: &'a Lesson,
    out: &'a Heard,
    it: Interp<'a>,
    entries: Vec<Source>,
}

impl<'a> Desk<'a> {
    fn new(lesson: &'a Lesson, out: &'a Heard, sink: &'a mut Heard) -> Self {
        let mut it = Interp::new(sink, Arc::new(Db::memory()));
        let _ = it.run_line("start", &parse(lesson.start).program);
        Desk {
            lesson,
            out,
            it,
            entries: Vec::new(),
        }
    }

    /// Run some code. `None` if it has a mistake, which is shown, or whether the lesson is done
    /// and if not, what's missing.
    fn enter(&mut self, text: &str) -> Option<Result<(), String>> {
        let name = format!("input {}", self.entries.len() + 1);
        let parsed = parse(text);
        if !parsed.errors.is_empty() {
            for e in &parsed.errors {
                print!("{}", format_diagnostic(&name, text, e));
            }
            return None;
        }
        self.entries.push(Source {
            path: name.clone().into(),
            name: name.clone(),
            text: text.to_string(),
            program: vec![],
            modified: None,
            imported: false,
        });
        self.out.said.borrow_mut().clear();
        match self.it.run_line(&name, &parsed.program) {
            Ok(Some(value)) if !self.out.quiet.get() => println!("{}", shown(&value)),
            Ok(_) => {}
            Err(e) => {
                print!("{}", format_runtime(&e, &self.entries));
                return None;
            }
        }
        Some(self.check(text))
    }

    fn check(&mut self, code: &str) -> Result<(), String> {
        let output = self.out.text();
        self.it.set("output", Value::str(output));
        self.it.set("code", Value::str(code));
        let loud = self.out.quiet.replace(true);
        let missing = self.lesson.checks.iter().find(|(question, _)| {
            let answer = self.it.run_line("check", &parse(question).program);
            !matches!(answer, Ok(Some(v)) if v.truthy())
        });
        self.out.quiet.set(loud);
        missing.map_or(Ok(()), |(_, why)| Err(why.to_string()))
    }
}

/// Check the website the way a visitor would see it, with an empty database.
fn check_website(folder: &Path, lesson: &Lesson) -> Result<(), String> {
    let mut app = App::open_for_tests(folder)?;
    app.quiet = true;
    let app = Arc::new(app);
    let code: String = app_files(folder)
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .collect::<Vec<_>>()
        .join("\n");
    for (question, why) in lesson.checks {
        let yes = if *question == TESTS_PASS {
            run_tests(folder, "")?.iter().all(|t| t.error.is_none())
        } else {
            app.answers(question, &code)
        };
        // A page that shows an error can have the right things in it by accident.
        if let Some(error) = app.take_error() {
            return Err(error);
        }
        if !yes {
            return Err(not_yet(why));
        }
    }
    Ok(())
}

/// The website as it is before lesson `n` of the second part, if every lesson used my answers.
fn website_before(n: usize) -> String {
    WEBSITE[..n]
        .iter()
        .fold(FIRST_APP.to_string(), |app, lesson| {
            if lesson.replaces.is_empty() {
                app + lesson.answer
            } else {
                app.replacen(lesson.replaces, lesson.answer, 1)
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet() -> Heard {
        let out = Heard::default();
        out.quiet.set(true);
        out
    }

    #[test]
    fn every_answer_passes_and_nothing_else_does() {
        for lesson in WORDS {
            let title = lesson.title;
            for code in [lesson.example, lesson.start, lesson.answer] {
                assert_eq!(parse(code).errors, [], "{title}");
            }
            let (out, mut sink) = (quiet(), quiet());
            sink.said = out.said.clone();
            let mut desk = Desk::new(lesson, &out, &mut sink);
            assert!(
                matches!(desk.enter("$nothing = 1"), Some(Err(_))),
                "{title}: passes without doing anything"
            );
            assert_eq!(desk.enter(lesson.answer), Some(Ok(())), "{title}");
            for (question, why) in lesson.checks {
                assert_eq!(parse(question).errors, [], "{title}");
                assert!(!why.is_empty() && !lesson.hint.is_empty(), "{title}");
            }
        }
    }

    #[test]
    fn examples_print_what_they_show() {
        for lesson in WORDS.iter().filter(|l| !l.example.is_empty()) {
            let mut sink = quiet();
            let out = sink.clone();
            let mut it = Interp::new(&mut sink, Arc::new(Db::memory()));
            let ran = it.run_line("example", &parse(lesson.example).program);
            assert!(ran.is_ok(), "{}: {ran:?}", lesson.title);
            assert!(!out.text().is_empty(), "{}", lesson.title);
        }
    }

    #[test]
    fn the_website_grows_with_every_lesson() {
        let folder = std::env::temp_dir().join(format!("rebecca-learn-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for (n, lesson) in WEBSITE.iter().enumerate() {
            let title = lesson.title;
            let write = |text: String| std::fs::write(folder.join("app.rebecca"), text).unwrap();
            write(website_before(n));
            let before = check_website(&folder, lesson);
            assert!(before.is_err(), "{title}: passes without doing anything");
            write(website_before(n + 1));
            assert_eq!(check_website(&folder, lesson), Ok(()), "{title}");
            assert_eq!(parse(lesson.example).errors, [], "{title}");
        }
        // Mistakes are shown, not swallowed.
        let broken = website_before(1).replace("\"Ada's page\"", "$nobody");
        std::fs::write(folder.join("app.rebecca"), broken).unwrap();
        let error = check_website(&folder, &WEBSITE[0]).unwrap_err();
        assert!(error.contains("$nobody"), "{error}");
        // Not even when the page that shows the mistake has what the lesson asks for.
        let broken = website_before(2).replace("\"I'm learning Rebecca.\"", "$nobody");
        std::fs::write(folder.join("app.rebecca"), broken).unwrap();
        let error = check_website(&folder, &WEBSITE[1]).unwrap_err();
        assert!(error.contains("$nobody"), "{error}");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn lessons_fit_on_a_screen() {
        for lesson in WORDS.iter().chain(WEBSITE) {
            for text in [lesson.teach, lesson.task, lesson.hint] {
                assert_eq!(text.matches('`').count() % 2, 0, "{text}");
                for line in text.lines() {
                    assert!(line.chars().count() <= 90, "{line}");
                }
            }
        }
        let themes = rebecca_core::chill::style::theme::PRESETS;
        let looks = WEBSITE.iter().find(|l| l.teach.contains("themes are"));
        for theme in &themes[1..] {
            assert!(looks.unwrap().teach.contains(theme.name), "{}", theme.name);
        }
    }
}
