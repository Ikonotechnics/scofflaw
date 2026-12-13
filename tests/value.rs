//! The `Value` tree and `Raw` (the tree and `Raw`).
//!
//! Every zoo type reads through a tree as it reads straight, over every corpus value case: what the straight read
//! takes, the tree gives equal; what it refuses, the tree refuses too, but for the cases `LENIENT` names, each a form
//! the tree does not keep.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::string_slice
)]

mod common;
mod zoo;

use std::collections::BTreeSet;

use common::{header, stem_of, text_of, value_cases};

use serde::Deserialize;
use serde::de::IntoDeserializer;
use serde::de::value::{
    Error as PlainError, F32Deserializer, MapDeserializer, StrDeserializer, UnitDeserializer,
};

use scofflaw::{At, Departure, Error, ErrorKind, Float, Int, Raw, Value, from_str};

struct Straight;

/// An error as the two reads are compared: its kind, since a tree's error stands in the tree, not the text.
fn kind_of(e: &Error) -> String {
    format!("{:?}", e.kind)
}

impl zoo::Decoder for Straight {
    fn decode<T: serde::de::DeserializeOwned>(&self, text: &str) -> Result<T, String> {
        from_str(text).map_err(|e| kind_of(&e))
    }
}

/// Text to a `Value`, then the `Value` to the type.
struct ThroughTree;

impl zoo::Decoder for ThroughTree {
    fn decode<T: serde::de::DeserializeOwned>(&self, text: &str) -> Result<T, String> {
        let value: Value = from_str(text).map_err(|e| kind_of(&e))?;
        T::deserialize(value).map_err(|e| kind_of(&e))
    }
}

/// The corpus value cases the tree takes though the straight read refuses them, each with the form the tree does not
/// keep. The test reads red on a case missing here and on a name here that is no such case.
const LENIENT: &[(&str, &str)] = &[
    (
        "flatten_ident_keys_refused",
        "a struct's field names against a map's string keys: both are `String` keys",
    ),
    ("float_hex_into_float_refused", "an integer's base: `0x10` is the `Int` 16"),
    ("named_tuple_struct_comment_gap_refused", "a gap before a tuple struct's `(`"),
    ("named_tuple_struct_gap_refused", "a gap before a tuple struct's `(`"),
];

/// The corpus value cases the straight read takes and the tree refuses, each with its reason: the one
/// exception (2026-11-20). A tree is read untyped (docs/SPEC.md, InfNan), and there RON reads `inf` and `NaN` as
/// floats, so a tree refuses them by name rather than read them as RON does not. The test reads red on a case missing
/// here and on a name here that is no such case.
const STRICT: &[(&str, &str)] = &[
    ("enum_variant_named_inf", "`inf` untyped is InfNan"),
    ("enum_variant_named_nan", "`NaN` untyped is InfNan"),
];

/// The corpus value cases both reads refuse by unlike kinds, each with why. The test reads red on a case missing here
/// and on a name here that is no such case.
const KINDS_DIFFER: &[(&str, &str)] = &[
    (
        "edge_i64_min_minus_one_refused",
        "the text read refuses the number as NumberRange, the tree's read as no i64",
    ),
    (
        "edge_u64_max_plus_one_refused",
        "the text read refuses the number as NumberRange, the tree's read as no u64",
    ),
    ("enum_newtype_variant_bare_refused", "the text ends where `(` is wanted; the tree holds a bare word"),
    (
        "enum_unit_variant_with_body_refused",
        "the text read meets the `(`; the tree holds a body the variant has none of",
    ),
    (
        "list_comma_only_refused",
        "at the comma the text read wants the element's type, the tree's read any value",
    ),
    (
        "list_double_comma_refused",
        "at the comma the text read wants the element's type, the tree's read any value",
    ),
    ("map_comma_only_refused", "at the comma the text read wants the key's type, the tree's read any value"),
    (
        "map_missing_value_refused",
        "past the key the text read wants the value's type, the tree's read any value",
    ),
    (
        "newtype_two_values_refused",
        "the text read wants `)` after one value; the tree holds a tuple, no newtype",
    ),
    ("some_empty_refused", "in `Some()` the text read wants the inner type, the tree's read any value"),
    ("struct_missing_colon_refused", "the text read wants a field's `:`; the tree reads the text as a tuple"),
    (
        "struct_string_field_name_refused",
        "the text read wants a field name; the tree reads the text as a tuple",
    ),
    (
        "tuple_too_long_refused",
        "the text read wants `)` after two; the tree holds three, more than the type reads",
    ),
    (
        "unit_struct_with_parens_refused",
        "the text read meets the `(`; the tree holds the name with `()`, which the unit read refuses",
    ),
];

