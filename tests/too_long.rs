//! A text past `u32::MAX` bytes is refused up front as `ErrorKind::TooLong`, on every public entry that
//! counts spans in a text, the entries `de::too_long` names: `from_str`, `from_part`, the `Raw` read (`Raw::decode`
//! itself cannot be handed such a text, see its test), the file reads `read`, `read_owned`, `origins_of`, `origins_all`
//! and `reread`, and the testing feature's `lex_for_tests`, `first_token_for_tests`, `spans_for_tests` and
//! `scan_paths_for_tests`. Each test holds a real text of `u32::MAX + 1` bytes, NULs past a short head: a zeroed `Vec`
//! is allocated lazily and its untouched pages are never written, so the text costs a few MB resident, not 4 GiB. A NUL
//! is valid UTF-8 and no reader takes it as a token, so a reader that skipped the check would refuse at byte 0 by
//! another kind; a head of one entry and a line comment holding the NULs is a file that reads, so a file read that
//! skipped the check would keep its entry. The limit's edge (exactly `u32::MAX` bytes read) is the `de` module's unit
//! test: a text that passes the check is read, and a read that copies it writes 4 GiB.

// The helpers beside the tests use these as the tests do: `clippy.toml` lets a `#[test]` fn alone.
#![allow(clippy::expect_used, clippy::indexing_slicing)]

mod common;

use common::WHOLE_FILE;

use scofflaw::{
    ErrorKind, Fault, Limits, Parts, Raw, ScanRead, Value, first_token_for_tests, from_part, from_str,
    lex_for_tests, origins_all, origins_of, read, read_owned, reread, scan_paths_for_tests, spans_for_tests,
};

/// One byte past the most scofflaw reads, every byte a NUL, built without writing a byte of it.
fn past_the_limit() -> String {
    past_the_limit_after("")
}

/// One byte past the most scofflaw reads: `head`, then NULs, built writing only the head's page.
fn past_the_limit_after(head: &str) -> String {
    let len = usize::try_from(u32::MAX).expect("a 64-bit usize") + 1;
    let mut bytes = vec![0u8; len];
    bytes[..head.len()].copy_from_slice(head.as_bytes());
    String::from_utf8(bytes).expect("NUL bytes are UTF-8")
}

