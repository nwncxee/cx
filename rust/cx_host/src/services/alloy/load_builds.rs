//! Draws and passes that sit a frame out because their program or pipeline is still being built: with the textures still to come
//! ([`tex_workers`](super::tex_workers)), what an area load owes the screen.
//!
//! **Threads:** the game thread counts and reads. The counts are atomics so a worker's log line may read them too.

use core::sync::atomic::{AtomicI32, Ordering::Relaxed};

/// The frame being recorded, and the one before it.
struct LoadBuildsState {
    now: AtomicI32,
    last: AtomicI32,
}

static BUILDS: LoadBuildsState = LoadBuildsState { now: AtomicI32::new(0), last: AtomicI32::new(0) };

/// One draw or pass sits this frame out for a build.
pub fn waits() {
    BUILDS.now.fetch_add(1, Relaxed);
}

/// How many sit the frame being recorded out so far: a pass whose result is kept reads it before and after, and does not
/// keep one that something is missing from.
pub fn so_far() -> i32 {
    BUILDS.now.load(Relaxed)
}

/// The frame is presented: what sat it out is what [`count`] answers until the next one is.
pub fn frame_ends() {
    BUILDS.last.store(BUILDS.now.swap(0, Relaxed), Relaxed);
}

/// How many sat the last frame out.
pub fn count() -> i32 {
    BUILDS.last.load(Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_answers_for_what_sat_the_last_one_out() {
        waits();
        waits();
        assert_eq!((so_far(), count()), (2, 0), "the frame is not over");
        frame_ends();
        assert_eq!((so_far(), count()), (0, 2));
        waits();
        assert_eq!(count(), 2);
        frame_ends();
        frame_ends();
        assert_eq!(count(), 0, "nothing sat it out");
    }
}
