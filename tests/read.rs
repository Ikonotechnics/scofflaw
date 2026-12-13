//! A read: lines flattened from their parents and mixins, stacked by a stacking file, kept owned or borrowed.

// The helpers beside the tests use these as the tests do: `clippy.toml` lets a `#[test]` fn alone.
#![allow(clippy::panic, clippy::expect_used, clippy::indexing_slicing)]

mod common;
mod scan_check;

use common::{
    LINEAR_BOUND, ODD_SPACES, WHOLE_FILE, best_of_five_checked, line_column, linear_ratio, on_its_path,
    short_of, two_entries, wide_body,
};
use scan_check::{paths_disagree, taken};
use scofflaw::{
    At, Departure, Error, ErrorKind, PartAt, Parts, Read, ReadLine, ScanRead, Value, origins_of, read,
    read_owned,
};
use serde::Deserialize;

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Melee {
    bonus: i64,
    sides: i64,
}

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
struct Name(String);

fn parts() -> Parts {
    let mut parts = Parts::default();
    parts.add::<Melee>("Melee");
    parts.add::<Name>("Name");
    parts
}

/// The floors of the borrowed-against-owned read's control (`common::short_of`): fewer entries compared, lines with
/// uses, lines with clashes or faulted entries than these, and a field of the sets was never reached.
const ENTRIES_FLOOR: usize = 15;
const USES_FLOOR: usize = 2;
const CLASH_FLOOR: usize = 1;
const FAULTED_FLOOR: usize = 1;

const THINGS: &str = r#"[
    (id: "wall", abstract: true, parts: [Terrain, Opaque, BlocksMovement]),
    (id: "rampart", from: "wall", parts: [Name("rampart"), Weight(grams: 9000)]),
    (id: "gap", from: "rampart", drop: ["Opaque"]),
    (id: "blade", abstract: true, parts: [Melee(bonus: 0, sides: 6)]),
    (id: "sharp", abstract: true, overwrites: [Melee(bonus: 2)]),
    (id: "sword", from: "blade", with: ["sharp"], overwrites: [Melee(sides: 8)]),
]"#;

const USES: &str = r#"[
    (id: "potion", uses: [(verb: "drink", do: [Heal(2), Cure("rot")]), (verb: "throw", do: [Splash(1)])]),
    (id: "tonic", from: "potion", uses: [(verb: "drink", do: [Heal(5)])]),
]"#;

const FAULTS: &str = r#"[
    (id: "ghost", from: "nobody"),
    (id: "gap", drop: ["Opaque"]),
    (id: "ok", parts: [Terrain]),
]"#;

const STACKING: &str = r#"[(part: "Melee", field: "bonus", rule: Add(cap: 5))]"#;

const KNIVES: &str = r#"[
    (id: "keen", abstract: true, parts: [Melee(bonus: 3, sides: 4)]),
    (id: "honed", abstract: true, parts: [Melee(bonus: 3, sides: 4)]),
    (id: "knife", with: ["keen", "honed"]),
    (id: "wings", parts: [Wings(2)]),
]"#;

fn line<'r>(read: &'r Read, id: &str) -> &'r ReadLine {
    let entry = read.entries.iter().find(|e| e.id == id).unwrap_or_else(|| panic!("no entry {id}"));
    entry.line.as_ref().unwrap_or_else(|what| panic!("{id} faulted: {what}"))
}

fn names(line: &ReadLine) -> Vec<&str> {
    line.parts.iter().map(|part| part.name.as_str()).collect()
}

#[test]
fn a_sword_takes_its_line() {
    let read = read_owned(&parts(), &[("things.scaffold", THINGS)]);
    assert_eq!(read.faults, []);
    assert_eq!(line(&read, "sword").part::<Melee>("Melee"), Some(Ok(Melee { bonus: 2, sides: 8 })));
    assert_eq!(names(line(&read, "gap")), ["Terrain", "BlocksMovement", "Name", "Weight"]);
    assert_eq!(line(&read, "rampart").part::<Name>("Name"), Some(Ok(Name("rampart".to_string()))));
    assert!(line(&read, "sword").origins.is_some(), "a thing keeps its origins");
    assert!(line(&read, "blade").origins.is_none(), "an abstract entry keeps none");
}

#[test]
fn a_part_no_schema_knows_passes_as_text() {
    let read = read_owned(&parts(), &[("knives.scaffold", KNIVES)]);
    assert_eq!(read.faults, []);
    assert_eq!(names(line(&read, "wings")), ["Wings"]);
    assert_eq!(line(&read, "wings").part::<Melee>("Melee"), None);
}

#[test]
fn a_stacking_rule_stacks_two_mixins_and_holds_at_its_cap_but_not_without_one() {
    let files = [("stacking.scaffold", STACKING), ("knives.scaffold", KNIVES)];
    let read = read_owned(&parts(), &files);
    assert_eq!(read.faults, []);
    let knife = line(&read, "knife");
    assert_eq!(knife.part::<Melee>("Melee"), Some(Ok(Melee { bonus: 5, sides: 4 })));
    let bonus: Vec<_> = knife.clashes.iter().filter(|c| c.field == "bonus").collect();
    assert_eq!(bonus.len(), 1, "{:#?}", knife.clashes);
    assert!(bonus[0].held, "the cap cut the stack");

    // The control: with no stacking file the later mixin's value stands, uncut.
    let read = read_owned(&parts(), &[("knives.scaffold", KNIVES)]);
    assert_eq!(line(&read, "knife").part::<Melee>("Melee"), Some(Ok(Melee { bonus: 3, sides: 4 })));
}

#[test]
fn an_owned_read_holds_every_field_of_the_borrowed_read() {
    let sets: [&[(&str, &str)]; 3] = [
        &[("stacking.scaffold", STACKING), ("knives.scaffold", KNIVES), ("things.scaffold", THINGS)],
        &[("stacking.scaffold", STACKING), ("knives.scaffold", KNIVES)],
        &[("things.scaffold", THINGS), ("uses.scaffold", USES), ("faults.scaffold", FAULTS)],
    ];
    let mut compared = 0;
    let mut with_uses = 0;
    let mut with_clash = 0;
    let mut faulted = 0;
    for files in sets {
        let owned = read_owned(&parts(), files);
        read(&parts(), files, |flats| {
            assert_eq!(flats.faults, owned.faults);
            assert_eq!(flats.entries.len(), owned.entries.len());
            for (flat, kept) in flats.entries.iter().zip(&owned.entries) {
                assert_eq!(flat.file, kept.file);
                assert_eq!(flat.id, kept.id);
                assert_eq!(flat.is_abstract, kept.is_abstract, "{}", flat.id);
                match (&flat.line, &kept.line) {
                    (Ok(flat_line), Ok(kept_line)) => {
                        let id = flat.id;
                        let names: Vec<&str> = flat_line.parts.iter().map(|p| p.name).collect();
                        let kept_names: Vec<&str> = kept_line.parts.iter().map(|p| p.name.as_str()).collect();
                        assert_eq!(names, kept_names, "{id}");
                        for (part, kept_part) in flat_line.parts.iter().zip(&kept_line.parts) {
                            assert_eq!(part.name, kept_part.name, "{id}");
                            assert_eq!(part.text.as_str(), &*kept_part.text, "{id} {}", part.name);
                        }
                        assert_eq!(flat_line.uses.len(), kept_line.uses.len(), "{id}");
                        for (used, kept_used) in flat_line.uses.iter().zip(&kept_line.uses) {
                            assert_eq!(used.verb, kept_used.verb, "{id}");
                            let effects: Vec<&str> = used.effects.iter().map(|e| e.text()).collect();
                            assert_eq!(effects, kept_used.effects, "{id} {}", used.verb);
                        }
                        assert_eq!(flat_line.clashes, kept_line.clashes, "{id}");
                        // The borrowed line keeps no origins; the owned line's are `origins_of`'s.
                        assert_eq!(kept_line.origins, origins_of(&parts(), files, id), "{id}");
                        with_uses += usize::from(!flat_line.uses.is_empty());
                        with_clash += usize::from(!flat_line.clashes.is_empty());
                    }
                    (Err(flat_what), Err(kept_what)) => {
                        assert_eq!(flat_what, kept_what, "{}", flat.id);
                        faulted += 1;
                    }
                    (flat_line, kept_line) => panic!(
                        "{}: borrowed is {}, owned is {}",
                        flat.id,
                        if flat_line.is_ok() { "Ok" } else { "Err" },
                        if kept_line.is_ok() { "Ok" } else { "Err" },
                    ),
                }
                compared += 1;
            }
        });
    }
    // The control: the sets reach each kind of field, so a field left uncompared would be a field never held.
    assert_eq!(short_of(compared, ENTRIES_FLOOR, "entries compared"), None);
    assert_eq!(short_of(with_uses, USES_FLOOR, "lines with uses"), None);
    assert_eq!(short_of(with_clash, CLASH_FLOOR, "lines with clashes"), None);
    assert_eq!(short_of(faulted, FAULTED_FLOOR, "faulted entries"), None);
}

/// THINGS with each entry named, `Entry(...)` (docs/SPEC.md, P-entry: the name is optional).
fn things_named() -> String {
    let text = THINGS.replace("    (id:", "    Entry(id:");
    assert_eq!(text.matches("Entry(id:").count(), 6, "every entry of THINGS is renamed");
    text
}

/// THINGS with an escape in every name of `wall` and `Opaque`, so the ids, parents and drops that hold them are the
/// reader's owned copies rather than spans of the file.
fn things_escaped() -> String {
    let text = THINGS
        .replace("\"wall\"", &format!("\"w{}u{{61}}ll\"", '\\'))
        .replace("\"Opaque\"", &format!("\"Op{}u{{61}}que\"", '\\'));
    assert_eq!(text.matches("u{61}").count(), 3, "both names of wall and the drop are escaped");
    text
}

/// A read with each kept part's position left out, which two layouts of one text differ in; everything else shown.
fn unplaced(read: &Read) -> String {
    let mut out = format!("{:?}", read.faults);
    for entry in &read.entries {
        out.push_str(&format!("\n{} {} {} ", entry.file, entry.id, entry.is_abstract));
        match &entry.line {
            Err(what) => out.push_str(what.what()),
            Ok(line) => {
                for part in &line.parts {
                    out.push_str(&format!("[{} {} {}]", part.name, part.text, part.file));
                }
                out.push_str(&format!("{:?} {:?} {:?}", line.uses, line.clashes, line.origins));
            }
        }
    }
    out
}

/// Each kept part's position in `a` and in `b`, entry by entry, part by part.
fn positions<'r>(a: &'r Read, b: &'r Read) -> Vec<(&'r PartAt, &'r PartAt)> {
    let parts = |read: &'r Read| -> Vec<&'r PartAt> {
        read.entries
            .iter()
            .filter_map(|e| e.line.as_ref().ok())
            .flat_map(|l| &l.parts)
            .map(|p| &p.at)
            .collect()
    };
    let (a, b) = (parts(a), parts(b));
    assert_eq!(a.len(), b.len(), "the two reads keep as many parts");
    a.into_iter().zip(b).collect()
}

#[test]
fn a_named_file_reads_as_a_bare_one() {
    let bare = read_owned(&parts(), &[("things.scaffold", THINGS)]);
    let named = read_owned(&parts(), &[("things.scaffold", &things_named())]);
    assert_eq!(bare.faults, []);
    assert_eq!(bare.entries.len(), 6);
    // Ids, parents, mixins, drops, lines, clashes and origins all the same; each part where it stands, the `Entry`
    // before each entry's `(` putting it five columns on.
    assert_eq!(unplaced(&bare), unplaced(&named));
    assert_ne!(bare, named, "the positions differ, so the comparison above leaves something out");
    for (a, b) in positions(&bare, &named) {
        match (a, b) {
            (PartAt::File { line, column }, PartAt::File { line: named_line, column: named_column }) => {
                assert_eq!((line, column + 5), (named_line, *named_column));
            }
            _ => assert_eq!(a, b, "a rewritten part is placed alike"),
        }
    }
}

#[test]
fn escaped_names_read_as_plain_ones() {
    let plain = read_owned(&parts(), &[("things.scaffold", THINGS)]);
    let escaped = read_owned(&parts(), &[("things.scaffold", &things_escaped())]);
    assert_eq!(unplaced(&plain), unplaced(&escaped));
    for (a, b) in positions(&plain, &escaped) {
        match (a, b) {
            (PartAt::File { line, .. }, PartAt::File { line: escaped_line, .. }) => {
                assert_eq!(line, escaped_line)
            }
            _ => assert_eq!(a, b, "a rewritten part is placed alike"),
        }
    }
    // The control: an escape naming another letter is another name, so the equality above can fail.
    let other = things_escaped().replace("u{61}ll", "u{62}ll");
    let other = read_owned(&parts(), &[("things.scaffold", &other)]);
    assert_ne!(unplaced(&plain), unplaced(&other));
}

