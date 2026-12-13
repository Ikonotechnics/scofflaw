//! An entry list read from a file, and every entry flattened: its parent's line, its mixins, its drops, its own parts
//! and uses, its overwrites, each once.

use std::borrow::{Borrow, Cow};
use std::cell::OnceCell;
use std::hash::Hash;
use std::sync::Arc;

use serde::Deserialize;

use crate::ends::{check_overwrite, past_odd_spaces};
use crate::error::LineColumn;
use crate::faults::{FaultKind, StackWhy, Whose};
use crate::fields::{
    FieldError, Values, named_fields, outer_fields, plain_name, read_text, values, write_field, write_fields,
    write_value,
};
use crate::lex::{self, parse_int};
use crate::limits::Limits;
use crate::numbers::{Link, Links, Names};
use crate::origins::{Clash, Dropped, FieldOrigin, Origin, Origins, Word};
use crate::quote::quote;
use crate::raw::Raw;
use crate::scan;
use crate::stacking::{Rule, StackRule, Stacking};
use crate::{FastMap, FastSet, Placed};

// The constants below are the places a scan stops paying and a map starts. Each was found by builds
// with the constant at 0 (the map always) and at 1000 (the scan always) over the same entries, timed best of 15 reads,
// the builds interleaved, over 500 things each over a template of 20 or of 64 parts, a thing writing, overwriting or
// taking two mixins that clash on 1 to 256 parts (2026-11-28); each says what it saw at its crossover, with the map at
// 0 and the scan at 1000, on `read` unless it names `read_owned`; the figures on both paths are
// `docs/measured/j1b-crossovers.txt`. Below each the work is a scan of a list short beside the entry's own, as before
// the maps; past it the cost is the list's once and the lookups'.

/// How many times a list of the flat's parts, origin parts or groups is searched, one part a patch, stack or clash
/// note, before a map of it is built (`Index`): the `LOOKUPS`th search still scans, and the one after it builds the
/// map. The lists added later reuse it unmeasured (`Index`). An entry's clash notes take their sets and maps by the
/// same number, and an entry of exactly `LOOKUPS` clashes scans. Patches of 1 to 64 parts over a flat of 64 (the parts
/// at the far end, so a scan runs its length): the map built at the first lookup cost 13% over the scan at 1 patch, 3%
/// at 12, and was 1% under at 24 and 32, 5% under at 48 and 7% under at 64; two mixins clashing on 1 to 64 parts, 57%
/// over at 1, 9% at 24, 2% at 32 and 3% under at 64 (on `read_owned`, under from 12).
const LOOKUPS: usize = 32;

/// How many origin fields a run of patches looks the earlier origin of up by a scan before the map of them is built,
/// with the origins kept (`read_owned`, `origins_of`): the `FIELD_LOOKUPS`th field still scans, and the one after it
/// builds the map. Each is looked for among every origin field of the flat, a longer list than the parts. Patches of 1
/// to 64 parts over a flat of 64: a map built at the first patch cost 9% over a scan then built at the 9th at 1 patch,
/// and scans alone cost 7.5% over at 24 patches and 10% at 48.
const FIELD_LOOKUPS: usize = 8;

/// How many parts or overwrites an entry writes before the numbers written are put in a set to find one written twice;
/// with exactly `SEEN_AT` or fewer they are scanned. Things writing 1 to 256 parts over templates of 20 and 64: the set
/// cost 4% over the scan at 12 parts over a template of 20 (the entry's own work is small there), and the two were the
/// same within 3.2% at 1 to 256 over one of 64 (on `read_owned` the set 7% under at 128 and 256).
const SEEN_AT: usize = 64;

/// How many groups a stack has before each part it reads is walked once, for all its fields; with exactly
/// `STACK_GROUPS` or fewer, a part is walked for each field it reads. Two mixins clashing on 1 to 64 fields of one
/// part: the views cost 8% over the walks at 1 field, 4.5% at 2, 1% under at 4, 19% under at 8 and 43% under at 16.
const STACK_GROUPS: usize = 4;

/// How many touches (the whole parts' fields and the pending overwrites' fields) a mixin gives before the first touch
/// of each is found by a map; with exactly `TOUCHES` or fewer, by a scan. Two mixins clashing on 1 to 64 parts: the
/// map cost 0% to 5.5% over the scan at 1 to 32 parts, 13% at 48 and 3.4% at 64, so the scan stays the faster to 64.
const TOUCHES: usize = 64;

/// The value of each of the apply's six scan-or-map switches, by its name (`LOOKUPS`, `FIELD_LOOKUPS`, `SEEN_AT`,
/// `STACK_GROUPS`, `TOUCHES` and `fields`' `MAPPED_FIELDS`), for the library's tests alone: a test reads the side of
/// a switch its input is on from the switch itself, never from a copy of its value. `None`
/// for a name that is none of the six.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn switch_for_tests(name: &str) -> Option<usize> {
    match name {
        "LOOKUPS" => Some(LOOKUPS),
        "FIELD_LOOKUPS" => Some(FIELD_LOOKUPS),
        "SEEN_AT" => Some(SEEN_AT),
        "STACK_GROUPS" => Some(STACK_GROUPS),
        "TOUCHES" => Some(TOUCHES),
        "MAPPED_FIELDS" => Some(crate::fields::MAPPED_FIELDS_FOR_TESTS),
        _ => None,
    }
}

#[cfg(feature = "testing")]
thread_local! {
    static HOLDS_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Turns `Holds` off on this thread for the library's tests alone: while `off`, `Holds::of` finds no hold,
/// so every patch of a span is written at once, as the read did before `Holds`, whose answers and
/// faults are the specification `Holds` is held to. Off (`Holds` on) by default; the flag is the thread's, so a test
/// that turns it on and back leaves the others' reads alone, and a read flattens on one thread.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn holds_off_for_tests(off: bool) {
    HOLDS_OFF.with(|flag| flag.set(off));
}

/// What the read last made met of the spans and holds, for the library's tests alone: each
/// kind of event of `tally::Event` with the number of times the read met it, `flatten_all` having begun the count at
/// none. A test reads it after a read with `Holds` on, and a kind counts for the read when its number is not none: the
/// events are what `Holds` and the spans of `flatten`, `patch` and `take_out` did, never a guess from the input.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn hold_events_for_tests() -> Vec<(&'static str, u32)> {
    tally::counts()
}

/// A (part, field) pair as a key. Its own type and not the tuple `(&str, &str)`, whose hash `numbers.rs` takes of a
/// part's name and text: a second map keyed by that tuple here made the compiler call that hash out of line there, and
/// the bench's read paid 6% for it (2026-11-28; no table of it kept). The derive
/// hashes the two names one after the other, as the tuple does.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Pair<'e>(&'e str, &'e str);

/// A list searched by key: the first `SCANS` lookups scan it, and the next builds a map of it, which the lookups after
/// use, so a list searched a few times is scanned, as before the maps, with no map built, and one searched many times
/// costs its length once and its lookups. The one place that rule is written: every list
/// of a flatten whose map is built once its lookups have been counted is an `Index`, each with its own `SCANS`.
/// The crossover is measured for the flat's parts, origin parts and groups (`LOOKUPS`) and the origin fields
/// (`FIELD_LOOKUPS`); the lists added later (`gone_at`, `verb_at`, `origin_at`, `source_at`, `laid_at`, `InheritedAt`,
/// `stacked_at`, and those of the verbs) reuse `LOOKUPS` unmeasured. `SCANS` is a
/// const parameter and not a field: a list's threshold is in its type, and the scan's test is against a constant, as
/// when each list wrote the rule itself.
///
/// Every other search of a flatten by a key is outside this rule by a cap or a count it knows: a switch that knows its
/// count before its first lookup decides once by it
/// (`Seen` by `SEEN_AT`, `touched` by `TOUCHES`, a stack's views by `STACK_GROUPS`, an entry's clash notes by
/// `LOOKUPS`, their scans of what the entry wrote and of its pending overwrites the small side of that count); the
/// line of parents (`walked`) holds the entry's own id and the parents `Limits::from_depth` allows, one past it at the
/// fault; `Flat::taken` is a set, each mixin once, its mixins nest `Limits::mixin_depth` deep at most and its bound is
/// said in `Taken`'s doc; and a `Step` ladder's rungs are a map built once a read (`Rules`).
///
/// A list is searched by one of two lookups. `find` gives the first item of a key, in a list that does not change its
/// keys or its order between lookups, but by `note`, which says the item pushed at the end. `newest` gives the newest
/// item of a key that is live, in a list whose items are marked dead and replaced at the end, or pushed at the end by
/// `note_newest`. `start` begins the search of another list.
struct Index<K, const SCANS: usize> {
    looked: usize,
    built: bool,
    map: FastMap<K, usize>,
}

impl<K, const SCANS: usize> Default for Index<K, SCANS> {
    fn default() -> Self {
        Index { looked: 0, built: false, map: FastMap::default() }
    }
}

impl<K: Copy + Eq + Hash, const SCANS: usize> Index<K, SCANS> {
    /// Begins the search of another list: a map built before is cleared where it is built next.
    fn start(&mut self) {
        (self.looked, self.built) = (0, false);
    }

    /// The place of the first item whose `key_of` is `key`. The key is borrowed (`K: Borrow<Q>`), so a list keyed by
    /// names that live as long as the read is searched by a name that does not: a clash's part, a `String` of its note.
    fn find<T, Q>(&mut self, items: &[T], key: &Q, key_of: impl Fn(&T) -> K) -> Option<usize>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        if !self.built {
            if self.looked < SCANS {
                self.looked += 1;
                return items.iter().position(|item| Borrow::<Q>::borrow(&key_of(item)) == key);
            }
            self.built = true;
            self.map.clear();
            for (at, item) in items.iter().enumerate() {
                self.map.entry(key_of(item)).or_insert(at);
            }
        }
        self.map.get(key).copied()
    }

    /// The first item whose `key_of` is `key`, as `find` finds it.
    fn item<'i, T, Q>(&mut self, items: &'i [T], key: &Q, key_of: impl Fn(&T) -> K) -> Option<&'i T>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.find(items, key, key_of).and_then(|at| items.get(at))
    }

    /// The item at `at`, pushed at the end of the list, has `key`: kept in the map once there is one.
    fn note(&mut self, key: K, at: usize) {
        if self.built {
            self.map.entry(key).or_insert(at);
        }
    }

    /// The item at `at`, pushed live at the end of a list `newest` searches, has `key`: the newest of it in the map
    /// once there is one.
    fn note_newest(&mut self, key: K, at: usize) {
        if self.built {
            self.map.insert(key, at);
        }
    }

    /// The place of the newest item whose `key_of` is `key` and whose place `live` holds, in a list whose items are
    /// marked dead where they stand and not taken out while it is searched. Between lookups the list changes only so:
    /// the caller marks the item found dead, and pushes the item of `key` that replaces it at the end, at `next`, which
    /// the map holds from this lookup on (a scan finds it as the newest), and pushes live items told by `note_newest`.
    /// The map is built of the live items alone, the newest of each key.
    fn newest<T>(
        &mut self,
        items: &[T],
        key: K,
        next: usize,
        key_of: impl Fn(&T) -> K,
        live: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        if !self.built {
            if self.looked < SCANS {
                self.looked += 1;
                let newest = |&(at, item): &(usize, &T)| key_of(item) == key && live(at);
                return items.iter().enumerate().rev().find(newest).map(|(at, _)| at);
            }
            self.built = true;
            self.map.clear();
            for (at, item) in items.iter().enumerate() {
                if live(at) {
                    self.map.insert(key_of(item), at);
                }
            }
        }
        self.map.insert(key, next)
    }
}

/// The part numbers an entry has written, each for one written twice: scanned while the entry writes `SEEN_AT` or
/// fewer, in a set past that.
#[derive(Default)]
struct Seen {
    few: Vec<u32>,
    many: FastSet<u32>,
    in_set: bool,
}

impl Seen {
    /// Begins an entry that writes `count` of them.
    fn start(&mut self, count: usize) {
        self.few.clear();
        self.many.clear();
        self.in_set = count > SEEN_AT;
    }

    /// Notes `no`; false if it was noted before.
    fn insert(&mut self, no: u32) -> bool {
        if self.in_set {
            return self.many.insert(no);
        }
        let new = !self.few.contains(&no);
        if new {
            self.few.push(no);
        }
        new
    }
}

/// The read's part numbers (`Slot::no`, a name's number in `Names`), each marked with a value: a stamp for each number,
/// so a run begins by moving the stamp, not by clearing, and a lookup is one load, with no hash. What a run
/// asks of a part by its number (whether the run takes it out and which of the run's parts it is, here; whether the
/// flat holds it or a line drops it, by `NumberSet`, these marks as a set) costs one load where the scan it replaces
/// costs a compare a part of the list; a span asks one such question too, across its runs, whether a patch wrote the
/// part (`Holds::written`, whose mark is the hold's place, or `GONE` once the part was taken out). A run of one part
/// does not pay nothing for it, nor for the rest of `lay_parts`' setup (the marks, the chains, `take_out`'s sweep):
/// over the entries family at 10,000 (a taker whose mixin lays one part), the 38 shapes that lay by a mixin, a gap
/// fill, a drop or a pending overwrite read 3.0 to 7.5 points slower on `read` than the 10 own- and parent-written
/// shapes, each against the version whose per part scans these replaced; `at` grows to the largest
/// number a run marks.
#[derive(Default)]
struct Marks {
    stamp: u32,
    at: Vec<(u32, u32)>,
}

impl Marks {
    /// Begins a run: every number unmarked.
    fn start(&mut self) {
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            self.at.clear();
            self.stamp = 1;
        }
    }

    /// Marks `no` with `value`.
    fn set(&mut self, no: u32, value: u32) {
        let Ok(at) = usize::try_from(no) else { return };
        if at >= self.at.len() {
            self.at.resize(at.saturating_add(1), (0, 0));
        }
        if let Some(slot) = self.at.get_mut(at) {
            *slot = (self.stamp, value);
        }
    }

    /// The value `no` is marked with in this run.
    fn get(&self, no: u32) -> Option<u32> {
        let (stamp, value) = *usize::try_from(no).ok().and_then(|at| self.at.get(at))?;
        (stamp == self.stamp).then_some(value)
    }

    /// Whether `no` is marked in this run.
    fn has(&self, no: u32) -> bool {
        self.get(no).is_some()
    }
}

/// `Marks` used as a set, with no value: whether the flat holds a part, whether an entry or a mixin's own line drops
/// it.
#[derive(Default)]
struct NumberSet(Marks);

impl NumberSet {
    /// Begins a run: every number out.
    fn start(&mut self) {
        self.0.start();
    }

    /// Puts `no` in.
    fn insert(&mut self, no: u32) {
        self.0.set(no, 0);
    }

    /// Whether `no` is in, in this run.
    fn has(&self, no: u32) -> bool {
        self.0.has(no)
    }
}

/// A place in a run as a `Marks` value: a run longer than `u32` numbers cannot be, as its parts are a file's.
fn mark_of(at: usize) -> u32 {
    u32::try_from(at).unwrap_or(u32::MAX)
}

