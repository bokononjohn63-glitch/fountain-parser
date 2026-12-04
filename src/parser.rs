use crate::diagnostics::{Diagnostic, DiagnosticKind, Severity};
use crate::document::{Block, DialogueBlock, DialogueItem, Document};
use crate::elements::{
    Action, Character, DialogueText, Extension, Inline, Inlines, Parenthetical, SceneHeading,
    Style, TextRun, Transition,
};
use crate::paragraph::{Paragraph, split_paragraphs};
use crate::source::{SourceFile, Span};

const SCENE_PREFIXES: [&str; 6] = ["INT./EXT", "INT/EXT", "INT", "EXT", "EST", "I/E"];

/// Parses a source file into a document. Never fails.
pub fn parse(source: SourceFile) -> Document {
    let mut diagnostics = Vec::new();
    let mut blocks = Vec::new();
    for paragraph in split_paragraphs(&source) {
        blocks.push(classify(&source, &paragraph, &mut diagnostics));
    }
    Document {
        source,
        blocks,
        diagnostics,
    }
}

fn classify(
    source: &SourceFile,
    paragraph: &Paragraph,
    diagnostics: &mut Vec<Diagnostic>,
) -> Block {
    let lines = paragraph.lines();
    let first = source.slice(lines[0]).trim_end();

    if is_scene_heading(first) {
        if lines.len() == 1 {
            return Block::SceneHeading(SceneHeading {
                content: line_inlines(source, lines),
                span: paragraph.span(),
            });
        }
        diagnostics.push(Diagnostic {
            severity: Severity::Warning,
            kind: DiagnosticKind::Ambiguous,
            message: "line looks like a scene heading but is not followed by a blank line; \
                      treated as action"
                .to_owned(),
            span: lines[0],
        });
        return Block::Action(action(source, paragraph));
    }

    if lines.len() == 1 {
        return if is_transition(first) {
            Block::Transition(Transition {
                content: line_inlines(source, lines),
                span: paragraph.span(),
            })
        } else {
            Block::Action(action(source, paragraph))
        };
    }

    match parse_character(source, lines[0]) {
        Some(character) => Block::Dialogue(dialogue_block(source, paragraph, character)),
        None => Block::Action(action(source, paragraph)),
    }
}

fn action(source: &SourceFile, paragraph: &Paragraph) -> Action {
    Action {
        content: line_inlines(source, paragraph.lines()),
        span: paragraph.span(),
    }
}

/// True if the text has an uppercase letter and no lowercase letters.
fn is_uppercase_text(text: &str) -> bool {
    text.chars().any(char::is_uppercase) && !text.chars().any(char::is_lowercase)
}

/// A scene heading prefix (case-insensitive) followed by a dot or a space.
fn is_scene_heading(line: &str) -> bool {
    SCENE_PREFIXES.iter().any(|prefix| {
        line.get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
            && matches!(line[prefix.len()..].chars().next(), Some('.' | ' '))
    })
}

fn is_transition(line: &str) -> bool {
    is_uppercase_text(line) && line.ends_with("TO:")
}

fn is_parenthetical(line: &str) -> bool {
    let line = line.trim_end();
    line.starts_with('(') && line.ends_with(')')
}

/// Parses a cue line: an uppercase name followed only by `(...)` groups.
fn parse_character(source: &SourceFile, line: Span) -> Option<Character> {
    let trimmed = source.slice(line).trim_end();
    let name_end = trimmed.find('(').unwrap_or(trimmed.len());
    let name = trimmed[..name_end].trim_end();
    if !is_uppercase_text(name) || name.starts_with(char::is_whitespace) {
        return None;
    }

    let mut extensions = Vec::new();
    let mut rest = &trimmed[name_end..];
    while !rest.is_empty() {
        if !rest.starts_with('(') {
            return None;
        }
        let start = trimmed.len() - rest.len();
        let end = start + rest.find(')')? + 1;
        extensions.push(Extension {
            text: trimmed[start + 1..end - 1].to_owned(),
            span: Span::new(line.start + start, line.start + end),
        });
        rest = trimmed[end..].trim_start();
    }

    Some(Character {
        name: name.to_owned(),
        extensions,
        span: line,
    })
}

fn dialogue_block(
    source: &SourceFile,
    paragraph: &Paragraph,
    character: Character,
) -> DialogueBlock {
    let mut body = Vec::new();
    let mut pending: Vec<Span> = Vec::new();
    for &line in &paragraph.lines()[1..] {
        if is_parenthetical(source.slice(line)) {
            flush_dialogue(source, &mut pending, &mut body);
            body.push(DialogueItem::Parenthetical(Parenthetical {
                content: line_inlines(source, &[line]),
                span: line,
            }));
        } else {
            pending.push(line);
        }
    }
    flush_dialogue(source, &mut pending, &mut body);
    DialogueBlock {
        character,
        body,
        span: paragraph.span(),
    }
}

/// Turns consecutive pending dialogue lines into one dialogue item.
fn flush_dialogue(source: &SourceFile, pending: &mut Vec<Span>, body: &mut Vec<DialogueItem>) {
    if pending.is_empty() {
        return;
    }
    let span = Span::new(pending[0].start, pending[pending.len() - 1].end);
    body.push(DialogueItem::Dialogue(DialogueText {
        content: line_inlines(source, pending),
        span,
    }));
    pending.clear();
}

