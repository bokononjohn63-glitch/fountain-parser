//! Inline emphasis and escapes.
//!
//! Works on one text segment: the text of one line between notes and
//! boneyards, so emphasis never crosses a line break. `*` is italic, `**`
//! bold, `***` both, `_` underline. An opener must not be followed by
//! whitespace and a closer must not be preceded by whitespace. A marker pairs
//! only with a marker of the same kind and length. `_` does not act inside a
//! word. A backslash before ASCII punctuation escapes it. Unpaired markers
//! stay literal text.

use crate::elements::{Inline, Inlines, Style, TextRun};
use crate::source::Span;

/// The longest run of `*` that counts as a marker.
const MAX_STARS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Literal,
    Open,
    Close,
}

#[derive(Debug, Clone, Copy)]
struct Delim {
    ch: u8,
    count: usize,
    span: Span,
    can_open: bool,
    can_close: bool,
    role: Role,
}

#[derive(Debug, Clone, Copy)]
enum Token {
    /// Literal source text.
    Text(Span),
    /// A backslash and the character it escapes.
    Escaped(Span),
    Delim(Delim),
}

/// Parses `text[from..to]` and appends the runs to `out`.
pub(crate) fn parse_emphasis(text: &str, from: usize, to: usize, out: &mut Inlines) {
    let mut tokens = tokenize(text, from, to);
    match_delimiters(&mut tokens);

    let mut depth = [0u32; 3];
    let mut can_merge = false;
    for token in tokens {
        match token {
            Token::Text(span) => {
                let content = &text[span.start..span.end];
                push_run(out, content, span, style(depth), can_merge);
                can_merge = true;
            }
            Token::Escaped(span) => {
                let content = &text[span.start + 1..span.end];
                push_run(out, content, span, style(depth), false);
                can_merge = false;
            }
            Token::Delim(delim) => match delim.role {
                Role::Literal => {
                    let content = &text[delim.span.start..delim.span.end];
                    push_run(out, content, delim.span, style(depth), can_merge);
                    can_merge = true;
                }
                Role::Open => shift(&mut depth, delim, true),
                Role::Close => shift(&mut depth, delim, false),
            },
        }
    }
}

fn tokenize(text: &str, from: usize, to: usize) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut literal = from;
    let mut pos = from;
    while let Some(ch) = text[pos..to].chars().next() {
        match ch {
            '\\' => {
                let next = pos + 1;
                match text[next..to].chars().next() {
                    Some(escaped) if escaped.is_ascii_punctuation() => {
                        push_literal(&mut tokens, literal, pos);
                        let end = next + escaped.len_utf8();
                        tokens.push(Token::Escaped(Span::new(pos, end)));
                        pos = end;
                        literal = end;
                    }
                    _ => pos = next,
                }
            }
            '*' | '_' => {
                let marker = ch as u8;
                let count = text[pos..to].bytes().take_while(|&b| b == marker).count();
                let end = pos + count;
                let valid = if marker == b'*' {
                    count <= MAX_STARS
                } else {
                    count == 1
                };
                if valid {
                    push_literal(&mut tokens, literal, pos);
                    tokens.push(Token::Delim(delim(text, from, to, marker, pos, end)));
                    literal = end;
                }
                pos = end;
            }
            _ => pos += ch.len_utf8(),
        }
    }
    push_literal(&mut tokens, literal, to);
    tokens
}

fn push_literal(tokens: &mut Vec<Token>, start: usize, end: usize) {
    if start < end {
        tokens.push(Token::Text(Span::new(start, end)));
    }
}

fn delim(text: &str, from: usize, to: usize, ch: u8, start: usize, end: usize) -> Delim {
    let before = text[from..start].chars().next_back();
    let after = text[end..to].chars().next();
    let mut can_open = after.is_some_and(|c| !c.is_whitespace());
    let mut can_close = before.is_some_and(|c| !c.is_whitespace());
    if ch == b'_' {
        can_open &= before.is_none_or(|c| !c.is_alphanumeric());
        can_close &= after.is_none_or(|c| !c.is_alphanumeric());
    }
    Delim {
        ch,
        count: end - start,
        span: Span::new(start, end),
        can_open,
        can_close,
        role: Role::Literal,
    }
}

