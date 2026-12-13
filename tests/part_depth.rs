//! A part decodes from its depth in its file (docs/SPEC.md P-depth-limit and decision S8): a file's
//! part stands inside three brackets, so `from_part` counts its brackets on from three and refuses the part's 126th
//! open at once, the file's 129th, where `from_str` of the same text reads it; and a part cannot close a bracket of its
//! file.
//!
//! Every line and column is counted here from the text the test builds (`common::line_column`, docs/SPEC.md's Spans),
//! never read back from the code under test.

// The helpers beside the tests use these as the tests do: `clippy.toml` lets a `#[test]` fn alone.
#![allow(clippy::panic, clippy::expect_used)]

mod common;

use common::line_column;
use scofflaw::{At, Departure, Error, ErrorKind, Parts, Span, Value, from_part, from_str, read_owned};

/// `Nest(` on its own line, then `brackets - 1` of `[` and every closer: `brackets` brackets open at once.
fn nest(brackets: usize) -> String {
    let inner = brackets - 1;
    format!("Nest(\n{}{})", "[".repeat(inner), "]".repeat(inner))
}

/// The line, column and byte offset of the `n`th opening bracket of `text`, from 1.
fn nth_open(text: &str, n: usize) -> Span {
    let Some((at, _)) = text.char_indices().filter(|(_, c)| matches!(c, '(' | '[' | '{')).nth(n - 1) else {
        panic!("{text:?} has fewer than {n} opening brackets")
    };
    let (line, column) = line_column(text, at);
    Span { line, column, offset: u32::try_from(at).expect("a short text") }
}

#[test]
fn a_part_counts_from_its_depth_in_its_file() {
    let deep = nest(125);
    if let Err(e) = from_part::<Value>(&deep) {
        panic!("125 brackets in a part read: {e}");
    }

    let deeper = nest(126);
    let span = nth_open(&deeper, 126);
    // The witness: the 126th bracket is the second line's 125th character.
    assert_eq!((span.line, span.column), (2, 125));
    let e: Error = match from_part::<Value>(&deeper) {
        Ok(v) => panic!("126 brackets in a part read as {v:?}"),
        Err(e) => e,
    };
    assert_eq!(e.kind, ErrorKind::Refused(Departure::TooDeep), "{e}");
    assert_eq!(e.at, At::Text(span), "{e}");

    if let Err(e) = from_str::<Value>(&deeper) {
        panic!("126 brackets in a whole text read: {e}");
    }
}

#[test]
fn a_part_cannot_close_its_file() {
    let e = match from_part::<Value>("Foo)") {
        Ok(v) => panic!("`Foo)` read as {v:?}"),
        Err(e) => e,
    };
    assert!(matches!(e.kind, ErrorKind::Unexpected(_)), "{e}");
    assert_eq!(e.at, At::Text(Span { line: 1, column: 4, offset: 3 }), "{e}");

    if let Err(e) = from_part::<Value>("Foo") {
        panic!("`Foo` read: {e}");
    }
}

/// A file of one entry whose one part is `nest(brackets)`.
fn nest_file(brackets: usize) -> String {
    format!(r#"[(id: "x", parts: [{}])]"#, nest(brackets))
}

/// The part `Nest` of the one entry `text` holds, read as the file `deep.scaffold`, decoded through `ReadLine::part`.
fn decode_in_file(text: &str) -> Result<Value, Error> {
    let read = read_owned(&Parts::default(), &[("deep.scaffold", text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    let [entry] = read.entries.as_slice() else { panic!("{:?}", read.entries) };
    let line = entry.line.as_ref().unwrap_or_else(|what| panic!("the entry faulted: {what}"));
    line.part::<Value>("Nest").expect("the line holds the part")
}

#[test]
fn line_part_decodes_at_depth() {
    if let Err(e) = decode_in_file(&nest_file(125)) {
        panic!("125 brackets in a part read: {e}");
    }

    let text = nest_file(126);
    // The part's 126th bracket is the file's 129th: the list, the entry and `parts: [` stand before it, on the part's
    // first line, so a later line of the part is the same line of the file.
    let span = nth_open(&text, 129);
    let in_part = nth_open(&nest(126), 126);
    assert_eq!((span.line, span.column), (in_part.line, in_part.column));
    // The witness: it is the second line's 125th character.
    assert_eq!((span.line, span.column), (2, 125));
    let e = match decode_in_file(&text) {
        Ok(v) => panic!("126 brackets in a part read as {v:?}"),
        Err(e) => e,
    };
    assert_eq!(e.kind, ErrorKind::Refused(Departure::TooDeep), "{e}");
    assert_eq!(e.at, At::File { file: "deep.scaffold".into(), line: span.line, column: span.column }, "{e}");
}
