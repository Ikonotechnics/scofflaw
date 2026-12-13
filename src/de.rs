//! The serde `Deserializer` on the lexer (docs/SPEC.md, Compounds and "Reading rules the
//! grammar does not carry"). It reads as RON 0.10.1's `de/mod.rs` reads with no extension enabled, which is the only way
//! the subset reads: every `#![enable(..)]` is refused before a value (decision S9), so RON's `newtype_variant` and
//! `implicit_some` paths never run here.
//!
//! RON 0.10.1 also gives serde's private `Content` buffer and its tag key a shape of their own (`de/mod.rs` 26-27,
//! 171-201, 855-856, 881-886), found by comparing `std::any::type_name` with `serde::__private::de::content::..`. From
//! serde 1.0.225 (PR #2980) the private module carries its version in its name (`serde-1.0.229/src/lib.rs` 258-259
//! includes it from the build), so neither name matches and RON reads `untagged`, `flatten` and internally tagged
//! enums as it reads any other value; the corpus's RON-written cases `untagged_named_struct` (`Rec(a: 3)` is
//! `Rec { a: 3 }`) and `internally_tagged_a` (a bare-word tag reads) witness it. This reader has no such path. A
//! `flatten` map is still told from a plain one by its visitor's `expecting` text, as RON tells it (`de/mod.rs`
//! 673-695).
//!
//! Depth is the lexer's (docs/SPEC.md, P-depth-limit): every bracket opens through it, so the 129th refuses wherever it
//! stands, and a value read only to be skipped or captured in full (`skip_value`, by `skip_any`) counts the same. A
//! part captured by its end alone (`part_value`) counts nothing here; its decode counts it from its depth in its file
//! (`from_part`).
//!
//! Two readers ask for more than serde's plain calls carry: the `Value` tree's visitor, known by its
//! `expecting` text, is offered names, a float's two widths and `-0` (`value.rs`), and `Raw` is offered its text and
//! start through its own newtype name (`raw.rs`).

use std::borrow::Cow;
use std::fmt;

use serde::de::value::BorrowedStrDeserializer;
use serde::de::{self, DeserializeOwned, DeserializeSeed, Visitor};

use crate::ends::{odd_space_len, part_end, past_odd_spaces, skip};
use crate::error::{At, Departure, Error, ErrorKind, Fault, TEXT_START};
use crate::lex::{INF_NAN, Int, Lexer, Lines, PART_DEPTH, Token, span_at};
use crate::raw::{PART_TOKEN, RAW_TOKEN, capture};
use crate::value::{self, Float};

/// A value of type `T` from `text`: the whole text one value, with nothing after it but whitespace and comments.
///
/// # Errors
///
/// The first fault in the text, placed by line and column (docs/SPEC.md, Spans): a departure refused by name, a token
/// of the wrong kind, a number out of range, the text's end inside a form, text after the value, or serde's own
/// refusal (an unknown field, a missing one) at the place the read stood. A text longer than `u32::MAX` bytes is
/// `TooLong`, before any of it is read.
pub fn from_str<T: DeserializeOwned>(text: &str) -> Result<T, Error> {
    from_str_at(text, 0)
}

/// A value of type `T` from a part's text: the whole text one value, read as `from_str` reads it, but counted from the
/// depth a part starts at in its file. A file's part stands inside three brackets (its list, its entry, and
/// `parts: [` or `overwrites: [`), so its lexer opens with `PART_DEPTH` of them counted: a part refused as `TooDeep` here
/// is refused at the bracket its file would refuse, and a closer the part did not open is `Unexpected`.
///
/// # Errors
///
/// As `from_str`, with `TooDeep` at the part's 126th bracket open at once.
pub fn from_part<T: DeserializeOwned>(text: &str) -> Result<T, Error> {
    read_seed(Deserializer::nested(text, 0, PART_DEPTH), std::marker::PhantomData::<T>)
}

/// The most bytes a text read may hold: every span's offset and every `Raw::start` is a `u32` (docs/SPEC.md, Spans).
pub(crate) const TEXT_LIMIT: u32 = u32::MAX;

/// Whether a text of `len` bytes is past `TEXT_LIMIT`, by its length alone. Every public entry that counts spans in a
/// text asks before reading it: `from_str`, `from_part` and `Raw::decode` by `read_seed`, which the file scan's derived
/// read reaches too; the file reads `read`, `read_owned`, `origins_of`, `origins_all` and `reread` by `read_with` in
/// `lib.rs`, for every file within `Limits::file_bytes` before anything scans it (a file past that gets the size fault
/// alone, and is not asked); and the testing feature's `lex_for_tests`,
/// `first_token_for_tests`, `spans_for_tests` and `scan_paths_for_tests`, each first. The other entries that take text
/// (`fields`' functions, `part_end_for_tests`, `name_of_for_tests`, `quote`) count no span.
pub(crate) fn too_long(len: usize) -> bool {
    // A `usize` narrower than a `u32` holds no length past the limit.
    usize::try_from(TEXT_LIMIT).is_ok_and(|limit| len > limit)
}

/// The refusal of a capture whose text is short but whose start (its `base` plus its offset) is past `TEXT_LIMIT`: a
/// guard no read reaches, as a `Raw`'s base and its text's length sum to an offset in the text it was captured from.
const START_PAST_LIMIT: &str = "a captured value's start is past u32::MAX, the most a span's offset holds";

/// `TooLong` for a text past `TEXT_LIMIT`, placed at its start; nothing of the text is read.
pub(crate) fn check_len(text: &str) -> Result<(), Error> {
    if too_long(text.len()) {
        return Err(too_long_at_start());
    }
    Ok(())
}

/// The `TooLong` error, at the text's start (`TEXT_START`), as nothing of a text past `TEXT_LIMIT` is read: the one
/// place it is built, read by `check_len` and by the capture guard in `deserialize_newtype_struct`.
fn too_long_at_start() -> Error {
    Error::new(ErrorKind::TooLong, TEXT_START, String::new())
}

/// A value of type `T` from `text`: a `Raw` captured inside starts at `base` plus its offset in `text`, so the base a
/// `Raw` is decoded from carries its captures' starts into the text that `Raw` was captured from.
pub(crate) fn from_str_at<T: DeserializeOwned>(text: &str, base: u32) -> Result<T, Error> {
    from_str_seed(text, base, std::marker::PhantomData::<T>)
}

