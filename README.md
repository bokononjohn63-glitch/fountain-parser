# fountain-parser

A handwritten, recoverable parser for the [Fountain 1.1](https://fountain.io/syntax/) screenplay format. Written in Rust, standard library only. One Cargo package: a library and a thin binary.

Every node in the syntax tree carries an exact source span, so later tools (analysis, proofreading, editor integration) can point back to the original text.

## Quick start

Requires Rust 1.88 or newer.

```powershell
cargo run -- path\to\file.fountain
```

The program prints the file info, a document tree with `line:col` ranges, the diagnostics and a summary.

| Exit code | Meaning |
|-----------|---------|
| 0 | Parsed. No Error diagnostics. Warnings may exist. |
| 1 | Parsed, but at least one Error diagnostic. |
| 2 | Usage error, unreadable file, or invalid UTF-8 (the message gives the byte offset). |

## JSON output

```powershell
cargo run -- --json path\to\file.fountain
```

The program prints one line of JSON and a newline instead of the tree. The flag may come before or after the path. Exit codes are the same. Errors still go to stderr as text. To read the output, pipe it through a formatter such as `python -m json.tool`.

The library function is `fountain_parser::json::to_json(&Document)`. The library has no dependencies. The output is about 30 times the size of the source, because every node carries a full span.

Top-level fields: `version` (currently 1), `file` (`path`, `bytes`, `lines`, `bom`), `title_page` (an object or `null`), `blocks`, `diagnostics` and `summary` (`blocks`, `errors`, `warnings`).

`bytes` counts the text after a leading byte-order mark, and `bom` tells whether the file had one. Every node has a `type` and a `span`. A span has the byte offsets `start` and `end` (end exclusive) and the 1-based `start_line`, `start_column`, `end_line` and `end_column`. Columns count Unicode characters. An absent optional value is `null`.

| Block `type` | Other fields |
|--------------|--------------|
| `scene_heading` | `content`, `number` (`null` or `{text, span}`) |
| `action`, `centered`, `transition`, `lyric`, `synopsis` | `content` |
| `dialogue` | `character`, `body` |
| `dual_dialogue` | `first`, `second` (both `dialogue` objects) |
| `section` | `level`, `heading`, `heading_span`, `children` |
| `note` | `text` |
| `page_break`, `boneyard` | none |

- `content` and `heading` are lists of inline nodes: `text` (`text` and `style` with `bold`, `italic`, `underline`), `line_break`, `note` (`text`) and `boneyard`.
- `character` has `name`, `extensions` (a list of `{text, span}`), `dual_marker` (a span or `null`) and `span`.
- `body` is a list of `parenthetical` and `dialogue` nodes, each with `content`.
- `title_page` has `entries` (each with `key`, `key_span`, `values` and `span`), `unrecognized` (a list of `{span}`) and `span`. Each value has `content` and `span`.
- Each diagnostic has `severity` (`error` or `warning`), `kind` (`malformed`, `incomplete` or `ambiguous`), `message` and `span`.

## Sample output

Input (`tests/fixtures/stage2.fountain`):

```
INT. HOUSE - DAY

MOM sits at the table.
She does not look up.

MOM (V.O.)
(softly)
You came back.
I never thought you would.

DAD
Hello.

CUT TO:

EXT. GARDEN - NIGHT
It is raining.

THE END
```

Output:

```
file: tests/fixtures/stage2.fountain
bytes: 211
lines: 19

Document
  SceneHeading 1:1-1:17 "INT. HOUSE - DAY"
  Action 3:1-4:22 "MOM sits at the table.\nShe does not look up."
  DialogueBlock 6:1-9:27
    Character 6:1-6:11 "MOM"
      Extension 6:5-6:11 "V.O."
    Parenthetical 7:1-7:9 "(softly)"
    Dialogue 8:1-9:27 "You came back.\nI never thought you would."
  DialogueBlock 11:1-12:7
    Character 11:1-11:4 "DAD"
    Dialogue 12:1-12:7 "Hello."
  Transition 14:1-14:8 "CUT TO:"
  Action 16:1-17:15 "EXT. GARDEN - NIGHT\nIt is raining."
  Action 19:1-19:8 "THE END"

Diagnostics (1)
  warning (ambiguous) 16:1-16:20: line looks like a scene heading but is not followed by a blank line; treated as action

Summary: blocks=7 errors=0 warnings=1
```

Styled text runs print as `{bi|text}`. The flags are `b` bold, `i` italic, `u` underline.

## Architecture

| File | Role | Visibility |
|------|------|------------|
| `source.rs` | `SourceFile`, `Span` (half-open UTF-8 byte range), `Position`. | public |
| `boneyard.rs` | Finds `/* ... */`, merges lines a boneyard spans, reports unterminated ones. | private |
| `paragraph.rs` | Splits the source into paragraphs and boneyard chunks. | public |
| `emphasis.rs` | `*`, `**`, `***`, `_` and backslash escapes. | private |
| `inline.rs` | Turns text into inline runs: notes, boneyards, emphasis. | private |
| `elements.rs` | Element types: headings, action, dialogue parts, notes and so on. | public |
| `document.rs` | `Document`, `Block`, `Section`, `DialogueBlock`, title page types. | public |
| `diagnostics.rs` | `Severity` and `DiagnosticKind`. | public |
| `parser.rs` | `parse(SourceFile) -> Document`. Classifies paragraphs and nests sections. | public |
| `parser/tests.rs` | Unit tests for `parser.rs`. | test only |
| `title_page.rs` | Title page parsing. | public |
| `display.rs` | Renders the tree for the binary and the golden tests. | public |
| `json.rs` | `to_json(&Document) -> String`. Compact JSON with spans and positions. | public |
| `main.rs` | The thin binary. | n/a |

Parse flow: report unterminated boneyards, split chunks, try the title page on the first paragraph, then for each paragraph peel marker lines, notes and centered lines, classify the rest, and finally nest sections.

## AST model

- Hybrid tree. Sections own their children. Scenes are not containers.
- A `DialogueBlock` holds ordered items: character, parentheticals and dialogue lines. Dual dialogue is `DualDialogue` with two blocks.
- Every node has one byte `Span`. Line and column are derived from `SourceFile` when needed.
- The source is never modified. Run text keeps tabs as written. `expand_tabs` is a helper for consumers.

## Spec coverage

Supported: title page, scene headings (natural and forced) with scene numbers, action, character, dialogue, parentheticals, dual dialogue, lyrics, transitions, centered text, sections, synopses, page breaks, notes, boneyards, emphasis and backslash escapes.

Where the spec is silent, these defaults apply:

- Classification ignores leading spaces and tabs and trailing whitespace. A transition must end exactly in `TO:`.
- Uppercase means at least one uppercase character and no lowercase characters.
- A whitespace-only line is a connector, not a blank line.
- Marker lines (`#`, `=`, `===`) count only as leading lines of a paragraph.
- Title page keys use letters, digits, spaces, `-` and `_`. They are case-insensitive. Duplicates are kept. Bad lines become `Unknown` plus a warning.
- A second `^` block after a completed dual pair is ordinary dialogue plus a warning.
- Invalid UTF-8 stops at load.
- A leading UTF-8 byte-order mark is removed when the source is created. Offsets count from the text after it.

The spec is the authority, not any particular screenplay.

## Decisions log

"Unit" means a named unit test in `src/`. Fixtures are in `tests/fixtures/`.

### AST and spans

| ID | Decision | Reason | Proof |
|----|----------|--------|-------|
| A1 | Sections own children. Scenes are not containers. | Matches the spec's invisible sections and keeps v1 simple. | `stage3`, `stage5b` |
| A2 | Parentheticals and dialogue are ordered items in one `DialogueBlock`. | Keeps the order of the source. | `stage2`; unit `builds_dialogue_block_with_ordered_items` |
| A3 | A section's span covers its last descendant. | Consumers can fold a section by span. | `stage3`; unit `section_span_covers_its_last_descendant` |
| A4 | Skipped heading levels attach to the nearest shallower section. | No orphan sections. | unit `skipped_levels_attach_to_the_nearest_shallower_section` |
| A5 | Each node has only a byte span. | Smaller nodes. Line and column come from `SourceFile`. | `source` unit tests |
| A6 | A leading UTF-8 byte-order mark is removed when the source is created. Offsets count from the text after it. The tree prints `bom: yes` and the JSON has `file.bom`. | Editors and Python's `utf-8-sig` see the text without it. Left in, it breaks the title page and the first heading. | `tests/bom.rs` |
| A7 | `SourceFile::line_column` and `offset_at` convert between byte offsets and 0-based line and column in UTF-8, UTF-16 or UTF-32 units. A column past the end of a line gives the line end. A column inside a character gives `None`. | Editor protocols such as LSP count columns in a negotiated unit, and UTF-16 is the default. The tree's `Position` counts characters, which is neither. | `tests/positions.rs` |
| A8 | `SourceFile::from_text` creates a source with no path. | An editor buffer has no file. | `tests/positions.rs` |

### Boneyards and notes

| ID | Decision | Reason | Proof |
|----|----------|--------|-------|
| B1 | A whole-line boneyard counts as blank and becomes `Block::Boneyard`. | The spec says boneyard text is ignored. | `stage4a`, `stage5b` |
| B2 | A boneyard spanning lines merges into one logical line, even across blank lines. | A boneyard may span any amount. | `stage4a` |
| B3 | Classification reads the raw line. A note or boneyard on a cue or transition line makes the paragraph Action. | The spec returns text as Action when in doubt. | unit `inline_boneyard_keeps_the_text_around_it` |
| B4 | A paragraph of only notes becomes one `Block::Note` per note. | One note, one node. | unit `paragraph_of_only_notes_becomes_note_blocks` |
| B5 | A note may span lines inside one element but never crosses an element boundary. | Keeps elements intact. | `stage4a`; unit `note_may_span_lines_of_one_element` |
| B6 | An unclosed `[[` stays literal text plus a Warning (Incomplete). | Recoverable parse. | `stage6`, `edge_cases` |
| B7 | An unterminated `/*` stays literal text plus an Error (Incomplete). | The rest of the file may be hidden, so this is serious. | `edge_cases` |

### Headings and scene numbers

| ID | Decision | Reason | Proof |
|----|----------|--------|-------|
| H1 | Strict heading rule. A heading-like first line in a multi-line paragraph becomes Action plus an Ambiguous warning. | The spec needs a blank line before and after a heading. | `stage2`, `edge_cases`; unit `forced_heading_in_a_longer_paragraph_is_action_with_a_warning` |
| H2 | A scene number is a trailing `#id#` after a space or tab. The id uses alphanumerics, `-` and `.`. It is stored apart from the heading text. | Matches the spec. | `stage5a` |
| H3 | A malformed scene number stays in the heading text. | Do not drop user text. | `edge_cases`; unit `malformed_scene_numbers_stay_in_the_heading` |

### Forced elements and centered text

| ID | Decision | Reason | Proof |
|----|----------|--------|-------|
| F1 | The forcing character is left out of the text. The block span still covers it. | Clean text and exact spans. | `stage5a` |
| F2 | `!` makes the whole paragraph Action. | Matches the spec. | `stage5a` |
| F3 | `@` makes a character in any case. A single-line `@BOB` stays Action with `@` kept literal. | A character needs dialogue. | unit `forced_character_allows_any_case_and_extensions` |
| F4 | `>` on a single line is a Transition. A multi-line paragraph is literal Action. | Matches the spec. | `stage5a`; unit `forced_transition_drops_the_arrow` |
| F5 | A forced heading `.` needs a letter or digit next. | Avoids `...` becoming a heading. | `stage5a`; unit `forced_scene_heading_needs_a_letter_or_digit_after_the_dot` |
| F6 | Centered text is one block per line. Only a paragraph made entirely of `>text<` lines is centered. Content is trimmed. | Matches the spec. A mix stays Action. | `stage5a`, `edge_cases` |
| F7 | A transition must end exactly in `TO:`. | Spaces after the colon make it Action. | `edge_cases`; unit `transition_must_end_exactly_in_to_colon` |

### Dialogue, dual dialogue and lyrics

| ID | Decision | Reason | Proof |
|----|----------|--------|-------|
| D1 | `^` ends the second character line. Spaces before it are allowed. It works after extensions and on forced cues. | Matches the spec. | `stage5b` |
| D2 | A `^` with no partner becomes ordinary dialogue plus a Warning (Malformed). | Recoverable parse. | `stage5b` |
| D3 | A third `^` block after a completed pair is ordinary dialogue plus a warning. | A pair has only two sides. | `stage5b` |
| D4 | Dual dialogue nests inside sections. | Sections own children. | `stage5b` |
| L1 | Each `~` line is one `Lyric`. A paragraph that mixes `~` lines with other lines, or an empty `~`, stays Action. `!~` forces Action. | Matches the spec. | `stage5b` |

### Emphasis and inline text

| ID | Decision | Reason | Proof |
|----|----------|--------|-------|
| E1 | Markers pair by exact kind and count inside one text segment. | Predictable results. | `stage4b` |
| E2 | Notes and boneyards break pairs. | A note is not part of the text. | `stage4b` |
| E3 | `_` does not act inside a word. | Matches common Markdown behavior. | unit `underscore_does_not_act_inside_a_word` |
| E4 | Backslash escapes ASCII punctuation. The escaped character is its own run and includes the backslash in its span. | Exact spans. | `stage4b` |
| E5 | Emphasis never crosses a line break. | Matches the spec. | unit `emphasis_never_crosses_a_line_break` |
| E6 | Run text has markers and escape backslashes removed. | Consumers read clean text. | `stage4b` |
| E7 | Section headings, synopses and title page values use the same inline rules. Each is one line. | One rule set for all text. | `stage6` |

### Title page

| ID | Decision | Reason | Proof |
|----|----------|--------|-------|
| T1 | Only the first paragraph can be a title page. | Matches the spec. | `stage3`; unit `title_page_is_the_first_paragraph_only` |
| T2 | Values may be inline or indented by three or more spaces or a tab. | Matches the spec. | `stage3` |
| T3 | Title keys below a leading section, synopsis or page break line stay Action plus an Ambiguous warning. | Ambiguous input. Do not guess. | `edge_cases`; unit `title_keys_below_a_marker_line_stay_action_with_a_warning` |
| T4 | A malformed title line becomes `Unknown` plus a Warning (Malformed). | Recoverable parse. | unit `malformed_lines_are_kept_as_unrecognized` |
| T5 | `> FADE IN:` at the top is a transition, not a title page. | A title page needs `key: value`. | unit `fade_in_is_not_a_title_page` |

### JSON output

| ID | Decision | Reason | Proof |
|----|----------|--------|-------|
| J1 | The writer is hand-written and the library has no dependencies. `serde_json` is a dev-dependency used only by tests. | Std-only is a project rule. The AST holds only byte spans, so a derived serializer could not produce line and column anyway. | `tests/json_output.rs` |
| J2 | The output is compact: one line and a trailing newline. | Smaller output. A formatter makes it readable. | unit `minimal_document_has_the_documented_layout` |
| J3 | Every span carries byte offsets and 1-based line and column. Columns count Unicode characters. | Consumers get positions without rereading the file. | `tests/json_output.rs` (`spans_agree_with_the_source`) |
| J4 | The top level has `version`, currently 1. | Consumers can detect a layout change. | unit `minimal_document_has_the_documented_layout` |
| J5 | Every node has a snake_case `type`. An absent optional value is `null`, never omitted. | Stable keys for consumers. | unit `absent_optional_values_are_null` |
| J6 | `--json` selects JSON. The tree stays the default. Exit codes and stderr messages do not change. | The Python app runs one subprocess and reads stdout. | checked by hand |

### Diagnostics

| ID | Decision | Reason | Proof |
|----|----------|--------|-------|
| G1 | Severity is Error or Warning. Kind is Malformed, Incomplete or Ambiguous. | Small, clear vocabulary. | `stage2`, `stage5b`, `stage6`, `edge_cases` |
| G2 | Exit code 1 only for Error diagnostics. | Warnings are advice, not failure. | `edge_cases` |

## Rejected approaches

- Binary-only crate. A library is needed for later consumers.
- Parentheticals as children of dialogue lines.
- A lenient heading rule by default.
- Six coordinates per node. One byte span is enough.

## Testing

Quality gate:

```powershell
cargo fmt
cargo test
cargo clippy --all-targets -- -D warnings
```

Golden tests render `tests/fixtures/<name>.fountain` and compare it with `<name>.expected`. To rewrite one expected file:

```powershell
$env:UPDATE_GOLDEN = "1"; cargo test <test_name>; Remove-Item Env:UPDATE_GOLDEN
```

Review the diff of the expected file before committing it.

Fixture rules:

- `.gitattributes` marks `*.fountain` and `*.expected` as `-text`, so line endings are kept byte for byte.
- `.gitignore` ignores all `.fountain` files except those in `tests/fixtures/`.
- Real screenplays are never committed.

Golden tests check the rendered tree and diagnostics. They do not check exit codes.

`tests/invariants.rs` checks spans, nesting and ordering on every fixture, on CRLF variants, on every prefix and on seeded random mutations. Set `FOUNTAIN_REAL` to the path of a larger file to include it.

`tests/json_output.rs` parses the JSON of every fixture with `serde_json` and checks the layout and every span against the source.

`tests/bom.rs` checks that a leading byte-order mark is removed, reported and does not change the tree.

`tests/positions.rs` checks that every offset in every fixture, in CRLF variants and in text with multibyte characters round-trips through `line_column` and `offset_at` in all three units.

## Limitations and non-goals

Out of scope for now: stdin, CLI options other than `--json`, analysis, Python bindings, editor integration and an LSP server.
