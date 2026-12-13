//! A `Schema`: the fields of a part read from its serde shape, and a stacking rule checked against them.

mod common;

use common::off_side;
use scofflaw::{Parts, field_names, read, read_owned};
use serde::Deserialize;

#[derive(Deserialize)]
#[expect(dead_code, reason = "read for its shape alone")]
struct Melee {
    bonus: i64,
    sides: i64,
}

const RULE: &str = r#"[(part: "Melee", field: "reach", rule: Add(cap: 5))]"#;

#[test]
fn a_struct_gives_its_field_names_in_order() {
    assert_eq!(field_names::<Melee>(), Some(vec!["bonus".to_string(), "sides".to_string()]));
}

#[test]
fn a_rule_on_a_field_the_part_lacks_is_a_fault() {
    let mut parts = Parts::default();
    parts.add::<Melee>("Melee");
    let read = read_owned(&parts, &[("stacking.scaffold", RULE)]);
    let whats: Vec<&str> = read.faults.iter().map(|f| f.what.as_str()).collect();
    assert_eq!(whats, ["the part Melee has no field reach"]);
}

#[test]
fn an_unchecked_part_takes_any_field() {
    let mut parts = Parts::default();
    parts.add_unchecked("Melee");
    let read = read_owned(&parts, &[("stacking.scaffold", RULE)]);
    assert_eq!(read.faults, []);
}

#[test]
fn a_rule_on_a_part_no_schema_knows_is_a_fault() {
    let read = read_owned(&Parts::default(), &[("stacking.scaffold", RULE)]);
    let whats: Vec<&str> = read.faults.iter().map(|f| f.what.as_str()).collect();
    assert_eq!(whats, ["no part is called Melee"]);
}

/// A stacking file is one by its whole name or by the last piece of its path, at `/` or at `\`: each of these
/// is read as rules, so the rule on a part no schema knows faults on it and it holds no entry.
#[test]
fn a_stacking_file_in_a_folder_is_read_as_rules() {
    for name in
        ["stacking.scaffold", "mods/a/stacking.scaffold", r"mods\a\stacking.scaffold", "/stacking.scaffold"]
    {
        let read = read_owned(&Parts::default(), &[(name, RULE)]);
        let faults: Vec<(&str, &str)> =
            read.faults.iter().map(|f| (f.file.as_str(), f.what.as_str())).collect();
        assert_eq!(faults, [(name, "no part is called Melee")], "{name}");
        assert!(read.entries.is_empty(), "{name}: {:?}", read.entries);
    }
}

/// A file whose name only ends in the letters `stacking.scaffold` holds entries
/// and is read as entries. Read as rules, as it was while the name was matched by its end, its entries were never read
/// and the file faulted whole.
#[test]
fn a_name_that_only_ends_in_the_stacking_name_is_a_file_of_entries() {
    let entries = r#"[(id: "x", parts: [Melee(bonus: 1, sides: 2)])]"#;
    let mut parts = Parts::default();
    parts.add::<Melee>("Melee");
    for name in
        ["restacking.scaffold", "mods/a/restacking.scaffold", "my-stacking.scaffold", "xstacking.scaffold"]
    {
        let read = read_owned(&parts, &[(name, entries)]);
        assert_eq!(read.faults, [], "{name}");
        let ids: Vec<(&str, &str)> = read.entries.iter().map(|e| (e.file.as_str(), e.id.as_str())).collect();
        assert_eq!(ids, [(name, "x")], "{name}");
        // The same text under the stacking name is no list of rules, and that file faults whole.
        let read = read_owned(&parts, &[("stacking.scaffold", entries)]);
        assert_eq!(read.faults.len(), 1, "{:?}", read.faults);
        assert!(read.entries.is_empty(), "{:?}", read.entries);
    }
}

/// Rules in a file whose name only ends in the stacking name rule nothing: it is a file of entries, and a
/// rule is no entry, so it faults and the two mixins' values clash unruled.
#[test]
fn rules_in_a_file_that_only_ends_in_the_stacking_name_rule_nothing() {
    assert!(scofflaw::is_stacking_file(scofflaw::STACKING_FILE));
    assert!(!scofflaw::is_stacking_file("restacking.scaffold"));
    assert!(!scofflaw::is_stacking_file("stacking.scaffold/"));
    assert!(!scofflaw::is_stacking_file("stacking.scaffold.bak"));
    assert!(!scofflaw::is_stacking_file(""));
    let read = read_owned(&Parts::default(), &[("restacking.scaffold", RULE)]);
    assert_eq!(read.faults.len(), 1, "{:?}", read.faults);
    assert!(read.faults.iter().all(|f| f.what != "no part is called Melee"), "it was read as rules");
}

