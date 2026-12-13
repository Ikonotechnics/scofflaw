//! The zoo: one Rust type per serde shape, which a conformance value case names in its `// type:` header.
//!
//! `decode_as` decodes a text into the named type through any `Decoder` and returns the value's `{:?}`, so the same
//! cases run through scofflaw's decoder and through RON (`diff/` includes this file by `#[path]` and supplies RON).
//! The types are written new for the corpus; none is a type of a shipped world.
#![allow(dead_code, non_camel_case_types, reason = "a zoo type is named by a case and need not be read")]

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use serde::de::{self, IgnoredAny, Visitor};
use serde::{Deserialize, Deserializer};

/// A decoder of text into any owned type: the one door a conformance case goes through.
pub trait Decoder {
    fn decode<T: serde::de::DeserializeOwned>(&self, text: &str) -> Result<T, String>;
}

/// A unit struct: a bare word in a text.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Inventory;

/// A newtype struct.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Label(pub String);

/// A tuple struct of two fields.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Point(pub i32, pub i32);

/// A named struct that refuses a field it does not hold.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Strict {
    pub bonus: i64,
    pub sides: i64,
}

/// A named struct that ignores a field it does not hold (serde skips it by `IgnoredAny`).
#[derive(Debug, Deserialize, PartialEq)]
pub struct Lax {
    pub a: i32,
    pub b: String,
}

/// A struct whose second field may be left off.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Defaults {
    pub a: i32,
    #[serde(default)]
    pub b: i32,
    #[serde(default)]
    pub c: Option<String>,
}

/// A struct with an option field read as `Option::deserialize`, as a game's kit does.
#[derive(Debug, Deserialize, PartialEq)]
pub struct OptWith {
    #[serde(deserialize_with = "Option::deserialize")]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: i32,
}

/// A struct with a plain option field (serde reads a missing one as `None`).
#[derive(Debug, Deserialize, PartialEq)]
pub struct OptPlain {
    pub x: Option<i32>,
}

/// A struct with a field renamed to a Rust keyword and another to a name with a digit.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Renamed {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "n2")]
    pub count: u8,
    #[serde(rename = "_u9", default)]
    pub under: bool,
}

/// A struct whose field names are the words the grammar reads as literals.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Words {
    #[serde(rename = "true")]
    pub t: i32,
    #[serde(rename = "None")]
    pub n: i32,
    #[serde(rename = "Some")]
    pub s: i32,
}

/// A struct with no fields.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Nada {}

/// A struct that states a name of its own: `Crate(..)` is its text's name, `Boxed(..)` is refused.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename = "Crate")]
pub struct Boxed {
    pub size: i32,
}

/// A newtype struct that states a name of its own.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename = "Tag")]
pub struct Tagged1(pub i32);

/// A unit struct that states a name of its own.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename = "Marker")]
pub struct Marked;

/// An enum with each variant kind.
#[derive(Debug, Deserialize, PartialEq)]
pub enum Shape {
    Dot,
    Circle(i32),
    Rect(i32, i32),
    Tri { a: i32, b: i32 },
}

/// An enum whose variants are named like the words RON reads as floats.
#[derive(Debug, Deserialize, PartialEq)]
pub enum Odd {
    inf,
    NaN,
    r#type,
}

/// An untagged enum: serde buffers the text through its `Content` and tries each variant.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Loose {
    Num(i64),
    Text(String),
    Pair(i64, i64),
    Rec { a: i32 },
}

/// An internally tagged enum, which buffers through `Content` as well.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(tag = "kind")]
pub enum Inner {
    A { x: i32 },
    B { y: String },
}

/// An adjacently tagged enum.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(tag = "t", content = "c")]
pub enum Adjacent {
    One(i32),
    Two { p: i32 },
}

/// A flattened struct: the keys of `inner` sit among the keys of the outer.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Flat {
    pub name: String,
    #[serde(flatten)]
    pub inner: Strict,
}

/// A flattened map: every other key goes to the map.
#[derive(Debug, Deserialize, PartialEq)]
pub struct FlatMap {
    pub name: String,
    #[serde(flatten)]
    pub rest: BTreeMap<String, i32>,
}

