//! The seeded generator: a zoo type and a text for it, mostly well formed, sometimes
//! a departure, sometimes the wrong shape, sometimes cut or garbled, so both the accepting and the refusing paths of
//! both decoders are walked.
//!
//! Every text a case holds is counted against the docs/SPEC.md productions the generator wrote into it (`written`); the
//! differential reads red on a production no kept case wrote, so the counts prove the generator's reach as a planted
//! disagreement proves the comparator. They count what was written, not what a decoder read: a case `mutate` cut or
//! garbled, or one an extension prefix leads, keeps the counts of what it was written with. A case over `MAX_INPUT`
//! bytes is drawn again and counts nothing.
//!
//! `Gen` draws the typed cases and counts their productions; `ScanGen` draws the texts the scan's checks read (files,
//! part lists, raw names), marking what it writes, through a `Gen` of its own that counts nothing.

use std::collections::BTreeMap;

use crate::DEPTH;
use crate::zoo::TYPES;

/// The longest text a case holds, in bytes; the one statement of it. The fuzz target skips an input whose text runs
/// past it, and the gate's `fuzz-smoke` runs libFuzzer with `-max_len` one more (an input's first byte names its type),
/// read from this line.
pub const MAX_INPUT: usize = 4096;

/// The characters a spec departure names as odd space (decision S4): vertical tab, form feed, U+0085, U+200E, U+200F,
/// U+2028, U+2029. Kept as numbers, so the source holds none of them. `diff/`'s own list of them: the generator writes
/// them and `ron_space` reads them, and `tests/odd_spaces.rs` holds it equal to `lex::odd_space` on every `char`.
/// `tests/common`'s `ODD_SPACES` (chars, compiled into `diff/`'s tests by `#[path]`) is a second list, held to
/// `lex::odd_space` by its own test (`tests/ends.rs`). It stays `diff/`'s own list where the plain spaces are the
/// lexer's (`lib.rs`'s `plain_space`): the generator needs the seven as numbers to write, and each list is held to the
/// lexer's by a test.
pub const ODD_SPACES: [u32; 7] = [0x0B, 0x0C, 0x85, 0x200E, 0x200F, 0x2028, 0x2029];

/// Characters for strings and chars: ASCII, Latin-1, a CJK ideograph and an astral emoji, as numbers.
const CHARS: [u32; 12] = [0x61, 0x5A, 0x20, 0x2C, 0x29, 0x3A, 0x5B, 0xE9, 0xDF, 0x6F22, 0x1F600, 0x23];

/// A seeded generator of `(zoo type, text)` cases.
pub struct Gen {
    state: u64,
    /// Whether `written` counts: a `ScanGen`'s value writer counts nothing.
    counts: bool,
    /// The productions the kept cases wrote, by docs/SPEC.md id: what was written, not what a decoder read.
    pub written: BTreeMap<&'static str, u64>,
    /// The productions the case being drawn has written so far.
    pending: Vec<&'static str>,
}

/// A seeded generator of the texts the scan's checks read: `file`, `part_list` and `raw_name_part`, each marking what
/// it writes. Its values and use lines come from a `Gen` of its own, drawn from the same seed, which counts nothing.
pub struct ScanGen {
    values: Gen,
    /// What the last `file` wrote outside the byte scanner's subset (`FILE_MARKS`), once for each time it wrote it.
    pub file_marks: Vec<&'static str>,
    /// What the last `part_list` wrote (`PART_MARKS`), once for each time it wrote it.
    pub part_marks: Vec<&'static str>,
    /// What the last `raw_name_part` wrote (`NAME_MARKS` and `NAME_REFUSED`), once for each time it wrote it.
    pub name_marks: Vec<&'static str>,
}

/// Each thing `ScanGen::raw_name_part` writes that RON 0.10.1 reads: the differential's `the_names_agree_with_ron` must
/// compare a part holding each.
pub const NAME_MARKS: [&str; 7] = [
    "ASCII",
    "dot, plus or minus",
    "combining mark",
    "other ident_like",
    "odd space after the name",
    "odd space first",
    "comment",
];

/// What `ScanGen::raw_name_part` writes that RON 0.10.1 refuses in a name (an `ident_like` character outside
/// XID_Continue, an odd space inside the name, nothing after `r#`): `name_of` must not panic on it, and nothing is
/// compared.
pub const NAME_REFUSED: [&str; 3] = ["not XID", "odd space inside", "empty"];

/// A raw identifier's name characters for `ScanGen::raw_name_part`, each with its mark, as numbers: ASCII; `.`, `+`,
/// `-`; combining marks U+0301, U+0306, U+0308; other `ident_like` characters RON reads into a name (U+00E9, U+00B7
/// MIDDLE DOT and U+203F UNDERTIE, which are no `is_alphanumeric`, U+0660, U+6F22); and `ident_like` ones RON does not
/// (U+20AC, U+00AD SOFT HYPHEN).
const NAME_CHARS: [(&str, &[u32]); 5] = [
    ("ASCII", &[0x61, 0x5A, 0x30, 0x39, 0x5F]),
    ("dot, plus or minus", &[0x2E, 0x2B, 0x2D]),
    ("combining mark", &[0x301, 0x306, 0x308]),
    ("other ident_like", &[0xE9, 0xB7, 0x203F, 0x660, 0x6F22]),
    ("not XID", &[0x20AC, 0xAD]),
];

/// Each thing `ScanGen::part_list` writes, as it marks it: where a form the lexer refuses stands, which form it is, and
/// the trivia around a part. The differential's `the_ends_agree_with_ron` must compare a list holding each.
pub const PART_MARKS: [&str; 15] = [
    "after a colon",
    "after an odd space",
    "after an open bracket",
    "after a comma",
    "first token",
    "raw string",
    "raw string with hashes",
    "raw byte string",
    "byte string",
    "byte char",
    "raw identifier",
    "odd space first",
    "odd space last",
    "comment between",
    "trailing comma",
];