/// What `seed` reads from `text`, which may borrow from it: the whole text one value, as `from_str_at` reads it. The
/// file scan reads a file's entry list so (`scan.rs`), its names and part texts borrowed from the file.
pub(crate) fn from_str_seed<'a, S: DeserializeSeed<'a>>(
    text: &'a str,
    base: u32,
    seed: S,
) -> Result<S::Value, Error> {
    read_seed(Deserializer::new(text, base), seed)
}

/// What `seed` reads from the whole text `de` reads, as `from_str_seed` and `from_part` read it.
fn read_seed<'a, S: DeserializeSeed<'a>>(mut de: Deserializer<'a>, seed: S) -> Result<S::Value, Error> {
    let text = de.text();
    check_len(text)?;
    let start = de.start().map_err(Fault::into_inner)?;
    let value = seed.deserialize(&mut de).map_err(|e| place(e, text, start).into_inner())?;
    de.end().map_err(Fault::into_inner)?;
    Ok(value)
}

/// The deserializer: the lexer, the one token it has read ahead, and where serde's own refusals are placed.
pub(crate) struct Deserializer<'a> {
    lex: Lexer<'a>,
    peeked: Option<(Token<'a>, usize)>,
    /// Where the peeked token ends, as a byte offset.
    peeked_end: usize,
    /// Where the last token taken ends, as a byte offset: a captured value's text runs to here.
    taken_end: usize,
    /// What a captured `Raw`'s start counts from: 0 for a text read whole (`from_str`, `from_part`, the file scan),
    /// and for `Raw::decode` that `Raw`'s own start.
    base: u32,
    /// Where a visitor's refusal after a map or sequence read is placed, as a byte offset: the last key read, or the
    /// closer met (a doubled field at its name, a missing one at the `)`; `corpus/README.md`, Custom).
    mark: usize,
    /// The line and column of each captured value, counted on through the text (`Lines`).
    lines: Lines,
}

/// `e` placed at byte `pos` of `text` unless it already has a place: the one place a refusal serde made is counted
/// into a line and column.
fn place(mut e: Fault, text: &str, pos: usize) -> Fault {
    if e.is_unplaced() {
        e.at = At::Text(span_at(text, pos));
    }
    e
}

/// `result`'s error placed at byte `pos` of `text` unless it already has a place.
fn place_err<T>(text: &str, result: Result<T, Fault>, pos: usize) -> Result<T, Fault> {
    result.map_err(|e| place(e, text, pos))
}

/// The brackets as the lexer reports them.
const PAREN: u8 = b'(';
const PAREN_CLOSE: u8 = b')';
const SQUARE: u8 = b'[';
const SQUARE_CLOSE: u8 = b']';
const BRACE: u8 = b'{';
const BRACE_CLOSE: u8 = b'}';

impl<'a> Deserializer<'a> {
    pub(crate) fn new(text: &'a str, base: u32) -> Self {
        Self::nested(text, base, 0)
    }

    /// A deserializer whose lexer opens with `floor` brackets counted (`Lexer::nested`).
    pub(crate) fn nested(text: &'a str, base: u32, floor: usize) -> Self {
        Self {
            lex: Lexer::nested(text, floor),
            peeked: None,
            peeked_end: 0,
            taken_end: 0,
            base,
            mark: 0,
            lines: Lines::START,
        }
    }

