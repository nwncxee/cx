//! The frame's uniform arena: every block a bind reads -- a program's loose block, the pass block, the engine block --
//! is appended here at the device's offset alignment, uploaded ahead of the render pass that reads it, and the whole is
//! rewound once a frame. It never wraps: past its size a block is refused and the draw, bind or pass sits out, for a
//! list already recorded names the buffer. An episode of refusals is said once, and once for each pass ([`Refusals`]).
//!
//! **Who writes.** The bytes, the buffer and the rules are here. The shim's own fills still append blocks, and do it
//! without a call: they read and bump the [`ArenaHead`] it is lent. Everything with a rule goes through the exports:
//! [`ArenaHead::rewind`], [`ArenaHead::pass`], [`ArenaHead::engine`], [`ArenaHead::abandon`].
//!
//! **What an offset is good for.** Until [`ArenaHead::generation`] moves: whoever remembers an offset remembers the
//! generation with it. A rewind bumps it, and so does a pass given up after it staged something, whose upload never happens
//! ([`ArenaHead::abandon`]). No good either is one another queue uploads ([`ArenaHead::pass`]'s `since`).
//!
//! **Lifetime.** One seat per device ([`ArenaState::open`]), and one for a check's device that makes nothing (key 0).
//! A device that goes leaves its seat closed -- no room, no buffer, a new generation -- and its memory in place for the
//! next one, so the pointer the shim still holds always reads a closed arena and never a freed one.
//!
//! **Thread:** the game's, for the exports and for the shim's bumps alike. Lock order: [`ARENAS`] before
//! [`crate::colour::COLOUR`], a pass's own state and [`crate::encoded`].

use alloc::boxed::Box;
use alloc::vec::Vec;

use cx_core::alloy::renderer_batches::PB_PROBE_MIPS;
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::execute::encode::Encoder;
use cx_vk::types::{BufferBinding, BufferDescFfi, BufferId, BufferUse, MemoryKind};

use crate::device::PassDevice;

/// The arena's size: every bind's blocks in a frame.
pub const ARENA_CAP: usize = 4 << 20;

/// Its buffer's name on the device.
pub const LABEL: &str = "vk uniform arena";

/// [`ArenaHead::engine_at`] of a frame whose engine block did not fit: not asked for again before the rewind.
pub const ENGINE_REFUSED: i32 = -2;

/// Rewinds in a row with nothing refused that end an episode: some 5 s of play.
const QUIET_FRAMES: u16 = 300;

/// Why a block was refused last ([`Refusals::why`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Why {
    /// The arena had no room.
    Full = 1,
    /// Nothing answers to the program, or its terms lack what their kind reads.
    Refused = 2,
}

/// The passes that sit a frame out when a block of theirs is refused, by the shim's id (C# mirror `VkSit`).
pub const SITTERS: [&str; 13] = [
    "grass",
    "light shafts",
    "halos",
    "particles",
    "storm clouds",
    "storm",
    "precipitation",
    "rain crowns' pre-pass",
    "precipitation after the resolve",
    "highlight glow",
    "highlight mask",
    "air dust",
    "air ribbons and particles",
];

/// What was refused, and what of it was said: one line an episode for the arena, and one for each pass and reason.
/// An episode ends once [`QUIET_FRAMES`] rewinds passed with nothing refused.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Refusals {
    /// Two bits a pass of [`SITTERS`]: said full, said refused.
    said: u32,
    /// The rewinds left of the episode, 0 outside one.
    quiet: u16,
    /// The last refusal's [`Why`], 0 once taken or rewound.
    why: u8,
    full_said: u8,
}

impl Refusals {
    fn note(&mut self, why: Why) {
        (self.why, self.quiet) = (why as u8, QUIET_FRAMES);
    }

    /// The arena had no room; true when this episode has not said so yet.
    fn full(&mut self) -> bool {
        self.note(Why::Full);
        core::mem::replace(&mut self.full_said, 1) == 0
    }

    /// Pass `pass` sits out over the last refusal; the reason, when this episode has not said it of the pass yet. A
    /// refusal nobody noted is no lack of room.
    fn sits(&mut self, pass: u8) -> Option<Why> {
        let why = if core::mem::take(&mut self.why) == Why::Full as u8 { Why::Full } else { Why::Refused };
        self.quiet = QUIET_FRAMES;
        let bit = 1u32.checked_shl(u32::from(pass) * 2 + (why as u32 - 1)).unwrap_or(0);
        let news = self.said & bit == 0;
        self.said |= bit;
        news.then_some(why)
    }

    fn rewound(&mut self) {
        self.why = 0;
        self.quiet = self.quiet.saturating_sub(1);
        if self.quiet == 0 {
            *self = Self::default();
        }
    }
}

