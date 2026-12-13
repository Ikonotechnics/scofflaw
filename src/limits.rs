//! Caps on the size of what a read takes in, so a hostile or broken file set becomes a fault, not runaway work.

/// The caps of a read. A file over `file_bytes` faults whole, before it is scanned; the file whose entries carry the
/// read past `entries`, and each file after it, fault whole; an entry whose `from` chain is over `from_depth` parents,
/// whose `with` holds over `mixins` names, whose mixins nest deeper than `mixin_depth`, whose line takes more than
/// `line_mixins` distinct mixins, or whose line holds more than `line_parts` parts faults alone; the entry whose line
/// carries the read past `read_parts`, and each entry flattened after it, fault. At a cap the read is clean.
///
/// An entry's nesting (`mixin_depth`) is the most mixins one chain from it passes through, along `with` and `from`
/// both: a parent adds none and a mixin one, so a mixin's own mixins and its parent's mixins count, and an entry that
/// takes a mixin that takes another nests 2 deep. It is found as the entry's mixins are laid, from theirs, with no walk
/// of its own; past the cap the entry faults with `{id} takes mixins nested deeper than the limit of {n}
/// (Limits::mixin_depth)`, and its takers with that fault, as with any broken mixin or parent.
///
/// A line's mixins (`line_mixins`) are the distinct mixins it has taken: its own, its mixins' and its parents', each
/// counted once however many paths reach it. It is read from the line's set of them as each mixin's is taken, so it
/// costs no walk, and a line stops at the first mixin past the cap; past it the entry faults with `{id} takes more
/// distinct mixins than the limit of {n} (Limits::line_mixins)`, and its takers with that fault. What a taker's
/// unions of sets cost is bounded as `Taken`'s doc in `src/flatten.rs` says.
/// An entry is counted in its takers' lines but not its own, so an abstract entry whose line stands at the cap reads
/// clean and no entry can take it.
///
/// A line's parts (`line_parts`) are what it holds once flattened: its parts, its `uses` verbs, and the overwrites an
/// abstract entry holds for a part it does not have yet, each counted once. A child holds a copy of its parent's
/// line, so without a cap a parent of many parts and as many children asks for their product in memory from files a
/// few megabytes long. The line is counted before a parent's is copied, as each mixin is laid on it, and
/// when it is done; past the cap the entry faults with `{id} has a line of more parts than the limit of {n}
/// (Limits::line_parts)`, and its children and takers with that fault.
///
/// A read's parts (`read_parts`) are the parts of every line it flattens, each line counted when it is done: an
/// entry's, and the bare line of a mixin that has a parent. A line is held to what the read has left before a
/// parent's is copied into it, so a read past the cap copies no more. The entry whose line carries the read past the
/// cap faults with `{id} is past the read's limit of {n} parts (Limits::read_parts)`, and so does each entry
/// flattened after it, as each file after the one past `entries` faults: an entry is flattened after its parent and
/// its mixins and otherwise in the order the files give, so which entries those are is fixed by the file set.
/// `origins_of` flattens one entry's line and counts that line and what it inherits alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    pub file_bytes: usize,
    pub entries: usize,
    pub from_depth: usize,
    pub mixins: usize,
    pub mixin_depth: usize,
    pub line_mixins: usize,
    pub line_parts: usize,
    pub read_parts: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            file_bytes: 64 * 1024 * 1024,
            entries: 1_000_000,
            from_depth: 64,
            mixins: 64,
            mixin_depth: 64,
            line_mixins: 128,
            line_parts: 4_096,
            read_parts: 16_000_000,
        }
    }
}
