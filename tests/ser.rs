//! The writer (`ser.rs`): every value it writes reads back the same, in each style, and what the reader would refuse it
//! refuses with the path to it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, reason = "tests")]

use std::collections::BTreeMap;

use scofflaw::{Style, Value, WriteErrorKind, from_str, to_string, to_string_pretty, to_string_with};
use serde::{Deserialize, Serialize};

fn styles() -> [Style; 5] {
    [
        Style::compact(),
        Style::line(),
        Style::pretty(),
        Style::pretty().lines_to(1).indent("\t"),
        Style::line().struct_names(false),
    ]
}

/// `value` written in every style reads back equal, and its text reads as a `Value` that writes the same text.
fn round_trip<T>(value: &T)
where
    T: Serialize + for<'de> Deserialize<'de> + PartialEq + std::fmt::Debug,
{
    for style in styles() {
        let text = to_string_with(value, &style).unwrap_or_else(|e| panic!("{value:?} in {style:?}: {e}"));
        let back: T =
            from_str(&text).unwrap_or_else(|e| panic!("{value:?} wrote {text:?}, which reads as: {e}"));
        assert_eq!(&back, value, "{text:?}");
        let tree: Value = from_str(&text).unwrap_or_else(|e| panic!("{text:?} as a Value: {e}"));
        let again = to_string_with(&tree, &style).unwrap();
        let tree_again: Value = from_str(&again).unwrap();
        assert_eq!(tree_again, tree, "{text:?} wrote back as {again:?}");
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Unit;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Label(String);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Point(i32, i32);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct One(i32);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Empty {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename = "true")]
struct Keyword {
    a: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename = "inf")]
