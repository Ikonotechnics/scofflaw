//! The byte scanner against the derived read: `paths_disagree`, shared with the seeded
//! differential and the fuzz target in `diff/`, on every corpus file case and a table of edges,
//! each edge also pinned to the path that takes it; and the bench's shape taken by bytes.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

mod common;
mod scan_check;

use std::path::PathBuf;

use common::{file_cases, name_of, scaffolds_of, short_of, text_of};
use scan_check::{paths_disagree, paths_disagree_by, taken};
use scofflaw::{ErrorKind, ScanRead};

/// Fewer corpus files than this taken by the byte scanner at the largest cap, and `paths_disagree`, which compares
/// only a file the scanner takes, compares too little to stand (55 of 89 are taken; `common::short_of`).
const TAKEN_FLOOR: usize = 40;

/// Fewer scaffold files than this in the corpus's file cases, and the walk is not where the corpus is.
const FILES_FLOOR: usize = 70;

#[test]
fn the_paths_agree_on_every_file_case() {
    let (files, kept, differ) = paths_compared(&file_cases());
    assert_eq!(short_of(files, FILES_FLOOR, "scaffold files in the corpus"), None);
    assert!(differ.is_empty(), "{} corpus files differ:\n{}", differ.len(), differ.join("\n"));
    println!("{kept} of {files} corpus files taken by the byte scanner");
    assert_eq!(short_of(kept, TAKEN_FLOOR, "corpus files taken by the byte scanner"), None, "of {files}");
}

/// The scaffold files of the file cases `cases`, those the byte scanner takes, and each where the paths differ.
fn paths_compared(cases: &[PathBuf]) -> (usize, usize, Vec<String>) {
    let (mut files, mut kept) = (0, 0);
    let mut differ = Vec::new();
    for case in cases {
        for path in scaffolds_of(case) {
            files += 1;
            let text = text_of(&path);
            kept += usize::from(taken(&text, 10_000));
            if let Some(why) = paths_disagree(&text) {
                differ.push(format!("{}/{}: {why}", name_of(case), name_of(&path)));
            }
        }
    }
    (files, kept, differ)
}

/// The floors' witness: the corpus cut to its first tenth holds fewer files, and fewer taken by bytes, than the
/// floors, and each floor's check reads it red.
#[test]
fn the_paths_floors_read_red_on_a_short_corpus() {
    let cases = file_cases();
    let (files, kept, _) = paths_compared(cases.get(..cases.len() / 10).unwrap());
    assert!(short_of(files, FILES_FLOOR, "scaffold files in the corpus").is_some(), "{files} files");
    let short = short_of(kept, TAKEN_FLOOR, "corpus files taken by the byte scanner");
    assert!(short.is_some(), "{kept} taken");
}

