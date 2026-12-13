//! The writer: any `Serialize` value as text that scofflaw's own reader reads back (docs/SPEC.md), and entries as a
//! `.scaffold` file's lines.
//!
//! What it writes is the subset the reader takes, and nothing the reader refuses: no float that is infinite or NaN, no
//! `i128` or `u128`, no name that is not an ASCII identifier, and no more than `DEPTH` brackets open at once. A
//! value that needs one of those is refused with a `WriteError` naming the field it stands in, and nothing is promised
//! about what was written before it.
//!
//! - A struct is `Name(field: value)`, a tuple struct `Name(a, b)`, a newtype struct `Name(value)` and a unit struct
//!   `Name`. The name is the type's, as the reader wants it; `Style::struct_names(false)` leaves names off, giving
//!   `(field: value)`, `(a, b)`, `(value)` and `()`. A name the reader would take for something else (`true`, `false`,
//!   `Some`, `None`, a float word like `inf`) or that is no identifier is left off either way.
//! - An enum's variant is `V`, `V(value)`, `V(a, b)` or `V(field: value)`, its name always written.
//! - `Some(value)` and `None` are written out; `()` is the unit; a tuple is `(a, b)`, and one of one element `(a,)`.
//! - A list is `[a, b]`, a map `{key: value}`, and bytes a list of integers.
//! - A float is written by Rust's shortest text that reads back to the same float at its width, so an `f32` reads back
//!   as the same `f32` and an `f64` as the same `f64`. A whole float keeps its `.0`.
//! - A string or char escapes `"`, `\`, `'` in a char, and every character `quote` escapes (control characters and the
//!   bidirectional controls), the last as `\u{..}`, so a printed save reads in the order it is written.
//!
//! `Raw` writes its text as it was read, and `Value` writes the text it was read from, but for its comments, spacing
//! and the forms the tree does not keep (a tuple reads into a `Seq` and is written as a list, `-0` as `0`).

use std::fmt::{self, Write as _};

use serde::Serialize;
use serde::ser::{
    self, Impossible, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleStruct, SerializeTupleVariant, Serializer,
};

use crate::fields::named_fields;
use crate::flatten::name_of;
use crate::lex::{DEPTH, INF_NAN, PART_DEPTH};
use crate::raw::RAW_TOKEN;
use crate::value::Value;

/// The newtype name a `Value::Named` writes itself through, so this writer can put its name before its body. Any other
/// serializer sees a newtype struct holding the pair `(name, body)`.
pub(crate) const NAMED_TOKEN: &str = "$scofflaw::private::Named";

/// How a value is laid out. Each layout reads back the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Style {
    /// A space after each `,` and `:` that does not end a line.
    space: bool,
    /// How many levels of lists, maps, structs and tuples, from the outside, open onto their own lines.
    lines: usize,
    /// One level's indent, for the levels on their own lines.
    indent: String,
    /// Whether a struct's name is written.
    names: bool,
}

impl Style {
    /// Everything on one line, with no space: `Point(x:1,y:2)`. The smallest text.
    pub fn compact() -> Self {
        Self { space: false, lines: 0, indent: String::new(), names: true }
    }

    /// Everything on one line, spaced: `Point(x: 1, y: 2)`.
    pub fn line() -> Self {
        Self { space: true, lines: 0, ..Self::compact() }
    }

    /// Every list, map, struct and tuple opened onto its own lines, indented by four spaces, each element ending in a
    /// comma. `lines_to` keeps the deeper levels on one line.
    pub fn pretty() -> Self {
        Self { space: true, lines: usize::MAX, indent: "    ".to_string(), names: true }
    }

    /// Only the outermost `levels` levels of lists, maps, structs and tuples open onto their own lines; deeper ones
    /// are written spaced on one line. `0` writes everything on one line.
    #[must_use]
    pub fn lines_to(mut self, levels: usize) -> Self {
        self.lines = levels;
        self
    }

    /// One level's indent. It should be spaces or tabs: anything else would not read back.
    #[must_use]
    pub fn indent(mut self, indent: &str) -> Self {
        indent.clone_into(&mut self.indent);
        self
    }

    /// Whether a struct's name is written (the default) or left off. The reader takes both.
    #[must_use]
    pub fn struct_names(mut self, names: bool) -> Self {
        self.names = names;
        self
    }
}

impl Default for Style {
    /// `Style::compact`.
    fn default() -> Self {
        Self::compact()
    }
}

/// What a write refused.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WriteErrorKind {
    /// A float that is infinite or NaN, which the reader refuses (docs/SPEC.md, Departures).
    NonFinite,
    /// An `i128` or `u128`, whatever its value: the reader takes no number of 128 bits (docs/SPEC.md).
    Wide,
    /// A field's, variant's or part's name that is no ASCII identifier (a letter or `_`, then letters, digits and `_`):
    /// that name.
    BadName(String),
    /// More than `DEPTH` brackets open at once, which the reader refuses.
    TooDeep,
    /// A part's or overwrite's text that does not begin with its name, or a part named twice in one list: that text.
    BadPart(String),
    /// The serialized type's own refusal (`serde::ser::Error::custom`).
    Custom(String),
    /// The `fmt::Write` refused a write.
    Fmt,
}

