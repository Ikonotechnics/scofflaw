//! What a read faults for, as data and as words: `FaultKind` and its parts, the `Fault` of a file or an entry, and the
//! `EntryError` of an entry left out of a read.

use std::fmt;
use std::fmt::Write as _;

use crate::Error;
use crate::fields::FieldError;
use crate::origins::Word;
use crate::quote::quote;

/// The id a fault of a whole file carries, which no entry's id names.
pub(crate) const WHOLE_FILE: &str = "the whole file";

/// What a fault is, as data: one variant for each reason a read faults for, holding the names and numbers the reason's
/// text names, so a caller tells a missing parent from a loop without matching text. A name is held as written, and
/// `Display` writes the reason as `Fault::what` and `EntryError::what` carry it, each control character escaped
/// (`quote`), so `kind.to_string() == fault.what` for every kind but `Caller`, which writes nothing: a caller's own
/// fault has its text in `what` alone. An entry that fails because its parent or a mixin failed holds its parent's or
/// mixin's kind, so where a reason's text names the entry at fault, the variant's `entry` is that entry's id and may
/// differ from the id of the entry or fault that holds it.
///
/// ```
/// use scofflaw::{FaultKind, Parts, read_owned};
///
/// let read = read_owned(&Parts::default(), &[("a.scaffold", r#"[(id: "knife", from: "blade")]"#)]);
/// let why = read.get("knife").unwrap().line.as_ref().unwrap_err();
/// assert!(matches!(why.kind(), FaultKind::NoParent { parent } if parent == "blade"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FaultKind {
    /// The entry's `from` names no entry.
    NoParent { parent: Word },
    /// The entry's line of parents comes back to `at`.
    ParentsLoop { at: Word },
    /// The entry's parents and mixins come back to `at`.
    MixinsLoop { at: Word },
    /// `entry`'s chain of parents is deeper than `Limits::from_depth`.
    FromDepth { entry: Word, limit: usize },
    /// `entry` takes `count` mixins, over `Limits::mixins`.
    Mixins { entry: Word, count: usize, limit: usize },
    /// `entry` takes mixins nested deeper than `Limits::mixin_depth`.
    MixinDepth { entry: Word, limit: usize },
    /// `entry` takes more distinct mixins than `Limits::line_mixins`.
    LineMixins { entry: Word, limit: usize },
    /// `entry`'s line holds more parts than `Limits::line_parts`.
    LineParts { entry: Word, limit: usize },
    /// `entry` is past the read's `Limits::read_parts`.
    ReadParts { entry: Word, limit: usize },
    /// `entry` takes `mixin`, which no entry is.
    NoMixin { entry: Word, mixin: Word },
    /// `entry` takes `mixin`, which is not abstract.
    MixinNotAbstract { entry: Word, mixin: Word },
    /// `entry` drops `part`, which it does not inherit.
    DropsUninherited { entry: Word, part: Word },
    /// One of `entry`'s parts has no name; `text` is the part as written.
    PartNoName { entry: Word, text: String },
    /// `entry` writes `part` twice.
    PartTwice { entry: Word, part: Word },
    /// `entry` uses `verb` twice.
    VerbTwice { entry: Word, verb: Word },
    /// One of `entry`'s overwrites has text outside its values that the subset refuses, with the decode's own error.
    OverwriteRefused { entry: Word, error: Box<Error> },
    /// One of `entry`'s overwrites has no name; `text` is the overwrite as written.
    OverwriteNoName { entry: Word, text: String },
    /// `entry` overwrites `part` twice.
    OverwriteTwice { entry: Word, part: Word },
    /// `entry`'s overwrite of `part` has fields with no names, which `error` says.
    OverwriteUnnamed { entry: Word, part: Word, error: FieldError },
    /// `entry` overwrites `part`, which nothing above it has.
    OverwriteUnmet { entry: Word, part: Word },
    /// `entry`'s overwrite of `part` was refused when it was written into the part, as `error` says.
    OverwriteApply { entry: Word, part: Word, error: FieldError },
    /// `entry` writes `part`, which erases `overwrite_by`'s overwrite of it.
    ErasesOverwrite { entry: Word, part: Word, overwrite_by: Word },
    /// `entry`'s stack of `part`, of `field` unless the whole part, could not be made, for `why`.
    Stack { entry: Word, part: Word, field: Option<Word>, why: StackWhy },
    /// `entry` writes (or, with `list` the overwrites, overwrites) `part`, which no part is called; `near` is the part
    /// name the schema has that is nearest.
    UnknownPart { entry: Word, part: Word, list: EntryList, near: Option<Word> },
    /// `entry` writes (or, with `list` the overwrites, overwrites) `field` of `part`, which has no such field; `near`
    /// is the field name that is nearest.
    UnknownField { entry: Word, part: Word, field: Word, list: EntryList, near: Option<Word> },
    /// Made only by a read of one entry (`origins_of`), for an entry it did not need; a whole read never makes it.
    Unreached,
    /// A whole file, of `bytes`, is over `Limits::file_bytes`.
    FileBytes { bytes: usize, limit: usize },
    /// A whole file is too long for a span's offset, with the decode's own error.
    FileTooLong { error: Box<Error> },
    /// A whole file the subset refuses, with the decode's own error as the read made it.
    FileRefused { error: Box<Error> },
    /// A whole file the read reached past `Limits::entries`.
    Entries { limit: usize },
    /// A whole `stacking.scaffold` the subset refuses, with the decode's own error.
    StackingFileRefused { error: Box<Error> },
    /// A second entry of an id; the first is in `first_file`.
    DuplicateId { first_file: Word },
    /// A stacking rule names `part`, which no part is called.
    RuleNoPart { part: Word },
    /// A stacking rule names `field`, which `part` does not have.
    RuleNoField { part: Word, field: Word },
    /// A stacking rule's `neutral` rung is not on its `ladder`.
    RuleNoNeutral { neutral: Word, ladder: Vec<Word> },
    /// A stacking rule's `ladder` holds `rung` twice.
    RuleRungTwice { ladder: Vec<Word>, rung: Word },
    /// A stacking rule's `ladder` holds `rung`, which is not one word.
    RuleRungNotWord { ladder: Vec<Word>, rung: Word },
    /// Made by `Fault::new` or `EntryError::new`: a caller's own fault, its text all it has.
    Caller,
}

