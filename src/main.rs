use std::path::PathBuf;
use std::process::ExitCode;
use std::{env, fs};

use fountain_parser::paragraph::split_paragraphs;
use fountain_parser::source::SourceFile;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<(), String> {
    let path = env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("usage: fountain-parser <file.fountain>")?;

    let bytes = fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let text = String::from_utf8(bytes).map_err(|e| {
        format!(
            "{} is not valid UTF-8 (first invalid byte at offset {}",
            path.display(),
            e.utf8_error().valid_up_to()
        )
    })?;

    let source = SourceFile::new(path, text);
    let paragraphs = split_paragraphs(&source);

    println!("file: {}", source.path().display());
    println!("bytes: {}", source.text().len());
    println!("lines: {}", source.line_count());
    println!("paragraphs: {}", paragraphs.len());
    for (index, paragraph) in paragraphs.iter().enumerate() {
        let span = paragraph.span();
        let start = source.position(span.start);
        let end = source.position(span.end);
        println!(
            "  [{}] {}:{}-{}:{} lines={}",
            index + 1,
            start.line,
            start.column,
            end.line,
            end.column,
            paragraph.lines().len()
        );
    }
    Ok(())
}
