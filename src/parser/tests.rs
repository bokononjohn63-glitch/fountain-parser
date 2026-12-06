use std::path::PathBuf;

use super::*;
use crate::elements::{Style, plain_text};

fn parse_str(text: &str) -> Document {
    parse(SourceFile::new(
        PathBuf::from("test.fountain"),
        text.to_owned(),
    ))
}

fn first_block(text: &str) -> Block {
    parse_str(text).blocks.remove(0)
}

#[test]
fn scene_heading_prefixes() {
    for yes in [
        "INT. A",
        "ext. a",
        "EST. A",
        "I/E A",
        "INT./EXT. A",
        "int/ext a",
    ] {
        assert!(is_scene_heading(yes), "{yes}");
    }
    for no in ["INTERIOR", "EXTRA", "INT", "ESTATE", "int"] {
        assert!(!is_scene_heading(no), "{no}");
    }
}

#[test]
fn classifies_single_line_blocks() {
    let doc = parse_str("INT. HOUSE - DAY\n\nHe waits.\n\nCUT TO:\n\nBOB\n");
    assert_eq!(doc.blocks.len(), 4);
    assert!(matches!(doc.blocks[0], Block::SceneHeading(_)));
    assert!(matches!(doc.blocks[1], Block::Action(_)));
    assert!(matches!(doc.blocks[2], Block::Transition(_)));
    assert!(matches!(doc.blocks[3], Block::Action(_)));
    assert!(doc.diagnostics.is_empty());
}

#[test]
fn transition_must_end_exactly_in_to_colon() {
    assert!(matches!(first_block("CUT TO:\n"), Block::Transition(_)));
    assert!(matches!(first_block("CUT TO: \n"), Block::Action(_)));
    assert!(matches!(first_block("cut to:\n"), Block::Action(_)));
}

#[test]
fn indentation_is_ignored_except_in_action() {
    let text = "\t\t\t\tCUT TO:\n\nINT. GARAGE - DAY\n\n\t\t\tBRICK\n\tThis is everybody.\n\n\
                    \t\t\tSTEEL\n\t\t(starting the engine)\n\tSo much for retirement!\n";
    let doc = parse_str(text);
    assert_eq!(doc.blocks.len(), 4);
    let Block::Transition(transition) = &doc.blocks[0] else {
        panic!("expected transition");
    };
    assert_eq!(plain_text(&transition.content), "CUT TO:");
    assert!(matches!(doc.blocks[1], Block::SceneHeading(_)));
    let Block::Dialogue(brick) = &doc.blocks[2] else {
        panic!("expected dialogue");
    };
    assert_eq!(brick.character.name, "BRICK");
    let Block::Dialogue(steel) = &doc.blocks[3] else {
        panic!("expected dialogue");
    };
    let [
        DialogueItem::Parenthetical(paren),
        DialogueItem::Dialogue(line),
    ] = steel.body.as_slice()
    else {
        panic!("expected parenthetical then dialogue");
    };
    assert_eq!(plain_text(&paren.content), "(starting the engine)");
    assert_eq!(plain_text(&line.content), "So much for retirement!");

    let Block::Action(card) = first_block("    Scott --\n    Jacob Billups\n") else {
        panic!("expected action");
    };
    assert_eq!(plain_text(&card.content), "    Scott --\n    Jacob Billups");
}

#[test]
fn builds_dialogue_block_with_ordered_items() {
    let doc = parse_str("MOM (V.O.)\n(softly)\nHello.\nAre you there?\n(beat)\nGood.\n");
    let [Block::Dialogue(block)] = doc.blocks.as_slice() else {
        panic!("expected one dialogue block");
    };
    assert_eq!(block.character.name, "MOM");
    assert_eq!(block.character.extensions.len(), 1);
    assert_eq!(block.character.extensions[0].text, "V.O.");
    assert_eq!(block.body.len(), 4);
    assert!(matches!(block.body[0], DialogueItem::Parenthetical(_)));
    let DialogueItem::Dialogue(text) = &block.body[1] else {
        panic!("expected dialogue");
    };
    assert_eq!(plain_text(&text.content), "Hello.\nAre you there?");
    assert!(matches!(block.body[2], DialogueItem::Parenthetical(_)));
    assert!(matches!(block.body[3], DialogueItem::Dialogue(_)));
}