/// Why an entry's stack of a part or field could not be made (`FaultKind::Stack`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum StackWhy {
    /// The part's walk refused its text: no input reaches it.
    Walk,
    /// Reading or writing the field was refused.
    Field(FieldError),
    /// A value is no whole number, for a rule that adds.
    NotWhole { whose: Whose, value: Word },
    /// The sum passes the largest whole number.
    SumPasses,
    /// A value is no rung of the rule's ladder.
    OffLadder { whose: Whose, word: Word, ladder: Vec<Word> },
    /// The rule's ladder has more rungs than a whole number counts.
    LadderTooLong,
}

/// Whose value a stack's reason names.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Whose {
    /// The value the entry inherited.
    Inherited,
    /// This mixin's.
    Mixin(Word),
    /// The rule's own, its neutral rung.
    Rule,
}

/// Which of an entry's lists a name stood in (`FaultKind::UnknownPart`, `FaultKind::UnknownField`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EntryList {
    /// The entry's `parts`.
    Parts,
    /// The entry's `overwrites`.
    Overwrites,
}

impl fmt::Display for Whose {
    /// Whose value it is, a mixin's name escaped (`quote`) as `FaultKind`'s `Display` escapes it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let f = &mut Quoting(f);
        match self {
            Self::Inherited => f.write_str("the inherited value"),
            Self::Mixin(name) => f.write_str(name),
            Self::Rule => f.write_str("the rule"),
        }
    }
}

