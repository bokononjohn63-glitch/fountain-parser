//! Block classification.
//!
//! Source text is split into paragraphs (see `paragraph`). A document's first
//! paragraph may be a title page. Within every other paragraph, leading
//! section, synopsis and page break lines are peeled off as blocks of their
//! own. The rest of the paragraph is classified by its first line.
//!
//! Leading spaces and tabs are ignored when classifying and are left out of
//! the text of every element except Action, which keeps them. Trailing
//! whitespace is ignored when classifying, except that a transition must end
//! exactly in `TO:`.

use crate::diagnostics::{Diagnostic, DiagnosticKind, Severity};
use crate::document::{Block, DialogueBlock, DialogueItem, Document, Section};
use crate::elements::{
    Action, Character, DialogueText, Extension, Inline, Inlines, PageBreak, Parenthetical,
    SceneHeading, Synopsis, Transition, raw_inlines,
};
use crate::paragraph::{lines_span, split_paragraphs};
use crate::source::{SourceFile, Span};
use crate::title_page::parse_title_page;

const SCENE_PREFIXES: [&str; 6] = ["INT./EXT", "INT/EXT", "INT", "EXT", "EST", "I/E"];

/// Whether a line's leading spaces and tabs are kept in its text.
#[derive(Clone, Copy)]
enum Indent {
    Keep,
    Ignore,
}

/// Parses a source file into a document. Never fails.
pub fn parse(source: SourceFile) -> Document {
    let mut diagnostics = Vec::new();
    let paragraphs = split_paragraphs(&source);

    let (title_page, body) = match paragraphs.split_first() {
        Some((first, rest)) => match parse_title_page(&source, first.lines(), &mut diagnostics) {
            Some(page) => (Some(page), rest),
            None => (None, paragraphs.as_slice()),
        },
        None => (None, paragraphs.as_slice()),
    };

    let mut flat = Vec::new();
    for paragraph in body {
        parse_paragraph(&source, paragraph.lines(), &mut flat, &mut diagnostics);
    }

    Document {
        blocks: nest_sections(flat),
        title_page,
        diagnostics,
        source,
    }
}

/// Peels leading marker lines off a paragraph, then classifies the rest.
fn parse_paragraph(
    source: &SourceFile,
    mut lines: &[Span],
    blocks: &mut Vec<Block>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    while let Some((&first, rest)) = lines.split_first() {
        if let Some(block) = parse_marker_line(source, first) {
            blocks.push(block);
            lines = rest;
        } else {
            blocks.push(classify(source, lines, diagnostics));
            return;
        }
    }
}

/// Recognizes a page break, synopsis or section line.
///
/// A section's `children` are empty here and filled in by `nest_sections`.
fn parse_marker_line(source: &SourceFile, line: Span) -> Option<Block> {
    let content = content_span(source, line);
    let text = source.slice(content);

    if is_page_break(text) {
        return Some(Block::PageBreak(PageBreak { span: line }));
    }
    if text.starts_with('=') {
        return Some(Block::Synopsis(Synopsis {
            content: marker_content(source, content, 1),
            span: line,
        }));
    }
    if text.starts_with('#') {
        let level = text.bytes().take_while(|&b| b == b'#').count();
        return Some(Block::Section(Section {
            level,
            heading: marker_content(source, content, level),
            heading_span: line,
            children: Vec::new(),
            span: line,
        }));
    }
    None
}

/// Three or more `=` and nothing else.
fn is_page_break(text: &str) -> bool {
    let text = text.trim_end();
    text.len() >= 3 && text.bytes().all(|b| b == b'=')
}

/// The text after a marker of `marker_len` ASCII bytes, minus leading blanks.
fn marker_content(source: &SourceFile, content: Span, marker_len: usize) -> Inlines {
    let rest = Span::new(content.start + marker_len, content.end);
    let start = content_span(source, rest).start;
    if start == rest.end {
        return Vec::new();
    }
    raw_inlines(source, Span::new(start, rest.end))
}

