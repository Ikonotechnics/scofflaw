//! scofflaw reads `.scaffold` files: game data in RON where an entry may start from a parent, take mixins, drop parts
//! and patch single fields of what it inherits. It flattens each entry into a plain line of parts, and each part stays
//! text until the caller decodes it into its own type with serde, so whatever is built from a line never learns that a
//! parent was there. The words these docs use in a sense of their own are under [Words](#words).
//!
//! ```
//! let file = r#"[
//!     (id: "wall", abstract: true, parts: [Terrain, Opaque, BlocksMovement]),
//!     (id: "rampart", from: "wall", parts: [Name("rampart"), Weight(grams: 9000)]),
//!     (id: "gap", from: "rampart", drop: ["Opaque"]),
//!     (id: "blade", abstract: true, parts: [Melee(bonus: 0, sides: 6)]),
//!     (id: "sharp", abstract: true, overwrites: [Melee(bonus: 2)]),
//!     (id: "sword", from: "blade", with: ["sharp"], overwrites: [Melee(sides: 8)]),
//! ]"#;
//! let read = scofflaw::read_owned(&scofflaw::Parts::default(), &[("things.scaffold", file)]);
//! let parts = |id: &str| -> Vec<String> {
//!     let line = read.get(id).and_then(|entry| entry.line.as_ref().ok()).expect("the entry reads");
//!     line.parts.iter().map(|part| part.text.to_string()).collect()
//! };
//! assert_eq!(parts("rampart"), ["Terrain", "Opaque", "BlocksMovement", r#"Name("rampart")"#, "Weight(grams: 9000)"]);
//! assert_eq!(parts("gap"), ["Terrain", "BlocksMovement", r#"Name("rampart")"#, "Weight(grams: 9000)"]);
//! assert_eq!(parts("sword"), ["Melee(bonus: 2, sides: 8)"]);
//! ```
//!
//! To start, read the README's first program and `docs/FORMAT.md`, which shows what each feature of a file flattens
//! to. [`read_owned`] is the read to begin with, and its [`Read`] keeps everything; [`read`] is the faster one for a
//! large world, its [`Flats`] borrowed for the length of a closure.
//!
//! ## Words
//!
//! Each is defined here once. The rules are `docs/FORMAT.md`'s, each in the section named beside its word.
//!
//! - **entry**: one `(id: ..., ...)` of a file; FORMAT.md, "A file" ([`ReadEntry`], [`FlatEntry`]).
//! - **part**: one value in an entry's `parts`, such as `Weight(grams: 9000)`; FORMAT.md, "A file", says what names
//!   it.
//! - **parent**: the entry another names in its `from`; FORMAT.md, "`from`".
//! - **abstract**: an entry written with `abstract: true`; FORMAT.md, "`abstract`".
//! - **mixin**: an entry another names in its `with`; FORMAT.md, "`with`: mixins".
//! - **taker**: the entry that names a mixin in its `with`.
//! - **lay on**: what `with` does with a mixin's parts; FORMAT.md, "`with`: mixins" and "The order inside one entry".
//! - **drop**: a part name in an entry's `drop`; FORMAT.md, "`drop`".
//! - **overwrite**: one value in an entry's `overwrites`, a part's name and some of its fields; FORMAT.md,
//!   "`overwrites`".
//! - **uses**: an entry's verbs, each with its effects; FORMAT.md, "`uses`".
//! - **line**: an entry's parts once the read has worked out what it inherits, takes and changes ([`ReadLine`],
//!   [`Line`]).
//! - **flats**: what a read came to, every entry's line or why it has none, and the faults ([`Flats`]; a [`Read`]
//!   owns the same).
//! - **clash**: a field that two or more of an entry's mixins gave; FORMAT.md, "Stacking" ([`Clash`]).
//! - **fault**: something a file got wrong, which the read reports and reads on past; FORMAT.md, "Mistakes"
//!   ([`Fault`], [`FaultKind`]).
//! - **schema**: what the caller tells a read about its part types ([`Schema`], [`Parts`]). What a schema makes a
//!   fault, and what only a strict one does, is FORMAT.md's "Mistakes".
//!
//! ## What a read gives
//!
//! Each entry's line, or why it has none. This crate reads text and never decodes a part: the caller decodes each
//! part's text into its own types, by [`Line::get`] (the part serde names its type after), [`Line::part`] (a part by
//! name) or its own reader, and a part that will not decode is the caller's fault to report. A fault's [`FaultKind`]
//! says which reason it is, with the names and numbers its words name. A file's structure is checked when it is read
//! and a part's text when it is decoded, so a part nobody decodes is unchecked text; `docs/SPEC.md` says what is
//! checked where, and how the read is built.
//!
//! Reading also records where each kept part came from, in [`Origins`]: the entry that wrote it, its file, the
//! ancestor's part it replaced, the parts dropped and who dropped them, each field an overwrite set, and the same for
//! each `uses` verb. An abstract or faulted entry records nothing.