impl fmt::Display for StackWhy {
    /// The reason, its names escaped (`quote`) as `FaultKind`'s `Display` escapes them. Escaping is idempotent, so a
    /// `StackWhy` written inside a `FaultKind` reads the same.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let f = &mut Quoting(f);
        match self {
            Self::Walk => f.write_str("the part's walk refused its text"),
            Self::Field(error) => write!(f, "{error}"),
            Self::NotWhole { whose, value } => write!(f, "{whose} gives {value}, which is no whole number"),
            Self::SumPasses => f.write_str("the sum passes the largest whole number"),
            Self::OffLadder { whose, word, ladder } => {
                write!(f, "{whose} gives {word}, which the ladder {ladder:?} does not hold")
            }
            Self::LadderTooLong => f.write_str("the ladder is too long"),
        }
    }
}

/// A writer that escapes each chunk it is given (`quote`) on its way to the formatter it holds.
struct Quoting<'a, 'b>(&'a mut fmt::Formatter<'b>);

impl fmt::Write for Quoting<'_, '_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.write_str(&quote(text))
    }
}

impl fmt::Display for FaultKind {
    /// The reason as `Fault::what` and `EntryError::what` carry it, each control character escaped (`quote`); `Caller`
    /// writes nothing, its text is the fault's own.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_words(&mut Quoting(f))
    }
}

impl FaultKind {
    /// The reason's words, as the kinds hold the names: unescaped, for `fmt` to escape as it writes.
    fn write_words(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        let hint = |near: &Option<Word>| {
            near.as_ref().map(|name| format!(" (did you mean {name}?)")).unwrap_or_default()
        };
        match self {
            Self::NoParent { parent } => write!(f, "no parent {parent}"),
            Self::ParentsLoop { at } => write!(f, "its parents loop at {at}"),
            Self::MixinsLoop { at } => write!(f, "its parents and mixins loop at {at}"),
            Self::FromDepth { entry, limit } => {
                write!(
                    f,
                    "{entry} has a chain of parents deeper than the limit of {limit} (Limits::from_depth)"
                )
            }
            Self::Mixins { entry, count, limit } => {
                write!(f, "{entry} takes {count} mixins, over the limit of {limit} (Limits::mixins)")
            }
            Self::MixinDepth { entry, limit } => {
                write!(
                    f,
                    "{entry} takes mixins nested deeper than the limit of {limit} (Limits::mixin_depth)"
                )
            }
            Self::LineMixins { entry, limit } => {
                write!(
                    f,
                    "{entry} takes more distinct mixins than the limit of {limit} (Limits::line_mixins)"
                )
            }
            Self::LineParts { entry, limit } => {
                write!(f, "{entry} has a line of more parts than the limit of {limit} (Limits::line_parts)")
            }
            Self::ReadParts { entry, limit } => {
                write!(f, "{entry} is past the read's limit of {limit} parts (Limits::read_parts)")
            }
            Self::NoMixin { entry, mixin } => write!(f, "{entry} takes the mixin {mixin}, which no entry is"),
            Self::MixinNotAbstract { entry, mixin } => {
                write!(f, "{entry} takes {mixin} as a mixin, which is not abstract")
            }
            Self::DropsUninherited { entry, part } => {
                write!(f, "{entry} drops {part}, which it does not inherit")
            }
            Self::PartNoName { entry, text } => write!(f, "{entry} has a part with no name: {text}"),
            Self::PartTwice { entry, part } => write!(f, "{entry} writes the part {part} twice"),
            Self::VerbTwice { entry, verb } => write!(f, "{entry} uses the verb {verb} twice"),
            Self::OverwriteRefused { entry, error } => {
                write!(f, "{entry} has an overwrite refused at {error}")
            }
            Self::OverwriteNoName { entry, text } => {
                write!(f, "{entry} has an overwrite with no name: {text}")
            }
            Self::OverwriteTwice { entry, part } => write!(f, "{entry} overwrites {part} twice"),
            Self::OverwriteUnnamed { entry, part, error } => write!(
                f,
                "{entry} overwrites {part} with no named fields ({error}): a whole part is written in parts"
            ),
            Self::OverwriteUnmet { entry, part } => {
                write!(f, "{entry} overwrites {part}, which nothing above it has")
            }
            Self::OverwriteApply { entry, part, error } => write!(f, "{entry} overwrites {part}: {error}"),
            Self::ErasesOverwrite { entry, part, overwrite_by } => {
                write!(f, "{entry} writes {part}, which erases {overwrite_by}'s overwrite of it")
            }
            Self::Stack { entry, part, field, why } => {
                write!(f, "{entry} stacks {part}")?;
                if let Some(field) = field {
                    write!(f, ".{field}")?;
                }
                write!(f, ": {why}")
            }
            Self::UnknownPart { entry, part, list, near } => {
                let doing = match list {
                    EntryList::Overwrites => "overwrites",
                    EntryList::Parts => "writes the part",
                };
                write!(f, "{entry} {doing} {part}, but no part is called {part}{}", hint(near))
            }
            Self::UnknownField { entry, part, field, list, near } => {
                match list {
                    EntryList::Overwrites => write!(f, "{entry} overwrites {part}'s {field}")?,
                    EntryList::Parts => write!(f, "{entry} writes {part} with the field {field}")?,
                }
                write!(f, ", but the part {part} has no field {field}{}", hint(near))
            }
            Self::Unreached => f.write_str("an entry the walk never reached"),
            Self::FileBytes { bytes, limit } => {
                write!(f, "the file is {bytes} bytes, over the limit of {limit} (Limits::file_bytes)")
            }
            Self::FileTooLong { error }
            | Self::FileRefused { error }
            | Self::StackingFileRefused { error } => {
                write!(f, "{error}")
            }
            Self::Entries { limit } => write!(f, "the read is past {limit} entries (Limits::entries)"),
            Self::DuplicateId { first_file } => {
                write!(f, "a second entry of this id; the first is in {first_file}")
            }
            Self::RuleNoPart { part } => write!(f, "no part is called {part}"),
            Self::RuleNoField { part, field } => write!(f, "the part {part} has no field {field}"),
            Self::RuleNoNeutral { neutral, ladder } => {
                write!(f, "the neutral rung {neutral} is not on the ladder {ladder:?}")
            }
            Self::RuleRungTwice { ladder, rung } => write!(f, "the ladder {ladder:?} holds {rung} twice"),
            Self::RuleRungNotWord { ladder, rung } => {
                write!(f, "the ladder {ladder:?} holds {rung}, which is not one word")
            }
            Self::Caller => Ok(()),
        }
    }
}

