//! The lexer (docs/SPEC.md from bytes to literals, Depth and Spans). It turns a text
//! into tokens with their positions, refuses each lexical departure by name at its first character, and holds the
//! bracket depth, so every reader on top of it (the file scan, the deserializer, a skipped or captured value) counts
//! depth the same way, from the start of the text it reads (decision S8), or from a part's depth in its file
//! (`Lexer::nested`).
//!
//! What it cannot see it leaves to the reader: `inf` and `NaN` (alone or with an `f32` or `f64` suffix) are identifiers
//! here and refused as `InfNan` where a float or any value is read; a plain string read as a byte buffer is
//! `Base64Bytes` to the deserializer. Signed (`+inf`, `-NaN`) the same words begin no identifier, so the lexer refuses
//! them itself, as `InfNan` at the sign, and only them: `-infinity` is a sign before a word, `Unexpected`.

use std::borrow::Cow;

use crate::error::{Departure, Error, ErrorKind, Fault, Span};

/// The words an untyped read refuses as `InfNan`: RON reads each as a float (`de/mod.rs` 325-333). Where a type asks
/// for an identifier (a variant, a field), each is an ordinary word. The lexer refuses them signed by this list too.
pub(crate) const INF_NAN: &[&str] = &["inf", "inff32", "inff64", "NaN", "NaNf32", "NaNf64"];

/// At most this many brackets open at once (docs/SPEC.md, P-depth-limit).
pub(crate) const DEPTH: usize = 128;

/// The brackets open where a file's part starts: its file's list, its entry, and `parts: [` or `overwrites: [`.
/// A part's text is read from this depth, so its 126th bracket is its file's 129th.
pub(crate) const PART_DEPTH: usize = 3;

/// The characters of an error's `near`.
const NEAR: usize = 16;

/// RON's type suffixes on a number (`ron-0.10.1/src/parse.rs` 333-403 and 808-836), each the departure `TypeSuffix`.
const SUFFIXES: &[&str] =
    &["i8", "i16", "i32", "i64", "i128", "u8", "u16", "u32", "u64", "u128", "f32", "f64"];

