//! The oracle: RON 0.10.1 answering what scofflaw's decoder must answer on the subset, the comparator that holds the
//! two to the rules of `judge`, and the seeded generator that feeds it.
//!
//! The zoo is the library's own `tests/zoo/mod.rs`, included by path so a case means the same here and there.

#[path = "../../tests/zoo/mod.rs"]
pub mod zoo;

pub mod generator;

/// The skip held to the read, shared with the library's `tests/skip.rs`.
#[path = "../../tests/skip_check/mod.rs"]
pub mod skip_check;

pub use skip_check::skip_disagrees;

/// The scan's checks: the end-finder and a part's name held to the lexer, and the byte scanner to the derived
/// read, shared with the library's `tests/ends.rs`, `tests/names.rs` and `tests/fast.rs`.
#[path = "../../tests/scan_check/mod.rs"]
pub mod scan_check;

pub use scan_check::{Checked, ends_disagree, names_disagree, paths_disagree};

pub use generator::{FILE_MARKS, Gen, MAX_INPUT, NAME_MARKS, ODD_SPACES, PART_MARKS, ScanGen};

use std::cell::Cell;

use serde::de::{DeserializeOwned, Deserializer, EnumAccess, IgnoredAny, VariantAccess, Visitor};

/// At most this many brackets open at once in scofflaw's read (docs/SPEC.md, P-depth-limit; `src/lex.rs` `DEPTH`,
/// which the crate does not export): `diff/tests/differential.rs` `the_depth_is_the_crates` holds it to the read, which
/// takes this many and refuses one more as `TooDeep`.
pub const DEPTH: usize = 128;

/// RON's own recursion limit counts reader levels, which are more than brackets, so the oracle raises it above
/// any count a `DEPTH`-bracket input reaches.
pub const RON_LIMIT: usize = 4 * DEPTH + 8;

/// RON 0.10.1 as a `Decoder`.
pub struct Ron;

impl zoo::Decoder for Ron {
    fn decode<T: DeserializeOwned>(&self, text: &str) -> Result<T, String> {
        ron::Options::default().with_recursion_limit(RON_LIMIT).from_str(text).map_err(|e| e.to_string())
    }
}

/// scofflaw's decoder as a `Decoder`, its error's text as it displays.
pub struct Ours;

impl zoo::Decoder for Ours {
    fn decode<T: DeserializeOwned>(&self, text: &str) -> Result<T, String> {
        scofflaw::from_str(text).map_err(|e| e.to_string())
    }
}

/// scofflaw's decoder as a `Decoder` that keeps whether its last refusal was by a listed departure (`Refused`), the one
/// error `judge` lets stand against RON's acceptance, so `compare` reads the kind and not the text.
#[derive(Default)]
struct Kept {
    departure: Cell<Option<scofflaw::Departure>>,
}

impl zoo::Decoder for Kept {
    fn decode<T: DeserializeOwned>(&self, text: &str) -> Result<T, String> {
        let read = scofflaw::from_str(text);
        self.departure.set(match &read {
            Err(scofflaw::Error { kind: scofflaw::ErrorKind::Refused(departure), .. }) => Some(*departure),
            _ => None,
        });
        read.map_err(|e| e.to_string())
    }
}

/// What scofflaw answers on one case: the value's `{:?}`, or its refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OursRead {
    Accepts(String),
    /// Refused by a listed departure (`ErrorKind::Refused`): the departure it names, with the error's text.
    Departure(scofflaw::Departure, String),
    /// Refused by any other error, with its text.
    Refuses(String),
}

/// The comparator's answer on one case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Agree,
    /// Why the two decoders disagree, with both answers.
    Disagree(String),
}

/// `text` decoded as the zoo type `ty` by scofflaw and by RON, judged by `judge`. A type the zoo does not hold
/// disagrees.
pub fn compare(ty: &str, text: &str) -> Verdict {
    let kept = Kept::default();
    let ours = zoo::decode_as(&kept, ty, text).map(|read| match (read, kept.departure.get()) {
        (Ok(value), _) => OursRead::Accepts(value),
        (Err(e), Some(departure)) => OursRead::Departure(departure, e),
        (Err(e), None) => OursRead::Refuses(e),
    });
    let (Some(ours), Some(ron)) = (ours, zoo::decode_as(&Ron, ty, text)) else {
        return Verdict::Disagree(format!("the zoo has no type {ty}"));
    };
    judge(text, ours, ron)
}

