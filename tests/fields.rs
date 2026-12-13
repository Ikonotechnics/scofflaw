//! The field scanner, moved from a game's kernel with the reader: these are the kernel's own scanner tests
//! (`crates/kernel/tests/fields.rs` there, which keeps its copies), with the same assertions.

mod common;

use common::{BYTE_AND_RAW_FORMS, file_cases, scaffolds_of, short_of, text_of, two_entries, value_cases};
use scofflaw::check_overwrite_for_tests as check_overwrite;
use scofflaw::fields::{
    FieldError, named_fields, outer_fields, read_int, read_text, write_field, write_int, write_value,
};
use scofflaw::{
    Departure, ErrorKind, ScanRead, from_part, name_of_for_tests, odd_space_for_tests, part_end_for_tests,
    scan_paths_for_tests,
};
use serde::Deserialize;

#[test]
fn a_named_field_reads_and_writes_at_the_top_level_only() {
    let text = r#"(left:7,kind:"left: 9",inner:(left:50))"#;
    assert_eq!(read_int(text, "left"), Ok(7));
    let written = write_int(text, "left", -12).expect("written");
    assert_eq!(written, r#"(left:-12,kind:"left: 9",inner:(left:50))"#);
}

#[test]
fn a_top_level_field_after_a_nested_one_of_the_same_name_is_the_one_read() {
    let text = r#"(inner:(left:50),kind:"x",left:7)"#;
    assert_eq!(read_int(text, "left"), Ok(7));
    assert_eq!(write_int(text, "left", 8).as_deref(), Ok(r#"(inner:(left:50),kind:"x",left:8)"#));
}

#[test]
fn a_tuple_field_is_read_by_index() {
    let text = r#"(4,"a,b",[1,2],'x')"#;
    assert_eq!(read_int(text, "0"), Ok(4));
    assert_eq!(write_int(text, "0", 40).as_deref(), Ok(r#"(40,"a,b",[1,2],'x')"#));
    assert!(read_int(text, "1").is_err(), "a string is no integer");
    assert!(read_int(text, "4").is_err(), "there is no fifth");
}

#[test]
fn strings_raw_strings_chars_comments_and_brackets_do_not_move_the_count() {
    // A comma, a bracket and an escaped quote inside a string, and a comma and a quote in chars.
    let text = r#"("a\",(b",',','"',[3,(4)],{"k":5},9)"#;
    assert_eq!(read_int(text, "5"), Ok(9));
    let raw = r##"(r#"a",b"#,6)"##;
    assert_eq!(read_int(raw, "1"), Ok(6), "a raw string's comma is no separator");
    let commented = "(/* left: 1, */ left: 2, // left: 3,\n kind: 4)";
    assert_eq!(read_int(commented, "left"), Ok(2), "a commented field is passed over");
    assert_eq!(read_int(commented, "kind"), Ok(4));
}

#[test]
fn a_named_part_with_its_name_written_is_read_too() {
    assert_eq!(read_int("Fuel(left: 3, kind: \"\")", "left"), Ok(3));
    assert_eq!(read_int("Dent(4)", "0"), Ok(4));
}

#[test]
fn a_float_a_missing_field_and_a_unit_are_refused() {
    assert!(read_int("(left:1.5)", "left").is_err());
    assert!(read_int("(left:1e3)", "left").is_err());
    assert!(read_int("(right:1)", "left").is_err());
    assert!(read_int("Terrain", "left").is_err());
    assert!(write_int("(right:1)", "left", 2).is_err());
}

/// The byte and raw string forms RON 0.10 reads (`common::BYTE_AND_RAW_FORMS`), each holding a comma and a paren, then
/// a field after it: the field is found only if the string ended where RON ends it.
#[test]
fn named_fields_reads_every_byte_and_raw_string_form_ron_accepts() {
    // The control, that RON itself reads each form (so each is one a part can hold), is
    // `diff/tests/moved.rs`'s `ron_reads_every_byte_and_raw_string_form_a_part_may_hold`, over the same list.
    for form in BYTE_AND_RAW_FORMS {
        let text = format!("Name(a: {form}, c: 1)");
        assert_eq!(named_fields(&text), Ok(vec![("a", form), ("c", "1")]), "{text}");
        assert_eq!(read_int(&text, "c"), Ok(1), "{text}");
    }
}

#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Melee {
    bonus: i64,
    sides: i64,
}

/// Block comments nest as RON's and the lexer's do: in
/// `Melee(sides: 6 /* /* */ , bonus: 9 */)` the comment holds `bonus`, so the part has one field, as it has with a
/// plain comment there, and an overwrite of `bonus` (`write_field`, as `flatten`'s `patch` writes it) appends one
/// outside the comment, which closes, and the part decodes with it. Read unnested, the comment closed at the first
/// `*/`, `bonus` read as `9 */`, and the overwrite wrote a comment that never closes.
#[test]
fn a_block_comment_nests_as_rons_does() {
    let text = "Melee(sides: 6 /* /* */ , bonus: 9 */)";
    // A value runs to the end of its last token, so the comment after `6` is no part of it.
    assert_eq!(named_fields(text), Ok(vec![("sides", "6")]));
    let plain = "Melee(sides: 6 /* , bonus: 9 */)";
    assert_eq!(named_fields(plain), Ok(vec![("sides", "6")]), "the control");
    assert_eq!(write_value(text, "bonus", "2"), Err(FieldError::NoSuchField { field: "bonus".to_string() }));
    assert_eq!(
        write_value(plain, "bonus", "2"),
        Err(FieldError::NoSuchField { field: "bonus".to_string() }),
        "the control"
    );
    let written = write_field(text, "bonus", "2").expect("written");
    assert_eq!(written, "Melee(sides: 6, bonus: 2 /* /* */ , bonus: 9 */)");
    assert_eq!(from_part::<Melee>(&written), Ok(Melee { bonus: 2, sides: 6 }));
    // `/*/` opens one comment and holds a `/`, as the lexer reads it: the `*/` after it closes it.
    let slash = "Melee(sides: 6 /*/ , bonus: 9 */, bonus: 1)";
    assert_eq!(named_fields(slash), Ok(vec![("sides", "6"), ("bonus", "1")]));
    assert_eq!(from_part::<Melee>(slash), Ok(Melee { bonus: 1, sides: 6 }));
}

/// `'''` is the char `'` as RON 0.10.1 reads it (the subset's `BareQuoteChar`): the field scanner steps over it, so
/// an overwrite of a field after it keeps it byte for byte and its departure is refused at the part's decode.
/// Read as `''` and a quote, it was "a string that does not close".
#[test]
fn a_bare_quote_char_is_stepped_over_as_ron_reads_it() {
    let text = "P(a: ''', b: 1)";
    assert_eq!(named_fields(text), Ok(vec![("a", "'''"), ("b", "1")]));
    assert_eq!(write_value(text, "b", "2").as_deref(), Ok("P(a: ''', b: 2)"));
    assert_eq!(write_field(text, "b", "2").as_deref(), Ok("P(a: ''', b: 2)"));
    let refused = from_part::<serde::de::IgnoredAny>(text).expect_err("a departure");
    assert_eq!(refused.kind, ErrorKind::Refused(Departure::BareQuoteChar));
}

/// A block comment that never closes runs to the text's end (`Scan`'s trivia, as `ends::skip` leaves it), with or
/// without a nested `/*` that closes inside it: nothing after its `/*` is a field. Stopped short at its `/*`, the
/// `, bonus: 9` after it would read as a field, and `sides` would end at the comment.
#[test]
fn a_block_comment_that_never_closes_runs_to_the_texts_end() {
    for text in ["Melee(sides: 6 /* , bonus: 9)", "Melee(sides: 6 /* /* */ , bonus: 9)"] {
        assert_eq!(named_fields(text), Err(FieldError::NotClosed), "{text}");
        // `sides`'s value runs from its `6` to the text's end, so the text does not close, and a write of it is `Err`
        // as `named_fields` is, never the text cut at the value. The walk reads the
        // whole text before any entry answers, so a write of `bonus`, which the text lacks, is that `Err`
        // too, not "the part has no field bonus".
        let open = Err(FieldError::NotClosed);
        assert_eq!(write_value(text, "bonus", "2"), open, "{text}");
        assert_eq!(write_value(text, "sides", "7"), open, "{text}");
        assert_eq!(write_int(text, "sides", 7), open, "{text}");
        assert_eq!(write_field(text, "sides", "7"), open, "{text}");
        assert_eq!(write_field(text, "bonus", "2"), open, "{text}");
    }
}

/// A text that does not close after the field written is `Err` for every write, as for `named_fields`; the same text
/// closed is written (the control).
#[test]
fn a_write_of_a_text_that_does_not_close_is_refused() {
    let open: Result<String, FieldError> = Err(FieldError::NotClosed);
    for text in ["Melee(sides: 6", "Melee(sides: 6,", "Melee(sides: 6, bonus: 1", "Melee(sides: 6, bonus: 1]"]
    {
        assert_eq!(named_fields(text).err(), open.clone().err(), "{text}");
        assert_eq!(write_value(text, "sides", "7"), open, "{text}");
        assert_eq!(write_int(text, "sides", 7), open, "{text}");
        assert_eq!(write_field(text, "sides", "7"), open, "{text}");
    }
    for (text, written) in
        [("Melee(sides: 6)", "Melee(sides: 7)"), ("Melee(sides: 6, bonus: 1,)", "Melee(sides: 7, bonus: 1,)")]
    {
        assert_eq!(write_value(text, "sides", "7").as_deref(), Ok(written), "{text}");
        assert_eq!(write_int(text, "sides", 7).as_deref(), Ok(written), "{text}");
        assert_eq!(write_field(text, "sides", "7").as_deref(), Ok(written), "{text}");
    }
}

/// A read of a text that does not close is `Err` with the writes' message,
/// never the value cut out of it. The same text closed is read (the control).
#[test]
fn reading_an_unclosed_text_is_refused() {
    let open = FieldError::NotClosed;
    assert_eq!(read_int("Melee(sides: 6", "sides"), Err(open.clone()));
    assert_eq!(read_text("Melee(sides: 6", "sides"), Err(open));
    assert_eq!(read_int("Melee(sides: 6)", "sides"), Ok(6));
    assert_eq!(read_text("Melee(sides: 6)", "sides"), Ok("6"));
}

/// Every entry of the field scanner on the same text that does not close is `Err`
/// with one message, the reads as the writes, `named_fields` and `outer_fields`. Each row is a text and the field
/// asked.
#[test]
fn every_entry_refuses_an_unclosed_text_alike() {
    let open = FieldError::NotClosed;
    let rows = [
        ("Melee(sides: 6", "sides"),
        ("Melee(sides: 6,", "sides"),
        ("Melee(sides: 6, bonus: 1", "sides"),
        ("Melee(sides: 6, bonus: 1", "bonus"),
        ("Melee(sides: 6, bonus: 1]", "sides"),
        ("Melee(sides: 6 /* , bonus: 9)", "sides"),
        ("Melee(sides: 6 /* /* */ , bonus: 9)", "sides"),
    ];
    for (text, field) in rows {
        let errs = [
            ("read_int", read_int(text, field).err()),
            ("read_text", read_text(text, field).err()),
            ("write_int", write_int(text, field, 7).err()),
            ("write_value", write_value(text, field, "7").err()),
            ("write_field", write_field(text, field, "7").err()),
            ("named_fields", named_fields(text).err()),
            ("outer_fields", outer_fields(text).err()),
        ];
        for (entry, err) in errs {
            assert_eq!(err.as_ref(), Some(&open), "{entry} on {text:?}");
        }
    }
}

/// An odd space is RON's whitespace, and an identifier, raw or not, ASCII
/// or not, is read by the lexer's rules, so `named_fields` and `write_field` read the fields `name_of` and the decode
/// see, and the departure among them is the part's decode's to refuse. Each row: the text, its name, its fields, a
/// field written and the text after, and the decode's refusal. `r#a.b` is the raw name `a.b`, as RON 0.10.1 reads it
/// (`parse.rs` 923: after `r#`, a run of `is_ident_raw_char`, which holds `.`, `+` and `-`).
#[test]
fn the_fields_of_a_part_are_read_where_ron_reads_them() {
    type Row = (
        &'static str,
        &'static str,
        &'static [(&'static str, &'static str)],
        &'static str,
        &'static str,
        Departure,
    );
    let rows: [Row; 9] = [
        (
            "r#Cafe\u{301}(sides: 6)",
            "Cafe\u{301}",
            &[("sides", "6")],
            "sides",
            "r#Cafe\u{301}(sides: 2)",
            Departure::RawIdent,
        ),
        (
            "Cafe\u{301}(sides: 6)",
            "Cafe\u{301}",
            &[("sides", "6")],
            "sides",
            "Cafe\u{301}(sides: 2)",
            Departure::NonAsciiIdent,
        ),
        ("r#a.b(sides: 6)", "a.b", &[("sides", "6")], "sides", "r#a.b(sides: 2)", Departure::RawIdent),
        (
            "Melee(r#si.des: 6, bonus: 1)",
            "Melee",
            &[("si.des", "6"), ("bonus", "1")],
            "si.des",
            "Melee(r#si.des: 2, bonus: 1)",
            Departure::RawIdent,
        ),
        (
            "Melee(caf\u{301}: 6, bonus: 1)",
            "Melee",
            &[("caf\u{301}", "6"), ("bonus", "1")],
            "bonus",
            "Melee(caf\u{301}: 6, bonus: 2)",
            Departure::NonAsciiIdent,
        ),
        (
            "\u{200E}Melee(sides: 6)",
            "Melee",
            &[("sides", "6")],
            "sides",
            "\u{200E}Melee(sides: 2)",
            Departure::OddSpace,
        ),
        (
            "Melee(\u{200E}sides: 6)",
            "Melee",
            &[("sides", "6")],
            "sides",
            "Melee(\u{200E}sides: 2)",
            Departure::OddSpace,
        ),
        (
            "Melee(sides\u{200F}: 6, bonus: 1)",
            "Melee",
            &[("sides", "6"), ("bonus", "1")],
            "bonus",
            "Melee(sides\u{200F}: 6, bonus: 2)",
            Departure::OddSpace,
        ),
        // An odd space after a value is no part of it: a write of the value leaves it, so the decode still sees it.
        (
            "Melee(sides: 6\u{200E}, bonus: 1)",
            "Melee",
            &[("sides", "6"), ("bonus", "1")],
            "sides",
            "Melee(sides: 2\u{200E}, bonus: 1)",
            Departure::OddSpace,
        ),
    ];
    for (text, name, fields, field, written, departure) in rows {
        assert_eq!(name_of_for_tests(text), Some(name), "{text:?}");
        assert_eq!(named_fields(text).as_deref(), Ok(fields), "{text:?}");
        assert_eq!(write_field(text, field, "2").as_deref(), Ok(written), "{text:?}");
        assert_eq!(write_value(text, field, "2").as_deref(), Ok(written), "{text:?}");
        // A field the text lacks is appended after the last value.
        let appended = format!("{}, new: 2)", text.strip_suffix(')').expect("the text closes"));
        assert_eq!(write_field(text, "new", "2"), Ok(appended), "{text:?}");
        let refused = from_part::<serde::de::IgnoredAny>(text).expect_err("a departure");
        assert_eq!(refused.kind, ErrorKind::Refused(departure), "{text:?}");
    }
}

/// A value is its text from
/// its first token to the end of its last for every entry, so a comment after it is no part of it. The reads give `6`,
/// and the writes put the new value where `6` stood and keep the comment byte for byte. In an earlier version
/// `read_int` was `Err` on both, and `read_text` and `outer_fields` kept the comment in the value, which `write_int`
/// and `write_value` overwrote.
#[test]
fn every_entry_reads_a_value_without_its_trailing_comment() {
    for (text, written) in [
        ("Melee(sides: 6 /* c */)", "Melee(sides: 7 /* c */)"),
        ("Melee(sides: 6 // c\n)", "Melee(sides: 7 // c\n)"),
    ] {
        assert_eq!(read_int(text, "sides"), Ok(6), "{text:?}");
        assert_eq!(read_text(text, "sides"), Ok("6"), "{text:?}");
        assert_eq!(outer_fields(text), Ok(vec![("sides".to_string(), "6")]), "{text:?}");
        assert_eq!(named_fields(text), Ok(vec![("sides", "6")]), "{text:?}");
        assert_eq!(write_int(text, "sides", 7).as_deref(), Ok(written), "{text:?}");
        assert_eq!(write_value(text, "sides", "7").as_deref(), Ok(written), "{text:?}");
        assert_eq!(write_field(text, "sides", "7").as_deref(), Ok(written), "{text:?}");
    }
}

/// The walk reads the whole text before
/// any entry answers, so on every truncation of the six closed texts this test holds in `closed` (each cut at every
/// byte past its `(` and short of its end), asked `sides` and asked `bonus`, the seven entries are all `Err` with one
/// message. The rows are the 184 distinct (text, field) pairs, 90 of which gave more than
/// one message in an earlier version (`Melee(sides: 6` asked `bonus`: the reads
/// "the part has no field bonus", the rest "the text does not close").
#[test]
fn every_entry_gives_one_message_for_a_truncated_text() {
    let closed = [
        "Melee(sides: 6)",
        "Melee(sides: 6, bonus: 1)",
        "Melee(sides: 6, bonus: (1, 2), tag: \"a)b\")",
        "Melee(sides: 6 /* c */, bonus: 1 // d\n)",
        "Melee( sides : [1, {2}] , bonus: 'x' )",
        "Melee(sides: 6,)",
    ];
    let mut rows: Vec<(&str, &str)> = Vec::new();
    for text in closed {
        for cut in "Melee(".len()..text.len() {
            for field in ["sides", "bonus"] {
                let row = (text.get(..cut).expect("the texts are ASCII"), field);
                if !rows.contains(&row) {
                    rows.push(row);
                }
            }
        }
    }
    assert_eq!(rows.len(), 184, "every row of the table");
    let mut wrong = Vec::new();
    for (text, field) in rows {
        let results = [
            ("read_int", read_int(text, field).map(|_| ())),
            ("read_text", read_text(text, field).map(|_| ())),
            ("write_int", write_int(text, field, 7).map(|_| ())),
            ("write_value", write_value(text, field, "7").map(|_| ())),
            ("write_field", write_field(text, field, "7").map(|_| ())),
            ("named_fields", named_fields(text).map(|_| ())),
            ("outer_fields", outer_fields(text).map(|_| ())),
        ];
        let oks: Vec<&str> = results.iter().filter(|(_, r)| r.is_ok()).map(|(entry, _)| *entry).collect();
        let mut messages: Vec<String> =
            results.iter().filter_map(|(_, r)| r.as_ref().err().map(ToString::to_string)).collect();
        messages.sort();
        messages.dedup();
        if !oks.is_empty() || messages.len() != 1 {
            wrong.push(format!("{text:?} asked {field}: Ok from {oks:?}, messages {messages:?}"));
        }
    }
    assert!(wrong.is_empty(), "{} rows not all Err with one message:\n{}", wrong.len(), wrong.join("\n"));
}

/// Fewer values compared than this, and the walk is not where the corpus is (337 at this commit; `common::short_of`).
const VALUES_FLOOR: usize = 300;

/// Whether the walk's value `at` in `text` ends where `ends` puts the end of its last token, read from its start: there
/// is a token from its start (`part_end`); cut at the value's end, the text's value ends there and not after an odd
/// space (so the end is a token's, never inside the trivia after it); and no token stands from its end to the `,` or
/// closer after it (`part_end` from there finds none). `part_end` is `ends`' first end, past the odd spaces after the
/// last token; the second, the last token's own, is these three together. An empty value has no token, and `part_end`
/// none either.
fn ends_at_its_last_token(text: &str, at: std::ops::Range<usize>) -> Result<(), String> {
    let from_start = part_end_for_tests(text, at.start);
    if at.is_empty() {
        return match from_start {
            None => Ok(()),
            Some(end) => Err(format!("the walk's value is empty, part_end puts a token's end at {end}")),
        };
    }
    let Some(part) = from_start else {
        return Err("part_end finds no token from the value's start".to_string());
    };
    let head = text.get(..at.end).ok_or("the value's end is inside a character")?;
    let cut = part_end_for_tests(head, at.start);
    if cut != Some(at.end) || head.ends_with(odd_space_for_tests) {
        return Err(format!("the value's end {} is no token's end (cut there, part_end is {cut:?})", at.end));
    }
    if let Some(after) = part_end_for_tests(text, at.end) {
        return Err(format!("a token stands after the value's end {}, to {after} (part_end {part})", at.end));
    }
    Ok(())
}

/// Every corpus part text: each value case's text, then each part and overwrite the derived read captures from each
/// file case's scaffolds.
fn corpus_part_texts() -> Vec<String> {
    let mut texts: Vec<String> = value_cases().iter().map(|path| text_of(path)).collect();
    for dir in file_cases() {
        for path in scaffolds_of(&dir) {
            if let (_, ScanRead::Entries(entries)) = scan_paths_for_tests(&text_of(&path), 10_000) {
                for entry in entries {
                    texts.extend(entry.parts.into_iter().chain(entry.overwrites).map(|part| part.text));
                }
            }
        }
    }
    texts
}

/// The walk's tokens are `ends`', so
/// the end of each value the walk yields is where `ends` puts the end of the value's last token, read from the value's
/// start (`ends_at_its_last_token`). Over every corpus part text (each value case's text, each part and overwrite the
/// derived read captures from each file case's scaffolds) and the input `Melee(a: \u{663}r"\", b:
/// 5\u{200E}, c: "x\"")`, which `ends` reads as one value: U+0663 and `r` one word, then a string. Read as U+0663 and a
/// raw string `r"\"` (`Scan::token` on `lex::name_start`, as in that version), the walk gave three fields where `ends`
/// reads one. This test holds the corpus and one more input; the rest, every value of one to five characters of an
/// alphabet and the forms of the walk-and-`ends` class, is `where_the_walk_and_ends_differ_the_part_is_refused`'s.
#[test]
fn each_walked_value_ends_where_ends_puts_its_last_token() {
    let s7 = "Melee(a: \u{663}r\"\\\", b: 5\u{200E}, c: \"x\\\"\")";
    // The witness: the check holds the last token's end and only it, never a cut token, the space, comment or odd
    // space after it, or the end after them.
    let witness = "Melee(a: 66 /* c */\u{200E} , b: 1)";
    let comment = witness.find("/*").expect("a comment");
    let odd = witness.find('\u{200E}').expect("an odd space");
    assert_eq!(ends_at_its_last_token(witness, 9..11), Ok(()), "the control");
    for end in [10, 12, comment + 7, odd + 3, odd + 4] {
        assert!(ends_at_its_last_token(witness, 9..end).is_err(), "{witness:?} to {end}");
    }
    let mut texts: Vec<String> = vec![s7.to_string()];
    texts.extend(corpus_part_texts());
    let (mut compared, mut wrong) = (0usize, Vec::new());
    for text in &texts {
        let Ok(fields) = outer_fields(text) else { continue };
        for (name, value) in fields {
            let start = value.as_ptr() as usize - text.as_ptr() as usize;
            compared += 1;
            if let Err(why) = ends_at_its_last_token(text, start..start + value.len()) {
                wrong.push(format!("{text:?}, field {name} ({value:?}): {why}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} values end elsewhere than ends puts them:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert_eq!(short_of(compared, VALUES_FLOOR, "values compared"), None);
    assert_eq!(outer_fields(s7), Ok(vec![("a".to_string(), "\u{663}r\"\\\", b: 5\u{200E}, c: \"x\\\"\"")]));
}

/// The alphabet for its enumeration of values the walk and `ends` end differently: a digit, the raw and
/// byte letters, the two quotes, the backslash, `#`, a letter, `.`, `-`, U+00A0, U+0663 and the plain space.
const CLASS_ALPHABET: [&str; 13] =
    ["1", "r", "b", "\"", "'", "\\", "#", "x", ".", "-", "\u{A0}", "\u{663}", " "];

/// The values the walk and `ends` end differently that the enumeration finds: 9,228 were counted over
/// `CLASS_ALPHABET`, one to five characters, no plain space first or last, and so does the test (the walk reads each of
/// them, `ends` finds no end of any).
const CLASS_FLOOR: usize = 9_228;

/// The texts, each a value where the walk's end and `ends`' differ:
/// an ASCII digit before a raw string, U+00A0 before one, a raw identifier whose run takes `-` before one, and a `'`
/// run that is no single char (two of them).
const CLASS_FORMS: [&str; 5] = ["1r\"\\\"", "\u{A0}r\"\\\"", "r#a-r\"\\\"", "''", "'ab'"];

/// Where the walk's end of a value and `ends`' end of
/// its last token differ (`ends_at_its_last_token`), the part is refused, by its decode (`from_part`) or, where `ends`
/// finds no end of the value (`part_end` from its start), by the read: `read_owned` faults the file. That rule, not a
/// list of forms, is what holds. Every value of one to five characters over `CLASS_ALPHABET` (none beginning or ending
/// in a plain space) and `CLASS_FORMS`, written `Melee(a: V, b: 5)`; the field `a`'s value is the one compared.
/// The controls: each of `CLASS_FORMS` differs, and the enumeration alone finds `CLASS_FLOOR` differing values
/// (`short_of`). The detector's witness is `ends_at_its_last_token`'s own, in
/// `each_walked_value_ends_where_ends_puts_its_last_token`; the decode's side is this test's own `from_part` check, and
/// the read's, the `read_owned` fault, both of which each of `CLASS_FORMS` meets as a control.
#[test]
fn where_the_walk_and_ends_differ_the_part_is_refused() {
    let mut parts = scofflaw::Parts::default();
    parts.add_unchecked("Melee");
    // How the walk and `ends` stand over one value: `Agree`, `Differ` (the walk's value ends elsewhere than `ends`'
    // last token) or `WalkRefused` (the walk finds no end, `ends` does). A differing value that is not refused goes
    // into `accepted`.
    #[derive(PartialEq, Debug)]
    enum Stand {
        Agree,
        Differ,
        WalkRefused,
    }
    let check = |value: &str, accepted: &mut Vec<String>| {
        let text = format!("Melee(a: {value}, b: 5)");
        let start = "Melee(a: ".len();
        let (stand, why) = match outer_fields(&text) {
            Ok(fields) => {
                let Some((_, walked)) = fields.iter().find(|(name, _)| name == "a") else {
                    return Stand::Agree;
                };
                match ends_at_its_last_token(&text, start..start + walked.len()) {
                    Ok(()) => return Stand::Agree,
                    Err(why) => (Stand::Differ, why),
                }
            }
            Err(walk) => match part_end_for_tests(&text, start) {
                Some(end) => {
                    (Stand::WalkRefused, format!("the walk is refused ({walk}), ends puts an end at {end}"))
                }
                None => return Stand::Agree,
            },
        };
        if from_part::<serde::de::IgnoredAny>(&text).is_err() {
            return stand;
        }
        if part_end_for_tests(&text, start).is_none() {
            let file = format!("[\n    (id: \"a\", parts: [{text}]),\n]");
            if !scofflaw::read_owned(&parts, &[("class.scaffold", &file)]).faults.is_empty() {
                return stand;
            }
        }
        accepted.push(format!("{text:?}: {why}"));
        stand
    };
    let (mut differs, mut refused, mut accepted) = (0usize, 0usize, Vec::new());
    let controls: Vec<Stand> = CLASS_FORMS.iter().map(|form| check(form, &mut accepted)).collect();
    let mut at = [0usize; 5];
    for len in 1..=5usize {
        let total = CLASS_ALPHABET.len().pow(u32::try_from(len).expect("a short length"));
        for n in 0..total {
            let mut rest = n;
            for slot in at.iter_mut().take(len) {
                *slot = rest % CLASS_ALPHABET.len();
                rest /= CLASS_ALPHABET.len();
            }
            let value: String = at.iter().take(len).map(|&i| CLASS_ALPHABET[i]).collect();
            if value.starts_with(' ') || value.ends_with(' ') {
                continue;
            }
            match check(&value, &mut accepted) {
                Stand::Agree => {}
                Stand::Differ => differs += 1,
                Stand::WalkRefused => refused += 1,
            }
        }
    }
    assert!(
        accepted.is_empty(),
        "{} differing values are accepted:\n{}",
        accepted.len(),
        accepted.join("\n")
    );
    for (form, stand) in CLASS_FORMS.iter().zip(&controls) {
        assert_ne!(*stand, Stand::Agree, "{form:?} is a value where the walk and ends differ (the control)");
    }
    assert_eq!(short_of(differs, CLASS_FLOOR, "differing values over the alphabet"), None);
    eprintln!(
        "class: {differs} values end differently, {refused} more the walk refuses where ends finds an end"
    );
}

/// An overwrite of many fields is written into its base part by one pass
/// (`fields::write_fields`, through `flatten::patch`), which keeps every byte outside the values it replaces: a
/// trailing comment, odd spaces after a value, a comment before the comma, and a field appended after a last value that
/// ends in a comment, each read whole through `read_owned` and the kept part's text compared byte for byte.
#[test]
fn write_fields_keeps_every_byte_outside_the_values_it_replaces() {
    let mut parts = scofflaw::Parts::default();
    parts.add::<Melee>("Melee");
    for (base, overwrite, kept) in [
        (
            "Melee(bonus: 1 // c\n, sides: 6 // d\n)",
            "Melee(bonus: 2, sides: 7)",
            "Melee(bonus: 2 // c\n, sides: 7 // d\n)",
        ),
        (
            "Melee(bonus: 1\u{200E} \t, sides: 6\u{2028})",
            "Melee(sides: 7, bonus: 2)",
            "Melee(bonus: 2\u{200E} \t, sides: 7\u{2028})",
        ),
        (
            "Melee(bonus: 1 /* c */, sides: 6)",
            "Melee(bonus: 2, sides: 7)",
            "Melee(bonus: 2 /* c */, sides: 7)",
        ),
        ("Melee(bonus: 1 /* c */)", "Melee(sides: 7, bonus: 2)", "Melee(bonus: 2, sides: 7 /* c */)"),
        ("Melee(bonus: 1 // c\n)", "Melee(sides: 7, bonus: 2)", "Melee(bonus: 2, sides: 7 // c\n)"),
        ("Melee( /* c */ )", "Melee(sides: 7, bonus: 2)", "Melee(sides: 7, bonus: 2 /* c */ )"),
    ] {
        let text = two_entries("", base, overwrite);
        let read = scofflaw::read_owned(&parts, &[("keep.scaffold", &text)]);
        assert!(read.faults.is_empty(), "{text:?}: {:?}", read.faults);
        let b = read.entries.iter().find(|e| e.id == "b").expect("b is read");
        let line = b.line.as_ref().unwrap_or_else(|what| panic!("{text:?}: b faulted: {what}"));
        assert_eq!(&*line.parts[0].text, kept, "{text:?}");
    }
}

/// Two instances of the class pinned in
/// `where_the_walk_and_ends_differ_the_part_is_refused`: the walk's word start (`fields::word_start`) and `ends`'
/// differ on two values, `1r"\"` (an ASCII digit begins no word to the walk, a number to `ends`) and `\u{A0}r"\"`
/// (U+00A0 is no space to either; the walk's word start is `ident_start` or an `ident_like` that is no odd space, which
/// holds U+00A0 for neither, where `ends` reads it as a word character, so `\u{A0}r` is one word to `ends`). The walk
/// reads the number or the character, then the raw string `r"\"`, and ends the value after it; `ends` reads the word
/// `1r` or the word `\u{A0}r`, then a `"` that never closes, so it finds no end. Each text is refused at its decode, as
/// `Unexpected` at the `r` or the U+00A0, so no accept comes of the difference.
#[test]
fn a_digit_or_a_no_break_space_before_a_raw_string_ends_in_the_walk_alone() {
    for (text, first, value, unexpected) in [
        ("Melee(a: 1r\"\\\", b: 5)", "1", "1r\"\\\"", "r"),
        ("Melee(a: \u{A0}r\"\\\", b: 5)", "\u{A0}", "\u{A0}r\"\\\"", "\u{A0}"),
    ] {
        let start = text.find("a: ").expect("the field") + 3;
        assert!(text.get(start..).is_some_and(|rest| rest.starts_with(first)), "{text:?}");
        let fields = outer_fields(text).expect("the walk reads the text");
        let fields: Vec<(&str, &str)> = fields.iter().map(|(name, value)| (name.as_str(), *value)).collect();
        assert_eq!(fields, [("a", value), ("b", "5")], "{text:?}: the walk's ends");
        assert_eq!(part_end_for_tests(text, start), None, "{text:?}: ends finds no end for the value");
        let refused = from_part::<serde::de::IgnoredAny>(text).expect_err("refused at the decode");
        assert_eq!(refused.kind, ErrorKind::Unexpected(unexpected.to_string()), "{text:?}");
    }
}

/// Fewer corpus values than this pass as a field's value, and the pool the overwrites draw from is too small to stand
/// (`common::short_of`).
const POOL_FLOOR: usize = 100;

/// Fewer overwrites compared than this, and the equality below reads too little of the corpus to stand
/// (`common::short_of`).
const OVERWRITES_FLOOR: usize = 400;

/// `write_fields` of all of a part's fields at once, as `patch`
/// writes an overwrite, is the text `write_field` leaves written one after another. Over every corpus part text (each
/// value case's text, each part and overwrite the derived read captures from each file case's scaffolds) and four
/// hand-written ones that end in trivia, each of its named fields gets a value drawn from the corpus's value cases that
/// pass `check_overwrite_for_tests` as a field's value (eight rotations through them), and one field the text lacks is
/// appended after them. The overwrite is applied through a read of a file where `a` holds the part text and `b` takes
/// the overwrite.
#[test]
fn write_fields_at_once_equals_one_after_another_over_the_corpus() {
    let mut texts: Vec<String> = [
        "Melee(bonus: 1 /* c */, sides: 6 // x\n)",
        "Melee(bonus: 1 /* c */)",
        "Melee( /* c */ )",
        "Melee(bonus: 1 // c\n)",
    ]
    .iter()
    .map(|text| (*text).to_string())
    .collect();
    texts.extend(corpus_part_texts());
    let pool: Vec<String> = value_cases()
        .iter()
        .map(|path| text_of(path).trim().to_string())
        .filter(|value| {
            [format!("P(a: {value})"), format!("P(a: {value}, b: 1)"), format!("P(b: 1, a: {value})")]
                .iter()
                .all(|overwrite| check_overwrite(overwrite).is_ok())
        })
        .collect();
    assert_eq!(short_of(pool.len(), POOL_FLOOR, "corpus values that pass as a field's value"), None);
    let parts = scofflaw::Parts::default();
    let (mut compared, mut wrong) = (0usize, Vec::new());
    for text in &texts {
        let Some(name) = name_of_for_tests(text) else { continue };
        let after = name.as_ptr() as usize - text.as_ptr() as usize + name.len();
        if !text.get(after..).is_some_and(|rest| rest.starts_with('(')) {
            continue;
        }
        let names: Vec<String> =
            outer_fields(text).map(|fields| fields.into_iter().map(|(n, _)| n).collect()).unwrap_or_default();
        for k in 0..8 {
            let mut fields: Vec<String> = names
                .iter()
                .enumerate()
                .map(|(i, n)| format!("{n}: {}", pool[(i * 7 + k) % pool.len()]))
                .collect();
            fields.push(format!("zz_appended: {}", pool[(names.len() * 7 + k) % pool.len()]));
            let overwrite = format!("{name}({})", fields.join(", "));
            if check_overwrite(&overwrite).is_err() {
                continue;
            }
            let file = two_entries("", text, &overwrite);
            let read = scofflaw::read_owned(&parts, &[("s2.scaffold", &file)]);
            let Some(Ok(a)) = read.entries.iter().find(|e| e.id == "a").map(|e| e.line.as_ref()) else {
                continue;
            };
            let Some(Ok(b)) = read.entries.iter().find(|e| e.id == "b").map(|e| e.line.as_ref()) else {
                continue;
            };
            let one_by_one = named_fields(&overwrite).and_then(|fields| {
                fields.iter().try_fold(text.clone(), |at, (field, value)| write_field(&at, field, value))
            });
            let Ok(want) = one_by_one else { continue };
            assert_eq!(a.parts[0].text.as_ref(), text.as_str(), "a keeps its part as written");
            compared += 1;
            let got = &*b.parts[0].text;
            if got != want {
                wrong.push(format!("{text:?} with {overwrite:?}: one pass {got:?}, one by one {want:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} overwrites differ:\n{}", wrong.len(), wrong.join("\n"));
    assert_eq!(short_of(compared, OVERWRITES_FLOOR, "overwrites compared"), None);
}

/// Fewer corpus tuple elements than this, and the read-back below meets none to stand on (`common::short_of`).
const TUPLES_FLOOR: usize = 1;

/// Fewer tuple elements read back than this, and the read-back below checked none (`common::short_of`).
const READ_BACK_FLOOR: usize = 1;

/// A tuple's index
/// is read only as `outer_fields` writes it, decimal digits with no sign and no leading zero, on the four entries that
/// find a field: `0` and `1` read `Melee(1, 2)`, and `+1`, `01`, `00`, `1 ` and `-0` name no field. Every name
/// `outer_fields` gives for a corpus tuple part reads back by `read_text`. A part whose `1` names a field before its
/// element 1 gives the field, by name or by index, whichever comes first, through the one chooser (`Walk::find` and
/// `Values::read_text`).
#[test]
fn a_tuple_index_is_read_as_outer_fields_writes_it() {
    let text = "Melee(1, 2)";
    for (field, want) in [("0", "1"), ("1", "2")] {
        assert_eq!(read_text(text, field), Ok(want), "{field}");
        assert_eq!(read_int(text, field), Ok(want.parse().expect("an integer")), "{field}");
        assert!(write_value(text, field, "9").is_ok(), "{field}");
        assert!(write_int(text, field, 9).is_ok(), "{field}");
    }
    assert_eq!(write_value(text, "1", "9").as_deref(), Ok("Melee(1, 9)"));
    for field in ["+1", "01", "00", "1 ", "-0", "", "2", "1e0", "\u{661}"] {
        let none = Some(FieldError::NoSuchField { field: field.to_string() });
        assert_eq!(read_int(text, field).err(), none, "read_int {field:?}");
        assert_eq!(read_text(text, field).err(), none, "read_text {field:?}");
        assert_eq!(write_int(text, field, 9).err(), none, "write_int {field:?}");
        assert_eq!(write_value(text, field, "9").err(), none, "write_value {field:?}");
    }
    // A name before the element, whichever comes first: the raw name `r#1` is `1` at slot 0, the element 1 stands at
    // slot 1.
    let named = "Melee(r#1: 9, 7)";
    assert_eq!(outer_fields(named).map(|f| f.len()), Ok(2));
    assert_eq!(read_text(named, "1"), Ok("9"), "the name comes first");
    assert_eq!(write_value(named, "1", "5").as_deref(), Ok("Melee(r#1: 5, 7)"));
    // An element before the name, the index side: element 0 stands at slot 0, the raw name `r#0` at slot 1.
    let indexed = "Melee(7, r#0: 9)";
    assert_eq!(read_text(indexed, "0"), Ok("7"), "the index comes first");
    assert_eq!(write_value(indexed, "0", "5").as_deref(), Ok("Melee(5, r#0: 9)"));
    // Every name `outer_fields` gives for a corpus part reads back, by the same value.
    let texts = corpus_part_texts();
    let (mut tuples, mut read) = (0usize, 0usize);
    for text in &texts {
        let Ok(fields) = outer_fields(text) else { continue };
        for (name, value) in &fields {
            if name.bytes().all(|b| b.is_ascii_digit()) {
                tuples += 1;
                if fields.iter().filter(|(other, _)| other == name).count() == 1 {
                    assert_eq!(read_text(text, name), Ok(*value), "{text:?}, field {name}");
                    read += 1;
                }
            }
        }
    }
    assert_eq!(short_of(tuples, TUPLES_FLOOR, "tuple elements in the corpus"), None);
    assert_eq!(short_of(read, READ_BACK_FLOOR, "tuple elements read back"), None);
}

/// A unit part `Melee` gives one
/// message from every entry that needs a field, `the part has no fields`, `write_field` (`write_fields` of one) among
/// them; `outer_fields` answers no fields.
#[test]
fn a_unit_part_gives_one_message() {
    let one = FieldError::NoFields;
    let text = "Melee";
    let errs = [
        ("read_int", read_int(text, "sides").err()),
        ("read_text", read_text(text, "sides").err()),
        ("write_int", write_int(text, "sides", 7).err()),
        ("write_value", write_value(text, "sides", "7").err()),
        ("write_field", write_field(text, "sides", "7").err()),
        ("named_fields", named_fields(text).err()),
    ];
    for (entry, err) in errs {
        assert_eq!(err.as_ref(), Some(&one), "{entry}");
    }
    assert_eq!(outer_fields(text), Ok(Vec::new()));
}