    /// The whole text read, borrowed from it and not from the deserializer, so it can be taken before a call that
    /// borrows the deserializer.
    fn text(&self) -> &'a str {
        self.lex.text()
    }

    /// The next token, read and kept for the next `take`.
    fn peek(&mut self) -> Result<Option<&(Token<'a>, usize)>, Fault> {
        if self.peeked.is_none() {
            self.peeked = self.lex.next()?;
            self.peeked_end = self.lex.offset();
        }
        Ok(self.peeked.as_ref())
    }

    /// The next token, taken.
    fn take(&mut self) -> Result<Option<(Token<'a>, usize)>, Fault> {
        if self.peeked.is_none() {
            let token = self.lex.next()?;
            self.taken_end = self.lex.offset();
            return Ok(token);
        }
        self.taken_end = self.peeked_end;
        Ok(self.peeked.take())
    }

    /// One whole value read and dropped, refused where a read one is: where its first token starts and its last ends.
    fn skip_value(&mut self) -> Result<(usize, usize), Fault> {
        let start = self.start()?;
        place_err(self.text(), self.skip_any(), start)?;
        Ok((start, self.taken_end))
    }

    /// One whole value stepped over by finding its end alone (`ends::part_end`), nothing in it lexed, refused
    /// or counted, its first token included: where its first token starts and its last ends. Nothing is peeked
    /// here: a part is a list's element after `has_element` or a field's value after its `:`, and neither they nor
    /// `start` lex the token after the trivia. A value whose end cannot be found (an unclosed string, char, block
    /// comment or bracket) is read by `skip_value`, so it faults where the lexer refuses it.
    fn part_value(&mut self) -> Result<(usize, usize), Fault> {
        let start = self.start()?;
        let Some(end) = part_end(self.text(), start) else {
            return self.skip_value();
        };
        self.lex.seek(end);
        self.taken_end = end;
        Ok((start, end))
    }

    /// An untyped value read and dropped: `deserialize_any` as serde's `IgnoredAny` drives it, written out without
    /// serde's visitor, map and sequence calls. Each arm is that read's arm, through the same helpers and
    /// the same errors in the same order, and `mark` moves where the read moves it; `tests/skip.rs` and the
    /// differential hold `from_str::<Raw>` (this) equal to `from_str::<IgnoredAny>` (that read) on every corpus case
    /// and seeded text.
    fn skip_any(&mut self) -> Result<(), Fault> {
        let pos = self.start()?;
        let next = match self.peek()? {
            None => return Err(self.eof()),
            Some((token, _)) => NextValue::of(token),
        };
        match next {
            // A number too: `any_number` refuses no number the lexer made (each such text parses at both widths, so
            // its `Unexpected` never runs), so the read's parse at two widths is left out here.
            NextValue::Bool(_) | NextValue::None | NextValue::Str | NextValue::Char | NextValue::Number => {
                self.take()?;
                Ok(())
            }
            NextValue::Some => self.skip_some(),
            NextValue::InfNan => Err(self.lex.error_at(ErrorKind::Refused(Departure::InfNan), pos)),
            NextValue::Word => {
                self.take()?;
                if self.next_opens(PAREN)? { place_err(self.text(), self.skip_parens(), pos) } else { Ok(()) }
            }
            NextValue::Paren if self.lex.touches(')') => {
                self.take()?;
                self.token()?;
                Ok(())
            }
            NextValue::Paren => place_err(self.text(), self.skip_parens(), pos),
            NextValue::Square => {
                self.open(SQUARE, "`[` to open a list")?;
                self.skip_elements(SQUARE_CLOSE, "`,` or `]` to end the list")
            }
            NextValue::Brace => {
                self.open(BRACE, "`{` to open a map")?;
                let fields = self.skip_fields(false, BRACE_CLOSE);
                place_err(self.text(), fields, self.mark)?;
                self.close(BRACE_CLOSE, false, "`,` or `}` to end the map")
            }
            NextValue::Stray => Err(self.expected("a value", pos)),
        }
    }

    /// `deserialize_option`'s `Some` arm for `skip_any`, the `Some` peeked.
    fn skip_some(&mut self) -> Result<(), Fault> {
        self.take()?;
        self.open(PAREN, "`(` after `Some`")?;
        let inner = self.start()?;
        place_err(self.text(), self.skip_any(), inner)?;
        self.close(PAREN_CLOSE, true, "`)` to end the `Some`")
    }

    /// `any_parens` for `skip_any`: a struct's body when its first token is a field, else a tuple's.
    fn skip_parens(&mut self) -> Result<(), Fault> {
        if self.lex.named_next()? {
            self.open(PAREN, "`(` to open a struct")?;
            let fields = self.skip_fields(true, PAREN_CLOSE);
            place_err(self.text(), fields, self.mark)?;
            self.close(PAREN_CLOSE, false, "`,` or `)` to end the struct")
        } else {
            self.open(PAREN, "`(` to open a tuple")?;
            self.skip_elements(PAREN_CLOSE, "`,` or `)` to end the tuple")
        }
    }

    /// `elements` for `skip_any`: `Elements::next_element_seed` until the closer, then the closer.
    fn skip_elements(&mut self, closer: u8, what: &'static str) -> Result<(), Fault> {
        let items = self.skip_items(closer);
        place_err(self.text(), items, self.mark)?;
        self.close(closer, false, what)
    }

    /// `Elements::next_element_seed` for `skip_any` until the closer, which is left for the caller.
    fn skip_items(&mut self, closer: u8) -> Result<(), Fault> {
        let mut had_comma = true;
        while has_element(self, closer, had_comma)? {
            let start = self.start()?;
            place_err(self.text(), self.skip_any(), start)?;
            had_comma = comma(self)?;
        }
        Ok(())
    }

    /// `Fields::next_key_seed` and `next_value_seed` for `skip_any` until the closer: a struct's keys are identifiers
    /// (`ident_keys`), a map's any value. The closer is left for the caller.
    fn skip_fields(&mut self, ident_keys: bool, closer: u8) -> Result<(), Fault> {
        let mut had_comma = true;
        while has_element(self, closer, had_comma)? {
            let start = self.start()?;
            self.mark = start;
            let key = if ident_keys {
                match self.token()? {
                    (Token::Ident(_), _) => Ok(()),
                    (_, pos) => Err(self.expected("an identifier", pos)),
                }
            } else {
                self.skip_any()
            };
            place_err(self.text(), key, start)?;
            match self.token()? {
                (Token::Colon, _) => {}
                (_, pos) => return Err(self.expected("`:` after the key", pos)),
            }
            let start = self.start()?;
            place_err(self.text(), self.skip_any(), start)?;
            had_comma = comma(self)?;
        }
        Ok(())
    }

    /// The text of the value just skipped, from `start` to `end`.
    fn slice(&self, start: usize, end: usize) -> &'a str {
        self.lex.text().get(start..end).unwrap_or_default()
    }

    /// The tree's number: a float at both widths and `-0` as itself, any other as `any_number` offers it.
    fn tree_number<V: Visitor<'a>>(
        &mut self,
        token: Token<'a>,
        pos: usize,
        visitor: V,
    ) -> Result<V::Value, Fault> {
        match token {
            Token::Int(Int::Neg(0)) => value::visit_negative_zero(visitor).map_err(Fault::from),
            Token::Int(Int::Big(text)) | Token::Float(text) => match Float::from_text(text) {
                Some(float) => value::visit_float(visitor, float).map_err(Fault::from),
                None => Err(self.unexpected(text, pos)),
            },
            token => self.any_number(token, pos, visitor),
        }
    }

    /// The next token, taken; the text's end is `Eof` where a token must stand.
    fn token(&mut self) -> Result<(Token<'a>, usize), Fault> {
        match self.take()? {
            Some(token) => Ok(token),
            None => Err(self.eof()),
        }
    }

    /// Where the next token starts, or the text's end. With no token peeked, the trivia is skipped and the token left
    /// unlexed for its reader (the scan lexes nothing of a part); at the text's end the peek runs, so the end
    /// is refused or placed as it was.
    fn start(&mut self) -> Result<usize, Fault> {
        let end = self.lex.offset();
        if self.peeked.is_none() && self.trivia()?.is_some() {
            return Ok(self.lex.offset());
        }
        Ok(self.peek()?.map_or(end, |(_, pos)| *pos))
    }

    /// Past whitespace and comments, found by bytes as the lexer skips them (`ends::skip`) and the lexer moved there:
    /// the byte the next token starts at, `None` at the text's end. An odd space there with a token after it (past more
    /// odd spaces, whitespace and comments: `past_odd_spaces`) is no fault here. The lexer is left on it, so a part
    /// captured from there starts with it and its decode refuses it, and any other reader's first lex
    /// refuses it where `Lexer::trivia` did. An odd space before a `,`, a closer or the text's end, or a block comment
    /// that does not close, is refused by `Lexer::trivia`. The odd space is found by bytes, never by the lexer's error,
    /// which counts its place from the text's start: a file of many such parts would cost quadratic time.
    fn trivia(&mut self) -> Result<Option<u8>, Fault> {
        let text = self.lex.text();
        let bytes = text.as_bytes();
        let Some(at) = skip(bytes, self.lex.offset()) else {
            return self.lex.trivia();
        };
        self.lex.seek(at);
        if odd_space_len(text, at) == 0 {
            return Ok(bytes.get(at).copied());
        }
        match past_odd_spaces(text, at).and_then(|past| bytes.get(past)) {
            None | Some(b',' | b')' | b']' | b'}') => self.lex.trivia(),
            Some(_) => Ok(bytes.get(at).copied()),
        }
    }

    fn eof(&self) -> Fault {
        self.lex.error_at(ErrorKind::Eof, self.lex.offset())
    }

    fn expected(&self, what: &'static str, pos: usize) -> Fault {
        self.lex.error_at(ErrorKind::Expected(what), pos)
    }

    fn unexpected(&self, what: &str, pos: usize) -> Fault {
        self.lex.error_at(ErrorKind::Unexpected(what.to_string()), pos)
    }

    /// Only whitespace and comments after the value.
    fn end(&mut self) -> Result<(), Fault> {
        if let Some((_, pos)) = self.peeked.take() {
            return Err(self.lex.unexpected(pos));
        }
        self.lex.finish()
    }

    /// Takes the next token when it is `bracket`; `what` names the place in the error otherwise.
    fn open(&mut self, bracket: u8, what: &'static str) -> Result<usize, Fault> {
        match self.take()? {
            Some((Token::Open(b), pos)) if b == bracket => Ok(pos),
            Some((_, pos)) => Err(self.expected(what, pos)),
            None => Err(self.eof()),
        }
    }

    /// Takes the closer `bracket`, after an optional comma when `comma` allows one (a newtype's or a `Some`'s).
    fn close(&mut self, bracket: u8, comma: bool, what: &'static str) -> Result<(), Fault> {
        if comma && matches!(self.peek()?, Some((Token::Comma, _))) {
            self.take()?;
        }
        match self.take()? {
            Some((Token::Close(b), _)) if b == bracket => Ok(()),
            Some((_, pos)) => Err(self.expected(what, pos)),
            None => Err(self.eof()),
        }
    }

    /// A struct's name, when one is written (P-struct-name-check): an identifier that must be `name`, taken; `None`
    /// when the next token is no identifier. Returns where the name ends, as a byte offset.
    fn struct_name(&mut self, name: &'static str) -> Result<Option<usize>, Fault> {
        let Some((Token::Ident(word), pos)) = self.peek()? else {
            return Ok(None);
        };
        let (word, pos) = (*word, *pos);
        if word != name {
            return Err(self.unexpected(word, pos));
        }
        self.take()?;
        Ok(Some(self.taken_end))
    }

    /// A whole number's token: `what` names the type.
    fn int(&mut self, what: &'static str) -> Result<(Int<'a>, usize), Fault> {
        match self.token()? {
            (Token::Int(int), pos) => Ok((int, pos)),
            (_, pos) => Err(self.expected(what, pos)),
        }
    }

    /// A float of the width `T` from a number's text, parsed at that width (an `f32` from its text, never through an
    /// `f64`). A hex integer is no float (`corpus/README.md`, the reading rules found).
    fn float<T: std::str::FromStr>(&mut self, what: &'static str) -> Result<(T, usize), Fault> {
        let (text, pos) = match self.token()? {
            (Token::Float(text), pos) => (text, pos),
            (Token::Int(_), pos) => (self.number_text(pos), pos),
            (_, pos) => return Err(self.expected(what, pos)),
        };
        // Only a lowercase `0x` begins a hex number: the lexer refuses `0X` at its `X` (`after_number`).
        if text.contains('x') {
            return Err(self.expected(what, pos));
        }
        match text.parse::<T>() {
            Ok(value) => Ok((value, pos)),
            Err(_) => Err(self.unexpected(text, pos)),
        }
    }

    /// `InfNan` when the next token is one of RON's float words, which a float read refuses before reading.
    fn refuse_inf_nan(&mut self) -> Result<(), Fault> {
        if let Some((Token::Ident(word), pos)) = self.peek()?
            && INF_NAN.contains(word)
        {
            let pos = *pos;
            return Err(self.lex.error_at(ErrorKind::Refused(Departure::InfNan), pos));
        }
        Ok(())
    }

    /// The text of the number token just taken, which began at byte `pos`.
    fn number_text(&self, pos: usize) -> &'a str {
        self.lex.text().get(pos..self.taken_end).unwrap_or_default()
    }

    /// An untyped number, offered as RON offers it (`parse.rs` 433-475, 1479-1584): a whole number at the narrowest
    /// width of its sign that holds it (`value::visit_int`, the ladder the tree offers through too), a float as an `f32`
    /// when its `f64` is one exactly and as an `f64` otherwise, and a whole number past 64 bits as a float. Its
    /// `Unexpected` is a guard no text reaches: every number text the lexer makes parses at both widths.
    fn any_number<V: Visitor<'a>>(
        &mut self,
        token: Token<'a>,
        pos: usize,
        visitor: V,
    ) -> Result<V::Value, Fault> {
        let text = match token {
            Token::Int(Int::Pos(v)) => return value::visit_int(i128::from(v), false, visitor),
            Token::Int(Int::Neg(v)) => return value::visit_int(i128::from(v), true, visitor),
            Token::Int(Int::Big(text)) | Token::Float(text) => text,
            _ => return Err(self.expected("a number", pos)),
        };
        let Some(float) = Float::from_text(text) else {
            return Err(self.unexpected(text, pos));
        };
        if float.is_narrow() { visitor.visit_f32(float.to_f32()) } else { visitor.visit_f64(float.to_f64()) }
    }

    /// A struct's body after its name: `(`, its fields as a map keyed by identifiers, `)`.
    fn struct_body<V: Visitor<'a>>(&mut self, visitor: V) -> Result<V::Value, Fault> {
        self.open(PAREN, "`(` to open a struct")?;
        let value = visitor.visit_map(Fields::new(self, Keys::Ident, PAREN_CLOSE));
        let value = place_err(self.text(), value, self.mark)?;
        self.close(PAREN_CLOSE, false, "`,` or `)` to end the struct")?;
        Ok(value)
    }

    /// A tuple's body: `(`, its elements as a sequence, `)`.
    fn tuple_body<V: Visitor<'a>>(&mut self, visitor: V) -> Result<V::Value, Fault> {
        self.open(PAREN, "`(` to open a tuple")?;
        self.elements(PAREN_CLOSE, "`,` or `)` to end the tuple", visitor)
    }

    /// The elements after an open bracket, then its closer.
    fn elements<V: Visitor<'a>>(
        &mut self,
        closer: u8,
        what: &'static str,
        visitor: V,
    ) -> Result<V::Value, Fault> {
        let value = visitor.visit_seq(Elements::new(self, closer));
        let value = place_err(self.text(), value, self.mark)?;
        self.close(closer, false, what)?;
        Ok(value)
    }

    /// An untyped `(..)`, its name (if any) already taken, the `(` next: a struct when its first token is a field, else
    /// a tuple (`de/mod.rs` 167-227 and `parse.rs` 547-655 with `ImpreciseTupleOrNewtype`).
    fn any_parens<V: Visitor<'a>>(&mut self, visitor: V) -> Result<V::Value, Fault> {
        // The `(` is peeked, so the lexer stands just past it.
        if self.lex.named_next()? { self.struct_body(visitor) } else { self.tuple_body(visitor) }
    }

    /// Whether the next token is the open bracket `bracket`.
    fn next_opens(&mut self, bracket: u8) -> Result<bool, Fault> {
        Ok(matches!(self.peek()?, Some((Token::Open(b), _)) if *b == bracket))
    }
}

