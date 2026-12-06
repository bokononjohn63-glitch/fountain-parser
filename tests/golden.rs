use std::path::PathBuf;
use std::{env, fs};

use fountain_parser::display::render;
use fountain_parser::parser::parse;
use fountain_parser::source::SourceFile;

/// Renders `tests/fixtures/<name>.fountain` and compares it with
/// `tests/fixtures/<name>.expected`. Set `UPDATE_GOLDEN=1` to rewrite the
/// expected file.
fn check(name: &str) {
    let fixture = format!("tests/fixtures/{name}.fountain");
    let expected_path = format!("tests/fixtures/{name}.expected");

    let text = fs::read_to_string(&fixture).expect("fixture should be readable UTF-8");
    let document = parse(SourceFile::new(PathBuf::from(&fixture), text));
    let actual = render(&document);

    if env::var_os("UPDATE_GOLDEN").is_some() {
        fs::write(&expected_path, &actual).expect("golden file should be writable");
    }
    let expected = fs::read_to_string(&expected_path).expect("golden file should exist");
    assert_eq!(actual, expected, "golden mismatch for {name}");
}

#[test]
fn stage2_core_elements() {
    check("stage2");
}

#[test]
fn stage3_structure() {
    check("stage3");
}

#[test]
fn stage4a_notes_and_boneyard() {
    check("stage4a");
}

#[test]
fn stage4b_emphasis() {
    check("stage4b");
}

#[test]
fn stage5a_forced_elements() {
    check("stage5a");
}

#[test]
fn stage5b_dual_dialogue_and_lyrics() {
    check("stage5b");
}

#[test]
fn stage6_inline_in_markers_and_title_page() {
    check("stage6");
}

#[test]
fn edge_cases_diagnostics_and_fallbacks() {
    check("edge_cases");
}