#![forbid(unsafe_code)]

// The README's example runs as a doctest, so the first program a newcomer copies is known to build and run.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

use std::sync::Arc;

use serde::de::DeserializeOwned;

mod de;
mod ends;
mod error;
mod fast;
mod faults;
pub mod fields;
mod flatten;
mod lex;
mod limits;
mod names;
mod numbers;
mod origins;
mod par;
mod quote;
mod raw;
mod reread;
mod scan;
mod ser;
mod stacking;
mod value;

pub use de::{from_part, from_str};
#[cfg(feature = "testing")]
#[doc(hidden)]
pub use ends::{check_overwrite_for_tests, part_end_for_tests};
pub use error::{At, Departure, Error, ErrorKind, Span};
#[cfg(feature = "testing")]
#[doc(hidden)]
pub use fields::{walk_count_for_tests, walk_total_for_tests};
pub use flatten::Text;
#[cfg(feature = "testing")]
#[doc(hidden)]
pub use flatten::hold_events_for_tests;
#[cfg(feature = "testing")]
#[doc(hidden)]
pub use flatten::holds_off_for_tests;
#[cfg(feature = "testing")]
#[doc(hidden)]
pub use flatten::name_of_for_tests;
#[cfg(feature = "testing")]
#[doc(hidden)]
pub use flatten::switch_for_tests;
// `flatten_count` and `par_map` are plumbing a game that links the crate reaches for (its load-time tests count flattens, and
// it decodes part texts over the same thread split as the read). They stay public so it keeps building, and are
// hidden from the docs because they are no part of reading files.
pub use faults::{EntryError, EntryList, Fault, FaultKind, StackWhy, Whose};
#[doc(hidden)]
pub use flatten::flatten_count;
#[cfg(feature = "testing")]
#[doc(hidden)]
pub use flatten::{added_count_for_tests, pending_count_for_tests, taken_count_for_tests};
#[cfg(feature = "testing")]
#[doc(hidden)]
pub use lex::{
    first_token_for_tests, lex_for_tests, odd_space_for_tests, plain_space_for_tests, spans_for_tests,
};
pub use limits::Limits;
pub use names::{field_names, part_name_of};
pub use origins::{Clash, Dropped, FieldOrigin, Origin, Origins, Word};
#[doc(hidden)]
pub use par::par_map;
pub use reread::{Changed, Changes, PartChange, reread};
#[cfg(feature = "testing")]
#[doc(hidden)]
pub use scan::{ScanEntry, ScanPart, ScanRead, scan_paths_for_tests};
pub use ser::{
    Differences, NewEntry, Style, WriteError, WriteErrorKind, differences, part_to_string, to_string,
    to_string_pretty, to_string_with, to_writer, write_entries, write_entry,
};
pub use stacking::{Rule, STACKING_FILE, StackRule, Stacking, is_stacking_file};
pub use value::{Float, Int, Value};

use error::LineColumn;
use flatten::{Entry, FILES_WORTH_THREADS, Roots, Words, flatten_all, name_of};
use numbers::{Links, Names, TextNumbers};
pub use quote::quote;
pub use raw::Raw;
use scan::ParseFault;
use stacking::stacking_of;

/// The hash map of the read's hot paths: hashbrown with foldhash's fixed state, the pair Bevy's own map is. The state
/// is fixed on purpose, the ruling of 2026-11-18: "the fixed hasher kept for
/// repeatable reads and written down as a choice". Its keys include names a file supplies (a part's, a field's, a
/// verb's), so the seed is one a file's author can know.
pub(crate) type FastMap<K, V> = hashbrown::HashMap<K, V, foldhash::fast::FixedState>;

