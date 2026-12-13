//! A part's name: its text's first token read as RON reads it. `names_disagree` holds
//! `name_of` to the lexer on every corpus value case, most of them compared (shared with the seeded differential and the fuzz target in
//! `diff/`), and a table writes out the name of every first-token form, those the lexer refuses included.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

mod common;
mod scan_check;

use std::path::PathBuf;

use common::{short_of, stem_of, text_of, value_cases};
use scan_check::{names_check, names_disagree, names_disagree_by};
use scofflaw::name_of_for_tests as name_of;

#[test]
fn the_name_is_the_lexers_on_every_value_case() {
    let paths = value_cases();
    let (compared, differ) = names_compared(&paths);
    assert!(differ.is_empty(), "{} corpus cases differ:\n{}", differ.len(), differ.join("\n"));
    // The floor counts the cases whose first token the lexer read, so that a name was compared: the rest only show
    // that `name_of` does not panic.
    let short = short_of(compared, COMPARED_FLOOR, "corpus cases reached the comparison");
    assert_eq!(short, None, "of {}", paths.len());
}

/// The value cases of `paths` whose names reached `names_check`'s comparison, and each that differs, by name.
fn names_compared(paths: &[PathBuf]) -> (usize, Vec<String>) {
    let mut compared = 0usize;
    let mut differ = Vec::new();
    for path in paths {
        let text = text_of(path);
        let name = stem_of(path);
        let check = names_check(&text, name_of);
        if check.compared {
            compared += 1;
        }
        if let Some(why) = check.differs {
            differ.push(format!("{name}: {why}"));
        }
    }
    (compared, differ)
}

/// The floor's witness: the corpus cut to its first tenth brings fewer cases to the comparison than the floor, and the
/// floor's check reads it red.
#[test]
fn the_names_floor_reads_red_on_a_short_corpus() {
    let paths = value_cases();
    let (compared, _) = names_compared(paths.get(..paths.len() / 10).unwrap());
    let short = short_of(compared, COMPARED_FLOOR, "corpus cases reached the comparison");
    assert!(short.is_some(), "{compared} compared");
}

/// No more corpus value cases than this reaching `names_check`'s comparison is a red run (403 of 481 reach it).
const COMPARED_FLOOR: usize = 400;

/// Each row is a part's text and the name RON reads from its first token, `None` where that token is no identifier.
const ROWS: &[(&str, Option<&str>)] = &[
    // Identifiers.
    ("Weight(grams: 1)", Some("Weight")),
    ("Terrain", Some("Terrain")),
    ("_x(1)", Some("_x")),
    ("Spot2(1, 2)", Some("Spot2")),
    ("Weight\u{2028}(grams: 1)", Some("Weight")),
    ("Weight /* ( */ (grams: 1)", Some("Weight")),
    ("r(1)", Some("r")),
    ("b(1)", Some("b")),
    ("br(1)", Some("br")),
    ("rx", Some("rx")),
    ("inf", Some("inf")),
    // A name runs over the characters the lexer takes in an identifier's place: a non-ASCII one that may be read into an
    // identifier (the lexer refuses the word as `NonAsciiIdent`), never a space, an odd space or the byte order mark.
    ("Cafe\u{301}(1)", Some("Cafe\u{301}")),
    ("Gr\u{F6}\u{DF}e(1)", Some("Gr\u{F6}\u{DF}e")),
    ("Weight\u{A0}(grams: 1)", Some("Weight")),
    ("Weight\u{FEFF}(grams: 1)", Some("Weight")),
    ("Weight\u{200E}(grams: 1)", Some("Weight")),
    // A raw identifier is its name, its `RawIdent` refused at the decode.
    ("r#Weight(grams: 1)", Some("Weight")),
    ("r#Weight", Some("Weight")),
    ("r#type(1)", Some("type")),
    ("r#a.b+c-d(1)", Some("a.b+c-d")),
    // A raw name runs over the characters the lexer's `raw_ident_char` takes, as RON reads it, but an odd space.
    ("r#Cafe\u{301}(1)", Some("Cafe\u{301}")),
    ("r#Mid\u{B7}dot(1)", Some("Mid\u{B7}dot")),
    ("r#Weight\u{200E}(1)", Some("Weight")),
    ("r#Weight\u{A0}(1)", Some("Weight")),
    // Brackets.
    ("[1, r\"x\"]", None),
    ("(1, 2)", None),
    ("{\"a\": 1}", None),
    // Strings of every form.
    ("\"Weight\"", None),
    ("r\"x\"", None),
    ("r#\"x\"#", None),
    ("r##\"x\"##", None),
    ("b\"x\"", None),
    ("br\"x\"", None),
    ("br#\"x\"#", None),
    // A char and a byte char.
    ("'c'", None),
    ("b'c'", None),
    // Numbers.
    ("1", None),
    ("12(1)", None),
    ("-1", None),
    ("+1", None),
    ("1.5", None),
    (".5", None),
    ("0x1F", None),
    // Nothing that begins a token.
    ("r#", None),
    ("r#(1)", None),
    (",", None),
    (")", None),
    ("", None),
];

#[test]
fn every_first_token_form_names_as_ron_reads_it() {
    let wrong: Vec<String> = ROWS
        .iter()
        .filter(|(text, want)| name_of(text) != *want)
        .map(|(text, want)| format!("{text:?}: want {want:?}, name_of gives {:?}", name_of(text)))
        .collect();
    assert!(wrong.is_empty(), "{} rows differ:\n{}", wrong.len(), wrong.join("\n"));
    // Each row the lexer reads agrees with the shared check too; the refused rows only must not panic.
    let differ: Vec<String> = ROWS
        .iter()
        .filter_map(|(text, _)| names_disagree(text).map(|why| format!("{text:?}: {why}")))
        .collect();
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

#[test]
fn the_check_goes_red_on_a_drifted_name() {
    // The witnesses, through the check's one implementation: a name cut short, a name lost and a name made up where
    // the lexer reads no identifier are each reported, and `name_of` itself is not.
    fn short(t: &str) -> Option<&str> {
        t.get(..5)
    }
    fn lost(_: &str) -> Option<&str> {
        None
    }
    fn made_up(t: &str) -> Option<&str> {
        t.get(..1)
    }
    assert!(names_disagree_by("Weight(grams: 1)", short).is_some(), "a name cut short");
    assert!(names_disagree_by("// a comment\nWeight(grams: 1)", lost).is_some(), "a name lost after trivia");
    assert!(names_disagree_by("(1, 2)", made_up).is_some(), "a name where the lexer reads a bracket");
    assert!(names_disagree_by("1", made_up).is_some(), "a name where the lexer reads a number");
    assert_eq!(names_disagree("// a comment\nWeight(grams: 1)"), None);
}