/// Two answers on `text` judged: both accept with equal values, both refuse, or we refuse by a listed
/// departure where RON accepts, agree; an acceptance of ours where RON refuses, any other error of ours where RON
/// accepts, or two unequal values, disagree. A departure of ours where RON accepts agrees only where the text shows
/// that departure (`shows`): a refusal that names a departure the text does not hold would pass for
/// agreement on any text RON reads. `compare`'s one judgement, apart so a test can show each arm firing.
pub fn judge(text: &str, ours: OursRead, ron: Result<String, String>) -> Verdict {
    match (ours, ron) {
        (OursRead::Accepts(a), Ok(b)) if a == b => Verdict::Agree,
        (OursRead::Accepts(a), Ok(b)) => Verdict::Disagree(format!("both accept: ours {a}, RON's {b}")),
        (OursRead::Accepts(a), Err(e)) => Verdict::Disagree(format!("ours accepts {a}, RON refuses: {e}")),
        (OursRead::Departure(departure, _), Ok(_)) if shows(departure, text) => Verdict::Agree,
        (OursRead::Departure(departure, e), Ok(b)) => Verdict::Disagree(format!(
            "ours refuses by {departure:?} ({e}), which the text does not show; RON accepts {b}"
        )),
        (OursRead::Refuses(e), Ok(b)) => {
            Verdict::Disagree(format!("ours refuses, by no departure ({e}); RON accepts {b}"))
        }
        (OursRead::Departure(..) | OursRead::Refuses(_), Err(_)) => Verdict::Agree,
    }
}

/// RON's type suffixes (`parse.rs` 333-382), a number's `TypeSuffix`.
const SUFFIXES: [&str; 12] =
    ["i8", "i16", "i32", "i64", "i128", "u8", "u16", "u32", "u64", "u128", "f32", "f64"];

/// Whether `text` holds what `departure` refuses, anywhere in it: the characters every text of that departure has
/// (docs/SPEC.md, Departures), read from the text alone and not from the library. It is the least a refusal must
/// show, not a proof that the refusal stands where the form does: a text with no `0b` in it is no `BinaryInt`, and one
/// with it may still be refused for something else. A departure with no row here shows in no text, so a new one reads
/// red until its row is written.
pub fn shows(departure: scofflaw::Departure, text: &str) -> bool {
    use scofflaw::Departure as D;
    let has = |form: &str| text.contains(form);
    match departure {
        D::RawString => has("r\"") || has("r#"),
        D::ByteString => has("b\"") || has("br\"") || has("br#"),
        // Any string where a byte buffer is read.
        D::Base64Bytes => has("\""),
        D::ByteChar => has("b'"),
        D::BinaryInt => has("0b"),
        D::OctalInt => has("0o"),
        D::TypeSuffix => SUFFIXES.iter().any(|suffix| has(suffix)),
        D::Underscore => has("_"),
        D::InfNan => has("inf") || has("NaN"),
        D::Extension => has("#"),
        // Each level of the read's depth is a bracket written.
        D::TooDeep => text.bytes().filter(|b| matches!(b, b'(' | b'[' | b'{')).count() > DEPTH,
        D::RawIdent => has("r#"),
        D::NonAsciiIdent => !text.is_ascii(),
        D::HexEscape => has("\\x"),
        // Written out here and not read from `ODD_SPACES`, which the generator draws from: were this that list, a list
        // short of a space would fail the corpus here first and never reach the check that names the space
        // (`tests/odd_spaces.rs`). A space the lexer learns reads red on the first text that holds it.
        D::OddSpace => text.chars().any(|c| {
            matches!(c, '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{200E}' | '\u{200F}' | '\u{2028}' | '\u{2029}')
        }),
        D::BareDot => has("."),
        D::LeadingZero => text.as_bytes().windows(2).any(|pair| matches!(pair, [b'0', b'0'..=b'9'])),
        D::BareQuoteChar => has("'''"),
        _ => false,
    }
}

/// A corpus value case that names a departure must hold a text RON 0.10.1 reads as its type, or it names no departure
/// (`expect`'s rule, held by `diff/tests/differential.rs` `every_departure_case_is_one_ron_reads` on the corpus): what
/// is wrong with the case, or `None`.
pub fn departure_case_problem(ty: &str, text: &str) -> Option<String> {
    match zoo::decode_as(&Ron, ty, text) {
        None => Some(format!("the zoo has no type {ty}")),
        Some(Err(e)) => Some(format!("RON refuses the text ({e})")),
        Some(Ok(_)) => None,
    }
}

