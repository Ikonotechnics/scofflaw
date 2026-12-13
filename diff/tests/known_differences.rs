//! The items of docs/SPEC.md's Known differences from RON that state RON 0.10.1's reading,
//! each held against RON as `diff/` links it: a trailing `/` is `Unexpected` to scofflaw where RON says `Eof`, and
//! `ron::value::RawValue` in a part type is refused as a plain newtype where RON captures the value's text. The texts
//! RON refuses that carry a departure's name (`0x1u8`, `1._5`) are corpus cases, held by `RON_REFUSES_TOO` in
//! `differential.rs`.

use std::path::Path;

use ron::value::RawValue;
use scofflaw::ErrorKind;
use serde::Deserialize;

/// The corpus case `comment_slash_trailing_refused`'s text, its header lines with it (a value case decodes whole).
fn trailing_slash() -> String {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../corpus/value/comment_slash_trailing_refused.ron");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn a_trailing_slash_is_unexpected_where_ron_says_eof() {
    let text = trailing_slash();
    assert!(text.ends_with('/'), "the case's text ends at its `/`: {text:?}");
    let ron = ron::from_str::<i32>(&text);
    assert!(ron.as_ref().is_err_and(|e| e.code == ron::Error::Eof), "RON: {ron:?}");
    let ours = scofflaw::from_str::<i32>(&text);
    assert!(ours.as_ref().is_err_and(|e| matches!(e.kind, ErrorKind::Unexpected(_))), "ours: {ours:?}");
}

#[derive(Debug, Deserialize)]
#[allow(dead_code, reason = "read only to be captured or refused")]
struct Holder {
    v: Box<RawValue>,
}

#[test]
fn raw_value_in_a_part_type_is_refused_as_a_plain_newtype() {
    let text = "(v: (5))";
    let ron = ron::from_str::<Holder>(text);
    assert_eq!(
        ron.as_ref().map(|h| h.v.get_ron()),
        Ok(" (5)"),
        "RON captures the value's text, the gap before it too"
    );
    let ours = scofflaw::from_part::<Holder>(text);
    // Ours reads `(5)` as a plain newtype's parentheses, and `RawValue`'s visitor asks for a string inside them.
    assert!(ours.as_ref().is_err_and(|e| e.kind == ErrorKind::Expected("a string")), "ours: {ours:?}");
}
