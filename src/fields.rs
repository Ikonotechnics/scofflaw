//! The field scanner: a part's RON text read and edited by field name, with no parse into a value. A tuple part's
//! field is its index, `"0"`: decimal digits, no sign, no leading zero (`"0"` alone), so `+1`, `01`, `1 ` and `-0`
//! name no field (the one reading of an index in this file). Only the part's own fields, not a field of a
//! field. Strings, raw strings, chars, comments and brackets do not move the count. Space and
//! identifiers are read by the lexer's rules (`is_space`, `Scan::ident`), so the fields read here are the ones
//! `flatten::name_of` and the part's decode see, and a departure among them (an odd space, a raw or non-ASCII
//! identifier) is left to the part's decode to refuse. Space is what the lexer steps over and the odd spaces it
//! refuses, nothing else: any other character, U+00A0 or U+3000 among them, is a value's text, kept in it
//! and refused at the decode.
//!
//! Every entry reads the part by one walk (`walk_part`), which reads the whole text to the outer `)` before
//! any entry answers: a text that does not close, or a string in it that does not close, is the same `Err` from every
//! entry, whatever field it asks. A value's text is the one rule of the file: from its first token to the end of its
//! last (`Scan::real`), so no space, odd space or comment before or after it is in it, and a write puts the new value
//! there and keeps every byte around it.

use std::cell::OnceCell;
use std::fmt;
use std::ops::Range;

use crate::lex;
use crate::{FastMap, FastSet};

/// Why a helper in this module could not read or write a field. Its `Display` is a short sentence ("the part has no
/// field sides"), and it converts into a `String` with `?`, so a function that returns `Result<_, String>` can call
/// these helpers as before.
///
/// ```
/// use scofflaw::fields::{FieldError, read_int};
///
/// assert_eq!(read_int("Melee(sides: 6)", "sides"), Ok(6));
/// let missing = read_int("Melee(sides: 6)", "bonus").unwrap_err();
/// assert_eq!(missing, FieldError::NoSuchField { field: "bonus".to_string() });
/// assert_eq!(missing.to_string(), "the part has no field bonus");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FieldError {
    /// The part's `(` is never closed by its `)`: the text ends, or a `]` or `}` stands, where a `,` or the `)` would.
    NotClosed,
    /// A string or char in the part does not close.
    StringNotClosed,
    /// A raw string in the part does not close.
    RawStringNotClosed,
    /// A unit part, with no `(` after its name, so it has no fields at all.
    NoFields,
    /// The part has no field by this name, and no tuple element at this index.
    NoSuchField { field: String },
    /// A tuple's element where a helper needs every field named: `field` is the name written before it with no colon,
    /// or `Unnamed` stands where there is none.
    TupleForm { field: String },
    /// A tuple's element with no name before it, where a helper needs every field named.
    Unnamed,
    /// The field's value is not an integer that fits in an `i64`.
    NotAnInteger { field: String, value: String },
    /// A field to append whose name is not a plain field name (an index such as `0`, or a raw name such as `r#a`).
    NotAName { field: String },
    /// A field's name written twice in one part.
    WrittenTwice { field: String },
    /// A field's name or value does not lie on character boundaries.
    AcrossCharacter,
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotClosed => f.write_str("the text does not close"),
            Self::StringNotClosed => f.write_str("a string that does not close"),
            Self::RawStringNotClosed => f.write_str("a raw string that does not close"),
            Self::NoFields => f.write_str("the part has no fields"),
            Self::NoSuchField { field } => write!(f, "the part has no field {field}"),
            Self::TupleForm { field } => write!(f, "{field} has no colon: a tuple form"),
            Self::Unnamed => f.write_str("a field with no name"),
            Self::NotAnInteger { field, value } => {
                write!(f, "{field} is {value}, which is no integer that fits 64 signed bits")
            }
            Self::NotAName { field } => write!(f, "{field} {APPENDED}"),
            Self::WrittenTwice { field } => write!(f, "{field} is written twice"),
            Self::AcrossCharacter => f.write_str("a field lies across a character"),
        }
    }
}

impl std::error::Error for FieldError {}

impl From<FieldError> for String {
    fn from(error: FieldError) -> Self {
        error.to_string()
    }
}

/// A tuple's index as `outer_fields` writes it: decimal digits, no sign, no leading zero (`"0"` alone), so `+1`, `01`,
/// `1 ` and `-0` are no index; `None` for any other text. The one reading of an index in this file.
fn index(field: &str) -> Option<usize> {
    if field.is_empty()
        || !field.bytes().all(|b| b.is_ascii_digit())
        || (field.len() > 1 && field.starts_with('0'))
    {
        return None;
    }
    field.parse().ok()
}

/// The slot of the field `field` asks, among `fields`: the first named so (`by_name`, its slot, found by the caller by
/// the walk's scan or a map) or the tuple's element at the index `field` reads as (`index`), whichever comes first.
/// The one choice `Walk::find` and `Values::read_text` both make.
fn choose(fields: &[Field], field: &str, by_name: Option<usize>) -> Option<usize> {
    let by_index = index(field).filter(|&at| fields.get(at).is_some_and(|f| f.name.is_none()));
    match (by_name, by_index) {
        (Some(name), Some(at)) => Some(name.min(at)),
        (name, at) => name.or(at),
    }
}

/// One field of a part as the walk reads it, by byte ranges of the part's text.
struct Field {
    /// Where the field begins: its name as written, `r#` and all, or its value where it has none.
    start: usize,
    /// The field's name, `r#` taken off a raw one; `None` for a tuple's element, and for an element whose name has no
    /// colon after it.
    name: Option<Range<usize>>,
    /// The value, from its first token to the end of its last (`Scan::real`); empty where no token stands.
    value: Range<usize>,
}

/// A part's outer fields, the whole text read to its outer `)`.
struct Walk<'t> {
    text: &'t str,
    /// Just past the outer `(`: where a field goes in a part that has none.
    open: usize,
    /// The outer `)`.
    close: usize,
    fields: Vec<Field>,
}

#[cfg(feature = "testing")]
thread_local! {
    /// The walks since the last read began to flatten (`walk_count_for_tests`).
    static WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Every walk on this thread, never reset (`walk_total_for_tests`).
    static WALKS_EVER: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times a text was walked on this thread since the last read began to flatten, for the library's tests alone
/// (a review found it): a walk is counted where its `Scan` is made
/// (`Scan::new`), so `walk_part`'s walk for whichever entry or helper asks, and a walk by any other `Scan` beside it,
/// is counted however a clash note reaches the part. Every `Scan` counts one: `walk_part`'s, `Walk::named`'s and
/// `plain_name`'s (a field's name), `reread::squeeze`'s. It does not see a walk that makes no `Scan` by `Scan::new`:
/// `ends::part_end`'s byte loop (`ends::ends`, the capture, the decoder's skip, `check_overwrite`), the decoder and the
/// lexer, or a `Scan` built by hand.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn walk_count_for_tests() -> usize {
    WALKS.with(std::cell::Cell::get)
}