/// Each thing `ScanGen::file` writes outside the byte scanner's subset (`scofflaw`'s `fast.rs`), as it marks it: each
/// must make the scanner hand a file over when it is the only one the file holds, which the differential checks. Every
/// other thing a file holds is inside the subset, so a file holding one of these alone is handed over by it: a value a
/// part or an overwrite holds is the end-finder's whatever it holds, and one the end-finder does not end at its own end
/// is marked (`"unclosed part"`).
pub const FILE_MARKS: [&str; 13] = [
    "comment",
    "odd space",
    "escaped string",
    "non-ASCII string",
    "named entry",
    "uses",
    "doubled field",
    "unknown field",
    "no id",
    "bad bool",
    "stray comma",
    "cut",
    "unclosed part",
];

impl Gen {
    pub fn new(seed: u64) -> Self {
        Self { state: seed, counts: true, written: BTreeMap::new(), pending: Vec::new() }
    }

    /// SplitMix64.
    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }

    fn hit(&mut self, id: &'static str) {
        if self.counts {
            self.pending.push(id);
        }
    }

    /// One case: a zoo type's name and a text for it, at most `MAX_INPUT` bytes.
    pub fn case(&mut self) -> (String, String) {
        loop {
            self.pending.clear();
            let (ty, mut text) = self.typed();
            if self.one_in(8) {
                text = self.mutate(&text);
            }
            if self.one_in(40) {
                text = format!("{}{text}", self.extension());
            }
            if text.len() <= MAX_INPUT {
                self.hit("P-text");
                self.hit("P-value");
                if text.contains('\n') {
                    self.hit("P-span-position");
                }
                for id in self.pending.drain(..) {
                    *self.written.entry(id).or_insert(0) += 1;
                }
                return (ty.to_string(), text);
            }
        }
    }

    // ---- skip ----

    /// Whitespace and comments between tokens, most often none.
    fn trivia(&mut self) -> String {
        match self.below(16) {
            0..=8 => String::new(),
            9 | 10 => {
                self.hit("P-skip");
                self.hit("P-ws-char");
                " ".to_string()
            }
            11 => {
                self.hit("P-skip");
                self.hit("P-ws-char");
                self.pick(&["\n", "\r\n", "\t", "\n  ", " \r\n\t"]).to_string()
            }
            12 => {
                self.hit("P-skip");
                self.hit("P-line-comment");
                self.pick(&["// c\n", "//\n", "// inf ( \" 0x1\n", "/// doc\r\n"]).to_string()
            }
            13 => {
                self.hit("P-skip");
                self.hit("P-block-comment");
                self.pick(&["/* c */", "/**/", "/* a /* nested */ b */", "/* ) ] } \" ' */", "/*\n*/"])
                    .to_string()
            }
            14 => {
                self.hit("P-skip");
                self.hit("P-ws-char");
                self.hit("P-block-comment");
                format!(" /* {} */ ", self.pick(&["x", "é", "*", "/"]))
            }
            _ => {
                if self.one_in(3) {
                    // A departure: an odd space between tokens.
                    let c = char::from_u32(self.pick(&ODD_SPACES)).unwrap_or(' ');
                    c.to_string()
                } else {
                    self.hit("P-skip");
                    self.hit("P-ws-char");
                    "  ".to_string()
                }
            }
        }
    }

    // ---- scalars ----

    fn ident(&mut self, word: &str) -> String {
        self.hit("P-ident");
        word.to_string()
    }

    fn bool_text(&mut self) -> String {
        self.hit("P-bool");
        self.pick(&["true", "false", "true", "false", "True", "tru"]).to_string()
    }

    /// An integer for a type holding `min..=max`: edges, one past each, zero, `-0`, any in range; decimal or hex; now
    /// and then a departure.
    fn int_text(&mut self, min: i128, max: i128) -> String {
        if self.one_in(14) {
            return self.int_departure();
        }
        let span = (max - min) as u128 + 1;
        let v: i128 = match self.below(9) {
            0 => min,
            1 => max,
            2 => min - 1,
            3 => max + 1,
            4 => 0,
            5 => self.below(10) as i128,
            6 => -(self.below(130) as i128),
            _ => min + (u128::from(self.next()) % span) as i128,
        };
        if v >= 0 && self.one_in(5) {
            self.hit("P-int-hex");
            self.hit("P-hex-run");
            let digits = if self.one_in(2) { format!("{v:X}") } else { format!("{v:x}") };
            if self.one_in(5) {
                self.hit("P-sign");
                return format!("{}0x{digits}", self.pick(&["-", "+"]));
            }
            return format!("0x{digits}");
        }
        self.hit("P-int-dec");
        self.hit("P-int-part");
        if v == 0 && self.one_in(3) {
            self.hit("P-sign");
            return "-0".to_string();
        }
        if v < 0 {
            self.hit("P-sign");
        } else if self.one_in(12) {
            self.hit("P-sign");
            return format!("+{v}");
        }
        v.to_string()
    }

    fn int_departure(&mut self) -> String {
        self.pick(&["0b101", "0o17", "1i32", "7u8", "1_000", "007", "b'a'", "0x", "-", "1e3", "0B1"])
            .to_string()
    }

    fn float_text(&mut self) -> String {
        if self.one_in(10) {
            return self
                .pick(&[
                    "inf", "-inf", "+inf", "NaN", "-NaN", "inff32", "NaNf64", ".5", "5.", "-.5", "1.e3",
                    "1.5f32", "1_0.5", "00.5", "1e", "1e+", "0x1p3",
                ])
                .to_string();
        }
        self.hit("P-float");
        self.hit("P-int-part");
        let mut text = String::new();
        if self.one_in(3) {
            self.hit("P-sign");
            text.push_str(self.pick(&["-", "-", "+"]));
        }
        text.push_str(self.pick(&[
            "0",
            "1",
            "3",
            "12",
            "340282356779733661637539395458142568448",
            "9007199254740993",
        ]));
        if !self.one_in(4) {
            self.hit("P-digit-run");
            text.push('.');
            text.push_str(self.pick(&[
                "0",
                "5",
                "25",
                "0000001788139343261718749",
                "1",
                "000000000000000000001",
            ]));
        }
        if self.one_in(3) {
            self.hit("P-exponent");
            self.hit("P-digit-run");
            text.push(self.pick(&['e', 'E']));
            if self.one_in(2) {
                self.hit("P-sign");
                text.push(self.pick(&['-', '+']));
            }
            text.push_str(self.pick(&["0", "3", "38", "39", "308", "400", "45", "46", "324"]));
        }
        text
    }

    fn some_char(&mut self) -> char {
        char::from_u32(self.pick(&CHARS)).unwrap_or('a')
    }

    fn string_text(&mut self) -> String {
        if self.one_in(10) {
            return self
                .pick(&[
                    "r\"x\"",
                    "r#\"a\"b\"#",
                    "b\"hi\"",
                    "br\"hi\"",
                    "\"\\x41\"",
                    "\"\\u{D800}\"",
                    "\"\\u{110000}\"",
                    "\"\\q\"",
                    "\"open",
                    "\"\\u{}\"",
                ])
                .to_string();
        }
        self.hit("P-string");
        let mut text = String::from("\"");
        for _ in 0..self.below(6) {
            match self.below(8) {
                0 => {
                    self.hit("P-string-escape");
                    text.push_str(self.pick(&["\\n", "\\t", "\\\\", "\\\"", "\\'", "\\0", "\\r", "\\/"]));
                }
                1 => {
                    self.hit("P-string-escape");
                    self.hit("P-unicode-escape");
                    text.push_str(self.pick(&["\\u{41}", "\\u{e9}", "\\u{1F600}", "\\u{0}", "\\u{10FFFF}"]));
                }
                2 => {
                    self.hit("P-string-char");
                    text.push('\n');
                }
                _ => {
                    self.hit("P-string-char");
                    let c = self.some_char();
                    text.push(c);
                }
            }
        }
        text.push('"');
        text
    }

    fn char_text(&mut self) -> String {
        if self.one_in(8) {
            return self.pick(&["'''", "'\\x41'", "b'a'", "''", "'ab'", "'\\u{D800}'"]).to_string();
        }
        self.hit("P-char");
        match self.below(4) {
            0 => {
                self.hit("P-string-escape");
                format!("'{}'", self.pick(&["\\n", "\\'", "\\\\", "\\\"", "\\0"]))
            }
            1 => {
                self.hit("P-string-escape");
                self.hit("P-unicode-escape");
                format!("'{}'", self.pick(&["\\u{41}", "\\u{1F600}", "\\u{e9}"]))
            }
            _ => {
                let c = self.some_char();
                format!("'{c}'")
            }
        }
    }

    // ---- compounds ----

    /// `open`, the items with commas and an optional trailing comma, `close`.
    fn bracketed(&mut self, open: char, items: Vec<String>, close: char) -> String {
        self.hit("P-elements");
        let mut text = String::new();
        text.push(open);
        text.push_str(&self.trivia());
        let n = items.len();
        for (at, item) in items.into_iter().enumerate() {
            text.push_str(&item);
            text.push_str(&self.trivia());
            if at + 1 < n || self.one_in(3) {
                text.push(',');
                text.push_str(&self.trivia());
            }
        }
        text.push(close);
        text
    }

    fn list(&mut self, items: Vec<String>) -> String {
        self.hit("P-list");
        self.bracketed('[', items, ']')
    }

    fn tuple(&mut self, items: Vec<String>) -> String {
        self.hit("P-tuple");
        self.bracketed('(', items, ')')
    }

    fn map(&mut self, entries: Vec<(String, String)>) -> String {
        self.hit("P-map");
        let items = entries
            .into_iter()
            .map(|(k, v)| {
                self.hit("P-map-entry");
                let (a, b) = (self.trivia(), self.trivia());
                format!("{k}{a}:{b}{v}")
            })
            .collect();
        self.bracketed('{', items, '}')
    }

    /// A struct's `(field: value, ..)`, the fields shuffled, one dropped or doubled or a stranger added now and then.
    fn fields(&mut self, mut fields: Vec<(&str, String)>) -> String {
        self.hit("P-struct");
        for at in (1..fields.len()).rev() {
            let other = self.below(at + 1);
            fields.swap(at, other);
        }
        match self.below(14) {
            0 if !fields.is_empty() => {
                let at = self.below(fields.len());
                fields.remove(at);
            }
            1 if !fields.is_empty() => {
                let at = self.below(fields.len());
                let again = fields[at].clone();
                fields.push(again);
            }
            2 => {
                let value = self.any(2);
                let name = self.pick(&["extra", "_x", "type", "r#type", "\u{e9}t\u{e9}", "a1"]);
                fields.push((name, value));
            }
            _ => {}
        }
        let items = fields
            .into_iter()
            .map(|(name, value)| {
                self.hit("P-field");
                let name = self.ident(name);
                let (a, b) = (self.trivia(), self.trivia());
                format!("{name}{a}:{b}{value}")
            })
            .collect();
        self.bracketed('(', items, ')')
    }

    /// A name before a struct or a tuple: the type's own, now and then a wrong one or none.
    fn name(&mut self, own: &str, wrong: &str) -> String {
        match self.below(6) {
            0 => String::new(),
            1 => {
                self.hit("P-struct-name-check");
                self.ident(wrong)
            }
            _ => {
                self.hit("P-struct-name-check");
                self.ident(own)
            }
        }
    }

    fn named_struct(&mut self, own: &str, wrong: &str, fields: Vec<(&str, String)>) -> String {
        let name = self.name(own, wrong);
        let body = self.fields(fields);
        if name.is_empty() {
            return body;
        }
        self.hit("P-named-struct");
        let gap = self.trivia();
        format!("{name}{gap}{body}")
    }

    fn tuple_struct(&mut self, own: &str, wrong: &str, items: Vec<String>) -> String {
        self.hit("P-tuple-struct");
        let name = self.name(own, wrong);
        let body = self.tuple(items);
        if name.is_empty() {
            return body;
        }
        self.hit("P-named-tuple");
        // A gap between the name and `(` is refused (P-tuple-struct); write one now and then.
        let gap = if self.one_in(8) { self.pick(&[" ", "/**/"]).to_string() } else { String::new() };
        format!("{name}{gap}{body}")
    }

    fn newtype(&mut self, own: &str, wrong: &str, inner: String) -> String {
        self.hit("P-newtype-struct");
        let name = self.name(own, wrong);
        let (a, b, c) = (self.trivia(), self.trivia(), self.trivia());
        let comma = if self.one_in(4) { "," } else { "" };
        format!("{name}{a}({b}{inner}{c}{comma})")
    }

    fn some(&mut self, inner: String) -> String {
        self.hit("P-some");
        let (a, b, c) = (self.trivia(), self.trivia(), self.trivia());
        format!("Some{a}({b}{inner}{c})")
    }

    fn none(&mut self) -> String {
        self.hit("P-none");
        "None".to_string()
    }

    fn i32_text(&mut self) -> String {
        self.int_text(i128::from(i32::MIN), i128::from(i32::MAX))
    }

    fn i64_text(&mut self) -> String {
        self.int_text(i128::from(i64::MIN), i128::from(i64::MAX))
    }

    fn opt_i32(&mut self) -> String {
        match self.below(5) {
            0 => self.none(),
            1 => self.i32_text(),
            _ => {
                let inner = self.i32_text();
                self.some(inner)
            }
        }
    }

    fn strings(&mut self, most: usize) -> String {
        let items = (0..self.below(most + 1)).map(|_| self.string_text()).collect();
        self.list(items)
    }

    /// Any value of the untyped read, `budget` levels deep at most.
    fn any(&mut self, budget: usize) -> String {
        let leaf = budget == 0 || self.one_in(3);
        if leaf {
            return match self.below(10) {
                0 => self.bool_text(),
                1 => self.i64_text(),
                2 => self.int_text(0, i128::from(u64::MAX)),
                3 => self.float_text(),
                4 => self.char_text(),
                5 | 6 => self.string_text(),
                7 => self.none(),
                8 => {
                    self.hit("P-unit");
                    "()".to_string()
                }
                _ => {
                    let word = self.pick(&["Calm", "Inventory", "x", "_", "inf", "NaN", "True", "None2"]);
                    self.ident(word)
                }
            };
        }
        let down = budget - 1;
        match self.below(7) {
            0 => {
                let items = (0..self.below(4)).map(|_| self.any(down)).collect();
                self.list(items)
            }
            1 => {
                let items = (0..self.below(4)).map(|_| self.any(down)).collect();
                self.tuple(items)
            }
            2 => {
                let entries = (0..self.below(3)).map(|_| (self.any(0), self.any(down))).collect();
                self.map(entries)
            }
            3 => {
                let a = self.any(down);
                let b = self.any(down);
                let fields = vec![("a", a), ("b", b)];
                self.named_struct("Rec", "Rec", fields)
            }
            4 => {
                let items = (0..1 + self.below(3)).map(|_| self.any(down)).collect();
                self.tuple_struct("Pair", "Pair", items)
            }
            5 => {
                let inner = self.any(down);
                self.some(inner)
            }
            _ => {
                let a = self.any(down);
                let fields = vec![("a", a)];
                self.fields(fields)
            }
        }
    }

    /// Brackets nested near the depth limit (P-depth-limit), a value at the bottom.
    fn deep(&mut self) -> String {
        self.hit("P-depth-limit");
        let levels =
            self.pick(&[DEPTH - 8, DEPTH - 2, DEPTH - 1, DEPTH, DEPTH, DEPTH + 1, DEPTH + 1, DEPTH + 2, 200]);
        let opens: Vec<char> = (0..levels).map(|_| self.pick(&['[', '[', '(', '{'])).collect();
        let mut text = String::new();
        for &open in &opens {
            text.push(open);
            if open == '{' {
                text.push_str("1:");
            }
        }
        text.push('1');
        for &open in opens.iter().rev() {
            text.push(match open {
                '[' => ']',
                '(' => ')',
                _ => '}',
            });
        }
        text
    }

    fn shape(&mut self) -> String {
        match self.below(5) {
            0 => {
                self.hit("P-enum-unit");
                let word = self.pick(&["Dot", "Dot", "Circle", "Dott"]);
                self.ident(word)
            }
            1 => {
                self.hit("P-enum-newtype");
                let inner = self.i32_text();
                let (a, b) = (self.trivia(), self.trivia());
                format!("Circle{a}({b}{inner})")
            }
            2 => {
                self.hit("P-enum-tuple");
                let items = vec![self.i32_text(), self.i32_text()];
                let body = self.tuple(items);
                format!("Rect{body}")
            }
            3 => {
                self.hit("P-enum-struct");
                let fields = vec![("a", self.i32_text()), ("b", self.i32_text())];
                let body = self.fields(fields);
                format!("Tri{body}")
            }
            _ => {
                // A variant read with the wrong body.
                let word = self.pick(&["Dot()", "Circle", "Rect(1)", "Tri(1, 2)", "Dot(a: 1)", "\u{e9}"]);
                word.to_string()
            }
        }
    }

    fn rule(&mut self) -> String {
        if self.one_in(2) {
            self.hit("P-rule-add");
            let cap = self.i64_text();
            let fields = vec![("cap", cap)];
            let body = self.fields(fields);
            format!("Add{body}")
        } else {
            self.hit("P-rule-step");
            let ladder = self.strings(4);
            let neutral = self.string_text();
            let fields = vec![("ladder", ladder), ("neutral", neutral)];
            let body = self.fields(fields);
            format!("Step{body}")
        }
    }

    fn stack_line(&mut self) -> String {
        self.hit("P-stack-rule");
        let fields = vec![("part", self.string_text()), ("field", self.string_text()), ("rule", self.rule())];
        self.named_struct("StackRule", "Stack", fields)
    }

    fn part_values(&mut self) -> String {
        let items = (0..self.below(3))
            .map(|_| {
                self.hit("P-part-value");
                self.any(3)
            })
            .collect();
        self.list(items)
    }

    fn use_line(&mut self) -> String {
        self.hit("P-use-entry");
        let fields = vec![("verb", self.string_text()), ("do", self.part_values())];
        self.named_struct("UseEntry", "Use", fields)
    }

    fn entry(&mut self) -> String {
        self.hit("P-entry");
        let mut fields = vec![("id", self.string_text())];
        let optional: [&str; 7] = ["from", "abstract", "with", "parts", "overwrites", "drop", "uses"];
        for name in optional {
            if self.one_in(2) {
                continue;
            }
            self.hit("P-entry-field");
            let value = match name {
                "from" => self.string_text(),
                "abstract" => self.bool_text(),
                "with" | "drop" => self.strings(3),
                "parts" | "overwrites" => self.part_values(),
                _ => {
                    let items = (0..self.below(3)).map(|_| self.use_line()).collect();
                    self.list(items)
                }
            };
            fields.push((name, value));
        }
        self.named_struct("Entry", "Entri", fields)
    }

    /// A zoo type and a text for it: each of the zoo's `TYPES` alike, and `Any` twice as often (one draw more, past the
    /// list's end), the untyped read the file grammar's parts take.
    fn typed(&mut self) -> (&'static str, String) {
        let ty = TYPES.get(self.below(TYPES.len() + 1)).copied().unwrap_or("Any");
        let (a, b) = (self.trivia(), self.trivia());
        let body = match ty {
            "bool" => self.bool_text(),
            "i8" => self.int_text(i128::from(i8::MIN), i128::from(i8::MAX)),
            "i16" => self.int_text(i128::from(i16::MIN), i128::from(i16::MAX)),
            "i32" => self.i32_text(),
            "i64" => self.i64_text(),
            "u8" => self.int_text(0, i128::from(u8::MAX)),
            "u16" => self.int_text(0, i128::from(u16::MAX)),
            "u32" => self.int_text(0, i128::from(u32::MAX)),
            "u64" => self.int_text(0, i128::from(u64::MAX)),
            "f32" | "f64" => {
                if self.one_in(4) {
                    self.i64_text()
                } else {
                    self.float_text()
                }
            }
            "char" => self.char_text(),
            "String" => self.string_text(),
            "OptI32" => self.opt_i32(),
            "Unit" => match self.below(4) {
                0 => "( )".to_string(),
                1 => "Unit".to_string(),
                _ => {
                    self.hit("P-unit");
                    "()".to_string()
                }
            },
            "Inventory" | "Marked" => {
                let own = if ty == "Inventory" { "Inventory" } else { "Marker" };
                match self.below(6) {
                    0 => {
                        self.hit("P-unit");
                        "()".to_string()
                    }
                    1 => format!("{own}()"),
                    2 => {
                        self.hit("P-struct-name-check");
                        self.ident("Marked")
                    }
                    _ => {
                        self.hit("P-unit-struct-word");
                        self.ident(own)
                    }
                }
            }
            "Label" => {
                let inner = self.string_text();
                self.newtype("Label", "Labels", inner)
            }
            "Tagged1" => {
                let inner = self.i32_text();
                self.newtype("Tag", "Tagged1", inner)
            }
            "Single" => {
                let items = vec![self.i32_text()];
                self.tuple(items)
            }
            "Pair" => {
                let items = vec![self.i32_text(), self.string_text()];
                self.tuple(items)
            }
            "Point" => {
                let items = (0..2 + usize::from(self.one_in(8))).map(|_| self.i32_text()).collect();
                self.tuple_struct("Point", "Pointe", items)
            }
            "Strict" | "MeleePart" => {
                let fields = vec![("bonus", self.i64_text()), ("sides", self.i64_text())];
                let own = if ty == "Strict" { "Strict" } else { "Melee" };
                self.named_struct(own, "Melle", fields)
            }
            "Lax" => {
                let fields = vec![("a", self.i32_text()), ("b", self.string_text())];
                self.named_struct("Lax", "Lux", fields)
            }
            "Defaults" => {
                let mut fields = vec![("a", self.i32_text())];
                if self.one_in(2) {
                    fields.push(("b", self.i32_text()));
                }
                if self.one_in(2) {
                    let c = if self.one_in(3) {
                        self.none()
                    } else {
                        let inner = self.string_text();
                        self.some(inner)
                    };
                    fields.push(("c", c));
                }
                self.named_struct("Defaults", "Default", fields)
            }
            "OptWith" | "OptPlain" => {
                let mut fields = Vec::new();
                if !self.one_in(4) {
                    fields.push(("x", self.opt_i32()));
                }
                if ty == "OptWith" && self.one_in(2) {
                    fields.push(("y", self.i32_text()));
                }
                self.named_struct(ty, "Opt", fields)
            }
            "Renamed" => {
                let mut fields = vec![("type", self.string_text()), ("n2", self.int_text(0, 255))];
                if self.one_in(2) {
                    fields.push(("_u9", self.bool_text()));
                }
                self.named_struct("Renamed", "Rename", fields)
            }
            "Words" => {
                let fields =
                    vec![("true", self.i32_text()), ("None", self.i32_text()), ("Some", self.i32_text())];
                self.named_struct("Words", "Word", fields)
            }
            "Nada" => match self.below(3) {
                0 => "( )".to_string(),
                1 => "Nada()".to_string(),
                _ => self.named_struct("Nada", "Nad", Vec::new()),
            },
            "Boxed" => {
                let fields = vec![("size", self.i32_text())];
                self.named_struct("Crate", "Boxed", fields)
            }
            "Shape" => self.shape(),
            "Odd" => {
                self.hit("P-enum-unit");
                let word = self.pick(&["inf", "NaN", "type", "r#type", "inff32"]);
                self.ident(word)
            }
            "Loose" => match self.below(4) {
                0 => self.i64_text(),
                1 => self.string_text(),
                2 => {
                    let items = vec![self.i64_text(), self.i64_text()];
                    self.tuple(items)
                }
                _ => {
                    let fields = vec![("a", self.i32_text())];
                    self.fields(fields)
                }
            },
            "Inner" => {
                let fields = if self.one_in(2) {
                    vec![("kind", self.pick(&["A", "\"A\"", "B"]).to_string()), ("x", self.i32_text())]
                } else {
                    vec![("kind", self.pick(&["B", "\"B\""]).to_string()), ("y", self.string_text())]
                };
                self.fields(fields)
            }
            "Adjacent" => {
                let fields = if self.one_in(2) {
                    vec![("t", "One".to_string()), ("c", self.i32_text())]
                } else {
                    let p = vec![("p", self.i32_text())];
                    vec![("t", "Two".to_string()), ("c", self.fields(p))]
                };
                self.named_struct("Adjacent", "Adjacent", fields)
            }
            "Flat" | "FlatMap" => {
                let mut entries = vec![("\"name\"".to_string(), self.string_text())];
                if ty == "Flat" {
                    entries.push(("\"bonus\"".to_string(), self.i64_text()));
                    entries.push(("\"sides\"".to_string(), self.i64_text()));
                } else {
                    for _ in 0..self.below(3) {
                        let key = self.string_text();
                        entries.push((key, self.i32_text()));
                    }
                }
                if self.one_in(4) {
                    // The same keys as identifiers: `flatten` wants string keys, so the straight reads refuse.
                    let fields: Vec<(&str, String)> = entries
                        .into_iter()
                        .map(|(k, v)| {
                            let name = match k.as_str() {
                                "\"name\"" => "name",
                                "\"bonus\"" => "bonus",
                                "\"sides\"" => "sides",
                                _ => "k",
                            };
                            (name, v)
                        })
                        .collect();
                    self.fields(fields)
                } else {
                    self.map(entries)
                }
            }
            "VecI32" => {
                let items = (0..self.below(5)).map(|_| self.i32_text()).collect();
                self.list(items)
            }
            "VecStr" => self.strings(4),
            "Grid" => {
                let rows = (0..self.below(3))
                    .map(|_| {
                        let items = (0..self.below(3)).map(|_| self.i32_text()).collect();
                        self.list(items)
                    })
                    .collect();
                self.list(rows)
            }
            "Table" => {
                let entries = (0..self.below(4)).map(|_| (self.string_text(), self.i32_text())).collect();
                self.map(entries)
            }
            "IntMap" => {
                let entries = (0..self.below(4)).map(|_| (self.i32_text(), self.string_text())).collect();
                self.map(entries)
            }
            "Buf" | "Blob" => {
                let inner = match self.below(4) {
                    0 => "\"aGk=\"".to_string(),
                    1 => self.pick(&["b\"hi\"", "r\"aGk=\"", "[256]", "[-1]"]).to_string(),
                    _ => {
                        let items = (0..self.below(4)).map(|_| self.int_text(0, 255)).collect();
                        self.list(items)
                    }
                };
                if ty == "Blob" { self.newtype("Blob", "Blobs", inner) } else { inner }
            }
            "NamePart" => {
                let inner = self.string_text();
                self.newtype("Name", "Nam", inner)
            }
            "SpotPart" => {
                let items = vec![self.i32_text(), self.i32_text()];
                self.tuple_struct("Spot", "Spots", items)
            }
            "Any" | "Skipped" => {
                if self.one_in(12) {
                    self.deep()
                } else {
                    self.any(4)
                }
            }
            "Keeps" => {
                let fields = vec![("keep", self.i32_text()), ("other", self.any(3))];
                self.named_struct("Keeps", "Keep", fields)
            }
            "Rule" => self.rule(),
            "StackLine" => self.stack_line(),
            "StackingFile" => {
                self.hit("P-stacking-file");
                let items = (0..self.below(4)).map(|_| self.stack_line()).collect();
                self.list(items)
            }
            "UseLine" => self.use_line(),
            "EntryLine" => self.entry(),
            "EntryFile" => {
                self.hit("P-file");
                let items = (0..self.below(3)).map(|_| self.entry()).collect();
                self.list(items)
            }
            other => panic!("the zoo's type {other} has no arm in `Gen::typed`: write one"),
        };
        (ty, format!("{a}{body}{b}"))
    }

    /// The text cut, a character dropped, doubled or swapped for a bracket or a quote.
    fn mutate(&mut self, text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        if chars.is_empty() {
            return text.to_string();
        }
        let at = self.below(chars.len());
        let mut out: Vec<char> = chars.clone();
        match self.below(4) {
            0 => out.truncate(at),
            1 => {
                out.remove(at);
            }
            2 => out.insert(at, chars[at]),
            _ => {
                out[at] = self.pick(&['(', ')', '[', ']', '{', '}', ',', ':', '"', '\'', '/', '-', '.', 'e'])
            }
        }
        out.into_iter().collect()
    }

    fn extension(&mut self) -> String {
        self.pick(&[
            "#![enable(implicit_some)]\n",
            "#![enable(unwrap_newtypes)] ",
            "#![enable(unwrap_variant_newtypes)]",
            "#![enable(explicit_struct_names)]\n",
            "#![enable(nonsense)]",
        ])
        .to_string()
    }
}

