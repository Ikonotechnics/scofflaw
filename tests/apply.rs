//! The apply's shapes: every shape the generator (`common/shapes.rs`) builds, read and checked at three
//! small sizes; every shape applied in linear time on `read_owned` and `read`, its ratio under `LINEAR_BOUND` (the one
//! ratio test, `every_apply_shape_is_applied_in_linear_time`); the table of their times, one `#[ignore]` test a family;
//! the two controls that show the ratio the test and the table read can fire; and every shape's whole result written to
//! files (`the_apply_shapes_dumps`, `#[ignore]`), for two builds of `src/` to be compared by.
//!
//! Beside the shapes, the pins of what the apply writes: a `Step` ladder's rungs (`RUNGS`) and the index and not-plain
//! fields a stack refuses or writes (`Q_SIDES`), each read on both sides of `STACK_GROUPS`; the walks a read makes of a
//! part, held as literals (`NOTE_WALKS`, `HELD_WALKS`, `FANOUT_WALKS_HOLDS_OFF`); and `Holds`, its pins of
//! what a span writes and which patches it holds (the tests over `hold_case` and `b_reads_with_m0_laid`) and the
//! seeded differential that holds it to the read that writes every patch at once
//! (`a_read_with_holds_gives_the_answers_and_faults_of_the_read_that_writes_every_patch_at_once`): its files drawn by
//! `seeded_hold_files`, its fixed cases `hold_cases`, and the floor of each kind of input it must reach, `HOLD_KINDS`.
//! The helper that reads a timing twice is tested too (`a_second_reading_spoiled_by_load_is_read_a_third_time`).

#![allow(clippy::panic, clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing)]

mod common;
#[path = "common/shapes.rs"]
mod shapes;

use std::fmt::Write as _;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{LINEAR_BOUND, best_of_five, linear_ratio, off_side, short_of, switch, wide_body};
use scofflaw::{read, read_owned};
use shapes::{
    AXES, Axis, EveryPart, Got, Summary, borrowed, diamond_with_parts, generated, quoted_body, review_inputs,
    review_time, run, shape_time,
};

/// The two sizes a shape is timed at, four apart.
const SMALL: usize = 2_500;
const LARGE: usize = 10_000;

/// The apply's six scan-or-map switches, by name: each a count past which a list is mapped, at or under it scanned.
const SWITCHES: [&str; 6] =
    ["FIELD_LOOKUPS", "LOOKUPS", "STACK_GROUPS", "MAPPED_FIELDS", "TOUCHES", "SEEN_AT"];

/// The three sizes `every_apply_shape_reads_as_it_expects_at_a_small_size` reads each shape at, each with the switches
/// it is past, the rest of `SWITCHES` at or under: the first on the scan side of all six, the second past the four
/// lowest and on the scan side of `TOUCHES` and `SEEN_AT`, the third past all six. The test reads each
/// side from the switch.
const SMALL_SIZES: [(usize, &[&str]); 3] =
    [(4, &[]), (40, &["FIELD_LOOKUPS", "LOOKUPS", "STACK_GROUPS", "MAPPED_FIELDS"]), (128, &SWITCHES)];

/// The shapes the generator builds in each family, held: a family an edit to `scales`
/// empties, shrinks or grows is red in `every_apply_shape_reads_as_it_expects_at_a_small_size` and in the ratio test.
const FAMILY_SHAPES: [(Axis, usize); 7] = [
    (Axis::Parts, 34),
    (Axis::Fields, 32),
    (Axis::Verbs, 12),
    (Axis::Drops, 5),
    (Axis::Rules, 38),
    (Axis::Entries, 49),
    (Axis::Nest, 14),
];

/// The shapes the generator builds in all, held beside `FAMILY_SHAPES` (D17).
const TOTAL_SHAPES: usize = 184;

/// The shapes `FAMILY_SHAPES` holds for `axis`.
fn family_shapes(axis: Axis) -> usize {
    FAMILY_SHAPES.iter().find(|(a, _)| *a == axis).map_or(0, |&(_, n)| n)
}

/// The two sizes the ratio test and, unless `SIZES` names others, the table and the controls time at: `SMALL` and
/// `LARGE` in a release build. In a debug build (`debug_assertions`) a sixteenth and a quarter of `LARGE`, still four
/// apart, so that each family's run of the ratio test stays under 60 s (an earlier run found it unkept: the `rules`
/// family took 86.9 s in debug at the release sizes). The controls read at the same sizes, so
/// the quadratic one shows the ratio able to fire there too.
#[cfg(not(debug_assertions))]
const RATIO_SIZES: (usize, usize) = (SMALL, LARGE);
#[cfg(debug_assertions)]
const RATIO_SIZES: (usize, usize) = (LARGE / 16, LARGE / 4);

/// The variable that sets the two sizes the table and the controls time at, `small,large` (`10000,40000`), in place of
/// `RATIO_SIZES`: the table read again at larger sizes beside the controls at the same. The ratio test's sizes are its
/// own and never read it.
const SIZES: &str = "SCOFFLAW_APPLY_SIZES";

/// The comma separated sizes the environment variable `var` holds, `None` when it is unset.
fn env_sizes(var: &str) -> Option<Vec<usize>> {
    let set = std::env::var_os(var)?.to_string_lossy().into_owned();
    Some(set.split(',').map(|n| n.trim().parse().unwrap_or_else(|e| panic!("{var}={set}: {e}"))).collect())
}

/// The sizes `SIZES` names, else `RATIO_SIZES`.
fn sizes() -> (usize, usize) {
    let Some(read) = env_sizes(SIZES) else { return RATIO_SIZES };
    match read[..] {
        [small, large] if small > 0 && large > small => (small, large),
        _ => panic!("{SIZES}={read:?}: two sizes, the second the larger"),
    }
}

/// The times `time` gave at `small` and `large`, and the ratio of the second to the first.
fn ratio_at(
    (small, large): (usize, usize),
    mut time: impl FnMut(usize) -> Duration,
) -> (Duration, Duration, f64) {
    let small = time(small);
    let large = time(large);
    (small, large, linear_ratio(small, large))
}

/// `ratio_at` the sizes `sizes` gives.
fn ratio_of(time: impl FnMut(usize) -> Duration) -> (Duration, Duration, f64) {
    ratio_at(sizes(), time)
}

/// A cost quadratic in `n`: every pair of `0..n`.
fn quadratic(n: usize) -> usize {
    let mut acc = 0_usize;
    for i in 0..n {
        for j in 0..n {
            acc = acc.wrapping_add(black_box(i ^ j));
        }
    }
    acc
}

/// A cost linear in `n`: `4_000 * n` steps.
fn linear(n: usize) -> usize {
    let mut acc = 0_usize;
    for i in 0..n * 4_000 {
        acc = acc.wrapping_add(black_box(i));
    }
    acc
}

#[test]
fn a_quadratic_cost_reads_at_or_past_the_bound() {
    // The ratio the table and the ratio test take (`ratio_at`) is able to fire: a cost of every pair of `n` reads
    // sixteen times for four times `n`, at or past `LINEAR_BOUND`.
    let (small, large, ratio) = ratio_of(|n| best_of_five(|| quadratic(n)));
    println!("quadratic at {:?}: {small:?} then {large:?}: {ratio:.1} times", sizes());
    assert!(ratio >= LINEAR_BOUND, "quadratic: {small:?} then {large:?}: {ratio:.1} times");
}

#[test]
fn a_linear_cost_reads_under_the_bound() {
    // And it does not fire on a cost linear in `n`, which reads four times.
    let (small, large, ratio) = ratio_of(|n| best_of_five(|| linear(n)));
    println!("linear at {:?}: {small:?} then {large:?}: {ratio:.1} times", sizes());
    assert!(ratio < LINEAR_BOUND, "linear: {small:?} then {large:?}: {ratio:.1} times");
}

/// The kinds the product never builds, each refused by the format, as a file and the fault its entry `b` gets.
const REFUSED_KINDS: [(&str, &str, &str); 3] = [
    (
        "a part written twice by one entry",
        "[\n    (id: \"b\", parts: [P0(x: 0), P0(x: 1)]),\n]",
        "writes the part P0 twice",
    ),
    (
        "an overwrite of one part written twice by one entry (`same` and `small`)",
        concat!(
            "[\n    (id: \"a\", parts: [Wide(x: 0)]),\n",
            "    (id: \"b\", from: \"a\", overwrites: [Wide(x: 0), Wide(x: 1)]),\n]",
        ),
        "overwrites Wide twice",
    ),
    (
        "a mixin that is not abstract",
        "[\n    (id: \"m\", parts: [P0(x: 1)]),\n    (id: \"b\", with: [\"m\"]),\n]",
        "which is not abstract",
    ),
];

/// The first fault `files` read to through `read_owned`, a file's or an entry's.
fn fault_of(files: &[(&str, &str)]) -> Option<String> {
    run(files, false).got().fault
}

