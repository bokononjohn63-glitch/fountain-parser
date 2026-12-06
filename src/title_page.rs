//! Title page recognition.
//!
//! The title page is the first paragraph of the document when it holds
//! `Key: value` metadata. A key starts in the first column. Its value follows
//! the colon, or sits on the following lines indented by a tab or by three or
//! more spaces. Keys outside the spec's minimal set are kept as metadata.

use crate::diagnostics::{Diagnostic, DiagnosticKind, Severity};
use crate::document::{TitleEntry, TitlePage, TitleValue};
use crate::elements::Unknown;
use crate::inline::{Indent, parse_inlines};
use crate::paragraph::lines_span;
use crate::source::{SourceFile, Span};

/// Keys listed in the Fountain 1.1 syntax, compared case-insensitively.
const KNOWN_KEYS: [&str; 7] = [
    "title",
    "credit",
    "author",
    "authors",
    "source",
    "draft date",
    "contact",
];

/// A line of the form `Key:` or `Key: value`.
struct KeyLine {
    /// The key text, without the colon.
    key: Span,
    /// Offset just past the colon.
    colon_end: usize,
    /// The text after the colon, if any.
    value: Option<Span>,
}

/// Parses `lines`, the first paragraph of a document, as a title page.
///
/// Returns `None`, and records no diagnostics, if the paragraph is not a
/// title page. The first line must be a key line whose key is known or whose
/// value is non-empty.
pub fn parse_title_page(
    source: &SourceFile,
    lines: &[Span],
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<TitlePage> {
    let first = split_key_line(source, *lines.first()?)?;
    let is_known = KNOWN_KEYS
        .iter()
        .any(|known| source.slice(first.key).eq_ignore_ascii_case(known));
    if !is_known && first.value.is_none() {
        return None;
    }

    let mut entries: Vec<TitleEntry> = Vec::new();
    let mut unrecognized = Vec::new();
    for &line in lines {
        if let Some(key_line) = split_key_line(source, line) {
            let mut entry = TitleEntry {
                key: source.slice(key_line.key).to_owned(),
                key_span: key_line.key,
                values: Vec::new(),
                span: Span::new(line.start, key_line.colon_end),
            };
            if let Some(value) = key_line.value {
                push_value(source, &mut entry, value, diagnostics);
            }
            entries.push(entry);
        } else if let (Some(value), Some(entry)) =
            (continuation_value(source, line), entries.last_mut())
        {
            push_value(source, entry, value, diagnostics);
        } else {
            diagnostics.push(Diagnostic {
                severity: Severity::Warning,
                kind: DiagnosticKind::Malformed,
                message: "line is neither a `Key: value` entry nor an indented value; \
                          kept as unrecognized"
                    .to_owned(),
                span: line,
            });
            unrecognized.push(Unknown { span: line });
        }
    }

    Some(TitlePage {
        entries,
        unrecognized,
        span: lines_span(lines),
    })
}

fn push_value(
    source: &SourceFile,
    entry: &mut TitleEntry,
    value: Span,
    diagnostics: &mut Vec<Diagnostic>,
) {
    entry.values.push(TitleValue {
        content: parse_inlines(source, &[value], Indent::Keep, diagnostics),
        span: value,
    });
    entry.span.end = value.end;
}

/// Splits `Key: value` at the first colon. The key starts in the first column.
fn split_key_line(source: &SourceFile, line: Span) -> Option<KeyLine> {
    let text = source.slice(line);
    let colon = text.find(':')?;
    let key = text[..colon].trim_end();
    if !is_valid_key(key) {
        return None;
    }
    let after = &text[colon + 1..];
    let blanks = after.len() - after.trim_start_matches([' ', '\t']).len();
    let value_start = line.start + colon + 1 + blanks;
    Some(KeyLine {
        key: Span::new(line.start, line.start + key.len()),
        colon_end: line.start + colon + 1,
        value: (value_start < line.end).then(|| Span::new(value_start, line.end)),
    })
}

fn is_valid_key(key: &str) -> bool {
    key.starts_with(char::is_alphanumeric)
        && key
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
}

/// An indented value line: a tab or three or more spaces, then text.
fn continuation_value(source: &SourceFile, line: Span) -> Option<Span> {
    let text = source.slice(line);
    if !(text.starts_with('\t') || text.starts_with("   ")) {
        return None;
    }
    let content = text.trim_start_matches([' ', '\t']);
    if content.is_empty() {
        return None;
    }
    Some(Span::new(line.end - content.len(), line.end))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::elements::{Inline, plain_text};
    use crate::paragraph::split_paragraphs;

    fn parse_first(text: &str) -> (SourceFile, Option<TitlePage>, Vec<Diagnostic>) {
        let source = SourceFile::new(PathBuf::from("test.fountain"), text.to_owned());
        let paragraphs = split_paragraphs(&source);
        let mut diagnostics = Vec::new();
        let page = parse_title_page(&source, paragraphs[0].lines(), &mut diagnostics);
        (source, page, diagnostics)
    }

    #[test]
    fn parses_the_spec_example() {
        let text = "Title:\n    BRICK & STEEL\n    FULL RETIRED\nCredit: Written by\n\
                    Author: Stu Maschwitz\nSource: Story by KTM\nDraft date: 1/20/2012\n\
                    Contact:\n    Next Level Productions\n\t1588 Mission Dr.\n\
                    \x20  Solvang, CA 93463\n\nINT. A - DAY\n";
        let (source, page, diagnostics) = parse_first(text);
        let page = page.expect("expected a title page");
        assert!(diagnostics.is_empty());

        let keys: Vec<&str> = page.entries.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "Title",
                "Credit",
                "Author",
                "Source",
                "Draft date",
                "Contact"
            ]
        );
        let values = |index: usize| -> Vec<String> {
            page.entries[index]
                .values
                .iter()
                .map(|value| plain_text(&value.content))
                .collect()
        };
        assert_eq!(values(0), ["BRICK & STEEL", "FULL RETIRED"]);
        assert_eq!(values(1), ["Written by"]);
        assert_eq!(
            values(5),
            [
                "Next Level Productions",
                "1588 Mission Dr.",
                "Solvang, CA 93463"
            ]
        );
        let (first_paragraph, _) = text.split_once("\n\n").expect("blank line");
        assert_eq!(source.slice(page.span), first_paragraph);
    }

    #[test]
    fn a_single_entry_is_a_title_page() {
        let (_, page, _) = parse_first("Draft date: 6/23/2012\n");
        assert_eq!(page.expect("title page").entries.len(), 1);
    }

    #[test]
    fn unknown_key_needs_a_value_on_the_first_line() {
        assert!(parse_first("Font: Courier\n").1.is_some());
        for text in [
            "FADE IN:\n",
            "Note:\n",
            "Hello there\n",
            "INT. HOUSE: DAY\n",
        ] {
            assert!(parse_first(text).1.is_none(), "{text:?}");
        }
    }

    #[test]
    fn known_key_may_have_its_value_on_following_lines() {
        let (_, page, _) = parse_first("title:\n   Big Fish\n");
        let page = page.expect("title page");
        assert_eq!(plain_text(&page.entries[0].values[0].content), "Big Fish");
    }

    #[test]
    fn malformed_lines_are_kept_as_unrecognized() {
        let (source, page, diagnostics) = parse_first("Title: X\nstray text\n   More\n");
        let page = page.expect("title page");
        assert_eq!(page.entries.len(), 1);
        assert_eq!(page.entries[0].values.len(), 2);
        assert_eq!(page.unrecognized.len(), 1);
        assert_eq!(source.slice(page.unrecognized[0].span), "stray text");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].severity, Severity::Warning);
        assert_eq!(diagnostics[0].kind, DiagnosticKind::Malformed);
    }

    #[test]
    fn keys_cannot_be_indented() {
        let (_, page, diagnostics) = parse_first("Title: X\n  Author: Y\n");
        assert_eq!(page.expect("title page").unrecognized.len(), 1);
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn entry_and_key_spans_cover_their_text() {
        let (source, page, _) = parse_first("Title:\n   A\n");
        let page = page.expect("title page");
        let entry = &page.entries[0];
        assert_eq!(source.slice(entry.key_span), "Title");
        assert_eq!(source.slice(entry.span), "Title:\n   A");
    }

    #[test]
    fn values_carry_emphasis_and_notes() {
        let (_, page, diagnostics) = parse_first("Title: _Big_ Fish [[draft]]\n");
        let content = &page.expect("title page").entries[0].values[0].content;
        assert_eq!(plain_text(content), "Big Fish ");
        assert!(matches!(&content[0], Inline::Text(run) if run.style.underline));
        assert!(matches!(content.last(), Some(Inline::Note(_))));
        assert!(diagnostics.is_empty());

        let (_, _, diagnostics) = parse_first("Title: A [[b\n");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].severity, Severity::Warning);
    }
}