/// Every walk `walk_count_for_tests` counts, on this thread since it began, never reset: a read's walks are this
/// total's rise over the read, which a reset in the read cannot hide.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn walk_total_for_tests() -> usize {
    WALKS_EVER.with(std::cell::Cell::get)
}

/// Starts the walk count of a read at none (`flatten_all`).
#[cfg(feature = "testing")]
pub(crate) fn reset_walk_count() {
    WALKS.with(|count| count.set(0));
}

/// The walk of `text`, a part's RON: its name if written, `(`, then each field (a name and `:`, or none for a tuple's
/// element) and its value, to the outer `)`. `Ok(None)` for a unit part, no `(` after the name. `Err` for a text that
/// does not close (`OPEN`: the text ends, or a `]` or `}` stands, where a `,` or the `)` would) and for a string, a
/// raw string or a char that does not close; the walk answers only once it has read to the `)`, so every entry gives
/// that one message for that one fault. Nothing after the `)` is read.
fn walk_part(text: &str) -> Result<Option<Walk<'_>>, FieldError> {
    let mut s = Scan::new(text);
    s.skip_space();
    s.ident();
    s.skip_space();
    if s.peek() != Some(b'(') {
        return Ok(None);
    }
    s.i += 1;
    let open = s.i;
    let mut fields = Vec::new();
    loop {
        s.skip_space();
        match s.peek() {
            Some(b')') => break,
            None => return Err(FieldError::NotClosed),
            _ => {}
        }
        // A named field is an identifier and a colon; otherwise the element is a tuple's.
        let start = s.i;
        let name = s.ident().map(|n| {
            let raw = if n.starts_with("r#") { 2 } else { 0 };
            start + raw..start + n.len()
        });
        s.skip_space();
        let name = match name {
            Some(name) if s.peek() == Some(b':') => {
                s.i += 1;
                s.skip_space();
                Some(name)
            }
            _ => {
                s.i = start;
                None
            }
        };
        let value_start = s.i;
        s.value()?;
        fields.push(Field { start, name, value: value_start..s.real.max(value_start) });
        s.skip_space();
        match s.peek() {
            Some(b',') => s.i += 1,
            Some(b')') => break,
            _ => return Err(FieldError::NotClosed),
        }
    }
    Ok(Some(Walk { text, open, close: s.i, fields }))
}

impl<'t> Walk<'t> {
    /// The slot of the first field named `field`, by the walk's scan.
    fn by_name(&self, field: &str) -> Option<usize> {
        self.fields.iter().position(|f| {
            f.name.clone().and_then(|name| self.text.get(name)).is_some_and(|name| name == field)
        })
    }

    /// The field `field` names: the first named so, or a tuple's element by the index `field` reads as (`index`),
    /// whichever comes first (`choose`).
    fn find(&self, field: &str) -> Result<&Field, FieldError> {
        choose(&self.fields, field, self.by_name(field))
            .and_then(|at| self.fields.get(at))
            .ok_or_else(|| FieldError::NoSuchField { field: field.to_string() })
    }

    /// The name of a named field; `Err` for a tuple's element, by the name before it that has no colon or by none.
    fn named(&self, f: &Field) -> Result<&'t str, FieldError> {
        if let Some(name) = &f.name {
            return self.text.get(name.clone()).ok_or(FieldError::AcrossCharacter);
        }
        let mut s = Scan::new(self.text);
        s.i = f.value.start;
        match s.ident() {
            Some(name) => {
                Err(FieldError::TupleForm { field: name.strip_prefix("r#").unwrap_or(name).to_string() })
            }
            None => Err(FieldError::Unnamed),
        }
    }
}

/// Where the value of `field` lies in `text` (the walk's, from its first token to the end of its last), for the four
/// entries that read or write one field by name or index: `Err` as the walk is, before the field is looked for, so a
/// text that does not close is `Err` whatever field is asked.
fn locate(text: &str, field: &str) -> Result<Range<usize>, FieldError> {
    let walk = walk_part(text)?.ok_or(FieldError::NoFields)?;
    Ok(walk.find(field)?.value.clone())
}

/// The integer `field` holds in `text`, a part's RON: a named field, or a tuple's index. Its value is the walk's, from
/// its first token to the end of its last, so a comment after it is no part of it (`Melee(sides: 6 // c\n)` reads 6).
/// `Err` for a text the walk refuses (one that does not close), a part with no such field, and a value that
/// is no integer.
/// A tuple's index is read by the rule this module's doc states.
pub fn read_int(text: &str, field: &str) -> Result<i64, FieldError> {
    let value = read_text(text, field)?;
    parse_int(value)
        .ok_or_else(|| FieldError::NotAnInteger { field: field.to_string(), value: value.to_string() })
}

/// `text` with `field` holding `to`: the walk's value, from its first token to the end of its last, replaced, and every
/// other byte kept (a comment after the value among them). `Err` as `read_int` is.
/// A tuple's index is read by the rule this module's doc states.
pub fn write_int(text: &str, field: &str, to: i64) -> Result<String, FieldError> {
    write_value(text, field, &to.to_string())
}

/// A decimal integer, signed or not, with `_` between digits as RON allows.
pub(crate) fn parse_int(s: &str) -> Option<i64> {
    let (sign, digits) = match s.as_bytes().first()? {
        b'-' => ("-", s.get(1..)?),
        b'+' => ("", s.get(1..)?),
        _ => ("", s),
    };
    if !digits.starts_with(|c: char| c.is_ascii_digit())
        || !digits.bytes().all(|b| b.is_ascii_digit() || b == b'_')
    {
        return None;
    }
    format!("{sign}{}", digits.replace('_', "")).parse().ok()
}

/// `text`, a part's RON with named fields, with `field` holding `value` (RON text, put as written): the walk's value of
/// the first field so named, from its first token to the end of its last, replaced. A field the text lacks is appended
/// just after the last value (`, field: value`), or just inside the `(` when there is none. `Err` for a text the walk
/// refuses, a unit part, and a tuple's element anywhere in it (`{name} has no colon: a tuple form`, `a field with no
/// name`), the first in the text's order; and a field to append whose name is not a `plain_name` (an index such as `0`). `write_fields` of the one field.
pub fn write_field(text: &str, field: &str, value: &str) -> Result<String, FieldError> {
    write_fields(text, &[(field, value)])
}

