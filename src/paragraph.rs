use crate::boneyard::{is_boneyard_only, logical_lines};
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

/// A paragraph, or a line that holds only boneyards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chunk {
    Paragraph(Paragraph),
    Boneyard(Span),
}

pub fn lines_span(lines: &[Span]) -> Span {
    Span::new(lines[0].start, lines[lines.len() - 1].end)
}

/// Splits the source at blank lines.
///
/// A boneyard that spans lines makes them one line. A line that holds only
/// boneyards counts as blank and is returned as its own chunk.
pub fn split_chunks(source: &SourceFile) -> Vec<Chunk> {
    let text = source.text();
    let mut chunks = Vec::new();
    let mut current: Vec<Span> = Vec::new();
    for line in logical_lines(source) {
        if line.is_empty() {
            flush(&mut current, &mut chunks);
        } else if is_boneyard_only(text, line) {
            flush(&mut current, &mut chunks);
            chunks.push(Chunk::Boneyard(line));
        } else {
            current.push(line);
        }
    }
    flush(&mut current, &mut chunks);
    chunks
}

/// The paragraphs of `split_chunks`, without the boneyard-only lines.
pub fn split_paragraphs(source: &SourceFile) -> Vec<Paragraph> {
    split_chunks(source)
        .into_iter()
        .filter_map(|chunk| match chunk {
            Chunk::Paragraph(paragraph) => Some(paragraph),
            Chunk::Boneyard(_) => None,
        })
        .collect()
}

fn flush(current: &mut Vec<Span>, chunks: &mut Vec<Chunk>) {
    if !current.is_empty() {
        chunks.push(Chunk::Paragraph(Paragraph {
            lines: std::mem::take(current),
        }));
    }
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

    /// `P:` paragraphs with lines joined by `|`, and `B:` boneyard lines.
    fn chunk_texts(text: &str) -> Vec<String> {
        let source = make(text);
        split_chunks(&source)
            .iter()
            .map(|chunk| match chunk {
                Chunk::Paragraph(paragraph) => {
                    let lines: Vec<&str> = paragraph
                        .lines()
                        .iter()
                        .map(|&line| source.slice(line))
                        .collect();
                    format!("P:{}", lines.join("|"))
                }
                Chunk::Boneyard(span) => format!("B:{}", source.slice(*span)),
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

    #[test]
    fn whole_line_boneyard_acts_as_a_blank_line() {
        assert_eq!(chunk_texts("a\n/* x */\nb\n"), ["P:a", "B:/* x */", "P:b"]);
    }

    #[test]
    fn boneyard_spanning_blank_lines_is_one_chunk() {
        assert_eq!(
            chunk_texts("a\n\n/* x\n\ny */\n\nb"),
            ["P:a", "B:/* x\n\ny */", "P:b"]
        );
    }

    #[test]
    fn mid_line_boneyard_does_not_split_a_paragraph() {
        assert_eq!(chunk_texts("a /* x */\nb\n"), ["P:a /* x */|b"]);
        assert_eq!(
            chunk_texts("a /* x\n\ny */ b\nc\n"),
            ["P:a /* x\n\ny */ b|c"]
        );
    }

    #[test]
    fn boneyard_with_surrounding_whitespace_is_not_blank() {
        assert_eq!(chunk_texts("a\n  /* x */\nb\n"), ["P:a|  /* x */|b"]);
    }

    #[test]
    fn unterminated_boneyard_splits_like_plain_text() {
        assert_eq!(chunk_texts("a /* x\n\nb\n"), ["P:a /* x", "P:b"]);
    }

    #[test]
    fn boneyard_only_source_has_no_paragraphs() {
        assert!(paragraph_texts("/* x */\n").is_empty());
        assert_eq!(chunk_texts("/* x */\n"), ["B:/* x */"]);
    }
}
