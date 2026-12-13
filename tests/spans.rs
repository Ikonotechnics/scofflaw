//! A part's decode error placed where its text stands: at its own file, line and column on the borrowed and the owned
//! surface, per entry when one text is shared,
//! counted as docs/SPEC.md's Spans section counts in a CRLF file with multibyte text, and in the rewritten text when an
//! overwrite or a stack rewrote the part.
//!
//! Each file position is checked against an oracle that shares no code with the relocation: the same file decoded whole
//! by `scofflaw::from_str` as typed entries, whose error the lexer places in the file directly.

// The helpers beside the tests use these as the tests do: `clippy.toml` lets a `#[test]` fn alone.
#![allow(clippy::panic, clippy::expect_used, clippy::indexing_slicing)]

mod common;
mod zoo;

use common::on_its_path;
use scofflaw::{
    At, Departure, Error, ErrorKind, KeptPart, PartAt, Parts, STACKING_FILE, Value, from_str, read,
    read_owned,
};
use serde::Deserialize;

/// A part whose `data` is read by `deserialize_bytes` (`zoo::Buf`): a list of integers reads, a string is RON's base64,
/// the departure `Base64Bytes`.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Sack {
    data: zoo::Buf,
    n: i64,
}

/// An entry of the oracle's whole-file read: its id and its `Sack` parts.
#[derive(Debug, Deserialize)]
#[allow(dead_code, reason = "read for where the file goes wrong, never looked at")]
struct OracleEntry {
    id: String,
    #[serde(default)]
    parts: Vec<Sack>,
}

fn parts() -> Parts {
    let mut parts = Parts::default();
    parts.add::<Sack>("Sack");
    parts
}

/// The bad form every case writes, `Base64Bytes` when read as `Sack.data`.
const BAD: &str = r#""aGk=""#;

/// Where the oracle places the `skip`-th bad form of `text` (from 0): the earlier ones made good, the whole file read
/// as
/// entries, its first error's line and column in the file. The good form is on the earlier form's own line, so no later
/// line or column moves.
fn oracle(text: &str, skip: usize) -> (u32, u32) {
    let text = text.replacen(BAD, "[1]   ", skip);
    let error = from_str::<Vec<OracleEntry>>(&text).expect_err("the oracle's file holds a bad form");
    assert_eq!(error.kind, ErrorKind::Refused(Departure::Base64Bytes), "the oracle met {error}");
    match error.at {
        At::Text(span) => (span.line, span.column),
        other => panic!("the oracle's error is placed in its text, not {other:?}"),
    }
}

/// The error a decode of entry `id`'s `Sack` gives on the owned surface.
fn owned_error(read: &scofflaw::Read, id: &str) -> Error {
    let entry = read.entries.iter().find(|e| e.id == id).unwrap_or_else(|| panic!("no entry {id}"));
    let line = entry.line.as_ref().unwrap_or_else(|what| panic!("{id} faulted: {what}"));
    match line.part::<Sack>("Sack") {
        Some(Err(e)) => e,
        other => panic!("{id}'s Sack should not decode: {other:?}"),
    }
}

/// The error a decode of entry `id`'s `Sack` gives on the borrowed surface, and the part's own placing.
fn borrowed_errors(files: &[(&str, &str)], id: &str) -> (Error, PartAt, u32) {
    read(&parts(), files, |flats| {
        assert_eq!(flats.faults, []);
        let entry = flats.entries.iter().find(|e| e.id == id).unwrap_or_else(|| panic!("no entry {id}"));
        let line = entry.line.as_ref().unwrap_or_else(|what| panic!("{id} faulted: {what}"));
        let part = line.parts.iter().find(|p| p.name == "Sack").expect("a Sack part");
        let error = match line.part::<Sack>("Sack") {
            Some(Err(e)) => e,
            other => panic!("{id}'s Sack should not decode: {other:?}"),
        };
        // Decoded once and placed by the line, as a caller that decodes each text once does: the same error.
        let once = from_str::<Sack>(part.text.as_str()).expect_err("the part's text alone refuses");
        assert_eq!(line.place(part, once), error, "{id}: Line::place and Line::part disagree");
        (error, line.at(part), part.text_no)
    })
}

const A: &str = r#"[
    (id: "a", parts: [Sack(data: "aGk=", n: 1)]),
]"#;

const B: &str = "[
    (id: \"pad\", parts: []),
\t(id: \"b\", parts: [Sack(data: \"aGk=\", n: 1)]),
    (id: \"tall\", parts: [
        Sack(
            n: 1,
            data: \"aGk=\",
        ),
    ]),
]";

const C: &str = r#"[(id: "c", from: "a")]"#;

/// One text in two files is one `text_no` placed twice, each entry at its own file, line and column;
/// an entry that inherits the text is sent to the file that wrote it; a text over several lines is placed by its line.
/// The three files are taken by the byte scanner.
#[test]
fn a_shared_text_is_placed_per_entry() {
    shared_text_placed_per_entry("", 0);
}