/// A file past the limit that reads, were its size not weighed: the entry `long`, then a line comment of NULs.
fn long_file_that_reads() -> String {
    past_the_limit_after(r#"[(id: "long")]//"#)
}

/// A schema whose file size limit lets the long file through, so its refusal is `TooLong`, not `Limits::file_bytes`.
fn roomy() -> Parts {
    let mut limits = Limits::default();
    limits.file_bytes = usize::MAX;
    let mut parts = Parts::default();
    parts.set_limits(limits);
    parts
}

/// A small file the read refuses when it scans it.
const SCANNED: (&str, &str) = ("a.scaffold", "x");
const LONG: &str = "long.scaffold";
/// A small file that reads, its entry the control: the read that refuses the long file keeps this one.
const SHORT: (&str, &str) = ("short.scaffold", r#"[(id: "short")]"#);

/// The faults of a read of `SCANNED` then the long file: the long file's `TooLong`, as the file read reports a refused
/// file, comes first, since its size is refused before anything scans a file, and `SCANNED`'s scan fault after it.
fn assert_refused_first(faults: &[Fault]) {
    assert_eq!(faults.len(), 2, "{faults:?}");
    let long = &faults[0];
    assert_eq!(long.file, LONG, "{faults:?}");
    assert_eq!(long.id, WHOLE_FILE, "{faults:?}");
    assert_eq!(long.what, format!("line 1, column 1: {}", ErrorKind::TooLong), "{faults:?}");
    assert_eq!(faults[1].file, SCANNED.0, "{faults:?}");
}

#[test]
fn from_str_refuses_a_text_past_u32_max_bytes_as_too_long() {
    let text = past_the_limit();
    let error = from_str::<Value>(&text).expect_err("past the limit");
    assert_eq!(error.kind, ErrorKind::TooLong, "{error}");
}

#[test]
fn from_part_refuses_a_text_past_u32_max_bytes_as_too_long() {
    let text = past_the_limit();
    let error = from_part::<Value>(&text).expect_err("past the limit");
    assert_eq!(error.kind, ErrorKind::TooLong, "{error}");
}

/// No public way gives a `Raw` whose text is past the limit: a `Raw` is only ever captured by scofflaw's own reader,
/// from a text that reader took, so its text is a run of one already checked. What can be pinned is that the read
/// that would capture one refuses the long text as `TooLong`; `Raw::decode` reaches the same check (`read_seed`) as
/// `from_str` and `from_part`.
#[test]
fn a_raw_cannot_be_read_from_a_text_past_u32_max_bytes() {
    let text = past_the_limit();
    let error = from_str::<Raw>(&text).expect_err("past the limit");
    assert_eq!(error.kind, ErrorKind::TooLong, "{error}");
}

#[test]
fn read_refuses_a_file_past_u32_max_bytes_as_too_long_before_any_scan() {
    let text = past_the_limit();
    let faults = read(&roomy(), &[SCANNED, (LONG, &text)], |flats| {
        assert!(flats.entries.is_empty(), "{:?}", flats.entries);
        flats.faults
    });
    assert_refused_first(&faults);
}

#[test]
fn read_owned_refuses_a_file_past_u32_max_bytes_as_too_long_before_any_scan() {
    let text = past_the_limit();
    let read = read_owned(&roomy(), &[SCANNED, (LONG, &text)]);
    assert!(read.entries.is_empty(), "{:?}", read.entries);
    assert_refused_first(&read.faults);
}

/// `origins_of` gives no faults, so its pin is the entry: the long file's `long` has no origins, as its file is refused
/// as `TooLong` by the read `read_owned` shares (`read_with`), while the short file's `short` has them.
#[test]
fn origins_of_refuses_a_file_past_u32_max_bytes_as_too_long() {
    let text = long_file_that_reads();
    let files = [SHORT, (LONG, text.as_str())];
    assert_eq!(origins_of(&roomy(), &files, "long"), None);
    assert!(origins_of(&roomy(), &files, "short").is_some(), "the control: a kept entry has origins");
}

#[test]
fn origins_all_refuses_a_file_past_u32_max_bytes_as_too_long() {
    let text = long_file_that_reads();
    let all = origins_all(&roomy(), &[SHORT, (LONG, &text)]);
    let ids: Vec<&str> = all.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["short"], "the long file's entry is not read, the short file's is");
}

/// The re-read refuses the long file before any scan, as `read_owned` does: its `TooLong` before `SCANNED`'s fault.
#[test]
fn reread_refuses_a_file_past_u32_max_bytes_as_too_long() {
    let text = long_file_that_reads();
    let previous = read_owned(&roomy(), &[SHORT]);
    let (read, changes) = reread(&previous, &roomy(), &[SCANNED, SHORT, (LONG, &text)]);
    assert_refused_first(&read.faults);
    let ids: Vec<&str> = read.entries.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["short"], "the control: the short file is read");
    assert!(changes.added.is_empty() && changes.removed.is_empty(), "{changes:?}");
}

/// The paths' hook weighs the text first, as the file read does, so neither path scans it: `TooLong` on both, never
/// the span counter's panic.
#[test]
fn scan_paths_for_tests_refuses_a_text_past_u32_max_bytes_as_too_long() {
    let text = long_file_that_reads();
    let (fast, derived) = scan_paths_for_tests(&text, 10_000);
    for read in [fast.expect("the byte scanner answers"), derived] {
        let ScanRead::Refused(error) = read else { panic!("refused: {read:?}") };
        assert_eq!(error.kind, ErrorKind::TooLong, "{error}");
    }
}

/// The lexer's hooks weigh the text first: `TooLong` from the two that give an error, `None` from `spans_for_tests`.
#[test]
fn the_lexers_hooks_refuse_a_text_past_u32_max_bytes() {
    let text = past_the_limit_after("a");
    assert_eq!(lex_for_tests(&text).expect_err("past the limit").kind, ErrorKind::TooLong);
    assert_eq!(first_token_for_tests(&text).expect_err("past the limit").kind, ErrorKind::TooLong);
    assert_eq!(spans_for_tests(&text, &[0]), None);
    assert!(spans_for_tests("a", &[0]).is_some(), "the control: a short text's spans are counted");
}
