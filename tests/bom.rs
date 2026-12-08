//! A leading UTF-8 byte-order mark is removed when a source is created.
//! Every offset counts from the text after it.

use std::path::PathBuf;

use fountain_parser::display::render;
use fountain_parser::document::Document;
use fountain_parser::json::to_json;
use fountain_parser::parser::parse;
use fountain_parser::source::{Position, SourceFile};

const BOM: &str = "\u{feff}";
const TEXT: &str = "Title: Big Fish\nAuthor: Jane\n\nINT. HOUSE - DAY\n\nBob enters.\n";

fn source(text: &str) -> SourceFile {
    SourceFile::new(PathBuf::from("t.fountain"), text.to_owned())
}

fn document(text: &str) -> Document {
    parse(source(text))
}

#[test]
fn a_leading_bom_is_removed_and_reported() {
    let with = source(&format!("{BOM}abc"));
    assert!(with.has_bom());
    assert_eq!(with.text(), "abc");

    let without = source("abc");
    assert!(!without.has_bom());
    assert_eq!(without.text(), "abc");
}

#[test]
fn offsets_count_from_the_text_after_the_bom() {
    let with = source(&format!("{BOM}ab\ncd"));
    assert_eq!(with.position(0), Position { line: 1, column: 1 });
    assert_eq!(with.position(3), Position { line: 2, column: 1 });
    let first = with.lines().next().expect("a first line");
    assert_eq!((first.start, first.end), (0, 2));
}

#[test]
fn a_bom_does_not_change_the_tree() {
    let plain = render(&document(TEXT));
    let with = render(&document(&format!("{BOM}{TEXT}")));
    assert!(plain.contains("TitlePage"), "{plain}");
    assert!(plain.contains("lines: 6\n"), "{plain}");
    assert_eq!(
        with,
        plain.replacen("lines: 6\n", "lines: 6\nbom: yes\n", 1)
    );
}

#[test]
fn a_bom_before_a_scene_heading_keeps_it_a_heading() {
    let tree = render(&document(&format!(
        "{BOM}INT. HOUSE - DAY\n\nBob enters.\n"
    )));
    assert!(tree.contains("SceneHeading 1:1-1:17"), "{tree}");
}

#[test]
fn a_bom_is_reported_in_the_json() {
    let plain = to_json(&document(TEXT));
    let with = to_json(&document(&format!("{BOM}{TEXT}")));
    assert!(plain.contains(r#""bom":false"#));
    assert_eq!(with, plain.replacen(r#""bom":false"#, r#""bom":true"#, 1));
}

#[test]
fn a_bom_anywhere_else_is_ordinary_text() {
    let text = "a\u{feff}b";
    let parsed = source(text);
    assert!(!parsed.has_bom());
    assert_eq!(parsed.text(), text);

    let doubled = source("\u{feff}\u{feff}a");
    assert!(doubled.has_bom());
    assert_eq!(doubled.text(), "\u{feff}a");
}

#[test]
fn a_file_with_only_a_bom_is_empty() {
    let parsed = document(BOM);
    assert!(parsed.source.has_bom());
    assert!(parsed.blocks.is_empty());
    assert!(parsed.title_page.is_none());
}