impl ScanGen {
    pub fn new(seed: u64) -> Self {
        Self {
            values: Gen { counts: false, ..Gen::new(seed) },
            file_marks: Vec::new(),
            part_marks: Vec::new(),
            name_marks: Vec::new(),
        }
    }

    fn below(&mut self, n: usize) -> usize {
        self.values.below(n)
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.values.one_in(n)
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        self.values.pick(items)
    }

    /// A `.scaffold` file for the scan's two paths: an entry list whose parts and overwrites are the
    /// generator's value texts, ids from a small set, mixed trivia (CRLF, tabs, now and then a comment or an odd
    /// space), escaped and non-ASCII strings, the named form, `uses`, doubled and unknown fields, trailing commas, a
    /// stray comma, cut at a random character one time in twenty. What it writes outside the byte scanner's subset is
    /// in `file_marks`; it counts no production. At most `MAX_INPUT` bytes.
    pub fn file(&mut self) -> String {
        loop {
            self.file_marks.clear();
            let mut text = self.file_trivia();
            text.push('[');
            let n = self.below(5);
            for at in 0..n {
                text.push_str(&self.file_trivia());
                if self.one_in(30) {
                    self.file_marks.push("stray comma");
                    text.push(',');
                    text.push_str(&self.file_trivia());
                }
                text.push_str(&self.file_entry());
                text.push_str(&self.file_trivia());
                if at + 1 < n || self.one_in(2) {
                    text.push(',');
                }
            }
            text.push_str(&self.file_trivia());
            text.push(']');
            text.push_str(&self.file_trivia());
            if self.one_in(20) {
                let ends: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
                let at = self.pick(&ends);
                text.truncate(at);
                self.file_marks.push("cut");
            }
            if text.len() <= MAX_INPUT {
                return text;
            }
        }
    }