#[test]
fn every_zoo_type_reads_through_a_tree_as_it_reads_straight() {
    let reads: Vec<CaseReads> = value_cases()
        .iter()
        .map(|path| {
            let name = stem_of(path);
            let text = text_of(path);
            let ty = header(&text, "type").unwrap_or_else(|| panic!("{name}: no `// type:` header"));
            let straight = zoo::decode_as(&Straight, ty, &text).unwrap();
            let through = zoo::decode_as(&ThroughTree, ty, &text).unwrap();
            CaseReads { name, ty: ty.to_string(), straight, through }
        })
        .collect();
    let by_design = ByDesign { lenient: LENIENT, strict: STRICT, kinds_differ: KINDS_DIFFER };
    let bad = disagreements(&reads, &by_design);
    assert!(bad.is_empty(), "{} disagreements:\n{}", bad.len(), bad.join("\n"));
}

/// A case's two reads, the straight read and the read through a tree, each the value's debug text or the error's kind.
#[derive(Clone)]
struct CaseReads {
    name: String,
    ty: String,
    straight: Result<String, String>,
    through: Result<String, String>,
}

/// The lists that name the cases whose two reads differ by design, each `(name, why)`.
struct ByDesign<'a> {
    lenient: &'a [(&'a str, &'a str)],
    strict: &'a [(&'a str, &'a str)],
    kinds_differ: &'a [(&'a str, &'a str)],
}

/// What is wrong with the two reads of each case against `by_design`, the one judgement of
/// `every_zoo_type_reads_through_a_tree_as_it_reads_straight`: two values must be equal; a value the tree refuses must
/// be named in `STRICT`, one only the tree takes in `LENIENT`, two refusals of unlike kinds in `KINDS_DIFFER`; and each
/// name a list holds must be such a case.
fn disagreements(reads: &[CaseReads], by_design: &ByDesign<'_>) -> Vec<String> {
    let names = |list: &[(&str, &str)]| -> BTreeSet<String> {
        list.iter().map(|(name, _)| (*name).to_string()).collect()
    };
    let (strict_listed, differ_listed) = (names(by_design.strict), names(by_design.kinds_differ));
    let mut bad = Vec::new();
    let mut lenient = BTreeSet::new();
    let mut strict = BTreeSet::new();
    let mut differ = BTreeSet::new();
    for CaseReads { name, ty, straight, through } in reads {
        match (straight, through) {
            (Ok(a), Ok(b)) if a == b => {}
            (Ok(_), Err(_)) if strict_listed.contains(name) => {
                strict.insert(name.clone());
            }
            (Ok(_), _) => {
                bad.push(format!("{name} ({ty}): straight {straight:?}, through a tree {through:?}"))
            }
            (Err(_), Ok(_)) => {
                lenient.insert(name.clone());
            }
            (Err(a), Err(b)) if a == b => {}
            (Err(_), Err(_)) if differ_listed.contains(name) => {
                differ.insert(name.clone());
            }
            (Err(_), Err(_)) => bad.push(format!(
                "{name} ({ty}): refused straight as {straight:?}, through a tree as {through:?}, and KINDS_DIFFER \
                 does not name it"
            )),
        }
    }
    let listed = names(by_design.lenient);
    for name in lenient.difference(&listed) {
        bad.push(format!(
            "{name}: the tree takes it and the straight read refuses it, and LENIENT does not name it"
        ));
    }
    for name in listed.difference(&lenient) {
        bad.push(format!(
            "{name}: LENIENT names it, but the tree does not take what the straight read refuses"
        ));
    }
    for name in differ_listed.difference(&differ) {
        bad.push(format!(
            "{name}: KINDS_DIFFER names it, but the two reads do not refuse it by unlike kinds"
        ));
    }
    for name in strict_listed.difference(&strict) {
        bad.push(format!(
            "{name}: STRICT names it, but the tree does not refuse what the straight read takes"
        ));
    }
    bad
}