/// A visitor's `expecting` text compared with `want` as it is written, byte by byte, with nothing stored.
struct Match<'w> {
    want: &'w [u8],
    /// How many bytes of `want` have matched.
    at: usize,
    /// Whether the text must be `want` whole, not only begin with it.
    whole: bool,
    differs: bool,
}

impl fmt::Write for Match<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            match self.want.get(self.at) {
                Some(w) if *w == b => self.at += 1,
                // The prefix matched; the rest does not matter, and the error ends the write.
                None if !self.whole => return Err(fmt::Error),
                _ => {
                    self.differs = true;
                    return Err(fmt::Error);
                }
            }
        }
        Ok(())
    }
}

struct Expecting<'v, V>(&'v V);

impl<'de, V: Visitor<'de>> fmt::Display for Expecting<'_, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.expecting(f)
    }
}

/// Whether `visitor`'s `expecting` text is `want` (`whole`) or begins with it.
pub(crate) fn expects<'de, V: Visitor<'de>>(visitor: &V, want: &str, whole: bool) -> bool {
    let mut m = Match { want: want.as_bytes(), at: 0, whole, differs: false };
    // A mismatch, or a prefix matched in full, stops the write with an error, which is an expected end.
    let _ = fmt::write(&mut m, format_args!("{}", Expecting(visitor)));
    !m.differs && m.at == m.want.len()
}

