//! What each reason a read faults for says, word for word: one test a reason, each reading the case's files under
//! the schema that makes it, by `read_owned` and by `read`, and holding the whole list of faults and of entry errors.
//! A reason's words carry the ids and file names it names, so those are pinned with it.

use scofflaw::fields::FieldError;
use scofflaw::{
    At, EntryError, EntryList, Error, ErrorKind, Fault, FaultKind, Limits, Parts, Span, StackWhy, Whose,
    Word, read, read_owned,
};
use serde::Deserialize;

#[derive(Deserialize)]
#[expect(dead_code, reason = "read for its shape alone")]
struct Melee {
    bonus: i64,
    sides: i64,
}

#[derive(Deserialize)]
#[expect(dead_code, reason = "read for its shape alone")]
struct Weight {
    grams: i64,
}

/// The four schemas a case may be read under: none, a strict one, small depth and size limits, and a small file size
/// and entry count.
#[derive(Clone, Copy)]
enum Schema {
    Plain,
    Strict,
    Tight,
    Cap,
}

impl Schema {
    fn parts(self) -> Parts {
        let mut parts = Parts::default();
        match self {
            Schema::Plain => {}
            Schema::Strict => {
                parts.add::<Melee>("Melee");
                parts.add::<Weight>("Weight");
                for name in ["Name", "Light", "Size", "Terrain", "A", "B", "C", "D", "E", "F"] {
                    parts.add_unchecked(name);
                }
                parts.set_strict(true);
            }
            Schema::Tight => {
                parts.add_unchecked("Melee");
                parts.add_unchecked("Size");
                let mut limits = Limits::default();
                limits.from_depth = 2;
                limits.mixins = 2;
                limits.mixin_depth = 2;
                limits.line_mixins = 3;
                limits.line_parts = 4;
                limits.read_parts = 30;
                parts.set_limits(limits);
            }
            Schema::Cap => {
                let mut limits = Limits::default();
                limits.file_bytes = 400;
                limits.entries = 6;
                parts.set_limits(limits);
            }
        }
        parts
    }
}

/// A fault as (file, id, what) and an entry error as (id, text), in the order the read gives them.
type Faults = Vec<(String, String, String)>;
type Errors = Vec<(String, String)>;

/// A name as the kinds hold it.
fn word(name: &str) -> Word {
    Word::from(name)
}

/// The names of a ladder as a rule holds it.
fn ladder(rungs: &[&str]) -> Vec<Word> {
    rungs.iter().map(|rung| word(rung)).collect()
}

/// A decode error as a read holds it in a kind: its kind, its place and the text near it. `Error` cannot be written as
/// a literal outside the crate, so it is made as serde makes one and its three public fields set.
fn decode_error(kind: ErrorKind, at: At, near: &str) -> Box<Error> {
    let mut error = <Error as serde::de::Error>::custom("");
    error.kind = kind;
    error.at = at;
    error.near = near.to_string();
    Box::new(error)
}

/// Where an error stands in a part's file: the file, the line and the column.
fn in_file(file: &str, line: u32, column: u32) -> At {
    At::File { file: word(file), line, column }
}

/// One case: the files, read under the schema, and exactly what the read must give. `faults` are (file, id, what) and
/// `errors` are (id, text), and each list of kinds is the kind of each fault or entry error, in the order the read
/// gives them.
struct Case<'a> {
    schema: Schema,
    files: &'a [(&'a str, &'a str)],
    faults: &'a [(&'a str, &'a str, &'a str)],
    errors: &'a [(&'a str, &'a str)],
    fault_kinds: &'a [FaultKind],
    error_kinds: &'a [FaultKind],
}

/// Holds what one read gave (`label` names the read in a failure) to exactly the case's faults, entry errors and kinds
/// of both, and each fault's `is_whole_file` to its id.
#[track_caller]
fn hold(label: &str, case: &Case, faults: &[Fault], errors: &[(String, &EntryError)]) {
    let want_faults: Faults =
        case.faults.iter().map(|(f, i, w)| (f.to_string(), i.to_string(), w.to_string())).collect();
    let want_errors: Errors = case.errors.iter().map(|(i, t)| (i.to_string(), t.to_string())).collect();
    let got_faults: Faults = faults.iter().map(|f| (f.file.clone(), f.id.clone(), f.what.clone())).collect();
    let got_errors: Errors = errors.iter().map(|(id, why)| (id.clone(), why.to_string())).collect();
    assert_eq!(got_faults, want_faults, "{label}, faults");
    assert_eq!(got_errors, want_errors, "{label}, entry errors");
    let got_kinds: Vec<FaultKind> = faults.iter().map(|f| f.kind.clone()).collect();
    assert_eq!(got_kinds, case.fault_kinds, "{label}, fault kinds");
    let got_kinds: Vec<FaultKind> = errors.iter().map(|(_, why)| why.kind().clone()).collect();
    assert_eq!(got_kinds, case.error_kinds, "{label}, entry error kinds");
    for fault in faults {
        assert_eq!(fault.is_whole_file(), fault.id == "the whole file", "{label}, is_whole_file of {fault}");
    }
}

/// Reads the case's files under its schema by both reads and holds each to exactly the case.
#[track_caller]
fn pin(case: Case) {
    let parts = case.schema.parts();
    let owned = read_owned(&parts, case.files);
    let errors: Vec<_> = owned
        .entries
        .iter()
        .filter_map(|e| e.line.as_ref().err().map(|why| (e.id.to_string(), why)))
        .collect();
    hold("read_owned", &case, &owned.faults, &errors);
    read(&parts, case.files, |flats| {
        let errors: Vec<_> = flats
            .entries
            .iter()
            .filter_map(|e| e.line.as_ref().err().map(|why| (e.id.to_string(), why)))
            .collect();
        hold("read", &case, &flats.faults, &errors);
    });
}