/// A write's refusal, and where in the value it stands: the fields, variants and indexes from the outside in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteError {
    pub kind: WriteErrorKind,
    /// The path's steps, innermost first, as the error unwinds.
    steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Field(String),
    Index(usize),
    Variant(&'static str),
    Key,
}

impl WriteError {
    fn new(kind: WriteErrorKind) -> Self {
        Self { kind, steps: Vec::new() }
    }

    fn within(mut self, step: Step) -> Self {
        self.steps.push(step);
        self
    }

    /// Where the refused value stands, from the outside in: `.things[3].Health.hp`, `` for the value itself. A
    /// variant is named as a field is; a map's key is `{key}`.
    pub fn path(&self) -> String {
        let mut out = String::new();
        for step in self.steps.iter().rev() {
            match step {
                Step::Field(name) => {
                    out.push('.');
                    out.push_str(name);
                }
                Step::Variant(name) => {
                    out.push('.');
                    out.push_str(name);
                }
                Step::Index(i) => {
                    let _ = write!(out, "[{i}]");
                }
                Step::Key => out.push_str("{key}"),
            }
        }
        out
    }
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            WriteErrorKind::NonFinite => f.write_str("a float that is infinite or NaN")?,
            WriteErrorKind::Wide => f.write_str("a number of 128 bits, which the reader does not take")?,
            WriteErrorKind::BadName(name) => {
                write!(f, "the name {:?} is no ASCII identifier", crate::quote(name))?
            }
            WriteErrorKind::TooDeep => write!(f, "more than {DEPTH} brackets open at once")?,
            WriteErrorKind::BadPart(text) => {
                write!(f, "a part that does not start with a name of its own: {}", crate::quote(text))?;
            }
            WriteErrorKind::Custom(text) => f.write_str(&crate::quote(text))?,
            WriteErrorKind::Fmt => f.write_str("the output refused a write")?,
        }
        let path = self.path();
        if !path.is_empty() {
            write!(f, ", at {}", crate::quote(&path))?;
        }
        Ok(())
    }
}

impl std::error::Error for WriteError {}

impl ser::Error for WriteError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self::new(WriteErrorKind::Custom(msg.to_string()))
    }
}

impl From<fmt::Error> for WriteError {
    fn from(_: fmt::Error) -> Self {
        Self::new(WriteErrorKind::Fmt)
    }
}

/// `value` as compact text: `Style::compact`.
///
/// ```
/// #[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq)]
/// struct Melee {
///     bonus: i32,
///     sides: u32,
/// }
///
/// let text = scofflaw::to_string(&Melee { bonus: 2, sides: 8 })?;
/// assert_eq!(text, "Melee(bonus:2,sides:8)");
/// assert_eq!(scofflaw::from_str::<Melee>(&text).unwrap(), Melee { bonus: 2, sides: 8 });
/// # Ok::<(), scofflaw::WriteError>(())
/// ```
///
/// # Errors
///
/// A value the reader could not read back (`WriteErrorKind`), or the type's own refusal.
pub fn to_string<T: ?Sized + Serialize>(value: &T) -> Result<String, WriteError> {
    to_string_with(value, &Style::compact())
}

/// `value` as text in `Style::pretty`.
///
/// # Errors
///
/// As `to_string`.
pub fn to_string_pretty<T: ?Sized + Serialize>(value: &T) -> Result<String, WriteError> {
    to_string_with(value, &Style::pretty())
}

/// `value` as text in `style`.
///
/// # Errors
///
/// As `to_string`.
pub fn to_string_with<T: ?Sized + Serialize>(value: &T, style: &Style) -> Result<String, WriteError> {
    let mut out = String::new();
    to_writer(&mut out, value, style)?;
    Ok(out)
}

/// `value` written onto `out` in `style`. A write that fails leaves what it had written on `out`.
///
/// # Errors
///
/// As `to_string`, and `WriteErrorKind::Fmt` when `out` refuses a write.
pub fn to_writer<W: fmt::Write + ?Sized, T: ?Sized + Serialize>(
    out: &mut W,
    value: &T,
    style: &Style,
) -> Result<(), WriteError> {
    value.serialize(&mut Writer::new(out, style, 0))
}

/// A part's text, written as a part in an entry stands: in `style`, its brackets counted from the depth a part stands
/// at in a file, so a part this writes reads back in a file. The value must write as a name first (a struct, unit
/// struct, tuple struct or newtype struct with its name written, or an enum's variant).
///
/// # Errors
///
/// As `to_string`, and `WriteErrorKind::BadPart` when the text does not begin with a name.
pub fn part_to_string<T: ?Sized + Serialize>(value: &T, style: &Style) -> Result<String, WriteError> {
    let mut out = String::new();
    value.serialize(&mut Writer::new(&mut out, style, PART_DEPTH))?;
    if name_of(&out).is_none() {
        return Err(WriteError::new(WriteErrorKind::BadPart(out)));
    }
    Ok(out)
}

