use std::path::{Path, PathBuf};

/// The UTF-8 byte-order mark.
const BOM: char = '\u{feff}';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        debug_assert!(start <= end, "span start {start} exceeds end {end}");
        Span { start, end }
    }

    pub fn is_empty(self) -> bool {
        self.start == self.end
    }
}

/// A 1-based line and column. Columns count Unicode characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

/// The unit that a column counts, as editor protocols define it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ColumnUnit {
    /// UTF-8 bytes.
    Utf8,
    /// UTF-16 code units. The language server protocol requires this one.
    Utf16,
    /// Unicode scalar values.
    Utf32,
}

impl ColumnUnit {
    fn width(self, ch: char) -> usize {
        match self {
            ColumnUnit::Utf8 => ch.len_utf8(),
            ColumnUnit::Utf16 => ch.len_utf16(),
            ColumnUnit::Utf32 => 1,
        }
    }
}

/// A 0-based line and column. The caller chooses the unit of the column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineColumn {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone)]
pub struct SourceFile {
    path: PathBuf,
    text: String,
    line_starts: Vec<usize>,
    bom: bool,
}

impl SourceFile {
    /// Creates a source from `text`. A leading UTF-8 byte-order mark is
    /// removed: every offset counts from the text after it, and `has_bom`
    /// reports that it was there.
    pub fn new(path: PathBuf, mut text: String) -> Self {
        let bom = text.starts_with(BOM);
        if bom {
            text.drain(..BOM.len_utf8());
        }
        let mut line_starts = vec![0];
        for (index, byte) in text.bytes().enumerate() {
            if byte == b'\n' {
                line_starts.push(index + 1);
            }
        }
        SourceFile {
            path,
            text,
            line_starts,
            bom,
        }
    }

    /// Creates a source that has no path, such as an editor buffer.
    /// A leading byte-order mark is removed, as in `new`.
    pub fn from_text(text: impl Into<String>) -> Self {
        SourceFile::new(PathBuf::new(), text.into())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the original text started with a byte-order mark.
    pub fn has_bom(&self) -> bool {
        self.bom
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn line_count(&self) -> usize {
        self.lines().count()
    }

    pub fn slice(&self, span: Span) -> &str {
        &self.text[span.start..span.end]
    }

    pub fn lines(&self) -> impl Iterator<Item = Span> + '_ {
        let len = self.text.len();
        self.line_starts
            .iter()
            .enumerate()
            .filter(move |&(_, &start)| start < len)
            .map(move |(index, &start)| Span::new(start, self.line_content_end(index)))
    }

    /// The end of line `index`, before its terminator.
    fn line_content_end(&self, index: usize) -> usize {
        let bytes = self.text.as_bytes();
        let start = self.line_starts[index];
        let mut end = self
            .line_starts
            .get(index + 1)
            .copied()
            .unwrap_or(bytes.len());
        if end > start && bytes[end - 1] == b'\n' {
            end -= 1;
            if end > start && bytes[end - 1] == b'\r' {
                end -= 1;
            }
        }
        end
    }

    pub fn position(&self, offset: usize) -> Position {
        let line_index = self.line_starts.partition_point(|&start| start <= offset) - 1;
        let line_start = self.line_starts[line_index];
        let column = self.text[line_start..offset].chars().count() + 1;
        Position {
            line: line_index + 1,
            column,
        }
    }

    /// The 0-based line and column of `offset`, with the column counted in
    /// `unit`.
    ///
    /// # Panics
    ///
    /// Panics if `offset` is past the end of the text or not on a character
    /// boundary. Offsets from spans never are.
    pub fn line_column(&self, offset: usize, unit: ColumnUnit) -> LineColumn {
        let line = self.line_starts.partition_point(|&start| start <= offset) - 1;
        let column = self.text[self.line_starts[line]..offset]
            .chars()
            .map(|ch| unit.width(ch))
            .sum();
        LineColumn { line, column }
    }

    /// The byte offset of a 0-based line and column, with the column counted
    /// in `unit`.
    ///
    /// A column past the end of the line gives the end of the line, before
    /// its terminator. Returns `None` if the line does not exist or the
    /// column lies inside a character.
    pub fn offset_at(&self, position: LineColumn, unit: ColumnUnit) -> Option<usize> {
        let start = *self.line_starts.get(position.line)?;
        let end = self.line_content_end(position.line);
        let mut column = 0;
        for (index, ch) in self.text[start..end].char_indices() {
            if column == position.column {
                return Some(start + index);
            }
            column += unit.width(ch);
            if column > position.column {
                return None;
            }
        }
        Some(end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(text: &str) -> SourceFile {
        SourceFile::new(PathBuf::from("test.fountain"), text.to_owned())
    }

    fn line_texts(text: &str) -> Vec<String> {
        let source = make(text);
        source
            .lines()
            .map(|span| source.slice(span).to_owned())
            .collect()
    }

    #[test]
    fn lines_handle_lf_crlf_and_missing_final_newline() {
        assert_eq!(line_texts("a\r\nb\nc"), ["a", "b", "c"]);
    }

    #[test]
    fn lone_carriage_return_is_content() {
        assert_eq!(line_texts("a\rb\n"), ["a\rb"]);
        assert_eq!(line_texts("a\r"), ["a\r"]);
    }

    #[test]
    fn final_newline_does_not_add_a_line() {
        assert_eq!(make("").line_count(), 0);
        assert_eq!(make("a").line_count(), 1);
        assert_eq!(make("a\n").line_count(), 1);
        assert_eq!(make("a\n\n").line_count(), 2);
        assert_eq!(make("\n").line_count(), 1);
    }

    #[test]
    fn only_terminators_lie_between_lines() {
        let source = make("a\r\n\nb\r\nc\n");
        let spans: Vec<Span> = source.lines().collect();
        assert_eq!(spans.len(), 4);
        for pair in spans.windows(2) {
            let gap = source.slice(Span::new(pair[0].end, pair[1].start));
            assert!(gap == "\n" || gap == "\r\n", "unexpected gap {gap:?}");
        }
    }

    #[test]
    fn position_counts_scalar_values_not_bytes() {
        let source = make("aé\nb");
        assert_eq!(source.position(3), Position { line: 1, column: 3 });
        assert_eq!(source.position(4), Position { line: 2, column: 1 });
    }

    #[test]
    fn position_treats_crlf_as_one_terminator() {
        let source = make("ab\r\ncd");
        assert_eq!(source.position(2), Position { line: 1, column: 3 });
        assert_eq!(source.position(4), Position { line: 2, column: 1 });
        assert_eq!(source.position(6), Position { line: 2, column: 3 });
    }

    #[test]
    fn position_after_final_newline_starts_a_new_line() {
        assert_eq!(make("a\n").position(2), Position { line: 2, column: 1 });
    }
}