/// A whole number as written: one that fits 64 bits, or the decimal text of one that does not (a typed read refuses
/// it as out of range; an untyped read takes it as a float, as RON does).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Int<'a> {
    Pos(u64),
    Neg(i64),
    Big(&'a str),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Token<'a> {
    Ident(&'a str),
    Int(Int<'a>),
    /// A float's text, parsed by the reader for the width it wants (an `f32` from its text, not from an `f64`).
    Float(&'a str),
    Str(Cow<'a, str>),
    Char(char),
    /// `(`, `[` or `{`.
    Open(u8),
    /// `)`, `]` or `}`.
    Close(u8),
    Comma,
    Colon,
}

/// The lexer. It keeps no line or column: a token's place is its byte offset, and the line and column of an offset are
/// counted from the text when an error or a capture needs them (`span_at`, `Lines`), so a clean read counts no line.
pub(crate) struct Lexer<'a> {
    text: &'a str,
    /// Byte offset of the next character.
    pos: usize,
    /// The closers the open brackets wait for, innermost last: the first `depth` of them. A fixed array, since depth
    /// is bounded (`DEPTH`), so a lexer allocates nothing.
    open: [u8; DEPTH],
    depth: usize,
    /// The depth the text starts at: a closer met here is `Unexpected`, and the text's end is clean only here.
    floor: usize,
    /// Whether a token has been read: `#![..]` is an extension only before the first.
    started: bool,
}

impl<'a> Lexer<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self::nested(text, 0)
    }

    /// A lexer over `text` with `floor` brackets already counted open: a part read at its depth in its
    /// file. Its brackets count on from `floor` to `DEPTH`; a closer at `floor` closes nothing the text opened and is
    /// `Unexpected`; the text's end is clean only at `floor`.
    pub(crate) fn nested(text: &'a str, floor: usize) -> Self {
        let floor = floor.min(DEPTH);
        Self { text, pos: 0, open: [0; DEPTH], depth: floor, floor, started: false }
    }

    fn rest(&self) -> &'a str {
        self.text.get(self.pos..).unwrap_or_default()
    }

    /// The byte at `pos`: the next character's first, always at a character's start.
    #[inline]
    fn byte(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }

    /// The next character, read from its byte when it is ASCII (the hot path) and decoded otherwise.
    #[inline]
    fn peek_char(&self) -> Option<char> {
        match self.byte()? {
            b if b.is_ascii() => Some(char::from(b)),
            _ => self.rest().chars().next(),
        }
    }

    fn peek_second(&self) -> Option<char> {
        self.rest().chars().nth(1)
    }

    /// Moves past one character.
    #[inline]
    fn bump(&mut self) -> Option<char> {
        let c = self.peek_char()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    /// Moves to byte `end`, a character's start; the run's text, for a caller that keeps it.
    #[inline]
    fn advance_to(&mut self, end: usize) -> &'a str {
        let run = self.text.get(self.pos..end).unwrap_or_default();
        self.pos = end;
        run
    }

    /// Where the bytes from `pos` stop meeting `keep`. The one rule for every `keep` (`skip`'s spaces, `ident`, `run`):
    /// it holds for no non-ASCII byte, so the run ends at a character's start.
    #[inline]
    fn ascii_end(&self, keep: impl Fn(u8) -> bool) -> usize {
        let rest = self.text.as_bytes().get(self.pos..).unwrap_or_default();
        self.pos + rest.iter().position(|&b| !keep(b)).unwrap_or(rest.len())
    }

    /// Moves the position to byte `to`, a character's start, the bracket depth unchanged: a reader that found a part's
    /// end by `ends::part_end` steps past the part without lexing it.
    pub(crate) fn seek(&mut self, to: usize) {
        self.pos = to;
    }

    /// Past whitespace and comments, refused as `next` refuses them, lexing no token: the byte the next token starts
    /// at, `None` at the text's end. The scan finds where a part starts so and leaves its first token to its decode
    ///.
    pub(crate) fn trivia(&mut self) -> Result<Option<u8>, Fault> {
        self.skip()?;
        Ok(self.byte())
    }

    /// The whole text read.
    pub(crate) fn text(&self) -> &'a str {
        self.text
    }

    /// Whether the next character, with nothing skipped, is `c`: `()` is the unit only with nothing between.
    pub(crate) fn touches(&self, c: char) -> bool {
        self.peek_char() == Some(c)
    }

    /// The byte offset of the next character: just past the last token, before any whitespace after it.
    pub(crate) fn offset(&self) -> usize {
        self.pos
    }

    /// An error of `kind` at byte `at`, placed by line and column and quoting the text from there.
    pub(crate) fn error_at(&self, kind: ErrorKind, at: usize) -> Fault {
        let near = self.text.get(at..).unwrap_or_default().chars().take(NEAR).collect();
        Fault::from(Error::new(kind, span_at(self.text, at), near))
    }

    fn refuse(&self, departure: Departure, at: usize) -> Fault {
        self.error_at(ErrorKind::Refused(departure), at)
    }

    /// `Unexpected` at byte `at`, naming the character there (`Eof` at the text's end).
    pub(crate) fn unexpected(&self, at: usize) -> Fault {
        let what = self.text.get(at..).and_then(|s| s.chars().next()).map(String::from);
        self.error_at(what.map_or(ErrorKind::Eof, ErrorKind::Unexpected), at)
    }

    /// Past whitespace and comments (P-skip), refusing an odd space as `OddSpace`.
    fn skip(&mut self) -> Result<(), Fault> {
        loop {
            match self.byte() {
                Some(b) if plain_space(b) => {
                    let end = self.ascii_end(plain_space);
                    self.advance_to(end);
                }
                Some(b'/') => match self.text.as_bytes().get(self.pos + 1) {
                    Some(b'/') => self.line_comment(),
                    Some(b'*') => self.block_comment()?,
                    _ => return Ok(()),
                },
                // Two of the odd spaces are ASCII (U+000B and U+000C); the rest are not.
                Some(0x0B | 0x0C) => return Err(self.refuse(Departure::OddSpace, self.pos)),
                Some(b) if b.is_ascii() => return Ok(()),
                Some(_) => match self.peek_char() {
                    Some(c) if odd_space(c) => return Err(self.refuse(Departure::OddSpace, self.pos)),
                    _ => return Ok(()),
                },
                None => return Ok(()),
            }
        }
    }

    /// A line comment, up to its `\n` and not past it.
    fn line_comment(&mut self) {
        let rest = self.text.as_bytes().get(self.pos..).unwrap_or_default();
        self.pos += rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
    }

    /// A block comment, nesting as RON's do (P-block-comment).
    fn block_comment(&mut self) -> Result<(), Fault> {
        let mut levels = 0usize;
        loop {
            match (self.peek_char(), self.peek_second()) {
                (Some('/'), Some('*')) => {
                    self.bump();
                    self.bump();
                    levels += 1;
                }
                (Some('*'), Some('/')) => {
                    self.bump();
                    self.bump();
                    levels -= 1;
                    if levels == 0 {
                        return Ok(());
                    }
                }
                (Some(_), _) => {
                    self.bump();
                }
                (None, _) => return Err(self.error_at(ErrorKind::Eof, self.pos)),
            }
        }
    }

    /// The next token and the byte offset it starts at; `None` at the end of the text, which is an error while a
    /// bracket is open.
    pub(crate) fn next(&mut self) -> Result<Option<(Token<'a>, usize)>, Fault> {
        self.skip()?;
        let start = self.pos;
        let Some(c) = self.peek_char() else {
            return if self.depth == self.floor {
                Ok(None)
            } else {
                Err(self.error_at(ErrorKind::Eof, start))
            };
        };
        let started = std::mem::replace(&mut self.started, true);
        let token = match c {
            '(' | '[' | '{' => self.open_bracket(c, start)?,
            ')' | ']' | '}' => self.close_bracket(c, start)?,
            ',' => {
                self.bump();
                Token::Comma
            }
            ':' => {
                self.bump();
                Token::Colon
            }
            '"' => Token::Str(self.string()?),
            '\'' => Token::Char(self.char(start)?),
            // RON skips whitespace and comments between an attribute's `#`, `!`, `[`, `enable` and `(`, so any `#`
            // where the first token begins is an attribute RON reads or one it refuses: `Extension` either way.
            '#' if !started => return Err(self.refuse(Departure::Extension, start)),
            '0'..='9' | '.' => self.number(start)?,
            '+' | '-' => match self.peek_second() {
                Some('0'..='9' | '.') => self.number(start)?,
                _ if self.rest().get(1..).is_some_and(float_word) => {
                    return Err(self.refuse(Departure::InfNan, start));
                }
                _ => return Err(self.unexpected(start)),
            },
            'r' if matches!(self.peek_second(), Some('"' | '#')) => return Err(self.raw(start)),
            'b' if self.rest().starts_with("b\"")
                || self.rest().starts_with("br\"")
                || self.rest().starts_with("br#") =>
            {
                return Err(self.refuse(Departure::ByteString, start));
            }
            'b' if self.rest().starts_with("b'") => return Err(self.refuse(Departure::ByteChar, start)),
            c if ident_start(c) => Token::Ident(self.ident()?),
            c if ident_like(c) => return Err(self.refuse(Departure::NonAsciiIdent, start)),
            _ => return Err(self.unexpected(start)),
        };
        Ok(Some((token, start)))
    }

    /// The end of a text after its value: only whitespace and comments may follow, and anything else is `Unexpected`
    /// at its first character, unlexed (text left after the value is refused as text, never as the token it begins).
    pub(crate) fn finish(&mut self) -> Result<(), Fault> {
        self.skip()?;
        match self.peek_char() {
            None => Ok(()),
            Some(_) => Err(self.unexpected(self.pos)),
        }
    }

    /// Whether the text after an open `(` begins a field, an identifier then `:` (docs/SPEC.md, Reading rules: an
    /// untyped `(..)` is a struct when its first token is an identifier followed by `:`). Nothing moves: the lexer
    /// reads ahead and is put back where it stood. A fault on the way (an odd space, a non-ASCII identifier, a comment
    /// never closed) is returned: it is the read's own fault at the same place, and taken as "no field" it sent the
    /// read down the tuple path, where a visitor could refuse the text by another error before the lexer reached the
    /// fault (an internally tagged enum refusing `y` as a variant in `(y\u{2029}: "")`; found by a differential
    /// against RON). RON's guess skips the odd spaces as whitespace and takes a non-ASCII identifier, so where RON
    /// reads a struct this refuses by the departure.
    pub(crate) fn named_next(&mut self) -> Result<bool, Fault> {
        // `skip` and `ident` move only the position, never the brackets or `started`, so the position put back is the
        // whole lexer as it stood: no copy of the 128-byte bracket stack at every `(` (the
        // copy was the walk's cost at every part).
        let pos = self.pos;
        let named = self.named_ahead();
        self.pos = pos;
        named
    }

    fn named_ahead(&mut self) -> Result<bool, Fault> {
        self.skip()?;
        if !self.peek_char().is_some_and(|c| ident_start(c) || ident_like(c)) {
            return Ok(false);
        }
        self.ident()?;
        self.skip()?;
        Ok(self.peek_char() == Some(':'))
    }

    fn open_bracket(&mut self, c: char, start: usize) -> Result<Token<'a>, Fault> {
        let Some(slot) = self.open.get_mut(self.depth) else {
            return Err(self.refuse(Departure::TooDeep, start));
        };
        *slot = match c {
            '(' => b')',
            '[' => b']',
            _ => b'}',
        };
        self.depth += 1;
        self.bump();
        Ok(Token::Open(u8::try_from(c).unwrap_or_default()))
    }

    fn close_bracket(&mut self, c: char, start: usize) -> Result<Token<'a>, Fault> {
        let byte = u8::try_from(c).unwrap_or_default();
        let inner = self.depth.checked_sub(1).and_then(|at| self.open.get(at));
        // Below `floor` the slots hold no closer, so a closer at `floor` matches none and is `Unexpected`.
        if inner != Some(&byte) {
            return Err(self.unexpected(start));
        }
        self.depth -= 1;
        self.bump();
        Ok(Token::Close(byte))
    }

    /// `r"..."`, `r#"..."#` or `r#name`: RON's raw forms, each a departure (decision S1). A raw name in RON 0.10.1 is
    /// any run of XID_Continue characters, `.`, `+` and `-`, so `r#` before any `raw_ident_char` is `RawIdent`.
    fn raw(&self, start: usize) -> Fault {
        let hashes = self.rest().get(1..).unwrap_or_default();
        let after = hashes.trim_start_matches('#');
        if after.starts_with('"') {
            self.refuse(Departure::RawString, start)
        } else if hashes.starts_with('#') && after.starts_with(raw_ident_char) {
            self.refuse(Departure::RawIdent, start)
        } else {
            self.unexpected(start)
        }
    }

    /// An identifier (P-ident), refused as `NonAsciiIdent` at the first character after it that is a `name_char` (past
    /// the ASCII run, an `ident_like` character that is no odd space).
    fn ident(&mut self) -> Result<&'a str, Fault> {
        let end = self.ascii_end(|b| b.is_ascii_alphanumeric() || b == b'_');
        let word = self.advance_to(end);
        match self.peek_char() {
            Some(c) if name_char(c) => Err(self.refuse(Departure::NonAsciiIdent, self.pos)),
            _ => Ok(word),
        }
    }

    /// The characters while `keep` holds, as a slice (`keep` under `ascii_end`'s rule).
    fn run(&mut self, keep: impl Fn(u8) -> bool) -> &'a str {
        let end = self.ascii_end(keep);
        self.advance_to(end)
    }

    /// A number (P-int-dec, P-int-hex, P-float), refused by each number departure at its first character, its sign
    /// included.
    fn number(&mut self, start: usize) -> Result<Token<'a>, Fault> {
        let from = self.pos;
        let negative = self.peek_char() == Some('-');
        if matches!(self.peek_char(), Some('+' | '-')) {
            self.bump();
        }
        if self.peek_char() == Some('.') {
            return Err(self.refuse(Departure::BareDot, start));
        }
        if self.peek_char() == Some('0') {
            match self.peek_second() {
                Some('b') => return Err(self.refuse(Departure::BinaryInt, start)),
                Some('o') => return Err(self.refuse(Departure::OctalInt, start)),
                Some('x') => return self.hex(negative, start),
                _ => {}
            }
        }
        let whole = self.run(|b| b.is_ascii_digit() || b == b'_');
        if whole.contains('_') {
            return Err(self.refuse(Departure::Underscore, start));
        }
        if whole.len() > 1 && whole.starts_with('0') {
            return Err(self.refuse(Departure::LeadingZero, start));
        }
        let mut float = false;
        if self.peek_char() == Some('.') {
            self.bump();
            let fraction = self.run(|b| b.is_ascii_digit() || b == b'_');
            if fraction.is_empty() {
                return Err(self.refuse(Departure::BareDot, start));
            }
            if fraction.contains('_') {
                return Err(self.refuse(Departure::Underscore, start));
            }
            float = true;
        }
        if matches!(self.peek_char(), Some('e' | 'E')) {
            let at = self.pos;
            self.bump();
            if matches!(self.peek_char(), Some('+' | '-')) {
                self.bump();
            }
            let digits = self.run(|b| b.is_ascii_digit() || b == b'_');
            if digits.contains('_') {
                return Err(self.refuse(Departure::Underscore, start));
            }
            if digits.is_empty() {
                return Err(self.unexpected(at));
            }
            float = true;
        }
        self.after_number(start)?;
        let text = self.text.get(from..self.pos).unwrap_or_default();
        if float {
            return Ok(Token::Float(text));
        }
        let int = if negative {
            text.parse::<i64>().map_or(Int::Big(text), Int::Neg)
        } else {
            text.strip_prefix('+').unwrap_or(text).parse::<u64>().map_or(Int::Big(text), Int::Pos)
        };
        Ok(Token::Int(int))
    }

    /// A hex integer after its sign (P-int-hex): out of 64 bits is `NumberRange`, as RON refuses it.
    fn hex(&mut self, negative: bool, start: usize) -> Result<Token<'a>, Fault> {
        self.bump();
        // A hex number with no digits goes wrong at its `x`, as an exponent with none does at its `e`.
        let marker = self.pos;
        self.bump();
        let digits = self.run(|b| b.is_ascii_hexdigit() || b == b'_');
        if digits.contains('_') {
            return Err(self.refuse(Departure::Underscore, start));
        }
        if digits.is_empty() {
            return Err(self.unexpected(marker));
        }
        self.after_number(start)?;
        let range = || self.error_at(ErrorKind::NumberRange, start);
        let value = u64::from_str_radix(digits, 16).map_err(|_| range())?;
        let int = if negative {
            let magnitude = i128::from(value);
            Int::Neg(i64::try_from(-magnitude).map_err(|_| range())?)
        } else {
            Int::Pos(value)
        };
        Ok(Token::Int(int))
    }

    /// What may follow a number: a type suffix is `TypeSuffix`, any other letter or digit begins nothing.
    fn after_number(&self, start: usize) -> Result<(), Fault> {
        let rest = self.rest();
        let word: &str = rest
            .get(..rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len()))
            .unwrap_or_default();
        if word.is_empty() {
            return Ok(());
        }
        if SUFFIXES.contains(&word) {
            return Err(self.refuse(Departure::TypeSuffix, start));
        }
        Err(self.unexpected(self.pos))
    }

    /// A string's value (P-string): borrowed when it holds no escape.
    fn string(&mut self) -> Result<Cow<'a, str>, Fault> {
        self.bump();
        let from = self.pos;
        let mut owned: Option<String> = None;
        loop {
            // The plain stretch up to the next quote or backslash, in one step.
            let rest = self.text.as_bytes().get(self.pos..).unwrap_or_default();
            let end = self.pos + rest.iter().position(|&b| b == b'"' || b == b'\\').unwrap_or(rest.len());
            let plain = self.advance_to(end);
            if let Some(buf) = owned.as_mut() {
                buf.push_str(plain);
            }
            let at = self.pos;
            match self.byte() {
                None => return Err(self.error_at(ErrorKind::Eof, self.pos)),
                Some(b'"') => {
                    let plain = self.text.get(from..self.pos).unwrap_or_default();
                    self.bump();
                    return Ok(owned.map_or(Cow::Borrowed(plain), Cow::Owned));
                }
                // The stretch stops only at a quote or a backslash: this is a backslash.
                Some(_) => {
                    let buf = owned
                        .get_or_insert_with(|| self.text.get(from..self.pos).unwrap_or_default().to_string());
                    let c = self.escape(at)?;
                    buf.push(c);
                }
            }
        }
    }

    /// One escape (P-string-escape, P-unicode-escape), its backslash at `at`.
    fn escape(&mut self, at: usize) -> Result<char, Fault> {
        self.bump();
        let c = match self.peek_char() {
            Some('n') => '\n',
            Some('r') => '\r',
            Some('t') => '\t',
            Some('0') => '\0',
            Some('\\') => '\\',
            Some('"') => '"',
            Some('\'') => '\'',
            Some('x') => return Err(self.refuse(Departure::HexEscape, at)),
            Some('u') => return self.unicode(at),
            Some(_) => return Err(self.unexpected(at)),
            None => return Err(self.error_at(ErrorKind::Eof, self.pos)),
        };
        self.bump();
        Ok(c)
    }

    /// `\u{..}`: one to six hex digits naming a scalar value.
    fn unicode(&mut self, at: usize) -> Result<char, Fault> {
        self.bump();
        if self.peek_char() != Some('{') {
            return Err(self.unexpected(at));
        }
        self.bump();
        let digits = self.run(|b| b.is_ascii_hexdigit());
        if self.peek_char() != Some('}') || digits.is_empty() || digits.len() > 6 {
            return Err(self.unexpected(at));
        }
        self.bump();
        u32::from_str_radix(digits, 16).ok().and_then(char::from_u32).ok_or_else(|| self.unexpected(at))
    }

    /// A char (P-char); `'''` is `BareQuoteChar` (decision S7).
    fn char(&mut self, start: usize) -> Result<char, Fault> {
        self.bump();
        let c = match self.peek_char() {
            None => return Err(self.error_at(ErrorKind::Eof, self.pos)),
            Some('\'') if self.peek_second() == Some('\'') => {
                return Err(self.refuse(Departure::BareQuoteChar, start));
            }
            Some('\'') => return Err(self.unexpected(self.pos)),
            Some('\\') => {
                let at = self.pos;
                self.escape(at)?
            }
            Some(c) => {
                self.bump();
                c
            }
        };
        match self.peek_char() {
            Some('\'') => {
                self.bump();
                Ok(c)
            }
            None => Err(self.error_at(ErrorKind::Eof, self.pos)),
            Some(_) => Err(self.unexpected(self.pos)),
        }
    }
}

