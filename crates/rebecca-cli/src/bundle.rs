//! `rebecca build`: a whole app as one program. It's a copy of `rebecca` with the app's files
//! after it, and it starts the app instead of reading commands.
//!
//! The end of the program looks like this, with every length in little-endian order:
//!
//! ```text
//! path length (4 bytes), path, file length (8 bytes), file    for every file
//! length of all of that (8 bytes), MARK
//! ```

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use rebecca_core::chill::web::{app_files, load_sources, run_tests};

use crate::chill_cmd::{fail, paint, start, with_room, Serve};

const MARK: &[u8; 16] = b"\0REBECCA-APP-01\n";
/// The list of files an app unpacked, so the next version can clear away what it dropped.
const LIST: &str = ".packed";

/// Files by their path in the app folder, with `/` between the parts.
type Files = BTreeMap<String, Vec<u8>>;

/// `rebecca build [app] [name]`
pub fn build(rest: &[String]) -> ExitCode {
    if cfg!(target_os = "macos") {
        return fail(
            "`rebecca build` doesn't work on a Mac yet. Copy the app's folder instead, and start it with `rebecca serve --prod`.",
        );
    }
    let root = PathBuf::from(rest.first().map_or(".", String::as_str));
    let name = match rest.get(1).cloned().or_else(|| app_name(&root)) {
        Some(name) if !name.contains(['/', '\\']) => name,
        _ => return fail("Name the program: rebecca build . my-app"),
    };
    let files = match collect(&root) {
        Ok(files) => files,
        Err(e) => return fail(e),
    };
    let tested = root.clone();
    match with_room(move || run_tests(&tested, "")) {
        Err(e) => {
            eprintln!("{e}");
            return fail("The app doesn't start, so it wasn't built. Fix the problem above first.");
        }
        Ok(results) => {
            let failed = results.iter().filter(|r| r.error.is_some()).count();
            if failed > 0 {
                return fail(format!(
                    "{failed} of {} tests failed, so it wasn't built. `rebecca test` shows why.",
                    results.len()
                ));
            }
            if !results.is_empty() {
                eprintln!("  {} {} tests pass", paint("32", "✓"), results.len());
            }
        }
    }
    let folder = if root.is_dir() {
        root.join("build")
    } else {
        root.with_file_name("build")
    };
    let program = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    match write_program(&program, &files) {
        Ok(size) => {
            eprintln!(
                "  {} {}  {}\n",
                paint("32", "✓"),
                program.display(),
                paint(
                    "2",
                    &format!(
                        "{} file{}, {:.1} MB",
                        files.len(),
                        if files.len() == 1 { "" } else { "s" },
                        size as f64 / 1e6
                    )
                )
            );
            eprintln!(
                "  That's the whole app. Copy it to a server, and start it there:\n\n    ./{name} --public\n\n  \
                 It keeps its data in {name}-data, next to it. It runs on computers like this one ({}, {}).\n",
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            ExitCode::SUCCESS
        }
        Err(e) => fail(format!("Couldn't write {}: {e}", program.display())),
    }
}

/// The app folder's name, or the file's.
fn app_name(root: &Path) -> Option<String> {
    let full = fs::canonicalize(root).ok()?;
    Some(full.file_stem()?.to_str()?.replace(' ', "-"))
}

/// Everything an app needs to run: its code, what it imports, and what's in `public`. Uploads and
/// the database belong to the place it runs, so they stay out.
fn collect(root: &Path) -> Result<Files, String> {
    let paths = app_files(root);
    if paths.is_empty() {
        return Err(format!(
            "There are no .rebecca files in {}.",
            root.display()
        ));
    }
    let base = if root.is_file() {
        root.parent().unwrap_or(root)
    } else {
        root
    };
    let mut files = Files::new();
    let sources = match load_sources(&paths, base) {
        Ok(sources) => sources,
        // The tests report these better, with the line they're on.
        Err(_) => return Ok(files),
    };
    for source in sources {
        // An app that's one file becomes a folder with that file in it.
        let path = if root.is_file() && !source.imported {
            "app.rebecca".to_string()
        } else {
            inside(&source.path, base).ok_or_else(|| {
                format!(
                    "{} is outside of the app's folder. Move it in, so it can be packed too.",
                    source.path.display()
                )
            })?
        };
        files.insert(path, source.text.into_bytes());
    }
    add_folder(&base.join("public"), "public", &mut files).map_err(|e| format!("public: {e}"))?;
    Ok(files)
}

/// The path of a file in a folder, or `None` if it's somewhere else.
fn inside(path: &Path, folder: &Path) -> Option<String> {
    let (path, folder) = (fs::canonicalize(path).ok()?, fs::canonicalize(folder).ok()?);
    let parts: Option<Vec<&str>> = path
        .strip_prefix(folder)
        .ok()?
        .components()
        .map(|c| c.as_os_str().to_str())
        .collect();
    Some(parts?.join("/"))
}

fn add_folder(folder: &Path, name: &str, files: &mut Files) -> io::Result<()> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry?;
        let file = entry.file_name();
        let Some(file) = file.to_str().filter(|f| !f.starts_with('.')) else {
            continue;
        };
        let path = format!("{name}/{file}");
        if entry.file_type()?.is_dir() {
            if path != "public/uploads" {
                add_folder(&entry.path(), &path, files)?;
            }
        } else if entry.path().is_file() {
            files.insert(path, fs::read(entry.path())?);
        }
    }
    Ok(())
}