    /// A part's text for the name's check against RON (`ron_names_check`): now and then an odd space and a comment
    /// before it, then `r#`, a name of zero to six characters drawn from `NAME_CHARS` with now and then an odd space
    /// inside, then now and then an odd space, a space or a comment, and `(1)`. What it writes is in `name_marks`; it
    /// counts no production.
    pub fn raw_name_part(&mut self) -> String {
        self.name_marks.clear();
        let mut text = String::new();
        if self.one_in(4) {
            self.name_marks.push("odd space first");
            text.push(self.odd_space());
        }
        if self.one_in(6) {
            self.name_marks.push("comment");
            text.push_str("/* r#x( */ ");
        }
        text.push_str("r#");
        let n = if self.one_in(40) { 0 } else { 1 + self.below(6) };
        if n == 0 {
            self.name_marks.push("empty");
        }
        for _ in 0..n {
            if self.one_in(60) {
                self.name_marks.push("odd space inside");
                text.push(self.odd_space());
            }
            // The refused class is drawn seldom, so most names RON reads.
            let (mark, chars) = NAME_CHARS[if self.one_in(30) { 4 } else { self.below(4) }];
            self.name_marks.push(mark);
            text.push(char::from_u32(self.pick(chars)).unwrap_or('a'));
        }
        match self.below(6) {
            0 => {
                self.name_marks.push("odd space after the name");
                text.push(self.odd_space());
            }
            1 => text.push(' '),
            2 => {
                self.name_marks.push("comment");
                text.push_str("/**/");
            }
            _ => {}
        }
        text.push_str("(1)");
        text
    }