/// The same with each file opening on a comment, which the byte scanner hands over (`src/fast.rs`, its trivia), so the
/// derived read keeps each part's start (`scan::parts`): a file the scanner takes never reaches that code.
#[test]
fn a_shared_text_on_the_derived_read_is_placed_per_entry() {
    shared_text_placed_per_entry("// handed over to the derived read\n", 1);
}

/// `a_shared_text_is_placed_per_entry` with `head`, `down` lines, before each file, each file asserted taken by the
/// byte scanner when `head` is empty and handed over when it is not.
fn shared_text_placed_per_entry(head: &str, down: u32) {
    let [a, b, c] = [A, B, C].map(|text| on_its_path(head, text));
    let files = [("a.scaffold", a.as_str()), ("b.scaffold", b.as_str()), ("c.scaffold", c.as_str())];
    let refused = ErrorKind::Refused(Departure::Base64Bytes);
    // By hand, below `head`: `a`'s part starts at 2:23 and its string is column 12 of the text; `b`'s at 3:20 after a
    // tab; `tall`'s string is line 3, column 19 of a text starting at 5:9.
    let cases = [
        ("a", "a.scaffold", (2 + down, 34), oracle(&a, 0)),
        ("b", "b.scaffold", (3 + down, 31), oracle(&b, 0)),
        ("tall", "b.scaffold", (7 + down, 19), oracle(&b, 1)),
        ("c", "a.scaffold", (2 + down, 34), oracle(&a, 0)),
    ];
    let mut numbers = Vec::new();
    let read = read_owned(&parts(), &files);
    assert_eq!(read.faults, []);
    for (id, file, by_hand, by_oracle) in cases {
        assert_eq!(by_hand, by_oracle, "{id}: the hand count and the oracle disagree");
        let want = At::File { file: file.into(), line: by_hand.0, column: by_hand.1 };
        let (borrowed, placed, text_no) = borrowed_errors(&files, id);
        assert_eq!((&borrowed.kind, &borrowed.at), (&refused, &want), "{id}, borrowed");
        let owned = owned_error(&read, id);
        assert_eq!(owned, borrowed, "{id}: the owned and the borrowed surface disagree");
        assert!(
            matches!(placed, PartAt::File { .. }),
            "{id}: a part no overwrite touched is placed in its file"
        );
        numbers.push(text_no);
    }
    assert_eq!(numbers[0], numbers[1], "`a` and `b` hold one text, so one number");
    assert_eq!(numbers[0], numbers[3], "`c` inherits `a`'s text");
    assert_ne!(numbers[0], numbers[2], "`tall`'s text is its own");
    assert_eq!(
        owned_error(&read, "b").to_string(),
        format!(
            "b.scaffold, line {}, column 31: Base64Bytes is outside scofflaw's subset of RON (docs/SPEC.md, \
             Departures), near `\"aGk=\", n: 1)`",
            3 + down
        )
    );
}

/// A CRLF file with multibyte characters before the part on its line and inside a part over two
/// lines: a `\r` before a `\n` is no character, a multibyte character is one.
#[test]
fn a_crlf_file_with_multibyte_text_is_placed_as_the_spec_counts() {
    let x = "[\r\n    // é 日本\r\n    (id: \"x\", /* é日 */ parts: [Sack(data: \"aGk=\", n: 1)]),\r\n]\r\n";
    let y = "[\r\n    (id: \"y\", parts: [Sack(\r\n        n: 1, /* 本 */ data: \"aGk=\")]),\r\n]\r\n";
    let files = [("x.scaffold", x), ("y.scaffold", y)];
    let read = read_owned(&parts(), &files);
    assert_eq!(read.faults, []);
    // By hand: `x`'s part starts at 3:32 and its string is column 12 of the text; `y`'s at 2:23 and its string is
    // line 2, column 29 of the text.
    for (id, file, text, by_hand) in [("x", "x.scaffold", x, (3, 43)), ("y", "y.scaffold", y, (3, 29))] {
        assert_eq!(by_hand, oracle(text, 0), "{id}: the hand count and the oracle disagree");
        let want = At::File { file: file.into(), line: by_hand.0, column: by_hand.1 };
        let (borrowed, _, _) = borrowed_errors(&files, id);
        assert_eq!(borrowed.at, want, "{id}, borrowed");
        assert_eq!(owned_error(&read, id), borrowed, "{id}: the owned and the borrowed surface disagree");
    }
}