#[test]
fn every_apply_shape_reads_as_it_expects_at_a_small_size() {
    // Each shape read through both paths at each of `SMALL_SIZES` reads to what it carries, each size on the side of
    // each switch `SMALL_SIZES` gives it, read from the switch. Each combination left out as refused is refused, with
    // the fault its reason names; and each kind the product never builds is refused so. The counts by family are what
    // the table times, each held to `FAMILY_SHAPES` and their total to `TOTAL_SHAPES`.
    let mut wrong: Vec<String> = SMALL_SIZES
        .iter()
        .flat_map(|&(n, past)| {
            SWITCHES.iter().filter_map(move |&name| off_side(n, name, past.contains(&name)))
        })
        .collect();
    let mut counts = String::new();
    let mut total = 0;
    for axis in AXES {
        let (built, left) = generated(axis);
        total += built.len();
        if built.len() != family_shapes(axis) {
            wrong.push(format!(
                "{axis:?}: {} shapes built, FAMILY_SHAPES holds {}",
                built.len(),
                family_shapes(axis)
            ));
        }
        let refused = left.iter().filter(|l| l.refused.is_some()).count();
        let _ = write!(
            counts,
            "{axis:?} {} built, {refused} left out as refused, {} as naming nothing; ",
            built.len(),
            left.len() - refused
        );
        for shape in &built {
            for (n, _) in SMALL_SIZES {
                let files = shape.files(n);
                let files = borrowed(&files);
                for (path, lent) in [("read_owned", false), ("read", true)] {
                    if let Err(what) = shape.check(n, path, &run(&files, lent).got()) {
                        wrong.push(what);
                    }
                }
            }
        }
        for l in &left {
            let Some(said) = l.refused else { continue };
            match fault_of(&borrowed(&l.shape.files(4))) {
                Some(fault) if fault.contains(said) => {}
                other => wrong.push(format!(
                    "{} is left out as refused ({said}) but reads to {other:?}",
                    l.shape.name()
                )),
            }
        }
    }
    for (kind, text, said) in REFUSED_KINDS {
        match fault_of(&[("shape.scaffold", text)]) {
            Some(fault) if fault.contains(said) => {}
            other => wrong.push(format!("{kind}: left out as refused ({said}) but reads to {other:?}")),
        }
    }
    println!("{total} shapes: {counts}");
    if total != TOTAL_SHAPES {
        wrong.push(format!("{total} shapes built in all, TOTAL_SHAPES holds {TOTAL_SHAPES}"));
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// `text` as a RON string literal.
fn ron_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A file in which `n` fields of `Wide` are ruled by a `Step` ladder `"n"`, `"u"`, `rung` (neutral `"n"`) and every
/// field's two mixins give `"u"`, so the field stacks to the top rung, `rung`: `a` holds `Wide` at `"u"`, and the taker
/// `b`, from `a`, takes the mixins (`pending` false: it holds the part, shape (h) of `common/shapes.rs`), or takes `c`,
/// abstract, which takes them (`pending` true: `c` holds the stack for a part still to come, shape (i)).
fn rung_files(rung: &str, n: usize, pending: bool) -> Vec<(String, String)> {
    let wide = format!("Wide({})", quoted_body(n, "u"));
    let taker = if pending {
        "    (id: \"c\", abstract: true, with: [\"m1\", \"m2\"]),\n    (id: \"b\", from: \"a\", with: [\"c\"]),\n"
    } else {
        "    (id: \"b\", from: \"a\", with: [\"m1\", \"m2\"]),\n"
    };
    let shape = format!(
        "[\n    (id: \"a\", parts: [{wide}]),\n    (id: \"m1\", abstract: true, overwrites: [{wide}]),\n    \
         (id: \"m2\", abstract: true, overwrites: [{wide}]),\n{taker}]"
    );
    let ladder = format!("[{}, {}, {}]", ron_string("\"n\""), ron_string("\"u\""), ron_string(rung));
    let rules: String = (0..n)
        .map(|i| {
            format!(
                "    (part: \"Wide\", field: \"f{i}\", rule: Step(ladder: {ladder}, neutral: {})),\n",
                ron_string("\"n\"")
            )
        })
        .collect();
    vec![("shape.scaffold".to_string(), shape), ("stacking.scaffold".to_string(), format!("[\n{rules}]"))]
}

/// The rungs `a_ladder_rung_that_is_a_word_is_written_as_one_write_after_another` reads, words first (`fields::word`):
/// a quoted string with a `,` and a `:` in it, a bracketed value, a named one, a tuple, a
/// char, a quoted string ending in a `/` and a plain word; then a raw string (a departure the decoder refuses), a
/// field's name and value, a `,` outside any bracket, a comment after the value or before it, a space before or after,
/// a last `/`, and a line comment taking the `,` after it.
const RUNGS: [&str; 16] = [
    "\"a, b: 1\"",
    "[1, 2]",
    "Some(3)",
    "(1, 2)",
    "'x'",
    "\"it's \\\"q\\\" /\"",
    "-",
    "r#\"q\"#",
    "x: y",
    "a, b",
    "x /* c */",
    "/* c */ x",
    " x",
    "x ",
    "a/",
    "x // c",
];

/// How many of `RUNGS` are words, the first so many, each read as written at both sizes on both sides.
const RUNGS_READ: usize = 7;

/// How many of `RUNGS` are not, the rest, each refused when the stacking file is read.
const RUNGS_REFUSED: usize = 9;

/// The stacking file's fault on each rule of a ladder `"n"`, `"u"` and a rung of `RUNGS` that is not a word, in the
/// order of `RUNGS` past its first `RUNGS_READ`: the text the read gives, held as written here, not rebuilt in the
/// code's format.
const RUNG_FAULTS: [&str; RUNGS_REFUSED] = [
    r##"stacking.scaffold: the ladder ["\"n\"", "\"u\"", "r#\"q\"#"] holds r#"q"#, which is not one word"##,
    r##"stacking.scaffold: the ladder ["\"n\"", "\"u\"", "x: y"] holds x: y, which is not one word"##,
    r##"stacking.scaffold: the ladder ["\"n\"", "\"u\"", "a, b"] holds a, b, which is not one word"##,
    r##"stacking.scaffold: the ladder ["\"n\"", "\"u\"", "x /* c */"] holds x /* c */, which is not one word"##,
    r##"stacking.scaffold: the ladder ["\"n\"", "\"u\"", "/* c */ x"] holds /* c */ x, which is not one word"##,
    r##"stacking.scaffold: the ladder ["\"n\"", "\"u\"", " x"] holds  x, which is not one word"##,
    r##"stacking.scaffold: the ladder ["\"n\"", "\"u\"", "x "] holds x , which is not one word"##,
    r##"stacking.scaffold: the ladder ["\"n\"", "\"u\"", "a/"] holds a/, which is not one word"##,
    r##"stacking.scaffold: the ladder ["\"n\"", "\"u\"", "x // c"] holds x // c, which is not one word"##,
];

/// The fields `a_ladder_rung_that_is_a_word_is_written_as_one_write_after_another` rules, each a group of the stack,
/// and whether that many are past `STACK_GROUPS`: at or under it a field at a time, past it one walk and one patch.
/// `rung_files(_, n, _)` rules `n` fields and gives no other, so its groups are `n`.
const LADDER_FIELDS: [(usize, bool); 2] = [(3, false), (12, true)];

#[test]
fn a_ladder_rung_that_is_a_word_is_written_as_one_write_after_another() {
    // The stack's single write and its one patch (`Values::write`; `fields::word`): the part `b`
    // reads to is the same text whether its ruled fields are stacked and written a field at a time (the first of
    // `LADDER_FIELDS`, at or under `STACK_GROUPS`) or by one walk and one patch (the second, past it), each side read
    // from the switch, each field the rung's text, for every rung that is a word; and a ladder with a rung that is not
    // one is refused when the stacking file is read, its fault on each rule the one `RUNG_FAULTS` holds for it, at both
    // sizes. Each rung's side is held by its place in `RUNGS` (the first `RUNGS_READ` words, the rest not), and so is
    // each count: a change that moves one rung across, refuses every rung, or none, is red.
    for (n, past) in LADDER_FIELDS {
        assert_eq!(off_side(n, "STACK_GROUPS", past), None, "the ladder's {n} fields");
    }
    let (mut wrong, mut read, mut refused) = (Vec::new(), 0, 0);
    for (at, rung) in RUNGS.into_iter().enumerate() {
        let fault = at.checked_sub(RUNGS_READ).and_then(|i| RUNG_FAULTS.get(i)).copied();
        let (mut as_written, mut faulted) = (true, fault.is_some());
        for pending in [false, true] {
            for (n, _) in LADDER_FIELDS {
                let (faults, line) = entry_of(&borrowed(&rung_files(rung, n, pending)), false, "b");
                let parts = line.map(|(parts, _)| parts);
                let fields: Vec<String> = (0..n).map(|i| format!("f{i}: {rung}")).collect();
                as_written &= faults.is_empty() && parts == Ok(vec![format!("Wide({})", fields.join(", "))]);
                faulted &= fault.is_some_and(|fault| faults == vec![fault; n]);
                if !as_written && !faulted {
                    wrong
                        .push(format!("rung {rung:?}, pending {pending}, {n} fields: {faults:?}, {parts:?}"));
                }
            }
        }
        if (at < RUNGS_READ && !as_written) || (at >= RUNGS_READ && !faulted) {
            let side = if at < RUNGS_READ { "read as written" } else { "refused" };
            wrong.push(format!("rung {rung:?}, at {at} in RUNGS, is not {side}"));
        }
        read += usize::from(as_written);
        refused += usize::from(faulted);
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    assert_eq!((read, refused), (RUNGS_READ, RUNGS_REFUSED), "rungs read as written, rungs refused");
}

/// The sizes of `Q` the index and not-plain tests read (`index_field_files`, `not_plain_files`), each with whether the
/// stack's groups are past `STACK_GROUPS`, the first at or under it and the second past it. Each test derives its
/// groups from `q` as its file builds them, as `tests/schema.rs` derives `cs + 2`.
const Q_SIDES: [(usize, bool); 2] = [(1, false), (6, true)];

/// `alias.with.m2m1`: `m1` writes `P(a: 1)` and `m2` the tuple `P(5, 6)`, each beside a `Q` of
/// `q` fields, `b` takes `m2` then `m1`, so its `P` is `m1`'s, all named, and the stacking file rules `P.0` and `P.1`
/// by `Add`. The stack groups `P`'s three fields and `Q`'s `q`.
fn index_field_files(q: usize) -> Vec<(String, String)> {
    let q: String = (0..q).map(|i| format!("x{i}: 1")).collect::<Vec<_>>().join(", ");
    let shape = format!(
        "[\n (id: \"m1\", abstract: true, parts: [P(a: 1), Q({q})]),\n (id: \"m2\", abstract: true, parts: [P(5, 6), \
         Q({q})]),\n (id: \"b\", with: [\"m2\", \"m1\"]),\n]\n"
    );
    let rules = "[\n (part: \"P\", field: \"0\", rule: Add(cap: 400)),\n (part: \"P\", field: \"1\", rule: Add(cap: \
                 400)),\n]\n";
    vec![("f.scaffold".to_string(), shape), ("stacking.scaffold".to_string(), rules.to_string())]
}

#[test]
fn an_index_field_appended_to_a_part_of_named_fields_is_a_fault_on_its_entry() {
    // (2026-12-01) A stack appends no field whose name the walk would not
    // read back as that name, so `b`'s `P.0`, an index the part of named fields lacks, is a fault on `b`, the same on
    // both sides of `STACK_GROUPS`, each side read from the switch: the first of `Q_SIDES`, at or under it, where the
    // small side wrote `P(a: 1, 6)`, and the second, past it, where the big side wrote `P(a: 1, 0: 5, 1: 6)`,
    // through both paths; neither text decodes.
    for (q, past) in Q_SIDES {
        // `P`'s three fields (`P(a: 1)` laid over `P(5, 6)` with `P.0` and `P.1` ruled) and `Q`'s `q`.
        let groups = q + 3;
        assert_eq!(off_side(groups, "STACK_GROUPS", past), None, "{groups} groups");
        let files = index_field_files(q);
        let files = borrowed(&files);
        for (path, lent) in [("read_owned", false), ("read", true)] {
            assert_eq!(
                run(&files, lent).got().fault.as_deref(),
                Some("b: b stacks P.0: 0 is not a field's name, so it cannot be appended to the part"),
                "{groups} groups through {path}"
            );
        }
    }
}

/// (`rows/hand2.hex`) `m1` writes `P(mid)` and `m3` the unit-like `P()`, each
/// beside a `Q` of `q` fields, `b` takes both and `own` is what `b` writes itself, and the stacking file rules `P.0`:
/// `P`, as `m3` left it, lacks the index `0`, so the stack's write of it is the refusal.
fn kept_index_files(q: usize, own: &str) -> Vec<(String, String)> {
    let q: String = (0..q).map(|i| format!("x{i}: 1")).collect::<Vec<_>>().join(", ");
    let shape = format!(
        "[\n (id: \"m1\", abstract: true, parts: [P(mid), Q({q})]),\n (id: \"m3\", abstract: true, parts: [P(), \
         Q({q})]),\n (id: \"b\", with: [\"m1\", \"m3\"]{own}),\n]\n"
    );
    let rules = "[\n (part: \"P\", field: \"0\", rule: Step(ladder: [\"lo\", \"mid\", \"hi\"], neutral: \"lo\")),\n]\n";
    vec![("f.scaffold".to_string(), shape), ("stacking.scaffold".to_string(), rules.to_string())]
}

#[test]
fn an_index_field_is_a_fault_only_where_the_entry_keeps_the_part_it_would_be_appended_to() {
    // The refusal of `P.0` stands where `b`'s `P` is what the
    // stack wrote into (nothing of its own, or an overwrite of the part, which needs it), and goes where `b` writes
    // `P` whole (`P(hi)`, as the earlier version reads it) or drops it, each side of `STACK_GROUPS` read from the
    // switch (`P.0` and `Q`'s `q` fields: two groups, and seven), through both paths.
    let fault = Some("b: b stacks P.0: 0 is not a field's name, so it cannot be appended to the part");
    for (q, past) in Q_SIDES {
        assert_eq!(off_side(q + 1, "STACK_GROUPS", past), None, "{} groups", q + 1);
        let tail = format!("Q({})", (0..q).map(|i| format!("x{i}: 1")).collect::<Vec<_>>().join(", "));
        let kept = |parts: usize, tail: &str| Summary { parts, clashes: q, verbs: 0, tail: tail.to_string() };
        // What `b` writes itself, and what it reads to: a fault, or its parts, the clashes of `Q`'s fields and the end.
        let cases = [
            (", parts: [P(hi)]", None, kept(2, "P(hi)")),
            (", drop: [\"P\"]", None, kept(1, &tail)),
            (", overwrites: [P(w: 1)]", fault, kept(0, "")),
            ("", fault, kept(0, "")),
        ];
        for (own, want, summary) in cases {
            let files = kept_index_files(q, own);
            let files = borrowed(&files);
            for (path, lent) in [("read_owned", false), ("read", true)] {
                let got = run(&files, lent).got();
                assert_eq!(got.fault.as_deref(), want, "b writes `{own}`, {} groups through {path}", q + 1);
                if want.is_none() {
                    assert_eq!(
                        got.b.as_ref(),
                        Some(&summary),
                        "b writes `{own}`, {} groups through {path}",
                        q + 1
                    );
                }
            }
        }
    }
}

/// `m1` writes `P(f0: 1)` and `m2` the unit `P`, each beside a `Q` of `q` fields, `b` takes both, and the stacking file
/// rules `P.f0` by `Add`: the part `b` keeps has no fields to write it into.
fn unit_part_files(q: usize) -> Vec<(String, String)> {
    let q: String = (0..q).map(|i| format!("x{i}: 1")).collect::<Vec<_>>().join(", ");
    let shape = format!(
        "[\n (id: \"m1\", abstract: true, parts: [P(f0: 1), Q({q})]),\n (id: \"m2\", abstract: true, parts: [P, \
         Q({q})]),\n (id: \"b\", with: [\"m1\", \"m2\"]),\n]\n"
    );
    let rules = "[\n (part: \"P\", field: \"f0\", rule: Add(cap: 400)),\n]\n";
    vec![("f.scaffold".to_string(), shape), ("stacking.scaffold".to_string(), rules.to_string())]
}

#[test]
fn a_ruled_field_of_a_part_the_walk_reads_no_field_of_is_the_writes_fault_on_both_sides_of_the_stack_groups()
{
    // The stack's own fault `the part's walk refused its text` is for a part the
    // walk read no text of after `Values::writes` held for its field, which no input reaches; a unit part is one the
    // walk refuses a field of, so `writes` is false for `P.f0` and the write a field gives the fault, `the part has no
    // fields`, on both sides, each side read from the switch (`P.f0` and `Q`'s `q` fields).
    for (q, past) in Q_SIDES {
        assert_eq!(off_side(q + 1, "STACK_GROUPS", past), None, "{} groups", q + 1);
        let files = unit_part_files(q);
        let files = borrowed(&files);
        for (path, lent) in [("read_owned", false), ("read", true)] {
            assert_eq!(
                run(&files, lent).got().fault.as_deref(),
                Some("b: b stacks P.f0: the part has no fields"),
                "{} groups through {path}",
                q + 1
            );
        }
    }
}

/// An entry's line as `entries_read!` makes it: its parts' texts and its clashes' count, or its fault.
type EntryLine = Result<(Vec<String>, usize), String>;

/// Every fault of a read, `file: what`, and one entry's line.
type EntryRead = (Vec<String>, EntryLine);

/// Every entry of a read, by id, in the read's order, each with its line.
type EntriesRead = Vec<(String, EntryLine)>;

/// The faults and every entry of a read's `faults` and `entries`, of `read_owned`'s types or `read`'s, `text` giving a
/// part's text: one body for the two, whose types differ (as `got_of!` in `common/shapes.rs`).
macro_rules! entries_read {
    ($faults:expr, $entries:expr, $text:expr) => {{
        let fault = |f: &scofflaw::Fault| format!("{}: {}", f.file, f.what);
        (
            $faults.iter().map(fault).collect::<Vec<String>>(),
            $entries
                .iter()
                .map(|e| {
                    let line = e
                        .line
                        .as_ref()
                        .map(|line| (line.parts.iter().map($text).collect(), line.clashes.len()));
                    (e.id.to_string(), line.map_err(ToString::to_string))
                })
                .collect::<EntriesRead>(),
        )
    }};
}

/// `files` read through `read_owned` (`lent` false) or `read`: its faults and every entry (`EntriesRead`).
fn reads_of(files: &[(&str, &str)], lent: bool) -> (Vec<String>, EntriesRead) {
    if lent {
        read(&EveryPart, files, |flats| {
            entries_read!(flats.faults, flats.entries, |p: &scofflaw::PartText<'_>| p
                .text
                .as_str()
                .to_string())
        })
    } else {
        let read = read_owned(&EveryPart, files);
        entries_read!(read.faults, read.entries, |p: &scofflaw::KeptPart| p.text.to_string())
    }
}

/// `files` read through `read_owned` (`lent` false) or `read`, and the entry `id` of it (`EntryRead`): the one read of
/// both paths that `reads_as`, `entry_fault_of`, `walks_of` and the ladder test share.
fn entry_of(files: &[(&str, &str)], lent: bool, id: &str) -> EntryRead {
    let (faults, entries) = reads_of(files, lent);
    let (_, line) =
        entries.into_iter().find(|(read, _)| read == id).unwrap_or_else(|| panic!("{id} is read"));
    (faults, line)
}

/// The entry `id` of `files` read through `read_owned` and `read`: no fault of the read's on either path (`faults`: a
/// whole file's, a second id's, a stacking rule's), and its parts the texts `want`, each as written in the test that
/// holds it. `label` names the case in a failure's message.
fn reads_as(files: &[(String, String)], id: &str, label: &str, want: &[&str]) {
    for (path, lent) in [("read_owned", false), ("read", true)] {
        let (faults, line) = entry_of(&borrowed(files), lent, id);
        assert_eq!(faults, Vec::<String>::new(), "{label}, {path}: faults");
        let want = want.iter().map(ToString::to_string).collect();
        assert_eq!(line.map(|(parts, _)| parts), Ok(want), "{label}, {path}: {id}'s parts");
    }
}

/// The words that are not plain `a_word_that_is_not_plain_is_stacked_over_a_tuple_element_and_a_named_field` stacks:
/// a quoted string with a `,` and a `:` in it, a char and a bracketed value, each with the texts of `b`'s `T` and `N`
/// where it is the top rung, as written here.
const NOT_PLAIN: [(&str, [&str; 2]); 3] = [
    ("\"a, b: 1\"", ["T(\"a, b: 1\", 1)", "N(a: \"a, b: 1\")"]),
    ("'x'", ["T('x', 1)", "N(a: 'x')"]),
    ("[1, 2]", ["T([1, 2], 1)", "N(a: [1, 2])"]),
];

/// `m1` and `m2` each write the tuple `T("u", 1)`, the named `N(a: "u")` and `Q` of `q`
/// fields, `b` takes both, and the stacking file rules `T.0` and `N.a` by a `Step` ladder `"n"`, `"u"`, `rung`
/// (neutral `"n"`), so each stacks to the top rung, `rung`. The stack's groups are `T`'s two fields, `N.a` and `Q`'s
/// `q`.
fn not_plain_files(rung: &str, q: usize) -> Vec<(String, String)> {
    let q: String = (0..q).map(|i| format!("x{i}: 1")).collect::<Vec<_>>().join(", ");
    let parts = format!("T(\"u\", 1), N(a: \"u\"), Q({q})");
    let shape = format!(
        "[\n (id: \"m1\", abstract: true, parts: [{parts}]),\n (id: \"m2\", abstract: true, parts: [{parts}]),\n \
         (id: \"b\", with: [\"m1\", \"m2\"]),\n]\n"
    );
    let ladder = format!("[{}, {}, {}]", ron_string("\"n\""), ron_string("\"u\""), ron_string(rung));
    let neutral = ron_string("\"n\"");
    let rules = format!(
        "[\n (part: \"T\", field: \"0\", rule: Step(ladder: {ladder}, neutral: {neutral})),\n (part: \"N\", field: \
         \"a\", rule: Step(ladder: {ladder}, neutral: {neutral})),\n]\n"
    );
    vec![("f.scaffold".to_string(), shape), ("stacking.scaffold".to_string(), rules)]
}

#[test]
fn a_word_that_is_not_plain_is_stacked_over_a_tuple_element_and_a_named_field() {
    // A rung that is a word but not a plain one, a quoted string, a char or a
    // bracketed value, written by the stack over the tuple element `T.0` and over the named field `N.a`, reads as
    // written, the same on both sides of `STACK_GROUPS`, each side read from the switch: the first of `Q_SIDES`, at or
    // under it, a field at a time, and the second, past it, one walk and one patch; through both paths.
    // Each part's text is held as written here.
    let q_texts = ["Q(x0: 1)", "Q(x0: 1, x1: 1, x2: 1, x3: 1, x4: 1, x5: 1)"];
    for ((q, past), q_text) in Q_SIDES.into_iter().zip(q_texts) {
        // `T`'s two fields, `N.a` and `Q`'s `q`.
        let groups = q + 3;
        assert_eq!(off_side(groups, "STACK_GROUPS", past), None, "{groups} groups");
        for (rung, [t_text, n_text]) in NOT_PLAIN {
            let files = not_plain_files(rung, q);
            reads_as(&files, "b", &format!("rung {rung}, {groups} groups"), &[t_text, n_text, q_text]);
        }
    }
}

/// `m1` and `m2` each write `Wide` of `k` fields whole, and `e` takes both, so it clashes on each of the `k` fields;
/// with `own`, `e` writes `Wide` too, so each clash gets a note of what `e`'s own part made of the field, read from a
/// walk of that part, and without it no note walks a part.
fn noted_file(k: usize, own: bool) -> String {
    let mut text = String::from("[\n");
    for (id, v) in [("m1", 1), ("m2", 2)] {
        let _ = writeln!(text, "    (id: \"{id}\", abstract: true, parts: [Wide({})]),", wide_body(k, v));
    }
    let parts = if own { format!(", parts: [Wide({})]", wide_body(k, 6)) } else { String::new() };
    let _ = writeln!(text, "    (id: \"e\", with: [\"m1\", \"m2\"]{parts}),");
    text.push(']');
    text
}

/// `files` read through `read_owned` or `read`, and the entry `id` of it (`EntryRead`), with the walks the read made:
/// the count (`walk_count_for_tests`, reset where the read begins to flatten) and the rise of the never reset total
/// over the read (`walk_total_for_tests`).
fn walks_of(files: &[(&str, &str)], lent: bool, id: &str) -> (usize, usize, EntryRead) {
    let before = scofflaw::walk_total_for_tests();
    let line = entry_of(files, lent, id);
    (scofflaw::walk_count_for_tests(), scofflaw::walk_total_for_tests() - before, line)
}

/// The walks the reads of `noted_file(k, _)` make, held at each size: the
/// notes `k`, whether `k` is past `LOOKUPS`, the walks of the read with no note (`noted_file(k, false)`), and the walks
/// the notes add (`noted_file(k, true)`). With no note, `touched` walks each mixin's `Wide` (two) and the stack reads
/// the flat's `Wide` once a field at `STACK_GROUPS` groups or fewer, once in all past it. The notes walk `e`'s `Wide`
/// once a note to `LOOKUPS` and once in all past it, as it was fixed (a part walked twice a note; 2026-12-03).
const NOTE_WALKS: [(usize, bool, usize, usize); 5] =
    [(1, false, 3, 1), (2, false, 4, 2), (32, false, 3, 32), (33, true, 3, 1), (64, true, 3, 1)];

#[test]
fn a_clash_note_walks_its_part_once_a_note_to_lookups_and_once_past_it() {
    // Held outright: each read's walks are `NOTE_WALKS`' at each size, the read with the notes and the one without, on
    // both paths,
    // each size's side of `LOOKUPS` read from the switch, the sizes `NOTE_SIZES` dumps among them. A walk is counted
    // where its `Scan` is made (`walk_count_for_tests`), so a walk beside `walk_part` is counted too; and the count is
    // held to the never reset total's rise over the read first, so a reset inside the read that hides a walk is red
    // whatever the read walks before its notes.
    let sizes: Vec<usize> = NOTE_WALKS.iter().map(|&(k, ..)| k).collect();
    for k in note_sizes() {
        assert!(sizes.contains(&k), "{k}, one of NOTE_SIZES, has no walks in NOTE_WALKS");
    }
    for (k, past, unnoted, notes) in NOTE_WALKS {
        assert_eq!(off_side(k, "LOOKUPS", past), None, "{k} notes");
        for (path, lent) in [("read_owned", false), ("read", true)] {
            for (own, want) in [(false, unnoted), (true, unnoted + notes)] {
                let text = noted_file(k, own);
                let (walks, made, (_, line)) = walks_of(&[("noted.scaffold", &text)], lent, "e");
                let clashes = line.map_or(0, |(_, clashes)| clashes);
                let read =
                    format!("{k} fields on {path}, {}", if own { "with the notes" } else { "no note" });
                println!("{read}: {walks} walks counted, the total rose {made}");
                assert_eq!(clashes, k, "{read}: e's clashes");
                assert_eq!(walks, made, "{read}: the walks counted against the total's rise over the read");
                assert_eq!(walks, want, "{read}: the read's walks");
            }
        }
    }
}

/// The generator's name (`Shape::name`) of the shape `HELD_WALKS` holds the fanout's rows of.
const FANOUT_SHAPE: &str = "nest.fanout.pending_overwrites_by_mixins_of_mixins_over_sixty_four_leaves";
/// The generator's name of the shape `HELD_WALKS` holds the rules' rows of.
const RULES_SHAPE: &str = "rules.ruledoverwrite.own.pending";

/// One row of `HELD_WALKS`: a shape read at `n` through `read_owned` and through `read`.
struct HeldWalks {
    shape: &'static str,
    n: usize,
    /// The walks (`walk_count_for_tests`) of the read through `read_owned`, in a release build.
    owned: usize,
    /// The same through `read`.
    on_read: usize,
    /// The walks a debug build adds on either path: `patch`'s `debug_assert!` reads each patched field's name through
    /// `plain_name`, which makes a counted `Scan`, one walk a patched field: the fields of the patches `HELD_WALKS`'
    /// bullets give each shape.
    debug: usize,
    /// For a shape the stack reads: whether the shape's `n` groups are past `STACK_GROUPS`, as the test reads it from
    /// the switch (`off_side`) and checks against this literal.
    past: Option<bool>,
}

/// The walks the reads of two shapes make, held at two sizes each: the rule they rest on is `Holds`' doc's
/// (`src/flatten.rs`). Each walk was read from a backtrace of a debug build and is named here by the item that makes
/// it:
/// - `FANOUT_SHAPE` at 8 and 128: `named_fields` once a leaf mixin's overwrite (8 leaves, then 64, the `FANOUT_LEAVES`,
///   where a leaf's patch holds two fields and the patches stop growing with `n`); the part's first patch, written at
///   once (`write_fields` in `patch`); the flush (`Hold::write`).
/// - `RULES_SHAPE` at 4 and 40: the shape rules each of `Wide`'s `n` fields (`rules_file`), so the stack's groups are
///   `n`, and `b`'s span patches `Wide` three times, by `o`'s overwrite, `c`'s (both write `f0` to `f{n-1}`, `o` with 9
///   and `c` with 1) and the stack's pending patch (`stack`'s last pending overwrite of the part). `named_fields` reads
///   `o`'s and `c`'s overwrites, the first patch is written at once (`patch`) and the other two by the flush
///   (`Hold::write`). At `STACK_GROUPS` groups or fewer (4) the stack walks `Wide` three times a ruled field:
///   `read_text` of the base's and of the flat's, `write_value`; past it (40) it walks the base's `Wide` once through a
///   view (`values`) and the flat's once.
/// - `read_owned` makes one walk more than `read` in every row: `Trail::owned` walks each part with origin fields once
///   (`values`). `read_with` calls it for a read with origins, `Trailed::All` (`read_owned`, `origins_all`) and
///   `Trailed::One` (`origins_of`); this test's paths are `All` and none (`read`).
/// - A debug build adds `HeldWalks::debug`, which the test adds under `cfg!(debug_assertions)` (the field's doc says
///   which walks).
const HELD_WALKS: [HeldWalks; 4] = [
    HeldWalks { shape: FANOUT_SHAPE, n: 8, owned: 11, on_read: 10, debug: 8, past: None },
    HeldWalks { shape: FANOUT_SHAPE, n: 128, owned: 67, on_read: 66, debug: 128, past: None },
    HeldWalks { shape: RULES_SHAPE, n: 4, owned: 17, on_read: 16, debug: 12, past: Some(false) },
    HeldWalks { shape: RULES_SHAPE, n: 40, owned: 7, on_read: 6, debug: 120, past: Some(true) },
];

#[test]
fn the_walks_of_a_read_of_the_fanout_and_of_the_ruled_overwrite_shapes_are_held_as_literals() {
    // `Holds` is the one thing keeping a ruled
    // field's patches linear, and nothing pinned it by name. This holds the walks of a read of two shapes as literals,
    // `HELD_WALKS`' (the counts, not the answers: the pin after this one holds what `Holds` writes), on both paths, in
    // a debug build and a release one, each read's count equal to the rise of the never reset total over it. The
    // inputs are the generator's. A row that differs is collected, so every row is read.
    let mut wrong = Vec::new();
    for HeldWalks { shape, n, owned, on_read, debug, past } in HELD_WALKS {
        if let Some(past) = past {
            assert_eq!(off_side(n, "STACK_GROUPS", past), None, "{shape} at {n}");
        }
        let files = files_of(shape, n);
        for (path, lent, release) in [("read_owned", false, owned), ("read", true, on_read)] {
            let want = release + if cfg!(debug_assertions) { debug } else { 0 };
            let (walks, made, (faults, _)) = walks_of(&borrowed(&files), lent, "b");
            let read = format!("{shape} at {n} on {path}");
            assert_eq!(faults, Vec::<String>::new(), "{read}: faults");
            assert_eq!(walks, made, "{read}: the walks counted against the total's rise over the read");
            if walks != want {
                wrong.push(format!("{read}: counted {walks} against held {want}"));
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new(), "the held walks");
}

#[test]
fn a_span_writes_each_parts_held_patches_into_that_part_in_their_order_with_their_own_values() {
    // `b`'s four mixins each overwrite `P` and `Q` of `a`, four patches of each part
    // in one span (`Holds`' doc). Every patch writes two fields no other patch writes, with values no other writes, and
    // `a` holds only the first patch's fields, so the other patches' fields are appended in the order they are
    // written: a patch dropped, written into the wrong part, under the wrong name, with another's value or out of
    // order reads as another text. Each part's text is held as written here, through both paths.
    let mut rows =
        String::from("[\n (id: \"a\", abstract: true, parts: [P(x1: 0, y1: 0), Q(u1: 0, v1: 0)]),\n");
    for k in 1..=4 {
        let p = format!("P(x{k}: {}, y{k}: {})", 100 + k, 200 + k);
        let q = format!("Q(u{k}: {}, v{k}: {})", 300 + k, 400 + k);
        let _ = writeln!(rows, " (id: \"m{k}\", abstract: true, overwrites: [{p}, {q}]),");
    }
    rows.push_str(" (id: \"b\", from: \"a\", with: [\"m1\", \"m2\", \"m3\", \"m4\"]),\n]\n");
    let files = vec![("f.scaffold".to_string(), rows)];
    let want = [
        "P(x1: 101, y1: 201, x2: 102, y2: 202, x3: 103, y3: 203, x4: 104, y4: 204)",
        "Q(u1: 301, v1: 401, u2: 302, v2: 402, u3: 303, v3: 403, u4: 304, v4: 404)",
    ];
    reads_as(&files, "b", "one taker's four mixins", &want);
}

/// The fault the entry `id` of `files` reads to through `read_owned` and `read`, which must agree: its text, `None` for
/// an entry that reads clean.
fn entry_fault_of(files: &[(String, String)], id: &str) -> Option<String> {
    on_both_paths(id, |lent| entry_of(&borrowed(files), lent, id).1.err())
}

/// What `read_of` gives through `read_owned` (`lent` false) and through `read`, which must agree: the one, else a panic
/// naming `what`.
fn on_both_paths<T: std::fmt::Debug>(what: &str, mut read_of: impl FnMut(bool) -> T) -> T {
    let mut seen: Vec<T> = [false, true].into_iter().map(&mut read_of).collect();
    assert_eq!(format!("{:?}", seen[0]), format!("{:?}", seen[1]), "read_owned and read, for {what}");
    seen.swap_remove(0)
}

#[test]
fn takers_whose_spans_run_one_after_another_over_two_parts_in_both_orders_read_their_own_mixins_patches() {
    // (`Holds::start`; `Holds`' doc) Three takers of `a` in one file, each taking four
    // mixins of its own, two that patch `P` and two that patch `Q`, one patch a field, a field and a value no other
    // writes. `b2` takes its mixins in the other part order, `Q`'s first, so its span notes `Q` before `P` where `b1`'s
    // and `b3`'s note `P` before `Q`: a mark of one span left for the next puts a field in the wrong part or leaves a
    // part without one. Each taker's parts are held as written here, through both paths.
    let rows = concat!(
        "[\n (id: \"a\", abstract: true, parts: [P(x0: 0), Q(u0: 0)]),\n",
        " (id: \"m11\", abstract: true, overwrites: [P(x11: 111)]),\n",
        " (id: \"m12\", abstract: true, overwrites: [Q(u12: 112)]),\n",
        " (id: \"m13\", abstract: true, overwrites: [P(x13: 113)]),\n",
        " (id: \"m14\", abstract: true, overwrites: [Q(u14: 114)]),\n",
        " (id: \"m21\", abstract: true, overwrites: [P(x21: 221)]),\n",
        " (id: \"m22\", abstract: true, overwrites: [Q(u22: 222)]),\n",
        " (id: \"m23\", abstract: true, overwrites: [P(x23: 223)]),\n",
        " (id: \"m24\", abstract: true, overwrites: [Q(u24: 224)]),\n",
        " (id: \"m31\", abstract: true, overwrites: [P(x31: 331)]),\n",
        " (id: \"m32\", abstract: true, overwrites: [Q(u32: 332)]),\n",
        " (id: \"m33\", abstract: true, overwrites: [P(x33: 333)]),\n",
        " (id: \"m34\", abstract: true, overwrites: [Q(u34: 334)]),\n",
        " (id: \"b1\", from: \"a\", with: [\"m11\", \"m12\", \"m13\", \"m14\"]),\n",
        " (id: \"b2\", from: \"a\", with: [\"m22\", \"m21\", \"m24\", \"m23\"]),\n",
        " (id: \"b3\", from: \"a\", with: [\"m31\", \"m32\", \"m33\", \"m34\"]),\n]\n",
    );
    let files = vec![("f.scaffold".to_string(), rows.to_string())];
    reads_as(
        &files,
        "b1",
        "the first taker",
        &["P(x0: 0, x11: 111, x13: 113)", "Q(u0: 0, u12: 112, u14: 114)"],
    );
    reads_as(
        &files,
        "b2",
        "the second, Q first",
        &["P(x0: 0, x21: 221, x23: 223)", "Q(u0: 0, u22: 222, u24: 224)"],
    );
    reads_as(&files, "b3", "the third", &["P(x0: 0, x31: 331, x33: 333)", "Q(u0: 0, u32: 332, u34: 334)"]);
}

#[test]
fn a_taker_that_faults_with_a_patch_held_leaves_that_patch_to_no_later_taker() {
    // (`Holds::start`) `f`'s mixins `m1` and `m2` patch `a`'s `P`, `m2`'s the
    // second of it, held (`Holds`' doc), then `m3`'s patch of `a`'s tuple part `Q` faults, so `f`'s span ends with `y2`
    // held for `P` and flushed by nothing. `g`, after it, patches `P` (of `ag`, which holds no tuple) once, and reads
    // `P` with its own field and no `y2`.
    let rows = concat!(
        "[\n (id: \"a\", abstract: true, parts: [P(x0: 0), Q(1, 2)]),\n",
        " (id: \"ag\", abstract: true, parts: [P(x0: 0)]),\n",
        " (id: \"m1\", abstract: true, overwrites: [P(x1: 1)]),\n",
        " (id: \"m2\", abstract: true, overwrites: [P(y2: 2)]),\n",
        " (id: \"m3\", abstract: true, overwrites: [Q(z3: 3)]),\n",
        " (id: \"g1\", abstract: true, overwrites: [P(w1: 7)]),\n",
        " (id: \"f\", from: \"a\", with: [\"m1\", \"m2\", \"m3\"]),\n",
        " (id: \"g\", from: \"ag\", with: [\"g1\"]),\n]\n",
    );
    let files = vec![("f.scaffold".to_string(), rows.to_string())];
    assert_eq!(
        entry_fault_of(&files, "f").as_deref(),
        Some("m3 overwrites Q: a field with no name"),
        "f's fault"
    );
    reads_as(&files, "g", "g after f's fault", &["P(x0: 0, w1: 7)"]);
}

#[test]
fn a_part_an_earlier_span_patched_faults_in_a_later_span_with_its_first_patch_as_the_writer() {
    // (`Holds::start`; a part's first patch of a span, `Holds`' doc) `t` takes `m1` and
    // `m2`, which patch `P` and `Q` of `a`, and overwrites both itself, so its two spans mark both. `c`, from `ap` with
    // no mixins, overwrites `P` and `Q` of `ap` itself; `u`, from `ap`, takes `n1` and `n2`, which overwrite `P` and
    // `Q` of it. `ap`'s parts are the tuples `Q` and `P`, and a tuple has no field to write, so each faults, and the
    // fault's text names `P` and the writer of its first patch of `P` (`c`, `n1`): not `Q`, which a flush (in the order
    // of the parts, `Q`'s first) or a later patch would reach.
    let rows = concat!(
        "[\n (id: \"a\", abstract: true, parts: [P(x0: 0), Q(u0: 0)]),\n",
        " (id: \"ap\", abstract: true, parts: [Q(1, 2), P(1, 2)]),\n",
        " (id: \"m1\", abstract: true, overwrites: [P(x1: 1)]),\n",
        " (id: \"m2\", abstract: true, overwrites: [Q(u1: 2)]),\n",
        " (id: \"n1\", abstract: true, overwrites: [P(x: 1)]),\n",
        " (id: \"n2\", abstract: true, overwrites: [Q(y: 1)]),\n",
        " (id: \"t\", from: \"a\", with: [\"m1\", \"m2\"], overwrites: [P(x9: 9), Q(u9: 9)]),\n",
        " (id: \"c\", from: \"ap\", overwrites: [P(x: 1), Q(y: 1)]),\n",
        " (id: \"u\", from: \"ap\", with: [\"n1\", \"n2\"]),\n]\n",
    );
    let files = vec![("f.scaffold".to_string(), rows.to_string())];
    reads_as(
        &files,
        "t",
        "t, whose two spans mark both parts",
        &["P(x0: 0, x1: 1, x9: 9)", "Q(u0: 0, u1: 2, u9: 9)"],
    );
    assert_eq!(
        entry_fault_of(&files, "c").as_deref(),
        Some("c overwrites P: a field with no name"),
        "c's fault"
    );
    assert_eq!(
        entry_fault_of(&files, "u").as_deref(),
        Some("n1 overwrites P: a field with no name"),
        "u's fault"
    );
}

/// The files of the generator's shape `shape` at `n`.
fn files_of(shape: &str, n: usize) -> Vec<(String, String)> {
    AXES.into_iter()
        .flat_map(|axis| generated(axis).0)
        .find(|found| found.name() == shape)
        .unwrap_or_else(|| panic!("{shape} is no shape the generator builds"))
        .files(n)
}

/// The walks `FANOUT_SHAPE` at 8 makes with `Holds` off (`holds_off_for_tests`), on `read_owned` and on `read`, in a
/// release build: every patch of a span written by a walk of its own, which plant (e) of `ctl/rl7g_plants.py` does by
/// editing the code, where `HELD_WALKS`' row for the shape at 8 holds the walks with `Holds` on. A debug build adds the
/// row's `debug`.
const FANOUT_WALKS_HOLDS_OFF: (usize, usize) = (17, 16);

#[test]
fn turning_holds_off_writes_every_patch_of_a_span_by_a_walk_of_its_own() {
    // The switch the differential reads the specification by is no inert flag. The read it turns on walks
    // the fanout's leaf patches one each, as written at once, where `HELD_WALKS` holds the walks of the read with
    // `Holds`; and the switch is back off after, for this thread's other reads.
    let row = &HELD_WALKS[0];
    assert_eq!((row.shape, row.n), (FANOUT_SHAPE, 8), "HELD_WALKS' first row");
    let files = files_of(row.shape, row.n);
    let debug = if cfg!(debug_assertions) { row.debug } else { 0 };
    for (path, lent, without_holds, with_holds) in [
        ("read_owned", false, FANOUT_WALKS_HOLDS_OFF.0, row.owned),
        ("read", true, FANOUT_WALKS_HOLDS_OFF.1, row.on_read),
    ] {
        let holds_off = HoldsOff::on();
        let (walks, _, _) = walks_of(&borrowed(&files), lent, "b");
        drop(holds_off);
        assert_eq!(walks, without_holds + debug, "{path}: the walks with Holds off");
        let (walks, _, _) = walks_of(&borrowed(&files), lent, "b");
        assert_eq!(walks, with_holds + debug, "{path}: the walks with Holds on again");
    }
}

/// `Holds` turned off (`holds_off_for_tests`) while it lives, on again when it is dropped, a panic included.
struct HoldsOff;

impl HoldsOff {
    fn on() -> Self {
        scofflaw::holds_off_for_tests(true);
        HoldsOff
    }
}

impl Drop for HoldsOff {
    fn drop(&mut self) {
        scofflaw::holds_off_for_tests(false);
    }
}

/// A seeded draw: SplitMix64, as `diff/src/generator.rs`'s `Gen` draws, which is private to that crate: a copy by need.
struct Draw(u64);

impl Draw {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(n).expect("a count is a u64")).expect("below a usize")
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
}

/// How many file sets of `seeded_hold_files` the differential reads, one a seed.
const HOLD_SEEDS: u64 = 3_000;

/// The parts a generated file set's entries patch, each with the letter its fields' names begin with.
const HOLD_PARTS: [(&str, char); 5] = [("P", 'x'), ("Q", 'u'), ("R", 'r'), ("S", 's'), ("T", 't')];

/// How many parts there are to patch.
const PARTS: usize = HOLD_PARTS.len();

/// The entry files a generated set is spread over: `w0.scaffold` and `w1.scaffold`.
const HOLD_FILES: usize = 2;

/// Each kind of input the generator must reach: the name the library's tally gives an event of the read
/// (`hold_events_for_tests`), what the event is, and the number of file sets out of `HOLD_SEEDS` whose read with
/// `Holds` on must meet it. A set reaches a kind when that read met the event at least once; the tally counts what
/// `Holds` and the read's spans did, told by the read after it decided, never what the input would lead one to expect
/// (`Holds`' doc is the rule they keep). Each floor is half of the reach the generator measured for its kind when the
/// floor was set (the differential prints every kind's count), rounded down: a generator that stops making a kind, or
/// a `Holds` that stops holding what the kind needs held, falls under the floor. The rows are the tally's events, one
/// list: the differential fails on an event with no row here and on a row with no event, in the tally's order.
const HOLD_KINDS: [(&str, &str, u64); 17] = [
    ("fault_with_held", "a flatten faulted while a part of its span held a patch", 285),
    (
        "span_order_changed",
        "a span's distinct parts, as many as the tally compares (`MOST_PARTS_COMPARED`), first patched in another \
         order than an earlier span of the read had, among the spans it keeps to compare with (`MOST_ORDERS_KEPT`)",
        810,
    ),
    ("held_after_other_first", "a held patch of a part after another part's first patch of the span", 737),
    ("first_while_held", "a part's first patch of a span while another part held a patch", 689),
    (
        "stale_hold_patched",
        "a patch by an entry with no mixins, the next span begun after a flatten that faulted, of a part it left held",
        37,
    ),
    (
        "two_spans_flushed",
        "an entry's mixins' span and its own overwrites' span both flushed, the own with fields patched into a part",
        853,
    ),
    ("patched_after_held_take_out", "a patch of a part taken out whole while a patch of it was held", 40),
    ("held_in_gap_fill", "a held patch of a part a gap fill brought", 913),
    (
        "write_fault_after_empty",
        "a fault at the write of a part's first patch, after an empty patch of it in the span and no take-out of it",
        44,
    ),
    (
        "held_fourth_or_later",
        "a held patch of a part that was the fourth or later distinct part to have a first patch in its span",
        69,
    ),
    ("held_from_other_file", "a held patch from another file than the part's first patch of the span", 1019),
    (
        "write_fault_after_take_out",
        "a fault at the write of a part's first patch, after a patch of it and its take-out whole in the span",
        36,
    ),
    ("empty_after_held", "an empty patch of a part that held a patch", 104),
    ("held_in_bare_line", "a held patch in the span of a bare line's mixins", 77),
    ("held_with_verb", "a held patch in a flat that has a verb", 529),
    ("taken_out_with_held", "a part taken out whole in a span while a patch of it was held", 227),
    ("held_owned_value", "a held patch of a field whose value is a stack's sum, owned text", 747),
];

/// A part's names: each part's own letter and a number, the first of each part `{letter}0` (what a base writes).
type Used = Vec<Vec<String>>;

/// `n` of the numbers `from` lists (parts or mixins), distinct and in a drawn order, fewer when it lists fewer.
fn distinct_of(draw: &mut Draw, n: usize, from: &[usize]) -> Vec<usize> {
    let mut left = from.to_vec();
    let mut chosen = Vec::new();
    while chosen.len() < n && !left.is_empty() {
        chosen.push(left.swap_remove(draw.below(left.len())));
    }
    chosen
}

/// Every part's number.
fn all_parts() -> Vec<usize> {
    (0..PARTS).collect()
}

/// One overwrite of part `part`: empty (`P()`) when `empty`, else one field or two, each a new name and a new value,
/// or (one in four, when it has one field) a name `used` holds for the part with a new value. `used` holds the names
/// each part is given: `{letter}0` from the start (a base writes it, or the part is a tuple or left out), the name of
/// each part a mixin writes whole (a tuple part among them, which no text gives that name: the name is only `used`'s,
/// so a repeated name may be one no part has), and each name an overwrite gave, whatever the part reads as since.
fn hold_patch(draw: &mut Draw, used: &mut Used, next: &mut u32, part: usize, empty: bool) -> String {
    let (name, letter) = HOLD_PARTS[part];
    let count = if empty { 0 } else { 1 + usize::from(draw.one_in(3)) };
    let mut fields = Vec::new();
    for _ in 0..count {
        *next += 1;
        let field = if count == 1 && draw.one_in(4) {
            used[part][draw.below(used[part].len())].clone()
        } else {
            used[part].push(format!("{letter}{next}"));
            format!("{letter}{next}")
        };
        *next += 1;
        fields.push(format!("{field}: {next}"));
    }
    format!("{name}({})", fields.join(", "))
}

/// The row text `, overwrites: [..]` of one overwrite of each of `parts`, each empty one time in eight (`hold_patch`
/// does the rest); no text for no part.
fn overwrites_text(draw: &mut Draw, used: &mut Used, next: &mut u32, parts: &[usize]) -> String {
    let overwrites: Vec<String> = parts
        .iter()
        .map(|&part| {
            let empty = draw.one_in(8);
            hold_patch(draw, used, next, part, empty)
        })
        .collect();
    if overwrites.is_empty() { String::new() } else { format!(", overwrites: [{}]", overwrites.join(", ")) }
}

/// The ids of `mixins` as the row text `, with: ["m0", ..]`; no text for none.
fn with_text(mixins: &[usize]) -> String {
    if mixins.is_empty() {
        return String::new();
    }
    let ids: Vec<String> = mixins.iter().map(|m| format!("\"m{m}\"")).collect();
    format!(", with: [{}]", ids.join(", "))
}

/// The file set of `seed`: two or three abstract bases of the parts of `HOLD_PARTS` in a drawn order (each part but the
/// first left out one time in four, and written a tuple one time in eight; one time in three with a verb); four to nine
/// abstract mixins in either file, most writing parts of a pool of four of the five and one time in four any part. A
/// mixin comes `from` a base one time in four, and one time in two when it takes mixins; it takes two or three
/// earlier mixins one time in four from its third on (so a bare line has mixins of its own); and one time in three it
/// writes one part whole, two one time in four, a part written whole a tuple one time in six, and overwrites up to two
/// other parts; the rest overwrite one part, two one time in three. An overwrite is empty one time in eight, wherever
/// it stands. Four to eight entries in either file take a base and two to six of the mixins (fewer when there are
/// fewer, drawn once), or one time in three none. An entry with no mixins overwrites one or two parts of its base, two
/// times in three of the parts the last taker's mixins patch when some do (a mixin's own overwrites and the pending
/// ones of the mixins it takes); an entry with mixins does one time in three. Every name and value an overwrite writes
/// is its own but for the repeated name (`hold_patch`). One set in two ends with a stack group and the stacking file
/// that rules it (`stack_group`). It draws nothing of what a read does with them: which kinds of `HOLD_KINDS` the set
/// reaches is the read's tally to say.
fn seeded_hold_files(seed: u64) -> Vec<(String, String)> {
    let mut draw = Draw(seed);
    let mut next = 0;
    let mut used: Used = HOLD_PARTS.iter().map(|&(_, letter)| vec![format!("{letter}0")]).collect();
    let mut rows: [Vec<String>; HOLD_FILES] = Default::default();
    let mut bases: Vec<Vec<usize>> = Vec::new();
    for base in 0..2 + draw.below(2) {
        let order = distinct_of(&mut draw, PARTS, &all_parts());
        let mut parts = Vec::new();
        let mut texts = Vec::new();
        for part in order {
            if parts.is_empty() || !draw.one_in(4) {
                let (name, letter) = HOLD_PARTS[part];
                texts.push(if draw.one_in(8) {
                    format!("{name}(1, 2)")
                } else {
                    format!("{name}({letter}0: 0)")
                });
                parts.push(part);
            }
        }
        let verb =
            if draw.one_in(3) { format!(", uses: [(verb: \"v{base}\", do: [See])]") } else { String::new() };
        rows[draw.below(HOLD_FILES)]
            .push(format!(" (id: \"a{base}\", abstract: true, parts: [{}]{verb}),", texts.join(", ")));
        bases.push(parts);
    }
    // The parts most mixins write: four of the five, so a part is patched more than once in a span.
    let pool = distinct_of(&mut draw, 4, &all_parts());
    // The parts each mixin gives a taker to patch.
    let mut patched: Vec<Vec<usize>> = Vec::new();
    for mixin in 0..4 + draw.below(6) {
        let file = draw.below(HOLD_FILES);
        let takes = if mixin >= 2 && draw.one_in(4) {
            let count = 2 + draw.below(2);
            distinct_of(&mut draw, count, &(0..mixin).collect::<Vec<usize>>())
        } else {
            Vec::new()
        };
        let from = draw.one_in(if takes.is_empty() { 4 } else { 2 }).then(|| draw.below(bases.len()));
        let among = if draw.one_in(4) { all_parts() } else { pool.clone() };
        let count = 1 + usize::from(draw.one_in(4));
        let whole = if draw.one_in(3) { distinct_of(&mut draw, count, &among) } else { Vec::new() };
        let count = if whole.is_empty() { 1 + usize::from(draw.one_in(3)) } else { draw.below(3) };
        let rest: Vec<usize> = among.iter().copied().filter(|part| !whole.contains(part)).collect();
        let overwritten = distinct_of(&mut draw, count, &rest);
        let mut texts = Vec::new();
        for &part in &whole {
            let (name, letter) = HOLD_PARTS[part];
            next += 1;
            used[part].push(format!("{letter}{next}"));
            texts.push(if draw.one_in(6) {
                format!("{name}(1, 2)")
            } else {
                format!("{name}({letter}{next}: {next})")
            });
        }
        let overwrites = overwrites_text(&mut draw, &mut used, &mut next, &overwritten);
        let mut row = format!(" (id: \"m{mixin}\", abstract: true");
        if let Some(from) = from {
            write!(row, ", from: \"a{from}\"").unwrap();
        }
        row += &with_text(&takes);
        if !texts.is_empty() {
            write!(row, ", parts: [{}]", texts.join(", ")).unwrap();
        }
        rows[file].push(format!("{row}{overwrites}),"));
        // What the mixin gives a taker to patch: its own overwrites and, pending through it, those of the mixins it
        // takes.
        let mut gives = overwritten;
        for &taken in &takes {
            for &part in &patched[taken] {
                if !gives.contains(&part) {
                    gives.push(part);
                }
            }
        }
        patched.push(gives);
    }
    // The parts the mixins of the last taker patch, for an entry with no mixins to overwrite (the doc says how often).
    let mut last: Vec<usize> = Vec::new();
    for entry in 0..4 + draw.below(5) {
        let file = draw.below(HOLD_FILES);
        let base = draw.below(bases.len());
        let mut chosen: Vec<usize> = Vec::new();
        if !draw.one_in(3) {
            let want = (2 + draw.below(5)).min(patched.len());
            while chosen.len() < want {
                let mixin = draw.below(patched.len());
                if !chosen.contains(&mixin) {
                    chosen.push(mixin);
                }
            }
        }
        let own = if chosen.is_empty() || draw.one_in(3) {
            let count = 1 + usize::from(draw.one_in(2));
            let near: Vec<usize> = bases[base].iter().copied().filter(|part| last.contains(part)).collect();
            let from = if chosen.is_empty() && !near.is_empty() && !draw.one_in(3) {
                near
            } else {
                bases[base].clone()
            };
            distinct_of(&mut draw, count, &from)
        } else {
            Vec::new()
        };
        let overwrites = overwrites_text(&mut draw, &mut used, &mut next, &own);
        rows[file].push(format!(" (id: \"e{entry}\", from: \"a{base}\"{}{overwrites}),", with_text(&chosen)));
        if !chosen.is_empty() {
            last = chosen.iter().flat_map(|&m| patched[m].iter().copied()).collect();
        }
    }
    let stacked = draw.one_in(2);
    if stacked {
        stack_group(&mut draw, &mut rows);
    }
    let mut files: Vec<(String, String)> = rows
        .iter()
        .enumerate()
        .filter(|(_, rows)| !rows.is_empty())
        .map(|(at, rows)| (format!("w{at}.scaffold"), format!("[\n{}\n]\n", rows.join("\n"))))
        .collect();
    if stacked {
        files.push(("stacking.scaffold".to_string(), STACKING.to_string()));
    }
    files
}

/// The stacking file of a stack group: `Add` over the field `r` of the part `P`, which no other entry of a generated
/// set writes.
const STACKING: &str = "[\n (part: \"P\", field: \"r\", rule: Add(cap: 400)),\n]\n";

/// The entries of a stack group, added to `rows` (the entries by file): a base `sg` that writes `P`, two or three
/// mixins `sm` that each overwrite `r` of it, an abstract line `sb` taking them, which has no `P`, so the stack leaves
/// its sum of `r` as an overwrite pending on the line, and `skf`, a mixin that comes from `sg` and so fills `P` into a
/// gap. The taker `se` comes from `sb`: taking `skf` it patches the pending overwrites in its own span, the sum last
/// and as owned text. Half the groups take `skf` by a mixin `sk` that comes from `sb` instead, and then `se` comes
/// from the base of `Q`, where `P` is the gap `skf` fills.
fn stack_group(draw: &mut Draw, rows: &mut [Vec<String>; HOLD_FILES]) {
    let mut push = |draw: &mut Draw, row: String| rows[draw.below(HOLD_FILES)].push(row);
    push(draw, " (id: \"sg\", abstract: true, parts: [P(x0: 0)]),".to_string());
    let count = 2 + draw.below(2);
    let mut ids = Vec::new();
    for at in 0..count {
        let value = 1 + draw.below(9);
        push(draw, format!(" (id: \"sm{at}\", abstract: true, overwrites: [P(r: {value})]),"));
        ids.push(format!("\"sm{at}\""));
    }
    push(draw, format!(" (id: \"sb\", abstract: true, with: [{}]),", ids.join(", ")));
    push(draw, " (id: \"skf\", abstract: true, from: \"sg\"),".to_string());
    if draw.one_in(2) {
        push(draw, " (id: \"se\", from: \"sb\", with: [\"skf\"]),".to_string());
    } else {
        push(draw, " (id: \"sk\", abstract: true, from: \"sb\"),".to_string());
        push(draw, " (id: \"sq\", abstract: true, parts: [Q(u0: 0)]),".to_string());
        push(draw, " (id: \"se\", from: \"sq\", with: [\"sk\", \"skf\"]),".to_string());
    }
}

/// `rows` as the one entries file of a case, and the stacking file `STACKING` over it.
fn stacked_files(rows: &[&str]) -> Vec<(String, String)> {
    vec![
        ("held.scaffold".to_string(), format!("[\n{}\n]\n", rows.join("\n"))),
        ("stacking.scaffold".to_string(), STACKING.to_string()),
    ]
}

/// A fixed input of the differential: what it holds, its files, and the events of `HOLD_KINDS` (by name) that its read
/// with `Holds` on must meet and must not meet, the claims of its name.
struct HoldCase {
    what: &'static str,
    files: Vec<(String, String)>,
    meets: &'static [&'static str],
    misses: &'static [&'static str],
}

/// A `HoldCase` of `what`, its `files`, and the events it `meets` and `misses`.
fn case(
    what: &'static str,
    files: Vec<(String, String)>,
    meets: &'static [&'static str],
    misses: &'static [&'static str],
) -> HoldCase {
    HoldCase { what, files, meets, misses }
}