/// `FastMap`'s set: the same hasher.
pub(crate) type FastSet<K> = hashbrown::HashSet<K, foldhash::fast::FixedState>;

/// The parts a file set may name, as far as this crate needs to know them. A part's fields, where `fields` gives them,
/// are checked: a part or an overwrite an entry writes naming a field its part lacks is that entry's error, and so is
/// a `stacking.scaffold` rule's. A part no schema knows still reads as text, unless the schema is `strict`.
pub trait Schema: Sync {
    /// Whether a file may name the part `name`.
    fn knows(&self, name: &str) -> bool;
    /// The part's field names in declaration order; `None` leaves it unchecked.
    fn fields(&self, name: &str) -> Option<&[String]>;
    /// Whether a part the schema does not `know` is an error where an entry writes or overwrites it. `false` unless
    /// overridden, so a part no schema knows reads as text.
    fn strict(&self) -> bool {
        false
    }
    /// The names of the parts the schema knows, from which a near one is offered when a strict read meets a part it
    /// does not know; none unless overridden.
    fn names(&self) -> Vec<&str> {
        Vec::new()
    }
    /// The caps of a read by this schema; the defaults unless overridden.
    fn limits(&self) -> Limits {
        Limits::default()
    }
}

/// A ready `Schema`: each part by name, its fields read from its serde shape.
#[derive(Default, Debug, Clone)]
pub struct Parts {
    parts: FastMap<String, Option<Vec<String>>>,
    limits: Limits,
    strict: bool,
}

impl Parts {
    /// Adds a part whose fields are `T`'s, as `field_names` reads them.
    pub fn add<T: DeserializeOwned>(&mut self, name: &str) {
        self.parts.insert(name.to_string(), field_names::<T>());
    }

    /// Adds the part `T` is written under (`part_name_of`), its fields `T`'s: what `add::<T>(name)` does. Gives the
    /// name; a type serde gives no name adds nothing and gives `None`.
    #[must_use]
    pub fn add_part<T: DeserializeOwned>(&mut self) -> Option<&'static str> {
        let name = part_name_of::<T>()?;
        self.add::<T>(name);
        Some(name)
    }

    /// Adds a part whose fields are not checked.
    pub fn add_unchecked(&mut self, name: &str) {
        self.parts.insert(name.to_string(), None);
    }

    /// Sets the caps of a read by these parts.
    pub fn set_limits(&mut self, limits: Limits) {
        self.limits = limits;
    }

    /// Makes a part these parts do not hold an error where an entry writes or overwrites it (`Schema::strict`), so a
    /// misspelt part name is told and not read past; off by default.
    pub fn set_strict(&mut self, strict: bool) {
        self.strict = strict;
    }
}

impl Schema for Parts {
    fn knows(&self, name: &str) -> bool {
        self.parts.contains_key(name)
    }

    fn fields(&self, name: &str) -> Option<&[String]> {
        self.parts.get(name).and_then(|fields| fields.as_deref())
    }

    fn limits(&self) -> Limits {
        self.limits
    }

    fn strict(&self) -> bool {
        self.strict
    }

    fn names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.parts.keys().map(String::as_str).collect();
        names.sort_unstable();
        names
    }
}

/// The leading identifier of a part's text: `Weight` of `Weight(grams: 120)`.
pub fn part_name(raw: &Raw) -> Option<&str> {
    name_of(raw.text())
}

/// Where a part's text stands in a read, as the read keeps it for each part (`PartText`): a `PartAt` with the rewriting
/// file by its index into `Flats::files`, so the read names no file per part. `Line::at` hands it out as a `PartAt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Placed {
    File(LineColumn),
    Rewritten { by: u32 },
}

impl Placed {
    /// Where the text stands with the rewriting file named by `file`, from its index: the one conversion from a
    /// `Placed` to a `PartAt`, for `Line::at` and `read_owned`'s kept parts.
    fn naming(self, file: impl FnOnce(u32) -> Word) -> PartAt {
        match self {
            Self::File(LineColumn { line, column }) => PartAt::File { line, column },
            Self::Rewritten { by } => PartAt::Rewritten { by: file(by) },
        }
    }
}

