//! The `Value` tree: any value
//! the subset reads, with its names kept, and a deserializer from the tree into any type.
//!
//! `Value::deserialize` asks any deserializer for `deserialize_any`, so RON's drives it as well as ours. RON
//! offers no names, so a tree RON reads holds none (a struct is a map, a bare word the unit). scofflaw's own reader
//! knows the tree's visitor by its `expecting` text, `EXPECTING`, and then offers three things the plain calls cannot
//! carry: a name before a value or a bare word, as an enum whose variant is the name; a float's two widths; and
//! an integer written `-0`. The last two come as enums whose variant is a byte string, which no text the subset
//! reads can make (byte strings are departures), so a text cannot forge one.
//!
//! Decoding a tree into a type reads the tree's shape, not the text's: every text the straight read takes gives
//! an equal value through a tree, but `inf` and `NaN` as a variant's name, which a tree, read untyped, refuses as
//! InfNan. Where the tree has lost the text's form (`[..]` against a tuple's `(..)`, `{..}` against a struct's
//! `(..)`, a struct's field names against a map's string keys, a hex integer, a gap before a tuple struct's
//! `(`) a tree may take what the straight read refuses. `tests/value.rs` lists each such corpus case by name, in
//! `LENIENT` and `STRICT`.

use std::fmt;

use serde::de::value::{BorrowedBytesDeserializer, SeqDeserializer, StringDeserializer, UnitDeserializer};
use serde::de::{
    self, Deserialize, DeserializeSeed, Deserializer, EnumAccess, IntoDeserializer, MapAccess, SeqAccess,
    VariantAccess, Visitor,
};

use crate::de::{expects, reads_flatten};
use crate::error::{At, Departure, Error, ErrorKind};
use crate::lex::DEPTH;
use crate::raw::RAW_TOKEN;

/// The tree visitor's `expecting` text, by which scofflaw's reader knows it.
pub(crate) const EXPECTING: &str = "any value scofflaw's subset of RON reads";

/// The variant a float's two widths come under.
const FLOAT_ID: &[u8] = b"$scofflaw::private::Float";

/// The variant an integer written `-0` comes under.
const NEGATIVE_ZERO_ID: &[u8] = b"$scofflaw::private::NegativeZero";

/// A value of any shape, as scofflaw's subset reads it untyped (docs/SPEC.md, Reading rules: untyped shapes), with
/// each name kept: `Point(x: 1)` is `Named("Point", Map([(String("x"), Int(1))]))`, a bare word `Calm` is
/// `Named("Calm", Unit)`, `()` is `Unit` and `( )` an empty `Seq`. A struct's fields are a `Map` keyed by `String`s,
/// a tuple's elements a `Seq`, and a `Map` keeps its entries in the order written.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Value {
    Unit,
    Bool(bool),
    Int(Int),
    Float(Float),
    Char(char),
    String(String),
    Option(Option<Box<Value>>),
    Seq(Vec<Value>),
    Map(Vec<(Value, Value)>),
    /// A name and what follows it: `Unit` for a bare word, else the `Map` or `Seq` its parentheses hold.
    Named(String, Box<Value>),
}

/// A whole number as written: its value, and whether it was written `-0`, which a float field reads as `-0.0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Int {
    value: i128,
    negative_zero: bool,
}

impl Int {
    const NEGATIVE_ZERO: Self = Self { value: 0, negative_zero: true };

    /// The number.
    pub fn to_i128(self) -> i128 {
        self.value
    }

    /// Whether it was written `-0`: zero as an integer, `-0.0` as a float.
    pub fn is_negative_zero(self) -> bool {
        self.negative_zero
    }

    /// The nearest `f32`, as reading the number's text into an `f32` gives.
    #[expect(
        clippy::cast_precision_loss,
        reason = "an integer read as a float rounds to the nearest, as its text does"
    )]
    fn to_f32(self) -> f32 {
        if self.negative_zero { -0.0 } else { self.value as f32 }
    }

    /// The nearest `f64`, as reading the number's text into an `f64` gives.
    #[expect(
        clippy::cast_precision_loss,
        reason = "an integer read as a float rounds to the nearest, as its text does"
    )]
    fn to_f64(self) -> f64 {
        if self.negative_zero { -0.0 } else { self.value as f64 }
    }
}

