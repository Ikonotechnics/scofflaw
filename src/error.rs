//! The decoder's error: what went wrong, where, and the text it went wrong at (docs/SPEC.md).
//! Every text that quotes input goes through `quote`.

use std::fmt;

use crate::PartAt;
use crate::origins::Word;
use crate::quote::quote;

/// A position in a text: line and column from 1, the column in characters, and the byte offset from the text's start
/// (docs/SPEC.md, Spans). Its three fields are all it will hold: it is made and matched whole outside the crate, and
/// is not marked `non_exhaustive`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub line: u32,
    pub column: u32,
    pub offset: u32,
}

/// A line and column in a text, counted as `Span` counts them, with no byte offset: where a captured part's first
/// character stands in its file, as the file scan keeps it (`raw::Part`, `flatten::Written`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LineColumn {
    pub(crate) line: u32,
    pub(crate) column: u32,
}

/// A text's first character: line 1, column 1, offset 0. Where `TooLong` stands (`de::too_long_at_start`), and where an
/// unplaced error stands in the text of the part it is placed in (`Error::placed`).
pub(crate) const TEXT_START: Span = Span { line: 1, column: 1, offset: 0 };

impl Span {
    /// The span's line and column, its offset left off.
    pub(crate) fn line_column(self) -> LineColumn {
        LineColumn { line: self.line, column: self.column }
    }
}

/// A form RON 0.10.1 reads that scofflaw's subset refuses, by its name in docs/SPEC.md's Departures table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Departure {
    RawString,
    ByteString,
    Base64Bytes,
    ByteChar,
    BinaryInt,
    OctalInt,
    TypeSuffix,
    Underscore,
    InfNan,
    Extension,
    TooDeep,
    RawIdent,
    NonAsciiIdent,
    HexEscape,
    OddSpace,
    BareDot,
    LeadingZero,
    BareQuoteChar,
}

/// What went wrong. `Refused` is a departure, the one kind the differential fuzz takes as agreement when RON accepts
///.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    Refused(Departure),
    /// A token of the wrong kind for its place; the text names what the place wants.
    Expected(&'static str),
    /// A character that begins no token here, or text the grammar has no form for: its first character; or a struct's
    /// name that is not the type's: that name; or a number's text that parses as no float: that text (a guard no text
    /// reaches, as every number the lexer makes parses at both widths).
    Unexpected(String),
    /// The text ended inside a form.
    Eof,
    /// A whole number out of its type's range.
    NumberRange,
    /// serde's own refusal after a well-formed read.
    Custom(String),
    /// A text longer than `u32::MAX` bytes, refused before it is read: a span's offset is a `u32` (docs/SPEC.md, Spans).
    TooLong,
}

/// Where an error stands: in the text decoded, in a file, or in a part an overwrite rewrote.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum At {
    Text(Span),
    File {
        file: Word,
        line: u32,
        column: u32,
    },
    Rewritten {
        file: Word,
        by: Word,
        span: Span,
    },
    /// In a `Value` decoded into a type: a tree has no text, so no line or column (`Error::line` and `Error::column`
    /// answer `None`).
    Tree,
    /// Nowhere yet: serde made the error (`de::Error::custom`) and nothing has placed it. The deserializer places every
    /// such error at the token it was reading, and a tree's decode in the tree, so an error stands here only when a caller
    /// made it by `serde::de::Error::custom` outside a decode, or `get` made it for a type serde gives no part name. It
    /// has no line or column; it is shown as `line 0, column 0`.
    Unplaced,
}

/// A decode error. `near` is the text at the error, at most a short run of it; it is quoted when shown.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Error {
    pub kind: ErrorKind,
    pub at: At,
    pub near: String,
}

impl Error {
    pub(crate) fn new(kind: ErrorKind, span: Span, near: String) -> Self {
        Self { kind, at: At::Text(span), near }
    }

    /// Whether the error has no place yet: serde made it (`de::Error::custom`).
    pub(crate) fn is_unplaced(&self) -> bool {
        matches!(self.at, At::Unplaced)
    }

    /// An error of `kind` in a `Value` tree.
    pub(crate) fn in_tree(kind: ErrorKind) -> Self {
        Self { kind, at: At::Tree, near: String::new() }
    }