    /// A list of parts for the end-finder's check against RON (`ron_ends_check`): each part holds a form the lexer
    /// refuses (a raw string, a raw byte string, a byte string, a byte char, a raw identifier) straight after `:`, an
    /// odd space, an open bracket or a comma, or as its first token, its body holding what would end the part were it
    /// read as a plain string; an odd space now and then before a part's first token or after its last, comments and
    /// odd spaces around the commas, a trailing comma now and then. Each part but a bare form holds its index, so RON
    /// tells one from another. What it writes is in `part_marks`; it counts no production.
    pub fn part_list(&mut self) -> String {
        self.part_marks.clear();
        let n = 1 + self.below(4);
        let mut text = String::from("[");
        for at in 0..n {
            if self.one_in(4) {
                self.part_marks.push("odd space first");
                text.push(self.odd_space());
            }
            let part = self.part_with_form(at);
            text.push_str(&part);
            if self.one_in(5) {
                self.part_marks.push("odd space last");
                text.push(self.odd_space());
            }
            let last = at + 1 == n;
            if !last || self.one_in(3) {
                if last {
                    self.part_marks.push("trailing comma");
                }
                let before = self.part_trivia();
                text.push_str(&before);
                text.push(',');
                let after = self.part_trivia();
                text.push_str(&after);
            }
        }
        text.push(']');
        text
    }

