//! The re-read: what changed between two reads of a file set.

// The helpers beside the tests use these as the tests do: `clippy.toml` lets a `#[test]` fn alone.
#![allow(clippy::panic)]

mod common;

use common::{LINEAR_BOUND, best_of_five_checked, linear_ratio, on_its_path, wide_body};
use scofflaw::{Changed, Changes, Departure, ErrorKind, PartChange, Parts, Value, read_owned, reread};

fn parts() -> Parts {
    let mut parts = Parts::default();
    parts.add_unchecked("Melee");
    parts.add_unchecked("Hold");
    parts
}

fn changes(before: &str, after: &str) -> Changes {
    let schema = parts();
    let read = read_owned(&schema, &[("a.scaffold", before)]);
    reread(&read, &schema, &[("a.scaffold", after)]).1
}

fn sword(parts: &str) -> String {
    format!(r#"[(id: "sword", parts: [{parts}])]"#)
}

#[test]
fn a_field_edit_lists_the_field() {
    let got = changes(&sword("Melee(bonus: 2, sides: 6)"), &sword("Melee(bonus: 3, sides: 6)"));
    // `Changes` and `Changed` are non-exhaustive, so they are read field by field rather than built to compare.
    assert!(got.added.is_empty() && got.removed.is_empty(), "{got:?}");
    let [changed]: &[Changed] = got.changed.as_slice() else { panic!("one entry changed: {got:?}") };
    assert_eq!(changed.id, "sword");
    assert_eq!(changed.parts, [PartChange::Fields { part: "Melee".into(), fields: vec!["bonus".into()] }]);
}

fn blades(sharp: &str) -> String {
    format!(
        r#"[
    (id: "sharp", abstract: true, overwrites: [Melee(bonus: {sharp})]),
    (id: "base", abstract: true, parts: [Melee(bonus: 0, sides: 6)]),
    (id: "blade", abstract: true, from: "base", with: ["sharp"]),
    (id: "sword", from: "blade"),
    (id: "axe", from: "blade"),
    (id: "rock", parts: [Hold(1)]),
]"#
    )
}

#[test]
fn a_mixin_edit_reaches_the_children_of_its_taker() {
    let got = changes(&blades("2"), &blades("3"));
    let ids: Vec<&str> = got.changed.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["sword", "axe"], "{got:#?}");
    assert!(got.added.is_empty() && got.removed.is_empty());
}

#[test]
fn whitespace_is_no_change() {
    assert_eq!(changes(&sword("Melee(bonus: 2)"), &sword("Melee( bonus :  2 )")), Changes::default());
    // Whitespace inside a value, and in a part compared whole, is no change either.
    let spaced = changes(&sword("Melee(reach: (1, 2))"), &sword("Melee(reach: ( 1 ,2 ))"));
    assert_eq!(spaced, Changes::default());
    assert_eq!(changes(&sword("Hold(1, 2)"), &sword("Hold( 1,2 )")), Changes::default());
}

