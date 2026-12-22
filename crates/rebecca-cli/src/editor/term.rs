//! Raw terminal mode and key decoding, using `stty` and ANSI escapes (no dependencies).

use std::io::{self, Read, Write};
use std::process::{Command, Stdio};

pub struct RawMode {
    saved: String,
}

fn stty(args: &[&str]) -> Option<String> {
    let tty = std::fs::File::open("/dev/tty").ok()?;
    let out = Command::new("stty")
        .args(args)
        .stdin(Stdio::from(tty))
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

impl RawMode {
    pub fn enter() -> Option<RawMode> {
        let saved = stty(&["-g"])?;
        // min 0 time 1: reads return after 100ms with nothing, so the editor can poll for output.
        stty(&["raw", "-echo", "-icanon", "min", "0", "time", "1"])?;
        let mut out = io::stdout();
        let _ = out.write_all(b"\x1b[?1049h\x1b[?25l\x1b[H\x1b[2J");
        let _ = out.flush();
        Some(RawMode { saved })
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        let mut out = io::stdout();
        let _ = out.write_all(b"\x1b[0m\x1b[2J\x1b[H\x1b[?25h\x1b[?1049l\x1b[0 q");
        let _ = out.flush();
        let _ = stty(&[&self.saved]);
    }
}

pub fn size() -> (usize, usize) {
    stty(&["size"])
        .and_then(|s| {
            let mut it = s.split_whitespace().filter_map(|n| n.parse().ok());
            Some((it.next()?, it.next()?))
        })
        .map(|(rows, cols): (usize, usize)| (rows.max(5), cols.max(20)))
        .unwrap_or((24, 80))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Ctrl(char),
    Enter,
    Esc,
    Backspace,
    Delete,
    Tab,
    BackTab,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    F(u8),
}

pub struct Input {
    pending: Vec<u8>,
}

impl Input {
    pub fn new() -> Self {
        Input {
            pending: Vec::new(),
        }
    }

    fn fill(&mut self) {
        let mut buf = [0u8; 256];
        if let Ok(n) = io::stdin().read(&mut buf) {
            self.pending.extend_from_slice(&buf[..n]);
        }
    }

    /// The next key, or `None` after ~100ms with no input.
    pub fn next(&mut self) -> Option<Key> {
        if self.pending.is_empty() {
            self.fill();
        }
        if self.pending.is_empty() {
            return None;
        }
        let b = self.pending[0];
        if b == 0x1b {
            if self.pending.len() == 1 {
                self.fill();
            }
            if self.pending.len() == 1 {
                self.pending.clear();
                return Some(Key::Esc);
            }
            return Some(self.escape());
        }
        // UTF-8: collect the whole character.
        let len = match b {
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf7 => 4,
            _ => 1,
        };
        while self.pending.len() < len {
            let before = self.pending.len();
            self.fill();
            if self.pending.len() == before {
                break;
            }
        }
        let take = len.min(self.pending.len());
        let bytes: Vec<u8> = self.pending.drain(..take).collect();
        Some(match bytes[0] {
            b'\r' | b'\n' => Key::Enter,
            b'\t' => Key::Tab,
            0x7f | 0x08 => Key::Backspace,
            c @ 1..=26 => Key::Ctrl((b'a' + c - 1) as char),
            _ => Key::Char(
                String::from_utf8_lossy(&bytes)
                    .chars()
                    .next()
                    .unwrap_or('?'),
            ),
        })
    }

    fn escape(&mut self) -> Key {
        // ESC [ ... final, or ESC O x
        let seq_end = self
            .pending
            .iter()
            .skip(2)
            .position(|c| (0x40..=0x7e).contains(c))
            .map(|p| p + 3);
        let key = match (self.pending.get(1), seq_end) {
            (Some(b'['), Some(end)) => {
                let body: Vec<u8> = self.pending[2..end].to_vec();
                self.pending.drain(..end);
                match body.as_slice() {
                    b"A" => Key::Up,
                    b"B" => Key::Down,
                    b"C" => Key::Right,
                    b"D" => Key::Left,
                    b"H" | b"1~" | b"7~" => Key::Home,
                    b"F" | b"4~" | b"8~" => Key::End,
                    b"3~" => Key::Delete,
                    b"5~" => Key::PageUp,
                    b"6~" => Key::PageDown,
                    b"Z" => Key::BackTab,
                    b"15~" => Key::F(5),
                    _ => Key::Esc,
                }
            }
            (Some(b'O'), _) if self.pending.len() >= 3 => {
                let k = match self.pending[2] {
                    b'H' => Key::Home,
                    b'F' => Key::End,
                    b'P' => Key::F(1),
                    _ => Key::Esc,
                };
                self.pending.drain(..3);
                k
            }
            _ => {
                // Alt+key or a lone ESC followed by typing: treat as ESC and keep the rest.
                self.pending.remove(0);
                Key::Esc
            }
        };
        key
    }
}
