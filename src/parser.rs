//! Block classification.
//!
//! Source text is split into paragraphs (see `paragraph`). A line that holds
//! only boneyards counts as blank and becomes a boneyard block. A document's
//! first paragraph may be a title page. Within every other paragraph, leading
//! section, synopsis and page break lines are peeled off as blocks of their
//! own. A paragraph that holds only notes becomes one note block per note. A
//! paragraph whose lines are all `>text<` becomes one centered block per line.
//! The rest of the paragraph is classified by its first line.
//!
//! A first character `!`, `@`, `>` or `.` forces Action, character,
//! transition or scene heading. The forcing character is not part of the text.
//! A paragraph whose lines all start with `~` becomes one lyric block per line.
//!
//! A `^` at the end of a cue line marks the second speaker of dual dialogue.
//! It pairs with the dialogue block just before it, once all blocks are known.
//!
//! Leading spaces and tabs are ignored when classifying and are left out of
//! the text of every element except Action, which keeps them. Trailing
//! whitespace is ignored when classifying, except that a transition must end
//! exactly in `TO:`. Classification reads the raw line, including any notes
//! and boneyards on it.

use crate::boneyard::unterminated;
use crate::diagnostics::{Diagnostic, DiagnosticKind, Severity};
use crate::document::{Block, DialogueBlock, DialogueItem, Document, DualDialogue, Section};
use crate::elements::{
    Action, Boneyard, Centered, Character, DialogueText, Extension, Inline, Inlines, Lyric, Note,
    PageBreak, Parenthetical, SceneHeading, SceneNumber, Synopsis, Transition,
};
use crate::inline::{Indent, content_span, parse_inlines};
use crate::paragraph::{Chunk, lines_span, split_chunks};
use crate::source::{SourceFile, Span};
use crate::title_page::parse_title_page;

const SCENE_PREFIXES: [&str; 6] = ["INT./EXT", "INT/EXT", "INT", "EXT", "EST", "I/E"];

/// Parses a source file into a document. Never fails.
pub fn parse(source: SourceFile) -> Document {
    let mut diagnostics = unterminated(&source);
    let chunks = split_chunks(&source);

    let mut title_page = None;
    let mut title_chunk = None;
    let first_paragraph = chunks
        .iter()
        .enumerate()
        .find_map(|(index, chunk)| match chunk {
            Chunk::Paragraph(paragraph) => Some((index, paragraph)),
            Chunk::Boneyard(_) => None,
        });
    if let Some((index, paragraph)) = first_paragraph {
        title_page = parse_title_page(&source, paragraph.lines(), &mut diagnostics);
        if title_page.is_some() {
            title_chunk = Some(index);
        } else {
            warn_if_title_page_follows_markers(&source, paragraph.lines(), &mut diagnostics);
        }
    }

    let mut flat = Vec::new();
    for (index, chunk) in chunks.iter().enumerate() {
        if Some(index) == title_chunk {
            continue;
        }
        match chunk {
            Chunk::Paragraph(paragraph) => {
                parse_paragraph(&source, paragraph.lines(), &mut flat, &mut diagnostics);
            }
            Chunk::Boneyard(span) => flat.push(Block::Boneyard(Boneyard { span: *span })),
        }
    }
    let flat = pair_dual_dialogue(flat, &mut diagnostics);
    diagnostics.sort_by_key(|diagnostic| diagnostic.span.start);

    Document {
        blocks: nest_sections(flat),
        title_page,
        diagnostics,
        source,
    }
}

/// Joins each dialogue block whose cue ends in `^` to the block before it.
///
/// The block before must be dialogue without a caret of its own. Anything
/// else between them, such as a section or a boneyard, breaks the pair. A
/// caret that finds no partner leaves ordinary dialogue and a Warning.
fn pair_dual_dialogue(flat: Vec<Block>, diagnostics: &mut Vec<Diagnostic>) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::with_capacity(flat.len());
    for block in flat {
        let Block::Dialogue(second) = block else {
            blocks.push(block);
            continue;
        };
        let Some(marker) = second.character.dual_marker else {
            blocks.push(Block::Dialogue(second));
            continue;
        };
        match blocks.pop() {
            Some(Block::Dialogue(first)) if first.character.dual_marker.is_none() => {
                let span = Span::new(first.span.start, second.span.end);
                blocks.push(Block::DualDialogue(DualDialogue {
                    first,
                    second,
                    span,
                }));
            }
            previous => {
                blocks.extend(previous);
                diagnostics.push(Diagnostic {
                    severity: Severity::Warning,
                    kind: DiagnosticKind::Malformed,
                    message: "`^` marks dual dialogue but the block before is not dialogue \
                              without a `^`; treated as ordinary dialogue"
                        .to_owned(),
                    span: marker,
                });
                blocks.push(Block::Dialogue(second));
            }
        }
    }
    blocks
}