macro_rules! int_from {
    ($($ty:ty),*) => {
        $(
            impl From<$ty> for Int {
                fn from(value: $ty) -> Self {
                    Self { value: i128::from(value), negative_zero: false }
                }
            }
        )*
    };
}

int_from!(i8, i16, i32, i64, i128, u8, u16, u32, u64);

/// A float: the nearest `f64` and the nearest `f32` to its text, each rounded once, so a tree read into an
/// `f32` equals the text read into one. Built from a number alone, the `f32` is that number's nearest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Float {
    wide: f64,
    narrow: f32,
}

impl Float {
    /// The float as an `f64`.
    pub fn to_f64(self) -> f64 {
        self.wide
    }

    /// The float as an `f32`: the nearest to its text when it was read from one.
    pub fn to_f32(self) -> f32 {
        self.narrow
    }

    /// A float's text (P-float, or a whole number past 64 bits) at both widths; `None` when either will not parse.
    pub(crate) fn from_text(text: &str) -> Option<Self> {
        Some(Self { wide: text.parse().ok()?, narrow: text.parse().ok()? })
    }

    /// Whether the `f64` is exactly an `f32`: RON's untyped read offers such a float as an `f32` (`parse.rs` 1479-1584).
    /// The nearest `f32` to the text, widened, is the `f64` exactly when that `f64` is an `f32`: RON's test
    /// `value.total_cmp(&f64::from(value as f32))` without the narrowing cast.
    pub(crate) fn is_narrow(self) -> bool {
        f64::from(self.narrow).total_cmp(&self.wide).is_eq()
    }
}

impl From<f64> for Float {
    #[expect(clippy::cast_possible_truncation, reason = "the nearest f32 to an f64 is what a cast gives")]
    fn from(wide: f64) -> Self {
        Self { wide, narrow: wide as f32 }
    }
}

impl From<f32> for Float {
    fn from(narrow: f32) -> Self {
        Self { wide: f64::from(narrow), narrow }
    }
}

/// Whether `visitor` is the tree's.
pub(crate) fn is_tree<'de, V: Visitor<'de>>(visitor: &V) -> bool {
    expects(visitor, EXPECTING, true)
}

/// A named value offered to the tree's visitor: the name as the variant, the body as a newtype variant's value.
pub(crate) fn visit_named<'de, N, B, V>(visitor: V, name: N, body: B) -> Result<V::Value, Error>
where
    N: Deserializer<'de, Error = Error>,
    B: Deserializer<'de, Error = Error>,
    V: Visitor<'de>,
{
    visitor.visit_enum(Tagged { id: name, body })
}

/// A float offered to the tree's visitor at both widths.
pub(crate) fn visit_float<'de, V: Visitor<'de>>(visitor: V, float: Float) -> Result<V::Value, Error> {
    let widths: SeqDeserializer<_, Error> =
        SeqDeserializer::new([float.wide, f64::from(float.narrow)].into_iter());
    visitor.visit_enum(Tagged { id: BorrowedBytesDeserializer::new(FLOAT_ID), body: widths })
}

/// An integer written `-0` offered to the tree's visitor.
pub(crate) fn visit_negative_zero<'de, V: Visitor<'de>>(visitor: V) -> Result<V::Value, Error> {
    let body: UnitDeserializer<Error> = UnitDeserializer::new();
    visitor.visit_enum(Tagged { id: BorrowedBytesDeserializer::new(NEGATIVE_ZERO_ID), body })
}

/// An enum of one variant `id` whose value `body` holds.
struct Tagged<I, B> {
    id: I,
    body: B,
}

impl<'de, I, B> EnumAccess<'de> for Tagged<I, B>
where
    I: Deserializer<'de, Error = Error>,
    B: Deserializer<'de, Error = Error>,
{
    type Error = Error;
    type Variant = TaggedBody<B>;

    fn variant_seed<S: DeserializeSeed<'de>>(self, seed: S) -> Result<(S::Value, TaggedBody<B>), Error> {
        Ok((seed.deserialize(self.id)?, TaggedBody(self.body)))
    }
}

