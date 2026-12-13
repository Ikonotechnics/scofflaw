//! Where a part ends. A part is captured by finding its end alone, by the subset's
//! literal and comment rules, and its text is checked when it is decoded: the end-finder refuses nothing it can step
//! over, departures included (a raw string, a byte string, a raw identifier, a `\u{..}` or `\x..` escape), so their
//! refusal falls at the part's decode.
//!
//! It must agree with the lexer (`lex.rs`) on where every token the lexer reads begins and ends: the shared check
//! `tests/scan_check/mod.rs` holds the two together on the corpus, the seeded differential and the fuzz target. Where
//! the lexer refuses (a raw string, a byte string, an odd space), that check compares nothing, so `diff/`'s
//! `ron_ends_disagree` holds the end-finder to RON 0.10.1 there, on its seeded lists and every fuzz input.
//!
//! An overwrite, which is applied and never decoded, is checked here when it is applied (`check_overwrite`):
//! lexed outside its values, each value stepped over by `part_end` as the scan steps over a part.

use crate::PartAt;
use crate::error::{Error, Fault};
use crate::flatten::Written;
use crate::lex::{Lexer, PART_DEPTH, Token, odd_space, plain_space};

/// From a value's first token at byte `from` of `text` (whitespace and comments before it are skipped), the byte offset
/// just past its last token: the token after which, at depth 0, the next token is `,` or a closer, or the text ends.
///
/// Brackets of any kind count one depth, their kinds unmatched (the decode refuses a mismatch). Strings `"…"` with `\`
/// taking the next character, raw strings `r"…"` and `r#…#"…"#…#`, byte strings `b"…"`, `br"…"` and `br#"…"#`, chars
/// `'…'` and byte chars `b'…'` (one character or one escape), line comments to the line's end and block comments
/// nested as the lexer's `block_comment` nests them: none of their contents count.
///
/// A token ends where the lexer ends it, so a literal straight after any other token is seen as one (`a:r"x\"`,
/// `a-r"x\"`): a word is an identifier or a number as the lexer reads one (`word`; a number's `.`, sign and exponent
/// stay on it, and `+`, `-` and `.` end an identifier), and any other ASCII character is a token of its own. An odd
/// space (`lex::odd_space`) is RON's whitespace and ends a word; the lexer refuses it, and it is kept in the part: one
/// after a token joins the part, one before the first token is the caller's (it counts as no token, so `from` at an odd
/// space then a `,` has no end).
///
/// `None` when a string, char or block comment does not close, when the text ends inside a bracket, when no token
/// stands at `from`, or when `from` is past the text's end or inside a character. The result is a character boundary
/// of `text`. No depth limit (the decode holds it); a counter, no allocation.
pub(crate) fn part_end(text: &str, from: usize) -> Option<usize> {
    ends(text, from).map(|found| found.part)
}

/// A value's two ends (`ends`): `part`, `part_end`'s answer, and `last`, the end of the value's last token. The two
/// differ by the odd spaces after that token and the space and comments among them, which `part_end` keeps in the part
/// and `fields::named_fields` leaves out of a value (`check_overwrite`).
#[derive(Clone, Copy)]
struct Ends {
    part: usize,
    last: usize,
}

