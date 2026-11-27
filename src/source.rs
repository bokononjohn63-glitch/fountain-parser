

use std::path::PathBuf;


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start:  usize,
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
}


impl SourceFile {
    pub fn new(path: PathBuf, text: String) -> Self {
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
        }
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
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

    
}