struct TaggedBody<B>(B);

impl<'de, B: Deserializer<'de, Error = Error>> VariantAccess<'de> for TaggedBody<B> {
    type Error = Error;

    fn unit_variant(self) -> Result<(), Error> {
        de::IgnoredAny::deserialize(self.0).map(|_| ())
    }

    fn newtype_variant_seed<S: DeserializeSeed<'de>>(self, seed: S) -> Result<S::Value, Error> {
        seed.deserialize(self.0)
    }

    fn tuple_variant<V: Visitor<'de>>(self, len: usize, visitor: V) -> Result<V::Value, Error> {
        self.0.deserialize_tuple(len, visitor)
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.0.deserialize_struct("", fields, visitor)
    }
}

/// What the tree's visitor reads as an enum's variant: a name, or one of the two private variants.
enum Id {
    Name(String),
    Float,
    NegativeZero,
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct IdVisitor;
        impl Visitor<'_> for IdVisitor {
            type Value = Id;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a name")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Id, E> {
                Ok(Id::Name(v.to_string()))
            }
            fn visit_string<E: de::Error>(self, v: String) -> Result<Id, E> {
                Ok(Id::Name(v))
            }
            fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<Id, E> {
                match v {
                    FLOAT_ID => Ok(Id::Float),
                    NEGATIVE_ZERO_ID => Ok(Id::NegativeZero),
                    _ => Err(E::invalid_value(de::Unexpected::Bytes(v), &self)),
                }
            }
        }
        d.deserialize_identifier(IdVisitor)
    }
}

struct ValueVisitor;

impl<'de> Visitor<'de> for ValueVisitor {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(EXPECTING)
    }

    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Value, E> {
        Ok(Value::Int(Int::from(v)))
    }

    fn visit_i128<E: de::Error>(self, v: i128) -> Result<Value, E> {
        Ok(Value::Int(Int::from(v)))
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Value, E> {
        Ok(Value::Int(Int::from(v)))
    }

    fn visit_u128<E: de::Error>(self, v: u128) -> Result<Value, E> {
        match i128::try_from(v) {
            Ok(v) => Ok(Value::Int(Int::from(v))),
            Err(_) => Err(E::invalid_value(de::Unexpected::Other("an integer past i128"), &self)),
        }
    }

    fn visit_f32<E: de::Error>(self, v: f32) -> Result<Value, E> {
        Ok(Value::Float(Float::from(v)))
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Value, E> {
        Ok(Value::Float(Float::from(v)))
    }

    fn visit_char<E: de::Error>(self, v: char) -> Result<Value, E> {
        Ok(Value::Char(v))
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Value, E> {
        Ok(Value::String(v.to_string()))
    }

    fn visit_string<E: de::Error>(self, v: String) -> Result<Value, E> {
        Ok(Value::String(v))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Unit)
    }

    fn visit_none<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Option(None))
    }

    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        Ok(Value::Option(Some(Box::new(Value::deserialize(d)?))))
    }

    /// A newtype is its value, as serde reads one.
    fn visit_newtype_struct<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        Value::deserialize(d)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::with_capacity(seq.size_hint().unwrap_or(0).min(64));
        while let Some(item) = seq.next_element()? {
            items.push(item);
        }
        Ok(Value::Seq(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut entries = Vec::with_capacity(map.size_hint().unwrap_or(0).min(64));
        while let Some(entry) = map.next_entry()? {
            entries.push(entry);
        }
        Ok(Value::Map(entries))
    }

    /// A name and its body, or one of the private variants scofflaw's reader offers.
    fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<Value, A::Error> {
        let (id, variant) = data.variant::<Id>()?;
        match id {
            Id::Name(name) => Ok(Value::Named(name, Box::new(variant.newtype_variant()?))),
            Id::Float => {
                let (wide, narrow): (f64, f32) = variant.newtype_variant()?;
                Ok(Value::Float(Float { wide, narrow }))
            }
            Id::NegativeZero => {
                variant.unit_variant()?;
                Ok(Value::Int(Int::NEGATIVE_ZERO))
            }
        }
    }
}

