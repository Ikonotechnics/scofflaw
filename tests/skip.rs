//! The skip against the read: a captured value's end is found by `skip_any`, written out apart from serde's
//! `IgnoredAny` walk, and must take and refuse what that walk does, by the same error at the same place, on every corpus
//! value case and on texts written here to reach each of its arms. The seeded differential and the fuzz target hold the
//! same check (`diff/`).

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

mod common;
mod skip_check;

use common::{text_of, value_cases};
use scofflaw::{Raw, from_str};
use skip_check::{skip_disagrees, skip_disagrees_by};

/// A character from its code point, so no escape in this file is read twice.
fn ch(code: u32) -> char {
    char::from_u32(code).unwrap()
}

/// Texts reaching each arm of the skip and each error it can give, accepted and refused.
fn written() -> Vec<String> {
    let mut texts: Vec<String> = [
        // Stray tokens where a value begins, the probe's hole: a closer, a comma or a colon is no value.
        "]",
        ")",
        "}",
        ",",
        ":",
        "[1, ]]",
        "[,]",
        "(,)",
        "{,}",
        "[1,,2]",
        // The end of the text where a token must stand.
        "",
        "   ",
        "// only a comment",
        "[",
        "[1,",
        "(a:",
        "(a: 1",
        "{1:",
        "Some(",
        "Some",
        "1 /* never closed",
        // Lists and tuples.
        "[]",
        "[1]",
        "[1,]",
        "[1, 2]",
        "[1 2]",
        "()",
        "( )",
        "(1)",
        "(1,)",
        "(1, 2)",
        "(1 2)",
        "((), [()])",
        // Structs: a field first makes the body a struct.
        "(a: 1)",
        "(a: 1,)",
        "(a: 1, b: 2)",
        "(a: 1 b: 2)",
        "(a 1)",
        "(a: )",
        "(a: 1, 2: 3)",
        "(a: 1, b)",
        "(a: 1,,)",
        "(1: 2)",
        "(a: 1))",
        "(a: (b: [c, d]))",
        // Names: a bare word is the unit, a word before `(` names a struct or a tuple.
        "Name",
        "Name(a: 1)",
        "Name (a: 1)",
        "Name(1, 2)",
        "Name()",
        "Name ( )",
        "Name[1]",
        "a b",
        // Maps: any value as a key.
        "{}",
        "{1: 2}",
        "{1: 2,}",
        "{\"a\": [1]}",
        "{a: 1}",
        "{1 2}",
        "{1: 2 3: 4}",
        "{1:}",
        "{(a: 1): {}}",
        // Options.
        "None",
        "Some(1)",
        "Some(1,)",
        "Some (1)",
        "Some(1 2)",
        "Some()",
        "Some(Some(()))",
        "Some[1]",
        "Some 1",
        // Numbers, words and literals.
        "1",
        "-1",
        "+1",
        "1.5",
        "-0",
        "-0.0",
        "1e400",
        "99999999999999999999",
        "-99999999999999999999",
        "0x10",
        "-0x8000000000000000",
        "-0x8000000000000001",
        "0x",
        "1e",
        "1_0",
        "01",
        ".5",
        "1.",
        "1u8",
        "inf",
        "-inf",
        "NaN",
        "[inf]",
        "(a: NaN)",
        "{inf: 1}",
        "Some(NaN)",
        "true",
        "false",
        "\"a\\nb\"",
        "\"open",
        "'c'",
        "''",
        "b\"x\"",
        "r\"x\"",
        "r#x",
        "#![enable(implicit_some)] 1",
        // Comments and gaps around and inside.
        "/* a */ 1 // b",
        "[1 /* , */ ]",
        "(a /* x */ : 1)",
        "(a /* never",
        "[(a /* never]",
        // Text left after the value.
        "1 2",
        "[] []",
        "(a: 1) x",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect();
    // Odd spaces and non-ASCII words, where the look-ahead for a field meets them first.
    texts.push(format!("(y{}: 1)", ch(0x2029)));
    texts.push(format!("[1,{}2]", ch(0x0B)));
    texts.push(format!("(a{}: 1)", ch(0xE9)));
    texts.push(format!("({}: 1)", ch(0xE9)));
    texts.push(format!("[true{}]", ch(0xE9)));
    // Depth at the line: 128 brackets read, 129 refused, in each kind and through a `Some`.
    for (open, close) in [("[", "]"), ("(", ")"), ("{", "}")] {
        for depth in [127, 128, 129] {
            let inner = if open == "{" { String::new() } else { "1".to_string() };
            texts.push(format!("{}{inner}{}", open.repeat(depth), close.repeat(depth)));
        }
    }
    texts.push(format!("{}1{}", "Some(".repeat(128), ")".repeat(128)));
    texts.push(format!("{}1{}", "Some(".repeat(129), ")".repeat(129)));
    texts
}

#[test]
fn the_skip_agrees_with_the_read_on_written_texts() {
    let texts = written();
    let differ: Vec<String> =
        texts.iter().filter_map(|text| skip_disagrees(text).map(|why| format!("{text:?}: {why}"))).collect();
    assert!(
        differ.is_empty(),
        "{} of {} written texts differ:\n{}",
        differ.len(),
        texts.len(),
        differ.join("\n")
    );
}

#[test]
fn the_skip_agrees_with_the_read_on_the_corpus() {
    let differ: Vec<String> = value_cases()
        .iter()
        .filter_map(|path| {
            let text = text_of(path);
            skip_disagrees(&text).map(|why| format!("{}: {why}", path.display()))
        })
        .collect();
    assert!(differ.is_empty(), "{} corpus cases differ:\n{}", differ.len(), differ.join("\n"));
}

/// The check's own witnesses: it must fire on a capture that is not the whole value and on two unequal answers, or a
/// green run above says nothing.
#[test]
fn the_check_can_fire() {
    assert_eq!(skip_disagrees("[1, 2]"), None, "the control agrees");
    assert_eq!(skip_disagrees("]"), None, "both refuse alike");
    // The arm of two unequal answers, through the check's one implementation with the skip drifted: another error, a
    // capture where the read refuses, and a refusal where the read takes the text.
    assert!(skip_disagrees_by("]", |_| from_str::<Raw>(")")).is_some(), "another error is caught");
    assert!(
        skip_disagrees_by("]", |_| from_str::<Raw>("1")).is_some(),
        "a capture where the read refuses is caught"
    );
    assert!(
        skip_disagrees_by("[1]", |_| from_str::<Raw>("]")).is_some(),
        "a refusal where the read takes is caught"
    );
    assert_eq!(skip_disagrees_by("]", |_| from_str::<Raw>("]")), None, "the same error passes");
    // A partial capture cannot be made through the public surface, so the whole-value rule is witnessed directly.
    assert!(skip_check::whole_capture("x 1", Some(2), "1").is_some(), "a word before the capture is caught");
    assert!(skip_check::whole_capture("1 x", Some(0), "1").is_some(), "a word after the capture is caught");
    assert!(
        skip_check::whole_capture("[1]", Some(0), "[1").is_some(),
        "a capture short of its closer is caught"
    );
    assert!(skip_check::whole_capture("[1]", None, "[1]").is_some(), "a capture with no start is caught");
    assert_eq!(skip_check::whole_capture(" [1] ", Some(1), "[1]"), None, "a whole capture passes");
}