/// `part_end`, and beside it the end of the value's last token (`Ends`).
#[inline(always)]
fn ends(text: &str, from: usize) -> Option<Ends> {
    if !text.is_char_boundary(from) {
        return None;
    }
    let bytes = text.as_bytes();
    let mut pos = from;
    let mut depth = 0usize;
    // Past the last token read and the odd spaces after it, then past that token alone; `None` until a token is read.
    let mut so_far: Option<Ends> = None;
    loop {
        pos = skip(bytes, pos)?;
        let Some(&b) = bytes.get(pos) else {
            return if depth == 0 { so_far } else { None };
        };
        let odd = odd_space_len(text, pos);
        if odd > 0 {
            pos += odd;
            so_far = so_far.map(|read| Ends { part: pos, ..read });
            continue;
        }
        pos = match b {
            b'(' | b'[' | b'{' => {
                depth += 1;
                pos + 1
            }
            b')' | b']' | b'}' | b',' if depth == 0 => return so_far,
            b')' | b']' | b'}' => {
                depth -= 1;
                pos + 1
            }
            b',' => pos + 1,
            b'"' => string(bytes, pos + 1)?,
            b'\'' => char_end(text, pos + 1)?,
            b'r' => match raw(bytes, pos + 1) {
                Some(after) => after?,
                None => word(text, pos),
            },
            b'b' => match bytes.get(pos + 1) {
                Some(b'"') => string(bytes, pos + 2)?,
                Some(b'\'') => char_end(text, pos + 2)?,
                Some(b'r') => match raw(bytes, pos + 2) {
                    Some(after) => after?,
                    None => word(text, pos),
                },
                _ => word(text, pos),
            },
            // Any other ASCII character is a token of its own: a `:`, a `/` that begins no comment (`skip` took
            // those), a `#`, or one the lexer refuses.
            b if b.is_ascii() && !lexer_word_start(b) => pos + 1,
            // A character past ASCII that is no odd space begins a word too: the lexer refuses it in a word's place or
            // after one.
            _ => word(text, pos),
        };
        so_far = Some(Ends { part: pos, last: pos });
    }
}