impl<'de> Deserialize<'de> for Value {
    /// Through `deserialize_any`, from any deserializer.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(ValueVisitor)
    }
}

/// A value being decoded: the brackets open around it (docs/SPEC.md, P-depth-limit, counted as its text would count
/// them), and whether it is a bare word's body, which opens none.
struct Tree {
    value: Value,
    depth: usize,
    bare: bool,
}

/// `serde`'s refusal, made without a place, placed in the tree.
fn in_tree(mut e: Error) -> Error {
    if e.is_unplaced() {
        e.at = At::Tree;
    }
    e
}

fn expected(what: &'static str) -> Error {
    Error::in_tree(ErrorKind::Expected(what))
}

/// A name the type does not have (P-struct-name-check), as the text read refuses it.
fn check_name(written: &str, name: &'static str) -> Result<(), Error> {
    if written == name { Ok(()) } else { Err(Error::in_tree(ErrorKind::Unexpected(written.to_string()))) }
}

/// The depth inside one more bracket, refused past the limit as the text read refuses its 129th.
fn enter(depth: usize) -> Result<usize, Error> {
    if depth >= DEPTH {
        return Err(Error::in_tree(ErrorKind::Refused(Departure::TooDeep)));
    }
    Ok(depth + 1)
}

/// The unit at `depth`, as every read of a `Unit` takes it: a bare word's body (`bare`) opens no bracket, and `()`
/// opens one, refused past the limit as the text read refuses its 129th.
fn visit_unit<'de, V: Visitor<'de>>(depth: usize, bare: bool, visitor: V) -> Result<V::Value, Error> {
    if !bare {
        enter(depth)?;
    }
    visitor.visit_unit()
}

/// The elements of a bracket opened at `depth`.
fn seq_at<'de, V: Visitor<'de>>(depth: usize, items: Vec<Value>, visitor: V) -> Result<V::Value, Error> {
    let mut access = Items { items: items.into_iter(), depth: enter(depth)? };
    let value = visitor.visit_seq(&mut access)?;
    if access.items.len() > 0 {
        return Err(expected("no more elements than the type reads"));
    }
    Ok(value)
}

/// The entries of a bracket opened at `depth`; a flattened struct's keys must be strings, as the text read wants.
fn map_at<'de, V: Visitor<'de>>(
    depth: usize,
    entries: Vec<(Value, Value)>,
    visitor: V,
) -> Result<V::Value, Error> {
    let depth = enter(depth)?;
    if reads_flatten(&visitor) && entries.iter().any(|(key, _)| !matches!(key, Value::String(_))) {
        return Err(expected("a string"));
    }
    let mut access = Entries { entries: entries.into_iter(), value: None, depth };
    let value = visitor.visit_map(&mut access)?;
    if access.entries.len() > 0 {
        return Err(expected("no more entries than the type reads"));
    }
    Ok(value)
}

impl Tree {
    fn new(value: Value, depth: usize) -> Self {
        Self { value, depth, bare: false }
    }

    /// A named value's body: a bare word's `Unit` opens no bracket.
    fn body(body: Value, depth: usize) -> Self {
        let bare = matches!(body, Value::Unit);
        Self { value: body, depth, bare }
    }