/// Whether `name` is an identifier the reader takes as one: an ASCII letter or `_`, then ASCII letters, digits and `_`.
pub(crate) fn is_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Whether a struct's `name` can be written before it: an identifier that reads as no other value.
fn is_struct_name(name: &str) -> bool {
    is_name(name) && !matches!(name, "true" | "false" | "Some" | "None") && !INF_NAN.contains(&name)
}

fn checked_name(name: &str) -> Result<(), WriteError> {
    if is_name(name) { Ok(()) } else { Err(WriteError::new(WriteErrorKind::BadName(name.to_string()))) }
}

/// What the next value is to the writer, set just before it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Plain,
    /// The pair a `Value::Named` writes: its name, then its body.
    Named,
    /// A `Value::Named`'s body: nothing for the unit, `(..)` for a map, keyed by names, or a list.
    NamedBody,
}

struct Writer<'o, W: fmt::Write + ?Sized> {
    out: &'o mut W,
    style: &'o Style,
    /// Brackets open, as the reader counts them.
    depth: usize,
    /// Lists, maps, structs and tuples open: the indent of the next line.
    level: usize,
    next: Next,
}

impl<'o, W: fmt::Write + ?Sized> Writer<'o, W> {
    fn new(out: &'o mut W, style: &'o Style, depth: usize) -> Self {
        Self { out, style, depth, level: 0, next: Next::Plain }
    }

    fn put(&mut self, s: &str) -> Result<(), WriteError> {
        Ok(self.out.write_str(s)?)
    }

    fn put_char(&mut self, c: char) -> Result<(), WriteError> {
        Ok(self.out.write_char(c)?)
    }

    /// A bracket opened, counted against `DEPTH`.
    fn deeper(&mut self) -> Result<(), WriteError> {
        if self.depth >= DEPTH {
            return Err(WriteError::new(WriteErrorKind::TooDeep));
        }
        self.depth += 1;
        Ok(())
    }

    /// `()`, its two brackets counted as the reader counts them.
    fn unit(&mut self) -> Result<(), WriteError> {
        if self.depth >= DEPTH {
            return Err(WriteError::new(WriteErrorKind::TooDeep));
        }
        self.put("()")
    }

    /// A wrapper's `(`: `Some(`, `Name(`, `V(`. It does not open onto its own lines.
    fn open_wrap(&mut self) -> Result<(), WriteError> {
        self.deeper()?;
        self.put_char('(')
    }

    fn close_wrap(&mut self) -> Result<(), WriteError> {
        self.depth = self.depth.saturating_sub(1);
        self.put_char(')')
    }

    /// A list's, map's, struct's or tuple's open bracket, and the compound that writes its elements.
    fn open(&mut self, open: char, close: char) -> Result<Compound<'_, 'o, W>, WriteError> {
        self.deeper()?;
        self.put_char(open)?;
        let lines = self.level < self.style.lines;
        self.level += 1;
        Ok(Compound { w: self, close, lines, count: 0, keys: Keys::Value, named: None })
    }

    fn newline(&mut self) -> Result<(), WriteError> {
        self.put_char('\n')?;
        for _ in 0..self.level {
            self.out.write_str(&self.style.indent)?;
        }
        Ok(())
    }

    fn colon(&mut self) -> Result<(), WriteError> {
        self.put(if self.style.space { ": " } else { ":" })
    }

    fn struct_name(&mut self, name: &str) -> Result<(), WriteError> {
        if self.style.names && is_struct_name(name) { self.put(name) } else { Ok(()) }
    }

    fn float(&mut self, text: fmt::Arguments<'_>, finite: bool) -> Result<(), WriteError> {
        if !finite {
            return Err(WriteError::new(WriteErrorKind::NonFinite));
        }
        Ok(self.out.write_fmt(text)?)
    }

    fn quoted(&mut self, s: &str, quote: char) -> Result<(), WriteError> {
        self.put_char(quote)?;
        let mut from = 0;
        for (at, c) in s.char_indices() {
            let escape = match c {
                '\\' => Some("\\\\"),
                '"' if quote == '"' => Some("\\\""),
                '\'' if quote == '\'' => Some("\\'"),
                '\n' => Some("\\n"),
                '\r' => Some("\\r"),
                '\t' => Some("\\t"),
                '\0' => Some("\\0"),
                c if crate::quote::escaped(c) => None,
                _ => continue,
            };
            self.put(s.get(from..at).unwrap_or_default())?;
            match escape {
                Some(e) => self.put(e)?,
                None => write!(self.out, "\\u{{{:x}}}", u32::from(c))?,
            }
            from = at + c.len_utf8();
        }
        self.put(s.get(from..).unwrap_or_default())?;
        self.put_char(quote)
    }

