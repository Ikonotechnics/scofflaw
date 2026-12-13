//! The skip held to the read, one statement shared by the library's `tests/skip.rs` and the differential
//! crate (`diff/`, its seeded test and the fuzz target), so the check itself is written once.

/// scofflaw's skip against scofflaw's own read: `text` captured as a `Raw`, whose end the skip finds, and read as serde's
/// `IgnoredAny`, which drives the decoder's `deserialize_any`. Both must refuse by the same error, or both accept with
/// the capture holding the whole value (`whole_capture`). `None` when they agree; what differs otherwise.
pub fn skip_disagrees(text: &str) -> Option<String> {
    skip_disagrees_by(text, scofflaw::from_str::<scofflaw::Raw>)
}

/// `skip_disagrees` with the skip given, so a test can prove the check fires where a skip answers otherwise than the
/// read: another error, a capture where the read refuses, or a refusal where it reads.
pub fn skip_disagrees_by(
    text: &str,
    skip: impl Fn(&str) -> Result<scofflaw::Raw, scofflaw::Error>,
) -> Option<String> {
    let read = scofflaw::from_str::<serde::de::IgnoredAny>(text).map(drop);
    match (read, skip(text)) {
        (Err(a), Err(b)) if a == b => None,
        (Ok(()), Ok(raw)) => whole_capture(text, raw.start(), raw.text()),
        (read, skip) => Some(format!("the read gives {read:?}, the skip {skip:?}")),
    }
}

/// Whether `capture`, said to start at byte `start` of `text`, is the whole value there: that slice of the text, holding
/// a token, with nothing but whitespace and comments before or after it. `None` when it is; why not otherwise.
pub fn whole_capture(text: &str, start: Option<u32>, capture: &str) -> Option<String> {
    let blank = |s: &str| scofflaw::lex_for_tests(s).is_ok_and(|tokens| tokens.is_empty());
    let from = start.and_then(|s| usize::try_from(s).ok());
    let parts = from.and_then(|from| {
        let to = from.checked_add(capture.len())?;
        Some((text.get(..from)?, text.get(from..to)?, text.get(to..)?))
    });
    match parts {
        Some((before, held, after)) if held == capture && !blank(held) && blank(before) && blank(after) => {
            None
        }
        _ => Some(format!("the capture {capture:?} at {start:?} is not the whole value of {text:?}")),
    }
}
