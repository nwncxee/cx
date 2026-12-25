//! The blocks parsed models lie in, from the parse that made one until its bytes are given back.
//!
//! **Who frees:** the collector says that nobody holds a block any more ([`Blocks::dead`]). It may still be read by who took a
//! pointer from it this frame, so it waits for the game's thread, which lets go of it between two frames ([`Blocks::let_go`]).
//! From there on no thread can reach it, and whoever has the time gives the bytes back: the model workers, as `model_workers` says.
//! **Threads:** any, over the workers' gate, which is never held while bytes are given back.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicI64, Ordering};

/// Blocks handed out and not given back yet, and their bytes.
struct LiveState {
    blocks: AtomicI64,
    bytes: AtomicI64,
}

static LIVE: LiveState = LiveState { blocks: AtomicI64::new(0), bytes: AtomicI64::new(0) };

/// Blocks handed out and not given back yet, by every thread, and their bytes.
pub fn live() -> (i64, i64) {
    (LIVE.blocks.load(Ordering::Relaxed), LIVE.bytes.load(Ordering::Relaxed))
}

/// A block that was handed out. Dropping it gives the bytes back.
pub struct Block(Box<[u8]>);

impl Block {
    /// Hands `bytes` out: where they start and how many they are.
    pub fn hand_out(bytes: Vec<u8>) -> (*mut u8, usize) {
        let block = bytes.into_boxed_slice();
        let len = block.len();
        LIVE.blocks.fetch_add(1, Ordering::Relaxed);
        LIVE.bytes.fetch_add(len as i64, Ordering::Relaxed);
        (Box::into_raw(block).cast(), len)
    }

    /// Takes back what [`Self::hand_out`] handed out.
    ///
    /// # Safety
    /// `at` and `len` are what it returned, and nobody took them back before.
    pub unsafe fn back(at: *mut u8, len: usize) -> Self {
        // SAFETY: the caller's: a boxed slice of that length, and the only one to own it.
        Self(unsafe { Box::from_raw(core::ptr::slice_from_raw_parts_mut(at, len)) })
    }

    pub fn bytes(&self) -> usize {
        self.0.len()
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        LIVE.blocks.fetch_sub(1, Ordering::Relaxed);
        LIVE.bytes.fetch_sub(self.0.len() as i64, Ordering::Relaxed);
    }
}

/// The blocks nobody holds any more.
pub struct Blocks {
    /// In the order they died. The first `free` of them no thread can reach.
    dead: VecDeque<Block>,
    free: usize,
    /// The bytes of those.
    bytes: usize,
    /// Threads that give one back right now.
    in_hand: usize,
    /// Bytes given back since the game asked.
    gone: i64,
    /// The process ends, and drops them all at once.
    ending: bool,
}

impl Blocks {
    pub const fn new() -> Self {
        Self { dead: VecDeque::new(), free: 0, bytes: 0, in_hand: 0, gone: 0, ending: false }
    }

    /// Nobody holds this one any more.
    pub fn dead(&mut self, block: Block) {
        self.dead.push_back(block);
    }

    /// THE GAME'S THREAD, between two frames and with no thread it waits for at work: nobody reads what is dead by now.
    pub fn let_go(&mut self) {
        self.bytes += self.held();
        self.free = self.dead.len();
    }

    /// Bytes nobody holds that the game did not let go of.
    pub fn held(&self) -> usize {
        self.dead.iter().skip(self.free).map(Block::bytes).sum()
    }

    /// The process ends: from here on there is none to give back.
    pub fn end(&mut self) {
        self.ending = true;
    }

    /// Is there one to give back?
    pub fn waits(&self) -> bool {
        self.free > 0 && !self.ending
    }

    /// Bytes that wait to be given back.
    pub fn waiting(&self) -> usize {
        self.bytes
    }

    /// One to give back, which the caller drops without the gate and then says so ([`Self::given`]).
    pub fn take(&mut self) -> Option<Block> {
        if !self.waits() {
            return None;
        }
        let block = self.dead.pop_front()?;
        self.free -= 1;
        self.bytes -= block.bytes();
        self.in_hand += 1;
        Some(block)
    }

    /// The caller gave back the one it took, of so many bytes.
    pub fn given(&mut self, bytes: usize) {
        self.in_hand -= 1;
        self.gone += bytes as i64;
    }

    /// Does nothing wait, and has no thread one in hand?
    pub fn settled(&self) -> bool {
        !self.waits() && self.in_hand == 0
    }

    /// Those nobody holds, let go of or not.
    #[cfg(test)]
    pub fn dead_ones(&self) -> usize {
        self.dead.len()
    }

    /// Bytes given back since the last call.
    pub fn gone(&mut self) -> i64 {
        core::mem::take(&mut self.gone)
    }
}

impl Default for Blocks {
    fn default() -> Self {
        Self::new()
    }
}
