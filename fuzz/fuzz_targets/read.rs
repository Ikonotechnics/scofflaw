//! A whole file set read every way the library reads one, under libFuzzer, and the ways held against each other.
//!
//! The input is `common`'s: a flags byte, then files split at `0xFF`, each name split from its text at `0xFE`. Each of
//! these panics on a difference, and any panic inside the library is a crash too:
//!
//! - `read` (the borrowed, hot read) and `read_owned` give the same faults and the same entries: file, id, abstract,
//!   and each line's parts (name and text) and `uses` (verb and effects), or the same error.
//! - Every part of every line decodes, as a `Value` and as its zoo type where the schema gives it one, without a
//!   panic, and `Line::at` places it.
//! - `reread` of a read against the same files changes nothing, and reads what `read_owned` reads.
//! - `origins_all` is the full origins `read_owned` keeps, entry for entry.
//! - `origins_of` an id is that entry's origins, for each id one entry holds (the first `ORIGINS_OF` of them), but for
//!   an entry the whole read refused for `Limits::read_parts`, which `origins_of` does not count.
//! - Entries added in a new last file, under ids nothing read names, move nothing (at the default `Limits`
//!   alone, where no cap counts them): every fault and every entry read before is read again as it was. One of the
//!   added is unrelated, with no part, and reads as an empty line; each of the others is a child of one of the first
//!   `CHILDREN` entries (of those with an id that is not empty, which alone a `from` can name) with `from` and nothing
//!   else, and holds its parent's parts and verbs, or its parent's fault (or, one parent deeper than a parent at
//!   `Limits::from_depth`, that cap's fault).

#![no_main]

mod common;

use libfuzzer_sys::fuzz_target;
use scofflaw::{Changes, Parts, Read, ReadEntry, Value, origins_all, origins_of, read, read_owned, reread};
use scofflaw_diff::zoo;

/// How many ids `origins_of` is asked for, each a read of its own.
const ORIGINS_OF: usize = 8;

/// An entry as both reads show it: file, id, abstract, and its parts and verbs or its error.
type Seen = (String, String, bool, Result<(Vec<(String, String)>, Vec<(String, Vec<String>)>), String>);

fn owned_seen(read: &Read) -> Vec<Seen> {
    read.entries.iter().map(entry_seen).collect()
}

fn entry_seen(e: &ReadEntry) -> Seen {
    let line = e.line.as_ref().map_err(ToString::to_string).map(|l| {
        let parts = l.parts.iter().map(|p| (p.name.as_str().to_string(), p.text.to_string())).collect();
        let uses = l.uses.iter().map(|u| (u.verb.as_str().to_string(), u.effects.clone())).collect();
        (parts, uses)
    });
    (e.file.as_str().to_string(), e.id.as_str().to_string(), e.is_abstract, line)
}

/// How many of a read's first entries are each given a child of `from` alone.
const CHILDREN: usize = 4;

/// `text` as a RON string: its quote and its backslash escaped, every other character as it is.
fn ron_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Reads `files` again with one more file after them, of entries under ids nothing in `owned` names, and panics where
/// the read of the files before it moved, or an added entry reads otherwise than what it was written from.
fn check_added(schema: &Parts, files: &[(&str, &str)], owned: &Read) {
    // A name no file's name or text holds, and no id or fault of the read: a `from` or a `with` that spells it by an
    // escape either found no entry, and its fault names it, or was never looked up, before as after.
    let held = |name: &str| {
        files.iter().any(|(file, text)| file.contains(name) || text.contains(name))
            || owned.faults.iter().any(|f| f.id.contains(name) || f.what.contains(name))
            || owned.entries.iter().any(|e| {
                e.id.as_str().contains(name) || e.line.as_ref().is_err_and(|what| what.what().contains(name))
            })
    };
    let Some(fresh) = (0u32..).map(|n| format!("added{n}")).find(|name| !held(name)) else {
        return;
    };
    // An entry may have the empty id, and no child names it: an empty `from` is the field left off (docs/SPEC.md,
    // the file grammar's table).
    let parents: Vec<&ReadEntry> =
        owned.entries.iter().filter(|e| !e.id.as_str().is_empty()).take(CHILDREN).collect();
    // The unrelated entry writes no part, so a fault that only this read could show stays the check's above it to
    // find: the gate's control on `read_owned` (a line's last part dropped) must crash there and not here.
    let mut text = format!("[(id: \"{fresh}\")");
    for (no, parent) in parents.iter().enumerate() {
        text.push_str(&format!(
            ", (id: \"{fresh}.{no}\", from: {}, abstract: {})",
            ron_string(parent.id.as_str()),
            parent.is_abstract
        ));
    }
    text.push(']');
    let name = format!("{fresh}.scaffold");
    let mut with_added = files.to_vec();
    with_added.push((&name, &text));

    let again = read_owned(schema, &with_added);
    assert_eq!(again.faults, owned.faults, "a new last file {text:?} moves the faults: {files:?}");
    let (before, added) = again.entries.split_at(owned.entries.len().min(again.entries.len()));
    assert_eq!(before, owned.entries, "a new last file {text:?} moves the entries before it: {files:?}");
    let seen: Vec<Seen> = added.iter().map(entry_seen).collect();
    let mut want = vec![(name.clone(), fresh.clone(), false, Ok((Vec::new(), Vec::new())))];
    for (no, parent) in parents.iter().enumerate() {
        let id = format!("{fresh}.{no}");
        let (_, _, is_abstract, mut line) = entry_seen(parent);
        // A child is one parent deeper than its parent, so under a parent at the cap it has that cap's fault alone.
        let too_deep = format!("{id} has a chain of parents deeper than the limit of ");
        if let Some((.., Err(what))) = seen.get(no + 1)
            && what.starts_with(&too_deep)
            && what.ends_with("(Limits::from_depth)")
        {
            line = Err(what.clone());
        }
        want.push((name.clone(), id, is_abstract, line));
    }
    assert_eq!(seen, want, "the entries of a new last file {text:?} read otherwise than written: {files:?}");
}

