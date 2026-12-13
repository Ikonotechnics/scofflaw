//! What a read reports beside the flattened lines: where each part and field came from, and the clashes of mixins.

use std::fmt;
use std::sync::Arc;

/// A field two or more of one entry's mixins gave a value, and what it came to.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Clash {
    /// The entry whose `with` list holds the mixins.
    pub id: String,
    pub part: String,
    pub field: String,
    /// Each mixin that gave the field a value, in order, a repeated one each time.
    pub mixins: Vec<String>,
    /// The field's text after: the stacked value, or the later mixin's with no rule.
    pub result: String,
    /// Whether a cap or a ladder's end cut the stack.
    pub held: bool,
    /// What the entry's own part or overwrite then made of the field: its text, or `its default` when the entry's whole
    /// part leaves it out; `None` when the entry's own lines leave the field alone.
    pub then: Option<String>,
}

impl fmt::Display for Clash {
    /// The line a world notes: `clash: sword Melee.bonus by sharp, keen: 4 (held), then 1 by sword`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "clash: {} {}.{} by {}: {}",
            self.id,
            self.part,
            self.field,
            self.mixins.join(", "),
            self.result
        )?;
        if self.held {
            f.write_str(" (held)")?;
        }
        if let Some(then) = &self.then {
            write!(f, ", then {then} by {}", self.id)?;
        }
        Ok(())
    }
}

/// A name the reader shares among every origin that holds it, an entry's id, a part's name or a file's,
/// made once a read: an origin holds thousands of the same few, and a copy of one is a count, not a string.
/// It reads as the `str` it holds and compares equal to one.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Word(Arc<str>);

impl Word {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for Word {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for Word {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl std::borrow::Borrow<str> for Word {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Word {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for Word {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.0, f)
    }
}

impl From<&str> for Word {
    fn from(text: &str) -> Self {
        Word(text.into())
    }
}

impl From<String> for Word {
    fn from(text: String) -> Self {
        Word(text.into())
    }
}

impl PartialEq<str> for Word {
    fn eq(&self, other: &str) -> bool {
        &*self.0 == other
    }
}

impl PartialEq<&str> for Word {
    fn eq(&self, other: &&str) -> bool {
        &*self.0 == *other
    }
}

impl PartialEq<String> for Word {
    fn eq(&self, other: &String) -> bool {
        *self.0 == **other
    }
}

impl PartialEq<Word> for str {
    fn eq(&self, other: &Word) -> bool {
        self == &*other.0
    }
}

impl PartialEq<Word> for &str {
    fn eq(&self, other: &Word) -> bool {
        *self == &*other.0
    }
}

impl PartialEq<Word> for String {
    fn eq(&self, other: &Word) -> bool {
        **self == *other.0
    }
}

/// Where a kept part, or a `uses` verb, was written.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Origin {
    /// The part's name, or the verb.
    pub name: Word,
    /// The id of the entry that wrote it.
    pub by: Word,
    /// That entry's file.
    pub file: Word,
    /// The id of the ancestor whose part or verb of the same name this replaced, if one did.
    pub over: Option<Word>,
}

/// A part removed by a `drop`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Dropped {
    pub name: Word,
    /// The id of the entry that dropped it.
    pub by: Word,
}

/// One field an overwrite set or a stacking rule combined.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FieldOrigin {
    /// The part's name.
    pub part: Word,
    pub field: Word,
    /// The field's text in the flattened part, RON as written or as stacked.
    pub value: String,
    /// The id of the entry whose overwrite set it.
    pub by: Word,
    /// That entry's file.
    pub file: Word,
    /// The id of the entry whose value this replaced: an earlier overwrite of the field, or else
    /// the writer of the part.
    pub over: Option<Word>,
    /// The mixins whose values were stacked into it, empty when none were.
    pub stacked: Vec<Word>,
}

/// Where everything in one flattened prefab came from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Origins {
    /// The kept parts, in the order the prefab holds them.
    pub parts: Vec<Origin>,
    /// The parts dropped and not written again after.
    pub dropped: Vec<Dropped>,
    /// The kept `uses` verbs.
    pub uses: Vec<Origin>,
    /// The fields of kept parts that an overwrite set, in the order they were set.
    pub fields: Vec<FieldOrigin>,
}