/// The end-finder held to RON 0.10.1: `ends_disagree` compares only where the
/// lexer reads a text, and the lexer refuses every raw string, byte string and odd space, so RON is the oracle there.
/// `None` when the check holds; what differs otherwise.
pub fn ron_ends_disagree(text: &str) -> Option<String> {
    ron_ends_check(text, scofflaw::part_end_for_tests).differs
}

/// `ron_ends_disagree` with `part_end` given, so a test can prove the check fires on an end that drifts, and telling
/// whether RON read the text, so a floor can count the texts compared.
///
/// How RON states a part's end: where RON reads `text` as a list of values `[v1, .., vn]` (its first character after
/// RON's whitespace and comments a `[`), the list's inside is walked by `part_end`, as the file scan walks a list of
/// parts. From just past the `[`, and from just past each `,`, `part_end` gives where a part ends; RON's whitespace and
/// comments after it (`ron_trivia`) must lead to a `,` or the `]`; and RON must read the part's text alone as the next
/// of `v1, .., vn`. Where `part_end` finds no token, only RON's whitespace and comments may stand before the `]` (a
/// trailing comma, or an empty list). The walk must take exactly `n` parts. So a part cut short or run long is seen by
/// its value, by what follows it, or by the count, whatever it holds.
pub fn ron_ends_check(text: &str, part_end: impl Fn(&str, usize) -> Option<usize>) -> Checked {
    let ron = ron::Options::default().with_recursion_limit(RON_LIMIT);
    let Ok(values) = ron.from_str::<Vec<ron::Value>>(text) else {
        return Checked::default();
    };
    let open = ron_trivia(text, 0);
    if text.as_bytes().get(open) != Some(&b'[') {
        // An extension before the list (`#![enable(..)]`): RON reads it, the walk does not.
        return Checked::default();
    }
    let differs = ron_walk(text, open + 1, &values, &part_end, &ron);
    Checked { compared: true, differs }
}

/// The walk `ron_ends_check` states, from the first byte after the list's `[`.
fn ron_walk(
    text: &str,
    mut from: usize,
    values: &[ron::Value],
    part_end: &impl Fn(&str, usize) -> Option<usize>,
    ron: &ron::Options,
) -> Option<String> {
    let mut taken = 0;
    loop {
        let Some(end) = part_end(text, from) else {
            let at = ron_trivia(text, from);
            if text.as_bytes().get(at) == Some(&b']') && taken == values.len() {
                return None;
            }
            return Some(format!(
                "in {text:?}, part_end finds no part from {from}, where RON reads {} values and the walk took {taken}",
                values.len()
            ));
        };
        let Some(part) = text.get(from..end) else {
            return Some(format!("in {text:?}, part_end from {from} gives {end}, no character boundary"));
        };
        let read = ron.from_str::<ron::Value>(part);
        match values.get(taken) {
            Some(want) if matches!(&read, Ok(value) if value == want) => {}
            want => {
                return Some(format!(
                    "in {text:?}, part {taken} is {part:?} (from {from} to {end}), which RON reads as {read:?}; \
                     RON's value {taken} of the list is {want:?}"
                ));
            }
        }
        taken += 1;
        let at = ron_trivia(text, end);
        match text.as_bytes().get(at) {
            Some(b',') => from = at + 1,
            Some(b']') if taken == values.len() => return None,
            next => {
                return Some(format!(
                    "in {text:?}, part {taken} ends at {end} and {:?} follows, where RON reads {} values",
                    next.map(|&b| char::from(b)),
                    values.len()
                ));
            }
        }
    }
}

/// A part's name held to RON 0.10.1: `names_disagree` compares only where the lexer
/// reads a text's first token, and the lexer refuses every raw identifier, so RON is the oracle there. `None` when the
/// check holds; what differs otherwise.
pub fn ron_names_disagree(text: &str) -> Option<String> {
    ron_names_check(text, scofflaw::name_of_for_tests).differs
}

