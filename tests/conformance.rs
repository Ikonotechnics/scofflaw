//! The conformance corpus: `corpus/value/` cases (a text, a zoo type, the expected `{:?}` or error) and `corpus/file/`
//! cases (scaffold files and the flattened dump they read to). The format is in `corpus/README.md`; the grammar the
//! cases cite is `docs/SPEC.md`.
//!
//! The value cases run through `scofflaw::from_str`; the file cases through the read,
//! which reads every file on the lexer.
//!
//! `CORPUS_WRITE=1 cargo test --test conformance` rewrites each file case's `expect.txt` from the read; a case whose text
//! changes is looked at before it is committed, never taken blind (`corpus/README.md`).

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::string_slice
)]

mod common;
mod zoo;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use common::{WHOLE_FILE, file_cases, header, name_of, offset_of, short_of, text_of, value_cases};
use scofflaw::{At, Error, ErrorKind, Parts, Read, ReadLine, from_part, from_str, quote, read_owned};

/// The error kinds a value case's `.expect` may name, by variant (no payload).
const KINDS: &[&str] = &["Expected", "Unexpected", "Eof", "NumberRange", "Custom"];

/// A part the schema gives a zoo type: its name, how the schema adds it, and how its decode is shown.
struct ZooPart {
    name: &'static str,
    add: fn(&mut Parts, &str),
    show: fn(&ReadLine, &str) -> Option<String>,
}

fn add<T: serde::de::DeserializeOwned>(parts: &mut Parts, name: &str) {
    parts.add::<T>(name);
}

const fn zoo_part<T: serde::de::DeserializeOwned + std::fmt::Debug>(name: &'static str) -> ZooPart {
    ZooPart { name, add: add::<T>, show: show::<T> }
}

/// The parts the schema gives a zoo type, one list read by `schema` and by `decoded`.
const ZOO_PARTS: [ZooPart; 4] = [
    zoo_part::<zoo::MeleePart>("Melee"),
    zoo_part::<zoo::NamePart>("Name"),
    zoo_part::<zoo::SpotPart>("Spot"),
    zoo_part::<zoo::Blob>("Blob"),
];

/// The fixed schema every file case reads by: a few parts of known shape, so a stacking rule can name them.
fn schema() -> Parts {
    let mut parts = Parts::default();
    for part in &ZOO_PARTS {
        (part.add)(&mut parts, part.name);
    }
    for name in ["Weight", "Grade", "Terrain", "Opaque", "Note"] {
        parts.add_unchecked(name);
    }
    parts
}

/// A text on one line: backslash, line feed, carriage return and tab written out.
fn flat(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
}

/// The part `name` of `line` decoded as `T`, shown: its `{:?}`, or `err: ` and the reader's text.
fn show<T: serde::de::DeserializeOwned + std::fmt::Debug>(line: &ReadLine, name: &str) -> Option<String> {
    line.part::<T>(name).map(|r| match r {
        Ok(value) => format!("{value:?}"),
        Err(e) => format!("err: {e}"),
    })
}

/// The decoded form of a part the schema gives a zoo type, or `None` for a part it does not.
fn decoded(line: &ReadLine, name: &str) -> Option<String> {
    ZOO_PARTS.iter().find(|part| part.name == name).and_then(|part| (part.show)(line, name))
}