    /// A `Raw`'s text, as read, after its brackets are counted from here.
    fn raw(&mut self, text: &str) -> Result<(), WriteError> {
        if self.depth.saturating_add(bracket_depth(text)) > DEPTH {
            return Err(WriteError::new(WriteErrorKind::TooDeep));
        }
        self.put(text)
    }
}

/// The most brackets `text` holds open at once, a string's, char's and comment's left out. The text is one the reader
/// read, so it is well formed; a text that is not counts as far as it goes.
fn bracket_depth(text: &str) -> usize {
    let bytes = text.as_bytes();
    let (mut at, mut depth, mut most) = (0, 0usize, 0usize);
    while let Some(&b) = bytes.get(at) {
        match b {
            b'(' | b'[' | b'{' => {
                depth += 1;
                most = most.max(depth);
            }
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'"' | b'\'' => {
                // To the matching quote, past escapes.
                at += 1;
                while let Some(&c) = bytes.get(at) {
                    if c == b'\\' {
                        at += 1;
                    } else if c == b {
                        break;
                    }
                    at += 1;
                }
            }
            b'/' => match crate::ends::skip(bytes, at) {
                Some(next) if next > at => {
                    at = next;
                    continue;
                }
                Some(_) => {}
                None => return most,
            },
            _ => {}
        }
        at += 1;
    }
    most
}

/// How a compound's keys are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keys {
    /// As values: a map's.
    Value,
    /// As names: a `Value::Named` body's fields.
    Name,
}

struct Compound<'a, 'o, W: fmt::Write + ?Sized> {
    w: &'a mut Writer<'o, W>,
    close: char,
    /// Whether each element opens its own line.
    lines: bool,
    count: usize,
    keys: Keys,
    /// For a `Value::Named` pair: whether its name has been written.
    named: Option<bool>,
}

impl<W: fmt::Write + ?Sized> Compound<'_, '_, W> {
    /// Before an element: a new line, or `,` after the last.
    fn before(&mut self) -> Result<(), WriteError> {
        if self.lines {
            self.w.newline()
        } else if self.count > 0 {
            self.w.put(if self.w.style.space { ", " } else { "," })
        } else {
            Ok(())
        }
    }

    fn after(&mut self) -> Result<(), WriteError> {
        self.count += 1;
        if self.lines { self.w.put_char(',') } else { Ok(()) }
    }

    fn element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), WriteError> {
        self.before()?;
        let index = self.count;
        value.serialize(&mut *self.w).map_err(|e| e.within(Step::Index(index)))?;
        self.after()
    }

    fn field<T: ?Sized + Serialize>(&mut self, name: &'static str, value: &T) -> Result<(), WriteError> {
        checked_name(name).map_err(|e| e.within(Step::Field(name.to_string())))?;
        self.before()?;
        self.w.put(name)?;
        self.w.colon()?;
        value.serialize(&mut *self.w).map_err(|e| e.within(Step::Field(name.to_string())))?;
        self.after()
    }

    /// The close; a tuple of one element, on one line, takes a comma before it so it reads as a tuple.
    fn end(self, one_comma: bool) -> Result<(), WriteError> {
        self.w.level = self.w.level.saturating_sub(1);
        if self.lines && self.count > 0 {
            self.w.newline()?;
        } else if one_comma && self.count == 1 {
            self.w.put_char(',')?;
        }
        self.w.depth = self.w.depth.saturating_sub(1);
        self.w.put_char(self.close)
    }
}

impl<'a, 'o, W: fmt::Write + ?Sized> Serializer for &'a mut Writer<'o, W> {
    type Ok = ();
    type Error = WriteError;
    type SerializeSeq = Compound<'a, 'o, W>;
    type SerializeTuple = Compound<'a, 'o, W>;
    type SerializeTupleStruct = Compound<'a, 'o, W>;
    type SerializeTupleVariant = Compound<'a, 'o, W>;
    type SerializeMap = Compound<'a, 'o, W>;
    type SerializeStruct = Compound<'a, 'o, W>;
    type SerializeStructVariant = Compound<'a, 'o, W>;

    fn serialize_bool(self, v: bool) -> Result<(), WriteError> {
        self.put(if v { "true" } else { "false" })
    }

    fn serialize_i8(self, v: i8) -> Result<(), WriteError> {
        self.serialize_i64(i64::from(v))
    }

    fn serialize_i16(self, v: i16) -> Result<(), WriteError> {
        self.serialize_i64(i64::from(v))
    }

    fn serialize_i32(self, v: i32) -> Result<(), WriteError> {
        self.serialize_i64(i64::from(v))
    }

    fn serialize_i64(self, v: i64) -> Result<(), WriteError> {
        Ok(write!(self.out, "{v}")?)
    }

    fn serialize_i128(self, _: i128) -> Result<(), WriteError> {
        Err(WriteError::new(WriteErrorKind::Wide))
    }

    fn serialize_u8(self, v: u8) -> Result<(), WriteError> {
        self.serialize_u64(u64::from(v))
    }