/// NoParent.
#[test]
fn a_child_of_a_parent_nobody_is_has_no_parent() {
    pin(Case {
        schema: Schema::Plain,
        files: &[("a.scaffold", r#"[(id: "ghost", from: "nobody")]"#)],
        faults: &[],
        errors: &[("ghost", "no parent nobody")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::NoParent { parent: word("nobody") }],
    });
    pin(Case {
        schema: Schema::Plain,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "ghost", abstract: true, from: "nobody"), "#,
                r#"(id: "child", from: "ghost"), "#,
                r#"(id: "taker", with: ["ghost"])]"#
            ),
        )],
        faults: &[],
        errors: &[
            ("ghost", "no parent nobody"),
            ("child", "no parent nobody"),
            ("taker", "no parent nobody"),
        ],
        fault_kinds: &[],
        error_kinds: &[
            FaultKind::NoParent { parent: word("nobody") },
            FaultKind::NoParent { parent: word("nobody") },
            FaultKind::NoParent { parent: word("nobody") },
        ],
    });
}

/// ParentsLoop.
#[test]
fn parents_that_loop_are_named_at_the_entry_the_walk_met_twice() {
    pin(Case {
        schema: Schema::Plain,
        files: &[("a.scaffold", concat!(r#"[(id: "a", from: "b"), "#, r#"(id: "b", from: "a")]"#))],
        faults: &[],
        errors: &[("a", "its parents loop at a"), ("b", "its parents loop at b")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::ParentsLoop { at: word("a") }, FaultKind::ParentsLoop { at: word("b") }],
    });
}

/// MixinsLoop.
#[test]
fn parents_and_mixins_that_loop_are_named_at_the_entry_met_twice() {
    pin(Case {
        schema: Schema::Plain,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "m1", abstract: true, with: ["m2"]), "#,
                r#"(id: "m2", abstract: true, with: ["m1"]), "#,
                r#"(id: "x", with: ["m1"])]"#
            ),
        )],
        faults: &[],
        errors: &[
            ("m1", "its parents and mixins loop at m1"),
            ("m2", "its parents and mixins loop at m1"),
            ("x", "its parents and mixins loop at m1"),
        ],
        fault_kinds: &[],
        error_kinds: &[
            FaultKind::MixinsLoop { at: word("m1") },
            FaultKind::MixinsLoop { at: word("m1") },
            FaultKind::MixinsLoop { at: word("m1") },
        ],
    });
}

/// FromDepth.
#[test]
fn a_chain_of_parents_past_the_limit_names_the_entry_and_the_limit() {
    pin(Case {
        schema: Schema::Tight,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "a", parts: [A]), "#,
                r#"(id: "b", from: "a"), "#,
                r#"(id: "c", from: "b"), "#,
                r#"(id: "d", from: "c"), "#,
                r#"(id: "e", from: "d")]"#
            ),
        )],
        faults: &[],
        errors: &[
            ("d", "d has a chain of parents deeper than the limit of 2 (Limits::from_depth)"),
            ("e", "e has a chain of parents deeper than the limit of 2 (Limits::from_depth)"),
        ],
        fault_kinds: &[],
        error_kinds: &[
            FaultKind::FromDepth { entry: word("d"), limit: 2 },
            FaultKind::FromDepth { entry: word("e"), limit: 2 },
        ],
    });
}

/// Mixins.
#[test]
fn more_mixins_than_the_limit_names_the_entry_the_count_and_the_limit() {
    pin(Case {
        schema: Schema::Tight,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "m1", abstract: true, parts: [A]), "#,
                r#"(id: "m2", abstract: true, parts: [B]), "#,
                r#"(id: "m3", abstract: true, parts: [C]), "#,
                r#"(id: "x", with: ["m1", "m2", "m3"])]"#
            ),
        )],
        faults: &[],
        errors: &[("x", "x takes 3 mixins, over the limit of 2 (Limits::mixins)")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::Mixins { entry: word("x"), count: 3, limit: 2 }],
    });
}

/// MixinDepth.
#[test]
fn mixins_nested_past_the_limit_name_the_entry_that_took_them() {
    pin(Case {
        schema: Schema::Tight,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "m4", abstract: true, parts: [D]), "#,
                r#"(id: "m3", abstract: true, with: ["m4"]), "#,
                r#"(id: "m2", abstract: true, with: ["m3"]), "#,
                r#"(id: "m1", abstract: true, with: ["m2"]), "#,
                r#"(id: "x", with: ["m1"])]"#
            ),
        )],
        faults: &[],
        errors: &[
            ("m1", "m1 takes mixins nested deeper than the limit of 2 (Limits::mixin_depth)"),
            ("x", "m1 takes mixins nested deeper than the limit of 2 (Limits::mixin_depth)"),
        ],
        fault_kinds: &[],
        error_kinds: &[
            FaultKind::MixinDepth { entry: word("m1"), limit: 2 },
            FaultKind::MixinDepth { entry: word("m1"), limit: 2 },
        ],
    });
}

/// LineMixins.
#[test]
fn more_distinct_mixins_than_the_limit_name_the_entry_and_the_limit() {
    pin(Case {
        schema: Schema::Tight,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "c", abstract: true, parts: [C]), "#,
                r#"(id: "d", abstract: true, parts: [D]), "#,
                r#"(id: "e", abstract: true, parts: [E]), "#,
                r#"(id: "f", abstract: true, parts: [F]), "#,
                r#"(id: "a", abstract: true, with: ["c", "d"]), "#,
                r#"(id: "b", abstract: true, with: ["e", "f"]), "#,
                r#"(id: "x", with: ["a", "b"])]"#
            ),
        )],
        faults: &[],
        errors: &[("x", "x takes more distinct mixins than the limit of 3 (Limits::line_mixins)")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::LineMixins { entry: word("x"), limit: 3 }],
    });
}