/// One line per entry, part, decoded part, refused part, drop, use, field, clash and fault, in the order the read gave
/// them, as the golden of a game that links the crate, `dump_loaded`, lays a world out: `kind|id|...`
/// with `|` between the columns.
fn dump(read: &Read) -> String {
    let mut out: Vec<String> = Vec::new();
    for entry in &read.entries {
        let (id, file) = (entry.id.as_str(), entry.file.as_str());
        let line = match &entry.line {
            Ok(line) => line,
            Err(what) => {
                out.push(format!("fault|{file}|{id}|{}", flat(what.what())));
                continue;
            }
        };
        out.push(format!("entry|{id}|{file}{}", if entry.is_abstract { "|abstract" } else { "" }));
        let origins = line.origins.as_ref();
        let over = |o: &Option<scofflaw::Word>| o.as_ref().map_or("-", |w| w.as_str()).to_string();
        let parts_traced = origins.is_some_and(|o| o.parts.len() == line.parts.len());
        for (at, part) in line.parts.iter().enumerate() {
            let by = match origins.filter(|_| parts_traced).and_then(|o| o.parts.get(at)) {
                Some(origin) => format!("{}|{}", origin.by, over(&origin.over)),
                None => "?|?".to_string(),
            };
            out.push(format!("part|{id}|{}|{}|{by}", part.name, flat(&part.text)));
        }
        for part in &line.parts {
            if let Some(shown) = decoded(line, part.name.as_str()) {
                out.push(format!("decode|{id}|{}|{}", part.name, flat(&shown)));
            }
        }
        // A part is checked when it is decoded: each part the subset refuses, as an untyped read
        // refuses it, its error placed where the part stands.
        for part in &line.parts {
            if let Err(e) = from_part::<serde::de::IgnoredAny>(&part.text) {
                out.push(format!("refused|{id}|{}|{}", part.name, flat(&part.place(e).to_string())));
            }
        }
        for dropped in origins.iter().flat_map(|o| &o.dropped) {
            out.push(format!("dropped|{id}|{}|{}", dropped.name, dropped.by));
        }
        let uses_traced = origins.is_some_and(|o| o.uses.len() == line.uses.len());
        for (at, used) in line.uses.iter().enumerate() {
            let by = match origins.filter(|_| uses_traced).and_then(|o| o.uses.get(at)) {
                Some(origin) => format!("{}|{}", origin.by, over(&origin.over)),
                None => "?|?".to_string(),
            };
            out.push(format!("use|{id}|{}|{}|{by}", used.verb, flat(&used.effects.join(" ; "))));
        }
        for field in origins.iter().flat_map(|o| &o.fields) {
            let stacked: Vec<&str> = field.stacked.iter().map(|w| w.as_str()).collect();
            out.push(format!(
                "field|{id}|{}|{}|{}|{}|{}|{}",
                field.part,
                field.field,
                flat(&field.value),
                field.by,
                over(&field.over),
                stacked.join(",")
            ));
        }
        for clash in &line.clashes {
            out.push(format!("clash|{}", flat(&clash.to_string())));
        }
    }
    for fault in &read.faults {
        out.push(format!("fault|{}|{}|{}", fault.file, fault.id, flat(&fault.what)));
    }
    let mut text = out.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

/// The `.scaffold` files of a case folder, name and text, in name order.
fn files_of(dir: &Path) -> Vec<(String, String)> {
    common::scaffolds_of(dir).iter().map(|p| (name_of(p), text_of(p))).collect()
}

/// A file case's header: its cited productions and its departure, if any.
fn file_cites(dir: &Path) -> (Vec<String>, Option<String>) {
    let text = text_of(&dir.join("cites.txt"));
    let mut cites = Vec::new();
    let mut departure = None;
    for line in text.lines() {
        if let Some(list) = line.strip_prefix("cites:") {
            cites = list.split(',').map(|c| c.trim().to_string()).collect();
        } else if let Some(name) = line.strip_prefix("departure:") {
            departure = Some(name.trim().to_string());
        } else {
            panic!("{}: a line that is neither `cites:` nor `departure:`: {line}", dir.display());
        }
    }
    (cites, departure)
}

/// Fewer cases than this compared by `file_cases_match` (its read against its `expect.txt`, `CORPUS_WRITE` unset),
/// `value_cases_match` (its decode against its `.expect`) or `value_cases_are_well_formed` (its headers and `.expect`
/// checked), each counted where its loop compares it, and the test compared none (`common::short_of`; the case lists
/// hold the corpus's floor before the loop, `FILE_FLOOR` or `VALUE_FLOOR`, so this holds the loop).
const CHECKED_FLOOR: usize = 1;

#[test]
fn file_cases_match() {
    let write = std::env::var("CORPUS_WRITE").is_ok_and(|v| v == "1");
    let (mut compared, mut failed) = (0, Vec::new());
    for dir in file_cases() {
        let files = files_of(&dir);
        let borrowed: Vec<(&str, &str)> = files.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
        let got = dump(&read_owned(&schema(), &borrowed));
        let expect_path = dir.join("expect.txt");
        if write {
            fs::write(&expect_path, &got).unwrap();
            continue;
        }
        compared += 1;
        if text_of(&expect_path) != got {
            failed.push(format!(
                "{}\n--- expect.txt\n{}--- read\n{got}",
                name_of(&dir),
                text_of(&expect_path)
            ));
        }
    }
    println!("file cases: {compared} compared");
    assert!(failed.is_empty(), "file cases that differ:\n{}", failed.join("\n"));
    if !write {
        assert_eq!(short_of(compared, CHECKED_FLOOR, "file cases compared"), None);
    }
}

#[test]
fn file_cases_are_well_formed() {
    let mut bad = Vec::new();
    for dir in file_cases() {
        let name = name_of(&dir);
        let (cites, departure) = file_cites(&dir);
        if cites.is_empty() || cites.iter().any(|c| !c.starts_with("P-")) {
            bad.push(format!("{name}: cites.txt names no production, or a name that is no `P-` id"));
        }
        if files_of(&dir).is_empty() {
            bad.push(format!("{name}: no .scaffold file"));
        }
        if !dir.join("expect.txt").is_file() {
            bad.push(format!("{name}: no expect.txt"));
        }
        if dir.join("pending").exists() {
            bad.push(format!("{name}: a `pending` file, and no case waits on the decoder any more"));
        }
        // A departure case's read refuses by that departure: a whole-file fault or a decode line saying so.
        let said = departure.as_ref().map(|d| format!("{d} is outside scofflaw's subset of RON"));
        if let Some(said) = said
            && dir.join("expect.txt").is_file()
            && !text_of(&dir.join("expect.txt")).contains(&said)
        {
            bad.push(format!("{name}: its expect.txt never says `{said}`"));
        }
    }
    assert!(bad.is_empty(), "file cases malformed:\n{}", bad.join("\n"));
}

/// The whole-file faults `read` gives `file`, by their text.
fn whole_file_faults<'r>(read: &'r Read, file: &str) -> Vec<&'r str> {
    read.faults.iter().filter(|f| f.file == file && f.id == WHOLE_FILE).map(|f| f.what.as_str()).collect()
}