/// Pairs each closer with the nearest opener of the same kind and length.
/// Openers between the two are dropped and stay literal.
fn match_delimiters(tokens: &mut [Token]) {
    let mut open: Vec<usize> = Vec::new();
    for index in 0..tokens.len() {
        let Token::Delim(current) = tokens[index] else {
            continue;
        };
        if current.can_close {
            let found = open.iter().rposition(|&other| {
                matches!(
                    tokens[other],
                    Token::Delim(d) if d.ch == current.ch && d.count == current.count
                )
            });
            if let Some(position) = found {
                let opener = open[position];
                open.truncate(position);
                set_role(&mut tokens[opener], Role::Open);
                set_role(&mut tokens[index], Role::Close);
                continue;
            }
        }
        if current.can_open {
            open.push(index);
        }
    }
}

fn set_role(token: &mut Token, role: Role) {
    if let Token::Delim(delim) = token {
        delim.role = role;
    }
}

/// Opens or closes the styles a marker stands for. Depths count nesting.
fn shift(depth: &mut [u32; 3], delim: Delim, open: bool) {
    let affected = match (delim.ch, delim.count) {
        (b'_', _) => [false, false, true],
        (_, 1) => [false, true, false],
        (_, 2) => [true, false, false],
        _ => [true, true, false],
    };
    for (slot, on) in depth.iter_mut().zip(affected) {
        if on {
            *slot = if open {
                *slot + 1
            } else {
                slot.saturating_sub(1)
            };
        }
    }
}

fn style(depth: [u32; 3]) -> Style {
    Style {
        bold: depth[0] > 0,
        italic: depth[1] > 0,
        underline: depth[2] > 0,
    }
}

/// Appends a run, joining it to the previous run when both have the same
/// style and touch each other in the source.
fn push_run(out: &mut Inlines, content: &str, span: Span, style: Style, merge: bool) {
    match out.last_mut() {
        Some(Inline::Text(last)) if merge && last.style == style && last.span.end == span.start => {
            last.text.push_str(content);
            last.span.end = span.end;
        }
        _ => out.push(Inline::Text(TextRun {
            text: content.to_owned(),
            style,
            span,
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each run as `text|tag`, where the tag lists `b`, `i`, `u`.
    fn runs(text: &str) -> Vec<String> {
        let mut out = Inlines::new();
        parse_emphasis(text, 0, text.len(), &mut out);
        out.iter()
            .filter_map(|inline| match inline {
                Inline::Text(run) => Some(format!("{}|{}", run.text, run.style.tag())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn italic_bold_both_and_underline() {
        assert_eq!(
            runs("a *b* **c** ***d*** _e_"),
            ["a |", "b|i", " |", "c|b", " |", "d|bi", " |", "e|u"]
        );
    }

    #[test]
    fn markers_nest() {
        assert_eq!(runs("_**x**_"), ["x|bu"]);
        assert_eq!(runs("*a _b_ c*"), ["a |i", "b|iu", " c|i"]);
    }

    #[test]
    fn spaces_around_a_marker_prevent_emphasis() {
        assert_eq!(runs("*69 and *23"), ["*69 and *23|"]);
        assert_eq!(runs("3 * 4 * 5"), ["3 * 4 * 5|"]);
    }

    #[test]
    fn unmatched_lengths_stay_literal() {
        assert_eq!(runs("**a*"), ["**a*|"]);
        assert_eq!(runs("****a****"), ["****a****|"]);
    }

    #[test]
    fn escaped_characters_are_their_own_runs() {
        assert_eq!(runs("\\*a\\*"), ["*|", "a|", "*|"]);
        assert_eq!(runs("C:\\path"), ["C:\\path|"]);
    }

    #[test]
    fn underscore_does_not_act_inside_a_word() {
        assert_eq!(runs("snake_case_word"), ["snake_case_word|"]);
    }

    #[test]
    fn run_spans_cover_content_and_escapes_cover_the_backslash() {
        let text = "a *b* \\*";
        let mut out = Inlines::new();
        parse_emphasis(text, 0, text.len(), &mut out);
        let spans: Vec<(usize, usize)> = out
            .iter()
            .filter_map(|inline| match inline {
                Inline::Text(run) => Some((run.span.start, run.span.end)),
                _ => None,
            })
            .collect();
        assert_eq!(spans, [(0, 2), (3, 4), (5, 7), (7, 9)]);
    }
}
