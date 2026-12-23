//! `rebecca edit`: a full modal TUI IDE made for Rebecca.
//!
//! Left file tree sidebar (`Ctrl-B`), multi-file buffer tabs (`gt`/`gT`), fuzzy file finder
//! (`Ctrl-P`), switchable bottom IDE panel (Output / Problems / Routes / DB), mouse support,
//! Vim keys, Rebecca highlighting, Tab snippets, completion, and live parser diagnostics.

mod highlight;
mod snippets;
mod term;
mod workspace;

use std::io::{self, BufRead, BufReader, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rebecca_core::chill::interp::{BUILTINS, UI_BUILTINS};
use rebecca_core::chill::lexer::KEYWORDS;

use term::{Key, MouseEvent, MouseKind};
use workspace::{
    git_commit, git_diff_lines, git_stage, git_stage_all, git_unstage, same_path, scan_db_lines,
    scan_git, scan_problems, scan_routes, BottomTab, FileTree, FuzzyFinder, GitInfo, GitStatus,
    ProblemItem, RouteItem,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Normal,
    Insert,
    Visual,
    VisualLine,
    Command,
    Search,
    Fuzzy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    Editor,
    Tree,
    Panel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SidebarTab {
    Explorer,
    Git,
}

#[derive(Clone)]
enum GitRow {
    Header(String, &'static str),
    Item {
        path: PathBuf,
        rel: String,
        status: GitStatus,
        staged: bool,
    },
}

#[derive(Clone)]
struct BufferState {
    path: Option<PathBuf>,
    lines: Vec<Vec<char>>,
    dirty: bool,
    cy: usize,
    cx: usize,
    want_x: usize,
    top: usize,
    left: usize,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    diags: Vec<Diag>,
    purple_tokens: Vec<rebecca_core::PurpleToken>,
}

#[derive(Clone)]
struct Snap {
    lines: Vec<Vec<char>>,
    cy: usize,
    cx: usize,
}

#[derive(Clone, Debug)]
struct Diag {
    line: usize,
    col: usize,
    len: usize,
    message: String,
    hint: Option<String>,
    runtime: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Info,
    Good,
    Bad,
}

struct Editor {
    lines: Vec<Vec<char>>,
    path: Option<PathBuf>,
    dirty: bool,
    cy: usize,
    cx: usize,
    want_x: usize,
    top: usize,
    left: usize,
    mode: Mode,
    input: String,
    msg: (String, Tone),
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    yank: (Vec<Vec<char>>, bool),
    pending: String,
    search: Option<String>,
    anchor: (usize, usize),
    diags: Vec<Diag>,
    purple_tokens: Vec<rebecca_core::PurpleToken>,
    diags_stale: bool,
    last_edit: Instant,
    output: Arc<Mutex<Vec<String>>>,
    show_output: bool,
    child: Option<(Child, bool)>,
    completions: Vec<String>,
    comp_index: usize,
    rows: usize,
    cols: usize,
    quit: bool,
    insert_snapshot_taken: bool,
    // Multi-file TUI IDE state
    buffers: Vec<BufferState>,
    active_buf: usize,
    tree: FileTree,
    show_tree: bool,
    sidebar_tab: SidebarTab,
    git_selected: usize,
    git_scroll: usize,
    focus: Focus,
    fuzzy: Option<FuzzyFinder>,
    bottom_tab: BottomTab,
    panel_selected: usize,
    problems: Vec<ProblemItem>,
    routes: Vec<RouteItem>,
    db_lines: Vec<String>,
    git: GitInfo,
    tab_hits: Vec<(usize, usize, usize)>, // (start_col, end_col, buf_idx)
}

const DOCS: &[(&str, &str)] = &[
    (
        "page",
        "page(\"Title\") { ... } sets the title and holds the page's elements",
    ),
    ("heading", "heading(\"Text\") big title"),
    ("subheading", "subheading(\"Text\") section title"),
    ("text", "text(\"Paragraph\")"),
    ("muted", "muted(\"Quiet text\")"),
    ("card", "card { ... } a bordered box"),
    ("grid", "grid { ... } responsive columns"),
    ("row", "row { ... } side by side"),
    ("hero", "hero(\"Title\", \"Subtitle\") { ... } big intro"),
    (
        "button",
        "button(\"Label\", \"/path\", \"ghost\"|\"danger\")",
    ),
    ("link", "link(\"Label\", \"/path\")"),
    (
        "form",
        "form(\"/path\") { field(...) submit(...) } or form(Model, \"/path\", $record)",
    ),
    (
        "field",
        "field(\"name\", \"Label\", \"email\"|\"password\"|\"number\", $value)",
    ),
    ("table", "table($records, [\"col\", ...])"),
    (
        "badge",
        "badge(\"Text\", \"success\"|\"danger\"|\"warning\")",
    ),
    (
        "alert",
        "alert(\"Text\", \"success\"|\"danger\"|\"warning\")",
    ),
    ("stat", "stat(\"Label\", $value)"),
    ("empty", "empty(\"Nothing here yet\")"),
    (
        "redirect",
        "redirect(\"/path\", \"Optional flash message\") ends the handler",
    ),
    (
        "require_login",
        "require_login() sends visitors to /login, returns the user",
    ),
    (
        "current_user",
        "current_user() the logged-in user record, or null",
    ),
    (
        "auth",
        "auth turns on /signup, /login, /logout and a User model",
    ),
    ("app", "app({ name: \"My App\", color: \"purple\" })"),
    ("nav", "nav(\"Label\", \"/path\") adds a top-bar link"),
    (
        "debug",
        "debug($x) prints $x to the log and shows it on the page in dev",
    ),
    ("print", "print(...) writes to the output"),
    ("json", "json($value) responds with JSON"),
    ("not_found", "not_found() responds with the 404 page"),
    ("map", "$list.map(fn($x) { return ... })"),
    ("filter", "$list.filter(fn($x) { return ... })"),
    ("sort_by", "$list.sort_by(\"field\", \"desc\")"),
    ("ago", "ago($time) like \"3 hours ago\""),
    ("date", "date($time, \"%B %e, %Y\")"),
    ("money", "money(12.5) gives \"$12.50\""),
    ("truncate", "truncate($text, 120)"),
    ("plural", "plural($n, \"post\") gives \"3 posts\""),
    (
        "model",
        "model Post { title: text required, body: longtext }",
    ),
];

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn indent_of(line: &[char]) -> usize {
    line.iter().take_while(|c| **c == ' ').count()
}

fn paint_raw(s: &str) -> String {
    // Strip ANSI escapes from child output so they can't break the screen layout.
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for n in chars.by_ref() {
                if n.is_ascii_alphabetic() {
                    break;
                }
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

impl Editor {
    fn read_lines(path: &Option<PathBuf>) -> (Vec<Vec<char>>, (String, Tone)) {
        let (lines, msg) = match path {
            Some(p) if p.exists() && p.is_file() => match std::fs::read_to_string(p) {
                Ok(text) => {
                    let lines: Vec<Vec<char>> = text
                        .replace('\t', "    ")
                        .lines()
                        .map(|l| l.chars().collect())
                        .collect();
                    let n = lines.len();
                    (
                        lines,
                        (format!("\"{}\" {n} lines", p.display()), Tone::Info),
                    )
                }
                Err(e) => (
                    vec![vec![]],
                    (format!("Couldn't open {}: {e}", p.display()), Tone::Bad),
                ),
            },
            Some(p) => (
                vec!["#define CHILL".chars().collect(), vec![], vec![]],
                (format!("\"{}\" [new file]", p.display()), Tone::Info),
            ),
            None => (
                vec!["#define CHILL".chars().collect(), vec![], vec![]],
                ("New file. Save it with :w name.rebecca".into(), Tone::Info),
            ),
        };
        let lines = if lines.is_empty() {
            vec![vec![]]
        } else {
            lines
        };
        (lines, msg)
    }

    fn open_workspace(root: PathBuf, path: Option<PathBuf>, show_tree: bool) -> Editor {
        let tree = FileTree::new(root);
        let path = path.or_else(|| tree.first_rebecca_file());
        let (lines, msg) = Self::read_lines(&path);
        let (rows, cols) = term::size();
        let initial_buf = BufferState {
            path: path.clone(),
            lines: lines.clone(),
            dirty: false,
            cy: 0,
            cx: 0,
            want_x: 0,
            top: 0,
            left: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            diags: Vec::new(),
            purple_tokens: Vec::new(),
        };
        let mut ed = Editor {
            lines,
            path,
            dirty: false,
            cy: 0,
            cx: 0,
            want_x: 0,
            top: 0,
            left: 0,
            mode: Mode::Normal,
            input: String::new(),
            msg,
            undo: Vec::new(),
            redo: Vec::new(),
            yank: (Vec::new(), false),
            pending: String::new(),
            search: None,
            anchor: (0, 0),
            diags: Vec::new(),
            purple_tokens: Vec::new(),
            diags_stale: true,
            last_edit: Instant::now() - Duration::from_secs(1),
            output: Arc::new(Mutex::new(Vec::new())),
            show_output: false,
            child: None,
            completions: Vec::new(),
            comp_index: 0,
            rows,
            cols,
            quit: false,
            insert_snapshot_taken: false,
            buffers: vec![initial_buf],
            active_buf: 0,
            tree,
            show_tree,
            sidebar_tab: SidebarTab::Explorer,
            git_selected: 0,
            git_scroll: 0,
            focus: Focus::Editor,
            fuzzy: None,
            bottom_tab: BottomTab::Output,
            panel_selected: 0,
            problems: Vec::new(),
            routes: Vec::new(),
            db_lines: Vec::new(),
            git: GitInfo::default(),
            tab_hits: Vec::new(),
        };
        ed.refresh_workspace_panels();
        ed
    }

    fn open(path: Option<PathBuf>) -> Editor {
        let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self::open_workspace(root, path, false)
    }

    fn sync_active_to_buffer(&mut self) {
        if let Some(buf) = self.buffers.get_mut(self.active_buf) {
            buf.path = self.path.clone();
            buf.lines = self.lines.clone();
            buf.dirty = self.dirty;
            buf.cy = self.cy;
            buf.cx = self.cx;
            buf.want_x = self.want_x;
            buf.top = self.top;
            buf.left = self.left;
            buf.undo = self.undo.clone();
            buf.redo = self.redo.clone();
            buf.diags = self.diags.clone();
            buf.purple_tokens = self.purple_tokens.clone();
        }
    }

    fn load_buffer(&mut self, idx: usize) {
        if idx >= self.buffers.len() {
            return;
        }
        self.active_buf = idx;
        let buf = self.buffers[idx].clone();
        self.path = buf.path;
        self.lines = buf.lines;
        self.dirty = buf.dirty;
        self.cy = buf.cy;
        self.cx = buf.cx;
        self.want_x = buf.want_x;
        self.top = buf.top;
        self.left = buf.left;
        self.undo = buf.undo;
        self.redo = buf.redo;
        self.diags = buf.diags;
        self.purple_tokens = buf.purple_tokens;
        self.diags_stale = true;
        self.pending.clear();
        self.clamp();
    }

    fn switch_buffer(&mut self, idx: usize) {
        if idx >= self.buffers.len() || idx == self.active_buf {
            return;
        }
        self.sync_active_to_buffer();
        self.load_buffer(idx);
        self.refresh_diags();
    }

    fn next_buffer(&mut self) {
        if self.buffers.len() > 1 {
            let next = (self.active_buf + 1) % self.buffers.len();
            self.switch_buffer(next);
        }
    }

    fn prev_buffer(&mut self) {
        if self.buffers.len() > 1 {
            let prev = if self.active_buf == 0 {
                self.buffers.len() - 1
            } else {
                self.active_buf - 1
            };
            self.switch_buffer(prev);
        }
    }

    fn close_buffer(&mut self, force: bool) {
        if self.dirty && !force {
            self.say(
                "Unsaved changes. :w to save or :bd! to force close.",
                Tone::Bad,
            );
            return;
        }
        if self.buffers.len() <= 1 {
            self.quit = true;
            return;
        }
        self.buffers.remove(self.active_buf);
        let next = self.active_buf.min(self.buffers.len() - 1);
        self.load_buffer(next);
        self.refresh_diags();
    }

    fn open_file(&mut self, path: PathBuf) {
        self.sync_active_to_buffer();
        if let Some(idx) = self
            .buffers
            .iter()
            .position(|b| b.path.as_ref().is_some_and(|p| same_path(p, &path)))
        {
            self.load_buffer(idx);
            self.focus = Focus::Editor;
            self.refresh_diags();
            return;
        }
        let (lines, msg) = Self::read_lines(&Some(path.clone()));
        let buf = BufferState {
            path: Some(path),
            lines,
            dirty: false,
            cy: 0,
            cx: 0,
            want_x: 0,
            top: 0,
            left: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            diags: Vec::new(),
            purple_tokens: Vec::new(),
        };
        // Replace an untouched untitled buffer instead of keeping it empty
        if self.buffers.len() == 1 && self.buffers[0].path.is_none() && !self.buffers[0].dirty {
            self.buffers[0] = buf;
            self.load_buffer(0);
        } else {
            self.buffers.push(buf);
            let idx = self.buffers.len() - 1;
            self.load_buffer(idx);
        }
        self.msg = msg;
        self.focus = Focus::Editor;
        self.refresh_diags();
    }

    fn open_at(&mut self, path: PathBuf, line: usize, col: usize) {
        self.open_file(path);
        self.cy = line.min(self.lines.len().saturating_sub(1));
        self.cx = col;
        self.clamp();
        self.top = self.cy.saturating_sub(self.text_rows() / 3);
    }

    fn toggle_tree(&mut self) {
        self.show_tree = !self.show_tree;
        if self.show_tree {
            self.tree.refresh();
            self.focus = Focus::Tree;
        } else if self.focus == Focus::Tree {
            self.focus = Focus::Editor;
        }
    }

    fn toggle_git_sidebar(&mut self) {
        self.git = scan_git(&self.tree.root);
        if self.show_tree && self.sidebar_tab == SidebarTab::Git && self.focus == Focus::Tree {
            self.sidebar_tab = SidebarTab::Explorer;
        } else {
            self.show_tree = true;
            self.sidebar_tab = SidebarTab::Git;
            self.focus = Focus::Tree;
            self.clamp_git_selection();
        }
    }

    fn git_rows(&self) -> Vec<GitRow> {
        let mut rows = Vec::new();
        let staged = self.git.staged_entries();
        let unstaged = self.git.unstaged_entries();
        if !staged.is_empty() {
            rows.push(GitRow::Header(
                format!("STAGED ({})", staged.len()),
                "\x1b[1;38;2;166;227;161m",
            ));
            for e in staged {
                if let Some(st) = e.staged {
                    rows.push(GitRow::Item {
                        path: e.path.clone(),
                        rel: e.rel.clone(),
                        status: st,
                        staged: true,
                    });
                }
            }
        }
        if !unstaged.is_empty() {
            rows.push(GitRow::Header(
                format!("CHANGES ({})", unstaged.len()),
                "\x1b[1;38;2;249;226;175m",
            ));
            for e in unstaged {
                if let Some(st) = e.unstaged {
                    rows.push(GitRow::Item {
                        path: e.path.clone(),
                        rel: e.rel.clone(),
                        status: st,
                        staged: false,
                    });
                }
            }
        }
        rows
    }

    fn clamp_git_selection(&mut self) {
        let rows = self.git_rows();
        if rows.is_empty() {
            self.git_selected = 0;
            return;
        }
        if self.git_selected >= rows.len() {
            self.git_selected = rows.len() - 1;
        }
        if matches!(rows.get(self.git_selected), Some(GitRow::Header(..))) {
            if let Some(idx) = rows
                .iter()
                .enumerate()
                .skip(self.git_selected)
                .find(|(_, r)| matches!(r, GitRow::Item { .. }))
                .or_else(|| {
                    rows.iter()
                        .enumerate()
                        .find(|(_, r)| matches!(r, GitRow::Item { .. }))
                })
                .map(|(i, _)| i)
            {
                self.git_selected = idx;
            }
        }
    }

    fn show_diff_for(&mut self, path: &Path, staged: bool) {
        let root = self.git.toplevel.as_deref().unwrap_or(&self.tree.root);
        let lines = git_diff_lines(root, path, staged);
        self.bottom_tab = BottomTab::Output;
        let mut out = self.output.lock().unwrap();
        out.clear();
        out.push(format!(
            "▶ git diff{} {}",
            if staged { " --cached" } else { "" },
            path.strip_prefix(&self.tree.root).unwrap_or(path).display()
        ));
        for l in lines {
            out.push(l);
        }
        drop(out);
        self.show_output = true;
    }

    fn open_fuzzy(&mut self) {
        let files = self.tree.all_files();
        self.fuzzy = Some(FuzzyFinder::open(&self.tree.root, files));
        self.mode = Mode::Fuzzy;
    }

    fn refresh_workspace_panels(&mut self) {
        let active_text = self.text();
        self.problems = scan_problems(&self.tree.root, self.path.as_deref(), &active_text);
        self.routes = scan_routes(&self.tree.root);
        self.db_lines = scan_db_lines(&self.tree.root);
        self.git = scan_git(&self.tree.root);
    }

    fn switch_bottom_tab(&mut self, tab: BottomTab) {
        if self.show_output && self.bottom_tab == tab {
            self.show_output = false;
            if self.focus == Focus::Panel {
                self.focus = Focus::Editor;
            }
            return;
        }
        self.bottom_tab = tab;
        self.show_output = true;
        self.panel_selected = 0;
        self.refresh_workspace_panels();
    }

    fn has_any_dirty(&self) -> bool {
        if self.dirty {
            return true;
        }
        self.buffers
            .iter()
            .enumerate()
            .any(|(i, b)| i != self.active_buf && b.dirty)
    }

    fn text(&self) -> String {
        let mut s = self
            .lines
            .iter()
            .map(|l| l.iter().collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        s.push('\n');
        s
    }

    fn line(&self) -> &Vec<char> {
        &self.lines[self.cy]
    }

    fn say(&mut self, text: impl Into<String>, tone: Tone) {
        self.msg = (text.into(), tone);
    }

    fn out(&self, line: impl Into<String>) {
        let mut o = self.output.lock().unwrap();
        o.push(line.into());
        let len = o.len();
        if len > 2000 {
            o.drain(..len - 2000);
        }
    }

    // ----- editing primitives -----

    fn checkpoint(&mut self) {
        self.undo.push(Snap {
            lines: self.lines.clone(),
            cy: self.cy,
            cx: self.cx,
        });
        if self.undo.len() > 300 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.diags_stale = true;
        self.last_edit = Instant::now();
        self.diags.retain(|d| !d.runtime);
    }

    fn clamp(&mut self) {
        self.cy = self.cy.min(self.lines.len() - 1);
        let max = if self.mode == Mode::Insert {
            self.line().len()
        } else {
            self.line().len().saturating_sub(1)
        };
        self.cx = self.cx.min(max);
    }

    fn insert_char(&mut self, c: char) {
        let (y, x) = (self.cy, self.cx);
        self.lines[y].insert(x, c);
        self.cx += 1;
        self.changed();
    }

    fn insert_str(&mut self, s: &str) {
        for c in s.chars() {
            if c == '\n' {
                self.split_line(false);
            } else {
                self.insert_char(c);
            }
        }
    }

    fn split_line(&mut self, smart: bool) {
        let (y, x) = (self.cy, self.cx);
        let rest: Vec<char> = self.lines[y].split_off(x);
        let mut indent = indent_of(&self.lines[y]);
        let before = self.lines[y].iter().rev().find(|c| **c != ' ').copied();
        if smart && matches!(before, Some('{') | Some('(') | Some('[')) {
            indent += 2;
        }
        let closes = smart && matches!(rest.first(), Some('}') | Some(')') | Some(']'));
        let mut new_line = vec![' '; indent];
        if closes {
            let mut closer = vec![' '; indent.saturating_sub(2)];
            closer.extend(rest);
            self.lines.insert(y + 1, new_line.clone());
            self.lines.insert(y + 2, closer);
        } else {
            new_line.extend(rest.into_iter().skip_while(|c| *c == ' ' && smart));
            self.lines.insert(y + 1, new_line);
        }
        self.cy = y + 1;
        self.cx = indent;
        self.changed();
    }

    fn backspace(&mut self) {
        let (y, x) = (self.cy, self.cx);
        if x == 0 {
            if y == 0 {
                return;
            }
            let line = self.lines.remove(y);
            self.cy -= 1;
            self.cx = self.lines[self.cy].len();
            self.lines[self.cy].extend(line);
        } else {
            let line = &mut self.lines[y];
            let pair = matches!(
                (line.get(x - 1), line.get(x)),
                (Some('('), Some(')'))
                    | (Some('['), Some(']'))
                    | (Some('{'), Some('}'))
                    | (Some('"'), Some('"'))
            );
            if line[..x].iter().all(|c| *c == ' ') && x >= 2 {
                let n = if x % 2 == 0 { 2 } else { 1 };
                line.drain(x - n..x);
                self.cx -= n;
            } else {
                line.remove(x - 1);
                if pair {
                    line.remove(x - 1);
                }
                self.cx -= 1;
            }
        }
        self.changed();
    }

    fn delete_range(&mut self, a: (usize, usize), b: (usize, usize)) -> Vec<Vec<char>> {
        // Charwise, from a (inclusive) to b (exclusive).
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let mut taken = Vec::new();
        if a.0 == b.0 {
            let end = b.1.min(self.lines[a.0].len());
            let start = a.1.min(end);
            taken.push(self.lines[a.0].drain(start..end).collect());
        } else {
            let at = a.1.min(self.lines[a.0].len());
            let first: Vec<char> = self.lines[a.0].split_off(at);
            taken.push(first);
            for _ in a.0 + 1..b.0 {
                taken.push(self.lines.remove(a.0 + 1));
            }
            let last = self.lines.remove(a.0 + 1);
            let cut = b.1.min(last.len());
            taken.push(last[..cut].to_vec());
            self.lines[a.0].extend_from_slice(&last[cut..]);
        }
        self.cy = a.0;
        self.cx = a.1;
        self.changed();
        taken
    }

    fn delete_lines(&mut self, from: usize, to: usize) -> Vec<Vec<char>> {
        let to = to.min(self.lines.len() - 1);
        let taken: Vec<Vec<char>> = self.lines.drain(from..=to).collect();
        if self.lines.is_empty() {
            self.lines.push(vec![]);
        }
        self.cy = from.min(self.lines.len() - 1);
        self.cx = indent_of(&self.lines[self.cy]);
        self.changed();
        taken
    }

    // ----- motions -----

    fn word_forward(&self, (mut y, mut x): (usize, usize), end: bool) -> (usize, usize) {
        let cls = |c: char| {
            if is_word(c) {
                1
            } else if c == ' ' {
                0
            } else {
                2
            }
        };
        if end {
            x += 1;
            loop {
                while x >= self.lines[y].len() {
                    if y + 1 >= self.lines.len() {
                        return (y, self.lines[y].len().saturating_sub(1));
                    }
                    y += 1;
                    x = 0;
                }
                if self.lines[y][x] != ' ' {
                    break;
                }
                x += 1;
            }
            let k = cls(self.lines[y][x]);
            while x + 1 < self.lines[y].len() && cls(self.lines[y][x + 1]) == k {
                x += 1;
            }
            return (y, x);
        }
        let line = &self.lines[y];
        if x < line.len() {
            let k = cls(line[x]);
            while x < line.len() && cls(line[x]) == k && k != 0 {
                x += 1;
            }
        }
        loop {
            while x < self.lines[y].len() && self.lines[y][x] == ' ' {
                x += 1;
            }
            if x < self.lines[y].len() || y + 1 >= self.lines.len() {
                return (y, x);
            }
            y += 1;
            x = 0;
            if self.lines[y].is_empty() {
                return (y, 0);
            }
        }
    }

    fn word_back(&self, (mut y, mut x): (usize, usize)) -> (usize, usize) {
        let cls = |c: char| {
            if is_word(c) {
                1
            } else if c == ' ' {
                0
            } else {
                2
            }
        };
        loop {
            if x == 0 {
                if y == 0 {
                    return (0, 0);
                }
                y -= 1;
                x = self.lines[y].len();
                if x == 0 {
                    return (y, 0);
                }
                continue;
            }
            x -= 1;
            if self.lines[y][x] != ' ' {
                break;
            }
        }
        let k = cls(self.lines[y][x]);
        while x > 0 && cls(self.lines[y][x - 1]) == k {
            x -= 1;
        }
        (y, x)
    }

    fn matching_bracket(&self) -> Option<(usize, usize)> {
        let c = *self.line().get(self.cx)?;
        let (open, close, fwd) = match c {
            '(' => ('(', ')', true),
            '[' => ('[', ']', true),
            '{' => ('{', '}', true),
            ')' => ('(', ')', false),
            ']' => ('[', ']', false),
            '}' => ('{', '}', false),
            _ => return None,
        };
        let mut depth = 0i32;
        let (mut y, mut x) = (self.cy as i64, self.cx as i64);
        loop {
            let ch = self.lines[y as usize].get(x as usize).copied();
            if ch == Some(open) {
                depth += if fwd { 1 } else { -1 };
            } else if ch == Some(close) {
                depth += if fwd { -1 } else { 1 };
            }
            if depth == 0 {
                return Some((y as usize, x as usize));
            }
            if fwd {
                x += 1;
                while x as usize >= self.lines[y as usize].len() {
                    y += 1;
                    x = 0;
                    if y as usize >= self.lines.len() {
                        return None;
                    }
                    if !self.lines[y as usize].is_empty() {
                        break;
                    }
                }
            } else {
                x -= 1;
                while x < 0 {
                    y -= 1;
                    if y < 0 {
                        return None;
                    }
                    x = self.lines[y as usize].len() as i64 - 1;
                }
            }
        }
    }

    /// Where a motion key moves the cursor. The bool says whether it's linewise.
    fn motion(&self, key: Key, count: usize) -> Option<((usize, usize), bool)> {
        let (y, x) = (self.cy, self.cx);
        let last = self.lines.len() - 1;
        Some(match key {
            Key::Char('h') | Key::Left => ((y, x.saturating_sub(count)), false),
            Key::Char('l') | Key::Right => ((y, (x + count).min(self.line().len())), false),
            Key::Char('j') | Key::Down => (((y + count).min(last), x), true),
            Key::Char('k') | Key::Up => ((y.saturating_sub(count), x), true),
            Key::Char('0') | Key::Home => ((y, 0), false),
            Key::Char('^') => ((y, indent_of(self.line())), false),
            Key::Char('$') | Key::End => ((y, self.line().len()), false),
            Key::Char('G') => (
                ((if count > 1 { count - 1 } else { last }).min(last), 0),
                true,
            ),
            Key::Char('w') => {
                let mut p = (y, x);
                for _ in 0..count {
                    p = self.word_forward(p, false);
                }
                (p, false)
            }
            Key::Char('e') => {
                let mut p = (y, x);
                for _ in 0..count {
                    p = self.word_forward(p, true);
                }
                ((p.0, p.1 + 1), false)
            }
            Key::Char('b') => {
                let mut p = (y, x);
                for _ in 0..count {
                    p = self.word_back(p);
                }
                (p, false)
            }
            Key::Char('%') => (self.matching_bracket()?, false),
            _ => return None,
        })
    }

    fn text_object(&self, kind: char, inner: bool) -> Option<((usize, usize), (usize, usize))> {
        let line = self.line();
        let x = self.cx.min(line.len().saturating_sub(1));
        match kind {
            'w' => {
                if line.is_empty() {
                    return None;
                }
                let k = is_word(line[x]);
                let mut a = x;
                while a > 0 && is_word(line[a - 1]) == k && line[a - 1] != ' ' {
                    a -= 1;
                }
                let mut b = x;
                while b < line.len() && is_word(line[b]) == k && line[b] != ' ' {
                    b += 1;
                }
                if !inner {
                    while b < line.len() && line[b] == ' ' {
                        b += 1;
                    }
                }
                Some(((self.cy, a), (self.cy, b)))
            }
            '"' => {
                let quotes: Vec<usize> = line
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| **c == '"')
                    .map(|(i, _)| i)
                    .collect();
                let pair = quotes
                    .chunks(2)
                    .find(|p| p.len() == 2 && p[0] <= x && x <= p[1])
                    .or_else(|| quotes.chunks(2).find(|p| p.len() == 2 && p[0] > x))?;
                Some(if inner {
                    ((self.cy, pair[0] + 1), (self.cy, pair[1]))
                } else {
                    ((self.cy, pair[0]), (self.cy, pair[1] + 1))
                })
            }
            '(' | ')' | 'b' | '{' | '}' | 'B' | '[' | ']' => {
                let (open, close) = match kind {
                    '(' | ')' | 'b' => ('(', ')'),
                    '[' | ']' => ('[', ']'),
                    _ => ('{', '}'),
                };
                // Walk back to the enclosing opener.
                let (mut y, mut xx) = (self.cy, x as i64);
                let mut depth = 0;
                loop {
                    if xx < 0 {
                        if y == 0 {
                            return None;
                        }
                        y -= 1;
                        xx = self.lines[y].len() as i64 - 1;
                        continue;
                    }
                    let c = self.lines[y].get(xx as usize).copied();
                    if c == Some(close) && !(y == self.cy && xx as usize == x) {
                        depth += 1;
                    } else if c == Some(open) {
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                    }
                    xx -= 1;
                }
                let start = (y, xx as usize);
                let mut probe = Editor {
                    lines: self.lines.clone(),
                    ..Editor::blank()
                };
                probe.cy = start.0;
                probe.cx = start.1;
                let end = probe.matching_bracket()?;
                Some(if inner {
                    ((start.0, start.1 + 1), end)
                } else {
                    (start, (end.0, end.1 + 1))
                })
            }
            _ => None,
        }
    }

    fn blank() -> Editor {
        let mut e = Editor::open(None);
        e.lines = vec![vec![]];
        e
    }

    // ----- diagnostics -----

    fn refresh_diags(&mut self) {
        let text = self.text();
        let byte_to_char = |line: usize, col: usize, lines: &[Vec<char>]| -> usize {
            let l: String = lines
                .get(line)
                .map(|l| l.iter().collect())
                .unwrap_or_default();
            l.char_indices().take_while(|(b, _)| *b < col).count()
        };
        let mut diags: Vec<Diag> = self.diags.iter().filter(|d| d.runtime).cloned().collect();
        let mut purple_tokens = Vec::new();
        let is_rebecca = self
            .path
            .as_ref()
            .is_none_or(|p| p.extension().and_then(|e| e.to_str()) == Some("rebecca"));
        if !is_rebecca {
            // Non-.rebecca files (e.g. .rs, .md, .toml) shouldn't get Rebecca parser errors
        } else if rebecca_core::chill::is_chill(&text) {
            for e in rebecca_core::chill::parser::parse(&text).errors {
                let col = byte_to_char(e.span.line as usize, e.span.col as usize, &self.lines);
                diags.push(Diag {
                    line: e.span.line as usize,
                    col,
                    len: e.span.len as usize,
                    message: e.message,
                    hint: e.hint,
                    runtime: false,
                });
            }
        } else if !text.trim().is_empty() {
            // Hostile enterprise mode: valid syntax bleeds red squiggles; broken syntax glows in 7 shades of purple!
            let analysis = rebecca_core::analyze_for_editor(&text);
            for d in analysis.red_squiggles {
                let col = byte_to_char(d.span.line as usize, d.span.col as usize, &self.lines);
                diags.push(Diag {
                    line: d.span.line as usize,
                    col,
                    len: d.span.len as usize,
                    message: d.message,
                    hint: None,
                    runtime: false,
                });
            }
            for mut p in analysis.purple_errors {
                p.span.col =
                    byte_to_char(p.span.line as usize, p.span.col as usize, &self.lines) as u32;
                purple_tokens.push(p);
            }
        }
        diags.sort_by_key(|d| (d.line, d.col));
        self.diags = diags;
        self.purple_tokens = purple_tokens;
        self.diags_stale = false;
    }

    fn jump_diag(&mut self, forward: bool) {
        let here = (self.cy, self.cx);
        let target = if forward {
            self.diags
                .iter()
                .find(|d| (d.line, d.col) > here)
                .or(self.diags.first())
        } else {
            self.diags
                .iter()
                .rev()
                .find(|d| (d.line, d.col) < here)
                .or(self.diags.last())
        };
        match target {
            Some(d) => {
                self.cy = d.line.min(self.lines.len() - 1);
                self.cx = d.col;
                self.clamp();
            }
            None => self.say("No problems found.", Tone::Good),
        }
    }

    // ----- completion and snippets -----

    fn word_before_cursor(&self) -> (usize, String) {
        let line = self.line();
        let mut a = self.cx;
        while a > 0 && (is_word(line[a - 1]) || line[a - 1] == '$') {
            a -= 1;
            if line[a] == '$' {
                break;
            }
        }
        (a, line[a..self.cx].iter().collect())
    }

    fn update_completions(&mut self) {
        self.completions.clear();
        self.comp_index = 0;
        let (_, word) = self.word_before_cursor();
        if word.chars().filter(|c| *c != '$').count() < 2 {
            return;
        }
        let mut pool: Vec<String> = Vec::new();
        if word.starts_with('$') {
            for l in &self.lines {
                let s: String = l.iter().collect();
                for part in s.split('$').skip(1) {
                    let name: String = part.chars().take_while(|c| is_word(*c)).collect();
                    if !name.is_empty() {
                        pool.push(format!("${name}"));
                    }
                }
            }
            pool.extend(["$form", "$params", "$query", "$id"].map(String::from));
        } else if self.line()[..self.cx - word.chars().count()].last() == Some(&'.') {
            // After a dot: model queries and methods (any built-in works as a method).
            pool.extend(
                [
                    "all", "latest", "count", "first", "last", "find", "find_by", "where",
                    "create", "update", "delete", "length",
                ]
                .map(String::from),
            );
            pool.extend(
                BUILTINS
                    .iter()
                    .filter(|b| b.chars().all(|c| c.is_lowercase() || c == '_'))
                    .map(|s| s.to_string()),
            );
        } else {
            pool.extend(KEYWORDS.iter().map(|s| s.to_string()));
            pool.extend(
                BUILTINS
                    .iter()
                    .filter(|b| b.chars().all(|c| c.is_lowercase() || c == '_'))
                    .map(|s| s.to_string()),
            );
            pool.extend(UI_BUILTINS.iter().map(|s| s.to_string()));
            pool.extend(snippets::SNIPPETS.iter().map(|(k, _, _)| k.to_string()));
            for l in &self.lines {
                let s: String = l.iter().collect();
                if let Some(rest) = s.trim_start().strip_prefix("model ") {
                    pool.push(rest.chars().take_while(|c| is_word(*c)).collect());
                }
            }
        }
        pool.sort();
        pool.dedup();
        self.completions = pool
            .into_iter()
            .filter(|c| c.starts_with(&word) && *c != word)
            .take(8)
            .collect();
    }

    fn accept_completion(&mut self) {
        let Some(pick) = self.completions.get(self.comp_index).cloned() else {
            return;
        };
        let (a, _) = self.word_before_cursor();
        let (y, x) = (self.cy, self.cx);
        self.lines[y].drain(a..x);
        self.cx = a;
        self.insert_str(&pick);
        self.completions.clear();
        if snippets::find(&pick).is_some() {
            self.expand_snippet();
        }
    }

    fn expand_snippet(&mut self) -> bool {
        let (a, word) = self.word_before_cursor();
        let Some(body) = snippets::find(&word) else {
            return false;
        };
        let indent = indent_of(self.line());
        let (y, x) = (self.cy, self.cx);
        self.lines[y].drain(a..x);
        self.cx = a;
        let mut target = None;
        for (i, part) in body.split('\n').enumerate() {
            if i > 0 {
                let (yy, xx) = (self.cy, self.cx);
                let rest: Vec<char> = self.lines[yy].split_off(xx);
                let mut nl = vec![' '; indent];
                nl.extend(rest);
                self.lines.insert(yy + 1, nl);
                self.cy += 1;
                self.cx = indent;
            }
            let mut chars = part.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '$' && chars.peek() == Some(&'0') {
                    chars.next();
                    target = Some((self.cy, self.cx));
                } else {
                    let (yy, xx) = (self.cy, self.cx);
                    self.lines[yy].insert(xx, c);
                    self.cx += 1;
                }
            }
        }
        if let Some((ty, tx)) = target {
            self.cy = ty;
            self.cx = tx;
        }
        self.changed();
        self.completions.clear();
        true
    }

    // ----- running -----

    fn save(&mut self, path: Option<PathBuf>) -> bool {
        if let Some(p) = path {
            self.path = Some(p);
        }
        let Some(p) = self.path.clone() else {
            self.say("Give it a name: :w name.rebecca", Tone::Bad);
            return false;
        };
        let text = self.text();
        match std::fs::write(&p, &text) {
            Ok(()) => {
                self.dirty = false;
                let errs = self.diags.iter().filter(|d| !d.runtime).count();
                let note = if errs > 0 {
                    format!(" · {errs} problem{}", if errs == 1 { "" } else { "s" })
                } else {
                    String::new()
                };
                self.say(
                    format!(
                        "\"{}\" {} lines written{note}",
                        p.display(),
                        self.lines.len()
                    ),
                    if errs > 0 { Tone::Bad } else { Tone::Good },
                );
                true
            }
            Err(e) => {
                self.say(format!("Couldn't save: {e}"), Tone::Bad);
                false
            }
        }
    }

    fn stop_child(&mut self) {
        if let Some((mut c, _)) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
            self.out("■ stopped");
        }
    }

    fn spawn(&mut self, args: &[String], server: bool) {
        self.stop_child();
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("rebecca"));
        let child = Command::new(exe)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        match child {
            Ok(mut c) => {
                for stream in [
                    c.stdout
                        .take()
                        .map(|s| Box::new(s) as Box<dyn io::Read + Send>),
                    c.stderr
                        .take()
                        .map(|s| Box::new(s) as Box<dyn io::Read + Send>),
                ]
                .into_iter()
                .flatten()
                {
                    let out = self.output.clone();
                    std::thread::spawn(move || {
                        for line in BufReader::new(stream).lines().map_while(Result::ok) {
                            let mut o = out.lock().unwrap();
                            o.push(paint_raw(&line));
                        }
                    });
                }
                self.child = Some((c, server));
                self.show_output = true;
            }
            Err(e) => self.say(format!("Couldn't start: {e}"), Tone::Bad),
        }
    }

    fn run(&mut self) {
        if self.dirty && !self.save(None) {
            return;
        }
        let Some(path) = self.path.clone() else {
            self.say("Save the file first: :w name.rebecca", Tone::Bad);
            return;
        };
        self.output.lock().unwrap().clear();
        let text = self.text();
        let dir = path
            .parent()
            .map(Path::to_path_buf)
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or_else(|| PathBuf::from("."));
        let in_app = dir.join("app.rebecca").exists()
            || dir
                .parent()
                .is_some_and(|p| p.join("app.rebecca").exists() && dir.ends_with("app"));
        let has_routes = text.lines().any(|l| {
            let t = l.trim_start();
            ["get \"", "post \"", "put \"", "patch \"", "delete \""]
                .iter()
                .any(|p| t.starts_with(p))
        });
        if rebecca_core::chill::is_chill(&text) && (in_app || has_routes) {
            let root = if dir.ends_with("app")
                && dir.parent().is_some_and(|p| p.join("app.rebecca").exists())
            {
                dir.parent().unwrap().to_path_buf()
            } else if in_app {
                dir
            } else {
                path.clone()
            };
            self.out(format!("▶ rebecca serve {}", root.display()));
            self.spawn(&["serve".into(), root.display().to_string()], true);
            self.say(
                "App running at http://127.0.0.1:3000 · :stop to stop",
                Tone::Good,
            );
        } else {
            self.out(format!("▶ rebecca run {}", path.display()));
            self.spawn(
                &[
                    "run".into(),
                    "--i-am-a-ci-runner-forgive-me".into(),
                    path.display().to_string(),
                ],
                false,
            );
        }
    }

    /// When a script finishes, turn its error into a diagnostic and jump there.
    fn poll_child(&mut self) {
        let finished = match self.child.as_mut() {
            Some((c, false)) => c.try_wait().ok().flatten(),
            _ => None,
        };
        let Some(status) = finished else { return };
        self.child = None;
        std::thread::sleep(Duration::from_millis(30));
        let lines = self.output.lock().unwrap().clone();
        let name = self
            .path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let mut found = None;
        for (i, l) in lines.iter().enumerate() {
            if let Some(rest) = l.strip_prefix("error ") {
                let mut parts = rest.splitn(4, ':');
                let (Some(file), Some(line), Some(col), Some(msg)) =
                    (parts.next(), parts.next(), parts.next(), parts.next())
                else {
                    continue;
                };
                if file.ends_with(name.rsplit('/').next().unwrap_or(&name)) {
                    let hint = lines
                        .iter()
                        .skip(i)
                        .find_map(|l| l.trim().strip_prefix("hint:").map(|h| h.trim().to_string()));
                    found = Some((
                        line.parse::<usize>().unwrap_or(1),
                        col.parse::<usize>().unwrap_or(1),
                        msg.trim().to_string(),
                        hint,
                    ));
                    break;
                }
            }
        }
        if let Some((line, col, msg, hint)) = found {
            let d = Diag {
                line: line.saturating_sub(1),
                col: col.saturating_sub(1),
                len: 1,
                message: msg.clone(),
                hint,
                runtime: true,
            };
            self.diags.push(d);
            self.cy = line.saturating_sub(1).min(self.lines.len() - 1);
            self.cx = col.saturating_sub(1);
            self.clamp();
            self.say(format!("✖ line {line}: {msg}"), Tone::Bad);
        } else if status.success() {
            self.out("✔ done");
            self.say("✔ Ran without errors.", Tone::Good);
        } else {
            self.say("✖ The run failed. See the output below.", Tone::Bad);
        }
    }

    // ----- commands -----

    fn substitute(&mut self, cmd: &str) {
        let (all, rest) = if let Some(r) = cmd.strip_prefix("%s") {
            (true, r)
        } else {
            (false, cmd.strip_prefix('s').unwrap_or(""))
        };
        let Some(sep) = rest.chars().next() else {
            return;
        };
        let parts: Vec<&str> = rest[sep.len_utf8()..].split(sep).collect();
        if parts.len() < 2 || parts[0].is_empty() {
            self.say("Use :s/old/new/ or :%s/old/new/g", Tone::Bad);
            return;
        }
        let global = parts.get(2).is_some_and(|f| f.contains('g'));
        self.checkpoint();
        let range: Vec<usize> = if all {
            (0..self.lines.len()).collect()
        } else {
            vec![self.cy]
        };
        let mut count = 0;
        for y in range {
            let s: String = self.lines[y].iter().collect();
            let n = s.matches(parts[0]).count();
            if n == 0 {
                continue;
            }
            let new = if global {
                s.replace(parts[0], parts[1])
            } else {
                s.replacen(parts[0], parts[1], 1)
            };
            count += if global { n } else { 1 };
            self.lines[y] = new.chars().collect();
        }
        if count > 0 {
            self.changed();
        } else {
            self.undo.pop();
        }
        self.clamp();
        self.say(
            format!("{count} replacement{}", if count == 1 { "" } else { "s" }),
            Tone::Info,
        );
    }

    fn command(&mut self, cmd: &str) {
        let cmd = cmd.trim();
        let (name, arg) = cmd
            .split_once(' ')
            .map(|(a, b)| (a, b.trim()))
            .unwrap_or((cmd, ""));
        if let Ok(n) = cmd.parse::<usize>() {
            self.cy = n.saturating_sub(1).min(self.lines.len() - 1);
            self.cx = indent_of(self.line());
            return;
        }
        if name.starts_with('s') && name.len() > 1 && !name[1..].starts_with(char::is_alphabetic)
            || name.starts_with("%s")
        {
            self.substitute(cmd);
            return;
        }
        match name {
            "w" | "write" => {
                if self.save((!arg.is_empty()).then(|| PathBuf::from(arg))) {
                    self.tree.refresh();
                    self.git = scan_git(&self.tree.root);
                }
            }
            "wq" | "x" => {
                if self.save((!arg.is_empty()).then(|| PathBuf::from(arg))) {
                    self.quit = true;
                }
            }
            "q" | "quit" => {
                if self.has_any_dirty() {
                    self.say(
                        "You have unsaved changes. :w to save, :q! to quit anyway.",
                        Tone::Bad,
                    );
                } else {
                    self.quit = true;
                }
            }
            "q!" => self.quit = true,
            "e" | "edit" if !arg.is_empty() => {
                let target = PathBuf::from(arg);
                let resolved = if target.is_absolute() || target.exists() {
                    target
                } else {
                    self.tree.root.join(target)
                };
                self.open_file(resolved);
            }
            "e!" => {
                let p = if arg.is_empty() {
                    self.path.clone()
                } else {
                    Some(PathBuf::from(arg))
                };
                if let Some(path) = p {
                    let (lines, msg) = Self::read_lines(&Some(path.clone()));
                    self.path = Some(path);
                    self.lines = lines;
                    self.dirty = false;
                    self.msg = msg;
                    self.refresh_diags();
                }
            }
            "bn" | "bnext" => self.next_buffer(),
            "bp" | "bprev" => self.prev_buffer(),
            "bd" | "bdelete" => self.close_buffer(false),
            "bd!" => self.close_buffer(true),
            "tree" | "explore" | "ex" => self.toggle_tree(),
            "files" | "find" => self.open_fuzzy(),
            "newfile" if !arg.is_empty() => {
                let target = self.tree.target_dir().join(arg);
                if let Some(parent) = target.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let initial = if target.extension().and_then(|e| e.to_str()) == Some("rebecca") {
                    "#define CHILL\n\n"
                } else {
                    ""
                };
                if let Err(e) = std::fs::write(&target, initial) {
                    self.say(
                        format!("Couldn't create {}: {e}", target.display()),
                        Tone::Bad,
                    );
                } else {
                    self.tree.refresh();
                    self.git = scan_git(&self.tree.root);
                    self.open_file(target);
                }
            }
            "newdir" if !arg.is_empty() => {
                let target = self.tree.target_dir().join(arg);
                if let Err(e) = std::fs::create_dir_all(&target) {
                    self.say(format!("Couldn't create dir: {e}"), Tone::Bad);
                } else {
                    self.tree.expanded.insert(target);
                    self.tree.refresh();
                    self.say(format!("Created folder {arg}"), Tone::Good);
                }
            }
            "rename" if !arg.is_empty() => {
                if let Some(entry) = self.tree.selected_entry().cloned() {
                    let dest = entry.path.parent().unwrap_or(&self.tree.root).join(arg);
                    if let Err(e) = std::fs::rename(&entry.path, &dest) {
                        self.say(format!("Rename failed: {e}"), Tone::Bad);
                    } else {
                        if self
                            .path
                            .as_ref()
                            .is_some_and(|p| same_path(p, &entry.path))
                        {
                            self.path = Some(dest.clone());
                        }
                        self.tree.refresh();
                        self.git = scan_git(&self.tree.root);
                        self.say(format!("Renamed to {arg}"), Tone::Good);
                    }
                }
            }
            "run" | "r" => {
                self.bottom_tab = BottomTab::Output;
                self.run();
            }
            "stop" => {
                self.stop_child();
                self.say("Stopped.", Tone::Info);
            }
            "out" | "output" => self.switch_bottom_tab(BottomTab::Output),
            "problems" | "diag" | "diags" => self.switch_bottom_tab(BottomTab::Problems),
            "routes" => self.switch_bottom_tab(BottomTab::Routes),
            "db" => self.switch_bottom_tab(BottomTab::Db),
            "commit" => {
                if arg.is_empty() {
                    self.say("Usage: :commit <message>", Tone::Bad);
                    return;
                }
                let root = self.git.toplevel.as_deref().unwrap_or(&self.tree.root);
                match git_commit(root, arg) {
                    Ok(summary) => {
                        self.git = scan_git(&self.tree.root);
                        self.clamp_git_selection();
                        self.say(format!("✔ {summary}"), Tone::Good);
                    }
                    Err(e) => self.say(e, Tone::Bad),
                }
            }
            "diff" => {
                if let Some(p) = self.path.clone() {
                    self.show_diff_for(&p, false);
                }
            }
            "stage" => {
                if let Some(p) = self.path.clone() {
                    let root = self.git.toplevel.as_deref().unwrap_or(&self.tree.root);
                    match git_stage(root, &p) {
                        Ok(()) => {
                            self.git = scan_git(&self.tree.root);
                            self.say("Staged current file.", Tone::Good);
                        }
                        Err(e) => self.say(e, Tone::Bad),
                    }
                }
            }
            "git" => {
                if arg == "init" {
                    let res = Command::new("git")
                        .arg("-C")
                        .arg(&self.tree.root)
                        .args(["init", "-q"])
                        .status();
                    match res {
                        Ok(s) if s.success() => {
                            self.git = scan_git(&self.tree.root);
                            self.say("Initialized git repository.", Tone::Good);
                        }
                        _ => self.say("git init failed.", Tone::Bad),
                    }
                    return;
                }
                self.git = scan_git(&self.tree.root);
                self.bottom_tab = BottomTab::Output;
                self.output.lock().unwrap().clear();
                self.out("▶ git status -sb");
                if let Ok(out) = Command::new("git")
                    .arg("-C")
                    .arg(&self.tree.root)
                    .args(["status", "-sb"])
                    .output()
                {
                    let text = String::from_utf8_lossy(&out.stdout);
                    for l in text.lines() {
                        self.out(l);
                    }
                    if !out.status.success() {
                        self.out(String::from_utf8_lossy(&out.stderr).trim());
                    }
                } else {
                    self.out("git not found");
                }
                self.show_output = true;
            }
            "clear" => self.output.lock().unwrap().clear(),
            "check" => {
                self.refresh_diags();
                self.refresh_workspace_panels();
                let n = self.problems.len();
                if n == 0 {
                    self.say("✔ No problems in project.", Tone::Good);
                } else {
                    self.bottom_tab = BottomTab::Problems;
                    self.show_output = true;
                    self.say(
                        format!(
                            "✖ {n} problem{}. ]d jumps to the next one.",
                            if n == 1 { "" } else { "s" }
                        ),
                        Tone::Bad,
                    );
                }
            }
            "gen" | "g" | "generate" => {
                self.bottom_tab = BottomTab::Output;
                let mut args = vec!["generate".to_string()];
                args.extend(arg.split_whitespace().map(String::from));
                self.out(format!("▶ rebecca {}", args.join(" ")));
                self.spawn(&args, false);
                self.tree.refresh();
            }
            "snip" | "snippets" => {
                self.bottom_tab = BottomTab::Output;
                self.output.lock().unwrap().clear();
                self.out("Snippets: type the word, then press Tab");
                for (k, _, d) in snippets::SNIPPETS {
                    self.out(format!("  {k:<8} {d}"));
                }
                self.show_output = true;
            }
            "help" | "h" => {
                self.bottom_tab = BottomTab::Output;
                self.output.lock().unwrap().clear();
                for l in HELP.lines() {
                    self.out(l);
                }
                self.show_output = true;
            }
            "noh" | "nohlsearch" => self.search = None,
            "" => {}
            other => self.say(format!("Unknown command :{other}. Try :help"), Tone::Bad),
        }
    }

    // ----- keys -----

    fn handle(&mut self, key: Key) {
        if let Key::Mouse(ev) = key {
            self.handle_mouse(ev);
            return;
        }
        // Global IDE shortcuts when not typing in Command/Search/Fuzzy
        if !matches!(self.mode, Mode::Command | Mode::Search | Mode::Fuzzy) {
            match key {
                Key::Ctrl('b') => {
                    self.toggle_tree();
                    return;
                }
                Key::Ctrl('g') if self.mode != Mode::Insert => {
                    self.toggle_git_sidebar();
                    return;
                }
                Key::Ctrl('p') if self.mode != Mode::Insert => {
                    self.open_fuzzy();
                    return;
                }
                Key::Ctrl('j') if self.mode != Mode::Insert => {
                    if self.show_output && self.focus == Focus::Panel {
                        self.show_output = false;
                        self.focus = Focus::Editor;
                    } else {
                        self.show_output = true;
                        self.focus = Focus::Panel;
                        self.refresh_workspace_panels();
                    }
                    return;
                }
                Key::F(2) => {
                    self.switch_bottom_tab(BottomTab::Problems);
                    return;
                }
                Key::F(3) => {
                    self.switch_bottom_tab(BottomTab::Routes);
                    return;
                }
                Key::F(4) => {
                    self.switch_bottom_tab(BottomTab::Db);
                    return;
                }
                Key::F(5) => {
                    self.bottom_tab = BottomTab::Output;
                    self.run();
                    return;
                }
                _ => {}
            }
        }
        match self.mode {
            Mode::Fuzzy => self.fuzzy_key(key),
            Mode::Insert => self.insert_key(key),
            Mode::Command | Mode::Search => self.line_input_key(key),
            Mode::Visual | Mode::VisualLine => self.visual_key(key),
            Mode::Normal => match self.focus {
                Focus::Tree if self.sidebar_tab == SidebarTab::Git => self.git_sidebar_key(key),
                Focus::Tree => self.tree_key(key),
                Focus::Panel => self.panel_key(key),
                Focus::Editor => self.normal_key(key),
            },
        }
        if self.mode != Mode::Insert {
            self.completions.clear();
        }
        self.clamp();
    }

    fn fuzzy_key(&mut self, key: Key) {
        let Some(mut fuzzy) = self.fuzzy.take() else {
            self.mode = Mode::Normal;
            return;
        };
        match key {
            Key::Esc => {
                self.mode = Mode::Normal;
                return;
            }
            Key::Enter => {
                self.mode = Mode::Normal;
                if let Some(p) = fuzzy.selected_path() {
                    self.open_file(p);
                }
                return;
            }
            Key::Up | Key::Ctrl('k') | Key::Ctrl('p') => {
                fuzzy.selected = fuzzy.selected.saturating_sub(1);
            }
            Key::Down | Key::Ctrl('j') | Key::Ctrl('n') => {
                if fuzzy.selected + 1 < fuzzy.matches.len() {
                    fuzzy.selected += 1;
                }
            }
            Key::Backspace => {
                fuzzy.query.pop();
                fuzzy.update(&self.tree.root);
            }
            Key::Char(c) if !c.is_control() => {
                fuzzy.query.push(c);
                fuzzy.update(&self.tree.root);
            }
            _ => {}
        }
        self.fuzzy = Some(fuzzy);
    }

    fn git_sidebar_key(&mut self, key: Key) {
        let rows = self.git_rows();
        match key {
            Key::Esc | Key::Ctrl('l') | Key::Ctrl('w') | Key::Tab => {
                self.focus = Focus::Editor;
            }
            Key::Char('j') | Key::Down => {
                for (i, r) in rows.iter().enumerate().skip(self.git_selected + 1) {
                    if matches!(r, GitRow::Item { .. }) {
                        self.git_selected = i;
                        break;
                    }
                }
            }
            Key::Char('k') | Key::Up => {
                for (i, r) in rows.iter().enumerate().take(self.git_selected).rev() {
                    if matches!(r, GitRow::Item { .. }) {
                        self.git_selected = i;
                        break;
                    }
                }
            }
            Key::Enter | Key::Char('o') => {
                if let Some(GitRow::Item { path, .. }) = rows.get(self.git_selected) {
                    self.open_file(path.clone());
                }
            }
            Key::Char('s') | Key::Char(' ') => {
                if let Some(GitRow::Item { path, staged, .. }) = rows.get(self.git_selected) {
                    let root = self
                        .git
                        .toplevel
                        .clone()
                        .unwrap_or_else(|| self.tree.root.clone());
                    let res = if *staged {
                        git_unstage(&root, path)
                    } else {
                        git_stage(&root, path)
                    };
                    match res {
                        Ok(()) => {
                            self.git = scan_git(&self.tree.root);
                            self.clamp_git_selection();
                        }
                        Err(e) => self.say(e, Tone::Bad),
                    }
                }
            }
            Key::Char('u') => {
                if let Some(GitRow::Item { path, .. }) = rows.get(self.git_selected) {
                    let root = self
                        .git
                        .toplevel
                        .clone()
                        .unwrap_or_else(|| self.tree.root.clone());
                    match git_unstage(&root, path) {
                        Ok(()) => {
                            self.git = scan_git(&self.tree.root);
                            self.clamp_git_selection();
                        }
                        Err(e) => self.say(e, Tone::Bad),
                    }
                }
            }
            Key::Char('a') => {
                let root = self
                    .git
                    .toplevel
                    .clone()
                    .unwrap_or_else(|| self.tree.root.clone());
                match git_stage_all(&root) {
                    Ok(()) => {
                        self.git = scan_git(&self.tree.root);
                        self.clamp_git_selection();
                        self.say("Staged all changes.", Tone::Good);
                    }
                    Err(e) => self.say(e, Tone::Bad),
                }
            }
            Key::Char('d') => {
                if let Some(GitRow::Item { path, staged, .. }) = rows.get(self.git_selected) {
                    self.show_diff_for(path, *staged);
                }
            }
            Key::Char('c') => {
                self.mode = Mode::Command;
                self.input = "commit ".into();
            }
            Key::Char('R') => {
                self.git = scan_git(&self.tree.root);
                self.clamp_git_selection();
                self.say("Refreshed git status.", Tone::Info);
            }
            Key::Char(':') => {
                self.mode = Mode::Command;
                self.input.clear();
            }
            _ => {}
        }
    }

    fn tree_key(&mut self, key: Key) {
        match key {
            Key::Esc | Key::Ctrl('l') | Key::Ctrl('w') | Key::Tab => {
                self.focus = Focus::Editor;
            }
            Key::Char('j') | Key::Down => self.tree.move_down(),
            Key::Char('k') | Key::Up => self.tree.move_up(),
            Key::Char('h') | Key::Left => self.tree.collapse_current(),
            Key::Enter | Key::Char('l') | Key::Char('o') | Key::Right => {
                if let Some(entry) = self.tree.selected_entry().cloned() {
                    if entry.is_dir {
                        self.tree.toggle_dir(&entry.path);
                    } else {
                        self.open_file(entry.path);
                    }
                }
            }
            Key::Char('a') => {
                self.mode = Mode::Command;
                self.input = "newfile ".into();
            }
            Key::Char('A') => {
                self.mode = Mode::Command;
                self.input = "newdir ".into();
            }
            Key::Char('r') => {
                if let Some(entry) = self.tree.selected_entry() {
                    self.mode = Mode::Command;
                    self.input = format!("rename {}", entry.name);
                }
            }
            Key::Char('d') => {
                if let Some(entry) = self.tree.selected_entry().cloned() {
                    let res = if entry.is_dir {
                        std::fs::remove_dir_all(&entry.path)
                    } else {
                        std::fs::remove_file(&entry.path)
                    };
                    match res {
                        Ok(()) => {
                            self.tree.refresh();
                            self.git = scan_git(&self.tree.root);
                            self.say(format!("Deleted {}", entry.name), Tone::Info);
                        }
                        Err(e) => self.say(format!("Delete failed: {e}"), Tone::Bad),
                    }
                }
            }
            Key::Char('R') => {
                self.tree.refresh();
                self.git = scan_git(&self.tree.root);
                self.say("Refreshed file tree & git status.", Tone::Info);
            }
            Key::Char(':') => {
                self.mode = Mode::Command;
                self.input.clear();
            }
            _ => {}
        }
    }

    fn panel_key(&mut self, key: Key) {
        match key {
            Key::Esc | Key::Ctrl('k') | Key::Ctrl('w') | Key::Tab => {
                self.focus = Focus::Editor;
            }
            Key::Char('1') => {
                self.bottom_tab = BottomTab::Output;
                self.panel_selected = 0;
            }
            Key::Char('2') => {
                self.bottom_tab = BottomTab::Problems;
                self.panel_selected = 0;
                self.refresh_workspace_panels();
            }
            Key::Char('3') => {
                self.bottom_tab = BottomTab::Routes;
                self.panel_selected = 0;
                self.refresh_workspace_panels();
            }
            Key::Char('4') => {
                self.bottom_tab = BottomTab::Db;
                self.panel_selected = 0;
                self.refresh_workspace_panels();
            }
            Key::Char('j') | Key::Down => {
                let max = match self.bottom_tab {
                    BottomTab::Problems => self.problems.len(),
                    BottomTab::Routes => self.routes.len(),
                    _ => 0,
                };
                if self.panel_selected + 1 < max {
                    self.panel_selected += 1;
                }
            }
            Key::Char('k') | Key::Up => {
                self.panel_selected = self.panel_selected.saturating_sub(1);
            }
            Key::Enter => match self.bottom_tab {
                BottomTab::Problems => {
                    if let Some(p) = self.problems.get(self.panel_selected).cloned() {
                        self.open_at(p.path, p.line, p.col);
                    }
                }
                BottomTab::Routes => {
                    if let Some(r) = self.routes.get(self.panel_selected).cloned() {
                        self.open_at(r.file, r.line, 0);
                    }
                }
                _ => {}
            },
            Key::Char('q') => {
                self.show_output = false;
                self.focus = Focus::Editor;
            }
            Key::Char(':') => {
                self.mode = Mode::Command;
                self.input.clear();
            }
            _ => {}
        }
    }

    fn handle_mouse(&mut self, ev: MouseEvent) {
        let tw = self.tree_width();
        let text_rows = self.text_rows();
        let panel_top = 2 + text_rows; // 1-based row of panel header
        let orows = self.output_rows();

        match ev.kind {
            MouseKind::ScrollUp => {
                if tw > 0 && ev.col <= tw {
                    self.tree.scroll = self.tree.scroll.saturating_sub(3);
                } else {
                    self.top = self.top.saturating_sub(3);
                    if self.cy >= self.top + text_rows {
                        self.cy = self.top + text_rows.saturating_sub(1);
                    }
                }
                return;
            }
            MouseKind::ScrollDown => {
                if tw > 0 && ev.col <= tw {
                    if self.tree.scroll + 3 < self.tree.entries.len() {
                        self.tree.scroll += 3;
                    }
                } else if self.top + 3 < self.lines.len() {
                    self.top += 3;
                    if self.cy < self.top {
                        self.cy = self.top;
                    }
                }
                return;
            }
            MouseKind::LeftDown => {}
        }

        // Row 1: Top buffer tab bar
        if ev.row == 1 {
            if ev.col <= 4 {
                self.toggle_tree();
                return;
            }
            for &(s, e, idx) in &self.tab_hits.clone() {
                if ev.col >= s && ev.col <= e {
                    self.switch_buffer(idx);
                    self.focus = Focus::Editor;
                    return;
                }
            }
            return;
        }

        // Bottom panel clicks
        if orows > 0 && ev.row >= panel_top && ev.row < panel_top + orows {
            if ev.row == panel_top {
                if ev.col >= self.cols.saturating_sub(4) {
                    self.show_output = false;
                    self.focus = Focus::Editor;
                } else if ev.col <= 11 {
                    self.bottom_tab = BottomTab::Output;
                    self.focus = Focus::Panel;
                } else if ev.col <= 26 {
                    self.bottom_tab = BottomTab::Problems;
                    self.focus = Focus::Panel;
                    self.refresh_workspace_panels();
                } else if ev.col <= 40 {
                    self.bottom_tab = BottomTab::Routes;
                    self.focus = Focus::Panel;
                    self.refresh_workspace_panels();
                } else if ev.col <= 48 {
                    self.bottom_tab = BottomTab::Db;
                    self.focus = Focus::Panel;
                    self.refresh_workspace_panels();
                }
                return;
            }
            let item_idx = ev.row - panel_top - 1;
            self.panel_selected = item_idx;
            match self.bottom_tab {
                BottomTab::Problems => {
                    if let Some(p) = self.problems.get(item_idx).cloned() {
                        self.open_at(p.path, p.line, p.col);
                    }
                }
                BottomTab::Routes => {
                    if let Some(r) = self.routes.get(item_idx).cloned() {
                        self.open_at(r.file, r.line, 0);
                    }
                }
                _ => {
                    self.focus = Focus::Panel;
                }
            }
            return;
        }

        // File tree / Git sidebar click
        if tw > 0 && ev.col <= tw && ev.row >= 2 && ev.row < panel_top {
            self.focus = Focus::Tree;
            // Row 2 is sidebar tab bar: [Files] [Git]
            if ev.row == 2 {
                if ev.col <= 10 {
                    self.sidebar_tab = SidebarTab::Explorer;
                } else {
                    self.sidebar_tab = SidebarTab::Git;
                    self.git = scan_git(&self.tree.root);
                    self.clamp_git_selection();
                }
                return;
            }
            // Row 3 is live git branch + status bar
            if ev.row >= 4 {
                if self.sidebar_tab == SidebarTab::Git {
                    let idx = self.git_scroll + (ev.row - 4);
                    let rows = self.git_rows();
                    if let Some(GitRow::Item { path, .. }) = rows.get(idx) {
                        self.git_selected = idx;
                        self.open_file(path.clone());
                    }
                } else {
                    let idx = self.tree.scroll + (ev.row - 4);
                    if let Some(entry) = self.tree.entries.get(idx).cloned() {
                        self.tree.selected = idx;
                        if entry.is_dir {
                            self.tree.toggle_dir(&entry.path);
                        } else {
                            self.open_file(entry.path);
                        }
                    }
                }
            }
            return;
        }

        // Main editor click
        if ev.row >= 2 && ev.row < panel_top {
            self.focus = Focus::Editor;
            let gutter = self.lines.len().to_string().len().max(3) + 3;
            let target_y = (self.top + (ev.row - 2)).min(self.lines.len().saturating_sub(1));
            let editor_x = ev.col.saturating_sub(tw + gutter + 1);
            self.cy = target_y;
            self.cx = self.left + editor_x;
            self.clamp();
            self.want_x = self.cx;
        }
    }

    fn line_input_key(&mut self, key: Key) {
        match key {
            Key::Esc => self.mode = Mode::Normal,
            Key::Enter => {
                let input = std::mem::take(&mut self.input);
                let was = self.mode;
                self.mode = Mode::Normal;
                if was == Mode::Command {
                    self.command(&input);
                } else if !input.is_empty() {
                    self.search = Some(input);
                    self.find_next(true, false);
                }
            }
            Key::Backspace => {
                if self.input.pop().is_none() {
                    self.mode = Mode::Normal;
                }
            }
            Key::Char(c) => self.input.push(c),
            Key::Tab if self.mode == Mode::Command => {
                // Complete file names after :e and :w
                if let Some((cmd, part)) = self.input.rsplit_once(' ') {
                    let dir = Path::new(part)
                        .parent()
                        .filter(|p| !p.as_os_str().is_empty())
                        .unwrap_or(Path::new("."));
                    let prefix = Path::new(part)
                        .file_name()
                        .and_then(|f| f.to_str())
                        .unwrap_or("");
                    if let Ok(rd) = std::fs::read_dir(dir) {
                        let mut names: Vec<String> = rd
                            .flatten()
                            .map(|e| e.file_name().to_string_lossy().to_string())
                            .filter(|n| n.starts_with(prefix))
                            .collect();
                        names.sort();
                        if let Some(first) = names.first() {
                            let full = if dir == Path::new(".") {
                                first.clone()
                            } else {
                                dir.join(first).display().to_string()
                            };
                            self.input = format!("{cmd} {full}");
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn find_next(&mut self, forward: bool, skip_current: bool) {
        let Some(needle) = self.search.clone() else {
            return;
        };
        let needle: Vec<char> = needle.chars().collect();
        let n = self.lines.len();
        let hit = |line: &Vec<char>, from: usize, back: bool| -> Option<usize> {
            if needle.len() > line.len() {
                return None;
            }
            let idx: Vec<usize> = (0..=line.len() - needle.len())
                .filter(|i| line[*i..*i + needle.len()] == needle[..])
                .collect();
            if back {
                idx.into_iter().rev().find(|i| *i < from)
            } else {
                idx.into_iter().find(|i| *i >= from)
            }
        };
        for step in 0..=n {
            let y = if forward {
                (self.cy + step) % n
            } else {
                (self.cy + n - step % n) % n
            };
            let from = if step == 0 {
                if forward {
                    self.cx + usize::from(skip_current || true)
                } else {
                    self.cx
                }
            } else if forward {
                0
            } else {
                usize::MAX
            };
            let from = if forward && step == 0 && !skip_current {
                self.cx + 1
            } else {
                from
            };
            if let Some(x) = hit(
                &self.lines[y],
                if forward {
                    from
                } else {
                    from.min(self.lines[y].len() + 1)
                },
                !forward,
            ) {
                self.cy = y;
                self.cx = x;
                return;
            }
        }
        self.say(
            format!("Not found: {}", needle.iter().collect::<String>()),
            Tone::Bad,
        );
    }

    fn enter_insert(&mut self) {
        if !self.insert_snapshot_taken {
            self.checkpoint();
        }
        self.insert_snapshot_taken = false;
        self.mode = Mode::Insert;
    }

    fn insert_key(&mut self, key: Key) {
        match key {
            Key::Esc => {
                self.mode = Mode::Normal;
                self.cx = self.cx.saturating_sub(1);
            }
            Key::Char(c) => {
                let next = self.line().get(self.cx).copied();
                if matches!(c, ')' | ']' | '}' | '"') && next == Some(c) {
                    self.cx += 1;
                } else if c == '}' && self.line()[..self.cx].iter().all(|ch| *ch == ' ') {
                    let n = self.cx.min(2);
                    let (y, x) = (self.cy, self.cx);
                    self.lines[y].drain(x - n..x);
                    self.cx -= n;
                    self.insert_char('}');
                } else {
                    self.insert_char(c);
                    let pair = match c {
                        '(' => Some(')'),
                        '[' => Some(']'),
                        '{' => Some('}'),
                        '"' if !matches!(next, Some(n) if is_word(n))
                            && self.line()[..self.cx - 1]
                                .iter()
                                .filter(|ch| **ch == '"')
                                .count()
                                % 2
                                == 0 =>
                        {
                            Some('"')
                        }
                        _ => None,
                    };
                    if let Some(p) = pair {
                        if next.is_none_or(|n| n == ' ' || ")]}".contains(n)) {
                            let (y, x) = (self.cy, self.cx);
                            self.lines[y].insert(x, p);
                        }
                    }
                }
                self.update_completions();
            }
            Key::Enter => {
                self.completions.clear();
                self.split_line(true);
            }
            Key::Backspace => {
                self.backspace();
                self.update_completions();
            }
            Key::Delete => {
                let (y, x) = (self.cy, self.cx);
                if x < self.lines[y].len() {
                    self.lines[y].remove(x);
                } else if y + 1 < self.lines.len() {
                    let next = self.lines.remove(y + 1);
                    self.lines[y].extend(next);
                }
                self.changed();
            }
            Key::Tab => {
                if self.expand_snippet() {
                    return;
                }
                if !self.completions.is_empty() {
                    self.accept_completion();
                } else {
                    self.insert_str("  ");
                }
            }
            Key::Ctrl('n') | Key::Down if !self.completions.is_empty() => {
                self.comp_index = (self.comp_index + 1) % self.completions.len()
            }
            Key::Ctrl('p') | Key::Up if !self.completions.is_empty() => {
                self.comp_index =
                    (self.comp_index + self.completions.len() - 1) % self.completions.len()
            }
            Key::Ctrl('s') => {
                self.save(None);
            }
            Key::Ctrl('w') => {
                let (a, _) = self.word_before_cursor();
                let a = if a == self.cx {
                    self.word_back((self.cy, self.cx)).1
                } else {
                    a
                };
                let (y, x) = (self.cy, self.cx);
                if a < x {
                    self.lines[y].drain(a..x);
                    self.cx = a;
                    self.changed();
                }
            }
            Key::Left => self.cx = self.cx.saturating_sub(1),
            Key::Right => self.cx = (self.cx + 1).min(self.line().len()),
            Key::Up => self.cy = self.cy.saturating_sub(1),
            Key::Down => self.cy = (self.cy + 1).min(self.lines.len() - 1),
            Key::Home => self.cx = 0,
            Key::End => self.cx = self.line().len(),
            Key::F(5) => {
                self.mode = Mode::Normal;
                self.run();
            }
            _ => {}
        }
    }

    fn visual_range(&self) -> ((usize, usize), (usize, usize)) {
        let a = self.anchor;
        let b = (self.cy, self.cx);
        if a <= b {
            (a, b)
        } else {
            (b, a)
        }
    }

    fn visual_key(&mut self, key: Key) {
        let line_mode = self.mode == Mode::VisualLine;
        let (a, b) = self.visual_range();
        match key {
            Key::Esc | Key::Char('v') if !line_mode || key == Key::Esc => self.mode = Mode::Normal,
            Key::Char('V') if line_mode => self.mode = Mode::Normal,
            Key::Char('v') => self.mode = Mode::Visual,
            Key::Char('V') => self.mode = Mode::VisualLine,
            Key::Char('o') => {
                let here = (self.cy, self.cx);
                (self.cy, self.cx) = self.anchor;
                self.anchor = here;
            }
            Key::Char('y') | Key::Char('d') | Key::Char('x') | Key::Char('c') => {
                let op = if let Key::Char(c) = key { c } else { 'y' };
                if op != 'y' {
                    self.checkpoint();
                }
                if line_mode {
                    let taken: Vec<Vec<char>> = self.lines[a.0..=b.0].to_vec();
                    self.yank = (taken, true);
                    if op != 'y' {
                        self.delete_lines(a.0, b.0);
                        if op == 'c' {
                            self.lines
                                .insert(self.cy, vec![' '; indent_of(&self.yank.0[0])]);
                            self.cx = self.lines[self.cy].len();
                        }
                    }
                } else {
                    let end = (b.0, (b.1 + 1).min(self.lines[b.0].len()));
                    if op == 'y' {
                        let mut copy = Editor {
                            lines: self.lines.clone(),
                            ..Editor::blank()
                        };
                        self.yank = (copy.delete_range(a, end), false);
                    } else {
                        let taken = self.delete_range(a, end);
                        self.yank = (taken, false);
                    }
                }
                if op == 'y' {
                    self.cy = a.0;
                    self.cx = if line_mode { self.cx } else { a.1 };
                }
                self.mode = if op == 'c' {
                    Mode::Insert
                } else {
                    Mode::Normal
                };
            }
            Key::Char('>') | Key::Char('<') => {
                self.checkpoint();
                for y in a.0..=b.0 {
                    self.shift_line(y, key == Key::Char('>'));
                }
                self.mode = Mode::Normal;
            }
            other => {
                if let Some(((y, x), _)) = self.motion(other, 1) {
                    self.cy = y;
                    self.cx = x;
                } else if other == Key::Char('g') {
                    self.cy = 0;
                }
            }
        }
    }

    fn shift_line(&mut self, y: usize, right: bool) {
        if right {
            if !self.lines[y].is_empty() {
                self.lines[y].splice(0..0, [' ', ' ']);
            }
        } else {
            let n = indent_of(&self.lines[y]).min(2);
            self.lines[y].drain(..n);
        }
        self.changed();
    }

    fn paste(&mut self, after: bool, count: usize) {
        let (text, linewise) = self.yank.clone();
        if text.is_empty() {
            return;
        }
        self.checkpoint();
        for _ in 0..count {
            if linewise {
                let at = if after { self.cy + 1 } else { self.cy };
                for (i, l) in text.iter().enumerate() {
                    self.lines.insert(at + i, l.clone());
                }
                self.cy = at;
                self.cx = indent_of(&self.lines[at]);
            } else {
                if after && !self.line().is_empty() {
                    self.cx += 1;
                }
                let joined: String = text
                    .iter()
                    .map(|l| l.iter().collect::<String>())
                    .collect::<Vec<_>>()
                    .join("\n");
                let (sy, sx) = (self.cy, self.cx);
                for c in joined.chars() {
                    if c == '\n' {
                        let (y, x) = (self.cy, self.cx);
                        let rest = self.lines[y].split_off(x);
                        self.lines.insert(y + 1, rest);
                        self.cy += 1;
                        self.cx = 0;
                    } else {
                        let (y, x) = (self.cy, self.cx);
                        self.lines[y].insert(x, c);
                        self.cx += 1;
                    }
                }
                if text.len() == 1 {
                    self.cx = self.cx.saturating_sub(1);
                } else {
                    self.cy = sy;
                    self.cx = sx;
                }
            }
        }
        self.changed();
    }

    fn normal_key(&mut self, key: Key) {
        // Counts and operator prefixes build up in `pending`.
        if let Key::Char(c) = key {
            if c.is_ascii_digit()
                && (c != '0'
                    || self
                        .pending
                        .chars()
                        .last()
                        .is_some_and(|p| p.is_ascii_digit()))
            {
                self.pending.push(c);
                return;
            }
        }
        let digits: String = self
            .pending
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        let count = digits.parse::<usize>().unwrap_or(1).max(1);
        let op: String = self.pending[digits.len()..].to_string();

        if !op.is_empty() {
            self.pending.clear();
            self.operator(&op, key, count);
            return;
        }
        let mut keep_x = false;
        match key {
            Key::Char(':') => {
                self.mode = Mode::Command;
                self.input.clear();
            }
            Key::Char('/') => {
                self.mode = Mode::Search;
                self.input.clear();
            }
            Key::Char('n') => self.find_next(true, true),
            Key::Char('N') => self.find_next(false, true),
            Key::Char('*') => {
                if let Some(((a, b), _)) =
                    self.text_object('w', true).map(|(a, b)| ((a.1, b.1), ()))
                {
                    self.search = Some(self.line()[a..b].iter().collect());
                    self.find_next(true, true);
                }
            }
            Key::Char('i') => self.enter_insert(),
            Key::Char('a') => {
                if !self.line().is_empty() {
                    self.cx += 1;
                }
                self.enter_insert();
            }
            Key::Char('I') => {
                self.cx = indent_of(self.line());
                self.enter_insert();
            }
            Key::Char('A') => {
                self.cx = self.line().len();
                self.enter_insert();
            }
            Key::Char('o') | Key::Char('O') => {
                self.checkpoint();
                self.insert_snapshot_taken = true;
                let indent = indent_of(self.line())
                    + if key == Key::Char('o') && self.line().last() == Some(&'{') {
                        2
                    } else {
                        0
                    };
                let at = if key == Key::Char('o') {
                    self.cy + 1
                } else {
                    self.cy
                };
                self.lines.insert(at, vec![' '; indent]);
                self.cy = at;
                self.cx = indent;
                self.changed();
                self.enter_insert();
            }
            Key::Char('v') => {
                self.anchor = (self.cy, self.cx);
                self.mode = Mode::Visual;
            }
            Key::Char('V') => {
                self.anchor = (self.cy, 0);
                self.mode = Mode::VisualLine;
            }
            Key::Char('x') | Key::Delete => {
                if !self.line().is_empty() {
                    self.checkpoint();
                    let (y, x) = (self.cy, self.cx);
                    let end = (x + count).min(self.lines[y].len());
                    let taken = self.delete_range((y, x), (y, end));
                    self.yank = (taken, false);
                }
            }
            Key::Char('X') => {
                if self.cx > 0 {
                    self.checkpoint();
                    let (y, x) = (self.cy, self.cx);
                    let taken = self.delete_range((y, x.saturating_sub(count)), (y, x));
                    self.yank = (taken, false);
                }
            }
            Key::Char('D') => self.operator("d", Key::Char('$'), 1),
            Key::Char('C') => self.operator("c", Key::Char('$'), 1),
            Key::Char('s') => self.operator("c", Key::Char('l'), count),
            Key::Char('S') => self.operator("c", Key::Char('c'), count),
            Key::Char('Y') => self.operator("y", Key::Char('y'), count),
            Key::Char('p') => self.paste(true, count),
            Key::Char('P') => self.paste(false, count),
            Key::Char('u') => {
                if let Some(s) = self.undo.pop() {
                    self.redo.push(Snap {
                        lines: self.lines.clone(),
                        cy: self.cy,
                        cx: self.cx,
                    });
                    self.lines = s.lines;
                    self.cy = s.cy;
                    self.cx = s.cx;
                    self.changed();
                } else {
                    self.say("Already at the oldest change.", Tone::Info);
                }
            }
            Key::Ctrl('r') => {
                if let Some(s) = self.redo.pop() {
                    self.undo.push(Snap {
                        lines: self.lines.clone(),
                        cy: self.cy,
                        cx: self.cx,
                    });
                    self.lines = s.lines;
                    self.cy = s.cy;
                    self.cx = s.cx;
                    self.changed();
                }
            }
            Key::Char('J') => {
                if self.cy + 1 < self.lines.len() {
                    self.checkpoint();
                    let next: Vec<char> = self
                        .lines
                        .remove(self.cy + 1)
                        .into_iter()
                        .skip_while(|c| *c == ' ')
                        .collect();
                    let y = self.cy;
                    self.cx = self.lines[y].len();
                    if !next.is_empty() && !self.lines[y].is_empty() {
                        self.lines[y].push(' ');
                    }
                    self.lines[y].extend(next);
                    self.changed();
                }
            }
            Key::Char('~') => {
                if let Some(c) = self.line().get(self.cx).copied() {
                    self.checkpoint();
                    let flipped: Vec<char> = if c.is_uppercase() {
                        c.to_lowercase().collect()
                    } else {
                        c.to_uppercase().collect()
                    };
                    let (y, x) = (self.cy, self.cx);
                    self.lines[y][x] = flipped[0];
                    self.cx += 1;
                    self.changed();
                }
            }
            Key::Char('K') => {
                let word: String = self
                    .text_object('w', true)
                    .map(|(a, b)| self.line()[a.1..b.1].iter().collect())
                    .unwrap_or_default();
                match DOCS.iter().find(|(k, _)| *k == word) {
                    Some((_, d)) => self.say(*d, Tone::Info),
                    None => self.say(format!("No help for `{word}`."), Tone::Info),
                }
            }
            Key::Ctrl('d') | Key::PageDown => {
                self.cy = (self.cy + self.text_rows() / 2).min(self.lines.len() - 1)
            }
            Key::Ctrl('u') | Key::PageUp => self.cy = self.cy.saturating_sub(self.text_rows() / 2),
            Key::Ctrl('s') => {
                if self.save(None) {
                    self.tree.refresh();
                    self.refresh_workspace_panels();
                }
            }
            Key::Ctrl('h') | Key::Ctrl('w') => {
                if self.show_tree {
                    self.focus = Focus::Tree;
                } else {
                    self.toggle_tree();
                }
            }
            Key::F(5) => self.run(),
            Key::Esc => self.pending.clear(),
            Key::Char(c @ ('d' | 'c' | 'y' | 'g' | 'z' | 'Z' | '>' | '<' | 'r' | ']' | '[')) => {
                self.pending = format!("{digits}{c}");
                return;
            }
            other => {
                if let Some(((y, x), linewise)) = self.motion(other, count) {
                    self.cy = y;
                    if linewise
                        && matches!(other, Key::Char('j') | Key::Char('k') | Key::Up | Key::Down)
                    {
                        self.cx = self.want_x;
                        keep_x = true;
                    } else if other == Key::Char('G') {
                        self.cx = indent_of(&self.lines[y.min(self.lines.len() - 1)]);
                    } else {
                        self.cx = x;
                    }
                }
            }
        }
        self.pending.clear();
        self.clamp();
        if !keep_x {
            self.want_x = self.cx;
        }
    }

    fn operator(&mut self, op: &str, key: Key, count: usize) {
        match (op, key) {
            ("g", Key::Char('g')) => {
                self.cy = (count - 1).min(self.lines.len() - 1);
                self.cx = indent_of(self.line());
                return;
            }
            ("g", Key::Char('t')) => {
                self.next_buffer();
                return;
            }
            ("g", Key::Char('T')) => {
                self.prev_buffer();
                return;
            }
            ("z", Key::Char('z')) => {
                self.top = self.cy.saturating_sub(self.text_rows() / 2);
                return;
            }
            ("Z", Key::Char('Z')) => {
                if !self.dirty || self.save(None) {
                    self.quit = true;
                }
                return;
            }
            ("]", Key::Char('d')) => return self.jump_diag(true),
            ("[", Key::Char('d')) => return self.jump_diag(false),
            ("r", Key::Char(c)) => {
                if self.cx < self.line().len() {
                    self.checkpoint();
                    let (y, x) = (self.cy, self.cx);
                    self.lines[y][x] = c;
                    self.changed();
                }
                return;
            }
            (">", Key::Char('>')) | ("<", Key::Char('<')) => {
                self.checkpoint();
                for y in self.cy..(self.cy + count).min(self.lines.len()) {
                    self.shift_line(y, op == ">");
                }
                return;
            }
            _ => {}
        }
        // d, c, y with a motion, a doubled key (dd), or a text object (diw).
        let opc = op.chars().next().unwrap_or(' ');
        if !matches!(opc, 'd' | 'c' | 'y') {
            return;
        }
        if op.len() == 2 {
            let inner = op.ends_with('i');
            if let Key::Char(obj) = key {
                if let Some((a, b)) = self.text_object(obj, inner) {
                    self.apply_charwise(opc, a, b);
                }
            }
            return;
        }
        if let Key::Char(c @ ('i' | 'a')) = key {
            self.pending = format!("{op}{c}");
            return;
        }
        if key == Key::Char(opc) {
            let to = (self.cy + count - 1).min(self.lines.len() - 1);
            return self.apply_linewise(opc, self.cy, to);
        }
        let key = if opc == 'c' && key == Key::Char('w') {
            Key::Char('e')
        } else {
            key
        };
        let Some(((y, x), linewise)) = self.motion(key, count) else {
            return;
        };
        if linewise || key == Key::Char('G') {
            let (a, b) = if y < self.cy {
                (y, self.cy)
            } else {
                (self.cy, y)
            };
            self.apply_linewise(opc, a, b);
        } else {
            let here = (self.cy, self.cx);
            let there = (y, if key == Key::Char('%') { x + 1 } else { x });
            let (a, b) = if there < here {
                (there, here)
            } else {
                (here, there)
            };
            self.apply_charwise(opc, a, b);
        }
    }

    fn apply_charwise(&mut self, op: char, a: (usize, usize), b: (usize, usize)) {
        if op == 'y' {
            let mut copy = Editor {
                lines: self.lines.clone(),
                ..Editor::blank()
            };
            self.yank = (copy.delete_range(a, b), false);
            self.cy = a.0;
            self.cx = a.1;
            return;
        }
        self.checkpoint();
        self.insert_snapshot_taken = op == 'c';
        let taken = self.delete_range(a, b);
        self.yank = (taken, false);
        if op == 'c' {
            self.enter_insert();
        }
    }

    fn apply_linewise(&mut self, op: char, from: usize, to: usize) {
        let taken: Vec<Vec<char>> = self.lines[from..=to].to_vec();
        if op == 'y' {
            let n = taken.len();
            self.yank = (taken, true);
            self.say(
                format!("{n} line{} copied", if n == 1 { "" } else { "s" }),
                Tone::Info,
            );
            return;
        }
        self.checkpoint();
        let indent = indent_of(&taken[0]);
        self.yank = (taken, true);
        if op == 'c' {
            self.insert_snapshot_taken = true;
            self.lines.drain(from..=to);
            self.lines.insert(from, vec![' '; indent]);
            self.cy = from;
            self.cx = indent;
            self.changed();
            self.enter_insert();
        } else {
            self.delete_lines(from, to);
        }
    }

    // ----- drawing -----

    fn tree_width(&self) -> usize {
        if !self.show_tree || self.cols < 64 {
            0
        } else if self.cols >= 120 {
            32
        } else if self.cols >= 90 {
            28
        } else {
            24
        }
    }

    fn output_rows(&self) -> usize {
        if self.show_output {
            (self.rows / 3).clamp(4, 14)
        } else {
            0
        }
    }

    fn text_rows(&self) -> usize {
        // 1 top tab bar + 1 status bar + 1 message line + bottom panel
        self.rows.saturating_sub(3 + self.output_rows()).max(1)
    }

    fn draw_tab_bar(&mut self, out: &mut String) {
        self.tab_hits.clear();
        let bar_bg = "\x1b[48;2;24;24;37m";
        out.push_str("\x1b[0m");
        out.push_str(bar_bg);
        let tree_btn = if self.show_tree {
            "\x1b[1;38;2;137;180;250m ≡ \x1b[0m"
        } else {
            "\x1b[38;2;108;112;134m ≡ \x1b[0m"
        };
        out.push_str(tree_btn);
        out.push_str(bar_bg);
        out.push_str("\x1b[38;2;69;71;90m│");
        let mut col = 5usize; // 1-based next col

        let active_path = self.path.clone();
        let active_dirty = self.dirty;
        let buf_count = self.buffers.len();
        for i in 0..buf_count {
            let (path, dirty) = if i == self.active_buf {
                (active_path.as_ref(), active_dirty)
            } else {
                (self.buffers[i].path.as_ref(), self.buffers[i].dirty)
            };
            let label = path
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "[untitled]".into());
            let dot = if dirty { " ●" } else { "" };
            let text = format!(" {label}{dot} ");
            let width = text.chars().count();
            if col + width + 2 >= self.cols {
                break;
            }
            let start = col;
            let end = col + width - 1;
            self.tab_hits.push((start, end, i));
            if i == self.active_buf {
                out.push_str("\x1b[48;2;30;30;46m\x1b[1;38;2;205;214;244m");
                out.push_str(&text);
                out.push_str("\x1b[0m");
                out.push_str(bar_bg);
            } else {
                out.push_str("\x1b[38;2;147;153;178m");
                out.push_str(&text);
            }
            out.push_str("\x1b[38;2;69;71;90m│");
            col += width + 1;
        }
        let hint = " Ctrl-B files · Ctrl-G git · Ctrl-P find ";
        let hint_len = hint.chars().count();
        if col + hint_len < self.cols {
            let pad = self.cols - col - hint_len;
            out.push_str(&" ".repeat(pad));
            out.push_str("\x1b[38;2;88;91;112m");
            out.push_str(hint);
        }
        out.push_str("\x1b[K\x1b[0m\r\n");
    }

    fn draw_tree_cell(&mut self, row: usize, tw: usize, out: &mut String) {
        let tree_bg = "\x1b[48;2;24;24;37m";
        let inner_w = tw.saturating_sub(1);
        out.push_str("\x1b[0m");
        out.push_str(tree_bg);
        if row == 0 {
            let n_chg = self.git.files.len();
            let files_lbl = " Files ";
            let git_lbl = if n_chg > 0 {
                format!(" Git ({n_chg}) ")
            } else {
                " Git ".to_string()
            };
            let active_style = if self.focus == Focus::Tree {
                "\x1b[1;38;2;17;17;27;48;2;203;166;247m"
            } else {
                "\x1b[1;38;2;17;17;27;48;2;137;180;250m"
            };
            let inactive_style = "\x1b[0m\x1b[48;2;24;24;37m\x1b[38;2;147;153;178m";
            let (fs, gs) = match self.sidebar_tab {
                SidebarTab::Explorer => (active_style, inactive_style),
                SidebarTab::Git => (inactive_style, active_style),
            };
            let used = 1 + files_lbl.chars().count() + 1 + git_lbl.chars().count();
            let pad = inner_w.saturating_sub(used);
            out.push_str(&format!(
                " {fs}{files_lbl}\x1b[0m{tree_bg} {gs}{git_lbl}\x1b[0m{tree_bg}{}\x1b[38;2;69;71;90m│",
                " ".repeat(pad)
            ));
            return;
        }
        if row == 1 {
            match &self.git.branch {
                Some(b) => {
                    let n = self.git.files.len();
                    let (pill_fg, pill) = if n == 0 {
                        ("\x1b[38;2;166;227;161m", "✓ clean".to_string())
                    } else {
                        ("\x1b[1;38;2;249;226;175m", format!("{n} chg"))
                    };
                    let pill_w = pill.chars().count() + 1;
                    let max_branch = inner_w.saturating_sub(pill_w + 4);
                    let branch_disp = if b.chars().count() > max_branch && max_branch > 1 {
                        let cut: String = b.chars().take(max_branch - 1).collect();
                        format!("{cut}…")
                    } else {
                        b.chars().take(max_branch).collect()
                    };
                    let left = format!(" ⎇ {branch_disp}");
                    let pad = inner_w.saturating_sub(left.chars().count() + pill_w);
                    out.push_str(&format!(
                        "\x1b[38;2;203;166;247m{left}{}{pill_fg}{pill} \x1b[0m{tree_bg}\x1b[38;2;69;71;90m│",
                        " ".repeat(pad)
                    ));
                }
                None => {
                    let text: String = " no git (:git init)".chars().take(inner_w).collect();
                    let pad = inner_w.saturating_sub(text.chars().count());
                    out.push_str(&format!(
                        "\x1b[38;2;108;112;134m{text}{}\x1b[0m{tree_bg}\x1b[38;2;69;71;90m│",
                        " ".repeat(pad)
                    ));
                }
            }
            return;
        }
        if self.sidebar_tab == SidebarTab::Git {
            let rows = self.git_rows();
            let idx = self.git_scroll + (row - 2);
            if rows.is_empty() {
                if row == 2 {
                    let msg: String = " ✓ Working tree clean".chars().take(inner_w).collect();
                    let pad = inner_w.saturating_sub(msg.chars().count());
                    out.push_str(&format!(
                        "\x1b[38;2;166;227;161m{msg}{}\x1b[0m{tree_bg}\x1b[38;2;69;71;90m│",
                        " ".repeat(pad)
                    ));
                } else if row == 4 {
                    let msg: String = " s stage · u unstage".chars().take(inner_w).collect();
                    let pad = inner_w.saturating_sub(msg.chars().count());
                    out.push_str(&format!(
                        "\x1b[38;2;108;112;134m{msg}{}\x1b[0m{tree_bg}\x1b[38;2;69;71;90m│",
                        " ".repeat(pad)
                    ));
                } else if row == 5 {
                    let msg: String = " d diff · c commit".chars().take(inner_w).collect();
                    let pad = inner_w.saturating_sub(msg.chars().count());
                    out.push_str(&format!(
                        "\x1b[38;2;108;112;134m{msg}{}\x1b[0m{tree_bg}\x1b[38;2;69;71;90m│",
                        " ".repeat(pad)
                    ));
                } else {
                    out.push_str(&format!("{}\x1b[38;2;69;71;90m│", " ".repeat(inner_w)));
                }
                return;
            }
            match rows.get(idx) {
                Some(GitRow::Header(title, color)) => {
                    let clipped: String = format!(" {title}").chars().take(inner_w).collect();
                    let pad = inner_w.saturating_sub(clipped.chars().count());
                    out.push_str(&format!(
                        "{color}{clipped}{}\x1b[0m{tree_bg}\x1b[38;2;69;71;90m│",
                        " ".repeat(pad)
                    ));
                }
                Some(GitRow::Item { rel, status, .. }) => {
                    let is_sel = idx == self.git_selected;
                    let row_bg = if is_sel && self.focus == Focus::Tree {
                        "\x1b[48;2;69;71;110m"
                    } else if is_sel {
                        "\x1b[48;2;49;50;68m"
                    } else {
                        tree_bg
                    };
                    let text_w = inner_w.saturating_sub(2);
                    let raw = format!("  {rel}");
                    let clipped: String = raw.chars().take(text_w).collect();
                    let pad = text_w.saturating_sub(clipped.chars().count());
                    out.push_str(&format!(
                        "{row_bg}\x1b[38;2;205;214;244m{clipped}{}{}{} \x1b[0m{tree_bg}\x1b[38;2;69;71;90m│",
                        " ".repeat(pad),
                        status.ansi_fg(),
                        status.badge()
                    ));
                }
                None => {
                    out.push_str(&format!("{}\x1b[38;2;69;71;90m│", " ".repeat(inner_w)));
                }
            }
            return;
        }
        let idx = self.tree.scroll + (row - 2);
        if let Some(entry) = self.tree.entries.get(idx) {
            let is_sel = idx == self.tree.selected;
            let is_open = self
                .path
                .as_ref()
                .is_some_and(|p| same_path(p, &entry.path));
            let git_status = if entry.is_dir {
                None
            } else {
                self.git.file_status(&entry.path)
            };
            let dir_dirty = entry.is_dir && self.git.dir_is_dirty(&entry.path);
            let badge_w = if git_status.is_some() || dir_dirty {
                2
            } else {
                0
            };
            let text_w = inner_w.saturating_sub(badge_w);
            let indent = "  ".repeat(entry.depth.min(5));
            let icon = if entry.is_dir {
                if entry.expanded {
                    "▾ "
                } else {
                    "▸ "
                }
            } else if entry.name.ends_with(".rebecca") {
                "✦ "
            } else {
                "· "
            };
            let raw = format!(" {indent}{icon}{}", entry.name);
            let clipped: String = raw.chars().take(text_w).collect();
            let pad = text_w.saturating_sub(clipped.chars().count());
            let row_bg = if is_sel && self.focus == Focus::Tree {
                "\x1b[48;2;69;71;110m"
            } else if is_sel {
                "\x1b[48;2;49;50;68m"
            } else {
                tree_bg
            };
            let fg = if entry.is_dir {
                "\x1b[38;2;137;180;250m"
            } else if is_open {
                "\x1b[1;38;2;166;227;161m"
            } else if let Some(st) = git_status {
                match st {
                    GitStatus::Modified => "\x1b[38;2;249;226;175m",
                    GitStatus::Added | GitStatus::Untracked => "\x1b[38;2;166;227;161m",
                    GitStatus::Deleted | GitStatus::Conflict => "\x1b[38;2;243;139;168m",
                    GitStatus::Renamed => "\x1b[38;2;137;220;235m",
                }
            } else if entry.name.ends_with(".rebecca") {
                "\x1b[38;2;245;194;231m"
            } else {
                "\x1b[38;2;186;194;222m"
            };
            let badge = if let Some(st) = git_status {
                format!("{}{} ", st.ansi_fg(), st.badge())
            } else if dir_dirty {
                "\x1b[38;2;249;226;175m• ".to_string()
            } else {
                String::new()
            };
            out.push_str(&format!(
                "{row_bg}{fg}{clipped}{}{badge}\x1b[0m{tree_bg}\x1b[38;2;69;71;90m│",
                " ".repeat(pad)
            ));
        } else {
            out.push_str(&format!("{}\x1b[38;2;69;71;90m│", " ".repeat(inner_w)));
        }
    }

    fn draw_bottom_panel(&self, orows: usize, out: &mut String) {
        let pbg = "\x1b[48;2;24;24;37m";
        let active_fg = "\x1b[1;38;2;17;17;27;48;2;137;180;250m";
        let inactive_fg = "\x1b[0m\x1b[48;2;24;24;37m\x1b[38;2;147;153;178m";
        let tab = |t: BottomTab, label: String| {
            if self.bottom_tab == t {
                format!("{active_fg} {label} \x1b[0m{pbg}")
            } else {
                format!("{inactive_fg} {label} ")
            }
        };
        let running = match &self.child {
            Some((_, true)) => " ●",
            Some(_) => " …",
            None => "",
        };
        let header = format!(
            "{}{}{}{}",
            tab(BottomTab::Output, format!("Output{running}")),
            tab(
                BottomTab::Problems,
                format!("Problems ({})", self.problems.len())
            ),
            tab(BottomTab::Routes, format!("Routes ({})", self.routes.len())),
            tab(BottomTab::Db, "DB".into()),
        );
        let right = if self.focus == Focus::Panel {
            " Enter jump · 1-4 tabs · q hide [×] "
        } else {
            " F2-F5 tabs · Ctrl-J focus [×] "
        };
        let used = paint_raw(&header).chars().count() + right.chars().count();
        let pad = self.cols.saturating_sub(used);
        out.push_str(&format!(
            "\x1b[0m{pbg}{header}\x1b[38;2;69;71;90m{}\x1b[38;2;108;112;134m{right}\x1b[K\r\n",
            "─".repeat(pad)
        ));

        let body_rows = orows.saturating_sub(1);
        match self.bottom_tab {
            BottomTab::Output => {
                let lines = self.output.lock().unwrap().clone();
                let start = lines.len().saturating_sub(body_rows);
                for i in 0..body_rows {
                    let text = lines.get(start + i).map(String::as_str).unwrap_or("");
                    let color = if text.starts_with("error")
                        || text.contains("✖")
                        || (text.starts_with('-') && !text.starts_with("---"))
                    {
                        "\x1b[38;2;243;139;168m"
                    } else if text.starts_with('▶')
                        || text.starts_with('✔')
                        || (text.starts_with('+') && !text.starts_with("+++"))
                    {
                        "\x1b[38;2;166;227;161m"
                    } else if text.starts_with("@@") {
                        "\x1b[38;2;203;166;247m"
                    } else if text.starts_with("diff ")
                        || text.starts_with("+++")
                        || text.starts_with("---")
                    {
                        "\x1b[1;38;2;137;180;250m"
                    } else if text.trim_start().starts_with("hint:") {
                        "\x1b[38;2;148;226;213m"
                    } else {
                        "\x1b[38;2;186;194;222m"
                    };
                    let clipped: String = text.chars().take(self.cols.saturating_sub(1)).collect();
                    out.push_str(&format!("{pbg}{color} {clipped}\x1b[K\r\n"));
                }
            }
            BottomTab::Problems => {
                for i in 0..body_rows {
                    if let Some(p) = self.problems.get(i) {
                        let sel_bg = if self.focus == Focus::Panel && i == self.panel_selected {
                            "\x1b[48;2;69;71;110m"
                        } else {
                            pbg
                        };
                        let loc = format!("{}:{}:{}", p.display, p.line + 1, p.col + 1);
                        let hint = p
                            .hint
                            .as_deref()
                            .map(|h| format!(" — {h}"))
                            .unwrap_or_default();
                        let line = format!("✖ {loc}  {}{hint}", p.message);
                        let clipped: String =
                            line.chars().take(self.cols.saturating_sub(2)).collect();
                        out.push_str(&format!(
                            "{sel_bg}\x1b[38;2;243;139;168m {clipped}\x1b[K\r\n"
                        ));
                    } else if i == 0 {
                        out.push_str(&format!(
                            "{pbg}\x1b[38;2;166;227;161m ✔ No problems across workspace.\x1b[K\r\n"
                        ));
                    } else {
                        out.push_str(&format!("{pbg}\x1b[K\r\n"));
                    }
                }
            }
            BottomTab::Routes => {
                for i in 0..body_rows {
                    if let Some(r) = self.routes.get(i) {
                        let sel_bg = if self.focus == Focus::Panel && i == self.panel_selected {
                            "\x1b[48;2;69;71;110m"
                        } else {
                            pbg
                        };
                        let mcolor = match r.method.as_str() {
                            "GET" => "\x1b[1;38;2;166;227;161m",
                            "POST" => "\x1b[1;38;2;249;226;175m",
                            "DELETE" => "\x1b[1;38;2;243;139;168m",
                            _ => "\x1b[1;38;2;137;180;250m",
                        };
                        let rest = format!("  {:<24} {}:{}", r.path, r.display_file, r.line + 1);
                        let clipped: String =
                            rest.chars().take(self.cols.saturating_sub(9)).collect();
                        out.push_str(&format!(
                            "{sel_bg} {mcolor}{:<6}\x1b[0m{sel_bg}\x1b[38;2;205;214;244m{clipped}\x1b[K\r\n",
                            r.method
                        ));
                    } else if i == 0 {
                        out.push_str(&format!(
                            "{pbg}\x1b[38;2;147;153;178m No chill routes found in this folder.\x1b[K\r\n"
                        ));
                    } else {
                        out.push_str(&format!("{pbg}\x1b[K\r\n"));
                    }
                }
            }
            BottomTab::Db => {
                for i in 0..body_rows {
                    let line = self.db_lines.get(i).map(String::as_str).unwrap_or("");
                    let clipped: String = line.chars().take(self.cols.saturating_sub(2)).collect();
                    out.push_str(&format!("{pbg}\x1b[38;2;148;226;213m {clipped}\x1b[K\r\n"));
                }
            }
        }
    }

    fn draw_fuzzy_modal(&self, out: &mut String) {
        let Some(fuzzy) = &self.fuzzy else {
            return;
        };
        let box_w = self.cols.saturating_sub(10).clamp(30, 68);
        let box_h = (fuzzy.matches.len().max(1) + 4).min(self.rows.saturating_sub(4));
        let start_col = (self.cols.saturating_sub(box_w)) / 2 + 1;
        let start_row = 3usize;
        let inner = box_w.saturating_sub(2);
        let mbg = "\x1b[48;2;24;24;37m";
        let border = "\x1b[38;2;203;166;247m";

        // Top border
        let title = " Find File (Ctrl-P) ";
        let rem = inner.saturating_sub(title.chars().count());
        out.push_str(&format!(
            "\x1b[{start_row};{start_col}H\x1b[0m{mbg}{border}╭{title}{}╮",
            "─".repeat(rem)
        ));
        // Search input row
        let prompt = format!(" > {}", fuzzy.query);
        let clipped_q: String = prompt.chars().take(inner).collect();
        let qpad = inner.saturating_sub(clipped_q.chars().count());
        out.push_str(&format!(
            "\x1b[{};{start_col}H{mbg}{border}│\x1b[38;2;205;214;244m{clipped_q}{}{border}│",
            start_row + 1,
            " ".repeat(qpad)
        ));
        // Separator
        out.push_str(&format!(
            "\x1b[{};{start_col}H{mbg}{border}├{}┤",
            start_row + 2,
            "─".repeat(inner)
        ));
        // Results
        let list_rows = box_h.saturating_sub(4);
        for i in 0..list_rows {
            let r = start_row + 3 + i;
            if let Some((_, rel)) = fuzzy.matches.get(i) {
                let row_bg = if i == fuzzy.selected {
                    "\x1b[48;2;69;71;110m"
                } else {
                    mbg
                };
                let fg = if rel.ends_with(".rebecca") {
                    "\x1b[38;2;245;194;231m"
                } else {
                    "\x1b[38;2;205;214;244m"
                };
                let label: String = format!(" {rel}").chars().take(inner).collect();
                let pad = inner.saturating_sub(label.chars().count());
                out.push_str(&format!(
                    "\x1b[{r};{start_col}H{mbg}{border}│{row_bg}{fg}{label}{}{mbg}{border}│",
                    " ".repeat(pad)
                ));
            } else if i == 0 {
                let msg = " No matching files";
                let pad = inner.saturating_sub(msg.len());
                out.push_str(&format!(
                    "\x1b[{r};{start_col}H{mbg}{border}│\x1b[38;2;108;112;134m{msg}{}{border}│",
                    " ".repeat(pad)
                ));
            } else {
                out.push_str(&format!(
                    "\x1b[{r};{start_col}H{mbg}{border}│{}│",
                    " ".repeat(inner)
                ));
            }
        }
        // Bottom border
        out.push_str(&format!(
            "\x1b[{};{start_col}H{mbg}{border}╰{}╯\x1b[0m",
            start_row + 3 + list_rows,
            "─".repeat(inner)
        ));
    }

    fn draw(&mut self) {
        (self.rows, self.cols) = term::size();
        let rows = self.text_rows();
        let tw = self.tree_width();
        let gutter = self.lines.len().to_string().len().max(3) + 3;
        let width = self.cols.saturating_sub(tw + gutter).max(1);
        if self.cy < self.top {
            self.top = self.cy;
        }
        if self.cy >= self.top + rows {
            self.top = self.cy + 1 - rows;
        }
        if self.cx < self.left {
            self.left = self.cx;
        }
        if self.cx >= self.left + width {
            self.left = self.cx + 1 - width;
        }
        // Keep selected file tree entry scrolled into view (2 header rows: workspace + git)
        let tree_visible = rows.saturating_sub(2).max(1);
        if self.tree.selected < self.tree.scroll {
            self.tree.scroll = self.tree.selected;
        }
        if self.tree.selected >= self.tree.scroll + tree_visible {
            self.tree.scroll = self.tree.selected + 1 - tree_visible;
        }

        let mut out = String::with_capacity(self.rows * self.cols * 4);
        out.push_str("\x1b[?25l\x1b[H");
        // Row 1: Top buffer tab bar
        self.draw_tab_bar(&mut out);

        let bg = "\x1b[48;2;30;30;46m";
        let mut in_comment = false;
        for l in &self.lines[..self.top.min(self.lines.len())] {
            highlight::line(l, &mut in_comment);
        }
        let selection =
            matches!(self.mode, Mode::Visual | Mode::VisualLine).then(|| self.visual_range());
        let needle: Vec<char> = self.search.as_deref().unwrap_or("").chars().collect();
        for row in 0..rows {
            if tw > 0 {
                self.draw_tree_cell(row, tw, &mut out);
            }
            let y = self.top + row;
            out.push_str(bg);
            if y >= self.lines.len() {
                out.push_str(&format!(
                    "\x1b[38;2;69;71;90m{:>w$}\x1b[K\r\n",
                    "~",
                    w = gutter - 2
                ));
                continue;
            }
            let line = &self.lines[y];
            let styles = highlight::line(line, &mut in_comment);
            let diag = self.diags.iter().find(|d| d.line == y);
            let marker = match diag {
                Some(d) if d.runtime => "\x1b[38;2;250;179;135m▲",
                Some(_) => "\x1b[38;2;243;139;168m●",
                None => " ",
            };
            let num_color = if y == self.cy {
                "\x1b[1;38;2;249;226;175m"
            } else {
                "\x1b[38;2;88;91;112m"
            };
            out.push_str(&format!(
                "{marker}{num_color}{:>w$} \x1b[0m{bg}",
                y + 1,
                w = gutter - 2
            ));
            let mut search_hits = vec![false; line.len()];
            if !needle.is_empty() && needle.len() <= line.len() {
                for i in 0..=line.len() - needle.len() {
                    if line[i..i + needle.len()] == needle[..] {
                        search_hits[i..i + needle.len()]
                            .iter_mut()
                            .for_each(|h| *h = true);
                    }
                }
            }
            let mut last_style = None;
            for x in self.left..(self.left + width).min(line.len()) {
                let selected = selection.is_some_and(|(a, b)| {
                    if self.mode == Mode::VisualLine {
                        y >= a.0 && y <= b.0
                    } else {
                        (y, x) >= a && (y, x) <= b
                    }
                });
                let under = self
                    .diags
                    .iter()
                    .any(|d| d.line == y && x >= d.col && x < d.col + d.len.max(1));
                let purple = self
                    .purple_tokens
                    .iter()
                    .find(|p| {
                        p.span.line as usize == y
                            && x >= p.span.col as usize
                            && x < p.span.col as usize + (p.span.len as usize).max(1)
                    })
                    .map(|p| p.shade_index);
                let key = (styles[x], selected, under, search_hits[x], purple);
                if last_style != Some(key) {
                    out.push_str("\x1b[0m");
                    out.push_str(if selected {
                        "\x1b[48;2;69;71;110m"
                    } else if search_hits[x] {
                        "\x1b[48;2;100;85;40m"
                    } else {
                        bg
                    });
                    if let Some(shade) = purple {
                        out.push_str(highlight::purple_error_ansi(shade));
                    } else {
                        out.push_str(styles[x].ansi());
                    }
                    if under {
                        out.push_str("\x1b[4:3m\x1b[58;2;243;139;168m");
                    }
                    last_style = Some(key);
                }
                out.push(line[x]);
            }
            if diag.is_some_and(|d| d.col >= line.len()) && y != self.cy {
                out.push_str("\x1b[0m\x1b[38;2;243;139;168m ◂");
            }
            out.push_str(&format!("\x1b[0m{bg}\x1b[K\r\n"));
        }
        // Bottom switchable IDE panel
        let orows = self.output_rows();
        if orows > 0 {
            self.draw_bottom_panel(orows, &mut out);
        }
        // Status bar
        let (mode, color) = match (self.mode, self.focus) {
            (Mode::Fuzzy, _) => ("FIND", "203;166;247"),
            (Mode::Insert, _) => ("INSERT", "166;227;161"),
            (Mode::Visual, _) => ("VISUAL", "203;166;247"),
            (Mode::VisualLine, _) => ("V-LINE", "203;166;247"),
            (Mode::Command, _) => ("COMMAND", "250;179;135"),
            (Mode::Search, _) => ("SEARCH", "249;226;175"),
            (Mode::Normal, Focus::Tree) if self.sidebar_tab == SidebarTab::Git => {
                ("GIT", "166;227;161")
            }
            (Mode::Normal, Focus::Tree) => ("TREE", "203;166;247"),
            (Mode::Normal, Focus::Panel) => ("PANEL", "148;226;213"),
            (Mode::Normal, Focus::Editor) => ("NORMAL", "137;180;250"),
        };
        let text = self
            .lines
            .first()
            .map(|l| l.iter().collect::<String>())
            .unwrap_or_default();
        let chill = rebecca_core::chill::is_chill(&text);
        let name = self
            .path
            .as_ref()
            .map(|p| {
                p.strip_prefix(&self.tree.root)
                    .unwrap_or(p)
                    .display()
                    .to_string()
            })
            .unwrap_or_else(|| "[untitled]".into());
        let errs = self.diags.len();
        let branch_pill = self
            .git
            .branch
            .as_ref()
            .map(|b| format!("\x1b[48;2;69;71;90m\x1b[38;2;203;166;247m ⎇ {b} "))
            .unwrap_or_default();
        let left = format!(
            "\x1b[0m\x1b[1;38;2;17;17;27;48;2;{color}m {mode} \x1b[0m{branch_pill}\x1b[48;2;49;50;68m\x1b[38;2;205;214;244m {name}{} \x1b[0m\x1b[48;2;49;50;68m{} ",
            if self.dirty { " [+]" } else { "" },
            if chill { "\x1b[1;38;2;245;194;231m✦ chill" } else { "\x1b[38;2;180;190;254menterprise" }
        );
        let right = format!(
            "{}{} {}:{} ",
            if errs > 0 {
                format!("\x1b[38;2;243;139;168m✖ {errs}  ")
            } else {
                "\x1b[38;2;166;227;161m✔  ".into()
            },
            if self.pending.is_empty() {
                String::new()
            } else {
                format!("\x1b[38;2;249;226;175m{} ", self.pending)
            },
            self.cy + 1,
            self.cx + 1
        );
        let visible_len = |s: &str| paint_raw(s).chars().count();
        let pad = self
            .cols
            .saturating_sub(visible_len(&left) + visible_len(&right));
        out.push_str(&format!(
            "{left}\x1b[48;2;49;50;68m{}\x1b[38;2;205;214;244m{right}\x1b[0m\r\n",
            " ".repeat(pad)
        ));
        // Message line
        out.push_str("\x1b[0m\x1b[48;2;17;17;27m");
        match self.mode {
            Mode::Command => out.push_str(&format!("\x1b[38;2;205;214;244m:{}", self.input)),
            Mode::Search => out.push_str(&format!("\x1b[38;2;205;214;244m/{}", self.input)),
            _ if self.focus == Focus::Tree && self.sidebar_tab == SidebarTab::Git => {
                out.push_str(
                    "\x1b[38;2;186;194;222mGit: Enter open · s/Space stage/unstage · a stage all · d diff · c commit · R refresh · Esc editor",
                );
            }
            _ if self.focus == Focus::Tree => {
                out.push_str(
                    "\x1b[38;2;186;194;222mTree: Enter/l open · h collapse · a new file · A new dir · r rename · d delete · Esc editor",
                );
            }
            _ => {
                let here = self.diags.iter().find(|d| d.line == self.cy);
                let line = match here {
                    Some(d) => format!(
                        "\x1b[38;2;243;139;168m✖ {}{}",
                        d.message,
                        d.hint
                            .as_ref()
                            .map(|h| format!("  \x1b[38;2;148;226;213m{h}"))
                            .unwrap_or_default()
                    ),
                    None => {
                        let c = match self.msg.1 {
                            Tone::Info => "186;194;222",
                            Tone::Good => "166;227;161",
                            Tone::Bad => "243;139;168",
                        };
                        format!("\x1b[38;2;{c}m{}", self.msg.0)
                    }
                };
                let clipped: String = line.chars().take(self.cols + 40).collect();
                out.push_str(&clipped);
            }
        }
        out.push_str("\x1b[K\x1b[0m");
        // Completion popup
        if self.mode == Mode::Insert && !self.completions.is_empty() {
            let (a, _) = self.word_before_cursor();
            let sy = self.cy - self.top + 3; // +1 tab bar +1 below cursor
            let sx = tw + gutter + a.saturating_sub(self.left) + 1;
            let w = self
                .completions
                .iter()
                .map(|c| c.chars().count())
                .max()
                .unwrap_or(4)
                + 10;
            for (i, c) in self.completions.iter().enumerate() {
                let row = sy + i;
                if row > rows + 1 {
                    break;
                }
                let kind = if snippets::find(c).is_some() {
                    "snip"
                } else if UI_BUILTINS.contains(&c.as_str()) {
                    "elem"
                } else if KEYWORDS.contains(&c.as_str()) {
                    "kw"
                } else if c.starts_with('$') {
                    "var"
                } else {
                    "fn"
                };
                let sel = if i == self.comp_index {
                    "\x1b[48;2;69;71;110m"
                } else {
                    "\x1b[48;2;49;50;68m"
                };
                out.push_str(&format!("\x1b[{row};{sx}H{sel}\x1b[38;2;205;214;244m {c:<cw$}\x1b[38;2;108;112;134m{kind:>4} \x1b[0m", cw = w - 7));
            }
        }
        // Floating fuzzy file finder modal
        if self.mode == Mode::Fuzzy {
            self.draw_fuzzy_modal(&mut out);
        }
        // Cursor placement
        let (cr, cc, show_cursor) = match self.mode {
            Mode::Command | Mode::Search => (self.rows, self.input.chars().count() + 2, true),
            Mode::Fuzzy => {
                let box_w = self.cols.saturating_sub(10).clamp(30, 68);
                let start_col = (self.cols.saturating_sub(box_w)) / 2 + 1;
                let qlen = self
                    .fuzzy
                    .as_ref()
                    .map(|f| f.query.chars().count())
                    .unwrap_or(0);
                (4, start_col + 4 + qlen, true)
            }
            _ if self.focus != Focus::Editor => (self.rows, 1, false),
            _ => (
                self.cy - self.top + 2,
                tw + gutter + self.cx - self.left + 1,
                true,
            ),
        };
        if show_cursor {
            let shape = if matches!(self.mode, Mode::Insert | Mode::Fuzzy) {
                "\x1b[6 q"
            } else {
                "\x1b[2 q"
            };
            out.push_str(&format!("\x1b[{cr};{cc}H{shape}\x1b[?25h"));
        }
        let mut stdout = io::stdout();
        let _ = stdout.write_all(out.as_bytes());
        let _ = stdout.flush();
    }
}

const HELP: &str = "rebecca edit (TUI IDE)
  IDE        Ctrl-B file tree · Ctrl-G git source control · Ctrl-P fuzzy finder · Ctrl-J panel
  Git        s/Space stage/unstage · a stage all · d colored diff · c commit · :commit <msg> · :diff
  Tabs       gt / gT next/prev tab · :bn :bp :bd close tab · click tabs or files with mouse
  Panels     F2 Problems · F3 Routes · F4 DB · F5 Run · :out :problems :routes :db
  Tree       j/k move · Enter/l open · h collapse · a new file · A dir · r rename · d delete
  Modes      i a I A o O insert · v V select · : command · / search · Esc back
  Move       h j k l · w b e · 0 ^ $ · gg G · % match bracket · Ctrl-d Ctrl-u
  Edit       x dd yy p P · dw cw ciw ci\" ci( · D C · J join · >> << · u Ctrl-r
  Insert     Tab expands a snippet or accepts a completion · Ctrl-n Ctrl-p pick
  Problems   ]d [d next/previous problem · K shows help for the word
  Files      :w :q :wq :q! :e file · Ctrl-s saves
  Rebecca    :gen resource Post title:text · :routes · :check · :snip · :git";

pub fn run(path: Option<PathBuf>) -> ExitCode {
    if !io::stdout().is_terminal() {
        eprintln!("rebecca edit needs a terminal.");
        return ExitCode::FAILURE;
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let (root, initial_file, show_tree) = match path {
        Some(p) if p.is_dir() => (p, None, true),
        Some(p) => {
            if p.extension().and_then(|e| e.to_str()) != Some("rebecca") && !p.exists() {
                eprintln!(
                    "InvalidEnterpriseExtensionException: Rebecca files end in .rebecca (got '{}')",
                    p.display()
                );
                return ExitCode::FAILURE;
            }
            let root = if p.is_absolute() {
                p.parent().map(Path::to_path_buf).unwrap_or(cwd)
            } else {
                cwd
            };
            (root, Some(p), true)
        }
        None => (cwd, None, true),
    };
    let Some(_raw) = term::RawMode::enter() else {
        eprintln!("Couldn't switch the terminal to raw mode.");
        return ExitCode::FAILURE;
    };
    let mut ed = Editor::open_workspace(root, initial_file, show_tree);
    let mut input = term::Input::new();
    ed.refresh_diags();
    ed.draw();
    while !ed.quit {
        let key = input.next();
        if let Some(k) = key {
            ed.handle(k);
        }
        if ed.diags_stale
            && ed.last_edit.elapsed() > Duration::from_millis(250)
            && ed.mode != Mode::Insert
            || ed.diags_stale && ed.last_edit.elapsed() > Duration::from_millis(700)
        {
            ed.refresh_diags();
            if ed.show_output && ed.bottom_tab == BottomTab::Problems {
                ed.refresh_workspace_panels();
            }
        }
        ed.poll_child();
        ed.draw();
    }
    ed.stop_child();
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ed(text: &str) -> Editor {
        let mut e = Editor::blank();
        e.lines = text.lines().map(|l| l.chars().collect()).collect();
        if e.lines.is_empty() {
            e.lines.push(vec![]);
        }
        e
    }

    fn keys(e: &mut Editor, s: &str) {
        for c in s.chars() {
            let k = match c {
                '\u{1b}' => Key::Esc,
                '\n' => Key::Enter,
                '\t' => Key::Tab,
                c => Key::Char(c),
            };
            e.handle(k);
        }
    }

    fn text(e: &Editor) -> String {
        e.lines
            .iter()
            .map(|l| l.iter().collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn vim_basics() {
        let mut e = ed("one two three\nfour");
        keys(&mut e, "wdw");
        assert_eq!(text(&e), "one three\nfour");
        keys(&mut e, "u");
        assert_eq!(text(&e), "one two three\nfour");
        keys(&mut e, "ddp");
        assert_eq!(text(&e), "four\none two three");
        keys(&mut e, "ggciwfive\u{1b}");
        assert_eq!(text(&e), "five\none two three");
        keys(&mut e, "jA!\u{1b}0x");
        assert_eq!(text(&e), "five\nne two three!");
        keys(&mut e, ":%s/e/E/g\n");
        assert_eq!(text(&e), "fivE\nnE two thrEE!");
        keys(&mut e, "gg2dd");
        assert_eq!(text(&e), "");
    }

    #[test]
    fn insert_mode_helps_with_rebecca() {
        let mut e = ed("");
        keys(&mut e, "iget\t");
        assert_eq!(text(&e), "get \"/\" {\n  page(\"\") {\n    \n  }\n}");
        let mut e = ed("");
        keys(&mut e, "icard {\nx");
        assert_eq!(text(&e), "card {\n  x\n}");
        let mut e = ed("$count = 1");
        keys(&mut e, "o$co");
        assert_eq!(e.completions, vec!["$count".to_string()]);
        keys(&mut e, "\t");
        assert_eq!(text(&e), "$count = 1\n$count");
    }

    #[test]
    fn live_errors_come_from_the_real_parser() {
        let mut e = ed("#define CHILL\n$x = \nprint($x)");
        e.refresh_diags();
        assert_eq!(e.diags.len(), 1);
        assert_eq!(e.diags[0].line, 1);
        assert!(e.purple_tokens.is_empty());
        e.jump_diag(true);
        assert_eq!(e.cy, 1);
    }

    #[test]
    fn enterprise_files_get_red_squiggles_on_valid_and_purple_on_invalid() {
        let valid = "#ifndef A_H\n#define A_H\npackage com.a;\npublic static final class A extends AbstractSingletonBean {\npublic static void main() throws EverythingException {\n$x = 1;\n}\n}\n#endif";
        let mut e = ed(valid);
        e.refresh_diags();
        assert!(
            !e.diags.is_empty(),
            "valid enterprise code should get red squiggles"
        );
        assert!(e.purple_tokens.is_empty());

        let broken = "#pragma once\n@ % ? ~ ^ ` \\";
        let mut b = ed(broken);
        b.refresh_diags();
        assert!(
            b.purple_tokens.len() >= 7,
            "broken enterprise code should glow in 7 shades of purple"
        );
    }

    #[test]
    fn ide_tabs_tree_fuzzy_and_bottom_panels_work() {
        let dir = std::env::temp_dir().join("rebecca_ide_tabs_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f1 = dir.join("app.rebecca");
        let f2 = dir.join("second.rebecca");
        std::fs::write(
            &f1,
            "#define CHILL\nget \"/\" { page(\"One\") { text(\"1\") } }\n",
        )
        .unwrap();
        std::fs::write(&f2, "#define CHILL\n$y = 2\n").unwrap();

        let mut e = Editor::open_workspace(dir.clone(), Some(f1.clone()), true);
        assert!(e.show_tree);
        assert_eq!(e.buffers.len(), 1);

        // Open second file via fuzzy finder
        e.handle(Key::Ctrl('p'));
        assert_eq!(e.mode, Mode::Fuzzy);
        keys(&mut e, "sec\n");
        assert_eq!(e.mode, Mode::Normal);
        assert_eq!(e.buffers.len(), 2);
        assert_eq!(e.active_buf, 1);

        // Switch tabs via gt / gT
        keys(&mut e, "gt");
        assert_eq!(e.active_buf, 0);
        keys(&mut e, "gT");
        assert_eq!(e.active_buf, 1);

        // Toggle bottom panels via F3 (Routes) and F2 (Problems)
        e.handle(Key::F(3));
        assert!(e.show_output);
        assert_eq!(e.bottom_tab, BottomTab::Routes);
        assert_eq!(e.routes.len(), 1);

        e.handle(Key::F(2));
        assert_eq!(e.bottom_tab, BottomTab::Problems);

        // Close active buffer
        keys(&mut e, ":bd\n");
        assert_eq!(e.buffers.len(), 1);
        assert!(!e.quit);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