    /// Trivia around a comma in `part_list`: most often none, a space or a line end, now and then a comment holding a
    /// comma or a closer, or an odd space.
    fn part_trivia(&mut self) -> String {
        match self.below(8) {
            0..=2 => String::new(),
            3 => " ".to_string(),
            4 => "\n  ".to_string(),
            5 => {
                self.part_marks.push("comment between");
                self.pick(&["/* , ) ] */", "// , ]\n", "/* r\" */"]).to_string()
            }
            _ => self.odd_space().to_string(),
        }
    }

    fn odd_space(&mut self) -> char {
        char::from_u32(self.pick(&ODD_SPACES)).unwrap_or(' ')
    }

    /// One part of `part_list`, its index `at`: a form the lexer refuses, placed with no space after `:`, an odd space,
    /// an open bracket or a comma, or standing alone.
    fn part_with_form(&mut self, at: usize) -> String {
        let form = self.refused_form();
        match self.below(7) {
            0 | 1 => {
                self.part_marks.push("after a colon");
                if self.one_in(4) {
                    self.part_marks.push("raw identifier");
                    format!("r#P(r#n: {at}, v:{form})")
                } else {
                    format!("P(n: {at}, v:{form})")
                }
            }
            2 => {
                self.part_marks.push("after an odd space");
                format!("P(n: {at}, v:{}{form})", self.odd_space())
            }
            3 => {
                self.part_marks.push("after an open bracket");
                if self.one_in(2) { format!("({form},{at})") } else { format!("{{{form}:{at}}}") }
            }
            4 => {
                self.part_marks.push("after a comma");
                format!("[{at},{form}]")
            }
            _ => {
                self.part_marks.push("first token");
                form
            }
        }
    }

