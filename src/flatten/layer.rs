//! The layers of a `Taken` (`super::Taken`), in a module of their own so that a layer is made and grown only here.
//!
//! A layer is made by `Layer::over` and grown by `Layer::add`, and each counts the mixins it puts into a layer, for
//! the library's tests (`added_count_for_tests`): every mixin put into a layer is counted. `Layer`'s fields are
//! private, so outside this module a `Layer { .. }` literal or a direct change of `added` does not compile. A copy of
//! a set that is made without putting it into a layer is not counted.

use std::sync::Arc;

use crate::FastSet;

#[cfg(feature = "testing")]
thread_local! {
    static ADDED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many mixins the last read on this thread put into a layer of a `Taken`, for the library's tests alone: each
/// mixin a flat adds to a set, and each a taker copies into one, none for a taker of a set that another's rests on or
/// that it takes whole (what is counted, and where, is in the module doc).
#[cfg(feature = "testing")]
#[doc(hidden)]
pub fn added_count_for_tests() -> usize {
    ADDED.with(std::cell::Cell::get)
}

/// Starts the count of a read at none.
#[cfg(feature = "testing")]
pub(super) fn reset_added_count() {
    ADDED.with(|count| count.set(0));
}

/// Counts `n` mixins put into a layer: the one place the count is bumped.
#[cfg(feature = "testing")]
fn count_added(n: usize) {
    ADDED.with(|count| count.set(count.get() + n));
}

#[cfg(not(feature = "testing"))]
fn count_added(_: usize) {}

/// One layer of a `Taken`: the mixins added over `below`, and how many mixins the two hold together.
pub(super) struct Layer {
    below: Option<Arc<Layer>>,
    added: FastSet<u32>,
    len: usize,
}

impl Layer {
    /// A layer of `added` over `below`.
    pub(super) fn over(below: Option<Arc<Layer>>, added: FastSet<u32>) -> Layer {
        let len = below.as_deref().map_or(0, |layer| layer.len) + added.len();
        count_added(added.len());
        Layer { below, added, len }
    }

    /// `lacking` added to this layer itself.
    pub(super) fn add(&mut self, lacking: FastSet<u32>) {
        count_added(lacking.len());
        self.len += lacking.len();
        self.added.extend(lacking);
    }

    /// How many mixins this layer and the ones under it hold together.
    pub(super) fn len(&self) -> usize {
        self.len
    }

    pub(super) fn contains(&self, no: u32) -> bool {
        let mut at = self;
        loop {
            if at.added.contains(&no) {
                return true;
            }
            match at.below.as_deref() {
                Some(below) => at = below,
                None => return false,
            }
        }
    }

    /// Whether `other` is this layer or one under it: then this set holds all of `other`'s.
    pub(super) fn rests_on(&self, other: &Layer) -> bool {
        let mut at = self;
        loop {
            if std::ptr::eq(at, other) {
                return true;
            }
            match at.below.as_deref() {
                Some(below) => at = below,
                None => return false,
            }
        }
    }

    /// The mixins of this set that `big` lacks.
    pub(super) fn lacking_in(&self, big: &Layer) -> FastSet<u32> {
        let mut lacking = FastSet::default();
        let mut at = Some(self);
        while let Some(layer) = at {
            lacking.extend(layer.added.iter().copied().filter(|&no| !big.contains(no)));
            at = layer.below.as_deref();
        }
        lacking
    }
}
