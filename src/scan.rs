//! A `.scaffold` file's entry list, read on the lexer by scofflaw's own deserializer (docs/SPEC.md, The file grammar).
//! Every file the byte scanner hands over reads so, and a file whose structure the
//! subset refuses faults whole at the place it goes wrong, by the decoder's error.
//!
//! A file that keeps to the byte scanner's subset (`fast.rs`) is read by bytes instead, to the same entries:
//! the derived read is its oracle, and takes every file the scanner hands over.
//!
//! Ids, parents, mixins and drops borrow the file's text where they hold no escape. Each part and overwrite is kept as
//! the text it was written in, from its first token to its last, captured by finding its end alone (`ends::part_end`,
//! P-part-value): nothing inside it is refused and its brackets are not counted here. Its own type decodes
//! it later, in full, from its depth in the file (`from_part`, decision S8), and that decode refuses its
//! departures. A part whose end cannot be found is read in full, so its file faults where the lexer refuses it. A
//! `uses` list reads its effects as `Raw`, in full, so a departure in an effect faults its file.
//!
//! The read stops at the entry past the cap (`Limits::entries`): it opens that entry and reads none of its fields, so
//! a file of a million tiny entries costs no more than the cap of them before it faults. A list that goes wrong where
//! that entry would begin (a stray comma, a misnamed struct) is the file's own fault, not the cap's.

use std::borrow::Cow;
use std::cell::Cell;
use std::convert::Infallible;
use std::fmt;

use serde::Deserialize;
use serde::de::{self, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};

use crate::de::from_str_seed;
use crate::error::Error;
use crate::fast;
use crate::flatten::{Entry, Written};
use crate::raw::Part;

/// Why a file gave no entries.
#[derive(Debug)]
pub(crate) enum ParseFault {
    /// It holds more entries than the read's cap; reading stopped at the one past it (`Limits::entries`).
    OverCap,
    /// The subset refuses it: the decoder's error, placed in the file.
    Refused(Error),
}

/// `text`'s entries, at most `cap` of them: by the byte scanner (`fast.rs`) where the file keeps to its subset, by the
/// derived read where it does not.
pub(crate) fn entries(text: &str, cap: usize) -> Result<Vec<Entry<'_>>, ParseFault> {
    match fast::entries(text, cap) {
        Some(read) => read,
        None => derived(text, cap),
    }
}

/// `text`'s entries by the derived read: serde's derived walk on scofflaw's own deserializer, the oracle the byte
/// scanner is held to.
fn derived(text: &str, cap: usize) -> Result<Vec<Entry<'_>>, ParseFault> {
    let over = Cell::new(false);
    from_str_seed(text, 0, Capped { cap, over: &over })
        .map_err(|e| if over.get() { ParseFault::OverCap } else { ParseFault::Refused(e) })
}

/// The byte scanner's read of `text` (`None` where it hands the file over) and the derived read's, each as values: for
/// the paths' check alone (`tests/scan_check` `paths_disagree`). A text past `u32::MAX` bytes is refused first as
/// `TooLong` on both, as the file read refuses it before either path scans it (`de::check_len`).
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn scan_paths_for_tests(text: &str, cap: usize) -> (Option<ScanRead>, ScanRead) {
    if let Err(error) = crate::de::check_len(text) {
        return (Some(ScanRead::Refused(error.clone())), ScanRead::Refused(error));
    }
    (fast::entries(text, cap).map(ScanRead::of), ScanRead::of(derived(text, cap)))
}

/// One path's read of a file, for the paths' check alone (`scan_paths_for_tests`): its entries, every field as the read
/// kept it, or why it gave none.
#[cfg(feature = "testing")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanRead {
    /// The file's entries.
    Entries(Vec<ScanEntry>),
    /// More entries than the cap: the read stopped at the one past it.
    OverCap,
    /// The subset refuses the file: the decoder's error, placed in the file.
    Refused(Error),
}

/// One entry of a `ScanRead`: every field of the scan's entry, owned.
#[cfg(feature = "testing")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanEntry {
    pub id: String,
    /// The parent's id, empty for none.
    pub from: String,
    pub is_abstract: bool,
    pub with: Vec<String>,
    pub parts: Vec<ScanPart>,
    /// Each overwrite, kept as a part is.
    pub overwrites: Vec<ScanPart>,
    pub drop: Vec<String>,
    /// Each `uses` verb and its effects.
    pub uses: Vec<(String, Vec<crate::raw::Raw>)>,
}

