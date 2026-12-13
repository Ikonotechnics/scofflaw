//! A re-read of one file set against the read of another, under libFuzzer.
//!
//! The input is a flags byte and then two file sets split at the first `0xFD` (a byte no UTF-8 text holds), each in
//! `common`'s form. Each of these panics on a difference, and any panic inside the library is a crash too:
//!
//! - `reread`'s read is what `read_owned` reads of the new files.
//! - Every id in `added` is present now and not before, in `removed` before and not now, in `changed` in both; no id
//!   is listed twice, and an entry whose parts and verbs are the same text before and now is not in `changed`.
//! - An entry in both reads and not in `changed` reads the same before and now: the same parts by name
//!   and the same verbs, each part's and each effect's text decoding to the same `Value` or refused both times. A
//!   part's named fields are held in name order, since the re-read compares them by name.
//! - The re-read the other way lists the same ids, `added` and `removed` swapped.

#![no_main]

mod common;

use std::collections::BTreeSet;

use libfuzzer_sys::fuzz_target;
use scofflaw::{Changes, Read, ReadLine, Value, Word, from_str, read_owned, reread};

/// The present entries of a read, as `reread` counts them: non-abstract, without fault.
fn present(read: &Read) -> Vec<(&str, &ReadLine)> {
    read.entries
        .iter()
        .filter(|e| !e.is_abstract)
        .filter_map(|e| Some((e.id.as_str(), e.line.as_ref().ok()?)))
        .collect()
}

fn ids(words: &[Word]) -> BTreeSet<&str> {
    words.iter().map(Word::as_str).collect()
}

fn same_text(a: &ReadLine, b: &ReadLine) -> bool {
    a.parts.len() == b.parts.len()
        && a.parts.iter().zip(&b.parts).all(|(x, y)| x.name == y.name && x.text == y.text)
        && a.uses == b.uses
}

/// A part's or an effect's text as the decoder reads it untyped, or `None` where it refuses the text. A part's named
/// fields are put in name order: the re-read compares them by name, so their order alone is no change.
fn value(text: &str) -> Option<Value> {
    let mut value = from_str::<Value>(text).ok()?;
    if let Value::Named(_, inner) = &mut value
        && let Value::Map(fields) = &mut **inner
    {
        fields.sort_by(|(a, _), (b, _)| match (a, b) {
            (Value::String(a), Value::String(b)) => a.cmp(b),
            _ => std::cmp::Ordering::Equal,
        });
    }
    Some(value)
}

/// Whether two lines read the same: the same parts by name and the same verbs, each text decoding alike (`value`).
fn same_values(a: &ReadLine, b: &ReadLine) -> bool {
    let parts = a.parts.len() == b.parts.len()
        && b.parts.iter().all(|new| {
            a.parts
                .iter()
                .find(|old| old.name == new.name)
                .is_some_and(|old| value(&old.text) == value(&new.text))
        });
    let uses = a.uses.len() == b.uses.len()
        && b.uses.iter().all(|new| {
            a.uses.iter().find(|old| old.verb == new.verb).is_some_and(|old| {
                old.effects.len() == new.effects.len()
                    && old.effects.iter().zip(&new.effects).all(|(x, y)| value(x) == value(y))
            })
        });
    parts && uses
}

fn check(before: &Read, now: &Read, changes: &Changes, sets: &str) {
    let old: Vec<_> = present(before);
    let new: Vec<_> = present(now);
    let had = |id: &str| old.iter().any(|(i, _)| *i == id);
    let has = |id: &str| new.iter().any(|(i, _)| *i == id);
    let changed: Vec<&str> = changes.changed.iter().map(|c| c.id.as_str()).collect();
    let mut listed = BTreeSet::new();
    for id in changes.added.iter().map(Word::as_str) {
        assert!(has(id) && !had(id), "{id:?} is added but was or is not there: {sets}");
        assert!(listed.insert(id), "{id:?} is listed twice: {sets}");
    }
    for id in changes.removed.iter().map(Word::as_str) {
        assert!(had(id) && !has(id), "{id:?} is removed but was not or is there: {sets}");
        assert!(listed.insert(id), "{id:?} is listed twice: {sets}");
    }
    for &id in &changed {
        assert!(had(id) && has(id), "{id:?} is changed but is not in both reads: {sets}");
        assert!(listed.insert(id), "{id:?} is listed twice: {sets}");
    }
    for (id, line) in &new {
        if let Some((_, was)) = old.iter().find(|(i, _)| i == id) {
            if same_text(was, line) {
                assert!(!changed.contains(id), "{id:?} is changed though its text is the same: {sets}");
            }
            if !changed.contains(id) {
                assert!(same_values(was, line), "{id:?} is not changed though it reads otherwise: {sets}");
            }
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&flags, rest)) = data.split_first() else {
        return;
    };
    let Some(cut) = rest.iter().position(|&b| b == 0xFD) else {
        return;
    };
    let (Some(a), Some(b)) = (common::files_of(&rest[..cut]), common::files_of(&rest[cut + 1..])) else {
        return;
    };
    let (a, b) = (common::borrowed(&a), common::borrowed(&b));
    let schema = common::schema(flags);
    let sets = format!("before {a:?}, now {b:?}");

    let first = read_owned(&schema, &a);
    let second = read_owned(&schema, &b);
    let (now, forth) = reread(&first, &schema, &b);
    assert_eq!(now, second, "reread's read differs from read_owned's: {sets}");
    check(&first, &second, &forth, &sets);

    let (_, back) = reread(&second, &schema, &a);
    assert_eq!(ids(&forth.added), ids(&back.removed), "added one way is not removed the other: {sets}");
    assert_eq!(ids(&forth.removed), ids(&back.added), "removed one way is not added the other: {sets}");
    let one: BTreeSet<&str> = forth.changed.iter().map(|c| c.id.as_str()).collect();
    let other: BTreeSet<&str> = back.changed.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(one, other, "the entries changed differ by the way it is read: {sets}");
});