    fn serialize_u16(self, v: u16) -> Result<(), WriteError> {
        self.serialize_u64(u64::from(v))
    }

    fn serialize_u32(self, v: u32) -> Result<(), WriteError> {
        self.serialize_u64(u64::from(v))
    }

    fn serialize_u64(self, v: u64) -> Result<(), WriteError> {
        Ok(write!(self.out, "{v}")?)
    }

    fn serialize_u128(self, _: u128) -> Result<(), WriteError> {
        Err(WriteError::new(WriteErrorKind::Wide))
    }

    fn serialize_f32(self, v: f32) -> Result<(), WriteError> {
        self.float(format_args!("{v:?}"), v.is_finite())
    }

    fn serialize_f64(self, v: f64) -> Result<(), WriteError> {
        self.float(format_args!("{v:?}"), v.is_finite())
    }

    fn serialize_char(self, v: char) -> Result<(), WriteError> {
        let mut buf = [0u8; 4];
        self.quoted(v.encode_utf8(&mut buf), '\'')
    }

    fn serialize_str(self, v: &str) -> Result<(), WriteError> {
        self.quoted(v, '"')
    }

    fn serialize_bytes(self, v: &[u8]) -> Result<(), WriteError> {
        let mut list = self.serialize_seq(Some(v.len()))?;
        for b in v {
            list.element(b)?;
        }
        list.end(false)
    }

    fn serialize_none(self) -> Result<(), WriteError> {
        self.put("None")
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), WriteError> {
        self.put("Some")?;
        self.open_wrap()?;
        value.serialize(&mut *self)?;
        self.close_wrap()
    }

    fn serialize_unit(self) -> Result<(), WriteError> {
        if std::mem::replace(&mut self.next, Next::Plain) == Next::NamedBody {
            return Ok(());
        }
        self.unit()
    }

    fn serialize_unit_struct(self, name: &'static str) -> Result<(), WriteError> {
        if self.style.names && is_struct_name(name) { self.put(name) } else { self.unit() }
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
    ) -> Result<(), WriteError> {
        checked_name(variant)?;
        self.put(variant)
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        name: &'static str,
        value: &T,
    ) -> Result<(), WriteError> {
        if name == RAW_TOKEN {
            let text = value.serialize(TextOnly)?;
            return self.raw(&text);
        }
        if name == NAMED_TOKEN {
            self.next = Next::Named;
            let written = value.serialize(&mut *self);
            self.next = Next::Plain;
            return written;
        }
        self.struct_name(name)?;
        self.open_wrap()?;
        value.serialize(&mut *self)?;
        self.close_wrap()
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), WriteError> {
        checked_name(variant)?;
        self.put(variant)?;
        self.open_wrap()?;
        value.serialize(&mut *self).map_err(|e| e.within(Step::Variant(variant)))?;
        self.close_wrap()
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<Compound<'a, 'o, W>, WriteError> {
        if std::mem::replace(&mut self.next, Next::Plain) == Next::NamedBody {
            return self.open('(', ')');
        }
        self.open('[', ']')
    }

    fn serialize_tuple(self, _len: usize) -> Result<Compound<'a, 'o, W>, WriteError> {
        if std::mem::replace(&mut self.next, Next::Plain) == Next::Named {
            // The pair: no bracket of its own, its name then its body.
            return Ok(Compound {
                w: self,
                close: ')',
                lines: false,
                count: 0,
                keys: Keys::Value,
                named: Some(false),
            });
        }
        self.open('(', ')')
    }

    fn serialize_tuple_struct(
        self,
        name: &'static str,
        _len: usize,
    ) -> Result<Compound<'a, 'o, W>, WriteError> {
        self.struct_name(name)?;
        self.open('(', ')')
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<Compound<'a, 'o, W>, WriteError> {
        checked_name(variant)?;
        self.put(variant)?;
        self.open('(', ')')
    }

    fn serialize_map(self, _len: Option<usize>) -> Result<Compound<'a, 'o, W>, WriteError> {
        if std::mem::replace(&mut self.next, Next::Plain) == Next::NamedBody {
            let mut fields = self.open('(', ')')?;
            fields.keys = Keys::Name;
            return Ok(fields);
        }
        self.open('{', '}')
    }

    fn serialize_struct(self, name: &'static str, _len: usize) -> Result<Compound<'a, 'o, W>, WriteError> {
        self.struct_name(name)?;
        self.open('(', ')')
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<Compound<'a, 'o, W>, WriteError> {
        checked_name(variant)?;
        self.put(variant)?;
        self.open('(', ')')
    }

    fn is_human_readable(&self) -> bool {
        true
    }
}

impl<W: fmt::Write + ?Sized> SerializeSeq for Compound<'_, '_, W> {
    type Ok = ();
    type Error = WriteError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), WriteError> {
        self.element(value)
    }

    fn end(self) -> Result<(), WriteError> {
        Compound::end(self, false)
    }
}

impl<W: fmt::Write + ?Sized> SerializeTuple for Compound<'_, '_, W> {
    type Ok = ();
    type Error = WriteError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), WriteError> {
        match self.named {
            None => self.element(value),
            Some(false) => {
                let name = value.serialize(TextOnly)?;
                if !is_struct_name(&name) {
                    return Err(WriteError::new(WriteErrorKind::BadName(name)));
                }
                self.w.put(&name)?;
                self.named = Some(true);
                Ok(())
            }
            Some(true) => {
                self.w.next = Next::NamedBody;
                let result = value.serialize(&mut *self.w);
                self.w.next = Next::Plain;
                result
            }
        }
    }

    fn end(self) -> Result<(), WriteError> {
        if self.named.is_some() {
            return Ok(());
        }
        Compound::end(self, true)
    }
}

impl<W: fmt::Write + ?Sized> SerializeTupleStruct for Compound<'_, '_, W> {
    type Ok = ();
    type Error = WriteError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), WriteError> {
        self.element(value)
    }