fn write_program(program: &Path, files: &Files) -> io::Result<u64> {
    if let Some(folder) = program.parent() {
        fs::create_dir_all(folder)?;
    }
    // Written next to the old one and then swapped in, since that may be running.
    let fresh = program.with_extension("new");
    fs::copy(std::env::current_exe()?, &fresh)?;
    let mut out = File::options().append(true).open(&fresh)?;
    out.write_all(&pack(files))?;
    let size = out.metadata()?.len();
    drop(out);
    fs::rename(&fresh, program)?;
    Ok(size)
}

fn pack(files: &Files) -> Vec<u8> {
    let mut out = Vec::new();
    for (path, data) in files {
        out.extend((path.len() as u32).to_le_bytes());
        out.extend(path.as_bytes());
        out.extend((data.len() as u64).to_le_bytes());
        out.extend(data);
    }
    let length = out.len() as u64;
    out.extend(length.to_le_bytes());
    out.extend(MARK);
    out
}

/// The files at the end of a program, or `None` if there aren't any.
fn unpack(program: &mut (impl Read + Seek)) -> Option<Files> {
    let size = program.seek(SeekFrom::End(0)).ok()?;
    let end = 8 + MARK.len() as u64;
    program.seek(SeekFrom::Start(size.checked_sub(end)?)).ok()?;
    let mut length = [0; 8];
    let mut mark = [0; 16];
    program.read_exact(&mut length).ok()?;
    program.read_exact(&mut mark).ok()?;
    if &mark != MARK {
        return None;
    }
    let length = u64::from_le_bytes(length);
    program
        .seek(SeekFrom::Start(size.checked_sub(end + length)?))
        .ok()?;
    let mut all = vec![0; usize::try_from(length).ok()?];
    program.read_exact(&mut all).ok()?;

    let mut rest = all.as_slice();
    let mut take = |n: usize| -> Option<&[u8]> {
        let (now, later) = rest.split_at_checked(n)?;
        rest = later;
        Some(now)
    };
    let mut files = Files::new();
    while let Some(length) = take(4) {
        let length = u32::from_le_bytes(length.try_into().ok()?) as usize;
        let path = String::from_utf8(take(length)?.to_vec()).ok()?;
        let length = u64::from_le_bytes(take(8)?.try_into().ok()?);
        files.insert(path, take(usize::try_from(length).ok()?)?.to_vec());
    }
    Some(files)
}