/// Each row: what it is, a file's text, the cap the path is judged at, and whether the byte scanner hands it over
/// there. `paths_disagree` must hold on every row at every cap.
const EDGES: &[(&str, &str, usize, bool)] = &[
    ("an empty list", "[]", 10_000, false),
    ("one entry, every field the scanner takes", ONE_OF_EACH, 10_000, false),
    ("a comment between entries", "[(id: \"a\"), // c\n(id: \"b\")]", 10_000, true),
    ("a block comment before a part", "[(id: \"a\", parts: [/* c */ Foo])]", 10_000, true),
    ("a comment after a part", "[(id: \"a\", parts: [Foo /* c */])]", 10_000, true),
    (
        "a comment inside a part, its end the end-finder's",
        "[(id: \"a\", parts: [Foo(/* ) ] */ 1), Bar])]",
        10_000,
        false,
    ),
    ("tabs and CRLF", TABS_AND_CRLF, 10_000, false),
    ("multibyte text inside a part, then a part after it", MULTIBYTE_PART, 10_000, false),
    ("a vertical tab between fields", "[(id: \"a\",\u{0B}parts: [])]", 10_000, true),
    ("a vertical tab before a part", "[(id: \"a\", parts: [\u{0B}Foo])]", 10_000, true),
    ("a form feed before the list", "\u{0C}[(id: \"a\")]", 10_000, true),
    ("U+2028 after the list", "[(id: \"a\")]\u{2028}", 10_000, true),
    ("a multibyte id", "[(id: \"caf\u{e9}\")]", 10_000, true),
    ("an escaped id", "[(id: \"a\\\"b\")]", 10_000, true),
    ("a unicode escape in an id", "[(id: \"\\u{61}\")]", 10_000, true),
    ("a unicode escape in a parent", "[(id: \"a\", from: \"\\u{41}\")]", 10_000, true),
    ("a tab inside a string", "[(id: \"a\tb\")]", 10_000, true),
    ("a named entry", "[Entry(id: \"a\")]", 10_000, true),
    ("uses", "[(id: \"a\", uses: [])]", 10_000, true),
    ("abstract: truex", "[(id: \"a\", abstract: truex)]", 10_000, true),
    ("abstract: true then a non-ASCII letter", "[(id: \"a\", abstract: true\u{e9})]", 10_000, true),
    ("abstract: false", "[(id: \"a\", abstract: false)]", 10_000, false),
    ("a doubled field", "[(id: \"a\", id: \"b\")]", 10_000, true),
    ("an unknown field", "[(id: \"a\", name: \"b\")]", 10_000, true),
    ("no id", "[(from: \"a\")]", 10_000, true),
    ("a field name run on into a non-ASCII letter", "[(id\u{e9}: \"a\")]", 10_000, true),
    ("a raw identifier as a field name", "[(r#id: \"a\")]", 10_000, true),
    ("a raw identifier as a part's first token", "[(id: \"a\", parts: [r#Foo(1)])]", 10_000, false),
    ("a raw string in a part", "[(id: \"a\", parts: [Foo(r\"x, ]\")])]", 10_000, false),
    ("a part that is no value", "[(id: \"a\", parts: [Bad(1 2)])]", 10_000, false),
    // Literals after a token, and an odd space before a part's first token (S1, S1b).
    (
        "a raw string after a colon, a part after it",
        "[(id: \"a\", parts: [Foo(a:r\"x\\\"), Bar])]",
        10_000,
        false,
    ),
    ("a byte raw string after a colon", "[(id: \"a\", parts: [Foo(a:br\"x\\\"), Bar])]", 10_000, false),
    (
        "a raw string after a colon in a map part",
        "[(id: \"a\", parts: [{\"k\":r\"v\\\"}, Next])]",
        10_000,
        false,
    ),
    ("U+0085 then a raw string in a part", "[(id: \"a\", parts: [Foo(\u{85}r\"x\\\"), Bar])]", 10_000, false),
    (
        "a vertical tab then a raw string in a part",
        "[(id: \"a\", parts: [Foo(\u{0B}r\"x\\\"), Bar])]",
        10_000,
        false,
    ),
    ("U+0085 before a part's name", "[(id: \"a\", parts: [\u{85}Foo, Bar])]", 10_000, true),
    (
        "a space, U+2028 and a comment before a part's name",
        "[(id: \"a\", parts: [ \u{2028}/* c */ Foo])]",
        10_000,
        true,
    ),
    ("a part whose end cannot be found", "[(id: \"a\", parts: [Foo(\"a])]", 10_000, true),
    ("a part opening on a closer", "[(id: \"a\", parts: [)])]", 10_000, true),
    ("a stray comma in a part list", "[(id: \"a\", parts: [Foo,, Bar])]", 10_000, true),
    (
        "a trailing comma everywhere",
        "[(id: \"a\", with: [\"m\",], parts: [Foo,], drop: [\"x\",],),]",
        10_000,
        false,
    ),
    ("two entries with no comma", "[(id: \"a\") (id: \"b\")]", 10_000, true),
    ("text after the list", "[(id: \"a\")] x", 10_000, true),
    ("the list never closed", "[(id: \"a\")", 10_000, true),
    ("an empty text", "", 10_000, true),
    // The cap, judged at cap 2.
    ("exactly cap entries", "[(id: \"a\"), (id: \"b\")]", 2, false),
    ("exactly cap entries and a trailing comma", "[(id: \"a\"), (id: \"b\"),]", 2, false),
    ("cap plus a bare (", "[(id: \"a\"), (id: \"b\"), (id: \"c\")]", 2, false),
    ("cap plus a bare ( that never closes", "[(id: \"a\"), (id: \"b\"), (", 2, false),
    ("cap plus Entry(", "[(id: \"a\"), (id: \"b\"), Entry(id: \"c\")]", 2, true),
    ("cap plus ,,", "[(id: \"a\"), (id: \"b\"),, (id: \"c\")]", 2, true),
];

const ONE_OF_EACH: &str = "[(id: \"a\", from: \"b\", abstract: true, with: [\"m\", \"n\"], \
parts: [Weight(grams: 5), Name(\"x\")], overwrites: [Name(\"y\")], drop: [\"Tag\"])]";

/// Tabs and CRLF before and between parts, the second entry's parts lines below its `(`.
const TABS_AND_CRLF: &str = "[\r\n\t(id: \"a\",\r\n\t\tparts: [Weight(grams: 5),\r\n\t\t\tName(\"x\")]),\r\n\t\
(id: \"b\", from: \"a\",\r\n\t\toverwrites: [Name(\"y\")],\r\n\t\tparts: [\r\n\t\t\tTag]),\r\n]\r\n";

