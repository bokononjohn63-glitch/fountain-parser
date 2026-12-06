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

/// Peels leading marker lines off a paragraph, then parses the rest.
fn parse_paragraph(
    source: &SourceFile,
    mut lines: &[Span],
    blocks: &mut Vec<Block>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    while let Some((&first, rest)) = lines.split_first() {
        let Some(block) = parse_marker_line(source, first, diagnostics) else {
            parse_body(source, lines, blocks, diagnostics);
            return;
        };
        blocks.push(block);
        lines = rest;
    }
}

/// Parses lines that start with no marker: a paragraph of notes, centered
/// lines or lyrics, or else one classified block.
fn parse_body(
    source: &SourceFile,
    lines: &[Span],
    blocks: &mut Vec<Block>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if let Some(notes) = standalone_notes(source, lines) {
        blocks.extend(notes.into_iter().map(Block::Note));
    } else if let Some(centered) = centered_blocks(source, lines, diagnostics) {
        blocks.extend(centered);
    } else if let Some(lyrics) = lyric_blocks(source, lines, diagnostics) {
        blocks.extend(lyrics);
    } else {
        blocks.push(classify(source, lines, diagnostics));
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

/// Pairs every line with the inner span that `pick` finds on it. Returns
/// `None` unless `pick` finds one on every line.
fn inner_spans(lines: &[Span], pick: impl Fn(Span) -> Option<Span>) -> Option<Vec<(Span, Span)>> {
    lines
        .iter()
        .map(|&line| Some((line, pick(line)?)))
        .collect()
}

/// One centered block per line, if every line of the paragraph is centered.
fn centered_blocks(
    source: &SourceFile,
    lines: &[Span],
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Vec<Block>> {
    let pairs = inner_spans(lines, |line| centered_span(source, line))?;
    Some(
        pairs
            .into_iter()
            .map(|(line, inner)| {
                Block::Centered(Centered {
                    content: parse_inlines(source, &[inner], Indent::Keep, diagnostics),
                    span: line,
                })
            })
            .collect(),
    )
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
    let pairs = inner_spans(lines, |line| lyric_span(source, line))?;
    Some(
        pairs
            .into_iter()
            .map(|(line, inner)| {
                Block::Lyric(Lyric {
                    content: parse_inlines(source, &[inner], Indent::Keep, diagnostics),
                    span: line,
                })
            })
            .collect(),
    )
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
mod tests;
