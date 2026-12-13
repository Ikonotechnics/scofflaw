//! The floor check every test that holds a count to a floor goes through, in a file of its own so `src/ends.rs`'s test
//! module includes it alone by `#[path]`; `mod.rs` re-exports it.

#![allow(clippy::expect_used)]

/// A floor's check, the one every test that holds a count to a floor goes through, `src/ends.rs`'s unit test too (it
/// includes this file by `#[path]`): short means fewer than the floor (`count < floor`), and what came short is `Some`,
/// else `None`. A count at its floor stands. Each floor is a named `const` (`VALUE_FLOOR`, `FLOOR`, ...), never a bare
/// number at the check, and the one rule, that a count short of its floor reads red and one at it stands, has the one
/// witness `short_of_is_fewer_than_the_floor` (`tests/conformance.rs`). A test that wants to show its own count
/// reaches the check keeps a witness of its own, as `the_ends_floor_reads_red_on_a_short_corpus` does.
///
/// The counts and floors are `u64` or `usize` (any integer that converts to `u64`, so `diff/`'s `MarkReach` passes its
/// `u64`s as they are); one that does not fit a `u64` is a panic, never a count bent to fit.
pub fn short_of<C, F>(count: C, floor: F, what: &str) -> Option<String>
where
    C: TryInto<u64>,
    F: TryInto<u64>,
    C::Error: std::fmt::Debug,
    F::Error: std::fmt::Debug,
{
    let count = count.try_into().expect("a count is a u64");
    let floor = floor.try_into().expect("a floor is a u64");
    (count < floor).then(|| format!("{count} {what}, fewer than the floor {floor}"))
}