    /// A struct's fields: a `Map`, or nothing at all (`()`, `( )`, `Name()`).
    fn fields<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let Self { value, depth, bare } = self;
        match value {
            Value::Map(entries) => map_at(depth, entries, visitor),
            Value::Unit if !bare => map_at(depth, Vec::new(), visitor),
            Value::Seq(items) if items.is_empty() => map_at(depth, Vec::new(), visitor),
            Value::Seq(_) => Err(expected("an identifier")),
            _ => Err(expected("`(` to open a struct")),
        }
    }

    /// A tuple's elements: a `Seq`, or `()`.
    fn elements<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let Self { value, depth, bare } = self;
        match value {
            Value::Seq(items) => seq_at(depth, items, visitor),
            Value::Unit if !bare => seq_at(depth, Vec::new(), visitor),
            _ => Err(expected("`(` to open a tuple")),
        }
    }

    /// A named value's name checked against `name`, then its body; an unnamed value as it stands.
    fn named(self, name: &'static str) -> Result<Self, Error> {
        match self.value {
            Value::Named(written, body) => {
                check_name(&written, name)?;
                Ok(Self::body(*body, self.depth))
            }
            value => Ok(Self { value, depth: self.depth, bare: self.bare }),
        }
    }

    /// The tree's own visitor, given the names, floats and `-0`s the plain calls cannot carry.
    fn tree<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let Self { value, depth, bare } = self;
        match value {
            Value::Named(name, body) => {
                visit_named(visitor, StringDeserializer::<Error>::new(name), Self::body(*body, depth))
            }
            Value::Float(float) => visit_float(visitor, float),
            Value::Int(int) if int.negative_zero => visit_negative_zero(visitor),
            value => Self { value, depth, bare }.untyped(visitor),
        }
    }

    /// What the text read offers through `deserialize_any` for the same text (`de.rs`, `deserialize_any`).
    fn untyped<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let Self { value, depth, bare } = self;
        match value {
            Value::Unit => visit_unit(depth, bare, visitor),
            Value::Bool(b) => visitor.visit_bool(b),
            Value::Int(int) => visit_int(int.value, int.value < 0 || int.negative_zero, visitor),
            Value::Float(float) if float.is_narrow() => visitor.visit_f32(float.narrow),
            Value::Float(float) => visitor.visit_f64(float.wide),
            Value::Char(c) => visitor.visit_char(c),
            Value::String(s) => visitor.visit_string(s),
            Value::Option(None) => visitor.visit_none(),
            Value::Option(Some(inner)) => visitor.visit_some(Self::new(*inner, enter(depth)?)),
            Value::Seq(items) => seq_at(depth, items, visitor),
            Value::Map(entries) => map_at(depth, entries, visitor),
            Value::Named(_, body) => Self::body(*body, depth).untyped(visitor),
        }
    }
}

/// A whole number at the narrowest width of its sign that holds it, as RON's untyped read offers one (`parse.rs`
/// 1479-1528): one written with `-` (`-0` included, so `signed`) at the narrowest signed width, any other at the
/// narrowest unsigned width. The one ladder: the text read (`de.rs`, `any_number`) and the tree (`Tree::untyped`) both
/// offer a whole number through it. Only a tree another deserializer built holds a number past 64 bits: an `i128`.
pub(crate) fn visit_int<'de, V: Visitor<'de>, E: de::Error>(
    v: i128,
    signed: bool,
    visitor: V,
) -> Result<V::Value, E> {
    if signed {
        if let Ok(v) = i8::try_from(v) {
            visitor.visit_i8(v)
        } else if let Ok(v) = i16::try_from(v) {
            visitor.visit_i16(v)
        } else if let Ok(v) = i32::try_from(v) {
            visitor.visit_i32(v)
        } else if let Ok(v) = i64::try_from(v) {
            visitor.visit_i64(v)
        } else {
            visitor.visit_i128(v)
        }
    } else if let Ok(v) = u8::try_from(v) {
        visitor.visit_u8(v)
    } else if let Ok(v) = u16::try_from(v) {
        visitor.visit_u16(v)
    } else if let Ok(v) = u32::try_from(v) {
        visitor.visit_u32(v)
    } else if let Ok(v) = u64::try_from(v) {
        visitor.visit_u64(v)
    } else {
        visitor.visit_i128(v)
    }
}

/// The elements of a `Seq`.
struct Items {
    items: std::vec::IntoIter<Value>,
    depth: usize,
}

impl<'de> SeqAccess<'de> for Items {
    type Error = Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(&mut self, seed: T) -> Result<Option<T::Value>, Error> {
        match self.items.next() {
            Some(item) => seed.deserialize(Tree::new(item, self.depth)).map(Some),
            None => Ok(None),
        }
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.items.len())
    }
}

/// The entries of a `Map`.
struct Entries {
    entries: std::vec::IntoIter<(Value, Value)>,
    value: Option<Value>,
    depth: usize,
}

impl<'de> MapAccess<'de> for Entries {
    type Error = Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>, Error> {
        match self.entries.next() {
            Some((key, value)) => {
                self.value = Some(value);
                seed.deserialize(Tree::new(key, self.depth)).map(Some)
            }
            None => Ok(None),
        }
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, Error> {
        match self.value.take() {
            Some(value) => seed.deserialize(Tree::new(value, self.depth)),
            None => Err(expected("a key before its value")),
        }
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.entries.len())
    }
}

