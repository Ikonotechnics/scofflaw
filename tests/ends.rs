//! Where a part ends: `part_end` against the lexer on every corpus value case
//! (`ends_disagree`, shared with the seeded differential and the fuzz target in `diff/`), a bracket, comma or quote
//! inside every literal and comment form ending nothing, a literal straight after any other token or
//! an odd space seen as one, and an unclosed form having no end.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

mod common;
mod scan_check;

use std::path::PathBuf;

use common::{
    LINEAR_BOUND, ODD_SPACES, best_of_five_checked, line_column, linear_ratio, short_of, stem_of, text_of,
    value_cases,
};
use scan_check::{ends_check, ends_disagree};
use scofflaw::check_overwrite_for_tests as check_overwrite;
use scofflaw::odd_space_for_tests as odd_space;
use scofflaw::part_end_for_tests as part_end;

/// Fewer value cases than this read whole by the lexer, and the corpus check compares too little to stand
/// (`common::short_of`).
const FLOOR: usize = 300;

#[test]
fn the_end_is_the_lexers_on_every_value_case() {
    let paths = value_cases();
    let (compared, differ) = ends_compared(&paths);
    assert!(differ.is_empty(), "{} corpus cases differ:\n{}", differ.len(), differ.join("\n"));
    // The floor counts the cases the lexer reads whole, the only ones whose ends are compared.
    println!("{compared} of {} value cases compared", paths.len());
    assert_eq!(short_of(compared, FLOOR, "value cases compared"), None, "of {}", paths.len());
}

/// The value cases of `paths` whose ends were compared, and each that differs, by name.
fn ends_compared(paths: &[PathBuf]) -> (usize, Vec<String>) {
    let mut compared = 0;
    let differ = paths
        .iter()
        .filter_map(|path| {
            let text = text_of(path);
            let name = stem_of(path);
            let check = ends_check(&text, part_end);
            compared += usize::from(check.compared);
            check.differs.map(|why| format!("{name}: {why}"))
        })
        .collect();
    (compared, differ)
}

/// The floor's witness: the corpus cut to its first tenth compares fewer cases than the floor, and the floor's check
/// reads it red.
#[test]
fn the_ends_floor_reads_red_on_a_short_corpus() {
    let paths = value_cases();
    let (compared, _) = ends_compared(paths.get(..paths.len() / 10).unwrap());
    assert!(short_of(compared, FLOOR, "value cases compared").is_some(), "{compared} compared");
}

#[test]
fn the_check_goes_red_on_a_drifted_end() {
    // The witnesses, through the check's one implementation: an end one byte short where the lexer reads the text is
    // reported on the comparing arm, an end inside a character where it does not is reported on the other, and
    // `part_end` itself is reported on neither.
    let short = |text: &str, from: usize| part_end(text, from).map(|end| end - 1);
    let read = "Foo(a: [1, 2], b: \"x\")";
    let check = ends_check(read, short);
    assert!(check.compared && check.differs.is_some(), "an end cut short: {check:?}");
    let inside = |_: &str, _: usize| Some(1);
    let refused = "\u{e9} r\"x\"";
    let check = ends_check(refused, inside);
    assert!(!check.compared && check.differs.is_some(), "an end inside a character: {check:?}");
    assert_eq!(ends_disagree(read), None);
    assert_eq!(ends_disagree(refused), None);
}

