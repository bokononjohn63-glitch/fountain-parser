


# Fountain parser: project state (Stage 3 committed)

Paste this as the first message of a new chat. Then ask for the Stage 4 plan.

## Goal and scope
- Standalone, handwritten Fountain 1.1 parser in Rust. One Cargo package (lib + thin bin). Std only.
- `cargo run -- file.fountain` prints file info, a document tree with line:col ranges, diagnostics, summary.
- Out of scope for now: JSON, stdin, CLI options, analysis, Python bindings, VS Code, LSP.
- Future consumers: analysis library, Python proofreading app (local LLMs), VS Code. The AST must support exact source locations for them.
- Spec is the authority (https://fountain.io/syntax/), not my screenplay. GitHub blocks automated access to the reference parsers' source (nyousefi/Fountain, betterfountain), so only the spec was verified.

## Environment and process
- Main machine: Windows 11, PowerShell 7. Secondary: Xubuntu laptop. Rust installed on both (rustup, stable).
- `rust-toolchain.toml`: stable + rustfmt + clippy.
- I implement everything myself. Give copy-ready files (REPLACE whole file when a file changes a lot). Code must be professional, idiomatic Rust. No tutorial text.
- Quality gate: `cargo fmt`, `cargo test`, `cargo clippy --all-targets -- -D warnings`.
- Golden tests: `UPDATE_GOLDEN=1 cargo test` rewrites expected files. In PowerShell: `$env:UPDATE_GOLDEN = "1"` persists in the window, so clear it with `Remove-Item Env:UPDATE_GOLDEN`.
- Fixtures: `.gitattributes` has `*.fountain -text` and `*.expected -text`. `.gitignore` ignores `/**/*.fountain` with an exception for `tests/fixtures/*.fountain`. Never commit my real screenplay.
- Assistant cannot compile code. I paste compiler output when something breaks.

## Code layout (src/)
- `source.rs`: `Span {start,end}` (half-open UTF-8 byte range), `Position {line,column}` (1-based, scalar-value columns), `SourceFile` (path, text, line starts; `lines()` gives content spans without `\n`/`\r\n`; a lone `\r` is content; `slice`, `position`, `line_count`).
- `paragraph.rs`: `Paragraph` (non-empty list of line spans), `split_paragraphs(&SourceFile)`, `lines_span(&[Span])`. A blank line is a zero-length line. A whitespace-only line is NOT blank.
- `elements.rs`: `Style {bold,italic,underline}`, `TextRun {text,style,span}`, `Inline {Text, LineBreak(Span)}`, `Inlines`, `plain_text`, `raw_inlines` (placeholder: one unstyled run), SceneHeading, Action, Transition, Synopsis, PageBreak, Unknown, Extension, Character {name, extensions, span}, Parenthetical, DialogueText. Text elements hold `content: Inlines` and `span`.
- `document.rs`: `Document {source, title_page, blocks, diagnostics}`; `Block {SceneHeading, Action, Transition, Dialogue(DialogueBlock), Section, Synopsis, PageBreak}`; `Section {level, heading, heading_span, children, span}`; `DialogueBlock {character, body: Vec<DialogueItem>, span}`; `DialogueItem {Parenthetical, Dialogue}`; `TitlePage {entries, unrecognized: Vec<Unknown>, span}`; `TitleEntry {key, key_span, values, span}`; `TitleValue {content, span}`.
- `diagnostics.rs`: `Severity {Error, Warning}` x `DiagnosticKind {Malformed, Incomplete, Ambiguous}`; `Diagnostic {severity, kind, message, span}`.
- `parser.rs`: `parse(SourceFile) -> Document`. Flow: split paragraphs, try title page on the first paragraph, then per paragraph peel leading marker lines (page break, synopsis, section) and classify the rest (scene heading, transition, character + dialogue, else action), then nest sections by level.
- `title_page.rs`: `parse_title_page(source, lines, diagnostics) -> Option<TitlePage>`.
- `display.rs`: `render(&Document) -> String` (indented tree, `label l:c-l:c "text"`).
- `main.rs`: reads bytes, requires valid UTF-8, parses, prints. Exit 0 OK, 1 if any Error diagnostic, 2 for usage, read or UTF-8 failure.
- Tests: 38 unit tests + golden tests (`tests/golden.rs`, fixtures `stage2`, `stage3`). Goldens use CRLF fixtures.

## Spec facts verified (fountain.io, Dec 2026)
- Scene heading: starts with INT, EXT, EST, INT./EXT, INT/EXT, I/E followed by dot or space, case-insensitive. Blank line before and after. Forced with a single `.` plus alphanumeric. `!` prevents it. Optional scene number `#...#` at the end (alphanumerics, dashes, periods).
- Action: anything else. Forced with `!`. Tabs become four spaces. Leading whitespace is kept.
- Character: all-uppercase line, blank line before, none after, at least one letter. Extensions in parentheses, any case (1.1). Forced with `@`.
- Dialogue follows Character or Parenthetical. Parentheticals follow Character or Dialogue. A line of two spaces connects an "empty" dialogue line.
- Dual dialogue: `^` as the last character of the SECOND character line, spaces before it allowed.
- Transition: uppercase, blank lines around, ends in `TO:`. Forced with `>`. Spaces after the colon make it Action.
- Centered text `>text<` is an Action element. Leading spaces are not preserved.
- Lyrics: `~` on each line.
- Emphasis follows Markdown: `*` italics, `**` bold, `***` both, `_` underline. Backslash escapes. Spaces around markers matter (`*69 and *23` is not italic). Emphasis never crosses a line break.
- Notes `[[...]]`: between lines or mid-line, may span lines. An empty line inside needs two spaces. The parser does not look past a blank line for the closer.
- Boneyard `/* ... */`: ignored, may span any amount, including blank lines. Exception to the no-crossing rule.
- Sections `#`, `##`, ... and synopses (single line starting with `=`) are invisible in output. A page break is a line of three or more `=`.
- Title page: first thing in the document, `key: value`, keys may have spaces, values inline or indented (3+ spaces or a tab). Minimal keys: Title, Credit, Author/Authors, Source, Draft date, Contact. Other keys allowed as metadata.
- Indenting: leading tabs/spaces are ignored for every element except Action.
- "When in doubt, Fountain returns text as Action."

## Decisions (settled)
- Hybrid AST: sections own children (tree). Scenes are NOT containers in v1. Parentheticals and dialogue are ordered items in a `DialogueBlock`. Dual dialogue will be `DualDialogue {first, second}`. Centered will be its own variant, one per line.
- Every node has only a byte `Span`. Line/column are derived from `SourceFile`. Column is 1-based scalar values.
- Original source is never modified. Run text keeps tabs as written. Tab expansion belongs to normalization, not to run text.
- Whole-line boneyard counts as a blank line for classification (Q1A).
- Strict heading rule: a heading-like first line in a multi-line paragraph becomes Action plus an Ambiguous warning (Q2A).
- Title page recognition: first paragraph, first line is `Key:` with a known key or a non-empty value (Q3A). Leading blank lines before it are allowed.
- Unterminated `/*`: literal text plus an Incomplete Error (Q4A).
- Extra blank lines are not AST nodes. They are derivable from gaps between spans.
- Testing: golden files for whole fixtures plus assertions for spans, diagnostics and preservation. Output is a tree with line:col ranges. Exit code 1 only for Error diagnostics.
- Implementation order: (1) done, (2) done, (3) done, (4) notes, boneyard, inline emphasis, (5) dual dialogue, scene numbers, forced elements, lyrics, centered.
- Title block below a leading section or synopsis line (Q5C): stays Action, because the spec says the title page is "always the first thing". The parser adds an Ambiguous Warning when the first paragraph, after leading `#`, `=` or `===` lines, would parse as a title page. Nothing else triggers it.

## Assumptions (my defaults where the spec is silent)
- Classification ignores leading spaces/tabs (spec: Indenting) and trailing whitespace, except a transition must end exactly in `TO:`.
- Uppercase test: at least one uppercase char and no lowercase chars. Caseless scripts need `@`.
- A whitespace-only line is a connector, not blank.
- Marker lines (`#`, `=`, `===`) are recognized only as leading lines of a paragraph. They split the paragraph, and the rest is classified as if a blank line preceded it.
- `#` needs no following space. `==` is a synopsis. Section/synopsis content keeps trailing whitespace.
- Title page keys: letters, digits, spaces, `-`, `_`. Matching is case-insensitive. Duplicate keys are kept in order. Bad title-page lines become `Unknown` plus a Warning (Malformed).
- Emphasis: simplified Markdown flanking rules (opener not followed by whitespace, closer not preceded by whitespace, no crossing line breaks, `\` escapes).
- A second `^` block after a completed dual pair is ordinary dialogue plus a Warning.
- Unterminated `[[` closes at the next blank line, stays literal, and gets a Warning.
- Invalid UTF-8 stops at load with a byte offset (the only fail-fast case).

## Rejected
- Binary-only crate (cannot be integration-tested). Parentheticals as children of dialogue lines. Lenient heading rule by default. Storing six coordinates per node.

## Findings from my real screenplay (test.fountain, 223,657 bytes, 6,776 lines)
- Parses with exit code 0.
- It starts with a `# Title` section line directly above the title keys (`Title:`, indented title, `Draft Date:`), with no blank line between. Today the title block is parsed as Action. See Open question 1.
- It uses `> FADE IN:` (forced transition), `#1#` scene numbers in headings, `_**...**_` emphasis. All are still plain text until stages 4 and 5.
- Diagnostics: 0. Summary: `blocks=2435 errors=0 warnings=0`. No heading-without-blank-line cases and no `Unknown` lines in 6,776 lines.

## Open questions
- None.

## Next steps
- Stage 4, step 0: implement the Q5C warning in `parse()`. Add a unit test. Do not change any golden file.
- Stage 4a: boneyard and notes. A pre-scan finds boneyards. The paragraph splitter must become boneyard-aware. Add `Inline::Note`, `Inline::Boneyard` and block-level `Note`/`Boneyard` variants. A standalone note paragraph is a block, and classification looks at the real blank lines in the source.
- Stage 4b: inline emphasis, escapes (an escaped char is its own run), normalized run text, tab expansion for Action.
- Stage 5: dual dialogue, scene numbers, forced elements (`.`, `!`, `@`, `>`), lyrics, centered text.
- Final: README with a decisions log and one fixture per decision.


