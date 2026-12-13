//! `Raw`, a value kept as its text: it takes the place of RON's `RawValue`.
//!
//! A type holding a `Raw` field is read by scofflaw's reader alone. `Raw::deserialize` asks for a newtype struct named
//! `RAW_TOKEN`, as RON's `RawValue` asks for its own token; scofflaw's reader then reads the value in full, refusing it
//! where a read one is refused and counting its brackets (docs/SPEC.md, P-depth-limit), and hands over the text from
//! its first token to its last, with no whitespace or comment around it, and where that text starts. Any other
//! deserializer, a `Value` among them, is refused.

use std::fmt;
use std::sync::Arc;

use serde::de::value::{BorrowedStrDeserializer, U32Deserializer};
use serde::de::{self, Deserialize, DeserializeOwned, DeserializeSeed, Deserializer, SeqAccess, Visitor};

use crate::de::from_str_at;
use crate::error::{Error, LineColumn, Span};

/// The newtype name a `Raw` asks for.
pub(crate) const RAW_TOKEN: &str = "$scofflaw::private::Raw";

/// A value's text and where it starts: the byte offset of its first character in the text the read was given.
/// That text is the file for `from_str` of a whole file; for `from_part` it is the part's text, not its file,
/// whether the part stands in its file or an overwrite rewrote it, since a part keeps its line and column in its file
/// but no byte offset there (`PartAt`); and for `Raw::decode` it is the text the decoded `Raw` was captured from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raw {
    text: Arc<str>,
    start: u32,
}

impl Raw {
    /// The value's text, from its first token to its last.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The byte offset of the text's first character in the text the read was given, as the type's doc says. `Some`
    /// for every `Raw`: a text past `u32::MAX` bytes is refused before it is read (`ErrorKind::TooLong`), so no offset
    /// overflows into `None`.
    pub fn start(&self) -> Option<u32> {
        Some(self.start)
    }

    /// The text decoded as `T`. Its errors are placed in the text; a `Raw` captured inside it starts where it stands
    /// in the text this one was captured from.
    ///
    /// # Errors
    ///
    /// As `scofflaw::from_str`.
    pub fn decode<T: DeserializeOwned>(&self) -> Result<T, Error> {
        from_str_at(&self.text, self.start)
    }
}

/// A capture handed to a visitor: where it starts (`Raw::start`), its text, then its line and column in the text read
/// (`span`'s, its offset left off). `Raw` takes the first two; the file scan's `Part` takes the text and the line and
/// column, where a part stands in its file.
pub(crate) fn capture<'de, V: Visitor<'de>>(
    visitor: V,
    start: u32,
    text: &'de str,
    span: Span,
) -> Result<V::Value, Error> {
    visitor.visit_seq(Capture {
        start: Some(start),
        text: Some(text),
        place: [Some(span.line), Some(span.column)],
    })
}

struct Capture<'de> {
    start: Option<u32>,
    text: Option<&'de str>,
    /// The capture's line, then its column.
    place: [Option<u32>; 2],
}

impl<'de> SeqAccess<'de> for Capture<'de> {
    type Error = Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(&mut self, seed: T) -> Result<Option<T::Value>, Error> {
        if let Some(start) = self.start.take() {
            return seed.deserialize(U32Deserializer::<Error>::new(start)).map(Some);
        }
        if let Some(text) = self.text.take() {
            return seed.deserialize(BorrowedStrDeserializer::new(text)).map(Some);
        }
        match self.place.iter_mut().find_map(Option::take) {
            Some(at) => seed.deserialize(U32Deserializer::<Error>::new(at)).map(Some),
            None => Ok(None),
        }
    }
}

/// A capture's text, into shared storage.
struct Text;

impl<'de> DeserializeSeed<'de> for Text {
    type Value = Arc<str>;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Arc<str>, D::Error> {
        struct TextVisitor;
        impl Visitor<'_> for TextVisitor {
            type Value = Arc<str>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a captured text")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Arc<str>, E> {
                Ok(Arc::from(v))
            }
        }
        d.deserialize_str(TextVisitor)
    }
}

struct RawVisitor;

impl<'de> Visitor<'de> for RawVisitor {
    type Value = Raw;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a value kept as text, which only scofflaw's own reader captures")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Raw, A::Error> {
        let start: u32 = seq.next_element()?.ok_or_else(|| de::Error::invalid_length(0, &self))?;
        let text = seq.next_element_seed(Text)?.ok_or_else(|| de::Error::invalid_length(1, &self))?;
        Ok(Raw { text, start })
    }
}

impl<'de> Deserialize<'de> for Raw {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_newtype_struct(RAW_TOKEN, RawVisitor)
    }
}

/// The newtype name a `Part` asks for.
pub(crate) const PART_TOKEN: &str = "$scofflaw::private::Part";

/// A value's text borrowed from the text read, captured by finding its end alone (`ends::part_end`): nothing
/// in it is refused and its brackets are not counted, since its decode reads it in full from its depth in its file
///. It carries the line and column it starts at in that text (`start`), its byte start left off: how the file
/// scan keeps each part and overwrite (`scan.rs`). A value whose end cannot be found (an unclosed string, char, block
/// comment or bracket) is read in full as a `Raw` is, so its file faults where the lexer refuses it.
pub(crate) struct Part<'a> {
    pub(crate) text: &'a str,
    pub(crate) start: LineColumn,
}

struct PartVisitor<'a>(std::marker::PhantomData<&'a str>);

impl<'de: 'a, 'a> Visitor<'de> for PartVisitor<'a> {
    type Value = Part<'a>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a value kept as text, which only scofflaw's own reader captures")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Part<'a>, A::Error> {
        seq.next_element::<de::IgnoredAny>()?.ok_or_else(|| de::Error::invalid_length(0, &self))?;
        let text: &'de str = seq.next_element()?.ok_or_else(|| de::Error::invalid_length(1, &self))?;
        let line = seq.next_element()?.ok_or_else(|| de::Error::invalid_length(2, &self))?;
        let column = seq.next_element()?.ok_or_else(|| de::Error::invalid_length(3, &self))?;
        Ok(Part { text, start: LineColumn { line, column } })
    }
}

impl<'de: 'a, 'a> Deserialize<'de> for Part<'a> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_newtype_struct(PART_TOKEN, PartVisitor(std::marker::PhantomData))
    }
}