/// A part or an overwrite of a `ScanEntry`: its text, and the line and column it starts at in its file.
#[cfg(feature = "testing")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanPart {
    pub text: String,
    pub line: u32,
    pub column: u32,
}

#[cfg(feature = "testing")]
impl ScanPart {
    fn of(Written { text, start }: Written<'_>) -> Self {
        ScanPart { text: text.to_string(), line: start.line, column: start.column }
    }
}

#[cfg(feature = "testing")]
impl ScanRead {
    fn of(read: Result<Vec<Entry<'_>>, ParseFault>) -> Self {
        match read {
            Ok(entries) => ScanRead::Entries(entries.into_iter().map(ScanEntry::of).collect()),
            Err(ParseFault::OverCap) => ScanRead::OverCap,
            Err(ParseFault::Refused(e)) => ScanRead::Refused(e),
        }
    }
}

#[cfg(feature = "testing")]
impl ScanEntry {
    /// Every field of `entry`, named, so a field added to `Entry` and left out here does not build.
    fn of(entry: Entry<'_>) -> Self {
        let Entry { id, from, is_abstract, with, parts, overwrites, drop, uses } = entry;
        ScanEntry {
            id: id.into_owned(),
            from: from.into_owned(),
            is_abstract,
            with: with.into_iter().map(Cow::into_owned).collect(),
            parts: parts.into_iter().map(ScanPart::of).collect(),
            overwrites: overwrites.into_iter().map(ScanPart::of).collect(),
            drop: drop.into_iter().map(Cow::into_owned).collect(),
            uses: uses.into_iter().map(|u| (u.verb, u.effects)).collect(),
        }
    }
}

/// The entry list, refusing the entry past `cap` before its fields are read, and saying so in `over` rather than in
/// the error's text, which a file could imitate.
struct Capped<'c> {
    cap: usize,
    over: &'c Cell<bool>,
}

impl<'de> DeserializeSeed<'de> for Capped<'_> {
    type Value = Vec<Entry<'de>>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Capped<'_> {
    type Value = Vec<Entry<'de>>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list of entries")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut out = Vec::new();
        loop {
            if out.len() >= self.cap {
                return match seq.next_element_seed(PastCap { over: self.over })? {
                    None => Ok(out),
                    Some(never) => match never {},
                };
            }
            match seq.next_element::<Entry<'de>>()? {
                Some(entry) => out.push(entry),
                None => return Ok(out),
            }
        }
    }
}

/// The element past the cap: read as an entry up to its `(`, so a list that goes wrong there faults as it would
/// without the cap, and an entry that begins there stops the read with `over` set.
struct PastCap<'c> {
    over: &'c Cell<bool>,
}

impl<'de> DeserializeSeed<'de> for PastCap<'_> {
    type Value = Infallible;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Infallible, D::Error> {
        deserializer.deserialize_struct("Entry", &[], self)
    }
}

impl<'de> Visitor<'de> for PastCap<'_> {
    type Value = Infallible;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an entry past the cap")
    }

    fn visit_map<A: MapAccess<'de>>(self, _fields: A) -> Result<Infallible, A::Error> {
        self.over.set(true);
        Err(de::Error::custom("past the cap of entries"))
    }
}

/// A string kept as `Cow`, borrowed from the file when it holds no escape.
#[derive(Deserialize)]
#[serde(transparent)]
struct Name<'a>(#[serde(borrow)] Cow<'a, str>);

/// An entry's `with` or `drop`: a list of strings, each borrowed where it can be.
pub(crate) fn names<'de: 'a, 'a, D: Deserializer<'de>>(d: D) -> Result<Vec<Cow<'a, str>>, D::Error> {
    Ok(Vec::<Name<'a>>::deserialize(d)?.into_iter().map(|name| name.0).collect())
}

/// An entry's `parts` or `overwrites`: a list of values, each kept as the file's text with the line and column it
/// starts at there.
pub(crate) fn parts<'de: 'a, 'a, D: Deserializer<'de>>(d: D) -> Result<Vec<Written<'a>>, D::Error> {
    Ok(Vec::<Part<'a>>::deserialize(d)?
        .into_iter()
        .map(|part| Written { text: part.text, start: part.start })
        .collect())
}
