//! The document and its block structure.

use crate::diagnostics::{Diagnostic, Severity};
use crate::elements::{
    Action, Boneyard, Centered, Character, DialogueText, Inlines, Lyric, Note, PageBreak,
    Parenthetical, SceneHeading, Synopsis, Transition, Unknown,
};
use crate::source::{SourceFile, Span};

#[derive(Debug, Clone)]
pub struct Document {
    pub source: SourceFile,
    pub title_page: Option<TitlePage>,
    pub blocks: Vec<Block>,
    pub diagnostics: Vec<Diagnostic>,
}

impl Document {
    /// The number of blocks at every nesting level.
    pub fn block_count(&self) -> usize {
        count_blocks(&self.blocks)
    }

    /// The number of diagnostics with the given severity.
    pub fn diagnostic_count(&self, severity: Severity) -> usize {
        self.diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == severity)
            .count()
    }
}

fn count_blocks(blocks: &[Block]) -> usize {
    blocks
        .iter()
        .map(|block| match block {
            Block::Section(section) => 1 + count_blocks(&section.children),
            _ => 1,
        })
        .sum()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    SceneHeading(SceneHeading),
    Action(Action),
    Centered(Centered),
    Transition(Transition),
    Dialogue(DialogueBlock),
    DualDialogue(DualDialogue),
    Lyric(Lyric),
    Section(Section),
    Synopsis(Synopsis),
    PageBreak(PageBreak),
    Note(Note),
    Boneyard(Boneyard),
}

impl Block {
    pub fn span(&self) -> Span {
        match self {
            Block::SceneHeading(block) => block.span,
            Block::Action(block) => block.span,
            Block::Centered(block) => block.span,
            Block::Transition(block) => block.span,
            Block::Dialogue(block) => block.span,
            Block::DualDialogue(block) => block.span,
            Block::Lyric(block) => block.span,
            Block::Section(block) => block.span,
            Block::Synopsis(block) => block.span,
            Block::PageBreak(block) => block.span,
            Block::Note(block) => block.span,
            Block::Boneyard(block) => block.span,
        }
    }
}

/// A section heading and everything up to the next section of the same or a
/// shallower level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// The number of leading `#` characters.
    pub level: usize,
    pub heading: Inlines,
    /// The heading line only.
    pub heading_span: Span,
    pub children: Vec<Block>,
    /// The heading through the end of the last child.
    pub span: Span,
}

/// A character cue followed by its parentheticals and dialogue, in source order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogueBlock {
    pub character: Character,
    pub body: Vec<DialogueItem>,
    pub span: Span,
}

/// Two dialogue blocks spoken at the same time. The second cue ends in `^`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DualDialogue {
    pub first: DialogueBlock,
    pub second: DialogueBlock,
    /// The first cue through the end of the second block.
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogueItem {
    Parenthetical(Parenthetical),
    Dialogue(DialogueText),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitlePage {
    pub entries: Vec<TitleEntry>,
    /// Lines of the title page that fit neither a key nor a value.
    pub unrecognized: Vec<Unknown>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleEntry {
    /// The key as written, for example `Draft date`.
    pub key: String,
    pub key_span: Span,
    /// One value per line, whether inline or indented.
    pub values: Vec<TitleValue>,
    /// The key through the end of the last value.
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleValue {
    pub content: Inlines,
    pub span: Span,
}