    /// A form the lexer refuses, its body holding a `\` before its closing quote or a quote and a closer inside.
    fn refused_form(&mut self) -> String {
        match self.below(6) {
            0 => {
                self.part_marks.push("raw string");
                format!("r\"{}\"", self.pick(&["x\\", "a,b)", "]}", "", "\\), Evil("]))
            }
            1 => {
                self.part_marks.push("raw string with hashes");
                let body = self.pick(&["x\"),Evil(y:r#\"z", "a\")", "\\\"", "]\",)"]);
                if self.one_in(3) { format!("r##\"{body}\"#)\"##") } else { format!("r#\"{body}\"#") }
            }
            2 => {
                self.part_marks.push("raw byte string");
                if self.one_in(2) {
                    format!("br\"{}\"", self.pick(&["x\\", "a,b)", ""]))
                } else {
                    format!("br#\"{}\"#", self.pick(&["a\")", "\"],"]))
                }
            }
            3 => {
                self.part_marks.push("byte string");
                format!("b\"{}\"", self.pick(&["a\\\")", "x", ",)]"]))
            }
            4 => {
                self.part_marks.push("byte char");
                self.pick(&["b'x'", "b'\\''", "b')'", "b'\"'"]).to_string()
            }
            _ => {
                self.part_marks.push("raw identifier");
                format!("r#{}", self.pick(&["a", "b.c", "x-y", "Some"]))
            }
        }
    }

