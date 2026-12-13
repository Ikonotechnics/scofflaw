//! The byte scanner: a file's entry list read by bytes where the file keeps to a narrow
//! subset, and handed over to the derived read (`scan.rs`) wherever it does not. The derived read is the oracle: a file
//! the scanner takes reads to the same entries, every field and every part's text, line and column, as the derived
//! read gives it (`tests/scan_check` `paths_disagree`, on the corpus, the seeded files and every fuzz input).
//!
//! The subset, all else handed over:
//!
//! - Trivia is space, tab, CR and LF alone. A `/` or any other byte where trivia could stand hands the file over, so a
//!   comment or an odd space is the derived read's.
//! - A list of bare `(…)` entries, trailing commas allowed. A named `Entry(` hands over.
//! - Fields `id`, `from`, `abstract`, `with`, `parts`, `overwrites` and `drop`, each at most once, `id` present.
//!   `uses`, an unknown field or a doubled one hands over.
//! - Strings in printable ASCII (0x20 to 0x7E) with no `\`, so each is the file's text as the derived read borrows it.
//! - `true` and `false`, followed by no identifier character.
//! - Each part and overwrite captured by `ends::part_end` from its first byte, which must be printable ASCII and no
//!   `/`; each part placed by one `Lines` cursor over the file, as the derived read places it.
//! - After the list's `]`, trivia alone.
//!
//! The cap is the derived read's (`PastCap`): an entry's bare `(` past `cap` entries is `OverCap`, read no further.

use std::borrow::Cow;

use crate::ends::part_end;
use crate::error::LineColumn;
use crate::flatten::{Entry, Written};
use crate::lex::{Lines, plain_space};
use crate::scan::ParseFault;

/// `text`'s entries, at most `cap` of them, read by bytes: `None` hands the file over to the derived read, and the
/// only error is `OverCap`, at a bare `(` past `cap` entries.
pub(crate) fn entries(text: &str, cap: usize) -> Option<Result<Vec<Entry<'_>>, ParseFault>> {
    let mut s = Scanner { text, pos: 0, lines: Lines::START };
    s.trivia();
    s.eat(b'[')?;
    let mut out = Vec::new();
    loop {
        s.trivia();
        match s.peek()? {
            b']' => break,
            b'(' if out.len() >= cap => return Some(Err(ParseFault::OverCap)),
            b'(' => out.push(s.entry()?),
            _ => return None,
        }
        s.trivia();
        match s.peek()? {
            b',' => s.pos += 1,
            b']' => break,
            _ => return None,
        }
    }
    s.pos += 1;
    s.trivia();
    (s.pos == text.len()).then_some(Ok(out))
}

/// An entry's fields the scanner reads, each at most once.
#[derive(Clone, Copy)]
enum Field {
    Id,
    From,
    Abstract,
    With,
    Parts,
    Overwrites,
    Drop,
}

impl Field {
    /// The field's bit in the set of fields an entry has written.
    const fn bit(self) -> u8 {
        match self {
            Self::Id => 1,
            Self::From => 2,
            Self::Abstract => 4,
            Self::With => 8,
            Self::Parts => 16,
            Self::Overwrites => 32,
            Self::Drop => 64,
        }
    }
}

/// The scanner's place in a file, and the one cursor its parts are placed by.
struct Scanner<'a> {
    text: &'a str,
    pos: usize,
    lines: Lines,
}

