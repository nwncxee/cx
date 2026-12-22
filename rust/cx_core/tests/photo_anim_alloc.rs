//! The animation's per-frame path allocates nothing: a counting allocator round a playing timeline and round run time.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use cx_core::alloy::sky::photo::Photo;
use cx_core::alloy::sky::photo::animate::*;
use cx_core::alloy::sky::{SKY_FLOATS, SkySession};

struct Counting;

thread_local! {
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        COUNT.with(|c| c.set(c.get() + 1));
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

#[test]
fn a_playing_frame_allocates_nothing() {
    let (mut s, mut p) = (SkySession::new(), Photo::new());
    let mut block = vec![0f32; SKY_FLOATS];
    p.enter();
    p.set_sky(true);
    p.anim_do(&s, DO_ON, 1, 0.0);
    assert!(p.set_base(&s, "astral"));
    let look = s.engine().looks().looks().iter().position(|l| l.id == "avernus").unwrap() as i32;
    for (cmd, arg) in [(DO_LOOK, look), (DO_DAY_PASSES, 0), (DO_CLEAR, 0)] {
        p.anim_do(&s, cmd, arg, 0.0);
        if cmd == DO_CLEAR {
            assert_eq!(p.anim_do(&s, DO_PLAY, 0, 0.0), DONE);
        }
        // the first pass through holds the looks' names and the engine's copy
        let mut now = 0.0;
        let mut frames = |n: usize| {
            for _ in 0..n {
                now += 1.0 / 60.0;
                p.flush(&mut s, now);
                assert!(s.engine().pack(now, &mut block));
            }
        };
        frames(1500);
        let before = COUNT.with(Cell::get);
        frames(1500);
        assert_eq!(COUNT.with(Cell::get) - before, 0, "command {cmd}");
    }
}