/// LineParts.
#[test]
fn a_line_of_more_parts_than_the_limit_names_the_entry_and_the_limit() {
    pin(Case {
        schema: Schema::Tight,
        files: &[("a.scaffold", r#"[(id: "x", parts: [A, B, C, D, E])]"#)],
        faults: &[],
        errors: &[("x", "x has a line of more parts than the limit of 4 (Limits::line_parts)")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::LineParts { entry: word("x"), limit: 4 }],
    });
}

/// ReadParts.
#[test]
fn entries_past_the_reads_part_limit_name_themselves_and_the_limit() {
    pin(Case {
        schema: Schema::Tight,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "e0", parts: [A, B, C, D]), "#,
                r#"(id: "e1", parts: [A, B, C, D]), "#,
                r#"(id: "e2", parts: [A, B, C, D]), "#,
                r#"(id: "e3", parts: [A, B, C, D]), "#,
                r#"(id: "e4", parts: [A, B, C, D]), "#,
                r#"(id: "e5", parts: [A, B, C, D]), "#,
                r#"(id: "e6", parts: [A, B, C, D]), "#,
                r#"(id: "e7", parts: [A, B, C, D]), "#,
                r#"(id: "e8", parts: [A, B, C, D])]"#
            ),
        )],
        faults: &[],
        errors: &[
            ("e7", "e7 is past the read's limit of 30 parts (Limits::read_parts)"),
            ("e8", "e8 is past the read's limit of 30 parts (Limits::read_parts)"),
        ],
        fault_kinds: &[],
        error_kinds: &[
            FaultKind::ReadParts { entry: word("e7"), limit: 30 },
            FaultKind::ReadParts { entry: word("e8"), limit: 30 },
        ],
    });
}

/// NoMixin.
#[test]
fn a_mixin_no_entry_is_names_the_taker_and_the_mixin() {
    pin(Case {
        schema: Schema::Plain,
        files: &[("a.scaffold", r#"[(id: "x", with: ["nothing"])]"#)],
        faults: &[],
        errors: &[("x", "x takes the mixin nothing, which no entry is")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::NoMixin { entry: word("x"), mixin: word("nothing") }],
    });
}

/// MixinNotAbstract.
#[test]
fn a_mixin_that_is_not_abstract_names_the_taker_and_the_mixin() {
    pin(Case {
        schema: Schema::Plain,
        files: &[("a.scaffold", concat!(r#"[(id: "m", parts: [A]), "#, r#"(id: "x", with: ["m"])]"#))],
        faults: &[],
        errors: &[("x", "x takes m as a mixin, which is not abstract")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::MixinNotAbstract { entry: word("x"), mixin: word("m") }],
    });
}

/// DropsUninherited.
#[test]
fn a_drop_of_a_part_not_inherited_names_the_entry_and_the_part() {
    pin(Case {
        schema: Schema::Plain,
        files: &[("a.scaffold", r#"[(id: "x", parts: [A], drop: ["Foo"])]"#)],
        faults: &[],
        errors: &[("x", "x drops Foo, which it does not inherit")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::DropsUninherited { entry: word("x"), part: word("Foo") }],
    });
}

/// PartNoName.
#[test]
fn a_part_with_no_name_gives_its_text() {
    pin(Case {
        schema: Schema::Plain,
        files: &[("a.scaffold", r#"[(id: "x", parts: [(a: 1)])]"#)],
        faults: &[],
        errors: &[("x", "x has a part with no name: (a: 1)")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::PartNoName { entry: word("x"), text: "(a: 1)".to_string() }],
    });
    pin(Case {
        schema: Schema::Plain,
        files: &[("a.scaffold", r#"[(id: "x", parts: [5])]"#)],
        faults: &[],
        errors: &[("x", "x has a part with no name: 5")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::PartNoName { entry: word("x"), text: "5".to_string() }],
    });
}

/// PartTwice.
#[test]
fn a_part_written_twice_names_the_entry_and_the_part() {
    pin(Case {
        schema: Schema::Plain,
        files: &[("a.scaffold", r#"[(id: "x", parts: [Name("a"), Name("b")])]"#)],
        faults: &[],
        errors: &[("x", "x writes the part Name twice")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::PartTwice { entry: word("x"), part: word("Name") }],
    });
}

/// VerbTwice.
#[test]
fn a_verb_used_twice_names_the_entry_and_the_verb() {
    pin(Case {
        schema: Schema::Plain,
        files: &[("a.scaffold", r#"[(id: "x", uses: [(verb: "d", do: [A]), (verb: "d", do: [B])])]"#)],
        faults: &[],
        errors: &[("x", "x uses the verb d twice")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::VerbTwice { entry: word("x"), verb: word("d") }],
    });
}

/// OverwriteRefused.
#[test]
fn an_overwrite_the_scan_refuses_names_the_file_and_the_place() {
    pin(Case {
        schema: Schema::Plain,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "s", parts: [Melee(bonus: 0, sides: 6)]), "#,
                r#"(id: "x", from: "s", overwrites: [Melee(bonus: , sides: 2)])]"#
            ),
        )],
        faults: &[],
        errors: &[(
            "x",
            "x has an overwrite refused at a.scaffold, line 1, column 96: unexpected `,`, near `, sides: 2)`",
        )],
        fault_kinds: &[],
        error_kinds: &[FaultKind::OverwriteRefused {
            entry: word("x"),
            error: decode_error(
                ErrorKind::Unexpected(",".to_string()),
                in_file("a.scaffold", 1, 96),
                ", sides: 2)",
            ),
        }],
    });
    pin(Case {
        schema: Schema::Plain,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "s", parts: [Melee(bonus: 0, sides: 6)]), "#,
                r#"(id: "x", from: "s", overwrites: [Melee(bonus: 1 /)])]"#
            ),
        )],
        faults: &[],
        errors: &[(
            "x",
            "x has an overwrite refused at a.scaffold, line 1, column 98: unexpected `/`, near `/)`",
        )],
        fault_kinds: &[],
        error_kinds: &[FaultKind::OverwriteRefused {
            entry: word("x"),
            error: decode_error(ErrorKind::Unexpected("/".to_string()), in_file("a.scaffold", 1, 98), "/)"),
        }],
    });
}

/// OverwriteNoName.
#[test]
fn an_overwrite_with_no_name_gives_its_text() {
    pin(Case {
        schema: Schema::Plain,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "s", parts: [Melee(bonus: 0, sides: 6)]), "#,
                r#"(id: "x", from: "s", overwrites: [(bonus: 2)])]"#
            ),
        )],
        faults: &[],
        errors: &[("x", "x has an overwrite with no name: (bonus: 2)")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::OverwriteNoName { entry: word("x"), text: "(bonus: 2)".to_string() }],
    });
}

/// OverwriteTwice.
#[test]
fn a_part_overwritten_twice_names_the_entry_and_the_part() {
    pin(Case {
        schema: Schema::Plain,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "s", parts: [Melee(bonus: 0, sides: 6)]), "#,
                r#"(id: "x", from: "s", overwrites: [Melee(bonus: 1), Melee(sides: 2)])]"#
            ),
        )],
        faults: &[],
        errors: &[("x", "x overwrites Melee twice")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::OverwriteTwice { entry: word("x"), part: word("Melee") }],
    });
}