/// An enum read from a `Named` value: the name is the variant, the body what the variant's kind reads.
struct TreeEnum {
    name: String,
    body: Tree,
}

impl<'de> EnumAccess<'de> for TreeEnum {
    type Error = Error;
    type Variant = Tree;

    fn variant_seed<S: DeserializeSeed<'de>>(self, seed: S) -> Result<(S::Value, Tree), Error> {
        let name: StringDeserializer<Error> = self.name.into_deserializer();
        Ok((seed.deserialize(name)?, self.body))
    }
}

impl<'de> VariantAccess<'de> for Tree {
    type Error = Error;

    /// A bare word.
    fn unit_variant(self) -> Result<(), Error> {
        match self.value {
            Value::Unit if self.bare => Ok(()),
            _ => Err(expected("a unit variant: its name alone")),
        }
    }

    /// One value in the parentheses.
    fn newtype_variant_seed<S: DeserializeSeed<'de>>(self, seed: S) -> Result<S::Value, Error> {
        let Self { value, depth, .. } = self;
        match only_element(value) {
            Some(item) => seed.deserialize(Self::new(item, enter(depth)?)),
            None => Err(expected("`(` after the variant's name")),
        }
    }

    fn tuple_variant<V: Visitor<'de>>(self, _len: usize, visitor: V) -> Result<V::Value, Error> {
        let Self { value, depth, .. } = self;
        match value {
            Value::Seq(items) => seq_at(depth, items, visitor),
            _ => Err(expected("`(` to open a tuple")),
        }
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        match self.value {
            Value::Unit if self.bare => Err(expected("`(` to open a struct")),
            _ => self.fields(visitor),
        }
    }
}

/// The one element of a one-element `Seq`.
fn only_element(value: Value) -> Option<Value> {
    match value {
        Value::Seq(items) if items.len() == 1 => items.into_iter().next(),
        _ => None,
    }
}

macro_rules! tree_int {
    ($($method:ident $visit:ident $ty:ty;)*) => {
        $(
            fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
                match self.value {
                    Value::Int(int) => match <$ty>::try_from(int.value) {
                        Ok(v) => visitor.$visit(v),
                        Err(_) => Err(Error::in_tree(ErrorKind::NumberRange)),
                    },
                    _ => Err(expected("an integer")),
                }
            }
        )*
    };
}

