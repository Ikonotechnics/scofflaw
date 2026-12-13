//! Where a `Raw` starts: the byte offset of its first character in the text the read was given, as
//! `Raw`'s doc says. A whole file read by `from_str` counts in the file; a part decoded by `Line::part` or
//! `ReadLine::part` (`from_part`) counts in the part's own text, whether the part stands in its file or an overwrite
//! rewrote it, since a part keeps no byte offset of its file; a `Raw` decoded by `Raw::decode` gives its captures starts
//! in the text it was captured from. The size refusal that keeps every start a `u32` is named here by its text; it is
//! run on every public entry with a real text past `u32::MAX` bytes in `tests/too_long.rs`, and its edge is the `de`
//! module's own test.

// The helpers beside the tests use these as the tests do: `clippy.toml` lets a `#[test]` fn alone.
#![allow(clippy::expect_used)]

use scofflaw::{ErrorKind, PartAt, Parts, Raw, from_str, read, read_owned};
use serde::Deserialize;

/// A part holding a value kept as text.
#[derive(Debug, Deserialize)]
#[allow(dead_code, reason = "read for where its `Raw` starts")]
struct Tag {
    #[serde(default)]
    n: i64,
    v: Raw,
}

/// The value a `Tag`'s `v` holds here, itself holding a `Raw`.
#[derive(Debug, Deserialize)]
struct Foo {
    w: Raw,
}

fn parts() -> Parts {
    let mut parts = Parts::default();
    parts.add::<Tag>("Tag");
    parts
}

/// The byte offset of `needle` in `text`, which holds it once.
fn offset(text: &str, needle: &str) -> u32 {
    assert_eq!(text.matches(needle).count(), 1, "{needle:?} once in {text:?}");
    u32::try_from(text.find(needle).expect("held")).expect("a short text")
}

#[test]
fn a_raw_in_a_text_read_whole_starts_at_its_offset_in_the_text() {
    let text = "// lead\n(n: 3, v: Foo(w: [7, 8]))";
    let tag: Tag = from_str(text).expect("reads");
    assert_eq!(tag.v.text(), "Foo(w: [7, 8])");
    assert_eq!(tag.v.start(), Some(offset(text, "Foo(")));
    // A `Raw` decoded from a `Raw` gives its captures starts in the text the outer one was captured from.
    let foo: Foo = tag.v.decode().expect("decodes");
    assert_eq!(foo.w.text(), "[7, 8]");
    assert_eq!(foo.w.start(), Some(offset(text, "[7")));
}

const FILE: &str = "[\n    (id: \"pad\", parts: []),\n    (id: \"a\", parts: [Tag(n: 1, v: Foo(w: 9))]),\n]";

#[test]
fn a_raw_in_a_part_read_from_its_file_starts_at_its_offset_in_the_part() {
    let files = [("a.scaffold", FILE)];
    let in_file = offset(FILE, "Foo(");
    read(&parts(), &files, |flats| {
        assert_eq!(flats.faults, []);
        let entry = flats.entries.iter().find(|e| e.id == "a").expect("a");
        let line = entry.line.as_ref().expect("flattens");
        let part = line.parts.iter().find(|p| p.name == "Tag").expect("a Tag part");
        assert!(matches!(line.at(part), PartAt::File { .. }), "no overwrite touched it");
        let tag: Tag = line.part("Tag").expect("held").expect("decodes");
        assert_eq!(tag.v.start(), Some(offset(part.text.as_str(), "Foo(")), "the part's own offset");
        assert_ne!(tag.v.start(), Some(in_file), "not the file's");
    });
    let owned = read_owned(&parts(), &files);
    let entry = owned.entries.iter().find(|e| e.id == "a").expect("a");
    let line = entry.line.as_ref().expect("flattens");
    assert!(matches!(line.parts[0].at, PartAt::File { .. }));
    let tag: Tag = line.part("Tag").expect("held").expect("decodes");
    assert_eq!(tag.v.start(), Some(offset(&line.parts[0].text, "Foo(")), "owned: the part's own offset");
}

#[test]
fn a_raw_in_a_part_an_overwrite_rewrote_starts_at_its_offset_in_the_rewritten_text() {
    let base = r#"[(id: "base", abstract: true, parts: [Tag(n: 1, v: Foo(w: 9))])]"#;
    let kid = r#"[(id: "kid", from: "base", overwrites: [Tag(v: Foo(w: 7))])]"#;
    let files = [("base.scaffold", base), ("kid.scaffold", kid)];
    read(&parts(), &files, |flats| {
        assert_eq!(flats.faults, []);
        let entry = flats.entries.iter().find(|e| e.id == "kid").expect("kid");
        let line = entry.line.as_ref().expect("flattens");
        let part = line.parts.iter().find(|p| p.name == "Tag").expect("a Tag part");
        assert_eq!(line.at(part), PartAt::Rewritten { by: "kid.scaffold".into() });
        let tag: Tag = line.part("Tag").expect("held").expect("decodes");
        assert_eq!(tag.v.text(), "Foo(w: 7)");
        assert_eq!(
            tag.v.start(),
            Some(offset(part.text.as_str(), "Foo(w: 7)")),
            "the rewritten text's offset"
        );
    });
    let owned = read_owned(&parts(), &files);
    let entry = owned.entries.iter().find(|e| e.id == "kid").expect("kid");
    let line = entry.line.as_ref().expect("flattens");
    assert_eq!(line.parts[0].at, PartAt::Rewritten { by: "kid.scaffold".into() });
    let tag: Tag = line.part("Tag").expect("held").expect("decodes");
    assert_eq!(
        tag.v.start(),
        Some(offset(&line.parts[0].text, "Foo(w: 7)")),
        "owned: the rewritten text's offset"
    );
}

#[test]
fn the_size_refusal_names_the_limit() {
    assert_eq!(
        ErrorKind::TooLong.to_string(),
        "the text is longer than 4294967295 bytes, the most scofflaw reads (docs/SPEC.md, Spans)"
    );
}