/// The inputs the differential reads besides the generated sets, each a name and its files: four
/// probes, each a file whose answer with `Holds` was wrong under a plant that every test before the differential read
/// clean; a bare line `n` (`flatten`'s `whole` false), flattened right after `n` as an entry's mixin,
/// which fills two tuples (`kf`) and patches them in the other order than the parts stand in (`k1`, `k2`), after its
/// own overwrites noted them (`flatten` begins a span of its own for them and clears the marks they left, which plant
/// (R10) does not, so a stale mark there reads the faults in another order); three, of a bare line's
/// span that holds a patch (F1), takes the part out whole with one held (F2), and of a taker with a verb that holds a
/// patch (F3); the stack's case, a stacking file over a mixin of mixins patching a ruled field and an unruled one; and
/// two inputs of a line's stacked sum, left pending, held in its taker's span after a gap fill, by
/// the taker's mixin and through a mixin that comes from the line, where plant (X5) loses the sum. Each case claims,
/// by `meets` and `misses`, the events of `HOLD_KINDS` its name says the read meets and does not meet; the differential
/// reads them from the tally.
fn hold_cases() -> Vec<HoldCase> {
    let head = concat!(
        "[\n (id: \"a\", abstract: true, parts: [P(x0: 0), Q(1, 2)]),\n",
        " (id: \"m1\", abstract: true, overwrites: [P(x1: 1)]),\n",
        " (id: \"m2\", abstract: true, overwrites: [P(y2: 2)]),\n",
        " (id: \"m3\", abstract: true, overwrites: [Q(z3: 3)]),\n",
    );
    let one = |text: String| vec![("held.scaffold".to_string(), text)];
    let rows = |rows: &[&str]| one(format!("[\n{}\n]\n", rows.join("\n")));
    vec![
        case(
            "a taker after a faulted one patches a part but not the held one",
            one(format!(
                "{head}{}",
                concat!(
                    " (id: \"ah\", abstract: true, parts: [P(x0: 0), R(r0: 0)]),\n",
                    " (id: \"hr\", abstract: true, overwrites: [R(r1: 1)]),\n",
                    " (id: \"f\", from: \"a\", with: [\"m1\", \"m2\", \"m3\"]),\n",
                    " (id: \"h\", from: \"ah\", with: [\"hr\"]),\n]\n",
                )
            )),
            &["fault_with_held"],
            &["stale_hold_patched"],
        ),
        case(
            "an entry with no mixins overwrites the held part after a faulted taker",
            one(format!(
                "{head}{}",
                concat!(
                    " (id: \"ag\", abstract: true, parts: [P(x0: 0)]),\n",
                    " (id: \"f\", from: \"a\", with: [\"m1\", \"m2\", \"m3\"]),\n",
                    " (id: \"c\", from: \"ag\", overwrites: [P(w1: 7)]),\n]\n",
                )
            )),
            &["fault_with_held", "stale_hold_patched"],
            &[],
        ),
        case(
            "a part patched twice running, then another part first patched",
            one(concat!(
                "[\n (id: \"a\", abstract: true, parts: [P(x0: 0), Q(u0: 0)]),\n",
                " (id: \"k1\", abstract: true, overwrites: [P(x1: 1)]),\n",
                " (id: \"k2\", abstract: true, overwrites: [P(x2: 2)]),\n",
                " (id: \"k3\", abstract: true, overwrites: [Q(u3: 3)]),\n",
                " (id: \"k4\", abstract: true, overwrites: [P(x4: 4)]),\n",
                " (id: \"e\", from: \"a\", with: [\"k1\", \"k2\", \"k3\", \"k4\"]),\n]\n",
            )
            .to_string()),
            &["first_while_held"],
            &[],
        ),
        case(
            "a taker of two patches of a part, the other part first, after a faulted taker",
            one(format!(
                "{head}{}",
                concat!(
                    " (id: \"ah\", abstract: true, parts: [P(x0: 0), Q(u0: 0)]),\n",
                    " (id: \"h1\", abstract: true, overwrites: [Q(u41: 41)]),\n",
                    " (id: \"h2\", abstract: true, overwrites: [P(x42: 42)]),\n",
                    " (id: \"h3\", abstract: true, overwrites: [Q(u43: 43)]),\n",
                    " (id: \"h4\", abstract: true, overwrites: [P(x44: 44)]),\n",
                    " (id: \"f\", from: \"a\", with: [\"m1\", \"m2\", \"m3\"]),\n",
                    " (id: \"h\", from: \"ah\", with: [\"h1\", \"h2\", \"h3\", \"h4\"]),\n]\n",
                )
            )),
            &["fault_with_held", "held_after_other_first"],
            &[],
        ),
        case(
            "a bare line whose gap-filled tuples are patched, after its own overwrites noted them",
            one(concat!(
                "[\n (id: \"a\", abstract: true, parts: [P(x0: 0), Q(u0: 0)]),\n",
                " (id: \"g\", abstract: true, parts: [P(1, 2), Q(1, 2)]),\n",
                " (id: \"kf\", abstract: true, from: \"g\"),\n",
                " (id: \"k1\", abstract: true, overwrites: [Q(z1: 3)]),\n",
                " (id: \"k2\", abstract: true, overwrites: [P(y2: 4)]),\n",
                " (id: \"n\", abstract: true, from: \"a\", with: [\"kf\", \"k1\", \"k2\"],",
                " overwrites: [P(w1: 5), Q(v1: 6)]),\n",
                " (id: \"e\", from: \"a\", with: [\"n\"]),\n]\n",
            )
            .to_string()),
            &["span_order_changed", "two_spans_flushed"],
            &[],
        ),
        case(
            "a bare line's span holds a patch of a part filled into a gap",
            rows(&[
                " (id: \"a\", abstract: true, parts: [Q(u0: 0)]),",
                " (id: \"g\", abstract: true, parts: [P(x0: 0)]),",
                " (id: \"kf\", abstract: true, from: \"g\"),",
                " (id: \"k1\", abstract: true, overwrites: [P(x1: 1)]),",
                " (id: \"k2\", abstract: true, overwrites: [P(x2: 2)]),",
                " (id: \"n\", abstract: true, from: \"a\", with: [\"kf\", \"k1\", \"k2\"]),",
                " (id: \"e\", from: \"a\", with: [\"n\"]),",
            ]),
            &["held_in_bare_line", "held_in_gap_fill"],
            &[],
        ),
        case(
            "a bare line's span takes a part out whole with a patch of it held",
            rows(&[
                " (id: \"a\", abstract: true, parts: [Q(u0: 0)]),",
                " (id: \"g\", abstract: true, parts: [P(x0: 0)]),",
                " (id: \"kf\", abstract: true, from: \"g\"),",
                " (id: \"k1\", abstract: true, overwrites: [P(x1: 1)]),",
                " (id: \"k2\", abstract: true, overwrites: [P(x2: 2)]),",
                " (id: \"k3\", abstract: true, parts: [P(y0: 5)]),",
                " (id: \"n\", abstract: true, from: \"a\", with: [\"kf\", \"k1\", \"k2\", \"k3\"]),",
                " (id: \"e\", from: \"a\", with: [\"n\"]),",
            ]),
            &["held_in_bare_line", "taken_out_with_held"],
            &["patched_after_held_take_out"],
        ),
        case(
            "a taker with a verb holds a patch of a part",
            rows(&[
                " (id: \"a\", abstract: true, parts: [P(x0: 0)], uses: [(verb: \"look\", do: [See])]),",
                " (id: \"m1\", abstract: true, overwrites: [P(x1: 1)]),",
                " (id: \"m2\", abstract: true, overwrites: [P(x2: 2)]),",
                " (id: \"e\", from: \"a\", with: [\"m1\", \"m2\"]),",
            ]),
            &["held_with_verb"],
            &[],
        ),
        case(
            "a stacking file's ruled field and an unruled sibling over a mixin of mixins, held in the taker's span",
            vec![
                (
                    "held.scaffold".to_string(),
                    concat!(
                        "[\n (id: \"a\", abstract: true, parts: [P(x0: 0)]),\n",
                        " (id: \"k1\", abstract: true, overwrites: [P(s1: 1)]),\n",
                        " (id: \"m1\", abstract: true, overwrites: [P(r: 1, y: 1)]),\n",
                        " (id: \"m2\", abstract: true, overwrites: [P(r: 2, y: 2)]),\n",
                        " (id: \"n\", abstract: true, with: [\"m1\", \"m2\"]),\n",
                        " (id: \"k2\", abstract: true, overwrites: [P(s2: 2)]),\n",
                        " (id: \"e\", from: \"a\", with: [\"k1\", \"n\", \"k2\"]),\n]\n",
                    )
                    .to_string(),
                ),
                (
                    "stacking.scaffold".to_string(),
                    "[\n (part: \"P\", field: \"r\", rule: Add(cap: 400)),\n]\n".to_string(),
                ),
            ],
            &["held_owned_value"],
            &[],
        ),
        case(
            "a line's stacked sum pending to a taker, held in the taker's span after a gap fill brings the part",
            stacked_files(&[
                " (id: \"g\", abstract: true, parts: [P(x0: 0)]),",
                " (id: \"m1\", abstract: true, overwrites: [P(r: 1)]),",
                " (id: \"m2\", abstract: true, overwrites: [P(r: 2)]),",
                " (id: \"b\", abstract: true, with: [\"m1\", \"m2\"]),",
                " (id: \"kf\", abstract: true, from: \"g\"),",
                " (id: \"e\", from: \"b\", with: [\"kf\"]),",
            ]),
            &["held_owned_value", "held_in_gap_fill"],
            &[],
        ),
        case(
            "a line's stacked sum pending to a taker, held after a gap fill, the taker's mixin coming from the line",
            stacked_files(&[
                " (id: \"a\", abstract: true, parts: [Q(u0: 0)]),",
                " (id: \"g\", abstract: true, parts: [P(x0: 0)]),",
                " (id: \"m1\", abstract: true, overwrites: [P(r: 1)]),",
                " (id: \"m2\", abstract: true, overwrites: [P(r: 2)]),",
                " (id: \"b\", abstract: true, with: [\"m1\", \"m2\"]),",
                " (id: \"k\", abstract: true, from: \"b\"),",
                " (id: \"kf\", abstract: true, from: \"g\"),",
                " (id: \"e\", from: \"a\", with: [\"k\", \"kf\"]),",
            ]),
            &["held_owned_value", "held_in_gap_fill"],
            &[],
        ),
    ]
}