/// Warns when the first paragraph would be a title page if its leading
/// section, synopsis and page break lines were removed.
///
/// The spec says the title page is always the first thing in the document,
/// so the paragraph stays Action. The warning tells the author why.
fn warn_if_title_page_follows_markers(
    source: &SourceFile,
    lines: &[Span],
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut scratch = Vec::new();
    let skipped = lines
        .iter()
        .take_while(|&&line| parse_marker_line(source, line, &mut scratch).is_some())
        .count();
    let rest = &lines[skipped..];
    if skipped == 0 || rest.is_empty() {
        return;
    }
    if parse_title_page(source, rest, &mut Vec::new()).is_some() {
        diagnostics.push(Diagnostic {
            severity: Severity::Warning,
            kind: DiagnosticKind::Ambiguous,
            message: "title page keys follow a section, synopsis or page break line; \
                      the title page must be the first thing in the document, \
                      so they are treated as action"
                .to_owned(),
            span: lines_span(rest),
        });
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
        if let Some(block) = parse_marker_line(source, first, diagnostics) {
            blocks.push(block);
            lines = rest;
        } else if let Some(notes) = standalone_notes(source, lines) {
            blocks.extend(notes.into_iter().map(Block::Note));
            return;
        } else if let Some(centered) = centered_blocks(source, lines, diagnostics) {
            blocks.extend(centered);
            return;
        } else if let Some(lyrics) = lyric_blocks(source, lines, diagnostics) {
            blocks.extend(lyrics);
            return;
        } else {
            blocks.push(classify(source, lines, diagnostics));
            return;
        }
    }
}

/// The notes of a paragraph that holds nothing else.
fn standalone_notes(source: &SourceFile, lines: &[Span]) -> Option<Vec<Note>> {
    if !source
        .slice(content_span(source, lines[0]))
        .starts_with("[[")
    {
        return None;
    }
    let inlines = parse_inlines(source, lines, Indent::Ignore, &mut Vec::new());
    let mut notes = Vec::new();
    for inline in inlines {
        match inline {
            Inline::Note(note) => notes.push(note),
            Inline::LineBreak(_) => {}
            Inline::Text(run) if run.text.trim().is_empty() => {}
            _ => return None,
        }
    }
    Some(notes)
}

/// The text between the markers of a `>text<` line, trimmed.
fn centered_span(source: &SourceFile, line: Span) -> Option<Span> {
    let content = content_span(source, line);
    let text = source.slice(content).trim_end();
    if text.len() < 2 || !text.starts_with('>') || !text.ends_with('<') {
        return None;
    }
    let inner = &text[1..text.len() - 1];
    let lead = inner.len() - inner.trim_start().len();
    let start = content.start + 1 + lead;
    Some(Span::new(start, start + inner.trim().len()))
}