impl FaultKind {
    /// Whether this is one of the five reasons a whole file is faulted for: the file over `Limits::file_bytes`, too
    /// long for a span, refused by the subset, past `Limits::entries`, or a `stacking.scaffold` the subset refuses.
    #[must_use]
    pub fn is_whole_file(&self) -> bool {
        matches!(
            self,
            Self::FileBytes { .. }
                | Self::FileTooLong { .. }
                | Self::FileRefused { .. }
                | Self::Entries { .. }
                | Self::StackingFileRefused { .. }
        )
    }
}

/// One thing a file got wrong. It may gain fields, so code outside the crate makes one with `Fault::new` and reads
/// its fields by name; a struct literal is refused there:
///
/// ```compile_fail,E0639
/// let fault = scofflaw::Fault {
///     file: String::new(),
///     id: String::new(),
///     what: String::new(),
///     kind: scofflaw::FaultKind::Caller,
/// };
/// ```
///
/// ```
/// let fault = scofflaw::Fault::new("a.scaffold", "knife", "has no parent");
/// assert_eq!(fault.to_string(), "a.scaffold: knife: has no parent");
/// ```
///
/// Equality compares the kind with the rest. A fault a caller makes with `new` is a `Caller`, so it equals no read's
/// fault of the same words: that is meant, for a comparison that ignored the kind would hide a mismatch of reasons.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Fault {
    pub file: String,
    pub id: String,
    pub what: String,
    /// What the fault is, as data; `what` is its text.
    pub kind: FaultKind,
}