/// The parts of `read`'s lines whose untyped decode is refused and which `file` wrote or rewrote: for a part
/// standing in `file`, its error's kind and its line and column there; for one an overwrite or a stack in `file`
/// rewrote, its kind and no place, since its error is placed in the rewritten text. In file order, the placed
/// ones first.
fn refused_parts(read: &Read, file: &str) -> Vec<(ErrorKind, Option<(u32, u32)>)> {
    let mut out: Vec<(ErrorKind, Option<(u32, u32)>)> = Vec::new();
    for entry in &read.entries {
        let Ok(line) = &entry.line else { continue };
        for part in &line.parts {
            let Err(e) = from_part::<serde::de::IgnoredAny>(&part.text) else { continue };
            let refused = match part.place(e) {
                Error { kind, at: At::File { file: wrote, line, column }, .. } if wrote.as_str() == file => {
                    (kind, Some((line, column)))
                }
                Error { kind, at: At::Rewritten { by, .. }, .. } if by.as_str() == file => (kind, None),
                _ => continue,
            };
            if !out.contains(&refused) {
                out.push(refused);
            }
        }
    }
    out.sort_by_key(|(_, place)| (place.is_none(), *place));
    out
}

/// The entries of `read` that fault, each as its file, its id and its fault's text.
fn entry_faults(read: &Read) -> Vec<(&str, &str, &str)> {
    read.entries
        .iter()
        .filter_map(|entry| {
            entry.line.as_ref().err().map(|what| (entry.file.as_str(), entry.id.as_str(), what.what()))
        })
        .collect()
}

/// Whether an entry of `file`, whose text is `text`, faults as a part with no name whose text, where it
/// stands in the file, holds `place`: the zoo's error line and column, counted as docs/SPEC.md's Spans section counts
/// them (`common::walked`). The part's place is found by its text in the file's.
/// `faults` are entry faults as `entry_faults` gives them.
fn a_part_with_no_name_holds(
    faults: &[(&str, &str, &str)],
    file: &str,
    text: &str,
    place: (u32, u32),
) -> bool {
    let Some(at) = offset_of(text, place) else { return false };
    faults.iter().filter(|(wrote, ..)| *wrote == file).any(|(_, id, what)| {
        let lead = format!("{id} has a part with no name: ");
        what.strip_prefix(lead.as_str()).is_some_and(|part| {
            !part.is_empty()
                && text.match_indices(part).any(|(start, _)| start <= at && at < start + part.len())
        })
    })
}

