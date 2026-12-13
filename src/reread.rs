//! The re-read: a file set read again, and what changed in the things it names since the read before.

use crate::fields::{Scan, framed};
use crate::{FastMap, FastSet, KeptPart, KeptUses, Read, ReadEntry, ReadLine, Schema, Word, read_owned};

/// What a re-read changed, among the non-abstract entries that read without fault.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Changes {
    /// Entries present now and not before, in the new read's order.
    pub added: Vec<Word>,
    /// Entries present before and not now, in the old read's order.
    pub removed: Vec<Word>,
    /// Entries present in both whose line differs, in the new read's order.
    pub changed: Vec<Changed>,
}

/// One entry whose line changed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Changed {
    pub id: Word,
    pub parts: Vec<PartChange>,
}

/// How one part of an entry's line changed. It may gain variants, so a match on it outside the crate keeps
/// an arm for the rest:
///
/// ```compile_fail,E0004
/// fn name(change: &scofflaw::PartChange) -> &scofflaw::Word {
///     match change {
///         scofflaw::PartChange::Added(part) | scofflaw::PartChange::Removed(part) => part,
///         scofflaw::PartChange::Fields { part, .. } | scofflaw::PartChange::Whole(part) => part,
///         scofflaw::PartChange::Uses(verb) => verb,
///     }
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PartChange {
    /// A part the entry now has and had not.
    Added(Word),
    /// A part the entry had and now has not.
    Removed(Word),
    /// A named-field part whose listed fields differ (added, changed or removed).
    Fields { part: Word, fields: Vec<Word> },
    /// A part compared whole, since its fields cannot be read by name.
    Whole(Word),
    /// A `uses` verb whose effects differ.
    Uses(Word),
}

/// Reads `files` again and lists what changed against `previous`.
pub fn reread(previous: &Read, schema: &dyn Schema, files: &[(&str, &str)]) -> (Read, Changes) {
    let read = read_owned(schema, files);
    let changes = diff(previous, &read);
    (read, changes)
}

fn present(read: &Read) -> impl Iterator<Item = (&ReadEntry, &ReadLine)> {
    read.entries.iter().filter(|e| !e.is_abstract).filter_map(|e| e.line.as_ref().ok().map(|l| (e, l)))
}

fn diff(old: &Read, new: &Read) -> Changes {
    let before: FastMap<&str, &ReadLine> = present(old).map(|(e, l)| (e.id.as_str(), l)).collect();
    let now: FastMap<&str, &ReadLine> = present(new).map(|(e, l)| (e.id.as_str(), l)).collect();
    let mut changes = Changes::default();
    for (entry, line) in present(new) {
        match before.get(entry.id.as_str()) {
            None => changes.added.push(entry.id.clone()),
            Some(old_line) => {
                let parts = line_changes(old_line, line);
                if !parts.is_empty() {
                    changes.changed.push(Changed { id: entry.id.clone(), parts });
                }
            }
        }
    }
    for (entry, _) in present(old) {
        if !now.contains_key(entry.id.as_str()) {
            changes.removed.push(entry.id.clone());
        }
    }
    changes
}

fn line_changes(old: &ReadLine, new: &ReadLine) -> Vec<PartChange> {
    let mut out = Vec::new();
    for KeptPart { name, text, .. } in &new.parts {
        match old.parts.iter().find(|part| part.name == *name) {
            None => out.push(PartChange::Added(name.clone())),
            Some(KeptPart { text: before, .. }) if before == text => {}
            Some(KeptPart { text: before, .. }) => out.extend(part_change(name, before, text)),
        }
    }
    for KeptPart { name, .. } in &old.parts {
        if !new.parts.iter().any(|part| part.name == *name) {
            out.push(PartChange::Removed(name.clone()));
        }
    }
    for KeptUses { verb, effects } in &new.uses {
        let same = old
            .uses
            .iter()
            .find(|used| used.verb == *verb)
            .is_some_and(|used| same_effects(&used.effects, effects));
        if !same {
            out.push(PartChange::Uses(verb.clone()));
        }
    }
    for KeptUses { verb, .. } in &old.uses {
        if !new.uses.iter().any(|used| used.verb == *verb) {
            out.push(PartChange::Uses(verb.clone()));
        }
    }
    out
}