/// The arena as the shim reads and bumps it (C# mirror `RustAlloyArenaHead`, 56 bytes). Its address and `bytes` are
/// good for the life of the process.
#[derive(Debug)]
#[repr(C)]
pub struct ArenaHead {
    pub bytes: *mut u8,
    /// [`ARENA_CAP`], or 0 with no device behind it.
    pub cap: i32,
    /// The end of what is staged.
    pub used: i32,
    /// The device's uniform offset alignment, a power of two.
    pub align: i32,
    /// How many times it was rewound, changed hands or lost what a pass had staged.
    pub generation: i32,
    /// The pass block staged last, -1 for none, and the block's stamp and probe mips it was staged of.
    pub pass_at: i32,
    /// This frame's engine block: -1 until one is staged, [`ENGINE_REFUSED`] when it did not fit.
    pub engine_at: i32,
    pub pass_stamp: i64,
    pub pass_mips: f32,
    pub buffer: BufferId,
    pub refusals: Refusals,
}

impl ArenaHead {
    pub(super) fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: `bytes` came from a leaked box of ARENA_CAP bytes and `cap` is that or 0; `&mut self` is the only
        // live borrow of them, for the shim touches neither while a call is under way (one thread, no callback)
        unsafe { core::slice::from_raw_parts_mut(self.bytes, usize::try_from(self.cap).unwrap_or(0).min(ARENA_CAP)) }
    }

    /// Everything staged is gone, and with it every offset anyone remembers.
    pub fn rewind(&mut self) {
        self.used = 0;
        self.pass_at = -1;
        self.engine_at = -1;
        self.generation = self.generation.wrapping_add(1);
        self.refusals.rewound();
    }

    /// A block did not fit: said the first time of an episode.
    fn full(&mut self) {
        if self.refusals.full() {
            global_always(&alloc::format!(
                "AlloyRenderer: the Vulkan uniform arena is full at {} bytes -- what does not fit sits out",
                self.cap
            ));
        }
    }

    /// A block was refused for another reason than room: no program answers, or its terms are missing.
    pub fn refused(&mut self) {
        self.refusals.note(Why::Refused);
    }

    /// Pass `pass` of [`SITTERS`] sits this frame out, for a block of it was refused: said once an episode, with the reason.
    /// Cold: a pass given up.
    pub fn sits(&mut self, pass: u8) -> Option<Why> {
        // the engine block's refusal is remembered for the frame, so a later pass meets it without asking again
        if self.refusals.why == 0 && self.engine_at == ENGINE_REFUSED {
            self.refusals.why = Why::Full as u8;
        }
        let why = self.refusals.sits(pass)?;
        let name = SITTERS.get(usize::from(pass)).copied().unwrap_or("pass");
        let what = match why {
            Why::Full => "no room in the uniform arena",
            Why::Refused => "a block was refused (no program answers to its handle, or its terms are missing)",
        };
        global_always(&alloc::format!("AlloyRenderer: {name}: {what} -- not drawn while that lasts"));
        Some(why)
    }

    /// Appends `src`; its offset, or -1 when it does not fit.
    pub fn stage(&mut self, src: &[u8]) -> i32 {
        let (used, align) = (usize::try_from(self.used).unwrap_or(usize::MAX), usize::try_from(self.align).unwrap_or(1).max(1));
        let bytes = self.bytes_mut();
        let cap = bytes.len();
        let end = used.checked_next_multiple_of(align).and_then(|at| Some((at, at.checked_add(src.len())?)));
        let Some((at, end)) = end.filter(|&(_, end)| end <= cap) else {
            self.full();
            return -1;
        };
        bytes[at..end].copy_from_slice(src);
        self.used = end as i32;
        at as i32
    }

    /// `src` at `reuse` when the slice there already holds it, else appended ([`Self::stage`]).
    pub fn stage_or(&mut self, src: &[u8], reuse: i32) -> i32 {
        let staged = usize::try_from(self.used).unwrap_or(0);
        if let Ok(at) = usize::try_from(reuse)
            && let Some(end) = at.checked_add(src.len()).filter(|&end| end <= staged)
            && self.bytes_mut().get(at..end) == Some(src)
        {
            return reuse;
        }
        self.stage(src)
    }

    /// The pass block `block`, which its writer stamped `stamp`, with the probe's `mips` in place of its own: the copy
    /// staged last while both still say so, else a new one. A list on another queue passes the first offset its own
    /// upload covers in `since`: a copy below it rides a list that may still be running. -1 when there is no room.
    pub fn pass(&mut self, block: &[u8], stamp: i64, mips: f32, since: i32) -> i32 {
        if self.pass_at >= since && self.pass_stamp == stamp && self.pass_mips == mips {
            return self.pass_at;
        }
        let at = self.stage(block);
        if let Ok(a) = usize::try_from(at) {
            let m = a + PB_PROBE_MIPS;
            if m + 4 <= a + block.len() {
                self.bytes_mut()[m..m + 4].copy_from_slice(&mips.to_ne_bytes());
            }
        }
        (self.pass_at, self.pass_stamp, self.pass_mips) = (at, stamp, mips);
        at
    }

    /// The frame's engine block: `block` staged by its first reader, and that offset for every other. Negative when it
    /// did not fit, which is remembered: no later bind of the frame stages it again.
    pub fn engine(&mut self, block: &[u8]) -> i32 {
        if self.engine_at == -1 {
            let at = self.stage(block);
            self.engine_at = if at >= 0 { at } else { ENGINE_REFUSED };
            return at;
        }
        self.engine_at
    }

    /// What was staged from `from` on is never uploaded (its pass was given up, or not recorded): the shared blocks
    /// among it are staged again by their next reader, and a program's block too, by the new generation -- the ones already
    /// uploaded with it, which costs each a copy. The room is not handed back.
    pub fn abandon(&mut self, from: i32) {
        if self.used > from {
            self.generation = self.generation.wrapping_add(1);
        }
        if self.pass_at >= from {
            self.pass_at = -1;
        }
        if self.engine_at >= from {
            self.engine_at = -1;
        }
    }

    fn close(&mut self) {
        self.rewind();
        self.cap = 0;
        self.buffer = BufferId::NULL;
    }
}

