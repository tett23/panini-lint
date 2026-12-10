use alloc::vec::Vec;

/// UTF-8 byte half-open interval `[start, end)` in the original document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ByteRange {
    pub start: u32,
    pub end: u32,
}

impl ByteRange {
    pub const fn new(start: u32, end: u32) -> Self {
        Self { start, end }
    }

    pub const fn len(self) -> u32 {
        self.end.saturating_sub(self.start)
    }

    pub const fn is_empty(self) -> bool {
        self.start >= self.end
    }

    pub const fn overlaps(self, other: Self) -> bool {
        self.start < other.end && other.start < self.end
    }
}

/// 1-based line and column computed lazily from UTF-8 byte offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct LineCol {
    pub line: u32,
    pub col_utf8_chars: u32,
    pub col_utf16_units: u32,
}

/// Precomputed line start byte offsets for lazy line/column translation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineIndex {
    line_starts: Vec<u32>,
}

impl LineIndex {
    pub fn new(text: &str) -> Self {
        let mut line_starts = Vec::with_capacity(64);
        line_starts.push(0);
        for (idx, b) in text.as_bytes().iter().enumerate() {
            if *b == b'\n' {
                line_starts.push((idx + 1) as u32);
            }
        }
        Self { line_starts }
    }

    /// Translate a UTF-8 byte offset to 1-based line and char/UTF-16 columns lazily.
    pub fn line_col(&self, text: &str, offset: u32) -> LineCol {
        let clamped = (offset as usize).min(text.len());
        let line_idx = match self.line_starts.binary_search(&(clamped as u32)) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let line_start = self.line_starts[line_idx] as usize;
        let prefix = &text[line_start..clamped];
        let mut chars = 1u32;
        let mut utf16 = 1u32;
        for ch in prefix.chars() {
            chars += 1;
            utf16 += ch.len_utf16() as u32;
        }
        LineCol {
            line: (line_idx + 1) as u32,
            col_utf8_chars: chars,
            col_utf16_units: utf16,
        }
    }
}