/// The witnesses for `disagreements`, one an arm, through its one implementation: each case below is built to trip one
/// arm and is reported alone, by that arm's words, and the cases each list names read clean.
#[test]
fn each_disagreement_arm_fires() {
    let case = |name: &str, straight: Result<&str, &str>, through: Result<&str, &str>| -> CaseReads {
        let own = |r: Result<&str, &str>| r.map(str::to_string).map_err(str::to_string);
        CaseReads {
            name: name.to_string(),
            ty: "T".to_string(),
            straight: own(straight),
            through: own(through),
        }
    };
    let by_design = ByDesign {
        lenient: &[("lenient", "why")],
        strict: &[("strict", "why")],
        kinds_differ: &[("differ", "why")],
    };
    let clean = [
        case("equal", Ok("1"), Ok("1")),
        case("same kind", Err("Eof"), Err("Eof")),
        case("lenient", Err("Eof"), Ok("1")),
        case("strict", Ok("1"), Err("InfNan")),
        case("differ", Err("Eof"), Err("NumberRange")),
    ];
    assert_eq!(disagreements(&clean, &by_design), Vec::<String>::new(), "each list's case");
    let one_red = |planted: CaseReads, words: &str| {
        let mut reads = clean.to_vec();
        reads.push(planted);
        let bad = disagreements(&reads, &by_design);
        assert!(bad.len() == 1 && bad[0].contains(words), "{words}: {bad:?}");
    };
    one_red(case("unequal", Ok("1"), Ok("2")), "unequal (T): straight");
    one_red(case("tree refuses", Ok("1"), Err("InfNan")), "tree refuses (T): straight");
    one_red(case("tree takes", Err("Eof"), Ok("1")), "tree takes: the tree takes it");
    one_red(case("kinds", Err("Eof"), Err("NumberRange")), "KINDS_DIFFER does not name it");
    // A name a list holds that is no such case, one a list.
    let without =
        |name: &str| -> Vec<CaseReads> { clean.iter().filter(|r| r.name != name).cloned().collect() };
    for (name, words) in [
        ("lenient", "lenient: LENIENT names it"),
        ("strict", "strict: STRICT names it"),
        ("differ", "differ: KINDS_DIFFER names it"),
    ] {
        let bad = disagreements(&without(name), &by_design);
        assert!(bad.len() == 1 && bad[0].contains(words), "{words}: {bad:?}");
    }
}

fn int(v: i64) -> Value {
    Value::Int(Int::from(v))
}

fn string(s: &str) -> Value {
    Value::String(s.to_string())
}

fn named(name: &str, body: Value) -> Value {
    Value::Named(name.to_string(), Box::new(body))
}

#[test]
fn a_tree_keeps_names_and_forms() {
    let read = |text: &str| from_str::<Value>(text).unwrap();
    assert_eq!(
        read("Point(x: 1, y: Some(-2))"),
        named(
            "Point",
            Value::Map(vec![(string("x"), int(1)), (string("y"), Value::Option(Some(Box::new(int(-2))))),])
        )
    );
    assert_eq!(read("Calm"), named("Calm", Value::Unit));
    assert_eq!(read("Pair(1, \"a\")"), named("Pair", Value::Seq(vec![int(1), string("a")])));
    assert_eq!(read("Gap()"), named("Gap", Value::Seq(vec![])));
    assert_eq!(read("()"), Value::Unit);
    assert_eq!(read("( )"), Value::Seq(vec![]));
    assert_eq!(read("(x: 1)"), Value::Map(vec![(string("x"), int(1))]));
    assert_eq!(
        read("{\"k\": [1], 2: 'c'}"),
        Value::Map(vec![(string("k"), Value::Seq(vec![int(1)])), (int(2), Value::Char('c')),])
    );
    assert_eq!(
        read("[true, None, 2.5, 18446744073709551615, -9223372036854775808]"),
        Value::Seq(vec![
            Value::Bool(true),
            Value::Option(None),
            Value::Float(Float::from(2.5)),
            Value::Int(Int::from(u64::MAX)),
            Value::Int(Int::from(i64::MIN)),
        ])
    );
}

