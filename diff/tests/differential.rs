//! The differential: scofflaw against RON 0.10.1 on 20,000 seeded cases and on
//! every corpus value case, and the generator's reach over every docs/SPEC.md production.

#[path = "../../tests/common/mod.rs"]
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use scofflaw::{Departure, ErrorKind};
use scofflaw_diff::generator::NAME_REFUSED;
use scofflaw_diff::scan_check::taken;
use scofflaw_diff::zoo::TYPES;
use scofflaw_diff::{
    DEPTH, FILE_MARKS, Gen, MAX_INPUT, NAME_MARKS, OursRead, PART_MARKS, ScanGen, Verdict, compare,
    departure_case_problem, ends_disagree, judge, names_disagree, paths_disagree, ron_ends_check,
    ron_ends_disagree, ron_names_check, ron_names_disagree, shows, skip_disagrees,
};

const SEEDS: u64 = 20_000;

/// How many disagreements a red run prints in full.
const SHOWN: usize = 40;

/// Fewer docs/SPEC.md productions than this, and the reader is not reading SPEC.md (`common::short_of`).
const PRODUCTION_FLOOR: usize = 40;

fn crate_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The docs/SPEC.md production ids, as the gate reads them (`tools/gate.py --productions`, its `spec_productions`): the
/// one reader of them, so the gate's `spec` check and this crate's reach count the same ids.
fn spec_productions() -> BTreeSet<String> {
    gate_lines("--productions")
}

/// The names of docs/SPEC.md's Departures table, as the gate reads them (`tools/gate.py --departures`, its
/// `spec_departures`).
fn spec_departures() -> BTreeSet<String> {
    gate_lines("--departures")
}

