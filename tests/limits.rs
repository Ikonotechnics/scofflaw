//! The limits: at the limit a read is clean, one over it faults, and the walks stop.

// The helpers beside the tests use these as the tests do: `clippy.toml` lets a `#[test]` fn alone.
#![allow(clippy::panic, clippy::expect_used)]

mod common;
#[path = "common/shapes.rs"]
mod shapes;

use common::{LINEAR_BOUND, WHOLE_FILE, best_of_five_checked, linear_ratio};
use shapes::{EveryPart, Reach, Run, Shape, borrowed, diamond, pending_diamond, run};

use scofflaw::{Limits, Parts, Read, origins_of, read, read_owned};

fn limit(set: impl FnOnce(&mut Limits)) -> Limits {
    let mut limits = Limits::default();
    set(&mut limits);
    limits
}

fn read_with(limits: Limits, files: &[(&str, &str)]) -> Read {
    let mut parts = Parts::default();
    parts.set_limits(limits);
    read_owned(&parts, files)
}

fn faulted(read: &Read, id: &str) -> bool {
    read.entries.iter().any(|e| e.id == id && e.line.is_err())
}

fn clean(read: &Read, id: &str) -> bool {
    read.entries.iter().any(|e| e.id == id && e.line.is_ok())
}

/// The fault of the entry `id`, which must have one.
fn fault<'r>(read: &'r Read, id: &str) -> &'r str {
    let entry = read.entries.iter().find(|e| e.id == id);
    entry
        .and_then(|e| e.line.as_ref().err())
        .map(scofflaw::EntryError::what)
        .unwrap_or_else(|| panic!("{id} faults"))
}

/// The ids of the entries that fault, in the order of the read.
fn faulted_ids(read: &Read) -> Vec<&str> {
    read.entries.iter().filter(|e| e.line.is_err()).map(|e| e.id.as_str()).collect()
}

#[test]
fn the_defaults_are_the_ruled_numbers() {
    let limits = Limits::default();
    assert_eq!(
        (
            limits.file_bytes,
            limits.entries,
            limits.from_depth,
            limits.mixins,
            limits.mixin_depth,
            limits.line_mixins
        ),
        (64 * 1024 * 1024, 1_000_000, 64, 64, 64, 128)
    );
    assert_eq!((limits.line_parts, limits.read_parts), (4_096, 16_000_000));
}