impl<'de> Deserializer<'de> for Tree {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        if is_tree(&visitor) { self.tree(visitor) } else { self.untyped(visitor) }
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.value {
            Value::Bool(b) => visitor.visit_bool(b),
            _ => Err(expected("a bool")),
        }
    }

    tree_int! {
        deserialize_i8 visit_i8 i8;
        deserialize_i16 visit_i16 i16;
        deserialize_i32 visit_i32 i32;
        deserialize_i64 visit_i64 i64;
        deserialize_u8 visit_u8 u8;
        deserialize_u16 visit_u16 u16;
        deserialize_u32 visit_u32 u32;
        deserialize_u64 visit_u64 u64;
    }

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.value {
            Value::Float(float) => visitor.visit_f32(float.narrow),
            Value::Int(int) => visitor.visit_f32(int.to_f32()),
            _ => Err(expected("a float")),
        }
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.value {
            Value::Float(float) => visitor.visit_f64(float.wide),
            Value::Int(int) => visitor.visit_f64(int.to_f64()),
            _ => Err(expected("a float")),
        }
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.value {
            Value::Char(c) => visitor.visit_char(c),
            _ => Err(expected("a char")),
        }
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.value {
            Value::String(s) => visitor.visit_string(s),
            _ => Err(expected("a string")),
        }
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_str(visitor)
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_byte_buf(visitor)
    }

    /// A list of integers, as the text read takes one; a string is the departure `Base64Bytes`.
    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.value {
            Value::Seq(_) => {
                let bytes = Vec::<u8>::deserialize(self)?;
                visitor.visit_byte_buf(bytes)
            }
            Value::String(_) => Err(Error::in_tree(ErrorKind::Refused(Departure::Base64Bytes))),
            _ => Err(expected("a list of bytes")),
        }
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let Self { value, depth, .. } = self;
        match value {
            Value::Option(None) => visitor.visit_none(),
            Value::Option(Some(inner)) => visitor.visit_some(Self::new(*inner, enter(depth)?)),
            _ => Err(expected("`Some` or `None`")),
        }
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.value {
            Value::Unit if !self.bare => visit_unit(self.depth, self.bare, visitor),
            _ => Err(expected("`()`")),
        }
    }

    /// The bare name or `()` (P-unit-struct-word, P-unit). A tree keeps `Name()` apart from `Name`, so it refuses
    /// `Name()` as the text read does (lenient only where the form is lost).
    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        let Self { value, depth, bare } = self.named(name)?;
        match value {
            Value::Unit => visit_unit(depth, bare, visitor),
            _ => Err(expected("`()`")),
        }
    }

    /// One value in parentheses, its name optional; a `Raw` captures only from text.
    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        if name == RAW_TOKEN {
            return Err(expected("a text: a `scofflaw::Raw` is captured from text, not from a `Value`"));
        }
        let Self { value, depth, .. } = self.named(name)?;
        match only_element(value) {
            Some(item) => visitor.visit_newtype_struct(Self::new(item, enter(depth)?)),
            None => Err(expected("`(` to open a newtype")),
        }
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let Self { value, depth, .. } = self;
        match value {
            Value::Seq(items) => seq_at(depth, items, visitor),
            _ => Err(expected("`[` to open a list")),
        }
    }

    fn deserialize_tuple<V: Visitor<'de>>(self, _len: usize, visitor: V) -> Result<V::Value, Error> {
        self.elements(visitor)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.named(name)?.elements(visitor)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let Self { value, depth, .. } = self;
        match value {
            Value::Map(entries) => map_at(depth, entries, visitor),
            _ => Err(expected("`{` to open a map")),
        }
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.named(name)?.fields(visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        match self.value {
            Value::Named(name, body) => {
                visitor.visit_enum(TreeEnum { name, body: Self::body(*body, self.depth) })
            }
            _ => Err(expected("an identifier")),
        }
    }

    /// A field's name (a `String` key) or a bare word.
    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.value {
            Value::String(s) => visitor.visit_string(s),
            Value::Named(name, body) if matches!(*body, Value::Unit) => visitor.visit_string(name),
            _ => Err(expected("an identifier")),
        }
    }

    /// Read in full and dropped, as the text read skips a value.
    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_any(visitor)
    }
}

macro_rules! forward {
    ($($method:ident($($arg:ident: $ty:ty),*);)*) => {
        $(
            fn $method<V: Visitor<'de>>(self, $($arg: $ty,)* visitor: V) -> Result<V::Value, Error> {
                Tree::new(self, 0).$method($($arg,)* visitor).map_err(in_tree)
            }
        )*
    };
}

/// A tree decoded into any type, by the tree's shape. Its errors stand `At::Tree`.
impl<'de> Deserializer<'de> for Value {
    type Error = Error;

    forward! {
        deserialize_any();
        deserialize_bool();
        deserialize_i8();
        deserialize_i16();
        deserialize_i32();
        deserialize_i64();
        deserialize_u8();
        deserialize_u16();
        deserialize_u32();
        deserialize_u64();
        deserialize_f32();
        deserialize_f64();
        deserialize_char();
        deserialize_str();
        deserialize_string();
        deserialize_bytes();
        deserialize_byte_buf();
        deserialize_option();
        deserialize_unit();
        deserialize_unit_struct(name: &'static str);
        deserialize_newtype_struct(name: &'static str);
        deserialize_seq();
        deserialize_tuple(len: usize);
        deserialize_tuple_struct(name: &'static str, len: usize);
        deserialize_map();
        deserialize_struct(name: &'static str, fields: &'static [&'static str]);
        deserialize_enum(name: &'static str, variants: &'static [&'static str]);
        deserialize_identifier();
        deserialize_ignored_any();
    }
}

impl IntoDeserializer<'_, Error> for Value {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}