/// `ron_names_disagree` with `name_of` given, so a test can prove the check fires on a name that drifts, and telling
/// whether RON read the text, so a floor can count the texts compared.
///
/// How RON states a part's name: where RON reads `text` whole as an enum's newtype variant `Name(v)` (`RonName`, by
/// `deserialize_enum`, the variant's name read by RON's `deserialize_identifier`, which gives a raw identifier `r#Name`
/// as `Name`), the name is that variant's. `name_of` on the text from its part's start, past space, tab, CR, LF and
/// comments but at an odd space (a part's text starts at its first token or at an odd space before it), must give it.
/// Elsewhere, and on a text that starts with an extension, `name_of` from there must not panic.
pub fn ron_names_check(text: &str, name_of: impl Fn(&str) -> Option<&str>) -> Checked {
    let start = trivia_by(text, 0, plain_space);
    let part = text.get(start..).unwrap_or_default();
    let got = name_of(part);
    if part.starts_with('#') {
        // An extension before the value (`#![enable(..)]`): RON reads it, a part never starts with one.
        return Checked::default();
    }
    let ron = ron::Options::default().with_recursion_limit(RON_LIMIT);
    let Ok(RonName(want)) = ron.from_str::<RonName>(text) else {
        return Checked::default();
    };
    let differs = (got != Some(want.as_str()))
        .then(|| format!("RON reads {part:?} as the variant {want:?}, name_of names it {got:?}"));
    Checked { compared: true, differs }
}

/// The name RON 0.10.1 reads for an enum's newtype variant `Name(v)`, whatever `v` holds.
struct RonName(String);

impl<'de> serde::Deserialize<'de> for RonName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Named;
        impl<'de> Visitor<'de> for Named {
            type Value = RonName;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an enum's newtype variant")
            }
            fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<RonName, A::Error> {
                let (Ident(name), variant) = data.variant::<Ident>()?;
                variant.newtype_variant::<IgnoredAny>()?;
                Ok(RonName(name))
            }
        }
        deserializer.deserialize_enum("", &[], Named)
    }
}

/// A variant's name, read by `deserialize_identifier` as serde's derived enums read one.
struct Ident(String);

impl<'de> serde::Deserialize<'de> for Ident {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Word;
        impl Visitor<'_> for Word {
            type Value = Ident;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an identifier")
            }
            fn visit_str<E: serde::de::Error>(self, name: &str) -> Result<Ident, E> {
                Ok(Ident(name.to_string()))
            }
        }
        deserializer.deserialize_identifier(Word)
    }
}

/// Past RON 0.10.1's whitespace and comments from `pos` (`parse.rs` 32-45 `is_whitespace_char`, and `skip_comment`
/// 1309-1350: a line comment to its line feed, a block comment nested): the oracle's side of the walk, stated apart
/// from the end-finder's, so a wrong step here reads red on a text RON reads rather than hiding a drift.
fn ron_trivia(text: &str, pos: usize) -> usize {
    trivia_by(text, pos, ron_space)
}

/// Past the characters `space` holds and comments from `pos`, as `ron_trivia` walks them.
fn trivia_by(text: &str, mut pos: usize, space: fn(char) -> bool) -> usize {
    loop {
        let rest = text.get(pos..).unwrap_or_default();
        if let Some(c) = rest.chars().next().filter(|&c| space(c)) {
            pos += c.len_utf8();
        } else if rest.starts_with("//") {
            pos += rest.find('\n').unwrap_or(rest.len());
        } else if rest.starts_with("/*") {
            let mut level = 0usize;
            let mut at = 0;
            while let Some(here) = rest.get(at..).filter(|r| !r.is_empty()) {
                if here.starts_with("/*") {
                    level += 1;
                    at += 2;
                } else if here.starts_with("*/") {
                    level -= 1;
                    at += 2;
                    if level == 0 {
                        break;
                    }
                } else {
                    at += here.chars().next().map_or(1, char::len_utf8);
                }
            }
            pos += at;
        } else {
            return pos;
        }
    }
}

/// RON 0.10.1's whitespace (`parse.rs` 32-45): space, tab, line feed, carriage return and the seven odd spaces, read
/// from `ODD_SPACES`.
pub fn ron_space(c: char) -> bool {
    plain_space(c) || ODD_SPACES.contains(&u32::from(c))
}

/// The four plain spaces RON and the subset both read, as the lexer states them (`lex::plain_space`, read through the
/// `testing` hook): no copy of them here, so a fifth plain space in the lexer reaches this reader.
pub use scofflaw::plain_space_for_tests as plain_space;