/// The whole number `text` is, one integer token and nothing else but whitespace and comments around it, when it fits
/// an `i64` (stacking's integer reads go through the one number parser, so a hex field that decodes also
/// stacks, and a form the subset refuses, `1_0` or `0b1`, is no whole number). `-0` is 0.
pub(crate) fn parse_int(text: &str) -> Option<i64> {
    let mut lex = Lexer::new(text);
    let Ok(Some((Token::Int(int), _))) = lex.next() else {
        return None;
    };
    lex.finish().ok()?;
    match int {
        Int::Pos(value) => i64::try_from(value).ok(),
        Int::Neg(value) => Some(value),
        Int::Big(_) => None,
    }
}

/// The span of byte `at` of `text`, counted from the text's start.
pub(crate) fn span_at(text: &str, at: usize) -> Span {
    let mut lines = Lines::START;
    lines.span(text, at)
}

/// A cursor over a text's lines, for spans asked for in the text's order (a file's part captures): each span is counted
/// on from the last, so a file is counted once however many spans it gives. Lines and columns are counted as
/// docs/SPEC.md's Spans section says: from 1, the column in characters, `\n` ends a line and a `\r` just before a `\n`
/// is no character of its line. A span asked for behind the cursor is counted from the text's start.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Lines {
    /// The byte offset the cursor stands at, a character's start, and its line and column.
    at: usize,
    line: u32,
    column: u32,
}