/// Turns a flat block list into a tree: each section owns the blocks that
/// follow it until a section of the same or a shallower level.
fn nest_sections(flat: Vec<Block>) -> Vec<Block> {
    let mut root: Vec<Block> = Vec::new();
    let mut open: Vec<Section> = Vec::new();
    for block in flat {
        match block {
            Block::Section(section) => {
                while open.last().is_some_and(|top| top.level >= section.level) {
                    close_top(&mut open, &mut root);
                }
                open.push(section);
            }
            other => match open.last_mut() {
                Some(top) => top.children.push(other),
                None => root.push(other),
            },
        }
    }
    while !open.is_empty() {
        close_top(&mut open, &mut root);
    }
    root
}

/// Closes the innermost open section and attaches it to its parent or the root.
fn close_top(open: &mut Vec<Section>, root: &mut Vec<Block>) {
    let Some(mut section) = open.pop() else {
        return;
    };
    if let Some(last) = section.children.last() {
        section.span = Span::new(section.span.start, last.span().end);
    }
    let block = Block::Section(section);
    match open.last_mut() {
        Some(parent) => parent.children.push(block),
        None => root.push(block),
    }
}

/// `line` without its leading spaces and tabs.
fn content_span(source: &SourceFile, line: Span) -> Span {
    let text = source.slice(line);
    let indent = text.len() - text.trim_start_matches([' ', '\t']).len();
    Span::new(line.start + indent, line.end)
}