impl<'a> Scanner<'a> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }

    fn eat(&mut self, b: u8) -> Option<()> {
        (self.peek()? == b).then(|| self.pos += 1)
    }

    /// Past space, tab, CR and LF: the scanner's whole trivia.
    fn trivia(&mut self) {
        let rest = self.text.as_bytes().get(self.pos..).unwrap_or_default();
        self.pos += rest.iter().position(|&b| !plain_space(b)).unwrap_or(rest.len());
    }

    /// A run of ASCII letters, digits and `_`; a non-ASCII byte after it is left for the caller to refuse.
    fn word(&mut self) -> &'a str {
        let rest = self.text.as_bytes().get(self.pos..).unwrap_or_default();
        let len = rest.iter().position(|&b| !(b.is_ascii_alphanumeric() || b == b'_')).unwrap_or(rest.len());
        let word = self.text.get(self.pos..self.pos + len).unwrap_or_default();
        self.pos += len;
        word
    }

    /// One entry from its `(` to its `)`.
    fn entry(&mut self) -> Option<Entry<'a>> {
        self.eat(b'(')?;
        let mut e = Entry::default();
        let mut seen = 0u8;
        loop {
            self.trivia();
            if self.eat(b')').is_some() {
                break;
            }
            let field = match self.word() {
                "id" => Field::Id,
                "from" => Field::From,
                "abstract" => Field::Abstract,
                "with" => Field::With,
                "parts" => Field::Parts,
                "overwrites" => Field::Overwrites,
                "drop" => Field::Drop,
                _ => return None,
            };
            let bit = field.bit();
            if seen & bit != 0 {
                return None;
            }
            seen |= bit;
            self.trivia();
            self.eat(b':')?;
            self.trivia();
            match field {
                Field::Id => e.id = Cow::Borrowed(self.string()?),
                Field::From => e.from = Cow::Borrowed(self.string()?),
                Field::Abstract => {
                    e.is_abstract = match self.word() {
                        "true" => true,
                        "false" => false,
                        _ => return None,
                    }
                }
                Field::With => e.with = self.strings()?,
                Field::Drop => e.drop = self.strings()?,
                Field::Parts => {
                    let mut parts = Vec::new();
                    self.values(|text, start| parts.push(Written { text, start }))?;
                    e.parts = parts;
                }
                Field::Overwrites => {
                    let mut overwrites = Vec::new();
                    self.values(|text, start| overwrites.push(Written { text, start }))?;
                    e.overwrites = overwrites;
                }
            }
            self.trivia();
            match self.peek()? {
                b',' => self.pos += 1,
                b')' => {
                    self.pos += 1;
                    break;
                }
                _ => return None,
            }
        }
        (seen & Field::Id.bit() != 0).then_some(e)
    }

    /// A string of printable ASCII with no `\`: its text between the quotes.
    fn string(&mut self) -> Option<&'a str> {
        self.eat(b'"')?;
        let rest = self.text.as_bytes().get(self.pos..)?;
        let len = rest.iter().position(|&b| !(0x20..=0x7E).contains(&b) || b == b'"' || b == b'\\')?;
        if rest.get(len) != Some(&b'"') {
            return None;
        }
        let body = self.text.get(self.pos..self.pos + len)?;
        self.pos += len + 1;
        Some(body)
    }

    /// A list of strings.
    fn strings(&mut self) -> Option<Vec<Cow<'a, str>>> {
        let mut out = Vec::new();
        self.list(|s| {
            out.push(Cow::Borrowed(s.string()?));
            Some(())
        })?;
        Some(out)
    }

    /// A list of values, each captured by `part_end` from its first byte and handed to `keep` with its text and the
    /// line and column it starts at in the file.
    fn values(&mut self, mut keep: impl FnMut(&'a str, LineColumn)) -> Option<()> {
        self.list(|s| {
            let start = s.pos;
            let first = s.peek()?;
            if !first.is_ascii_graphic() || first == b'/' {
                return None;
            }
            let end = part_end(s.text, start)?;
            let text = s.text.get(start..end)?;
            keep(text, s.lines.span(s.text, start).line_column());
            s.pos = end;
            Some(())
        })
    }

    /// `[`, elements by `element` with commas between and one after the last allowed, `]`.
    fn list(&mut self, mut element: impl FnMut(&mut Self) -> Option<()>) -> Option<()> {
        self.eat(b'[')?;
        loop {
            self.trivia();
            if self.eat(b']').is_some() {
                return Some(());
            }
            element(self)?;
            self.trivia();
            match self.peek()? {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Some(());
                }
                _ => return None,
            }
        }
    }
}