impl Lines {
    pub(crate) const START: Self = Self { at: 0, line: 1, column: 1 };

    /// The span of byte `at` of `text`, a character's start; the cursor moves there.
    pub(crate) fn span(&mut self, text: &str, at: usize) -> Span {
        if at < self.at {
            *self = Self::START;
        }
        let bytes = text.as_bytes();
        let run = bytes.get(self.at..at).unwrap_or_default();
        // The characters counted on the line `at` stands on: the whole run when it ends no line, else those after its
        // last `\n`, which restart the column.
        let on_line = match run.iter().rposition(|&b| b == b'\n') {
            Some(last) => {
                let ended = run.get(..=last).unwrap_or_default().iter().filter(|&&b| b == b'\n').count();
                self.line = self.line.saturating_add(u32::try_from(ended).unwrap_or(u32::MAX));
                self.column = 1;
                run.get(last + 1..).unwrap_or_default()
            }
            None => run,
        };
        let mut chars = on_line.iter().filter(|&&b| b & 0xC0 != 0x80).count();
        if on_line.last() == Some(&b'\r') && bytes.get(at) == Some(&b'\n') {
            chars -= 1;
        }
        self.column = self.column.saturating_add(u32::try_from(chars).unwrap_or(u32::MAX));
        self.at = at;
        // Every text a span is counted in was refused first when longer than `u32::MAX` bytes (`de::check_len`, by
        // `read_seed`, the file read in `lib.rs`, the `_for_tests` entries here and `scan_paths_for_tests`), and `at`
        // is a byte of it or its end.
        #[expect(
            clippy::expect_used,
            reason = "every text is refused first when past u32::MAX bytes (de::check_len)"
        )]
        let offset =
            u32::try_from(at).expect("a text past u32::MAX bytes is refused before a span is counted in it");
        Span { line: self.line, column: self.column, offset }
    }
}

