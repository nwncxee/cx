//! Draws and passes that sit a frame out because their program or pipeline is still being built: with the textures still to come
//! ([`tex_workers`](super::tex_workers)), what an area load owes the screen. And the builds a frame did not go without, and the
//! long ones of a worker's, which the log names ([`built_here`], [`built_off_frame`]).
//!
//! What another program draws in the meantime, to the same picture, is not owed and does not count.
//!
//! **Threads:** the game thread counts and reads. The counts are atomics so a worker's log line may read them too.

use alloc::format;
use alloc::string::String;
use core::fmt::{Arguments, Write};
use core::sync::atomic::{AtomicI32, Ordering::Relaxed};

use cx_core::nui::overlay::TextBuf;

use crate::platform::sync::SpinMutex;
use crate::runtime::log::global_always;

/// A frame that stood still this long for a build is a hitch a player sees.
const HITCH_MS: f64 = 100.0;
/// A build off the frame that took this long is one a loading picture stays up for.
const LONG_MS: f64 = 1_000.0;
/// Bytes of a name. What does not fit is left out.
const NAME: usize = 96;

/// The frame being recorded, and the one before it.
struct LoadBuildsState {
    now: AtomicI32,
    last: AtomicI32,
    names: SpinMutex<Names>,
}

/// What the first of each to wait waits for: a load that stays for one build alone says which.
struct Names {
    now: TextBuf<NAME>,
    last: TextBuf<NAME>,
}

static BUILDS: LoadBuildsState = LoadBuildsState {
    now: AtomicI32::new(0),
    last: AtomicI32::new(0),
    names: SpinMutex::new(Names { now: TextBuf::new(), last: TextBuf::new() }),
};

/// One draw or pass sits this frame out until `what` is built.
pub fn waits(what: Arguments<'_>) {
    if BUILDS.now.fetch_add(1, Relaxed) == 0 {
        let mut name = TextBuf::new();
        let _ = name.write_fmt(what);
        BUILDS.names.lock().now = name;
    }
}

/// How many sit the frame being recorded out so far, which at its present is all of them. A pass whose result is kept reads it
/// before and after, and does not keep one that something is missing from.
pub fn so_far() -> i32 {
    BUILDS.now.load(Relaxed)
}

/// The frame has been presented: what sat it out is what [`count`] answers until the next one has.
pub fn frame_ends() {
    let n = BUILDS.now.swap(0, Relaxed);
    BUILDS.last.store(n, Relaxed);
    if n > 0 {
        let mut names = BUILDS.names.lock();
        names.last = names.now;
    }
}

/// How many sat the last frame out.
pub fn count() -> i32 {
    BUILDS.last.load(Relaxed)
}

/// Hands `to` what the first to sit out waits for, in the frame being recorded or, while none has, in the last one; empty where
/// none did in either.
pub fn named<T>(to: impl FnOnce(&str) -> T) -> T {
    let name = {
        let names = BUILDS.names.lock();
        if so_far() > 0 {
            names.now
        } else if count() > 0 {
            names.last
        } else {
            TextBuf::new()
        }
    };
    to(core::str::from_utf8(name.as_bytes()).unwrap_or_default())
}

/// The game's thread took `ms` over building `what` itself: the log names what a frame stood still for.
pub fn built_here(ms: f64, what: Arguments<'_>) {
    if let Some(line) = hitch(ms, what) {
        global_always(&line);
    }
}

fn hitch(ms: f64, what: Arguments<'_>) -> Option<String> {
    (ms >= HITCH_MS).then(|| format!("Alloy: a frame stood still {ms:.0} ms for {what}"))
}

/// A worker took `ms` over building `what`: the log names what a loading picture may have stayed up for. Any thread.
pub fn built_off_frame(ms: f64, what: Arguments<'_>) {
    if let Some(line) = long(ms, what) {
        global_always(&line);
    }
}

fn long(ms: f64, what: Arguments<'_>) -> Option<String> {
    (ms >= LONG_MS).then(|| format!("Alloy: a worker took {:.1} s over {what}", ms / 1000.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test of the counters, which every test of this program shares.
    #[test]
    fn a_frame_answers_for_what_sat_the_last_one_out_and_names_the_first() {
        let name = || named(str::to_owned);
        frame_ends();
        frame_ends();
        assert_eq!((so_far(), count(), name()), (0, 0, String::new()));
        waits(format_args!("pipeline {}", "sky"));
        waits(format_args!("the shadow maps"));
        assert_eq!((so_far(), count(), name().as_str()), (2, 0, "pipeline sky"), "the frame is not over");
        frame_ends();
        assert_eq!((so_far(), count(), name().as_str()), (0, 2, "pipeline sky"));
        waits(format_args!("the shadow maps"));
        assert_eq!((so_far(), count(), name().as_str()), (1, 2, "the shadow maps"));
        frame_ends();
        frame_ends();
        assert_eq!((count(), name()), (0, String::new()), "nothing sat it out");

        waits(format_args!("{}{}", "a name of ninety and more letters ".repeat(3), "and its end"));
        assert_eq!(name().len(), 0, "a piece that does not fit is left out whole");
        frame_ends();
        frame_ends();
    }

    #[test]
    fn a_build_a_frame_stood_still_for_or_a_picture_stayed_up_for_is_named() {
        assert_eq!(hitch(99.0, format_args!("pipeline sky")), None);
        let line = hitch(2835.2, format_args!("pipeline fluid water"));
        assert_eq!(line.as_deref(), Some("Alloy: a frame stood still 2835 ms for pipeline fluid water"));
        assert_eq!(long(999.0, format_args!("pipeline sky")), None);
        let line = long(2835.2, format_args!("pipeline fluid water"));
        assert_eq!(line.as_deref(), Some("Alloy: a worker took 2.8 s over pipeline fluid water"));
    }
}