/// `m1` and `m2` each write `P(7, a: ...)` with `cs`
/// fields `c0` on, `b` takes both, and the stacking file rules `P.0` by `step` and `P.a` by `Add`.
fn spec_one(cs: usize, step: bool) -> scofflaw::Read {
    let c: String = (0..cs).map(|i| format!(", c{i}: 1")).collect();
    let file = format!(
        "[\n (id: \"m1\", abstract: true, parts: [P(7, a: 2{c})]),\n (id: \"m2\", abstract: true, parts: [P(7, a: \
         3{c})]),\n (id: \"b\", with: [\"m1\", \"m2\"]),\n]\n"
    );
    let rule =
        "(part: \"P\", field: \"0\", rule: Step(ladder: [\"a: 9\", \"7\", \"zz\"], neutral: \"zz\")),\n";
    let rules =
        format!("[\n {}(part: \"P\", field: \"a\", rule: Add(cap: 400)),\n]\n", if step { rule } else { "" });
    let mut parts = Parts::default();
    parts.add_unchecked("P");
    read_owned(&parts, &[("f.scaffold", file.as_str()), ("stacking.scaffold", rules.as_str())])
}

#[test]
fn a_ladder_rung_that_names_a_field_is_refused_and_its_field_reads_unruled() {
    // The rung `a: 9`, written over the tuple's element `0`, would make it a
    // second field named `a`. The rule is refused when the stacking file is read, a fault on that file, held as the
    // read writes it, and `b` reads what it reads with no rule on `P.0`: the same on both
    // sides of `STACK_GROUPS`, each side read from the switch, two `c` fields (four groups, at or under it) and four
    // (six, past it).
    for (cs, past) in [(2, false), (4, true)] {
        assert_eq!(off_side(cs + 2, "STACK_GROUPS", past), None, "{} groups", cs + 2);
        let read = spec_one(cs, true);
        let faults: Vec<(&str, &str, &str)> =
            read.faults.iter().map(|f| (f.file.as_str(), f.id.as_str(), f.what.as_str())).collect();
        let what = r#"the ladder ["a: 9", "7", "zz"] holds a: 9, which is not one word"#;
        assert_eq!(faults, [("stacking.scaffold", "P.0", what)], "{cs} c fields");
        let unruled = spec_one(cs, false);
        assert_eq!(unruled.faults, [], "{cs} c fields");
        assert_eq!(format!("{:?}", read.entries), format!("{:?}", unruled.entries), "{cs} c fields");
        let b =
            read.entries.iter().find(|e| e.id == "b").and_then(|e| e.line.as_ref().ok()).expect("b reads");
        let c: String = (0..cs).map(|i| format!(", c{i}: 1")).collect();
        let texts: Vec<&str> = b.parts.iter().map(|p| &*p.text).collect();
        assert_eq!(texts, [format!("P(7, a: 5{c})")], "{cs} c fields");
    }
}

/// A stacking file of one `Step` rule over `Melee.0`, its ladder `ladder` and its neutral rung `neutral`, read.
fn one_step(ladder: &[&str], neutral: &str) -> scofflaw::Read {
    let quoted: Vec<String> = ladder.iter().map(|rung| format!("{rung:?}")).collect();
    let rules = format!(
        "[(part: \"Melee\", field: \"0\", rule: Step(ladder: [{}], neutral: {neutral:?}))]",
        quoted.join(", ")
    );
    let mut parts = Parts::default();
    parts.add_unchecked("Melee");
    read_owned(&parts, &[("stacking.scaffold", rules.as_str())])
}