/// What each path of a read gives, as text, from the read's faults and its entries: first the faults, then each entry
/// whole in the order the read gives them, by their derived `Debug` (one body for the two read types, as
/// `entries_read!` has one).
macro_rules! whole_text {
    ($faults:expr, $entries:expr) => {{
        let entries = $entries.iter().map(|entry| format!("{entry:?}"));
        std::iter::once(format!("{:?}", $faults)).chain(entries).collect::<Vec<String>>()
    }};
}

/// What each path of a read gives, as text (`whole_text!`): the read's faults, then each entry: its file, id and
/// `is_abstract`, its line's parts (each `KeptPart` with its name, text, file and place) and clashes' text and its
/// `uses`, or its fault. The
/// entry of `read_owned` (`lent` false) also gives its origins, which `read` does not make; the names of the files
/// (`Flats::files`) are not in the text.
fn whole_read(files: &[(&str, &str)], lent: bool) -> Vec<String> {
    if lent {
        read(&EveryPart, files, |flats| whole_text!(flats.faults, flats.entries))
    } else {
        let read = read_owned(&EveryPart, files);
        whole_text!(read.faults, read.entries)
    }
}

/// What `holds_differences` finds of one input.
struct Differences {
    /// Where a read with `Holds` and one without differ, as `holds_differences` says it.
    wrong: Vec<String>,
    /// Each kind of event of the library's tally with the number of times the read with `Holds` on met it.
    met: Vec<(&'static str, u32)>,
}

/// What differs between the read of `files` with `Holds` and the read with it off (`holds_off_for_tests`), through
/// `read_owned` and through `read`, each path's whole read (`whole_read`): for each path the count of entries when it
/// is not the same, and the first entry (the faults first) that is not the same text, each with both texts. And what
/// the read with `Holds` on met (`hold_events_for_tests`, as `read_owned` left it).
fn holds_differences(files: &[(String, String)]) -> Differences {
    let files = borrowed(files);
    let mut wrong = Vec::new();
    let mut met = Vec::new();
    for (path, lent) in [("read_owned", false), ("read", true)] {
        let with = whole_read(&files, lent);
        if !lent {
            met = scofflaw::hold_events_for_tests();
        }
        let without = {
            let _off = HoldsOff::on();
            whole_read(&files, lent)
        };
        if with.len() != without.len() {
            wrong.push(format!(
                "{path}: {} entries with Holds, {} without",
                with.len() - 1,
                without.len() - 1
            ));
        }
        if let Some(at) = with.iter().zip(&without).position(|(held, plain)| held != plain) {
            let what = if at == 0 { "the faults".to_string() } else { format!("entry {at}") };
            wrong.push(format!(
                "{path}: {what} reads\n WITH Holds    {}\n WITHOUT Holds {}",
                with[at], without[at]
            ));
        }
    }
    Differences { wrong, met }
}

/// How many differences of the differential a red run prints.
const HOLD_SHOWN: usize = 6;

/// The number of times `met` (a read's tally) has the event `name`; a name the tally has no event of is a panic.
fn times(met: &[(&'static str, u32)], name: &str) -> u32 {
    met.iter()
        .find(|(event, _)| *event == name)
        .map(|&(_, times)| times)
        .unwrap_or_else(|| panic!("the tally has no event {name}"))
}

#[test]
fn a_read_with_holds_gives_the_answers_and_faults_of_the_read_that_writes_every_patch_at_once() {
    // `Holds` only saves walks, so the read that writes every patch of a span at once, as before it, is
    // its whole specification (`holds_off_for_tests` turns it off). The fixed inputs (`hold_cases`) and `HOLD_SEEDS`
    // generated file sets (`seeded_hold_files`) are each read with `Holds` and without, and `holds_differences` says
    // what must be equal: the first assertion fails with "reads differ with and without Holds". The second, "met
    // fewer", fails when the read with `Holds` on met an event of `HOLD_KINDS` in fewer sets than the kind's floor, by
    // what it counted (`hold_events_for_tests`): the generator no longer makes the kind, or `Holds` no longer holds
    // what the event needs held. The third, "fixed case", fails when a case's read did not meet the events its name
    // claims.
    let events: Vec<&str> = scofflaw::hold_events_for_tests().iter().map(|&(name, _)| name).collect();
    let rows: Vec<&str> = HOLD_KINDS.iter().map(|kind| kind.0).collect();
    assert_eq!(events, rows, "the tally's events and the rows of HOLD_KINDS are not one list");
    let mut wrong: Vec<String> = Vec::new();
    let mut claims: Vec<String> = Vec::new();
    for HoldCase { what, files, meets, misses } in hold_cases() {
        let Differences { wrong: seen, met } = holds_differences(&files);
        wrong.extend(seen.into_iter().map(|why| format!("case, {what}: {why}")));
        let shown: Vec<String> = met.iter().filter(|m| m.1 > 0).map(|m| format!("{} {}", m.0, m.1)).collect();
        println!("case, {what}: met {}", shown.join(", "));
        claims.extend(
            meets
                .iter()
                .filter(|&&event| times(&met, event) == 0)
                .map(|event| format!("{what} met no {event}")),
        );
        claims.extend(
            misses.iter().filter(|&&event| times(&met, event) > 0).map(|event| format!("{what} met {event}")),
        );
    }
    let mut reach = [0_u64; HOLD_KINDS.len()];
    for seed in 1..=HOLD_SEEDS {
        let files = seeded_hold_files(seed);
        let Differences { wrong: seen, met } = holds_differences(&files);
        for (count, (event, ..)) in reach.iter_mut().zip(HOLD_KINDS) {
            *count += u64::from(times(&met, event) > 0);
        }
        if !seen.is_empty() {
            wrong.push(format!("seed {seed}, {files:?}: {}", seen.join("; ")));
        }
    }
    for (what, count) in HOLD_KINDS.iter().map(|k| k.1).zip(reach) {
        println!("{count} of {HOLD_SEEDS} file sets: {what}");
    }
    let shown: Vec<&str> = wrong.iter().take(HOLD_SHOWN).map(String::as_str).collect();
    assert_eq!(
        wrong.len(),
        0,
        "{} reads differ with and without Holds (first {}):\n{}",
        wrong.len(),
        shown.len(),
        shown.join("\n")
    );
    let short: Vec<String> = HOLD_KINDS
        .iter()
        .zip(reach)
        .filter_map(|(&(_, what, floor), count)| short_of(count, floor, &format!("files with {what}")))
        .collect();
    assert_eq!(
        short,
        Vec::<String>::new(),
        "the read with Holds on met fewer file sets of a kind than its floor"
    );
    assert_eq!(claims, Vec::<String>::new(), "a fixed case did not read as its name says (fixed case)");
}

/// `rows` as one entries file, and what it reads to through `read_owned` and `read`, which must agree: `Got::fault` is
/// the read's first fault (a file's, else the first faulting entry's in the file's order, so `b`'s only when no entry
/// before it faults), and the counts are `b`'s, none where `b` faults.
fn b_of(rows: &[&str]) -> Got {
    let text = format!("[\n{}\n]", rows.join("\n"));
    let files = [("f.scaffold", text.as_str())];
    on_both_paths(&text, |lent| run(&files, lent).got())
}

/// The file of `a` (abstract, `parts` as given), the rows of `mixins` as the case gives them
/// (the cases pass `M1_EMPTY`, the empty overwrite `P()`, `M2_X`, the overwrite `P(x: 1)`, and `M3_WHOLE`, the part
/// `P(x: 5)`) and `b`, from `a`, taking `with`. Each fault is the text the earlier version gives, read from its build.
fn hold_case(a_parts: &str, mixins: &[&str], with: &str) -> Got {
    let a = format!(" (id: \"a\", abstract: true, parts: [{a_parts}]),");
    let b = format!(" (id: \"b\", from: \"a\", with: [{with}]),");
    let mut rows = vec![a.as_str()];
    rows.extend_from_slice(mixins);
    rows.push(b.as_str());
    b_of(&rows)
}

const M1_EMPTY: &str = " (id: \"m1\", abstract: true, overwrites: [P()]),";
const M2_X: &str = " (id: \"m2\", abstract: true, overwrites: [P(x: 1)]),";
const M3_WHOLE: &str = " (id: \"m3\", abstract: true, parts: [P(x: 5)]),";

#[test]
fn an_empty_overwrite_neither_proves_a_part_nor_starts_a_hold() {
    // `P()` as the first patch of a part writes nothing, so it proves no text:
    // the next patch is the part's first and is written at once, where the earlier version held it and its fault moved
    // to the end of the span, where a later fault replaced it or a whole part that took the part out dropped it.
    // The tuple part `P(1, 2)`: `m2`'s `P(x: 1)` is the first patch to walk it, and faults there; `m3`'s whole part
    // after it changes nothing (the earlier version read `b` clean).
    let Got { fault, .. } = hold_case("P(1, 2)", &[M1_EMPTY, M2_X, M3_WHOLE], "\"m1\", \"m2\", \"m3\"");
    assert_eq!(fault.as_deref(), Some("b: m2 overwrites P: a field with no name"), "three mixins");
    let Got { fault, .. } = hold_case("P(1, 2)", &[M1_EMPTY, M2_X], "\"m1\", \"m2\"");
    assert_eq!(fault.as_deref(), Some("b: m2 overwrites P: a field with no name"), "two mixins");
    // A mixin that is no entry, last: the fault of `m2`'s overwrite stands, the earlier version gave `b takes the mixin
    // nope`.
    let Got { fault, .. } = hold_case("P(1, 2)", &[M1_EMPTY, M2_X], "\"m1\", \"m2\", \"nope\"");
    assert_eq!(fault.as_deref(), Some("b: m2 overwrites P: a field with no name"), "a missing mixin last");
    // A second part: `m3`'s overwrite of `Q` must not replace `m2`'s fault on `P`.
    let q = " (id: \"m3\", abstract: true, overwrites: [Q(y: 1)]),";
    let Got { fault, .. } = hold_case("P(1, 2), Q(1)", &[M1_EMPTY, M2_X, q], "\"m1\", \"m2\", \"m3\"");
    assert_eq!(fault.as_deref(), Some("b: m2 overwrites P: a field with no name"), "the Q pair");
    // The unit part `P` holds no field to overwrite: the same fault.
    let Got { fault, .. } = hold_case("P", &[M1_EMPTY, M2_X, M3_WHOLE], "\"m1\", \"m2\", \"m3\"");
    assert_eq!(fault.as_deref(), Some("b: m2 overwrites P: the part has no fields"), "the unit part");
}

#[test]
fn a_raw_name_in_an_overwrite_is_refused_before_any_patch_is_held() {
    // The `plain` gate of `patch` was reached by nothing: an overwrite's field names are
    // the walk's, which reads a raw name `r#0` as the index `0`, and `check_overwrite` refuses a raw identifier before
    // the entry's overwrites are read, so no patch carries a name that is not plain and the gate and its arm are gone.
    // This pins the refusal the claim rests on: the read's first fault is `m3`'s, the earlier version's text. `b`,
    // which takes `m3`, faults too, after it; `b`'s own fault is not pinned.
    let rows = [
        " (id: \"a\", abstract: true, parts: [P(x: 0)]),",
        " (id: \"m1\", abstract: true, overwrites: [P(x: 1)]),",
        " (id: \"m2\", abstract: true, overwrites: [P(y: 1)]),",
        " (id: \"m3\", abstract: true, overwrites: [P(r#0: 2)]),",
        " (id: \"b\", from: \"a\", with: [\"m1\", \"m2\", \"m3\"]),",
    ];
    let Got { fault, .. } = b_of(&rows);
    assert_eq!(
        fault.as_deref(),
        Some(
            "m3: m3 has an overwrite refused at f.scaffold, line 5, column 44: RawIdent is outside scofflaw's \
             subset of RON (docs/SPEC.md, Departures), near `r#0: 2)`"
        )
    );
}

#[test]
fn a_part_taken_out_whole_in_a_span_loses_the_patches_held_for_it() {
    // `m1` and `m2` overwrite `P` (the second held), `m3` writes it whole, taking the part
    // out of the flat. The held `y: 2` goes with the old part: `b`'s `P` is `m3`'s, as one write after another leaves
    // it.
    let rows = [
        " (id: \"a\", abstract: true, parts: [P(x: 0)]),",
        " (id: \"m1\", abstract: true, overwrites: [P(x: 1)]),",
        " (id: \"m2\", abstract: true, overwrites: [P(y: 2)]),",
        " (id: \"m3\", abstract: true, parts: [P(z: 3)]),",
        " (id: \"b\", from: \"a\", with: [\"m1\", \"m2\", \"m3\"]),",
    ];
    let Got { fault, b } = b_of(&rows);
    assert_eq!(fault, None);
    let want = Summary { parts: 1, clashes: 0, verbs: 0, tail: "P(z: 3)".to_string() };
    assert_eq!(
        b,
        Some(want),
        "b's parts, clashes, verbs and last part (its text is under `TAIL_BYTES`, so `tail` is all)"
    );
}

/// `b`'s one part (`want`), as the file of `r0`, `q0`, `m0` and then `rows` is read by both paths, no fault on either;
/// `label` says which case the rows are, for a failure's message. The three fixed rows are a fuzz
/// (`t1.hex`, line 2051 of it), the parts' texts given: `r0` holds `P0(x: 1)` and `P1(y: 2)`; `q0`, from `r0`, is
/// `r0`'s clone, its parts not filled, `P0` held; `m0`, taking `q0` and dropping `P0`, holds `P1(y: 2)` filled, the
/// only part of them filled. `rows` end with `b`, which takes `m0`: the third pin's `rows` are the fuzz's own `b`, the
/// first two pins' are other `b`s, each with a `P1` of another text held when `m0` is laid.
fn b_reads_with_m0_laid(label: &str, rows: &str, want: &str) {
    let text = format!(
        "[\n (id: \"r0\", abstract: true, parts: [P0(x: 1), P1(y: 2)]),\n (id: \"q0\", abstract: true, from: \
         \"r0\"),\n (id: \"m0\", abstract: true, with: [\"q0\"], drop: [\"P0\"]),\n{rows}]\n"
    );
    reads_as(&[("f.scaffold".to_string(), text)], "b", label, &[want]);
}

#[test]
fn a_mixins_filled_part_the_flat_already_holds_is_not_laid_again() {
    // The flat holds `P1(y: 9)` from the parent's line (`a`, abstract, which `b` is from), not from `m0`'s: `m0`'s
    // filled `P1(y: 2)` is not laid, neither beside it (`b` would read `P1` twice) nor in its place (`P1(y: 2)`), and
    // no `P0`: `b` reads `P1(y: 9)` once. The two texts differ, so each wrong answer reads as wrong. Each part's text
    // is held as written here, through both paths.
    let rows = concat!(
        " (id: \"a\", abstract: true, parts: [P1(y: 9)]),\n",
        " (id: \"b\", from: \"a\", with: [\"m0\"]),\n"
    );
    b_reads_with_m0_laid("a parent's line holds P1(y: 9)", rows, "P1(y: 9)");
}

#[test]
fn a_mixins_filled_part_an_earlier_mixin_laid_is_not_laid_again() {
    // The same, the flat holding `P1(y: 7)` from an earlier mixin (`n0`, which `b` takes before `m0`), not from a
    // parent's line: `b` reads `P1(y: 7)` once, not with `m0`'s `P1(y: 2)` beside it or in its place, and no `P0`. Each
    // part's text is held as written here, through both paths.
    let rows = concat!(
        " (id: \"n0\", abstract: true, parts: [P1(y: 7)]),\n",
        " (id: \"b\", with: [\"n0\", \"m0\"]),\n"
    );
    b_reads_with_m0_laid("an earlier mixin holds P1(y: 7)", rows, "P1(y: 7)");
}

#[test]
fn a_mixins_filled_part_the_flat_holds_from_the_mixins_own_line_is_not_laid_again() {
    // The fuzz row itself: `b`, from `m0`, takes `m0` and `q0`. `b`'s flat holds `P1(y: 2)` from its
    // parent `m0`'s own line (the slot filled), and the `P1(y: 2)` `m0` lays as a mixin is the same text by nature, so
    // this row catches a part laid twice (`b` reading `P1` beside itself), not one laid in place of the held one: the
    // first two pins hold that, each with a held text of its own. `q0` is taken above already, and is not laid again.
    // `b` reads `P1(y: 2)` once, and no `P0`.
    let rows = " (id: \"b\", from: \"m0\", with: [\"m0\", \"q0\"]),\n";
    b_reads_with_m0_laid("m0's own line holds P1(y: 2)", rows, "P1(y: 2)");
}

/// Fewer shapes timed on a path than this by the ratio test (a reading taken, `decide` asked of it), and it timed none
/// (`common::short_of`): each family's count is held to `FAMILY_SHAPES` before its shapes are timed, so this holds the
/// timing itself.
const TIMED_FLOOR: usize = 1;

/// The variable that names the families the ratio test times, `parts,rules` (`Axis` in lower case), every family when
/// it is unset: one fenced launch a family, and a plant run over the one family it reddens.
const FAMILIES: &str = "SCOFFLAW_APPLY_FAMILIES";

/// The families `FAMILIES` names, else all of `AXES`; a name no family has is a panic, never a family left out.
fn families() -> Vec<Axis> {
    let Some(set) = std::env::var_os(FAMILIES) else { return AXES.to_vec() };
    let set = set.to_string_lossy().into_owned();
    let named: Vec<Axis> = set
        .split(',')
        .map(|name| {
            let name = name.trim();
            AXES.into_iter()
                .find(|axis| format!("{axis:?}").eq_ignore_ascii_case(name))
                .unwrap_or_else(|| panic!("{FAMILIES}={set}: no family {name:?}"))
        })
        .collect();
    assert!(!named.is_empty(), "{FAMILIES}={set} names no family");
    named
}

/// One reading of a shape's ratio: its time at the small size and at the large one.
#[derive(Clone, Copy, Debug)]
struct Reading {
    small: Duration,
    large: Duration,
}

impl Reading {
    fn ratio(self) -> f64 {
        linear_ratio(self.small, self.large)
    }

    /// Whether the reading is at or past `LINEAR_BOUND`.
    fn red(self) -> bool {
        self.ratio() >= LINEAR_BOUND
    }
}

/// What the readings of one shape on one path so far say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    /// The shape is linear.
    Pass,
    /// The shape is at or past the bound.
    Fail,
    /// Another reading is needed.
    More,
}

/// How long the ratio test waits before a shape's third reading, so that load which slowed the first two has a chance
/// to pass.
const THIRD_READING_PAUSE: Duration = Duration::from_secs(1);

/// The verdict on the readings taken so far (as amended on 2026-11-29, and again on 2026-12-12 for a slowed large
/// size), no clock in it: a first reading under the bound passes;
/// at or past it, the shape is read a second time. A second reading at or past the bound whose small time is over twice
/// the first reading's fails the shape (both sizes slowed, and the ratio still red). A second reading at or past the
/// bound whose small time is no more than twice the first's may have had only its large size slowed by load (the gate
/// run on an earlier version read `parts.part.inherited.new` 9.6 then 9.5 times on CI, and 4.5 to 5.0 times on a quiet
/// machine at that version): the shape is read a third time, after `THIRD_READING_PAUSE`. A second reading under the
/// bound whose small time is over twice the first reading's is spoiled by load (its small size slowed, so its ratio
/// fell, and a quadratic shape would pass on it): the shape is read a third time too. The third reading decides alone,
/// failing the
/// shape if it is at or past the bound. A second reading under the bound whose small time is no more than twice the
/// first's passes. A shape past linear reads red every time, so it still fails, on its third reading.
fn decide(readings: &[Reading]) -> Verdict {
    match readings {
        [] => Verdict::More,
        [first] if first.red() => Verdict::More,
        [_] => Verdict::Pass,
        [first, second] if second.red() && second.small > first.small * 2 => Verdict::Fail,
        [_, second] if second.red() => Verdict::More,
        [first, second] if second.small > first.small * 2 => Verdict::More,
        [_, _] => Verdict::Pass,
        [.., third] if third.red() => Verdict::Fail,
        [..] => Verdict::Pass,
    }
}

/// A reading as `ms` at the small size and `ms` at the large one.
fn reading(small_ms: u64, large_ms: u64) -> Reading {
    Reading { small: Duration::from_millis(small_ms), large: Duration::from_millis(large_ms) }
}

#[test]
fn a_second_reading_spoiled_by_load_is_read_a_third_time() {
    // The rule `decide` holds, pinned on constructed readings, no clock. The first is a red one, 16.3 times.
    let first = reading(300, 4_890);
    assert!((first.ratio() - 16.3).abs() < 0.01, "{:?}", first.ratio());
    for (what, readings, want) in [
        ("no reading yet", vec![], Verdict::More),
        ("a first reading under the bound passes", vec![reading(300, 1_200)], Verdict::Pass),
        ("a first reading at or past it is read again", vec![first], Verdict::More),
        // The case this rule is for (`rules.ruledoverwrite.twomixinsown.same` read 16.3, then 6.7 with its small time
        // inflated by load): under the old rule a pass, now a third reading.
        (
            "a second reading under the bound whose small time is over twice the first's is spoiled",
            vec![first, reading(730, 4_891)],
            Verdict::More,
        ),
        // The real log (`rules.ruledpart.mixin.same` on `read`, fence job 20261129-145826-459941): 16.5 then 8.4 over
        // the small time of 8.5 times the first's, and both at or past the bound, a fail under the old rule and the
        // new.
        (
            "the second reading at or past the bound fails, spoiled or not",
            vec![
                Reading {
                    small: Duration::from_nanos(482_354_926),
                    large: Duration::from_nanos(7_965_421_707),
                },
                Reading {
                    small: Duration::from_nanos(4_096_978_478),
                    large: Duration::from_nanos(34_402_986_902),
                },
            ],
            Verdict::Fail,
        ),
        // The gate run on an earlier version (`parts.part.inherited.new` on `read`): 9.6 then 9.5 times with the small
        // time unchanged, only the large size slowed. A fail under the old rule, now a third reading.
        (
            "a second reading at or past the bound whose small time is no more than twice the first's is read again",
            vec![
                Reading { small: Duration::from_nanos(755_873), large: Duration::from_nanos(7_267_351) },
                Reading { small: Duration::from_nanos(757_025), large: Duration::from_nanos(7_200_750) },
            ],
            Verdict::More,
        ),
        ("a second reading at the bound is read again", vec![first, reading(500, 4_000)], Verdict::More),
        (
            "a third reading after a red second at or past the bound fails",
            vec![first, reading(500, 4_000), reading(310, 4_900)],
            Verdict::Fail,
        ),
        (
            "a third reading after a red second under the bound passes",
            vec![first, reading(500, 4_000), reading(300, 1_250)],
            Verdict::Pass,
        ),
        (
            "a spoiled second reading at or past the bound fails",
            vec![first, reading(700, 6_000)],
            Verdict::Fail,
        ),
        (
            "a second reading under the bound, small time twice the first's, passes",
            vec![first, reading(600, 4_000)],
            Verdict::Pass,
        ),
        (
            "a second reading under the bound, small time under the first's, passes",
            vec![first, reading(280, 1_900)],
            Verdict::Pass,
        ),
        (
            "a third reading at or past the bound fails",
            vec![first, reading(730, 4_891), reading(300, 2_400)],
            Verdict::Fail,
        ),
        (
            "a third reading under the bound passes",
            vec![first, reading(730, 4_891), reading(300, 1_500)],
            Verdict::Pass,
        ),
        // The third reading decides alone: a small time over twice the first's does not ask for a fourth.
        (
            "a third reading is never followed by a fourth",
            vec![first, reading(730, 4_891), reading(900, 4_000)],
            Verdict::Pass,
        ),
    ] {
        assert_eq!(decide(&readings), want, "{what}: {readings:?}");
    }
}

#[test]
fn every_apply_shape_is_applied_in_linear_time() {
    // The apply is linear in its input for every verb it applies. Every shape the generator builds (the
    // product and the reaches; a shape added to it is timed here with no test written for it), at `RATIO_SIZES` on
    // `read_owned` and `read`, each the best of five with its result checked after the clock stops (`shape_time`: a
    // shape that faults or reads to anything else panics, so none passes as linear by failing early): its time at four
    // times the size under `LINEAR_BOUND` times its time at the size. A loaded machine is told from a cost past linear
    // so (as amended 2026-11-29): a shape at or past the bound is timed a
    // second time, both sizes again; a second reading at or past the bound fails it when its small time is over twice
    // the first reading's, and is otherwise timed a third time after a pause (only the large size may have slowed); a
    // second reading under the bound whose small time is over twice the first reading's is spoiled by load (the small
    // size slowed, so the ratio fell, which would pass a quadratic shape), and the shape is then timed a third time;
    // the third reading decides alone (`decide`,
    // pinned with constructed readings by `a_second_reading_spoiled_by_load_is_read_a_third_time`). A red names the
    // shape, the path, both times and the ratio of each reading. `SCOFFLAW_APPLY_FAMILIES` times only the families it
    // names, each held to its count in `FAMILY_SHAPES` before it is timed, every family's to `TOTAL_SHAPES`, and the
    // shapes timed on a path, each with a reading taken, to `TIMED_FLOOR`. The table in an earlier version had 51
    // shapes at or past the bound; in a later version's code 50 of them and the seven reaches were (51 less one plus
    // the seven); each spot is a map built once a patch, a stack or an entry now, or a set swept once a
    // run. Three (the fan-out, the ladder by entries and the wide line) are a part's patches held for one walk, a
    // ladder's rungs a map built once a read, and the origin fields walked only by a run that lays a part, with a text
    // numbered once where it lies.
    let mut red = Vec::new();
    let (mut shapes, mut timed) = (0, 0);
    let families = families();
    for &axis in &families {
        let built = generated(axis).0;
        assert_eq!(built.len(), family_shapes(axis), "{axis:?}: shapes built, against FAMILY_SHAPES");
        for shape in built {
            shapes += 1;
            for (path, lent) in [("read_owned", false), ("read", true)] {
                let time = |n| shape_time(&shape, n, lent);
                let mut readings: Vec<Reading> = Vec::new();
                let mut line = format!("{}\t{path}", shape.name());
                loop {
                    let verdict = decide(&readings);
                    if verdict != Verdict::More {
                        if verdict == Verdict::Fail {
                            let says: Vec<String> = readings
                                .iter()
                                .map(|r| format!("{:?} and {:?}: {:.1} times", r.small, r.large, r.ratio()))
                                .collect();
                            red.push(format!(
                                "{} on {path}: {} took {:?}, {} took {:?}: {:.1} times; again {}",
                                shape.name(),
                                RATIO_SIZES.0,
                                readings[0].small,
                                RATIO_SIZES.1,
                                readings[0].large,
                                readings[0].ratio(),
                                says[1..].join("; and again ")
                            ));
                        }
                        break;
                    }
                    if readings.len() == 2 {
                        std::thread::sleep(THIRD_READING_PAUSE);
                    }
                    let (small, large, ratio) = ratio_at(RATIO_SIZES, time);
                    let _ = write!(
                        line,
                        "\t{}{small:?}\t{large:?}\t{ratio:.1}",
                        if readings.is_empty() { "" } else { "again\t" }
                    );
                    readings.push(Reading { small, large });
                }
                timed += usize::from(!readings.is_empty());
                println!("{line}");
            }
        }
    }
    if AXES.iter().all(|axis| families.contains(axis)) {
        assert_eq!(shapes, TOTAL_SHAPES, "shapes built in all, against TOTAL_SHAPES");
    }
    assert_eq!(short_of(timed, TIMED_FLOOR, "shapes timed on a path"), None);
    println!("{shapes} shapes, {timed} timed on a path, {} red", red.len());
    assert!(red.is_empty(), "{} at or past {LINEAR_BOUND} by `decide`:\n{}", red.len(), red.join("\n"));
}

/// The variable that narrows `table` to the shapes it names.
const SHAPES: &str = "SCOFFLAW_APPLY_SHAPES";

/// The table of `axis`'s shapes: each one's best of five at the two sizes (`sizes`) on `read_owned` and `read`, in ms,
/// and the ratio on each path, marked where it reaches `LINEAR_BOUND`; then the combinations left out and why.
///
/// `SCOFFLAW_APPLY_SHAPES`, names or parts of names (`ladder,origins.over_a_wide`) separated by commas, times only the
/// shapes whose name holds one of them, and leaves the left out combinations unprinted: the table of the shapes a round
/// added, without the old ones.
fn table(axis: Axis) {
    let (built, left) = generated(axis);
    let (small, large) = sizes();
    let only: Option<Vec<String>> =
        std::env::var(SHAPES).ok().map(|set| set.split(',').map(|name| name.trim().to_string()).collect());
    let built: Vec<_> = built
        .into_iter()
        .filter(|shape| {
            only.as_ref().is_none_or(|names| names.iter().any(|name| shape.name().contains(name)))
        })
        .collect();
    let left = if only.is_some() { Vec::new() } else { left };
    println!("family {axis:?}: {} shapes, {} left out", built.len(), left.len());
    println!("shape\tread_owned {small} ms\t{large} ms\tratio\tread {small} ms\t{large} ms\tratio");
    for shape in &built {
        let mut row = shape.name();
        let mut over = false;
        for lent in [false, true] {
            let (small, large, ratio) = ratio_of(|n| shape_time(shape, n, lent));
            let _ = write!(
                row,
                "\t{:.3}\t{:.3}\t{ratio:.1}",
                small.as_secs_f64() * 1e3,
                large.as_secs_f64() * 1e3
            );
            over |= ratio >= LINEAR_BOUND;
        }
        if over {
            row.push_str("\tat or past the bound");
        }
        println!("{row}");
    }
    for l in &left {
        let refused = l.refused.map(|said| format!(" (refused: {said})")).unwrap_or_default();
        println!("left out\t{}\t{}{refused}", l.shape.name(), l.reason);
    }
}

/// The directory `the_apply_shapes_dumps` writes under, named by this environment variable.
const DUMPS: &str = "SCOFFLAW_APPLY_DUMPS";

/// The sizes a shape's result is dumped at: the three `every_apply_shape_reads_as_it_expects_at_a_small_size` reads at
/// and the table's small one.
const DUMP_SIZES: [usize; 4] = [SMALL_SIZES[0].0, SMALL_SIZES[1].0, SMALL_SIZES[2].0, SMALL];

/// The variable that adds sizes to `DUMP_SIZES` for one run (`20000`), comma separated.
const DUMP_MORE: &str = "SCOFFLAW_APPLY_DUMP_MORE";

/// A read's faults and entries, one a line, each whole by its `Debug`: an entry's file, id and line (every part's
/// name, text, file and place, every verb and its effects, every clash with its `then`, and the origins a `read_owned`
/// keeps) or its fault.
fn dumped<F: std::fmt::Debug, E: std::fmt::Debug>(head: &str, faults: &[F], entries: &[E]) -> String {
    let mut out = format!("{head}\n");
    for fault in faults {
        let _ = writeln!(out, "fault {fault:?}");
    }
    for entry in entries {
        let _ = writeln!(out, "{entry:?}");
    }
    out
}

/// The sizes the clash notes' file is dumped at, held so that two builds whose `LOOKUPS` differ dump the same files:
/// one note; `LOOKUPS`, the most that scan; the first past it; and twice it.
const NOTE_SIZES: [usize; 4] = [1, 32, 33, 64];

/// `NOTE_SIZES`, checked against `LOOKUPS` read from the switch: a build whose `LOOKUPS` moved is red, not dumped at
/// other sizes.
fn note_sizes() -> [usize; 4] {
    let lookups = switch("LOOKUPS");
    assert_eq!(NOTE_SIZES, [1, lookups, lookups + 1, 2 * lookups], "NOTE_SIZES against LOOKUPS ({lookups})");
    NOTE_SIZES
}

/// The clash notes the generator's shapes do not reach, in one file of `k` clashing fields: `m1` and `m2` each write
/// `Wide` whole, so a taker of both clashes on each of its `k` fields, and `o1` and `o2` each overwrite all `k`. The
/// takers' own lines are what their notes read: `holds` writes `Wide` with every field (each note its value), `lacks`
/// writes it with none of them (`its default`), `open` writes one that does not close (`its text does not read`),
/// `none` writes nothing of it (no note), and the abstract `held`, taking `o1` and `o2` with no part to lay them on,
/// overwrites `f0` alone (its pending value for `f0`, no note for the others).
fn clash_notes(k: usize) -> String {
    let mut text = String::from("[\n");
    for (id, v) in [("m1", 1), ("m2", 2)] {
        let _ = writeln!(text, "    (id: \"{id}\", abstract: true, parts: [Wide({})]),", wide_body(k, v));
    }
    for (id, v) in [("o1", 1), ("o2", 2)] {
        let _ =
            writeln!(text, "    (id: \"{id}\", abstract: true, overwrites: [Wide({})]),", wide_body(k, v));
    }
    let with = "with: [\"m1\", \"m2\"]";
    let _ = writeln!(text, "    (id: \"holds\", {with}, parts: [Wide({})]),", wide_body(k, 6));
    let _ = writeln!(text, "    (id: \"lacks\", {with}, parts: [Wide(other: 6)]),");
    let _ = writeln!(text, "    (id: \"open\", {with}, parts: [Wide(f0: 6]]),");
    let _ = writeln!(text, "    (id: \"none\", {with}),");
    let _ = writeln!(
        text,
        "    (id: \"held\", abstract: true, with: [\"o1\", \"o2\"], overwrites: [Wide(f0: 3)]),"
    );
    text.push(']');
    text
}

/// The levels of the diamonds that hold parts `the_apply_shapes_dumps` reads (2026-12-01: the clash answer shown
/// unchanged by `taken` a set).
const DIAMOND_PARTS_LEVELS: [usize; 4] = [2, 3, 8, 12];

/// `files` read through `read_owned` and `read`, each whole result written under `dir` as `name.read_owned.txt` and
/// `name.read.txt`.
fn dump(dir: &Path, name: &str, files: &[(&str, &str)]) {
    let owned = read_owned(&EveryPart, files);
    let lent = read(&EveryPart, files, |flats| {
        dumped(&format!("files {:?}", flats.files), &flats.faults, &flats.entries)
    });
    for (path, text) in [("read_owned", dumped("", &owned.faults, &owned.entries)), ("read", lent)] {
        let file = dir.join(format!("{name}.{path}.txt"));
        std::fs::write(&file, text).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    }
}

/// Every shape's whole result at each of `DUMP_SIZES` through `read_owned` and `read`, a file each
/// (`shape.size.path.txt`), the clash notes' at each of `note_sizes` (`notes.size.path.txt`), and a diamond's that
/// holds parts at each of `DIAMOND_PARTS_LEVELS` (`diamond_parts.levels.path.txt`), under the directory
/// `SCOFFLAW_APPLY_DUMPS` names: run on two builds of `src/` under these tests, the two directories compared whole say
/// whether a change of the apply changed an answer ("byte for byte"). `cargo test --release --test
/// apply -- --ignored the_apply_shapes_dumps`, the variable set.
#[test]
#[ignore = "writes every shape's whole result under SCOFFLAW_APPLY_DUMPS; run by name"]
fn the_apply_shapes_dumps() {
    let dir = PathBuf::from(std::env::var_os(DUMPS).unwrap_or_else(|| panic!("{DUMPS} names no directory")));
    std::fs::create_dir_all(&dir).expect("the dumps' directory");
    let mut read = 0;
    let more = env_sizes(DUMP_MORE).unwrap_or_default();
    for shape in AXES.into_iter().flat_map(|axis| generated(axis).0) {
        for n in DUMP_SIZES.into_iter().chain(more.iter().copied()) {
            dump(&dir, &format!("{}.{n}", shape.name()), &borrowed(&shape.files(n)));
            read += 1;
        }
    }
    for k in note_sizes() {
        dump(&dir, &format!("notes.{k}"), &[("notes.scaffold", &clash_notes(k))]);
        read += 1;
    }
    for levels in DIAMOND_PARTS_LEVELS {
        dump(&dir, &format!("diamond_parts.{levels}"), &[("diamond.scaffold", &diamond_with_parts(levels))]);
        read += 1;
    }
    println!("{read} file sets, two dumps each, under {}", dir.display());
}

/// One family a launch: `cargo test --release --test apply -- --ignored --nocapture
/// --test-threads=1 the_apply_shapes_table::parts`, or the module's name for every family and `nest_review`.
mod the_apply_shapes_table {
    use super::{Axis, review_inputs, review_time, table};

    #[test]
    #[ignore = "times a family's shapes; run by name"]
    fn parts() {
        table(Axis::Parts);
    }

    #[test]
    #[ignore = "times a family's shapes; run by name"]
    fn fields() {
        table(Axis::Fields);
    }

    #[test]
    #[ignore = "times a family's shapes; run by name"]
    fn verbs() {
        table(Axis::Verbs);
    }

    #[test]
    #[ignore = "times a family's shapes; run by name"]
    fn drops() {
        table(Axis::Drops);
    }

    #[test]
    #[ignore = "times a family's shapes; run by name"]
    fn rules() {
        table(Axis::Rules);
    }

    #[test]
    #[ignore = "times a family's shapes; run by name"]
    fn entries() {
        table(Axis::Entries);
    }

    #[test]
    #[ignore = "times a family's shapes; run by name"]
    fn nest() {
        table(Axis::Nest);
    }

    #[test]
    #[ignore = "times three nesting inputs at their own sizes; run by name"]
    fn nest_review() {
        // The inputs (`x7_diamond`, `x5_mixin_chain`, `x11_fanout`), best of five on both paths, no size
        // larger than these: a diamond doubles its work a level in the earlier version's code. Read at 0.26, 2.6,
        // 14.9 and 82 ms at 18 to 24 levels, 2.0 and 85.9 ms for the chain at 2,500 and 10,000 mixins, and 50, 802 and
        // 14,200 ms for the fan-out, on another loaded day.
        println!("input\tread_owned ms\tread ms");
        for review in review_inputs() {
            let owned = review_time(&review, false);
            let lent = review_time(&review, true);
            println!("{}\t{:.3}\t{:.3}", review.name, owned.as_secs_f64() * 1e3, lent.as_secs_f64() * 1e3);
        }
    }
}
