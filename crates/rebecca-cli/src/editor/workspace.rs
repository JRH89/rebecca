//! IDE workspace state: file tree sidebar, fuzzy file finder, and project inspectors
//! (problems, routes, and database tables).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use rebecca_core::chill::ast::Stmt;
use rebecca_core::chill::db::Db;
use rebecca_core::chill::parser::parse as parse_chill;
use rebecca_core::chill::resource;
use rebecca_core::chill::web::app_files;

const IGNORED_DIRS: &[&str] = &[".git", "target", "node_modules", ".vscode"];

#[derive(Debug, Clone)]
pub struct TreeEntry {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
}

pub struct FileTree {
    pub root: PathBuf,
    pub entries: Vec<TreeEntry>,
    pub expanded: HashSet<PathBuf>,
    pub selected: usize,
    pub scroll: usize,
}

impl FileTree {
    pub fn new(root: PathBuf) -> Self {
        let mut expanded = HashSet::new();
        expanded.insert(root.clone());
        // Auto-expand common Rebecca project folders
        for sub in ["app", "examples", "docs"] {
            let p = root.join(sub);
            if p.is_dir() {
                expanded.insert(p);
            }
        }
        let mut tree = FileTree {
            root,
            entries: Vec::new(),
            expanded,
            selected: 0,
            scroll: 0,
        };
        tree.refresh();
        tree
    }

    pub fn refresh(&mut self) {
        self.entries.clear();
        let root = self.root.clone();
        self.walk(&root, 0);
        if self.entries.is_empty() {
            self.selected = 0;
        } else if self.selected >= self.entries.len() {
            self.selected = self.entries.len() - 1;
        }
    }

    fn walk(&mut self, dir: &Path, depth: usize) {
        let Ok(rd) = fs::read_dir(dir) else {
            return;
        };
        let mut items: Vec<(bool, String, PathBuf)> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let path = e.path();
                let is_dir = path.is_dir();
                if is_dir && IGNORED_DIRS.contains(&name.as_str()) {
                    return None;
                }
                if name == ".DS_Store" {
                    return None;
                }
                Some((is_dir, name, path))
            })
            .collect();
        // Directories first, then alphabetical case-insensitive
        items.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
        });

        for (is_dir, name, path) in items {
            let expanded = is_dir && self.expanded.contains(&path);
            self.entries.push(TreeEntry {
                path: path.clone(),
                name,
                depth,
                is_dir,
                expanded,
            });
            if expanded {
                self.walk(&path, depth + 1);
            }
        }
    }

    pub fn selected_entry(&self) -> Option<&TreeEntry> {
        self.entries.get(self.selected)
    }

    pub fn move_up(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    pub fn move_down(&mut self) {
        if self.selected + 1 < self.entries.len() {
            self.selected += 1;
        }
    }

    pub fn toggle_dir(&mut self, path: &Path) {
        if self.expanded.contains(path) {
            self.expanded.remove(path);
        } else {
            self.expanded.insert(path.to_path_buf());
        }
        self.refresh();
    }

    pub fn collapse_current(&mut self) {
        let Some(entry) = self.entries.get(self.selected).cloned() else {
            return;
        };
        if entry.is_dir && entry.expanded {
            self.expanded.remove(&entry.path);
            self.refresh();
        } else if let Some(parent) = entry.path.parent() {
            if let Some(idx) = self.entries.iter().position(|e| e.path == parent) {
                self.selected = idx;
            }
        }
    }

    /// Directory to create a new file/folder inside, based on current selection.
    pub fn target_dir(&self) -> PathBuf {
        match self.selected_entry() {
            Some(e) if e.is_dir => e.path.clone(),
            Some(e) => e
                .path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.root.clone()),
            None => self.root.clone(),
        }
    }

    pub fn all_files(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        collect_files(&self.root, &mut out);
        out.sort();
        out
    }

    pub fn first_rebecca_file(&self) -> Option<PathBuf> {
        let app = self.root.join("app.rebecca");
        if app.exists() {
            return Some(app);
        }
        self.all_files()
            .into_iter()
            .find(|p| p.extension().and_then(|e| e.to_str()) == Some("rebecca"))
    }
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if path.is_dir() {
            if !IGNORED_DIRS.contains(&name.as_str()) {
                collect_files(&path, out);
            }
        } else if name != ".DS_Store" {
            out.push(path);
        }
    }
}