/// OverwriteUnnamed.
#[test]
fn an_overwrite_with_no_named_fields_gives_the_field_error() {
    pin(Case {
        schema: Schema::Plain,
        files: &[(
            "a.scaffold",
            concat!(r#"[(id: "s", parts: [Light(4)]), "#, r#"(id: "x", from: "s", overwrites: [Light(6)])]"#),
        )],
        faults: &[],
        errors: &[(
            "x",
            "x overwrites Light with no named fields (a field with no name): a whole part is written in parts",
        )],
        fault_kinds: &[],
        error_kinds: &[FaultKind::OverwriteUnnamed {
            entry: word("x"),
            part: word("Light"),
            error: FieldError::Unnamed,
        }],
    });
}

/// OverwriteUnmet.
#[test]
fn an_overwrite_nothing_above_has_names_the_entry_and_the_part() {
    pin(Case {
        schema: Schema::Plain,
        files: &[("a.scaffold", r#"[(id: "rock", parts: [Name("rock")], overwrites: [Melee(bonus: 2)])]"#)],
        faults: &[],
        errors: &[("rock", "rock overwrites Melee, which nothing above it has")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::OverwriteUnmet { entry: word("rock"), part: word("Melee") }],
    });
}

/// OverwriteApply.
#[test]
fn an_overwrite_that_will_not_apply_gives_the_field_error() {
    pin(Case {
        schema: Schema::Plain,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "s", parts: [Terrain]), "#,
                r#"(id: "x", from: "s", overwrites: [Terrain(a: 1)])]"#
            ),
        )],
        faults: &[],
        errors: &[("x", "x overwrites Terrain: the part has no fields")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::OverwriteApply {
            entry: word("x"),
            part: word("Terrain"),
            error: FieldError::NoFields,
        }],
    });
    pin(Case {
        schema: Schema::Plain,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "s", parts: [Light(4)]), "#,
                r#"(id: "x", from: "s", overwrites: [Light(glow: 6)])]"#
            ),
        )],
        faults: &[],
        errors: &[("x", "x overwrites Light: a field with no name")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::OverwriteApply {
            entry: word("x"),
            part: word("Light"),
            error: FieldError::Unnamed,
        }],
    });
}

/// ErasesOverwrite.
#[test]
fn a_part_that_erases_an_overwrite_names_the_mixin_whose_it_was() {
    pin(Case {
        schema: Schema::Plain,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "sharp", abstract: true, overwrites: [Melee(bonus: 2)]), "#,
                r#"(id: "x", with: ["sharp"], parts: [Melee(bonus: 0, sides: 6)])]"#
            ),
        )],
        faults: &[],
        errors: &[("x", "x writes Melee, which erases sharp's overwrite of it")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::ErasesOverwrite {
            entry: word("x"),
            part: word("Melee"),
            overwrite_by: word("sharp"),
        }],
    });
}