/// Whether `field`, written as a field's name (`field: value`), is read back by the walk as that name: an identifier as
/// `Scan::ident` reads it, whole, and not a raw one (the walk takes `r#` off a raw name, so `r#a` written is read as
/// `a`). An index (`0`) is not one: appended to a part, `0: 5` is a tuple's element to the walk. `flatten::patch`
/// asserts, in a debug build, that every name a patch writes is plain.
pub(crate) fn plain_name(field: &str) -> bool {
    !field.starts_with("r#") && Scan::new(field).ident() == Some(field)
}

/// The refusal of a field to append whose name is not a `plain_name`, after that name.
pub(crate) const APPENDED: &str = "is not a field's name, so it cannot be appended to the part";

/// `text` with each of `fields` written as `write_field` writes it, in the order given, by one walk and one pass over
/// the text, so an overwrite of many fields costs in proportion to its text. Each field the text has gets
/// its value replaced (the first so named); the ones it lacks are appended after the last value in the order given,
/// each `, field: value` (the first just inside the `(` when there is no value), and a field given twice keeps its
/// first place and its last value, as one write after another leaves them. Every byte outside the values replaced is
/// kept. `Err` as `write_field` is, for the text first, then for the first field to append whose name is not a
/// `plain_name` (`APPENDED`): appended, an index `0` would be a tuple's element to the walk, so
/// the part would read as no text written by name does. None for no fields, which write nothing. Each value is an
/// overwrite's, one `ends::check_overwrite` passes, as `patch` gives them, or a stack's held for a part
/// still to come, a ladder's word (`word`) or an `Add` sum. The same text as one `write_field` after
/// another wherever no value written joins the text after it or stands empty: a value whose last token is a lone `/`
/// before a comment would join it, an empty value (a `:` and then a `,` or the close) would let a comment
/// fall where one write after another puts none; `check_overwrite` refuses both, and neither is a word or a
/// sum.
pub(crate) fn write_fields(text: &str, fields: &[(&str, &str)]) -> Result<String, FieldError> {
    if fields.is_empty() {
        return Ok(text.to_string());
    }
    let walk = walk_part(text)?.ok_or(FieldError::NoFields)?;
    // Each name's first field; a tuple's element refused, the first in the text's order.
    let mut first: FastMap<&str, usize> =
        FastMap::with_capacity_and_hasher(walk.fields.len(), foldhash::fast::FixedState::default());
    for (index, f) in walk.fields.iter().enumerate() {
        first.entry(walk.named(f)?).or_insert(index);
    }
    let mut put: Vec<Option<&str>> = vec![None; walk.fields.len()];
    let mut added: Vec<(&str, &str)> = Vec::new();
    let mut added_at: FastMap<&str, usize> = FastMap::default();
    for &(field, value) in fields {
        if let Some(slot) = first.get(field).and_then(|&index| put.get_mut(index)) {
            *slot = Some(value);
        } else if let Some(slot) = added_at.get(field).and_then(|&index| added.get_mut(index)) {
            slot.1 = value;
        } else if !plain_name(field) {
            return Err(FieldError::NotAName { field: field.to_string() });
        } else {
            added_at.insert(field, added.len());
            added.push((field, value));
        }
    }
    splice(&walk, &put, &added)
}

/// The walk's text with the values `put` (one a field, `None` to keep it) put in place of the fields' values, and the
/// fields `added` appended after the last value, each `, field: value` (the first just inside the `(` when there is no
/// value), every other byte kept: the one splice `write_fields` and `Values::write` make.
fn splice(walk: &Walk<'_>, put: &[Option<&str>], added: &[(&str, &str)]) -> Result<String, FieldError> {
    let text = walk.text;
    let grown: usize = put.iter().flatten().map(|value| value.len()).sum::<usize>()
        + added.iter().map(|(field, value)| field.len() + value.len() + 4).sum::<usize>();
    let mut out = String::with_capacity(text.len() + grown);
    let mut from = 0;
    for (f, value) in walk.fields.iter().zip(put) {
        if let Some(value) = value {
            out.push_str(text.get(from..f.value.start).ok_or(FieldError::AcrossCharacter)?);
            out.push_str(value);
            from = f.value.end;
        }
    }
    let append_at = walk.fields.last().map_or(walk.open, |f| f.value.end);
    out.push_str(text.get(from..append_at).ok_or(FieldError::AcrossCharacter)?);
    for (index, (field, value)) in added.iter().enumerate() {
        if index > 0 || !walk.fields.is_empty() {
            out.push_str(", ");
        }
        out.push_str(field);
        out.push_str(": ");
        out.push_str(value);
    }
    out.push_str(text.get(append_at..).ok_or(FieldError::AcrossCharacter)?);
    Ok(out)
}

/// The opening of the part a value is walked in alone, by `whole_value`.
const PROBE: &str = "P(";

/// The field name `whole_value` puts before a value in `PROBE`.
const PROBE_NAME: &str = "a";

/// Whether `value` read alone is one value to the walk, whole: `P(a: value)` walks to the one field `a` whose value is
/// all of `value`, so it begins on a token and ends on one (no space, comment or odd space before or after, none
/// empty), and it does not end in a `/`, which a comment after it in a part would join.
///
/// The walk reads a value from its first token on and ends it at a `,` or closer of its own depth, by the text of the
/// value alone, so such a value written over a named field's value moves no other field's range (a `,` or a `:` inside
/// a bracket, a string or a word of the value moves nothing), and what follows it in the part, trivia and then a `,` or
/// the close, joins none of its tokens. Written over a tuple's element, a value with a `:` outside any bracket makes
/// the element a named field (`a: 9`), so a `Step` rung is held to a `word`, one value to the decoder, which this
/// takes too.
pub(crate) fn whole_value(value: &str) -> bool {
    walks_whole(Some(PROBE_NAME), value)
}

/// Whether `PROBE`, then `name` and `: ` if there is one, then `value` and `)` walks to one field, named `name` (a
/// tuple's element where `name` is `None`), whose value is all of `value`; never for an empty `value` or one ending in
/// a `/`. The walk `whole_value` makes, the name's range read from the head it is written in.
fn walks_whole(name: Option<&str>, value: &str) -> bool {
    if value.is_empty() || value.ends_with('/') {
        return false;
    }
    let mut text =
        String::with_capacity(PROBE.len() + name.map_or(0, |name| name.len() + 2) + value.len() + 1);
    text.push_str(PROBE);
    if let Some(name) = name {
        text.push_str(name);
        text.push_str(": ");
    }
    let start = text.len();
    text.push_str(value);
    text.push(')');
    let named = name.map(|name| PROBE.len()..PROBE.len() + name.len());
    let Ok(Some(walk)) = walk_part(&text) else { return false };
    matches!(walk.fields.as_slice(), [f] if f.name == named && f.value == (start..start + value.len()))
}

