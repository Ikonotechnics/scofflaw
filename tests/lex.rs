//! The lexer against the corpus and the spec's lexical rules: every value case RON
//! accepts lexes clean, every lexical departure is refused by name where its case says, and the number, span and depth
//! edges.

// The helpers beside the tests use these as the tests do: `clippy.toml` lets a `#[test]` fn alone.
#![allow(clippy::panic)]

mod common;

use std::path::Path;

use common::{header, short_of, text_of, value_cases, walked};
use scofflaw::{Departure, ErrorKind, lex_for_tests, spans_for_tests};

/// A value case's `.expect`, trimmed; one that cannot be read is a panic, never an empty text.
fn expect_of(case: &Path) -> String {
    text_of(&case.with_extension("expect")).trim().to_string()
}

/// `error: Refused(BareDot) at 4:1` as (`Refused(BareDot)`, 4, 1).
fn error_of(expect: &str) -> Option<(String, u32, u32)> {
    let rest = expect.strip_prefix("error: ")?;
    let (kind, at) = rest.rsplit_once(" at ")?;
    let (line, column) = at.split_once(':')?;
    Some((kind.to_string(), line.parse().ok()?, column.parse().ok()?))
}

/// The departures a lexer cannot see: they hang on the type the text is read into (SPEC.md, Departures).
const TYPED: &[&str] = &["InfNan", "Base64Bytes"];

/// Fewer accepted value cases than this lexed whole, and the corpus is not where the test looks (`common::short_of`).
const ACCEPTED_FLOOR: usize = 200;

/// Fewer departure cases than this refused by the lexer, and the corpus is not where the test looks (`common::short_of`).
const REFUSED_FLOOR: usize = 60;