/// One arena and the device it is on.
struct Seat {
    /// The device's key, 0 for a check's; meaningless while `!taken`.
    key: usize,
    taken: bool,
    head: *mut ArenaHead,
}

/// Every arena. A seat is made once and freed with its state alone: never, for [`ARENAS`].
pub struct ArenaState {
    seats: Vec<Seat>,
}

// SAFETY: the heads are reached under the owner's lock here, and by the shim on the one thread that calls (module docs).
unsafe impl Send for ArenaState {}

impl ArenaState {
    pub const fn new() -> Self {
        Self { seats: Vec::new() }
    }

    fn seat(&mut self, key: usize) -> *mut ArenaHead {
        if let Some(s) = self.seats.iter().find(|s| s.taken && s.key == key) {
            return s.head;
        }
        if let Some(s) = self.seats.iter_mut().find(|s| !s.taken) {
            (s.key, s.taken) = (key, true);
            return s.head;
        }
        let bytes = Box::leak(alloc::vec![0u8; ARENA_CAP].into_boxed_slice()).as_mut_ptr();
        let head = Box::leak(Box::new(ArenaHead {
            bytes,
            cap: 0,
            used: 0,
            align: 1,
            generation: 0,
            pass_at: -1,
            engine_at: -1,
            pass_stamp: 0,
            pass_mips: 0.0,
            buffer: BufferId::NULL,
            refusals: Refusals::default(),
        }));
        self.seats.push(Seat { key, taken: true, head });
        head
    }

    /// The arena of `key`, rewound, on `buffer` with offsets on `align` bytes (a power of two, at least a vec4). Null
    /// for an alignment that is none. Cold: once per device.
    pub fn open(&mut self, key: usize, buffer: BufferId, align: i32) -> *mut ArenaHead {
        if align < 16 || !(align as u32).is_power_of_two() {
            return core::ptr::null_mut();
        }
        let p = self.seat(key);
        // SAFETY: a seat's head is a leaked box, reached here alone while the lock is held (module docs)
        let h = unsafe { &mut *p };
        h.rewind();
        (h.cap, h.align, h.buffer) = (ARENA_CAP as i32, align, buffer);
        p
    }

    /// [`Self::open`] on a buffer of its own made on `dev`; a null [`ArenaHead::buffer`] when the device refused it.
    pub fn open_on(&mut self, dev: &impl PassDevice, align: i32) -> *mut ArenaHead {
        // opened again on a device that kept its seat: the buffer it has is the one lists name
        if let Some(buffer) = self.head(dev.key(), |h| h.buffer).filter(|b| !b.is_null()) {
            return self.open(dev.key(), buffer, align);
        }
        let desc = BufferDescFfi {
            bytes: ARENA_CAP as i64,
            usage: BufferUse::UNIFORM.bits(),
            memory: MemoryKind::Upload as u8,
            _pad: [0; 6],
        };
        let buffer = dev.buffer(&desc, LABEL, true).unwrap_or(BufferId::NULL);
        self.open(dev.key(), buffer, align)
    }