/// Whether a `Step` ladder's `rung` is one word (docs/SPEC.md, P-rule-step), which
/// `stacking_of` asks of every rung: a plain word or number (ASCII letters, digits, `_`, `.`, `+` and `-`, one at
/// least), or text the crate's decoder reads as exactly one complete value with no trivia around it (`one_value`), so a
/// quoted string, a char, a bracketed value or `Some(3)`. `a: 9`, `: 9`, `x y`, `x */ y`, `(]`, `''`, `#`, a
/// raw string (`r#"q"#`, a departure the decoder refuses), `"x" /* c */`, an empty rung and one with a space before or
/// after are not: no value, a value and more, a value with trivia, or one no reader takes.
///
/// Every value a stack writes is such a rung or an `Add` sum, so one walk of a part writes any number of them as one
/// write after another would (`Values::write`). That equality is the walk's, not the decoder's: it holds where the walk
/// reads the value whole, by its own reading of strings, chars, brackets and comments. So the rung is asked of the
/// walk too (`whole_value`), and the stack's single write rests on the reader it writes by, not on the two readers
/// agreeing on every text; on the rungs the decoder takes, no rung `whole_value` refuses is known.
pub(crate) fn word(rung: &str) -> bool {
    let plain = !rung.is_empty()
        && rung.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'-'));
    plain || (one_value(rung) && whole_value(rung))
}

/// Whether the crate's decoder reads `text` as exactly one complete value with no trivia around it: `from_str` reads
/// it as a `Raw`, every token of the value lexed and every bracket matched (`Deserializer::skip_value`, the read
/// `tests/skip.rs` holds equal to serde's `IgnoredAny`), nothing but trivia after it, and the value's text, from its
/// first token to the end of its last, is all of `text`, so no space or comment stands before or after it.
fn one_value(text: &str) -> bool {
    crate::de::from_str::<crate::Raw>(text).is_ok_and(|raw| raw.text() == text)
}

/// A part of more than this many fields has a map of its field names; a part of exactly this many or fewer is scanned
/// for each read, which a handful of names does faster than a map is built. Two mixins clashing on 1
/// to 64 fields of one part, each field read once: on `read` the map and the scan cost the same within 1% to 2 fields
/// (on `read_owned` the map 3.1% under), the map 3% under at 4, 1.4% under at 8 (where a part is still scanned: the
/// map is for more than 8), 3% at 16, 6% at 32 and 11% at 64 (`docs/measured/j1b-crossovers.txt`).
const MAPPED_FIELDS: usize = 8;

/// `MAPPED_FIELDS`, for `flatten::switch_for_tests` alone.
#[cfg(feature = "testing")]
pub(crate) const MAPPED_FIELDS_FOR_TESTS: usize = MAPPED_FIELDS;

/// A part's text walked once for many reads of its fields by `read_text`'s rule: `Trail::owned` reads every origin
/// field's value so, in time in proportion to the part; and for one write of many fields, as a stack writes
/// a part's ruled fields (`writes`, `write`).
pub(crate) struct Values<'t> {
    /// The walk; `None` where `walk_part` refuses the text or reads a unit part, so every read is `None`.
    walk: Option<Walk<'t>>,
    /// Each name's first field, in a map for a part of more than `MAPPED_FIELDS` fields; that many or fewer are
    /// scanned.
    names: Option<FastMap<&'t str, usize>>,
    /// Whether the walk reads the text (it closes), a part with no fields or a unit part included.
    closes: bool,
    /// Whether every field is named, so a field is appended as `write_field` appends it: found once, when first asked.
    named: OnceCell<bool>,
}

/// `text` walked for `Values::read_text`.
pub(crate) fn values(text: &str) -> Values<'_> {
    let walked = walk_part(text);
    let closes = walked.is_ok();
    let walk = walked.ok().flatten();
    let names = walk.as_ref().filter(|walk| walk.fields.len() > MAPPED_FIELDS).map(|walk| {
        let mut names = FastMap::default();
        for (index, f) in walk.fields.iter().enumerate() {
            if let Some(name) = f.name.clone().and_then(|name| text.get(name)) {
                names.entry(name).or_insert(index);
            }
        }
        names
    });
    Values { walk, names, closes, named: OnceCell::new() }
}

impl<'t> Values<'t> {
    /// Whether the walk read the text, from the walk already made: `read_text` is `Err` for a text this is
    /// false for, whatever field is asked, and a clash's note of it says `its text does not read`.
    pub(crate) fn closes(&self) -> bool {
        self.closes
    }

    /// What the walk shows a clash's note of `field`: its value, and whether the text does not read. A part whose text
    /// the walk refuses (`Melee(sides: 6]`) has no value to show: its text does not read, which is no default. The
    /// entry reads, nothing having written the part, and the part is refused when it is decoded (README);
    /// `its default` is for a part that lacks the field
    /// (`a_clash_note_tells_a_part_that_does_not_read_from_one_without_the_field`).
    pub(crate) fn shown(&self, field: &str) -> (Option<String>, bool) {
        (self.read_text(field).map(str::to_string), !self.closes())
    }

    /// `read_text(text, field).ok()`: the first field named `field` or the tuple's element at the index it reads as,
    /// whichever comes first, by `choose` as `Walk::find` does.
    pub(crate) fn read_text(&self, field: &str) -> Option<&'t str> {
        let walk = self.walk.as_ref()?;
        walk.text.get(walk.fields.get(self.at(field)?)?.value.clone())
    }

    /// The slot of `field` as `read_text` finds it.
    fn at(&self, field: &str) -> Option<usize> {
        let walk = self.walk.as_ref()?;
        let by_name = match &self.names {
            Some(names) => names.get(field).copied(),
            None => walk.by_name(field),
        };
        choose(&walk.fields, field, by_name)
    }

    /// Whether `write` writes `field` into this text as one `write_value` (the field there, found as `read_text` finds
    /// it) or `write_field` (the field appended) writes it: the walk read the text to a part with a `(`, and the field
    /// is there, or every field is named and so is `field` (a `plain_name`), which `write_field` asks to append one.
    /// Where this is false, those two write it, and give the fault the text or the name has, so `write` appends no name
    /// `write_field` refuses.
    pub(crate) fn writes(&self, field: &str) -> bool {
        let Some(walk) = &self.walk else { return false };
        self.at(field).is_some()
            || (plain_name(field)
                && *self.named.get_or_init(|| walk.fields.iter().all(|f| walk.named(f).is_ok())))
    }

    /// The text with each of `fields` written in one walk and one pass: a field the text has, found as
    /// `read_text` finds it, gets its value replaced, and a field it lacks is appended after the last value, `, field:
    /// value`, in the order given, as one `write_value` or `write_field` after another writes them where each field is
    /// given once, `writes` holds of each, and each value is one to the walk, whole: a stack's, a ladder's word
    /// (`word`) or an `Add` sum. `None` for a text the walk refused, which the stack makes its entry's
    /// fault.
    pub(crate) fn write(&self, fields: &[(&str, &str)]) -> Option<String> {
        let walk = self.walk.as_ref()?;
        let mut put: Vec<Option<&str>> = vec![None; walk.fields.len()];
        let mut added = Vec::new();
        for &(field, value) in fields {
            match self.at(field).and_then(|at| put.get_mut(at)) {
                Some(slot) => *slot = Some(value),
                None => added.push((field, value)),
            }
        }
        splice(walk, &put, &added).ok()
    }
}