#[test]
fn every_accepted_value_case_lexes_clean() {
    let mut bad = Vec::new();
    let mut seen = 0;
    for case in value_cases() {
        if expect_of(&case).starts_with("error:") {
            continue;
        }
        seen += 1;
        let text = text_of(&case);
        if let Err(e) = lex_for_tests(&text) {
            bad.push(format!("{}: {e}", case.display()));
        }
    }
    let short = short_of(seen, ACCEPTED_FLOOR, "accepted cases found");
    assert_eq!(short, None, "the corpus is not where this test looks");
    assert!(bad.is_empty(), "{} accepted cases do not lex:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn every_lexical_departure_is_refused_where_its_case_says() {
    let mut bad = Vec::new();
    let mut refused = 0;
    for case in value_cases() {
        let text = text_of(&case);
        let Some(departure) = header(&text, "departure") else { continue };
        let Some((kind, line, column)) = error_of(&expect_of(&case)) else {
            bad.push(format!("{}: a departure case with no error expect", case.display()));
            continue;
        };
        match lex_for_tests(&text) {
            Err(e) => {
                refused += 1;
                let got = (format!("{:?}", e.kind), e.line(), e.column());
                if got != (kind.clone(), Some(line), Some(column)) {
                    bad.push(format!(
                        "{}: expected {kind} at {line}:{column}, lexed {got:?}",
                        case.display()
                    ));
                }
            }
            Ok(_) if TYPED.contains(&departure) => {}
            Ok(_) => bad.push(format!("{}: {departure} lexes clean", case.display())),
        }
    }
    assert_eq!(short_of(refused, REFUSED_FLOOR, "departure cases refused by the lexer"), None);
    assert!(bad.is_empty(), "{} departure cases disagree:\n{}", bad.len(), bad.join("\n"));
}

fn tokens(text: &str) -> Vec<String> {
    lex_for_tests(text).unwrap_or_else(|e| panic!("{text:?}: {e}")).into_iter().map(|(t, _, _)| t).collect()
}

fn refusal(text: &str) -> (ErrorKind, u32, u32) {
    let e = lex_for_tests(text).err().unwrap_or_else(|| panic!("{text:?} lexed clean"));
    let (Some(line), Some(column)) = (e.line(), e.column()) else {
        panic!("{text:?}: a lexer error stands in its text, not {:?}", e.at)
    };
    (e.kind.clone(), line, column)
}

#[test]
fn an_integer_reads_to_its_edge_and_is_refused_past_it() {
    assert_eq!(tokens("18446744073709551615"), ["Int(Pos(18446744073709551615))"]);
    assert_eq!(tokens("18446744073709551616"), ["Int(Big(\"18446744073709551616\"))"]);
    assert_eq!(tokens("-9223372036854775808"), ["Int(Neg(-9223372036854775808))"]);
    assert_eq!(tokens("-9223372036854775809"), ["Int(Big(\"-9223372036854775809\"))"]);
    assert_eq!(tokens("-0"), ["Int(Neg(0))"]);
    assert_eq!(tokens("+7"), ["Int(Pos(7))"]);
    assert_eq!(tokens("0xffffffffffffffff"), ["Int(Pos(18446744073709551615))"]);
    assert_eq!(tokens("-0x1"), ["Int(Neg(-1))"]);
    assert_eq!(tokens("-0x8000000000000000"), ["Int(Neg(-9223372036854775808))"]);
    assert_eq!(refusal("0x10000000000000000"), (ErrorKind::NumberRange, 1, 1));
    assert_eq!(refusal("-0x8000000000000001"), (ErrorKind::NumberRange, 1, 1));
    assert_eq!(refusal("0X1").0, ErrorKind::Unexpected("X".into()));
    assert_eq!(refusal("0x"), (ErrorKind::Unexpected("x".into()), 1, 2));
    assert_eq!(refusal("-0x]"), (ErrorKind::Unexpected("x".into()), 1, 3));
    // A sign must touch its number (docs/SPEC.md P-sign, `- 1` refused): the space leaves the sign before no number,
    // `Unexpected` at the sign, as SPEC's Departures notes place a sign before some other word.
    assert_eq!(refusal("- 1"), (ErrorKind::Unexpected("-".into()), 1, 1));
}

#[test]
fn floats_keep_their_text() {
    assert_eq!(tokens("1e400"), ["Float(\"1e400\")"]);
    assert_eq!(tokens("-1.5E-3"), ["Float(\"-1.5E-3\")"]);
    assert_eq!(tokens("0.5"), ["Float(\"0.5\")"]);
    assert_eq!(tokens("1e3"), ["Float(\"1e3\")"]);
    assert_eq!(refusal("1e"), (ErrorKind::Unexpected("e".into()), 1, 2));
}

#[test]
fn spans_count_characters_and_lines() {
    // A CRLF line's `\r` is no character of it, and a multibyte character is one column.
    assert_eq!(lex_for_tests("a\r\nb x").map(|t| t.last().map(|&(_, l, c)| (l, c))), Ok(Some((2, 3))));
    // A position at the `\n` of a CRLF is one past the line's last character: the `'` is the line's only one.
    assert_eq!(refusal("'\r\n'"), (ErrorKind::Unexpected("\n".into()), 1, 2));
    // A `\r` alone is a character of its line.
    assert_eq!(refusal("a\r?"), (ErrorKind::Unexpected("?".into()), 1, 3));
    let (_, line, column) = refusal("\"é\" ?");
    assert_eq!((line, column), (1, 5));
    assert_eq!(refusal("\"abc"), (ErrorKind::Eof, 1, 5));
    assert_eq!(refusal("[1,\n"), (ErrorKind::Eof, 2, 1));
    // A line comment runs past a lone `\r` to its `\n`, and its characters count to its end: the comment's text
    // after the `\r` is no token, and a text ending inside a comment ends one column past its last character.
    assert_eq!(tokens("// a\rb ? 0x\n1"), ["Int(Pos(1))"]);
    assert_eq!(refusal("[1 // é\rx"), (ErrorKind::Eof, 1, 10));
}

#[test]
fn a_departure_spelt_inside_text_is_no_refusal() {
    assert_eq!(tokens("\"0x1\""), ["Str(\"0x1\")"]);
    assert_eq!(tokens("// inf 0b1 r\"x\"\n1"), ["Int(Pos(1))"]);
    assert_eq!(tokens("'_'"), ["Char('_')"]);
    assert_eq!(tokens("/* 1_000 /* nested */ #![x] */ 2"), ["Int(Pos(2))"]);
    assert_eq!(tokens("\"\\u{e9}\\n\\'\""), ["Str(\"é\\n'\")"]);
}

#[test]
fn depth_is_bracket_nesting_at_most_128() {
    // 128 open brackets read, the 129th is refused at its own column, and brackets in text are text.
    let deep = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
    assert!(lex_for_tests(&deep(128)).is_ok());
    assert_eq!(refusal(&deep(129)), (ErrorKind::Refused(Departure::TooDeep), 1, 129));
    let quoted = format!("\"{}\"", "(".repeat(300));
    assert!(lex_for_tests(&quoted).is_ok());
    assert_eq!(refusal("[)"), (ErrorKind::Unexpected(")".into()), 1, 2));
    assert_eq!(refusal("]"), (ErrorKind::Unexpected("]".into()), 1, 1));
}

#[test]
fn an_error_quotes_its_text_with_control_characters_escaped() {
    let e = lex_for_tests("[1, \u{1b}[31m]").err().unwrap_or_else(|| panic!("an ESC lexed clean"));
    let shown = e.to_string();
    assert!(shown.contains("\\u{1b}"), "{shown}");
    assert!(!shown.contains('\u{1b}'), "{shown}");
}

/// A list that reads on past an element's fault, up to three, as a caller may: the lexer must stand where it stood
/// before each fault, so the next try meets the same text.
struct ReadsOn;

impl<'de> serde::Deserialize<'de> for ReadsOn {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = ReadsOn;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a list, read past its faults")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<ReadsOn, A::Error> {
                for _ in 0..3 {
                    match seq.next_element::<serde::de::IgnoredAny>() {
                        Ok(Some(_)) | Err(_) => {}
                        Ok(None) => break,
                    }
                }
                Ok(ReadsOn)
            }
        }
        d.deserialize_seq(V)
    }
}

