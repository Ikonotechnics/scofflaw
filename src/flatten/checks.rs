//! The names an entry writes, checked against the schema once the entry's line has flattened: a field of a part or of
//! an overwrite that the part's type does not have, and, in a strict schema (`Schema::strict`), a part no schema
//! knows. Each is the entry's error, as any other of its own faults, so a misspelt name is told and not read past. An
//! error the flatten finds comes first and is told as it was before these checks.
//!
//! Only the entry's own text is checked: what it inherits was checked where it was written. A part whose fields the
//! schema leaves unchecked (`Schema::fields` gives `None`) is not looked into, nor is a part whose text has no named
//! fields (a tuple, a unit, a text the flatten refuses for its own reason, which it then names).

use super::{Entry, Written, name_of};
use crate::Schema;
use crate::faults::{EntryList, FaultKind};
use crate::fields::unknown_field;

/// What the schema asks of each part name, kept by the name's number in the read (`Links`), so the schema is asked once
/// a read for each name met, and an entry's check costs a look-up a part and a walk only of the parts whose fields are
/// checked.
pub(crate) struct Checks<'s> {
    schema: &'s dyn Schema,
    strict: bool,
    plans: Vec<Plan<'s>>,
}

/// One of an entry's lists of written parts, with each part's number and what writing it is called.
type List<'l, 'e> = (&'l [Written<'e>], &'l [Option<u32>], EntryList);

/// What a part name is checked for.
#[derive(Clone, Copy)]
enum Plan<'s> {
    /// Not met yet in this read.
    Unmet,
    /// Nothing: a part the schema knows with its fields unchecked, or one it does not know in a read that is not
    /// strict.
    Skip,
    /// Its fields, against these names.
    Fields(&'s [String]),
    /// None: a strict read, and a part the schema does not know.
    Unknown,
}

impl<'s> Checks<'s> {
    pub(crate) fn new(schema: &'s dyn Schema) -> Self {
        Checks { schema, strict: schema.strict(), plans: Vec::new() }
    }

    /// The first name `entry`'s own parts and overwrites write that the schema refuses, in the entry's order (its
    /// parts, then its overwrites), as the entry's error; `None` when every name is one the schema has. `parts` and
    /// `overwrites` are their names' numbers (`Links::parts`, `Links::overwrites`), `None` for a part with no name,
    /// which is the flatten's fault.
    pub(crate) fn unknown_name(
        &mut self,
        id: &str,
        entry: &Entry<'_>,
        parts: &[Option<u32>],
        overwrites: &[Option<u32>],
    ) -> Option<FaultKind> {
        let lists: [List<'_, '_>; 2] =
            [(&entry.parts, parts, EntryList::Parts), (&entry.overwrites, overwrites, EntryList::Overwrites)];
        for (list, numbers, kept_in) in lists {
            for (written, &no) in list.iter().zip(numbers) {
                let Some(no) = no.and_then(|no| usize::try_from(no).ok()) else { continue };
                match self.plan(no, written.text) {
                    Plan::Unmet | Plan::Skip => {}
                    Plan::Unknown => {
                        let part = name_of(written.text).unwrap_or_default();
                        return Some(unknown_part(kept_in, id, part, self.schema));
                    }
                    Plan::Fields(known) => {
                        let has = |field: &str| known.iter().any(|name| name == field);
                        if let Some(field) = unknown_field(written.text, has) {
                            let part = name_of(written.text).unwrap_or_default();
                            let close = closest(field, known.iter().map(String::as_str));
                            return Some(lacks_field(kept_in, id, part, field, close));
                        }
                    }
                }
            }
        }
        None
    }

    /// The plan for the part name numbered `no`, which `text` writes: asked of the schema the first time it is met.
    fn plan(&mut self, no: usize, text: &str) -> Plan<'s> {
        if self.plans.len() <= no {
            self.plans.resize(no.saturating_add(1), Plan::Unmet);
        }
        let Some(slot) = self.plans.get_mut(no) else { return Plan::Skip };
        if let Plan::Unmet = slot {
            let Some(part) = name_of(text) else { return Plan::Skip };
            *slot = if self.strict && !self.schema.knows(part) {
                Plan::Unknown
            } else {
                self.schema.fields(part).map_or(Plan::Skip, Plan::Fields)
            };
        }
        *slot
    }
}

/// The fault for the part name `part` standing in `list` of the entry `id`, which no part is called.
fn unknown_part(list: EntryList, id: &str, part: &str, schema: &dyn Schema) -> FaultKind {
    FaultKind::UnknownPart {
        entry: id.into(),
        part: part.into(),
        list,
        near: closest(part, schema.names().into_iter()).map(Into::into),
    }
}

/// The fault for the field name `field` of `part` standing in `list` of the entry `id`, which the part lacks.
fn lacks_field(list: EntryList, id: &str, part: &str, field: &str, close: Option<&str>) -> FaultKind {
    FaultKind::UnknownField {
        entry: id.into(),
        part: part.into(),
        field: field.into(),
        list,
        near: close.map(Into::into),
    }
}

/// The name of `names` nearest `name` by edit distance (letters added, taken out, changed or two side by side
/// swapped), if one is near enough to be a slip: within one edit for a short name, two for one of five letters or
/// more, and fewer edits than either name has letters, so a name of a letter or two is not offered for any other. Of
/// two as near, the first.
fn closest<'n>(name: &str, names: impl Iterator<Item = &'n str>) -> Option<&'n str> {
    let reach = if name.chars().count() < 5 { 1 } else { 2 };
    let mut best: Option<(usize, &str)> = None;
    for candidate in names {
        let distance = edits(name, candidate);
        let shorter = name.chars().count().min(candidate.chars().count());
        if distance <= reach && distance < shorter && best.is_none_or(|(least, _)| distance < least) {
            best = Some((distance, candidate));
        }
    }
    best.map(|(_, candidate)| candidate)
}

/// The optimal string alignment distance between `a` and `b`, by characters (letters added, taken out, changed, or
/// two side by side swapped), kept three rows at a time; names are short, so the rows are too.
fn edits(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for (i, &x) in a.iter().enumerate() {
        let mut row = Vec::with_capacity(b.len() + 1);
        row.push(i + 1);
        for (j, &y) in b.iter().enumerate() {
            let cell = |row: &[usize], at: usize| row.get(at).copied().unwrap_or(usize::MAX - 1);
            let mut best =
                (cell(&last, j + 1) + 1).min(cell(&row, j) + 1).min(cell(&last, j) + usize::from(x != y));
            if i > 0 && j > 0 && a.get(i - 1) == Some(&y) && b.get(j - 1) == Some(&x) {
                best = best.min(cell(&before, j - 1) + 1);
            }
            row.push(best);
        }
        before = std::mem::replace(&mut last, row);
    }
    last.last().copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{closest, edits};

    #[test]
    fn edits_count_slips() {
        assert_eq!(edits("grams", "grams"), 0);
        assert_eq!(edits("gram", "grams"), 1);
        assert_eq!(edits("Wieght", "Weight"), 1);
        assert_eq!(edits("kg", "grams"), 5);
        assert_eq!(edits("", "ab"), 2);
    }

    #[test]
    fn closest_is_near_enough_or_none() {
        let names = ["grams", "kilos"];
        assert_eq!(closest("gram", names.iter().copied()), Some("grams"));
        assert_eq!(closest("kg", names.iter().copied()), None);
        assert_eq!(closest("grmas", names.iter().copied()), Some("grams"));
        assert_eq!(closest("kg", ["g", "kilos"].iter().copied()), None);
    }
}
