//! What every frame's binds go through allocates nothing: a counting allocator round it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use cx_alloy::frame::arena::ARENAS;
use cx_vk::types::BufferId;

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
fn a_frames_arena_allocates_nothing_once_open() {
    assert!(!ARENAS.lock().open(0, BufferId(1), 256).is_null());
    let (pass, engine) = ([1u8; 5744], [2u8; 512]);
    let before = COUNT.with(Cell::get);
    for frame in 0..8 {
        ARENAS.lock().head(0, |h| {
            h.rewind();
            assert!(h.pass(&pass, frame, 1.0, 0) >= 0 && h.engine(&engine) >= 0);
            let from = h.used;
            assert!(h.pass(&pass, frame, 1.0, from) >= from);
            h.abandon(from);
        });
        assert_eq!(ARENAS.lock().lend(0, 0, |a| a.stage(&[3; 64]).is_some()), Some(true));
    }
    assert_eq!(COUNT.with(Cell::get) - before, 0);
}
