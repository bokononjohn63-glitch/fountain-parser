//! Checks the JSON output with an independent parser (`serde_json`, a
//! dev-dependency only): validity, the top-level layout, and that every span
//! agrees with the source text.

use std::fs;
use std::path::PathBuf;

use fountain_parser::json::{SCHEMA_VERSION, to_json};
use fountain_parser::parser::parse;
use fountain_parser::source::SourceFile;
use serde_json::{Map, Value};

fn fixtures() -> Vec<(String, String)> {
    let mut paths: Vec<PathBuf> = fs::read_dir("tests/fixtures")
        .expect("tests/fixtures should be readable")
        .map(|entry| entry.expect("directory entry should be readable").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "fountain"))
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no fixtures found");
    paths
        .iter()
        .map(|path| {
            (
                path.display().to_string(),
                fs::read_to_string(path).expect("fixture should be UTF-8"),
            )
        })
        .collect()
}

fn convert(name: &str, text: &str) -> Value {
    let document = parse(SourceFile::new(PathBuf::from(name), text.to_owned()));
    let json = to_json(&document);
    assert!(json.ends_with('\n'), "{name}: no trailing newline");
    assert_eq!(json.matches('\n').count(), 1, "{name}: not a single line");
    serde_json::from_str(&json).unwrap_or_else(|error| panic!("{name}: invalid JSON: {error}"))
}

/// Calls `visit` on every object in the tree, parents first.
fn walk(value: &Value, visit: &mut impl FnMut(&Map<String, Value>)) {
    match value {
        Value::Object(map) => {
            visit(map);
            for child in map.values() {
                walk(child, visit);
            }
        }
        Value::Array(items) => {
            for item in items {
                walk(item, visit);
            }
        }
        _ => {}
    }
}

fn field(map: &Map<String, Value>, key: &str) -> usize {
    let value = map[key]
        .as_u64()
        .unwrap_or_else(|| panic!("{key} should be a number"));
    usize::try_from(value).expect("number should fit in usize")
}

/// 1-based line and column of a byte offset, computed without the library.
fn position(text: &str, offset: usize) -> (usize, usize) {
    let before = &text[..offset];
    let line = before.matches('\n').count() + 1;
    let column = before
        .rsplit('\n')
        .next()
        .map_or(0, |tail| tail.chars().count())
        + 1;
    (line, column)
}

fn count_blocks(blocks: &[Value]) -> usize {
    blocks
        .iter()
        .map(|block| {
            1 + block
                .get("children")
                .and_then(Value::as_array)
                .map_or(0, |children| count_blocks(children))
        })
        .sum()
}

fn check_layout(name: &str, text: &str, root: &Value) {
    assert_eq!(root["version"], SCHEMA_VERSION, "{name}: version");
    assert_eq!(root["file"]["bytes"], text.len(), "{name}: bytes");

    let blocks = root["blocks"].as_array().expect("blocks is an array");
    assert_eq!(
        root["summary"]["blocks"].as_u64(),
        Some(count_blocks(blocks) as u64),
        "{name}: summary.blocks"
    );

    let diagnostics = root["diagnostics"]
        .as_array()
        .expect("diagnostics is an array");
    let errors = root["summary"]["errors"].as_u64().expect("errors");
    let warnings = root["summary"]["warnings"].as_u64().expect("warnings");
    assert_eq!(
        diagnostics.len() as u64,
        errors + warnings,
        "{name}: diagnostics against summary"
    );
}

fn check_spans(name: &str, text: &str, root: &Value) {
    let mut spans = 0;
    walk(root, &mut |map| {
        if map.contains_key("start_line") {
            spans += 1;
            let (start, end) = (field(map, "start"), field(map, "end"));
            assert!(start <= end, "{name}: span {start}..{end} is reversed");
            assert!(
                end <= text.len(),
                "{name}: span {start}..{end} is out of range"
            );
            assert!(
                text.is_char_boundary(start) && text.is_char_boundary(end),
                "{name}: span {start}..{end} splits a character"
            );
            let (line, column) = position(text, start);
            assert_eq!(
                (field(map, "start_line"), field(map, "start_column")),
                (line, column),
                "{name}: start position of {start}"
            );
            let (line, column) = position(text, end);
            assert_eq!(
                (field(map, "end_line"), field(map, "end_column")),
                (line, column),
                "{name}: end position of {end}"
            );
        }

        let Some(span) = map.get("span").and_then(Value::as_object) else {
            return;
        };
        let slice = &text[field(span, "start")..field(span, "end")];
        match map.get("type").and_then(Value::as_str) {
            Some("note") => {
                let inner = map["text"].as_str().expect("note text");
                assert_eq!(slice, format!("[[{inner}]]"), "{name}: note text");
            }
            Some("boneyard") => {
                assert!(
                    slice.starts_with("/*") && slice.ends_with("*/"),
                    "{name}: boneyard {slice:?}"
                );
            }
            _ => {}
        }
    });
    assert!(spans > 0, "{name}: no spans found");
}

#[test]
fn every_fixture_produces_valid_json_with_the_documented_layout() {
    for (name, text) in fixtures() {
        let root = convert(&name, &text);
        check_layout(&name, &text, &root);
    }
}

#[test]
fn spans_agree_with_the_source() {
    for (name, text) in fixtures() {
        let root = convert(&name, &text);
        check_spans(&name, &text, &root);
    }
}

#[test]
fn crlf_variants_agree_with_the_source() {
    for (name, text) in fixtures() {
        let crlf = text.replace("\r\n", "\n").replace('\n', "\r\n");
        let root = convert(&name, &crlf);
        check_layout(&name, &crlf, &root);
        check_spans(&name, &crlf, &root);
    }
}

#[test]
fn every_prefix_of_every_fixture_produces_valid_json() {
    for (name, text) in fixtures() {
        for end in 0..=text.len() {
            if text.is_char_boundary(end) {
                let prefix = &text[..end];
                let root = convert(&format!("{name} cut at byte {end}"), prefix);
                check_layout(&name, prefix, &root);
            }
        }
    }
}

#[test]
fn special_characters_survive_the_round_trip() {
    let text = "He says \"hi\" \\ \t é 日本 \u{1} [[a \"q\" \\ note]]\n";
    let root = convert("special.fountain", text);
    check_spans("special.fountain", text, &root);

    let mut notes = Vec::new();
    walk(&root, &mut |map| {
        if map.get("type").and_then(Value::as_str) == Some("note") {
            notes.push(map["text"].as_str().expect("note text").to_owned());
        }
    });
    assert_eq!(notes, ["a \"q\" \\ note"]);

    let mut runs = String::new();
    walk(&root, &mut |map| {
        if map.get("type").and_then(Value::as_str) == Some("text") {
            runs.push_str(map["text"].as_str().expect("run text"));
        }
    });
    assert_eq!(runs, "He says \"hi\" \\ \t é 日本 \u{1} ");
}