/// One centered block per line, if every line of the paragraph is centered.
fn centered_blocks(
    source: &SourceFile,
    lines: &[Span],
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Vec<Block>> {
    let inner_spans: Vec<Span> = lines
        .iter()
        .map(|&line| centered_span(source, line))
        .collect::<Option<_>>()?;
    let mut blocks = Vec::with_capacity(lines.len());
    for (&line, inner) in lines.iter().zip(inner_spans) {
        blocks.push(Block::Centered(Centered {
            content: parse_inlines(source, &[inner], Indent::Keep, diagnostics),
            span: line,
        }));
    }
    Some(blocks)
}

/// The text after the `~` of a lyric line, without leading blanks.
///
/// A `~` with nothing after it is not a lyric.
fn lyric_span(source: &SourceFile, line: Span) -> Option<Span> {
    if !source.slice(content_span(source, line)).starts_with('~') {
        return None;
    }
    let inner = after_marker(source, line);
    (!inner.is_empty()).then_some(inner)
}

/// One lyric block per line, if every line of the paragraph is a lyric.
fn lyric_blocks(
    source: &SourceFile,
    lines: &[Span],
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Vec<Block>> {
    let inner_spans: Vec<Span> = lines
        .iter()
        .map(|&line| lyric_span(source, line))
        .collect::<Option<_>>()?;
    let mut blocks = Vec::with_capacity(lines.len());
    for (&line, inner) in lines.iter().zip(inner_spans) {
        blocks.push(Block::Lyric(Lyric {
            content: parse_inlines(source, &[inner], Indent::Keep, diagnostics),
            span: line,
        }));
    }
    Some(blocks)
}

/// Recognizes a page break, synopsis or section line.
///
/// A section's `children` are empty here and filled in by `nest_sections`.
fn parse_marker_line(
    source: &SourceFile,
    line: Span,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Block> {
    let content = content_span(source, line);
    let text = source.slice(content);

    if is_page_break(text) {
        return Some(Block::PageBreak(PageBreak { span: line }));
    }
    if text.starts_with('=') {
        return Some(Block::Synopsis(Synopsis {
            content: marker_content(source, content, 1, diagnostics),
            span: line,
        }));
    }
    if text.starts_with('#') {
        let level = text.bytes().take_while(|&b| b == b'#').count();
        return Some(Block::Section(Section {
            level,
            heading: marker_content(source, content, level, diagnostics),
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
fn marker_content(
    source: &SourceFile,
    content: Span,
    marker_len: usize,
    diagnostics: &mut Vec<Diagnostic>,
) -> Inlines {
    let rest = Span::new(content.start + marker_len, content.end);
    let start = content_span(source, rest).start;
    if start == rest.end {
        return Vec::new();
    }
    parse_inlines(
        source,
        &[Span::new(start, rest.end)],
        Indent::Keep,
        diagnostics,
    )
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

/// The part of `line` after its first non-blank character, minus the blanks
/// that follow it. Used after a one-byte forcing marker.
fn after_marker(source: &SourceFile, line: Span) -> Span {
    let rest = Span::new(content_span(source, line).start + 1, line.end);
    content_span(source, rest)
}

fn classify(source: &SourceFile, lines: &[Span], diagnostics: &mut Vec<Diagnostic>) -> Block {
    let content = content_span(source, lines[0]);
    let raw = source.slice(content);
    let first = raw.trim_end();

    if first.starts_with('!') {
        let mut spans = lines.to_vec();
        spans[0] = Span::new(content.start + 1, lines[0].end);
        return Block::Action(Action {
            content: parse_inlines(source, &spans, Indent::Keep, diagnostics),
            span: lines_span(lines),
        });
    }

    if first.starts_with('@') {
        let character = parse_character(source, lines[0], true).filter(|_| lines.len() > 1);
        return match character {
            Some(character) => {
                Block::Dialogue(dialogue_block(source, lines, character, diagnostics))
            }
            None => Block::Action(action(source, lines, diagnostics)),
        };
    }

    if first.starts_with('>') {
        return if lines.len() == 1 {
            Block::Transition(Transition {
                content: parse_inlines(
                    source,
                    &[after_marker(source, lines[0])],
                    Indent::Keep,
                    diagnostics,
                ),
                span: lines_span(lines),
            })
        } else {
            Block::Action(action(source, lines, diagnostics))
        };
    }

    if first.starts_with('~') {
        // Not every line is a lyric, so the paragraph is Action.
        return Block::Action(action(source, lines, diagnostics));
    }

    let forced_heading = is_forced_scene_heading(first);
    if forced_heading || is_scene_heading(first) {
        if lines.len() == 1 {
            let text = if forced_heading {
                after_marker(source, lines[0])
            } else {
                content
            };
            return Block::SceneHeading(scene_heading(source, text, lines[0], diagnostics));
        }
        diagnostics.push(Diagnostic {
            severity: Severity::Warning,
            kind: DiagnosticKind::Ambiguous,
            message: "line looks like a scene heading but is not followed by a blank line; \
                      treated as action"
                .to_owned(),
            span: lines[0],
        });
        return Block::Action(action(source, lines, diagnostics));
    }

    if lines.len() == 1 {
        return if is_transition(raw) {
            Block::Transition(Transition {
                content: parse_inlines(source, lines, Indent::Ignore, diagnostics),
                span: lines_span(lines),
            })
        } else {
            Block::Action(action(source, lines, diagnostics))
        };
    }

    match parse_character(source, lines[0], false) {
        Some(character) => Block::Dialogue(dialogue_block(source, lines, character, diagnostics)),
        None => Block::Action(action(source, lines, diagnostics)),
    }
}

fn action(source: &SourceFile, lines: &[Span], diagnostics: &mut Vec<Diagnostic>) -> Action {
    Action {
        content: parse_inlines(source, lines, Indent::Keep, diagnostics),
        span: lines_span(lines),
    }
}

/// Builds a scene heading from its text span, which excludes any forcing `.`.
fn scene_heading(
    source: &SourceFile,
    text: Span,
    line: Span,
    diagnostics: &mut Vec<Diagnostic>,
) -> SceneHeading {
    let (heading, number) = split_scene_number(source, text);
    SceneHeading {
        content: parse_inlines(source, &[heading], Indent::Keep, diagnostics),
        number,
        span: line,
    }
}

/// Splits a trailing `#number#` off a heading.
///
/// The number is alphanumerics, dashes and periods, and follows a space or
/// tab. Without a number, the span comes back unchanged.
fn split_scene_number(source: &SourceFile, span: Span) -> (Span, Option<SceneNumber>) {
    let trimmed = source.slice(span).trim_end();
    let Some(body) = trimmed.strip_suffix('#') else {
        return (span, None);
    };
    let Some(open) = body.rfind('#') else {
        return (span, None);
    };
    let id = &body[open + 1..];
    let before = &body[..open];
    let valid = !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '.'))
        && before.ends_with([' ', '\t']);
    if !valid {
        return (span, None);
    }
    let heading = Span::new(span.start, span.start + before.trim_end().len());
    let number = SceneNumber {
        text: id.to_owned(),
        span: Span::new(span.start + open, span.start + trimmed.len()),
    };
    (heading, Some(number))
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

/// A single `.` followed by a letter or digit.
///
/// Expects a line without leading whitespace.
fn is_forced_scene_heading(line: &str) -> bool {
    line.strip_prefix('.')
        .and_then(|rest| rest.chars().next())
        .is_some_and(char::is_alphanumeric)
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

/// Parses a cue line: a name followed only by `(...)` groups.
///
/// An unforced name must be uppercase. A forced cue starts with `@` and may
/// have any non-empty name. A final `^`, with spaces allowed before it, is
/// the dual dialogue marker and is not part of the name.
fn parse_character(source: &SourceFile, line: Span, forced: bool) -> Option<Character> {
    let content = content_span(source, line);
    let trimmed = source.slice(content).trim_end();
    let (text, dual_marker) = match trimmed.strip_suffix('^') {
        Some(rest) => {
            let caret = content.start + rest.len();
            (rest.trim_end(), Some(Span::new(caret, caret + 1)))
        }
        None => (trimmed, None),
    };
    let marker = usize::from(forced);
    let name_end = text.find('(').unwrap_or(text.len()).max(marker);
    let name = text[marker..name_end].trim();
    let valid = if forced {
        !name.is_empty()
    } else {
        is_uppercase_text(name)
    };
    if !valid {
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
        dual_marker,
        span: line,
    })
}

fn dialogue_block(
    source: &SourceFile,
    lines: &[Span],
    character: Character,
    diagnostics: &mut Vec<Diagnostic>,
) -> DialogueBlock {
    let mut body = Vec::new();
    let mut pending: Vec<Span> = Vec::new();
    for &line in &lines[1..] {
        if is_parenthetical(source.slice(content_span(source, line))) {
            flush_dialogue(source, &mut pending, &mut body, diagnostics);
            body.push(DialogueItem::Parenthetical(Parenthetical {
                content: parse_inlines(source, &[line], Indent::Ignore, diagnostics),
                span: line,
            }));
        } else {
            pending.push(line);
        }
    }
    flush_dialogue(source, &mut pending, &mut body, diagnostics);
    DialogueBlock {
        character,
        body,
        span: lines_span(lines),
    }
}

/// Turns consecutive pending dialogue lines into one dialogue item.
fn flush_dialogue(
    source: &SourceFile,
    pending: &mut Vec<Span>,
    body: &mut Vec<DialogueItem>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if pending.is_empty() {
        return;
    }
    body.push(DialogueItem::Dialogue(DialogueText {
        content: parse_inlines(source, pending, Indent::Ignore, diagnostics),
        span: lines_span(pending),
    }));
    pending.clear();
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::elements::{Style, plain_text};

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

    #[test]
    fn title_keys_below_a_marker_line_stay_action_with_a_warning() {
        let doc = parse_str("# Title\nTitle: X\nAuthor: Y\n\nINT. A - DAY\n");
        assert!(doc.title_page.is_none());
        let [Block::Section(section)] = doc.blocks.as_slice() else {
            panic!("expected one section");
        };
        assert!(matches!(
            section.children.as_slice(),
            [Block::Action(_), Block::SceneHeading(_)]
        ));
        assert_eq!(doc.diagnostics.len(), 1);
        assert_eq!(doc.diagnostics[0].severity, Severity::Warning);
        assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::Ambiguous);
        assert_eq!(
            doc.source.slice(doc.diagnostics[0].span),
            "Title: X\nAuthor: Y"
        );
    }

    #[test]
    fn no_title_warning_without_a_leading_marker_or_in_later_paragraphs() {
        for text in [
            "Title: X\n",
            "# A\nHello there\n",
            "# A\n\nTitle: X\n",
            "He sits.\n# A\nTitle: X\n",
            "===\n",
        ] {
            assert!(parse_str(text).diagnostics.is_empty(), "{text:?}");
        }
    }

    #[test]
    fn unterminated_boneyard_is_literal_text_with_an_error() {
        let doc = parse_str("He /* waits.\n");
        let [Block::Action(action)] = doc.blocks.as_slice() else {
            panic!("expected one action");
        };
        assert_eq!(plain_text(&action.content), "He /* waits.");
        assert_eq!(doc.diagnostics.len(), 1);
        assert_eq!(doc.diagnostics[0].severity, Severity::Error);
        assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::Incomplete);
        assert_eq!(doc.source.slice(doc.diagnostics[0].span), "/*");
    }

    #[test]
    fn inline_boneyard_keeps_the_text_around_it() {
        let doc = parse_str("He /* x */waits.\n");
        let [Block::Action(action)] = doc.blocks.as_slice() else {
            panic!("expected one action");
        };
        let [
            Inline::Text(before),
            Inline::Boneyard(span),
            Inline::Text(after),
        ] = action.content.as_slice()
        else {
            panic!("expected text, boneyard, text");
        };
        assert_eq!(before.text, "He ");
        assert_eq!(doc.source.slice(*span), "/* x */");
        assert_eq!(after.text, "waits.");
        assert_eq!(plain_text(&action.content), "He waits.");
    }

    #[test]
    fn whole_line_boneyard_is_a_block_and_acts_as_a_blank_line() {
        let doc = parse_str("INT. A - DAY\n/* cut */\nHe sits.\n");
        assert!(matches!(
            doc.blocks.as_slice(),
            [Block::SceneHeading(_), Block::Boneyard(_), Block::Action(_)]
        ));
        assert!(doc.diagnostics.is_empty());
    }

    #[test]
    fn boneyard_spanning_blank_lines_does_not_split_a_paragraph() {
        let doc = parse_str("He /* a\n\nb */ sits.\nHe waits.\n");
        let [Block::Action(action)] = doc.blocks.as_slice() else {
            panic!("expected one action");
        };
        assert_eq!(plain_text(&action.content), "He  sits.\nHe waits.");
        assert!(doc.diagnostics.is_empty());
    }

    #[test]
    fn inline_note_keeps_its_text_and_span() {
        let doc = parse_str("He sits [[check this]] down.\n");
        let [Block::Action(action)] = doc.blocks.as_slice() else {
            panic!("expected one action");
        };
        let [Inline::Text(_), Inline::Note(note), Inline::Text(_)] = action.content.as_slice()
        else {
            panic!("expected text, note, text");
        };
        assert_eq!(note.text, "check this");
        assert_eq!(doc.source.slice(note.span), "[[check this]]");
    }

    #[test]
    fn note_may_span_lines_of_one_element() {
        let doc = parse_str("He sits [[one\ntwo]] down.\nThen leaves.\n");
        let [Block::Action(action)] = doc.blocks.as_slice() else {
            panic!("expected one action");
        };
        let [
            Inline::Text(_),
            Inline::Note(note),
            Inline::Text(_),
            Inline::LineBreak(_),
            Inline::Text(_),
        ] = action.content.as_slice()
        else {
            panic!("unexpected inlines");
        };
        assert_eq!(note.text, "one\ntwo");
        assert!(doc.diagnostics.is_empty());
    }

    #[test]
    fn whitespace_only_line_does_not_end_a_note() {
        let doc = parse_str("A [[one\n  \ntwo]] b\n");
        let [Block::Action(action)] = doc.blocks.as_slice() else {
            panic!("expected one action");
        };
        let [Inline::Text(_), Inline::Note(note), Inline::Text(_)] = action.content.as_slice()
        else {
            panic!("expected text, note, text");
        };
        assert_eq!(note.text, "one\n  \ntwo");
    }

    #[test]
    fn emphasis_and_escapes_in_action() {
        let Block::Action(action) = first_block("He *runs* \\*not\\* _fast_.\n") else {
            panic!("expected action");
        };
        assert_eq!(plain_text(&action.content), "He runs *not* fast.");
        let styled: Vec<&str> = action
            .content
            .iter()
            .filter_map(|inline| match inline {
                Inline::Text(run) if run.style != Style::default() => Some(run.text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(styled, ["runs", "fast"]);
    }

    #[test]
    fn emphasis_in_dialogue() {
        let Block::Dialogue(block) = first_block("BOB\n**Hi.**\n") else {
            panic!("expected dialogue");
        };
        let [DialogueItem::Dialogue(text)] = block.body.as_slice() else {
            panic!("expected one dialogue item");
        };
        assert!(matches!(
            text.content.as_slice(),
            [Inline::Text(run)] if run.style.bold && run.text == "Hi."
        ));
    }

    #[test]
    fn emphasis_never_crosses_a_line_break() {
        let Block::Action(action) = first_block("a *b\nc* d\n") else {
            panic!("expected action");
        };
        assert_eq!(plain_text(&action.content), "a *b\nc* d");
        assert!(action.content.iter().all(|inline| match inline {
            Inline::Text(run) => run.style == Style::default(),
            _ => true,
        }));
    }

    #[test]
    fn paragraph_of_only_notes_becomes_note_blocks() {
        let doc = parse_str("[[Rewrite this.]]\n\nHe sits.\n");
        let [Block::Note(note), Block::Action(_)] = doc.blocks.as_slice() else {
            panic!("expected note then action");
        };
        assert_eq!(note.text, "Rewrite this.");

        let doc = parse_str("[[a]]\n[[b]]\n");
        assert!(matches!(
            doc.blocks.as_slice(),
            [Block::Note(_), Block::Note(_)]
        ));

        let doc = parse_str("[[a]] text\n");
        assert!(matches!(doc.blocks.as_slice(), [Block::Action(_)]));
    }

    #[test]
    fn unterminated_note_stays_text_with_a_warning() {
        let doc = parse_str("He sits [[oops\n\nMore.\n");
        let [Block::Action(first), Block::Action(_)] = doc.blocks.as_slice() else {
            panic!("expected two actions");
        };
        assert_eq!(plain_text(&first.content), "He sits [[oops");
        assert_eq!(doc.diagnostics.len(), 1);
        assert_eq!(doc.diagnostics[0].severity, Severity::Warning);
        assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::Incomplete);
        assert_eq!(doc.source.slice(doc.diagnostics[0].span), "[[");
    }

    #[test]
    fn forced_scene_heading_needs_a_letter_or_digit_after_the_dot() {
        let Block::SceneHeading(heading) = first_block(".SNIPER SCOPE POV\n") else {
            panic!("expected scene heading");
        };
        assert_eq!(plain_text(&heading.content), "SNIPER SCOPE POV");
        assert!(matches!(first_block(".5 miles\n"), Block::SceneHeading(_)));
        for text in ["..\n", "...\n", ". x\n", ".\n"] {
            assert!(matches!(first_block(text), Block::Action(_)), "{text:?}");
        }
    }

    #[test]
    fn forced_heading_in_a_longer_paragraph_is_action_with_a_warning() {
        let doc = parse_str(".A PLACE\nHe waits.\n");
        let [Block::Action(action)] = doc.blocks.as_slice() else {
            panic!("expected one action");
        };
        assert_eq!(plain_text(&action.content), ".A PLACE\nHe waits.");
        assert_eq!(doc.diagnostics.len(), 1);
        assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::Ambiguous);
    }

    #[test]
    fn forced_action_drops_only_the_bang() {
        let doc = parse_str("!INT. NOT A HEADING\n");
        let [Block::Action(action)] = doc.blocks.as_slice() else {
            panic!("expected one action");
        };
        assert_eq!(plain_text(&action.content), "INT. NOT A HEADING");
        assert_eq!(doc.source.slice(action.span), "!INT. NOT A HEADING");

        let Block::Action(spaced) = first_block("!  keep\n") else {
            panic!("expected action");
        };
        assert_eq!(plain_text(&spaced.content), "  keep");

        let Block::Action(cue) = first_block("!BOB\nHi.\n") else {
            panic!("expected action");
        };
        assert_eq!(plain_text(&cue.content), "BOB\nHi.");

        assert!(matches!(first_block("!CUT TO:\n"), Block::Action(_)));
    }

    #[test]
    fn forced_character_allows_any_case_and_extensions() {
        let Block::Dialogue(block) = first_block("@McCLANE\nYippee.\n") else {
            panic!("expected dialogue");
        };
        assert_eq!(block.character.name, "McCLANE");
        assert!(block.character.extensions.is_empty());

        let doc = parse_str("@Bob (V.O.)\nHi.\n");
        let [Block::Dialogue(block)] = doc.blocks.as_slice() else {
            panic!("expected dialogue");
        };
        assert_eq!(block.character.name, "Bob");
        assert_eq!(block.character.extensions[0].text, "V.O.");
        assert_eq!(doc.source.slice(block.character.span), "@Bob (V.O.)");

        let Block::Action(alone) = first_block("@BOB\n") else {
            panic!("expected action");
        };
        assert_eq!(plain_text(&alone.content), "@BOB");
    }

    #[test]
    fn forced_transition_drops_the_arrow() {
        let Block::Transition(transition) = first_block("> FADE OUT.\n") else {
            panic!("expected transition");
        };
        assert_eq!(plain_text(&transition.content), "FADE OUT.");

        let Block::Action(two_lines) = first_block("> a\nb\n") else {
            panic!("expected action");
        };
        assert_eq!(plain_text(&two_lines.content), "> a\nb");
    }

    #[test]
    fn centered_lines_become_one_block_each() {
        let doc = parse_str(">THE END<\n");
        let [Block::Centered(centered)] = doc.blocks.as_slice() else {
            panic!("expected one centered block");
        };
        let [Inline::Text(run)] = centered.content.as_slice() else {
            panic!("expected one run");
        };
        assert_eq!(doc.source.slice(run.span), "THE END");
        assert_eq!(doc.source.slice(centered.span), ">THE END<");

        let doc = parse_str("> a <\n> b <\n");
        let [Block::Centered(a), Block::Centered(b)] = doc.blocks.as_slice() else {
            panic!("expected two centered blocks");
        };
        assert_eq!(plain_text(&a.content), "a");
        assert_eq!(plain_text(&b.content), "b");

        assert!(matches!(first_block(">a<\nb\n"), Block::Action(_)));
        assert!(matches!(first_block("> a\n"), Block::Transition(_)));
    }

    #[test]
    fn caret_pairs_two_dialogue_blocks_into_dual_dialogue() {
        let text = "BRICK\nScrew retirement.\n\nSTEEL ^\nScrew retirement.\n";
        let doc = parse_str(text);
        let [Block::DualDialogue(dual)] = doc.blocks.as_slice() else {
            panic!("expected one dual dialogue block");
        };
        assert_eq!(dual.first.character.name, "BRICK");
        assert!(dual.first.character.dual_marker.is_none());
        assert_eq!(dual.second.character.name, "STEEL");
        let marker = dual.second.character.dual_marker.expect("caret");
        assert_eq!(doc.source.slice(marker), "^");
        assert_eq!(doc.source.slice(dual.second.character.span), "STEEL ^");
        assert_eq!(doc.source.slice(dual.span), text.trim_end());
        assert!(doc.diagnostics.is_empty());
    }

    #[test]
    fn caret_follows_extensions_and_any_spaces_and_works_on_forced_cues() {
        for (text, name) in [
            ("A\nx\n\nB (V.O.)  ^\ny\n", "B"),
            ("A\nx\n\nB^\ny\n", "B"),
            ("A\nx\n\n@Bob ^\ny\n", "Bob"),
            ("@Al\nx\n\n@Bob\t^\ny\n", "Bob"),
        ] {
            let doc = parse_str(text);
            let [Block::DualDialogue(dual)] = doc.blocks.as_slice() else {
                panic!("expected dual dialogue for {text:?}");
            };
            assert_eq!(dual.second.character.name, name, "{text:?}");
            assert!(doc.diagnostics.is_empty(), "{text:?}");
        }
        let doc = parse_str("A\nx\n\nB (V.O.) ^\ny\n");
        let [Block::DualDialogue(dual)] = doc.blocks.as_slice() else {
            panic!("expected dual dialogue");
        };
        assert_eq!(dual.second.character.extensions.len(), 1);
    }

    #[test]
    fn caret_without_a_partner_is_ordinary_dialogue_with_a_warning() {
        for text in [
            "BOB ^\nHi.\n",
            "He sits.\n\nBOB ^\nHi.\n",
            "A\nx\n/* c */\nBOB ^\nHi.\n",
            "A\nx\n\n# S\nBOB ^\nHi.\n",
        ] {
            let doc = parse_str(text);
            assert_eq!(doc.diagnostics.len(), 1, "{text:?}");
            let diagnostic = &doc.diagnostics[0];
            assert_eq!(diagnostic.severity, Severity::Warning, "{text:?}");
            assert_eq!(diagnostic.kind, DiagnosticKind::Malformed, "{text:?}");
            assert_eq!(doc.source.slice(diagnostic.span), "^", "{text:?}");
            assert!(
                !doc.blocks
                    .iter()
                    .any(|block| matches!(block, Block::DualDialogue(_))),
                "{text:?}"
            );
        }
        let Block::Dialogue(block) = first_block("BOB ^\nHi.\n") else {
            panic!("expected dialogue");
        };
        assert_eq!(block.character.name, "BOB");
    }

    #[test]
    fn a_third_caret_block_is_ordinary_dialogue_with_a_warning() {
        let doc = parse_str("A\nx\n\nB ^\ny\n\nC ^\nz\n\nD ^\nw\n");
        let [
            Block::DualDialogue(_),
            Block::Dialogue(third),
            Block::Dialogue(fourth),
        ] = doc.blocks.as_slice()
        else {
            panic!("expected dual then two dialogue blocks");
        };
        assert_eq!(third.character.name, "C");
        assert_eq!(fourth.character.name, "D");
        assert_eq!(doc.diagnostics.len(), 2);
    }

    #[test]
    fn dual_dialogue_nests_inside_sections() {
        let doc = parse_str("# S\n\nA\nx\n\nB ^\ny\n");
        let [Block::Section(section)] = doc.blocks.as_slice() else {
            panic!("expected one section");
        };
        assert!(matches!(
            section.children.as_slice(),
            [Block::DualDialogue(_)]
        ));
        assert_eq!(doc.source.slice(section.span), "# S\n\nA\nx\n\nB ^\ny");
    }

    #[test]
    fn tilde_lines_become_one_lyric_each() {
        let doc = parse_str("~Willy Wonka!\n  ~ *Willy* Wonka!\n");
        let [Block::Lyric(a), Block::Lyric(b)] = doc.blocks.as_slice() else {
            panic!("expected two lyrics");
        };
        assert_eq!(plain_text(&a.content), "Willy Wonka!");
        assert_eq!(doc.source.slice(a.span), "~Willy Wonka!");
        assert_eq!(plain_text(&b.content), "Willy Wonka!");
        assert_eq!(doc.source.slice(b.span), "  ~ *Willy* Wonka!");
        assert!(matches!(&b.content[0], Inline::Text(run) if run.style.italic));
        assert!(doc.diagnostics.is_empty());
    }

    #[test]
    fn mixed_or_empty_tilde_paragraphs_stay_action() {
        for text in ["~LA LA\nsome line\n", "some line\n~la\n", "~\n", "~ \n"] {
            assert!(matches!(first_block(text), Block::Action(_)), "{text:?}");
        }
        let Block::Action(action) = first_block("~LA LA\nsome line\n") else {
            panic!("expected action");
        };
        assert_eq!(plain_text(&action.content), "~LA LA\nsome line");
    }

    #[test]
    fn scene_number_is_split_off_the_heading() {
        let doc = parse_str("INT. A - DAY #1A#\n");
        let [Block::SceneHeading(heading)] = doc.blocks.as_slice() else {
            panic!("expected scene heading");
        };
        assert_eq!(plain_text(&heading.content), "INT. A - DAY");
        let number = heading.number.as_ref().expect("scene number");
        assert_eq!(number.text, "1A");
        assert_eq!(doc.source.slice(number.span), "#1A#");

        let doc = parse_str(".A PLACE #2-b.#\n");
        let [Block::SceneHeading(heading)] = doc.blocks.as_slice() else {
            panic!("expected scene heading");
        };
        assert_eq!(plain_text(&heading.content), "A PLACE");
        assert_eq!(heading.number.as_ref().expect("number").text, "2-b.");
    }

    #[test]
    fn malformed_scene_numbers_stay_in_the_heading() {
        for text in [
            "INT. A #1 2#\n",
            "INT. A#1#\n",
            "INT. A ##\n",
            "INT. A #1\n",
        ] {
            let Block::SceneHeading(heading) = first_block(text) else {
                panic!("expected scene heading for {text:?}");
            };
            assert!(heading.number.is_none(), "{text:?}");
            assert_eq!(plain_text(&heading.content), text.trim_end(), "{text:?}");
        }
    }

    #[test]
    fn emphasis_and_notes_work_in_section_and_synopsis_text() {
        let Block::Section(section) = first_block("# The *Big* Fish\n") else {
            panic!("expected section");
        };
        assert_eq!(plain_text(&section.heading), "The Big Fish");
        assert!(matches!(&section.heading[1], Inline::Text(run) if run.style.italic));

        let doc = parse_str("= Meets [[check]] her\n");
        let Block::Synopsis(synopsis) = &doc.blocks[0] else {
            panic!("expected synopsis");
        };
        assert!(matches!(&synopsis.content[1], Inline::Note(_)));
        assert_eq!(plain_text(&synopsis.content), "Meets  her");
        assert!(doc.diagnostics.is_empty());
    }

    #[test]
    fn unclosed_note_in_a_marker_line_warns_once() {
        let doc = parse_str("# A [[b\n");
        assert_eq!(doc.diagnostics.len(), 1);
        assert_eq!(doc.diagnostics[0].severity, Severity::Warning);
        assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::Incomplete);
    }
}