/// The read's stacking rules by their (part, field), the later of two for one field standing over the earlier (a later
/// rule stands, `stacking_of`): built once a read, so a stack finds each group's rule by one lookup, not by a scan of
/// every rule for every group. Each standing `Step` rule's rungs are a map of
/// rung to place on its ladder, built here too, so a stack finds a value's rung by one lookup, not by a scan of the
/// ladder a value. A read of no rules builds nothing and looks nothing up.
struct Rules<'e> {
    /// Each (part, field)'s standing rule, as its place in `ruled`.
    by: FastMap<Pair<'e>, usize>,
    ruled: Vec<Ruled<'e>>,
}

/// A standing rule and, for a `Step` rule, each rung's place on its ladder (empty for an `Add` rule).
struct Ruled<'e> {
    rule: &'e StackRule,
    rungs: FastMap<&'e str, usize>,
}

impl<'e> Rules<'e> {
    fn of(stacking: &'e Stacking) -> Self {
        let mut standing: FastMap<Pair<'e>, &'e StackRule> = FastMap::default();
        for rule in stacking.rules() {
            standing.insert(Pair(&rule.part, &rule.field), rule);
        }
        let (mut by, mut ruled) = (FastMap::default(), Vec::with_capacity(standing.len()));
        for (pair, rule) in standing {
            let mut rungs = FastMap::default();
            if let Rule::Step { ladder, .. } = &rule.rule {
                for (at, rung) in ladder.iter().enumerate() {
                    rungs.entry(rung.as_str()).or_insert(at);
                }
            }
            by.insert(pair, ruled.len());
            ruled.push(Ruled { rule, rungs });
        }
        Rules { by, ruled }
    }

    /// The rule for `part.field`, if any.
    fn rule(&self, part: &str, field: &str) -> Option<&Ruled<'e>> {
        if self.by.is_empty() {
            return None;
        }
        self.ruled.get(self.by.get(&Pair(part, field)).copied()?)
    }
}

/// One entry as its file wrote it (docs/SPEC.md, P-entry), read by `scan.rs`: its names borrow the file's text where
/// they hold no escape, and its parts and overwrites are the file's text.
#[derive(Debug, Default, Deserialize)]
#[serde(rename = "Entry", deny_unknown_fields)]
pub(crate) struct Entry<'a> {
    #[serde(borrow)]
    pub(crate) id: Cow<'a, str>,
    /// The parent's id, empty for none: never `Some("...")`.
    #[serde(default, borrow)]
    pub(crate) from: Cow<'a, str>,
    #[serde(default, rename = "abstract")]
    pub(crate) is_abstract: bool,
    #[serde(default, borrow, deserialize_with = "scan::names")]
    pub(crate) with: Vec<Cow<'a, str>>,
    #[serde(default, borrow, deserialize_with = "scan::parts")]
    pub(crate) parts: Vec<Written<'a>>,
    /// Each overwrite as its file wrote it, with its place there: checked outside its values when applied.
    #[serde(default, borrow, deserialize_with = "scan::parts")]
    pub(crate) overwrites: Vec<Written<'a>>,
    #[serde(default, borrow, deserialize_with = "scan::names")]
    pub(crate) drop: Vec<Cow<'a, str>>,
    #[serde(default)]
    pub(crate) uses: Vec<UseEntry>,
}

/// One `uses` verb and its effects (docs/SPEC.md, P-use-entry), each effect kept as its text and its start in the
/// file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UseEntry {
    pub(crate) verb: String,
    #[serde(rename = "do")]
    pub(crate) effects: Vec<Raw>,
}

/// A part or an overwrite as its file wrote it: its text and the line and column that text starts at in the file.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Written<'a> {
    pub(crate) text: &'a str,
    pub(crate) start: LineColumn,
}

/// A part's text: a span of its file, or text of its own (an overwrite's result). Its two variants are all it will
/// hold, so a match on it outside the crate may be exhaustive: it is not marked `non_exhaustive`.
#[derive(Clone, Debug)]
pub enum Text<'a> {
    Borrowed(&'a str),
    Owned(Arc<str>),
}

impl Text<'_> {
    /// The text, wherever it lives.
    pub fn as_str(&self) -> &str {
        match self {
            Text::Borrowed(text) => text,
            Text::Owned(text) => text,
        }
    }
}

/// A part's name: its text's first token read as RON reads it. A raw identifier `r#Weight` is `Weight`,
/// its name run over `lex::raw_name_char` after `r#` (ASCII letters, digits, `_`, `.`, `+` and `-`, and every character
/// `ident_like` holds) but an odd space, which RON 0.10.1 skips as whitespace, so `r#Cafe` with U+0301 is the whole
/// word as RON reads it; its `RawIdent` is refused when the part is decoded. A plain name begins with a
/// `lex::name_start` and runs over `lex::name_char`s: ASCII letters, digits and `_`, and every character `ident_like`
/// holds that is no odd space, so `Café` written with U+0301 is the whole word (the lexer refuses it as
/// `NonAsciiIdent`) and a name stops before U+00A0 or U+FEFF. No name begins with a numeral, ASCII or not (U+0663), so
/// `\u{663}x(sides: 6)` gives none, where the lexer reads a word there (the ruled divergence, H2b; see `name_start`). A
/// first token that is a bracket, a string of any form (`"`, `r"`, `r#"`, `b"`, `br"`, `br#"`), a char, a byte char or
/// a number gives no name. A part's text starts at its first token, or at an odd space before it (RON's whitespace,
/// refused at the part's decode): the name is read past the odd spaces and the whitespace and comments among and after
/// them (`past_odd_spaces`).
pub(crate) fn name_of(text: &str) -> Option<&str> {
    let text = text.get(past_odd_spaces(text, 0)?..)?;
    if let Some(raw) = text.strip_prefix("r#") {
        let end = raw.find(|c: char| !lex::raw_name_char(c)).unwrap_or(raw.len());
        return raw.get(..end).filter(|name| !name.is_empty());
    }
    if ["r\"", "b\"", "b'", "br\"", "br#"].iter().any(|form| text.starts_with(form)) {
        return None;
    }
    let end = text.find(|c: char| !lex::name_char(c)).unwrap_or(text.len());
    text.get(..end).filter(|name| !name.is_empty() && text.starts_with(lex::name_start))
}

/// `name_of`, for the library's tests and the differential alone.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn name_of_for_tests(text: &str) -> Option<&str> {
    name_of(text)
}

/// Below this many bytes of text in all, the files are split on this thread alone.
pub(crate) const FILES_WORTH_THREADS: usize = 1 << 16;

mod checks;
mod layer;
use layer::Layer;
#[cfg(feature = "testing")]
pub use layer::added_count_for_tests;

/// The mixins a flat has laid on, a set shared between the flats that took the same. A set is layers: each holds the
/// mixins it adds to the layer under it (none of
/// them in it), so a flat that takes a mixin's set takes its layers by `Arc`, and one that adds to it adds a layer of
/// its own. `take_all` unions two sets. None is the empty set, which holds no allocation.
///
/// The bound, said here once (as amended 2026-12-02: a taker's cost under the cap is
/// accepted as bounded): a union walks each mixin of the smaller set through the larger's layers, and a set holds a
/// layer for each mixin at most, so a union costs at most its smaller set's size times its larger's. A line makes one
/// union for each mixin it takes (`Limits::mixins`), and a second where that mixin has a parent. A mixin's set holds
/// `Limits::line_mixins` at most, for the check on its line holds it there; what a line takes of the mixin
/// (`as_mixin`) is that set and the mixin itself, one over. The line's own set is held to the cap by the same check
/// after each mixin, but between the checks the union with a mixin's parent (`fill_gaps`) can make it twice the cap,
/// and that is the largest set any union walks through. The union with `as_mixin` after it can make it twice the cap
/// and one, only as its result, at the check that faults the line; nothing walks that set. No taker's cost rests on
/// what its sets share, and raising a cap raises the bound with it.
#[derive(Clone, Default)]
struct Taken(Option<Arc<Layer>>);

impl Taken {
    fn contains(&self, no: u32) -> bool {
        self.0.as_deref().is_some_and(|layer| layer.contains(no))
    }

    fn len(&self) -> usize {
        self.0.as_deref().map_or(0, |layer| layer.len())
    }

    /// Every mixin of `from` taken too. This set is kept as it is where `from`'s is this one or a layer under it, and
    /// becomes `from`'s set itself where this one holds none or is a layer under `from`'s. Otherwise the larger of the
    /// two is kept and a layer of the smaller's mixins it lacks is put over it: none where it lacks none (this set
    /// kept, or `from`'s taken as it is), and this set's own top layer extended in place where nothing else holds its
    /// `Arc`. The two arms that keep a set or take `from`'s whole are fast paths: without them `lacking_in` finds
    /// nothing lacking and the set comes out the same, at the cost of a walk `Taken`'s doc bounds.
    fn take_all(&mut self, from: &Taken) {
        let Some(theirs) = &from.0 else { return };
        let Some(mine) = &mut self.0 else {
            self.0 = Some(Arc::clone(theirs));
            return;
        };
        if mine.rests_on(theirs) {
            return;
        }
        if theirs.rests_on(mine) {
            *mine = Arc::clone(theirs);
            return;
        }
        if mine.len() >= theirs.len() {
            let lacking = theirs.lacking_in(mine);
            if lacking.is_empty() {
                return;
            }
            if let Some(layer) = Arc::get_mut(mine) {
                layer.add(lacking);
            } else {
                *mine = Arc::new(Layer::over(Some(Arc::clone(mine)), lacking));
            }
        } else {
            let lacking = mine.lacking_in(theirs);
            if lacking.is_empty() {
                *mine = Arc::clone(theirs);
            } else {
                *mine = Arc::new(Layer::over(Some(Arc::clone(theirs)), lacking));
            }
        }
    }

    /// This set and the mixin numbered `no`, over this set's layers.
    fn and(&self, no: u32) -> Taken {
        if self.contains(no) {
            return self.clone();
        }
        let mut added = FastSet::default();
        added.insert(no);
        Taken(Some(Arc::new(Layer::over(self.0.clone(), added))))
    }
}

/// An entry's line flattened, as text: what its children and takers start from.
#[derive(Clone, Default)]
pub(crate) struct Flat<'e> {
    pub(crate) parts: Vec<Slot<'e>>,
    /// Overwrites that found no part yet. Only an abstract entry ends with any: a taker of it as a
    /// mixin may have the part. A patch that reached the flat by several paths is held as `keep_ends` says.
    pending: Vec<Patch<'e>>,
    pub(crate) uses: Vec<Used<'e>>,
    /// Every mixin laid on in the line, by its id's number, each once, so that one an ancestor took is not laid on
    /// twice: a set, so a diamond of mixins (two of a level each taking both of the level before) holds its distinct
    /// mixins, where a list doubled a level. Shared by `Arc` in layers, so the
    /// takers of one wide nest hold its set between them (`Taken`).
    taken: Taken,
    /// What a taker of this entry as a mixin takes: `taken` and the entry itself, made at the first taker and shared
    /// by the rest. Not carried from a parent to its child: the child's is its own.
    as_mixin: std::sync::OnceLock<Taken>,
    /// The line's nesting: the most mixins one chain from it passes through, along `with` and `from`
    /// (`Limits::mixin_depth`), the larger of its parent's and one more than each mixin's.
    nesting: usize,
    /// The parts the entry's own `drop` names, by number: in a bare line, what its takers' gap fill leaves out.
    drops: Vec<u32>,
    pub(crate) origins: Trail<'e>,
}

impl Flat<'_> {
    /// What the line holds, as `Limits::line_parts` and `Limits::read_parts` count it: its parts, its verbs and its
    /// pending overwrites, the three lists a child or a taker copies.
    fn size(&self) -> usize {
        self.parts.len().saturating_add(self.uses.len()).saturating_add(self.pending.len())
    }
}

/// A `uses` verb of a line and the file of the entry that wrote it, as an index into the read's file list.
#[derive(Clone, Copy)]
pub(crate) struct Used<'e> {
    pub(crate) entry: &'e UseEntry,
    pub(crate) file: u32,
}

/// `Origins` while an entry is flattened: borrowed, so a child copies its parent's without a string
/// made; the owned `Origins` is made once, for a thing that reaches the catalogue. Kept only when `on`, for
/// `origins_of`, `origins_all` and `read_owned`: the hot read leaves every list empty.
#[derive(Clone, Default)]
pub(crate) struct Trail<'e> {
    on: bool,
    parts: Vec<At<'e>>,
    dropped: Vec<(&'e str, &'e str)>,
    uses: Vec<At<'e>>,
    fields: Vec<FieldAt<'e>>,
}

#[derive(Clone, Copy)]
struct At<'e> {
    name: &'e str,
    by: &'e str,
    file: &'e str,
    over: Option<&'e str>,
}

#[derive(Clone)]
struct FieldAt<'e> {
    part: &'e str,
    field: &'e str,
    by: &'e str,
    file: &'e str,
    over: Option<&'e str>,
    stacked: Vec<&'e str>,
}

/// Every `Word` one read has made, by the text it was made from: the same span of a file is the same
/// word, found by where it lies, with no hash of its text.
#[derive(Default)]
pub(crate) struct Words(FastMap<(usize, usize), Word>);

impl Words {
    /// Room for `n` words before the map grows: a read's ids, files and part names number about its entries.
    pub(crate) fn with_capacity(n: usize) -> Self {
        Words(FastMap::with_capacity_and_hasher(n, foldhash::fast::FixedState::default()))
    }

    fn of(&mut self, text: &str) -> Word {
        self.0.entry((text.as_ptr().addr(), text.len())).or_insert_with(|| Word::from(text)).clone()
    }
}

