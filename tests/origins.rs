//! Origins only when asked: the hot read keeps each part's and verb's file, and `origins_of` /
//! `origins_all` re-flatten for the full `Origins`, which must equal what the read kept before.

mod common;

use common::{off_side, short_of};
use scofflaw::{Origins, Parts, origins_all, origins_of, read, read_owned};

fn parts() -> Parts {
    let mut parts = Parts::default();
    parts.add_unchecked("Melee");
    parts
}

const STACKING: &str = r#"[(part: "Melee", field: "bonus", rule: Add(cap: 5))]"#;

/// Fewer entries flattened by `origins_all` than this, the files' fifteen, and the control flattened too few to show
/// the one entry's four are the line's alone (`common::short_of`).
const FLATTENED_FLOOR: usize = 15;

/// Fewer parts and verbs checked than this, and the origins check reads too little to stand (`common::short_of`).
const CHECKED_FLOOR: usize = 20;

/// Fewer parts or verbs written in another file than this, and `file` could be a copy of the entry's
/// (`common::short_of`).
const ELSEWHERE_FLOOR: usize = 3;

/// Parents, mixins with and without parents, drops, overwrites pending and landed, stacking and clashes, uses, an
/// abstract entry and faulted ones, over two files, so every kind of origin is held.
const BASE: &str = r#"[
    (id: "wall", abstract: true, parts: [Terrain, Opaque, BlocksMovement]),
    (id: "rampart", from: "wall", parts: [Name("rampart"), Weight(grams: 9000)]),
    (id: "gap", from: "rampart", drop: ["Opaque"]),
    (id: "blade", abstract: true, parts: [Melee(bonus: 0, sides: 6)]),
    (id: "sharp", abstract: true, overwrites: [Melee(bonus: 2)]),
    (id: "keen", abstract: true, parts: [Melee(bonus: 3, sides: 4)]),
    (id: "potion", uses: [(verb: "drink", do: [Heal(2), Cure("rot")]), (verb: "throw", do: [Splash(1)])]),
    (id: "orphan", from: "nobody"),
]"#;

const MORE: &str = r#"[
    (id: "sword", from: "blade", with: ["sharp"], overwrites: [Melee(sides: 8)]),
    (id: "knife", with: ["keen", "sharp"]),
    (id: "tonic", from: "potion", uses: [(verb: "drink", do: [Heal(5)])]),
    (id: "base", abstract: true, parts: [A(1), B(1)], uses: [(verb: "look", do: [See])]),
    (id: "trimmed", abstract: true, from: "base", drop: ["B"], parts: [C(1)]),
    (id: "takes_trimmed", with: ["trimmed"], parts: [D(1)]),
    (id: "honed", from: "sword", overwrites: [Melee(bonus: 4)]),
]"#;

fn files() -> [(&'static str, &'static str); 3] {
    [("stacking.scaffold", STACKING), ("base.scaffold", BASE), ("more.scaffold", MORE)]
}

/// One line a field of `origins`, in order.
fn render(origins: &Origins) -> String {
    let opt = |w: &Option<scofflaw::Word>| w.as_deref().unwrap_or("-").to_string();
    let mut out = Vec::new();
    for o in &origins.parts {
        out.push(format!("part {} by {} in {} over {}", o.name, o.by, o.file, opt(&o.over)));
    }
    for d in &origins.dropped {
        out.push(format!("dropped {} by {}", d.name, d.by));
    }
    for o in &origins.uses {
        out.push(format!("uses {} by {} in {} over {}", o.name, o.by, o.file, opt(&o.over)));
    }
    for f in &origins.fields {
        let stacked: Vec<&str> = f.stacked.iter().map(|w| w.as_str()).collect();
        out.push(format!(
            "field {}.{} = {} by {} in {} over {} stacked [{}]",
            f.part,
            f.field,
            f.value,
            f.by,
            f.file,
            opt(&f.over),
            stacked.join(", ")
        ));
    }
    out.join("\n")
}