    fn end(self) -> Result<(), WriteError> {
        Compound::end(self, false)
    }
}

impl<W: fmt::Write + ?Sized> SerializeTupleVariant for Compound<'_, '_, W> {
    type Ok = ();
    type Error = WriteError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), WriteError> {
        self.element(value)
    }

    fn end(self) -> Result<(), WriteError> {
        Compound::end(self, false)
    }
}

impl<W: fmt::Write + ?Sized> SerializeMap for Compound<'_, '_, W> {
    type Ok = ();
    type Error = WriteError;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), WriteError> {
        self.before()?;
        match self.keys {
            Keys::Value => key.serialize(&mut *self.w).map_err(|e| e.within(Step::Key)),
            Keys::Name => {
                let name = key.serialize(TextOnly)?;
                checked_name(&name)?;
                self.w.put(&name)
            }
        }
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), WriteError> {
        self.w.colon()?;
        value.serialize(&mut *self.w)?;
        self.after()
    }

    fn end(self) -> Result<(), WriteError> {
        Compound::end(self, false)
    }
}

impl<W: fmt::Write + ?Sized> SerializeStruct for Compound<'_, '_, W> {
    type Ok = ();
    type Error = WriteError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), WriteError> {
        self.field(key, value)
    }

    fn end(self) -> Result<(), WriteError> {
        Compound::end(self, false)
    }
}

impl<W: fmt::Write + ?Sized> SerializeStructVariant for Compound<'_, '_, W> {
    type Ok = ();
    type Error = WriteError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), WriteError> {
        self.field(key, value)
    }

    fn end(self) -> Result<(), WriteError> {
        Compound::end(self, false)
    }
}

/// A serializer that takes a string alone: a `Raw`'s text, a `Value::Named`'s name, a named body's key.
struct TextOnly;

fn not_text() -> WriteError {
    WriteError::new(WriteErrorKind::Custom("expected a text".to_string()))
}

impl Serializer for TextOnly {
    type Ok = String;
    type Error = WriteError;
    type SerializeSeq = Impossible<String, WriteError>;
    type SerializeTuple = Impossible<String, WriteError>;
    type SerializeTupleStruct = Impossible<String, WriteError>;
    type SerializeTupleVariant = Impossible<String, WriteError>;
    type SerializeMap = Impossible<String, WriteError>;
    type SerializeStruct = Impossible<String, WriteError>;
    type SerializeStructVariant = Impossible<String, WriteError>;

    fn serialize_str(self, v: &str) -> Result<String, WriteError> {
        Ok(v.to_string())
    }

