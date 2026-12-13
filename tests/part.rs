//! A type's part name read from serde: `part_name_of`, `Line::get`, `ReadLine::get` and `Parts::add_part`.

// The helpers beside the tests use these as the tests do: `clippy.toml` lets a `#[test]` fn alone.
#![allow(clippy::expect_used)]

mod common;

use scofflaw::{Error, ErrorKind, Parts, part_name_of, read, read_owned};
use serde::Deserialize;

#[derive(Deserialize, Debug, PartialEq)]
struct Melee {
    bonus: i64,
    sides: i64,
}

// A type serde names otherwise: its part is written under the rename.
#[derive(Deserialize, Debug, PartialEq)]
#[serde(rename = "Melee")]
struct Blade {
    bonus: i64,
    sides: i64,
}

const FILE: &str = r#"[
    (id: "sword", parts: [Melee(bonus: 1, sides: 8)]),
    (id: "rock", parts: [Name("rock")]),
    (id: "bad", parts: [Melee(bonus: "x", sides: 8)]),
]"#;

#[expect(dead_code, reason = "read for its shape alone")]
#[derive(Deserialize)]
struct Pair(i64, i64);

#[expect(dead_code, reason = "read for its shape alone")]
#[derive(Deserialize)]
struct Name(String);

#[derive(Deserialize)]
struct Unit;

#[derive(Deserialize)]
#[serde(rename = "Sword")]
struct Renamed {}

#[derive(Deserialize, Debug)]
enum Kind {
    Plain,
}

#[test]
fn serde_gives_each_shape_its_name_and_an_enum_none() {
    assert_eq!(part_name_of::<Melee>(), Some("Melee"));
    assert_eq!(part_name_of::<Pair>(), Some("Pair"));
    assert_eq!(part_name_of::<Name>(), Some("Name"));
    assert_eq!(part_name_of::<Unit>(), Some("Unit"));
    assert_eq!(part_name_of::<Renamed>(), Some("Sword"));
    assert_eq!(part_name_of::<Blade>(), Some("Melee"));
    assert_eq!(part_name_of::<Kind>(), None);
}

/// One line's `get::<T>()` held to `want` and to `part::<T>(name)`, both as results of the same read.
#[track_caller]
fn same_result<T>(got: Option<Result<T, Error>>, part: Option<Result<T, Error>>, want: &Option<Result<T, ()>>)
where
    T: std::fmt::Debug + PartialEq,
{
    assert_eq!(
        got.as_ref().map(|r| r.as_ref().map_err(|_| ())),
        want.as_ref().map(|r| r.as_ref().map_err(|_| ()))
    );
    assert_eq!(format!("{got:?}"), format!("{part:?}"));
}

/// `get::<T>()` against `part::<T>(name)` for serde's name, on `Line` then `ReadLine`, for each of the file's entries.
fn same_as_part<T>(name: &str, want: &[Option<Result<T, ()>>])
where
    T: serde::de::DeserializeOwned + std::fmt::Debug + PartialEq,
{
    let files = [("a.scaffold", FILE)];
    read(&Parts::default(), &files, |flats| {
        let lines: Vec<_> =
            flats.entries.iter().map(|e| e.line.as_ref().expect("no mistakes here")).collect();
        for (line, want) in lines.iter().zip(want) {
            same_result(line.get::<T>(), line.part::<T>(name), want);
        }
    });
    let owned = read_owned(&Parts::default(), &files);
    for (entry, want) in owned.entries.iter().zip(want) {
        let line = entry.line.as_ref().expect("no mistakes here");
        same_result(line.get::<T>(), line.part::<T>(name), want);
    }
}

#[test]
fn get_is_part_by_name_present_absent_and_undecodable() {
    same_as_part::<Melee>("Melee", &[Some(Ok(Melee { bonus: 1, sides: 8 })), None, Some(Err(()))]);
}

#[test]
fn a_renamed_type_finds_the_part_of_serdes_name() {
    same_as_part::<Blade>("Melee", &[Some(Ok(Blade { bonus: 1, sides: 8 })), None, Some(Err(()))]);
}

#[test]
fn get_on_a_type_with_no_name_is_a_custom_error_not_none() {
    let files = [("a.scaffold", FILE)];
    let owned = read_owned(&Parts::default(), &files);
    let line = owned.entries[0].line.as_ref().expect("no mistakes here");
    let got = line.get::<Kind>();
    assert!(matches!(got, Some(Err(ref e)) if matches!(e.kind, ErrorKind::Custom(_))), "{got:?}");
    read(&Parts::default(), &files, |flats| {
        let line = flats.entries[0].line.as_ref().expect("no mistakes here");
        let got = line.get::<Kind>();
        assert!(matches!(got, Some(Err(ref e)) if matches!(e.kind, ErrorKind::Custom(_))), "{got:?}");
    });
}

const OVERWRITE: &str = r#"[
    (id: "base", abstract: true, parts: [Melee(bonus: 0, sides: 6)]),
    (id: "sword", from: "base", overwrites: [Melee(reach: 2)]),
]"#;

const STRICT_FILE: &str = r#"[(id: "x", parts: [Melee(bonus: 0, sides: 6)])]"#;

fn faulted(parts: &Parts) -> (Vec<String>, bool) {
    let read = read_owned(parts, &[("a.scaffold", OVERWRITE)]);
    let sword = read.entries.iter().find(|e| &*e.id == "sword").expect("sword is read");
    (read.faults.iter().map(|f| f.what.clone()).collect(), sword.line.is_err())
}

fn strict_errs(parts: &Parts) -> bool {
    let read = read_owned(parts, &[("a.scaffold", STRICT_FILE)]);
    read.entries.iter().any(|e| e.line.is_err()) || !read.faults.is_empty()
}

#[test]
fn add_part_makes_the_schema_add_makes() {
    let mut by_add = Parts::default();
    by_add.add::<Melee>("Melee");
    let mut by_part = Parts::default();
    assert_eq!(by_part.add_part::<Melee>(), Some("Melee"));
    let (faults, entry_faulted) = faulted(&by_part);
    assert_eq!(faulted(&by_add), (faults, entry_faulted));
    assert!(entry_faulted, "an overwrite naming a field Melee lacks faults the entry");
    // Without fields registered the same overwrite is read past.
    assert!(!faulted(&Parts::default()).1);

    by_add.set_strict(true);
    by_part.set_strict(true);
    assert!(!strict_errs(&by_add), "a strict schema holding Melee reads Melee");
    assert!(!strict_errs(&by_part));
    let mut empty = Parts::default();
    empty.set_strict(true);
    assert!(strict_errs(&empty), "a strict schema without Melee faults the same file");
}

#[test]
fn add_part_of_a_type_with_no_name_adds_nothing() {
    let mut parts = Parts::default();
    parts.set_strict(true);
    assert_eq!(parts.add_part::<Kind>(), None);
    let file = r#"[(id: "x", parts: [Kind(bonus: 0)])]"#;
    let read = read_owned(&parts, &[("a.scaffold", file)]);
    assert!(
        read.entries.iter().any(|e| e.line.is_err()) || !read.faults.is_empty(),
        "Kind is not a known part"
    );
}