    /// The device was destroyed, and the buffer with it.
    pub fn forget(&mut self, key: usize) {
        for s in self.seats.iter_mut().filter(|s| s.taken && s.key == key) {
            // SAFETY: as in `open`
            unsafe { &mut *s.head }.close();
            s.taken = false;
        }
    }

    /// `f` over the arena of `key`; `None` when it has none open.
    pub fn head<R>(&mut self, key: usize, f: impl FnOnce(&mut ArenaHead) -> R) -> Option<R> {
        let s = self.seats.iter().find(|s| s.taken && s.key == key)?;
        // SAFETY: as in `open`
        Some(f(unsafe { &mut *s.head }))
    }

    /// `f` over the arena of `key` as one record takes it: what is staged from `from` on is the call's to upload, and
    /// what `f` stages joins it. `None` when there is no arena, or `from` is not inside what is staged.
    pub fn lend<R>(&mut self, key: usize, from: i32, f: impl FnOnce(&mut Arena<'_>) -> R) -> Option<R> {
        self.head(key, |h| {
            let (used, align, buffer) = (h.used, h.align, h.buffer);
            let mut a = Arena::new(h.bytes_mut(), from, used, align, buffer)?;
            let r = f(&mut a);
            let (used, full) = (a.used(), a.full);
            h.used = used as i32;
            if full {
                h.full();
            }
            Some(r)
        })?
    }
}

impl Drop for ArenaState {
    fn drop(&mut self) {
        for s in self.seats.drain(..) {
            // SAFETY: both were leaked by `seat`, `bytes` as `ARENA_CAP` of them, and nothing changed either pointer since
            unsafe {
                let head = Box::from_raw(s.head);
                drop(Box::from_raw(core::ptr::slice_from_raw_parts_mut(head.bytes, ARENA_CAP)));
            }
        }
    }
}

impl Default for ArenaState {
    fn default() -> Self {
        Self::new()
    }
}

/// The lifetime owner.
pub static ARENAS: SpinMutex<ArenaState> = SpinMutex::new(ArenaState::new());

/// The arena as one record borrows it ([`ArenaState::lend`]).
pub struct Arena<'a> {
    bytes: &'a mut [u8],
    from: usize,
    used: usize,
    align: usize,
    buffer: BufferId,
    /// The last block staged: an identical next one reuses it.
    last: Option<(usize, usize)>,
    /// A block of the call did not fit.
    full: bool,
}

impl<'a> Arena<'a> {
    /// `None` when the numbers do not describe an arena: an alignment that is not a power of two, or
    /// `from <= used <= bytes.len()` not holding.
    pub fn new(bytes: &'a mut [u8], from: i32, used: i32, align: i32, buffer: BufferId) -> Option<Self> {
        let (from, used, align) = (usize::try_from(from).ok()?, usize::try_from(used).ok()?, usize::try_from(align).ok()?);
        if !align.is_power_of_two() || from > used || used > bytes.len() || buffer.is_null() {
            return None;
        }
        Some(Self { bytes, from, used, align, buffer, last: None, full: false })
    }

    /// Appends `src` at the alignment; its binding on slot 0 (the plan places it on the declaration's), or `None`
    /// when the arena is full ([`ArenaState::lend`] says so). A block equal to the one staged last is that one again.
    pub fn stage(&mut self, src: &[u8]) -> Option<BufferBinding> {
        let at = match self.last {
            Some((at, n)) if n == src.len() && self.bytes[at..at + n] == *src => at,
            _ => {
                let at = self.used.next_multiple_of(self.align);
                let Some(end) = at.checked_add(src.len()).filter(|&e| e <= self.bytes.len()) else {
                    self.full = true;
                    return None;
                };
                self.bytes[at..end].copy_from_slice(src);
                self.used = end;
                self.last = Some((at, src.len()));
                at
            }
        };
        Some(BufferBinding { slot: 0, buffer: self.buffer, offset: at as i64, bytes: src.len() as i64 })
    }

    /// The arena's buffer, for a block the shim staged before the call.
    pub fn buffer(&self) -> BufferId {
        self.buffer
    }

    /// The end of what is staged.
    pub fn used(&self) -> usize {
        self.used
    }

    /// Records the upload of everything staged since the call began, rounded up to whole words inside the
    /// arena. Outside a render pass: the caller records it before the pass that reads the blocks.
    pub fn upload(&self, e: &mut Encoder) {
        let len = (self.used - self.from).next_multiple_of(4).min(self.bytes.len() - self.from);
        if len > 0 {
            e.update_buffer(self.buffer, self.from as i64, &self.bytes[self.from..self.from + len]);
        }
    }
}

#[cfg(test)]
mod tests;
