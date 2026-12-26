//! The mesh arena's owner: one [`Arena`] for the process behind one lock, placed by VMA's virtual blocks, and the threads
//! that cut the coarser levels of its meshes.
//!
//! **Threads:** any thread may load, read back and let go of a mesh; the pump, the device's answers and the edges are the
//! device's thread's. A draw reads the lent rows ([`Owner::lent`]) and takes no lock. **Lock:** the arena's, held for a call and
//! never while one of this library's threads is waited for, a buffer is made or a level is cut. An upload runs under it:
//! it copies into the device's staging memory and calls nothing that comes back here. With that memory full it first
//! submits and waits for the GPU, on a stalled one up to 10 s for each block, and whoever wants the arena waits as long.
//! No other lock of this process is taken inside it but what that upload takes.
//!
//! **Workers** take a job under the lock, cut without it, and leave the levels for the next pump.
//! A job whose range has gone meanwhile is dropped, before the cut or after it. They live as long as the process, and
//! wait on a wake-up that holds one post: whoever takes a job and leaves others posts again, so a burst wakes them all.
//! Where the OS gives no thread, the next job asks again. A panic in one ends the process, as anywhere in this library.

use alloc::boxed::Box;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering::*};

use cx_core::alloy::db::arena::shared::Head;
use cx_core::alloy::db::arena::store::Space;
use cx_core::alloy::db::arena::{Arena, LodJob};
use cx_host::platform::sync::LazyGlobal;
use cx_host::platform::thread::{self, OsLock, Wake};
use cx_host::services::alloy::scene_audit;
use cx_vk::api;

use crate::programs::worker::unpin;

/// A VMA virtual block.
pub struct Block(Option<Box<cx_vk::toolchain::vma::VirtualBlock>>);

// SAFETY: the block is VMA's bookkeeping alone, tied to no thread; `&mut` keeps it to one at a time.
unsafe impl Send for Block {}

impl Space for Block {
    fn make(size: u64) -> Option<Self> {
        api::tc_vblock_create(size).map(|b| Self(Some(b)))
    }
    fn place(&mut self, n: u32) -> Option<(u64, u32)> {
        // best fit: a hole is taken by the mesh that wastes the least of it
        let (handle, at) = api::tc_vblock_alloc(self.0.as_mut()?, u64::from(n), 1, true)?;
        Some((handle, at as u32))
    }
    fn free(&mut self, handle: u64) {
        if let Some(b) = &mut self.0 {
            api::tc_vblock_free(b, handle);
        }
    }
    fn used(&self) -> u64 {
        self.0.as_ref().map_or(0, |b| api::tc_vblock_used(b))
    }
}
impl Drop for Block {
    fn drop(&mut self) {
        if let Some(b) = self.0.take() {
            api::tc_vblock_destroy(b);
        }
    }
}

/// What a cut answers: the indices of each level, 0 for one that is not worth it, and their gains.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct CutSizes {
    pub count: [i32; 2],
    pub gain: [u8; 2],
}
/// Cuts the two coarser levels of a mesh into two runs as long as its own: indices and how many, positions and how many,
/// UVs and how many (or none), how far each vertex may move and how many of these (or none), the two runs, what came of
/// it. From any thread; it neither unwinds nor calls back in here.
pub type CutLevels = unsafe extern "C" fn(*const u16, i32, *const [f32; 3], i32, *const [f32; 2], i32, *const f32, i32, *mut u16, *mut u16, *mut CutSizes);

fn cut_levels(f: CutLevels, job: &mut LodJob) {
    let LodJob { indices, positions, uv, room, levels: [one, two], gains, .. } = job;
    let (n, mut sizes) = (indices.len(), CutSizes::default());
    one.resize(n, 0);
    two.resize(n, 0);
    // SAFETY: each pointer has as many elements as is said, and both runs have room for `n`.
    unsafe {
        f(
            indices.as_ptr(), n as i32, positions.as_ptr(), positions.len() as i32, uv.as_ptr(), uv.len() as i32,
            room.as_ptr(), room.len() as i32, one.as_mut_ptr(), two.as_mut_ptr(), &mut sizes,
        );
    }
    one.truncate(sizes.count[0].max(0) as usize);
    two.truncate(sizes.count[1].max(0) as usize);
    *gains = sizes.gain;
    // the mesh has served, and is let go of here rather than in the pump that places the levels
    (job.indices, job.positions, job.uv, job.room) = Default::default();
}

