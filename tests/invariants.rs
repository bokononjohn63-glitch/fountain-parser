//! Structural invariants that must hold for every input, valid or not.
//!
//! Inputs: every fixture, CRLF variants, every prefix of every fixture, and
//! deterministic random mutations. Set `FOUNTAIN_REAL` to the path of a
//! larger file to include it. Real screenplays stay outside the repository.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::{env, fs};

use fountain_parser::display::render;
use fountain_parser::document::{Block, DialogueBlock, Document, TitlePage};
use fountain_parser::elements::Inline;
use fountain_parser::parser::parse;
use fountain_parser::source::{SourceFile, Span};

const MAX_PROBLEMS: usize = 20;

const TOKENS: &[&str] = &[
    "/*", "*/", "[[", "]]", "*", "**", "***", "_", "\\", "\n", "\r\n", "\n\n", " ", "  ", "\t",
    "^", "~", "#", "##", "=", "===", ">", "<", "@", "!", ".", "(", ")", ":", "TO:", "INT. ", "é",
    "日本", "\u{feff}",
];

struct Checker<'a> {
    text: &'a str,
    problems: Vec<String>,
}

impl Checker<'_> {
    fn problem(&mut self, message: String) {
        if self.problems.len() < MAX_PROBLEMS {
            self.problems.push(message);
        }
    }

    /// The span is ordered, in bounds and on character boundaries.
    fn valid(&mut self, what: &str, span: Span) -> bool {
        if span.start > span.end {
            self.problem(format!("{what}: start exceeds end in {span:?}"));
            return false;
        }
        if span.end > self.text.len() {
            self.problem(format!(
                "{what}: {span:?} exceeds the source length {}",
                self.text.len()
            ));
            return false;
        }
        if !self.text.is_char_boundary(span.start) || !self.text.is_char_boundary(span.end) {
            self.problem(format!("{what}: {span:?} is not on character boundaries"));
            return false;
        }
        true
    }

    /// The span is valid and lies inside its parent.
    fn nested(&mut self, what: &str, inner: Span, outer: Span) {
        if self.valid(what, inner) && (inner.start < outer.start || inner.end > outer.end) {
            self.problem(format!(
                "{what}: {inner:?} lies outside its parent {outer:?}"
            ));
        }
    }

    /// Siblings are in source order and do not overlap.
    fn ordered(&mut self, what: &str, spans: &[Span]) {
        for pair in spans.windows(2) {
            if pair[0].end > pair[1].start {
                self.problem(format!(
                    "{what}: {:?} overlaps or follows {:?}",
                    pair[0], pair[1]
                ));
            }
        }
    }

    fn inlines(&mut self, what: &str, items: &[Inline], parent: Span) {
        let mut spans = Vec::with_capacity(items.len());
        for item in items {
            let span = match item {
                Inline::Text(run) => run.span,
                Inline::LineBreak(span) | Inline::Boneyard(span) => *span,
                Inline::Note(note) => note.span,
            };
            self.nested(what, span, parent);
            spans.push(span);
        }
        self.ordered(what, &spans);
    }

    fn dialogue(&mut self, block: &DialogueBlock) {
        let character = &block.character;
        self.nested("character", character.span, block.span);
        for extension in &character.extensions {
            self.nested("extension", extension.span, character.span);
        }
        if let Some(marker) = character.dual_marker {
            self.nested("dual marker", marker, character.span);
        }
        let mut spans = Vec::with_capacity(block.body.len());
        for item in &block.body {
            let (what, span, content) = match item {
                fountain_parser::document::DialogueItem::Parenthetical(p) => {
                    ("parenthetical", p.span, &p.content)
                }
                fountain_parser::document::DialogueItem::Dialogue(d) => {
                    ("dialogue text", d.span, &d.content)
                }
            };
            self.nested(what, span, block.span);
            self.inlines(what, content, span);
            if span.start < character.span.end {
                self.problem(format!("{what}: {span:?} starts before its character cue"));
            }
            spans.push(span);
        }
        self.ordered("dialogue body", &spans);
    }

    fn block(&mut self, block: &Block, parent: Span) {
        let span = block.span();
        self.nested("block", span, parent);
        match block {
            Block::SceneHeading(heading) => {
                self.inlines("scene heading", &heading.content, heading.span);
                if let Some(number) = &heading.number {
                    self.nested("scene number", number.span, heading.span);
                }
            }
            Block::Action(b) => self.inlines("action", &b.content, b.span),
            Block::Centered(b) => self.inlines("centered", &b.content, b.span),
            Block::Transition(b) => self.inlines("transition", &b.content, b.span),
            Block::Lyric(b) => self.inlines("lyric", &b.content, b.span),
            Block::Synopsis(b) => self.inlines("synopsis", &b.content, b.span),
            Block::Dialogue(dialogue) => self.dialogue(dialogue),
            Block::DualDialogue(dual) => {
                self.nested("first dialogue", dual.first.span, dual.span);
                self.nested("second dialogue", dual.second.span, dual.span);
                if dual.first.span.end > dual.second.span.start {
                    self.problem(format!(
                        "dual dialogue: {:?} overlaps {:?}",
                        dual.first.span, dual.second.span
                    ));
                }
                if dual.first.character.dual_marker.is_some() {
                    self.problem("dual dialogue: the first cue has a `^`".to_owned());
                }
                if dual.second.character.dual_marker.is_none() {
                    self.problem("dual dialogue: the second cue has no `^`".to_owned());
                }
                self.dialogue(&dual.first);
                self.dialogue(&dual.second);
            }
            Block::Section(section) => {
                if section.level < 1 {
                    self.problem("section: level is zero".to_owned());
                }
                self.nested("section heading", section.heading_span, section.span);
                self.inlines("section heading", &section.heading, section.heading_span);
                let mut spans = Vec::with_capacity(section.children.len());
                for child in &section.children {
                    if let Block::Section(inner) = child
                        && inner.level <= section.level
                    {
                        self.problem(format!(
                            "section: level {} child inside level {}",
                            inner.level, section.level
                        ));
                    }
                    if child.span().start < section.heading_span.end {
                        self.problem(format!(
                            "section: child {:?} starts inside the heading",
                            child.span()
                        ));
                    }
                    self.block(child, section.span);
                    spans.push(child.span());
                }
                self.ordered("section children", &spans);
            }
            Block::PageBreak(_) | Block::Note(_) | Block::Boneyard(_) => {}
        }
    }

    fn title_page(&mut self, page: &TitlePage, whole: Span) {
        self.nested("title page", page.span, whole);
        let mut entry_spans = Vec::with_capacity(page.entries.len());
        for entry in &page.entries {
            self.nested("title entry", entry.span, page.span);
            self.nested("title key", entry.key_span, entry.span);
            let mut value_spans = Vec::with_capacity(entry.values.len());
            for value in &entry.values {
                self.nested("title value", value.span, entry.span);
                self.inlines("title value", &value.content, value.span);
                value_spans.push(value.span);
            }
            self.ordered("title values", &value_spans);
            entry_spans.push(entry.span);
        }
        self.ordered("title entries", &entry_spans);
        for unknown in &page.unrecognized {
            self.nested("unrecognized title line", unknown.span, page.span);
        }
    }

    fn document(&mut self, document: &Document) {
        let whole = Span::new(0, self.text.len());
        if let Some(page) = &document.title_page {
            self.title_page(page, whole);
        }
        let mut spans = Vec::with_capacity(document.blocks.len());
        for block in &document.blocks {
            self.block(block, whole);
            spans.push(block.span());
        }
        self.ordered("document blocks", &spans);
        if let (Some(page), Some(first)) = (&document.title_page, document.blocks.first())
            && page.span.end > first.span().start
        {
            self.problem("the title page overlaps the first block".to_owned());
        }
        for diagnostic in &document.diagnostics {
            self.nested("diagnostic", diagnostic.span, whole);
        }
    }
}

