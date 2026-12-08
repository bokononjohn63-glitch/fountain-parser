//! JSON rendering of a parsed document.
//!
//! The output is one line of compact JSON. Every node is an object with a
//! `type` and a `span`. A span holds byte offsets and 1-based line and column
//! positions, so consumers need not reread the source. Optional values that
//! are absent are `null`, never omitted. `version` changes when a field is
//! removed or changes meaning.

use std::fmt::Write as _;

use crate::diagnostics::{Diagnostic, Severity};
use crate::document::{Block, DialogueBlock, DialogueItem, Document, Section, TitlePage};
use crate::elements::{Character, Inline, SceneNumber};
use crate::source::{SourceFile, Span};

/// The layout version written to the `version` field.
pub const SCHEMA_VERSION: usize = 1;

/// A JSON value. Numbers are always non-negative integers.
enum Value {
    Null,
    Bool(bool),
    Number(usize),
    String(String),
    Array(Vec<Value>),
    Object(Vec<(&'static str, Value)>),
}

impl Value {
    fn write(&self, out: &mut String) {
        match self {
            Value::Null => out.push_str("null"),
            Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
            Value::Number(number) => {
                let _ = write!(out, "{number}");
            }
            Value::String(text) => write_string(out, text),
            Value::Array(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    item.write(out);
                }
                out.push(']');
            }
            Value::Object(fields) => {
                out.push('{');
                for (index, (key, value)) in fields.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    write_string(out, key);
                    out.push(':');
                    value.write(out);
                }
                out.push('}');
            }
        }
    }
}

fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            control if control < '\u{20}' => {
                let _ = write!(out, "\\u{:04x}", u32::from(control));
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

fn string(text: &str) -> Value {
    Value::String(text.to_owned())
}

fn number(value: usize) -> Value {
    Value::Number(value)
}

fn array(items: impl IntoIterator<Item = Value>) -> Value {
    Value::Array(items.into_iter().collect())
}

fn object<const N: usize>(fields: [(&'static str, Value); N]) -> Value {
    Value::Object(Vec::from(fields))
}

/// Builds the JSON tree. It holds the source to turn offsets into positions.
struct Builder<'a> {
    source: &'a SourceFile,
}

impl Builder<'_> {
    fn span(&self, span: Span) -> Value {
        let start = self.source.position(span.start);
        let end = self.source.position(span.end);
        object([
            ("start", number(span.start)),
            ("end", number(span.end)),
            ("start_line", number(start.line)),
            ("start_column", number(start.column)),
            ("end_line", number(end.line)),
            ("end_column", number(end.column)),
        ])
    }

    fn optional_span(&self, span: Option<Span>) -> Value {
        span.map_or(Value::Null, |span| self.span(span))
    }

    fn inlines(&self, items: &[Inline]) -> Value {
        array(items.iter().map(|item| match item {
            Inline::Text(run) => object([
                ("type", string("text")),
                ("text", string(&run.text)),
                (
                    "style",
                    object([
                        ("bold", Value::Bool(run.style.bold)),
                        ("italic", Value::Bool(run.style.italic)),
                        ("underline", Value::Bool(run.style.underline)),
                    ]),
                ),
                ("span", self.span(run.span)),
            ]),
            Inline::LineBreak(span) => {
                object([("type", string("line_break")), ("span", self.span(*span))])
            }
            Inline::Note(note) => object([
                ("type", string("note")),
                ("text", string(&note.text)),
                ("span", self.span(note.span)),
            ]),
            Inline::Boneyard(span) => {
                object([("type", string("boneyard")), ("span", self.span(*span))])
            }
        }))
    }

    /// An element made of inline content and a span.
    fn text_node(&self, kind: &'static str, content: &[Inline], span: Span) -> Value {
        object([
            ("type", string(kind)),
            ("content", self.inlines(content)),
            ("span", self.span(span)),
        ])
    }

    fn scene_number(&self, number: Option<&SceneNumber>) -> Value {
        number.map_or(Value::Null, |number| {
            object([
                ("text", string(&number.text)),
                ("span", self.span(number.span)),
            ])
        })
    }

    fn character(&self, character: &Character) -> Value {
        let extensions = array(character.extensions.iter().map(|extension| {
            object([
                ("text", string(&extension.text)),
                ("span", self.span(extension.span)),
            ])
        }));
        object([
            ("name", string(&character.name)),
            ("extensions", extensions),
            ("dual_marker", self.optional_span(character.dual_marker)),
            ("span", self.span(character.span)),
        ])
    }

    fn dialogue(&self, block: &DialogueBlock) -> Value {
        let body = array(block.body.iter().map(|item| match item {
            DialogueItem::Parenthetical(p) => self.text_node("parenthetical", &p.content, p.span),
            DialogueItem::Dialogue(d) => self.text_node("dialogue", &d.content, d.span),
        }));
        object([
            ("type", string("dialogue")),
            ("character", self.character(&block.character)),
            ("body", body),
            ("span", self.span(block.span)),
        ])
    }

    fn section(&self, section: &Section) -> Value {
        object([
            ("type", string("section")),
            ("level", number(section.level)),
            ("heading", self.inlines(&section.heading)),
            ("heading_span", self.span(section.heading_span)),
            ("children", self.blocks(&section.children)),
            ("span", self.span(section.span)),
        ])
    }

    fn blocks(&self, blocks: &[Block]) -> Value {
        array(blocks.iter().map(|block| self.block(block)))
    }

    fn block(&self, block: &Block) -> Value {
        match block {
            Block::SceneHeading(b) => object([
                ("type", string("scene_heading")),
                ("content", self.inlines(&b.content)),
                ("number", self.scene_number(b.number.as_ref())),
                ("span", self.span(b.span)),
            ]),
            Block::Action(b) => self.text_node("action", &b.content, b.span),
            Block::Centered(b) => self.text_node("centered", &b.content, b.span),
            Block::Transition(b) => self.text_node("transition", &b.content, b.span),
            Block::Lyric(b) => self.text_node("lyric", &b.content, b.span),
            Block::Synopsis(b) => self.text_node("synopsis", &b.content, b.span),
            Block::Dialogue(b) => self.dialogue(b),
            Block::DualDialogue(b) => object([
                ("type", string("dual_dialogue")),
                ("first", self.dialogue(&b.first)),
                ("second", self.dialogue(&b.second)),
                ("span", self.span(b.span)),
            ]),
            Block::Section(b) => self.section(b),
            Block::PageBreak(b) => {
                object([("type", string("page_break")), ("span", self.span(b.span))])
            }
            Block::Note(b) => object([
                ("type", string("note")),
                ("text", string(&b.text)),
                ("span", self.span(b.span)),
            ]),
            Block::Boneyard(b) => {
                object([("type", string("boneyard")), ("span", self.span(b.span))])
            }
        }
    }

    fn title_page(&self, page: &TitlePage) -> Value {
        let entries = array(page.entries.iter().map(|entry| {
            let values = array(entry.values.iter().map(|value| {
                object([
                    ("content", self.inlines(&value.content)),
                    ("span", self.span(value.span)),
                ])
            }));
            object([
                ("key", string(&entry.key)),
                ("key_span", self.span(entry.key_span)),
                ("values", values),
                ("span", self.span(entry.span)),
            ])
        }));
        let unrecognized = array(
            page.unrecognized
                .iter()
                .map(|unknown| object([("span", self.span(unknown.span))])),
        );
        object([
            ("entries", entries),
            ("unrecognized", unrecognized),
            ("span", self.span(page.span)),
        ])
    }

    fn diagnostic(&self, diagnostic: &Diagnostic) -> Value {
        object([
            ("severity", string(diagnostic.severity.as_str())),
            ("kind", string(diagnostic.kind.as_str())),
            ("message", string(&diagnostic.message)),
            ("span", self.span(diagnostic.span)),
        ])
    }
}

/// Renders the document as one line of JSON followed by a newline.
pub fn to_json(document: &Document) -> String {
    let source = &document.source;
    let builder = Builder { source };

    let value = object([
        ("version", number(SCHEMA_VERSION)),
        (
            "file",
            object([
                ("path", string(&source.path().to_string_lossy())),
                ("bytes", number(source.text().len())),
                ("lines", number(source.line_count())),
                ("bom", Value::Bool(source.has_bom())),
            ]),
        ),
        (
            "title_page",
            document
                .title_page
                .as_ref()
                .map_or(Value::Null, |page| builder.title_page(page)),
        ),
        ("blocks", builder.blocks(&document.blocks)),
        (
            "diagnostics",
            array(
                document
                    .diagnostics
                    .iter()
                    .map(|diagnostic| builder.diagnostic(diagnostic)),
            ),
        ),
        (
            "summary",
            object([
                ("blocks", number(document.block_count())),
                ("errors", number(document.diagnostic_count(Severity::Error))),
                (
                    "warnings",
                    number(document.diagnostic_count(Severity::Warning)),
                ),
            ]),
        ),
    ]);

    let mut out = String::new();
    value.write(&mut out);
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::parser::parse;

    fn json_of(text: &str) -> String {
        to_json(&parse(SourceFile::new(
            PathBuf::from("t.fountain"),
            text.to_owned(),
        )))
    }

    fn escaped(text: &str) -> String {
        let mut out = String::new();
        write_string(&mut out, text);
        out
    }

    #[test]
    fn strings_escape_quotes_backslashes_and_control_characters() {
        assert_eq!(escaped("a\"b\\c"), r#""a\"b\\c""#);
        assert_eq!(escaped("\n\r\t"), r#""\n\r\t""#);
        assert_eq!(escaped("\u{1}\u{1f}"), r#""\u0001\u001f""#);
        assert_eq!(escaped("é日本"), "\"é日本\"");
    }

    #[test]
    fn minimal_document_has_the_documented_layout() {
        let span =
            r#"{"start":0,"end":3,"start_line":1,"start_column":1,"end_line":1,"end_column":4}"#;
        let expected = format!(
            concat!(
                r#"{{"version":1,"file":{{"path":"t.fountain","bytes":4,"lines":1,"bom":false}},"#,
                r#""title_page":null,"blocks":[{{"type":"action","content":[{{"type":"text","#,
                r#""text":"Hi.","style":{{"bold":false,"italic":false,"underline":false}},"#,
                r#""span":{span}}}],"span":{span}}}],"diagnostics":[],"#,
                r#""summary":{{"blocks":1,"errors":0,"warnings":0}}}}"#,
                "\n"
            ),
            span = span
        );
        assert_eq!(json_of("Hi.\n"), expected);
    }

    #[test]
    fn absent_optional_values_are_null() {
        let json = json_of("INT. A - DAY\n");
        assert!(json.contains(r#""number":null"#));
        assert!(json.contains(r#""title_page":null"#));
    }

    #[test]
    fn empty_source_is_valid() {
        let json = json_of("");
        assert!(json.contains(r#""blocks":[]"#));
        assert!(json.ends_with('\n'));
    }
}