struct FloatWord;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Shape {
    Calm,
    Lit(u8),
    Pair(i8, i8),
    Melee { bonus: i64, sides: u32 },
    None,
    Some(bool),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Everything {
    unit: (),
    unit_struct: Unit,
    label: Label,
    point: Point,
    one: One,
    empty: Empty,
    keyword: Keyword,
    float_word: FloatWord,
    tuple: (i32, String, char),
    single: (u8,),
    shapes: Vec<Shape>,
    maybe: Option<Option<i32>>,
    nothing: Option<String>,
    map: BTreeMap<String, Vec<u16>>,
    keyed: BTreeMap<(i32, i32), Shape>,
    bytes: Vec<u8>,
    wide: i64,
    wider: u64,
    #[serde(rename = "type")]
    kind: String,
    _under: bool,
}

fn everything() -> Everything {
    Everything {
        unit: (),
        unit_struct: Unit,
        label: Label("a \"quoted\" \\ label\nwith a line".to_string()),
        point: Point(-3, 4),
        one: One(7),
        empty: Empty {},
        keyword: Keyword { a: 1 },
        float_word: FloatWord,
        tuple: (1, "two".to_string(), '\''),
        single: (9,),
        shapes: vec![
            Shape::Calm,
            Shape::Lit(255),
            Shape::Pair(-128, 127),
            Shape::Melee { bonus: i64::MIN, sides: u32::MAX },
            Shape::None,
            Shape::Some(true),
        ],
        maybe: Some(None),
        nothing: None,
        map: [("a".to_string(), vec![1, 2]), ("".to_string(), vec![])].into_iter().collect(),
        keyed: [((1, 2), Shape::Calm), ((-1, 0), Shape::Lit(0))].into_iter().collect(),
        bytes: vec![0, 1, 254, 255],
        wide: i64::MIN,
        wider: u64::MAX,
        kind: "terrain".to_string(),
        _under: false,
    }
}

#[test]
fn every_shape_reads_back_in_every_style() {
    round_trip(&everything());
}

#[test]
fn the_styles_lay_out_as_documented() {
    let p = Point(1, 2);
    assert_eq!(to_string(&p).unwrap(), "Point(1,2)");
    assert_eq!(to_string_with(&p, &Style::line()).unwrap(), "Point(1, 2)");
    assert_eq!(to_string_with(&p, &Style::line().struct_names(false)).unwrap(), "(1, 2)");
    assert_eq!(to_string_with(&Unit, &Style::line().struct_names(false)).unwrap(), "()");
    assert_eq!(to_string(&Unit).unwrap(), "Unit");
    assert_eq!(to_string(&Keyword { a: 1 }).unwrap(), "(a:1)", "a name that reads as `true` is left off");
    assert_eq!(to_string(&(5u8,)).unwrap(), "(5,)", "a tuple of one keeps its comma");
    assert_eq!(to_string(&Some(Label("x".into()))).unwrap(), r#"Some(Label("x"))"#);
    assert_eq!(to_string(&vec![Shape::Melee { bonus: 2, sides: 6 }]).unwrap(), "[Melee(bonus:2,sides:6)]");
    assert_eq!(to_string(&1.0f64).unwrap(), "1.0");
    assert_eq!(
        to_string_pretty(&vec![vec![1, 2], vec![]]).unwrap(),
        "[\n    [\n        1,\n        2,\n    ],\n    [],\n]"
    );
    assert_eq!(
        to_string_with(&vec![Point(1, 2)], &Style::pretty().lines_to(1)).unwrap(),
        "[\n    Point(1, 2),\n]"
    );
}

#[test]
fn strings_and_chars_escape_what_would_not_read_or_would_print_out_of_order() {
    let text = "tab\t nul\0 bell\u{7} rtl\u{202e} iso\u{2066} quote' é 🦀";
    let written = to_string(&text).unwrap();
    assert_eq!(written, r#""tab\t nul\0 bell\u{7} rtl\u{202e} iso\u{2066} quote' é 🦀""#);
    assert_eq!(from_str::<String>(&written).unwrap(), text);
    for c in ['\'', '"', '\\', '\n', '\u{0}', '\u{9f}', '\u{202a}', 'é', '🦀', ' '] {
        let written = to_string(&c).unwrap();
        assert_eq!(from_str::<char>(&written).unwrap(), c, "{written}");
    }
}

#[test]
fn floats_read_back_to_the_same_bits_at_their_width() {
    let wide = [
        0.0,
        -0.0,
        0.1,
        1.0 / 3.0,
        1e-7,
        1e300,
        -2.5e-308,
        f64::MIN_POSITIVE,
        f64::MAX,
        f64::MIN,
        f64::EPSILON,
        5e-324,
        123_456_789.0,
        1e16,
    ];
    for v in wide {
        let text = to_string(&v).unwrap();
        assert_eq!(from_str::<f64>(&text).unwrap().to_bits(), v.to_bits(), "{text}");
    }
    let narrow = [0.1f32, -0.0, f32::MIN_POSITIVE, f32::MAX, 1e-45, 16_777_217.0, 3.4e38, 0.3];
    for v in narrow {
        let text = to_string(&v).unwrap();
        assert_eq!(from_str::<f32>(&text).unwrap().to_bits(), v.to_bits(), "{text}");
    }
}

#[derive(Debug, Serialize)]
struct Holder {
    things: Vec<Thing>,
}

#[derive(Debug, Serialize)]
struct Thing {
    health: Health,
}

#[derive(Debug, Serialize)]
struct Health {
    hp: f32,
}

#[test]
fn a_non_finite_float_is_refused_with_its_path() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let value = Holder {
            things: vec![Thing { health: Health { hp: 1.0 } }, Thing { health: Health { hp: bad } }],
        };
        let error = to_string(&value).unwrap_err();
        assert_eq!(error.kind, WriteErrorKind::NonFinite);
        assert_eq!(error.path(), ".things[1].health.hp");
        assert!(error.to_string().contains(".things[1].health.hp"), "{error}");
    }
}

#[test]
fn a_number_of_128_bits_is_refused_as_the_reader_refuses_one() {
    assert_eq!(to_string(&1i128).unwrap_err().kind, WriteErrorKind::Wide);
    assert_eq!(to_string(&1u128).unwrap_err().kind, WriteErrorKind::Wide);
    assert!(from_str::<i128>("1").is_err());
}

#[derive(Debug, Serialize)]
struct BadField {
    #[serde(rename = "two words")]
    field: i32,
}

#[derive(Debug, Serialize)]
enum BadVariant {
    #[serde(rename = "Café")]
    Cafe,
}

#[test]
fn a_name_that_is_no_identifier_is_refused() {
    let error = to_string(&BadField { field: 1 }).unwrap_err();
    assert_eq!(error.kind, WriteErrorKind::BadName("two words".to_string()));
    assert_eq!(to_string(&BadVariant::Cafe).unwrap_err().kind, WriteErrorKind::BadName("Café".to_string()));
}

fn nested(depth: usize) -> Value {
    let mut value = Value::Unit;
    for _ in 0..depth {
        value = Value::Seq(vec![value]);
    }
    value
}

#[test]
fn the_writer_stops_where_the_reader_does() {
    // `()` is a bracket too: 127 lists round it make 128 open at once, the reader's most.
    let deepest = to_string(&nested(127)).unwrap();
    assert!(from_str::<Value>(&deepest).is_ok());
    assert_eq!(to_string(&nested(128)).unwrap_err().kind, WriteErrorKind::TooDeep);
    let one_more = format!("[{deepest}]");
    assert!(from_str::<Value>(&one_more).is_err(), "the reader refuses one more as well");
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct WithRaw {
    a: i32,
    kept: scofflaw::Raw,
}

#[test]
fn a_raw_writes_its_text_as_read() {
    let text = "WithRaw(a:1,kept:Melee(bonus: /* two */ 2, sides: \"(\"))";
    let read: WithRaw = from_str(text).unwrap();
    assert_eq!(to_string(&read).unwrap(), text);
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Outer {
    id: u32,
    #[serde(flatten)]
    rest: BTreeMap<String, u32>,
}

#[test]
fn a_flattened_struct_reads_back() {
    let value = Outer { id: 1, rest: [("b".to_string(), 2), ("c".to_string(), 3)].into_iter().collect() };
    let text = to_string(&value).unwrap();
    assert_eq!(text, r#"{"id":1,"b":2,"c":3}"#);
    assert_eq!(from_str::<Outer>(&text).unwrap(), value);
}

#[test]
fn a_value_writes_back_its_text() {
    for text in [
        "Point(x: 1, y: -2.5)",
        "Calm",
        "[Some(\"a\"), None, 'c', true]",
        "{1: Lit(2), \"k\": (a: [])}",
        "Pair(1, (2, 3))",
        "()",
    ] {
        let value: Value = from_str(text).unwrap();
        let written = to_string_with(&value, &Style::line()).unwrap();
        assert_eq!(from_str::<Value>(&written).unwrap(), value, "{text} wrote {written}");
    }
    let value: Value = from_str("Point(x: 1, y: 2)").unwrap();
    assert_eq!(to_string_with(&value, &Style::line()).unwrap(), "Point(x: 1, y: 2)");
}

/// A random tree of every shape, for the round trip below.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Tree {
    Leaf,
    Int(i64),
    Uint(u64),
    Wide(f64),
    Narrow(f32),
    Text(String),
    Letter(char),
    Maybe(Option<Box<Tree>>),
    List(Vec<Tree>),
    Map(BTreeMap<String, Tree>),
    Pair(Box<Tree>, Box<Tree>),
    Node { left: Box<Tree>, right: Option<Box<Tree>>, tag: (u8, bool) },
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn char(&mut self) -> char {
        loop {
            let pick = match self.below(4) {
                0 => self.below(0x80),
                1 => self.below(0x3000),
                2 => 0x2060 + self.below(0x20),
                _ => self.below(0x11_0000),
            };
            if let Some(c) = char::from_u32(u32::try_from(pick).unwrap()) {
                return c;
            }
        }
    }

    fn tree(&mut self, depth: u32) -> Tree {
        let kinds = if depth == 0 { 7 } else { 12 };
        match self.below(kinds) {
            0 => Tree::Leaf,
            1 => Tree::Int(self.next().cast_signed()),
            2 => Tree::Uint(self.next() >> self.below(64)),
            3 => loop {
                let v = f64::from_bits(self.next());
                if v.is_finite() {
                    break Tree::Wide(v);
                }
            },
            4 => loop {
                let v = f32::from_bits(u32::try_from(self.next() >> 32).unwrap());
                if v.is_finite() {
                    break Tree::Narrow(v);
                }
            },
            5 => Tree::Text((0..self.below(8)).map(|_| self.char()).collect()),
            6 => Tree::Letter(self.char()),
            7 => Tree::Maybe((self.below(2) == 0).then(|| Box::new(self.tree(depth - 1)))),
            8 => Tree::List((0..self.below(4)).map(|_| self.tree(depth - 1)).collect()),
            9 => Tree::Map(
                (0..self.below(4))
                    .map(|_| ((0..self.below(4)).map(|_| self.char()).collect(), self.tree(depth - 1)))
                    .collect(),
            ),
            10 => Tree::Pair(Box::new(self.tree(depth - 1)), Box::new(self.tree(depth - 1))),
            _ => Tree::Node {
                left: Box::new(self.tree(depth - 1)),
                right: (self.below(2) == 0).then(|| Box::new(self.tree(depth - 1))),
                tag: (u8::try_from(self.below(256)).unwrap(), self.below(2) == 0),
            },
        }
    }
}

#[test]
fn random_trees_read_back_in_every_style() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..2000 {
        let tree = rng.tree(5);
        for style in styles() {
            let text = to_string_with(&tree, &style).unwrap();
            let back: Tree = from_str(&text).unwrap_or_else(|e| panic!("{tree:?} wrote {text:?}: {e}"));
            // NaN never comes; floats compare by bits through `PartialEq` but for -0.0 == 0.0, so compare texts too.
            assert_eq!(back, tree, "{text:?}");
            assert_eq!(to_string_with(&back, &style).unwrap(), text);
        }
    }
}

mod entries {
    use scofflaw::{
        NewEntry, Parts, Style, WriteErrorKind, differences, part_to_string, read_owned, write_entries,
    };
    use serde::Serialize;

    /// The flattened parts of `id` in `file`.
    fn flattened(file: &str, id: &str) -> Vec<String> {
        let read = read_owned(&Parts::default(), &[("written.scaffold", file)]);
        let line = read
            .get(id)
            .and_then(|entry| entry.line.as_ref().ok())
            .unwrap_or_else(|| panic!("{id} in {file}"));
        line.parts.iter().map(|part| part.text.to_string()).collect()
    }

    #[derive(Serialize)]
    struct Melee {
        bonus: i32,
        sides: u32,
    }

    #[derive(Serialize)]
    struct Name(&'static str);

    #[derive(Serialize)]
    struct Terrain;

    #[derive(Serialize)]
    enum Light {
        Glow(u8),
    }

    #[test]
    fn a_part_is_written_with_its_name_first() {
        let style = Style::line();
        assert_eq!(
            part_to_string(&Melee { bonus: 0, sides: 6 }, &style).unwrap(),
            "Melee(bonus: 0, sides: 6)"
        );
        assert_eq!(part_to_string(&Terrain, &style).unwrap(), "Terrain");
        assert_eq!(part_to_string(&Light::Glow(4), &style).unwrap(), "Glow(4)");
        let nameless = part_to_string(&Melee { bonus: 0, sides: 6 }, &style.struct_names(false)).unwrap_err();
        assert!(matches!(nameless.kind, WriteErrorKind::BadPart(_)), "{nameless}");
        assert!(matches!(part_to_string(&5, &Style::line()).unwrap_err().kind, WriteErrorKind::BadPart(_)));
    }

    #[test]
    fn written_entries_read_back_as_written() {
        let style = Style::line();
        let mut sword = NewEntry::new("sword \"of\" doom");
        sword.parts = vec![
            part_to_string(&Melee { bonus: 0, sides: 6 }, &style).unwrap(),
            part_to_string(&Name("sword"), &style).unwrap(),
            part_to_string(&Terrain, &style).unwrap(),
        ];
        let mut sharp = NewEntry::new("sharp");
        sharp.is_abstract = true;
        sharp.overwrites = vec!["Melee(bonus: 2)".to_string()];
        let mut longsword = NewEntry::new("longsword");
        longsword.from = Some("sword \"of\" doom".to_string());
        longsword.with = vec!["sharp".to_string()];
        longsword.drop = vec!["Terrain".to_string()];
        longsword.parts = vec![r#"Name("longsword")"#.to_string()];
        longsword.overwrites = vec!["Melee(sides: 8)".to_string()];
        let mut file = String::new();
        write_entries(&mut file, [&sword, &sharp, &longsword]).unwrap();
        assert_eq!(
            file,
            concat!(
                "[\n",
                "    (id: \"sword \\\"of\\\" doom\", parts: [Melee(bonus: 0, sides: 6), Name(\"sword\"), Terrain]),\n",
                "    (id: \"sharp\", abstract: true, overwrites: [Melee(bonus: 2)]),\n",
                "    (id: \"longsword\", from: \"sword \\\"of\\\" doom\", with: [\"sharp\"], drop: [\"Terrain\"], ",
                "parts: [Name(\"longsword\")], overwrites: [Melee(sides: 8)]),\n",
                "]\n",
            )
        );
        assert_eq!(flattened(&file, "longsword"), ["Melee(bonus: 2, sides: 8)", "Name(\"longsword\")"]);
    }

    #[test]
    fn a_part_without_a_name_is_refused() {
        let mut entry = NewEntry::new("x");
        entry.parts = vec!["(1, 2)".to_string()];
        let error = scofflaw::write_entry(&mut String::new(), &entry).unwrap_err();
        assert!(matches!(error.kind, WriteErrorKind::BadPart(_)), "{error}");
    }

    /// A child written by `from_parent` flattens to the child's parts, those written whole moved to the end.
    fn check(
        parent: &[&str],
        child: &[&str],
        expect_parts: &[&str],
        expect_overwrites: &[&str],
        expect_drop: &[&str],
    ) {
        let d = differences(parent, child).unwrap();
        assert_eq!(d.parts, expect_parts, "parts");
        assert_eq!(d.overwrites, expect_overwrites, "overwrites");
        assert_eq!(d.drop, expect_drop, "drop");
        let mut kind = NewEntry::new("kind");
        kind.parts = parent.iter().map(|p| (*p).to_string()).collect();
        let thing = NewEntry::from_parent("thing", "kind", parent, child).unwrap();
        let mut file = String::new();
        write_entries(&mut file, [&kind, &thing]).unwrap();
        let got = flattened(&file, "thing");
        // In place: the parent's parts the child keeps, in the parent's order; then those written whole.
        let whole: Vec<&str> = d.parts.iter().map(String::as_str).collect();
        let kept: Vec<&str> = child.iter().copied().filter(|p| !whole.contains(p)).collect();
        let mut want: Vec<String> = Vec::new();
        for p in parent {
            let name = p.split(['(', ' ']).next().unwrap();
            if let Some(k) = kept.iter().find(|k| k.split(['(', ' ']).next().unwrap() == name) {
                want.push((*k).to_string());
            }
        }
        want.extend(whole.iter().map(|p| (*p).to_string()));
        let values = |texts: &[String]| -> Vec<scofflaw::Value> {
            texts.iter().map(|t| scofflaw::from_str(t).unwrap()).collect()
        };
        assert_eq!(values(&got), values(&want), "{file}");
    }

    #[test]
    fn differences_write_the_least_that_flattens_back() {
        check(&["A", "B(1)"], &["A", "B(1)"], &[], &[], &[]);
        check(&["A", "B(1)"], &["A", "B( 1 )"], &[], &[], &[]);
        check(&["A", "B(1)"], &["B(1)"], &[], &[], &["A"]);
        check(&["A"], &["A", "C(x: 1)"], &["C(x: 1)"], &[], &[]);
        check(
            &["Health(hp: 5, max: 5)", "Name(\"orc\")"],
            &["Health(hp: 3, max: 5)", "Name(\"orc\")"],
            &[],
            &["Health(hp: 3)"],
            &[],
        );
        check(&["Light(4, 1.0)"], &["Light(6, 1.0)"], &["Light(6, 1.0)"], &[], &[]);
        check(&["Pos(x: 1, y: 2)"], &["Pos(y: 2, x: 9)"], &["Pos(y: 2, x: 9)"], &[], &[]);
        check(&["Bag(items: [1, 2])"], &["Bag(items: [1, 2, 3])"], &[], &["Bag(items: [1, 2, 3])"], &[]);
        check(&["Lit(On)"], &["Lit"], &["Lit"], &[], &[]);
        check(&["Pos(x: 1)", "Lit"], &["Lit", "Pos(x: 1.0)"], &[], &["Pos(x: 1.0)"], &[]);
    }

    #[test]
    fn a_part_named_twice_is_refused() {
        let error = differences(&["A", "A(1)"], &["A"]).unwrap_err();
        assert!(matches!(error.kind, WriteErrorKind::BadPart(_)), "{error}");
    }
}