impl Trail<'_> {
    /// The origins a prefab keeps, each field's value read from `parts`, the line's final texts.
    pub(crate) fn owned(&self, words: &mut Words, parts: &[Slot]) -> Origins {
        // Each part walked once, its first slot of that name, not once a field.
        let mut walked: FastMap<&str, Option<Values<'_>>> = FastMap::default();
        // Each name's first slot, found by an `Index` of the parts: a scan for the first few part
        // names the origin fields name, a map past that.
        let mut part_at: Index<&str, LOOKUPS> = Index::default();
        for f in &self.fields {
            walked.entry(f.part).or_insert_with(|| {
                let slot = part_at.item(parts, f.part, |slot| slot.name)?;
                Some(values(slot.text.as_str()))
            });
        }
        let value = |f: &FieldAt| {
            let walked = walked.get(f.part).and_then(Option::as_ref);
            // An origin's value is read only for a field an overwrite or a stack wrote, and that write refuses a part
            // that does not close and faults the entry (`tests/origins.rs`,
            // `an_overwrite_of_a_part_that_does_not_close_leaves_no_origins`), so `origins_of` is `None` for it. A part
            // nothing writes is unchecked text (README) and gives `Some` with no field origins, so no value is read
            // from it.
            walked.and_then(|values| values.read_text(f.field)).unwrap_or_default().to_string()
        };
        let mut at = |a: &At| Origin {
            name: words.of(a.name),
            by: words.of(a.by),
            file: words.of(a.file),
            over: a.over.map(|over| words.of(over)),
        };
        let parts = self.parts.iter().map(&mut at).collect();
        let uses = self.uses.iter().map(&mut at).collect();
        Origins {
            parts,
            dropped: self
                .dropped
                .iter()
                .map(|&(name, by)| Dropped { name: words.of(name), by: words.of(by) })
                .collect(),
            uses,
            fields: self
                .fields
                .iter()
                .map(|f| FieldOrigin {
                    part: words.of(f.part),
                    field: words.of(f.field),
                    value: value(f),
                    by: words.of(f.by),
                    file: words.of(f.file),
                    over: f.over.map(|over| words.of(over)),
                    stacked: f.stacked.iter().map(|m| words.of(m)).collect(),
                })
                .collect(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Slot<'e> {
    pub(crate) name: &'e str,
    /// The name's number in the read's `Names`, what the walk compares.
    no: u32,
    pub(crate) text: Text<'e>,
    /// The file of the entry that wrote the whole part, as an index into the read's file list.
    pub(crate) file: u32,
    /// Where the text stands: in `file`, or rewritten by an overwrite or a stack.
    pub(crate) at: Placed,
    /// It came by gap fill, from what a mixin inherited: laid on a taker only into a gap, and never stacked (R3).
    filled: bool,
}

#[derive(Clone)]
struct Patch<'e> {
    part: &'e str,
    /// The part's number in the read's `Names`.
    no: u32,
    /// Each field and its value: as written, or a stack's result held for a part still to come.
    fields: Vec<(&'e str, Text<'e>)>,
    by: &'e str,
    file: &'e str,
    /// `file`'s index in the read's file list.
    file_no: u32,
    /// Which overwrite this is: what tells one patch a flat holds twice, by two paths, from another with the same
    /// text.
    made: Made,
}

/// Which overwrite a `Patch` is: the entry that made it (by its number), the part it overwrites, and `nth`, `0` for
/// one of the entry's own `overwrites` (at most one a part) and `1` and up for the patches its stack held, one for
/// each run of a part's ruled fields (`stack`). Two patches of one `Made` are one patch a flat met twice.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Made {
    entry: u32,
    part: u32,
    nth: u32,
}

/// Leaves each patch `pending` holds at its first copy and its last two, the copies between dropped. A diamond of
/// mixins, two of a level each taking both of the level before, gives a taker
/// each pending patch of the level below by two paths, so a list that kept every copy doubled a level. What the copies
/// between decide is nothing a taker reads: a part's fields come in the order of their first writes, a patch's first
/// copy; a field's value is its last write's; and its origin stands in the order of the last writes, by the last write
/// and over the write before it, which is another patch's last copy or this patch's own copy before its last. So the
/// answers are those of the list with every copy, and a line holds each patch three times at most, in proportion to
/// its distinct mixins. `ends` is the scratch's, cleared here.
fn keep_ends<'e>(pending: &mut Vec<Patch<'e>>, ends: &mut FastMap<Made, (u32, u32)>) {
    if pending.len() < 4 {
        return;
    }
    ends.clear();
    for patch in pending.iter() {
        ends.entry(patch.made).or_insert((0, 0)).0 += 1;
    }
    if ends.values().all(|&(copies, _)| copies < 4) {
        return;
    }
    pending.retain(|patch| {
        let Some((copies, met)) = ends.get_mut(&patch.made) else { return true };
        *met += 1;
        *met == 1 || *met + 1 >= *copies
    });
}

thread_local! {
    static FLATTENS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many entries the last `read` on this thread flattened, mixins and abstract entries included.
/// Each entry is flattened once, however many entries take it as a parent or a mixin.
pub fn flatten_count() -> usize {
    FLATTENS.with(std::cell::Cell::get)
}

#[cfg(feature = "testing")]
thread_local! {
    static TAKEN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static PENDING: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The most patches one flat of the last read on this thread held in `pending`, for the library's tests alone: on a
/// diamond of mixins whose mixins hold pending overwrites, its top mixin's, in proportion to the distinct mixins
/// where a list of every copy doubled a level.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn pending_count_for_tests() -> usize {
    PENDING.with(std::cell::Cell::get)
}

/// The most mixins one flat of the last read on this thread held in `taken`, for the library's tests alone: on a
/// diamond of mixins, its taker's distinct mixins.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn taken_count_for_tests() -> usize {
    TAKEN.with(std::cell::Cell::get)
}

/// Every kept entry flattened, each once, a parent or mixin before the entries that use it, with
/// each entry's clashes. A mixin with a `from` that some entry takes is flattened once more without
/// its `from`, its bare line: what it gives itself (the template tree). The walk keeps its own stack, so a long line of
/// parents cannot run out of the thread's.
#[allow(clippy::type_complexity, reason = "one private call's result, named by its use")]
pub(crate) fn flatten_all<'e>(
    kept: &[(&'e str, &'e Entry<'e>)],
    names: &Names<'e>,
    links: &Links,
    stacking: &'e Stacking,
    (limits, schema): (Limits, &dyn crate::Schema),
    trail: bool,
    roots: Roots,
) -> (Vec<Result<Flat<'e>, FaultKind>>, Vec<Vec<Clash>>) {
    FLATTENS.with(|count| count.set(0));
    #[cfg(feature = "testing")]
    {
        TAKEN.with(|count| count.set(0));
        PENDING.with(|count| count.set(0));
    }
    #[cfg(feature = "testing")]
    layer::reset_added_count();
    #[cfg(feature = "testing")]
    crate::fields::reset_walk_count();
    #[cfg(feature = "testing")]
    tally::reset();
    let rules = &Rules::of(stacking);
    let mut checks = checks::Checks::new(schema);
    let mut clashes: Vec<Vec<Clash>> = kept.iter().map(|_| Vec::new()).collect();
    let mut memo: Vec<Option<Result<Flat<'e>, FaultKind>>> = kept.iter().map(|_| None).collect();
    let mut bare: Vec<Option<Result<Flat<'e>, FaultKind>>> = kept.iter().map(|_| None).collect();
    let mut taken_with_a_parent = vec![false; kept.len()];
    for link in (0..kept.len()).filter_map(|at| links.get(at)) {
        for &name in links.with(link) {
            if let Some(at) = names.kept(name)
                && let Some((_, mixin)) = kept.get(at)
                && mixin.is_abstract
                && !mixin.from.is_empty()
                && let Some(slot) = taken_with_a_parent.get_mut(at)
            {
                *slot = true;
            }
        }
    }
    let mut opened = vec![false; kept.len()];
    let mut stack: Vec<usize> = Vec::new();
    let mut scratch = Scratch::default();
    // The parts the read may still flatten, `None` once a line has carried it past its cap (`Limits::read_parts`).
    let left = &std::cell::Cell::new(Some(limits.read_parts));
    let roots = match roots {
        Roots::All => 0..kept.len(),
        Roots::One(Some(at)) => at..at.saturating_add(1).min(kept.len()),
        Roots::One(None) => 0..0,
    };
    for root in roots {
        stack.push(root);
        while let Some(&at) = stack.last() {
            let (Some(done), Some(open), Some(&(file, entry)), Some(link)) =
                (memo.get(at), opened.get(at), kept.get(at), links.get(at))
            else {
                stack.pop();
                continue;
            };
            if done.is_some() {
                stack.pop();
                continue;
            }
            if !*open {
                if let Some(open) = opened.get_mut(at) {
                    *open = true;
                }
                let held = stack.len();
                for dep in link.from.into_iter().chain(links.with(link).iter().copied()) {
                    if let Some(dep) = names.kept(dep)
                        && memo.get(dep).is_some_and(Option::is_none)
                        && opened.get(dep) == Some(&false)
                    {
                        stack.push(dep);
                    }
                }
                if stack.len() > held {
                    continue;
                }
            }
            let memos = Memos { whole: &memo, bare: &bare };
            let walk = Walk { kept, names, links, memos, rules, limits, left, trail };
            let mut found = Vec::new();
            // A name the schema refuses in the entry's own text (`checks`) is its error where the line flattens, so an
            // error the flatten finds is told as it always was, and what inherits the entry carries the refusal.
            let mut flat = flatten(walk, file, entry, link, &mut found, true, &mut scratch);
            if flat.is_ok()
                && let Some(kind) =
                    checks.unknown_name(&entry.id, entry, links.parts(link), links.overwrites(link))
            {
                flat = Err(kind);
            }
            #[cfg(feature = "testing")]
            tally::flattened(flat.is_err());
            #[cfg(feature = "testing")]
            if let Ok(flat) = &flat {
                TAKEN.with(|count| count.set(count.get().max(flat.taken.len())));
                PENDING.with(|count| count.set(count.get().max(flat.pending.len())));
            }
            if flat.is_ok()
                && let Some(slot) = clashes.get_mut(at)
            {
                *slot = found;
            }
            // The bare line's clashes are the whole line's own again, so they are left out.
            let own = (flat.is_ok() && taken_with_a_parent.get(at) == Some(&true))
                .then(|| flatten(walk, file, entry, link, &mut Vec::new(), false, &mut scratch));
            #[cfg(feature = "testing")]
            if let Some(own) = &own {
                tally::flattened(own.is_err());
            }
            if let Some(slot) = memo.get_mut(at) {
                *slot = Some(flat);
            }
            if let (Some(own), Some(slot)) = (own, bare.get_mut(at)) {
                *slot = Some(own);
            }
            stack.pop();
        }
    }
    let flats = memo.into_iter().map(|flat| flat.unwrap_or_else(|| Err(FaultKind::Unreached))).collect();
    (flats, clashes)
}

/// The lists one entry's flatten checks itself against, made once a read and cleared for each entry, so no entry's
/// flatten allocates them (memory remedy 8).
#[derive(Default)]
pub(crate) struct Scratch<'e> {
    /// The ids along the entry's line of parents, for a loop.
    walked: Vec<u32>,
    /// The parts, verbs and overwrites the entry writes, each for one written twice. The parts and overwrites are
    /// scanned for an entry of a few and a set past that (`Seen`).
    parts: Seen,
    verbs: Vec<&'e str>,
    overwrites: Seen,
    /// Each (part, field) the entry's overwrites set, for its clashes' `then`: a list, and the set of it
    /// (`overwritten_set`) an entry of more than `LOOKUPS` clashes builds once, since each clash asks for one.
    overwritten: Vec<Pair<'e>>,
    overwritten_set: FastSet<Pair<'e>>,
    /// The names of the entry's own parts, a set an entry of more than `LOOKUPS` clashes builds, and the place of each
    /// name's first slot in the flat, an `Index` of the flat's parts by name: both for its clashes' `then`.
    own_parts: FastSet<&'e str>,
    clash_part_at: Index<&'e str, LOOKUPS>,
    /// What a run of parts laid, verbs laid or patches shares.
    runs: Runs<'e>,
    /// How many copies of each patch a pending list holds and how many it has met (`keep_ends`).
    ends: FastMap<Made, (u32, u32)>,
}

/// Every finished flat, and every finished bare line, by the entry's place in `kept`.
#[derive(Clone, Copy)]
struct Memos<'m, 'e> {
    whole: &'m [Option<Result<Flat<'e>, FaultKind>>],
    bare: &'m [Option<Result<Flat<'e>, FaultKind>>],
}

/// Which entries the walk starts from: every kept one, or the one an `origins_of` asks for (`None` when no file keeps
/// it), whose parents and mixins the walk reaches from it.
#[derive(Clone, Copy)]
pub(crate) enum Roots {
    All,
    One(Option<usize>),
}

/// What every entry's flatten reads: the kept entries, their names and links as numbers, the finished flats, the
/// stacking rules by their (part, field) and the read's caps.
#[derive(Clone, Copy)]
struct Walk<'m, 'e> {
    kept: &'m [(&'e str, &'e Entry<'e>)],
    names: &'m Names<'e>,
    links: &'m Links,
    memos: Memos<'m, 'e>,
    rules: &'m Rules<'e>,
    limits: Limits,
    /// The parts the read may still flatten (`Limits::read_parts`): each finished line takes its size from it, and
    /// it is `None` from the line that carried the read past its cap on.
    left: &'m std::cell::Cell<Option<usize>>,
    /// Whether full origins are kept (`Trail::on`).
    trail: bool,
}

/// The finished flat of the entry numbered `no`, written `id`, which `flatten_all` reached first unless the two loop.
fn flat_of<'m, 'e>(
    no: u32,
    id: &str,
    names: &Names<'e>,
    memo: &'m [Option<Result<Flat<'e>, FaultKind>>],
) -> Result<&'m Flat<'e>, FaultKind> {
    match names.kept(no).and_then(|at| memo.get(at)) {
        Some(Some(Ok(flat))) => Ok(flat),
        Some(Some(Err(kind))) => Err(kind.clone()),
        _ => Err(FaultKind::MixinsLoop { at: id.into() }),
    }
}

