//! What the crate's tests share, each written once: the corpus walk and its floors, a
//! value case's header, the line and column docs/SPEC.md's Spans section counts, a text asserted on its read path, the
//! id a whole-file fault carries, the seven odd spaces (`ODD_SPACES`), the byte and raw string forms a part may hold,
//! an apply's scan-or-map switch read through the `testing` feature (`switch`) and the one check of a size's side of
//! it (`off_side`). `diff/`'s tests and its `expect` tool include this file by `#[path]`, `switch` and `off_side` with
//! it (`diff/` names the crate with `testing` on); `src/ends.rs`'s test module includes `floor.rs` alone, the one thing
//! it shares (`short_of`).

#![allow(dead_code, reason = "each test binary that includes the module uses some of it")]
#![allow(clippy::panic, clippy::expect_used, clippy::unwrap_used)]

mod floor;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Fewer value cases than this, and the walk is not where the corpus is.
pub const VALUE_FLOOR: usize = 400;

/// Fewer file cases than this, and the walk is not where the corpus is.
pub const FILE_FLOOR: usize = 60;

pub use floor::short_of;

/// The value of the apply's scan-or-map switch `name`, read through the `testing` feature (`switch_for_tests`), so a
/// test holds a size to its side of a switch by the switch itself and never by a copy of its value.
pub fn switch(name: &str) -> usize {
    scofflaw::switch_for_tests(name).unwrap_or_else(|| panic!("{name} is none of the apply's switches"))
}

/// Where `n` is not on the side of the switch `name` that `past` says (past it, else at or under it), what is wrong:
/// every test's one check of a size's side of a switch.
pub fn off_side(n: usize, name: &str, past: bool) -> Option<String> {
    let at = switch(name);
    (past != (n > at)).then(|| format!("{n} is {} {name} ({at})", if past { "not past" } else { "past" }))
}

/// H1's bound: a linearity pin holds the time of four times the input over the time
/// of the input below this, the two taken side by side, each the best of five (`best_of_five`, `best_of_five_checked`,
/// `linear_ratio`). Linear work costs four times, quadratic sixteen; eight sits between the two.
pub const LINEAR_BOUND: f64 = 8.0;

/// The best of five times `f` took, each call timed alone.
pub fn best_of_five<R>(f: impl FnMut() -> R) -> Duration {
    best_of_five_checked(f, drop)
}

/// The best of five times `run` took, each result handed to `check` after its clock stops, so a check's cost is no part
/// of the time.
pub fn best_of_five_checked<R>(mut run: impl FnMut() -> R, mut check: impl FnMut(R)) -> Duration {
    (0..5)
        .map(|_| {
            let started = Instant::now();
            let result = run();
            let took = started.elapsed();
            check(result);
            took
        })
        .min()
        .expect("five runs")
}

/// How many times the `small` time the `large` one is (the `small` at least a nanosecond); a pin holds it under
/// `LINEAR_BOUND`.
pub fn linear_ratio(small: Duration, large: Duration) -> f64 {
    large.as_secs_f64() / small.as_secs_f64().max(1e-9)
}

/// The `n` fields `f0` to `f{n-1}`, each `value`, as a `Wide` part's body.
pub fn wide_body(n: usize, value: u32) -> String {
    named_body("f", n, value)
}

/// The `n` fields `{name}0` to `{name}{n-1}`, each `value`, as a part's body.
pub fn named_body(name: &str, n: usize, value: u32) -> String {
    (0..n).map(|i| format!("{name}{i}: {value}")).collect::<Vec<_>>().join(", ")
}

/// `head`, then a file of two entries: `a`, holding `base`, and `b`, from `a`, overwriting it with `overwrite`.
pub fn two_entries(head: &str, base: &str, overwrite: &str) -> String {
    format!(
        "{head}[\n    (id: \"a\", parts: [{base}]),\n    (id: \"b\", from: \"a\", overwrites: [{overwrite}]),\n]"
    )
}

/// `head` and then `body`, asserted taken by the byte scanner (`head` empty) or handed over (`head` a comment, which
/// the scanner hands over: `src/fast.rs`, its trivia), so a test written on both paths reaches each.
pub fn on_its_path(head: &str, body: &str) -> String {
    let text = format!("{head}{body}");
    let taken = scofflaw::scan_paths_for_tests(&text, 10_000).0.is_some();
    assert_eq!(taken, head.is_empty(), "{text:?}: taken by the byte scanner {taken}");
    text
}

/// The id a read gives a fault of a whole file, which no entry's id names.
pub const WHOLE_FILE: &str = "the whole file";

