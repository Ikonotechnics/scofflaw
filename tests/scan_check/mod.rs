//! The scan's checks, each written once and shared by the library's tests
//! (`tests/ends.rs`, `tests/names.rs`, `tests/fast.rs`) and the differential crate (`diff/`, its seeded tests and the
//! fuzz target).

#![allow(dead_code, reason = "each test binary that includes the module calls one of its checks")]

/// The end-finder held to the lexer: where `text` reads as a `Raw`, `part_end` from the capture's start must end just
/// past the capture; on any other text, `part_end` from offset 0 and from the first byte that is not space, tab, CR or
/// LF must not panic and must give a character boundary of `text` or `None`. `None` when it holds; what differs
/// otherwise.
pub fn ends_disagree(text: &str) -> Option<String> {
    ends_check(text, scofflaw::part_end_for_tests).differs
}

/// What an ends or names check made of one text: whether it reached the comparison with its oracle, and what differs.
#[derive(Debug, Default)]
pub struct Checked {
    /// The oracle read the text, so the check compared: the ends check's ends with the lexer's, or the names
    /// check's name with the lexer's first token.
    pub compared: bool,
    /// What differs; `None` when the check holds.
    pub differs: Option<String>,
}

/// `ends_disagree` with `part_end` given, so a test can prove the check fires on an end that drifts from the lexer's,
/// and telling whether the text reached the comparing arm, so a floor can count those.
pub fn ends_check(text: &str, part_end: impl Fn(&str, usize) -> Option<usize>) -> Checked {
    if let Ok(raw) = scofflaw::from_str::<scofflaw::Raw>(text) {
        let Some(start) = raw.start().and_then(|s| usize::try_from(s).ok()) else {
            let differs = Some(format!("the capture {:?} of {text:?} has no start", raw.text()));
            return Checked { compared: true, differs };
        };
        let want = start + raw.text().len();
        let got = part_end(text, start);
        let differs = (got != Some(want))
            .then(|| format!("the lexer ends {text:?} at {want} (from {start}), part_end at {got:?}"));
        return Checked { compared: true, differs };
    }
    let first = text.bytes().position(|b| !matches!(b, b' ' | b'\t' | b'\r' | b'\n')).unwrap_or(text.len());
    let differs = [0, first].into_iter().find_map(|from| match part_end(text, from) {
        Some(end) if !text.is_char_boundary(end) => {
            Some(format!("part_end of {text:?} from {from} gives {end}, no character boundary"))
        }
        _ => None,
    });
    Checked { compared: false, differs }
}

/// A part's name held to the lexer: where the lexer reads `text`'s first token, `name_of` on the text from
/// that token's start gives the token's word when it is an identifier and no name otherwise. On a text whose first
/// token the lexer refuses, or that holds trivia alone, `name_of` must not panic, from offset 0 or from the first byte
/// that is not space, tab, CR or LF. `None` when it holds; what differs otherwise.
pub fn names_disagree(text: &str) -> Option<String> {
    names_disagree_by(text, scofflaw::name_of_for_tests)
}

/// `names_disagree` with `name_of` given, so a test can prove the check fires on a name that drifts from the lexer's.
pub fn names_disagree_by(text: &str, name_of: impl Fn(&str) -> Option<&str>) -> Option<String> {
    names_check(text, name_of).differs
}

/// `names_disagree_by`, telling whether the lexer read the text's first token, so the name was compared, and so a floor
/// can count those.
pub fn names_check(text: &str, name_of: impl Fn(&str) -> Option<&str>) -> Checked {
    let first = text.bytes().position(|b| !matches!(b, b' ' | b'\t' | b'\r' | b'\n')).unwrap_or(text.len());
    let Ok(Some((at, word))) = scofflaw::first_token_for_tests(text) else {
        for from in [0, first] {
            if let Some(rest) = text.get(from..) {
                let _ = name_of(rest);
            }
        }
        return Checked::default();
    };
    let Some(rest) = text.get(at..) else {
        let differs =
            Some(format!("the lexer's first token of {text:?} starts at {at}, no character boundary"));
        return Checked { compared: true, differs };
    };
    let got = name_of(rest);
    let differs = (got != word.as_deref())
        .then(|| format!("the lexer reads {rest:?}'s first token as the name {word:?}, name_of as {got:?}"));
    Checked { compared: true, differs }
}

/// The caps `paths_disagree` reads each file at: none taken, one, two, and more than any file here holds.
pub const CAPS: [usize; 4] = [0, 1, 2, 10_000];

/// The byte scanner held to the derived read: at each cap in `CAPS`, where the scanner
/// takes `text` its result, as values (every entry's fields, every part's text, line and column, `OverCap`, or the
/// file's error), equals the derived read's. Where it hands the file over nothing is compared. `None` when it holds; what
/// differs otherwise.
pub fn paths_disagree(text: &str) -> Option<String> {
    paths_disagree_by(text, scofflaw::scan_paths_for_tests)
}

/// `paths_disagree` with the two reads given, so a test can prove the check fires on a scanner that drifts.
pub fn paths_disagree_by(
    text: &str,
    paths: impl Fn(&str, usize) -> (Option<scofflaw::ScanRead>, scofflaw::ScanRead),
) -> Option<String> {
    CAPS.into_iter().find_map(|cap| match paths(text, cap) {
        (Some(fast), derived) if fast != derived => Some(format!(
            "at cap {cap}, the byte scanner reads {text:?} as {fast:?}, the derived read as {derived:?}"
        )),
        _ => None,
    })
}

/// Whether the byte scanner takes `text` at `cap`, rather than handing it over.
pub fn taken(text: &str, cap: usize) -> bool {
    scofflaw::scan_paths_for_tests(text, cap).0.is_some()
}
