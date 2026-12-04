use crate::source::{SourceFile, Span};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paragraph {
    lines: Vec<Span>,
}

impl Paragraph {
    pub fn lines(&self) -> &[Span] {
        &self.lines
    }

    pub fn span(&self) -> Span {
        lines_span(&self.lines)
    }
}

pub fn lines_span(lines: &[Span]) -> Span {
    Span::new(lines[0].start, lines[lines.len() - 1].end)
}

pub fn split_paragraphs(source: &SourceFile) -> Vec<Paragraph> {
    let mut paragraphs = Vec::new();
    let mut current: Vec<Span> = Vec::new();
    for line in source.lines() {
        if line.is_empty() {
            if !current.is_empty() {
                paragraphs.push(Paragraph {
                    lines: std::mem::take(&mut current),
                });
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        paragraphs.push(Paragraph { lines: current });
    }
    paragraphs
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn make(text: &str) -> SourceFile {
        SourceFile::new(PathBuf::from("test.fountain"), text.to_owned())
    }

    fn paragraph_texts(text: &str) -> Vec<String> {
        let source = make(text);
        split_paragraphs(&source)
            .iter()
            .map(|paragraph| {
                let lines: Vec<&str> = paragraph
                    .lines()
                    .iter()
                    .map(|&line| source.slice(line))
                    .collect();
                lines.join("\n")
            })
            .collect()
    }

    #[test]
    fn empty_and_blank_only_sources_have_no_paragraphs() {
        assert!(paragraph_texts("").is_empty());
        assert!(paragraph_texts("\n\n\r\n").is_empty());
    }

    #[test]
    fn single_paragraph_without_final_newline() {
        assert_eq!(paragraph_texts("a\nb"), ["a\nb"]);
    }

    #[test]
    fn blank_lines_separate_paragraphs() {
        assert_eq!(paragraph_texts("a\n\nb\n"), ["a", "b"]);
    }

    #[test]
    fn multiple_blank_lines_and_crlf() {
        assert_eq!(paragraph_texts("a\r\n\r\n\r\nb\r\n"), ["a", "b"]);
    }

    #[test]
    fn whitespace_only_line_is_not_blank() {
        assert_eq!(paragraph_texts("a\n  \nb\n"), ["a\n  \nb"]);
    }

    #[test]
    fn lone_carriage_return_does_not_split() {
        assert_eq!(paragraph_texts("a\rb\n"), ["a\rb"]);
    }

    #[test]
    fn span_runs_from_first_line_to_last_without_final_terminator() {
        let source = make("x\n\nab\r\ncd\n");
        let paragraphs = split_paragraphs(&source);
        assert_eq!(paragraphs.len(), 2);
        assert_eq!(source.slice(paragraphs[1].span()), "ab\r\ncd");
        assert_eq!(paragraphs[1].lines().len(), 2);
    }
}