#[test]
fn heading_without_following_blank_line_is_action_with_warning() {
    let doc = parse_str("INT. HOUSE - DAY\nHe waits.\n");
    assert!(matches!(doc.blocks[0], Block::Action(_)));
    assert_eq!(doc.diagnostics.len(), 1);
    assert_eq!(doc.diagnostics[0].severity, Severity::Warning);
    assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::Ambiguous);
}

#[test]
fn non_cue_paragraphs_are_action() {
    for text in [
        "Mom\nHello.\n",
        "123\nHello.\n",
        "MOM (V.O.\nHello.\n",
        "(BEAT)\nHello.\n",
    ] {
        let doc = parse_str(text);
        assert!(matches!(doc.blocks[0], Block::Action(_)), "{text:?}");
    }
}

#[test]
fn line_breaks_cover_the_terminator() {
    let doc = parse_str("He sits.\r\nHe waits.\r\n");
    let Block::Action(action) = &doc.blocks[0] else {
        panic!("expected action");
    };
    assert_eq!(action.content.len(), 3);
    let Inline::LineBreak(span) = &action.content[1] else {
        panic!("expected line break");
    };
    assert_eq!(doc.source.slice(*span), "\r\n");
    assert_eq!(doc.source.slice(action.span), "He sits.\r\nHe waits.");
}

#[test]
fn blocks_are_ordered_and_leave_only_line_terminators_between_them() {
    let doc = parse_str("INT. A - DAY\r\n\r\nHe sits.\r\n\r\n\r\nBOB\r\nHi.\r\n\r\nCUT TO:\r\n");
    let only_terminators = |text: &str| text.chars().all(|c| c == '\r' || c == '\n');
    let mut cursor = 0;
    for block in &doc.blocks {
        let span = block.span();
        assert!(span.start >= cursor);
        assert!(only_terminators(
            doc.source.slice(Span::new(cursor, span.start))
        ));
        cursor = span.end;
    }
    let tail = Span::new(cursor, doc.source.text().len());
    assert!(only_terminators(doc.source.slice(tail)));
}

#[test]
fn page_break_is_three_or_more_equals_signs_alone() {
    for yes in ["===", "=====", "  ===", "=== "] {
        assert!(
            matches!(first_block(&format!("{yes}\n")), Block::PageBreak(_)),
            "{yes:?}"
        );
    }
    for no in ["==", "=== x", "= ="] {
        assert!(
            matches!(first_block(&format!("{no}\n")), Block::Synopsis(_)),
            "{no:?}"
        );
    }
}

#[test]
fn marker_content_skips_the_marker_and_following_blanks() {
    let doc = parse_str("=  Set up.\n");
    let Block::Synopsis(synopsis) = &doc.blocks[0] else {
        panic!("expected synopsis");
    };
    let Inline::Text(run) = &synopsis.content[0] else {
        panic!("expected text");
    };
    assert_eq!(run.text, "Set up.");
    assert_eq!(doc.source.slice(run.span), "Set up.");
    assert_eq!(doc.source.slice(synopsis.span), "=  Set up.");

    let Block::Section(section) = first_block("## Act\n") else {
        panic!("expected section");
    };
    assert_eq!(section.level, 2);
    assert_eq!(plain_text(&section.heading), "Act");

    let Block::Section(empty) = first_block("#\n") else {
        panic!("expected section");
    };
    assert!(empty.heading.is_empty());
}

#[test]
fn marker_lines_split_a_paragraph_and_act_as_blank_lines() {
    let doc = parse_str("= Setup.\nINT. A - DAY\n");
    assert!(matches!(
        doc.blocks.as_slice(),
        [Block::Synopsis(_), Block::SceneHeading(_)]
    ));
    assert!(doc.diagnostics.is_empty());

    let doc = parse_str("= Setup.\nBOB\nHi.\n");
    assert!(matches!(
        doc.blocks.as_slice(),
        [Block::Synopsis(_), Block::Dialogue(_)]
    ));

    let doc = parse_str("He sits.\n= Not a synopsis.\n");
    assert!(matches!(doc.blocks.as_slice(), [Block::Action(_)]));
}