/// `entry` with everything its line gives it, from its parent's and mixins' flats.
/// With `whole` false, the entry's bare line: its own mixins, parts and overwrites, its `from` left out but for the
/// mixins its `from` chain took, which it does not lay again.
fn flatten<'e>(
    walk: Walk<'_, 'e>,
    file: &'e str,
    entry: &'e Entry<'e>,
    link: &Link,
    clashes: &mut Vec<Clash>,
    whole: bool,
    scratch: &mut Scratch<'e>,
) -> Result<Flat<'e>, FaultKind> {
    let Walk { kept, names, links, memos, rules, limits, left, trail } = walk;
    let memo = memos.whole;
    FLATTENS.with(|count| count.set(count.get().saturating_add(1)));
    // The caps on what is flattened. A read past its cap flattens no more, and a line is held to its own
    // cap and to what the read has left wherever it grows by a line already made: before a parent's is copied, as
    // each mixin is laid on, and when it is done.
    let past_read = || {
        left.set(None);
        FaultKind::ReadParts { entry: (&*entry.id).into(), limit: limits.read_parts }
    };
    let Some(parts_left) = left.get() else {
        return Err(past_read());
    };
    let within = |line: &Flat<'_>| {
        let size = line.size();
        if size > limits.line_parts {
            return Err(FaultKind::LineParts { entry: (&*entry.id).into(), limit: limits.line_parts });
        }
        if size > parts_left {
            return Err(past_read());
        }
        Ok(size)
    };
    if entry.with.len() > limits.mixins {
        return Err(FaultKind::Mixins {
            entry: (&*entry.id).into(),
            count: entry.with.len(),
            limit: limits.mixins,
        });
    }
    // The line of parents is checked whole first, so a missing or looping parent reads the same from every entry.
    let walked = &mut scratch.walked;
    walked.clear();
    walked.push(link.id);
    let (mut at, mut at_link) = (entry, link);
    while let Some(parent_no) = at_link.from {
        let parent = &*at.from;
        let Some((found, found_link)) =
            names.kept(parent_no).and_then(|i| Some((kept.get(i)?, links.get(i)?)))
        else {
            return Err(FaultKind::NoParent { parent: parent.into() });
        };
        if walked.contains(&parent_no) {
            return Err(FaultKind::ParentsLoop { at: parent.into() });
        }
        walked.push(parent_no);
        // Parents are walked one past the limit at most, so a hostile chain costs a bounded walk.
        if walked.len() > limits.from_depth.saturating_add(1) {
            return Err(FaultKind::FromDepth { entry: (&*entry.id).into(), limit: limits.from_depth });
        }
        (at, at_link) = (found.1, found_link);
    }
    let id = &*entry.id;
    let first_clash = clashes.len();
    #[cfg(feature = "testing")]
    let mut mixins_flushed = false;
    let mut flat = match (link.from, whole) {
        (None, _) => Flat::default(),
        (Some(from), true) => {
            let line = flat_of(from, &entry.from, names, memo)?;
            within(line)?;
            let mut line = line.clone();
            line.as_mixin = std::sync::OnceLock::new();
            line
        }
        (Some(from), false) => {
            let line = flat_of(from, &entry.from, names, memo)?;
            Flat { taken: line.taken.clone(), nesting: line.nesting, ..Flat::default() }
        }
    };
    flat.origins.on = trail;

    if !entry.with.is_empty() {
        let base = flat.parts.clone();
        // Who wrote each field and part of the inherited line: what a stack stands over. The fields newest first, so
        // the first of a (part, field) is its last overwrite.
        let base_fields: Vec<(&str, &str, &str)> =
            flat.origins.fields.iter().rev().map(|f| (f.part, f.field, f.by)).collect();
        let base_parts: Vec<(&str, &str)> = flat.origins.parts.iter().map(|o| (o.name, o.by)).collect();
        let inherited_by = Inherited { fields: &base_fields, parts: &base_parts };
        let mut touches: Vec<Touch> = Vec::new();
        // The mixins the line above took (its parent's), each laid on there and not again; the ones this entry's
        // mixins bring are added to `flat.taken` as they are laid, and a mixin named twice in `with` is laid twice.
        #[cfg(feature = "testing")]
        tally::begin(tally::Span::Mixins, whole);
        scratch.runs.batch.holds.start();
        let taken_above = match link.from {
            Some(from) => Some(flat_of(from, &entry.from, names, memo)?),
            None => None,
        };
        for (name, &no) in entry.with.iter().zip(links.with(link)) {
            let Some((&(_, mixin), mixin_link)) =
                names.kept(no).and_then(|i| Some((kept.get(i)?, links.get(i)?)))
            else {
                return Err(FaultKind::NoMixin { entry: id.into(), mixin: (&**name).into() });
            };
            if !mixin.is_abstract {
                return Err(FaultKind::MixinNotAbstract { entry: id.into(), mixin: (&**name).into() });
            }
            if taken_above.is_some_and(|above| above.taken.contains(no)) {
                continue;
            }
            // What the mixin inherited fills gaps; what it gives itself is laid on, and alone stacks and clashes.
            // A broken mixin is read first, so its taker states the mixin's own fault. The entry's nesting is found
            // here, from the mixin's, so the cap costs no walk of its own.
            let whole_line = flat_of(no, name, names, memo)?;
            let nesting = whole_line.nesting.saturating_add(1);
            if nesting > limits.mixin_depth {
                return Err(FaultKind::MixinDepth { entry: id.into(), limit: limits.mixin_depth });
            }
            flat.nesting = flat.nesting.max(nesting);
            let own = match mixin_link.from {
                None => whole_line,
                Some(mixin_from) => {
                    let bare = flat_of(no, name, names, memos.bare)?;
                    fill_gaps(
                        &mut flat,
                        flat_of(mixin_from, &mixin.from, names, memo)?,
                        &bare.drops,
                        &mut scratch.runs,
                    )?;
                    bare
                }
            };
            touched(&mut touches, name, own);
            lay_on(&mut flat, own, Writer { by: name, whole }, &mut scratch.runs)?;
            flat.taken.take_all(own.as_mixin.get_or_init(|| own.taken.and(no)));
            if flat.taken.len() > limits.line_mixins {
                return Err(FaultKind::LineMixins { entry: id.into(), limit: limits.line_mixins });
            }
            within(&flat)?;
        }
        // The patches the mixins' runs held are written before the stack reads the parts.
        scratch.runs.batch.holds.flush(&mut flat.parts)?;
        keep_ends(&mut flat.pending, &mut scratch.ends);
        let replaced = || {
            let own = links.parts(link).iter().copied().flatten().chain(links.drop(link).iter().copied());
            own.collect::<FastSet<u32>>()
        };
        stack(&mut flat, (&base, inherited_by), &touches, rules, (id, file, link), clashes, replaced)?;
        #[cfg(feature = "testing")]
        {
            mixins_flushed = true;
        }
    }

    // The drops, taken out of the flat in one sweep a list: each part dropped is marked by its number, and
    // a drop of what the line does not hold (or holds no more, dropped once already) is the fault, the first in the
    // entry's order, as when each drop swept the flat for itself.
    if !entry.drop.is_empty() {
        let runs = &mut scratch.runs;
        let (present, dropping) = (&mut runs.present, &mut runs.dropped);
        present.start();
        for slot in &flat.parts {
            present.insert(slot.no);
        }
        dropping.start();
        for (name, &no) in entry.drop.iter().zip(links.drop(link)) {
            // A bare line lacks what its `from` gives, so its drop is held for its takers' gap fill.
            if (dropping.has(no) || !present.has(no)) && whole {
                return Err(FaultKind::DropsUninherited { entry: id.into(), part: (&**name).into() });
            }
            dropping.insert(no);
            flat.drops.push(no);
            if flat.origins.on {
                flat.origins.dropped.push((&**name, id));
            }
        }
        flat.parts.retain(|slot| !dropping.has(slot.no));
        if flat.origins.on {
            let Runs { run, gone_at, .. } = runs;
            run.clear();
            run.extend(entry.drop.iter().zip(links.drop(link)).map(|(name, &no)| (&**name, no)));
            gone_at.start();
            let mut gone = |name: &str| gone_at.find(run, name, |&(key, _)| key).is_some();
            flat.origins.parts.retain(|o| !gone(o.name));
            flat.origins.fields.retain(|f| !gone(f.part));
        }
    }

    // The parts, every part they replace taken out of the flat in one sweep a list (`take_out`), not by a scan of the
    // flat a part. A part with no name and a part written twice are refused in the entry's order, as
    // is a part that erases an overwrite still pending for it.
    let written = &mut scratch.parts;
    written.start(entry.parts.len());
    let run = &mut scratch.runs.run;
    run.clear();
    let mut fault = None;
    for (part, &no) in entry.parts.iter().zip(links.parts(link)) {
        let text = part.text;
        let (Some(name), Some(no)) = (name_of(text), no) else {
            fault = Some(FaultKind::PartNoName { entry: id.into(), text: text.to_string() });
            break;
        };
        if !written.insert(no) {
            fault = Some(FaultKind::PartTwice { entry: id.into(), part: name.into() });
            break;
        }
        run.push((name, no));
    }
    // The run is the parts before the first with no name or written twice, so a part among them that erases a pending
    // overwrite is refused before it. What `take_out` tells `holds` of each part is inert here (`Holds`' doc says why):
    // `Holds::taken_out` reads what `holds` holds for the part and clears it, and finds, with mixins, this flatten's
    // own span, flushed above, each hold writing its fields and holding none after; with none, the previous flatten's
    // span, left over, or on a read's first flatten the default `Scratch::default()` made. Either way nothing but
    // `Holds::taken_out` touches `holds` before `holds.start()` begins the overwrites' span below, forgetting what it
    // marked.
    let TakenOut { over, erases } = take_out(&mut flat, Writer { by: id, whole }, &mut scratch.runs);
    if let Some(fault) = erases.map(|(_, erases)| erases).or(fault) {
        return Err(fault);
    }
    for (part, (index, &(name, no))) in entry.parts.iter().zip(scratch.runs.run.iter().enumerate()) {
        if flat.origins.on {
            flat.origins.parts.push(At { name, by: id, file, over: over.get(index).copied().flatten() });
        }
        let at = Placed::File(part.start);
        let text = Text::Borrowed(part.text);
        flat.parts.push(Slot { name, no, text, file: link.file, at, filled: false });
    }

    // The verbs, each found by an `Index` of those written: a verb written twice is refused first, and
    // every verb the entry writes is taken out of the flat in one sweep before each is laid in the entry's order.
    if !entry.uses.is_empty() {
        let written = &mut scratch.verbs;
        written.clear();
        let Runs { verb_at, origin_at, .. } = &mut scratch.runs;
        verb_at.start();
        for used in &entry.uses {
            let verb = used.verb.as_str();
            if verb_at.find(written, verb, |verb| *verb).is_some() {
                return Err(FaultKind::VerbTwice { entry: id.into(), verb: verb.into() });
            }
            verb_at.note(verb, written.len());
            written.push(verb);
        }
        let mine = |verb: &str| verb_at.find(written, verb, |verb| *verb).is_some();
        let over = verbs_out(&mut flat, written.iter().copied(), mine, origin_at);
        for (index, used) in entry.uses.iter().enumerate() {
            if flat.origins.on {
                let over = over.get(index).copied().flatten();
                flat.origins.uses.push(At { name: used.verb.as_str(), by: id, file, over });
            }
            flat.uses.push(Used { entry: used, file: link.file });
        }
    }

    let written = &mut scratch.overwrites;
    written.start(entry.overwrites.len());
    let overwritten = &mut scratch.overwritten;
    overwritten.clear();
    let batch = &mut scratch.runs.batch;
    batch.start();
    #[cfg(feature = "testing")]
    tally::begin(tally::Span::Own, whole);
    batch.holds.start();
    for (overwrite, &no) in entry.overwrites.iter().zip(links.overwrites(link)) {
        // Its text outside its values is lexed first, so a departure there is refused by name, placed in its file.
        check_overwrite(overwrite, file)
            .map_err(|error| FaultKind::OverwriteRefused { entry: id.into(), error: Box::new(error) })?;
        let text = overwrite.text;
        let (Some(name), Some(no)) = (name_of(text), no) else {
            return Err(FaultKind::OverwriteNoName { entry: id.into(), text: text.to_string() });
        };
        if !written.insert(no) {
            return Err(FaultKind::OverwriteTwice { entry: id.into(), part: name.into() });
        }
        let fields = named_fields(text).map_err(|error| FaultKind::OverwriteUnnamed {
            entry: id.into(),
            part: name.into(),
            error,
        })?;
        overwritten.extend(fields.iter().map(|&(field, _)| Pair(name, field)));
        let fields = fields.into_iter().map(|(field, value)| (field, Text::Borrowed(value))).collect();
        let made = Made { entry: link.id, part: no, nth: 0 };
        patch(&mut flat, Patch { part: name, no, fields, by: id, file, file_no: link.file, made }, batch)?;
    }
    batch.finish(&mut flat);
    batch.holds.flush(&mut flat.parts)?;
    #[cfg(feature = "testing")]
    if mixins_flushed {
        tally::two_spans_flushed();
    }

    // What the entry's own lines made of each field its mixins clashed on (R5): `note_clashes`, with the entry's
    // lookups passed in, chosen once by its count of clashes. An entry of more than `LOOKUPS` asks sets of its own
    // parts' names and of the fields its overwrites set, walks each part the notes ask about once for all of them
    // (`views`), and finds its last pending overwrite of a (part, field) in a map built at the first note that asks:
    // one pass each, so a clash over a part of many fields costs its walk once, not once a clash. An
    // entry of exactly `LOOKUPS` clashes or fewer builds none of them: it scans what it wrote and its pending
    // overwrites, and walks the part once for each note. Either finds the flat's
    // part by the one `Index`, which builds its map at the note after the `LOOKUPS`th that looks for a part.
    if clashes.len() > first_clash {
        let notes = clashes.get_mut(first_clash..).unwrap_or_default();
        let part_at = &mut scratch.clash_part_at;
        part_at.start();
        if notes.len() > LOOKUPS {
            let (own_parts, overwritten_set) = (&mut scratch.own_parts, &mut scratch.overwritten_set);
            own_parts.clear();
            own_parts.extend(entry.parts.iter().filter_map(|written| name_of(written.text)));
            overwritten_set.clear();
            overwritten_set.extend(scratch.overwritten.iter().copied());
            let mut views: FastMap<usize, Values<'_>> = FastMap::default();
            let mut last_pending: Option<FastMap<Pair<'_>, &str>> = None;
            note_clashes(
                notes,
                &flat.parts,
                part_at,
                |pair| own_parts.contains(pair.0) || overwritten_set.contains(&pair),
                |at, text, field| views.entry(at).or_insert_with(|| values(text)).shown(field),
                |pair| {
                    let pending = last_pending.get_or_insert_with(|| {
                        let mut later: FastMap<Pair<'_>, &str> = FastMap::default();
                        for p in &flat.pending {
                            for (field, v) in &p.fields {
                                later.insert(Pair(p.part, field), v.as_str());
                            }
                        }
                        later
                    });
                    pending.get(&pair).map(|v| (*v).to_string())
                },
            );
        } else {
            note_clashes(
                notes,
                &flat.parts,
                part_at,
                |pair| {
                    entry.parts.iter().any(|written| name_of(written.text) == Some(pair.0))
                        || scratch.overwritten.contains(&pair)
                },
                |_, text, field| values(text).shown(field),
                |pair| {
                    flat.pending.iter().rev().filter(|p| p.part == pair.0).find_map(|p| {
                        p.fields
                            .iter()
                            .rev()
                            .find(|(field, _)| *field == pair.1)
                            .map(|(_, v)| v.as_str().to_string())
                    })
                },
            );
        }
    }

    if !entry.is_abstract
        && let Some(unmet) = flat.pending.first()
    {
        return Err(FaultKind::OverwriteUnmet { entry: unmet.by.into(), part: unmet.part.into() });
    }
    let size = within(&flat)?;
    left.set(Some(parts_left.saturating_sub(size)));
    Ok(flat)
}

/// Gives each of an entry's clashes (`notes`) its `then`: what the entry's own lines made of the field, for a clash
/// over a part the entry wrote whole or a field it overwrote (`own`). The part is the first of the note's name among
/// `parts`, the flat's, found through `part_at`: the note's name is the quoted one, compared as it is, so a name
/// `quote` changed finds no part. `walked` gives what the part at a place, of that text, shows of a field
/// (`Values::shown`), from a walk it may keep; `pending` gives the entry's last pending overwrite of the (part, field),
/// for a part still to come.
fn note_clashes<'t, 'e: 't>(
    notes: &mut [Clash],
    parts: &'t [Slot<'e>],
    part_at: &mut Index<&'e str, LOOKUPS>,
    own: impl Fn(Pair<'_>) -> bool,
    mut walked: impl FnMut(usize, &'t str, &str) -> (Option<String>, bool),
    mut pending: impl FnMut(Pair<'_>) -> Option<String>,
) {
    for clash in notes {
        let pair = Pair(clash.part.as_str(), clash.field.as_str());
        if !own(pair) {
            continue;
        }
        let at = part_at.find(parts, clash.part.as_str(), |slot| slot.name);
        let (value, unread) = match at.and_then(|at| Some((at, parts.get(at)?.text.as_str()))) {
            Some((at, text)) => walked(at, text, &clash.field),
            // The part is still to come: the entry's last pending overwrite of the field is its value.
            None => (pending(pair), false),
        };
        clash.then = Some(match value {
            Some(v) => quote(&v).into_owned(),
            None if unread => "its text does not read".to_string(),
            None => "its default".to_string(),
        });
    }
}

/// Who writes the parts a run takes out, and whether the line is whole: a whole part laid over an overwrite still
/// pending for it erases that overwrite, which is a fault (R4, widened at the builder check) in a whole line and not in
/// a bare one (`whole` false). A bare line meets no such fault: where it holds a part over a pending overwrite it
/// replaces the overwrite and drops it, and where its whole line left the overwrite out (the parent's line holding the
/// part, as in3/14 and in3/16 of one input, each reading `b: ["P(y: 1)"]`) it has none to drop.
#[derive(Clone, Copy)]
struct Writer<'a> {
    by: &'a str,
    whole: bool,
}

impl Writer<'_> {
    /// The fault of `name`, written by this writer, erasing `pending_by`'s overwrite of it.
    fn erases(&self, name: &str, pending_by: &str) -> FaultKind {
        FaultKind::ErasesOverwrite {
            entry: self.by.into(),
            part: name.into(),
            overwrite_by: pending_by.into(),
        }
    }
}