/// The tokens of `text` as their `{:?}` with line and column, for the lexer's tests alone.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn lex_for_tests(text: &str) -> Result<Vec<(String, u32, u32)>, Error> {
    crate::de::check_len(text)?;
    let mut lexer = Lexer::new(text);
    let mut lines = Lines::START;
    let mut out = Vec::new();
    while let Some((token, at)) = lexer.next().map_err(Fault::into_inner)? {
        let span = lines.span(text, at);
        out.push((format!("{token:?}"), span.line, span.column));
    }
    Ok(out)
}

/// The first token of `text` as the lexer reads it, for the name check alone (`tests/scan_check`): where it starts, as
/// a byte offset, and its word when it is an identifier. `None` for a text of trivia alone; the lexer's refusal of the
/// first token as its error.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn first_token_for_tests(text: &str) -> Result<Option<(usize, Option<String>)>, Error> {
    crate::de::check_len(text)?;
    let first = Lexer::new(text).next().map_err(Fault::into_inner)?;
    Ok(first.map(|(token, at)| match token {
        Token::Ident(word) => (at, Some(word.to_string())),
        _ => (at, None),
    }))
}

/// The span of each byte offset of `text` in `at`, asked of one cursor in that order, as (line, column): for the
/// cursor's tests alone. An offset that is no character's start of `text`, or past its end, is refused as `None`, and
/// so is a text past `u32::MAX` bytes.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn spans_for_tests(text: &str, at: &[usize]) -> Option<Vec<(u32, u32)>> {
    crate::de::check_len(text).ok()?;
    let mut lines = Lines::START;
    at.iter()
        .map(|&at| {
            text.is_char_boundary(at).then(|| lines.span(text, at)).map(|span| (span.line, span.column))
        })
        .collect()
}