/// The read and the zoo read each file case's files alike (docs/SPEC.md, The file grammar, stated once in the library's
/// `Entry`, `UseEntry` and `StackRule` and once in the zoo's `EntryLine`, `UseLine` and `StackLine`, which the
/// differential holds to RON): where the zoo's file type refuses a file the read faults whole, the read's fault is that
/// error's text, quoted; where the zoo reads a file, the read gives it no whole-file fault and refuses no part it holds.
///
/// The zoo reads every part and overwrite in full, as the read did in an earlier version. The read now captures a
/// part by its end and checks it at its decode, so where the zoo refuses a file the read keeps whole, the refusal must
/// be a part's: the first part the file wrote that its decode refuses is refused with the zoo's kind at the zoo's line
/// and column, or with no such part, an overwrite the file wrote is refused with the zoo's kind, each such file named
/// (`REWRITTEN_REFUSED`). Where the file's read refuses no part at all, the refusal is a part with no name:
/// an entry of the file faults as one, and the zoo's error line and column fall inside that part's text where it
/// stands in the file. Where the zoo reads a file, a part the file rewrote may still be refused, and each such file is
/// named (`REWRITTEN_READ`).
#[test]
fn file_reads_agree_with_the_zoo() {
    let mut arms = Arms::default();
    let (mut rewritten_read, mut rewritten_refused, mut failed) =
        (BTreeSet::new(), BTreeSet::new(), Vec::new());
    for dir in file_cases() {
        let files = files_of(&dir);
        let borrowed: Vec<(&str, &str)> = files.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
        let read = read_owned(&schema(), &borrowed);
        for (file, text) in &files {
            let zoo = if scofflaw::is_stacking_file(file) {
                from_str::<Vec<zoo::StackLine>>(text).map(drop)
            } else {
                from_str::<Vec<zoo::EntryLine>>(text).map(drop)
            };
            let got = whole_file_faults(&read, file);
            let parts = refused_parts(&read, file);
            let alike = match &zoo {
                Ok(()) => {
                    arms.read += 1;
                    let zoo_read = read_by_the_zoo(&got, &parts);
                    if zoo_read.rewrote {
                        rewritten_read.insert(format!("{}/{file}", name_of(&dir)));
                    }
                    zoo_read.alike
                }
                Err(e) if !got.is_empty() => {
                    arms.whole += 1;
                    got == [quote(&e.to_string()).into_owned().as_str()]
                }
                Err(e) => match parts.first() {
                    Some((kind, Some(place))) => {
                        arms.placed += 1;
                        *kind == e.kind && Some(*place) == e.line().zip(e.column())
                    }
                    Some((kind, None)) => {
                        arms.rewritten += 1;
                        rewritten_refused.insert(format!("{}/{file}", name_of(&dir)));
                        *kind == e.kind
                    }
                    None => {
                        arms.no_name += 1;
                        e.line().zip(e.column()).is_some_and(|place| {
                            a_part_with_no_name_holds(&entry_faults(&read), file, text, place)
                        })
                    }
                },
            };
            if !alike {
                let zoo = zoo.err().map(|e| e.to_string());
                failed.push(format!(
                    "{}/{file}\n  zoo:  {zoo:?}\n  read: {got:?}\n  parts: {parts:?}",
                    name_of(&dir)
                ));
            }
        }
    }
    let Arms { whole, placed, rewritten, no_name, read } = arms;
    let counts = format!(
        "{whole} refused whole, {placed} by a part placed in its file, {rewritten} by a part the file rewrote, \
         {no_name} by a part with no name, {read} read"
    );
    println!("file reads: {counts}");
    failed.extend(named_alike("REWRITTEN_READ", REWRITTEN_READ, &rewritten_read));
    failed.extend(named_alike("REWRITTEN_REFUSED", REWRITTEN_REFUSED, &rewritten_refused));
    assert!(failed.is_empty(), "the read and the zoo differ:\n{}", failed.join("\n"));
    // The control: each arm is reached and counted alone, so no arm is the only one ever compared.
    let short = arms_short(&arms);
    assert!(short.is_empty(), "arms under their floors {short:?}: {counts}");
}

