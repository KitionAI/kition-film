//! What a search by id passes by, counted with the feature `count-passed`, which tests turn on: one tells an answer
//! that takes a few passes over a long timeline from one that searches it again for every clip.

use std::cell::Cell;

thread_local! {
    static PASSED: Cell<usize> = const { Cell::new(0) };
}

/// Called for each object a search by id compares. It does nothing without the feature.
#[inline]
pub fn one() {
    if cfg!(feature = "count-passed") {
        PASSED.with(|count| count.set(count.get().wrapping_add(1)));
    }
}

/// How many objects the searches in `run` passed by, on this thread.
pub fn by<T>(run: impl FnOnce() -> T) -> (T, usize) {
    let before = PASSED.with(Cell::get);
    let done = run();
    (done, PASSED.with(Cell::get).wrapping_sub(before))
}