/// What `take_out` gives: each part's earlier writer, and the first part that erases a pending overwrite.
#[derive(Default)]
struct TakenOut<'e> {
    /// For each part of the run, in its order, the first origin part of its name, with the origins kept.
    over: Vec<Option<&'e str>>,
    /// The place in the run and the fault of the first part, in the run's order, that erases an overwrite still
    /// pending for it in a whole line (`Writer`).
    erases: Option<(usize, FaultKind)>,
}

/// Takes out of `flat`, in one sweep a list, every part the run lays whole (`runs.run`, each its name and number, in
/// the run's order; read, and left as it was), for `writer`'s parts to replace them: the flat's parts and
/// pending overwrites of those numbers, found by their marks, and with the origins kept their origin parts, dropped
/// names and origin fields, found through an `Index` of the run's names. The caller states the fault (`erases`) where
/// it lays that part, so a fault before it in its own order comes first. In a mixin's span each part taken out loses
/// what the span held for it (`Holds::taken_out`), which is inert for an entry's own parts (`Holds`' doc says why, and
/// `flatten`'s comment over this call what `holds` is then). Nothing is put in.
fn take_out<'e>(flat: &mut Flat<'e>, writer: Writer<'_>, runs: &mut Runs<'e>) -> TakenOut<'e> {
    let Runs { run, taking, origin_at, gone_at, batch, .. } = runs;
    let run: &[(&'e str, u32)] = run;
    if run.is_empty() {
        return TakenOut::default();
    }
    taking.start();
    for (at, &(_, no)) in run.iter().enumerate() {
        taking.set(no, mark_of(at));
        batch.holds.taken_out(no);
        #[cfg(feature = "testing")]
        tally::taken_out(no, batch.holds.dropped.take());
    }
    let mut erases = None;
    if writer.whole {
        // The first part of the run with a pending overwrite, and the first such overwrite of it.
        let mut first: Option<(u32, &str)> = None;
        for pending in &flat.pending {
            if let Some(at) = taking.get(pending.no)
                && first.is_none_or(|(before, _)| at < before)
            {
                first = Some((at, pending.by));
            }
        }
        erases = first.and_then(|(at, pending_by)| {
            let at = usize::try_from(at).ok()?;
            let &(name, _) = run.get(at)?;
            Some((at, writer.erases(name, pending_by)))
        });
    }
    let mut over = Vec::new();
    if flat.origins.on {
        origin_at.start();
        let parts = &flat.origins.parts;
        over.extend(run.iter().map(|&(name, _)| origin_at.item(parts, name, |o| o.name).map(|o| o.by)));
    }
    if !flat.pending.is_empty() {
        flat.pending.retain(|p| !taking.has(p.no));
    }
    flat.parts.retain(|slot| !taking.has(slot.no));
    if flat.origins.on {
        gone_at.start();
        let mut gone = |name: &str| gone_at.find(run, name, |&(key, _)| key).is_some();
        flat.origins.parts.retain(|o| !gone(o.name));
        flat.origins.dropped.retain(|d| !gone(d.0));
        flat.origins.fields.retain(|f| !gone(f.part));
    }
    TakenOut { over, erases }
}

/// Takes out of `flat`, in one sweep, every verb `gone` holds, for the run of verbs `verbs` (in their order, each one
/// `gone` holds) to replace them, as one verb was taken out at a time; gives each verb's earlier writer,
/// the first origin of its name found through `origin_at`, with the origins kept.
fn verbs_out<'e, 'v>(
    flat: &mut Flat<'e>,
    verbs: impl Iterator<Item = &'v str>,
    mut gone: impl FnMut(&str) -> bool,
    origin_at: &mut Index<&'e str, LOOKUPS>,
) -> Vec<Option<&'e str>> {
    let mut over = Vec::new();
    if flat.origins.on {
        origin_at.start();
        let uses = &flat.origins.uses;
        over.extend(verbs.map(|verb| origin_at.item(uses, verb, |o| o.name).map(|o| o.by)));
    }
    flat.uses.retain(|u| !gone(&u.entry.verb));
    if flat.origins.on {
        flat.origins.uses.retain(|o| !gone(o.name));
    }
    over
}

/// Items of a list put in a run's order: for each of the run's places, the list's items of it in the list's order,
/// each linked to the next, so a run takes each place's items in one pass of the list, not a scan of it a place.
#[derive(Default)]
struct Chains {
    head: Vec<usize>,
    tail: Vec<usize>,
    next: Vec<usize>,
}

/// No item: the end of a chain.
const NO_ITEM: usize = usize::MAX;

impl Chains {
    /// Begins a run of `places` places, none holding an item.
    fn start(&mut self, places: usize) {
        self.head.clear();
        self.head.resize(places, NO_ITEM);
        self.tail.clear();
        self.tail.resize(places, NO_ITEM);
        self.next.clear();
    }

    /// The list's item `item`, the items given in the list's order, is the place `place`'s.
    fn push(&mut self, place: usize, item: usize) {
        if self.next.len() <= item {
            self.next.resize(item.saturating_add(1), NO_ITEM);
        }
        let Some(tail) = self.tail.get_mut(place) else { return };
        let before = std::mem::replace(tail, item);
        let link = if before == NO_ITEM { self.head.get_mut(place) } else { self.next.get_mut(before) };
        if let Some(link) = link {
            *link = item;
        }
    }

    /// The items of `place`, in the list's order.
    fn items(&self, place: usize) -> impl Iterator<Item = usize> + '_ {
        let item = |at: Option<&usize>| at.copied().filter(|&item| item != NO_ITEM);
        std::iter::successors(item(self.head.get(place)), move |&at| item(self.next.get(at)))
    }
}

/// What the runs of one entry's flatten share (memory remedy 8): the patches' `Batch`, the marks by part number, the
/// lists of a run's names and the `Index`es that search them, and the lists a run of gap fills puts in its order.
#[derive(Default)]
struct Runs<'e> {
    batch: Batch<'e>,
    /// The parts the flat holds, and the parts an entry drops or a mixin's own line dropped (`Lay::Gaps`).
    present: NumberSet,
    dropped: NumberSet,
    /// The parts a run takes out and each part a run lays, each marked with its place among them.
    taking: Marks,
    laid: Marks,
    /// The names and numbers of the parts a run takes out or an entry drops, and an `Index` of those names.
    run: Vec<(&'e str, u32)>,
    gone_at: Index<&'e str, LOOKUPS>,
    /// The verbs an entry writes, a mixin lays or the flat holds, by name.
    verb_at: Index<&'e str, LOOKUPS>,
    /// The flat's origin parts or verbs by name, for the writer a part or verb laid replaces.
    origin_at: Index<&'e str, LOOKUPS>,
    /// The origin parts or verbs of the line a run lays from, by name.
    source_at: Index<&'e str, LOOKUPS>,
    /// The names of the parts a run lays, in its order, and an `Index` of them.
    laid_names: Vec<&'e str>,
    laid_at: Index<&'e str, LOOKUPS>,
    /// For each part of the line a run lays from, its place among the parts laid, none if it is not laid.
    lays: Vec<Option<usize>>,
    /// The overwrites the flat held pending for a part the run fills, and each part's of them and of the line's origin
    /// fields, in the run's order.
    waiting: Vec<Option<Patch<'e>>>,
    patches: Chains,
    fields: Chains,
}

/// How a run of `lay_parts` lays a line's parts.
#[derive(Clone, Copy)]
enum Lay<'a> {
    /// A mixin's own line (`lay_on`): a part it holds whole replaces the flat's of its name, written by the writer,
    /// and a part it holds by gap fill lands only into a gap.
    Mixin(Writer<'a>),
    /// What a mixin inherited (`fill_gaps`): each part lands only into a gap, and not if `drops`, the drops of the
    /// mixin's own line, name it; `keep_inherited_pending` says which of the inherited line's pending overwrites
    /// (`source.pending`) are kept.
    Gaps { drops: &'a [u32] },
}

/// Lays `source`'s parts on `flat` in their order, one run, as `lay` says: the parts a mixin's own line
/// holds whole are all taken out of the flat first (`take_out`), and a gap fill's `source.pending` is left to
/// `keep_inherited_pending`, which says which are kept. A part filled into a gap comes with its origins from `source`,
/// takes the overwrites `flat` holds pending for it (R3), in their order, and is no longer listed as dropped. A part is
/// found by its number (`Marks`, `NumberSet`), an origin by its name through an `Index`, and the pending overwrites and
/// `source`'s origin fields are put in the run's order in one pass each (`Chains`), so a run costs the flat's lists
/// once and its own parts, not the flat's lists a part. The patches of the whole run are one `Batch`, told of every
/// part and origin laid between them, where each gap filled was a batch of its own. The answers are a part's at a time:
/// the lists' orders, and each fault where that part's would be.
fn lay_parts<'e>(
    flat: &mut Flat<'e>,
    source: &Flat<'e>,
    lay: Lay<'_>,
    runs: &mut Runs<'e>,
) -> Result<(), FaultKind> {
    // The mode, decided once: what the run took out first, whether each part it lays lands only into a gap (`gaps`),
    // the parts it may not lay, and the pending overwrites it hands to `keep_inherited_pending`. A mixin's own line
    // hands none: `lay_on` patches its pending overwrites after the run.
    let (taken, gaps, drops, inherited): (TakenOut<'e>, bool, &[u32], &[Patch<'e>]) = match lay {
        Lay::Mixin(writer) => {
            runs.run.clear();
            runs.run.extend(source.parts.iter().filter(|slot| !slot.filled).map(|slot| (slot.name, slot.no)));
            (take_out(flat, writer, runs), false, &[], &[])
        }
        Lay::Gaps { drops } => (TakenOut::default(), true, drops, &source.pending),
    };
    let Runs {
        batch,
        present,
        dropped,
        laid,
        source_at,
        laid_names,
        laid_at,
        lays,
        waiting,
        patches,
        fields,
        ..
    } = runs;
    let any_fill = gaps || source.parts.iter().any(|slot| slot.filled);
    present.start();
    if any_fill {
        for slot in &flat.parts {
            present.insert(slot.no);
        }
    }
    dropped.start();
    for &no in drops {
        dropped.insert(no);
    }
    // Which of `source`'s parts the run lays, each marked with its place among them.
    laid.start();
    laid_names.clear();
    lays.clear();
    for slot in &source.parts {
        // A part filled into a gap lands only where the flat lacks it, and none that `drops` names (`dropped` is empty
        // on a mixin's run, whose `drops` is `&[]`).
        if !(gaps || slot.filled) || (!dropped.has(slot.no) && !present.has(slot.no)) {
            laid.set(slot.no, mark_of(laid_names.len()));
            lays.push(Some(laid_names.len()));
            laid_names.push(slot.name);
        } else {
            lays.push(None);
        }
    }
    // The overwrites held pending for a part the run fills, out of the flat's pending in one pass, each part's in
    // order.
    waiting.clear();
    patches.start(laid_names.len());
    if any_fill && flat.pending.iter().any(|p| laid.has(p.no)) {
        for pending in std::mem::take(&mut flat.pending) {
            match laid.get(pending.no).and_then(|place| usize::try_from(place).ok()) {
                Some(place) => {
                    patches.push(place, waiting.len());
                    waiting.push(Some(pending));
                }
                None => flat.pending.push(pending),
            }
        }
    }
    let trail = flat.origins.on;
    laid_at.start();
    source_at.start();
    fields.start(laid_names.len());
    // The origin fields are walked only when the run lays a part: a run that lays none, as a gap fill over a line that
    // has every part, costs none of them.
    if trail && !laid_names.is_empty() {
        for (item, f) in source.origins.fields.iter().enumerate() {
            if let Some(place) = laid_at.find(laid_names, f.part, |name| *name) {
                fields.push(place, item);
            }
        }
    }
    let patched = !waiting.is_empty();
    if patched {
        batch.start();
    }
    let mut whole_at = 0;
    for (slot, place) in source.parts.iter().zip(lays.iter()) {
        let Some(place) = *place else { continue };
        let filled = gaps || slot.filled;
        if !filled
            && let Some((at, erases)) = &taken.erases
            && *at == whole_at
        {
            return Err(erases.clone());
        }
        if trail {
            if let Some(origin) = source_at.item(&source.origins.parts, slot.name, |o| o.name) {
                let over = if filled { origin.over } else { taken.over.get(whole_at).copied().flatten() };
                if patched {
                    batch.pushed_origin(origin.name, flat.origins.parts.len());
                }
                flat.origins.parts.push(At { over, ..*origin });
            }
            for item in fields.items(place) {
                if let Some(f) = source.origins.fields.get(item) {
                    if patched {
                        batch.pushed_field(Pair(f.part, f.field), flat.origins.fields.len());
                    }
                    flat.origins.fields.push(f.clone());
                }
            }
        }
        if patched {
            batch.pushed_part(slot.no, flat.parts.len());
        }
        flat.parts.push(Slot { filled, ..slot.clone() });
        if filled {
            present.insert(slot.no);
            for item in patches.items(place) {
                if let Some(pending) = waiting.get_mut(item).and_then(Option::take) {
                    patch(flat, pending, batch)?;
                }
            }
        } else {
            whole_at += 1;
        }
    }
    if patched {
        batch.finish(flat);
    }
    if trail && any_fill && !flat.origins.dropped.is_empty() {
        flat.origins.dropped.retain(|d| laid_at.find(laid_names, d.0, |name| *name).is_none());
    }
    // On a gap run `present` marks every part the flat holds now, the gaps filled among them. On a mixin's run
    // `inherited` is empty, so this call reads no part of `present` (the lay condition above reads it there).
    keep_inherited_pending(flat, inherited, present);
    Ok(())
}

/// Keeps on `flat` each pending overwrite of `inherited` (a gap run's `source.pending`; a mixin's run has none) whose
/// part `present` does not mark, `present` being the parts `flat` holds once the run is laid (R3); the rest are left
/// out, `flat` holding their part from the parent's line or an earlier mixin. A part written whole over a kept
/// overwrite is a fault in a whole line, which `Writer`'s doc says, and is no case of this rule.
fn keep_inherited_pending<'e>(flat: &mut Flat<'e>, inherited: &[Patch<'e>], present: &NumberSet) {
    for pending in inherited {
        if !present.has(pending.no) {
            flat.pending.push(pending.clone());
        }
    }
}

