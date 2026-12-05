//! Inline parsing of one element's lines.
//!
//! Splits text into runs, notes (`[[...]]`) and boneyards (`/* ... */`).
//! A note may span lines of the element. A `[[` with no `]]` before the end
//! of the element stays literal and gets a Warning.

use crate::boneyard::{Found, next_boneyard};
use crate::diagnostics::{Diagnostic, DiagnosticKind, Severity};
use crate::elements::{Inline, Inlines, Note, Style, TextRun};
use crate::source::{SourceFile, Span};

const NOTE_OPEN: &str = "[[";
const NOTE_CLOSE: &str = "]]";

/// Whether a line's leading spaces and tabs are kept in its text.
#[derive(Clone, Copy)]
pub(crate) enum Indent {
    Keep,
    Ignore,
}

/// `line` without its leading spaces and tabs.
pub(crate) fn content_span(source: &SourceFile, line: Span) -> Span {
    let text = source.slice(line);
    let indent = text.len() - text.trim_start_matches([' ', '\t']).len();
    Span::new(line.start + indent, line.end)
}

enum Marker {
    Boneyard(Span),
    NoteOpen(usize),
}

fn line_start(source: &SourceFile, line: Span, indent: Indent) -> usize {
    match indent {
        Indent::Keep => line.start,
        Indent::Ignore => content_span(source, line).start,
    }
}

/// The earliest closed boneyard or note opener in `from..limit`.
fn next_marker(text: &str, from: usize, limit: usize) -> Option<Marker> {
    let boneyard = match next_boneyard(text, from, limit) {
        Some(Found::Closed(span)) => Some(span),
        _ => None,
    };
    let note = text[from..limit]
        .find(NOTE_OPEN)
        .map(|offset| from + offset);
    match (boneyard, note) {
        (Some(boneyard), Some(note)) if note < boneyard.start => Some(Marker::NoteOpen(note)),
        (Some(boneyard), _) => Some(Marker::Boneyard(boneyard)),
        (None, Some(note)) => Some(Marker::NoteOpen(note)),
        (None, None) => None,
    }
}

/// The offset just past the `]]` that closes the note opened at `open`.
fn find_note_end(text: &str, open: usize, limit: usize) -> Option<usize> {
    let body = open + NOTE_OPEN.len();
    let offset = text[body..limit].find(NOTE_CLOSE)?;
    Some(body + offset + NOTE_CLOSE.len())
}

fn push_text(inlines: &mut Inlines, text: &str, from: usize, to: usize) {
    if from < to {
        inlines.push(Inline::Text(TextRun {
            text: text[from..to].to_owned(),
            style: Style::default(),
            span: Span::new(from, to),
        }));
    }
}

/// Parses the lines of one element. A `LineBreak` separates consecutive
/// lines, except where a note runs across the break.
pub(crate) fn parse_inlines(
    source: &SourceFile,
    lines: &[Span],
    indent: Indent,
    diagnostics: &mut Vec<Diagnostic>,
) -> Inlines {
    let text = source.text();
    let mut inlines = Inlines::new();
    let Some(last) = lines.last() else {
        return inlines;
    };
    let block_end = last.end;
    let mut index = 0;
    while index < lines.len() {
        let mut end = lines[index].end;
        let mut from = line_start(source, lines[index], indent);
        let mut scan = from;
        while let Some(marker) = next_marker(text, scan, end) {
            match marker {
                Marker::Boneyard(span) => {
                    push_text(&mut inlines, text, from, span.start);
                    inlines.push(Inline::Boneyard(span));
                    from = span.end;
                    scan = span.end;
                }
                Marker::NoteOpen(start) => match find_note_end(text, start, block_end) {
                    Some(close) => {
                        push_text(&mut inlines, text, from, start);
                        inlines.push(Inline::Note(Note {
                            text: text[start + NOTE_OPEN.len()..close - NOTE_CLOSE.len()]
                                .to_owned(),
                            span: Span::new(start, close),
                        }));
                        from = close;
                        scan = close;
                        while lines[index].end < close {
                            index += 1;
                        }
                        end = lines[index].end;
                    }
                    None => {
                        diagnostics.push(Diagnostic {
                            severity: Severity::Warning,
                            kind: DiagnosticKind::Incomplete,
                            message: "note opened with `[[` is not closed in this element; \
                                      treated as text"
                                .to_owned(),
                            span: Span::new(start, start + NOTE_OPEN.len()),
                        });
                        scan = start + NOTE_OPEN.len();
                    }
                },
            }
        }
        push_text(&mut inlines, text, from, end);
        if let Some(next) = lines.get(index + 1) {
            inlines.push(Inline::LineBreak(Span::new(lines[index].end, next.start)));
        }
        index += 1;
    }
    inlines
}