fuzz_target!(|data: &[u8]| {
    let Some((flags, files)) = common::input(data) else {
        return;
    };
    let files = common::borrowed(&files);
    let schema = common::schema(flags);

    let (faults, seen) = read(&schema, &files, |flats| {
        let seen: Vec<Seen> = flats
            .entries
            .iter()
            .map(|e| {
                let line = e.line.as_ref().map_err(ToString::to_string).map(|l| {
                    for part in &l.parts {
                        let _ = l.at(part);
                        let _ = l.part::<Value>(part.name);
                    }
                    let _ = l.part::<zoo::MeleePart>("Melee");
                    let _ = l.part::<zoo::NamePart>("Name");
                    let _ = l.part::<zoo::SpotPart>("Spot");
                    let _ = l.part::<zoo::Blob>("Blob");
                    for used in &l.uses {
                        for effect in used.effects {
                            let _ = effect.decode::<Value>();
                        }
                    }
                    let parts =
                        l.parts.iter().map(|p| (p.name.to_string(), p.text.as_str().to_string())).collect();
                    let uses = l
                        .uses
                        .iter()
                        .map(|u| {
                            (u.verb.to_string(), u.effects.iter().map(|e| e.text().to_string()).collect())
                        })
                        .collect();
                    (parts, uses)
                });
                (e.file.to_string(), e.id.to_string(), e.is_abstract, line)
            })
            .collect();
        (flats.faults, seen)
    });

    let owned = read_owned(&schema, &files);
    assert_eq!(faults, owned.faults, "read and read_owned differ in their faults: {files:?}");
    assert_eq!(seen, owned_seen(&owned), "read and read_owned differ in their entries: {files:?}");

    let (again, changes) = reread(&owned, &schema, &files);
    assert_eq!(again, owned, "a reread of the same files reads otherwise than read_owned: {files:?}");
    assert_eq!(changes, Changes::default(), "a reread of the same files changes something: {files:?}");

    let all = origins_all(&schema, &files);
    let kept: Vec<_> = owned
        .entries
        .iter()
        .filter(|e| !e.is_abstract)
        .filter_map(|e| Some((e.id.clone(), e.line.as_ref().ok()?.origins.clone()?)))
        .collect();
    assert_eq!(all, kept, "origins_all differs from read_owned's origins: {files:?}");

    let mut asked = 0;
    for entry in &owned.entries {
        if asked == ORIGINS_OF {
            break;
        }
        if owned.entries.iter().filter(|e| e.id == entry.id).count() != 1 {
            continue;
        }
        // An entry the whole read refused for the read's own cap alone may have origins by `origins_of`, which
        // flattens one line and counts no other (`Limits::read_parts`): nothing holds the two together there.
        if entry.line.as_ref().is_err_and(|what| what.what().ends_with("(Limits::read_parts)")) {
            continue;
        }
        asked += 1;
        let want =
            if entry.is_abstract { None } else { entry.line.as_ref().ok().and_then(|l| l.origins.clone()) };
        let got = origins_of(&schema, &files, entry.id.as_str());
        assert_eq!(got, want, "origins_of({:?}) differs from read_owned's: {files:?}", entry.id.as_str());
    }

    // The small caps count what is added (`Limits::entries`, `Limits::read_parts`, `Limits::from_depth`), so there an
    // added entry may fault, or carry the read past a cap, where nothing is wrong.
    if flags & 1 == 0 {
        check_added(&schema, &files, &owned);
    }
});
