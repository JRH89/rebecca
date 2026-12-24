//! Chill mode. A file whose first line is `#define CHILL` skips the enterprise ceremony and gets a
//! clean, fast language with a built-in web framework, database and login.

pub mod assist;
pub mod ast;
pub mod chart;
pub mod crypto;
pub mod db;
pub mod docs;
pub mod interp;
pub mod lexer;
pub mod looks;
pub mod markdown;
pub mod parser;
pub mod resource;
pub mod style;
pub mod testing;
pub mod ui;
pub mod value;
pub mod web;

/// True when the first non-blank line is `#define CHILL`.
pub fn is_chill(source: &str) -> bool {
    source
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .is_some_and(|l| {
            let mut words = l.split_whitespace();
            words.next() == Some("#define")
                && words.next() == Some("CHILL")
                && words.next().is_none()
        })
}