impl Fault {
    /// A fault of the entry `id` in `file`: `what` it got wrong. A caller that reports its own faults beside a read's
    /// makes them here, and its `kind` is `FaultKind::Caller`.
    pub fn new(file: impl Into<String>, id: impl Into<String>, what: impl Into<String>) -> Self {
        Self { file: file.into(), id: id.into(), what: what.into(), kind: FaultKind::Caller }
    }

    /// The fault of the entry `id` in `file` that `error` says left it out of a read: it keeps the error's text and
    /// kind. `Fault::new(file, id, error.what())` makes the same message with the kind `FaultKind::Caller`.
    pub fn of_entry(file: impl Into<String>, id: impl Into<String>, error: &EntryError) -> Self {
        Self { file: file.into(), id: id.into(), what: error.what.clone(), kind: (*error.kind).clone() }
    }

    /// Whether the fault is of a whole file, not of an entry: its kind says (`FaultKind::is_whole_file`), never its id,
    /// for an entry may be called "the whole file".
    #[must_use]
    pub fn is_whole_file(&self) -> bool {
        self.kind.is_whole_file()
    }

    /// The fault of `kind` in `file`, of the entry `id`, its text the kind's, each of the three escaped (`quote`) as
    /// the read does.
    pub(crate) fn of_kind(file: &str, id: &str, kind: FaultKind) -> Self {
        Self { file: quote(file).into_owned(), id: quote(id).into_owned(), what: kind.to_string(), kind }
    }

    /// The fault of `kind` in `file`, of a whole file: `kind` is one of the whole-file reasons
    /// (`FaultKind::is_whole_file`), or the fault would say it is not of a whole file.
    pub(crate) fn of_file(file: &str, kind: FaultKind) -> Self {
        debug_assert!(kind.is_whole_file(), "{kind:?} is no whole-file reason");
        Self::of_kind(file, WHOLE_FILE, kind)
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.file, self.id, self.what)
    }
}

/// Why an entry was left out of a read, so it has no line: its parent or a mixin is missing, a part it drops or
/// overwrites is not there, an overwrite's value is refused, and the like. Its `Display` is that reason alone, without
/// the file or the entry's id, which the entry already carries; `Fault::of_entry(file, id, &why)` makes the full
/// fault, and `kind` says which reason it is. It converts into a `String` with `?`.
///
/// ```
/// use scofflaw::{Parts, read_owned};
///
/// let read = read_owned(&Parts::default(), &[("a.scaffold", r#"[(id: "knife", from: "blade")]"#)]);
/// let why = read.get("knife").unwrap().line.as_ref().unwrap_err();
/// assert_eq!(why.to_string(), why.what());
/// assert!(why.what().contains("blade"));
/// ```
///
/// Equality compares the kind with the text. An error a caller makes with `new` is a `Caller`, so it equals no read's
/// error of the same words: that is meant, for a comparison that ignored the kind would hide a mismatch of reasons.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct EntryError {
    what: String,
    /// Boxed, so a `Result` that holds an `EntryError` stays small.
    kind: Box<FaultKind>,
}

impl EntryError {
    /// An entry's error made from its reason: for a caller that builds its own `ReadEntry` or `FlatEntry`, as a test
    /// does. Its `kind` is `FaultKind::Caller`.
    pub fn new(what: impl Into<String>) -> Self {
        Self { what: what.into(), kind: Box::new(FaultKind::Caller) }
    }

    /// The reason the entry was left out, as one line of text.
    pub fn what(&self) -> &str {
        &self.what
    }

    /// The reason the entry was left out, as data.
    pub fn kind(&self) -> &FaultKind {
        &self.kind
    }

    /// The error of `kind`, its text the kind's with each control character escaped (`quote`).
    pub(crate) fn of_kind(kind: FaultKind) -> Self {
        Self { what: kind.to_string(), kind: Box::new(kind) }
    }
}

impl fmt::Display for EntryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.what)
    }
}

impl std::error::Error for EntryError {}

impl From<EntryError> for String {
    fn from(error: EntryError) -> Self {
        error.what
    }
}