/// Where a part's text stands in a read: in its file, its first character at `line` and
/// `column` (counted as docs/SPEC.md's Spans section counts them), or rewritten by an overwrite or a stack, the last
/// written in the file `by`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PartAt {
    File { line: u32, column: u32 },
    Rewritten { by: Word },
}

/// One part of a flattened line: its name, its text, the text's number in this read, the file that wrote it, and where
/// the text stands.
#[derive(Debug, Clone)]
pub struct PartText<'f> {
    pub name: &'f str,
    pub text: Text<'f>,
    /// The same number for the same part name and text anywhere in the read, numbered in order of first appearance
    /// (entries in file order, parts in line order), so a caller can decode each distinct part once. It means
    /// nothing past the read: keep it out of saves, digests and sort orders.
    pub text_no: u32,
    /// The file whose entry wrote the part, as an index into `Flats::files`: where the whole part came from, as the
    /// full `Origins` names it. An overwrite of one of its fields leaves it.
    pub file: u32,
    /// Where the text stands, which a decode error of it is placed by (`Line::place`), handed out by `Line::at`. The
    /// same text in two places has one `text_no` and two of these.
    pub(crate) at: Placed,
}

/// One `uses` verb of a flattened line, its effects' texts, and the file that wrote it.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct UsesText<'f> {
    pub verb: &'f str,
    pub effects: &'f [Raw],
    /// The file whose entry wrote the verb, as an index into `Flats::files`.
    pub file: u32,
}

/// An entry's flattened line. Where each part came from in full is `origins_of`'s answer; the line keeps each part's
/// file alone, and the read's file names, which place a part's decode error.
#[derive(Debug, Clone)]
pub struct Line<'f> {
    pub parts: Vec<PartText<'f>>,
    pub uses: Vec<UsesText<'f>>,
    /// Every field two or more of the entry's mixins gave, in order.
    pub clashes: Vec<Clash>,
    files: Files<'f>,
}

/// The read's file names, as `Flats::files` holds them, shown by their count alone.
#[derive(Clone, Copy)]
struct Files<'f>(&'f [&'f str]);

impl std::fmt::Debug for Files<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} files", self.0.len())
    }
}

impl Files<'_> {
    /// The name of the file at `no`; empty for an index the read never gave.
    fn name(&self, no: u32) -> &str {
        usize::try_from(no).ok().and_then(|no| self.0.get(no)).copied().unwrap_or_default()
    }
}

impl Line<'_> {
    /// The part `T` is written under (`part_name_of`) decoded as `T`: what `part::<T>(name)` gives. A type serde gives
    /// no name (an enum, a hand-written `Deserialize`) gives `Some(Err)` of kind `ErrorKind::Custom`, never `None`,
    /// so it is not taken for a part the line lacks; read such a part with `part(name)`.
    ///
    /// ```
    /// use scofflaw::{Parts, read_owned};
    /// use serde::Deserialize;
    ///
    /// #[derive(Deserialize)]
    /// #[serde(rename = "Sword")]
    /// struct Blade {
    ///     sides: i64,
    /// }
    ///
    /// let file = r#"[(id: "a", parts: [Sword(sides: 8)])]"#;
    /// let read = read_owned(&Parts::default(), &[("a.scaffold", file)]);
    /// let line = read.entries[0].line.as_ref().expect("no mistakes here");
    /// assert_eq!(line.get::<Blade>().expect("a has a Sword").expect("it decodes").sides, 8);
    /// ```
    pub fn get<T: DeserializeOwned>(&self) -> Option<Result<T, Error>> {
        get_part(|name| self.part(name))
    }

    /// The part `name` decoded as `T`, its error placed by `place`; `None` when the line holds no such part.
    pub fn part<T: DeserializeOwned>(&self, name: &str) -> Option<Result<T, Error>> {
        decode_part(&self.parts, name, |part| (part.name, part.text.as_str()), |part, e| self.place(part, e))
    }

    /// `error`, read from `part`'s text, placed where this line's part stands: at its file, line and
    /// column, or in its rewritten text, naming the file that wrote the part and the one that rewrote it. A text
    /// decoded once for every line that holds it is placed per line so. An error not placed in a text is left as it is.
    pub fn place(&self, part: &PartText<'_>, error: Error) -> Error {
        error.placed(self.files.name(part.file), &self.at(part))
    }

    /// Where `part`'s text stands, the rewriting file named: made on each call, as the read keeps no file name per
    /// part.
    pub fn at(&self, part: &PartText<'_>) -> PartAt {
        part.at.naming(|by| Word::from(self.files.name(by)))
    }
}