fn classify(source: &SourceFile, lines: &[Span], diagnostics: &mut Vec<Diagnostic>) -> Block {
    let raw = source.slice(content_span(source, lines[0]));
    let first = raw.trim_end();

    if is_scene_heading(first) {
        if lines.len() == 1 {
            return Block::SceneHeading(SceneHeading {
                content: line_inlines(source, lines, Indent::Ignore),
                span: lines_span(lines),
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
        return Block::Action(action(source, lines));
    }

    if lines.len() == 1 {
        return if is_transition(raw) {
            Block::Transition(Transition {
                content: line_inlines(source, lines, Indent::Ignore),
                span: lines_span(lines),
            })
        } else {
            Block::Action(action(source, lines))
        };
    }

    match parse_character(source, lines[0]) {
        Some(character) => Block::Dialogue(dialogue_block(source, lines, character)),
        None => Block::Action(action(source, lines)),
    }
}

fn action(source: &SourceFile, lines: &[Span]) -> Action {
    Action {
        content: line_inlines(source, lines, Indent::Keep),
        span: lines_span(lines),
    }
}

/// True if the text has an uppercase letter and no lowercase letters.
fn is_uppercase_text(text: &str) -> bool {
    text.chars().any(char::is_uppercase) && !text.chars().any(char::is_lowercase)
}

/// A scene heading prefix (case-insensitive) followed by a dot or a space.
///
/// Expects a line without leading whitespace.
fn is_scene_heading(line: &str) -> bool {
    SCENE_PREFIXES.iter().any(|prefix| {
        line.get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
            && matches!(line[prefix.len()..].chars().next(), Some('.' | ' '))
    })
}

/// Uppercase text ending exactly in `TO:`.
///
/// Expects a line without leading whitespace. Trailing spaces after the colon
/// make the line Action, as the spec describes.
fn is_transition(line: &str) -> bool {
    is_uppercase_text(line) && line.ends_with("TO:")
}

fn is_parenthetical(text: &str) -> bool {
    let text = text.trim_end();
    text.starts_with('(') && text.ends_with(')')
}

/// Parses a cue line: an uppercase name followed only by `(...)` groups.
fn parse_character(source: &SourceFile, line: Span) -> Option<Character> {
    let content = content_span(source, line);
    let text = source.slice(content).trim_end();
    let name_end = text.find('(').unwrap_or(text.len());
    let name = text[..name_end].trim_end();
    if !is_uppercase_text(name) {
        return None;
    }

    let mut extensions = Vec::new();
    let mut rest = &text[name_end..];
    while !rest.is_empty() {
        if !rest.starts_with('(') {
            return None;
        }
        let start = text.len() - rest.len();
        let end = start + rest.find(')')? + 1;
        extensions.push(Extension {
            text: text[start + 1..end - 1].to_owned(),
            span: Span::new(content.start + start, content.start + end),
        });
        rest = text[end..].trim_start();
    }

    Some(Character {
        name: name.to_owned(),
        extensions,
        span: line,
    })
}

fn dialogue_block(source: &SourceFile, lines: &[Span], character: Character) -> DialogueBlock {
    let mut body = Vec::new();
    let mut pending: Vec<Span> = Vec::new();
    for &line in &lines[1..] {
        if is_parenthetical(source.slice(content_span(source, line))) {
            flush_dialogue(source, &mut pending, &mut body);
            body.push(DialogueItem::Parenthetical(Parenthetical {
                content: line_inlines(source, &[line], Indent::Ignore),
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
        span: lines_span(lines),
    }
}

/// Turns consecutive pending dialogue lines into one dialogue item.
fn flush_dialogue(source: &SourceFile, pending: &mut Vec<Span>, body: &mut Vec<DialogueItem>) {
    if pending.is_empty() {
        return;
    }
    body.push(DialogueItem::Dialogue(DialogueText {
        content: line_inlines(source, pending, Indent::Ignore),
        span: lines_span(pending),
    }));
    pending.clear();
}

/// One text run per line, with a line break between consecutive lines.
fn line_inlines(source: &SourceFile, lines: &[Span], indent: Indent) -> Inlines {
    let mut inlines = Vec::with_capacity(lines.len() * 2);
    for (index, &line) in lines.iter().enumerate() {
        if index > 0 {
            inlines.push(Inline::LineBreak(Span::new(
                lines[index - 1].end,
                line.start,
            )));
        }
        let span = match indent {
            Indent::Keep => line,
            Indent::Ignore => content_span(source, line),
        };
        inlines.extend(raw_inlines(source, span));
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

    fn first_block(text: &str) -> Block {
        parse_str(text).blocks.remove(0)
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
        for no in ["INTERIOR", "EXTRA", "INT", "ESTATE", "int"] {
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
    fn transition_must_end_exactly_in_to_colon() {
        assert!(matches!(first_block("CUT TO:\n"), Block::Transition(_)));
        assert!(matches!(first_block("CUT TO: \n"), Block::Action(_)));
        assert!(matches!(first_block("cut to:\n"), Block::Action(_)));
    }

    #[test]
    fn indentation_is_ignored_except_in_action() {
        let text = "\t\t\t\tCUT TO:\n\nINT. GARAGE - DAY\n\n\t\t\tBRICK\n\tThis is everybody.\n\n\
                    \t\t\tSTEEL\n\t\t(starting the engine)\n\tSo much for retirement!\n";
        let doc = parse_str(text);
        assert_eq!(doc.blocks.len(), 4);
        let Block::Transition(transition) = &doc.blocks[0] else {
            panic!("expected transition");
        };
        assert_eq!(plain_text(&transition.content), "CUT TO:");
        assert!(matches!(doc.blocks[1], Block::SceneHeading(_)));
        let Block::Dialogue(brick) = &doc.blocks[2] else {
            panic!("expected dialogue");
        };
        assert_eq!(brick.character.name, "BRICK");
        let Block::Dialogue(steel) = &doc.blocks[3] else {
            panic!("expected dialogue");
        };
        let [
            DialogueItem::Parenthetical(paren),
            DialogueItem::Dialogue(line),
        ] = steel.body.as_slice()
        else {
            panic!("expected parenthetical then dialogue");
        };
        assert_eq!(plain_text(&paren.content), "(starting the engine)");
        assert_eq!(plain_text(&line.content), "So much for retirement!");

        let Block::Action(card) = first_block("    Scott --\n    Jacob Billups\n") else {
            panic!("expected action");
        };
        assert_eq!(plain_text(&card.content), "    Scott --\n    Jacob Billups");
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

    #[test]
    fn page_break_is_three_or_more_equals_signs_alone() {
        for yes in ["===", "=====", "  ===", "=== "] {
            assert!(
                matches!(first_block(&format!("{yes}\n")), Block::PageBreak(_)),
                "{yes:?}"
            );
        }
        for no in ["==", "=== x", "= ="] {
            assert!(
                matches!(first_block(&format!("{no}\n")), Block::Synopsis(_)),
                "{no:?}"
            );
        }
    }

    #[test]
    fn marker_content_skips_the_marker_and_following_blanks() {
        let doc = parse_str("=  Set up.\n");
        let Block::Synopsis(synopsis) = &doc.blocks[0] else {
            panic!("expected synopsis");
        };
        let Inline::Text(run) = &synopsis.content[0] else {
            panic!("expected text");
        };
        assert_eq!(run.text, "Set up.");
        assert_eq!(doc.source.slice(run.span), "Set up.");
        assert_eq!(doc.source.slice(synopsis.span), "=  Set up.");

        let Block::Section(section) = first_block("## Act\n") else {
            panic!("expected section");
        };
        assert_eq!(section.level, 2);
        assert_eq!(plain_text(&section.heading), "Act");

        let Block::Section(empty) = first_block("#\n") else {
            panic!("expected section");
        };
        assert!(empty.heading.is_empty());
    }

    #[test]
    fn marker_lines_split_a_paragraph_and_act_as_blank_lines() {
        let doc = parse_str("= Setup.\nINT. A - DAY\n");
        assert!(matches!(
            doc.blocks.as_slice(),
            [Block::Synopsis(_), Block::SceneHeading(_)]
        ));
        assert!(doc.diagnostics.is_empty());

        let doc = parse_str("= Setup.\nBOB\nHi.\n");
        assert!(matches!(
            doc.blocks.as_slice(),
            [Block::Synopsis(_), Block::Dialogue(_)]
        ));

        let doc = parse_str("He sits.\n= Not a synopsis.\n");
        assert!(matches!(doc.blocks.as_slice(), [Block::Action(_)]));
    }

    #[test]
    fn sections_nest_by_level() {
        let doc = parse_str(
            "# Act One\n\n= Setup.\n\n## Sequence A\n\nINT. HOUSE - DAY\n\n# Act Two\n\nBOB\nHi.\n",
        );
        let [Block::Section(act_one), Block::Section(act_two)] = doc.blocks.as_slice() else {
            panic!("expected two top-level sections");
        };
        assert_eq!(plain_text(&act_one.heading), "Act One");
        let [Block::Synopsis(synopsis), Block::Section(sequence)] = act_one.children.as_slice()
        else {
            panic!("unexpected children of act one");
        };
        assert_eq!(plain_text(&synopsis.content), "Setup.");
        assert_eq!(sequence.level, 2);
        assert_eq!(plain_text(&sequence.heading), "Sequence A");
        assert!(matches!(
            sequence.children.as_slice(),
            [Block::SceneHeading(_)]
        ));
        assert!(matches!(act_two.children.as_slice(), [Block::Dialogue(_)]));
    }

    #[test]
    fn skipped_levels_attach_to_the_nearest_shallower_section() {
        let doc = parse_str("# A\n\n### B\n\n## C\n");
        let [Block::Section(a)] = doc.blocks.as_slice() else {
            panic!("expected one top-level section");
        };
        let [Block::Section(b), Block::Section(c)] = a.children.as_slice() else {
            panic!("expected two child sections");
        };
        assert_eq!((b.level, c.level), (3, 2));
    }

    #[test]
    fn section_span_covers_its_last_descendant() {
        let doc = parse_str("# A\n\n## B\n\nHello.\n\n# C\n");
        let [Block::Section(a), Block::Section(_)] = doc.blocks.as_slice() else {
            panic!("expected two top-level sections");
        };
        assert_eq!(doc.source.slice(a.span), "# A\n\n## B\n\nHello.");
        assert_eq!(doc.source.slice(a.heading_span), "# A");
    }

    #[test]
    fn title_page_is_the_first_paragraph_only() {
        let doc = parse_str(
            "\nTitle: Big Fish\nAuthor: John August\n\nINT. A - DAY\n\nDraft date: 1/1/2000\n",
        );
        assert!(doc.title_page.is_some());
        assert_eq!(doc.blocks.len(), 2);
        assert!(matches!(doc.blocks[1], Block::Action(_)));
    }

    #[test]
    fn fade_in_is_not_a_title_page() {
        let doc = parse_str("FADE IN:\n\nINT. A - DAY\n");
        assert!(doc.title_page.is_none());
        assert_eq!(doc.blocks.len(), 2);
    }
}
