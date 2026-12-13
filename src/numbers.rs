//! The read's numbers: each id a number, and one number for one part name and text anywhere in a read, each numbered
//! in order of first appearance. A number lives
//! only as long as the read: it never leaves it, and nothing sorts by one.

use std::hash::BuildHasher;
use std::ops::Range;

use hashbrown::HashTable;
use hashbrown::hash_table::Entry;

use crate::FastMap;
use crate::flatten::{self, Text};

/// Every id a read names, each a number: the kept entries' own ids in file order as they are kept, then the parents and
/// mixins they name. An id is hashed once here, and the walk looks parents and mixins up by number.
pub(crate) struct Names<'e> {
    numbers: FastMap<&'e str, u32>,
    /// The place in `kept` of the entry each number names; `None` for a name no kept entry is.
    kept: Vec<Option<usize>>,
}

impl<'e> Names<'e> {
    /// Room for `ids` names before either map grows.
    pub(crate) fn with_capacity(ids: usize) -> Self {
        Names {
            numbers: FastMap::with_capacity_and_hasher(ids, foldhash::fast::FixedState::default()),
            kept: Vec::with_capacity(ids),
        }
    }

    /// The number of `name`: the one it was given when first met, or the next one.
    pub(crate) fn number(&mut self, name: &'e str) -> u32 {
        let kept = &mut self.kept;
        *self.numbers.entry(name).or_insert_with(|| {
            // A name is at least a byte of some file, and each keeps over 40 bytes here: 2^32 of them would first have
            // held over 170 GB.
            #[expect(
                clippy::expect_used,
                reason = "2^32 distinct ids need over 170 GB held in this map first"
            )]
            let no = u32::try_from(kept.len()).expect("fewer than 2^32 distinct ids in a read");
            kept.push(None);
            no
        })
    }

    /// The place in `kept` of the entry `no` names, if one was kept.
    pub(crate) fn kept(&self, no: u32) -> Option<usize> {
        self.kept.get(usize::try_from(no).ok()?).copied().flatten()
    }

    /// The number of `name`, if the read met it.
    pub(crate) fn find(&self, name: &str) -> Option<u32> {
        self.numbers.get(name).copied()
    }

    /// Records that the entry numbered `no` is `kept`'s entry at `at`.
    pub(crate) fn keep(&mut self, no: u32, at: usize) {
        if let Some(slot) = usize::try_from(no).ok().and_then(|no| self.kept.get_mut(no)) {
            *slot = Some(at);
        }
    }
}

/// A kept entry's id, parent, mixins, drops and the names of the parts and overwrites it writes, as numbers, made once
/// a read so the walk hashes no name.
#[derive(Clone)]
pub(crate) struct Link {
    pub(crate) id: u32,
    /// The entry's file, as an index into the read's file list.
    pub(crate) file: u32,
    /// `None` when the entry names no parent.
    pub(crate) from: Option<u32>,
    with: Range<usize>,
    drop: Range<usize>,
    parts: Range<usize>,
    overwrites: Range<usize>,
}

/// Each kept entry's `Link`, by its place in `kept`, with every entry's mixins and drops in one list and every entry's
/// part and overwrite names in another.
pub(crate) struct Links {
    links: Vec<Link>,
    names: Vec<u32>,
    /// `None` for a text with no leading name, which the walk faults.
    parts: Vec<Option<u32>>,
}

impl Links {
    /// The links of `kept`'s entries, each name numbered by `names`, ids and part names in one numbering.
    /// `files` holds each kept entry's file number, by its place in `kept`.
    pub(crate) fn of<'e>(
        kept: &[(&'e str, &'e flatten::Entry<'e>)],
        files: &[u32],
        names: &mut Names<'e>,
    ) -> Self {
        let mut links = Vec::with_capacity(kept.len());
        let mut listed = Vec::new();
        let mut parts = Vec::new();
        for ((_, entry), &file) in kept.iter().zip(files) {
            let id = names.number(&entry.id);
            let from = (!entry.from.is_empty()).then(|| names.number(&entry.from));
            let mut span = |list: &mut Vec<u32>, of: &'e [std::borrow::Cow<'e, str>]| {
                let start = list.len();
                list.extend(of.iter().map(|name| names.number(name)));
                start..list.len()
            };
            let with = span(&mut listed, &entry.with);
            let drop = span(&mut listed, &entry.drop);
            let mut named = |text: &'e str| flatten::name_of(text).map(|name| names.number(name));
            let start = parts.len();
            parts.extend(entry.parts.iter().map(|written| named(written.text)));
            let written = start..parts.len();
            parts.extend(entry.overwrites.iter().map(|written| named(written.text)));
            let overwrites = written.end..parts.len();
            links.push(Link { id, file, from, with, drop, parts: written, overwrites });
        }
        Links { links, names: listed, parts }
    }