#[test]
fn a_float_keeps_both_widths() {
    // Just below an f32 halfway point whose nearest f64 is the halfway point itself: through an f64 it would round
    // up, straight to an f32 it rounds down.
    let text = "1.0000001788139343261718749";
    let straight32: f32 = from_str(text).unwrap();
    let straight64: f64 = from_str(text).unwrap();
    let Value::Float(float) = from_str::<Value>(text).unwrap() else { panic!("not a float") };
    assert_eq!(float.to_f32().to_bits(), straight32.to_bits());
    assert_eq!(float.to_f64().to_bits(), straight64.to_bits());
    assert_ne!(
        Float::from(straight64).to_f32().to_bits(),
        straight32.to_bits(),
        "the witness rounds once either way"
    );
    let through: f32 = f32::deserialize(Value::Float(float)).unwrap();
    assert_eq!(through.to_bits(), straight32.to_bits());
    // A whole number past 64 bits is a float at both widths too.
    let Value::Float(big) = from_str::<Value>("340282356779733661637539395458142568448").unwrap() else {
        panic!("not a float")
    };
    let straight_big: f32 = from_str("340282356779733661637539395458142568448").unwrap();
    assert_eq!(big.to_f32().to_bits(), straight_big.to_bits());
}

#[test]
fn negative_zero_is_kept() {
    let value = from_str::<Value>("-0").unwrap();
    let Value::Int(zero) = value else { panic!("not an integer") };
    assert!(zero.is_negative_zero());
    assert_eq!(zero.to_i128(), 0);
    assert!(!matches!(from_str::<Value>("0").unwrap(), Value::Int(i) if i.is_negative_zero()));
    let as_f32 = f32::deserialize(Value::Int(zero)).unwrap();
    assert!(as_f32 == 0.0 && as_f32.is_sign_negative(), "{as_f32:?}");
    let as_f64 = f64::deserialize(Value::Int(zero)).unwrap();
    assert!(as_f64 == 0.0 && as_f64.is_sign_negative(), "{as_f64:?}");
    assert_eq!(i32::deserialize(Value::Int(zero)).unwrap(), 0);
    assert_eq!(u8::deserialize(Value::Int(zero)).unwrap(), 0);
}

/// Which number call a visitor got, and with what: a float by its bits, so `-0.0` and `0.0` differ.
#[derive(Debug, PartialEq)]
enum Call {
    I8(i8),
    I16(i16),
    I32(i32),
    I64(i64),
    I128(i128),
    U8(u8),
    U16(u16),
    U32(u32),
    U64(u64),
    U128(u128),
    F32(u32),
    F64(u64),
}

/// A number read through `deserialize_any`, recorded as the call it came by.
#[derive(Debug, PartialEq)]
struct Recorded(Call);

impl<'de> Deserialize<'de> for Recorded {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Recorder;
        macro_rules! record {
            ($($visit:ident $ty:ty => $call:expr;)*) => {
                $(
                    fn $visit<E: serde::de::Error>(self, v: $ty) -> Result<Recorded, E> {
                        Ok(Recorded($call(v)))
                    }
                )*
            };
        }
        impl serde::de::Visitor<'_> for Recorder {
            type Value = Recorded;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a number, recorded")
            }
            record! {
                visit_i8 i8 => Call::I8;
                visit_i16 i16 => Call::I16;
                visit_i32 i32 => Call::I32;
                visit_i64 i64 => Call::I64;
                visit_i128 i128 => Call::I128;
                visit_u8 u8 => Call::U8;
                visit_u16 u16 => Call::U16;
                visit_u32 u32 => Call::U32;
                visit_u64 u64 => Call::U64;
                visit_u128 u128 => Call::U128;
                visit_f32 f32 => |v: f32| Call::F32(v.to_bits());
                visit_f64 f64 => |v: f64| Call::F64(v.to_bits());
            }
        }
        d.deserialize_any(Recorder)
    }
}