/// The arm of `file_reads_agree_with_the_zoo` where the zoo reads the file, on the read's whole-file faults `got` and
/// its refused `parts`. They are alike when the read refuses nothing whole and no part placed in the file; a part with
/// no place is one the file rewrote, refused though the zoo reads the file (the departure is its parent's text, carried
/// into the rewritten one), and names the file.
fn read_by_the_zoo(got: &[&str], parts: &[(ErrorKind, Option<(u32, u32)>)]) -> ZooRead {
    let rewrote = parts.iter().any(|(_, place)| place.is_none());
    ZooRead { alike: got.is_empty() && parts.iter().all(|(_, place)| place.is_none()), rewrote }
}

/// What `read_by_the_zoo` makes of a file the zoo reads.
#[derive(Debug, PartialEq, Eq)]
struct ZooRead {
    /// The read and the zoo read the file alike.
    alike: bool,
    /// A part the file rewrote is refused, so `REWRITTEN_READ` must name the file.
    rewrote: bool,
}

/// The witnesses for the zoo-read arm, through its one implementation: a file read clean is alike and named nowhere;
/// a part the file rewrote refused is alike and names the file, and `named_alike` reports it while `REWRITTEN_READ`
/// does not name it; a part placed in the file or a whole-file fault is no agreement.
#[test]
fn the_zoo_read_arm_goes_red_on_each_difference() {
    let kind = || ErrorKind::Refused(scofflaw::Departure::OddSpace);
    let read = |alike, rewrote| ZooRead { alike, rewrote };
    assert_eq!(read_by_the_zoo(&[], &[]), read(true, false), "a file read clean");
    assert_eq!(read_by_the_zoo(&[], &[(kind(), None)]), read(true, true), "a part the file rewrote");
    assert_eq!(
        read_by_the_zoo(&[], &[(kind(), Some((2, 3)))]),
        read(false, false),
        "a part placed in the file"
    );
    assert_eq!(read_by_the_zoo(&["a fault"], &[]), read(false, false), "a fault of the whole file");
    let found: BTreeSet<String> = ["case/a.scaffold".to_string()].into();
    let unnamed = named_alike("REWRITTEN_READ", &[], &found);
    assert!(
        unnamed.len() == 1 && unnamed[0].contains("case/a.scaffold: REWRITTEN_READ does not name it"),
        "{unnamed:?}"
    );
}

/// The witnesses for `named_alike`, one an arm: a file found and not listed, and a file listed and not found, each
/// reported alone; the same files listed and found read clean.
#[test]
fn named_alike_goes_red_on_each_difference() {
    let found: BTreeSet<String> = ["c/a.scaffold".to_string(), "c/b.scaffold".to_string()].into();
    assert!(named_alike("LIST", &["c/a.scaffold", "c/b.scaffold"], &found).is_empty(), "listed as found");
    let unlisted = named_alike("LIST", &["c/a.scaffold"], &found);
    assert_eq!(unlisted, ["c/b.scaffold: LIST does not name it"]);
    let extra = named_alike("LIST", &["c/a.scaffold", "c/b.scaffold", "c/z.scaffold"], &found);
    assert_eq!(extra, ["c/z.scaffold: LIST names it, and it is no such file"]);
}

/// The files the zoo reads in which a part the file rewrote is refused at its decode, `case/file`, each the departure
/// of the part's parent carried into the text the file rewrote. The test reads red on a file missing here and on a name
/// here that is no such file.
const REWRITTEN_READ: &[&str] = &[];

/// The files the zoo refuses whose first refused part is one the file rewrote (a departure in its overwrite), so it has
/// no place in the file and only its kind is compared, `case/file`. The test reads red on a file missing here and on a
/// name here that is no such file.
const REWRITTEN_REFUSED: &[&str] =
    &["dep_in_overwrite/patch.scaffold", "dep_in_overwrite_string/patch.scaffold"];