/// `FaultKind::Stack` with `StackWhy::NotWhole`.
#[test]
fn a_stacked_value_that_is_no_whole_number_names_who_gave_it() {
    pin(Case {
        schema: Schema::Strict,
        files: &[
            (
                "a.scaffold",
                concat!(
                    r#"[(id: "keen", abstract: true, parts: [Melee(bonus: "a", sides: 4)]), "#,
                    r#"(id: "honed", abstract: true, parts: [Melee(bonus: 2, sides: 4)]), "#,
                    r#"(id: "knife", with: ["keen", "honed"])]"#
                ),
            ),
            ("stacking.scaffold", r#"[(part: "Melee", field: "bonus", rule: Add(cap: 6))]"#),
        ],
        faults: &[],
        errors: &[("knife", "knife stacks Melee.bonus: keen gives \"a\", which is no whole number")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::Stack {
            entry: word("knife"),
            part: word("Melee"),
            field: Some(word("bonus")),
            why: StackWhy::NotWhole { whose: Whose::Mixin(word("keen")), value: word("\"a\"") },
        }],
    });
    pin(Case {
        schema: Schema::Strict,
        files: &[
            (
                "a.scaffold",
                concat!(
                    r#"[(id: "base", parts: [Melee(bonus: "q", sides: 4)]), "#,
                    r#"(id: "keen", abstract: true, parts: [Melee(bonus: 3, sides: 4)]), "#,
                    r#"(id: "honed", abstract: true, parts: [Melee(bonus: 2, sides: 4)]), "#,
                    r#"(id: "knife", from: "base", with: ["keen", "honed"])]"#
                ),
            ),
            ("stacking.scaffold", r#"[(part: "Melee", field: "bonus", rule: Add(cap: 6))]"#),
        ],
        faults: &[],
        errors: &[(
            "knife",
            "knife stacks Melee.bonus: the inherited value gives \"q\", which is no whole number",
        )],
        fault_kinds: &[],
        error_kinds: &[FaultKind::Stack {
            entry: word("knife"),
            part: word("Melee"),
            field: Some(word("bonus")),
            why: StackWhy::NotWhole { whose: Whose::Inherited, value: word("\"q\"") },
        }],
    });
}

/// `FaultKind::Stack` with `StackWhy::SumPasses`.
#[test]
fn a_stacked_sum_past_the_largest_whole_number_is_refused() {
    pin(Case {
        schema: Schema::Strict,
        files: &[
            (
                "a.scaffold",
                concat!(
                    r#"[(id: "keen", abstract: true, parts: [Melee(bonus: 9223372036854775807, sides: 4)]), "#,
                    r#"(id: "honed", abstract: true, parts: [Melee(bonus: 9223372036854775807, sides: 4)]), "#,
                    r#"(id: "knife", with: ["keen", "honed"])]"#
                ),
            ),
            ("stacking.scaffold", r#"[(part: "Melee", field: "bonus", rule: Add(cap: 6))]"#),
        ],
        faults: &[],
        errors: &[("knife", "knife stacks Melee.bonus: the sum passes the largest whole number")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::Stack {
            entry: word("knife"),
            part: word("Melee"),
            field: Some(word("bonus")),
            why: StackWhy::SumPasses,
        }],
    });
}

/// `FaultKind::Stack` with `StackWhy::OffLadder`.
#[test]
fn a_stacked_rung_off_the_ladder_names_who_gave_it_and_the_ladder() {
    pin(Case {
        schema: Schema::Strict,
        files: &[
            (
                "a.scaffold",
                concat!(
                    r#"[(id: "base", parts: [Size(mid)]), "#,
                    r#"(id: "big", abstract: true, parts: [Size(huge)]), "#,
                    r#"(id: "small", abstract: true, parts: [Size(small)]), "#,
                    r#"(id: "x", from: "base", with: ["big", "small"])]"#
                ),
            ),
            (
                "stacking.scaffold",
                r#"[(part: "Size", field: "0", rule: Step(ladder: ["small", "mid", "large"], neutral: "mid"))]"#,
            ),
        ],
        faults: &[],
        errors: &[(
            "x",
            "x stacks Size.0: big gives huge, which the ladder [\"small\", \"mid\", \"large\"] does not hold",
        )],
        fault_kinds: &[],
        error_kinds: &[FaultKind::Stack {
            entry: word("x"),
            part: word("Size"),
            field: Some(word("0")),
            why: StackWhy::OffLadder {
                whose: Whose::Mixin(word("big")),
                word: word("huge"),
                ladder: ladder(&["small", "mid", "large"]),
            },
        }],
    });
}

/// `FaultKind::Stack` with `StackWhy::Field`.
#[test]
fn a_stacked_part_the_walk_refuses_gives_the_field_error() {
    pin(Case {
        schema: Schema::Tight,
        files: &[
            (
                "a.scaffold",
                concat!(
                    r#"[(id: "m1", abstract: true, parts: [Melee(bonus: 1), Q()]), "#,
                    r#"(id: "m2", abstract: true, parts: [Melee, Q()]), "#,
                    r#"(id: "b", with: ["m1", "m2"])]"#
                ),
            ),
            ("stacking.scaffold", r#"[(part: "Melee", field: "bonus", rule: Add(cap: 400))]"#),
        ],
        faults: &[],
        errors: &[("b", "b stacks Melee.bonus: the part has no fields")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::Stack {
            entry: word("b"),
            part: word("Melee"),
            field: Some(word("bonus")),
            why: StackWhy::Field(FieldError::NoFields),
        }],
    });
    pin(Case {
        schema: Schema::Tight,
        files: &[
            (
                "a.scaffold",
                concat!(
                    r#"[(id: "m1", abstract: true, parts: [Melee(bonus: 1), "#,
                    r#"Q(x0: 1, x1: 1, x2: 1, x3: 1, x4: 1, x5: 1, x6: 1, x7: 1)]), "#,
                    r#"(id: "m2", abstract: true, parts: [Melee, "#,
                    r#"Q(x0: 1, x1: 1, x2: 1, x3: 1, x4: 1, x5: 1, x6: 1, x7: 1)]), "#,
                    r#"(id: "b", with: ["m1", "m2"])]"#
                ),
            ),
            ("stacking.scaffold", r#"[(part: "Melee", field: "bonus", rule: Add(cap: 400))]"#),
        ],
        faults: &[],
        errors: &[("b", "b stacks Melee.bonus: the part has no fields")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::Stack {
            entry: word("b"),
            part: word("Melee"),
            field: Some(word("bonus")),
            why: StackWhy::Field(FieldError::NoFields),
        }],
    });
}

/// UnknownPart.
#[test]
fn a_part_no_schema_part_is_called_names_the_part_and_its_near_match() {
    pin(Case {
        schema: Schema::Strict,
        files: &[("a.scaffold", r#"[(id: "x", parts: [Meele(bonus: 1, sides: 4)])]"#)],
        faults: &[],
        errors: &[("x", "x writes the part Meele, but no part is called Meele (did you mean Melee?)")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::UnknownPart {
            entry: word("x"),
            part: word("Meele"),
            list: EntryList::Parts,
            near: Some(word("Melee")),
        }],
    });
}

/// UnknownField.
#[test]
fn a_field_the_part_lacks_names_the_field_and_its_near_match() {
    pin(Case {
        schema: Schema::Strict,
        files: &[("a.scaffold", r#"[(id: "x", parts: [Melee(bonus: 1, sids: 4)])]"#)],
        faults: &[],
        errors: &[(
            "x",
            "x writes Melee with the field sids, but the part Melee has no field sids (did you mean sides?)",
        )],
        fault_kinds: &[],
        error_kinds: &[FaultKind::UnknownField {
            entry: word("x"),
            part: word("Melee"),
            field: word("sids"),
            list: EntryList::Parts,
            near: Some(word("sides")),
        }],
    });
    pin(Case {
        schema: Schema::Strict,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "s", parts: [Melee(bonus: 0, sides: 6)]), "#,
                r#"(id: "x", from: "s", overwrites: [Melee(side: 8)])]"#
            ),
        )],
        faults: &[],
        errors: &[(
            "x",
            "x overwrites Melee's side, but the part Melee has no field side (did you mean sides?)",
        )],
        fault_kinds: &[],
        error_kinds: &[FaultKind::UnknownField {
            entry: word("x"),
            part: word("Melee"),
            field: word("side"),
            list: EntryList::Overwrites,
            near: Some(word("sides")),
        }],
    });
}

/// UnknownPart, its other forms: an overwrite (a mixin's, which faults no unmet overwrite of its own), and a name with
/// no near match, written and overwritten. A taker of the mixin carries the mixin's words.
#[test]
fn a_part_no_schema_part_is_called_is_told_overwritten_and_with_no_near_match() {
    let mixin = |name: &str| {
        format!(
            concat!(
                r#"[(id: "m", abstract: true, overwrites: [{name}(bonus: 1)]), "#,
                r#"(id: "s", parts: [Melee(bonus: 0, sides: 6)]), "#,
                r#"(id: "x", from: "s", with: ["m"])]"#
            ),
            name = name
        )
    };
    let near = "m overwrites Meele, but no part is called Meele (did you mean Melee?)";
    pin(Case {
        schema: Schema::Strict,
        files: &[("a.scaffold", &mixin("Meele"))],
        faults: &[],
        errors: &[("m", near), ("x", near)],
        fault_kinds: &[],
        error_kinds: &[
            FaultKind::UnknownPart {
                entry: word("m"),
                part: word("Meele"),
                list: EntryList::Overwrites,
                near: Some(word("Melee")),
            },
            FaultKind::UnknownPart {
                entry: word("m"),
                part: word("Meele"),
                list: EntryList::Overwrites,
                near: Some(word("Melee")),
            },
        ],
    });
    let far = "m overwrites Qwxyzv, but no part is called Qwxyzv";
    pin(Case {
        schema: Schema::Strict,
        files: &[("a.scaffold", &mixin("Qwxyzv"))],
        faults: &[],
        errors: &[("m", far), ("x", far)],
        fault_kinds: &[],
        error_kinds: &[
            FaultKind::UnknownPart {
                entry: word("m"),
                part: word("Qwxyzv"),
                list: EntryList::Overwrites,
                near: None,
            },
            FaultKind::UnknownPart {
                entry: word("m"),
                part: word("Qwxyzv"),
                list: EntryList::Overwrites,
                near: None,
            },
        ],
    });
    pin(Case {
        schema: Schema::Strict,
        files: &[("a.scaffold", r#"[(id: "x", parts: [Qwxyzv(bonus: 1)])]"#)],
        faults: &[],
        errors: &[("x", "x writes the part Qwxyzv, but no part is called Qwxyzv")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::UnknownPart {
            entry: word("x"),
            part: word("Qwxyzv"),
            list: EntryList::Parts,
            near: None,
        }],
    });
}

/// UnknownField, with no near match, written and overwritten.
#[test]
fn a_field_the_part_lacks_with_no_near_match_names_the_field_alone() {
    pin(Case {
        schema: Schema::Strict,
        files: &[("a.scaffold", r#"[(id: "x", parts: [Melee(bonus: 1, qwxyzv: 4)])]"#)],
        faults: &[],
        errors: &[("x", "x writes Melee with the field qwxyzv, but the part Melee has no field qwxyzv")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::UnknownField {
            entry: word("x"),
            part: word("Melee"),
            field: word("qwxyzv"),
            list: EntryList::Parts,
            near: None,
        }],
    });
    pin(Case {
        schema: Schema::Strict,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "s", parts: [Melee(bonus: 0, sides: 6)]), "#,
                r#"(id: "x", from: "s", overwrites: [Melee(qwxyzv: 8)])]"#
            ),
        )],
        faults: &[],
        errors: &[("x", "x overwrites Melee's qwxyzv, but the part Melee has no field qwxyzv")],
        fault_kinds: &[],
        error_kinds: &[FaultKind::UnknownField {
            entry: word("x"),
            part: word("Melee"),
            field: word("qwxyzv"),
            list: EntryList::Overwrites,
            near: None,
        }],
    });
}

/// FileBytes.
#[test]
fn a_file_over_the_byte_limit_names_its_size_and_the_limit() {
    let file = format!(r#"[(id: "x", parts: [Name("{}")])]"#, "y".repeat(500));
    pin(Case {
        schema: Schema::Cap,
        files: &[("a.scaffold", &file)],
        faults: &[(
            "a.scaffold",
            "the whole file",
            "the file is 530 bytes, over the limit of 400 (Limits::file_bytes)",
        )],
        errors: &[],
        fault_kinds: &[FaultKind::FileBytes { bytes: 530, limit: 400 }],
        error_kinds: &[],
    });
}

/// FileRefused.
#[test]
fn a_file_the_scan_refuses_is_a_whole_file_fault() {
    pin(Case {
        schema: Schema::Plain,
        files: &[
            ("a.scaffold", r#"[ (id: "broken", parts: [Name("x")]"#),
            ("b.scaffold", r#"[(id: "rock", parts: [Terrain])]"#),
        ],
        faults: &[("a.scaffold", "the whole file", "line 1, column 36: the text ended inside a value")],
        errors: &[],
        fault_kinds: &[FaultKind::FileRefused {
            error: decode_error(ErrorKind::Eof, At::Text(Span { line: 1, column: 36, offset: 35 }), ""),
        }],
        error_kinds: &[],
    });
}

/// Entries.
#[test]
fn a_read_past_the_entry_limit_is_a_whole_file_fault() {
    pin(Case {
        schema: Schema::Cap,
        files: &[(
            "a.scaffold",
            concat!(
                r#"[(id: "e0", parts: [A]), "#,
                r#"(id: "e1", parts: [A]), "#,
                r#"(id: "e2", parts: [A]), "#,
                r#"(id: "e3", parts: [A]), "#,
                r#"(id: "e4", parts: [A]), "#,
                r#"(id: "e5", parts: [A]), "#,
                r#"(id: "e6", parts: [A]), "#,
                r#"(id: "e7", parts: [A])]"#
            ),
        )],
        faults: &[("a.scaffold", "the whole file", "the read is past 6 entries (Limits::entries)")],
        errors: &[],
        fault_kinds: &[FaultKind::Entries { limit: 6 }],
        error_kinds: &[],
    });
}

/// StackingFileRefused.
#[test]
fn a_stacking_file_the_scan_refuses_is_a_whole_file_fault() {
    pin(Case {
        schema: Schema::Plain,
        files: &[
            ("a.scaffold", r#"[(id: "x", parts: [A])]"#),
            ("stacking.scaffold", r#"[(part: "Melee", field: "#),
        ],
        faults: &[(
            "stacking.scaffold",
            "the whole file",
            "line 1, column 25: the text ended inside a value",
        )],
        errors: &[],
        fault_kinds: &[FaultKind::StackingFileRefused {
            error: decode_error(ErrorKind::Eof, At::Text(Span { line: 1, column: 25, offset: 24 }), ""),
        }],
        error_kinds: &[],
    });
}

/// DuplicateId.
#[test]
fn a_second_entry_of_an_id_names_the_file_of_the_first() {
    pin(Case {
        schema: Schema::Plain,
        files: &[("a.scaffold", r#"[(id: "x", parts: [A])]"#), ("b.scaffold", r#"[(id: "x", parts: [B])]"#)],
        faults: &[("b.scaffold", "x", "a second entry of this id; the first is in a.scaffold")],
        errors: &[],
        fault_kinds: &[FaultKind::DuplicateId { first_file: word("a.scaffold") }],
        error_kinds: &[],
    });
}

/// RuleNoField.
#[test]
fn a_rule_on_a_field_the_part_lacks_names_the_part_and_the_field() {
    pin(Case {
        schema: Schema::Strict,
        files: &[
            ("a.scaffold", r#"[(id: "x", parts: [A])]"#),
            ("stacking.scaffold", r#"[(part: "Melee", field: "edge", rule: Add(cap: 1))]"#),
        ],
        faults: &[("stacking.scaffold", "Melee.edge", "the part Melee has no field edge")],
        errors: &[],
        fault_kinds: &[FaultKind::RuleNoField { part: word("Melee"), field: word("edge") }],
        error_kinds: &[],
    });
}

/// RuleNoPart.
#[test]
fn a_rule_on_a_part_no_schema_knows_names_the_part() {
    pin(Case {
        schema: Schema::Plain,
        files: &[
            ("a.scaffold", r#"[(id: "x", parts: [A])]"#),
            ("stacking.scaffold", r#"[(part: "Nothing", field: "f", rule: Add(cap: 1))]"#),
        ],
        faults: &[("stacking.scaffold", "Nothing.f", "no part is called Nothing")],
        errors: &[],
        fault_kinds: &[FaultKind::RuleNoPart { part: word("Nothing") }],
        error_kinds: &[],
    });
}

/// RuleNoNeutral.
#[test]
fn a_neutral_rung_off_the_ladder_names_both() {
    pin(Case {
        schema: Schema::Strict,
        files: &[
            ("a.scaffold", r#"[(id: "x", parts: [A])]"#),
            (
                "stacking.scaffold",
                r#"[(part: "Size", field: "0", rule: Step(ladder: ["a", "b"], neutral: "c"))]"#,
            ),
        ],
        faults: &[("stacking.scaffold", "Size.0", "the neutral rung c is not on the ladder [\"a\", \"b\"]")],
        errors: &[],
        fault_kinds: &[FaultKind::RuleNoNeutral { neutral: word("c"), ladder: ladder(&["a", "b"]) }],
        error_kinds: &[],
    });
}

/// RuleRungTwice.
#[test]
fn a_rung_held_twice_names_the_ladder_and_the_rung() {
    pin(Case {
        schema: Schema::Strict,
        files: &[
            ("a.scaffold", r#"[(id: "x", parts: [A])]"#),
            (
                "stacking.scaffold",
                r#"[(part: "Size", field: "0", rule: Step(ladder: ["a", "b", "a"], neutral: "a"))]"#,
            ),
        ],
        faults: &[("stacking.scaffold", "Size.0", "the ladder [\"a\", \"b\", \"a\"] holds a twice")],
        errors: &[],
        fault_kinds: &[FaultKind::RuleRungTwice { ladder: ladder(&["a", "b", "a"]), rung: word("a") }],
        error_kinds: &[],
    });
}

/// RuleRungNotWord.
#[test]
fn a_rung_that_is_not_one_word_names_the_ladder_and_the_rung() {
    pin(Case {
        schema: Schema::Strict,
        files: &[
            ("a.scaffold", r#"[(id: "x", parts: [A])]"#),
            (
                "stacking.scaffold",
                r#"[(part: "Size", field: "0", rule: Step(ladder: ["a", "b c"], neutral: "a"))]"#,
            ),
        ],
        faults: &[(
            "stacking.scaffold",
            "Size.0",
            "the ladder [\"a\", \"b c\"] holds b c, which is not one word",
        )],
        errors: &[],
        fault_kinds: &[FaultKind::RuleRungNotWord { ladder: ladder(&["a", "b c"]), rung: word("b c") }],
        error_kinds: &[],
    });
}

/// `is_whole_file` reads the fault's kind, never its id: an entry may be called "the whole file", and a second entry of
/// that id is a fault carrying it.
#[test]
fn an_entry_called_the_whole_file_is_not_a_whole_file_fault() {
    let files = [
        ("a.scaffold", r#"[(id: "the whole file", parts: [A])]"#),
        ("b.scaffold", r#"[(id: "the whole file", parts: [B])]"#),
        ("stacking.scaffold", r#"[(part: "Nothing", field: "f", rule: Add(cap: 1))]"#),
    ];
    let owned = read_owned(&Parts::default(), &files);
    let kinds: Vec<(&str, bool)> = owned.faults.iter().map(|f| (f.id.as_str(), f.is_whole_file())).collect();
    assert_eq!(kinds, [("Nothing.f", false), ("the whole file", false)]);
    assert_eq!(
        owned.faults.last().map(|f| f.kind.clone()),
        Some(FaultKind::DuplicateId { first_file: word("a.scaffold") })
    );
    let mut parts = Schema::Plain.parts();
    parts.set_limits({
        let mut limits = Limits::default();
        limits.entries = 1;
        limits
    });
    let owned = read_owned(&parts, &files);
    let whole: Vec<(&str, bool)> = owned.faults.iter().map(|f| (f.id.as_str(), f.is_whole_file())).collect();
    assert_eq!(whole, [("Nothing.f", false), ("the whole file", true)]);
}

/// A caller's own fault and entry error are `Caller`, and `Fault::of_entry` keeps an entry error's kind and text.
#[test]
fn a_callers_own_faults_are_caller_and_of_entry_keeps_the_kind() {
    let fault = Fault::new("a.scaffold", "knife", "has no parent");
    assert_eq!(fault.kind, FaultKind::Caller);
    assert!(!fault.is_whole_file());
    let why = EntryError::new("has no parent");
    assert_eq!(*why.kind(), FaultKind::Caller);
    assert_eq!(Fault::of_entry("a.scaffold", "knife", &why), fault);

    let read = read_owned(&Parts::default(), &[("a.scaffold", r#"[(id: "ghost", from: "nobody")]"#)]);
    let why = read.get("ghost").and_then(|entry| entry.line.as_ref().err()).expect("the entry is faulted");
    let made = Fault::of_entry("a.scaffold", "ghost", why);
    assert_eq!(made.kind, FaultKind::NoParent { parent: word("nobody") });
    assert_eq!(made.what, why.what());
    assert_eq!(made.to_string(), "a.scaffold: ghost: no parent nobody");
    assert_ne!(made, Fault::new("a.scaffold", "ghost", why.what()));
}

/// The five reasons no input makes (a whole file too long for a span, an entry the walk never reached, a part the walk
/// refuses, a ladder longer than a whole number counts, a rule's own neutral rung off its ladder) are built here
/// directly, and each says the words the read wrote before the kinds existed.
#[test]
fn the_reasons_no_input_makes_say_their_old_words() {
    let inner = decode_error(ErrorKind::TooLong, At::Unplaced, "");
    let too_long = FaultKind::FileTooLong { error: inner.clone() };
    assert_eq!(too_long.to_string(), inner.to_string());
    assert_eq!(FaultKind::Unreached.to_string(), "an entry the walk never reached");
    let stack = |field: Option<&str>, why: StackWhy| FaultKind::Stack {
        entry: word("sword"),
        part: word("Size"),
        field: field.map(word),
        why,
    };
    assert_eq!(
        stack(None, StackWhy::Walk).to_string(),
        "sword stacks Size: the part's walk refused its text"
    );
    assert_eq!(
        stack(Some("0"), StackWhy::LadderTooLong).to_string(),
        "sword stacks Size.0: the ladder is too long"
    );
    let off =
        StackWhy::OffLadder { whose: Whose::Rule, word: word("huge"), ladder: ladder(&["small", "mid"]) };
    assert_eq!(
        stack(Some("0"), off).to_string(),
        "sword stacks Size.0: the rule gives huge, which the ladder [\"small\", \"mid\"] does not hold"
    );
}

/// `Display` of a kind writes the reason as `what` carries it, each control and bidi character escaped, in a kind built
/// directly and in the kinds of a read whose entry id and part name hold them.
#[test]
fn a_kinds_display_is_escaped_and_equals_what() {
    let kind = FaultKind::PartTwice { entry: word("a\u{1b}b"), part: word("p\u{202e}q") };
    assert_eq!(kind.to_string(), "a\\u{1b}b writes the part p\\u{202e}q twice");

    let file = "[(id: \"k\\u{1b}\\u{202e}\", from: \"gh\\u{7}ost\")]";
    let owned = read_owned(&Parts::default(), &[("a\u{1b}.scaffold", file)]);
    let why = owned.entries[0].line.as_ref().expect_err("the parent is missing");
    assert_eq!(why.what(), "no parent gh\\u{7}ost");
    assert_eq!(why.kind().to_string(), why.what());

    let file = "[(id: \"d\\u{1b}\", parts: [A])]";
    let owned = read_owned(&Parts::default(), &[("a\u{1b}.scaffold", file), ("b.scaffold", file)]);
    assert!(!owned.faults.is_empty());
    for fault in &owned.faults {
        assert_eq!(fault.kind.to_string(), fault.what, "{fault}");
    }
    assert_eq!(owned.faults[0].what, "a second entry of this id; the first is in a\\u{1b}.scaffold");
}

/// A stack's reason and whose value it names escape a name as a kind does, printed alone or inside the kind.
#[test]
fn a_stack_reason_alone_is_escaped_as_its_kind() {
    let whose = Whose::Mixin(word("k\u{1b}"));
    assert_eq!(whose.to_string(), "k\\u{1b}");
    let why = StackWhy::NotWhole { whose, value: word("\"a\u{202e}\"") };
    assert_eq!(why.to_string(), "k\\u{1b} gives \"a\\u{202e}\", which is no whole number");
    let kind = FaultKind::Stack { entry: word("x"), part: word("P"), field: Some(word("f")), why };
    assert_eq!(kind.to_string(), "x stacks P.f: k\\u{1b} gives \"a\\u{202e}\", which is no whole number");
}