/// The text of `field`'s value in `text`, a part's RON: a named field, or a tuple's index. The walk's value, from its
/// first token to the end of its last, so no space or comment after it is in it. `Err` as `read_int` is but for the
/// integer.
/// A tuple's index is read by the rule this module's doc states.
pub fn read_text<'t>(text: &'t str, field: &str) -> Result<&'t str, FieldError> {
    let value = locate(text, field)?;
    text.get(value).ok_or(FieldError::AcrossCharacter)
}

/// `text` with `field`'s value replaced by `value`, RON text put as written; the field must be there. The walk's value,
/// from its first token to the end of its last, is what goes: a comment or a space after it is kept byte for byte.
/// `Err` as `read_int` is but for the integer.
/// A tuple's index is read by the rule this module's doc states.
pub fn write_value(text: &str, field: &str, value: &str) -> Result<String, FieldError> {
    let at = locate(text, field)?;
    let (Some(head), Some(tail)) = (text.get(..at.start), text.get(at.end..)) else {
        return Err(FieldError::AcrossCharacter);
    };
    Ok(format!("{head}{value}{tail}"))
}

/// The outer fields of a part's text, both forms: named fields by name, a tuple's by its index (`"0"`), each value the
/// walk's, from its first token to the end of its last; none for a unit part. `Err` for a text the walk refuses.
pub fn outer_fields(text: &str) -> Result<Vec<(String, &str)>, FieldError> {
    let Some(walk) = walk_part(text)? else { return Ok(Vec::new()) };
    let mut out = Vec::with_capacity(walk.fields.len());
    for (index, f) in walk.fields.iter().enumerate() {
        let name = match &f.name {
            Some(name) => text.get(name.clone()).ok_or(FieldError::AcrossCharacter)?.to_string(),
            None => index.to_string(),
        };
        out.push((name, text.get(f.value.clone()).ok_or(FieldError::AcrossCharacter)?));
    }
    Ok(out)
}

/// The outer named fields of `Name(a: x, b: y)`, in order, each value the walk's, from its first token to the end of
/// its last (`Scan::real`), no space or comment before or after it. `Err` for a text the walk refuses, a unit part, a
/// tuple's element (as `write_field`), and a name written twice (`{name} is written twice`, at its first repeat). The
/// walk's refusal comes first wherever it stands in the text (`M(a: 1, a: 2, b: 3]` is "the text does not close"), then
/// the first of the others in the text's order.
pub fn named_fields(text: &str) -> Result<Vec<(&str, &str)>, FieldError> {
    let walk = walk_part(text)?.ok_or(FieldError::NoFields)?;
    let mut out: Vec<(&str, &str)> = Vec::with_capacity(walk.fields.len());
    // The names read so far, so a repeat is found in time in proportion to the fields.
    let mut seen: FastSet<&str> =
        FastSet::with_capacity_and_hasher(walk.fields.len(), foldhash::fast::FixedState::default());
    for f in &walk.fields {
        let name = walk.named(f)?;
        let value = text.get(f.value.clone()).ok_or(FieldError::AcrossCharacter)?;
        if !seen.insert(name) {
            return Err(FieldError::WrittenTwice { field: name.to_string() });
        }
        out.push((name, value));
    }
    Ok(out)
}

/// The first named field of `text`, in its order, that `known` does not take, for the schema's check (`checks`); `None`
/// when every one is known, and for a text the walk refuses or with no fields, which the flatten or the decode tells.
/// A tuple's element has no name and is left to the decode. Nothing is gathered, so a part costs one walk.
pub(crate) fn unknown_field(text: &str, known: impl Fn(&str) -> bool) -> Option<&str> {
    let walk = walk_part(text).ok()??;
    walk.fields
        .iter()
        .filter_map(|f| f.name.clone().and_then(|name| text.get(name)))
        .find(|name| !known(name))
}

/// A named-field part in the pieces the re-read compares (`framed`).
pub(crate) struct Framed<'t> {
    /// The text before the outer `(`: the part's name as written and whatever stands beside it.
    pub(crate) head: &'t str,
    /// Each field by its name (`named_fields`'), with its text from its name as written, `r#` and all, to the end of
    /// its value.
    pub(crate) fields: Vec<(&'t str, &'t str)>,
    /// The text after the outer `)`, which the decode reads and `named_fields` does not.
    pub(crate) tail: &'t str,
}

/// `named_fields` for the re-read, `Err` where it is: the same fields, each with its whole text and not its
/// value alone, and the text the fields stand in. Two parts alike in every piece are one text to the decode but for
/// the space and comments between their tokens, the order of their fields and a comma after the last, which the walk
/// lets stand and the decode reads as none.
pub(crate) fn framed(text: &str) -> Result<Framed<'_>, FieldError> {
    let walk = walk_part(text)?.ok_or(FieldError::NoFields)?;
    let mut fields: Vec<(&str, &str)> = Vec::with_capacity(walk.fields.len());
    let mut seen: FastSet<&str> =
        FastSet::with_capacity_and_hasher(walk.fields.len(), foldhash::fast::FixedState::default());
    for f in &walk.fields {
        let name = walk.named(f)?;
        if !seen.insert(name) {
            return Err(FieldError::WrittenTwice { field: name.to_string() });
        }
        fields.push((name, text.get(f.start..f.value.end).ok_or(FieldError::AcrossCharacter)?));
    }
    Ok(Framed {
        head: text.get(..walk.open.saturating_sub(1)).ok_or(FieldError::AcrossCharacter)?,
        fields,
        tail: text.get(walk.close + 1..).ok_or(FieldError::AcrossCharacter)?,
    })
}