#[test]
#[ignore = "prints the record; run once on the branch's base"]
fn print_the_record() {
    for entry in &read_owned(&parts(), &files()).entries {
        if let Ok(line) = &entry.line
            && let Some(origins) = &line.origins
        {
            println!(
                "    (\"{}\", \"{}\"),",
                entry.id,
                render(origins).replace('"', "\\\"").replace('\n', "\\n")
            );
        }
    }
}

/// Each kept, non-abstract entry's origins as `read_owned` held them at the branch's base, printed by
/// `print_the_record` there and at a later version alike, in file order.
const RECORDED: &[(&str, &str)] = &[
    (
        "rampart",
        "part Terrain by wall in base.scaffold over -\npart Opaque by wall in base.scaffold over -\npart BlocksMovement by wall in base.scaffold over -\npart Name by rampart in base.scaffold over -\npart Weight by rampart in base.scaffold over -",
    ),
    (
        "gap",
        "part Terrain by wall in base.scaffold over -\npart BlocksMovement by wall in base.scaffold over -\npart Name by rampart in base.scaffold over -\npart Weight by rampart in base.scaffold over -\ndropped Opaque by gap",
    ),
    ("potion", "uses drink by potion in base.scaffold over -\nuses throw by potion in base.scaffold over -"),
    (
        "sword",
        "part Melee by blade in base.scaffold over -\nfield Melee.bonus = 2 by sword in more.scaffold over blade stacked [sharp]\nfield Melee.sides = 8 by sword in more.scaffold over blade stacked []",
    ),
    (
        "knife",
        "part Melee by keen in base.scaffold over -\nfield Melee.bonus = 5 by knife in more.scaffold over - stacked [keen, sharp]",
    ),
    (
        "tonic",
        "uses throw by potion in base.scaffold over -\nuses drink by tonic in more.scaffold over potion",
    ),
    (
        "takes_trimmed",
        "part A by base in more.scaffold over -\npart C by trimmed in more.scaffold over -\npart D by takes_trimmed in more.scaffold over -\nuses look by base in more.scaffold over -",
    ),
    (
        "honed",
        "part Melee by blade in base.scaffold over -\nfield Melee.sides = 8 by sword in more.scaffold over blade stacked []\nfield Melee.bonus = 4 by honed in more.scaffold over sword stacked []",
    ),
];

#[test]
fn origins_of_equals_the_old_read() {
    for (id, want) in RECORDED {
        let got = origins_of(&parts(), &files(), id).unwrap_or_else(|| panic!("no origins for {id}"));
        assert_eq!(render(&got), *want, "{id}");
    }
    let all: Vec<(String, String)> =
        origins_all(&parts(), &files()).iter().map(|(id, o)| (id.to_string(), render(o))).collect();
    let want: Vec<(String, String)> =
        RECORDED.iter().map(|(id, o)| (id.to_string(), o.to_string())).collect();
    assert_eq!(all, want, "origins_all: every kept, non-abstract entry, in file order");
    // read_owned's output is unchanged: it fills its lines' origins the same way.
    let owned: Vec<(String, String)> = read_owned(&parts(), &files())
        .entries
        .iter()
        .filter_map(|e| Some((e.id.to_string(), render(e.line.as_ref().ok()?.origins.as_ref()?))))
        .collect();
    assert_eq!(owned, want);
}

#[test]
fn the_thin_file_is_the_full_files() {
    let full: Vec<(String, Origins)> =
        origins_all(&parts(), &files()).into_iter().map(|(id, o)| (id.to_string(), o)).collect();
    let (checked, elsewhere) = read(&parts(), &files(), |flats| {
        let (mut checked, mut elsewhere) = (0, 0);
        for entry in &flats.entries {
            let (Ok(line), false) = (&entry.line, entry.is_abstract) else { continue };
            let origins =
                &full.iter().find(|(id, _)| id == entry.id).unwrap_or_else(|| panic!("{}", entry.id)).1;
            for part in &line.parts {
                let want = origins.parts.iter().find(|o| o.name == part.name).map(|o| o.file.to_string());
                assert_eq!(
                    flats.files.get(part.file as usize).map(|f| f.to_string()),
                    want,
                    "{} {}",
                    entry.id,
                    part.name
                );
                checked += 1;
                elsewhere += usize::from(want.as_deref() != Some(entry.file));
            }
            for used in &line.uses {
                let want = origins.uses.iter().find(|o| o.name == used.verb).map(|o| o.file.to_string());
                assert_eq!(
                    flats.files.get(used.file as usize).map(|f| f.to_string()),
                    want,
                    "{} {}",
                    entry.id,
                    used.verb
                );
                checked += 1;
                elsewhere += usize::from(want.as_deref() != Some(entry.file));
            }
        }
        (checked, elsewhere)
    });
    assert_eq!(short_of(checked, CHECKED_FLOOR, "parts and verbs checked"), None);
    // The control: some parts came from another file than their entry's, so `file` is no copy of the entry's file.
    assert_eq!(short_of(elsewhere, ELSEWHERE_FLOOR, "parts or verbs written in another file"), None);
}