/// Lays what a mixin inherited by `from` on `flat` where `flat` has a gap (R3): a part or verb `flat` lacks lands with
/// its writer as it was, and the overwrites held for that part land on it; `keep_inherited_pending` says which of the
/// pending overwrites it inherited are kept. A part the mixin's own `drop` names (`drops`) is left out. The parts and
/// the pending overwrites are one run (`lay_parts`); a verb `flat` has is found through an `Index` of its verbs.
fn fill_gaps<'e>(
    flat: &mut Flat<'e>,
    inherited: &Flat<'e>,
    drops: &[u32],
    runs: &mut Runs<'e>,
) -> Result<(), FaultKind> {
    lay_parts(flat, inherited, Lay::Gaps { drops }, runs)?;
    if !inherited.uses.is_empty() {
        let (have, from) = (&mut runs.verb_at, &mut runs.source_at);
        have.start();
        from.start();
        for used in &inherited.uses {
            let verb = used.entry.verb.as_str();
            if have.find(&flat.uses, verb, |have| have.entry.verb.as_str()).is_some() {
                continue;
            }
            if flat.origins.on
                && let Some(origin) = from.item(&inherited.origins.uses, verb, |o| o.name)
            {
                flat.origins.uses.push(*origin);
            }
            have.note(verb, flat.uses.len());
            flat.uses.push(*used);
        }
    }
    flat.taken.take_all(&inherited.taken);
    Ok(())
}

/// Lays a mixin's flat on `flat`, its parts and verbs written by `writer`: its parts and verbs replace whole, its
/// pending overwrites patch. A part it holds by gap fill (from what one of its own mixins inherited) lands only into a
/// gap. The parts are one run (`lay_parts`); the verbs are taken out of `flat` in one sweep (`verbs_out`), and each
/// verb's origin found through an `Index`.
fn lay_on<'e>(
    flat: &mut Flat<'e>,
    mixin: &Flat<'e>,
    writer: Writer<'_>,
    runs: &mut Runs<'e>,
) -> Result<(), FaultKind> {
    lay_parts(flat, mixin, Lay::Mixin(writer), runs)?;
    if !mixin.uses.is_empty() {
        let Runs { verb_at, origin_at, source_at, .. } = runs;
        verb_at.start();
        let verbs = mixin.uses.iter().map(|used| used.entry.verb.as_str());
        let mine = |verb: &str| verb_at.find(&mixin.uses, verb, |used| used.entry.verb.as_str()).is_some();
        let over = verbs_out(flat, verbs, mine, origin_at);
        source_at.start();
        for (index, used) in mixin.uses.iter().enumerate() {
            let verb = used.entry.verb.as_str();
            if flat.origins.on
                && let Some(origin) = source_at.item(&mixin.origins.uses, verb, |o| o.name)
            {
                flat.origins.uses.push(At { over: over.get(index).copied().flatten(), ..*origin });
            }
            flat.uses.push(*used);
        }
    }
    let batch = &mut runs.batch;
    batch.start();
    for pending in &mixin.pending {
        patch(flat, pending.clone(), batch)?;
    }
    batch.finish(flat);
    Ok(())
}

/// What a run of patches on one flat shares: where each part stands (`slot_at`), who wrote each part
/// (`writer_at`), and where each (part, field) stands among the origin fields (`earlier`), each an `Index` of its list.
/// `slot_at` and `writer_at` scan for the first `LOOKUPS` lookups of a run and `earlier` for the first `FIELD_LOOKUPS`,
/// and the lookup after builds the map, so a run of a patch or two costs the scans a patch cost before the maps, and a
/// run of many costs its list once. A run is the patches one loop applies to one flat (`start` to `finish`); the origin
/// fields a patch took out are left in place, marked in `gone`, until `finish`. Nothing in the run may remove a part or
/// an origin field but `patch` itself, nor add one but `patch` and a run of parts laid (`lay_parts`, whose gaps take
/// their waiting patches as each is filled): `patch` adds origin fields at the end and tells `earlier` of each as it
/// looks the field up (`Index::newest`), and `lay_parts` tells the batch of each part, origin part and origin field it
/// pushes (`pushed_part`, `pushed_origin`, `pushed_field`); `patch` neither adds a part (a patch with no part is held
/// in `pending`) nor changes who wrote one. The maps are the scratch's, cleared when built, so a run allocates nothing
/// once they have grown.
/// `holds` outlives the run: it spans the runs of one entry's mixins, or of its own overwrites (`Holds`).
#[derive(Default)]
struct Batch<'e> {
    /// The patches held for one walk of their part, over the runs of a span.
    holds: Holds<'e>,
    /// The first slot of each part, by number, in the flat's parts.
    slot_at: Index<u32, LOOKUPS>,
    /// The first origin of each part, by name, in the flat's origin parts: its writer.
    writer_at: Index<&'e str, LOOKUPS>,
    /// Each (part, field)'s origin field, as its place in the flat's list: the one no patch of the run has taken out
    /// (`gone`), the newest if two. A flat holds one origin field of a (part, field) at most: a part's fields are all
    /// taken out with the part (`take_out`, the drop loop), a part is laid in (`lay_parts`) only where the
    /// flat has none, a mixin's flat holds one each by the same rule, and `patch` and `stack` each take the earlier one
    /// out as they put the new one in. So a patch's field finds one earlier origin or none.
    earlier: Index<Pair<'e>, FIELD_LOOKUPS>,
    /// Whether the run has sized `gone` for the flat's origin fields.
    sized: bool,
    /// Per origin field of the flat, whether a patch of the run took it out.
    gone: Vec<bool>,
}

impl<'e> Batch<'e> {
    /// Begins a run on a flat: nothing is built until a patch needs it.
    fn start(&mut self) {
        self.slot_at.start();
        self.writer_at.start();
        self.earlier.start();
        self.sized = false;
        self.gone.clear();
    }

    /// A part pushed at the end of the flat's parts at `at` in the run, beside the patches (`lay_parts`): known to
    /// `slot_at` once it maps.
    fn pushed_part(&mut self, no: u32, at: usize) {
        self.slot_at.note(no, at);
    }

    /// An origin part pushed at `at` in the run: known to `writer_at` once it maps.
    fn pushed_origin(&mut self, name: &'e str, at: usize) {
        self.writer_at.note(name, at);
    }

    /// An origin field pushed live at `at` in the run: one more place in `gone` once it is sized, and the newest of its
    /// (part, field) to `earlier` once it maps.
    fn pushed_field(&mut self, key: Pair<'e>, at: usize) {
        if self.sized {
            self.gone.push(false);
        }
        self.earlier.note_newest(key, at);
    }

    /// Ends the run: the origin fields taken out are gone from the flat in one pass.
    fn finish(&mut self, flat: &mut Flat<'e>) {
        if self.gone.iter().any(|&taken_out| taken_out) {
            let mut marks = self.gone.iter();
            flat.origins.fields.retain(|_| !marks.next().copied().unwrap_or(false));
        }
    }
}

/// The patches of a span held for one walk of their part (pending overwrites of
/// one field each, carried by an entry's many mixins, over a part of many fields). A span is the runs of patches over
/// one entry's mixins (each mixin's pending overwrites and the gaps it fills), which `flatten` ends before the stack
/// reads the parts. The entry's own overwrites are no span that holds: it overwrites a part once at most (a fault
/// otherwise), so each of its patches is a part's first and written at once; `flatten` starts `holds` before them
/// (`start`), so nothing the mixins' span held is carried into them, and its `flush` after them has nothing to write. A
/// part the span patches with fields is written by its first such patch at once, so a text that cannot be written
/// faults at that patch as before, and the span's later patches of it are held and written by one walk when the span
/// ends (`flush`), and by nothing before: so a part is walked twice in a span, not once a patch. A patch of no fields
/// writes nothing and proves no text, so it neither starts a hold nor joins one. Every name a
/// patch writes is a `plain_name`, one the walk reads back as that name: an overwrite's names are the walk's own, and
/// an overwrite with a raw name is refused with its entry (`check_overwrite`), so no patch needs to be written at once
/// for a name that is not plain (the gate on `plain` and its arm were reached by
/// nothing, and are gone). The one walk writes the held patches as one write after another would: each name the text
/// has or is given is read back by the walk as that name, and a text a write of fields took was walked and is all
/// named, so no later write of it can fault. A part taken out whole in the span (`take_out`) loses what is held for it,
/// as one write after another loses it with the part; nothing else in a span takes a part out or reads a part's text.
/// The entry's own parts are taken out with no span, so `holds` has nothing to lose to them (`flatten`'s comment over
/// its `take_out` call says what `holds` is then).
#[derive(Default)]
struct Holds<'e> {
    /// What `taken_out` dropped last, for the tally of the tests to be told by `take_out`: none when it found no hold
    /// of the part, else whether the hold held a patch. `take_out` takes it after each call.
    #[cfg(feature = "testing")]
    dropped: Option<bool>,
    /// Each part number a patch of the span wrote: its place in `list`, or `GONE` once the part was taken out.
    written: Marks,
    list: Vec<Hold<'e>>,
}

/// `Holds::written`'s mark for a part taken out of the flat since a patch wrote it.
const GONE: u32 = u32::MAX;

impl<'e> Holds<'e> {
    /// Begins a span: nothing written, nothing held.
    fn start(&mut self) {
        self.written.start();
        self.list.clear();
    }

    /// The hold of part `no`: a patch of the span wrote it, and it was not taken out since.
    fn of(&mut self, no: u32) -> Option<&mut Hold<'e>> {
        #[cfg(feature = "testing")]
        if HOLDS_OFF.with(std::cell::Cell::get) {
            return None;
        }
        let at = self.written.get(no).filter(|&at| at != GONE)?;
        self.list.get_mut(usize::try_from(at).ok()?)
    }

    /// Part `no`, written by a patch of the span now: the span's later patches of it are held.
    fn note(&mut self, no: u32, by: &'e str, part: &'e str) {
        self.written.set(no, mark_of(self.list.len()));
        self.list.push(Hold { by, part, fields: Vec::new() });
    }

    /// Part `no` taken out of the flat whole: what is held for it goes with it.
    fn taken_out(&mut self, no: u32) {
        #[cfg(feature = "testing")]
        {
            self.dropped = self.of(no).map(|hold| !hold.fields.is_empty());
        }
        if let Some(hold) = self.of(no) {
            hold.fields.clear();
            self.written.set(no, GONE);
        }
    }

    /// Ends the span: each part's held fields written into its first slot by one walk of it.
    fn flush(&mut self, parts: &mut [Slot<'e>]) -> Result<(), FaultKind> {
        if self.list.iter().all(|hold| hold.fields.is_empty()) {
            return Ok(());
        }
        for slot in parts.iter_mut() {
            if let Some(hold) = self.of(slot.no) {
                hold.write(slot)?;
            }
        }
        Ok(())
    }
}

/// A part a span patched: the fields of its later patches held for one walk, with the first held patch's writer for a
/// fault.
struct Hold<'e> {
    by: &'e str,
    part: &'e str,
    fields: Vec<(&'e str, Text<'e>)>,
}

impl Hold<'_> {
    /// Writes the held fields into `slot` by one walk, in their order, and holds none after.
    fn write(&mut self, slot: &mut Slot<'_>) -> Result<(), FaultKind> {
        if self.fields.is_empty() {
            return Ok(());
        }
        write_patched(slot, &self.fields, (self.by, self.part))?;
        self.fields.clear();
        #[cfg(feature = "testing")]
        tally::hold_written(slot.no);
        Ok(())
    }
}