    /// This error, read from the text of a part `file` wrote, placed where that text stands: in the
    /// file, its line and column moved by the text's start there (on the text's first line the column moves too, on a
    /// later one only the line), or in the text an overwrite or a stack in `by` rewrote, as it stands. An unplaced error
    /// (`At::Unplaced`, one a caller made) stands at the part's first character, so in its file at the part's start, as
    /// at the base, and in a rewritten text at its line 1, column 1. Any other error not placed in a text is
    /// left as it is.
    pub(crate) fn placed(self, file: &str, part_at: &PartAt) -> Self {
        let span = match self.at {
            At::Text(span) => span,
            At::Unplaced => TEXT_START,
            _ => return self,
        };
        let at = match part_at {
            PartAt::File { line, column } => {
                let below = span.line.saturating_sub(1);
                At::File {
                    file: Word::from(file),
                    line: line.saturating_add(below),
                    column: if below == 0 {
                        column.saturating_add(span.column.saturating_sub(1))
                    } else {
                        span.column
                    },
                }
            }
            PartAt::Rewritten { by } => At::Rewritten { file: Word::from(file), by: by.clone(), span },
        };
        Self { at, ..self }
    }

    /// The error's line: in its file when it is placed in one, else in the text decoded; `None` for an error with no
    /// text to stand in, `At::Tree` and `At::Unplaced`.
    pub fn line(&self) -> Option<u32> {
        match &self.at {
            At::Text(span) | At::Rewritten { span, .. } => Some(span.line),
            At::File { line, .. } => Some(*line),
            At::Unplaced | At::Tree => None,
        }
    }

    /// The error's column, counted as `line` is; `None` where `line` is.
    pub fn column(&self) -> Option<u32> {
        match &self.at {
            At::Text(span) | At::Rewritten { span, .. } => Some(span.column),
            At::File { column, .. } => Some(*column),
            At::Unplaced | At::Tree => None,
        }
    }
}

impl fmt::Display for Departure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(d) => {
                write!(f, "{d} is outside scofflaw's subset of RON (docs/SPEC.md, Departures)")
            }
            Self::Expected(what) => write!(f, "expected {what}"),
            Self::Unexpected(text) => write!(f, "unexpected `{}`", quote(text)),
            Self::Eof => f.write_str("the text ended inside a value"),
            Self::NumberRange => f.write_str("a number out of its type's range"),
            Self::Custom(text) => f.write_str(&quote(text)),
            Self::TooLong => {
                write!(
                    f,
                    "the text is longer than {} bytes, the most scofflaw reads (docs/SPEC.md, Spans)",
                    crate::de::TEXT_LIMIT
                )
            }
        }
    }
}

impl fmt::Display for At {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(span) => write!(f, "line {}, column {}", span.line, span.column),
            Self::File { file, line, column } => write!(f, "{}, line {line}, column {column}", quote(file)),
            Self::Rewritten { file, by, span } => write!(
                f,
                "line {}, column {} of a part {} wrote, as an overwrite or a stack in {} rewrote it",
                span.line,
                span.column,
                quote(file),
                quote(by)
            ),
            Self::Tree => f.write_str("in a `scofflaw::Value`"),
            // As an unplaced error has always shown: no line is 0, so this names no place in a text.
            Self::Unplaced => f.write_str("line 0, column 0"),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.at, self.kind)?;
        if !self.near.is_empty() {
            write!(f, ", near `{}`", quote(&self.near))?;
        }
        Ok(())
    }
}

impl std::error::Error for Error {}

impl serde::de::Error for Error {
    /// serde's refusal, unplaced (`At::Unplaced`): the deserializer places it at the token it was reading.
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self { kind: ErrorKind::Custom(msg.to_string()), at: At::Unplaced, near: String::new() }
    }
}

/// The decoder's error as the lexer and the deserializer carry it: boxed, so a token's `Result`, and every `Result` a
/// read passes up, holds one pointer for its error and not the whole `Error` (measured against the 50% line).
/// It leaves the library as the `Error` it holds (`de::from_str_seed`, `lex::lex_for_tests`), so no caller ever sees
/// it.
#[derive(Debug)]
pub(crate) struct Fault(Box<Error>);

// A `Fault` is one pointer: a field added to it unboxed would undo what it is for.
const _: () = assert!(size_of::<Fault>() == size_of::<usize>());

impl Fault {
    /// The error held.
    pub(crate) fn into_inner(self) -> Error {
        *self.0
    }
}

impl From<Error> for Fault {
    fn from(e: Error) -> Self {
        Self(Box::new(e))
    }
}

impl std::ops::Deref for Fault {
    type Target = Error;

    fn deref(&self) -> &Error {
        &self.0
    }
}

impl std::ops::DerefMut for Fault {
    fn deref_mut(&mut self) -> &mut Error {
        &mut self.0
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&*self.0, f)
    }
}

impl std::error::Error for Fault {}

impl serde::de::Error for Fault {
    /// serde's refusal, unplaced, as `Error::custom` makes it.
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self::from(<Error as serde::de::Error>::custom(msg))
    }
}