/// The seven odd spaces (`lex::odd_space`): the characters RON 0.10.1 skips as whitespace beyond space, tab, `\n` and
/// `\r`, each the departure `OddSpace`. `tests/ends.rs` holds this list equal to `lex::odd_space` over every `char`.
pub const ODD_SPACES: [char; 7] =
    ['\u{0B}', '\u{0C}', '\u{85}', '\u{200E}', '\u{200F}', '\u{2028}', '\u{2029}'];

/// The byte and raw string forms RON 0.10.1 reads (`b"..."`, `b'x'`, `r"..."`, `r#"..."#`, `br"..."`, `br#"..."#`),
/// each holding a comma and a paren: `tests/fields.rs` reads each through `named_fields`, and `diff/tests/moved.rs`
/// holds that RON reads each, so each is one a part can hold.
pub const BYTE_AND_RAW_FORMS: [&str; 9] = [
    r#"b"x, ) \" y""#,
    "b'x'",
    r#"b'\''"#,
    r#"r"x, ) y""#,
    r###"r#"x, ) " y"#"###,
    r####"r##"x, ) "# y"##"####,
    r#"br"x, ) y""#,
    r###"br#"x, ) \" y"#"###,
    r####"br##"x, ) "# y"##"####,
];

/// The crate's `corpus/`: beside the manifest of the crate that includes this file, or beside its parent for `diff/`.
pub fn corpus() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let here = manifest.join("corpus");
    if here.join("value").is_dir() { here } else { manifest.join("..").join("corpus") }
}

/// The entries of `dir` that satisfy `keep`, in name order; an entry that cannot be read is a panic, never left out.
pub fn sorted(dir: &Path, keep: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.unwrap_or_else(|e| panic!("{}: {e}", dir.display())).path())
        .filter(|path| keep(path))
        .collect();
    paths.sort();
    paths
}

/// Every value case's `.ron`, in name order: fewer than `VALUE_FLOOR` of them is short (`short_of`).
pub fn value_cases() -> Vec<PathBuf> {
    let cases = sorted(&corpus().join("value"), |p| p.extension().is_some_and(|e| e == "ron"));
    assert_eq!(short_of(cases.len(), VALUE_FLOOR, "value cases in the corpus"), None);
    cases
}

/// Every file case's folder, in name order: fewer than `FILE_FLOOR` of them is short (`short_of`).
pub fn file_cases() -> Vec<PathBuf> {
    let cases = sorted(&corpus().join("file"), |p| p.is_dir());
    assert_eq!(short_of(cases.len(), FILE_FLOOR, "file cases in the corpus"), None);
    cases
}

/// The `.scaffold` files of a file case's folder, in name order.
pub fn scaffolds_of(dir: &Path) -> Vec<PathBuf> {
    sorted(dir, |p| p.extension().is_some_and(|e| e == "scaffold"))
}

/// The text of `path`; one that cannot be read is a panic, never an empty text.
pub fn text_of(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The last component of `path`.
pub fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or_else(|| panic!("{} has no name", path.display()))
        .to_string_lossy()
        .into_owned()
}

/// The last component of `path` without its extension.
pub fn stem_of(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_else(|| panic!("{} has no name", path.display()))
        .to_string_lossy()
        .into_owned()
}

/// The text of a value case's header line `// key: value`, trimmed, from its leading comment lines.
pub fn header<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("// {key}:");
    text.lines()
        .take_while(|l| l.starts_with("//"))
        .find_map(|l| l.strip_prefix(prefix.as_str()))
        .map(str::trim)
}

/// Each character start of `text`, and its end, with the line and column docs/SPEC.md's Spans section gives it, walked
/// one character at a time as the rule reads: both from 1, the column in characters, `\n` ends a line, and a `\r` just
/// before a `\n` is no character of its line.
pub fn walked(text: &str) -> Vec<(usize, (u32, u32))> {
    let (mut line, mut column) = (1u32, 1u32);
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        out.push((at, (line, column)));
        match c {
            '\n' => (line, column) = (line + 1, 1),
            '\r' if chars.peek().is_some_and(|&(_, next)| next == '\n') => {}
            _ => column += 1,
        }
    }
    out.push((text.len(), (line, column)));
    out
}

/// The line and column of byte `at` of `text`, a character's start or the text's end, as `walked` counts them.
pub fn line_column(text: &str, at: usize) -> (u32, u32) {
    walked(text)
        .into_iter()
        .find_map(|(offset, place)| (offset == at).then_some(place))
        .unwrap_or_else(|| panic!("{at} is no character start of {text:?}, nor its end"))
}

/// The byte offset of `line` and `column` in `text` as `walked` counts them, its first character there, or `None` where
/// the text has no such place.
pub fn offset_of(text: &str, place: (u32, u32)) -> Option<usize> {
    walked(text).into_iter().find_map(|(offset, at)| (at == place).then_some(offset))
}