#[test]
fn a_file_over_its_size_faults_whole() {
    let text = r#"[(id: "a", parts: [Terrain])]"#;
    let at = limit(|l| l.file_bytes = text.len());
    let read = read_with(at, &[("a.scaffold", text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert!(clean(&read, "a"));

    let over = limit(|l| l.file_bytes = text.len() - 1);
    let read = read_with(over, &[("a.scaffold", text), ("b.scaffold", r#"[(id: "b")]"#)]);
    let fault = read.faults.first().expect("a fault");
    assert_eq!((fault.file.as_str(), fault.id.as_str()), ("a.scaffold", WHOLE_FILE));
    assert!(fault.what.contains("file_bytes"), "{}", fault.what);
    assert!(read.entries.iter().all(|e| e.id != "a"), "the oversized file's entries are not read");
}

#[test]
fn a_file_over_its_size_is_not_scanned() {
    // Text that would fault if it were scanned: only the size fault may appear.
    let text = "[(id: ";
    let over = limit(|l| l.file_bytes = text.len() - 1);
    let read = read_with(over, &[("a.scaffold", text)]);
    assert_eq!(read.faults.len(), 1, "{:?}", read.faults);
    assert!(read.faults.first().is_some_and(|f| f.what.contains("file_bytes")), "{:?}", read.faults);
}

#[test]
fn entries_past_the_limit_fault_their_file() {
    let a = r#"[(id: "a1"), (id: "a2")]"#;
    let b = r#"[(id: "b1")]"#;
    let c = r#"[(id: "c1")]"#;
    let at = limit(|l| l.entries = 2);
    let read = read_with(at, &[("a.scaffold", a)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert_eq!(read.entries.len(), 2);

    let read = read_with(at, &[("a.scaffold", a), ("b.scaffold", b), ("c.scaffold", c)]);
    let files: Vec<&str> = read.faults.iter().map(|f| f.file.as_str()).collect();
    assert_eq!(files, ["b.scaffold", "c.scaffold"], "{:?}", read.faults);
    assert!(read.faults.iter().all(|f| f.id == WHOLE_FILE && f.what.contains("entries")));
    assert_eq!(read.entries.len(), 2);

    // A file that alone is over the limit faults whole, and its entries are not kept.
    let big = r#"[(id: "x1"), (id: "x2"), (id: "x3")]"#;
    let read = read_with(at, &[("big.scaffold", big)]);
    assert_eq!(read.faults.len(), 1);
    assert!(read.entries.is_empty());
}

/// The one fault of `read`, which must be its file's whole-file fault for passing the entry cap.
fn over_the_cap(read: &Read) -> bool {
    matches!(read.faults.as_slice(), [f] if f.id == WHOLE_FILE && f.what.contains("Limits::entries"))
}

#[test]
fn the_read_stops_at_the_entry_past_the_cap() {
    // The third entry is malformed. Read to the end, the file would fault as a syntax error; stopping at the entry past
    // the cap, it faults for the cap, its third entry's fields never read.
    let text = r#"[(id: "x1"), (id: "x2"), (id: oops"#;
    let read = read_with(limit(|l| l.entries = 2), &[("a.scaffold", text)]);
    assert!(over_the_cap(&read), "{:?}", read.faults);
    assert!(read.entries.is_empty());
}

#[test]
fn entries_after_the_one_past_the_cap_are_never_read() {
    // An escaped id (the reader's owned copy) first. The third entry is well formed and kept nowhere; the fourth is
    // malformed, and a read to the end would fault on it instead of the cap.
    let text = r#"[(id: "x\n1"), (id: "x2"), (id: "x3"), (id: oops"#;
    let read = read_with(limit(|l| l.entries = 2), &[("a.scaffold", text)]);
    assert!(over_the_cap(&read), "{:?}", read.faults);
    assert!(read.entries.is_empty());
}

#[test]
fn a_syntax_error_where_the_entry_past_the_cap_would_begin_is_the_files_fault() {
    // Exactly the cap of entries, then not an entry: a stray comma, and a struct of another name. Each is the file's
    // own fault, the one a read with no cap meets, not the cap's.
    for (text, what) in [
        (r#"[(id: "x\n1"), (id: "x2"), ,]"#, "line 1, column 28: expected `(` to open a struct"),
        (r#"[(id: "x1"), (id: "x2"), Entri(id: "x3")]"#, "line 1, column 26: unexpected `Entri`"),
    ] {
        let read = read_with(limit(|l| l.entries = 2), &[("a.scaffold", text)]);
        let [fault] = read.faults.as_slice() else { panic!("{text}: {:?}", read.faults) };
        assert!(fault.what.starts_with(what), "{text}: {}", fault.what);
        // The control: with room for every entry, the same fault.
        let read = read_with(limit(|l| l.entries = 3), &[("a.scaffold", text)]);
        let [fault] = read.faults.as_slice() else { panic!("{text}: {:?}", read.faults) };
        assert!(fault.what.starts_with(what), "{text} uncapped: {}", fault.what);
    }
}

#[test]
fn a_named_entry_past_the_cap_stops_the_read() {
    let text = r#"[(id: "x1"), (id: "x2"), Entry (id: oops"#;
    let read = read_with(limit(|l| l.entries = 2), &[("a.scaffold", text)]);
    assert!(over_the_cap(&read), "{:?}", read.faults);
}

#[test]
fn a_file_at_the_cap_reads() {
    let text = r#"[(id: "x\n1"), (id: "x2")]"#;
    let read = read_with(limit(|l| l.entries = 2), &[("a.scaffold", text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert_eq!(read.entries.len(), 2);
}

fn chain(len: usize) -> String {
    let mut text = String::from("[\n(id: \"e0\"),\n");
    for at in 1..len {
        text.push_str(&format!("(id: \"e{at}\", from: \"e{}\"),\n", at - 1));
    }
    text.push(']');
    text
}

#[test]
fn a_from_chain_too_deep_faults_the_entry() {
    // e3 has three parents: at the limit of 3 it reads. e4 has four: it faults, and e3 beside it stands.
    let text = chain(5);
    let at = limit(|l| l.from_depth = 3);
    let read = read_with(at, &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert!(clean(&read, "e3"), "three parents are within the limit of three");
    assert!(faulted(&read, "e4"), "four parents are over the limit of three");
    let what = fault(&read, "e4");
    assert!(what.contains("from_depth"), "{what}");
}

#[test]
fn a_from_loop_ends_under_a_small_depth() {
    let text = r#"[(id: "a", from: "b"), (id: "b", from: "a")]"#;
    for depth in [0, 1, 64] {
        let at = limit(|l| l.from_depth = depth);
        let read = read_with(at, &[("a.scaffold", text)]);
        assert!(faulted(&read, "a") && faulted(&read, "b"), "depth {depth}");
    }
}

#[test]
fn too_many_mixins_fault_the_entry() {
    let text = r#"[
    (id: "m1", abstract: true), (id: "m2", abstract: true), (id: "m3", abstract: true),
    (id: "two", with: ["m1", "m2"]),
    (id: "three", with: ["m1", "m2", "m3"]),
]"#;
    let at = limit(|l| l.mixins = 2);
    let read = read_with(at, &[("a.scaffold", text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert!(clean(&read, "two"), "two mixins are within the limit of two");
    assert!(faulted(&read, "three"), "three mixins are over the limit of two");
    let what = fault(&read, "three");
    assert!(what.contains("mixins"), "{what}");
}

/// The fault of an entry `id` whose mixins nest past the default cap of 64 (`Limits::mixin_depth`).
const NESTED_TOO_DEEP: &str = "takes mixins nested deeper than the limit of 64 (Limits::mixin_depth)";

/// A chain of `len` abstract mixins `m0` to `m{len-1}`, each taking the one before, taken by `b`: `b` nests `len` deep.
fn mixin_chain(len: usize) -> String {
    let mut text = String::from("[\n(id: \"m0\", abstract: true),\n");
    for at in 1..len {
        text.push_str(&format!("(id: \"m{at}\", abstract: true, with: [\"m{}\"]),\n", at - 1));
    }
    text.push_str(&format!("(id: \"b\", with: [\"m{}\"], parts: [K(x: 1)]),\n]", len - 1));
    text
}

#[test]
fn mixins_nested_past_the_limit_fault_the_taker_alone() {
    // A chain of 64 mixins: `b` nests 64 deep, at the cap, and reads.
    let text = mixin_chain(64);
    let read = read_with(Limits::default(), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert!(read.entries.iter().all(|e| e.line.is_ok()), "64 nested mixins are within the limit of 64");

    // 65: `b` nests 65 deep and faults; every mixin, the last nesting 64 deep, still reads.
    let text = mixin_chain(65);
    let read = read_with(Limits::default(), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    let what = fault(&read, "b");
    assert_eq!(what, &format!("b {NESTED_TOO_DEEP}"));
    assert_eq!(faulted_ids(&read), ["b"], "only the taker past the cap faults");
}

#[test]
fn the_takers_of_a_mixin_past_the_limit_fault_with_its_fault() {
    // A chain of 66: `m65` nests 65 deep and faults, and `b`, which takes it, faults with `m65`'s own text
    // (`Limits` says an entry "faults alone, and its takers with that fault"). Every mixin before `m65` reads.
    let text = mixin_chain(66);
    let read = read_with(Limits::default(), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert_eq!(faulted_ids(&read), ["m65", "b"], "the mixin past the cap and its taker");
    let what = |id: &str| fault(&read, id).to_string();
    assert_eq!(what("m65"), format!("m65 {NESTED_TOO_DEEP}"));
    assert_eq!(what("b"), what("m65"), "the taker's fault is the mixin's");
}

#[test]
fn a_mixins_parents_mixins_count_as_nesting() {
    // `m`, from `p`, takes no mixin of its own; `p` takes `c1`, which takes `c0`. `b` takes `m`: through `m`'s parent
    // its chain passes `m`, `c1` and `c0`, 3 deep, so it reads at a cap of 3 and faults at 2, where `m` reads (it nests
    // 2 deep, its parent adding none).
    let text = r#"[
    (id: "c0", abstract: true),
    (id: "c1", abstract: true, with: ["c0"]),
    (id: "p", abstract: true, with: ["c1"]),
    (id: "m", abstract: true, from: "p"),
    (id: "b", with: ["m"], parts: [K(x: 1)]),
]"#;
    let read = read_with(limit(|l| l.mixin_depth = 3), &[("a.scaffold", text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert!(clean(&read, "b"), "b nests 3 deep, within the limit of 3");

    let read = read_with(limit(|l| l.mixin_depth = 2), &[("a.scaffold", text)]);
    assert!(clean(&read, "m"), "m nests 2 deep, within the limit of 2");
    let what = fault(&read, "b");
    assert_eq!(what, "b takes mixins nested deeper than the limit of 2 (Limits::mixin_depth)");
}

#[test]
fn a_diamond_of_sixty_four_levels_reads_clean() {
    // 64 levels of two, each taking both of the level before: `b` nests 64 deep, at the cap on a line's nesting
    // (`Limits::mixin_depth`), and its line holds 128 distinct mixins, at the cap on a line's mixins
    // (`Limits::line_mixins`): both pinned here. Each mixin is held once in a line's `taken`, so the read ends; a list
    // doubled a level would hold some 2^65 numbers.
    let text = diamond(64, "");
    let read = read_with(Limits::default(), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert!(read.entries.iter().all(|e| e.line.is_ok()), "every entry of the diamond reads");
    assert_eq!(scofflaw::taken_count_for_tests(), 128, "`b` holds its 128 distinct mixins, each once");
}

/// A diamond's levels, and the distinct mixins its taker holds: two a level.
const DIAMOND_LEVELS: usize = 12;
const DIAMOND_TAKEN: usize = 24;

#[test]
fn a_diamond_holds_each_mixin_once() {
    // A diamond of 12 levels of two: `b` holds its 24 distinct mixins, each once, where a list that kept each level's
    // repeats held 8,190.
    let text = diamond(DIAMOND_LEVELS, "");
    let read = read_with(Limits::default(), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert!(clean(&read, "b"));
    assert_eq!(scofflaw::taken_count_for_tests(), DIAMOND_TAKEN);
}

/// A pending diamond's levels (`shapes::pending_diamond`: two mixins a level, each holding a pending overwrite of a
/// part `a` holds), and the most patches one line of it holds pending, its top mixin's: the patches of the levels under
/// the top two and the top's own, each held as many times as `keep_ends` keeps it, where a list of every copy doubled
/// a level.
const PENDING_LEVELS: usize = 12;
const PENDING_HELD: usize = 61;

#[test]
fn a_diamond_whose_mixins_hold_pending_overwrites_holds_each_patch_a_few_times() {
    // A mixin reached by two paths gave its taker its pending overwrites twice, so the
    // list doubled a level, 2^K copies of the bottom level's at K levels, where `taken` held each mixin once.
    let text = pending_diamond(PENDING_LEVELS);
    let read = read_with(Limits::default(), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert!(read.entries.iter().all(|e| e.line.is_ok()), "every entry of the diamond reads");
    assert_eq!(scofflaw::pending_count_for_tests(), PENDING_HELD);
}

#[test]
fn a_diamond_of_sixty_four_levels_whose_mixins_hold_pending_overwrites_reads_clean() {
    // The same diamond at the cap on a line's nesting and mixins (`a_diamond_of_sixty_four_levels_reads_clean`): a
    // list of every copy held 2^65 patches, which no read ends.
    let text = pending_diamond(64);
    let read = read_with(Limits::default(), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert!(read.entries.iter().all(|e| e.line.is_ok()), "every entry of the diamond reads");
    assert_eq!(scofflaw::taken_count_for_tests(), 128, "`b` holds its 128 distinct mixins, each once");
}

/// What `id` reads to, through `read_owned` and `read` (its parts' texts, its clashes as `field mixins = result`, its
/// verbs) and then its origins' fields as `field by over`: the four lines the earlier version gives, one each.
fn answer_of(files: &[(&str, &str)], id: &str) -> [String; 3] {
    let shown = |texts: Vec<String>, clashes: Vec<String>, verbs: Vec<String>| {
        format!("{texts:?} {clashes:?} {verbs:?}")
    };
    let clash = |c: &scofflaw::Clash| format!("{} {} = {}", c.field, c.mixins.join("+"), c.result);
    let owned = read_owned(&EveryPart, files);
    assert_eq!(owned.faults, [], "faults");
    let owned =
        owned.entries.iter().find(|e| e.id == id).and_then(|e| e.line.as_ref().ok()).expect("it reads");
    let owned_line = shown(
        owned.parts.iter().map(|p| p.text.to_string()).collect(),
        owned.clashes.iter().map(clash).collect(),
        owned.uses.iter().map(|u| u.verb.to_string()).collect(),
    );
    let lent_line = read(&EveryPart, files, |flats| {
        let line =
            flats.entries.iter().find(|e| e.id == id).and_then(|e| e.line.as_ref().ok()).expect("it reads");
        shown(
            line.parts.iter().map(|p| p.text.as_str().to_string()).collect(),
            line.clashes.iter().map(clash).collect(),
            line.uses.iter().map(|u| u.verb.to_string()).collect(),
        )
    });
    let origins = origins_of(&EveryPart, files, id).expect("it has origins");
    let fields: Vec<String> = origins
        .fields
        .iter()
        .map(|f| {
            let over = f.over.as_ref().map_or("-", |over| over.as_str());
            let stacked: Vec<&str> = f.stacked.iter().map(|w| w.as_str()).collect();
            format!("{} {} over {over} {stacked:?}", f.field.as_str(), f.by.as_str())
        })
        .collect();
    [owned_line, lent_line, format!("{fields:?}")]
}

/// `answer_of` held to the line `want` on both paths and the origins `fields`.
fn reads_as(text: &str, stacking: &str, id: &str, line: &str, fields: &str) {
    let mut files = vec![("a.scaffold", text)];
    if !stacking.is_empty() {
        files.push(("stacking.scaffold", stacking));
    }
    let [owned, lent, origins] = answer_of(&files, id);
    assert_eq!(owned, line, "{id} through read_owned");
    assert_eq!(lent, line, "{id} through read");
    assert_eq!(origins, fields, "{id}'s origins");
}

/// Two mixins of a level each take both of the level before, `x` written by the bottom and again by one mixin over it,
/// a taker `t` of both and `b`, from the part's holder, taking `t`; `b` holds `l0a`'s `x: 1` last, as the earlier
/// version's list of every copy does, and not `l1a`'s `x: 2` that a patch kept at its first place would leave over it
/// (the pin of which copy a patch is kept at).
const ORDER: &str = r#"[
    (id: "a", abstract: true, parts: [P(z: 0)]),
    (id: "l0a", abstract: true, overwrites: [P(x: 1)]),
    (id: "l0b", abstract: true, overwrites: [P(y: 1)]),
    (id: "l1a", abstract: true, with: ["l0a", "l0b"], overwrites: [P(x: 2)]),
    (id: "l1b", abstract: true, with: ["l0a", "l0b"]),
    (id: "t", abstract: true, with: ["l1a", "l1b"]),
    (id: "b", from: "a", with: ["t"]),
    (id: "c", from: "a", with: ["l1a", "l1b"]),
]"#;
const ORDER_LINES: [(&str, &str); 2] = [
    ("b", r#"["P(z: 0, x: 1, y: 1)"] [] []"#),
    ("c", r#"["P(z: 0, x: 1, y: 1)"] ["x l1a+l1b = 1", "y l1a+l1b = 1"] []"#),
];
const ORDER_FIELDS: &str = r#"["x l0a over l1a []", "y l0b over l0b []"]"#;

#[test]
fn a_patch_reached_by_two_paths_stands_over_a_nearer_mixins_write_as_its_last_copy_does() {
    for (id, line) in ORDER_LINES {
        reads_as(ORDER, "", id, line, ORDER_FIELDS);
    }
}

/// `m1` and `m2` each overwrite `P` the same way: two patches of two distinct mixins, each applied.
const TWINS: &str = r#"[
    (id: "a", abstract: true, parts: [P(z: 0)]),
    (id: "m1", abstract: true, overwrites: [P(x: 1)]),
    (id: "m2", abstract: true, overwrites: [P(x: 1)]),
    (id: "t", abstract: true, with: ["m1", "m2"]),
    (id: "b", from: "a", with: ["t"]),
]"#;

#[test]
fn two_distinct_mixins_giving_one_patch_each_apply_it_each() {
    // The origins name both: `m2`'s write stands over `m1`'s, as when their patches differ.
    reads_as(TWINS, "", "b", r#"["P(z: 0, x: 1)"] [] []"#, r#"["x m2 over m1 []"]"#);
}

/// `l0` reaches `t` by three paths (through `l1a`, directly, through `l1b`), `l1a` writing `x` over it: the copy of
/// `l0`'s patch before the last is the write the last stands over.
const THREE_COPIES: &str = r#"[
    (id: "a", abstract: true, parts: [P(z: 0)]),
    (id: "l0", abstract: true, overwrites: [P(x: 1)]),
    (id: "l1a", abstract: true, with: ["l0"], overwrites: [P(x: 5)]),
    (id: "l1b", abstract: true, with: ["l0"]),
    (id: "t", abstract: true, with: ["l1a", "l0", "l1b"]),
    (id: "b", from: "a", with: ["t"]),
]"#;

#[test]
fn a_patch_reached_by_three_paths_stands_over_its_own_copy_before_the_last() {
    reads_as(THREE_COPIES, "", "b", r#"["P(z: 0, x: 1)"] [] []"#, r#"["x l0 over l0 []"]"#);
}

/// A pending diamond of four levels, each mixin overwriting `x` to `1`, with `Add` over `P.x`: `b` takes the top two,
/// and `d` takes `c`, which takes them and holds the stack's result for the part it lacks.
const RULED: &str = r#"[
    (id: "a", abstract: true, parts: [P(x: 0, z: 0)]),
    (id: "l0a", abstract: true, overwrites: [P(x: 1)]),
    (id: "l0b", abstract: true, overwrites: [P(x: 1)]),
    (id: "l1a", abstract: true, with: ["l0a", "l0b"], overwrites: [P(x: 1)]),
    (id: "l1b", abstract: true, with: ["l0a", "l0b"], overwrites: [P(x: 1)]),
    (id: "l2a", abstract: true, with: ["l1a", "l1b"], overwrites: [P(x: 1)]),
    (id: "l2b", abstract: true, with: ["l1a", "l1b"], overwrites: [P(x: 1)]),
    (id: "l3a", abstract: true, with: ["l2a", "l2b"], overwrites: [P(x: 1)]),
    (id: "l3b", abstract: true, with: ["l2a", "l2b"], overwrites: [P(x: 1)]),
    (id: "c", abstract: true, with: ["l3a", "l3b"]),
    (id: "b", from: "a", with: ["l3a", "l3b"]),
    (id: "d", from: "a", with: ["c"]),
]"#;
const RULES: &str = "[\n (part: \"P\", field: \"x\", rule: Add(cap: 100)),\n]\n";

#[test]
fn a_ruled_pending_diamond_reads_as_it_did_with_every_copy() {
    reads_as(
        RULED,
        RULES,
        "b",
        r#"["P(x: 2, z: 0)"] ["x l3a+l3b = 2"] []"#,
        r#"["x b over a [\"l3a\", \"l3b\"]"]"#,
    );
    reads_as(RULED, RULES, "d", r#"["P(x: 2, z: 0)"] [] []"#, r#"["x d over a [\"c\"]"]"#);
}

/// The same pending diamond, four levels, each mixin holding a verb too, taken by `b` from `a`: the verbs are laid in
/// the order of the mixins' lists, each once.
const WITH_VERBS: &str = r#"[
    (id: "a", abstract: true, parts: [P(x: 0, z: 0)]),
    (id: "l0a", abstract: true, overwrites: [P(f0a: 1)], uses: [(verb: "v0a", do: [Hit(1)])]),
    (id: "l0b", abstract: true, overwrites: [P(f0b: 1)], uses: [(verb: "v0b", do: [Hit(1)])]),
    (id: "l1a", abstract: true, with: ["l0a", "l0b"], overwrites: [P(f1a: 1)], uses: [(verb: "v1a", do: [Hit(1)])]),
    (id: "l1b", abstract: true, with: ["l0a", "l0b"], overwrites: [P(f1b: 1)], uses: [(verb: "v1b", do: [Hit(1)])]),
    (id: "l2a", abstract: true, with: ["l1a", "l1b"], overwrites: [P(f2a: 1)], uses: [(verb: "v2a", do: [Hit(1)])]),
    (id: "l2b", abstract: true, with: ["l1a", "l1b"], overwrites: [P(f2b: 1)], uses: [(verb: "v2b", do: [Hit(1)])]),
    (id: "l3a", abstract: true, with: ["l2a", "l2b"], overwrites: [P(f3a: 1)], uses: [(verb: "v3a", do: [Hit(1)])]),
    (id: "l3b", abstract: true, with: ["l2a", "l2b"], overwrites: [P(f3b: 1)], uses: [(verb: "v3b", do: [Hit(1)])]),
    (id: "c", abstract: true, with: ["l3a", "l3b"]),
    (id: "b", from: "a", with: ["l3a", "l3b"]),
    (id: "d", from: "a", with: ["c"]),
]"#;

#[test]
fn a_pending_diamond_whose_mixins_hold_verbs_reads_as_it_did_with_every_copy() {
    let fields = [
        "f3a l3a over a",
        "f2a l2a over l2a",
        "f1a l1a over l1a",
        "f0a l0a over l0a",
        "f0b l0b over l0b",
        "f1b l1b over l1b",
        "f2b l2b over l2b",
        "f3b l3b over a",
    ];
    let fields: Vec<String> = fields.iter().map(|f| format!("{f} []")).collect();
    let clashes: Vec<String> =
        ["f0a", "f0b", "f1a", "f1b", "f2a", "f2b"].iter().map(|f| format!("{f} l3a+l3b = 1")).collect();
    let text = "P(x: 0, z: 0, f0a: 1, f0b: 1, f1a: 1, f1b: 1, f2a: 1, f2b: 1, f3a: 1, f3b: 1)";
    let verbs = r#"["v3a", "v2a", "v1a", "v0a", "v0b", "v1b", "v2b", "v3b"]"#;
    let line = format!("[{text:?}] {clashes:?} {verbs}");
    reads_as(WITH_VERBS, "", "b", &line, &format!("{fields:?}"));
}

/// The fault of an entry `id` whose line takes more distinct mixins than the default cap of 128
/// (`Limits::line_mixins`).
const LINE_TOO_WIDE: &str = "takes more distinct mixins than the limit of 128 (Limits::line_mixins)";

/// `count` abstract leaf mixins `n0` to `n{count-1}`, one entry each.
fn leaves(count: usize) -> String {
    (0..count).map(|i| format!("(id: \"n{i}\", abstract: true),\n")).collect()
}

/// The names `n{from}` to `n{to-1}` as the body of a `with` list.
fn names(from: usize, to: usize) -> String {
    (from..to).map(|i| format!("\"n{i}\"")).collect::<Vec<_>>().join(", ")
}

/// Where a line of `line_of` ends: at the cap, past it by its last entry, or past it by its last entry, made abstract
/// and taken.
#[derive(Clone, Copy, PartialEq)]
enum LineEnd {
    At,
    Past,
    PastAndTaken,
}

/// The entries of a line of `line_of` over 128 or 129 leaves: for each `LineEnd`, `e1` takes `n0` to `n63` and its
/// child `e2` takes `n64` to `n127` (the line's 128, at the cap); for `Past` and `PastAndTaken`, `e2`'s child `e3`
/// takes `n128`, the 129th; and for `PastAndTaken`, `e3` is abstract and an entry `t` takes it. So two entries for
/// `At`, three for `Past`, four for `PastAndTaken`.
fn line_of(end: LineEnd) -> String {
    let past = end != LineEnd::At;
    let mut text = format!("[\n{}", leaves(if past { 129 } else { 128 }));
    text.push_str(&format!("(id: \"e1\", with: [{}], parts: [K(x: 1)]),\n", names(0, 64)));
    text.push_str(&format!("(id: \"e2\", from: \"e1\", with: [{}]),\n", names(64, 128)));
    if past {
        let top = if end == LineEnd::PastAndTaken { ", abstract: true" } else { "" };
        text.push_str(&format!("(id: \"e3\"{top}, from: \"e2\", with: [\"n128\"]),\n"));
    }
    if end == LineEnd::PastAndTaken {
        text.push_str("(id: \"t\", with: [\"e3\"]),\n");
    }
    text.push(']');
    text
}

#[test]
fn a_line_of_a_hundred_and_twenty_eight_mixins_reads_and_a_hundred_and_twenty_nine_faults_the_last_entry() {
    // `e2`'s line holds 128 distinct mixins, at the cap: clean.
    let text = line_of(LineEnd::At);
    let read = read_with(Limits::default(), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert!(read.entries.iter().all(|e| e.line.is_ok()), "128 distinct mixins are within the limit of 128");

    // 129: `e3` alone faults; `e1` and `e2`, above it in the line, read.
    let text = line_of(LineEnd::Past);
    let read = read_with(Limits::default(), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    let what = fault(&read, "e3");
    assert_eq!(what, &format!("e3 {LINE_TOO_WIDE}"));
    assert_eq!(faulted_ids(&read), ["e3"], "only the entry whose line passes the cap faults");
}

#[test]
fn a_taker_of_an_entry_past_the_line_cap_faults_with_its_fault() {
    let text = line_of(LineEnd::PastAndTaken);
    let read = read_with(Limits::default(), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    for id in ["e3", "t"] {
        assert_eq!(fault(&read, id), &format!("e3 {LINE_TOO_WIDE}"), "{id}");
    }
    assert!(clean(&read, "e1") && clean(&read, "e2"), "the entries above the line's last read");
}

#[test]
fn a_line_of_four_mixins_faults_at_a_cap_of_three() {
    let text = format!("[\n{}(id: \"b\", with: [{}], parts: [K(x: 1)]),\n]", leaves(4), names(0, 4));
    let read = read_with(limit(|l| l.line_mixins = 3), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    let what = fault(&read, "b");
    assert_eq!(what, "b takes more distinct mixins than the limit of 3 (Limits::line_mixins)");
    let text = format!("[\n{}(id: \"b\", with: [{}], parts: [K(x: 1)]),\n]", leaves(3), names(0, 3));
    let read = read_with(limit(|l| l.line_mixins = 3), &[("a.scaffold", &text)]);
    assert!(clean(&read, "b"), "3 distinct mixins are within the limit of 3");
}

/// The `Takers` shapes and the mixins a read of each adds into a set at 40 takers (`added_count_for_tests`; what it
/// counts is in the module doc of `src/flatten/layer.rs`). The bound these hold is `Taken`'s doc's. In
/// `x.lacking_in(y)` below, `x` and `y` are the sets of `take_all`, `mine` the taker's and `theirs` the one taken: the
/// mixins of `x` that `y` lacks. One nest of 100 leaves adds 237: 100 for the leaves' own sets, 98 as the two mixins
/// over them take theirs (63 and 35), 2 for those two mixins' own sets, and 37 copied for the top's union of the two. A
/// top's own set is made at the first taker that takes it, one more. By `Reach`:
/// - `Takers`: the nest, and the top's set; a taker takes it whole and adds none;
/// - `TakersMixinFromTop`: the nest, and `m`'s set, the 238th, for the top is only `m`'s parent and its own set is
///   never made; a taker takes `m`'s set whole;
/// - `TakersFromParent` and `TakersSmallThenTop`: the nest, the top's set and the small mixin's set, and each taker
///   adds the one mixin `z`: the taker's set holds `z` alone (its parent's, or the first taken) and the top's set
///   lacks it, so `mine.lacking_in(theirs)` gives `z`, as a layer over the top's set;
/// - `TakersTopThenSmall`: the same count the other way round: the taker's set is the top's and lacks `z`, so
///   `theirs.lacking_in(mine)` gives `z`, as a layer over the top's set;
/// - `TakersSmallThenMixinFromTop`: the nest, `m`'s set and the small mixin's set, and each taker adds two: `z`, which
///   the nest's set that `m`'s parent brings (`fill_gaps`) lacks (`mine.lacking_in(theirs)`), as a layer over it; then
///   `m`, which that layer's set lacks of `m`'s set (`theirs.lacking_in(mine)`), into the same layer by `Layer::add`;
/// - `TakersTwoNests`: two nests of 50 leaves add 198 (50 + 49 each) and their tops' sets 2, and each taker copies
///   one top's whole set of 51 into the other's, as neither rests on the other;
/// - `TakersEightNests`: eight nests of 12 leaves add 184 (12 + 11 each, 8 times) and their tops' sets 8, and each
///   taker unions the eight sets of 13 one after another, copying 7 x 13.
const ADDED_AT_40_TAKERS: [(Reach, usize); 8] = [
    (Reach::Takers, 238),
    (Reach::TakersMixinFromTop, 238),
    (Reach::TakersFromParent, 279),
    (Reach::TakersTopThenSmall, 279),
    (Reach::TakersSmallThenTop, 279),
    (Reach::TakersTwoNests, 2_240),
    (Reach::TakersEightNests, 3_832),
    (Reach::TakersSmallThenMixinFromTop, 319),
];

#[test]
fn the_mixins_added_over_the_takers_shapes_are_held_at_forty_takers() {
    for (reach, added) in ADDED_AT_40_TAKERS {
        let shape = Shape::Reach(reach);
        let name = shape.name();
        let files = shape.files(40);
        let Run::Owned(read) = run(&borrowed(&files), false) else { panic!("read_owned gives a Read") };
        assert!(read.faults.is_empty(), "{name}: {:?}", read.faults);
        assert!(read.entries.iter().all(|e| e.line.is_ok()), "{name}: every entry of the shape reads");
        assert_eq!(scofflaw::added_count_for_tests(), added, "{name}: mixins added at 40 takers");
    }
}

/// The `n` parts `P{from}` to `P{from + n - 1}`, each of one field, as the body of a `parts` list.
fn parts(from: usize, n: usize) -> String {
    (from..from + n).map(|i| format!("P{i}(x: 1)")).collect::<Vec<_>>().join(", ")
}

/// The parts and verbs the clean lines of `read` hold in all.
fn held(read: &Read) -> usize {
    read.entries
        .iter()
        .filter_map(|e| e.line.as_ref().ok())
        .map(|line| line.parts.len() + line.uses.len())
        .sum()
}

/// The fault of an entry `id` whose line holds more than `cap` parts (`Limits::line_parts`).
fn line_too_long(id: &str, cap: usize) -> String {
    format!("{id} has a line of more parts than the limit of {cap} (Limits::line_parts)")
}

/// The fault of an entry `id` flattened once the read is past `cap` parts (`Limits::read_parts`).
fn read_too_long(id: &str, cap: usize) -> String {
    format!("{id} is past the read's limit of {cap} parts (Limits::read_parts)")
}

#[test]
fn a_line_of_parts_at_the_cap_reads_and_one_part_over_faults_the_entry_alone() {
    let text = format!(
        "[(id: \"a\", parts: [{}]), (id: \"b\", parts: [{}]), (id: \"c\", parts: [P0(x: 1)])]",
        parts(0, 4),
        parts(0, 5)
    );
    let read = read_with(limit(|l| l.line_parts = 4), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert!(clean(&read, "a"), "four parts are within the limit of four");
    assert_eq!(fault(&read, "b"), &line_too_long("b", 4));
    assert_eq!(faulted_ids(&read), ["b"], "only the entry whose line passes the cap faults");
}

#[test]
fn a_child_that_adds_to_a_line_at_the_cap_faults_and_its_own_children_with_its_fault() {
    // `p` stands at the cap. `c` adds a fifth part and faults; `g`, its child, faults with `c`'s fault; `k` rewrites
    // a part of `p` and adds none, so it reads.
    let text = format!(
        "[(id: \"p\", parts: [{}]), (id: \"c\", from: \"p\", parts: [P4(x: 1)]), (id: \"g\", from: \"c\"), \
         (id: \"k\", from: \"p\", overwrites: [P0(x: 2)])]",
        parts(0, 4)
    );
    let read = read_with(limit(|l| l.line_parts = 4), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    for id in ["c", "g"] {
        assert_eq!(fault(&read, id), &line_too_long("c", 4), "{id}");
    }
    assert_eq!(faulted_ids(&read), ["c", "g"]);
    assert!(
        clean(&read, "p") && clean(&read, "k"),
        "the line at the cap reads, and so does a child that adds none"
    );
}

#[test]
fn the_parts_mixins_lay_on_a_line_are_held_to_its_cap() {
    // `m1` gives three parts and `m2` two more: a taker of `m1` reads, and a taker of both holds five, past four.
    let text = format!(
        "[(id: \"m1\", abstract: true, parts: [{}]), (id: \"m2\", abstract: true, parts: [{}]), \
         (id: \"one\", with: [\"m1\"]), (id: \"both\", with: [\"m1\", \"m2\"])]",
        parts(0, 3),
        parts(3, 2)
    );
    let read = read_with(limit(|l| l.line_parts = 4), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert_eq!(fault(&read, "both"), &line_too_long("both", 4));
    assert_eq!(faulted_ids(&read), ["both"]);
}

#[test]
fn a_lines_verbs_and_the_overwrites_it_holds_count_as_its_parts() {
    // Two parts and three verbs are five, past four.
    let verbs: Vec<String> = (0..3).map(|i| format!("(verb: \"v{i}\", do: [Hit(1)])")).collect();
    let text = format!(
        "[(id: \"a\", parts: [{}], uses: [{}]), (id: \"b\", parts: [{}], uses: [{}])]",
        parts(0, 2),
        verbs.join(", "),
        parts(0, 2),
        verbs[..2].join(", ")
    );
    let read = read_with(limit(|l| l.line_parts = 4), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert_eq!(fault(&read, "a"), &line_too_long("a", 4));
    assert!(clean(&read, "b"), "two parts and two verbs are within the limit of four");

    // An abstract entry holds each overwrite of a part it lacks for its takers: five held are past four, and
    // four held read; and a taker whose parent has the parts reads with them rewritten, the overwrites held no more.
    for (held, past) in [(5, true), (4, false)] {
        let overwrites: Vec<String> = (0..held).map(|i| format!("P{i}(x: 2)")).collect();
        let text = format!(
            "[(id: \"p\", parts: [{}]), (id: \"m\", abstract: true, overwrites: [{}]), \
             (id: \"t\", from: \"p\", with: [\"m\"])]",
            parts(0, held),
            overwrites.join(", "),
        );
        let read = read_with(limit(|l| l.line_parts = held), &[("a.scaffold", &text)]);
        assert_eq!(faulted_ids(&read), [""; 0], "{held} held overwrites are within the limit of {held}");
        let read = read_with(limit(|l| l.line_parts = 4), &[("a.scaffold", &text)]);
        assert!(read.faults.is_empty(), "{:?}", read.faults);
        if past {
            // `p`'s own five parts are past four too, and it comes first.
            assert_eq!(fault(&read, "m"), &line_too_long("m", 4));
            assert_eq!(faulted_ids(&read), ["p", "m", "t"], "the taker faults with its parent");
        }
    }
}

/// Four entries of two, two, one and no parts, in this order.
const FIVE_PARTS: &str = r#"[
    (id: "a", parts: [P0(x: 1), P1(x: 1)]),
    (id: "b", parts: [P0(x: 1), P1(x: 1)]),
    (id: "c", parts: [P0(x: 1)]),
    (id: "d"),
]"#;

#[test]
fn the_entry_that_carries_the_read_past_its_parts_faults_and_each_entry_after_it() {
    // Five parts in all: at five the read is clean.
    let read = read_with(limit(|l| l.read_parts = 5), &[("a.scaffold", FIVE_PARTS)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert_eq!(faulted_ids(&read), [""; 0], "five parts are within the limit of five");
    assert_eq!(held(&read), 5);

    // At four, `c` carries the read past its cap: it faults, and so does `d` after it, though `d` holds nothing.
    let read = read_with(limit(|l| l.read_parts = 4), &[("a.scaffold", FIVE_PARTS)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    for id in ["c", "d"] {
        assert_eq!(fault(&read, id), &read_too_long(id, 4));
    }
    assert_eq!(faulted_ids(&read), ["c", "d"]);
    assert_eq!(held(&read), 4, "what the read keeps is within its cap");
}

#[test]
fn origins_of_counts_one_line_and_not_the_read() {
    // `c` is past the read's cap of four in a whole read. `origins_of` flattens `c` alone, one part, and gives its
    // origins: the cap bounds what a read flattens, and that read flattens one line.
    let mut schema = Parts::default();
    schema.set_limits(limit(|l| l.read_parts = 4));
    let files = [("a.scaffold", FIVE_PARTS)];
    assert!(faulted(&read_owned(&schema, &files), "c"));
    assert!(origins_of(&schema, &files, "c").is_some());
    // Its own line past the cap has none.
    schema.set_limits(limit(|l| l.read_parts = 1));
    assert!(origins_of(&schema, &files, "a").is_none(), "two parts are past a read of one");
}

#[test]
fn a_parent_flattened_for_its_child_is_counted_once() {
    // `c` comes first and its parent `p` is flattened for it: `p`'s two parts and `c`'s two are four, each line
    // counted once however many entries ask for it.
    let text = r#"[(id: "c", from: "p"), (id: "c2", from: "p"), (id: "p", parts: [P0(x: 1), P1(x: 1)])]"#;
    let read = read_with(limit(|l| l.read_parts = 6), &[("a.scaffold", text)]);
    assert_eq!(faulted_ids(&read), [""; 0], "three lines of two parts are within the limit of six");
    let read = read_with(limit(|l| l.read_parts = 5), &[("a.scaffold", text)]);
    assert_eq!(fault(&read, "c2"), &read_too_long("c2", 5));
    assert_eq!(faulted_ids(&read), ["c2"], "`p` was flattened before `c2`, for `c`");
}

/// A parent `p` of `width` parts and `children` entries `c0` on, each `from` it and nothing more.
fn wide_parent(width: usize, children: usize) -> String {
    let mut text = format!("[\n(id: \"p\", parts: [{}]),\n", parts(0, width));
    for at in 0..children {
        text.push_str(&format!("(id: \"c{at}\", from: \"p\"),\n"));
    }
    text.push(']');
    text
}

#[test]
fn a_wide_parent_under_many_children_faults_instead_of_growing() {
    // Each child holds its parent's whole line, so a parent of 100 parts
    // under 1,000 children is 100,100 parts flattened from a text of under 40 kB, and the product grows with both.
    let text = wide_parent(100, 1_000);
    assert!(text.len() < 40_000, "{} bytes", text.len());
    let unheld = read_with(limit(|l| l.read_parts = usize::MAX), &[("a.scaffold", &text)]);
    assert_eq!(faulted_ids(&unheld), [""; 0]);
    assert_eq!(held(&unheld), 100 * 1_001, "with no cap on the read, every child holds the parent's hundred");

    // Held to 10,000 parts, the parent and its first 99 children read, and each child from `c99` on faults.
    let read = read_with(limit(|l| l.read_parts = 10_000), &[("a.scaffold", &text)]);
    assert!(read.faults.is_empty(), "{:?}", read.faults);
    assert_eq!(held(&read), 10_000, "what the read keeps is within its cap");
    let faulted = faulted_ids(&read);
    assert_eq!(faulted.len(), 901);
    assert_eq!((faulted.first(), faulted.last()), (Some(&"c99"), Some(&"c999")));
    assert_eq!(fault(&read, "c99"), &read_too_long("c99", 10_000));
    assert_eq!(fault(&read, "c999"), &read_too_long("c999", 10_000));
}

/// The best of five times a read of `wide_parent(n, n)` took by `limits`, each read's result handed to `check`.
fn wide_parent_time(n: usize, limits: Limits, check: impl Fn(&Read)) -> std::time::Duration {
    let text = wide_parent(n, n);
    best_of_five_checked(|| read_with(limits, &[("a.scaffold", &text)]), |read| check(&read))
}

#[test]
fn a_read_held_to_its_parts_takes_time_in_line_with_its_input() {
    // A parent as wide as its children are many, at a size and at four times it. Flattened whole, the larger is
    // sixteen times the parts and the work; held to one count of parts, the read flattens up to that count, refuses
    // each child after it at one cost whatever its parent's width, and its time follows its input: four times,
    // under `LINEAR_BOUND`.
    const SMALL: usize = 3_000;
    const CAP: usize = 8 * SMALL;
    let held_to = limit(|l| {
        l.line_parts = 4 * SMALL;
        l.read_parts = CAP;
    });
    let time = |n: usize| {
        wide_parent_time(n, held_to, |read| {
            assert!(read.faults.is_empty(), "{:?}", read.faults);
            assert!(held(read) <= CAP, "{n}: {} parts kept", held(read));
            assert!(faulted(read, &format!("c{}", n - 1)), "{n}: the last child is past the cap");
        })
    };
    let (small, large) = (time(SMALL), time(4 * SMALL));
    let ratio = linear_ratio(small, large);
    assert!(ratio < LINEAR_BOUND, "{SMALL} took {small:?}, {} took {large:?}: {ratio:.1} times", 4 * SMALL);

    // The control: the same shape with neither cap, at sizes that fit in memory, is past the bound, so the ratio is
    // able to fire. (At 750 and 3,000 it read 16.9 times, 0.6 s and 10.4 s in a debug build, and at 12,000 the
    // machine that wrote this ran out of memory: the finding.)
    const UNHELD: usize = 250;
    let unheld = limit(|l| {
        l.line_parts = usize::MAX;
        l.read_parts = usize::MAX;
    });
    let time = |n: usize| {
        wide_parent_time(n, unheld, |read| {
            assert_eq!(held(read), n * (n + 1), "{n}: every child holds the parent's")
        })
    };
    let (small, large) = (time(UNHELD), time(4 * UNHELD));
    let ratio = linear_ratio(small, large);
    assert!(
        ratio >= LINEAR_BOUND,
        "with no cap {UNHELD} took {small:?}, {} took {large:?}: {ratio:.1} times, under the bound",
        4 * UNHELD
    );
}
