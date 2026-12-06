# Fountain parser: project state (Stage 5a committed)

Paste this as the first message of a new chat. Then ask for the Stage 5b plan.

## Goal and scope
- Standalone, handwritten Fountain 1.1 parser in Rust. One Cargo package (lib + thin bin). Std only.
- `cargo run -- file.fountain` prints file info, a document tree with line:col ranges, diagnostics, summary.
- Out of scope for now: JSON, stdin, CLI options, analysis, Python bindings, VS Code, LSP.
- Future consumers: analysis library, Python proofreading app (local LLMs), VS Code. The AST must support exact source locations for them.
- Spec is the authority (https://fountain.io/syntax/), not my screenplay. GitHub blocks automated access to the reference parsers' source, so only the spec was verified.

## Environment and process
- Main machine: Windows 11, PowerShell 7. Secondary: Xubuntu laptop. Rust (rustup, stable) on both. `rust-toolchain.toml`: stable + rustfmt + clippy.
- I implement everything myself. Assistant gives downloadable whole files (copy over the repo), only for files it has seen in full in the current chat. Code must be professional, idiomatic Rust. No tutorial text.
- Assistant cannot compile. I paste compiler output when something breaks.
- Quality gate: `cargo fmt`, `cargo test`, `cargo clippy --all-targets -- -D warnings`.
- Golden tests: `UPDATE_GOLDEN=1 cargo test <name>` rewrites one expected file. In PowerShell clear it with `Remove-Item Env:UPDATE_GOLDEN`.
- Fixtures: `.gitattributes` has `*.fountain -text` and `*.expected -text`. `.gitignore` ignores `/**/*.fountain` except `tests/fixtures/*.fountain`. Never commit my real screenplay (`test.fountain`).
- Git: branch per stage from `main` (`feat/stage-<name>`), commit only on a green gate, push, PR on GitHub, merge, `git switch main; git pull`. Never use `git checkout src tests` as a rollback (it destroys uncommitted work). Use `git stash -u`.

## Code layout (src/)
- `source.rs`: `Span {start,end}` (half-open UTF-8 byte range), `Position`, `SourceFile` (`lines`, `slice`, `position`, `line_count`, `text`, `path`).
- `boneyard.rs` (private): `next_boneyard`, `logical_lines` (merges lines that a boneyard spans), `is_boneyard_only`, `unterminated` (Error diagnostics).
- `paragraph.rs`: `Paragraph`, `Chunk {Paragraph, Boneyard(Span)}`, `split_chunks`, `split_paragraphs`, `lines_span`. A whole-line boneyard counts as blank.
- `emphasis.rs` (private): `parse_emphasis(text, from, to, out)`. `*`, `**`, `***`, `_`, backslash escapes.
- `inline.rs` (private): `Indent {Keep, Ignore}`, `content_span`, `parse_inlines(source, lines, indent, diagnostics)`. Handles notes `[[...]]`, boneyards, then emphasis.
- `elements.rs`: `Style` (+`tag`), `expand_tabs`, `TextRun`, `Inline {Text, LineBreak, Note, Boneyard}`, `plain_text`, `Note`, `Boneyard`, `SceneHeading {content, number: Option<SceneNumber>, span}`, `SceneNumber {text, span}`, `Action`, `Centered`, `Transition`, `Extension`, `Character`, `Parenthetical`, `DialogueText`, `raw_inlines` (still used for section, synopsis and title page text), `Synopsis`, `PageBreak`, `Unknown`.
- `document.rs`: `Document`, `Block {SceneHeading, Action, Centered, Transition, Dialogue, Section, Synopsis, PageBreak, Note, Boneyard}`, `Section`, `DialogueBlock`, `DialogueItem`, `TitlePage`, `TitleEntry`, `TitleValue`.
- `diagnostics.rs`: `Severity {Error, Warning}` x `DiagnosticKind {Malformed, Incomplete, Ambiguous}`.
- `parser.rs`: `parse(SourceFile) -> Document`. Flow: unterminated-boneyard errors, split chunks, title page on first paragraph (else Q5C warning), per paragraph: peel marker lines, standalone notes, centered lines, else `classify` (forced `!` `@` `>` `.`, natural heading, transition, character + dialogue, else Action), then nest sections.
- `title_page.rs`, `display.rs` (tree output; styled runs as `{bi|text}`; `SceneNumber` child line), `main.rs` (exit 0 OK, 1 if any Error diagnostic, 2 usage/read/UTF-8).
- Tests: 77 unit tests + 5 golden tests (`stage2`, `stage3`, `stage4a`, `stage4b`, `stage5a`).

## Spec facts verified (fountain.io, Dec 2026)
- Scene heading: INT, EXT, EST, INT./EXT, INT/EXT, I/E followed by dot or space, case-insensitive. Blank line before and after. Forced with a single `.` plus alphanumeric. Optional scene number `#...#` at the end (alphanumerics, dashes, periods).
- Action: anything else. Forced with `!`. Tabs become four spaces. Leading whitespace kept.
- Character: all-uppercase line, blank line before, none after, at least one letter. Extensions in parentheses, any case. Forced with `@`.
- Dialogue follows Character or Parenthetical. Parentheticals follow Character or Dialogue. A line of two spaces connects an "empty" dialogue line.
- Dual dialogue: `^` as the last character of the SECOND character line, spaces before it allowed.
- Transition: uppercase, blank lines around, ends in `TO:`. Forced with `>`. Spaces after the colon make it Action.
- Centered text `>text<` is an Action element. Leading spaces not preserved.
- Lyrics: `~` on each line.
- Emphasis follows Markdown: `*` italics, `**` bold, `***` both, `_` underline. Backslash escapes. Spaces around markers matter. Never crosses a line break.
- Notes `[[...]]` may span lines; an empty line inside needs two spaces. Boneyard `/* ... */` may span any amount including blank lines.
- Sections `#`, synopses `=` are invisible in output. Page break is `===` or more.
- Title page: first thing in the document, `key: value`, values inline or indented (3+ spaces or a tab).
- Indenting: leading tabs/spaces ignored for every element except Action.
- "When in doubt, Fountain returns text as Action."

## Decisions (settled)
- Hybrid AST: sections own children. Scenes are NOT containers in v1. Parentheticals and dialogue are ordered items in a `DialogueBlock`. Dual dialogue will be `DualDialogue {first, second}`. Centered is its own block, one per line (done).
- Every node has only a byte `Span`. Line/column derived from `SourceFile`.
- Original source never modified. Run text keeps tabs as written. Run text has emphasis markers and escape backslashes removed. `expand_tabs` is a helper for consumers.
- Whole-line boneyard counts as blank and becomes `Block::Boneyard`. A boneyard spanning lines merges into one logical line. Classification reads the raw line (a note or boneyard on a cue or transition line makes the paragraph Action).
- A paragraph of only notes becomes one `Block::Note` per note. A note cannot cross an element boundary. Unclosed `[[` stays literal plus Warning (Incomplete). Unterminated `/*` stays literal plus Error (Incomplete).
- Strict heading rule: a heading-like first line in a multi-line paragraph becomes Action plus an Ambiguous warning (natural and forced).
- Title block below a leading section/synopsis/page break line stays Action plus an Ambiguous warning (Q5C).
- Emphasis: markers pair by exact kind and count within one text segment. Notes and boneyards break pairs. `_` does not act inside words. Backslash escapes ASCII punctuation; an escaped char is its own run including the backslash.
- Forced elements: the forcing character is left out of the text, and the block span still covers it. `!` makes the whole paragraph Action. `@` makes a character (any case); a single-line `@BOB` stays Action with `@` kept literal. `>` on a single line is a Transition; multi-line is literal Action. `.` needs an alphanumeric next.
- Centered: only a paragraph whose every line is `>text<` becomes centered blocks; content is trimmed. A mix stays Action.
- Scene number: trailing `#id#` after a space or tab, id of alphanumerics, `-`, `.`. Stored in `SceneHeading.number`, excluded from `content`. Malformed numbers stay in the heading text.
- Testing: golden files per stage plus unit assertions. Exit code 1 only for Error diagnostics.

## Assumptions (my defaults where the spec is silent)
- Classification ignores leading spaces/tabs and trailing whitespace, except a transition must end exactly in `TO:`.
- Uppercase test: at least one uppercase char and no lowercase chars.
- A whitespace-only line is a connector, not blank.
- Marker lines (`#`, `=`, `===`) are recognized only as leading lines of a paragraph.
- Title page keys: letters, digits, spaces, `-`, `_`; case-insensitive; duplicates kept; bad lines become `Unknown` plus Warning (Malformed).
- A second `^` block after a completed dual pair is ordinary dialogue plus a Warning.
- Section, synopsis and title-page text still use raw runs (no emphasis or notes).
- Invalid UTF-8 stops at load with a byte offset.

## Rejected
- Binary-only crate. Parentheticals as children of dialogue lines. Lenient heading rule by default. Storing six coordinates per node.

## Findings from my real screenplay (test.fountain, 223,657 bytes, 6,776 lines)
- Exit code 0. `blocks=2435 errors=0 warnings=1` (the Q5C warning on the `# Title` line above the title keys).
- Scene numbers `#1#` etc. are now split off headings. `> FADE IN:` is a Transition. `_**...**_` shows as `{bu|...}`.

## Open questions
- None.

## Next steps
- Merge `feat/stage-5a-forced-elements` into `main` via PR.
- Stage 5b: dual dialogue (`^`), lyrics (`~`).
- Possible later: emphasis and notes in section, synopsis and title-page text.
- Final: README with a decisions log and one fixture per decision.