    fn serialize_bool(self, _: bool) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_i8(self, _: i8) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_i16(self, _: i16) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_i32(self, _: i32) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_i64(self, _: i64) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_u8(self, _: u8) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_u16(self, _: u16) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_u32(self, _: u32) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_u64(self, _: u64) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_f32(self, _: f32) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_f64(self, _: f64) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_char(self, _: char) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_none(self) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_some<T: ?Sized + Serialize>(self, _: &T) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_unit(self) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_unit_variant(self, _: &'static str, _: u32, _: &'static str) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: &T,
    ) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<String, WriteError> {
        Err(not_text())
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, WriteError> {
        Err(not_text())
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, WriteError> {
        Err(not_text())
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, WriteError> {
        Err(not_text())
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, WriteError> {
        Err(not_text())
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, WriteError> {
        Err(not_text())
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self::SerializeStruct, WriteError> {
        Err(not_text())
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, WriteError> {
        Err(not_text())
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Entries.

/// One entry of a `.scaffold` file to write. Its parts and overwrites are texts, each beginning with its part's name,
/// as `part_to_string` writes them or as a read kept them. An empty list and a `false` are left out of the text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewEntry {
    pub id: String,
    pub from: Option<String>,
    pub is_abstract: bool,
    pub with: Vec<String>,
    pub drop: Vec<String>,
    pub parts: Vec<String>,
    pub overwrites: Vec<String>,
}

impl NewEntry {
    /// An entry with `id` and nothing else.
    pub fn new(id: impl Into<String>) -> Self {
        Self { id: id.into(), ..Self::default() }
    }

    /// The entry starting from `parent`, with `parent_parts` its parent's flattened parts and `parts` the parts it
    /// should flatten to: written as the parts that differ, as `differences` finds them.
    ///
    /// # Errors
    ///
    /// As `differences`.
    pub fn from_parent(
        id: impl Into<String>,
        parent: impl Into<String>,
        parent_parts: &[&str],
        parts: &[&str],
    ) -> Result<Self, WriteError> {
        let d = differences(parent_parts, parts)?;
        Ok(Self {
            id: id.into(),
            from: Some(parent.into()),
            drop: d.drop,
            parts: d.parts,
            overwrites: d.overwrites,
            ..Self::default()
        })
    }
}

/// `entry` as one line of a file, `(id: "..", ..)`, with no comma after it. Its parts and overwrites are written as
/// their texts are, so a part written in `Style::pretty` spreads the line over several.
///
/// # Errors
///
/// `WriteErrorKind::BadPart` for a part or overwrite whose text does not begin with a name; `Fmt` when `out` refuses.
pub fn write_entry<W: fmt::Write + ?Sized>(out: &mut W, entry: &NewEntry) -> Result<(), WriteError> {
    let style = Style::line();
    let mut w = Writer::new(out, &style, 1);
    w.put("(id: ")?;
    w.quoted(&entry.id, '"')?;
    if let Some(from) = &entry.from {
        w.put(", from: ")?;
        w.quoted(from, '"')?;
    }
    if entry.is_abstract {
        w.put(", abstract: true")?;
    }
    for (field, list) in [("with", &entry.with), ("drop", &entry.drop)] {
        if list.is_empty() {
            continue;
        }
        w.put(", ")?;
        w.put(field)?;
        w.put(": [")?;
        for (i, name) in list.iter().enumerate() {
            if i > 0 {
                w.put(", ")?;
            }
            w.quoted(name, '"')?;
        }
        w.put_char(']')?;
    }
    for (field, list) in [("parts", &entry.parts), ("overwrites", &entry.overwrites)] {
        if list.is_empty() {
            continue;
        }
        w.put(", ")?;
        w.put(field)?;
        w.put(": [")?;
        for (i, part) in list.iter().enumerate() {
            if name_of(part).is_none() {
                return Err(WriteError::new(WriteErrorKind::BadPart(part.clone()))
                    .within(Step::Field(entry.id.clone())));
            }
            if i > 0 {
                w.put(", ")?;
            }
            w.put(part)?;
        }
        w.put_char(']')?;
    }
    w.put_char(')')
}

/// `entries` as a whole file: `[`, each entry on its own line, indented four spaces and ending in a comma, then `]` and
/// a newline.
///
/// ```
/// use scofflaw::{NewEntry, Style, part_to_string, write_entries};
///
/// #[derive(serde::Serialize)]
/// struct Health {
///     hp: u32,
///     max: u32,
/// }
///
/// let style = Style::line();
/// let mut orc = NewEntry::new("orc");
/// orc.parts = vec![part_to_string(&Health { hp: 9, max: 9 }, &style)?, r#"Name("orc")"#.to_string()];
/// let hurt = part_to_string(&Health { hp: 3, max: 9 }, &style)?;
/// let wounded = NewEntry::from_parent("orc 7", "orc", &["Health(hp: 9, max: 9)", r#"Name("orc")"#], &[&hurt, r#"Name("orc")"#])?;
///
/// let mut file = String::new();
/// write_entries(&mut file, [&orc, &wounded])?;
/// assert_eq!(file, r#"[
///     (id: "orc", parts: [Health(hp: 9, max: 9), Name("orc")]),
///     (id: "orc 7", from: "orc", overwrites: [Health(hp: 3)]),
/// ]
/// "#);
/// # Ok::<(), scofflaw::WriteError>(())
/// ```
///
/// # Errors
///
/// As `write_entry`.
pub fn write_entries<'e, W: fmt::Write + ?Sized>(
    out: &mut W,
    entries: impl IntoIterator<Item = &'e NewEntry>,
) -> Result<(), WriteError> {
    out.write_str("[\n")?;
    for entry in entries {
        out.write_str("    ")?;
        write_entry(out, entry)?;
        out.write_str(",\n")?;
    }
    out.write_str("]\n")?;
    Ok(())
}

/// What a child entry writes to flatten to its parts from its parent's: the parts it adds or replaces whole, the
/// fields it overwrites, and the names it drops. Each is a list of texts as an entry holds them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Differences {
    pub parts: Vec<String>,
    pub overwrites: Vec<String>,
    pub drop: Vec<String>,
}

/// What a child that starts from `parent` must write to flatten to `child`. A part the parent has the same (its value
/// equal, as `Value` reads it) is left out; one whose fields differ, with the same fields, is an overwrite of the
/// fields that differ (`Health(hp: 3)`), keeping their text as `child` writes it (a tuple part has no named fields, so
/// it is written whole); any other changed
/// part is written whole, as are the parts the parent has not; and a part the parent has that `child` has not is
/// dropped by name.
///
/// The child flattens to `child`'s parts, with one difference in order: a part written whole moves to the end, after
/// the parent's, in `child`'s order (docs/FORMAT.md). Overwrites keep a part where it stands.
///
/// # Errors
///
/// `WriteErrorKind::BadPart` for a text with no name, or a name twice in one list.
pub fn differences(parent: &[&str], child: &[&str]) -> Result<Differences, WriteError> {
    let parent = named(parent)?;
    let child = named(child)?;
    let mut out = Differences::default();
    for (name, _) in &parent {
        if !child.iter().any(|(n, _)| n == name) {
            out.drop.push((*name).to_string());
        }
    }
    for (name, text) in &child {
        match parent.iter().find(|(n, _)| n == name) {
            None => out.parts.push((*text).to_string()),
            Some((_, was)) => {
                if same(was, text) {
                    continue;
                }
                match field_overwrite(name, was, text) {
                    Some(overwrite) => out.overwrites.push(overwrite),
                    None => out.parts.push((*text).to_string()),
                }
            }
        }
    }
    Ok(out)
}

/// Each text with its name; a text with none, or a name twice, refused.
fn named<'t>(texts: &[&'t str]) -> Result<Vec<(&'t str, &'t str)>, WriteError> {
    let mut out: Vec<(&str, &str)> = Vec::with_capacity(texts.len());
    for text in texts {
        let Some(name) = name_of(text) else {
            return Err(WriteError::new(WriteErrorKind::BadPart((*text).to_string())));
        };
        if out.iter().any(|(n, _)| *n == name) {
            return Err(WriteError::new(WriteErrorKind::BadPart((*text).to_string())));
        }
        out.push((name, text));
    }
    Ok(out)
}

/// Whether two texts are the same value: equal texts, or equal as `Value` reads them. A text that does not read is the
/// same only as itself.
fn same(a: &str, b: &str) -> bool {
    a == b
        || matches!(
            (crate::from_str::<Value>(a), crate::from_str::<Value>(b)),
            (Ok(a), Ok(b)) if a == b
        )
}

/// `Name(f: v, ..)` of the named fields of `now` that differ from `was`, when the two have the same named fields in the
/// same order and at least one differs; `None` otherwise, and for a tuple part, which an overwrite cannot patch.
fn field_overwrite(name: &str, was: &str, now: &str) -> Option<String> {
    let was_fields = named_fields(was).ok()?;
    let now_fields = named_fields(now).ok()?;
    if was_fields.is_empty() || was_fields.len() != now_fields.len() {
        return None;
    }
    let mut out = String::from(name);
    out.push('(');
    let mut any = false;
    for ((was_name, was_value), (now_name, now_value)) in was_fields.iter().zip(&now_fields) {
        if was_name != now_name {
            return None;
        }
        if same(was_value, now_value) {
            continue;
        }
        if any {
            out.push_str(", ");
        }
        out.push_str(now_name);
        out.push_str(": ");
        out.push_str(now_value);
        any = true;
    }
    out.push(')');
    any.then_some(out)
}

// ---------------------------------------------------------------------------------------------------------------
// The crate's own types.

impl Serialize for crate::Raw {
    /// The text as it was read: this writer writes it as it is, its brackets counted where it stands. Any other
    /// serializer sees a newtype struct holding the text as a string.
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_newtype_struct(RAW_TOKEN, self.text())
    }
}

impl Serialize for Value {
    /// The value as the text it was read from, but for what the tree does not keep (the module's doc). Any other
    /// serializer sees a `Named` as a newtype struct holding the pair `(name, body)`.
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Unit => s.serialize_unit(),
            Self::Bool(b) => s.serialize_bool(*b),
            Self::Int(int) => {
                let v = int.to_i128();
                if let Ok(v) = i64::try_from(v) {
                    s.serialize_i64(v)
                } else if let Ok(v) = u64::try_from(v) {
                    s.serialize_u64(v)
                } else {
                    s.serialize_i128(v)
                }
            }
            Self::Float(float) => s.serialize_f64(float.to_f64()),
            Self::Char(c) => s.serialize_char(*c),
            Self::String(text) => s.serialize_str(text),
            Self::Option(None) => s.serialize_none(),
            Self::Option(Some(v)) => s.serialize_some(v),
            Self::Seq(items) => s.collect_seq(items),
            Self::Map(entries) => s.collect_map(entries.iter().map(|(k, v)| (k, v))),
            Self::Named(name, body) => s.serialize_newtype_struct(NAMED_TOKEN, &(name.as_str(), Body(body))),
        }
    }
}

/// A `Named`'s body: the unit, a map of fields or a list of elements as they are, anything else as a list of one.
struct Body<'v>(&'v Value);

impl Serialize for Body<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Value::Unit | Value::Map(_) | Value::Seq(_) => self.0.serialize(s),
            other => s.collect_seq([other]),
        }
    }
}