/// Parses and renders `text`, then checks every invariant.
fn check(text: &str) -> Result<(), String> {
    let parsed = catch_unwind(AssertUnwindSafe(|| {
        let document = parse(SourceFile::new(
            PathBuf::from("input.fountain"),
            text.to_owned(),
        ));
        let _ = render(&document);
        document
    }));
    let document = parsed.map_err(|_| "the parser or the renderer panicked".to_owned())?;

    // Offsets count from the text after a leading byte-order mark.
    let mut checker = Checker {
        text: text.strip_prefix('\u{feff}').unwrap_or(text),
        problems: Vec::new(),
    };
    checker.document(&document);
    if checker.problems.is_empty() {
        Ok(())
    } else {
        Err(checker.problems.join("\n"))
    }
}

fn assert_ok(case: &str, text: &str) {
    if let Err(problems) = check(text) {
        let shown = if text.len() <= 2000 {
            format!("{text:?}")
        } else {
            format!("<{} bytes>", text.len())
        };
        panic!("{case}\ninput: {shown}\n{problems}");
    }
}

struct Case {
    name: String,
    text: String,
    large: bool,
}

fn corpus() -> Vec<Case> {
    let mut paths: Vec<PathBuf> = fs::read_dir("tests/fixtures")
        .expect("tests/fixtures should be readable")
        .map(|entry| entry.expect("directory entry should be readable").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "fountain"))
        .collect();
    paths.sort();

    let mut cases: Vec<Case> = paths
        .iter()
        .map(|path| Case {
            name: path.display().to_string(),
            text: fs::read_to_string(path).expect("fixture should be UTF-8"),
            large: false,
        })
        .collect();

    if let Some(path) = env::var_os("FOUNTAIN_REAL") {
        let text =
            fs::read_to_string(&path).expect("FOUNTAIN_REAL should be a readable UTF-8 file");
        cases.push(Case {
            name: "FOUNTAIN_REAL".to_owned(),
            text,
            large: true,
        });
    }
    assert!(!cases.is_empty(), "no fixtures found");
    cases
}

