//! The pose palettes when there is no memory for more of them: whichever allocation is refused, C# is lent nothing that is gone or
//! shorter than it is told, no pose is lost, and the slot is there once there is memory again.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};

use cx_core::alloy::db::poses::{MarksView, Palette, PoseView, Poses, Turn};

/// Blocks of the thread under test that are remembered; it has some twenty at a time.
const BLOCKS: usize = 256;

thread_local! {
    static WATCHED: Cell<bool> = const { Cell::new(false) };
    /// Allocations until one is refused, 0 for none.
    static REFUSED: Cell<usize> = const { Cell::new(0) };
    static LIVE: RefCell<[(usize, usize); BLOCKS]> = const { RefCell::new([(0, 0); BLOCKS]) };
}

/// Refuses the allocation it is told to, and knows which blocks there are.
struct Refusing;

// SAFETY: the system's allocator, but for an allocation that is refused.
unsafe impl GlobalAlloc for Refusing {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if !WATCHED.get() {
            return unsafe { System.alloc(l) };
        }
        let left = REFUSED.get();
        REFUSED.set(left.saturating_sub(1));
        if left == 1 {
            return std::ptr::null_mut();
        }
        let p = unsafe { System.alloc(l) };
        LIVE.with_borrow_mut(|b| *b.iter_mut().find(|b| b.1 == 0).expect("few blocks") = (p as usize, l.size()));
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if WATCHED.get() {
            LIVE.with_borrow_mut(|b| b.iter_mut().filter(|b| b.0 == p as usize).for_each(|b| *b = (0, 0)));
        }
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static ALLOC: Refusing = Refusing;

/// Is there a block with room for `n` of `at`?
fn there<T>(at: *const T, n: usize) -> bool {
    let (from, to) = (at as usize, at as usize + n * size_of::<T>());
    n == 0 || LIVE.with_borrow(|b| b.iter().any(|&(p, len)| p <= from && to <= p + len))
}

/// All that C# is told of is there, and slot `i` of `taken` still holds the pose that was solved in it.
fn sound(poses: &Poses, taken: usize, posed: bool, what: &str) {
    // SAFETY: as C# reads it, between calls.
    let v: &PoseView = unsafe { &*poses.view() };
    let (slots, words) = (v.slots as usize, (v.slots as usize).div_ceil(64));
    assert!(there(v.now, slots) && there(v.before, slots), "{what}: the pair");
    assert!(there(v.solved, v.solvable as usize) && there(v.changed, words) && there(v.owner, slots), "{what}: the poses");
    for m in [&v.moved, &v.moved_before, &v.anew, &v.owed] {
        let m: &MarksView = m;
        assert!(there(m.slots, words) && there(m.lanes, slots), "{what}: the marks");
    }
    assert_eq!(v.top as usize, taken, "{what}");
    assert!(taken <= slots && taken <= v.solvable as usize, "{what}: no room for who is there");
    for i in 0..taken {
        // SAFETY: just looked up.
        unsafe {
            assert_eq!((*v.owner.add(i), (*v.solved.add(i)).0[0]), (-2, i as u32 + 1), "{what}: slot {i}");
            if posed {
                assert_eq!(((*v.now.add(i)).0[0], (*v.before.add(i)).0[0]), (i as u32 + 1, i as u32 + 1), "{what}: slot {i} is drawn");
            }
        }
    }
}

fn solve(poses: &Poses, slot: usize) {
    // SAFETY: a slot that was taken just now, written as C# does.
    unsafe {
        let v = &*poses.view();
        let at: *mut Palette = v.solved.add(slot);
        (*at).0[0] = slot as u32 + 1;
        *v.changed.add(slot / 64) |= 1 << (slot % 64);
    }
}

/// `n` slots taken, solved and posed for two frames.
fn with(n: usize) -> Poses {
    let mut poses = Poses::default();
    for i in 0..n {
        assert_eq!(poses.take(-2), Some(i));
        solve(&poses, i);
    }
    for _ in 0..2 {
        poses.pose(Turn::Over);
        poses.sent();
    }
    poses
}

#[test]
fn whichever_allocation_is_refused() {
    WATCHED.set(true);
    // the first slot of all; one past what can be solved; one past the pair's room
    for (had, at_least) in [(0, 18), (16, 2), (512, 18)] {
        let mut refused = 0;
        loop {
            let mut poses = with(had);
            sound(&poses, had, true, "before");
            let what = format!("{had} slots, allocation {} refused", refused + 1);
            REFUSED.set(refused + 1);
            let slot = poses.take(-2);
            let unspent = REFUSED.replace(0) != 0;
            assert_eq!(slot, unspent.then_some(had), "{what}");
            if unspent {
                break;
            }
            refused += 1;
            sound(&poses, had, true, &what);
            // the halves change places, and each is asked for the slot
            for _ in 0..2 {
                poses.pose(Turn::Over);
                sound(&poses, had, true, &what);
                poses.sent();
                REFUSED.set(1);
                assert_eq!(poses.take(-2), None, "{what}: and still there is none");
                REFUSED.set(0);
                sound(&poses, had, true, &what);
            }
            assert_eq!(poses.take(-2), Some(had), "{what}: there is memory again");
            solve(&poses, had);
            sound(&poses, had + 1, false, &what);
            poses.pose(Turn::Over);
            sound(&poses, had + 1, true, &what);
        }
        assert!(refused >= at_least, "{had} slots: {refused} allocations");
    }
    WATCHED.set(false);
}
