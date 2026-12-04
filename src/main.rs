use std::path::PathBuf;
use std::process::ExitCode;
use std::{env, fs};

use fountain_parser::diagnostics::Severity;
use fountain_parser::display::render;
use fountain_parser::parser::parse;
use fountain_parser::source::SourceFile;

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
    let path = env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("usage: fountain-parser <file.fountain>")?;

    let bytes = fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let text = String::from_utf8(bytes).map_err(|e| {
        format!(
            "{} is not valid UTF-8 (first invalid byte at offset {})",
            path.display(),
            e.utf8_error().valid_up_to()
        )
    })?;

    let document = parse(SourceFile::new(path, text));
    print!("{}", render(&document));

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