/// A small deterministic generator, so failures reproduce.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A value in `0..bound`. `bound` must be positive.
    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

fn floor_boundary(text: &str, mut index: usize) -> usize {
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn mutate(text: &str, rng: &mut Rng) -> String {
    let mut out = text.to_owned();
    for _ in 0..=rng.below(3) {
        let at = floor_boundary(&out, rng.below(out.len() + 1));
        let end = floor_boundary(&out, (at + rng.below(24)).min(out.len()));
        let token = TOKENS[rng.below(TOKENS.len())];
        match rng.below(4) {
            0 => out.truncate(at),
            1 => out.insert_str(at, token),
            2 => {
                out.drain(at..end);
            }
            _ => out.replace_range(at..end, token),
        }
    }
    out
}

#[test]
fn fixtures_satisfy_the_invariants() {
    for case in corpus() {
        assert_ok(&case.name, &case.text);
    }
}

#[test]
fn crlf_variants_satisfy_the_invariants() {
    for case in corpus() {
        let crlf = case.text.replace("\r\n", "\n").replace('\n', "\r\n");
        assert_ok(&format!("{} as CRLF", case.name), &crlf);
    }
}

#[test]
fn every_prefix_of_every_fixture_satisfies_the_invariants() {
    for case in corpus().iter().filter(|case| !case.large) {
        for end in 0..=case.text.len() {
            if case.text.is_char_boundary(end) {
                assert_ok(
                    &format!("{} cut at byte {end}", case.name),
                    &case.text[..end],
                );
            }
        }
    }
}

#[test]
fn mutated_inputs_satisfy_the_invariants() {
    for (index, case) in corpus().iter().enumerate() {
        let rounds = if case.large { 100 } else { 1000 };
        let mut rng = Rng::new(0x9E37_79B9_7F4A_7C15 ^ (index as u64 + 1));
        for round in 0..rounds {
            let mutated = mutate(&case.text, &mut rng);
            assert_ok(&format!("{} mutation {round}", case.name), &mutated);
        }
    }
}
