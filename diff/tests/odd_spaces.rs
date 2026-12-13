//! `diff/`'s own list of odd spaces, `ODD_SPACES` (the generator writes them, `ron_space` reads them), held equal to
//! `lex::odd_space` through the `testing` hook, as `tests/ends.rs` holds `tests/common`'s: two lists (`tests/common`'s
//! is chars, `diff/`'s numbers), each held to the lexer's by its own test.

use scofflaw::odd_space_for_tests as odd_space;
use scofflaw_diff::{ODD_SPACES, plain_space, ron_space};

/// `ODD_SPACES` is `lex::odd_space` on every `char`: none is missing from the list, none on it is no odd space.
#[test]
fn the_diffs_odd_spaces_are_the_lexers() {
    let differ: Vec<String> = ('\0'..=char::MAX)
        .filter(|&c| odd_space(c) != ODD_SPACES.contains(&u32::from(c)))
        .map(|c| {
            format!(
                "U+{:04X}: odd_space {}, on the list {}",
                u32::from(c),
                odd_space(c),
                ODD_SPACES.contains(&u32::from(c))
            )
        })
        .collect();
    assert!(differ.is_empty(), "{} characters differ:\n{}", differ.len(), differ.join("\n"));
}

/// The plain spaces `diff/` reads are the lexer's (`lex::plain_space`, through the `testing` hook): the
/// four, space, tab, line feed and carriage return, on every `char`, and none of them an odd space.
#[test]
fn the_diffs_plain_spaces_are_the_four_and_no_odd_space() {
    let plain: Vec<char> = ('\0'..=char::MAX).filter(|&c| scofflaw::plain_space_for_tests(c)).collect();
    assert_eq!(plain, ['\t', '\n', '\r', ' '], "the lexer's plain spaces");
    assert!(plain.iter().all(|&c| !odd_space(c)), "a plain space is an odd space: {plain:?}");
}

/// `diff/`'s `ron_space`, which its trivia walks read, is the four plain spaces and the
/// seven odd spaces on every `char`. `diff/`'s `plain_space` is the crate's `plain_space_for_tests` re-exported, so its first assertion here reads what the test above reads, kept because `ron_space` is built from it: a
/// copy regrown in `diff/`, or a space added to either, reads red here.
#[test]
fn the_diffs_own_plain_and_ron_spaces_are_the_four_and_the_seven() {
    let plain: Vec<char> = ('\0'..=char::MAX).filter(|&c| plain_space(c)).collect();
    assert_eq!(plain, ['\t', '\n', '\r', ' '], "the diff's plain spaces");
    let ron: Vec<char> = ('\0'..=char::MAX).filter(|&c| ron_space(c)).collect();
    let mut want: Vec<char> =
        plain.iter().copied().chain(('\0'..=char::MAX).filter(|&c| odd_space(c))).collect();
    want.sort_unstable();
    assert_eq!(ron, want, "the diff's RON spaces: the four and the lexer's odd spaces");
    assert_eq!(ron.len(), 11, "the four and the seven");
}