/// One entry as read: where it was written and its line, or why it has none.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct FlatEntry<'f> {
    pub file: &'f str,
    pub id: &'f str,
    pub is_abstract: bool,
    pub line: Result<Line<'f>, EntryError>,
}

/// What a set of files came to, borrowed from the read: the faults of whole files, second ids and stacking rules,
/// every entry kept, in the order the files wrote them, and the names of the files the entries were read from, which a
/// part's or verb's `file` indexes.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Flats<'f> {
    pub faults: Vec<Fault>,
    pub entries: Vec<FlatEntry<'f>>,
    pub files: Vec<&'f str>,
}

/// Flattens `files`, each a name and its text, and hands the lines to `take`, whose result is the read's. A parent may
/// sit in any of the files, so a file reads alone only in that it fails alone. The lines borrow the files' text and
/// the read's own entries, which live only for the call, hence the closure; `read_owned` keeps them. No full origins
/// are made: `origins_of` and `origins_all` make them by request.
pub fn read<R>(schema: &dyn Schema, files: &[(&str, &str)], take: impl FnOnce(Flats<'_>) -> R) -> R {
    read_with(schema, files, Trailed::No, |flats, _| take(flats))
}

/// What a read records of where each part came from.
#[derive(Clone, Copy)]
enum Trailed<'q> {
    /// Each part's and verb's file alone: the hot read.
    No,
    /// Full origins for every kept, non-abstract entry.
    All,
    /// Full origins for the one entry of this id, which alone (with what it inherits) is flattened.
    One(&'q str),
}

/// The read itself, for every way it is asked: `take` gets the flats and, by entry, the full origins `trailed` asked
/// for (`None` for the rest).
fn read_with<R>(
    schema: &dyn Schema,
    files: &[(&str, &str)],
    trailed: Trailed<'_>,
    take: impl FnOnce(Flats<'_>, Vec<Option<Origins>>) -> R,
) -> R {
    let limits = schema.limits();
    let mut faults = Vec::new();
    // A file over its size faults whole before anything scans it, a stacking file as much as another.
    let sized: Vec<(&str, &str)> = files
        .iter()
        .copied()
        .filter(|&(file, text)| {
            let fits = text.len() <= limits.file_bytes;
            if !fits {
                faults.push(Fault::of_file(
                    file,
                    FaultKind::FileBytes { bytes: text.len(), limit: limits.file_bytes },
                ));
            }
            // A `Limits::file_bytes` raised past `u32::MAX` still leaves a span's offset a `u32`.
            fits && de::check_len(text)
                .map_err(|error| {
                    faults.push(Fault::of_file(file, FaultKind::FileTooLong { error: Box::new(error) }));
                })
                .is_ok()
        })
        .collect();
    let stacking = stacking_of(schema, &sized, &mut faults);
    let files: Vec<(&str, &str)> =
        sized.iter().copied().filter(|(file, _)| !is_stacking_file(file)).collect();
    let files = files.as_slice();
    let bytes: usize = files.iter().map(|(_, text)| text.len()).sum();
    let least = if bytes < FILES_WORTH_THREADS { usize::MAX } else { 1 };
    // Each file stops reading at the entry past the read's cap, so no file costs more than the cap's worth of
    // entries however many it holds; the files are read at once, so the cap a file meets is the whole read's.
    let parsed = par_map(files, least, |&(_, text)| scan::entries(text, limits.entries));

    // Sized from the entries the files hold, no more than the cap, so neither grows while the ids go in.
    let listed =
        parsed.iter().filter_map(|list| list.as_ref().ok()).map(Vec::len).sum::<usize>().min(limits.entries);
    let mut kept: Vec<(&str, &Entry)> = Vec::with_capacity(listed);
    let mut kept_files: Vec<u32> = Vec::with_capacity(listed);
    let mut names = Names::with_capacity(listed);
    let mut counted = 0usize;
    let mut past = false;
    for (file_no, ((file, _), list)) in files.iter().zip(&parsed).enumerate() {
        // A file is at least its name in the caller's slice, so 2^32 of them would first have held over 64 GB there.
        #[expect(clippy::expect_used, reason = "2^32 files need over 64 GB held in the caller's slice first")]
        let file_no = u32::try_from(file_no).expect("fewer than 2^32 files in a read");
        let list = match list {
            Ok(list) => Some(list),
            Err(ParseFault::OverCap) => None,
            Err(ParseFault::Refused(error)) => {
                faults.push(Fault::of_file(file, FaultKind::FileRefused { error: Box::new(error.clone()) }));
                continue;
            }
        };
        // The file whose entries carry the read past the limit faults whole, and so does each file after it; a file
        // over the cap alone is such a file.
        past = past || list.is_none_or(|list| counted.saturating_add(list.len()) > limits.entries);
        let (false, Some(list)) = (past, list) else {
            faults.push(Fault::of_file(file, FaultKind::Entries { limit: limits.entries }));
            continue;
        };
        counted = counted.saturating_add(list.len());
        for entry in list {
            let no = names.number(&entry.id);
            match names.kept(no).and_then(|first| kept.get(first)) {
                Some((first, _)) => faults.push(Fault::of_kind(
                    file,
                    &entry.id,
                    FaultKind::DuplicateId { first_file: (*first).into() },
                )),
                None => {
                    names.keep(no, kept.len());
                    kept.push((file, entry));
                    kept_files.push(file_no);
                }
            }
        }
    }

    let links = Links::of(&kept, &kept_files, &mut names);
    let (trail, roots) = match trailed {
        Trailed::No => (false, Roots::All),
        Trailed::All => (true, Roots::All),
        Trailed::One(id) => (true, Roots::One(names.find(id).and_then(|no| names.kept(no)))),
    };
    let (flats, clashes) = flatten_all(&kept, &names, &links, &stacking, (limits, schema), trail, roots);
    let names_of_files: Vec<&str> = files.iter().map(|&(file, _)| file).collect();
    let mut words = Words::with_capacity(if trail { kept.len().saturating_add(files.len()) } else { 0 });
    let slots = flats.iter().filter_map(|flat| flat.as_ref().ok()).map(|flat| flat.parts.len()).sum();
    let mut numbers = TextNumbers::with_capacity(slots);
    // Empty in the hot read, so it costs nothing there; one per entry when origins are asked for.
    let mut origins = Vec::with_capacity(if trail { kept.len() } else { 0 });
    let entries = kept
        .iter()
        .zip(flats)
        .zip(clashes)
        .map(|((&(file, entry), flat), clashes)| {
            let full = match &flat {
                Ok(flat) if trail && !entry.is_abstract => Some(flat.origins.owned(&mut words, &flat.parts)),
                _ => None,
            };
            if trail {
                origins.push(full);
            }
            FlatEntry {
                file,
                id: &entry.id,
                is_abstract: entry.is_abstract,
                line: flat.map_err(EntryError::of_kind).map(|flat| Line {
                    parts: flat
                        .parts
                        .into_iter()
                        .map(|slot| PartText {
                            text_no: numbers.number(slot.name, &slot.text),
                            file: slot.file,
                            name: slot.name,
                            text: slot.text,
                            at: slot.at,
                        })
                        .collect(),
                    uses: flat
                        .uses
                        .iter()
                        .map(|used| UsesText {
                            verb: used.entry.verb.as_str(),
                            effects: used.entry.effects.as_slice(),
                            file: used.file,
                        })
                        .collect(),
                    clashes,
                    files: Files(&names_of_files),
                }),
            }
        })
        .collect();
    take(Flats { faults, entries, files: names_of_files.clone() }, origins)
}

/// The full origins of the entry `id`: the entry that wrote each part it keeps, its file, the ancestor's part it
/// replaced, the parts dropped, each field an overwrite or a stack set, and each `uses` verb, as `read_owned` holds
/// them. Only the entry and what it inherits are flattened. `None` for an abstract or faulted entry, or an id no file
/// keeps. `Limits::read_parts` counts the lines flattened here alone, so an entry a whole read refuses only because
/// the read was past that cap when its turn came has its origins here.
pub fn origins_of(schema: &dyn Schema, files: &[(&str, &str)], id: &str) -> Option<Origins> {
    read_with(schema, files, Trailed::One(id), |flats, origins| {
        flats.entries.iter().zip(origins).find(|(entry, _)| entry.id == id).and_then(|(_, origins)| origins)
    })
}

/// Every kept, non-abstract, unfaulted entry's id and full origins, in file order.
pub fn origins_all(schema: &dyn Schema, files: &[(&str, &str)]) -> Vec<(Word, Origins)> {
    read_with(schema, files, Trailed::All, |flats, origins| {
        flats
            .entries
            .iter()
            .zip(origins)
            .filter_map(|(entry, origins)| Some((Word::from(entry.id), origins?)))
            .collect()
    })
}

/// One part of an owned line: its name, its text, the file that wrote it and where the text stands.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct KeptPart {
    pub name: Word,
    pub text: Arc<str>,
    /// The file whose entry wrote the whole part, as `PartText::file` names it.
    pub file: Word,
    pub at: PartAt,
}

impl KeptPart {
    /// `error`, read from this part's text, placed where the text stands, as `Line::place` places it.
    pub fn place(&self, error: Error) -> Error {
        error.placed(&self.file, &self.at)
    }
}

/// One `uses` verb of an owned line and its effects' texts.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct KeptUses {
    pub verb: Word,
    pub effects: Vec<String>,
}

