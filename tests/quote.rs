//! Control characters and bidirectional overrides in input never reach a fault, a clash or an entry's error text
//! unescaped. One case a site that builds such text, each fed an ESC and a U+202E where that site quotes input.

mod common;

use common::{WHOLE_FILE, short_of};

use scofflaw::{Limits, Parts, Read, read_owned};

const ESC: char = '\u{1b}';
const RLO: char = '\u{202e}';

fn bad(c: char) -> bool {
    c.is_control() || c == RLO
}

/// Every string a read hands out that quotes input: faults, clashes and the `Err` text of an entry's line.
fn strings(read: &Read) -> Vec<String> {
    let mut out = Vec::new();
    for f in &read.faults {
        out.extend([f.file.clone(), f.id.clone(), f.what.clone(), f.to_string()]);
    }
    for entry in &read.entries {
        match &entry.line {
            Err(what) => out.push(what.to_string()),
            Ok(line) => {
                for c in &line.clashes {
                    out.extend([
                        c.id.clone(),
                        c.part.clone(),
                        c.field.clone(),
                        c.result.clone(),
                        c.to_string(),
                    ]);
                    out.extend(c.mixins.iter().cloned());
                    out.extend(c.then.iter().cloned());
                }
            }
        }
    }
    out
}

/// Fewer faults and clashes than this from a case, and the input did not arrive (`common::short_of`).
const STRINGS_FLOOR: usize = 1;

/// No string holds a bad character, and some string holds the escaped form, which proves the input arrived.
fn assert_quoted(read: &Read, expect_escape: &str) {
    let all = strings(read);
    assert_eq!(short_of(all.len(), STRINGS_FLOOR, "faults and clashes of the case"), None);
    for text in &all {
        assert!(!text.chars().any(bad), "unescaped: {text:?}");
    }
    assert!(all.iter().any(|s| s.contains(expect_escape)), "no string holds {expect_escape}: {all:?}");
}

fn parts() -> Parts {
    let mut parts = Parts::default();
    parts.add_unchecked("Melee");
    parts
}

#[test]
fn the_inputs_hold_what_the_cases_claim() {
    // The positive control of every case below: the characters are really in the text fed.
    assert!(bad(ESC) && bad(RLO));
}

#[test]
fn the_size_fault_quotes_the_file_name() {
    let mut parts = parts();
    let mut limits = Limits::default();
    limits.file_bytes = 1;
    parts.set_limits(limits);
    let name = format!("a{ESC}{RLO}.scaffold");
    let read = read_owned(&parts, &[(name.as_str(), "[(id: \"a\")]")]);
    assert_quoted(&read, "\\u{1b}");
    assert_quoted(&read, "\\u{202e}");
}

#[test]
fn the_entries_fault_quotes_the_file_name() {
    let mut parts = parts();
    let mut limits = Limits::default();
    limits.entries = 0;
    parts.set_limits(limits);
    let name = format!("a{ESC}{RLO}.scaffold");
    let read = read_owned(&parts, &[(name.as_str(), "[(id: \"a\")]")]);
    assert_quoted(&read, "\\u{1b}");
}

#[test]
fn the_parse_fault_quotes_the_file_name_and_the_decoders_text() {
    let name = format!("a{ESC}{RLO}.scaffold");
    let text = format!("[(id: \"a\", nope{ESC}{RLO}: 1)]");
    let read = read_owned(&parts(), &[(name.as_str(), text.as_str())]);
    assert_quoted(&read, "\\u{1b}");
    assert!(read.faults.iter().any(|f| f.id == WHOLE_FILE));
}

#[test]
fn the_second_entry_fault_quotes_both_file_names_and_the_id() {
    let first = format!("first{ESC}.scaffold");
    let second = format!("second{RLO}.scaffold");
    let text = format!("[(id: \"x{ESC}{RLO}\")]");
    let read = read_owned(&parts(), &[(first.as_str(), text.as_str()), (second.as_str(), text.as_str())]);
    assert_eq!(read.faults.len(), 1, "{:?}", read.faults);
    assert_quoted(&read, "\\u{1b}");
    assert_quoted(&read, "\\u{202e}");
}