#[test]
fn sections_nest_by_level() {
    let doc = parse_str(
        "# Act One\n\n= Setup.\n\n## Sequence A\n\nINT. HOUSE - DAY\n\n# Act Two\n\nBOB\nHi.\n",
    );
    let [Block::Section(act_one), Block::Section(act_two)] = doc.blocks.as_slice() else {
        panic!("expected two top-level sections");
    };
    assert_eq!(plain_text(&act_one.heading), "Act One");
    let [Block::Synopsis(synopsis), Block::Section(sequence)] = act_one.children.as_slice() else {
        panic!("unexpected children of act one");
    };
    assert_eq!(plain_text(&synopsis.content), "Setup.");
    assert_eq!(sequence.level, 2);
    assert_eq!(plain_text(&sequence.heading), "Sequence A");
    assert!(matches!(
        sequence.children.as_slice(),
        [Block::SceneHeading(_)]
    ));
    assert!(matches!(act_two.children.as_slice(), [Block::Dialogue(_)]));
}

#[test]
fn skipped_levels_attach_to_the_nearest_shallower_section() {
    let doc = parse_str("# A\n\n### B\n\n## C\n");
    let [Block::Section(a)] = doc.blocks.as_slice() else {
        panic!("expected one top-level section");
    };
    let [Block::Section(b), Block::Section(c)] = a.children.as_slice() else {
        panic!("expected two child sections");
    };
    assert_eq!((b.level, c.level), (3, 2));
}

#[test]
fn section_span_covers_its_last_descendant() {
    let doc = parse_str("# A\n\n## B\n\nHello.\n\n# C\n");
    let [Block::Section(a), Block::Section(_)] = doc.blocks.as_slice() else {
        panic!("expected two top-level sections");
    };
    assert_eq!(doc.source.slice(a.span), "# A\n\n## B\n\nHello.");
    assert_eq!(doc.source.slice(a.heading_span), "# A");
}

#[test]
fn title_page_is_the_first_paragraph_only() {
    let doc = parse_str(
        "\nTitle: Big Fish\nAuthor: John August\n\nINT. A - DAY\n\nDraft date: 1/1/2000\n",
    );
    assert!(doc.title_page.is_some());
    assert_eq!(doc.blocks.len(), 2);
    assert!(matches!(doc.blocks[1], Block::Action(_)));
}

#[test]
fn fade_in_is_not_a_title_page() {
    let doc = parse_str("FADE IN:\n\nINT. A - DAY\n");
    assert!(doc.title_page.is_none());
    assert_eq!(doc.blocks.len(), 2);
}

#[test]
fn title_keys_below_a_marker_line_stay_action_with_a_warning() {
    let doc = parse_str("# Title\nTitle: X\nAuthor: Y\n\nINT. A - DAY\n");
    assert!(doc.title_page.is_none());
    let [Block::Section(section)] = doc.blocks.as_slice() else {
        panic!("expected one section");
    };
    assert!(matches!(
        section.children.as_slice(),
        [Block::Action(_), Block::SceneHeading(_)]
    ));
    assert_eq!(doc.diagnostics.len(), 1);
    assert_eq!(doc.diagnostics[0].severity, Severity::Warning);
    assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::Ambiguous);
    assert_eq!(
        doc.source.slice(doc.diagnostics[0].span),
        "Title: X\nAuthor: Y"
    );
}

#[test]
fn no_title_warning_without_a_leading_marker_or_in_later_paragraphs() {
    for text in [
        "Title: X\n",
        "# A\nHello there\n",
        "# A\n\nTitle: X\n",
        "He sits.\n# A\nTitle: X\n",
        "===\n",
    ] {
        assert!(parse_str(text).diagnostics.is_empty(), "{text:?}");
    }
}

#[test]
fn unterminated_boneyard_is_literal_text_with_an_error() {
    let doc = parse_str("He /* waits.\n");
    let [Block::Action(action)] = doc.blocks.as_slice() else {
        panic!("expected one action");
    };
    assert_eq!(plain_text(&action.content), "He /* waits.");
    assert_eq!(doc.diagnostics.len(), 1);
    assert_eq!(doc.diagnostics[0].severity, Severity::Error);
    assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::Incomplete);
    assert_eq!(doc.source.slice(doc.diagnostics[0].span), "/*");
}