/// One text run per line, with a line break between consecutive lines.
fn line_inlines(source: &SourceFile, lines: &[Span]) -> Inlines {
    let mut inlines = Vec::with_capacity(lines.len() * 2);
    for (index, &line) in lines.iter().enumerate() {
        if index > 0 {
            inlines.push(Inline::LineBreak(Span::new(
                lines[index - 1].end,
                line.start,
            )));
        }
        inlines.push(Inline::Text(TextRun {
            text: source.slice(line).to_owned(),
            style: Style::default(),
            span: line,
        }));
    }
    inlines
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::elements::plain_text;

    fn parse_str(text: &str) -> Document {
        parse(SourceFile::new(
            PathBuf::from("test.fountain"),
            text.to_owned(),
        ))
    }

    #[test]
    fn scene_heading_prefixes() {
        for yes in [
            "INT. A",
            "ext. a",
            "EST. A",
            "I/E A",
            "INT./EXT. A",
            "int/ext a",
        ] {
            assert!(is_scene_heading(yes), "{yes}");
        }
        for no in ["INTERIOR", "EXTRA", "INT", "ESTATE", "int", "  INT. A"] {
            assert!(!is_scene_heading(no), "{no}");
        }
    }

    #[test]
    fn classifies_single_line_blocks() {
        let doc = parse_str("INT. HOUSE - DAY\n\nHe waits.\n\nCUT TO:\n\nBOB\n");
        assert_eq!(doc.blocks.len(), 4);
        assert!(matches!(doc.blocks[0], Block::SceneHeading(_)));
        assert!(matches!(doc.blocks[1], Block::Action(_)));
        assert!(matches!(doc.blocks[2], Block::Transition(_)));
        assert!(matches!(doc.blocks[3], Block::Action(_)));
        assert!(doc.diagnostics.is_empty());
    }

    #[test]
    fn trailing_whitespace_is_ignored_when_classifying() {
        let doc = parse_str("CUT TO: \n");
        assert!(matches!(doc.blocks[0], Block::Transition(_)));
    }

    #[test]
    fn builds_dialogue_block_with_ordered_items() {
        let doc = parse_str("MOM (V.O.)\n(softly)\nHello.\nAre you there?\n(beat)\nGood.\n");
        let [Block::Dialogue(block)] = doc.blocks.as_slice() else {
            panic!("expected one dialogue block");
        };
        assert_eq!(block.character.name, "MOM");
        assert_eq!(block.character.extensions.len(), 1);
        assert_eq!(block.character.extensions[0].text, "V.O.");
        assert_eq!(block.body.len(), 4);
        assert!(matches!(block.body[0], DialogueItem::Parenthetical(_)));
        let DialogueItem::Dialogue(text) = &block.body[1] else {
            panic!("expected dialogue");
        };
        assert_eq!(plain_text(&text.content), "Hello.\nAre you there?");
        assert!(matches!(block.body[2], DialogueItem::Parenthetical(_)));
        assert!(matches!(block.body[3], DialogueItem::Dialogue(_)));
    }

    #[test]
    fn heading_without_following_blank_line_is_action_with_warning() {
        let doc = parse_str("INT. HOUSE - DAY\nHe waits.\n");
        assert!(matches!(doc.blocks[0], Block::Action(_)));
        assert_eq!(doc.diagnostics.len(), 1);
        assert_eq!(doc.diagnostics[0].severity, Severity::Warning);
        assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::Ambiguous);
    }

    #[test]
    fn non_cue_paragraphs_are_action() {
        for text in [
            "Mom\nHello.\n",
            "123\nHello.\n",
            "MOM (V.O.\nHello.\n",
            " MOM\nHello.\n",
            "(BEAT)\nHello.\n",
        ] {
            let doc = parse_str(text);
            assert!(matches!(doc.blocks[0], Block::Action(_)), "{text:?}");
        }
    }

    #[test]
    fn line_breaks_cover_the_terminator() {
        let doc = parse_str("He sits.\r\nHe waits.\r\n");
        let Block::Action(action) = &doc.blocks[0] else {
            panic!("expected action");
        };
        assert_eq!(action.content.len(), 3);
        let Inline::LineBreak(span) = &action.content[1] else {
            panic!("expected line break");
        };
        assert_eq!(doc.source.slice(*span), "\r\n");
        assert_eq!(doc.source.slice(action.span), "He sits.\r\nHe waits.");
    }

    #[test]
    fn blocks_are_ordered_and_leave_only_line_terminators_between_them() {
        let doc =
            parse_str("INT. A - DAY\r\n\r\nHe sits.\r\n\r\n\r\nBOB\r\nHi.\r\n\r\nCUT TO:\r\n");
        let only_terminators = |text: &str| text.chars().all(|c| c == '\r' || c == '\n');
        let mut cursor = 0;
        for block in &doc.blocks {
            let span = block.span();
            assert!(span.start >= cursor);
            assert!(only_terminators(
                doc.source.slice(Span::new(cursor, span.start))
            ));
            cursor = span.end;
        }
        let tail = Span::new(cursor, doc.source.text().len());
        assert!(only_terminators(doc.source.slice(tail)));
    }
}