/// `struct ` begins the `expecting` text of serde's `flatten`, which reads a map whose keys are strings (RON's
/// `SERDE_FLATTEN_CANARY`, `de/mod.rs` 673-695).
pub(crate) fn reads_flatten<'de, V: Visitor<'de>>(visitor: &V) -> bool {
    expects(visitor, "struct ", false)
}

macro_rules! integer {
    ($($method:ident $visit:ident $ty:ty, $what:literal;)*) => {
        $(
            fn $method<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
                let (int, pos) = self.int($what)?;
                let value = match int {
                    Int::Pos(v) => <$ty>::try_from(v).ok(),
                    // `-0` is zero in any width, signed or not (docs/SPEC.md, Reading rules).
                    Int::Neg(0) => Some(0),
                    Int::Neg(v) => <$ty>::try_from(v).ok(),
                    Int::Big(_) => None,
                };
                match value {
                    Some(value) => place_err(self.text(), visitor.$visit(value), pos),
                    None => Err(self.lex.error_at(ErrorKind::NumberRange, pos)),
                }
            }
        )*
    };
}

impl<'a> de::Deserializer<'a> for &mut Deserializer<'a> {
    type Error = Fault;

    fn deserialize_any<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        let pos = self.start()?;
        let next = match self.peek()? {
            None => return Err(self.eof()),
            Some((token, _)) => NextValue::of(token),
        };
        match next {
            NextValue::Bool(b) => {
                self.take()?;
                place_err(self.text(), visitor.visit_bool(b), pos)
            }
            NextValue::Some => self.deserialize_option(visitor),
            NextValue::None => {
                self.take()?;
                place_err(self.text(), visitor.visit_none(), pos)
            }
            NextValue::InfNan => Err(self.lex.error_at(ErrorKind::Refused(Departure::InfNan), pos)),
            NextValue::Word => {
                let Some((Token::Ident(word), _)) = self.take()? else {
                    return Err(self.expected("a value", pos));
                };
                // A bare word is the unit; a word before `(` names a struct or a tuple, and the name is dropped
                // (`de/mod.rs` 335-340, 190-226). The tree keeps it.
                let parens = self.next_opens(PAREN)?;
                if value::is_tree(&visitor) {
                    let name = BorrowedStrDeserializer::new(word);
                    return place_err(
                        self.text(),
                        value::visit_named(visitor, name, NamedBody { de: self, parens })
                            .map_err(Fault::from),
                        pos,
                    );
                }
                if parens {
                    place_err(self.text(), self.any_parens(visitor), pos)
                } else {
                    place_err(self.text(), visitor.visit_unit(), pos)
                }
            }
            // `()` with nothing between is the unit (`de/mod.rs` 323); `( )` is an empty tuple. The `(` is peeked,
            // so the lexer stands just past it.
            NextValue::Paren if self.lex.touches(')') => {
                self.take()?;
                self.token()?;
                place_err(self.text(), visitor.visit_unit(), pos)
            }
            NextValue::Paren => place_err(self.text(), self.any_parens(visitor), pos),
            NextValue::Square => self.deserialize_seq(visitor),
            NextValue::Brace => self.deserialize_map(visitor),
            NextValue::Number => {
                let (token, pos) = self.token()?;
                if value::is_tree(&visitor) {
                    return place_err(self.text(), self.tree_number(token, pos, visitor), pos);
                }
                place_err(self.text(), self.any_number(token, pos, visitor), pos)
            }
            NextValue::Str => self.deserialize_str(visitor),
            NextValue::Char => self.deserialize_char(visitor),
            NextValue::Stray => Err(self.expected("a value", pos)),
        }
    }

    fn deserialize_bool<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        match self.token()? {
            (Token::Ident("true"), pos) => place_err(self.text(), visitor.visit_bool(true), pos),
            (Token::Ident("false"), pos) => place_err(self.text(), visitor.visit_bool(false), pos),
            (_, pos) => Err(self.expected("a bool", pos)),
        }
    }

    integer! {
        deserialize_i8 visit_i8 i8, "an integer";
        deserialize_i16 visit_i16 i16, "an integer";
        deserialize_i32 visit_i32 i32, "an integer";
        deserialize_i64 visit_i64 i64, "an integer";
        deserialize_u8 visit_u8 u8, "an integer";
        deserialize_u16 visit_u16 u16, "an integer";
        deserialize_u32 visit_u32 u32, "an integer";
        deserialize_u64 visit_u64 u64, "an integer";
    }

    fn deserialize_f32<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        self.refuse_inf_nan()?;
        let (value, pos) = self.float::<f32>("a float")?;
        place_err(self.text(), visitor.visit_f32(value), pos)
    }

    fn deserialize_f64<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        self.refuse_inf_nan()?;
        let (value, pos) = self.float::<f64>("a float")?;
        place_err(self.text(), visitor.visit_f64(value), pos)
    }

    fn deserialize_char<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        match self.token()? {
            (Token::Char(c), pos) => place_err(self.text(), visitor.visit_char(c), pos),
            (_, pos) => Err(self.expected("a char", pos)),
        }
    }

    fn deserialize_str<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        match self.token()? {
            (Token::Str(Cow::Borrowed(s)), pos) => place_err(self.text(), visitor.visit_borrowed_str(s), pos),
            (Token::Str(Cow::Owned(s)), pos) => place_err(self.text(), visitor.visit_string(s), pos),
            (_, pos) => Err(self.expected("a string", pos)),
        }
    }

    fn deserialize_string<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        self.deserialize_str(visitor)
    }

    fn deserialize_bytes<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        self.deserialize_byte_buf(visitor)
    }

    /// A byte buffer is a list of integers (`de/mod.rs` 479-492); RON's base64 string is the departure `Base64Bytes`.
    fn deserialize_byte_buf<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        let pos = self.start()?;
        match self.peek()? {
            Some((Token::Open(SQUARE), _)) => {
                let bytes = <Vec<u8> as de::Deserialize>::deserialize(&mut *self)?;
                place_err(self.text(), visitor.visit_byte_buf(bytes), pos)
            }
            Some((Token::Str(_), _)) => {
                Err(self.lex.error_at(ErrorKind::Refused(Departure::Base64Bytes), pos))
            }
            Some(_) => Err(self.expected("a list of bytes", pos)),
            None => Err(self.eof()),
        }
    }

    /// `None`, or `Some` and one value in parentheses, a gap allowed before the `(` and a trailing comma inside
    /// (P-some, P-none; `de/mod.rs` 494-527).
    fn deserialize_option<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        match self.token()? {
            (Token::Ident("None"), pos) => place_err(self.text(), visitor.visit_none(), pos),
            (Token::Ident("Some"), _) => {
                self.open(PAREN, "`(` after `Some`")?;
                let inner = self.start()?;
                let value = place_err(self.text(), visitor.visit_some(&mut *self), inner)?;
                self.close(PAREN_CLOSE, true, "`)` to end the `Some`")?;
                Ok(value)
            }
            (_, pos) => Err(self.expected("`Some` or `None`", pos)),
        }
    }

    /// `()` with nothing between (P-unit; `de/mod.rs` 530-541).
    fn deserialize_unit<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        let (token, pos) = self.token()?;
        if token == Token::Open(PAREN) && self.lex.touches(')') {
            self.token()?;
            return place_err(self.text(), visitor.visit_unit(), pos);
        }
        Err(self.expected("`()`", pos))
    }

    /// The bare name, or `()` (P-unit-struct-word).
    fn deserialize_unit_struct<V: Visitor<'a>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Fault> {
        let pos = self.start()?;
        if self.struct_name(name)?.is_some() {
            return place_err(self.text(), visitor.visit_unit(), pos);
        }
        self.deserialize_unit(visitor)
    }

    /// One value in parentheses, its name optional and a gap allowed after it, a trailing comma allowed
    /// (P-newtype-struct; `de/mod.rs` 556-603). `Raw`'s name captures the next value as text instead, read in full, and
    /// `Part`'s captures it by its end alone (`raw.rs`).
    fn deserialize_newtype_struct<V: Visitor<'a>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Fault> {
        if name == RAW_TOKEN || name == PART_TOKEN {
            let (pos, end) = if name == PART_TOKEN { self.part_value()? } else { self.skip_value()? };
            // `read_seed` refused a text past `u32::MAX` bytes, so `pos` fits; and `base` is the start of the `Raw`
            // this text is, whose own text held this one, so the sum is an offset in that text and fits as well.
            // Neither check can fail on a text a read was given, and both run before the span is counted, which would
            // panic on a `pos` past `u32::MAX`. Were the first to fail, the text is past the limit and the capture is
            // refused as `TooLong` at the text's start, the error `check_len` gives (`too_long_at_start`); were the
            // second, the text is short and only the start is past the limit, so it is refused as that
            // (`START_PAST_LIMIT`), not as a long text.
            let Ok(at) = u32::try_from(pos) else {
                return Err(Fault::from(too_long_at_start()));
            };
            let place = self.lines.span(self.lex.text(), pos);
            let Some(start) = self.base.checked_add(at) else {
                return Err(Fault::from(Error::new(
                    ErrorKind::Custom(START_PAST_LIMIT.to_string()),
                    place,
                    String::new(),
                )));
            };
            let captured = capture(visitor, start, self.slice(pos, end), place).map_err(Fault::from);
            return place_err(self.text(), captured, pos);
        }
        self.struct_name(name)?;
        self.open(PAREN, "`(` to open a newtype")?;
        let inner = self.start()?;
        let value = place_err(self.text(), visitor.visit_newtype_struct(&mut *self), inner)?;
        self.close(PAREN_CLOSE, true, "`)` to end the newtype")?;
        Ok(value)
    }

    fn deserialize_seq<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        self.open(SQUARE, "`[` to open a list")?;
        self.elements(SQUARE_CLOSE, "`,` or `]` to end the list", visitor)
    }

    fn deserialize_tuple<V: Visitor<'a>>(self, _len: usize, visitor: V) -> Result<V::Value, Fault> {
        self.tuple_body(visitor)
    }

    /// A tuple, its name optional and, when written, followed at once by `(` (P-tuple-struct: RON's
    /// `deserialize_tuple_struct` takes the `(` with no gap, `de/mod.rs` 650-667).
    fn deserialize_tuple_struct<V: Visitor<'a>>(
        self,
        name: &'static str,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, Fault> {
        if let Some(end) = self.struct_name(name)?
            && let Some((_, pos)) = self.peek()?
            && *pos != end
        {
            let pos = *pos;
            return Err(self.expected("`(` directly after a tuple struct's name", pos));
        }
        self.tuple_body(visitor)
    }

    fn deserialize_map<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        let keys = if reads_flatten(&visitor) { Keys::Str } else { Keys::Value };
        self.open(BRACE, "`{` to open a map")?;
        let value = visitor.visit_map(Fields::new(self, keys, BRACE_CLOSE));
        let value = place_err(self.text(), value, self.mark)?;
        self.close(BRACE_CLOSE, false, "`,` or `}` to end the map")?;
        Ok(value)
    }

    /// Its name optional, a gap allowed before the `(` (P-struct, P-named-struct; `de/mod.rs` 713-729).
    fn deserialize_struct<V: Visitor<'a>>(
        self,
        name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Fault> {
        self.struct_name(name)?;
        self.struct_body(visitor)
    }

    fn deserialize_enum<V: Visitor<'a>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Fault> {
        let pos = self.start()?;
        place_err(self.text(), visitor.visit_enum(Variant { de: self }), pos)
    }

    fn deserialize_identifier<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        match self.token()? {
            (Token::Ident(word), pos) => place_err(self.text(), visitor.visit_borrowed_str(word), pos),
            (_, pos) => Err(self.expected("an identifier", pos)),
        }
    }

    /// Read in full and dropped, so a skipped value is refused where a read one is (RON reads it so too, `de/mod.rs`
    /// 768-773).
    fn deserialize_ignored_any<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        self.deserialize_any(visitor)
    }
}

