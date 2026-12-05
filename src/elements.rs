use crate::source::{SourceFile, Span};

/// Inline emphasis state of one text run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

/// A run of text sharing one style.
///
/// `text` holds the content exactly as written in the source for now.
/// `span` is the source range the run came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextRun {
    pub text: String,
    pub style: Style,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    Text(TextRun),
    /// The line terminator between two lines of one element.
    LineBreak(Span),
    /// An editorial note, `[[...]]`.
    Note(Note),
    /// A boneyard, `/* ... */`, markers included. Ignored in output.
    Boneyard(Span),
}

pub type Inlines = Vec<Inline>;

/// Normalized text of an inline sequence, with line breaks as `\n`.
/// Notes and boneyards are left out.
pub fn plain_text(inlines: &[Inline]) -> String {
    let mut text = String::new();
    for inline in inlines {
        match inline {
            Inline::Text(run) => text.push_str(&run.text),
            Inline::LineBreak(_) => text.push('\n'),
            Inline::Note(_) | Inline::Boneyard(_) => {}
        }
    }
    text
}

/// An editorial note, as written in the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// The text between `[[` and `]]`, as written.
    pub text: String,
    /// The range including the brackets.
    pub span: Span,
}

/// A boneyard that fills whole lines on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Boneyard {
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneHeading {
    pub content: Inlines,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub content: Inlines,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    pub content: Inlines,
    pub span: Span,
}

/// A parenthesized character extension such as `(V.O.)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extension {
    /// The text between the parentheses.
    pub text: String,
    /// The range including the parentheses.
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Character {
    /// The name only, without extensions.
    pub name: String,
    pub extensions: Vec<Extension>,
    /// The whole cue line.
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parenthetical {
    pub content: Inlines,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogueText {
    pub content: Inlines,
    pub span: Span,
}

/// One unstyled text run covering `span`.
///
/// Placeholder until inline parsing arrives in a later stage.
pub(crate) fn raw_inlines(source: &SourceFile, span: Span) -> Inlines {
    vec![Inline::Text(TextRun {
        text: source.slice(span).to_owned(),
        style: Style::default(),
        span,
    })]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Synopsis {
    pub content: Inlines,
    /// The whole line, including the `=` marker.
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageBreak {
    pub span: Span,
}

/// Content that cannot be placed and has no Action fallback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unknown {
    pub span: Span,
}