/// What differs between the files `listed` names and the files `found`: each one found and not listed, and each one
/// listed and not found, as `list` names them.
fn named_alike(list: &str, listed: &[&str], found: &BTreeSet<String>) -> Vec<String> {
    let listed: BTreeSet<String> = listed.iter().map(|name| (*name).to_string()).collect();
    let mut out: Vec<String> =
        found.difference(&listed).map(|name| format!("{name}: {list} does not name it")).collect();
    out.extend(
        listed.difference(found).map(|name| format!("{name}: {list} names it, and it is no such file")),
    );
    out
}

/// Fewer files than its floor reaching an arm of `file_reads_agree_with_the_zoo`, each arm counted alone, is a red run
/// (`common::short_of`).
const WHOLE_FLOOR: usize = 10;
const PLACED_FLOOR: usize = 20;
const REWRITTEN_FLOOR: usize = 1;
const NO_NAME_FLOOR: usize = 1;
const READ_FLOOR: usize = 20;

/// How many files reached each arm of `file_reads_agree_with_the_zoo`.
#[derive(Debug, Default, Clone, Copy)]
struct Arms {
    whole: usize,
    placed: usize,
    rewritten: usize,
    no_name: usize,
    read: usize,
}

/// The arms of `file_reads_agree_with_the_zoo` counted fewer times than their floors, by name: the test's control.
fn arms_short(arms: &Arms) -> Vec<&'static str> {
    [
        ("refused whole", arms.whole, WHOLE_FLOOR),
        ("placed", arms.placed, PLACED_FLOOR),
        ("rewritten", arms.rewritten, REWRITTEN_FLOOR),
        ("no name", arms.no_name, NO_NAME_FLOOR),
        ("read", arms.read, READ_FLOOR),
    ]
    .into_iter()
    .filter(|(arm, count, floor)| short_of(*count, *floor, arm).is_some())
    .map(|(arm, _, _)| arm)
    .collect()
}

/// `common::short_of`'s witness: a count at its floor stands (`None`), one fewer is short (`Some`).
#[test]
fn short_of_is_fewer_than_the_floor() {
    assert_eq!(short_of(20, 20, "cases"), None, "a count at its floor");
    assert!(short_of(19, 20, "cases").is_some(), "a count one fewer than its floor");
}

/// The witness for the floors: each arm counted one short of its floor reads red alone, and every arm at its floor
/// reads clean.
#[test]
fn each_arm_short_of_its_floor_reads_red() {
    let at = Arms {
        whole: WHOLE_FLOOR,
        placed: PLACED_FLOOR,
        rewritten: REWRITTEN_FLOOR,
        no_name: NO_NAME_FLOOR,
        read: READ_FLOOR,
    };
    assert!(arms_short(&at).is_empty(), "every arm at its floor");
    for (name, counts) in [
        ("refused whole", Arms { whole: at.whole - 1, ..at }),
        ("placed", Arms { placed: at.placed - 1, ..at }),
        ("rewritten", Arms { rewritten: at.rewritten - 1, ..at }),
        ("no name", Arms { no_name: at.no_name - 1, ..at }),
        ("read", Arms { read: at.read - 1, ..at }),
    ] {
        assert_eq!(arms_short(&counts), [name], "{name} one short");
    }
}

/// The witness for the arm of a part with no name: a fault whose part does not hold the zoo's error place is no
/// refusal of it, and one whose part does is, through the comparison's one implementation.
#[test]
fn a_part_with_no_name_must_hold_the_zoos_place() {
    let text = "[\n    (id: \"a\", parts: [Weight(grams: 1)]),\n    (id: \"b\", parts: [[1, 2]]),\n]\n";
    let faults = [("form.scaffold", "b", "b has a part with no name: [1, 2]")];
    // `[1, 2]` stands at line 3, columns 23 to 28.
    assert!(a_part_with_no_name_holds(&faults, "form.scaffold", text, (3, 23)), "its first character");
    assert!(a_part_with_no_name_holds(&faults, "form.scaffold", text, (3, 28)), "its last character");
    assert!(!a_part_with_no_name_holds(&faults, "form.scaffold", text, (3, 29)), "one past its end");
    assert!(!a_part_with_no_name_holds(&faults, "form.scaffold", text, (2, 31)), "in another entry's part");
    assert!(!a_part_with_no_name_holds(&faults, "other.scaffold", text, (3, 23)), "a fault of another file");
    let other = [("form.scaffold", "b", "b has a part named twice: [1, 2]")];
    assert!(!a_part_with_no_name_holds(&other, "form.scaffold", text, (3, 23)), "a fault of another kind");
}