/// Fuzzy file finder modal state (`Ctrl-P`).
pub struct FuzzyFinder {
    pub query: String,
    pub all: Vec<PathBuf>,
    pub matches: Vec<(PathBuf, String)>,
    pub selected: usize,
}

impl FuzzyFinder {
    pub fn open(root: &Path, files: Vec<PathBuf>) -> Self {
        let mut f = FuzzyFinder {
            query: String::new(),
            all: files,
            matches: Vec::new(),
            selected: 0,
        };
        f.update(root);
        f
    }

    pub fn update(&mut self, root: &Path) {
        let q = self.query.trim().to_lowercase();
        let mut scored: Vec<(i32, PathBuf, String)> = self
            .all
            .iter()
            .filter_map(|p| {
                let rel = p.strip_prefix(root).unwrap_or(p).display().to_string();
                let score = if q.is_empty() {
                    // Prioritize .rebecca files when query is empty
                    if rel.ends_with(".rebecca") {
                        100
                    } else {
                        0
                    }
                } else {
                    fuzzy_score(&q, &rel.to_lowercase())?
                };
                Some((score, p.clone(), rel))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.cmp(&b.2)));
        self.matches = scored
            .into_iter()
            .take(15)
            .map(|(_, p, rel)| (p, rel))
            .collect();
        if self.selected >= self.matches.len() {
            self.selected = 0;
        }
    }

    pub fn selected_path(&self) -> Option<PathBuf> {
        self.matches.get(self.selected).map(|(p, _)| p.clone())
    }
}