/// A map with string keys, written in key order by its `Debug` so a case's `.expect` is stable.
#[derive(Deserialize, PartialEq)]
#[serde(transparent)]
pub struct Table(pub HashMap<String, i32>);

impl fmt::Debug for Table {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sorted: BTreeMap<&String, &i32> = self.0.iter().collect();
        write!(f, "Table{sorted:?}")
    }
}

/// A byte buffer read by `deserialize_bytes`, which RON answers with a list of integers.
#[derive(Debug, PartialEq)]
pub struct Buf(pub Vec<u8>);

impl<'de> Deserialize<'de> for Buf {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Buf;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("bytes")
            }
            fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<Buf, E> {
                Ok(Buf(v.to_vec()))
            }
            fn visit_byte_buf<E: de::Error>(self, v: Vec<u8>) -> Result<Buf, E> {
                Ok(Buf(v))
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Buf, A::Error> {
                let mut out = Vec::new();
                while let Some(b) = seq.next_element::<u8>()? {
                    out.push(b);
                }
                Ok(Buf(out))
            }
        }
        d.deserialize_bytes(V)
    }
}

/// The parts a file case's schema decodes, each named as its part text names it (a struct's name is checked).
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename = "Melee")]
pub struct MeleePart {
    pub bonus: i64,
    pub sides: i64,
}

/// The `Name` part: one string.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename = "Name")]
pub struct NamePart(pub String);

/// The `Spot` part: two integers.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename = "Spot")]
pub struct SpotPart(pub i32, pub i32);

/// A newtype struct around a byte buffer: the part `Blob("aGk=")` is read where bytes are wanted.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Blob(pub Buf);

/// A value of any shape, recorded as the deserializer offered it through `deserialize_any`: what a reader of the
/// untyped read (a `Value` tree, a skipped value) sees.
#[derive(Debug, PartialEq)]
pub enum Any {
    Unit,
    Bool(bool),
    I64(i64),
    U64(u64),
    F64(f64),
    Char(char),
    Str(String),
    Bytes(Vec<u8>),
    None,
    Some(Box<Any>),
    Newtype(Box<Any>),
    Seq(Vec<Any>),
    Map(Vec<(Any, Any)>),
}

impl<'de> Deserialize<'de> for Any {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Any;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("any value")
            }
            fn visit_unit<E: de::Error>(self) -> Result<Any, E> {
                Ok(Any::Unit)
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> Result<Any, E> {
                Ok(Any::Bool(v))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Any, E> {
                Ok(Any::I64(v))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Any, E> {
                Ok(Any::U64(v))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Any, E> {
                Ok(Any::F64(v))
            }
            fn visit_char<E: de::Error>(self, v: char) -> Result<Any, E> {
                Ok(Any::Char(v))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Any, E> {
                Ok(Any::Str(v.to_string()))
            }
            fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<Any, E> {
                Ok(Any::Bytes(v.to_vec()))
            }
            fn visit_byte_buf<E: de::Error>(self, v: Vec<u8>) -> Result<Any, E> {
                Ok(Any::Bytes(v))
            }
            fn visit_none<E: de::Error>(self) -> Result<Any, E> {
                Ok(Any::None)
            }
            fn visit_some<D2: Deserializer<'de>>(self, d: D2) -> Result<Any, D2::Error> {
                Ok(Any::Some(Box::new(Any::deserialize(d)?)))
            }
            fn visit_newtype_struct<D2: Deserializer<'de>>(self, d: D2) -> Result<Any, D2::Error> {
                Ok(Any::Newtype(Box::new(Any::deserialize(d)?)))
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Any, A::Error> {
                let mut out = Vec::new();
                while let Some(v) = seq.next_element::<Any>()? {
                    out.push(v);
                }
                Ok(Any::Seq(out))
            }
            fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Any, A::Error> {
                let mut out = Vec::new();
                while let Some(pair) = map.next_entry::<Any, Any>()? {
                    out.push(pair);
                }
                Ok(Any::Map(out))
            }
        }
        d.deserialize_any(V)
    }
}

/// Any value at all, skipped: `Debug` prints `Skipped(IgnoredAny)`.
#[derive(Debug, Deserialize)]
#[serde(transparent)]
pub struct Skipped(pub IgnoredAny);

impl PartialEq for Skipped {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// A struct whose unknown fields are skipped, whatever they hold.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Keeps {
    pub keep: i32,
}

/// A stacking rule's `rule`, as a stacking file spells it: the zoo's own copy of the library's `Rule` shapes.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub enum Rule {
    Add { cap: i64 },
    Step { ladder: Vec<String>, neutral: String },
}

