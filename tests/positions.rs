//! Conversion between byte offsets and line and column positions in the
//! units that editor protocols use.

use std::fs;
use std::path::PathBuf;

use fountain_parser::source::{ColumnUnit, LineColumn, SourceFile};

const UNITS: [ColumnUnit; 3] = [ColumnUnit::Utf8, ColumnUnit::Utf16, ColumnUnit::Utf32];

fn source(text: &str) -> SourceFile {
    SourceFile::from_text(text)
}

fn at(line: usize, column: usize) -> LineColumn {
    LineColumn { line, column }
}

/// `a`, `é` (2 bytes), `😀` (4 bytes, 2 UTF-16 units), `b`.
const MIXED: &str = "aé😀b\nx";

#[test]
fn columns_depend_on_the_unit() {
    let file = source(MIXED);
    let b = MIXED.find('b').expect("a b");
    assert_eq!(b, 7);
    assert_eq!(file.line_column(b, ColumnUnit::Utf8), at(0, 7));
    assert_eq!(file.line_column(b, ColumnUnit::Utf16), at(0, 4));
    assert_eq!(file.line_column(b, ColumnUnit::Utf32), at(0, 3));
    assert_eq!(file.line_column(MIXED.len(), ColumnUnit::Utf16), at(1, 1));
}

#[test]
fn offsets_come_back_from_columns() {
    let file = source(MIXED);
    assert_eq!(file.offset_at(at(0, 7), ColumnUnit::Utf8), Some(7));
    assert_eq!(file.offset_at(at(0, 4), ColumnUnit::Utf16), Some(7));
    assert_eq!(file.offset_at(at(0, 3), ColumnUnit::Utf32), Some(7));
    assert_eq!(file.offset_at(at(1, 0), ColumnUnit::Utf16), Some(9));
}

#[test]
fn a_column_inside_a_character_has_no_offset() {
    let file = source(MIXED);
    // Inside the 2-byte `é`, and inside the surrogate pair of `😀`.
    assert_eq!(file.offset_at(at(0, 2), ColumnUnit::Utf8), None);
    assert_eq!(file.offset_at(at(0, 3), ColumnUnit::Utf16), None);
    assert_eq!(file.offset_at(at(0, 4), ColumnUnit::Utf8), None);
}

#[test]
fn a_column_past_the_line_end_clamps_to_it() {
    let file = source("ab\r\ncd");
    assert_eq!(file.offset_at(at(0, 99), ColumnUnit::Utf16), Some(2));
    assert_eq!(file.offset_at(at(1, 99), ColumnUnit::Utf16), Some(6));
}

#[test]
fn a_line_past_the_end_has_no_offset() {
    let file = source("a\n");
    assert_eq!(file.offset_at(at(1, 0), ColumnUnit::Utf8), Some(2));
    assert_eq!(file.offset_at(at(2, 0), ColumnUnit::Utf8), None);
    assert_eq!(source("").offset_at(at(0, 0), ColumnUnit::Utf8), Some(0));
    assert_eq!(source("").offset_at(at(1, 0), ColumnUnit::Utf8), None);
}

fn assert_round_trip(name: &str, text: &str) {
    let file = source(text);
    let text = file.text();
    for offset in 0..=text.len() {
        if !text.is_char_boundary(offset) {
            continue;
        }
        // Between the `\r` and the `\n` of one terminator there is no
        // position of its own.
        if text[..offset].ends_with('\r') && text[offset..].starts_with('\n') {
            continue;
        }
        for unit in UNITS {
            let position = file.line_column(offset, unit);
            assert_eq!(
                file.offset_at(position, unit),
                Some(offset),
                "{name}: offset {offset} as {position:?} in {unit:?}"
            );
        }
        let characters = file.position(offset);
        let counted = file.line_column(offset, ColumnUnit::Utf32);
        assert_eq!(
            (characters.line, characters.column),
            (counted.line + 1, counted.column + 1),
            "{name}: offset {offset}"
        );
    }
}

#[test]
fn every_offset_round_trips() {
    assert_round_trip("mixed", MIXED);
    assert_round_trip("crlf", "ab\r\n😀é\r\n\r\nend");
    assert_round_trip("trailing newline", "a\n\n");
    assert_round_trip("empty", "");

    let mut paths: Vec<PathBuf> = fs::read_dir("tests/fixtures")
        .expect("tests/fixtures should be readable")
        .map(|entry| entry.expect("directory entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "fountain"))
        .collect();
    paths.sort();
    for path in paths {
        let text = fs::read_to_string(&path).expect("fixture should be UTF-8");
        let name = path.display().to_string();
        assert_round_trip(&name, &text);
        assert_round_trip(&name, &text.replace('\n', "\r\n"));
    }
}

#[test]
fn from_text_needs_no_path() {
    let file = SourceFile::from_text("abc");
    assert_eq!(file.text(), "abc");
    assert_eq!(file.path().as_os_str(), "");
    assert!(!file.has_bom());

    let with_bom = SourceFile::from_text("\u{feff}abc");
    assert_eq!(with_bom.text(), "abc");
    assert!(with_bom.has_bom());
}