pub fn fuzzy_score(needle: &str, haystack: &str) -> Option<i32> {
    let mut score = 0i32;
    let mut last_idx: Option<usize> = None;
    let mut pos = 0usize;
    let h_chars: Vec<char> = haystack.chars().collect();
    let file_start = haystack.rfind('/').map(|i| i + 1).unwrap_or(0);

    for nc in needle.chars() {
        let found = h_chars[pos..]
            .iter()
            .position(|&c| c == nc)
            .map(|i| pos + i)?;
        score += 10;
        if last_idx == Some(found.saturating_sub(1)) && last_idx.is_some() {
            score += 15; // consecutive match bonus
        }
        if found == 0
            || found == file_start
            || matches!(
                h_chars.get(found.wrapping_sub(1)),
                Some('/' | '_' | '-' | '.')
            )
        {
            score += 12; // boundary bonus
        }
        if found >= file_start {
            score += 5; // filename match bonus
        }
        last_idx = Some(found);
        pos = found + 1;
    }
    score -= (h_chars.len() as i32) / 4;
    Some(score)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomTab {
    Output,
    Problems,
    Routes,
    Db,
}

#[derive(Debug, Clone)]
pub struct ProblemItem {
    pub path: PathBuf,
    pub display: String,
    pub line: usize,
    pub col: usize,
    pub message: String,
    pub hint: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RouteItem {
    pub method: String,
    pub path: String,
    pub file: PathBuf,
    pub display_file: String,
    pub line: usize,
}

/// Scan project `.rebecca` files (preferring the live unsaved buffer for `active_path`) for problems.
pub fn scan_problems(
    root: &Path,
    active_path: Option<&Path>,
    active_text: &str,
) -> Vec<ProblemItem> {
    let mut out = Vec::new();
    let mut files = Vec::new();
    collect_files(root, &mut files);
    files.retain(|p| p.extension().and_then(|e| e.to_str()) == Some("rebecca"));
    files.sort();

    if let Some(ap) = active_path {
        if !files.iter().any(|p| same_path(p, ap)) {
            files.insert(0, ap.to_path_buf());
        }
    }

    for path in files {
        let is_active = active_path.is_some_and(|ap| same_path(&path, ap));
        let text = if is_active {
            active_text.to_string()
        } else {
            match fs::read_to_string(&path) {
                Ok(s) => s,
                Err(_) => continue,
            }
        };
        let display = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string();
        if rebecca_core::chill::is_chill(&text) {
            for e in parse_chill(&text).errors {
                out.push(ProblemItem {
                    path: path.clone(),
                    display: display.clone(),
                    line: e.span.line as usize,
                    col: e.span.col as usize,
                    message: e.message,
                    hint: e.hint,
                });
            }
        } else if !text.trim().is_empty() {
            for e in rebecca_core::parse(&text).errors {
                out.push(ProblemItem {
                    path: path.clone(),
                    display: display.clone(),
                    line: e.span.line as usize,
                    col: e.span.col as usize,
                    message: e.message,
                    hint: None,
                });
            }
        }
    }
    out
}

/// The text of the app's files, apart from the one that's open.
pub fn scan_neighbors(root: &Path, active: Option<&Path>) -> Vec<String> {
    app_files(root)
        .iter()
        .filter(|p| !active.is_some_and(|a| same_path(p, a)))
        .filter_map(|p| fs::read_to_string(p).ok())
        .filter(|t| rebecca_core::chill::is_chill(t))
        .collect()
}

/// Scan all chill routes in `app.rebecca` and `app/*.rebecca`.
pub fn scan_routes(root: &Path) -> Vec<RouteItem> {
    let mut out = Vec::new();
    for path in app_files(root) {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        if !rebecca_core::chill::is_chill(&text) {
            continue;
        }
        let display_file = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string();
        let parsed = parse_chill(&text);
        for stmt in parsed.program {
            if let Stmt::Resource(name, span) = &stmt {
                for (method, address) in resource::routes(name) {
                    out.push(RouteItem {
                        method: method.to_uppercase(),
                        path: address,
                        file: path.clone(),
                        display_file: display_file.clone(),
                        line: span.line as usize,
                    });
                }
            }
            if let Stmt::Route(r) = stmt {
                out.push(RouteItem {
                    method: r.method.to_uppercase(),
                    path: r.path,
                    file: path.clone(),
                    display_file: display_file.clone(),
                    line: r.span.line as usize,
                });
            }
        }
    }
    out
}

/// Read database summary lines from `db/*.log` in `root`.
pub fn scan_db_lines(root: &Path) -> Vec<String> {
    let db_dir = root.join("db");
    let log = db_dir.join("app.log");
    let log_path = if log.exists() {
        Some(log)
    } else {
        fs::read_dir(&db_dir).ok().and_then(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .find(|p| p.extension().and_then(|e| e.to_str()) == Some("log"))
        })
    };
    let Some(path) = log_path else {
        return vec!["No database yet (db/app.log is created when the app writes data).".into()];
    };
    match Db::open(&path) {
        Ok(db) => {
            let tables = db.tables();
            if tables.is_empty() {
                return vec![format!("{} — 0 tables", path.display())];
            }
            let mut lines = vec![format!(
                "Database: {}",
                path.strip_prefix(root).unwrap_or(&path).display()
            )];
            for (table, count) in tables {
                lines.push(format!(
                    "  {table:<16} {count} row{}",
                    if count == 1 { "" } else { "s" }
                ));
            }
            lines
        }
        Err(e) => vec![format!("Could not open database: {e}")],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitStatus {
    Modified,
    Added,
    Untracked,
    Deleted,
    Renamed,
    Conflict,
}

impl GitStatus {
    pub fn badge(self) -> char {
        match self {
            GitStatus::Modified => 'M',
            GitStatus::Added => 'A',
            GitStatus::Untracked => '?',
            GitStatus::Deleted => 'D',
            GitStatus::Renamed => 'R',
            GitStatus::Conflict => '!',
        }
    }

    pub fn ansi_fg(self) -> &'static str {
        match self {
            GitStatus::Modified => "\x1b[1;38;2;249;226;175m",
            GitStatus::Added | GitStatus::Untracked => "\x1b[1;38;2;166;227;161m",
            GitStatus::Deleted | GitStatus::Conflict => "\x1b[1;38;2;243;139;168m",
            GitStatus::Renamed => "\x1b[1;38;2;137;220;235m",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitEntry {
    pub path: PathBuf,
    pub rel: String,
    pub staged: Option<GitStatus>,
    pub unstaged: Option<GitStatus>,
}

#[derive(Debug, Clone, Default)]
pub struct GitInfo {
    pub toplevel: Option<PathBuf>,
    pub branch: Option<String>,
    pub files: HashMap<PathBuf, GitStatus>,
    pub dirty_dirs: HashSet<PathBuf>,
    pub entries: Vec<GitEntry>,
}

impl GitInfo {
    pub fn file_status(&self, path: &Path) -> Option<GitStatus> {
        let key = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.files.get(&key).copied()
    }

    pub fn dir_is_dirty(&self, path: &Path) -> bool {
        let key = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.dirty_dirs.contains(&key)
    }

    pub fn staged_entries(&self) -> Vec<&GitEntry> {
        self.entries.iter().filter(|e| e.staged.is_some()).collect()
    }

    pub fn unstaged_entries(&self) -> Vec<&GitEntry> {
        self.entries
            .iter()
            .filter(|e| e.unstaged.is_some())
            .collect()
    }
}

fn char_to_status(c: char) -> Option<GitStatus> {
    match c {
        'M' => Some(GitStatus::Modified),
        'A' => Some(GitStatus::Added),
        'D' => Some(GitStatus::Deleted),
        'R' | 'C' => Some(GitStatus::Renamed),
        'U' => Some(GitStatus::Conflict),
        '?' => Some(GitStatus::Untracked),
        _ => None,
    }
}

/// Inspect git branch and per-file status for the workspace root (no-op if not a git repo).
pub fn scan_git(root: &Path) -> GitInfo {
    let top_out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "--show-toplevel"])
        .output();
    let Ok(top_out) = top_out else {
        return GitInfo::default();
    };
    if !top_out.status.success() {
        return GitInfo::default();
    }
    let toplevel_str = String::from_utf8_lossy(&top_out.stdout).trim().to_string();
    if toplevel_str.is_empty() {
        return GitInfo::default();
    }
    let toplevel = fs::canonicalize(&toplevel_str).unwrap_or_else(|_| PathBuf::from(&toplevel_str));

    let branch = Command::new("git")
        .arg("-C")
        .arg(&toplevel)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| Some("main".to_string()));

    let mut files = HashMap::new();
    let mut dirty_dirs = HashSet::new();
    let mut entries = Vec::new();

    if let Ok(st_out) = Command::new("git")
        .arg("-C")
        .arg(&toplevel)
        .args(["status", "--porcelain=v1", "-uall"])
        .output()
    {
        if st_out.status.success() {
            let text = String::from_utf8_lossy(&st_out.stdout);
            for line in text.lines() {
                if line.len() < 4 {
                    continue;
                }
                let bytes = line.as_bytes();
                let x = bytes[0] as char;
                let y = bytes[1] as char;
                let raw_path = line[3..].trim();
                let rel = raw_path
                    .rsplit_once(" -> ")
                    .map(|(_, new)| new)
                    .unwrap_or(raw_path)
                    .trim_matches('"')
                    .to_string();

                let (staged, unstaged) = if x == '?' && y == '?' {
                    (None, Some(GitStatus::Untracked))
                } else if x == 'U' || y == 'U' || (x == 'A' && y == 'A') || (x == 'D' && y == 'D') {
                    (Some(GitStatus::Conflict), Some(GitStatus::Conflict))
                } else {
                    (char_to_status(x), char_to_status(y))
                };

                let Some(summary) = unstaged.or(staged) else {
                    continue;
                };

                let joined = toplevel.join(&rel);
                let canon = fs::canonicalize(&joined).unwrap_or(joined);
                let mut cur = canon.parent();
                while let Some(dir) = cur {
                    dirty_dirs.insert(dir.to_path_buf());
                    if dir == toplevel {
                        break;
                    }
                    cur = dir.parent();
                }
                files.insert(canon.clone(), summary);
                entries.push(GitEntry {
                    path: canon,
                    rel,
                    staged,
                    unstaged,
                });
            }
        }
    }

    GitInfo {
        toplevel: Some(toplevel),
        branch,
        files,
        dirty_dirs,
        entries,
    }
}

pub fn git_stage(root: &Path, path: &Path) -> Result<(), String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("add")
        .arg("--")
        .arg(path)
        .output()
        .map_err(|e| format!("git add failed: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn git_stage_all(root: &Path) -> Result<(), String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["add", "-A"])
        .output()
        .map_err(|e| format!("git add -A failed: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn git_unstage(root: &Path, path: &Path) -> Result<(), String> {
    // Works on repos with commits; falls back to `git rm --cached` on unborn HEAD
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["reset", "HEAD", "--"])
        .arg(path)
        .output()
        .map_err(|e| format!("git reset failed: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let fallback = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rm", "--cached", "-q", "--"])
        .arg(path)
        .output()
        .map_err(|e| format!("git unstage failed: {e}"))?;
    if fallback.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn git_commit(root: &Path, message: &str) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["commit", "-m", message])
        .output()
        .map_err(|e| format!("git commit failed: {e}"))?;
    if out.status.success() {
        let first = String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("Committed.")
            .trim()
            .to_string();
        Ok(first)
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Err(if err.is_empty() { stdout } else { err })
    }
}

pub fn git_diff_lines(root: &Path, path: &Path, staged: bool) -> Vec<String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(root).arg("diff");
    if staged {
        cmd.arg("--cached");
    }
    cmd.arg("--").arg(path);
    if let Ok(out) = cmd.output() {
        let text = String::from_utf8_lossy(&out.stdout);
        let lines: Vec<String> = text.lines().map(String::from).collect();
        if !lines.is_empty() {
            return lines;
        }
    }
    // Untracked file preview as added lines
    if let Ok(content) = fs::read_to_string(path) {
        let mut lines = vec![format!("+++ {}", path.display())];
        for l in content.lines().take(200) {
            lines.push(format!("+{l}"));
        }
        return lines;
    }
    vec!["No diff available.".to_string()]
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_finder_prefers_filename_and_consecutive_matches() {
        let s1 = fuzzy_score("app", "app.rebecca").unwrap();
        let s2 = fuzzy_score("app", "examples/a_very_long_path_placeholder.txt").unwrap();
        assert!(s1 > s2);
        assert!(fuzzy_score("zzz", "app.rebecca").is_none());
    }

    #[test]
    fn file_tree_walks_expands_and_scans_routes_and_problems() {
        let dir = std::env::temp_dir().join("rebecca_ide_workspace_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("app")).unwrap();
        fs::write(
            dir.join("app.rebecca"),
            "#define CHILL\nget \"/\" { page(\"Hi\") { text(\"ok\") } }\n",
        )
        .unwrap();
        fs::write(dir.join("app/broken.rebecca"), "#define CHILL\n$x = \n").unwrap();

        let tree = FileTree::new(dir.clone());
        assert!(tree.entries.iter().any(|e| e.name == "app" && e.is_dir));
        assert!(tree.entries.iter().any(|e| e.name == "app.rebecca"));
        assert!(tree.entries.iter().any(|e| e.name == "broken.rebecca"));

        let routes = scan_routes(&dir);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].method, "GET");
        assert_eq!(routes[0].path, "/");

        let problems = scan_problems(&dir, None, "");
        assert_eq!(problems.len(), 1);
        assert!(problems[0].display.ends_with("broken.rebecca"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn git_scanner_detects_branch_modified_staged_untracked_and_dirty_dirs() {
        let dir = std::env::temp_dir().join("rebecca_ide_git_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();

        let run = |args: &[&str]| {
            let st = Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(args)
                .status()
                .expect("git installed");
            assert!(st.success(), "git {args:?} failed");
        };

        run(&["init", "-q"]);
        run(&["config", "user.email", "test@rebecca.dev"]);
        run(&["config", "user.name", "Rebecca"]);

        let tracked = dir.join("sub/app.rebecca");
        fs::write(&tracked, "#define CHILL\n$x = 1\n").unwrap();
        run(&["add", "."]);
        run(&["commit", "-q", "-m", "init"]);

        // Modify tracked file, add staged file, create untracked file
        fs::write(&tracked, "#define CHILL\n$x = 2\n").unwrap();
        let staged = dir.join("added.rebecca");
        fs::write(&staged, "#define CHILL\n").unwrap();
        run(&["add", "added.rebecca"]);
        let untracked = dir.join("new.rebecca");
        fs::write(&untracked, "#define CHILL\n").unwrap();

        let info = scan_git(&dir);
        assert!(info.branch.is_some());
        assert_eq!(info.file_status(&tracked), Some(GitStatus::Modified));
        assert_eq!(info.file_status(&staged), Some(GitStatus::Added));
        assert_eq!(info.file_status(&untracked), Some(GitStatus::Untracked));
        assert!(info.dir_is_dirty(&dir.join("sub")));
        assert_eq!(info.staged_entries().len(), 1);
        assert_eq!(info.unstaged_entries().len(), 2);

        // Stage modified file, check diff, unstage, and commit staged file
        git_stage(&dir, &tracked).unwrap();
        let diff = git_diff_lines(&dir, &tracked, true);
        assert!(diff.iter().any(|l| l.starts_with("+$x = 2")));
        git_unstage(&dir, &tracked).unwrap();
        let info2 = scan_git(&dir);
        assert_eq!(info2.staged_entries().len(), 1);
        git_commit(&dir, "add staged file").unwrap();
        let info3 = scan_git(&dir);
        assert_eq!(info3.staged_entries().len(), 0);

        let _ = fs::remove_dir_all(&dir);
    }
}