#[test]
fn the_stacking_faults_quote_their_file_part_field_and_text() {
    let file = format!("{ESC}{RLO}/stacking.scaffold");
    // A rule for a part no schema knows, a field the part lacks, and a ladder that is wrong, each by ESC names.
    let mut known = Parts::default();
    known.add::<Fielded>("Fielded");
    known.add_unchecked("Melee");
    let rules = format!(
        "[(part: \"P{ESC}\", field: \"f{RLO}\", rule: Add(cap: 1)), \
         (part: \"Fielded\", field: \"g{ESC}\", rule: Add(cap: 1)), \
         (part: \"Melee\", field: \"0\", rule: Step(ladder: [\"a{ESC}\"], neutral: \"b{RLO}\")), \
         (part: \"Melee\", field: \"1\", rule: Step(ladder: [\"a{ESC}\", \"a{ESC}\"], neutral: \"a{ESC}\"))]"
    );
    let read = read_owned(&known, &[(file.as_str(), rules.as_str())]);
    assert_eq!(read.faults.len(), 4, "{:?}", read.faults);
    assert_quoted(&read, "\\u{1b}");
    assert_quoted(&read, "\\u{202e}");
    let broken = format!("{ESC}/stacking.scaffold");
    let read = read_owned(&known, &[(broken.as_str(), format!("[(part: {ESC}").as_str())]);
    assert_quoted(&read, "\\u{1b}");
}

#[derive(serde::Deserialize)]
#[expect(dead_code, reason = "read for its shape alone")]
struct Fielded {
    f: i64,
}

#[test]
fn an_entry_s_error_text_quotes_ids() {
    let text = format!(
        "[(id: \"a{ESC}\", from: \"gone{RLO}\"), (id: \"b\", with: [\"no{ESC}\"]), (id: \"c{RLO}\", drop: [\"d{ESC}\"])]"
    );
    let read = read_owned(&parts(), &[("a.scaffold", text.as_str())]);
    assert!(read.entries.iter().all(|e| e.line.is_err()), "{:?}", read.entries);
    assert_quoted(&read, "\\u{1b}");
    assert_quoted(&read, "\\u{202e}");
}

#[test]
fn a_clash_quotes_its_id_mixins_and_values() {
    let text = format!(
        "[(id: \"m1{ESC}\", abstract: true, parts: [Melee(bonus: \"x{ESC}\")]), \
          (id: \"m2{RLO}\", abstract: true, parts: [Melee(bonus: \"y{RLO}\")]), \
          (id: \"e{ESC}{RLO}\", with: [\"m1{ESC}\", \"m2{RLO}\"], overwrites: [Melee(bonus: \"z{ESC}\")])]"
    );
    let read = read_owned(&parts(), &[("a.scaffold", text.as_str())]);
    let clashes: Vec<_> =
        read.entries.iter().filter_map(|e| e.line.as_ref().ok()).flat_map(|l| l.clashes.iter()).collect();
    assert_eq!(clashes.len(), 1, "{:?}", read.entries);
    assert!(clashes.iter().any(|c| c.then.is_some()), "the entry's own overwrite is recorded: {clashes:?}");
    assert_quoted(&read, "\\u{1b}");
    assert_quoted(&read, "\\u{202e}");
}

/// `quote` is the library's own escaping, public for a caller that builds a fault of its own from what a read hands out.
#[test]
fn quote_is_public_and_escapes_what_a_read_escapes() {
    let raw = format!("a{ESC}b{RLO}c");
    let quoted = scofflaw::quote(&raw);
    assert!(!quoted.chars().any(bad), "{quoted:?}");
    assert_eq!(quoted, "a\\u{1b}b\\u{202e}c");
    assert!(matches!(scofflaw::quote("plain"), std::borrow::Cow::Borrowed("plain")));
}