/// Whether a path stays inside the folder it's used in.
fn stays_inside(path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

/// Put the app's files into its data folder, and take away the ones an older version left there.
/// Anything else in the folder, like the database, is left alone.
fn lay_out(files: &Files, folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let list = folder.join(LIST);
    let before = fs::read_to_string(&list).unwrap_or_default();
    for old in before.lines().filter(|p| stays_inside(p)) {
        if !files.contains_key(old) {
            let _ = fs::remove_file(folder.join(old));
        }
    }
    // Written first, so files are never left behind without being on the list.
    let names: Vec<&str> = files.keys().map(String::as_str).collect();
    fs::write(&list, names.join("\n"))?;
    for (path, data) in files.iter().filter(|(p, _)| stays_inside(p)) {
        let path = folder.join(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        if fs::read(&path).ok().as_ref() != Some(data) {
            fs::write(&path, data)?;
        }
    }
    Ok(())
}

/// Start the app this program was built from. `None` for the ordinary `rebecca`.
pub fn run_packed(args: &[String]) -> Option<ExitCode> {
    let program = std::env::current_exe().ok()?;
    let files = unpack(&mut File::open(&program).ok()?)?;
    let name = program.file_stem()?.to_str()?.to_string();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "{name}, made with Rebecca\n\n  \
             --public       let other computers open it, not only this one\n  \
             --port 8080    use this port (or set PORT)\n\n\
             Its data is in {name}-data, next to it."
        );
        return Some(ExitCode::SUCCESS);
    }
    let mut options = match Serve::parse(args) {
        Ok(options) => options,
        Err(e) => return Some(fail(e)),
    };
    let folder = program.with_file_name(format!("{name}-data"));
    if let Err(e) = lay_out(&files, &folder) {
        return Some(fail(format!("Couldn't write to {}: {e}", folder.display())));
    }
    options.target = folder;
    options.dev = false;
    Some(start(&options))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn files(list: &[(&str, &str)]) -> Files {
        list.iter()
            .map(|(p, d)| (p.to_string(), d.as_bytes().to_vec()))
            .collect()
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rebecca-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_program_carries_its_files() {
        let app = files(&[("app.rebecca", "#define CHILL"), ("public/a b.txt", "")]);
        let mut program = b"\x7fELF the program itself".to_vec();
        assert_eq!(unpack(&mut Cursor::new(&program)), None);
        assert_eq!(unpack(&mut Cursor::new(b"")), None);
        program.extend(pack(&app));
        assert_eq!(unpack(&mut Cursor::new(&program)), Some(app));
        // A damaged one is noticed instead of half used.
        program.truncate(program.len() - 30);
        program.extend(MARK);
        assert_eq!(unpack(&mut Cursor::new(&program)), None);
    }

    #[test]
    fn a_new_version_replaces_the_files_and_keeps_the_data() {
        let dir = folder("layout");
        lay_out(
            &files(&[("app.rebecca", "1"), ("app/old.rebecca", "x")]),
            &dir,
        )
        .unwrap();
        fs::create_dir_all(dir.join("db")).unwrap();
        fs::write(dir.join("db/app.log"), "precious").unwrap();
        let next = files(&[("app.rebecca", "2"), ("../outside.txt", "no")]);
        lay_out(&next, &dir).unwrap();
        assert_eq!(fs::read_to_string(dir.join("app.rebecca")).unwrap(), "2");
        assert!(!dir.join("app/old.rebecca").exists());
        assert!(!dir.with_file_name("outside.txt").exists());
        let data = fs::read_to_string(dir.join("db/app.log")).unwrap();
        assert_eq!(data, "precious");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_what_the_app_needs_is_packed() {
        let dir = folder("collect");
        for sub in ["app", "db", "parts", "public/uploads", "public/css"] {
            fs::create_dir_all(dir.join(sub)).unwrap();
        }
        for (path, text) in [
            ("app.rebecca", "#define CHILL\nimport \"parts/x.rebecca\"\n"),
            ("app/more.rebecca", "#define CHILL\n"),
            ("parts/x.rebecca", "#define CHILL\n$x = 1\n"),
            ("db/app.log", "private"),
            ("notes.txt", "private"),
            ("public/logo.svg", "<svg/>"),
            ("public/.keep", ""),
            ("public/uploads/cat.png", "someone's"),
        ] {
            fs::write(dir.join(path), text).unwrap();
        }
        let packed = collect(&dir).unwrap();
        assert_eq!(
            packed.keys().collect::<Vec<_>>(),
            [
                "app.rebecca",
                "app/more.rebecca",
                "parts/x.rebecca",
                "public/logo.svg"
            ]
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