/// An entry's flattened line, owned.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReadLine {
    pub parts: Vec<KeptPart>,
    /// Each `uses` verb and its effects' texts.
    pub uses: Vec<KeptUses>,
    pub clashes: Vec<Clash>,
    pub origins: Option<Origins>,
}

impl ReadLine {
    /// The part `T` is written under (`part_name_of`) decoded as `T`: what `part::<T>(name)` gives. A type serde gives
    /// no name (an enum, a hand-written `Deserialize`) gives `Some(Err)` of kind `ErrorKind::Custom`, never `None`,
    /// so it is not taken for a part the line lacks; read such a part with `part(name)`.
    pub fn get<T: DeserializeOwned>(&self) -> Option<Result<T, Error>> {
        get_part(|name| self.part(name))
    }

    /// The part `name` decoded as `T`, its error placed by `KeptPart::place`; `None` when the line holds no such part.
    pub fn part<T: DeserializeOwned>(&self, name: &str) -> Option<Result<T, Error>> {
        decode_part(&self.parts, name, |part| (part.name.as_str(), &*part.text), KeptPart::place)
    }
}

/// One entry as read, owned.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReadEntry {
    pub file: Word,
    pub id: Word,
    pub is_abstract: bool,
    pub line: Result<ReadLine, EntryError>,
}

