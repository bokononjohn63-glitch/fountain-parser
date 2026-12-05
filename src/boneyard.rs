//! Boneyard (`/* ... */`) detection.
//!
//! A boneyard may span lines and blank lines. An opener with no closer is
//! literal text and is reported by `unterminated`.

use crate::diagnostics::{Diagnostic, DiagnosticKind, Severity};
use crate::source::{SourceFile, Span};

const OPEN: &str = "/*";
const CLOSE: &str = "*/";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Found {
    /// `/*` through `*/`, markers included.
    Closed(Span),
    /// A `/*` with no `*/` after it. The span is the marker only.
    Open(Span),
}

/// Finds the first `/*` that starts in `from..limit`.
///
/// The closing `*/` may lie anywhere after the opener.
pub(crate) fn next_boneyard(text: &str, from: usize, limit: usize) -> Option<Found> {
    let start = from + text[from..limit].find(OPEN)?;
    let body = start + OPEN.len();
    Some(match text[body..].find(CLOSE) {
        Some(offset) => Found::Closed(Span::new(start, body + offset + CLOSE.len())),
        None => Found::Open(Span::new(start, body)),
    })
}

/// Source lines, with every line that a boneyard runs across merged into one.
///
/// A merged line runs from the start of the first line to the end of the
/// last, so every closed boneyard lies inside exactly one logical line.
pub(crate) fn logical_lines(source: &SourceFile) -> Vec<Span> {
    let text = source.text();
    let mut physical = source.lines();
    let mut result = Vec::new();
    while let Some(first) = physical.next() {
        let mut end = first.end;
        let mut from = first.start;
        while let Some(Found::Closed(boneyard)) = next_boneyard(text, from, end) {
            while end < boneyard.end {
                let Some(next) = physical.next() else {
                    break;
                };
                end = next.end;
            }
            from = boneyard.end.min(end);
        }
        result.push(Span::new(first.start, end));
    }
    result
}

/// True if nothing is left of the line once its boneyards are removed.
///
/// Leading or trailing whitespace counts as something left.
pub(crate) fn is_boneyard_only(text: &str, line: Span) -> bool {
    let mut from = line.start;
    while let Some(Found::Closed(boneyard)) = next_boneyard(text, from, line.end) {
        if boneyard.start != from {
            return false;
        }
        from = boneyard.end;
    }
    line.start < line.end && from == line.end
}

/// One Error per `/*` that has no closer.
pub(crate) fn unterminated(source: &SourceFile) -> Vec<Diagnostic> {
    let text = source.text();
    let mut diagnostics = Vec::new();
    let mut from = 0;
    while let Some(found) = next_boneyard(text, from, text.len()) {
        match found {
            Found::Closed(span) => from = span.end,
            Found::Open(span) => {
                diagnostics.push(Diagnostic {
                    severity: Severity::Error,
                    kind: DiagnosticKind::Incomplete,
                    message: "boneyard opened with `/*` is never closed; treated as text"
                        .to_owned(),
                    span,
                });
                from = span.end;
            }
        }
    }
    diagnostics
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn next_boneyard_reports_closed_open_and_none() {
        assert_eq!(
            next_boneyard("a /* b */ c", 0, 11),
            Some(Found::Closed(Span::new(2, 9)))
        );
        assert_eq!(
            next_boneyard("/*/", 0, 3),
            Some(Found::Open(Span::new(0, 2)))
        );
        assert_eq!(next_boneyard("a */ b", 0, 6), None);
    }

    #[test]
    fn unterminated_reports_each_open_marker() {
        let source = SourceFile::new(
            PathBuf::from("test.fountain"),
            "/* a */ b /* c\n/* d\n".to_owned(),
        );
        let spans: Vec<Span> = unterminated(&source).iter().map(|d| d.span).collect();
        assert_eq!(spans, [Span::new(10, 12), Span::new(15, 17)]);
    }
}