/// The characters RON 0.10.1 skips as whitespace beyond space, tab, `\n` and `\r`: each is the departure `OddSpace`.
pub(crate) fn odd_space(c: char) -> bool {
    matches!(c, '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{200E}' | '\u{200F}' | '\u{2028}' | '\u{2029}')
}

/// `odd_space`, for the tests that hold their lists of odd spaces to it.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn odd_space_for_tests(c: char) -> bool {
    odd_space(c)
}

/// A character that may begin a raw identifier's name after `r#` in RON 0.10.1, and that goes on one.
pub(crate) fn raw_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '+' | '-') || ident_like(c)
}

/// Whether `b` is one of the four plain spaces the lexer steps over: space, tab, `\n` and `\r`. The one statement of
/// them, read by the lexer's `skip`, `ends::skip`, `fast`'s trivia and `fields::is_space`.
#[inline]
pub(crate) fn plain_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

/// `plain_space`, for `diff/`, which reads the lexer's four plain spaces through it, not from a copy of its own.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn plain_space_for_tests(c: char) -> bool {
    u8::try_from(c).is_ok_and(plain_space)
}

/// A character a raw name runs over after `r#`, as `flatten::name_of` and `fields::Scan::ident` read one: a
/// `raw_ident_char` that is no odd space, which RON reads as whitespace. The one statement of the rule.
pub(crate) fn raw_name_char(c: char) -> bool {
    raw_ident_char(c) && !odd_space(c)
}