/// What a set of files came to, owned: `Flats` kept past the read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Read {
    pub faults: Vec<Fault>,
    pub entries: Vec<ReadEntry>,
}

impl Read {
    /// The entry `id`, abstract or not, faulted or not; `None` when no file kept an entry of that id. It looks through
    /// the entries in order, so a caller that asks for many ids makes a map of its own.
    ///
    /// ```
    /// let read = scofflaw::read_owned(&scofflaw::Parts::default(), &[("a.scaffold", r#"[(id: "rock", parts: [Heavy])]"#)]);
    /// assert!(read.get("rock").is_some());
    /// assert!(read.get("cloud").is_none());
    /// ```
    pub fn get(&self, id: &str) -> Option<&ReadEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// The entries that stand for things, in file order: every entry but the abstract ones, which are only ever
    /// parents or mixins. A faulted entry is still here, its `line` the fault, so a caller can report it.
    ///
    /// ```
    /// let file = r#"[(id: "blade", abstract: true, parts: [Sharp]), (id: "knife", from: "blade")]"#;
    /// let read = scofflaw::read_owned(&scofflaw::Parts::default(), &[("a.scaffold", file)]);
    /// let ids: Vec<&str> = read.concrete().map(|entry| entry.id.as_str()).collect();
    /// assert_eq!(ids, ["knife"]);
    /// ```
    pub fn concrete(&self) -> impl Iterator<Item = &ReadEntry> {
        self.entries.iter().filter(|entry| !entry.is_abstract)
    }
}