pub(crate) struct Scan<'a> {
    pub(crate) text: &'a str,
    pub(crate) i: usize,
    /// Where the last `value` ended before any space or comment that trails it.
    pub(crate) real: usize,
}

impl<'a> Scan<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        #[cfg(feature = "testing")]
        {
            // One walk counted, where every `Scan` is made (`walk_count_for_tests`).
            WALKS.with(|count| count.set(count.get() + 1));
            WALKS_EVER.with(|count| count.set(count.get() + 1));
        }
        Self { text, i: 0, real: 0 }
    }

    pub(crate) fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.i).copied()
    }

    /// The text from the position on. Every step lands on a character's edge, so this is empty only past the end;
    /// were a step to land inside a character, it reads empty and the scan steps a byte at a time, never panicking.
    pub(crate) fn rest(&self) -> &'a str {
        self.text.get(self.i..).unwrap_or_default()
    }

    pub(crate) fn skip_space(&mut self) {
        self.gap();
    }

    /// `skip_space`, and whether every block comment it stepped over closes.
    pub(crate) fn gap(&mut self) -> bool {
        let mut closed = true;
        loop {
            match self.peek() {
                Some(b'/') => {
                    let rest = self.rest();
                    if rest.starts_with("//") {
                        self.i += rest.find('\n').unwrap_or(rest.len());
                    } else if rest.starts_with("/*") {
                        // Block comments nest as RON's and the lexer's do: `ends::skip` reads them by the
                        // lexer's rule, so it is written once, there. One that never closes runs to the text's end.
                        self.i = crate::ends::skip(self.text.as_bytes(), self.i).unwrap_or_else(|| {
                            closed = false;
                            self.text.len()
                        });
                    } else {
                        return closed;
                    }
                }
                _ => match self.space_len() {
                    0 => return closed,
                    len => self.i += len,
                },
            }
        }
    }

    /// The length in bytes of the space character (`is_space`) at the position, 0 where none is. ASCII is read a byte
    /// at a time; only a byte past it decodes a character.
    fn space_len(&self) -> usize {
        match self.peek() {
            Some(b) if b.is_ascii() => usize::from(is_space(char::from(b))),
            Some(_) => self.rest().chars().next().filter(|&c| is_space(c)).map_or(0, char::len_utf8),
            None => 0,
        }
    }

    /// An identifier, `r#` raw ones included, or nothing, leaving the position where it was. It is read as
    /// `flatten::name_of` reads a part's name but where a literal or `r#` begins: `r#` and a run of
    /// `lex::raw_name_char` is a raw one, RON 0.10.1's (`r#a.b` is `a.b`);
    /// otherwise a `lex::name_start` and a run of `name_char`. Neither runs over an odd space, which RON reads as
    /// whitespace. The raw and non-ASCII ones are departures, refused at the part's decode. The class: where a name
    /// begins `r"`, `b"`, `b'`, `br"`, `br#` or `r#`, `Scan::ident` reads `r`, `b` or `br`, which `token()` needs
    /// where a string, a char or a raw string follows, and `name_of` reads none, `r#` before no raw name among them
    /// (`r#(sides: 6)`, `r#\u{200E}a(sides: 6)`: `r` here, as `token()` reads a word `r` before a `#`). Everywhere else
    /// the two read the same name, `r#` taken off.
    /// `name_of_and_scan_ident_differ_only_where_a_literal_or_r_hash_begins` asserts it, with one instance of each
    /// prefix.
    pub(crate) fn ident(&mut self) -> Option<&'a str> {
        self.ident_from(lex::name_start)
    }

    /// `ident`, its first character (past `r#`) one that `first` holds.
    fn ident_from(&mut self, first: fn(char) -> bool) -> Option<&'a str> {
        let start = self.i;
        let text = self.text;
        let rest = self.rest();
        let len = match rest.strip_prefix("r#") {
            Some(raw) if raw.starts_with(lex::raw_name_char) => {
                2 + raw.find(|c: char| !lex::raw_name_char(c)).unwrap_or(raw.len())
            }
            _ if rest.starts_with(first) => {
                let ascii = rest
                    .bytes()
                    .position(|b| !(b.is_ascii_alphanumeric() || b == b'_'))
                    .unwrap_or(rest.len());
                if rest.as_bytes().get(ascii).is_some_and(|b| *b >= 0x80) {
                    rest.find(|c: char| !lex::name_char(c)).unwrap_or(rest.len())
                } else {
                    ascii
                }
            }
            _ => return None,
        };
        self.i += len;
        text.get(start..self.i)
    }

    /// Passes one value: up to the `,` or `)` that closes it at its own depth.
    pub(crate) fn value(&mut self) -> Result<(), FieldError> {
        let mut depth = 0usize;
        let mut trivia = false;
        while let Some(b) = self.peek() {
            if !trivia {
                self.real = self.i;
            }
            trivia = match b {
                b'/' => matches!(self.text.as_bytes().get(self.i + 1), Some(b'/' | b'*')),
                _ => self.space_len() > 0,
            };
            match b {
                b'(' | b'[' | b'{' => {
                    depth += 1;
                    self.i += 1;
                }
                b')' | b']' | b'}' => {
                    if depth == 0 {
                        return Ok(());
                    }
                    depth -= 1;
                    self.i += 1;
                }
                b',' if depth == 0 => return Ok(()),
                b'/' if matches!(self.text.as_bytes().get(self.i + 1), Some(b'/' | b'*')) => {
                    self.skip_space()
                }
                _ => self.token()?,
            }
        }
        if !trivia {
            self.real = self.i;
        }
        Ok(())
    }

    /// Passes one token that is not a bracket, a comma or trivia: a string or a char (`"..."`, `b"..."`, `'x'`,
    /// `b'x'`), a raw string (`r"..."`, `r#"..."#`, `br#"..."#`), a word (`word_start`, then the run `Scan::ident`
    /// reads), or one other character. It always moves on, or is `Err` for a string that does not close. This is the
    /// one place the lexical rules of a literal are written: `value` and the re-read's whitespace squeeze both step
    /// through it.
    pub(crate) fn token(&mut self) -> Result<(), FieldError> {
        let Some(b) = self.peek() else { return Ok(()) };
        match b {
            b'"' => self.quoted(b'"')?,
            b'\'' => self.quoted(b'\'')?,
            _ => match self.ident_from(word_start) {
                Some("r" | "br") => {
                    self.raw_string()?;
                }
                Some(_) => {}
                None if b >= 0x80 => self.i += self.rest().chars().next().map_or(1, char::len_utf8),
                None => self.i += 1,
            },
        }
        Ok(())
    }

    /// A string or a char, from its opening quote past its closing one, escapes honoured. `'''` is the char `'`, as
    /// RON 0.10.1 reads it: stepped over here, its departure (`BareQuoteChar`) left to the part's decode.
    fn quoted(&mut self, quote: u8) -> Result<(), FieldError> {
        let bytes = self.text.as_bytes();
        let mut i = self.i + 1;
        if quote == b'\'' && bytes.get(i..i + 2) == Some(b"''".as_slice()) {
            i += 1;
        }
        while let Some(&b) = bytes.get(i) {
            match b {
                b'\\' => i += 2,
                b if b == quote => {
                    self.i = i + 1;
                    return Ok(());
                }
                _ => i += 1,
            }
        }
        Err(FieldError::StringNotClosed)
    }

    /// After an `r` or `br`, a raw string `#"..."#`, if one is there. False when none is.
    fn raw_string(&mut self) -> Result<bool, FieldError> {
        let rest = self.rest();
        let hashes = rest.len() - rest.trim_start_matches('#').len();
        if rest.as_bytes().get(hashes) != Some(&b'"') {
            return Ok(false);
        }
        let close = format!("\"{}", "#".repeat(hashes));
        let body = rest.get(hashes + 1..).unwrap_or_default();
        let end = body.find(&close).ok_or(FieldError::RawStringNotClosed)?;
        self.i += hashes + 1 + end + close.len();
        Ok(true)
    }
}

