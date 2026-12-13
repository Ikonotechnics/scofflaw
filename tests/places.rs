//! Where an error and a part stand on the public surface: an error serde made and nothing placed is
//! `At::Unplaced` and a tree's error `At::Tree`, neither with a line or a column, each shown as before; a part read
//! from its file stands `PartAt::File` at its line and column, and one an overwrite rewrote `PartAt::Rewritten`, naming
//! the file whose overwrite rewrote it, on the borrowed surface (`Line::at`) and the owned (`KeptPart.at`) alike.

use scofflaw::{At, Error, ErrorKind, Int, PartAt, Parts, Span, Value, read, read_owned};
use serde::Deserialize;
use serde::de::Error as _;

/// serde's own refusal after a well-formed read, made with no place: its `Display` is the base's (`2049370`), copied
/// from a run there.
#[test]
fn an_error_serde_made_has_no_place() {
    let e = Error::custom("a refusal serde made");
    assert_eq!(e.kind, ErrorKind::Custom("a refusal serde made".to_string()));
    assert_eq!(e.at, At::Unplaced, "{e:?}");
    assert_eq!((e.line(), e.column()), (None, None), "{e:?}");
    assert_eq!(e.to_string(), "line 0, column 0: a refusal serde made");
}

/// A tree has no text: its error has no line or column. Its `Display` is the base's, copied from a run there.
#[test]
fn a_tree_error_has_no_line_or_column() {
    let e = u8::deserialize(Value::Int(Int::from(300i64))).expect_err("300 is no u8");
    assert_eq!(e.at, At::Tree);
    assert_eq!((e.line(), e.column()), (None, None), "{e:?}");
    assert_eq!(e.to_string(), "in a `scofflaw::Value`: a number out of its type's range");
}

/// A part holding a number.
#[derive(Debug, Deserialize)]
#[allow(dead_code, reason = "read for where it stands")]
struct Mark {
    n: i64,
}

fn parts() -> Parts {
    let mut parts = Parts::default();
    parts.add::<Mark>("Mark");
    parts
}

/// `Mark` starts at line 2, column 24, counted by hand: two spaces, then `(id: "base", parts: [` is 21 more.
const BASE: &str = "[\n  (id: \"base\", parts: [Mark(n: 1)]),\n]";
const KID: &str = r#"[(id: "kid", from: "base", overwrites: [Mark(n: 2)])]"#;

#[test]
fn a_part_stands_in_its_file_or_in_the_text_an_overwrite_rewrote() {
    let files = [("base.scaffold", BASE), ("kid.scaffold", KID)];
    let cases = [
        ("base", PartAt::File { line: 2, column: 24 }),
        ("kid", PartAt::Rewritten { by: "kid.scaffold".into() }),
    ];
    read(&parts(), &files, |flats| {
        assert_eq!(flats.faults, []);
        for (id, want) in &cases {
            let entry = flats.entries.iter().find(|e| e.id == *id).expect("read");
            let line = entry.line.as_ref().expect("flattens");
            assert_eq!(&line.at(&line.parts[0]), want, "{id}, borrowed");
        }
    });
    let owned = read_owned(&parts(), &files);
    assert_eq!(owned.faults, []);
    for (id, want) in &cases {
        let entry = owned.entries.iter().find(|e| e.id == *id).expect("read");
        let line = entry.line.as_ref().expect("flattens");
        assert_eq!(&line.parts[0].at, want, "{id}, owned");
    }
}

/// The text `Error::custom("made outside")` shows placed at `Mark`'s start in `base.scaffold`: copied from a run of the
/// same probe at the base (`2049370`), where it stood `At::File` at line 2, column 24.
const AT_BASE_START: &str = "base.scaffold, line 2, column 24: made outside";

/// An error a caller made by `serde::de::Error::custom`, outside any decode, placed by `Line::place` for a part read
/// from its file: it stands at the part's start in the file, as at the base.
#[test]
fn an_unplaced_error_is_placed_at_its_parts_start_borrowed() {
    let files = [("base.scaffold", BASE), ("kid.scaffold", KID)];
    read(&parts(), &files, |flats| {
        let entry = flats.entries.iter().find(|e| e.id == "base").expect("read");
        let line = entry.line.as_ref().expect("flattens");
        let e = line.place(&line.parts[0], Error::custom("made outside"));
        assert_eq!(e.at, At::File { file: "base.scaffold".into(), line: 2, column: 24 }, "{e:?}");
        assert_eq!((e.line(), e.column()), (Some(2), Some(24)), "{e:?}");
        assert_eq!(e.to_string(), AT_BASE_START);
    });
}

/// The text `Error::custom("made outside")` shows placed for `kid`'s part, which `kid.scaffold`'s overwrite rewrote:
/// line 1, column 1 of the rewritten text, its first character, never the base's line 0, column 0.
const AT_REWRITTEN_START: &str = "line 1, column 1 of a part base.scaffold wrote, as an overwrite or a stack in kid.scaffold rewrote it: made outside";

/// An unplaced error placed for a part an overwrite rewrote stands at the rewritten text's start, borrowed and owned.
#[test]
fn an_unplaced_error_is_placed_at_a_rewritten_parts_start() {
    let files = [("base.scaffold", BASE), ("kid.scaffold", KID)];
    let want = At::Rewritten {
        file: "base.scaffold".into(),
        by: "kid.scaffold".into(),
        span: Span { line: 1, column: 1, offset: 0 },
    };
    read(&parts(), &files, |flats| {
        let entry = flats.entries.iter().find(|e| e.id == "kid").expect("read");
        let line = entry.line.as_ref().expect("flattens");
        let e = line.place(&line.parts[0], Error::custom("made outside"));
        assert_eq!(e.at, want, "borrowed: {e:?}");
        assert_eq!((e.line(), e.column()), (Some(1), Some(1)), "borrowed: {e:?}");
        assert_eq!(e.to_string(), AT_REWRITTEN_START, "borrowed");
    });
    let owned = read_owned(&parts(), &files);
    let entry = owned.entries.iter().find(|e| e.id == "kid").expect("read");
    let line = entry.line.as_ref().expect("flattens");
    let e = line.parts[0].place(Error::custom("made outside"));
    assert_eq!(e.at, want, "owned: {e:?}");
    assert_eq!(e.to_string(), AT_REWRITTEN_START, "owned");
}

/// The same through `KeptPart::place` from `read_owned`.
#[test]
fn an_unplaced_error_is_placed_at_its_parts_start_owned() {
    let owned = read_owned(&parts(), &[("base.scaffold", BASE), ("kid.scaffold", KID)]);
    let entry = owned.entries.iter().find(|e| e.id == "base").expect("read");
    let line = entry.line.as_ref().expect("flattens");
    let e = line.parts[0].place(Error::custom("made outside"));
    assert_eq!(e.at, At::File { file: "base.scaffold".into(), line: 2, column: 24 }, "{e:?}");
    assert_eq!(e.to_string(), AT_BASE_START);
}
