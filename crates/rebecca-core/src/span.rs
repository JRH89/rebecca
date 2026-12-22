/// Source span using 0-indexed lines and UTF-8 byte columns (compatible with LSP).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: u32,
    pub col: u32,
    pub len: u32,
}

impl Span {
    pub fn new(line: u32, col: u32, len: u32) -> Self {
        Self {
            line,
            col,
            len: len.max(1),
        }
    }

    pub fn line_one_based(&self) -> u32 {
        self.line + 1
    }

    pub fn col_one_based(&self) -> u32 {
        self.col + 1
    }
}