/// Multibyte text inside a part, and a part after it on the same line and the next.
const MULTIBYTE_PART: &str = "[(id: \"a\", parts: [Name(\"\u{fc}ber \u{2603} \u{1F600}\"), Weight(grams: 3),\n Tag(\"\u{e9}\"), End])]";

#[test]
fn the_paths_agree_on_the_edges() {
    let mut wrong = Vec::new();
    for &(what, text, cap, over) in EDGES {
        if let Some(why) = paths_disagree(text) {
            wrong.push(format!("{what}: {why}"));
        }
        if taken(text, cap) == over {
            let was = if over { "taken, not handed over" } else { "handed over, not taken" };
            wrong.push(format!("{what}: {was} at cap {cap}"));
        }
    }
    assert!(wrong.is_empty(), "{} edges wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// The cap: one past it, as `(`, as `Entry(` and behind a stray comma, gives the derived read's answer:
/// `OverCap` for an entry, the file's fault for the comma, at the second comma. Each row says whether the byte scanner
/// takes it, as `EDGES` does: a row taken has the scanner's answer compared, and a row handed over is asserted handed
/// over, never skipped.
#[test]
fn one_past_the_cap_is_the_derived_reads() {
    for (text, over, by_bytes) in [
        ("[(id: \"a\"), (id: \"b\"), (id: \"c\")]", true, true),
        ("[(id: \"a\"), (id: \"b\"), (", true, true),
        ("[(id: \"a\"), (id: \"b\"), Entry(id: \"c\")]", true, false),
        ("[(id: \"a\"), (id: \"b\"),, (id: \"c\")]", false, false),
    ] {
        let (fast, derived) = scofflaw::scan_paths_for_tests(text, 2);
        match &derived {
            ScanRead::OverCap if over => {}
            ScanRead::Refused(e) if !over => {
                assert!(matches!(e.kind, ErrorKind::Expected(_)), "{text:?} at cap 2: {e:?}");
                assert_eq!((e.line(), e.column()), (Some(1), Some(23)), "{text:?} at cap 2: {e:?}");
            }
            other => panic!("{text:?} at cap 2: the derived read gives {other:?}, over the cap {over}"),
        }
        match (fast, by_bytes) {
            (Some(fast), true) => assert_eq!(fast, derived, "{text:?} at cap 2"),
            (None, false) => {}
            (fast, _) => {
                panic!("{text:?} at cap 2: pinned taken {by_bytes}, the byte scanner gives {fast:?}")
            }
        }
    }
}

/// The check fires: a scanner that reads a part one line off, or an entry where the derived read says `OverCap`, is a
/// disagreement.
#[test]
fn a_scanner_that_drifts_must_disagree() {
    let off_a_line = |text: &str, cap: usize| {
        let (fast, derived) = scofflaw::scan_paths_for_tests(text, cap);
        let fast = fast.map(|read| match read {
            ScanRead::Entries(mut entries) => {
                if let Some(part) = entries.iter_mut().flat_map(|e| e.parts.iter_mut()).find(|p| p.line == 3)
                {
                    part.line = 2;
                }
                ScanRead::Entries(entries)
            }
            other => other,
        });
        (fast, derived)
    };
    assert!(paths_disagree_by(TABS_AND_CRLF, off_a_line).is_some(), "a part's line moved");
    let cap_ignored = |text: &str, cap: usize| {
        (scofflaw::scan_paths_for_tests(text, 10_000).0, scofflaw::scan_paths_for_tests(text, cap).1)
    };
    let over = "[(id: \"a\"), (id: \"b\"), (id: \"c\")]";
    assert!(paths_disagree_by(over, cap_ignored).is_some(), "the cap ignored");
}

/// A file in the bench's shape (`bench/src/main.rs` `inherit_set`: `id`, `from`, `abstract`, `parts`, a trailing comma
/// after each entry) is taken by bytes, not handed over.
#[test]
fn the_scanner_takes_the_benchs_shape() {
    let text = "[\n    (id: \"t0\", abstract: true, parts: [Label(\"template 0\"), Hp(n: 0), Speed(n: 1)]),\n    \
(id: \"t1\", from: \"t0\", abstract: true, parts: [Label(\"template 1\"), Armor(n: 7)]),\n    \
(id: \"thing_12\", from: \"t1\", parts: [Label(\"thing 12\"), Own0(n: 192), Own1(n: 193)]),\n]\n";
    assert!(taken(text, 10_000), "the bench's shape is handed over");
    assert_eq!(paths_disagree(text), None);
}