#[test]
fn whitespace_inside_a_string_is_a_change() {
    let one = sword(r#"Melee(name: "a b")"#);
    let two = sword(r#"Melee(name: "ab")"#);
    assert_eq!(changes(&one, &two).changed.len(), 1);
}

#[test]
fn a_new_fault_is_a_removal() {
    let plain = r#"[(id: "sword", parts: [Melee(bonus: 2)])]"#;
    let faulty = r#"[(id: "sword", parts: [Melee(bonus: 2)], drop: ["Hold"])]"#;
    let gone = changes(plain, faulty);
    assert_eq!(gone.removed, ["sword"], "{gone:#?}");
    assert!(gone.added.is_empty() && gone.changed.is_empty());
    let back = changes(faulty, plain);
    assert_eq!(back.added, ["sword"], "{back:#?}");
    assert!(back.removed.is_empty() && back.changed.is_empty());
}

#[test]
fn a_tuple_part_is_compared_whole_and_listed_as_whole() {
    let got = changes(&sword("Hold(3)"), &sword("Hold(4)"));
    assert_eq!(got.changed.len(), 1);
    assert_eq!(got.changed[0].parts, [PartChange::Whole("Hold".into())]);
}

#[test]
fn a_changed_effect_lists_its_verb_as_uses() {
    let with = |effect: &str| format!(r#"[(id: "potion", uses: [(verb: "use", do: [{effect}])])]"#);
    let got = changes(&with("Heal(2)"), &with("Heal(3)"));
    assert_eq!(got.changed.len(), 1, "{got:#?}");
    assert_eq!(got.changed[0].parts, [PartChange::Uses("use".into())]);
}

/// The part changes of the one entry a re-read lists as changed, none where it lists no entry.
fn part_changes(before: &str, after: &str) -> Vec<PartChange> {
    let got = changes(before, after);
    assert!(got.added.is_empty() && got.removed.is_empty(), "{before} -> {after}: {got:?}");
    match got.changed.as_slice() {
        [] => Vec::new(),
        [changed] => changed.parts.clone(),
        more => panic!("{before} -> {after}: more than one entry changed: {more:?}"),
    }
}

/// The pairs of texts that differ only by the space between two tokens it holds apart: two numbers that
/// run into one, two names that run into one, and a sign that joins its number.
const HELD_APART: [(&str, &str); 3] = [("1 2", "12"), ("a b", "ab"), ("- 1", "-1")];

/// The squeeze dropped every space, so `reach: 1 2` and `reach: 12` were one
/// text to it and the edit was reported nowhere. Each pair is a change both ways, in a named field and in a tuple
/// part, at its top and inside a value. An effect cannot hide one: the read refuses an effect whose tokens are held
/// apart so, with its whole file, so the entry is listed as added or removed.
#[test]
fn a_space_that_holds_two_tokens_apart_is_a_change() {
    let effect = |text: &str| format!(r#"[(id: "sword", uses: [(verb: "use", do: [Heal({text})])])]"#);
    for (apart, joined) in HELD_APART {
        for (one, two) in [(apart, joined), (joined, apart)] {
            let field = part_changes(
                &sword(&format!("Melee(reach: {one})")),
                &sword(&format!("Melee(reach: {two})")),
            );
            assert_eq!(
                field,
                [PartChange::Fields { part: "Melee".into(), fields: vec!["reach".into()] }],
                "{one} -> {two}"
            );
            let tuple = part_changes(&sword(&format!("Hold({one})")), &sword(&format!("Hold({two})")));
            assert_eq!(tuple, [PartChange::Whole("Hold".into())], "{one} -> {two}");
            let nested =
                part_changes(&sword(&format!("Hold(3, ({one}))")), &sword(&format!("Hold(3, ({two}))")));
            assert_eq!(nested, [PartChange::Whole("Hold".into())], "{one} -> {two}");
            let used = changes(&effect(one), &effect(two));
            let listed: Vec<&str> = used.added.iter().chain(&used.removed).map(|id| id.as_str()).collect();
            assert_eq!(listed, ["sword"], "{one} -> {two}: {used:?}");
        }
    }
}

/// More or other space where some already holds two tokens apart is no change, and neither is a comment in its place.
#[test]
fn more_space_between_two_tokens_held_apart_is_no_change() {
    for (apart, _) in HELD_APART {
        let wide = apart.replace(' ', "  \n\t");
        let noted = apart.replace(' ', "/* held */");
        for other in [wide, noted] {
            for (one, two) in both_forms(apart, &other) {
                assert_eq!(changes(&one, &two), Changes::default(), "{one} -> {two}");
            }
        }
    }
}

/// What the fields' walk does not read is compared too (found by the `reread` fuzz target): text after the
/// part's `)`, which the decode refuses, and a field's name written raw, a departure. Each is a change of the whole
/// part or of the field, though every field's value is the same.
#[test]
fn text_the_fields_walk_does_not_read_is_a_change() {
    let trailing = part_changes(&sword("Melee(bonus: 4): Hold(1)"), &sword("Melee(bonus: 4)"));
    assert_eq!(trailing, [PartChange::Whole("Melee".into())]);
    let raw = part_changes(&sword("Melee(r#bonus: 4, sides: 6)"), &sword("Melee(bonus: 4, sides: 6)"));
    assert_eq!(raw, [PartChange::Fields { part: "Melee".into(), fields: vec!["bonus".into()] }]);
    // A comma after the last field is none of these: with it and without it the part decodes alike.
    assert_eq!(changes(&sword("Melee(bonus: 4,)"), &sword("Melee(bonus: 4)")), Changes::default());
}

/// The fields of a part in another order are no change, as before: the re-read compares them by name.
#[test]
fn fields_in_another_order_are_no_change() {
    let got = changes(&sword("Melee(bonus: 4, sides: 6)"), &sword("Melee( sides: 6 ,bonus: 4 )"));
    assert_eq!(got, Changes::default());
}

/// The two texts of one part `Hold(..)` and one named field `Melee(reach: ..)`, as the comparison sees them.
fn both_forms(before: &str, after: &str) -> [(String, String); 2] {
    [
        (sword(&format!("Hold({before})")), sword(&format!("Hold({after})"))),
        (sword(&format!("Melee(reach: ({before}))")), sword(&format!("Melee(reach: ({after}))"))),
    ]
}

#[test]
fn an_apostrophe_in_a_line_comment_hides_nothing_from_a_whitespace_only_edit() {
    for (one, two) in both_forms("1, // it's\n 2", "1 ,// it's\n  2 ") {
        assert_eq!(changes(&one, &two), Changes::default(), "{one} -> {two}");
    }
}

#[test]
fn a_quote_in_a_block_comment_hides_nothing_from_a_whitespace_only_edit() {
    for (one, two) in both_forms(r#"1, /* " */ 2"#, r#"1 ,/* " */  2 "#) {
        assert_eq!(changes(&one, &two), Changes::default(), "{one} -> {two}");
    }
}

#[test]
fn an_edit_only_inside_a_comment_is_no_change() {
    for (one, two) in both_forms("1, // one\n 2", "1, // two, longer\n 2") {
        assert_eq!(changes(&one, &two), Changes::default(), "{one} -> {two}");
    }
    for (one, two) in both_forms("1, /* one */ 2", "1, /* two\n   lines */ 2") {
        assert_eq!(changes(&one, &two), Changes::default(), "{one} -> {two}");
    }
}

#[test]
fn a_changed_value_after_a_comment_is_still_listed() {
    for (one, two) in both_forms("1, // it's\n 2", "1, // it's\n 3") {
        assert_eq!(changes(&one, &two).changed.len(), 1, "{one} -> {two}");
    }
    for (one, two) in both_forms(r#"1, /* " */ 2"#, r#"1, /* " */ 3"#) {
        assert_eq!(changes(&one, &two).changed.len(), 1, "{one} -> {two}");
    }
}

#[test]
fn whitespace_inside_every_byte_and_raw_string_form_is_a_change() {
    // The coverage an earlier version gave up when such a part faulted its file, back: a part holding a byte or
    // raw string reads with its file (refused only at its decode), so the re-read compares its text, and a space inside
    // the form is a change while a space outside it is none. `{}` is the gap whose presence is the edit; each form
    // holds a quote in a way that would close a plainer reading.
    let forms = [
        r#"b"a \"{}b""#,
        r#"r"a{}b""#,
        r##"r#"a \"{}b"#"##,
        r###"r##"a "#{}b"##"###,
        r#"br"a{}b""#,
        r##"br#"a \"{}b"#"##,
        r###"br##"a "#{}b"##"###,
    ];
    for form in forms {
        let spaced = form.replace("{}", " ");
        let tight = form.replace("{}", "");
        for (one, two) in [
            (sword(&format!("Hold({spaced})")), sword(&format!("Hold({tight})"))),
            (sword(&format!("Melee(name: {spaced})")), sword(&format!("Melee(name: {tight})"))),
        ] {
            assert_eq!(changes(&one, &two).changed.len(), 1, "{one} -> {two}");
            // The control: the same text with only its outer spacing changed is no change.
            let padded = one.replace(&format!("({spaced})"), &format!("( {spaced} )"));
            let padded = padded.replace(&format!("name: {spaced})"), &format!("name:  {spaced} )"));
            assert_ne!(padded, one, "{one}: the control's spacing was not written");
            assert_eq!(changes(&one, &padded), Changes::default(), "{one} -> {padded}");
        }
    }
}

#[test]
fn every_byte_and_raw_string_form_is_refused_at_its_decode() {
    every_form_refused_at_its_decode("");
}

/// The same on the derived read: a comment before the list makes the byte scanner hand the file over (`src/fast.rs`,
/// its trivia), so the derived read's capture of a part is the one held (S10b: the plant "the reader's arm capturing by
/// skip_value", in `ctl/fa_t3_plants.py` outside the repo, never reached it on a file the scanner takes).
#[test]
fn every_byte_and_raw_string_form_on_the_derived_read_is_refused_at_its_decode() {
    every_form_refused_at_its_decode("// handed over to the derived read\n");
}

fn every_form_refused_at_its_decode(head: &str) {
    // A part is captured by its end alone, so a byte or raw string in a part reads with its file and is
    // refused when the part is decoded. Each form holds a quote in a way that would close a plainer reading: the part's
    // text is the form whole, so its quote did not end it.
    let forms = [
        (r#"b"a \" b""#, Departure::ByteString),
        (r#"r"a b""#, Departure::RawString),
        (r##"r#"a \" b"#"##, Departure::RawString),
        (r###"r##"a "# b"##"###, Departure::RawString),
        (r#"br"a b""#, Departure::ByteString),
        (r##"br#"a \" b"#"##, Departure::ByteString),
        (r###"br##"a "# b"##"###, Departure::ByteString),
    ];
    for (form, departure) in forms {
        for (name, part) in [("Hold", format!("Hold({form})")), ("Melee", format!("Melee(name: {form})"))] {
            let text = on_its_path(head, &sword(&part));
            let read = read_owned(&parts(), &[("a.scaffold", &text)]);
            assert!(read.faults.is_empty(), "{text}: {:?}", read.faults);
            let [entry] = read.entries.as_slice() else { panic!("{text}: {:?}", read.entries) };
            let line = entry.line.as_ref().unwrap_or_else(|what| panic!("{text}: {what}"));
            let [kept] = line.parts.as_slice() else { panic!("{text}: {:?}", line.parts) };
            assert_eq!(&*kept.text, part, "{text}");
            match line.part::<Value>(name) {
                Some(Err(e)) => assert_eq!(e.kind, ErrorKind::Refused(departure), "{text}: {e}"),
                other => panic!("{text}: decoded as {other:?}"),
            }
        }
    }
    // The control: the same part with a plain string reads.
    let read = read_owned(&parts(), &[("a.scaffold", &on_its_path(head, &sword(r#"Hold("a b")"#)))]);
    assert!(read.faults.is_empty() && read.entries.len() == 1, "{:?}", read.faults);
}

/// A file whose one entry holds a `Wide` part of the `n` fields `f0` to `f{n-1}`, each `value`.
fn wide(n: usize, value: u32) -> String {
    format!("[(id: \"a\", parts: [Wide({})])]", wide_body(n, value))
}

/// The best of five times `reread` took over a `Wide` part of `n` fields all changed, the change it found checked after
/// the clock stops.
fn part_change_time(n: usize) -> std::time::Duration {
    let mut schema = Parts::default();
    schema.add_unchecked("Wide");
    let (before, after) = (wide(n, 0), wide(n, 1));
    let previous = read_owned(&schema, &[("a.scaffold", &before)]);
    best_of_five_checked(
        || reread(&previous, &schema, &[("a.scaffold", &after)]),
        |(_, changes)| {
            let [changed]: &[Changed] = changes.changed.as_slice() else { panic!("one entry changed") };
            let [PartChange::Fields { fields, .. }] = changed.parts.as_slice() else {
                panic!("one part changed")
            };
            assert_eq!(fields.len(), n, "every field is listed");
        },
    )
}

#[test]
fn a_part_change_of_many_fields_is_found_in_linear_time() {
    // `part_change` found each field of one side in the other by a scan of
    // its list, so a quadratic cost would be sixteen times the time for four times the fields (a reread of a part with
    // every field changed, 5,000 and 20,000 fields: 11.7 times in an earlier version). Each side's fields are found by
    // a map built once, four times the time for four times the fields; the bound is `LINEAR_BOUND`.
    let small = part_change_time(2_500);
    let large = part_change_time(10_000);
    let ratio = linear_ratio(small, large);
    assert!(ratio < LINEAR_BOUND, "2,500 fields took {small:?}, 10,000 took {large:?}: {ratio:.1} times");
}