/// Each row is a part's text and a marker written into it: the part ends where the marker begins (`, Next` after a
/// value in a list of parts, or a space and a closer where the part is the list's last).
const ROWS: &[(&str, &str)] = &[
    // Strings, a `\` taking the next character.
    (r#"Foo("a,b)c]d}e\"f"), Next"#, ", Next"),
    (r#""x, ) ] } \" y", Next"#, ", Next"),
    (r#""a\", Last", Next"#, ", Next"),
    (r#"Foo("a\"), Last"), Next"#, ", Next"),
    (r#""\\", Next"#, ", Next"),
    (r#""é, ) ü", Next"#, ", Next"),
    (r#""\u{2C}\u{29}", Next"#, ", Next"),
    // Raw strings: a `\` is plain, and only the quote with its hashes closes.
    (r#"r"a,)]}\", Next"#, ", Next"),
    (r##"Foo(r#"a,")]"#), Next"##, ", Next"),
    (r###"r##"a"#,)]"##, Next"###, ", Next"),
    (r##"r#"a"", Last"#, Next"##, ", Next"),
    // Byte strings, plain and raw.
    (r#"b"a,)]}\"", Next"#, ", Next"),
    (r#"br"a,)]}", Next"#, ", Next"),
    (r##"br#"a",)]"#, Next"##, ", Next"),
    // Chars: one character or one escape.
    (r#"(',', ')', ']', '}', '"'), Next"#, ", Next"),
    (r"'\'', Next", ", Next"),
    (r"'\\', Next", ", Next"),
    (r"'\u{29}', Next", ", Next"),
    (r"'\x2C', Next", ", Next"),
    (r"'é', Next", ", Next"),
    (r"''', Next", ", Next"),
    // Byte chars.
    (r#"b',', Next"#, ", Next"),
    (r#"[b',', b')', b']', b'"', b'\''], Next"#, ", Next"),
    // Comments: line, block, nested block.
    (r#"Foo(/* , ) ] " */ 1), Next"#, ", Next"),
    ("Foo(// , ) ] \"\n 1), Next", ", Next"),
    (r#"Foo(/* /* */ , ) " */ 1), Next"#, ", Next"),
    ("Foo /* , */, Next", " /* , */"),
    ("Foo // , ]\n, Next", " // , ]"),
    // Raw identifiers and words the lexer refuses still end where their token ends.
    ("r#name, Next", ", Next"),
    ("Name(r#x: 1), Next", ", Next"),
    ("-1.5e3, Next", ", Next"),
    // A closer at depth 0 ends the part as a comma does.
    (r#"Foo(")") ) tail"#, " ) tail"),
    (r#"Foo("]")] tail"#, "] tail"),
    ("[a, (b), {c: d}]} tail", "} tail"),
    // A literal straight after another token is seen as one: inputs where RON reads one
    // part and the rest is a raw string's body.
    (r##"Foo(a:r#"x"),Evil(y:r#"z"#)] tail"##, "] tail"),
    (r#"Foo(a:r"x\"), Bar"#, ", Bar"),
    (r#"Foo(a:br"x\"), Bar"#, ", Bar"),
    (r#"{"k":r"v\"}, Next"#, ", Next"),
    // After an odd space, which joins the part after a token and is no token before one.
    ("Foo(\u{85}r\"x\\\"), Bar", ", Bar"),
    ("Foo(\u{0B}r\"x\\\"), Bar", ", Bar"),
    ("Foo(1)\u{2028}, Next", ", Next"),
    ("\u{85}Foo(r\"x\\\"), Next", ", Next"),
];

/// The ASCII tokens a literal is tried straight after: `:`, other punctuation the lexer reads or refuses, and `+`, `-`
/// and `.`, which end an identifier and begin a number (demo: `Foo(a-r"x\"), Next`).
const PUNCTUATION: &[char] = &[':', '#', ';', '=', '@', '!', '*', '<', '\\', '+', '-', '.'];

/// The tokens a literal is tried straight after: `PUNCTUATION` and every odd space (`common::ODD_SPACES`, held equal to
/// `lex::odd_space` by `the_odd_spaces_are_the_lexers`).
fn tokens_before() -> impl Iterator<Item = char> {
    PUNCTUATION.iter().copied().chain(ODD_SPACES)
}

/// Raw forms whose body holds what ends a part when read as a plain string's: a `\` before the closing quote, or a
/// quote and a closer before the closing hashes.
const RAW_FORMS: &[&str] = &[r#"r"x\""#, r#"br"x\""#, r##"r#"a")"#"##, r##"br#"a"),"#"##];

/// After each token of `tokens_before()`, a raw form ends where it ends after `:`: at the marker `, Next` (or
/// `], Next`), as the `:` row itself does, so every row's `part_end` is the `:` form's.
#[test]
fn a_literal_after_any_token_is_seen() {
    let mut wrong = Vec::new();
    for before in tokens_before() {
        for form in RAW_FORMS {
            for text in [format!("Foo(a{before}{form}), Next"), format!("[1,{before}{form}], Next")] {
                let want = text.find(", Next").unwrap();
                let got = part_end(&text, 0);
                if got != Some(want) {
                    wrong.push(format!("{text:?}: part_end {got:?}, the marker at {want}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} texts differ:\n{}", wrong.len(), wrong.join("\n"));
}

/// `common::ODD_SPACES` is `lex::odd_space` on every `char`: none is missing from the list, none on it is no odd space.
#[test]
fn the_odd_spaces_are_the_lexers() {
    let differ: Vec<String> = ('\0'..=char::MAX)
        .filter(|&c| odd_space(c) != ODD_SPACES.contains(&c))
        .map(|c| {
            format!(
                "U+{:04X}: odd_space {}, on the list {}",
                u32::from(c),
                odd_space(c),
                ODD_SPACES.contains(&c)
            )
        })
        .collect();
    assert!(differ.is_empty(), "{} characters differ:\n{}", differ.len(), differ.join("\n"));
}

#[test]
fn a_bracket_in_a_literal_ends_nothing() {
    let wrong: Vec<String> = ROWS
        .iter()
        .filter_map(|&(text, marker)| {
            let want = text.find(marker).unwrap();
            let got = part_end(text, 0);
            (got != Some(want)).then(|| format!("{text:?}: part_end {got:?}, the marker at {want}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{} rows differ:\n{}", wrong.len(), wrong.join("\n"));
}

/// The best of five times `check_overwrite` took on an overwrite of `Melee(`, then `n` fields `a: ` of a 128 KiB word
/// each with no comma between, then `tail`; each check refuses it.
fn check_time(tail: &str, n: usize) -> std::time::Duration {
    let word = "x".repeat(1 << 17);
    let mut text = String::from("Melee(");
    for _ in 0..n {
        text.push_str("a: ");
        text.push_str(&word);
        text.push(' ');
    }
    text.push_str(tail);
    best_of_five_checked(
        || check_overwrite(&text),
        |checked| assert!(checked.is_err(), "the overwrite is refused (tail {tail:?})"),
    )
}

/// `check_overwrite` called on its own (the `testing` hook), where a read cannot reach the second construction: an
/// overwrite reaches the check only as `part_end` captured it, and `part_end` is `None` on an unclosed `/*`, so a read
/// of that file faults before the check. Both were measured of H1's constructions called
/// so, at the earlier version's base about 15 times, at the fix about 4. Walked once, each value is stepped over by one
/// call, and once a value's end is not found (the unclosed `/*`, last) the rest is lexed with no further call; four
/// times the fields cost four times the time. The bound is `LINEAR_BOUND`, a ratio of two times taken side by side,
/// each the best of five. An odd space last is the first construction (its value ends, and the odd space is refused at
/// its place), an unclosed `/*` the second.
#[test]
fn the_overwrite_check_is_linear_on_both_constructions() {
    for (label, tail) in [("an odd space last", "\u{200E})"), ("an unclosed `/*` last", "/*")] {
        let small = check_time(tail, 64);
        let large = check_time(tail, 256);
        let ratio = linear_ratio(small, large);
        println!("{label}: 64 fields took {small:?}, 256 took {large:?}: {ratio:.1} times");
        assert!(
            ratio < LINEAR_BOUND,
            "{label}: 64 fields took {small:?}, 256 took {large:?}: {ratio:.1} times"
        );
    }
}

#[test]
fn an_unclosed_form_has_no_end() {
    let found: Vec<String> = ["\"abc", "'a", "/* /* */", "Foo(", "r#\"a\"", "b'"]
        .iter()
        .filter_map(|text| part_end(text, 0).map(|end| format!("{text:?} ends at {end}")))
        .collect();
    assert!(found.is_empty(), "unclosed forms given an end: {found:?}");
}

#[test]
fn no_token_or_no_character_has_no_end() {
    for (text, from) in [
        ("", 0),
        ("  ", 0),
        (", Next", 0),
        (") tail", 0),
        ("ab", 3),
        ("é", 1),
        ("aé", 2),
        ("\u{85}, Next", 0),
        (" \u{2028} ] tail", 0),
    ] {
        assert_eq!(part_end(text, from), None, "{text:?} from {from}");
    }
    assert_eq!(part_end("  Foo  ", 0), Some(5), "whitespace before the token is skipped, after it is left");
    assert_eq!(part_end("[1], Foo", 5), Some(8), "from a token past the start");
}

/// A field whose `:` is followed, past trivia, by a `,` or the close has
/// no value and is refused by the check at that token, with the lexer's `unexpected`, as a lone `/` is refused. The
/// texts: the first field empty, the last field empty, a comment before the token, the only field empty, and
/// `Melee(: )`, a field with neither a name nor a value, refused at the `)` as the others are (an earlier read said the
/// overwrite had no named fields). The four controls pass: a value, a value after a comment, a nested field's colon
/// (which is a value's), and `Melee()`, no field at all.
#[test]
fn an_empty_value_is_refused_at_the_check() {
    for (text, token) in [
        ("Melee(bonus: , sides: 7)", ','),
        ("Melee(bonus: 1, sides: )", ')'),
        ("Melee(bonus: /* c */ , sides: 7)", ','),
        ("Melee(bonus: )", ')'),
        ("Melee(: )", ')'),
    ] {
        let at = text.rfind(token).expect("the token is written");
        let (line, column) = line_column(text, at);
        let want = format!("test.scaffold, line {line}, column {column}: unexpected `{token}`");
        let said = check_overwrite(text).expect_err(text).to_string();
        assert!(said.contains(&want), "{text:?}: {said}");
    }
    for text in ["Melee(bonus: 1, sides: 7)", "Melee(bonus: /* c */ 1)", "Melee(a: (b: 1), c: 2)", "Melee()"]
    {
        assert_eq!(check_overwrite(text).map_err(|e| e.to_string()), Ok(()), "{text:?}");
    }
}
