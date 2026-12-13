//! `part_name_of` reads a type's name from the probe without building the field names the probe could give: it makes no
//! allocation. `field_names` of the same probe does, which is the control that the counter sees an allocation here.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use scofflaw::{field_names, part_name_of};
use serde::Deserialize;

/// Counts the allocations and reallocations of the thread that asks, so the tests running beside each other on other
/// threads do not count into one another.
struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

fn count() {
    // Not an allocation: a `const` thread local with no destructor is read in place. A thread that is gone counts none.
    let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
}

// SAFETY: every call is passed on whole to `System`, whose contract it is.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// The allocations `run` makes on this thread, and what it gave.
fn allocations<R>(run: impl FnOnce() -> R) -> (usize, R) {
    let before = ALLOCATIONS.with(Cell::get);
    let result = run();
    (ALLOCATIONS.with(Cell::get) - before, result)
}

#[expect(dead_code, reason = "read for its shape alone")]
#[derive(Deserialize)]
struct Melee {
    bonus: i64,
    sides: i64,
}

#[expect(dead_code, reason = "read for its shape alone")]
#[derive(Deserialize)]
struct Pair(i64, i64);

#[expect(dead_code, reason = "read for its shape alone")]
#[derive(Deserialize)]
struct Weight(i64);

#[derive(Deserialize)]
struct Flag;

#[test]
fn part_name_of_makes_no_allocation_for_any_shape_it_names() {
    assert_eq!(allocations(part_name_of::<Melee>), (0, Some("Melee")));
    assert_eq!(allocations(part_name_of::<Pair>), (0, Some("Pair")));
    assert_eq!(allocations(part_name_of::<Weight>), (0, Some("Weight")));
    assert_eq!(allocations(part_name_of::<Flag>), (0, Some("Flag")));
}

/// The control: the counter sees the allocations `field_names` makes, so a zero above is a count and not a blind spot.
#[test]
fn field_names_of_a_struct_allocates() {
    let (made, names) = allocations(field_names::<Melee>);
    assert!(made > 0, "the counter saw no allocation");
    assert_eq!(names, Some(vec!["bonus".to_string(), "sides".to_string()]));
}
