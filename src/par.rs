//! A map over a slice spread over the machine's cores on scoped threads, in order.

use std::num::NonZero;

/// `each` of `items`, in order, spread over the cores when every thread gets at least `least`.
pub fn par_map<T: Sync, R: Send>(items: &[T], least: usize, each: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let cores = std::thread::available_parallelism().map_or(1, NonZero::get);
    let threads = cores.min(items.len() / least.max(1)).max(1);
    if threads == 1 {
        return items.iter().map(&each).collect();
    }
    let size = items.len().div_ceil(threads);
    let each = &each;
    std::thread::scope(|scope| {
        let handles: Vec<_> = items
            .chunks(size)
            .map(|chunk| scope.spawn(move || chunk.iter().map(each).collect::<Vec<R>>()))
            .collect();
        let mut out = Vec::with_capacity(items.len());
        for handle in handles {
            match handle.join() {
                Ok(part) => out.extend(part),
                Err(panicked) => std::panic::resume_unwind(panicked),
            }
        }
        out
    })
}
