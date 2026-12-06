//! Human-readable terminal rendering of a parsed document.

use std::fmt::Write as _;

use crate::diagnostics::Severity;
use crate::document::{Block, DialogueBlock, DialogueItem, Document, Section, TitlePage};
use crate::elements::Inline;
use crate::source::{SourceFile, Span};

/// Renders `line:column-line:column`. The end is exclusive.
fn range(source: &SourceFile, span: Span) -> String {
    let start = source.position(span.start);
    let end = source.position(span.end);
    format!(
        "{}:{}-{}:{}",
        start.line, start.column, end.line, end.column
    )
}

/// Text of an inline sequence for the tree. Styled runs appear as
/// `{tag|text}`. Notes and boneyards appear as written, so the tree shows
/// everything in the source.
fn display_text(source: &SourceFile, content: &[Inline]) -> String {
    let mut text = String::new();
    for inline in content {
        match inline {
            Inline::Text(run) => {
                let tag = run.style.tag();
                if tag.is_empty() {
                    text.push_str(&run.text);
                } else {
                    let _ = write!(text, "{{{tag}|{}}}", run.text);
                }
            }
            Inline::LineBreak(_) => text.push('\n'),
            Inline::Note(note) => text.push_str(source.slice(note.span)),
            Inline::Boneyard(span) => text.push_str(source.slice(*span)),
        }
    }
    text
}

struct Renderer<'a> {
    source: &'a SourceFile,
    out: String,
}

impl Renderer<'_> {
    fn node(&mut self, depth: usize, label: &str, span: Span, text: Option<&str>) {
        let indent = "  ".repeat(depth);
        let location = range(self.source, span);
        let _ = write!(self.out, "{indent}{label} {location}");
        if let Some(text) = text {
            let _ = write!(self.out, " {text:?}");
        }
        self.out.push('\n');
    }

    fn text_node(&mut self, depth: usize, label: &str, span: Span, content: &[Inline]) {
        let text = display_text(self.source, content);
        self.node(depth, label, span, Some(text.as_str()));
    }

    fn title_page(&mut self, depth: usize, page: &TitlePage) {
        self.node(depth, "TitlePage", page.span, None);
        for entry in &page.entries {
            self.node(
                depth + 1,
                "TitleEntry",
                entry.span,
                Some(entry.key.as_str()),
            );
            for value in &entry.values {
                self.text_node(depth + 2, "Value", value.span, &value.content);
            }
        }
        for unknown in &page.unrecognized {
            self.node(depth + 1, "Unknown", unknown.span, None);
        }
    }

    fn block(&mut self, depth: usize, block: &Block) {
        match block {
            Block::SceneHeading(b) => {
                self.text_node(depth, "SceneHeading", b.span, &b.content);
                if let Some(number) = &b.number {
                    self.node(
                        depth + 1,
                        "SceneNumber",
                        number.span,
                        Some(number.text.as_str()),
                    );
                }
            }
            Block::Action(b) => self.text_node(depth, "Action", b.span, &b.content),
            Block::Centered(b) => self.text_node(depth, "Centered", b.span, &b.content),
            Block::Transition(b) => self.text_node(depth, "Transition", b.span, &b.content),
            Block::Dialogue(b) => self.dialogue(depth, b),
            Block::DualDialogue(b) => {
                self.node(depth, "DualDialogue", b.span, None);
                self.dialogue(depth + 1, &b.first);
                self.dialogue(depth + 1, &b.second);
            }
            Block::Lyric(b) => self.text_node(depth, "Lyric", b.span, &b.content),
            Block::Section(b) => self.section(depth, b),
            Block::Synopsis(b) => self.text_node(depth, "Synopsis", b.span, &b.content),
            Block::PageBreak(b) => self.node(depth, "PageBreak", b.span, None),
            Block::Note(b) => self.node(depth, "Note", b.span, Some(b.text.as_str())),
            Block::Boneyard(b) => self.node(depth, "Boneyard", b.span, None),
        }
    }

    fn section(&mut self, depth: usize, section: &Section) {
        let label = format!("Section({})", section.level);
        self.text_node(depth, &label, section.span, &section.heading);
        for child in &section.children {
            self.block(depth + 1, child);
        }
    }

    fn dialogue(&mut self, depth: usize, block: &DialogueBlock) {
        self.node(depth, "DialogueBlock", block.span, None);
        let character = &block.character;
        self.node(
            depth + 1,
            "Character",
            character.span,
            Some(character.name.as_str()),
        );
        for extension in &character.extensions {
            self.node(
                depth + 2,
                "Extension",
                extension.span,
                Some(extension.text.as_str()),
            );
        }
        for item in &block.body {
            match item {
                DialogueItem::Parenthetical(p) => {
                    self.text_node(depth + 1, "Parenthetical", p.span, &p.content);
                }
                DialogueItem::Dialogue(d) => {
                    self.text_node(depth + 1, "Dialogue", d.span, &d.content);
                }
            }
        }
    }
}

/// Counts blocks at every nesting level.
fn count_blocks(blocks: &[Block]) -> usize {
    blocks
        .iter()
        .map(|block| match block {
            Block::Section(section) => 1 + count_blocks(&section.children),
            _ => 1,
        })
        .sum()
}

/// Renders file information, the document tree, diagnostics and a summary.
pub fn render(document: &Document) -> String {
    let source = &document.source;
    let mut renderer = Renderer {
        source,
        out: String::new(),
    };

    let _ = writeln!(renderer.out, "file: {}", source.path().display());
    let _ = writeln!(renderer.out, "bytes: {}", source.text().len());
    let _ = writeln!(renderer.out, "lines: {}", source.line_count());

    if let Some(page) = &document.title_page {
        renderer.out.push('\n');
        renderer.title_page(0, page);
    }

    renderer.out.push_str("\nDocument\n");
    for block in &document.blocks {
        renderer.block(1, block);
    }

    let _ = writeln!(
        renderer.out,
        "\nDiagnostics ({})",
        document.diagnostics.len()
    );
    for diagnostic in &document.diagnostics {
        let location = range(source, diagnostic.span);
        let _ = writeln!(
            renderer.out,
            "  {} ({}) {}: {}",
            diagnostic.severity.as_str(),
            diagnostic.kind.as_str(),
            location,
            diagnostic.message
        );
    }

    let count = |severity: Severity| {
        document
            .diagnostics
            .iter()
            .filter(|d| d.severity == severity)
            .count()
    };
    let _ = writeln!(
        renderer.out,
        "\nSummary: blocks={} errors={} warnings={}",
        count_blocks(&document.blocks),
        count(Severity::Error),
        count(Severity::Warning)
    );
    renderer.out
}