/// `L:C` as a line and column, both from 1.
fn place_of(at: &str) -> Option<(u32, u32)> {
    let (line, column) = at.split_once(':')?;
    Some((line.parse().ok().filter(|n| *n >= 1)?, column.parse().ok().filter(|n| *n >= 1)?))
}

/// Whether `at`, written `L:C`, is a line and column of `text`: a character there, or the text's end, as
/// `common::walked` counts them.
fn is_place_in(text: &str, at: &str) -> bool {
    place_of(at).and_then(|place| offset_of(text, place)).is_some()
}

/// The witness for `is_place_in`: a column past its line's end is no place of the text, nor a line past the last.
#[test]
fn a_position_is_a_line_and_column_of_its_text() {
    let text = "ab\r\ncd";
    for at in ["1:1", "1:3", "2:1", "2:3"] {
        assert!(is_place_in(text, at), "{at}: its line's last character, its CRLF or the text's end");
    }
    for at in ["1:4", "2:4", "3:1", "0:1", "1:0", "1"] {
        assert!(!is_place_in(text, at), "{at}: past its line, past the text, or no `L:C`");
    }
}

/// scofflaw's own decoder behind the zoo's door: an error as `<kind> at L:C`, as a value case's `.expect` writes it.
struct Scofflaw;

impl zoo::Decoder for Scofflaw {
    fn decode<T: serde::de::DeserializeOwned>(&self, text: &str) -> Result<T, String> {
        scofflaw::from_str::<T>(text).map_err(|e| match e.line().zip(e.column()) {
            Some((line, column)) => format!("{} at {line}:{column}", kind_name(&e.kind)),
            None => format!("{} at no place", kind_name(&e.kind)),
        })
    }
}

/// An error kind as a case names it: the variant alone, a departure with its name.
fn kind_name(kind: &scofflaw::ErrorKind) -> String {
    use scofflaw::ErrorKind as K;
    match kind {
        K::Refused(d) => format!("Refused({d:?})"),
        K::Expected(_) => "Expected".to_string(),
        K::Unexpected(_) => "Unexpected".to_string(),
        K::Eof => "Eof".to_string(),
        K::NumberRange => "NumberRange".to_string(),
        K::Custom(_) => "Custom".to_string(),
        other => format!("{other:?}"),
    }
}

/// Every value case through `scofflaw::from_str` against its `.expect`.
#[test]
fn value_cases_match() {
    let cases = value_cases();
    let (mut compared, mut failed) = (0, Vec::new());
    for path in &cases {
        let text = text_of(path);
        let ty = header(&text, "type").unwrap_or_else(|| panic!("{}: no `// type:` header", name_of(path)));
        let want = text_of(&path.with_extension("expect"));
        let want = want.trim_end_matches('\n');
        let got = match zoo::decode_as(&Scofflaw, ty, &text) {
            Some(Ok(shown)) => shown,
            Some(Err(error)) => format!("error: {error}"),
            None => format!("no zoo type {ty:?}"),
        };
        compared += 1;
        if got != want {
            failed.push(format!("{}\n  want: {want}\n  got:  {got}", name_of(path)));
        }
    }
    println!("value cases: {compared} compared, {} differ", failed.len());
    assert!(failed.is_empty(), "value cases that differ:\n{}", failed.join("\n"));
    assert_eq!(short_of(compared, CHECKED_FLOOR, "value cases compared"), None);
}