    /// The link of `kept`'s entry at `at`.
    pub(crate) fn get(&self, at: usize) -> Option<&Link> {
        self.links.get(at)
    }

    /// The numbers of the mixins `link`'s entry takes, in `with` order.
    pub(crate) fn with(&self, link: &Link) -> &[u32] {
        self.names.get(link.with.clone()).unwrap_or_default()
    }

    /// The numbers of the parts `link`'s entry drops, in `drop` order.
    pub(crate) fn drop(&self, link: &Link) -> &[u32] {
        self.names.get(link.drop.clone()).unwrap_or_default()
    }

    /// The number of each part `link`'s entry writes, in `parts` order.
    pub(crate) fn parts(&self, link: &Link) -> &[Option<u32>] {
        self.parts.get(link.parts.clone()).unwrap_or_default()
    }

    /// The number of each part `link`'s entry overwrites, in `overwrites` order.
    pub(crate) fn overwrites(&self, link: &Link) -> &[Option<u32>] {
        self.parts.get(link.overwrites.clone()).unwrap_or_default()
    }
}

/// Each distinct (part name, text) of a read and its number. A key's hash is made once, when it is first met, and kept
/// beside it, so the table never hashes a key again as it grows. A text is hashed once for every entry that shares it,
/// not once an entry: the entries of a line share their parts' texts (a span of a
/// file, or an overwrite's `Arc`), so a text met again is found by where it lies (`shared`) with no hash of its bytes.
/// A text met for the first time costs what an earlier version paid, the hash and the table's record: where it lies is
/// kept only when the text is met again, so a read that shares no text keeps `shared` empty and looks nothing up in it.
pub(crate) struct TextNumbers<'f> {
    table: HashTable<Numbered<'f>>,
    state: foldhash::fast::FixedState,
    /// Each text met more than once, by its address and length, with the name it was met with and its number. Every
    /// text met is held to the end of the read (a file's span, or an `Arc` a slot of the read's result keeps), so no
    /// address is reused for another text while this lives.
    shared: FastMap<(usize, usize), (&'f str, u32)>,
}

struct Numbered<'f> {
    hash: u64,
    name: &'f str,
    text: Text<'f>,
    no: u32,
}

impl<'f> TextNumbers<'f> {
    /// A numbering sized for `slots` part slots, the most distinct texts a read of them can hold.
    pub(crate) fn with_capacity(slots: usize) -> Self {
        TextNumbers {
            table: HashTable::with_capacity(slots),
            state: foldhash::fast::FixedState::default(),
            shared: FastMap::with_hasher(foldhash::fast::FixedState::default()),
        }
    }

    /// The number of `name` and `text`: the one it was given when first met, or the next one. A text met again where
    /// it lies, with the same name, takes its number with no hash of the text: its second meeting hashes it, finds it
    /// and keeps where it lies, and every later one finds it there.
    pub(crate) fn number(&mut self, name: &'f str, text: &Text<'f>) -> u32 {
        let lies = (text.as_str().as_ptr().addr(), text.as_str().len());
        if !self.shared.is_empty()
            && let Some(&(met, no)) = self.shared.get(&lies)
            && met == name
        {
            return no;
        }
        let hash = self.state.hash_one((name, text.as_str()));
        let next = self.table.len();
        let found = self.table.entry(
            hash,
            |kept| kept.hash == hash && kept.name == name && kept.text.as_str() == text.as_str(),
            |kept| kept.hash,
        );
        match found {
            Entry::Occupied(kept) => {
                let no = kept.get().no;
                self.shared.insert(lies, (name, no));
                no
            }
            Entry::Vacant(gap) => {
                // Each distinct text keeps a 48-byte record here, so a read reaching 2^32 of them would first have
                // held over 200 GB; the number cannot wrap on any machine that gets this far.
                #[expect(
                    clippy::expect_used,
                    reason = "2^32 distinct texts need over 200 GB held in this table first"
                )]
                let no = u32::try_from(next).expect("fewer than 2^32 distinct part texts in a read");
                gap.insert(Numbered { hash, name, text: text.clone(), no });
                no
            }
        }
    }
}