/// A stacking rule line.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename = "StackRule")]
pub struct StackLine {
    pub part: String,
    pub field: String,
    pub rule: Rule,
}

/// A use entry, as a file's `uses` list holds one: its two fields and no other (docs/SPEC.md, P-use-entry).
#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename = "UseEntry", deny_unknown_fields)]
pub struct UseLine {
    pub verb: String,
    #[serde(rename = "do")]
    pub effects: Vec<Any>,
}

/// An entry as the file grammar reads it, decoded by name for the cases that exercise its field table.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename = "Entry")]
pub struct EntryLine {
    pub id: String,
    #[serde(default)]
    pub from: String,
    #[serde(default, rename = "abstract")]
    pub is_abstract: bool,
    #[serde(default)]
    pub with: Vec<String>,
    #[serde(default)]
    pub parts: Vec<Any>,
    #[serde(default)]
    pub overwrites: Vec<Any>,
    #[serde(default)]
    pub drop: Vec<String>,
    #[serde(default)]
    pub uses: Vec<UseLine>,
}

macro_rules! zoo {
    ($($name:literal => $ty:ty),* $(,)?) => {
        /// Every type name `decode_as` knows.
        pub const TYPES: &[&str] = &[$($name),*];

        /// The text decoded as the zoo type `ty` through `d`: its `{:?}` on success, the error's text on failure;
        /// `None` for a type name the zoo does not hold.
        pub fn decode_as(d: &impl Decoder, ty: &str, text: &str) -> Option<Result<String, String>> {
            match ty {
                $($name => Some(d.decode::<$ty>(text).map(|v| format!("{v:?}"))),)*
                _ => None,
            }
        }
    };
}

zoo! {
    "bool" => bool,
    "i8" => i8,
    "i16" => i16,
    "i32" => i32,
    "i64" => i64,
    "u8" => u8,
    "u16" => u16,
    "u32" => u32,
    "u64" => u64,
    "f32" => f32,
    "f64" => f64,
    "char" => char,
    "String" => String,
    "OptI32" => Option<i32>,
    "Unit" => (),
    "Inventory" => Inventory,
    "Marked" => Marked,
    "Label" => Label,
    "Tagged1" => Tagged1,
    "Single" => (i32,),
    "Pair" => (i32, String),
    "Point" => Point,
    "Strict" => Strict,
    "Lax" => Lax,
    "Defaults" => Defaults,
    "OptWith" => OptWith,
    "OptPlain" => OptPlain,
    "Renamed" => Renamed,
    "Words" => Words,
    "Nada" => Nada,
    "Boxed" => Boxed,
    "Shape" => Shape,
    "Odd" => Odd,
    "Loose" => Loose,
    "Inner" => Inner,
    "Adjacent" => Adjacent,
    "Flat" => Flat,
    "FlatMap" => FlatMap,
    "VecI32" => Vec<i32>,
    "VecStr" => Vec<String>,
    "Grid" => Vec<Vec<i32>>,
    "Table" => Table,
    "IntMap" => BTreeMap<i32, String>,
    "Buf" => Buf,
    "Blob" => Blob,
    "MeleePart" => MeleePart,
    "NamePart" => NamePart,
    "SpotPart" => SpotPart,
    "Any" => Any,
    "Skipped" => Skipped,
    "Keeps" => Keeps,
    "Rule" => Rule,
    "StackLine" => StackLine,
    "UseLine" => UseLine,
    "EntryLine" => EntryLine,
    "EntryFile" => Vec<EntryLine>,
    "StackingFile" => Vec<StackLine>,
}