/// Whether `c` begins a word in a value as the lexer begins one (`Lexer::next`: `lex::ident_start` or `lex::ident_like`
/// first, then `Lexer::ident`): `lex::ident_start` (an ASCII letter or `_`), or `lex::ident_like` and no odd space (the
/// lexer skips those as space before it reads a token, and so does `Scan::value`). `ident_like` is every character past
/// ASCII but whitespace, controls and U+FEFF, so U+00A0 (whitespace), U+0080 (a control) and U+FEFF begin no word here,
/// and U+0663, a numeral past ASCII, begins one: `\u{663}r"` is one word and then a string, as `ends` reads it,
/// never U+0663 and a raw string. A name's first character is `lex::name_start`'s
/// (`Scan::ident`), which keeps U+0663 out: that rule is a name's, not a token's. An ASCII digit begins no word here:
/// it is a token of its own.
///
/// The walk and `ends` do not read every text alike, and the rule that holds is the class, not a list:
/// wherever the walk's end of a value and `ends`' end of its last token differ, the part is refused, at its decode or,
/// where `ends` finds no end, by the read (`read_owned` faults the file).
/// `where_the_walk_and_ends_differ_the_part_is_refused` in `tests/fields.rs` asserts it over every value of one to five
/// characters of an alphabet and these forms, which are examples of it:
///
/// - `1r"\"`: the walk reads the digit as a token of its own and `r"\"` as a raw string, so the value ends
///   after it; `ends` reads `1r` as one word and the `"` opens a string that never closes, so it finds no end. The
///   decode refuses it (`Unexpected`).
/// - `\u{A0}r"\"`: `ends` reads U+00A0 as a word character (every character past ASCII but an odd space goes
///   on a word, `ends::word`), so `\u{A0}r` is one word and the `"` opens a string that never closes: no end. The walk
///   reads U+00A0, which is no `ident_like`, as a token of its own, then the raw string `r"\"`. Refused at its decode.
/// - `r#a-r"\"`: the walk's raw identifier runs over `lex::raw_name_char`, `-` and `.` among them, so `r#a-r` is one
///   word and the `"` opens a string that never closes (the walk is refused); `ends` ends a word at `-`, then reads
///   the raw string `r"\"` and puts an end there. The decode refuses `r#` as a raw identifier.
/// - `''` and `'ab'`: `Scan::quoted` runs to the next `'`; `ends`' char reading finds no end, so the read faults the
///   file.
fn word_start(c: char) -> bool {
    lex::ident_start(c) || (lex::ident_like(c) && !lex::odd_space(c))
}

/// Whether the scan steps over `c` as space between tokens: what the lexer steps over (space, tab, `\n`, `\r`) and the
/// odd spaces RON reads as whitespace (`lex::odd_space`, refused at the part's decode), nothing else. The
/// rest of Unicode's whitespace (U+00A0, U+3000) is no space here, as it is none to the lexer: beside a value it is the
/// value's, so the decode refuses it as `Unexpected`.
fn is_space(c: char) -> bool {
    u8::try_from(c).is_ok_and(lex::plain_space) || lex::odd_space(c)
}

#[cfg(test)]
mod tests {
    use super::Scan;
    use crate::ends::floor::short_of;
    use crate::flatten::name_of;

    /// Fewer generated texts than this where `name_of` and `Scan::ident` agree, and the enumeration is too small to
    /// stand (624,780 at an earlier version, the enumeration with no repeated head or name; `short_of`).
    const AGREE_FLOOR: usize = 600_000;

    /// Fewer generated texts than this where the two differ, and the class is met too rarely to stand (17,820 at
    /// that version, the same enumeration; `short_of`).
    const DIFFER_FLOOR: usize = 17_000;

    /// Fewer generated texts than this beginning with one prefix of the class, and that prefix is not met (`short_of`).
    const MET_FLOOR: usize = 1;