#[test]
fn inline_boneyard_keeps_the_text_around_it() {
    let doc = parse_str("He /* x */waits.\n");
    let [Block::Action(action)] = doc.blocks.as_slice() else {
        panic!("expected one action");
    };
    let [
        Inline::Text(before),
        Inline::Boneyard(span),
        Inline::Text(after),
    ] = action.content.as_slice()
    else {
        panic!("expected text, boneyard, text");
    };
    assert_eq!(before.text, "He ");
    assert_eq!(doc.source.slice(*span), "/* x */");
    assert_eq!(after.text, "waits.");
    assert_eq!(plain_text(&action.content), "He waits.");
}

#[test]
fn whole_line_boneyard_is_a_block_and_acts_as_a_blank_line() {
    let doc = parse_str("INT. A - DAY\n/* cut */\nHe sits.\n");
    assert!(matches!(
        doc.blocks.as_slice(),
        [Block::SceneHeading(_), Block::Boneyard(_), Block::Action(_)]
    ));
    assert!(doc.diagnostics.is_empty());
}

#[test]
fn boneyard_spanning_blank_lines_does_not_split_a_paragraph() {
    let doc = parse_str("He /* a\n\nb */ sits.\nHe waits.\n");
    let [Block::Action(action)] = doc.blocks.as_slice() else {
        panic!("expected one action");
    };
    assert_eq!(plain_text(&action.content), "He  sits.\nHe waits.");
    assert!(doc.diagnostics.is_empty());
}

#[test]
fn inline_note_keeps_its_text_and_span() {
    let doc = parse_str("He sits [[check this]] down.\n");
    let [Block::Action(action)] = doc.blocks.as_slice() else {
        panic!("expected one action");
    };
    let [Inline::Text(_), Inline::Note(note), Inline::Text(_)] = action.content.as_slice() else {
        panic!("expected text, note, text");
    };
    assert_eq!(note.text, "check this");
    assert_eq!(doc.source.slice(note.span), "[[check this]]");
}

#[test]
fn note_may_span_lines_of_one_element() {
    let doc = parse_str("He sits [[one\ntwo]] down.\nThen leaves.\n");
    let [Block::Action(action)] = doc.blocks.as_slice() else {
        panic!("expected one action");
    };
    let [
        Inline::Text(_),
        Inline::Note(note),
        Inline::Text(_),
        Inline::LineBreak(_),
        Inline::Text(_),
    ] = action.content.as_slice()
    else {
        panic!("unexpected inlines");
    };
    assert_eq!(note.text, "one\ntwo");
    assert!(doc.diagnostics.is_empty());
}

#[test]
fn whitespace_only_line_does_not_end_a_note() {
    let doc = parse_str("A [[one\n  \ntwo]] b\n");
    let [Block::Action(action)] = doc.blocks.as_slice() else {
        panic!("expected one action");
    };
    let [Inline::Text(_), Inline::Note(note), Inline::Text(_)] = action.content.as_slice() else {
        panic!("expected text, note, text");
    };
    assert_eq!(note.text, "one\n  \ntwo");
}

