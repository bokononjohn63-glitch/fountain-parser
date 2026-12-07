use std::path::PathBuf;
use std::process::ExitCode;
use std::{env, fs};

use fountain_parser::diagnostics::Severity;
use fountain_parser::display::render;
use fountain_parser::json::to_json;
use fountain_parser::parser::parse;
use fountain_parser::source::SourceFile;

const USAGE: &str = "usage: fountain-parser [--json] <file.fountain>";

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<ExitCode, String> {
    let mut json = false;
    let mut path = None;
    for arg in env::args_os().skip(1) {
        if arg == "--json" {
            json = true;
        } else if arg.to_string_lossy().starts_with("--") {
            return Err(format!("unknown option {}; {USAGE}", arg.to_string_lossy()));
        } else if path.is_none() {
            path = Some(PathBuf::from(arg));
        } else {
            return Err(USAGE.to_owned());
        }
    }
    let path = path.ok_or(USAGE)?;

    let bytes = fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let text = String::from_utf8(bytes).map_err(|e| {
        format!(
            "{} is not valid UTF-8 (first invalid byte at offset {})",
            path.display(),
            e.utf8_error().valid_up_to()
        )
    })?;

    let document = parse(SourceFile::new(path, text));
    let output = if json {
        to_json(&document)
    } else {
        render(&document)
    };
    print!("{output}");

    let has_errors = document
        .diagnostics
        .iter()
        .any(|d| d.severity == Severity::Error);
    Ok(if has_errors {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}