/// What a read meets of the spans and holds, counted where the read works them and for the library's tests alone.
/// The tally observes: it is told what the read decided and did, and decides
/// nothing itself, never from `Holds::of`, `Holds::written` or `Holds::list`. Told by `flatten_all` (`reset` and
/// `flattened`, where each flatten's last span ends and a fault is counted), `flatten` (`begin` of each span,
/// `two_spans_flushed`), `patch` (`patched`, after it decides, with its own `held`), `take_out` (`taken_out`, after
/// `Holds::taken_out`, with what that dropped) and `Hold::write` (`hold_written`, a hold's fields written). Its own
/// state is all it reads (the parts each span patched, what it held, what it dropped), so a read returns what it
/// returned and costs what it cost with the feature off, where none of this is compiled; the one thing it writes of a
/// read's is `Holds::dropped`, a record `Holds::taken_out` leaves for `take_out` to pass on. `hold_events_for_tests`
/// gives the count.
#[cfg(feature = "testing")]
mod tally {
    use super::{Patch, Text};
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};

    /// The most distinct parts a span has for its order to be compared with an earlier span's: a span of more is
    /// never compared and its order is not kept.
    const MOST_PARTS_COMPARED: usize = 6;

    /// The most spans' orders kept to compare the later spans with: once that many are kept a later span is still
    /// compared with them and its own order is dropped, so no span after them is ever compared with by a later one.
    const MOST_ORDERS_KEPT: usize = 64;

    /// The events, one list that makes `Event` and `NAMES` both, so no event lacks its name or its place in the count.
    macro_rules! events {
        ($($event:ident: $name:literal,)*) => {
            /// A kind of event, counted at the place of `NAMES` its number gives.
            #[derive(Clone, Copy)]
            pub(super) enum Event {
                $($event,)*
            }

            /// The name of each event, in the order of `Event`.
            const NAMES: [&str; [$($name),*].len()] = [$($name,)*];
        };
    }

    events! {
        FaultWithHeld: "fault_with_held",
        SpanOrderChanged: "span_order_changed",
        HeldAfterOtherFirst: "held_after_other_first",
        FirstWhileHeld: "first_while_held",
        StaleHoldPatched: "stale_hold_patched",
        TwoSpansFlushed: "two_spans_flushed",
        PatchedAfterHeldTakeOut: "patched_after_held_take_out",
        HeldInGapFill: "held_in_gap_fill",
        WriteFaultAfterEmpty: "write_fault_after_empty",
        HeldFourthOrLater: "held_fourth_or_later",
        HeldFromOtherFile: "held_from_other_file",
        WriteFaultAfterTakeOut: "write_fault_after_take_out",
        EmptyAfterHeld: "empty_after_held",
        HeldInBareLine: "held_in_bare_line",
        HeldWithVerb: "held_with_verb",
        TakenOutWithHeld: "taken_out_with_held",
        HeldOwnedValue: "held_owned_value",
    }

    /// Which span of a flatten begins: its mixins', or its own overwrites'.
    #[derive(Clone, Copy, PartialEq)]
    pub(super) enum Span {
        Mixins,
        Own,
    }

    /// The tally of one read, and what is carried between spans of it.
    #[derive(Default)]
    struct State {
        /// The count of each event, in the order of `NAMES`.
        counts: [u32; NAMES.len()],
        /// The order of the distinct parts each earlier span patched first, up to `MOST_ORDERS_KEPT` of them.
        orders: Vec<Vec<u32>>,
        /// Whether a span has begun in the flatten under way.
        live: bool,
        /// Whether the span now is the own overwrites' span.
        own: bool,
        /// Whether the span now is a whole line's.
        whole: bool,
        /// The parts a flatten that faulted left held, while no span has begun since.
        left: HashSet<u32>,
        /// The parts `left` held when the span now began, if it is the own overwrites' span (which cleared them).
        stale: HashSet<u32>,
        /// Of the span now: the file of each patch that wrote a part at once, in order, so a part taken out whole and
        /// patched again is there twice.
        firsts: Vec<u32>,
        /// Of the span now: where each part's latest patch that wrote it at once stands in `firsts`.
        place: HashMap<u32, usize>,
        /// Of the span now: the distinct parts in the order of their first patches.
        distinct: Vec<u32>,
        /// Of the span now: where each distinct part stands in `distinct`.
        rank: HashMap<u32, usize>,
        /// Of the span now: the parts that have a hold, written by a first patch and not taken out since.
        with_hold: HashSet<u32>,
        /// Of the span now: the parts that hold a patch, as no flush wrote and no take-out dropped.
        holding: HashSet<u32>,
        /// Of the span now: the parts taken out whole after a patch of them.
        out_after_patch: HashSet<u32>,
        /// Of the span now: the parts taken out whole while holding a patch, not patched since.
        out_after_held: HashSet<u32>,
        /// Of the span now: the parts whose patches so far were empty, and none taken out since.
        empty_first: HashSet<u32>,
        /// Of the span now: whether it told a patch of fields to a part, the own overwrites' span only.
        own_patched: bool,
        /// The events of a first write that has not come back: a write that faults never does, and that fault is the
        /// event (the write may be a tuple's or any part's).
        armed: Vec<Event>,
    }

    thread_local! {
        static TALLY: RefCell<State> = RefCell::new(State::default());
    }

    fn with(tell: impl FnOnce(&mut State)) {
        TALLY.with(|state| tell(&mut state.borrow_mut()));
    }

    impl State {
        fn met(&mut self, event: Event) {
            if let Some(count) = self.counts.get_mut(event as usize) {
                *count += 1;
            }
        }

        /// The span under way ended: its order of distinct parts, told once, is an event if it has two parts that an
        /// earlier span's order has the other way round.
        fn end_span(&mut self) {
            let order = std::mem::take(&mut self.distinct);
            if order.len() < 2 || order.len() > MOST_PARTS_COMPARED {
                return;
            }
            let reversed = |earlier: &[u32]| {
                earlier.iter().enumerate().any(|(i, x)| {
                    let place = |part: &u32| order.iter().position(|p| p == part);
                    earlier
                        .get(i + 1..)
                        .unwrap_or_default()
                        .iter()
                        .any(|y| matches!((place(x), place(y)), (Some(p), Some(q)) if p > q))
                })
            };
            if self.orders.iter().any(|earlier| reversed(earlier)) {
                self.met(Event::SpanOrderChanged);
            }
            if self.orders.len() < MOST_ORDERS_KEPT {
                self.orders.push(order);
            }
        }
    }

    /// Each event's name and count for the read.
    pub(super) fn counts() -> Vec<(&'static str, u32)> {
        TALLY.with(|state| NAMES.iter().copied().zip(state.borrow().counts).collect())
    }

    /// A read begins: nothing met.
    pub(super) fn reset() {
        with(|state| *state = State::default());
    }

    /// A span begins: the span before it ends, and what the flatten before it left held is taken. A mixins' span
    /// forgets that, as `Holds::start` does; the own overwrites' span begun by the next flatten after a fault takes it
    /// as `stale` (the faulted flatten left those parts held; this span cleared them).
    pub(super) fn begin(span: Span, whole: bool) {
        with(|state| {
            state.end_span();
            let left = std::mem::take(&mut state.left);
            state.stale = if span == Span::Own { left } else { HashSet::new() };
            state.live = true;
            state.own = span == Span::Own;
            state.whole = whole;
            state.firsts.clear();
            state.place.clear();
            state.rank.clear();
            state.with_hold.clear();
            state.holding.clear();
            state.out_after_patch.clear();
            state.out_after_held.clear();
            state.empty_first.clear();
            state.own_patched = false;
            state.armed.clear();
        });
    }

    /// A flatten returned: its last span ended, a write that faulted is an event, and a fault with a patch still held
    /// is one too: the parts held stay `left` for the flatten after it if none begins a span first.
    pub(super) fn flattened(faulted: bool) {
        with(|state| {
            if state.live {
                state.end_span();
            }
            if faulted {
                for event in std::mem::take(&mut state.armed) {
                    state.met(event);
                }
            }
            if faulted && state.live {
                state.left = state.holding.clone();
                if !state.left.is_empty() {
                    state.met(Event::FaultWithHeld);
                }
            }
            state.live = false;
            state.armed.clear();
        });
    }

    /// Part `no` was taken out whole, and `Holds::taken_out` dropped `dropped` for it: nothing, or its hold, with
    /// whether the hold held a patch. A take-out outside a span (an entry's own parts of a flatten with no mixins)
    /// drops what a span before it left, and is no event.
    pub(super) fn taken_out(no: u32, dropped: Option<bool>) {
        with(|state| {
            state.empty_first.remove(&no);
            let Some(held) = dropped else {
                return;
            };
            state.with_hold.remove(&no);
            state.holding.remove(&no);
            if !state.live {
                return;
            }
            state.out_after_patch.insert(no);
            if held {
                state.out_after_held.insert(no);
                state.met(Event::TakenOutWithHeld);
            }
        });
    }

    /// A patch of a part the flat has was decided: `held` says `patch` held it for the flush (a hold of the part took
    /// it) and not that it wrote the part at once; `filled` that the part was filled into a gap and `verb` that the
    /// flat has a verb. Told before the write, which may fault.
    pub(super) fn patched(patch: &Patch<'_>, held: bool, filled: bool, verb: bool) {
        let no = patch.no;
        with(|state| {
            if patch.fields.is_empty() {
                if state.holding.contains(&no) {
                    state.met(Event::EmptyAfterHeld);
                } else if !state.with_hold.contains(&no) {
                    state.empty_first.insert(no);
                }
                return;
            }
            state.own_patched |= state.own;
            if state.stale.remove(&no) {
                state.met(Event::StaleHoldPatched);
            }
            if state.out_after_held.remove(&no) {
                state.met(Event::PatchedAfterHeldTakeOut);
            }
            if held {
                let place = state.place.get(&no).copied();
                let first = place.and_then(|at| state.firsts.get(at).copied());
                let checks = [
                    (place.is_some_and(|at| at + 1 < state.firsts.len()), Event::HeldAfterOtherFirst),
                    (state.rank.get(&no).is_some_and(|&at| at >= 3), Event::HeldFourthOrLater),
                    (first.is_some_and(|file| file != patch.file_no), Event::HeldFromOtherFile),
                    (filled, Event::HeldInGapFill),
                    (verb, Event::HeldWithVerb),
                    (!state.whole, Event::HeldInBareLine),
                    (
                        patch.fields.iter().any(|(_, value)| matches!(value, Text::Owned(_))),
                        Event::HeldOwnedValue,
                    ),
                ];
                for (met, event) in checks {
                    if met {
                        state.met(event);
                    }
                }
                state.holding.insert(no);
            } else {
                if !state.holding.is_empty() {
                    state.met(Event::FirstWhileHeld);
                }
                if state.out_after_patch.contains(&no) {
                    state.armed.push(Event::WriteFaultAfterTakeOut);
                }
                if state.empty_first.contains(&no) {
                    state.armed.push(Event::WriteFaultAfterEmpty);
                }
                state.place.insert(no, state.firsts.len());
                state.firsts.push(patch.file_no);
                if !state.rank.contains_key(&no) {
                    state.rank.insert(no, state.distinct.len());
                    state.distinct.push(no);
                }
                state.with_hold.insert(no);
            }
            state.empty_first.remove(&no);
        });
    }

    /// The own overwrites' span of an entry that flushed a mixins' span too was flushed: an event when that span told
    /// a patch of fields to a part.
    pub(super) fn two_spans_flushed() {
        with(|state| {
            if state.own_patched {
                state.met(Event::TwoSpansFlushed);
            }
        });
    }

    /// The fields held for part `no` were written by `Hold::write`: it holds none.
    pub(super) fn hold_written(no: u32) {
        with(|state| {
            state.holding.remove(&no);
        });
    }

    /// A patch's write came back: it did not fault.
    pub(super) fn write_came_back() {
        with(|state| state.armed.clear());
    }
}

/// Writes `fields` into `slot`'s part by one walk, in their order: the one write a patch makes at once and a `Hold`
/// makes for the patches it held. A fault names the entry `by` that overwrites `part`.
fn write_patched(
    slot: &mut Slot<'_>,
    fields: &[(&str, Text<'_>)],
    (by, part): (&str, &str),
) -> Result<(), FaultKind> {
    let fields: Vec<(&str, &str)> = fields.iter().map(|(field, value)| (*field, value.as_str())).collect();
    let text = write_fields(slot.text.as_str(), &fields).map_err(|error| FaultKind::OverwriteApply {
        entry: by.into(),
        part: part.into(),
        error,
    })?;
    slot.text = Text::Owned(text.into());
    Ok(())
}

/// Sets the patch's fields in the part it names, or holds it while no part of that name is there. The patch is one of a
/// run (`Batch`), which ends in `batch.finish`.
fn patch<'e>(flat: &mut Flat<'e>, patch: Patch<'e>, batch: &mut Batch<'e>) -> Result<(), FaultKind> {
    let found = batch.slot_at.find(&flat.parts, &patch.no, |slot| slot.no);
    let Some(slot) = found.and_then(|at| flat.parts.get_mut(at)) else {
        flat.pending.push(patch);
        return Ok(());
    };
    // One pass for all the patch's fields, not one a field; a part the span wrote before takes the patch
    // into its hold (`Holds`). Every name a patch writes is a `plain_name` (an overwrite's names are the walk's, a raw
    // one refused with the overwrite, and a stack's the overwrites'). A patch of no fields writes nothing and proves no
    // text, so it neither starts a hold nor takes part in one: the next patch of the part is
    // the first, written at once, as one write after another is.
    debug_assert!(patch.fields.iter().all(|(field, _)| plain_name(field)), "a patch field that is not plain");
    let held = if patch.fields.is_empty() {
        false
    } else if let Some(hold) = batch.holds.of(patch.no) {
        if hold.fields.is_empty() {
            (hold.by, hold.part) = (patch.by, patch.part);
        }
        true
    } else {
        batch.holds.note(patch.no, patch.by, patch.part);
        false
    };
    #[cfg(feature = "testing")]
    tally::patched(&patch, held, slot.filled, !flat.uses.is_empty());
    if !held {
        write_patched(slot, &patch.fields, (patch.by, patch.part))?;
    }
    #[cfg(feature = "testing")]
    tally::write_came_back();
    slot.at = Placed::Rewritten { by: patch.file_no };
    if flat.origins.on {
        patch_origins(flat, &patch, batch);
    }
    if held && let Some(hold) = batch.holds.of(patch.no) {
        hold.fields.extend(patch.fields);
    }
    Ok(())
}

/// The origin fields of a patch written into the flat's part: each field's earlier origin taken out, and the patch's
/// put last.
fn patch_origins<'e>(flat: &mut Flat<'e>, patch: &Patch<'e>, batch: &mut Batch<'e>) {
    let writer = batch.writer_at.item(&flat.origins.parts, patch.part, |o| o.name).map(|o| o.by);
    // Where each (part, field) stands among the origins: each field takes the earlier origin out, as
    // `position` and `remove` did one field at a time, and is put last, so the order left is the same.
    if !batch.sized {
        batch.sized = true;
        batch.gone.clear();
        batch.gone.resize(flat.origins.fields.len(), false);
    }
    for (field, _) in &patch.fields {
        let next = flat.origins.fields.len();
        let earlier = batch.earlier.newest(
            &flat.origins.fields,
            Pair(patch.part, field),
            next,
            |f| Pair(f.part, f.field),
            |at| batch.gone.get(at) == Some(&false),
        );
        let over = match earlier {
            Some(at) => {
                if let Some(taken_out) = batch.gone.get_mut(at) {
                    *taken_out = true;
                }
                flat.origins.fields.get(at).map(|f| f.by)
            }
            None => writer,
        };
        batch.gone.push(false);
        flat.origins.fields.push(FieldAt {
            part: patch.part,
            field,
            by: patch.by,
            file: patch.file,
            over,
            stacked: Vec::new(),
        });
    }
}

/// One field one mixin gave a value: in a whole part it laid on, or in an overwrite it carried.
struct Touch<'e, 'm> {
    part: &'e str,
    /// The part's number in the read's `Names`.
    no: u32,
    field: String,
    mixin: &'e str,
    value: &'m str,
}

/// Every field `mixin`'s flat gives a value, once a field: a field its pending overwrites set twice gives
/// the later value, the one its takers get.
fn touched<'e, 'm>(touches: &mut Vec<Touch<'e, 'm>>, mixin: &'e str, flat: &'m Flat<'e>) {
    let start = touches.len();
    for slot in flat.parts.iter().filter(|slot| !slot.filled) {
        for (field, value) in outer_fields(slot.text.as_str()).unwrap_or_default() {
            touches.push(Touch { part: slot.name, no: slot.no, field, mixin, value });
        }
    }
    // The first touch of each (part, field) among this mixin's, found by a scan of them while they and the pending
    // fields number `TOUCHES` or fewer, and by a map past that, not by a scan of them all for each field: one loop,
    // `touch_pending`'s, with the lookup passed in.
    let pending_fields: usize = flat.pending.iter().map(|pending| pending.fields.len()).sum();
    if touches.len().saturating_sub(start) + pending_fields <= TOUCHES {
        touch_pending(touches, mixin, flat, |touches, no, field| {
            let mine = touches.get(start..)?;
            Some(start + mine.iter().position(|t| t.no == no && t.field == field)?)
        });
        return;
    }
    // `base` holds the whole parts' (by part number, then field), `later` the pending ones' so far.
    let mut base: FastMap<u32, FastMap<String, usize>> = FastMap::default();
    if !flat.pending.is_empty() {
        for (index, t) in touches.get(start..).unwrap_or_default().iter().enumerate() {
            base.entry(t.no).or_default().entry(t.field.clone()).or_insert(start + index);
        }
    }
    let mut later: FastMap<(u32, &str), usize> = FastMap::default();
    touch_pending(touches, mixin, flat, |touches, no, field| {
        let found =
            base.get(&no).and_then(|fields| fields.get(field)).or_else(|| later.get(&(no, field))).copied();
        if found.is_none() {
            later.insert((no, field), touches.len());
        }
        found
    });
}

/// Gives `mixin`'s touches each field `flat`'s pending overwrites set, in their order: the first touch of the (part,
/// field) takes the later value, and a field with no touch is one more, pushed at the end. `first` is the lookup: the
/// place among the touches of this mixin's first touch of a part's number and a field, asked before the field's touch
/// is pushed, so a lookup that keeps a map puts a field it did not find at the list's length.
fn touch_pending<'e, 'm>(
    touches: &mut Vec<Touch<'e, 'm>>,
    mixin: &'e str,
    flat: &'m Flat<'e>,
    mut first: impl FnMut(&[Touch<'e, 'm>], u32, &'m str) -> Option<usize>,
) {
    for pending in &flat.pending {
        for (field, value) in &pending.fields {
            match first(touches, pending.no, field).and_then(|at| touches.get_mut(at)) {
                Some(touch) => touch.value = value.as_str(),
                None => touches.push(Touch {
                    part: pending.part,
                    no: pending.no,
                    field: field.to_string(),
                    mixin,
                    value: value.as_str(),
                }),
            }
        }
    }
}

/// Who wrote the inherited line, before an entry's mixins: each overwritten field `(part, field, by)`, newest first,
/// and each part `(name, by)`.
#[derive(Clone, Copy)]
struct Inherited<'a, 'e> {
    fields: &'a [(&'e str, &'e str, &'e str)],
    parts: &'a [(&'e str, &'e str)],
}