#[test]
fn value_cases_are_well_formed() {
    let cases = value_cases();
    let mut bad = Vec::new();
    let (mut errors, mut departures, mut checked) = (0, 0, 0);
    for path in &cases {
        checked += 1;
        let name = name_of(path);
        let text = text_of(path);
        let cites = header(&text, "cites");
        if cites.is_none_or(|c| c.is_empty() || c.split(',').any(|id| !id.trim().starts_with("P-"))) {
            bad.push(format!("{name}: no `// cites:` header naming `P-` productions"));
        }
        match header(&text, "type") {
            Some(ty) if zoo::TYPES.contains(&ty) => {}
            other => bad.push(format!("{name}: its `// type:` {other:?} is not a zoo type")),
        }
        let departure = header(&text, "departure");
        let expect_path = path.with_extension("expect");
        let Ok(expect) = fs::read_to_string(&expect_path) else {
            bad.push(format!("{name}: no .expect beside it"));
            continue;
        };
        match expect.strip_suffix('\n').filter(|e| !e.contains('\n')) {
            None => bad.push(format!("{name}: its .expect is not one line ending in a line feed")),
            Some(line) => match line.strip_prefix("error: ") {
                None => {
                    if departure.is_some() {
                        bad.push(format!("{name}: a departure case whose .expect is not an error"));
                    }
                }
                Some(error) => {
                    errors += 1;
                    let Some((kind, at)) = error.split_once(" at ") else {
                        bad.push(format!("{name}: `error:` without ` at L:C`"));
                        continue;
                    };
                    if !is_place_in(&text, at) {
                        bad.push(format!("{name}: the position {at} is not a line and column of the text"));
                    }
                    let refused = kind.strip_prefix("Refused(").and_then(|k| k.strip_suffix(')'));
                    match (refused, departure) {
                        (Some(r), Some(d)) if r == d => departures += 1,
                        (Some(r), d) => {
                            bad.push(format!("{name}: refused as {r} but its departure header is {d:?}"))
                        }
                        (None, Some(d)) => bad.push(format!("{name}: departure {d} but the error is {kind}")),
                        (None, None) if KINDS.contains(&kind) => {}
                        (None, None) => {
                            bad.push(format!("{name}: the error kind {kind} is none of {KINDS:?}"))
                        }
                    }
                }
            },
        }
    }
    println!("value cases: {checked} checked ({errors} errors, {departures} departures)");
    assert!(bad.is_empty(), "value cases malformed:\n{}", bad.join("\n"));
    assert_eq!(short_of(checked, CHECKED_FLOOR, "value cases checked"), None);
}

/// serde's floor (docs/SPEC.md, Reading rules the grammar does not carry): untagged, `flatten` and
/// internally tagged enums read RON's way because serde from 1.0.225 names its private module so that RON's
/// `type_name` canary never matches; the floor is 1.0.229, the release built and tested, so `Cargo.toml` asks for that
/// serde or newer, never one a user's lock could resolve below it.
#[test]
fn serde_is_asked_at_its_floor() {
    // The witness for `serde_asked`: a manifest one patch below the floor reads below it, one at the floor at it.
    let line = |version: &str| {
        format!("[dependencies]\nserde = {{ version = \"{version}\", features = [\"derive\"] }}\n")
    };
    let floor = SERDE_FLOOR.map(|n| n.to_string()).join(".");
    let below = [SERDE_FLOOR[0], SERDE_FLOOR[1], SERDE_FLOOR[2] - 1].map(|n| n.to_string()).join(".");
    assert!(serde_asked(&line(&below)) < SERDE_FLOOR, "{below} read below the floor");
    assert_eq!(serde_asked(&line(&floor)), SERDE_FLOOR, "{floor} read at the floor");
    let manifest = text_of(&Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"));
    let asked = serde_asked(&manifest);
    assert!(asked >= SERDE_FLOOR, "Cargo.toml asks serde {asked:?}, below its floor {floor}");
}

/// serde's floor, 1.0.229.
const SERDE_FLOOR: [u64; 3] = [1, 0, 229];

/// The serde version `manifest` asks for, from its one `serde = ` line: each of its three numbers, a missing one 0.
fn serde_asked(manifest: &str) -> [u64; 3] {
    let lines: Vec<&str> = manifest.lines().filter(|line| line.starts_with("serde = ")).collect();
    assert_eq!(lines.len(), 1, "Cargo.toml names serde once: {lines:?}");
    let version = lines[0]
        .split_once("version = \"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(version, _)| version)
        .unwrap_or_else(|| panic!("no version in {:?}", lines[0]));
    let mut asked = [0_u64; 3];
    for (slot, part) in asked.iter_mut().zip(version.split('.')) {
        *slot = part.parse().unwrap_or_else(|e| panic!("serde's version {version:?}: {e}"));
    }
    asked
}