/// A character a name runs over, as `flatten::name_of`, `fields::Scan::ident` and `Lexer::ident` read one: an ASCII
/// letter, digit or `_`, or an `ident_like` character that is no odd space. The lexer's identifier begins with an
/// `ident_start` or an `ident_like` character (`Lexer::next`), a name with a `name_start`: the two differ on a numeral
/// past ASCII (see `name_start`).
pub(crate) fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || (ident_like(c) && !odd_space(c))
}

/// A character a part's name begins with, as `flatten::name_of` and `fields::Scan::ident` read one: a `name_char` that
/// is no Unicode numeral (`is_numeric`), so neither an ASCII digit nor U+0663 begins one. The lexer reads a token's
/// first character otherwise, by `ident_start` or `ident_like`, so U+0663, U+216B and U+00B2 begin a word of a value
/// there and no name here: a deliberate divergence, a name's rule and a token's
/// being two.
pub(crate) fn name_start(c: char) -> bool {
    name_char(c) && !c.is_numeric()
}

/// Whether `text`, what follows a sign, begins with one of RON's float words (`INF_NAN`) as a whole word, ended as
/// `ident` ends one. RON 0.10.1 reads `+inf`, `-NaN` and the rest signed only where no identifier character follows
/// (`parse.rs` 748-775, `consume_ident` at 659), so `-infinity` and `-infx` are no float words.
fn float_word(text: &str) -> bool {
    let end = text.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(text.len());
    let (word, after) = text.split_at(end);
    let whole = after.chars().next().is_none_or(|c| !name_char(c));
    whole && INF_NAN.contains(&word)
}

/// Whether `c` begins an identifier the subset reads: an ASCII letter or `_`.
pub(crate) fn ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

/// A non-ASCII character RON 0.10.1 might read into an identifier (its XID_Start or XID_Continue), which is
/// `NonAsciiIdent` (decision S2). std has no XID tables, so every non-ASCII character counts but those Unicode keeps
/// out of XID by their class: whitespace, controls and the byte order mark U+FEFF. Those stay `Unexpected`. Wider than
/// XID is safe: a character RON neither reads into an identifier nor skips is refused by RON too, so the departure
/// never stands against a text RON reads otherwise; narrower is not (a combining mark such as U+0306 continues `o` in
/// RON).
pub(crate) fn ident_like(c: char) -> bool {
    !c.is_ascii() && !c.is_whitespace() && !c.is_control() && c != '\u{FEFF}'
}
