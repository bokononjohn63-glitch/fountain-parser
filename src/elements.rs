use crate::source::{SourceFile, Span};

/// Inline emphasis state of one text run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

impl Style {
    /// The active flags as letters, in the order `b`, `i`, `u`.
    pub fn tag(self) -> String {
        let mut tag = String::new();
        if self.bold {
            tag.push('b');
        }
        if self.italic {
            tag.push('i');
        }
        if self.underline {
            tag.push('u');
        }
        tag
    }
}

/// Text with every tab replaced by four spaces, as the spec says for Action.
///
/// Run text keeps tabs as written, so consumers call this when they need
/// the normalized form.
pub fn expand_tabs(text: &str) -> String {
    text.replace('\t', "    ")
}

/// A run of text sharing one style.
///
/// `text` is the content with emphasis markers and escape backslashes
/// removed. Tabs are kept as written. `span` is the source range the run
/// came from. For a styled run it covers the content only. For an escaped
/// character it includes the backslash.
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
    /// The heading text, without a forcing `.` and without the scene number.
    pub content: Inlines,
    pub number: Option<SceneNumber>,
    pub span: Span,
}

/// A scene number such as `#1A#` at the end of a scene heading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneNumber {
    /// The text between the `#` characters.
    pub text: String,
    /// The range including both `#` characters.
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub content: Inlines,
    pub span: Span,
}

/// One centered line, `>text<`. The spec treats centered text as Action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Centered {
    /// The text between the markers, trimmed.
    pub content: Inlines,
    /// The whole line, markers included.
    pub span: Span,
}

/// One lyric line, `~text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lyric {
    /// The text after the `~`, without leading blanks.
    pub content: Inlines,
    /// The whole line, the `~` included.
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
    /// The name only, without a forcing `@`, extensions or dual dialogue caret.
    pub name: String,
    pub extensions: Vec<Extension>,
    /// The `^` that ends the cue line of the second speaker in dual dialogue.
    pub dual_marker: Option<Span>,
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
/// Placeholder until inline parsing reaches section, synopsis and title page
/// text.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_become_four_spaces() {
        assert_eq!(expand_tabs("\ta\tb"), "    a    b");
    }

    #[test]
    fn style_tag_lists_active_flags() {
        let style = Style {
            bold: true,
            italic: false,
            underline: true,
        };
        assert_eq!(style.tag(), "bu");
        assert_eq!(Style::default().tag(), "");
    }
}