/// The tree offers a number to another type's visitor by the call the text read makes for the same text
/// (`Tree::untyped`'s doc; the one ladder, `value::visit_int`), `-0` included: RON reads `-0` untyped as an `i8`
/// (`parse.rs` 1479-1500).
#[test]
fn a_tree_offers_a_number_by_the_text_reads_call() {
    let texts = [
        "0",
        "-0",
        "255",
        "256",
        "-1",
        "-128",
        "-129",
        "18446744073709551615",
        "-9223372036854775808",
        "1.5",
        "0.1",
        "-0.0",
        "99999999999999999999",
    ];
    for text in texts {
        let straight = from_str::<Recorded>(text).unwrap();
        let tree = Recorded::deserialize(from_str::<Value>(text).unwrap()).unwrap();
        assert_eq!(tree, straight, "{text}: the tree, then the text read");
    }
    let calls = [
        ("0", Call::U8(0)),
        ("-0", Call::I8(0)),
        ("256", Call::U16(256)),
        ("-129", Call::I16(-129)),
        ("18446744073709551615", Call::U64(u64::MAX)),
        ("-9223372036854775808", Call::I64(i64::MIN)),
        ("1.5", Call::F32(1.5f32.to_bits())),
        ("0.1", Call::F64(0.1f64.to_bits())),
    ];
    for (text, call) in calls {
        assert_eq!(from_str::<Recorded>(text).unwrap(), Recorded(call), "{text}");
    }
}

#[test]
fn a_tree_reads_into_itself_with_everything_kept() {
    let text = "Rec(n: -0, f: 1.0000001788139343261718749, w: Calm, t: Two(1, Some(())), m: {\"a\": [[]]})";
    let value = from_str::<Value>(text).unwrap();
    assert_eq!(Value::deserialize(value.clone()).unwrap(), value);
}

#[test]
fn any_deserializer_drives_the_tree() {
    assert_eq!(Value::deserialize(StrDeserializer::<PlainError>::new("x")).unwrap(), string("x"));
    assert_eq!(
        Value::deserialize(F32Deserializer::<PlainError>::new(1.5)).unwrap(),
        Value::Float(Float::from(1.5f32))
    );
    let seven: serde::de::value::I64Deserializer<PlainError> = 7i64.into_deserializer();
    assert_eq!(Value::deserialize(seven).unwrap(), int(7));
    assert_eq!(Value::deserialize(UnitDeserializer::<PlainError>::new()).unwrap(), Value::Unit);
    let map: MapDeserializer<_, PlainError> = MapDeserializer::new(vec![("a", 1i32), ("b", 2)].into_iter());
    assert_eq!(
        Value::deserialize(map).unwrap(),
        Value::Map(vec![(string("a"), int(1)), (string("b"), int(2))])
    );
}

/// A list of lists all the way down: each level one bracket.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(transparent)]
struct Nest(Vec<Nest>);

fn lists(levels: usize) -> Value {
    (1..levels).fold(Value::Seq(vec![]), |inner, _| Value::Seq(vec![inner]))
}

fn wrapped(levels: usize, inner: Value) -> Value {
    (0..levels).fold(inner, |inner, _| Value::Seq(vec![inner]))
}

fn too_deep(e: &Error) -> bool {
    matches!(e.kind, ErrorKind::Refused(Departure::TooDeep))
}

