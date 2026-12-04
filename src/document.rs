use crate::diagnostics::Diagnostic;
use crate::elements::{Action, Character, DialogueText, Parenthetical, SceneHeading, Transition};
use crate::source::{SourceFile, Span};

#[derive(Debug, Clone)]
pub struct Document {
    pub source: SourceFile,
    pub blocks: Vec<Block>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    SceneHeading(SceneHeading),
    Action(Action),
    Transition(Transition),
    Dialogue(DialogueBlock),
}

impl Block {
    pub fn span(&self) -> Span {
        match self {
            Block::SceneHeading(block) => block.span,
            Block::Action(block) => block.span,
            Block::Transition(block) => block.span,
            Block::Dialogue(block) => block.span,
        }
    }
}

/// A character cue followed by its parentheticals and dialogue, in source order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogueBlock {
    pub character: Character,
    pub body: Vec<DialogueItem>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogueItem {
    Parenthetical(Parenthetical),
    Dialogue(DialogueText),
}