    /// A review of the two name readers found them differing at the edges:
    /// `flatten::name_of` and `Scan::ident` read a name by one rule (`lex::raw_name_char`, `lex::name_char`) but where
    /// a literal or `r#` begins. Over the seventeen `inputs` below (names, raw names, odd spaces and U+0663, each text
    /// and each field's place in it), the name `name_of` reads is the one `Scan::ident` reads past the same odd spaces,
    /// `r#` taken off. The class: where the two differ, the name begins `r"`, `b"`, `b'`, `br"`, `br#` or `r#`,
    /// `Scan::ident` reads `r`, `b` or `br` and `name_of` none. `PREFIXES` gives one instance of each (the `r#` before
    /// no raw name), each answer asserted: the control. The class is then asserted over a
    /// generator (a seeded random draw: its `NAME`, its heads and `VAL` as first tokens, its `TRIV`,
    /// ported; every combination of an odd space before a part's start, a first token, trivia and a tail, where the
    /// review drew them by a seeded random), and every prefix is met among the texts where the two differ.
    #[test]
    fn name_of_and_scan_ident_differ_only_where_a_literal_or_r_hash_begins() {
        let inputs = [
            "r#Cafe\u{301}(sides: 6)",
            "Cafe\u{301}(sides: 6)",
            "r#a.b(sides: 6)",
            "Melee(r#si.des: 6, bonus: 1)",
            "r#si.des: 6, bonus: 1)",
            "Melee(caf\u{301}: 6, bonus: 1)",
            "caf\u{301}: 6, bonus: 1)",
            "\u{200E}Melee(sides: 6)",
            "Melee(\u{200E}sides: 6)",
            "\u{200E}sides: 6)",
            "Melee(sides\u{200F}: 6, bonus: 1)",
            "sides\u{200F}: 6, bonus: 1)",
            "Melee(sides: 6\u{200E}, bonus: 1)",
            "bonus: 1)",
            "\u{663}x(sides: 6)",
            "Melee(\u{663}x: 6)",
            "\u{663}x: 6)",
        ];
        for text in inputs {
            let mut s = Scan::new(text);
            s.skip_space();
            let ident = s.ident().map(|n| n.strip_prefix("r#").unwrap_or(n));
            assert_eq!(name_of(text), ident, "{text:?}");
        }
        // One instance of each prefix the class names; the `r#` is one with no raw name after it.
        const PREFIXES: [(&str, &str, &str); 6] = [
            ("r\"", "r\"x\"", "r"),
            ("b\"", "b\"x\"", "b"),
            ("b'", "b'x'", "b"),
            ("br\"", "br\"x\"", "br"),
            ("br#", "br#\"x\"#", "br"),
            ("r#", "r#(sides: 6)", "r"),
        ];
        for (_, text, ident) in PREFIXES {
            let mut s = Scan::new(text);
            s.skip_space();
            assert_eq!(s.ident(), Some(ident), "{text:?}");
            assert_eq!(name_of(text), None, "{text:?}");
        }
        // A generator, ported.
        const VAL: [&str; 46] = [
            "1",
            "2",
            "x",
            "0b11",
            "\"s\"",
            "\"a\\\"b\"",
            "'c'",
            "'\\''",
            "(1, 2)",
            "[1]",
            "{}",
            "1.5",
            "-3",
            "true",
            "Some(1)",
            "r",
            "br",
            "b",
            "\"",
            "'",
            "#",
            "\\",
            "/",
            ".",
            "-",
            "+",
            "e",
            "r#\"x\"#",
            "r\"x\"",
            "r#x",
            "\u{E9}",
            "\u{663}",
            "(",
            ")",
            "[",
            "]",
            ",",
            ":",
            "1r",
            "x:",
            "a",
            ".5",
            "5/",
            "/5",
            "*",
            "'''",
        ];
        const TRIV: [&str; 17] = [
            "",
            " ",
            "\n",
            "\t",
            "\r",
            "// c\n",
            "/* c */",
            "/* /* */ */",
            "\u{200E}",
            "\u{85}",
            "\u{B}",
            "\u{2028}",
            "\u{A0}",
            "\u{3000}",
            "\u{FEFF}",
            "\u{200F}",
            "\u{C}",
        ];
        const NAME: [&str; 13] =
            ["a", "b", "bonus", "sides", "r#a", "\u{E9}", "a1", "_x", "\u{663}x", "1a", "", "0", "r"];
        const HEADS: [&str; 4] = ["Any", "r#M", "", "\u{E9}"];
        const TAILS: [&str; 5] = ["(sides: 6)", ": 6)", "'", "\"", "#"];
        // A part's text starts at its first token or at an odd space before it (`name_of`).
        let odd: Vec<char> = ('\0'..='\u{3000}').filter(|c| crate::lex::odd_space(*c)).collect();
        assert_eq!(odd.len(), 7, "the odd spaces");
        let mut leads = vec![String::new()];
        for c in &odd {
            leads.extend(TRIV.iter().map(|triv| format!("{c}{triv}")));
        }
        let (mut agree, mut differ) = (0usize, 0usize);
        let mut met = [0usize; PREFIXES.len()];
        for lead in &leads {
            for first in HEADS.iter().chain(&NAME).chain(&VAL) {
                for triv in TRIV {
                    for tail in TAILS {
                        let text = format!("{lead}{first}{triv}{tail}");
                        let mut s = Scan::new(&text);
                        s.skip_space();
                        let at = s.i;
                        let ident = s.ident();
                        let want = name_of(&text);
                        if want == ident.map(|n| n.strip_prefix("r#").unwrap_or(n)) {
                            agree += 1;
                            continue;
                        }
                        differ += 1;
                        let rest = text.get(at..).unwrap_or_default();
                        let hit = PREFIXES.iter().position(|(prefix, _, _)| rest.starts_with(prefix));
                        assert!(
                            hit.is_some(),
                            "{text:?}: name_of {want:?}, Scan::ident {ident:?}, no prefix of the class"
                        );
                        assert_eq!(want, None, "{text:?}: Scan::ident {ident:?}");
                        assert!(
                            matches!(ident, Some("r" | "b" | "br")),
                            "{text:?}: name_of {want:?}, ident {ident:?}"
                        );
                        if let Some(hit) = hit {
                            met[hit] += 1;
                        }
                    }
                }
            }
        }
        // The controls: every prefix is met (the `r#` among them is the one with no raw name after it), and the texts
        // that agree and differ are each many.
        for (&n, (prefix, _, _)) in met.iter().zip(PREFIXES) {
            assert_eq!(short_of(n, MET_FLOOR, &format!("generated texts beginning {prefix:?}")), None);
        }
        assert_eq!(short_of(agree, AGREE_FLOOR, "texts where the two agree"), None);
        assert_eq!(short_of(differ, DIFFER_FLOOR, "texts where the two differ"), None);
    }

    /// `is_space` is the lexer's trivia over the characters the odd-space test of
    /// `tests/read.rs` uses (U+00A0, U+3000 and the seven odd spaces), the four plain spaces, U+FEFF, a letter and a
    /// bracket: the lexer's trivia steps over a character, or refuses it as an odd space, exactly where `is_space`
    /// holds.
    #[test]
    fn is_space_is_the_lexers_trivia() {
        use crate::lex::Lexer;
        let chars = [
            ' ', '\t', '\n', '\r', '\u{B}', '\u{C}', '\u{85}', '\u{200E}', '\u{200F}', '\u{2028}',
            '\u{2029}', '\u{A0}', '\u{3000}', '\u{FEFF}', 'a', '(',
        ];
        for c in chars {
            let text = format!("{c}x");
            let mut lexer = Lexer::new(&text);
            let stepped = match lexer.trivia() {
                Ok(_) => lexer.offset() > 0,
                Err(_) => true,
            };
            assert_eq!(super::is_space(c), stepped, "{c:?}");
        }
    }
}