#[test]
fn depth_counts_through_a_tree() {
    let text = |levels: usize| format!("{}{}", "[".repeat(levels), "]".repeat(levels));
    let deepest = from_str::<Value>(&text(128)).unwrap();
    assert_eq!(deepest, lists(128));
    assert!(Nest::deserialize(deepest).is_ok());
    for refused in [from_str::<Value>(&text(129)).unwrap_err(), from_str::<Raw>(&text(129)).unwrap_err()] {
        assert!(too_deep(&refused), "{refused}");
        assert_eq!((refused.line(), refused.column()), (Some(1), Some(129)), "{refused}");
    }
    let built = Nest::deserialize(lists(129)).unwrap_err();
    assert!(too_deep(&built) && built.at == At::Tree, "{built}");
    // `()` is a bracket of its own and a bare word none, as in the text.
    assert!(Value::deserialize(wrapped(127, Value::Unit)).is_ok());
    assert!(too_deep(&Value::deserialize(wrapped(128, Value::Unit)).unwrap_err()));
    let unit_too_deep = from_str::<Value>(&format!("{}(){}", "[".repeat(128), "]".repeat(128))).unwrap_err();
    assert!(too_deep(&unit_too_deep), "{unit_too_deep}");
    assert_eq!((unit_too_deep.line(), unit_too_deep.column()), (Some(1), Some(129)), "{unit_too_deep}");
    assert!(Value::deserialize(wrapped(128, named("Calm", Value::Unit))).is_ok());
    assert!(from_str::<Value>(&format!("{}Calm{}", "[".repeat(128), "]".repeat(128))).is_ok());
}

#[test]
fn a_tree_error_stands_in_the_tree() {
    let e = u8::deserialize(int(300)).unwrap_err();
    assert_eq!(e.kind, ErrorKind::NumberRange);
    assert_eq!(e.at, At::Tree);
    assert!(e.to_string().contains("scofflaw::Value"), "{e}");
    let custom = zoo::Strict::deserialize(Value::Map(vec![(string("nope"), int(1))])).unwrap_err();
    assert!(matches!(custom.kind, ErrorKind::Custom(_)) && custom.at == At::Tree, "{custom}");
}

#[derive(Debug, Deserialize)]
struct Holder {
    a: i32,
    r: Raw,
    b: i32,
}

#[derive(Debug, Deserialize)]
struct Only {
    r: Raw,
}

#[test]
fn raw_captures_a_value_as_text() {
    let text = "(a: 1, r: Foo(x: [1, 2]) /* after */, b: 2)";
    let held: Holder = from_str(text).unwrap();
    assert_eq!((held.a, held.b), (1, 2));
    assert_eq!(held.r.text(), "Foo(x: [1, 2])");
    assert_eq!(held.r.start(), Some(10));
    assert_eq!(
        held.r.decode::<Value>().unwrap(),
        named("Foo", Value::Map(vec![(string("x"), Value::Seq(vec![int(1), int(2)]))]))
    );
    let bare: Raw = from_str("  /* c */ Calm  // end").unwrap();
    assert_eq!((bare.text(), bare.start()), ("Calm", Some(10)));
    let list: Vec<Raw> = from_str("[1, (a: 2),\n Some(3)]").unwrap();
    let texts: Vec<(&str, Option<u32>)> = list.iter().map(|r| (r.text(), r.start())).collect();
    assert_eq!(texts, vec![("1", Some(1)), ("(a: 2)", Some(4)), ("Some(3)", Some(13))]);
    let maybe: Option<Raw> = from_str("Some( [7] )").unwrap();
    assert_eq!(maybe.map(|r| r.text().to_string()), Some("[7]".to_string()));
}

#[test]
fn a_raw_inside_a_raw_starts_in_the_file() {
    let outer: Only = from_str("(r: (r: [7]))").unwrap();
    assert_eq!(outer.r.start(), Some(4));
    let inner: Only = outer.r.decode().unwrap();
    assert_eq!((inner.r.text(), inner.r.start()), ("[7]", Some(8)));
}