#[test]
fn origins_of_an_abstract_or_faulted_entry_is_none() {
    for id in ["blade", "sharp", "trimmed", "orphan", "no_such_entry"] {
        assert_eq!(origins_of(&parts(), &files(), id), None, "{id}");
    }
    // The control: the same call names a kept entry's origins.
    assert!(origins_of(&parts(), &files(), "sword").is_some());
}

#[test]
fn origins_of_flattens_the_entry_and_what_it_inherits_alone() {
    // honed is from sword, from blade, with sharp: four entries of the files' fifteen.
    assert!(origins_of(&parts(), &files(), "honed").is_some());
    assert_eq!(scofflaw::flatten_count(), 4);
    // The control: origins_all flattens every kept entry.
    origins_all(&parts(), &files());
    assert_eq!(
        short_of(scofflaw::flatten_count(), FLATTENED_FLOOR, "entries flattened by origins_all"),
        None
    );
}

/// S6: a part text `read_text` refuses (`Melee(bonus: 6]` does not close) is refused at its
/// decode, so no prefab keeps an origin that read a value from it: an overwrite of the part faults its entry and
/// `origins_of` is `None`, where the same file with the part closed gives origins (the control).
#[test]
fn an_overwrite_of_a_part_that_does_not_close_leaves_no_origins() {
    let file = |base: &str| {
        format!(
            "[(id: \"base\", abstract: true, parts: [{base}]), \
              (id: \"e\", from: \"base\", overwrites: [Melee(bonus: 8)])]"
        )
    };
    let closed = file("Melee(bonus: 6)");
    let origins =
        origins_of(&parts(), &[("a.scaffold", closed.as_str())], "e").expect("the closed part has origins");
    assert!(origins.fields.iter().any(|f| f.field == "bonus" && f.value == "8"), "{origins:?}");
    let open = file("Melee(bonus: 6]");
    let files = [("a.scaffold", open.as_str())];
    let read = read_owned(&parts(), &files);
    let e = read.entries.iter().find(|e| e.id == "e").expect("e is read");
    assert_eq!(
        e.line.as_ref().err().map(scofflaw::EntryError::what),
        Some("e overwrites Melee: the text does not close")
    );
    assert_eq!(origins_of(&parts(), &files, "e"), None);
}

/// S6: a clash's `then` says `its text does not read` where the entry's own part is one
/// `read_text` refuses, and `its default` only where the part lacks the field.
#[test]
fn a_clash_note_tells_a_part_that_does_not_read_from_one_without_the_field() {
    let text = r#"[
        (id: "m1", abstract: true, parts: [Melee(bonus: 1)]),
        (id: "m2", abstract: true, parts: [Melee(bonus: 2)]),
        (id: "open", with: ["m1", "m2"], parts: [Melee(bonus: 6]]),
        (id: "bare", with: ["m1", "m2"], parts: [Melee(sides: 6)]),
    ]"#;
    let read = read_owned(&parts(), &[("a.scaffold", text)]);
    let then = |id: &str| {
        let entry = read.entries.iter().find(|e| e.id == id).expect("the entry is read");
        let line = entry.line.as_ref().expect("the line is Ok");
        assert_eq!(line.clashes.len(), 1, "{id}: {:?}", line.clashes);
        line.clashes[0].then.clone()
    };
    assert_eq!(then("open").as_deref(), Some("its text does not read"));
    assert_eq!(then("bare").as_deref(), Some("its default"));
}