/// The `Index`es a stack searches `Inherited`'s two lists by: its fields by (part, field), its parts by name.
struct InheritedAt<'k> {
    field: Index<Pair<'k>, LOOKUPS>,
    part: Index<&'k str, LOOKUPS>,
}

impl<'e> Inherited<'_, 'e> {
    /// The entry whose value of `part.field` the inherited line holds: its last overwrite (the first of the fields,
    /// newest first), or else the part's writer; `None` when nothing above has the part. Each found through an `Index`
    /// (`at`), so a stack of many ruled fields costs the lists once, not once a field.
    fn by<'k>(&self, part: &'k str, field: &'k str, at: &mut InheritedAt<'k>) -> Option<&'e str>
    where
        'e: 'k,
    {
        let set =
            at.field.item(self.fields, &Pair(part, field), |&(p, f, _)| Pair(p, f)).map(|&(_, _, by)| by);
        set.or_else(|| at.part.item(self.parts, part, |&(name, _)| name).map(|&(_, by)| by))
    }
}

/// What an entry's mixins gave one (part, field): the part's name and number, the field, and each mixin's touch of it,
/// in the mixins' order.
struct Group<'e, 't> {
    part: &'e str,
    no: u32,
    field: &'t str,
    touches: Vec<&'t Touch<'e, 't>>,
}

/// The text of a part with the values `kept` written by one walk of it (`view`, the walk of the text as the stack
/// began), or the entry's fault where the walk refused the text. None does that, since `Values::writes` held for each
/// field kept; the text is what a write a field would leave.
fn write_kept(
    id: &str,
    part: &str,
    view: &OnceCell<Values<'_>>,
    kept: &[(&str, String)],
) -> Result<String, FaultKind> {
    let fields: Vec<(&str, &str)> = kept.iter().map(|(f, v)| (*f, v.as_str())).collect();
    view.get().and_then(|view| view.write(&fields)).ok_or_else(|| FaultKind::Stack {
        entry: id.into(),
        part: part.into(),
        field: None,
        why: StackWhy::Walk,
    })
}

/// Who gave a value a stack reads, for the reason it is refused (`Whose`). It borrows the mixin's name, and `whose`
/// makes the `Word` only where the reason is made, so a read that faults on nothing builds none.
#[derive(Clone, Copy)]
enum Giver<'a> {
    Inherited,
    Mixin(&'a str),
    Rule,
}

impl Giver<'_> {
    fn whose(self) -> Whose {
        match self {
            Self::Inherited => Whose::Inherited,
            Self::Mixin(name) => Whose::Mixin(name.into()),
            Self::Rule => Whose::Rule,
        }
    }
}

/// Stacks the fields one entry's mixins gave by the read's stacking rules (`rules`) over `base`, what the entry
/// inherited, and notes each field two or more mixins gave as a clash.
fn stack<'e>(
    flat: &mut Flat<'e>,
    (base, inherited_by): (&[Slot], Inherited<'_, 'e>),
    touches: &[Touch<'e, '_>],
    rules: &Rules<'e>,
    (id, file, link): (&'e str, &'e str, &Link),
    clashes: &mut Vec<Clash>,
    replaced: impl FnOnce() -> FastSet<u32>,
) -> Result<(), FaultKind> {
    let file_no = link.file;
    let mut groups: Vec<Group<'e, '_>> = Vec::new();
    // Each (part, field)'s group is found by an `Index` of the groups: a scan for the first few
    // fields, a map past that.
    let mut group_at: Index<(u32, &str), LOOKUPS> = Index::default();
    for touch in touches {
        let key = (touch.no, touch.field.as_str());
        let found = group_at.find(&groups, &key, |group| (group.no, group.field));
        match found.and_then(|at| groups.get_mut(at)) {
            Some(group) => group.touches.push(touch),
            None => {
                group_at.note(key, groups.len());
                let field = touch.field.as_str();
                groups.push(Group { part: touch.part, no: touch.no, field, touches: vec![touch] });
            }
        }
    }
    // A stack of more than `STACK_GROUPS` groups walks each part once for all its reads, not once a
    // field: `base`'s parts as they stand, and the flat's as they stood when the stack began (`texts`). It writes each
    // part once for all its ruled fields too: the values are kept (`to_write`), the part written
    // by its walk after the last group (`Values::write`). Every value a stack writes is a ladder's rung, a word
    // (`fields::word`, which `stacking_of` holds every rung to), or an `Add` sum, a plain number, so the one
    // walk writes each as one write after another would; a field the walk does not take (`Values::writes`) goes to the
    // write a field, which gives the fault its text or its name has (an index appended to a part of named fields,
    // as the small side gives it), so the texts stand as the stack began until the last group. A
    // stack of exactly `STACK_GROUPS` groups or fewer reads each field by `read_text` and writes it by `write_value` or
    // `write_field`, a walk of the part a field, as before the views. The views are for a stack with a group that
    // clashes or is ruled (`clashes_or_stacks`): the loop below passes every other group by, so a stack with none reads
    // no part. The parts are found by an `Index` each, a group's rule by the read's map of them (`Rules`).
    let clashes_or_stacks =
        groups.iter().any(|group| group.touches.len() >= 2 || rules.rule(group.part, group.field).is_some());
    let big = clashes_or_stacks && groups.len() > STACK_GROUPS;
    let (mut flat_at, mut base_at): (Index<u32, LOOKUPS>, Index<u32, LOOKUPS>) = Default::default();
    let mut texts: Vec<Text<'e>> = Vec::new();
    if big {
        texts = flat.parts.iter().map(|slot| slot.text.clone()).collect();
    }
    let now_views: Vec<OnceCell<Values<'_>>> = texts.iter().map(|_| OnceCell::new()).collect();
    let base_views: Vec<OnceCell<Values<'_>>> =
        if big { base.iter().map(|_| OnceCell::new()).collect() } else { Vec::new() };
    let mut to_write: Vec<Vec<(&str, String)>> = texts.iter().map(|_| Vec::new()).collect();
    // The origin fields the ruled groups set, put in after the last group, the ones each replaces swept out in one pass
    // first; and the `Index`es the inherited line's writers are found by.
    let mut stacked: Vec<FieldAt<'e>> = Vec::new();
    let mut inherited_at = InheritedAt { field: Index::default(), part: Index::default() };
    // The pending overwrite this stack last held for a part still to come: the next ruled field of the same part in a
    // row is one more field of it, so a part's held fields are one patch (shape (i) of `tests/common/shapes.rs`), each
    // value a word or a sum.
    let mut open: Option<usize> = None;
    // The parts the entry writes whole or drops, which its own lines put in place of what the stack wrote: made at
    // the first index field refused, which is the only place that asks.
    let (mut replaced, mut replaces) = (Some(replaced), None);
    let mut held_by_stack = 0;
    for Group { part, no, field, touches: group } in groups {
        let ruled = rules.rule(part, field);
        let found = ruled.map(|ruled| ruled.rule);
        let rule = found.map(|found| &found.rule);
        if rule.is_none() && group.len() < 2 {
            continue;
        }
        // No part yet: the mixins' overwrites are pending, for this entry's takers.
        let part_at = flat_at.find(&flat.parts, &no, |slot| slot.no);
        let now = part_at.and_then(|at| flat.parts.get(at)).map(|slot| slot.text.as_str());
        // What the inherited line holds, which only a rule reads.
        let inherited = rule.and_then(|_| {
            let index = base_at.find(base, &no, |slot| slot.no)?;
            let slot = base.get(index)?;
            if big {
                base_views.get(index)?.get_or_init(|| values(slot.text.as_str())).read_text(field)
            } else {
                read_text(slot.text.as_str(), field).ok()
            }
        });
        let wrong = |why: StackWhy| FaultKind::Stack {
            entry: id.into(),
            part: part.into(),
            field: Some(field.into()),
            why,
        };
        let (result, held) = match rule {
            None => match now {
                Some(text) => {
                    let walked = part_at.and_then(|at| {
                        let text = texts.get(at)?.as_str();
                        now_views.get(at)?.get_or_init(|| values(text)).read_text(field)
                    });
                    match walked {
                        Some(value) => (value.to_string(), false),
                        None => (
                            read_text(text, field).map_err(|e| wrong(StackWhy::Field(e)))?.to_string(),
                            false,
                        ),
                    }
                }
                // The later pending overwrite is the one its takers get.
                None => (group.last().map(|touch| touch.value).unwrap_or_default().to_string(), false),
            },
            Some(Rule::Add { cap }) => {
                let whole = |value: &str, giver: Giver<'_>| {
                    parse_int(value).ok_or_else(|| {
                        wrong(StackWhy::NotWhole { whose: giver.whose(), value: value.into() })
                    })
                };
                let mut sum = match inherited {
                    Some(value) => whole(value, Giver::Inherited)?,
                    None => 0,
                };
                for touch in &group {
                    sum = sum
                        .checked_add(whole(touch.value, Giver::Mixin(touch.mixin))?)
                        .ok_or_else(|| wrong(StackWhy::SumPasses))?;
                }
                (sum.min(*cap).to_string(), sum > *cap)
            }
            Some(Rule::Step { ladder, neutral }) => {
                // A value's place on the ladder, from the rule's map of its rungs (`Rules`), built once a read.
                let rungs = ruled.map(|ruled| &ruled.rungs);
                let rung = |word: &str, giver: Giver<'_>| {
                    rungs.and_then(|rungs| rungs.get(word).copied()).ok_or_else(|| {
                        wrong(StackWhy::OffLadder {
                            whose: giver.whose(),
                            word: word.into(),
                            ladder: ladder.iter().map(|rung| rung.as_str().into()).collect(),
                        })
                    })
                };
                // The distances are summed first and held at the ends after, so the mixins' order never matters.
                let signed = |place: usize| i64::try_from(place).map_err(|_| wrong(StackWhy::LadderTooLong));
                let zero = signed(rung(neutral, Giver::Rule)?)?;
                let mut place = match inherited {
                    Some(word) => signed(rung(word, Giver::Inherited)?)?,
                    None => zero,
                };
                for touch in &group {
                    place = place.saturating_add(
                        signed(rung(touch.value, Giver::Mixin(touch.mixin))?)?.saturating_sub(zero),
                    );
                }
                let top = signed(ladder.len().saturating_sub(1))?;
                let held = place < 0 || place > top;
                let place = usize::try_from(place.clamp(0, top)).unwrap_or_default();
                (ladder.get(place).cloned().unwrap_or_default(), held)
            }
        };
        if let (Some(found), None) = (found, part_at) {
            // Held as one more pending overwrite, laid after the mixins' own, so a taker's part gets the stack: a field
            // more of the one this stack held last when it is the same part's.
            let value = (found.field.as_str(), Text::Owned(result.as_str().into()));
            match open.and_then(|at| flat.pending.get_mut(at)).filter(|patch| patch.no == no) {
                Some(patch) => patch.fields.push(value),
                None => {
                    held_by_stack += 1;
                    let made = Made { entry: link.id, part: no, nth: held_by_stack };
                    flat.pending.push(Patch { part, no, fields: vec![value], by: id, file, file_no, made });
                    open = flat.pending.len().checked_sub(1);
                }
            }
        }
        if let (Some(found), Some(at)) = (found, part_at) {
            let by_one_walk = big
                && texts
                    .get(at)
                    .zip(now_views.get(at))
                    .is_some_and(|(text, view)| view.get_or_init(|| values(text.as_str())).writes(field));
            let Some(slot) = flat.parts.get_mut(at) else { continue };
            if by_one_walk && let Some(kept) = to_write.get_mut(at) {
                kept.push((field, result.clone()));
            } else {
                // Written now, a field the last part's text left to its default appended, by name, and one there
                // replaced: each ruled field on the small side; on the big side only a field the walk does not
                // take, whose write gives the fault its text or its name has (`Values::writes`). That write meets
                // the part as the fields before it left it, so the values kept for the part so far are written
                // first, on a copy of its text (`write_kept`), and the fault names what a write a field would
                // give. The write is a fault, but where the
                // refusal is an index field appended to a part the entry itself writes whole or drops, which its
                // own lines replace: then nothing is written, the values kept stay, and the entry reads as it did
                // before the refusal.
                let kept = to_write.get(at).filter(|kept| !kept.is_empty());
                let flushed = match kept.zip(now_views.get(at)) {
                    Some((kept, view)) => Some(write_kept(id, slot.name, view, kept)?),
                    None => None,
                };
                let text = flushed.as_deref().unwrap_or(slot.text.as_str());
                let written = if read_text(text, field).is_ok() {
                    write_value(text, field, &result)
                } else {
                    write_field(text, field, &result)
                };
                match written {
                    Ok(text) => {
                        slot.text = Text::Owned(text.into());
                        if flushed.is_some()
                            && let Some(kept) = to_write.get_mut(at)
                        {
                            kept.clear();
                        }
                    }
                    Err(refused)
                        if matches!(&refused, FieldError::NotAName { field: named } if named == field)
                            && replaces
                                .get_or_insert_with(|| replaced.take().map(|made| made()).unwrap_or_default())
                                .contains(&no) => {}
                    Err(fault) => return Err(wrong(StackWhy::Field(fault))),
                }
            }
            slot.at = Placed::Rewritten { by: file_no };
            // The mixins' own settings of the field are in `stacked`; it stands over the inherited line's.
            if flat.origins.on {
                stacked.push(FieldAt {
                    part,
                    field: found.field.as_str(),
                    by: id,
                    file,
                    over: inherited_by.by(part, field, &mut inherited_at),
                    stacked: group.iter().map(|touch| touch.mixin).collect(),
                });
            }
        }
        if group.len() >= 2 {
            clashes.push(Clash {
                id: quote(id).into_owned(),
                part: quote(part).into_owned(),
                field: quote(field).into_owned(),
                mixins: group.iter().map(|touch| quote(touch.mixin).into_owned()).collect(),
                result: quote(&result).into_owned(),
                held,
                then: None,
            });
        }
    }
    // Each part's values to write (`to_write`), written by one walk of it; a walk that refused the text (none does,
    // since `writes` held for each field) faults the entry, and no value is dropped.
    for ((written, slot), view) in to_write.iter().zip(flat.parts.iter_mut()).zip(&now_views) {
        if !written.is_empty() {
            slot.text = Text::Owned(write_kept(id, slot.name, view, written)?.into());
        }
    }
    if !stacked.is_empty() {
        let mut stacked_at: Index<Pair<'e>, LOOKUPS> = Index::default();
        let set = |f: &FieldAt<'e>| Pair(f.part, f.field);
        flat.origins.fields.retain(|f| stacked_at.find(&stacked, &set(f), set).is_none());
        flat.origins.fields.append(&mut stacked);
    }
    Ok(())
}