#[test]
fn a_capture_is_refused_where_a_read_is() {
    let e = from_str::<Holder>("(a: 1, r: Foo(x: 0b1), b: 2)").unwrap_err();
    assert_eq!(e.kind, ErrorKind::Refused(Departure::BinaryInt), "{e}");
    assert_eq!((e.line(), e.column()), (Some(1), Some(18)));
    let e = from_str::<Holder>("(a: 1, r: Foo(x: [1, 2), b: 2)").unwrap_err();
    assert_eq!(e.kind, ErrorKind::Unexpected(")".into()), "{e}");
    assert_eq!((e.line(), e.column()), (Some(1), Some(23)), "{e}");
    // The capture counts the brackets it holds from the text's start: `(r: ` is one, so 127 more read and 128 refuse.
    let deep = |inner: usize| format!("(r: {}{})", "[".repeat(inner), "]".repeat(inner));
    assert!(from_str::<Only>(&deep(127)).is_ok());
    let e = from_str::<Only>(&deep(128)).unwrap_err();
    assert!(too_deep(&e), "{e}");
    assert_eq!((e.line(), e.column()), (Some(1), Some(5 + 127)));
    // A capture decoded alone counts from its own start: the 127 brackets the capture at depth 1 held decode alone, and
    // 128, one too many at depth 1, captured at depth 0 read and decode. No `Raw` from `from_str` can tell counting from
    // its own start from counting on from its depth where it was taken: a capture at depth d holds at most 128 - d
    // brackets, so its decode never passes 128 either way (`a_capture_at_any_depth_decodes_what_it_holds` runs every
    // depth). A part read through the scan does tell them apart, and is pinned in `tests/part_depth.rs`.
    let held: Only = from_str(&deep(127)).unwrap();
    assert!(held.r.decode::<Nest>().is_ok());
    let alone: Raw =
        from_str(&"[".repeat(128).chars().chain("]".repeat(128).chars()).collect::<String>()).unwrap();
    assert!(alone.decode::<Nest>().is_ok());
}

/// A `Raw` at a depth of its text: one `D(` per level, then `R(` and the capture.
#[derive(Debug, Deserialize)]
enum Down {
    D(Box<Down>),
    R(Raw),
}

/// A pin that a capture's decode from its own start and from its depth where
/// it was taken be told apart. They cannot be, and this is the run that shows it: at every depth d from 1 to 127, the
/// most brackets a capture there may hold, 128 - d, read and its decode takes them, and one more is refused at the
/// capture's read, so no capture reaches a decode that the two counts would answer differently.
#[test]
fn a_capture_at_any_depth_decodes_what_it_holds() {
    let text = |levels: usize, inner: usize| {
        format!("{}R({}{}){}", "D(".repeat(levels), "[".repeat(inner), "]".repeat(inner), ")".repeat(levels))
    };
    for levels in 0..127 {
        let depth = levels + 1;
        let most = 128 - depth;
        let mut down: Down = from_str(&text(levels, most)).unwrap_or_else(|e| panic!("depth {depth}: {e}"));
        let raw = loop {
            match down {
                Down::D(inner) => down = *inner,
                Down::R(raw) => break raw,
            }
        };
        assert_eq!(raw.text().len(), 2 * most, "depth {depth}");
        if let Err(e) = raw.decode::<Value>() {
            panic!("depth {depth}: the {most} brackets the capture held do not decode: {e}");
        }
        let e = from_str::<Down>(&text(levels, most + 1)).unwrap_err();
        assert!(too_deep(&e), "depth {depth}: {e}");
    }
}

#[test]
fn a_raw_decode_is_placed_in_its_text() {
    #[derive(Debug, Deserialize)]
    struct Small {
        #[serde(rename = "x")]
        _x: u8,
    }
    let held: Only = from_str("(\n  r: (x: 300),\n)").unwrap();
    let e = held.r.decode::<Small>().unwrap_err();
    assert_eq!(e.kind, ErrorKind::NumberRange);
    assert_eq!((e.line(), e.column()), (Some(1), Some(5)), "{e}");
}

#[test]
fn a_raw_comes_only_from_text() {
    // A tree refuses a `Raw` by name, before its value is looked at; another deserializer offers its value, which the
    // `Raw`'s visitor refuses by its `expecting`.
    let from_tree = Raw::deserialize(Value::Unit).unwrap_err();
    let said = "a text: a `scofflaw::Raw` is captured from text, not from a `Value`";
    assert_eq!(from_tree.kind, ErrorKind::Expected(said), "{from_tree}");
    assert_eq!(from_tree.at, At::Tree, "{from_tree}");
    let from_str_de = Raw::deserialize(StrDeserializer::<PlainError>::new("x")).unwrap_err();
    assert_eq!(
        from_str_de.to_string(),
        "invalid type: string \"x\", expected a value kept as text, which only scofflaw's own reader captures"
    );
}