/// The parts `a_clash_note_reads_a_name_before_the_tuple_element_of_its_index` clashes on, one clash each: past
/// `LOOKUPS`, which the test reads from the switch (`switch_for_tests`).
const NOTED_PARTS: usize = 40;

/// S3: a read reaches `Values::read_text` alone, where `read_text` and `write_value`
/// go by `Walk::find`: the clash notes of `NOTED_PARTS` parts `P(r#1: v, 7)` (the taker's own write over two mixins'
/// parts) read the field `1` by its name, `9`, before the tuple's element 1, `7`, as `choose` puts the name first.
/// The clashes are more than `LOOKUPS`, so the notes are the many path's, from a walk of each part kept.
#[test]
fn a_clash_note_reads_a_name_before_the_tuple_element_of_its_index() {
    assert_eq!(off_side(NOTED_PARTS, "LOOKUPS", true), None, "{NOTED_PARTS} clashes");
    let mut parts = scofflaw::Parts::default();
    let names: Vec<String> = (0..NOTED_PARTS).map(|i| format!("P{i}")).collect();
    for name in &names {
        parts.add_unchecked(name);
    }
    let each =
        |v: u32| names.iter().map(|name| format!("{name}(r#1: {v}, 7)")).collect::<Vec<_>>().join(", ");
    let text = format!(
        "[(id: \"m1\", abstract: true, parts: [{}]), (id: \"m2\", abstract: true, parts: [{}]), \
         (id: \"e\", with: [\"m1\", \"m2\"], parts: [{}])]",
        each(1),
        each(2),
        each(9)
    );
    let read = read_owned(&parts, &[("a.scaffold", &text)]);
    assert_eq!(read.faults, []);
    let entry = read.entries.iter().find(|e| e.id == "e").expect("the entry is read");
    let line = entry.line.as_ref().expect("the line is Ok");
    assert_eq!(line.clashes.len(), NOTED_PARTS, "{:?}", line.clashes);
    for clash in &line.clashes {
        assert_eq!(clash.field, "1", "{clash}");
        assert_eq!(clash.then.as_deref(), Some("9"), "{clash}");
    }
}

/// The read outputs the one walk reached. A `FieldOrigin.value` is the
/// value's text from its first token to the end of its last, so the comment after it (`Melee(bonus: 6 /* d */, ..)`) is
/// not in it, where the part's own text keeps the comment after an overwritten value; a stacked field, written into
/// the part by the stack, keeps the comment after it too.
#[test]
fn an_origins_value_holds_no_comment_after_it_and_a_stacked_field_keeps_it() {
    let text = r#"[
        (id: "base", abstract: true, parts: [Melee(bonus: 6 /* d */, sides: 6)]),
        (id: "e", from: "base", overwrites: [Melee(bonus: 8)]),
        (id: "m1", abstract: true, parts: [Melee(bonus: 6 /* d */, sides: 6)]),
        (id: "m2", abstract: true, overwrites: [Melee(bonus: 1)]),
        (id: "s", with: ["m1", "m2"]),
    ]"#;
    let files = [("stacking.scaffold", STACKING), ("a.scaffold", text)];
    let origins = origins_of(&parts(), &files, "e").expect("e has origins");
    let field = origins.fields.iter().find(|f| f.field == "bonus").expect("bonus has an origin");
    assert_eq!(field.value, "8", "{origins:?}");
    let read = read_owned(&parts(), &files);
    let part_of = |id: &str| {
        let entry = read.entries.iter().find(|e| e.id == id).expect("the entry is read");
        let line = entry.line.as_ref().expect("the line is Ok");
        line.parts.iter().find(|p| p.name == "Melee").expect("a Melee").text.to_string()
    };
    assert_eq!(part_of("e"), "Melee(bonus: 8 /* d */, sides: 6)");
    assert_eq!(part_of("s"), "Melee(bonus: 5 /* d */, sides: 6)");
    let stacked = origins_of(&parts(), &files, "s").expect("s has origins");
    let field = stacked.fields.iter().find(|f| f.field == "bonus").expect("bonus has an origin");
    assert_eq!(field.value, "5", "{stacked:?}");
}