/// What follows a name, offered to the tree: nothing for a bare word (the unit), else the `(..)` read untyped.
struct NamedBody<'s, 'a> {
    de: &'s mut Deserializer<'a>,
    parens: bool,
}

impl<'a> de::Deserializer<'a> for NamedBody<'_, 'a> {
    // The tree's `visit_named` takes the library's own `Error`: the body hands its `Fault` over unboxed.
    type Error = Error;

    fn deserialize_any<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        if self.parens {
            self.de.any_parens(visitor).map_err(Fault::into_inner)
        } else {
            visitor.visit_unit()
        }
    }

    serde::forward_to_deserialize_any! {
        <W: Visitor<'a>>
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option unit unit_struct
        newtype_struct seq tuple tuple_struct map struct enum identifier ignored_any
    }
}

/// What an untyped read meets, by its next token (`de/mod.rs` 315-352).
enum NextValue {
    Bool(bool),
    Some,
    None,
    InfNan,
    Word,
    Paren,
    Square,
    Brace,
    Number,
    Str,
    Char,
    Stray,
}

impl NextValue {
    fn of(token: &Token<'_>) -> Self {
        match token {
            Token::Ident("true") => Self::Bool(true),
            Token::Ident("false") => Self::Bool(false),
            Token::Ident("Some") => Self::Some,
            Token::Ident("None") => Self::None,
            Token::Ident(word) if INF_NAN.contains(word) => Self::InfNan,
            Token::Ident(_) => Self::Word,
            Token::Open(PAREN) => Self::Paren,
            Token::Open(SQUARE) => Self::Square,
            Token::Open(_) => Self::Brace,
            Token::Int(_) | Token::Float(_) => Self::Number,
            Token::Str(_) => Self::Str,
            Token::Char(_) => Self::Char,
            Token::Close(_) | Token::Comma | Token::Colon => Self::Stray,
        }
    }
}