/// An overwrite's text checked when it is applied, in one pass: lexed outside its fields' values, so
/// a departure in its name, its brackets, its field names, colons and commas or the trivia among them (an odd space
/// before its name, a field's name or a value's first token, a raw name) is refused with the lexer's error, placed at
/// its line and column in `file`, the file that wrote it. Each field's value, from its first token to the end of its
/// last, is stepped over by one walk of `part_end`'s (`ends`), as the scan steps over a part, so a
/// departure inside it is refused when the patched part is decoded (`dep_in_overwrite`). That is the value
/// `fields::named_fields` hands on, so an odd space after its last token, which the patch leaves out, is lexed here as
/// trivia and refused at its place. A field whose `:` is followed, past trivia, by a `,` or the close has no value and
/// is refused at that token with the lexer's message for it: written into the base part it would let the
/// one-pass write put a comment where one write after another does not. A value whose last token is a lone `/` (one
/// that begins no comment) is refused at the `/` as the lexer refuses it: written into the base part it
/// would join a comment after the value it replaces. A lone `/` before another token of the value is left to the
/// decode. A value whose end is not found is lexed with the rest of the text, and no walk follows it, so the check is
/// linear in the text. The token closing the overwrite's outer bracket ends it: anything after that but space and
/// comments is refused as the decode refuses a token after a value.
pub(crate) fn check_overwrite(written: &Written<'_>, file: &str) -> Result<(), Error> {
    let text = written.text;
    let place = |fault: Fault| {
        let at = PartAt::File { line: written.start.line, column: written.start.column };
        fault.into_inner().placed(file, &at)
    };
    let mut lex = Lexer::nested(text, PART_DEPTH);
    // The brackets the overwrite's lexed tokens hold open: a value stepped over opens none.
    let mut open = 0usize;
    // Set once a value's end is not found: the rest is lexed, with no further walk of `ends`.
    let mut lexing = false;
    while let Some((token, _)) = lex.next().map_err(place)? {
        match token {
            Token::Open(_) => open += 1,
            Token::Close(_) => {
                open = open.saturating_sub(1);
                if open == 0 {
                    return lex.finish().map_err(place);
                }
            }
            Token::Colon
                if open == 1 && matches!(lex.trivia().map_err(place)?, Some(b',' | b')' | b']' | b'}')) =>
            {
                // A field with no value: its `:` is followed, past trivia, by a `,` or the close, refused
                // at that token with the lexer's message for it.
                return Err(place(lex.unexpected(lex.offset())));
            }
            Token::Colon if !lexing && lex.trivia().map_err(place)?.is_some() => {
                match ends(text, lex.offset()) {
                    Some(value) => {
                        lex.seek(value.last);
                        // A lone `/` last, one that begins no comment (`ends` steps over those), would join a comment
                        // after the value it replaces in the base part, so it is lexed, and refused as the lexer
                        // refuses it, at its place.
                        let slash =
                            lex.offset().checked_sub(1).filter(|&at| text.as_bytes().get(at) == Some(&b'/'));
                        if let Some(slash) = slash {
                            lex.seek(slash);
                        }
                    }
                    None => lexing = true,
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Past spaces, tabs, line ends and comments (the lexer's `skip`, its odd spaces left as text); `None` when a block
/// comment does not close.
pub(crate) fn skip(bytes: &[u8], mut pos: usize) -> Option<usize> {
    loop {
        match (bytes.get(pos), bytes.get(pos + 1)) {
            (Some(&b), _) if plain_space(b) => pos += 1,
            (Some(b'/'), Some(b'/')) => {
                let rest = bytes.get(pos..).unwrap_or_default();
                pos += rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
            }
            (Some(b'/'), Some(b'*')) => pos = block_comment(bytes, pos)?,
            _ => return Some(pos),
        }
    }
}

/// Past a block comment opening at `pos`, nesting as the lexer's `block_comment` does: a `/*` or `*/` is read as a pair
/// from the left, so `/*/` opens one and holds a `/`.
fn block_comment(bytes: &[u8], mut pos: usize) -> Option<usize> {
    let mut levels = 0usize;
    loop {
        match (bytes.get(pos)?, bytes.get(pos + 1)) {
            (b'/', Some(b'*')) => {
                levels += 1;
                pos += 2;
            }
            (b'*', Some(b'/')) => {
                levels -= 1;
                pos += 2;
                if levels == 0 {
                    return Some(pos);
                }
            }
            _ => pos += 1,
        }
    }
}

/// Past a string's closing quote, its body starting at `pos`; a `\` takes the byte after it, which is never a quote
/// when it begins a character of more than one byte (those bytes are all past ASCII). `None` when it does not close.
fn string(bytes: &[u8], mut pos: usize) -> Option<usize> {
    loop {
        match bytes.get(pos)? {
            b'"' => return Some(pos + 1),
            b'\\' => pos += 2,
            _ => pos += 1,
        }
    }
}

/// A raw string whose `r` stands just before `pos`: `Some(Some(end))` past its closing quote and hashes,
/// `Some(None)` when it does not close, `None` when no raw string starts here (no quote after the hashes, as in a raw
/// identifier `r#name`).
fn raw(bytes: &[u8], pos: usize) -> Option<Option<usize>> {
    let rest = bytes.get(pos..).unwrap_or_default();
    let hashes = rest.iter().position(|&b| b != b'#').unwrap_or(rest.len());
    if bytes.get(pos + hashes) != Some(&b'"') {
        return None;
    }
    let mut at = pos + hashes + 1;
    Some(loop {
        let Some(&b) = bytes.get(at) else { break None };
        at += 1;
        if b == b'"' {
            let closing = bytes.get(at..).unwrap_or_default();
            let run = closing.iter().take(hashes).take_while(|&&h| h == b'#').count();
            if run == hashes {
                break Some(at + hashes);
            }
        }
    })
}

/// Past a char's closing quote, its body starting at `pos`: one character or one escape, then `'`. An escape is `\`
/// and one character, `\u{` and its hex digits and `}`, or `\x` and up to two hex digits. `None` when no `'` follows.
fn char_end(text: &str, pos: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let after = match bytes.get(pos)? {
        b'\\' => match (bytes.get(pos + 1)?, bytes.get(pos + 2)) {
            (b'u', Some(b'{')) => {
                let digits = hex_run(bytes, pos + 3, usize::MAX);
                if bytes.get(pos + 3 + digits) != Some(&b'}') {
                    return None;
                }
                pos + 4 + digits
            }
            (b'x', _) => pos + 2 + hex_run(bytes, pos + 2, 2),
            _ => pos + 1 + text.get(pos + 1..)?.chars().next()?.len_utf8(),
        },
        _ => pos + text.get(pos..)?.chars().next()?.len_utf8(),
    };
    (bytes.get(after) == Some(&b'\'')).then_some(after + 1)
}

/// How many hex digits start at `pos`, at most `most`.
fn hex_run(bytes: &[u8], pos: usize, most: usize) -> usize {
    bytes.get(pos..).unwrap_or_default().iter().take(most).take_while(|b| b.is_ascii_hexdigit()).count()
}

/// Whether an ASCII byte begins a word: an identifier's first character or a number's (`Lexer::next`: a letter, a
/// digit, `_` or a sign). Any other ASCII byte is a token of its own, `.` too: a `.` that begins no word is a token of
/// its own, so `.5` split as `.` and `5` ends where `.5` does.
fn lexer_word_start(b: u8) -> bool {
    ident_byte(b) || number_start(b)
}

/// Whether an ASCII byte begins a number (`Lexer::number`): a digit or a sign. A `.` begins none here: one that begins
/// no word is a token of its own, so `.5` split as `.` and `5` ends where `.5` does.
fn number_start(b: u8) -> bool {
    matches!(b, b'0'..=b'9' | b'+' | b'-')
}

/// Whether an ASCII byte goes on an identifier (`Lexer::ident`): a letter, a digit or `_`.
fn ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Past the word whose first character stands at `start`, ending it where the lexer ends the token it begins, so no
/// literal's start is hidden inside it (`a-r"x\"` is `a`, `-` and a raw string, as `a:r"x\"` is).
///
/// A word that begins with a digit, `.` or a sign is a number, read as `Lexer::number` reads one: a sign, digits (and
/// `_`), a `.` when a digit follows it (`.5` too, which the lexer refuses), an exponent `e` or `E` with its sign when a
/// digit follows them, and then what `Lexer::after_number` refuses on it (letters, digits and `_`, so `0x1F` and `1u8`
/// are one word). A `.` or a sign that begins no digits is a token of its own (the lexer refuses it). Any other word is
/// an identifier's: letters, digits and `_`, ended by `+`, `-` and `.` as by any other ASCII byte that is no
/// `ident_byte`. On either, every character past ASCII but an odd space goes on it (an identifier's in RON, refused by
/// the lexer), so it ends at a character boundary. `ends` never begins a word at a `.` (`lexer_word_start`): a `.` that
/// begins no word is a token of its own, so `.5` split as `.` and `5` ends where `.5` does; a word begun
/// at a `.` here is read as the lexer reads it, which the `words` test asks directly.
fn word(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let at = |i: usize| bytes.get(i).copied();
    let digit = |i: usize| at(i).is_some_and(|b| b.is_ascii_digit());
    let digits = |i: usize| {
        i + bytes
            .get(i..)
            .unwrap_or_default()
            .iter()
            .take_while(|&&b| b.is_ascii_digit() || b == b'_')
            .count()
    };
    let mut pos = start;
    if at(start).is_some_and(|b| number_start(b) || b == b'.') {
        if matches!(at(pos), Some(b'+' | b'-')) {
            pos += 1;
        }
        let first = pos;
        pos = digits(pos);
        if at(pos) == Some(b'.') && digit(pos + 1) {
            pos = digits(pos + 1);
        }
        if pos == first {
            return start + 1;
        }
        if matches!(at(pos), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(at(pos + 1), Some(b'+' | b'-')));
            if digit(pos + 1 + sign) {
                pos = digits(pos + 1 + sign);
            }
        }
    }
    while let Some(&b) = bytes.get(pos) {
        if b.is_ascii() {
            if !ident_byte(b) {
                break;
            }
            pos += 1;
        } else {
            match text.get(pos..).and_then(|rest| rest.chars().next()) {
                Some(c) if !odd_space(c) => pos += c.len_utf8(),
                _ => break,
            }
        }
    }
    pos
}

/// The length in bytes of the odd space starting at `pos` (`lex::odd_space`), 0 where none does.
pub(crate) fn odd_space_len(text: &str, pos: usize) -> usize {
    match text.as_bytes().get(pos) {
        Some(&b) if b.is_ascii() => usize::from(odd_space(char::from(b))),
        Some(_) => text
            .get(pos..)
            .and_then(|rest| rest.chars().next())
            .filter(|&c| odd_space(c))
            .map_or(0, char::len_utf8),
        None => 0,
    }
}

/// Past the odd spaces from byte `from` of `text` and the whitespace and comments among and after them, by the
/// end-finder's rules (`skip`, `odd_space_len`): where the token after them starts, `from` itself where no
/// odd space stands. `None` when a block comment does not close. RON skips odd spaces as whitespace, so a part's name
/// is read from here (`name_of`), and the derived read asks whether a token follows an odd space here.
pub(crate) fn past_odd_spaces(text: &str, mut from: usize) -> Option<usize> {
    loop {
        let odd = odd_space_len(text, from);
        if odd == 0 {
            return Some(from);
        }
        from = skip(text.as_bytes(), from + odd)?;
    }
}

/// `part_end`, for the library's tests and the differential alone.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn part_end_for_tests(text: &str, from: usize) -> Option<usize> {
    part_end(text, from)
}

/// `check_overwrite` on `text` as an overwrite written at the start of a file, for the library's tests alone.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn check_overwrite_for_tests(text: &str) -> Result<(), Error> {
    let start = crate::error::LineColumn { line: 1, column: 1 };
    check_overwrite(&Written { text, start }, "test.scaffold")
}

/// The floor check, `short_of` alone, of the crate's tests' shared module: a unit test holds its count to a floor by
/// the check every test goes through (`tests/common/floor.rs`), this module's and `fields`' alike.
#[cfg(test)]
#[path = "../tests/common/floor.rs"]
pub(crate) mod floor;

#[cfg(test)]
mod words {
    use super::floor::short_of;
    use super::word;
    use crate::lex::Lexer;

    /// Words and what may follow one: each pair the lexer reads a first token of.
    const HEADS: &[&str] = &[
        "a", "abc", "a_b1", "_x", "r", "b", "e", "1", "12", "1.5", "-2", "+2", "-2.5", ".5", "-.5", "1e3",
        "1e-3", "1E+3", "-2.5e+10", "1_000", "0x1F", "-0x1e", "0", "inf",
    ];
    const TAILS: &[&str] =
        &["", "-r\"x\"", "+r\"x\"", ".r\"x\"", "-1", "+1", ".5", ",", ")", " ", ":", "-", "+", "."];

    /// Fewer texts whose first token the lexer reads than this, and the comparison reads too little to stand
    /// (`common::short_of`).
    const COMPARED_FLOOR: usize = 200;

    /// `word` ends where the lexer ends the token a word begins: a number's `.`, sign and exponent stay on it (`1.5`,
    /// `1e-3`, `-2`), and `+`, `-` and `.` end an identifier (`a-r"x"` is `a` first) and a number they do not continue.
    #[test]
    fn a_word_ends_where_the_lexers_token_does() {
        let mut compared = 0;
        let mut wrong = Vec::new();
        for head in HEADS {
            for tail in TAILS {
                let text = format!("{head}{tail}");
                let mut lex = Lexer::new(&text);
                let Ok(Some(_)) = lex.next() else { continue };
                compared += 1;
                let (want, got) = (lex.offset(), word(&text, 0));
                if got != want {
                    wrong.push(format!("{text:?}: the lexer ends its token at {want}, word at {got}"));
                }
            }
        }
        let short = short_of(compared, COMPARED_FLOOR, "texts whose first token the lexer read");
        assert_eq!(short, None);
        assert!(wrong.is_empty(), "{} words differ:\n{}", wrong.len(), wrong.join("\n"));
    }
}