/// What `tools/gate.py` prints for `flag`, one a line.
fn gate_lines(flag: &str) -> BTreeSet<String> {
    let gate = crate_root().join("tools").join("gate.py");
    let out = Command::new("python3")
        .arg(&gate)
        .arg(flag)
        .output()
        .unwrap_or_else(|e| panic!("python3 {}: {e}", gate.display()));
    assert!(out.status.success(), "{} {flag}: {}", gate.display(), String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().lines().map(str::to_string).collect()
}

fn report(what: &str, disagreements: &[String]) -> String {
    let shown: Vec<&str> = disagreements.iter().take(SHOWN).map(String::as_str).collect();
    format!("{} {what} disagree (first {}):\n{}", disagreements.len(), shown.len(), shown.join("\n"))
}

/// `check` on the text of `Gen::case` for every seed, whatever its type: each case where it finds a difference.
fn seeded(check: impl Fn(&str) -> Option<String>) -> Vec<String> {
    (1..=SEEDS)
        .filter_map(|seed| {
            let (_, text) = Gen::new(seed).case();
            check(&text).map(|why| format!("seed {seed}, {text:?}: {why}"))
        })
        .collect()
}

#[test]
fn the_comparator_follows_od10() {
    assert_eq!(compare("bool", "true"), Verdict::Agree, "both accept, equal");
    assert_eq!(compare("i32", "0b101"), Verdict::Agree, "a departure of ours where RON accepts");
    assert_eq!(compare("i32", "\"x\""), Verdict::Agree, "both refuse");
    assert!(matches!(compare("NoSuchType", "1"), Verdict::Disagree(_)), "a type the zoo does not hold");
}

/// Each arm of `judge`, the comparator's one judgement, on answers given: the three that disagree fire, the three that
/// agree do not.
#[test]
fn each_arm_of_the_judgement_fires() {
    let accepts = || OursRead::Accepts("true".to_string());
    let ron_true = || Ok("true".to_string());
    let binary = || OursRead::Departure(Departure::BinaryInt, "ours".to_string());
    let disagree = |text, ours, ron| matches!(judge(text, ours, ron), Verdict::Disagree(_));
    assert!(disagree("true", accepts(), Ok("false".to_string())), "both accept, unequal");
    assert!(disagree("true", accepts(), Err("RON's error".to_string())), "ours accepts, RON refuses");
    assert!(
        disagree("true", OursRead::Refuses("ours".to_string()), ron_true()),
        "ours refuses by no departure"
    );
    assert!(
        disagree("5", binary(), Ok("5".to_string())),
        "ours refuses by a departure the text does not show"
    );
    assert_eq!(judge("true", accepts(), ron_true()), Verdict::Agree, "both accept, equal");
    assert_eq!(judge("0b101", binary(), Ok("5".to_string())), Verdict::Agree, "a departure the text shows");
    assert_eq!(
        judge("5", binary(), Err("RON's".to_string())),
        Verdict::Agree,
        "both refuse, whatever ours names"
    );
    assert_eq!(
        judge("true", OursRead::Refuses("ours".to_string()), Err("RON's".to_string())),
        Verdict::Agree,
        "both refuse"
    );
}

/// Each departure with a text of it (docs/SPEC.md, Departures): the text the decoder refuses by that name, read as a
/// `Value` but for `Base64Bytes`, which is a refusal only where bytes are read.
fn departure_texts() -> Vec<(Departure, String)> {
    vec![
        (Departure::RawString, "r\"x\"".to_string()),
        (Departure::ByteString, "b\"hi\"".to_string()),
        (Departure::Base64Bytes, "\"aGk=\"".to_string()),
        (Departure::ByteChar, "b'a'".to_string()),
        (Departure::BinaryInt, "0b101".to_string()),
        (Departure::OctalInt, "0o17".to_string()),
        (Departure::TypeSuffix, "1i32".to_string()),
        (Departure::Underscore, "1_000".to_string()),
        (Departure::InfNan, "-inf".to_string()),
        (Departure::Extension, "#![enable(implicit_some)] 1".to_string()),
        (Departure::TooDeep, format!("{}{}", "[".repeat(DEPTH + 1), "]".repeat(DEPTH + 1))),
        (Departure::RawIdent, "r#type".to_string()),
        (Departure::NonAsciiIdent, "\u{e9}".to_string()),
        (Departure::HexEscape, "\"\\x41\"".to_string()),
        (Departure::OddSpace, "\u{0B}1".to_string()),
        (Departure::BareDot, ".5".to_string()),
        (Departure::LeadingZero, "007".to_string()),
        (Departure::BareQuoteChar, "'''".to_string()),
    ]
}

/// The judgement takes a departure for agreement only where the text shows it. Every departure of
/// docs/SPEC.md's table has a text here that the decoder refuses by that name and that `shows` it; a text of one
/// departure shows few of the others, so a decoder that named every refusal alike would be caught on most of them;
/// and a plain value shows none.
#[test]
fn a_departure_is_one_its_text_shows() {
    let listed = spec_departures();
    let texts = departure_texts();
    let named: BTreeSet<String> = texts.iter().map(|(departure, _)| format!("{departure:?}")).collect();
    assert_eq!(named, listed, "a text for each departure of docs/SPEC.md's table, and for no other");
    for (departure, text) in &texts {
        if *departure != Departure::Base64Bytes {
            let refused = scofflaw::from_str::<scofflaw::Value>(text).map_err(|e| e.kind);
            assert_eq!(refused, Err(ErrorKind::Refused(*departure)), "{text:?} is refused as {departure:?}");
        }
        assert!(shows(*departure, text), "{text:?} shows {departure:?}");
        assert!(!shows(*departure, "true"), "a plain `true` shows no {departure:?}");
    }
    // The control the gate plants: every refusal named `Underscore`. Only a text with a `_` in it would pass.
    let as_underscore = texts.iter().filter(|(_, text)| shows(Departure::Underscore, text)).count();
    assert_eq!(as_underscore, 2, "`1_000` and `#![enable(implicit_some)] 1` alone hold a `_`");
}

/// What is wrong with the generator's reach: too few productions read from docs/SPEC.md, a production no kept case
/// wrote, or a written id docs/SPEC.md does not hold. `differential_agrees`'s one judgement of reach.
fn reach_problems(productions: &BTreeSet<String>, written: &BTreeMap<&str, u64>) -> Vec<String> {
    let mut problems = Vec::new();
    if let Some(short) =
        common::short_of(productions.len(), PRODUCTION_FLOOR, "productions read from docs/SPEC.md")
    {
        problems.push(short);
    }
    let unwritten: Vec<&str> =
        productions.iter().map(String::as_str).filter(|id| !written.contains_key(id)).collect();
    if !unwritten.is_empty() {
        problems.push(format!("productions no kept case wrote: {unwritten:?}"));
    }
    let unknown: Vec<&str> = written.keys().copied().filter(|id| !productions.contains(*id)).collect();
    if !unknown.is_empty() {
        problems.push(format!("written ids docs/SPEC.md does not hold: {unknown:?}"));
    }
    problems
}

#[test]
fn differential_agrees() {
    let mut disagreements = Vec::new();
    let mut written: BTreeMap<&'static str, u64> = BTreeMap::new();
    for seed in 1..=SEEDS {
        let mut generator = Gen::new(seed);
        let (ty, text) = generator.case();
        assert!(text.len() <= MAX_INPUT, "seed {seed}: {} bytes", text.len());
        if let Verdict::Disagree(why) = compare(&ty, &text) {
            disagreements.push(format!("seed {seed}, {ty}, {text:?}: Disagree({why})"));
        }
        for (id, n) in generator.written {
            *written.entry(id).or_insert(0) += n;
        }
    }
    let problems = reach_problems(&spec_productions(), &written);
    assert!(
        disagreements.is_empty() && problems.is_empty(),
        "{}\n{}",
        report("seeded cases", &disagreements),
        problems.join("\n")
    );
}

/// `reach_problems` on planted counts: each of its three conditions fires alone, and a full reach reads clean.
#[test]
fn each_reach_problem_fires() {
    let ids = |n: usize| -> BTreeSet<String> { (0..n).map(|i| format!("P-{i}")).collect() };
    let all = ids(PRODUCTION_FLOOR);
    let full: BTreeMap<&str, u64> = all.iter().map(|id| (id.as_str(), 1)).collect();
    assert!(reach_problems(&all, &full).is_empty(), "a full reach, its productions at the floor");
    let few = ids(PRODUCTION_FLOOR - 1);
    let few_written: BTreeMap<&str, u64> = few.iter().map(|id| (id.as_str(), 1)).collect();
    let floor = reach_problems(&few, &few_written);
    assert!(
        floor.len() == 1
            && floor[0].contains(&format!("{} productions read from docs/SPEC.md", PRODUCTION_FLOOR - 1)),
        "{floor:?}"
    );
    let mut short = full.clone();
    short.remove("P-3");
    let unwritten = reach_problems(&all, &short);
    assert!(unwritten.len() == 1 && unwritten[0].contains(r#"wrote: ["P-3"]"#), "{unwritten:?}");
    let mut extra = full.clone();
    extra.insert("P-planted", 1);
    let unknown = reach_problems(&all, &extra);
    assert!(unknown.len() == 1 && unknown[0].contains(r#"does not hold: ["P-planted"]"#), "{unknown:?}");
}

/// Every type of the zoo is one `Gen` draws a case for, and every one it draws is the zoo's (the
/// generator's own list once drifted from `TYPES`).
#[test]
fn the_generator_draws_every_zoo_type() {
    let mut drawn: BTreeSet<String> = BTreeSet::new();
    for seed in 1..=SEEDS {
        drawn.insert(Gen::new(seed).case().0);
    }
    let zoo: BTreeSet<String> = TYPES.iter().map(|ty| ty.to_string()).collect();
    assert_eq!(drawn, zoo);
}

/// `DEPTH`, the depth `diff/` states, is the crate's: scofflaw reads `DEPTH` brackets open at once and refuses one more
/// as `TooDeep` (docs/SPEC.md, P-depth-limit).
#[test]
fn the_depth_is_the_crates() {
    let nested = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
    assert!(scofflaw::from_str::<scofflaw::Value>(&nested(DEPTH)).is_ok(), "{DEPTH} brackets");
    let over = scofflaw::from_str::<scofflaw::Value>(&nested(DEPTH + 1));
    assert!(
        over.as_ref().is_err_and(|e| e.kind == scofflaw::ErrorKind::Refused(scofflaw::Departure::TooDeep)),
        "{} brackets: {over:?}",
        DEPTH + 1
    );
}

/// The departure cases RON 0.10.1 refuses as their type, each with why it stands: `every_departure_case_is_one_ron_reads`
/// passes these alone, and only while RON still refuses each.
const RON_REFUSES_TOO: &[(&str, &str)] = &[
    (
        "dep_nonasciiident_after_word_typed",
        "A typed case: `true` then a non-ASCII letter read as a `bool` pins the lexer's own NonAsciiIdent check \
     after a keyword, at the letter; RON refuses it too (`Expected boolean`), so by `expect`'s rule it names no \
     departure. It stays as it is, named here, and this test goes red if RON ever reads it",
    ),
    (
        "dep_typesuffix_hex_ron_refuses",
        "docs/SPEC.md, Known differences from RON: `0x1u8` is refused as TypeSuffix, a departure's name \
     on a text RON refuses anyway. It stays as it is, and this test goes red if RON ever reads it",
    ),
    (
        "dep_baredot_ron_refuses",
        "docs/SPEC.md, Known differences from RON: a lone `.` read as an `f64` is refused as BareDot, \
     a departure's name on a text RON refuses anyway. It stays as it is, and this test goes red if RON ever reads it",
    ),
    (
        "dep_underscore_after_dot_ron_refuses",
        "docs/SPEC.md, Known differences from RON: `1._5` is refused as Underscore, a departure's name \
     on a text RON refuses anyway. It stays as it is, and this test goes red if RON ever reads it",
    ),
];

/// Every corpus value case that names a departure holds a text RON 0.10.1 reads as its type (`expect`'s rule, by its
/// one implementation `departure_case_problem`), but those `RON_REFUSES_TOO` names; and that rule fires on a text RON
/// refuses.
#[test]
fn every_departure_case_is_one_ron_reads() {
    let (departures, problems) = departure_problems(&common::value_cases());
    let short = common::short_of(departures, DEPARTURE_FLOOR, "departure cases");
    assert_eq!(short, None);
    assert!(problems.is_empty(), "departure cases RON does not read:\n{}", problems.join("\n"));
    assert!(departure_case_problem("i32", "\"x\"").is_some(), "a text RON refuses");
    assert!(departure_case_problem("NoSuchType", "1").is_some(), "a type the zoo does not hold");
}

/// No more corpus value cases naming a departure than this, and `every_departure_case_is_one_ron_reads` reads too few
/// to stand.
const DEPARTURE_FLOOR: usize = 20;

/// The value cases of `paths` that name a departure, and each RON does not read as `RON_REFUSES_TOO` says.
fn departure_problems(paths: &[PathBuf]) -> (usize, Vec<String>) {
    let mut problems = Vec::new();
    let mut departures = 0;
    for path in paths {
        let text = common::text_of(path);
        let name = common::stem_of(path);
        let Some(departure) = common::header(&text, "departure") else {
            continue;
        };
        departures += 1;
        let ty = common::header(&text, "type").unwrap_or_else(|| panic!("{name}: no `// type:` header"));
        let allowed = RON_REFUSES_TOO.iter().any(|(case, _)| *case == name);
        match departure_case_problem(ty, &text) {
            Some(why) if !allowed => problems.push(format!("{name}: departure {departure}, yet {why}")),
            None if allowed => problems.push(format!("{name}: in RON_REFUSES_TOO, yet RON reads it")),
            _ => {}
        }
    }
    (departures, problems)
}

/// The departure floor's witness: the corpus cut to its first departure case counts that one, and the floor's check
/// reads it red.
#[test]
fn the_departure_floor_reads_red_on_a_short_corpus() {
    let paths = common::value_cases();
    let first = paths
        .iter()
        .position(|path| common::header(&common::text_of(path), "departure").is_some())
        .expect("a departure case");
    let (departures, _) = departure_problems(paths.get(..=first).expect("the cut"));
    assert_eq!(departures, 1);
    assert!(common::short_of(departures, DEPARTURE_FLOOR, "departure cases").is_some());
}

/// The skip against the read on every seeded text, whatever its type: a capture refuses what the read
/// refuses, by the same error, and takes the whole value where the read accepts.
#[test]
fn the_skip_agrees_with_the_read() {
    let disagreements = seeded(skip_disagrees);
    assert!(disagreements.is_empty(), "{}", report("seeded skips", &disagreements));
}

/// The end-finder against the lexer on every seeded text, whatever its type: where the text reads as a
/// `Raw`, `part_end` from its start ends where the capture ends; elsewhere it neither panics nor splits a character.
#[test]
fn the_ends_agree_with_the_lexer() {
    let disagreements = seeded(ends_disagree);
    assert!(disagreements.is_empty(), "{}", report("seeded ends", &disagreements));
}

/// The end-finder against RON 0.10.1, where the lexer refuses and so
/// `ends_disagree` compares nothing: on `SEEDS` lists of `ScanGen::part_list`, raw strings, byte strings, byte chars and raw
/// identifiers straight after `:`, an odd space, an open bracket or a comma, and on `SEEDS` files of `ScanGen::file`. Most
/// lists must be read by RON and so compared, and each thing the generator writes must stand in some list compared.
#[test]
fn the_ends_agree_with_ron() {
    let mut disagreements = Vec::new();
    let mut compared = 0u64;
    let mut reached: BTreeSet<&'static str> = BTreeSet::new();
    let mut drawn: BTreeSet<&'static str> = BTreeSet::new();
    for seed in 1..=SEEDS {
        let mut generator = ScanGen::new(seed);
        let text = generator.part_list();
        drawn.extend(generator.part_marks.iter().copied());
        let check = ron_ends_check(&text, scofflaw::part_end_for_tests);
        if let Some(why) = check.differs {
            disagreements.push(format!("seed {seed}: {why}"));
        }
        if check.compared {
            compared += 1;
            reached.extend(generator.part_marks.iter().copied());
        }
        let file = ScanGen::new(seed).file();
        if let Some(why) = ron_ends_disagree(&file) {
            disagreements.push(format!("seed {seed}, a file: {why}"));
        }
    }
    assert!(disagreements.is_empty(), "{}", report("ends against RON", &disagreements));
    let marks = MarkReach { compared, floor: SEEDS * 9 / 10, reach: &PART_MARKS, drawn_only: &[] };
    let problems = mark_problems(&marks, &reached, &drawn);
    assert!(problems.is_empty(), "the lists' reach:\n{}", problems.join("\n"));
}

/// A scan check's reach over `SEEDS` texts: how many were compared and the floor that count must reach, the marks some
/// compared text must hold, and the marks a text may be drawn with though none is compared, each of which some text
/// must hold.
struct MarkReach<'a> {
    compared: u64,
    floor: u64,
    reach: &'a [&'a str],
    drawn_only: &'a [&'a str],
}

/// What is wrong with a scan check's reach, given the marks of the texts compared (`reached`) and of every text drawn
/// (`drawn`): too few compared, a mark of `reach` in no text compared, a mark of `drawn_only` in no text drawn, or a
/// mark drawn that neither list holds. The one judgement of `the_ends_agree_with_ron` and `the_names_agree_with_ron`,
/// two-way as `reach_problems` is.
fn mark_problems(marks: &MarkReach<'_>, reached: &BTreeSet<&str>, drawn: &BTreeSet<&str>) -> Vec<String> {
    let mut problems = Vec::new();
    if let Some(short) = common::short_of(marks.compared, marks.floor, "compared") {
        problems.push(short);
    }
    let unreached: Vec<&str> = marks.reach.iter().copied().filter(|mark| !reached.contains(mark)).collect();
    if !unreached.is_empty() {
        problems.push(format!("marks no text compared holds: {unreached:?}"));
    }
    let undrawn: Vec<&str> = marks.drawn_only.iter().copied().filter(|mark| !drawn.contains(mark)).collect();
    if !undrawn.is_empty() {
        problems.push(format!("marks no text drawn holds: {undrawn:?}"));
    }
    let unnamed: Vec<&str> = drawn
        .iter()
        .copied()
        .filter(|mark| !marks.reach.contains(mark) && !marks.drawn_only.contains(mark))
        .collect();
    if !unnamed.is_empty() {
        problems.push(format!("marks drawn that no list names: {unnamed:?}"));
    }
    problems
}

/// `mark_problems` on planted marks: each of its four conditions fires alone, and a full reach reads clean.
#[test]
fn each_mark_problem_fires() {
    let reach = ["a", "b"];
    let drawn_only = ["refused"];
    let marks = |compared: u64| MarkReach { compared, floor: 10, reach: &reach, drawn_only: &drawn_only };
    let set = |items: &[&'static str]| -> BTreeSet<&'static str> { items.iter().copied().collect() };
    let (reached, drawn) = (set(&["a", "b"]), set(&["a", "b", "refused"]));
    assert!(mark_problems(&marks(10), &reached, &drawn).is_empty(), "a full reach, compared at the floor");
    let floor = mark_problems(&marks(9), &reached, &drawn);
    assert!(floor.len() == 1 && floor[0].contains("9 compared"), "{floor:?}");
    let unreached = mark_problems(&marks(11), &set(&["a"]), &drawn);
    assert!(unreached.len() == 1 && unreached[0].contains(r#"compared holds: ["b"]"#), "{unreached:?}");
    let undrawn = mark_problems(&marks(11), &reached, &set(&["a", "b"]));
    assert!(undrawn.len() == 1 && undrawn[0].contains(r#"drawn holds: ["refused"]"#), "{undrawn:?}");
    let unnamed = mark_problems(&marks(11), &reached, &set(&["a", "b", "refused", "planted"]));
    assert!(unnamed.len() == 1 && unnamed[0].contains(r#"no list names: ["planted"]"#), "{unnamed:?}");
}

/// The witnesses for `ron_ends_check`, one an arm, through its one implementation: a part RON reads as another value
/// (the cuts fall at commas, so only the value tells), a part RON reads as its value but followed by more of it, and
/// no part found where RON reads one, each reported where RON reads the list; `part_end` itself is reported on none.
#[test]
fn the_ron_check_goes_red_on_a_drifted_end() {
    let by_value = "[(1,2),3,4]";
    let cut_at_commas = |_: &str, from: usize| -> Option<usize> {
        match from {
            1 => Some(3),
            4 => Some(8),
            9 => Some(10),
            _ => None,
        }
    };
    let by_follow = "[1.0e0, 2]";
    let short = |_: &str, from: usize| (from == 1).then_some(4_usize);
    let by_none = r#"[r"x\", 1]"#;
    let none = |_: &str, _: usize| None;
    for (text, drift) in [
        (by_value, &cut_at_commas as &dyn Fn(&str, usize) -> Option<usize>),
        (by_follow, &short),
        (by_none, &none),
    ] {
        let check = ron_ends_check(text, drift);
        assert!(check.compared && check.differs.is_some(), "{text:?}: {check:?}");
        assert_eq!(ron_ends_disagree(text), None, "{text:?}");
    }
    // A first input: the old end-finder cut it after `Foo(a:r#"x")` and read `Evil` as a second part.
    let review = r##"[Foo(a:r#"x"),Evil(y:r#"z"#)]"##;
    let old_cut = |_: &str, from: usize| (from == 1).then_some(13_usize);
    assert!(ron_ends_check(review, old_cut).differs.is_some(), "the old end-finder's cut");
    assert_eq!(ron_ends_disagree(review), None);
    assert!(!ron_ends_check("(1, 2)", none).compared, "no list, nothing compared");
}

/// A part's name against the lexer on every seeded text, whatever its type: where the
/// lexer reads the text's first token, `name_of` from that token's start names it when it is an identifier and gives no
/// name otherwise; elsewhere it does not panic.
#[test]
fn the_names_agree_with_the_lexer() {
    let disagreements = seeded(names_disagree);
    assert!(disagreements.is_empty(), "{}", report("seeded names", &disagreements));
}

/// A part's name against RON 0.10.1, where the lexer refuses every raw identifier and
/// so `names_disagree` compares nothing: on `SEEDS` parts of `ScanGen::raw_name_part`, raw identifiers whose names hold
/// ASCII, `.`, `+`, `-`, combining marks, other `ident_like` characters and odd spaces, and on `SEEDS` texts of
/// `Gen::case`, the name `name_of` gives is the variant name RON reads (`ron_names_check`). Most parts must be read by RON
/// and so compared, each thing in `NAME_MARKS` must stand in some part compared, and each in `NAME_REFUSED` in some
/// part drawn (`mark_problems`).
#[test]
fn the_names_agree_with_ron() {
    let mut disagreements = Vec::new();
    let mut compared = 0u64;
    let mut reached: BTreeSet<&'static str> = BTreeSet::new();
    let mut drawn: BTreeSet<&'static str> = BTreeSet::new();
    for seed in 1..=SEEDS {
        let mut generator = ScanGen::new(seed);
        let text = generator.raw_name_part();
        drawn.extend(generator.name_marks.iter().copied());
        let check = ron_names_check(&text, scofflaw::name_of_for_tests);
        if let Some(why) = check.differs {
            disagreements.push(format!("seed {seed}: {why}"));
        }
        if check.compared {
            compared += 1;
            reached.extend(generator.name_marks.iter().copied());
        }
        let (_, case) = Gen::new(seed).case();
        if let Some(why) = ron_names_disagree(&case) {
            disagreements.push(format!("seed {seed}, a case: {why}"));
        }
    }
    assert!(disagreements.is_empty(), "{}", report("names against RON", &disagreements));
    let marks = MarkReach { compared, floor: SEEDS * 3 / 4, reach: &NAME_MARKS, drawn_only: &NAME_REFUSED };
    let problems = mark_problems(&marks, &reached, &drawn);
    assert!(problems.is_empty(), "the names' reach:\n{}", problems.join("\n"));
}

/// The witnesses for `ron_names_check`, through its one implementation: a raw name cut at a combining mark (the old
/// `is_alphanumeric` run), a raw name run over an odd space RON skips, and a name lost, each reported where RON reads the
/// part; `name_of` itself is reported on none, and a text RON does not read compares nothing.
#[test]
fn the_ron_name_check_goes_red_on_a_drifted_name() {
    fn alphanumeric(t: &str) -> Option<&str> {
        let raw = t.strip_prefix("r#")?;
        let end = raw
            .find(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '.' | '+' | '-'))
            .unwrap_or(raw.len());
        raw.get(..end)
    }
    fn past_odd(t: &str) -> Option<&str> {
        let raw = t.strip_prefix("r#")?;
        raw.get(..raw.find('(').unwrap_or(raw.len()))
    }
    fn lost(_: &str) -> Option<&str> {
        None
    }
    for (text, drift) in [
        ("r#Cafe\u{301}(1)", alphanumeric as fn(&str) -> Option<&str>),
        ("r#Mid\u{B7}dot(1)", alphanumeric),
        ("r#Weight\u{200E}(1)", past_odd),
        ("/* c */ r#Weight(1)", lost),
    ] {
        let check = ron_names_check(text, drift);
        assert!(check.compared && check.differs.is_some(), "{text:?}: {check:?}");
        assert_eq!(ron_names_disagree(text), None, "{text:?}");
    }
    assert!(!ron_names_check("r#Weight", lost).compared, "RON reads no newtype variant, nothing compared");
}

/// What is wrong with the scan paths' reach over `SEEDS` files: too few taken by bytes, too few handed over, or a mark of
/// `FILE_MARKS` that handed over no file holding it alone. `the_scan_paths_agree`'s one judgement of reach.
fn scan_reach_problems(taken: u64, handed_over: u64, alone_over: &BTreeSet<&str>) -> Vec<String> {
    let mut problems = Vec::new();
    if taken < SEEDS / 10 || handed_over < SEEDS / 10 {
        problems.push(format!("{taken} files taken, {handed_over} handed over, of {SEEDS}"));
    }
    let unreached: Vec<&str> = FILE_MARKS.iter().copied().filter(|mark| !alone_over.contains(mark)).collect();
    if !unreached.is_empty() {
        problems.push(format!("no file holding only these was handed over: {unreached:?}"));
    }
    problems
}

/// The byte scanner against the derived read on `SEEDS` files of `ScanGen::file`: where
/// the scanner takes a file, at each cap `paths_disagree` reads, it reads what the derived read reads. The generator
/// must reach both paths: a share of files taken, a share handed over, and each thing it writes outside the scanner's
/// subset handing over some file that holds that thing alone (and nothing else outside the subset: `FILE_MARKS`).
#[test]
fn the_scan_paths_agree() {
    let mut disagreements = Vec::new();
    let (mut taken_by_bytes, mut handed_over) = (0u64, 0u64);
    let mut alone_over: BTreeSet<&'static str> = BTreeSet::new();
    for seed in 1..=SEEDS {
        let mut generator = ScanGen::new(seed);
        let text = generator.file();
        assert!(text.len() <= MAX_INPUT, "seed {seed}: {} bytes", text.len());
        if let Some(why) = paths_disagree(&text) {
            disagreements.push(format!("seed {seed}, {text:?}: {why}"));
        }
        let marks: BTreeSet<&'static str> = generator.file_marks.iter().copied().collect();
        if taken(&text, 10_000) {
            taken_by_bytes += 1;
        } else {
            handed_over += 1;
            if marks.len() == 1 {
                alone_over.extend(marks);
            }
        }
    }
    println!(
        "scan paths: {taken_by_bytes} of {SEEDS} seeded files taken by bytes, {handed_over} handed over"
    );
    assert!(disagreements.is_empty(), "{}", report("seeded files", &disagreements));
    let problems = scan_reach_problems(taken_by_bytes, handed_over, &alone_over);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// `scan_reach_problems` on planted counts: too few taken, too few handed over, and a mark never alone each fire, and a
/// full reach reads clean.
#[test]
fn each_scan_reach_problem_fires() {
    let all: BTreeSet<&str> = FILE_MARKS.iter().copied().collect();
    let enough = SEEDS / 10;
    assert!(scan_reach_problems(enough, enough, &all).is_empty(), "a full reach");
    let few_taken = scan_reach_problems(enough - 1, SEEDS - enough + 1, &all);
    assert!(few_taken.len() == 1 && few_taken[0].contains("files taken"), "{few_taken:?}");
    let few_over = scan_reach_problems(SEEDS - enough + 1, enough - 1, &all);
    assert!(few_over.len() == 1 && few_over[0].contains("handed over, of"), "{few_over:?}");
    let mut short = all.clone();
    short.remove("stray comma");
    let unreached = scan_reach_problems(enough, enough, &short);
    assert!(unreached.len() == 1 && unreached[0].contains(r#"over: ["stray comma"]"#), "{unreached:?}");
}

#[test]
fn the_corpus_agrees() {
    let mut disagreements = Vec::new();
    for path in &common::value_cases() {
        let text = common::text_of(path);
        let name = common::stem_of(path);
        let ty = common::header(&text, "type").unwrap_or_else(|| panic!("{name}: no `// type:` header"));
        if let Verdict::Disagree(why) = compare(ty, &text) {
            disagreements.push(format!("{name}, {ty}: Disagree({why})"));
        }
    }
    assert!(disagreements.is_empty(), "{}", report("corpus value cases", &disagreements));
}