pub struct Owner<S> {
    lock: OsLock,
    arena: UnsafeCell<Arena<S>>,
    /// What `arena` lends: it never moves.
    head: *const Head,
    /// In a box of its own: a semaphore may not move once it is made, and the owner does.
    wake: Box<Wake>,
    /// A [`CutLevels`], null before there is one.
    cut: AtomicPtr<()>,
    /// Threads wanted, and those there are.
    workers: AtomicU32,
    started: AtomicU32,
}

// SAFETY: the arena is reached under the lock alone, and `head` is memory of atomics.
unsafe impl<S: Send> Sync for Owner<S> {}
// SAFETY: it owns all it points at.
unsafe impl<S: Send> Send for Owner<S> {}

impl<S: Space> Default for Owner<S> {
    fn default() -> Self {
        let arena = Arena::default();
        let wake = Box::new(Wake::new());
        wake.init();
        Self {
            lock: OsLock::new(),
            head: &raw const **arena.shared(),
            arena: UnsafeCell::new(arena),
            wake,
            cut: AtomicPtr::new(core::ptr::null_mut()),
            workers: AtomicU32::new(0),
            started: AtomicU32::new(0),
        }
    }
}

const NAMES: [&[u8]; 4] = [b"cx-lod-0\0", b"cx-lod-1\0", b"cx-lod-2\0", b"cx-lod-3\0"];

impl<S: Space> Owner<S> {
    /// One call on the arena. `f` does not call back in here, and waits for nothing but the device an upload goes to.
    pub fn with<R>(&self, f: impl FnOnce(&mut Arena<S>) -> R) -> R {
        let _held = self.lock.lock();
        // SAFETY: the lock is held, and every way to the arena is this one.
        f(unsafe { &mut *self.arena.get() })
    }

    pub fn lent(&self) -> &Head {
        // SAFETY: the arena owns it for as long as `self` lives, and it is only ever shared.
        unsafe { &*self.head }
    }

    /// Cuts levels with `cut` on `workers` threads from the first job on; on none of its own while `workers` is 0.
    pub fn cut_with(&self, cut: CutLevels, workers: u32) {
        self.cut.store(cut as *mut (), Release);
        self.workers.store(workers.min(NAMES.len() as u32), Release);
    }
    fn cutter(&self) -> Option<CutLevels> {
        let f = self.cut.load(Acquire);
        // SAFETY: `cut_with` stored it, a function of this type.
        (!f.is_null()).then(|| unsafe { core::mem::transmute::<*mut (), CutLevels>(f) })
    }

    /// Jobs wait: wakes a worker, after starting those that are not there yet.
    pub fn jobs_wait(&self, main: fn()) {
        // the place is taken before the thread is asked for: two that bring jobs at once start no more than are wanted
        let one_more = |n| (n < self.workers.load(Acquire)).then_some(n + 1);
        while let Ok(n) = self.started.fetch_update(AcqRel, Acquire, one_more) {
            if !thread::spawn_detached(NAMES[n as usize], main) {
                self.started.fetch_sub(1, AcqRel);
                break;
            }
        }
        self.wake.post();
    }

    /// Cuts the job `n` places from the front on the calling thread. False when there is none.
    pub fn cut_one(&self, n: usize) -> bool {
        let Some(cut) = self.cutter() else { return false };
        let (job, more) = self.with(|a| {
            let job = a.next_job(n).map(|j| (a.wants(&j), j));
            (job, a.cuts_waiting() > 0)
        });
        let Some((wanted, mut job)) = job else { return false };
        if more {
            self.wake.post();
        }
        if wanted {
            cut_levels(cut, &mut job);
            self.with(|a| a.cut_done(job));
        }
        true
    }

    /// A worker's life, while `going`.
    pub fn work(&self, going: impl Fn() -> bool) {
        while going() {
            if self.workers.load(Acquire) == 0 || !self.cut_one(0) {
                self.wake.wait(60_000);
            }
        }
    }
}

static ARENA: LazyGlobal<Owner<Block>> = LazyGlobal::new();

/// The process's arena.
pub fn arena() -> &'static Owner<Block> {
    ARENA.get_or_init(|| {
        let owner = Owner::default();
        // SAFETY: the arena in `owner` keeps it in a box of its own and lives as long as the process.
        scene_audit::arena_lends(unsafe { &*owner.head });
        owner
    })
}

/// One of the workers.
pub fn worker() {
    unpin();
    arena().work(|| true);
}

#[cfg(test)]
mod tests;