/// A departure in a part an overwrite rewrote is still refused, placed in the rewritten text and naming
/// the file that wrote the part and the file whose overwrite rewrote it, an overwrite a mixin holds included.
#[test]
fn a_rewritten_part_is_placed_in_its_rewritten_text() {
    let base = r#"[(id: "base", abstract: true, parts: [Sack(data: [1], n: 1)])]"#;
    let kid = r#"[(id: "kid", from: "base", overwrites: [Sack(data: "aGk=")])]"#;
    let sharp = r#"[(id: "sharp", abstract: true, overwrites: [Sack(data: "aGk=")])]"#;
    let taker = r#"[(id: "taker", from: "base", with: ["sharp"])]"#;
    let files = [
        ("base.scaffold", base),
        ("kid.scaffold", kid),
        ("sharp.scaffold", sharp),
        ("taker.scaffold", taker),
    ];
    let read = read_owned(&parts(), &files);
    assert_eq!(read.faults, []);
    for (id, by) in [("kid", "kid.scaffold"), ("taker", "sharp.scaffold")] {
        let (borrowed, placed, _) = borrowed_errors(&files, id);
        assert_eq!(placed, PartAt::Rewritten { by: by.into() }, "{id}");
        let entry = read.entries.iter().find(|e| e.id == id).expect("read");
        let part = &entry.line.as_ref().expect("flattens").parts[0];
        assert_eq!(part.file, "base.scaffold");
        assert_eq!(part.at, PartAt::Rewritten { by: by.into() }, "{id}");
        // The rewritten text read alone gives the span the placed error keeps.
        let alone = from_str::<Sack>(&part.text).expect_err("the rewritten text refuses");
        let At::Text(span) = alone.at else { panic!("a text's error is placed in it") };
        let column =
            part.text.find(BAD).map(|at| part.text.get(..at).map_or(0, |before| before.chars().count()) + 1);
        assert_eq!((span.line, Some(span.column as usize)), (1, column), "{id}: the span is the string's");
        let want = At::Rewritten { file: "base.scaffold".into(), by: by.into(), span };
        assert_eq!(
            (&borrowed.kind, &borrowed.at),
            (&ErrorKind::Refused(Departure::Base64Bytes), &want),
            "{id}"
        );
        assert_eq!(owned_error(&read, id), borrowed, "{id}: the owned and the borrowed surface disagree");
    }
    assert_eq!(
        owned_error(&read, "kid").to_string(),
        "line 1, column 12 of a part base.scaffold wrote, as an overwrite or a stack in kid.scaffold rewrote it: \
         Base64Bytes is outside scofflaw's subset of RON (docs/SPEC.md, Departures), near `\"aGk=\", n: 1)`"
    );
}

/// A stack rewrites the part it sums, so the part is placed in its rewritten text, by the file of the entry whose
/// mixins stacked.
#[test]
fn a_stacked_part_is_placed_in_its_rewritten_text() {
    let mixins = r#"[
        (id: "m1", abstract: true, parts: [Sack(data: "aGk=", n: 1)]),
        (id: "m2", abstract: true, parts: [Sack(data: "aGk=", n: 2)]),
    ]"#;
    let taker = r#"[(id: "t", with: ["m1", "m2"])]"#;
    let stacking = r#"[(part: "Sack", field: "n", rule: Add(cap: 9))]"#;
    let files = [("mixins.scaffold", mixins), ("t.scaffold", taker), (STACKING_FILE, stacking)];
    let read = read_owned(&parts(), &files);
    assert_eq!(read.faults, []);
    let (borrowed, placed, _) = borrowed_errors(&files, "t");
    assert_eq!(placed, PartAt::Rewritten { by: "t.scaffold".into() });
    let part =
        &read.entries.iter().find(|e| e.id == "t").expect("read").line.as_ref().expect("flattens").parts[0];
    assert!(part.text.contains("n: 3"), "the stack summed: {}", part.text);
    assert_eq!(part.at, PartAt::Rewritten { by: "t.scaffold".into() });
    assert!(
        matches!(&borrowed.at, At::Rewritten { file, by, .. } if file == "mixins.scaffold" && by == "t.scaffold"),
        "{borrowed:?}"
    );
    assert_eq!(owned_error(&read, "t"), borrowed);
}

/// Placing is for an error read from a part's text: one already placed in a file, or one from a `Value` tree, which
/// has no text, is left as it is, so a caller may place an error twice.
#[test]
fn an_error_not_in_a_text_is_left_as_it_is() {
    let read = read_owned(&parts(), &[("a.scaffold", A)]);
    let part: &KeptPart = &read.entries[0].line.as_ref().expect("flattens").parts[0];
    let placed = owned_error(&read, "a");
    assert!(matches!(placed.at, At::File { .. }));
    assert_eq!(part.place(placed.clone()), placed, "placing twice moves the error again");
    let tree: Value = from_str(r#"Sack(data: "aGk=", n: 1)"#).expect("the subset reads the text untyped");
    let from_tree = Sack::deserialize(tree).expect_err("a string is no bytes");
    assert_eq!(from_tree.at, At::Tree);
    assert_eq!(part.place(from_tree.clone()), from_tree);
}