/// How a map's keys read: a struct's are identifiers, a flattened struct's are strings, a map's any value its key type
/// reads (`de/mod.rs` 850-870, `de/id.rs`).
#[derive(Clone, Copy)]
enum Keys {
    Ident,
    Str,
    Value,
}

/// The elements of a sequence, comma separated, a trailing comma allowed (P-elements; `de/mod.rs` 794-845).
struct Elements<'s, 'a> {
    de: &'s mut Deserializer<'a>,
    closer: u8,
    had_comma: bool,
}

impl<'s, 'a> Elements<'s, 'a> {
    fn new(de: &'s mut Deserializer<'a>, closer: u8) -> Self {
        Self { de, closer, had_comma: true }
    }
}

/// Whether another element or entry follows, by the token after the last: the closer ends the list, anything else
/// must follow a comma. The closer met becomes the deserializer's mark. After a comma (or at the first element) with
/// nothing peeked, the byte after the trivia decides and no token is lexed: an element is read, its first
/// token lexed by its reader, unless a closer or the text's end stands there, which the peek reads as before. An odd
/// space with a token after it begins an element (`Deserializer::trivia`).
fn has_element(de: &mut Deserializer<'_>, closer: u8, had_comma: bool) -> Result<bool, Fault> {
    if had_comma && de.peeked.is_none() && !matches!(de.trivia()?, None | Some(b')' | b']' | b'}')) {
        return Ok(true);
    }
    match de.peek()? {
        Some((Token::Close(c), pos)) if *c == closer => {
            let pos = *pos;
            de.mark = pos;
            Ok(false)
        }
        Some(_) if had_comma => Ok(true),
        Some((_, pos)) => {
            let pos = *pos;
            Err(de.expected("`,` or the closing bracket", pos))
        }
        None => Err(de.eof()),
    }
}

/// A comma after an element or entry, taken if there is one.
fn comma(de: &mut Deserializer<'_>) -> Result<bool, Fault> {
    if matches!(de.peek()?, Some((Token::Comma, _))) {
        de.take()?;
        return Ok(true);
    }
    Ok(false)
}

impl<'a> de::SeqAccess<'a> for Elements<'_, 'a> {
    type Error = Fault;

    fn next_element_seed<T: DeserializeSeed<'a>>(&mut self, seed: T) -> Result<Option<T::Value>, Fault> {
        if !has_element(self.de, self.closer, self.had_comma)? {
            return Ok(None);
        }
        let start = self.de.start()?;
        let value = place_err(self.de.text(), seed.deserialize(&mut *self.de), start)?;
        self.had_comma = comma(self.de)?;
        Ok(Some(value))
    }
}

/// The entries of a map or the fields of a struct (P-map, P-struct; `de/mod.rs` 847-900).
struct Fields<'s, 'a> {
    de: &'s mut Deserializer<'a>,
    keys: Keys,
    closer: u8,
    had_comma: bool,
}

impl<'s, 'a> Fields<'s, 'a> {
    fn new(de: &'s mut Deserializer<'a>, keys: Keys, closer: u8) -> Self {
        Self { de, keys, closer, had_comma: true }
    }
}

impl<'a> de::MapAccess<'a> for Fields<'_, 'a> {
    type Error = Fault;