    /// Trivia between a file's tokens: most often none or the scanner's own, now and then a comment or an odd space.
    fn file_trivia(&mut self) -> String {
        match self.below(40) {
            0..=13 => String::new(),
            14..=23 => " ".to_string(),
            24..=31 => self.pick(&["\n    ", "\r\n", "\r\n\t", "\t", "\n\t\t", " \r\n  "]).to_string(),
            32 | 33 => {
                self.file_marks.push("comment");
                self.pick(&["// c\n", "/* c */", "/**/ ", "/* ) ] \" */"]).to_string()
            }
            34 => {
                self.file_marks.push("odd space");
                char::from_u32(self.pick(&ODD_SPACES)).unwrap_or(' ').to_string()
            }
            _ => "\n".to_string(),
        }
    }

    /// A string for an id, a parent, a mixin or a drop: most often a plain name from a small set.
    fn file_string(&mut self) -> String {
        match self.below(24) {
            0 => {
                self.file_marks.push("escaped string");
                self.pick(&["\"a\\\"b\"", "\"\\u{61}\"", "\"t\\n\"", "\"\\\\\""]).to_string()
            }
            1 => {
                self.file_marks.push("non-ASCII string");
                self.pick(&["\"caf\u{e9}\"", "\"t\u{2603}\"", "\"\u{1F600}\"", "\"a\tb\""]).to_string()
            }
            _ => format!("{:?}", self.pick(&["a", "b", "c", "t0", "t1", "thing_1", "", "x y", "a-b.c"])),
        }
    }

    fn file_strings(&mut self) -> String {
        let items: Vec<String> = (0..self.below(3)).map(|_| self.file_string()).collect();
        self.file_list(items)
    }

    /// `[`, the items with commas between and one after the last now and then, `]`, trivia anywhere.
    fn file_list(&mut self, items: Vec<String>) -> String {
        let mut text = String::from("[");
        let n = items.len();
        for (at, item) in items.into_iter().enumerate() {
            text.push_str(&self.file_trivia());
            text.push_str(&item);
            text.push_str(&self.file_trivia());
            if at + 1 < n || self.one_in(3) {
                text.push(',');
            }
        }
        text.push_str(&self.file_trivia());
        text.push(']');
        text
    }

    /// A part or an overwrite: most often the bench's `Name(n: 3)` or a `Label("..")`, else any value of the untyped
    /// read, which may be a departure or have no end: marked `"unclosed part"` where the end-finder, from its first
    /// byte, does not end it at its last.
    fn file_value(&mut self) -> String {
        match self.below(6) {
            0 => format!("{}(n: {})", self.pick(&["Hp", "Speed", "Armor", "Weight"]), self.below(1000)),
            1 => format!("Label({:?})", self.pick(&["thing 1", "t", "a, b", "\u{e9}t\u{e9}"])),
            _ => {
                let value = self.values.any(3);
                if scofflaw::part_end_for_tests(&value, 0) != Some(value.len()) {
                    self.file_marks.push("unclosed part");
                }
                value
            }
        }
    }

    fn file_values(&mut self) -> String {
        let items: Vec<String> = (0..self.below(4)).map(|_| self.file_value()).collect();
        self.file_list(items)
    }

    /// One entry: its fields shuffled, each optional one now and then, the named form, `uses`, a doubled or unknown
    /// field and a missing id now and then.
    fn file_entry(&mut self) -> String {
        let mut fields: Vec<(&'static str, String)> = Vec::new();
        if self.one_in(30) {
            self.file_marks.push("no id");
        } else {
            fields.push(("id", self.file_string()));
        }
        if self.one_in(2) {
            fields.push(("from", self.file_string()));
        }
        if self.one_in(3) {
            let word = if self.one_in(15) {
                self.file_marks.push("bad bool");
                self.pick(&["truex", "True", "false_", "1"])
            } else {
                self.pick(&["true", "false"])
            };
            fields.push(("abstract", word.to_string()));
        }
        if self.one_in(4) {
            fields.push(("with", self.file_strings()));
        }
        if !self.one_in(3) {
            fields.push(("parts", self.file_values()));
        }
        if self.one_in(4) {
            fields.push(("overwrites", self.file_values()));
        }
        if self.one_in(5) {
            fields.push(("drop", self.file_strings()));
        }
        if self.one_in(25) {
            self.file_marks.push("uses");
            let items = (0..self.below(2)).map(|_| self.values.use_line()).collect();
            fields.push(("uses", self.file_list(items)));
        }
        for at in (1..fields.len()).rev() {
            let other = self.below(at + 1);
            fields.swap(at, other);
        }
        if !fields.is_empty() && self.one_in(30) {
            self.file_marks.push("doubled field");
            let at = self.below(fields.len());
            let again = fields[at].clone();
            fields.push(again);
        }
        if self.one_in(30) {
            self.file_marks.push("unknown field");
            let name = self.pick(&["name", "ID", "parts_", "r#id"]);
            fields.push((name, self.file_string()));
        }
        let mut text = String::new();
        if self.one_in(25) {
            self.file_marks.push("named entry");
            text.push_str("Entry");
        }
        text.push('(');
        let n = fields.len();
        for (at, (name, value)) in fields.into_iter().enumerate() {
            let (a, b, c) = (self.file_trivia(), self.file_trivia(), self.file_trivia());
            text.push_str(&format!("{a}{name}{b}:{c}{value}"));
            if at + 1 < n || self.one_in(3) {
                text.push(',');
            }
        }
        text.push_str(&self.file_trivia());
        text.push(')');
        text
    }
}