#[test]
fn an_entry_of_another_name_faults_its_file() {
    // The control of `a_named_file_reads_as_a_bare_one`: the name is read and checked, not skipped.
    let text = THINGS.replacen("    (id:", "    Entri(id:", 1);
    let read = read_owned(&parts(), &[("things.scaffold", &text)]);
    assert!(
        read.faults.iter().any(|f| f.id == WHOLE_FILE && f.what.contains("unexpected `Entri`")),
        "{:?}",
        read.faults
    );
    assert!(read.entries.is_empty(), "a refused file keeps no entry");
}

#[test]
fn a_part_that_is_no_value_is_refused_at_its_decode() {
    a_part_that_is_no_value_refused("", 3);
}

/// The same on the derived read (S10b: `ctl/fa_t3_plants.py`'s "the reader's arm capturing by skip_value" never reached
/// the derived read's capture on a file the byte scanner takes).
#[test]
fn a_part_that_is_no_value_on_the_derived_read_is_refused_at_its_decode() {
    a_part_that_is_no_value_refused(HANDED_OVER, 4);
}

fn a_part_that_is_no_value_refused(head: &str, row: u32) {
    // A part is captured by its end alone: `Bad(1 2)` is no value, so the file reads and the part's decode
    // refuses it at the `2`, placed in its file.
    let text = on_its_path(head, &THINGS.replace("Weight(grams: 9000)", "Weight(grams: 9000), Bad(1 2)"));
    let read = read_owned(&parts(), &[("things.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    let rampart = read.entries.iter().find(|e| e.id == "rampart").expect("rampart is read");
    let line = rampart.line.as_ref().expect("rampart flattens");
    assert!(
        line.parts.iter().any(|part| part.name == "Bad" && &*part.text == "Bad(1 2)"),
        "{:?}",
        line.parts
    );

    let two = text.find("Bad(1 2)").expect("the part is written") + "Bad(1 ".len();
    let (want_line, want_column) = line_column(&text, two);
    // The witness: the `2` stands on the list's third line, past the 86 characters before it there.
    assert_eq!((want_line, want_column), (row, 87));
    let e = match line.part::<Value>("Bad") {
        Some(Err(e)) => e,
        other => panic!("`Bad(1 2)` decoded as {other:?}"),
    };
    assert!(matches!(e.kind, ErrorKind::Expected(_)), "{e}");
    assert_eq!(
        e.at,
        At::File { file: "things.scaffold".into(), line: want_line, column: want_column },
        "{e}"
    );
}

/// A comment before the list: the byte scanner hands the file over (`src/fast.rs`, its trivia), so the derived read
/// takes it, and a test written on both paths reaches each (the fault the controller found in `ctl/fa_t3b_plants.py`:
/// a file the scanner takes never reaches the derived read's code).
const HANDED_OVER: &str = "// handed over to the derived read\n";

#[test]
fn a_raw_identifier_names_its_part_and_is_refused_at_its_decode() {
    a_raw_identifier_named_and_refused("", 2);
}

/// The same on the derived read there too: `has_element` and `start()` must not lex the part's first token.
#[test]
fn a_raw_identifier_on_the_derived_read_names_its_part_and_is_refused_at_its_decode() {
    a_raw_identifier_named_and_refused(HANDED_OVER, 3);
}

fn a_raw_identifier_named_and_refused(head: &str, row: u32) {
    // The scan lexes nothing of a part, its first token included: `r#Weight(grams: 1)` reads with its file,
    // its name is the one RON reads, `Weight`, and its decode refuses the raw identifier at its first character.
    let text = on_its_path(head, "[\n    (id: \"a\", parts: [Terrain, r#Weight(grams: 1)]),\n]");
    let read = read_owned(&parts(), &[("raw.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    let line = line(&read, "a");
    assert_eq!(names(line), ["Terrain", "Weight"]);
    let (want_line, want_column) = line_column(&text, text.find("r#Weight").expect("the part is written"));
    // The witness: the `r` stands on the list's second line, past the 31 characters before it there.
    assert_eq!((want_line, want_column), (row, 32));
    let e = match line.part::<Value>("Weight") {
        Some(Err(e)) => e,
        other => panic!("`r#Weight(grams: 1)` decoded as {other:?}"),
    };
    assert!(matches!(e.kind, ErrorKind::Refused(Departure::RawIdent)), "{e}");
    assert_eq!(e.at, At::File { file: "raw.scaffold".into(), line: want_line, column: want_column }, "{e}");
}

#[test]
fn a_part_with_no_name_faults_its_entry_alone() {
    a_part_with_no_name_faults_alone("");
}

/// The same on the derived read there too: `has_element` and `start()` must not lex the part's first token.
#[test]
fn a_part_with_no_name_on_the_derived_read_faults_its_entry_alone() {
    a_part_with_no_name_faults_alone(HANDED_OVER);
}

fn a_part_with_no_name_faults_alone(head: &str) {
    // A part opening with a bracket that holds a departure, and a bare raw string: the scan lexes neither,
    // so each file reads, its first entry kept and its second faulted as a part with no name.
    for (file, part) in [("bracket.scaffold", r#"[1, r"x"]"#), ("bare.scaffold", r#"r"x""#)] {
        let body =
            format!("[\n    (id: \"kept\", parts: [Terrain]),\n    (id: \"nameless\", parts: [{part}]),\n]");
        let text = on_its_path(head, &body);
        let read = read_owned(&parts(), &[(file, &text)]);
        assert!(read.faults.iter().all(|f| f.id != WHOLE_FILE), "{part}: {:?}", read.faults);
        assert_eq!(names(line(&read, "kept")), ["Terrain"], "{part}");
        let nameless = read.entries.iter().find(|e| e.id == "nameless").expect("the second entry is read");
        let what = nameless.line.as_ref().err().unwrap_or_else(|| panic!("{part}: the entry flattened"));
        assert!(what.what().contains(&format!("nameless has a part with no name: {part}")), "{part}: {what}");
    }
}

#[test]
fn an_unclosed_part_is_handed_over_and_faults_its_file() {
    // A part whose end cannot be found is read in full, so its file faults where the lexer refuses it: each of these
    // ends the text inside a string, a char, a block comment or two brackets, so the lexer's
    // place is the text's end, one past its last character. The byte scanner, whose only error is `OverCap`, finds no
    // end for the part and hands each file over, so the derived read is the path that faults it: the scanner's half is
    // that hand-over, asserted here (an earlier test ran one path under a name that said two).
    for tail in [r#"Foo("a]"#, "Foo('a", "Foo(1 /* ]", "Foo((1"] {
        let text = format!(r#"[(id: "a", parts: [{tail}"#);
        let (fast, derived) = scofflaw::scan_paths_for_tests(&text, 10_000);
        assert_eq!(fast, None, "{text}: the byte scanner took it");
        assert!(matches!(derived, ScanRead::Refused(_)), "{text}: {derived:?}");
        let read = read_owned(&parts(), &[("a.scaffold", &text)]);
        let [fault] = read.faults.as_slice() else { panic!("{text}: {:?}", read.faults) };
        assert_eq!(fault.id, WHOLE_FILE, "{text}");
        let (line, column) = line_column(&text, text.len());
        assert_eq!(line, 1, "{text}");
        let said = format!("line 1, column {column}: the text ended inside a value");
        assert!(fault.what.starts_with(&said), "{text}: {}", fault.what);
        assert!(read.entries.is_empty(), "{text}");
    }
    // The control: the same parts closed read.
    for part in [r#"Foo("a]")"#, "Foo('a')", "Foo(1 /* ] */)", "Foo((1))"] {
        let text = format!(r#"[(id: "a", parts: [{part}])]"#);
        let read = read_owned(&parts(), &[("a.scaffold", &text)]);
        assert!(read.faults.is_empty() && read.entries.len() == 1, "{text}: {:?}", read.faults);
    }
}

/// The file of one entry `a` with `part` then `Bar` as its parts: `part` starts on line 2, column 23.
fn two_parts(part: &str) -> String {
    format!("[\n    (id: \"a\", parts: [{part}, Bar]),\n]")
}

/// `text` read whole: the parts of entry `a`, its line's names and texts asserted, and the decode of its part `name`.
fn decoded_part(file: &str, text: &str, part: &str, name: &str) -> Error {
    let read = read_owned(&parts(), &[(file, text)]);
    assert!(read.faults.is_empty(), "{text:?}: {:?}", read.faults);
    let line = line(&read, "a");
    assert_eq!(names(line), [name, "Bar"], "{text:?}");
    assert_eq!(&*line.parts[0].text, part, "{text:?}");
    match line.part::<Value>(name) {
        Some(Err(e)) => e,
        other => panic!("{part:?} decoded as {other:?}"),
    }
}

#[test]
fn a_departure_after_a_colon_or_an_odd_space_is_refused_at_its_parts_decode() {
    // A raw form straight after `:` or after an odd space, its closing quote
    // escaped as RON does not read it, so a `)` inside it would end the part. The file reads, the part ends where RON
    // ends it, and its decode refuses the departure at the form's first character, placed in its file. Each place is
    // written out, and held to `line_column` too.
    for (part, departure, form, place) in [
        ("Foo(a:r\"x\\\")", Departure::RawString, "r\"", (2, 29)),
        ("Foo(a:br\"x\\\")", Departure::ByteString, "br\"", (2, 29)),
        ("Foo(\u{85}r\"x\\\")", Departure::OddSpace, "\u{85}", (2, 27)),
        ("Foo(\u{0B}r\"x\\\")", Departure::OddSpace, "\u{0B}", (2, 27)),
    ] {
        let text = two_parts(part);
        let e = decoded_part("spec2.scaffold", &text, part, "Foo");
        let at =
            text.find(part).expect("the part is written") + part.find(form).expect("the form is written");
        assert_eq!(line_column(&text, at), place, "{part:?}");
        assert!(matches!(e.kind, ErrorKind::Refused(d) if d == departure), "{part:?}: {e}");
        let (line, column) = place;
        assert_eq!(e.at, At::File { file: "spec2.scaffold".into(), line, column }, "{part:?}: {e}");
    }
}

#[test]
fn a_map_part_holding_a_raw_string_after_a_colon_ends_where_ron_ends_it() {
    // A map input: `{"k":r"v\"}` has no name, so its entry faults as a part with no name
    // and is not decoded; the file reads, the part's text is the map whole, and the text's decode refuses the raw
    // string at its `r`, column 6.
    let part = "{\"k\":r\"v\\\"}";
    let text =
        format!("[\n    (id: \"kept\", parts: [Terrain]),\n    (id: \"a\", parts: [{part}, Next]),\n]");
    let read = read_owned(&parts(), &[("map.scaffold", &text)]);
    assert!(read.faults.iter().all(|f| f.id != WHOLE_FILE), "{:?}", read.faults);
    assert_eq!(names(line(&read, "kept")), ["Terrain"]);
    let a = read.entries.iter().find(|e| e.id == "a").expect("the entry is read");
    let what = a.line.as_ref().expect_err("a part with no name faults its entry");
    assert!(what.what().ends_with(&format!("a has a part with no name: {part}")), "{what}");
    let e = scofflaw::from_part::<Value>(part).expect_err("a raw string is refused");
    assert!(matches!(e.kind, ErrorKind::Refused(Departure::RawString)), "{e}");
    assert!(matches!(e.at, At::Text(span) if (span.line, span.column) == (1, 6)), "{e}");
}

/// Parts that begin with an odd space: alone, after a space, and with a comment and a line end between it and the name.
const ODD_FIRST: [&str; 4] =
    ["\u{85}Foo(1)", "\u{2028}Foo(1)", "\u{0B} /* c */\n  \u{200F}Foo(1)", "\u{0C}// c\nFoo(1)"];

#[test]
fn an_odd_space_before_a_parts_first_token_is_the_parts() {
    // RON skips an odd space as whitespace, so the part is the text from it;
    // the file reads on the derived read (the byte scanner hands it over), the part is named past it, and its decode
    // refuses it at its own place.
    for part in ODD_FIRST {
        for (text, gap) in [(two_parts(part), ""), (two_parts(&format!(" {part}")), " ")] {
            let e = decoded_part("odd.scaffold", &text, part, "Foo");
            let at = text.find(part).expect("the part is written");
            let (line, column) = line_column(&text, at);
            assert_eq!((line, column), (2, 23 + u32::from(!gap.is_empty())), "{text:?}");
            assert!(matches!(e.kind, ErrorKind::Refused(Departure::OddSpace)), "{text:?}: {e}");
            assert_eq!(e.at, At::File { file: "odd.scaffold".into(), line, column }, "{text:?}: {e}");
            let (fast, derived) = scofflaw::scan_paths_for_tests(&text, 10_000);
            assert_eq!(fast, None, "{text:?}: the byte scanner took it");
            assert!(matches!(derived, ScanRead::Entries(_)), "{text:?}: {derived:?}");
        }
    }
}

/// `head`, then a base entry `a` and an entry `b` that overwrites `a`'s `Melee` with `overwrite`, which starts on the
/// list's third line, column 39.
fn overwritten(head: &str, overwrite: &str) -> String {
    two_entries(head, "Melee(bonus: 1, sides: 6)", overwrite)
}

/// `text` read whole as `over.scaffold`, its two paths agreeing and the file holding no fault of its own.
fn read_agreeing(text: &str) -> Read {
    assert_eq!(paths_disagree(text), None, "{text:?}");
    let read = read_owned(&parts(), &[("over.scaffold", text)]);
    assert!(read.faults.is_empty(), "{text:?}: {:?}", read.faults);
    read
}

/// `text` read as `read_agreeing` reads it, `a` reading and `b`'s overwrite refused: what `b` says.
fn b_refused(text: &str) -> String {
    let read = read_agreeing(text);
    assert!(read.entries.iter().any(|e| e.id == "a" && e.line.is_ok()), "{text:?}: {:?}", read.entries);
    let b = read.entries.iter().find(|e| e.id == "b").expect("b is read");
    b.line.as_ref().expect_err("b's overwrite is refused").to_string()
}

/// `text` read whole, its byte scanner taken where `by_bytes` says (else handed over) and its two paths agreeing: the
/// file holds no fault of its own, `a` reads, and `b` faults with the overwrite refused as `departure` at the place of
/// `form`, the departure's first character in `overwrite`. That place is held to `line_column` and to `place`, written
/// out.
fn overwrite_refused(
    text: &str,
    overwrite: &str,
    form: &str,
    departure: Departure,
    place: (u32, u32),
    by_bytes: bool,
) {
    let scanned = taken(text, 10_000);
    assert_eq!(scanned, by_bytes, "{text:?}: taken by the byte scanner {scanned}");
    let what = b_refused(text);
    let at = text.find(overwrite).expect("the overwrite is written")
        + overwrite.find(form).expect("the form is written");
    assert_eq!(line_column(text, at), place, "{text:?}");
    let (line, column) = place;
    let said = format!(
        "b has an overwrite refused at over.scaffold, line {line}, column {column}: {departure:?} is outside"
    );
    assert!(what.starts_with(&said), "{text:?}: {what}");
}

#[test]
fn an_overwrite_with_an_odd_space_first_is_refused_at_its_place() {
    // An overwrite is lexed outside its values when it is applied, so an
    // odd space before its name or before a field's name is refused by the lexer, placed in its file, where it was read
    // as `Melee` and applied clean. One before the name opens the overwrite's text, which the byte scanner hands over
    // (its first byte is no printable ASCII), so both heads reach the derived read there; one before a field's name is
    // taken by bytes with no head.
    for odd in ODD_SPACES {
        for (head, row) in [("", 3), (HANDED_OVER, 4)] {
            let first = format!("{odd}Melee(bonus: 2)");
            let text = overwritten(head, &first);
            overwrite_refused(&text, &first, &odd.to_string(), Departure::OddSpace, (row, 39), false);
            let field = format!("Melee({odd}bonus: 2)");
            let text = overwritten(head, &field);
            overwrite_refused(
                &text,
                &field,
                &odd.to_string(),
                Departure::OddSpace,
                (row, 45),
                head.is_empty(),
            );
        }
    }
}

#[test]
fn an_overwrite_with_a_raw_name_is_refused_at_its_place() {
    // A raw name `r#Melee` is `Melee` as RON reads it, and its `RawIdent` is refused when the overwrite is
    // applied, at its `r`, on both paths.
    for (head, row) in [("", 3), (HANDED_OVER, 4)] {
        let raw = "r#Melee(bonus: 2)";
        let text = overwritten(head, raw);
        overwrite_refused(&text, raw, "r#", Departure::RawIdent, (row, 39), head.is_empty());
    }
}

#[test]
fn an_odd_space_beside_an_overwrites_value_is_refused_at_its_place() {
    // An odd space between a field's `:` and its value, or after the value's last token, is no part of
    // the value `named_fields` hands on (a value runs from its first token to the end of its last), so no decode would
    // see it; the check leaves it to the lexer as trivia and refuses it at its place in its file, on both paths.
    for odd in ODD_SPACES {
        for (head, row) in [("", 3), (HANDED_OVER, 4)] {
            for (overwrite, column) in
                [(format!("Melee(bonus:{odd} 2)"), 51), (format!("Melee(bonus: 2 {odd}, sides: 3)"), 54)]
            {
                let text = overwritten(head, &overwrite);
                let form = odd.to_string();
                let place = (row, column);
                overwrite_refused(&text, &overwrite, &form, Departure::OddSpace, place, head.is_empty());
            }
        }
    }
}

#[test]
fn an_overwrite_outside_the_subset_only_in_its_values_is_applied() {
    // The control for both pins: with no departure, or one inside a field's value alone, the overwrite is
    // applied as before on both paths, and a value's departure is refused when the patched part is decoded, placed in
    // the rewritten text (`dep_in_overwrite`).
    for head in ["", HANDED_OVER] {
        for (overwrite, patched) in [
            ("Melee(bonus: 2)", "Melee(bonus: 2, sides: 6)"),
            ("Melee(sides: 0b11)", "Melee(bonus: 1, sides: 0b11)"),
        ] {
            let text = on_its_path(head, &overwritten("", overwrite));
            let read = read_agreeing(&text);
            let b = line(&read, "b");
            assert_eq!(&*b.parts[0].text, patched, "{text:?}");
            let decoded = b.part::<Melee>("Melee");
            if overwrite.contains("0b") {
                let e =
                    decoded.and_then(Result::err).expect("the value's departure is refused at the decode");
                assert!(matches!(e.kind, ErrorKind::Refused(Departure::BinaryInt)), "{text:?}: {e}");
                assert!(matches!(e.at, At::Rewritten { .. }), "{text:?}: {e}");
            } else {
                assert_eq!(decoded, Some(Ok(Melee { bonus: 2, sides: 6 })), "{text:?}");
            }
        }
    }
}

/// A part holding an odd space, before its
/// name, before a field's name or its colon, or after a value, is overwritten as RON reads it (the field scanner steps
/// over the odd space as RON's whitespace), on both paths, and the patched part's decode refuses the odd space at its
/// place in the rewritten text, never a fault of the flatten.
#[test]
fn a_part_holding_an_odd_space_overwritten_is_refused_at_its_decode() {
    for odd in ODD_SPACES {
        for (base, patched) in [
            (format!("{odd}Melee(bonus: 1, sides: 6)"), format!("{odd}Melee(bonus: 1, sides: 8)")),
            (format!("Melee({odd}bonus: 1, sides: 6)"), format!("Melee({odd}bonus: 1, sides: 8)")),
            (format!("Melee(bonus: 1, sides{odd}: 6)"), format!("Melee(bonus: 1, sides{odd}: 8)")),
            (format!("Melee(bonus: 1, sides: 6{odd})"), format!("Melee(bonus: 1, sides: 8{odd})")),
        ] {
            for head in ["", HANDED_OVER] {
                let text = two_entries(head, &base, "Melee(sides: 8)");
                assert_eq!(paths_disagree(&text), None, "{text:?}");
                let read = read_owned(&parts(), &[("odd.scaffold", &text)]);
                assert!(read.faults.is_empty(), "{text:?}: {:?}", read.faults);
                let b = read.entries.iter().find(|e| e.id == "b").expect("b is read");
                assert!(b.line.is_ok(), "{text:?}: {:?}", b.line);
                let b = line(&read, "b");
                assert_eq!(&*b.parts[0].text, patched, "{text:?}");
                let e = match b.part::<Melee>("Melee") {
                    Some(Err(e)) => e,
                    other => panic!("{text:?}: decoded as {other:?}"),
                };
                assert!(matches!(e.kind, ErrorKind::Refused(Departure::OddSpace)), "{text:?}: {e}");
                let place = line_column(&patched, patched.find(odd).expect("the odd space is kept"));
                assert!(
                    matches!(&e.at, At::Rewritten { by, span, .. }
                        if by.as_str() == "odd.scaffold" && (span.line, span.column) == place),
                    "{text:?}: {e}"
                );
            }
        }
    }
}

#[test]
fn an_odd_space_where_no_part_follows_faults_its_file() {
    // The control: an odd space before a `,`, a closer or the end of an unclosed comment stands before no part, so it
    // is the file's and the file faults at it, as before.
    for tail in ["Foo, \u{85}]", "\u{85}]", "Foo, \u{2029},]", "\u{85} /* c"] {
        let text = format!("[(id: \"a\", parts: [{tail}");
        let text = if tail.ends_with(']') { format!("{text})]") } else { text };
        let read = read_owned(&parts(), &[("odd.scaffold", &text)]);
        let [fault] = read.faults.as_slice() else { panic!("{text:?}: {:?}", read.faults) };
        assert_eq!(fault.id, WHOLE_FILE, "{text:?}");
        let odd = text.find(|c: char| !c.is_ascii()).expect("an odd space is written");
        let (_, column) = line_column(&text, odd);
        let said = format!("line 1, column {column}: OddSpace is outside");
        assert!(fault.what.starts_with(&said), "{text:?}: {}", fault.what);
    }
}

#[test]
fn ten_thousand_parts_each_after_an_odd_space_read_in_linear_time() {
    // The odd space is found by bytes, not by the lexer's error, whose place is counted from the text's
    // start. Counted from the start each time, four times the entries cost sixteen times the time; read by bytes, four.
    // The bound is `LINEAR_BOUND`, a ratio of two times taken side by side, each the best of five,
    // so a slow machine or a paused job does not move it as it moves a wall clock.
    let small = odd_space_read_time(2_500);
    let large = odd_space_read_time(10_000);
    let ratio = linear_ratio(small, large);
    assert!(ratio < LINEAR_BOUND, "2,500 parts took {small:?}, 10,000 took {large:?}: {ratio:.1} times");
}

/// The best of five times `read_owned` took on `n` entries of one 210-byte part each, each part after an odd space;
/// each read is clean and keeps every entry.
fn odd_space_read_time(n: usize) -> std::time::Duration {
    let pad = "x".repeat(200);
    let mut text = String::from("[\n");
    for i in 0..n {
        text.push_str(&format!("(id: \"e{i}\", parts: [\u{2028}Foo(\"{pad}\")]),\n"));
    }
    text.push(']');
    let parts = parts();
    best_of_five_checked(
        || read_owned(&parts, &[("many.scaffold", &text)]),
        |read| {
            assert!(read.faults.is_empty(), "{:?}", read.faults.first());
            assert_eq!(read.entries.len(), n);
        },
    )
}

/// `Wide`, a part of any fields: its fields are unchecked, so an overwrite may write as many as it likes.
fn wide_parts() -> Parts {
    let mut parts = Parts::default();
    parts.add_unchecked("Wide");
    parts
}

/// One file: `a` holds a `Wide` part of `n` fields `f0: 0` to `f{n-1}: 0` (of `g: 0` alone when `appended`, so each
/// field is new to it), and `b`, from `a`, overwrites the `n` fields with `1`, then `tail`.
fn wide_file(n: usize, appended: bool, tail: &str) -> String {
    let base = if appended { "g: 0".to_string() } else { wide_body(n, 0) };
    two_entries("", &format!("Wide({base})"), &format!("Wide({}{tail})", wide_body(n, 1)))
}

/// The best of five times `read` took, each read's check (the closure it returns) run after its clock stops.
fn best_of_five_read_then_check(read: impl FnMut() -> Box<dyn FnOnce()>) -> std::time::Duration {
    best_of_five_checked(read, |check| check())
}

/// The best of five times an overwrite of `n` fields (`wide_file`) took, through `origins_of` (`origins`) or
/// `read_owned`: `b` reads with every field written and, through `origins_of`, an origin for each.
fn many_fields_time(n: usize, appended: bool, origins: bool) -> std::time::Duration {
    let text = wide_file(n, appended, "");
    let parts = wide_parts();
    let last = format!("f{}: 1)", n - 1);
    best_of_five_read_then_check(|| {
        if origins {
            let got = origins_of(&parts, &[("wide.scaffold", &text)], "b");
            Box::new(move || assert_eq!(got.expect("b has origins").fields.len(), n))
        } else {
            let read = read_owned(&parts, &[("wide.scaffold", &text)]);
            let last = last.clone();
            Box::new(move || assert!(line(&read, "b").parts[0].text.ends_with(&last), "b's part is written"))
        }
    })
}

#[test]
fn an_overwrite_of_many_fields_is_applied_in_linear_time() {
    // The apply wrote the part
    // once a field (`write_field` in `flatten::patch`), found each field's earlier origin by `position`, and read each
    // origin's value by a whole walk of its part (`Trail::owned`), so a quadratic cost would be sixteen times the time
    // for four times the fields (in an earlier version, 5,000 and 20,000 fields: 1.9 s and 30.8 s, 16.2 times). Written
    // in one pass, the origins found by a map and each part walked once, four. The bound is `LINEAR_BOUND`, a ratio of
    // two times taken side by side, each the best of five; on both paths, each field in the base part and each new to
    // it, every arm over it named.
    let mut over = Vec::new();
    for (path, origins) in [("read_owned", false), ("origins_of", true)] {
        for (case, appended) in [("each field in the base part", false), ("each field new to it", true)] {
            let small = many_fields_time(2_500, appended, origins);
            let large = many_fields_time(10_000, appended, origins);
            let ratio = linear_ratio(small, large);
            if ratio >= LINEAR_BOUND {
                over.push(format!(
                    "{path}, {case}: 2,500 fields took {small:?}, 10,000 took {large:?}: {ratio:.1} times"
                ));
            }
        }
    }
    assert!(over.is_empty(), "{}", over.join("; "));
}

/// The best of five times an overwrite of `n` fields with `f{n-3}` and then `f{n-7}` written again after them took,
/// through `origins_of` (`origins`) or `read_owned`: `b` is refused at its first repeat in the text's order, `f{n-3}`.
fn repeat_time(n: usize, origins: bool) -> std::time::Duration {
    let text = wide_file(n, false, &format!(", f{}: 2, f{}: 2", n - 3, n - 7));
    let parts = wide_parts();
    let said = format!("b overwrites Wide with no named fields (f{} is written twice)", n - 3);
    best_of_five_read_then_check(|| {
        if origins {
            let got = origins_of(&parts, &[("wide.scaffold", &text)], "b");
            Box::new(move || assert_eq!(got, None, "b is refused"))
        } else {
            let read = read_owned(&parts, &[("wide.scaffold", &text)]);
            let said = said.clone();
            Box::new(move || {
                let b = read.entries.iter().find(|e| e.id == "b").expect("b is read");
                let what = b.line.as_ref().expect_err("b is refused");
                assert!(what.what().starts_with(&said), "{what}");
            })
        }
    })
}

#[test]
fn a_field_written_twice_among_many_is_refused_at_its_first_repeat() {
    // A name written twice is refused at its first repeat in the text's
    // order, as before, found by a set of the names read, not each name against every earlier one, so four times the
    // fields cost four times the time; the bound is `LINEAR_BOUND`, on both paths.
    let mut over = Vec::new();
    for (path, origins) in [("read_owned", false), ("origins_of", true)] {
        let small = repeat_time(2_500, origins);
        let large = repeat_time(10_000, origins);
        let ratio = linear_ratio(small, large);
        if ratio >= LINEAR_BOUND {
            over.push(format!(
                "{path}: 2,500 fields took {small:?}, 10,000 took {large:?}: {ratio:.1} times"
            ));
        }
    }
    assert!(over.is_empty(), "{}", over.join("; "));
}

/// The rows, each a base part and an overwrite with a value whose last token is a lone `/`: pasted into
/// the base part beside a comment the `/` joins it, so in an earlier version the first read clean as `bonus: 5, sides:
/// 3`.
const LONE_SLASHES: [(&str, &str); 5] = [
    ("Melee(bonus: 1/* c */, sides: 6 // x\n)", "Melee(bonus: 5/, sides: 3)"),
    ("Melee(bonus: 1/* c */, sides: 6)", "Melee(bonus: 5/, sides: 3)"),
    ("Melee(bonus: 1/* c */\n, sides: 6)", "Melee(bonus: 5/, sides: 3)"),
    ("Melee(bonus: 1/* c */)", "Melee(sides: 5/, bonus: 3)"),
    ("Melee(bonus: 1, sides: 6)", "Melee(bonus: 5/, sides: 3)"),
];

/// Fewer overwrites compared than this, and the comparison reads too little to stand (`common::short_of`).
const OVERWRITES_FLOOR: usize = 1_100;

/// Fewer rows of `LONE_SLASHES` that reach the byte scanner than this, and its refusal goes unread
/// (`common::short_of`).
const BY_BYTES_FLOOR: usize = 1;

#[test]
fn an_overwrite_value_whose_last_token_is_a_lone_slash_is_refused_at_it() {
    // A value whose last token is a lone `/` (one that begins no comment) is refused when the overwrite is
    // applied, at the `/`, as the lexer refuses a lone `/` (`unexpected`), on both paths. In that version the first row
    // read clean with the `/` gone into the base's comment, the second and fourth were refused as "the text does not
    // close", and the third and fifth kept the `/` for the decode.
    let mut by_bytes = 0;
    for head in ["", HANDED_OVER] {
        for (base, overwrite) in LONE_SLASHES {
            let text = two_entries(head, base, overwrite);
            by_bytes += usize::from(taken(&text, 10_000));
            let what = b_refused(&text);
            let at = text.find(overwrite).expect("written") + overwrite.find('/').expect("a slash");
            let (line, column) = line_column(&text, at);
            let want = format!(
                "b has an overwrite refused at over.scaffold, line {line}, column {column}: unexpected `/`"
            );
            assert!(what.starts_with(&want), "{text:?}: {what}");
        }
    }
    assert_eq!(short_of(by_bytes, BY_BYTES_FLOOR, "rows that reach the byte scanner"), None);
    // The control: a lone `/` before another token of the value is left to the decode, as before.
    for head in ["", HANDED_OVER] {
        let text = two_entries(head, "Melee(bonus: 1/* c */, sides: 6)", "Melee(bonus: 5 / 2, sides: 3)");
        let read = read_owned(&parts(), &[("over.scaffold", &text)]);
        assert_eq!(&*line(&read, "b").parts[0].text, "Melee(bonus: 5 / 2/* c */, sides: 3)", "{text:?}");
    }
}

/// `base` with each field of `overwrite` written by `write_field`, one after another, as `flatten::patch` wrote them in
/// an earlier version, or the message `patch` gives the first refusal.
fn one_write_after_another(base: &str, overwrite: &str) -> Result<String, String> {
    let fields = scofflaw::fields::named_fields(overwrite).expect("the overwrite's fields");
    fields
        .iter()
        .try_fold(base.to_string(), |text, (field, value)| scofflaw::fields::write_field(&text, field, value))
        .map_err(|e| format!("b overwrites Melee: {e}"))
}

#[test]
fn the_one_pass_write_keeps_the_text_of_one_write_after_another() {
    // The one-pass write (`fields::write_fields`) leaves the text that one `write_field` after another
    // leaves on every overwrite `check_overwrite` passes. Each value is the walk's, from its first token to the end of
    // its last, and stands where a value stood, after a `:` and trivia (or in a `, name: value` appended), so it is
    // read as in its overwrite unless its last token runs on into what follows it there. That is only trivia (space, an
    // odd space, a comment), a `,` or a `)`: a word stops at each (`r` and `br` begin a raw string only at `#` or `"`),
    // a string, a char and a bracket are closed, and of the other characters, each a token of its own, only `/` joins
    // one of them (`//`, `/*`), and it is refused. So each class of last token is written before each of those, a
    // comment glued on, both as a value replaced and as one appended, and the two texts compared, or the two messages;
    // the values `check_overwrite` refuses are counted and must be the `/` alone and the empty value.
    let lasts = [
        "",
        "5",
        "x",
        "r",
        "br",
        "b",
        "\u{e9}",
        "x\u{301}",
        "\u{663}",
        "\u{a0}",
        "1.5e3",
        "\"s\"",
        "'c'",
        "b'c'",
        "b\"s\"",
        "r\"s\"",
        "r#\"s\"#",
        "br#\"s\"#",
        "(1)",
        "[1]",
        "{}",
        "x.",
        "x+",
        "x-",
        "x:",
        "x#",
        "x;",
        "x!",
        "x*",
        "x=",
        "x@",
        "x\\",
        "x`",
        "x$",
        "x%",
        "x^",
        "x&",
        "x|",
        "x~",
        "x?",
        "x<",
        "x>",
        "x/",
    ];
    let glues = ["/* c */", "// c\n", "/**/", "", " ", "\u{200E}", "\u{2028}"];
    let (mut compared, mut refused, mut wrong) = (0usize, Vec::new(), Vec::new());
    for head in ["", HANDED_OVER] {
        for last in lasts {
            for glue in glues {
                for (base, overwrite) in [
                    (
                        format!("Melee(bonus: 1{glue}, sides: 6 // x\n)"),
                        format!("Melee(bonus: {last}, sides: 3)"),
                    ),
                    (format!("Melee(bonus: 1{glue})"), format!("Melee(sides: {last}, bonus: 3)")),
                ] {
                    let text = two_entries(head, &base, &overwrite);
                    let read = read_owned(&parts(), &[("over.scaffold", &text)]);
                    let b = read.entries.iter().find(|e| e.id == "b").expect("b is read");
                    let got = match &b.line {
                        Err(what) if what.what().starts_with("b has an overwrite refused at") => {
                            refused.push(last);
                            continue;
                        }
                        Err(what) => Err(what.to_string()),
                        Ok(line) => Ok(line.parts[0].text.to_string()),
                    };
                    compared += 1;
                    let want = one_write_after_another(&base, &overwrite);
                    if got != want {
                        wrong.push(format!(
                            "{base:?} with {overwrite:?}: one pass {got:?}, one by one {want:?}"
                        ));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} texts differ:\n{}", wrong.len(), wrong.join("\n"));
    assert!(refused.iter().all(|last| matches!(*last, "x/" | "")), "refused: {refused:?}");
    assert_eq!(refused.len(), 2 * 2 * glues.len() * 2, "every lone `/` and every empty value refused");
    assert_eq!(short_of(compared, OVERWRITES_FLOOR, "overwrites compared"), None);
    // The witness: on a lone `/` before a glued comment the two writes differ, so the comparison reads a joining value.
    let (base, overwrite) = LONE_SLASHES[0];
    let one_by_one = one_write_after_another(base, overwrite);
    assert_eq!(one_by_one.as_deref(), Ok("Melee(bonus: 5, sides: 3//* c */, sides: 6 // x\n)"));
    assert_ne!(one_by_one.as_deref(), Ok("Melee(bonus: 5//* c */, sides: 3 // x\n)"), "the one pass's text");
}

#[test]
fn an_overwrite_field_with_no_value_is_refused_at_the_token_after_its_colon() {
    // A field whose `:` is followed, past trivia, by a `,` or the close is
    // refused when the overwrite is applied, at that token, with the lexer's `unexpected`, on both paths; the
    // entry's fault names the check's place. Pasted into a base part an empty value let the one-pass write put a
    // comment where one write after another does not.
    for head in ["", HANDED_OVER] {
        for (overwrite, token) in [
            ("Melee(bonus: , sides: 7)", ','),
            ("Melee(bonus: 1, sides: )", ')'),
            ("Melee(bonus: /* c */ , sides: 7)", ','),
            ("Melee(bonus: )", ')'),
        ] {
            let at = overwrite.rfind(token).expect("the token is written");
            overwrite_refused_at(head, overwrite, at, &format!("unexpected `{token}`"));
        }
        // The control: a value after a comment is applied.
        let text = on_its_path(head, &overwritten("", "Melee(bonus: /* c */ 5)"));
        let read = read_agreeing(&text);
        assert_eq!(&*line(&read, "b").parts[0].text, "Melee(bonus: 5, sides: 6)", "{text:?}");
    }
}

#[test]
fn an_overwrite_of_many_colons_is_checked_in_linear_time() {
    // `check_overwrite` called `part_end`, which scans to the text's
    // end, at each colon it did not seek past, so an overwrite of many fields with no comma between, its value ending
    // in an odd space, cost the square of its length: four times the fields took fifteen times the time (278 ms and
    // 4.1 s). Walked once, each value is stepped over by one call, and once a value's end is not found (`a: ,`, no
    // token) the rest is lexed with no further call, so four times the fields cost four times the time. The bound
    // is `LINEAR_BOUND`, a ratio of two times taken side by side, each the best of five.
    //
    // Through a read this holds the construction of an odd space last. The one whose value end is not found (`a: ,`
    // first) is no longer one a read reaches, an empty value being refused at its colon, and the unclosed
    // `/*` never was (an overwrite reaches the check only as `part_end` captured
    // it, and `part_end` is `None` on an unclosed `/*`, so the file faults first); `tests/ends.rs`'s
    // `the_overwrite_check_is_linear_on_both_constructions` calls the check itself on the unclosed `/*`.
    let small = colons_read_time(64);
    let large = colons_read_time(256);
    let ratio = linear_ratio(small, large);
    assert!(
        ratio < LINEAR_BOUND,
        "an odd space last: 64 fields took {small:?}, 256 took {large:?}: {ratio:.1} times"
    );
}

/// The best of five times `read_owned` took on one file whose entry `b` overwrites `a`'s `Melee` with `Melee(`, then
/// `n` fields `a: ` of a 128 KiB word each with no comma between, then an odd space (U+200E) and `)`; each read faults
/// `b` alone.
fn colons_read_time(n: usize) -> std::time::Duration {
    let word = "x".repeat(1 << 17);
    let mut overwrite = String::from("Melee(");
    for _ in 0..n {
        overwrite.push_str("a: ");
        overwrite.push_str(&word);
        overwrite.push(' ');
    }
    overwrite.push_str("\u{200E})");
    let text = overwritten("", &overwrite);
    let parts = parts();
    best_of_five_checked(
        || read_owned(&parts, &[("colons.scaffold", &text)]),
        |read| {
            assert!(read.faults.is_empty(), "{:?}", read.faults.first());
            let b = read.entries.iter().find(|e| e.id == "b").expect("b is read");
            assert!(b.line.is_err(), "b's overwrite is applied clean");
        },
    )
}

/// Each line of a read as its id and its parts' names and text numbers, in file order.
fn text_numbers(files: &[(&str, &str)]) -> Vec<(String, Vec<(String, u32)>)> {
    read(&parts(), files, |flats| {
        assert_eq!(flats.faults, [], "{:?}", flats.faults);
        flats
            .entries
            .iter()
            .map(|entry| {
                let line = entry.line.as_ref().unwrap_or_else(|what| panic!("{} faulted: {what}", entry.id));
                let parts = line.parts.iter().map(|part| (part.name.to_string(), part.text_no)).collect();
                (entry.id.to_string(), parts)
            })
            .collect()
    })
}

#[test]
fn one_text_number_for_one_name_and_text() {
    // The same part name and text in two files, and inherited by a child: one number everywhere.
    let a = r#"[(id: "club", parts: [Melee(bonus: 2)])]"#;
    let b = r#"[(id: "mace", parts: [Melee(bonus: 2)]), (id: "maul", from: "club")]"#;
    let got = text_numbers(&[("a.scaffold", a), ("b.scaffold", b)]);
    let melee: Vec<u32> = got.iter().map(|(_, parts)| parts[0].1).collect();
    assert_eq!(melee, [0, 0, 0], "{got:?}");
    // The control: a different text in a third file gets a number of its own, so the test above can fail.
    let c = r#"[(id: "flail", parts: [Melee(bonus: 3)])]"#;
    let got = text_numbers(&[("a.scaffold", a), ("c.scaffold", c)]);
    assert_eq!(got[1].1, [("Melee".to_string(), 1)], "{got:?}");
}

#[test]
fn the_same_fields_under_two_part_names_are_two_numbers() {
    // A part's name is the identifier its text starts with, so two names never share a text; the nearest case is two
    // names holding the same fields, and each is its own number.
    let a = r#"[(id: "bow", parts: [Melee(bonus: 2), Ranged(bonus: 2)])]"#;
    let got = text_numbers(&[("a.scaffold", a)]);
    assert_eq!(got[0].1, [("Melee".to_string(), 0), ("Ranged".to_string(), 1)], "{got:?}");
}

#[test]
fn numbers_follow_first_appearance() {
    let a = r#"[
        (id: "a", parts: [X(1), Y(1)]),
        (id: "b", parts: [Y(1), Z(1)]),
    ]"#;
    let b = r#"[(id: "c", from: "b", parts: [W(1)]), (id: "d", parts: [Z(1), X(1)])]"#;
    let got = text_numbers(&[("a.scaffold", a), ("b.scaffold", b)]);
    let numbers: Vec<Vec<u32>> = got.iter().map(|(_, parts)| parts.iter().map(|p| p.1).collect()).collect();
    assert_eq!(numbers, [vec![0, 1], vec![1, 2], vec![1, 2, 3], vec![2, 0]], "{got:?}");
}

#[test]
fn a_named_file_numbers_as_a_bare_one() {
    let bare = text_numbers(&[("things.scaffold", THINGS)]);
    let named = text_numbers(&[("things.scaffold", &things_named())]);
    assert_eq!(bare, named);
    // The control: THINGS repeats a text by inheritance, so equal sequences are not two runs of 0, 1, 2, ...
    let all: Vec<u32> = bare.iter().flat_map(|(_, parts)| parts.iter().map(|p| p.1)).collect();
    let distinct: std::collections::BTreeSet<u32> = all.iter().copied().collect();
    assert!(distinct.len() < all.len(), "{bare:?}");
}

const WALK: &str = r#"[
    (id: "orphan", from: "nobody"),
    (id: "loop_a", from: "loop_b"),
    (id: "loop_b", from: "loop_a"),
    (id: "lost", with: ["nothing"]),
    (id: "plain", parts: [Tag(0)]),
    (id: "misuse", with: ["plain"]),
    (id: "tagged", abstract: true, parts: [Tag(1)]),
    (id: "parent", with: ["tagged"], parts: [Tag(2)]),
    (id: "child", from: "parent", with: ["tagged"]),
    (id: "base", abstract: true, parts: [A(1), B(1)]),
    (id: "based", abstract: true, from: "base", parts: [B(2)]),
    (id: "taker", with: ["based"]),
]"#;

/// Each entry of `files` as its id and its line's parts, or its fault.
fn lines_of(files: &[(&str, &str)]) -> Vec<(String, Result<Vec<String>, String>)> {
    read_owned(&parts(), files)
        .entries
        .iter()
        .map(|entry| {
            let line =
                entry.line.as_ref().map(|line| line.parts.iter().map(|p| p.text.to_string()).collect());
            (entry.id.to_string(), line.map_err(|why| why.to_string()))
        })
        .collect()
}

#[test]
fn the_walk_finds_parents_and_mixins_by_id() {
    let got = lines_of(&[("walk.scaffold", WALK)]);
    let want: Vec<(String, Result<Vec<String>, String>)> = [
        ("orphan", Err("no parent nobody")),
        ("loop_a", Err("its parents loop at loop_a")),
        ("loop_b", Err("its parents loop at loop_b")),
        ("lost", Err("lost takes the mixin nothing, which no entry is")),
        ("plain", Ok(vec!["Tag(0)"])),
        ("misuse", Err("misuse takes plain as a mixin, which is not abstract")),
        ("tagged", Ok(vec!["Tag(1)"])),
        ("parent", Ok(vec!["Tag(2)"])),
        // A mixin an ancestor took is not laid on again, so the parent's own Tag(2) stands.
        ("child", Ok(vec!["Tag(2)"])),
        ("base", Ok(vec!["A(1)", "B(1)"])),
        ("based", Ok(vec!["A(1)", "B(2)"])),
        // What the mixin inherited fills the gap (A), what it gives itself is laid on (B).
        ("taker", Ok(vec!["A(1)", "B(2)"])),
    ]
    .into_iter()
    .map(|(id, line)| {
        let line = line.map(|parts| parts.into_iter().map(str::to_string).collect()).map_err(str::to_string);
        (id.to_string(), line)
    })
    .collect();
    assert_eq!(got, want);
}

const PART_NAMES: &str = r#"[
    (id: "base", abstract: true, parts: [A(1), B(1)]),
    (id: "trimmed", abstract: true, from: "base", drop: ["B"], parts: [C(1)]),
    (id: "takes_trimmed", with: ["trimmed"]),
    (id: "melee", abstract: true, parts: [Melee(bonus: 1)]),
    (id: "ranged", abstract: true, parts: [Ranged(bonus: 1)]),
    (id: "both", with: ["melee", "ranged"]),
    (id: "sharpen", abstract: true, overwrites: [Melee(bonus: 2)]),
    (id: "erases", with: ["sharpen"], parts: [Melee(bonus: 0, sides: 6)]),
]"#;

#[test]
fn the_walk_tells_parts_apart_by_name() {
    let read = read_owned(&parts(), &[("stacking.scaffold", STACKING), ("names.scaffold", PART_NAMES)]);
    assert_eq!(read.faults, []);
    let texts = |id: &str| line(&read, id).parts.iter().map(|p| p.text.to_string()).collect::<Vec<_>>();
    // A mixin's own drop leaves its parent's part out of the taker's gap fill.
    assert_eq!(texts("takes_trimmed"), ["A(1)", "C(1)"]);
    // Two parts with a field of one name are two fields: no clash, and Melee's stacking rule leaves Ranged alone.
    assert_eq!(texts("both"), ["Melee(bonus: 1)", "Ranged(bonus: 1)"]);
    assert_eq!(line(&read, "both").clashes, []);
    // A whole part laid over a mixin's pending overwrite of it is a fault.
    let erases = read.entries.iter().find(|e| e.id == "erases").and_then(|e| e.line.as_ref().err());
    assert_eq!(
        erases.map(scofflaw::EntryError::what),
        Some("erases writes Melee, which erases sharpen's overwrite of it")
    );
}

#[test]
fn a_rewritten_text_numbers_as_the_same_text_written() {
    // `honed`'s overwrite makes the text `plain_five` writes as its own: one text, one number, whichever way it came.
    let a = r#"[
        (id: "blade", parts: [Melee(bonus: 0, sides: 6)]),
        (id: "honed", from: "blade", overwrites: [Melee(bonus: 5)]),
        (id: "plain_five", parts: [Melee(bonus: 5, sides: 6)]),
    ]"#;
    let (texts, numbers) = read(&parts(), &[("a.scaffold", a)], |flats| {
        assert_eq!(flats.faults, [], "{:?}", flats.faults);
        let first = |at: usize| flats.entries[at].line.as_ref().map(|line| line.parts[0].clone()).ok();
        let (honed, plain) = (first(1).unwrap(), first(2).unwrap());
        ((honed.text.as_str().to_string(), plain.text.as_str().to_string()), (honed.text_no, plain.text_no))
    });
    assert_eq!(texts.0, texts.1, "the overwrite's text is the written one, or this test proves nothing");
    assert_eq!(numbers.0, numbers.1, "{texts:?}");
}

#[test]
fn a_stacked_text_numbers_as_the_same_text_written() {
    // The knife's two mixins stack Melee.bonus to its cap; `plain_knife` writes the stack's result as its own part.
    let plain = r#"[(id: "plain_knife", parts: [Melee(bonus: 5, sides: 4)])]"#;
    let files = [("stacking.scaffold", STACKING), ("knives.scaffold", KNIVES), ("plain.scaffold", plain)];
    let got = read(&parts(), &files, |flats| {
        assert_eq!(flats.faults, [], "{:?}", flats.faults);
        let melee = |id: &str| {
            let entry = flats.entries.iter().find(|e| e.id == id).unwrap_or_else(|| panic!("no {id}"));
            let line = entry.line.as_ref().unwrap_or_else(|what| panic!("{id}: {what}"));
            let part =
                line.parts.iter().find(|p| p.name == "Melee").unwrap_or_else(|| panic!("{id}: no Melee"));
            (part.text.as_str().to_string(), part.text_no)
        };
        (melee("knife"), melee("plain_knife"))
    });
    assert_eq!(got.0.0, got.1.0, "the stack's text is the written one, or this test proves nothing");
    assert_eq!(got.0.1, got.1.1, "{got:?}");
}

const FAULTED_MIDWAY: &str = r#"[
    (id: "base", parts: [A(1), B(1)]),
    (id: "bad", from: "base", drop: ["Nope"]),
    (id: "after_bad", from: "base", parts: [C(1)]),
    (id: "child_of_bad", from: "bad"),
    (id: "sharp", abstract: true, overwrites: [Melee(bonus: 2)]),
    (id: "edge", from: "sharp"),
    (id: "honed", abstract: true, from: "sharp"),
    (id: "honed_edge", from: "honed", parts: [Tag(1)]),
]"#;

#[test]
fn faults_midway_and_inherited_overwrites_read_as_before() {
    let got = lines_of(&[("faulted.scaffold", FAULTED_MIDWAY)]);
    let want: Vec<(String, Result<Vec<String>, String>)> = [
        ("base", Ok(vec!["A(1)", "B(1)"])),
        ("bad", Err("bad drops Nope, which it does not inherit")),
        // The entry after a fault that came midway through its line starts clean from its own parent.
        ("after_bad", Ok(vec!["A(1)", "B(1)", "C(1)"])),
        // A faulted parent's fault is its child's.
        ("child_of_bad", Err("bad drops Nope, which it does not inherit")),
        ("sharp", Ok(vec![])),
        // A parent's overwrite still pending at the end of a non-abstract entry is a fault, through a chain too.
        ("edge", Err("sharp overwrites Melee, which nothing above it has")),
        ("honed", Ok(vec![])),
        ("honed_edge", Err("sharp overwrites Melee, which nothing above it has")),
    ]
    .into_iter()
    .map(|(id, line)| {
        let line = line.map(|parts| parts.into_iter().map(str::to_string).collect()).map_err(str::to_string);
        (id.to_string(), line)
    })
    .collect();
    assert_eq!(got, want);
}

/// A chain of 60 `from`s, each link one change: a whole part written (new, or replacing one so it moves to the end), an
/// overwrite in place, a mixin taken (one an ancestor took is skipped), a drop or a part replaced, a verb, and an
/// overwrite in place on an entry that is now and then abstract. The mixins carry a pending overwrite, a clash, and a
/// bare line (a mixin with a `from` and a `drop`).
fn deep_chain() -> String {
    let mixins = [
        r#"(id: "m_tag", abstract: true, parts: [T(1)])"#,
        r#"(id: "m_keen", abstract: true, overwrites: [A(v: 100)])"#,
        r#"(id: "m_hone", abstract: true, overwrites: [A(v: 200)])"#,
        r#"(id: "m_base", abstract: true, parts: [B(1), C(1)])"#,
        r#"(id: "m_based", abstract: true, from: "m_base", drop: ["B"], parts: [C(2)])"#,
        r#"(id: "m_uses", abstract: true, uses: [(verb: "swing", do: [Hit(1)])])"#,
    ];
    let takes = [r#"["m_tag"]"#, r#"["m_keen", "m_hone"]"#, r#"["m_based"]"#, r#"["m_uses", "m_tag"]"#];
    let mut entries: Vec<String> = mixins.iter().map(|m| (*m).to_string()).collect();
    entries
        .push(r#"(id: "d0", parts: [A(v: 0), Z(n: 0)], uses: [(verb: "look", do: [See(0)])])"#.to_string());
    for i in 1..60 {
        let (round, from) = (i / 6, format!("d{}", i - 1));
        let body = match i % 6 {
            0 => format!("parts: [P{}({i})]", round % 3),
            1 => format!("overwrites: [A(v: {i})]"),
            2 => format!("with: {}", takes[round % 4]),
            3 if round % 2 == 1 => format!(r#"drop: ["P{}"]"#, round % 3),
            3 => format!("parts: [Z(n: {i})]"),
            4 if round % 2 == 0 => format!(r#"uses: [(verb: "look", do: [See({i})])]"#),
            4 => format!(r#"uses: [(verb: "v{i}", do: [Act({i})])]"#),
            _ => format!("abstract: {}, overwrites: [Z(n: {i})]", round % 3 == 0),
        };
        entries.push(format!(r#"(id: "d{i}", from: "{from}", {body})"#));
    }
    format!("[\n    {},\n]", entries.join(",\n    "))
}

/// Each entry of a read in one line: its parts, its verbs, its clashes and its origins (each part's writer and what it
/// replaced, the dropped, each field set), or its fault.
fn rendered(read: &scofflaw::Read) -> Vec<String> {
    read.entries
        .iter()
        .map(|entry| match &entry.line {
            Err(what) => format!("{}: fault {what}", entry.id),
            Ok(line) => {
                let parts: Vec<String> = line.parts.iter().map(|p| p.text.to_string()).collect();
                let uses: Vec<String> =
                    line.uses.iter().map(|u| format!("{}{:?}", u.verb, u.effects)).collect();
                let clashes: Vec<String> = line.clashes.iter().map(ToString::to_string).collect();
                let origins = line.origins.as_ref().map_or_else(String::new, |o| {
                    let at = |o: &scofflaw::Origin| {
                        format!(
                            "{}<{}{}",
                            o.name,
                            o.by,
                            o.over.as_ref().map_or(String::new(), |w| format!("/{w}"))
                        )
                    };
                    let parts: Vec<String> = o.parts.iter().map(at).collect();
                    let uses: Vec<String> = o.uses.iter().map(at).collect();
                    let dropped: Vec<String> =
                        o.dropped.iter().map(|d| format!("{}<{}", d.name, d.by)).collect();
                    let fields: Vec<String> = o
                        .fields
                        .iter()
                        .map(|f| {
                            let over = f.over.as_ref().map_or(String::new(), |w| format!("/{w}"));
                            format!("{}.{}={}<{}{over}{:?}", f.part, f.field, f.value, f.by, f.stacked)
                        })
                        .collect();
                    format!(
                        " | by {} | uses {} | dropped {} | fields {}",
                        parts.join(" "),
                        uses.join(" "),
                        dropped.join(" "),
                        fields.join(" ")
                    )
                });
                format!(
                    "{}: {} | {} | {}{origins}",
                    entry.id,
                    parts.join(" "),
                    uses.join(" "),
                    clashes.join("; ")
                )
            }
        })
        .collect()
}

#[test]
fn a_deep_chain_reads_as_before() {
    let text = deep_chain();
    let read = read_owned(&parts(), &[("deep.scaffold", &text)]);
    assert_eq!(read.faults, []);
    // Recorded from the read in an earlier version, before a child's flat was its parent's plus its changes.
    let want = [
        "m_tag: T(1) |  | ",
        "m_keen:  |  | ",
        "m_hone:  |  | ",
        "m_base: B(1) C(1) |  | ",
        "m_based: C(2) |  | ",
        "m_uses:  | swing[\"Hit(1)\"] | ",
        "d0: A(v: 0) Z(n: 0) | look[\"See(0)\"] |  | by A<d0 Z<d0 | uses look<d0 | dropped  | fields ",
        "d1: A(v: 1) Z(n: 0) | look[\"See(0)\"] |  | by A<d0 Z<d0 | uses look<d0 | dropped  | fields A.v=1<d1/d0[]",
        "d2: A(v: 1) Z(n: 0) T(1) | look[\"See(0)\"] |  | by A<d0 Z<d0 T<m_tag | uses look<d0 | dropped  | fields A.v=1<d1/d0[]",
        "d3: A(v: 1) T(1) Z(n: 3) | look[\"See(0)\"] |  | by A<d0 T<m_tag Z<d3/d0 | uses look<d0 | dropped  | fields A.v=1<d1/d0[]",
        "d4: A(v: 1) T(1) Z(n: 3) | look[\"See(4)\"] |  | by A<d0 T<m_tag Z<d3/d0 | uses look<d4/d0 | dropped  | fields A.v=1<d1/d0[]",
        "d5: A(v: 1) T(1) Z(n: 5) | look[\"See(4)\"] | ",
        "d6: A(v: 1) T(1) Z(n: 5) P1(6) | look[\"See(4)\"] |  | by A<d0 T<m_tag Z<d3/d0 P1<d6 | uses look<d4/d0 | dropped  | fields A.v=1<d1/d0[] Z.n=5<d5/d3[]",
        "d7: A(v: 7) T(1) Z(n: 5) P1(6) | look[\"See(4)\"] |  | by A<d0 T<m_tag Z<d3/d0 P1<d6 | uses look<d4/d0 | dropped  | fields Z.n=5<d5/d3[] A.v=7<d7/d1[]",
        "d8: A(v: 200) T(1) Z(n: 5) P1(6) | look[\"See(4)\"] | clash: d8 A.v by m_keen, m_hone: 200 | by A<d0 T<m_tag Z<d3/d0 P1<d6 | uses look<d4/d0 | dropped  | fields Z.n=5<d5/d3[] A.v=200<m_hone/m_keen[]",
        "d9: A(v: 200) T(1) Z(n: 5) | look[\"See(4)\"] |  | by A<d0 T<m_tag Z<d3/d0 | uses look<d4/d0 | dropped P1<d9 | fields Z.n=5<d5/d3[] A.v=200<m_hone/m_keen[]",
        "d10: A(v: 200) T(1) Z(n: 5) | look[\"See(4)\"] v10[\"Act(10)\"] |  | by A<d0 T<m_tag Z<d3/d0 | uses look<d4/d0 v10<d10 | dropped P1<d9 | fields Z.n=5<d5/d3[] A.v=200<m_hone/m_keen[]",
        "d11: A(v: 200) T(1) Z(n: 11) | look[\"See(4)\"] v10[\"Act(10)\"] |  | by A<d0 T<m_tag Z<d3/d0 | uses look<d4/d0 v10<d10 | dropped P1<d9 | fields A.v=200<m_hone/m_keen[] Z.n=11<d11/d5[]",
        "d12: A(v: 200) T(1) Z(n: 11) P2(12) | look[\"See(4)\"] v10[\"Act(10)\"] |  | by A<d0 T<m_tag Z<d3/d0 P2<d12 | uses look<d4/d0 v10<d10 | dropped P1<d9 | fields A.v=200<m_hone/m_keen[] Z.n=11<d11/d5[]",
        "d13: A(v: 13) T(1) Z(n: 11) P2(12) | look[\"See(4)\"] v10[\"Act(10)\"] |  | by A<d0 T<m_tag Z<d3/d0 P2<d12 | uses look<d4/d0 v10<d10 | dropped P1<d9 | fields Z.n=11<d11/d5[] A.v=13<d13/m_hone[]",
        "d14: A(v: 13) T(1) Z(n: 11) P2(12) C(2) | look[\"See(4)\"] v10[\"Act(10)\"] |  | by A<d0 T<m_tag Z<d3/d0 P2<d12 C<m_based/m_base | uses look<d4/d0 v10<d10 | dropped P1<d9 | fields Z.n=11<d11/d5[] A.v=13<d13/m_hone[]",
        "d15: A(v: 13) T(1) P2(12) C(2) Z(n: 15) | look[\"See(4)\"] v10[\"Act(10)\"] |  | by A<d0 T<m_tag P2<d12 C<m_based/m_base Z<d15/d3 | uses look<d4/d0 v10<d10 | dropped P1<d9 | fields A.v=13<d13/m_hone[]",
        "d16: A(v: 13) T(1) P2(12) C(2) Z(n: 15) | v10[\"Act(10)\"] look[\"See(16)\"] |  | by A<d0 T<m_tag P2<d12 C<m_based/m_base Z<d15/d3 | uses v10<d10 look<d16/d4 | dropped P1<d9 | fields A.v=13<d13/m_hone[]",
        "d17: A(v: 13) T(1) P2(12) C(2) Z(n: 17) | v10[\"Act(10)\"] look[\"See(16)\"] |  | by A<d0 T<m_tag P2<d12 C<m_based/m_base Z<d15/d3 | uses v10<d10 look<d16/d4 | dropped P1<d9 | fields A.v=13<d13/m_hone[] Z.n=17<d17/d15[]",
        "d18: A(v: 13) T(1) P2(12) C(2) Z(n: 17) P0(18) | v10[\"Act(10)\"] look[\"See(16)\"] |  | by A<d0 T<m_tag P2<d12 C<m_based/m_base Z<d15/d3 P0<d18 | uses v10<d10 look<d16/d4 | dropped P1<d9 | fields A.v=13<d13/m_hone[] Z.n=17<d17/d15[]",
        "d19: A(v: 19) T(1) P2(12) C(2) Z(n: 17) P0(18) | v10[\"Act(10)\"] look[\"See(16)\"] |  | by A<d0 T<m_tag P2<d12 C<m_based/m_base Z<d15/d3 P0<d18 | uses v10<d10 look<d16/d4 | dropped P1<d9 | fields Z.n=17<d17/d15[] A.v=19<d19/d13[]",
        "d20: A(v: 19) T(1) P2(12) C(2) Z(n: 17) P0(18) | v10[\"Act(10)\"] look[\"See(16)\"] swing[\"Hit(1)\"] |  | by A<d0 T<m_tag P2<d12 C<m_based/m_base Z<d15/d3 P0<d18 | uses v10<d10 look<d16/d4 swing<m_uses | dropped P1<d9 | fields Z.n=17<d17/d15[] A.v=19<d19/d13[]",
        "d21: A(v: 19) T(1) P2(12) C(2) Z(n: 17) | v10[\"Act(10)\"] look[\"See(16)\"] swing[\"Hit(1)\"] |  | by A<d0 T<m_tag P2<d12 C<m_based/m_base Z<d15/d3 | uses v10<d10 look<d16/d4 swing<m_uses | dropped P1<d9 P0<d21 | fields Z.n=17<d17/d15[] A.v=19<d19/d13[]",
        "d22: A(v: 19) T(1) P2(12) C(2) Z(n: 17) | v10[\"Act(10)\"] look[\"See(16)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] |  | by A<d0 T<m_tag P2<d12 C<m_based/m_base Z<d15/d3 | uses v10<d10 look<d16/d4 swing<m_uses v22<d22 | dropped P1<d9 P0<d21 | fields Z.n=17<d17/d15[] A.v=19<d19/d13[]",
        "d23: A(v: 19) T(1) P2(12) C(2) Z(n: 23) | v10[\"Act(10)\"] look[\"See(16)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] | ",
        "d24: A(v: 19) T(1) P2(12) C(2) Z(n: 23) P1(24) | v10[\"Act(10)\"] look[\"See(16)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] |  | by A<d0 T<m_tag P2<d12 C<m_based/m_base Z<d15/d3 P1<d24 | uses v10<d10 look<d16/d4 swing<m_uses v22<d22 | dropped P0<d21 | fields A.v=19<d19/d13[] Z.n=23<d23/d17[]",
        "d25: A(v: 25) T(1) P2(12) C(2) Z(n: 23) P1(24) | v10[\"Act(10)\"] look[\"See(16)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] |  | by A<d0 T<m_tag P2<d12 C<m_based/m_base Z<d15/d3 P1<d24 | uses v10<d10 look<d16/d4 swing<m_uses v22<d22 | dropped P0<d21 | fields Z.n=23<d23/d17[] A.v=25<d25/d19[]",
        "d26: A(v: 25) T(1) P2(12) C(2) Z(n: 23) P1(24) | v10[\"Act(10)\"] look[\"See(16)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] |  | by A<d0 T<m_tag P2<d12 C<m_based/m_base Z<d15/d3 P1<d24 | uses v10<d10 look<d16/d4 swing<m_uses v22<d22 | dropped P0<d21 | fields Z.n=23<d23/d17[] A.v=25<d25/d19[]",
        "d27: A(v: 25) T(1) P2(12) C(2) P1(24) Z(n: 27) | v10[\"Act(10)\"] look[\"See(16)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] |  | by A<d0 T<m_tag P2<d12 C<m_based/m_base P1<d24 Z<d27/d15 | uses v10<d10 look<d16/d4 swing<m_uses v22<d22 | dropped P0<d21 | fields A.v=25<d25/d19[]",
        "d28: A(v: 25) T(1) P2(12) C(2) P1(24) Z(n: 27) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] look[\"See(28)\"] |  | by A<d0 T<m_tag P2<d12 C<m_based/m_base P1<d24 Z<d27/d15 | uses v10<d10 swing<m_uses v22<d22 look<d28/d16 | dropped P0<d21 | fields A.v=25<d25/d19[]",
        "d29: A(v: 25) T(1) P2(12) C(2) P1(24) Z(n: 29) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] look[\"See(28)\"] |  | by A<d0 T<m_tag P2<d12 C<m_based/m_base P1<d24 Z<d27/d15 | uses v10<d10 swing<m_uses v22<d22 look<d28/d16 | dropped P0<d21 | fields A.v=25<d25/d19[] Z.n=29<d29/d27[]",
        "d30: A(v: 25) T(1) C(2) P1(24) Z(n: 29) P2(30) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] look[\"See(28)\"] |  | by A<d0 T<m_tag C<m_based/m_base P1<d24 Z<d27/d15 P2<d30/d12 | uses v10<d10 swing<m_uses v22<d22 look<d28/d16 | dropped P0<d21 | fields A.v=25<d25/d19[] Z.n=29<d29/d27[]",
        "d31: A(v: 31) T(1) C(2) P1(24) Z(n: 29) P2(30) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] look[\"See(28)\"] |  | by A<d0 T<m_tag C<m_based/m_base P1<d24 Z<d27/d15 P2<d30/d12 | uses v10<d10 swing<m_uses v22<d22 look<d28/d16 | dropped P0<d21 | fields Z.n=29<d29/d27[] A.v=31<d31/d25[]",
        "d32: A(v: 31) T(1) C(2) P1(24) Z(n: 29) P2(30) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] look[\"See(28)\"] |  | by A<d0 T<m_tag C<m_based/m_base P1<d24 Z<d27/d15 P2<d30/d12 | uses v10<d10 swing<m_uses v22<d22 look<d28/d16 | dropped P0<d21 | fields Z.n=29<d29/d27[] A.v=31<d31/d25[]",
        "d33: A(v: 31) T(1) C(2) P1(24) Z(n: 29) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] look[\"See(28)\"] |  | by A<d0 T<m_tag C<m_based/m_base P1<d24 Z<d27/d15 | uses v10<d10 swing<m_uses v22<d22 look<d28/d16 | dropped P0<d21 P2<d33 | fields Z.n=29<d29/d27[] A.v=31<d31/d25[]",
        "d34: A(v: 31) T(1) C(2) P1(24) Z(n: 29) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] look[\"See(28)\"] v34[\"Act(34)\"] |  | by A<d0 T<m_tag C<m_based/m_base P1<d24 Z<d27/d15 | uses v10<d10 swing<m_uses v22<d22 look<d28/d16 v34<d34 | dropped P0<d21 P2<d33 | fields Z.n=29<d29/d27[] A.v=31<d31/d25[]",
        "d35: A(v: 31) T(1) C(2) P1(24) Z(n: 35) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] look[\"See(28)\"] v34[\"Act(34)\"] |  | by A<d0 T<m_tag C<m_based/m_base P1<d24 Z<d27/d15 | uses v10<d10 swing<m_uses v22<d22 look<d28/d16 v34<d34 | dropped P0<d21 P2<d33 | fields A.v=31<d31/d25[] Z.n=35<d35/d29[]",
        "d36: A(v: 31) T(1) C(2) P1(24) Z(n: 35) P0(36) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] look[\"See(28)\"] v34[\"Act(34)\"] |  | by A<d0 T<m_tag C<m_based/m_base P1<d24 Z<d27/d15 P0<d36 | uses v10<d10 swing<m_uses v22<d22 look<d28/d16 v34<d34 | dropped P2<d33 | fields A.v=31<d31/d25[] Z.n=35<d35/d29[]",
        "d37: A(v: 37) T(1) C(2) P1(24) Z(n: 35) P0(36) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] look[\"See(28)\"] v34[\"Act(34)\"] |  | by A<d0 T<m_tag C<m_based/m_base P1<d24 Z<d27/d15 P0<d36 | uses v10<d10 swing<m_uses v22<d22 look<d28/d16 v34<d34 | dropped P2<d33 | fields Z.n=35<d35/d29[] A.v=37<d37/d31[]",
        "d38: A(v: 37) T(1) C(2) P1(24) Z(n: 35) P0(36) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] look[\"See(28)\"] v34[\"Act(34)\"] |  | by A<d0 T<m_tag C<m_based/m_base P1<d24 Z<d27/d15 P0<d36 | uses v10<d10 swing<m_uses v22<d22 look<d28/d16 v34<d34 | dropped P2<d33 | fields Z.n=35<d35/d29[] A.v=37<d37/d31[]",
        "d39: A(v: 37) T(1) C(2) P1(24) P0(36) Z(n: 39) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] look[\"See(28)\"] v34[\"Act(34)\"] |  | by A<d0 T<m_tag C<m_based/m_base P1<d24 P0<d36 Z<d39/d27 | uses v10<d10 swing<m_uses v22<d22 look<d28/d16 v34<d34 | dropped P2<d33 | fields A.v=37<d37/d31[]",
        "d40: A(v: 37) T(1) C(2) P1(24) P0(36) Z(n: 39) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] look[\"See(40)\"] |  | by A<d0 T<m_tag C<m_based/m_base P1<d24 P0<d36 Z<d39/d27 | uses v10<d10 swing<m_uses v22<d22 v34<d34 look<d40/d28 | dropped P2<d33 | fields A.v=37<d37/d31[]",
        "d41: A(v: 37) T(1) C(2) P1(24) P0(36) Z(n: 41) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] look[\"See(40)\"] | ",
        "d42: A(v: 37) T(1) C(2) P0(36) Z(n: 41) P1(42) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] look[\"See(40)\"] |  | by A<d0 T<m_tag C<m_based/m_base P0<d36 Z<d39/d27 P1<d42/d24 | uses v10<d10 swing<m_uses v22<d22 v34<d34 look<d40/d28 | dropped P2<d33 | fields A.v=37<d37/d31[] Z.n=41<d41/d39[]",
        "d43: A(v: 43) T(1) C(2) P0(36) Z(n: 41) P1(42) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] look[\"See(40)\"] |  | by A<d0 T<m_tag C<m_based/m_base P0<d36 Z<d39/d27 P1<d42/d24 | uses v10<d10 swing<m_uses v22<d22 v34<d34 look<d40/d28 | dropped P2<d33 | fields Z.n=41<d41/d39[] A.v=43<d43/d37[]",
        "d44: A(v: 43) T(1) C(2) P0(36) Z(n: 41) P1(42) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] look[\"See(40)\"] |  | by A<d0 T<m_tag C<m_based/m_base P0<d36 Z<d39/d27 P1<d42/d24 | uses v10<d10 swing<m_uses v22<d22 v34<d34 look<d40/d28 | dropped P2<d33 | fields Z.n=41<d41/d39[] A.v=43<d43/d37[]",
        "d45: A(v: 43) T(1) C(2) P0(36) Z(n: 41) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] look[\"See(40)\"] |  | by A<d0 T<m_tag C<m_based/m_base P0<d36 Z<d39/d27 | uses v10<d10 swing<m_uses v22<d22 v34<d34 look<d40/d28 | dropped P2<d33 P1<d45 | fields Z.n=41<d41/d39[] A.v=43<d43/d37[]",
        "d46: A(v: 43) T(1) C(2) P0(36) Z(n: 41) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] look[\"See(40)\"] v46[\"Act(46)\"] |  | by A<d0 T<m_tag C<m_based/m_base P0<d36 Z<d39/d27 | uses v10<d10 swing<m_uses v22<d22 v34<d34 look<d40/d28 v46<d46 | dropped P2<d33 P1<d45 | fields Z.n=41<d41/d39[] A.v=43<d43/d37[]",
        "d47: A(v: 43) T(1) C(2) P0(36) Z(n: 47) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] look[\"See(40)\"] v46[\"Act(46)\"] |  | by A<d0 T<m_tag C<m_based/m_base P0<d36 Z<d39/d27 | uses v10<d10 swing<m_uses v22<d22 v34<d34 look<d40/d28 v46<d46 | dropped P2<d33 P1<d45 | fields A.v=43<d43/d37[] Z.n=47<d47/d41[]",
        "d48: A(v: 43) T(1) C(2) P0(36) Z(n: 47) P2(48) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] look[\"See(40)\"] v46[\"Act(46)\"] |  | by A<d0 T<m_tag C<m_based/m_base P0<d36 Z<d39/d27 P2<d48 | uses v10<d10 swing<m_uses v22<d22 v34<d34 look<d40/d28 v46<d46 | dropped P1<d45 | fields A.v=43<d43/d37[] Z.n=47<d47/d41[]",
        "d49: A(v: 49) T(1) C(2) P0(36) Z(n: 47) P2(48) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] look[\"See(40)\"] v46[\"Act(46)\"] |  | by A<d0 T<m_tag C<m_based/m_base P0<d36 Z<d39/d27 P2<d48 | uses v10<d10 swing<m_uses v22<d22 v34<d34 look<d40/d28 v46<d46 | dropped P1<d45 | fields Z.n=47<d47/d41[] A.v=49<d49/d43[]",
        "d50: A(v: 49) T(1) C(2) P0(36) Z(n: 47) P2(48) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] look[\"See(40)\"] v46[\"Act(46)\"] |  | by A<d0 T<m_tag C<m_based/m_base P0<d36 Z<d39/d27 P2<d48 | uses v10<d10 swing<m_uses v22<d22 v34<d34 look<d40/d28 v46<d46 | dropped P1<d45 | fields Z.n=47<d47/d41[] A.v=49<d49/d43[]",
        "d51: A(v: 49) T(1) C(2) P0(36) P2(48) Z(n: 51) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] look[\"See(40)\"] v46[\"Act(46)\"] |  | by A<d0 T<m_tag C<m_based/m_base P0<d36 P2<d48 Z<d51/d39 | uses v10<d10 swing<m_uses v22<d22 v34<d34 look<d40/d28 v46<d46 | dropped P1<d45 | fields A.v=49<d49/d43[]",
        "d52: A(v: 49) T(1) C(2) P0(36) P2(48) Z(n: 51) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] v46[\"Act(46)\"] look[\"See(52)\"] |  | by A<d0 T<m_tag C<m_based/m_base P0<d36 P2<d48 Z<d51/d39 | uses v10<d10 swing<m_uses v22<d22 v34<d34 v46<d46 look<d52/d40 | dropped P1<d45 | fields A.v=49<d49/d43[]",
        "d53: A(v: 49) T(1) C(2) P0(36) P2(48) Z(n: 53) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] v46[\"Act(46)\"] look[\"See(52)\"] |  | by A<d0 T<m_tag C<m_based/m_base P0<d36 P2<d48 Z<d51/d39 | uses v10<d10 swing<m_uses v22<d22 v34<d34 v46<d46 look<d52/d40 | dropped P1<d45 | fields A.v=49<d49/d43[] Z.n=53<d53/d51[]",
        "d54: A(v: 49) T(1) C(2) P2(48) Z(n: 53) P0(54) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] v46[\"Act(46)\"] look[\"See(52)\"] |  | by A<d0 T<m_tag C<m_based/m_base P2<d48 Z<d51/d39 P0<d54/d36 | uses v10<d10 swing<m_uses v22<d22 v34<d34 v46<d46 look<d52/d40 | dropped P1<d45 | fields A.v=49<d49/d43[] Z.n=53<d53/d51[]",
        "d55: A(v: 55) T(1) C(2) P2(48) Z(n: 53) P0(54) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] v46[\"Act(46)\"] look[\"See(52)\"] |  | by A<d0 T<m_tag C<m_based/m_base P2<d48 Z<d51/d39 P0<d54/d36 | uses v10<d10 swing<m_uses v22<d22 v34<d34 v46<d46 look<d52/d40 | dropped P1<d45 | fields Z.n=53<d53/d51[] A.v=55<d55/d49[]",
        "d56: A(v: 55) T(1) C(2) P2(48) Z(n: 53) P0(54) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] v46[\"Act(46)\"] look[\"See(52)\"] |  | by A<d0 T<m_tag C<m_based/m_base P2<d48 Z<d51/d39 P0<d54/d36 | uses v10<d10 swing<m_uses v22<d22 v34<d34 v46<d46 look<d52/d40 | dropped P1<d45 | fields Z.n=53<d53/d51[] A.v=55<d55/d49[]",
        "d57: A(v: 55) T(1) C(2) P2(48) Z(n: 53) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] v46[\"Act(46)\"] look[\"See(52)\"] |  | by A<d0 T<m_tag C<m_based/m_base P2<d48 Z<d51/d39 | uses v10<d10 swing<m_uses v22<d22 v34<d34 v46<d46 look<d52/d40 | dropped P1<d45 P0<d57 | fields Z.n=53<d53/d51[] A.v=55<d55/d49[]",
        "d58: A(v: 55) T(1) C(2) P2(48) Z(n: 53) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] v46[\"Act(46)\"] look[\"See(52)\"] v58[\"Act(58)\"] |  | by A<d0 T<m_tag C<m_based/m_base P2<d48 Z<d51/d39 | uses v10<d10 swing<m_uses v22<d22 v34<d34 v46<d46 look<d52/d40 v58<d58 | dropped P1<d45 P0<d57 | fields Z.n=53<d53/d51[] A.v=55<d55/d49[]",
        "d59: A(v: 55) T(1) C(2) P2(48) Z(n: 59) | v10[\"Act(10)\"] swing[\"Hit(1)\"] v22[\"Act(22)\"] v34[\"Act(34)\"] v46[\"Act(46)\"] look[\"See(52)\"] v58[\"Act(58)\"] | ",
    ];
    assert_eq!(rendered(&read), want);
}

const BARE_TAKEN: &str = r#"[
    (id: "tagged", abstract: true, parts: [Tag(1)]),
    (id: "based", abstract: true, with: ["tagged"], parts: [A(1)]),
    (id: "rebased", abstract: true, from: "based", with: ["tagged"], parts: [B(1)]),
    (id: "five", parts: [Tag(5)]),
    (id: "taker", from: "five", with: ["rebased"]),
]"#;

#[test]
fn a_bare_line_starts_from_its_parents_taken() {
    // `rebased`'s bare line skips `tagged`, which its `from` took, so it holds B alone; `taker` fills its gap A from
    // what `rebased` inherited and keeps its parent's Tag(5). A bare line that laid `tagged` again would hold Tag(1),
    // and laying it on `taker` would replace Tag(5).
    let got = lines_of(&[("bare.scaffold", BARE_TAKEN)]);
    let taker = got.iter().find(|(id, _)| id == "taker").map(|(_, line)| line.clone());
    let want: Vec<String> = ["Tag(5)", "A(1)", "B(1)"].into_iter().map(str::to_string).collect();
    assert_eq!(taker, Some(Ok(want)), "{got:?}");
}

/// `head` and `overwrite` read whole as `overwritten` writes them, on the path `head` puts them on, the two paths
/// agreeing: the file holds no fault of its own, `a` reads, and `b` faults with its overwrite refused at byte `at` of
/// `overwrite`, its line and column counted by `line_column`, `said` after them.
fn overwrite_refused_at(head: &str, overwrite: &str, at: usize, said: &str) {
    let text = on_its_path(head, &overwritten("", overwrite));
    let what = b_refused(&text);
    let (line, column) = line_column(&text, text.find(overwrite).expect("the overwrite is written") + at);
    let want = format!("b has an overwrite refused at over.scaffold, line {line}, column {column}: {said}");
    assert!(what.starts_with(&want), "{text:?}: {what}");
}

/// `head` and `overwrite` read whole as `overwritten` writes them, on the path `head` puts them on, the two paths
/// agreeing: `b` reads with `a`'s `Melee` patched to `patched`, and its decode is refused as `kind` at byte `at` of
/// `patched`, placed in the rewritten text.
fn patched_refused_at(head: &str, overwrite: &str, patched: &str, at: usize, kind: &ErrorKind) {
    let text = on_its_path(head, &overwritten("", overwrite));
    let read = read_agreeing(&text);
    let b = read.entries.iter().find(|e| e.id == "b").expect("b is read");
    assert!(b.line.is_ok(), "{text:?}: {:?}", b.line);
    let b = line(&read, "b");
    assert_eq!(&*b.parts[0].text, patched, "{text:?}");
    let e = match b.part::<Melee>("Melee") {
        Some(Err(e)) => e,
        other => panic!("{text:?}: decoded as {other:?}"),
    };
    assert_eq!(&e.kind, kind, "{text:?}: {e}");
    let place = line_column(patched, at);
    assert!(
        matches!(&e.at, At::Rewritten { by, span, .. }
            if by.as_str() == "over.scaffold" && (span.line, span.column) == place),
        "{text:?}: {e}"
    );
}

/// The base `Melee` with its `bonus` patched to `value`.
fn bonus_patched(value: &str) -> String {
    format!("Melee(bonus: {value}, sides: 6)")
}

#[test]
fn a_unicode_space_beside_an_overwrites_value_is_never_applied_clean() {
    // U+00A0 and U+3000 are no space to the lexer, so beside a
    // value they are the value's, handed on with it and refused at the patched part's decode; an odd space between
    // the value's tokens goes with it there, and one after its last token is refused when the overwrite is applied.
    // Each was applied clean in an earlier version, on both paths.
    let (nbsp, ideo) = ("\u{A0}", "\u{3000}");
    let unexpected = |c: &str| ErrorKind::Unexpected(c.to_string());
    let odd = ErrorKind::Refused(Departure::OddSpace);
    // (overwrite, the value the patch writes, the refused character in that value, its kind)
    let at_decode: [(&str, &str, &str, ErrorKind); 9] = [
        ("Melee(bonus: 2\u{200E}\u{A0})", "2\u{200E}\u{A0}", "\u{200E}", odd.clone()),
        ("Melee(bonus: 2\u{200F}\u{3000})", "2\u{200F}\u{3000}", "\u{200F}", odd.clone()),
        ("Melee(bonus:\u{A0}\u{200E}2)", "\u{A0}\u{200E}2", nbsp, unexpected(nbsp)),
        ("Melee(bonus:\u{A0}2)", "\u{A0}2", nbsp, unexpected(nbsp)),
        ("Melee(bonus: 2\u{A0})", "2\u{A0}", nbsp, unexpected(nbsp)),
        ("Melee(bonus: 2\u{3000})", "2\u{3000}", ideo, unexpected(ideo)),
        ("Melee(bonus: 2\u{85}\u{A0})", "2\u{85}\u{A0}", "\u{85}", odd.clone()),
        ("Melee(bonus: 2\u{2028}\u{A0})", "2\u{2028}\u{A0}", "\u{2028}", odd.clone()),
        ("Melee(bonus: 2\u{2029}\u{A0})", "2\u{2029}\u{A0}", "\u{2029}", odd.clone()),
    ];
    for head in ["", HANDED_OVER] {
        for (overwrite, value, refused, kind) in &at_decode {
            let patched = bonus_patched(value);
            let at = patched.find(refused).expect("the refused character is written");
            patched_refused_at(head, overwrite, &patched, at, kind);
        }
        // An odd space after U+00A0 is outside the value: refused when the overwrite is applied, at its place.
        for odd in ['\u{85}', '\u{2028}', '\u{2029}'] {
            let overwrite = format!("Melee(bonus: 2\u{A0}{odd})");
            let at = overwrite.find(odd).expect("the odd space is written");
            overwrite_refused_at(head, &overwrite, at, "OddSpace is outside");
        }
    }
}

#[test]
fn a_space_beside_an_overwrites_value_is_refused_at_one_place() {
    // Each of U+00A0, U+3000 and the seven odd spaces, alone and beside
    // one another, before and after an overwrite's value, on both paths, is never applied clean. The value runs from
    // its first character that is no space to the lexer to the end of its last: an odd space outside that is refused
    // when the overwrite is applied, at the first such; the rest is the value's, refused at its decode. Where each arm
    // asserts: an odd space leading the run before the value is refused by the overwrite's apply, at the offset of the
    // run's start (`"Melee(bonus:".len()`, before the `2`); any other first character is the value's, refused at its
    // decode at `"Melee(bonus: ".len()`, its own first character, still before the `2`; after the value, an odd space
    // is refused at the apply, at the first of the run's trailing odd spaces, and any other first character is refused
    // at its decode at `"Melee(bonus: 2".len()`, the first character past the `2`.
    let mut spaces = vec!['\u{A0}', '\u{3000}'];
    spaces.extend(ODD_SPACES);
    let odd = |c: char| ODD_SPACES.contains(&c);
    let kind = |c: char| {
        if odd(c) { ErrorKind::Refused(Departure::OddSpace) } else { ErrorKind::Unexpected(c.to_string()) }
    };
    for head in ["", HANDED_OVER] {
        for &first in &spaces {
            for second in std::iter::once(None).chain(spaces.iter().copied().map(Some)) {
                let run: String = std::iter::once(first).chain(second).collect();
                // Before the value: the odd spaces leading the run are the lexer's trivia.
                let before = format!("Melee(bonus:{run}2)");
                if odd(first) {
                    overwrite_refused_at(head, &before, "Melee(bonus:".len(), "OddSpace is outside");
                } else {
                    let patched = bonus_patched(&format!("{run}2"));
                    patched_refused_at(head, &before, &patched, "Melee(bonus: ".len(), &kind(first));
                }
                // After it: the odd spaces ending the run are, and the value ends at the last character before them.
                let after = format!("Melee(bonus: 2{run})");
                let kept = run.trim_end_matches(odd);
                if kept.len() < run.len() {
                    let at = "Melee(bonus: 2".len() + kept.len();
                    overwrite_refused_at(head, &after, at, "OddSpace is outside");
                } else {
                    let patched = bonus_patched(&format!("2{run}"));
                    patched_refused_at(head, &after, &patched, "Melee(bonus: 2".len(), &kind(first));
                }
            }
        }
    }
}

#[test]
fn an_overwrite_value_with_a_line_comment_after_it_patches_clean() {
    // A value is handed on from its first token to the end of its last, so
    // a comment after it stays out of the patch, where it commented out the part's `)` or its next field, on both
    // paths.
    for head in ["", HANDED_OVER] {
        for (overwrite, patched, melee) in [
            ("Melee(sides: 8 // eight\n )", "Melee(bonus: 1, sides: 8)", Melee { bonus: 1, sides: 8 }),
            (
                "Melee(bonus: 2 // two\n , sides: 8)",
                "Melee(bonus: 2, sides: 8)",
                Melee { bonus: 2, sides: 8 },
            ),
        ] {
            let text = on_its_path(head, &overwritten("", overwrite));
            let read = read_agreeing(&text);
            let b = read.entries.iter().find(|e| e.id == "b").expect("b is read");
            assert!(b.line.is_ok(), "{text:?}: {:?}", b.line);
            let b = line(&read, "b");
            assert_eq!(&*b.parts[0].text, patched, "{text:?}");
            assert_eq!(b.part::<Melee>("Melee"), Some(Ok(melee)), "{text:?}");
        }
    }
}

#[test]
fn text_after_an_overwrites_close_is_refused_at_its_place() {
    // The token closing an overwrite's outer bracket ends it, and any
    // token after it is refused `Unexpected` at its first character, as the decode refuses a token after a value, on
    // both paths. Only the number was refused in an earlier version, as `BinaryInt`; the rest were dropped.
    for head in ["", HANDED_OVER] {
        for (overwrite, first) in [
            ("Melee(bonus: 2) junk", "j"),
            ("Melee(bonus: 2)(sides: 0b11)", "("),
            ("Melee(bonus: 2): r\"x\"", ":"),
            ("Melee(bonus: 2) 0b11", "0"),
        ] {
            let close = "Melee(bonus: 2)";
            let after = overwrite.strip_prefix(close).expect("the overwrite closes first");
            let at = close.len() + after.find(first).expect("written");
            overwrite_refused_at(head, overwrite, at, &format!("unexpected `{first}`"));
        }
        // The control, on the path of each head: space after the close is trivia for the byte scanner, space and a
        // comment for the handed-over path (a comment hands the file over, so `on_its_path` holds each to its path).
        let trivia = if head.is_empty() { "Melee(bonus: 2)   " } else { "Melee(bonus: 2) /* c */ " };
        let text = on_its_path(head, &overwritten("", trivia));
        let read = read_agreeing(&text);
        assert_eq!(&*line(&read, "b").parts[0].text, "Melee(bonus: 2, sides: 6)", "{text:?}");
    }
}

#[test]
fn an_overwrite_value_with_a_bracket_it_never_closes_is_refused_at_one_place() {
    // The value's `(` takes the overwrite's `)` as its own, so the
    // overwrite's `(` never closes and its text ends at the `]` the file closes the part with. The value, found to end
    // at that `)` by one walk of `ends` (its `last`), is stepped over with the fields inside it, and the lexer refuses
    // the `]` that closes nothing it opened, at its place, on both paths.
    for head in ["", HANDED_OVER] {
        let overwrite = "Melee(bonus: (1, sides: 3)]";
        overwrite_refused_at(head, overwrite, overwrite.len() - 1, "unexpected `]`");
    }
}