    fn next_key_seed<K: DeserializeSeed<'a>>(&mut self, seed: K) -> Result<Option<K::Value>, Fault> {
        if !has_element(self.de, self.closer, self.had_comma)? {
            return Ok(None);
        }
        let start = self.de.start()?;
        self.de.mark = start;
        let key = match self.keys {
            Keys::Value => seed.deserialize(&mut *self.de),
            keys @ (Keys::Ident | Keys::Str) => seed.deserialize(Key { de: &mut *self.de, keys }),
        };
        place_err(self.de.text(), key, start).map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'a>>(&mut self, seed: V) -> Result<V::Value, Fault> {
        match self.de.token()? {
            (Token::Colon, _) => {}
            (_, pos) => return Err(self.de.expected("`:` after the key", pos)),
        }
        let start = self.de.start()?;
        let value = place_err(self.de.text(), seed.deserialize(&mut *self.de), start)?;
        self.had_comma = comma(self.de)?;
        Ok(value)
    }
}

/// A struct's key: an identifier, or for a flattened struct a string; any other read is refused (RON's `de/id.rs`).
struct Key<'s, 'a> {
    de: &'s mut Deserializer<'a>,
    keys: Keys,
}

impl<'a> Key<'_, 'a> {
    fn read<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        match self.keys {
            Keys::Str => de::Deserializer::deserialize_str(self.de, visitor),
            // A map's key never makes a `Key`: it reads as its own type through the deserializer
            // (`Fields::next_key_seed`), so `Value` stands here only to name every kind of key.
            Keys::Ident | Keys::Value => de::Deserializer::deserialize_identifier(self.de, visitor),
        }
    }

    fn refuse<T>(self) -> Result<T, Fault> {
        let pos = self.de.start()?;
        // The key's token lexed, so a key the lexer refuses is refused by the lexer, as when `has_element` peeked it.
        self.de.peek()?;
        Err(self.de.expected("an identifier", pos))
    }
}

macro_rules! refuse {
    ($($method:ident($($arg:ident: $ty:ty),*);)*) => {
        $(
            fn $method<V: Visitor<'a>>(self, $($arg: $ty,)* _visitor: V) -> Result<V::Value, Fault> {
                $(let _ = $arg;)*
                self.refuse()
            }
        )*
    };
}

impl<'a> de::Deserializer<'a> for Key<'_, 'a> {
    type Error = Fault;

    fn deserialize_any<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        self.read(visitor)
    }

    fn deserialize_identifier<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        self.read(visitor)
    }

    fn deserialize_str<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        self.read(visitor)
    }

    fn deserialize_string<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        self.read(visitor)
    }

    fn deserialize_ignored_any<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Fault> {
        self.read(visitor)
    }

    refuse! {
        deserialize_bool();
        deserialize_i8();
        deserialize_i16();
        deserialize_i32();
        deserialize_i64();
        deserialize_u8();
        deserialize_u16();
        deserialize_u32();
        deserialize_u64();
        deserialize_f32();
        deserialize_f64();
        deserialize_char();
        deserialize_bytes();
        deserialize_byte_buf();
        deserialize_option();
        deserialize_unit();
        deserialize_unit_struct(name: &'static str);
        deserialize_newtype_struct(name: &'static str);
        deserialize_seq();
        deserialize_tuple(len: usize);
        deserialize_tuple_struct(name: &'static str, len: usize);
        deserialize_map();
        deserialize_struct(name: &'static str, fields: &'static [&'static str]);
        deserialize_enum(name: &'static str, variants: &'static [&'static str]);
    }
}

/// An enum: its variant's identifier, then the body the variant's kind asks for (P-enum-unit to P-enum-struct;
/// `de/mod.rs` 902-993).
struct Variant<'s, 'a> {
    de: &'s mut Deserializer<'a>,
}

impl<'s, 'a> de::EnumAccess<'a> for Variant<'s, 'a> {
    type Error = Fault;
    type Variant = Self;

    fn variant_seed<T: DeserializeSeed<'a>>(self, seed: T) -> Result<(T::Value, Self), Fault> {
        let start = self.de.start()?;
        let value = place_err(self.de.text(), seed.deserialize(&mut *self.de), start)?;
        Ok((value, self))
    }
}

impl<'a> de::VariantAccess<'a> for Variant<'_, 'a> {
    type Error = Fault;

    fn unit_variant(self) -> Result<(), Fault> {
        Ok(())
    }

    fn newtype_variant_seed<T: DeserializeSeed<'a>>(self, seed: T) -> Result<T::Value, Fault> {
        self.de.open(PAREN, "`(` after the variant's name")?;
        let start = self.de.start()?;
        let value = place_err(self.de.text(), seed.deserialize(&mut *self.de), start)?;
        self.de.close(PAREN_CLOSE, true, "`)` to end the variant")?;
        Ok(value)
    }

    fn tuple_variant<V: Visitor<'a>>(self, _len: usize, visitor: V) -> Result<V::Value, Fault> {
        self.de.tuple_body(visitor)
    }

    fn struct_variant<V: Visitor<'a>>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Fault> {
        self.de.struct_body(visitor)
    }
}

/// The size limit by length alone, at its edge: `u32::MAX` bytes read, one more refused. The refusal itself
/// is run on every public entry with a real text one byte past the limit, lazily zeroed (`tests/too_long.rs`); the edge
/// is held here by length, since a text of exactly `u32::MAX` bytes passes the check and its read writes 4 GiB.
#[cfg(test)]
mod size_limit {
    use super::too_long;

    #[test]
    fn a_text_of_u32_max_bytes_reads_and_one_more_is_too_long() {
        let max = usize::try_from(u32::MAX).expect("a 64-bit usize");
        assert!(!too_long(0));
        assert!(!too_long(max - 1));
        assert!(!too_long(max), "u32::MAX bytes is the limit, not past it");
        assert!(too_long(max + 1), "one byte past u32::MAX is refused");
        assert!(too_long(usize::MAX));
    }

    #[test]
    fn a_text_within_the_limit_passes_the_check() {
        assert_eq!(super::check_len("(a: 1)"), Ok(()));
    }

    /// The capture's guard: a short text whose `Raw` would start past `u32::MAX` (a base no read passes) is refused by
    /// the start's own name, not as a text longer than the limit, and not by the span's panic. The control: the same text
    /// at a base one lower captures its `Raw` at `u32::MAX`.
    #[test]
    fn a_capture_starting_past_u32_max_is_refused_by_its_start() {
        let error = super::from_str_at::<crate::Raw>(" 1", u32::MAX).expect_err("the start overflows");
        assert_eq!(error.kind, super::ErrorKind::Custom(super::START_PAST_LIMIT.to_string()), "{error}");
        let raw = super::from_str_at::<crate::Raw>(" 1", u32::MAX - 1).expect("the start fits");
        assert_eq!(raw.start(), Some(u32::MAX));
    }
}
