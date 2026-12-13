//! The field names and the name of a part's type, read from what its derived `Deserialize` asks for, so a stacking rule
//! naming a field its part lacks is a fault at load without each part declaring its names by hand.
//!
//! Why a probe and not a list on each part: a derived `Deserialize` already knows its fields, and a second list would
//! drift from it. The invariant: a struct, a tuple struct, a newtype and a unit struct give their names (none for a
//! unit); any other shape (an enum, a flattened or hand-written `Deserialize`) gives no list, and its part is left
//! unchecked rather than faulted (a fix of 2026-11-15).
//!
//! The probe also reads the name serde gives the type (`part_name_of`), and it is read from serde because the decoder
//! refuses a part whose written name is not serde's name for the type (`src/de.rs`, `struct_name`): a name taken from
//! anywhere else could only repeat serde's or disagree with it. Each probe records only what its caller asks for, so
//! `part_name_of` builds no list of field names.

use std::fmt;

use serde::Deserializer;
use serde::de::{self, DeserializeOwned, Visitor};

/// The error that ends the probe once what was asked is taken. It holds no text, so ending the probe allocates nothing.
#[derive(Debug)]
struct Stop;

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("probe")
    }
}

impl std::error::Error for Stop {}

impl de::Error for Stop {
    fn custom<T: fmt::Display>(_: T) -> Self {
        Self
    }
}

/// A `Deserializer` that records what a derived struct asks for, then errs. It records only what its caller gave a
/// place for: `type_name`, the container name serde passes, and `field_names`, the field names it passes with it,
/// each left `None` for a shape the probe cannot read.
struct Probe<'a> {
    type_name: Option<&'a mut Option<&'static str>>,
    field_names: Option<&'a mut Option<Vec<String>>>,
}

impl Probe<'_> {
    /// Records the container's name and, built only if asked for, its field names, then ends the probe.
    fn record<T>(self, name: &'static str, field_names: impl FnOnce() -> Vec<String>) -> Result<T, Stop> {
        if let Some(out) = self.type_name {
            *out = Some(name);
        }
        if let Some(out) = self.field_names {
            *out = Some(field_names());
        }
        Err(Stop)
    }
}

impl<'de> Deserializer<'de> for Probe<'_> {
    type Error = Stop;

    fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Stop> {
        Err(Stop)
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        fields: &'static [&'static str],
        _: V,
    ) -> Result<V::Value, Stop> {
        self.record(name, || fields.iter().map(|f| (*f).to_string()).collect())
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        len: usize,
        _: V,
    ) -> Result<V::Value, Stop> {
        self.record(name, || (0..len).map(|at| at.to_string()).collect())
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(self, name: &'static str, _: V) -> Result<V::Value, Stop> {
        self.record(name, || vec!["0".to_string()])
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(self, name: &'static str, _: V) -> Result<V::Value, Stop> {
        self.record(name, Vec::new)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option unit
        seq tuple map enum identifier ignored_any
    }
}

/// A struct's field names in declaration order, `"0"` up to its length for a tuple struct, `"0"` for a newtype, none
/// for a unit struct; `None` for any other shape, which is then left unchecked.
pub fn field_names<T: DeserializeOwned>() -> Option<Vec<String>> {
    let mut names = None;
    let _ = T::deserialize(Probe { type_name: None, field_names: Some(&mut names) });
    names
}

/// The name serde gives `T` (its own name, or its `#[serde(rename)]`), which is the name a part of that type is
/// written under; `None` for a shape that gives none (an enum, a flattened or hand-written `Deserialize`).
pub fn part_name_of<T: DeserializeOwned>() -> Option<&'static str> {
    let mut name = None;
    let _ = T::deserialize(Probe { type_name: Some(&mut name), field_names: None });
    name
}