#[test]
fn a_ladder_rung_that_is_not_one_word_is_a_fault() {
    // a field's name and value, a comment after a value, an empty rung, a space before or after; each
    // fault held as the read writes it.
    for (rung, what) in [
        ("a: 9", r#"the ladder ["a: 9", "n"] holds a: 9, which is not one word"#),
        ("\"x\" /* c */", r#"the ladder ["\"x\" /* c */", "n"] holds "x" /* c */, which is not one word"#),
        ("", r#"the ladder ["", "n"] holds , which is not one word"#),
        (" x", r#"the ladder [" x", "n"] holds  x, which is not one word"#),
        ("x ", r#"the ladder ["x ", "n"] holds x , which is not one word"#),
    ] {
        let read = one_step(&[rung, "n"], "n");
        let whats: Vec<&str> = read.faults.iter().map(|f| f.what.as_str()).collect();
        assert_eq!(whats, [what], "rung {rung:?}");
    }
}

#[test]
fn a_ladder_rung_the_decoder_does_not_read_as_one_value_is_a_fault() {
    // 2026-12-01: a word is a plain word or text the
    // decoder reads as exactly one complete value with no trivia around it, so a `:` with no name, a bracket closed by
    // another, an empty char, a comment's close with no open, a `#`, two words and a raw string (a departure the
    // decoder refuses) are not; each fault held as the read writes it.
    for (rung, what) in [
        (": 9", r#"the ladder [": 9", "n"] holds : 9, which is not one word"#),
        ("(]", r#"the ladder ["(]", "n"] holds (], which is not one word"#),
        ("''", r#"the ladder ["''", "n"] holds '', which is not one word"#),
        ("x */ y", r#"the ladder ["x */ y", "n"] holds x */ y, which is not one word"#),
        ("#", r##"the ladder ["#", "n"] holds #, which is not one word"##),
        ("x y", r#"the ladder ["x y", "n"] holds x y, which is not one word"#),
        ("r#\"q\"#", r##"the ladder ["r#\"q\"#", "n"] holds r#"q"#, which is not one word"##),
    ] {
        let read = one_step(&[rung, "n"], "n");
        let whats: Vec<&str> = read.faults.iter().map(|f| f.what.as_str()).collect();
        assert_eq!(whats, [what], "rung {rung:?}");
    }
}

#[test]
fn the_ladders_of_words_are_kept() {
    // The corpus's ladders, its stacking file read whole, and `-` and `0`, plain words, beside a word, a quoted string,
    // a char and a bracketed value, each one complete value to the decoder with no trivia around it.
    let mut parts = Parts::default();
    parts.add_unchecked("Melee");
    parts.add_unchecked("Grade");
    let corpus = include_str!("../corpus/file/file_stacking_both_rules/stacking.scaffold");
    assert_eq!(read_owned(&parts, &[("stacking.scaffold", corpus)]).faults, []);
    for ladder in [
        &["low", "mid", "high"][..],
        &["low", "mid"],
        &["a", "b"],
        &["-", "n"],
        &["0", "n"],
        &["\"lo\"", "\"mid\"", "'x'", "[1, 2]", "Some(3)", "(1, 2)"],
    ] {
        assert_eq!(one_step(ladder, ladder[1]).faults, [], "{ladder:?}");
    }
}

#[test]
fn a_ladder_without_its_neutral_rung_or_with_a_rung_twice_is_refused_so_before_its_words_are_asked() {
    // the word check comes after the neutral and the twice checks, so a ladder all three refuse is faulted
    // by the first that does.
    let read = one_step(&["a: 9", "b"], "c");
    let whats: Vec<&str> = read.faults.iter().map(|f| f.what.as_str()).collect();
    assert_eq!(whats, [r#"the neutral rung c is not on the ladder ["a: 9", "b"]"#]);
    let read = one_step(&["a: 9", "a: 9"], "a: 9");
    let whats: Vec<&str> = read.faults.iter().map(|f| f.what.as_str()).collect();
    assert_eq!(whats, [r#"the ladder ["a: 9", "a: 9"] holds a: 9 twice"#]);
}

/// `m0` writes `P` with the fields `m0` gives and `m1` writes
/// `P(hi, lo)`, `b` takes both, and the stacking file rules `P.0` and `P.f0` by a ladder `lo, mid, c, hi`. `P.0` stacks
/// to `mid` for the part `b` keeps, `P(hi, lo)`; `P.f0` is no field of it, and writing it meets that part's `mid`
/// first.
fn hand_one(m0: &str) -> Vec<(String, String)> {
    let file = format!(
        "[\n (id: \"m0\", abstract: true, parts: [{m0}]),\n (id: \"m1\", abstract: true, parts: [P(hi, lo)]),\n (id: \
         \"b\", with: [\"m0\", \"m1\"]),\n]\n"
    );
    let ladder = r#"ladder: ["lo", "mid", "c", "hi"]"#;
    let rules = format!(
        "[\n (part: \"P\", field: \"0\", rule: Step({ladder}, neutral: \"c\")),\n (part: \"P\", field: \"f0\", rule: \
         Step({ladder}, neutral: \"hi\")),\n]\n"
    );
    vec![("f.scaffold".to_string(), file), ("stacking.scaffold".to_string(), rules)]
}

#[test]
fn a_stack_fault_names_the_text_the_fields_before_it_left_on_both_sides_of_the_stack_groups() {
    // The big side held `P.0`'s `mid` for one write of the part and wrote `P.f0`, a field the walk does not take, on
    // the text as the stack began, so it named `hi`; the small side wrote `P.0` first and named `mid`, as the earlier
    // version does on both. Six groups (`m0`'s five fields and `P.1`), past `STACK_GROUPS`, and three, at it, each side
    // read from the switch, through both paths.
    let what = "b stacks P.f0: mid has no colon: a tuple form";
    let mut parts = Parts::default();
    parts.add_unchecked("P");
    for (m0, groups, past) in
        [("P(lo, f0: mid, f1: lo, f2: lo, f3: lo)", 6, true), ("P(lo, f0: mid)", 3, false)]
    {
        assert_eq!(off_side(groups, "STACK_GROUPS", past), None, "{groups} groups");
        let files = hand_one(m0);
        let files: Vec<(&str, &str)> = files.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
        let owned = read_owned(&parts, &files);
        let fault = owned.entries.iter().find(|e| e.id == "b").and_then(|e| e.line.as_ref().err());
        assert_eq!(fault.map(scofflaw::EntryError::what), Some(what), "{groups} groups through read_owned");
        let lent = read(&parts, &files, |flats| {
            flats
                .entries
                .iter()
                .find(|e| e.id == "b")
                .and_then(|e| e.line.as_ref().err().map(ToString::to_string))
        });
        assert_eq!(lent.as_deref(), Some(what), "{groups} groups through read");
    }
}

/// What each entry of `file` comes to read by `parts`: its id and its error, or `"ok"`, in the file's order.
fn outcomes(parts: &Parts, file: &str) -> Vec<(String, String)> {
    let read = read_owned(parts, &[("f.scaffold", file)]);
    assert_eq!(read.faults, []);
    read.entries
        .iter()
        .map(|e| {
            let said = e.line.as_ref().map_or_else(|what| what.what().to_string(), |_| "ok".to_string());
            (e.id.to_string(), said)
        })
        .collect()
}

fn melee_parts() -> Parts {
    let mut parts = Parts::default();
    parts.add::<Melee>("Melee");
    parts
}

#[test]
fn an_overwrite_of_a_field_the_part_lacks_is_the_entrys_error() {
    // A misspelt field in an overwrite was appended to the part and stepped over by serde: the overwrite did nothing
    // and nothing said so. With the part's fields known, it is the entry's error, naming the near field, and so is
    // what inherits from it.
    let file = r#"[
        (id: "blade", abstract: true, parts: [Melee(bonus: 0, sides: 6)]),
        (id: "sword", from: "blade", overwrites: [Melee(side: 8)]),
        (id: "long sword", from: "sword"),
        (id: "axe", from: "blade", overwrites: [Melee(reach: 2)]),
        (id: "spear", from: "blade", overwrites: [Melee(sides: 8)]),
    ]"#;
    let near = "sword overwrites Melee's side, but the part Melee has no field side (did you mean sides?)";
    let far = "axe overwrites Melee's reach, but the part Melee has no field reach";
    let said = outcomes(&melee_parts(), file);
    let said: Vec<(&str, &str)> = said.iter().map(|(id, what)| (id.as_str(), what.as_str())).collect();
    assert_eq!(said, [("blade", "ok"), ("sword", near), ("long sword", near), ("axe", far), ("spear", "ok")]);
}

#[test]
fn a_part_written_with_a_field_its_type_lacks_is_the_entrys_error() {
    let file = r#"[
        (id: "club", parts: [Melee(bonus: 1, sids: 4)]),
        (id: "mace", parts: [Melee(bonus: 1, sides: 4)]),
    ]"#;
    let said = outcomes(&melee_parts(), file);
    let what =
        "club writes Melee with the field sids, but the part Melee has no field sids (did you mean sides?)";
    assert_eq!(said, [("club".into(), what.into()), ("mace".into(), "ok".into())]);
}

#[test]
fn a_part_whose_fields_are_unchecked_takes_any_field() {
    let mut parts = Parts::default();
    parts.add_unchecked("Melee");
    let file = r#"[
        (id: "blade", abstract: true, parts: [Melee(bonus: 0, sides: 6, edge: 1)]),
        (id: "sword", from: "blade", overwrites: [Melee(reach: 2)]),
    ]"#;
    assert_eq!(outcomes(&parts, file), [("blade".into(), "ok".into()), ("sword".into(), "ok".into())]);
}

#[test]
fn a_field_is_known_by_its_serde_name_or_alias() {
    #[derive(Deserialize)]
    #[expect(dead_code, reason = "read for its shape alone")]
    struct Weight {
        #[serde(alias = "g")]
        grams: u32,
        #[serde(rename = "kilos")]
        kg: u32,
    }
    let mut parts = Parts::default();
    parts.add::<Weight>("Weight");
    let file = r#"[
        (id: "a", parts: [Weight(g: 1, kilos: 2)]),
        (id: "b", parts: [Weight(grams: 1, kg: 2)]),
    ]"#;
    let what = "b writes Weight with the field kg, but the part Weight has no field kg";
    assert_eq!(outcomes(&parts, file), [("a".into(), "ok".into()), ("b".into(), what.into())]);
}

#[test]
fn a_tuple_part_is_left_to_its_decode() {
    #[derive(Deserialize)]
    #[expect(dead_code, reason = "read for its shape alone")]
    struct Wings(u32);
    let mut parts = Parts::default();
    parts.add::<Wings>("Wings");
    let file = r#"[(id: "bird", parts: [Wings(2)])]"#;
    assert_eq!(outcomes(&parts, file), [("bird".into(), "ok".into())]);
}

#[test]
fn a_part_no_schema_knows_reads_as_text_unless_the_schema_is_strict() {
    let file = r#"[
        (id: "blade", abstract: true, parts: [Melee(bonus: 0, sides: 6)]),
        (id: "sword", from: "blade", parts: [Meele(bonus: 1, sides: 8)]),
        (id: "axe", from: "blade", overwrites: [Wings(sides: 8)]),
        (id: "spear", from: "blade", overwrites: [Melee(sides: 8)]),
    ]"#;
    let open = outcomes(&melee_parts(), file);
    // Not strict: the misspelt part is a part of its own name, and an overwrite of a part the line lacks is refused
    // as before.
    assert_eq!(open[1], ("sword".into(), "ok".into()));
    assert_eq!(open[2], ("axe".into(), "axe overwrites Wings, which nothing above it has".into()));
    let mut parts = melee_parts();
    parts.set_strict(true);
    let said = outcomes(&parts, file);
    let said: Vec<(&str, &str)> = said.iter().map(|(id, what)| (id.as_str(), what.as_str())).collect();
    assert_eq!(
        said,
        [
            ("blade", "ok"),
            ("sword", "sword writes the part Meele, but no part is called Meele (did you mean Melee?)"),
            // A part no schema knows cannot be above an entry in a strict read, so the flatten's error is told.
            ("axe", "axe overwrites Wings, which nothing above it has"),
            ("spear", "ok"),
        ]
    );
}

#[test]
fn a_schema_written_before_the_checks_is_not_strict() {
    // A `Schema` that names only `knows` and `fields` still compiles and reads a part it does not know as text.
    struct Only;
    impl scofflaw::Schema for Only {
        fn knows(&self, name: &str) -> bool {
            name == "Melee"
        }
        fn fields(&self, _: &str) -> Option<&[String]> {
            None
        }
    }
    let file = r#"[(id: "x", parts: [Anything(1)])]"#;
    assert_eq!(outcomes_by(&Only, file), [("x".into(), "ok".into())]);
}

fn outcomes_by(schema: &dyn scofflaw::Schema, file: &str) -> Vec<(String, String)> {
    let read = read_owned(schema, &[("f.scaffold", file)]);
    read.entries
        .iter()
        .map(|e| (e.id.to_string(), e.line.as_ref().map_or_else(|w| w.what().to_string(), |_| "ok".into())))
        .collect()
}

#[test]
fn the_fast_read_tells_the_same_errors() {
    let file = r#"[(id: "club", parts: [Melee(bonus: 1, sids: 4)])]"#;
    let parts = melee_parts();
    let fast: Vec<String> = read(&parts, &[("f.scaffold", file)], |flats| {
        flats
            .entries
            .iter()
            .map(|e| e.line.as_ref().err().map(ToString::to_string).unwrap_or_default())
            .collect()
    });
    let owned: Vec<String> = outcomes(&parts, file).into_iter().map(|(_, what)| what).collect();
    assert_eq!(fast, owned);
}

#[test]
fn an_error_the_flatten_finds_is_told_first() {
    // An overwrite of a part the line lacks, with a field that part's type lacks too: the flatten's error, in the
    // words it had before the checks.
    let file = r#"[(id: "a", overwrites: [Melee(reach: 2)])]"#;
    assert_eq!(
        outcomes(&melee_parts(), file),
        [("a".into(), "a overwrites Melee, which nothing above it has".into())]
    );
}