fn same_effects(old: &[String], new: &[String]) -> bool {
    old.len() == new.len() && old.iter().zip(new).all(|(a, b)| squeeze(a) == squeeze(b))
}

fn part_change(name: &Word, old: &str, new: &str) -> Option<PartChange> {
    let (before, now) = (Squeezed::of(old), Squeezed::of(new));
    if before.text == now.text {
        return None;
    }
    // By its fields only where each text is plain between its tokens, so every piece the decode reads is one of the
    // pieces compared: the name, each field from its name to its value's end, and whatever stands after
    // the `)`. A comma after the last field is none of them: with it and without it the part decodes alike.
    if let (true, true, Ok(before), Ok(now)) = (before.plain, now.plain, framed(old), framed(new)) {
        let frame = |a: &str, b: &str| squeeze(a) == squeeze(b);
        if frame(before.head, now.head) && frame(before.tail, now.tail) {
            let mut fields: Vec<Word> = Vec::new();
            // Each side's fields found by a map built once, not by a scan of the list for each field of the other:
            // `before`'s fields by name, no name written twice (`framed`), and the names `now` has.
            let before_by: FastMap<&str, &str> = before.fields.iter().copied().collect();
            let now_names: FastSet<&str> = now.fields.iter().map(|(f, _)| *f).collect();
            for (field, text) in &now.fields {
                let same = before_by.get(field).is_some_and(|was| squeeze(was) == squeeze(text));
                if !same {
                    fields.push(Word::from(*field));
                }
            }
            for (field, _) in &before.fields {
                if !now_names.contains(field) {
                    fields.push(Word::from(*field));
                }
            }
            return (!fields.is_empty()).then(|| PartChange::Fields { part: name.clone(), fields });
        }
    }
    Some(PartChange::Whole(name.clone()))
}

/// A text squeezed (`squeeze`), and whether it is plain between its tokens.
struct Squeezed {
    text: String,
    /// No odd space stands between two tokens or in a comment, and every block comment closes.
    plain: bool,
}

/// The tokens a space between them and a neighbour never changes: a bracket, a comma or a colon ends the token before
/// it and begins none with the one after, so `( 1 , 2 )` reads as `(1,2)` does.
fn stands_alone(token: &str) -> bool {
    matches!(token, "(" | ")" | "[" | "]" | "{" | "}" | "," | ":")
}

impl Squeezed {
    /// `text` with the space and comments between its tokens squeezed to what the decode reads of them. Two texts
    /// squeezed alike decode alike (the `reread` fuzz target holds it to the decoder):
    ///
    /// - Every token is kept as written, so every literal is (string, raw string, byte string, char). The walk is the
    ///   field scanner's own lexer, so a quote inside a comment opens nothing and a raw or byte string ends where RON
    ///   ends it.
    /// - Space and comments before the first token and after the last are dropped.
    /// - Space and comments between two tokens are one space, since they hold the two apart (`1 2` is not `12`, `- 1`
    ///   not `-1`), and none where either token `stands_alone`.
    /// - A gap that is not plain is kept as written: one with an odd space, which the scanner steps over and the decode
    ///   refuses, or with a block comment that never closes.
    /// - Text that breaks off inside a literal keeps its rest as written.
    fn of(text: &str) -> Self {
        let mut scan = Scan::new(text);
        let mut out = String::with_capacity(text.len());
        let mut plain = true;
        // Whether a token stands before the gap, and stands alone.
        let mut before: Option<bool> = None;
        loop {
            let gap_start = scan.i;
            let closed = scan.gap();
            let start = scan.i;
            let gap = text.get(gap_start..start).unwrap_or_default();
            let odd = !closed || gap.chars().any(crate::lex::odd_space);
            plain &= !odd;
            if odd {
                out.push_str(gap);
            }
            if scan.peek().is_none() {
                return Self { text: out, plain };
            }
            if scan.token().is_err() {
                out.push_str(text.get(start..).unwrap_or_default());
                return Self { text: out, plain };
            }
            let token = text.get(start..scan.i).unwrap_or_default();
            let alone = stands_alone(token);
            if !odd && !gap.is_empty() && before == Some(false) && !alone {
                out.push(' ');
            }
            out.push_str(token);
            before = Some(alone);
        }
    }
}

/// `Squeezed::of`'s text.
fn squeeze(text: &str) -> String {
    Squeezed::of(text).text
}