#[test]
fn the_field_look_ahead_puts_the_lexer_back_after_a_fault() {
    // A witness (2026-11-21): `named_next` meets a comment never closed after `(a`, and must leave the lexer
    // just past the `(`, its line and column too. Each try then faults alike, and the list's close meets the `(` still
    // peeked, at 1:2. A lexer left at the text's end would end the list on `Eof` at 1:14 instead.
    let e =
        scofflaw::from_str::<ReadsOn>("[(a /* never]").err().unwrap_or_else(|| panic!("the text read clean"));
    assert_eq!(e.kind, ErrorKind::Expected("`,` or `]` to end the list"), "{e:?}");
    assert_eq!((e.line(), e.column()), (Some(1), Some(2)), "{e:?}");
}

#[test]
fn the_line_cursor_counts_as_the_spec_does_in_any_order() {
    // Lazy spans: a token keeps its byte offset, and its line and column are counted from the text when asked, by a
    // cursor that counts on from the last span when asked in order and from the start when asked behind it.
    let texts = [
        "",
        "a",
        "\n",
        "\r",
        "ab\ncd\n\nef",
        "a\r\nb",
        "\r\n\r\n",
        "x\ry\r",
        "\r\r\n\n\r",
        "é\r\nüñ\r",
        "o\u{306}x\n  é\r\r\n\u{1F600}z",
        "(a: 1,\r\n  b: \"ü\r\n\",\n)\r\n",
    ];
    for text in texts {
        let walk = walked(text);
        let offsets: Vec<usize> = walk.iter().map(|&(at, _)| at).collect();
        let want = |order: &[usize]| -> Vec<(u32, u32)> {
            order
                .iter()
                .map(|at| {
                    walk.iter().find(|(o, _)| o == at).map(|&(_, lc)| lc).expect("an offset of the walk")
                })
                .collect()
        };
        let forward = offsets.clone();
        let backward: Vec<usize> = offsets.iter().rev().copied().collect();
        // Every other offset, then the rest: forward runs over two or more characters, and steps back once.
        let strided: Vec<usize> =
            offsets.iter().step_by(2).chain(offsets.iter().skip(1).step_by(2)).copied().collect();
        // Each offset twice, and the first after the last.
        let repeated: Vec<usize> =
            offsets.iter().flat_map(|&at| [at, at]).chain(offsets.first().copied()).collect();
        // From the start to each offset alone: one run over every character before it.
        for &at in &offsets {
            assert_eq!(spans_for_tests(text, &[at]), Some(want(&[at])), "{text:?} at {at}");
        }
        for order in [&forward, &backward, &strided, &repeated] {
            assert_eq!(spans_for_tests(text, order), Some(want(order)), "{text:?} in the order {order:?}");
        }
    }
    // An offset inside a character, or past the text, is refused.
    assert_eq!(spans_for_tests("é", &[1]), None);
    assert_eq!(spans_for_tests("a", &[2]), None);
}

/// RON reads `inf` and `NaN` (with an `f32` or `f64` suffix or none) signed as floats only where no identifier character
/// follows (`parse.rs` 748-775), so the lexer refuses those, and only those, as `InfNan` at the sign; any other word after
/// a sign is `Unexpected` there, as `-x` is. Unsigned, the words are identifiers.
#[test]
fn a_signed_float_word_is_inf_nan_and_no_other() {
    for text in ["+inf", "-inf", "+NaN", "-NaN", "-inff32", "+NaNf64", "-inf,", "(-inf)", "-inf\u{2028}"] {
        let at = if text.starts_with('(') { 2 } else { 1 };
        assert_eq!(refusal(text), (ErrorKind::Refused(Departure::InfNan), 1, at), "{text:?}");
    }
    for text in ["-infinity", "-infx", "+NaNa", "-inff16", "-inf_", "-Inf", "-nan", "-inf\u{e9}", "-x"] {
        let sign = text.chars().take(1).collect::<String>();
        assert_eq!(refusal(text), (ErrorKind::Unexpected(sign), 1, 1), "{text:?}");
    }
    assert_eq!(tokens("inf"), ["Ident(\"inf\")"]);
    assert_eq!(tokens("NaN"), ["Ident(\"NaN\")"]);
    assert_eq!(tokens("infinity"), ["Ident(\"infinity\")"]);
}