#[test]
fn emphasis_and_escapes_in_action() {
    let Block::Action(action) = first_block("He *runs* \\*not\\* _fast_.\n") else {
        panic!("expected action");
    };
    assert_eq!(plain_text(&action.content), "He runs *not* fast.");
    let styled: Vec<&str> = action
        .content
        .iter()
        .filter_map(|inline| match inline {
            Inline::Text(run) if run.style != Style::default() => Some(run.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(styled, ["runs", "fast"]);
}

#[test]
fn emphasis_in_dialogue() {
    let Block::Dialogue(block) = first_block("BOB\n**Hi.**\n") else {
        panic!("expected dialogue");
    };
    let [DialogueItem::Dialogue(text)] = block.body.as_slice() else {
        panic!("expected one dialogue item");
    };
    assert!(matches!(
        text.content.as_slice(),
        [Inline::Text(run)] if run.style.bold && run.text == "Hi."
    ));
}

#[test]
fn emphasis_never_crosses_a_line_break() {
    let Block::Action(action) = first_block("a *b\nc* d\n") else {
        panic!("expected action");
    };
    assert_eq!(plain_text(&action.content), "a *b\nc* d");
    assert!(action.content.iter().all(|inline| match inline {
        Inline::Text(run) => run.style == Style::default(),
        _ => true,
    }));
}

#[test]
fn paragraph_of_only_notes_becomes_note_blocks() {
    let doc = parse_str("[[Rewrite this.]]\n\nHe sits.\n");
    let [Block::Note(note), Block::Action(_)] = doc.blocks.as_slice() else {
        panic!("expected note then action");
    };
    assert_eq!(note.text, "Rewrite this.");

    let doc = parse_str("[[a]]\n[[b]]\n");
    assert!(matches!(
        doc.blocks.as_slice(),
        [Block::Note(_), Block::Note(_)]
    ));

    let doc = parse_str("[[a]] text\n");
    assert!(matches!(doc.blocks.as_slice(), [Block::Action(_)]));
}

#[test]
fn unterminated_note_stays_text_with_a_warning() {
    let doc = parse_str("He sits [[oops\n\nMore.\n");
    let [Block::Action(first), Block::Action(_)] = doc.blocks.as_slice() else {
        panic!("expected two actions");
    };
    assert_eq!(plain_text(&first.content), "He sits [[oops");
    assert_eq!(doc.diagnostics.len(), 1);
    assert_eq!(doc.diagnostics[0].severity, Severity::Warning);
    assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::Incomplete);
    assert_eq!(doc.source.slice(doc.diagnostics[0].span), "[[");
}

#[test]
fn forced_scene_heading_needs_a_letter_or_digit_after_the_dot() {
    let Block::SceneHeading(heading) = first_block(".SNIPER SCOPE POV\n") else {
        panic!("expected scene heading");
    };
    assert_eq!(plain_text(&heading.content), "SNIPER SCOPE POV");
    assert!(matches!(first_block(".5 miles\n"), Block::SceneHeading(_)));
    for text in ["..\n", "...\n", ". x\n", ".\n"] {
        assert!(matches!(first_block(text), Block::Action(_)), "{text:?}");
    }
}

#[test]
fn forced_heading_in_a_longer_paragraph_is_action_with_a_warning() {
    let doc = parse_str(".A PLACE\nHe waits.\n");
    let [Block::Action(action)] = doc.blocks.as_slice() else {
        panic!("expected one action");
    };
    assert_eq!(plain_text(&action.content), ".A PLACE\nHe waits.");
    assert_eq!(doc.diagnostics.len(), 1);
    assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::Ambiguous);
}

#[test]
fn forced_action_drops_only_the_bang() {
    let doc = parse_str("!INT. NOT A HEADING\n");
    let [Block::Action(action)] = doc.blocks.as_slice() else {
        panic!("expected one action");
    };
    assert_eq!(plain_text(&action.content), "INT. NOT A HEADING");
    assert_eq!(doc.source.slice(action.span), "!INT. NOT A HEADING");

    let Block::Action(spaced) = first_block("!  keep\n") else {
        panic!("expected action");
    };
    assert_eq!(plain_text(&spaced.content), "  keep");

    let Block::Action(cue) = first_block("!BOB\nHi.\n") else {
        panic!("expected action");
    };
    assert_eq!(plain_text(&cue.content), "BOB\nHi.");

    assert!(matches!(first_block("!CUT TO:\n"), Block::Action(_)));
}

#[test]
fn forced_character_allows_any_case_and_extensions() {
    let Block::Dialogue(block) = first_block("@McCLANE\nYippee.\n") else {
        panic!("expected dialogue");
    };
    assert_eq!(block.character.name, "McCLANE");
    assert!(block.character.extensions.is_empty());

    let doc = parse_str("@Bob (V.O.)\nHi.\n");
    let [Block::Dialogue(block)] = doc.blocks.as_slice() else {
        panic!("expected dialogue");
    };
    assert_eq!(block.character.name, "Bob");
    assert_eq!(block.character.extensions[0].text, "V.O.");
    assert_eq!(doc.source.slice(block.character.span), "@Bob (V.O.)");

    let Block::Action(alone) = first_block("@BOB\n") else {
        panic!("expected action");
    };
    assert_eq!(plain_text(&alone.content), "@BOB");
}

#[test]
fn forced_transition_drops_the_arrow() {
    let Block::Transition(transition) = first_block("> FADE OUT.\n") else {
        panic!("expected transition");
    };
    assert_eq!(plain_text(&transition.content), "FADE OUT.");

    let Block::Action(two_lines) = first_block("> a\nb\n") else {
        panic!("expected action");
    };
    assert_eq!(plain_text(&two_lines.content), "> a\nb");
}

#[test]
fn centered_lines_become_one_block_each() {
    let doc = parse_str(">THE END<\n");
    let [Block::Centered(centered)] = doc.blocks.as_slice() else {
        panic!("expected one centered block");
    };
    let [Inline::Text(run)] = centered.content.as_slice() else {
        panic!("expected one run");
    };
    assert_eq!(doc.source.slice(run.span), "THE END");
    assert_eq!(doc.source.slice(centered.span), ">THE END<");

    let doc = parse_str("> a <\n> b <\n");
    let [Block::Centered(a), Block::Centered(b)] = doc.blocks.as_slice() else {
        panic!("expected two centered blocks");
    };
    assert_eq!(plain_text(&a.content), "a");
    assert_eq!(plain_text(&b.content), "b");

    assert!(matches!(first_block(">a<\nb\n"), Block::Action(_)));
    assert!(matches!(first_block("> a\n"), Block::Transition(_)));
}

#[test]
fn caret_pairs_two_dialogue_blocks_into_dual_dialogue() {
    let text = "BRICK\nScrew retirement.\n\nSTEEL ^\nScrew retirement.\n";
    let doc = parse_str(text);
    let [Block::DualDialogue(dual)] = doc.blocks.as_slice() else {
        panic!("expected one dual dialogue block");
    };
    assert_eq!(dual.first.character.name, "BRICK");
    assert!(dual.first.character.dual_marker.is_none());
    assert_eq!(dual.second.character.name, "STEEL");
    let marker = dual.second.character.dual_marker.expect("caret");
    assert_eq!(doc.source.slice(marker), "^");
    assert_eq!(doc.source.slice(dual.second.character.span), "STEEL ^");
    assert_eq!(doc.source.slice(dual.span), text.trim_end());
    assert!(doc.diagnostics.is_empty());
}

#[test]
fn caret_follows_extensions_and_any_spaces_and_works_on_forced_cues() {
    for (text, name) in [
        ("A\nx\n\nB (V.O.)  ^\ny\n", "B"),
        ("A\nx\n\nB^\ny\n", "B"),
        ("A\nx\n\n@Bob ^\ny\n", "Bob"),
        ("@Al\nx\n\n@Bob\t^\ny\n", "Bob"),
    ] {
        let doc = parse_str(text);
        let [Block::DualDialogue(dual)] = doc.blocks.as_slice() else {
            panic!("expected dual dialogue for {text:?}");
        };
        assert_eq!(dual.second.character.name, name, "{text:?}");
        assert!(doc.diagnostics.is_empty(), "{text:?}");
    }
    let doc = parse_str("A\nx\n\nB (V.O.) ^\ny\n");
    let [Block::DualDialogue(dual)] = doc.blocks.as_slice() else {
        panic!("expected dual dialogue");
    };
    assert_eq!(dual.second.character.extensions.len(), 1);
}

#[test]
fn caret_without_a_partner_is_ordinary_dialogue_with_a_warning() {
    for text in [
        "BOB ^\nHi.\n",
        "He sits.\n\nBOB ^\nHi.\n",
        "A\nx\n/* c */\nBOB ^\nHi.\n",
        "A\nx\n\n# S\nBOB ^\nHi.\n",
    ] {
        let doc = parse_str(text);
        assert_eq!(doc.diagnostics.len(), 1, "{text:?}");
        let diagnostic = &doc.diagnostics[0];
        assert_eq!(diagnostic.severity, Severity::Warning, "{text:?}");
        assert_eq!(diagnostic.kind, DiagnosticKind::Malformed, "{text:?}");
        assert_eq!(doc.source.slice(diagnostic.span), "^", "{text:?}");
        assert!(
            !doc.blocks
                .iter()
                .any(|block| matches!(block, Block::DualDialogue(_))),
            "{text:?}"
        );
    }
    let Block::Dialogue(block) = first_block("BOB ^\nHi.\n") else {
        panic!("expected dialogue");
    };
    assert_eq!(block.character.name, "BOB");
}

#[test]
fn a_third_caret_block_is_ordinary_dialogue_with_a_warning() {
    let doc = parse_str("A\nx\n\nB ^\ny\n\nC ^\nz\n\nD ^\nw\n");
    let [
        Block::DualDialogue(_),
        Block::Dialogue(third),
        Block::Dialogue(fourth),
    ] = doc.blocks.as_slice()
    else {
        panic!("expected dual then two dialogue blocks");
    };
    assert_eq!(third.character.name, "C");
    assert_eq!(fourth.character.name, "D");
    assert_eq!(doc.diagnostics.len(), 2);
}

#[test]
fn dual_dialogue_nests_inside_sections() {
    let doc = parse_str("# S\n\nA\nx\n\nB ^\ny\n");
    let [Block::Section(section)] = doc.blocks.as_slice() else {
        panic!("expected one section");
    };
    assert!(matches!(
        section.children.as_slice(),
        [Block::DualDialogue(_)]
    ));
    assert_eq!(doc.source.slice(section.span), "# S\n\nA\nx\n\nB ^\ny");
}

#[test]
fn tilde_lines_become_one_lyric_each() {
    let doc = parse_str("~Willy Wonka!\n  ~ *Willy* Wonka!\n");
    let [Block::Lyric(a), Block::Lyric(b)] = doc.blocks.as_slice() else {
        panic!("expected two lyrics");
    };
    assert_eq!(plain_text(&a.content), "Willy Wonka!");
    assert_eq!(doc.source.slice(a.span), "~Willy Wonka!");
    assert_eq!(plain_text(&b.content), "Willy Wonka!");
    assert_eq!(doc.source.slice(b.span), "  ~ *Willy* Wonka!");
    assert!(matches!(&b.content[0], Inline::Text(run) if run.style.italic));
    assert!(doc.diagnostics.is_empty());
}

#[test]
fn mixed_or_empty_tilde_paragraphs_stay_action() {
    for text in ["~LA LA\nsome line\n", "some line\n~la\n", "~\n", "~ \n"] {
        assert!(matches!(first_block(text), Block::Action(_)), "{text:?}");
    }
    let Block::Action(action) = first_block("~LA LA\nsome line\n") else {
        panic!("expected action");
    };
    assert_eq!(plain_text(&action.content), "~LA LA\nsome line");
}

#[test]
fn scene_number_is_split_off_the_heading() {
    let doc = parse_str("INT. A - DAY #1A#\n");
    let [Block::SceneHeading(heading)] = doc.blocks.as_slice() else {
        panic!("expected scene heading");
    };
    assert_eq!(plain_text(&heading.content), "INT. A - DAY");
    let number = heading.number.as_ref().expect("scene number");
    assert_eq!(number.text, "1A");
    assert_eq!(doc.source.slice(number.span), "#1A#");

    let doc = parse_str(".A PLACE #2-b.#\n");
    let [Block::SceneHeading(heading)] = doc.blocks.as_slice() else {
        panic!("expected scene heading");
    };
    assert_eq!(plain_text(&heading.content), "A PLACE");
    assert_eq!(heading.number.as_ref().expect("number").text, "2-b.");
}

#[test]
fn malformed_scene_numbers_stay_in_the_heading() {
    for text in [
        "INT. A #1 2#\n",
        "INT. A#1#\n",
        "INT. A ##\n",
        "INT. A #1\n",
    ] {
        let Block::SceneHeading(heading) = first_block(text) else {
            panic!("expected scene heading for {text:?}");
        };
        assert!(heading.number.is_none(), "{text:?}");
        assert_eq!(plain_text(&heading.content), text.trim_end(), "{text:?}");
    }
}

#[test]
fn emphasis_and_notes_work_in_section_and_synopsis_text() {
    let Block::Section(section) = first_block("# The *Big* Fish\n") else {
        panic!("expected section");
    };
    assert_eq!(plain_text(&section.heading), "The Big Fish");
    assert!(matches!(&section.heading[1], Inline::Text(run) if run.style.italic));

    let doc = parse_str("= Meets [[check]] her\n");
    let Block::Synopsis(synopsis) = &doc.blocks[0] else {
        panic!("expected synopsis");
    };
    assert!(matches!(&synopsis.content[1], Inline::Note(_)));
    assert_eq!(plain_text(&synopsis.content), "Meets  her");
    assert!(doc.diagnostics.is_empty());
}

#[test]
fn unclosed_note_in_a_marker_line_warns_once() {
    let doc = parse_str("# A [[b\n");
    assert_eq!(doc.diagnostics.len(), 1);
    assert_eq!(doc.diagnostics[0].severity, Severity::Warning);
    assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::Incomplete);
}