impl<'f> Flats<'f> {
    /// The entry `id`, as `Read::get` finds it.
    pub fn get(&self, id: &str) -> Option<&FlatEntry<'f>> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// Every entry but the abstract ones, as `Read::concrete` gives them.
    pub fn concrete(&self) -> impl Iterator<Item = &FlatEntry<'f>> {
        self.entries.iter().filter(|entry| !entry.is_abstract)
    }
}

/// `flats` kept past the read, each kept, non-abstract entry with its full `origins`.
fn kept(flats: Flats<'_>, origins: Vec<Option<Origins>>) -> Read {
    // Each file's name made once, shared by every part it wrote or rewrote.
    let files: Vec<Word> = flats.files.iter().map(|&file| Word::from(file)).collect();
    let file = |no: u32| usize::try_from(no).ok().and_then(|no| files.get(no)).cloned().unwrap_or_default();
    // Each part's text kept once for every entry that shares it, not copied an entry (see
    // `entries.origins.over_a_wide_overwritten_line`): an overwrite's text is its `Arc`, shared as it is, and a
    // span of a file is made an `Arc` the first time it is met, found again by where it lies, as `TextNumbers` finds a
    // text. A span is borrowed from the files the read was given, which live and do not move while this runs, so one
    // address and length name one text for the read's life and no two texts share a key. What is kept is the same text
    // either way: only the copies differ.
    let mut spans: FastMap<(usize, usize), Arc<str>> = FastMap::default();
    let mut text_of = |text: &Text<'_>| match text {
        Text::Owned(text) => Arc::clone(text),
        Text::Borrowed(span) => {
            Arc::clone(spans.entry((span.as_ptr().addr(), span.len())).or_insert_with(|| Arc::from(*span)))
        }
    };
    let entries = flats
        .entries
        .into_iter()
        .zip(origins)
        .map(|(entry, origins)| ReadEntry {
            file: Word::from(entry.file),
            id: Word::from(entry.id),
            is_abstract: entry.is_abstract,
            line: entry.line.map(|line| ReadLine {
                parts: line
                    .parts
                    .iter()
                    .map(|part| KeptPart {
                        name: Word::from(part.name),
                        text: text_of(&part.text),
                        file: file(part.file),
                        at: part.at.naming(file),
                    })
                    .collect(),
                uses: line
                    .uses
                    .iter()
                    .map(|used| {
                        let effects = used.effects.iter().map(|e| e.text().to_string()).collect();
                        KeptUses { verb: Word::from(used.verb), effects }
                    })
                    .collect(),
                clashes: line.clashes,
                origins,
            }),
        })
        .collect();
    Read { faults: flats.faults, entries }
}

/// `files` read and kept, with every kept, non-abstract entry's full origins, as `origins_all` makes them.
pub fn read_owned(schema: &dyn Schema, files: &[(&str, &str)]) -> Read {
    read_with(schema, files, Trailed::All, kept)
}

/// The error `get` gives for a `T` serde gives no part name.
fn no_name<T>() -> Error {
    <Error as serde::de::Error>::custom(format!(
        "{} names no part in its Deserialize, so read it with part(name)",
        std::any::type_name::<T>()
    ))
}

/// The part `T` is written under, read by `part` as `T`: the one body `Line::get` and `ReadLine::get` share. A `T`
/// serde gives no name gives `Some(Err)`, never `None`.
fn get_part<T: DeserializeOwned>(
    part: impl FnOnce(&str) -> Option<Result<T, Error>>,
) -> Option<Result<T, Error>> {
    match part_name_of::<T>() {
        Some(name) => part(name),
        None => Some(Err(no_name::<T>())),
    }
}

/// The part `name` among `parts`, each seen by `view` as a name and its text, decoded as `T` and its error placed by
/// `place`: the one rule `Line::part` and `ReadLine::part` share, that the first part of the name is the part and a
/// line with none gives `None`.
fn decode_part<'p, P, T: DeserializeOwned>(
    parts: &'p [P],
    name: &str,
    view: impl Fn(&'p P) -> (&'p str, &'p str),
    place: impl Fn(&'p P, Error) -> Error,
) -> Option<Result<T, Error>> {
    let part = parts.iter().find(|&part| view(part).0 == name)?;
    Some(from_part(view(part).1).map_err(|e| place(part, e)))
}
