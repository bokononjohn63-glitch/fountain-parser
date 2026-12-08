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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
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
        let bytes = self.text.as_bytes();
        self.line_starts
            .iter()
            .enumerate()
            .filter(move |&(_, &start)| start < len)
            .map(move |(index, &start)| {
                let next = self.line_starts.get(index + 1).copied().unwrap_or(len);
                let mut end = next;
                if end > start && bytes[end - 1] == b'\n' {
                    end -= 1;
                    if end > start && bytes[end - 1] == b'\r' {
                        end -= 1;
                    }
                }
                Span::new(start, end)
            })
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
