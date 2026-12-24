//! What a texture slot says of itself where other threads read it: the lent columns and the head.
//!
//! Every field is an atomic, so a read beside a write is defined on both architectures. Who writes what:
//! - The GAME thread writes all of it, under the lock of the slots, but for the watches and the inbox, which it alone writes.
//! - A DECODE worker (`cx-tex`) writes, under the same lock, the words of a texture's `.txi` (`clamp`, `nearest`,
//!   `mipmap`, `txi_blend`, `txi_decal`), what those move in the head, and nothing else.
//!
//! Who reads without the lock, and why that is enough:
//! - The GAME thread reads what it wrote itself. A worker's `.txi` word it may see late, never torn: each is one byte.
//! - Route and stage WORKERS read while the game thread waits for them. The hand-over to a worker and back orders
//!   everything the game thread wrote before it, so an identity (`gen`, `state`) cannot move under a walk.
//! - A serial is stored with `Release` after the columns it speaks for and read with `Acquire` (`Volatile.Read`), so
//!   whoever sees the new serial sees the new columns: x86-64 gives that for plain stores, ARM64 only with the pair.

use alloc::alloc::{alloc_zeroed, dealloc, handle_alloc_error};
use core::alloc::Layout;
use core::ops::Deref;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicI32, AtomicI64, AtomicU8, AtomicU16, AtomicU32, AtomicU64, Ordering};

use crate::graphics::tex_table::{MAX_SLOTS, STATE_FREE};

/// Parts `add_dependent` may hand over before Rust has to take them ([`Head::inbox`]).
pub const INBOX: usize = 1024;

/// One element of a lent column.
pub trait Cell {
    type Value: Copy + PartialEq;
    fn get(&self) -> Self::Value;
    fn set(&self, v: Self::Value);
}

macro_rules! cell {
    ($($atomic:ty = $value:ty),*) => {$(
        impl Cell for $atomic {
            type Value = $value;
            #[inline]
            fn get(&self) -> $value { self.load(Ordering::Relaxed) }
            #[inline]
            fn set(&self, v: $value) { self.store(v, Ordering::Relaxed); }
        }
    )*};
}
cell!(AtomicU8 = u8, AtomicU16 = u16, AtomicU32 = u32, AtomicU64 = u64, AtomicI32 = i32, AtomicI64 = i64);

macro_rules! counts {
    ($($(#[$doc:meta])* $name:ident,)*) => {
        /// What the period line prints, each counted since the process began.
        #[repr(C)]
        pub struct Counts { $($(#[$doc])* pub $name: AtomicI64,)* }

        impl Counts {
            /// The counters as one list, in the order they are declared.
            pub fn all(&self) -> impl Iterator<Item = &AtomicI64> { [$(&self.$name),*].into_iter() }
        }
    };
}

counts! {
    acquires, hits, uploads, failed,
    /// Slots emptied, whatever the reason.
    retired,
    /// Slots sent to load again by a lost device.
    reloads,
    /// Parts marked at an arrival.
    marks,
    /// Acquires a full table refused.
    full,
    mints, previews, sampler_asks, sampler_done,
    /// Landed with coverage the decode could not decide.
    cov_unknown,
    bumpy_seen, env_seen,
    /// Dependent parts the full pool lost, and part numbers no part has.
    dep_overflow, dep_refused,
    handles_dropped, promotions, sync_loads,
    /// Slots out of generations, and out of use for good.
    worn,
}

/// Adds one. Only the lock's holder counts, so the read and the write need not be one step.
#[inline]
pub fn count(c: &AtomicI64) {
    c.set(c.get() + 1);
}

/// The registry's numbers, read in place. 256 bytes.
#[repr(C)]
pub struct Head {
    /// Moves with every answer a record feed reads off a slot.
    pub table_serial: AtomicI32,
    /// Moves when a settled slot's handle or validity changes.
    pub invalidate_serial: AtomicI32,
    /// Moves with every coverage or `.txi` classification answer.
    pub coverage_serial: AtomicI32,
    /// One past the highest slot ever handed out.
    pub high: AtomicI32,
    pub live: AtomicI32,
    pub idle_head: AtomicI32,
    pub idle_tail: AtomicI32,
    /// Lengths of the lists a caller asks for only when they hold something.
    pub graves: AtomicI32,
    pub dying: AtomicI32,
    pub sampler: AtomicI32,
    pub cycling: AtomicI32,
    pub rippling: AtomicI32,
    pub cov_changed: AtomicI32,
    pub stream_changed: AtomicI32,
    pub mask_landed: AtomicI32,
    /// Parts waiting in [`Shared::inbox`]. The game thread's alone.
    pub inbox: AtomicI32,
    pub resident_bytes: AtomicI64,
    pub idle_bytes: AtomicI64,
    pub peak_bytes: AtomicI64,
    pub counts: Counts,
}

macro_rules! columns {
    ($($(#[$doc:meta])* $name:ident: $cell:ty,)*) => {
        /// The lent memory: the head, a column per field, and the inbox. Zeroed when made, and never moved.
        #[repr(C)]
        pub struct Shared {
            pub head: Head,
            $($(#[$doc])* pub $name: [$cell; MAX_SLOTS],)*
            /// `(texture, part)` pairs the game thread leaves for the next call to take.
            pub inbox: [AtomicU32; 2 * INBOX],
        }

        /// Where C# finds each column.
        #[repr(C)]
        pub struct SharedView {
            pub head: *const Head,
            $(pub $name: *const $cell,)*
            pub inbox: *const AtomicU32,
        }

        impl Shared {
            pub fn view(&self) -> SharedView {
                SharedView { head: &raw const self.head, $($name: self.$name.as_ptr(),)* inbox: self.inbox.as_ptr() }
            }

            /// Does a slot still go by this id? Asked without the lock, the answer may be a moment old.
            pub fn names(&self, id: u32) -> bool {
                let i = super::slot_of(id);
                i != 0 && i < MAX_SLOTS && self.state[i].get() != STATE_FREE && self.slot_gen[i].get() == id >> 20
            }

            /// Every column takes what `from` holds. The heads stay as they are.
            pub fn copy_columns(&self, from: &Shared) {
                $(for (to, was) in self.$name.iter().zip(&from.$name) { to.set(was.get()); })*
            }
        }
    };
}

columns! {
    /// The generation a live handle to the slot carries.
    slot_gen: AtomicU32,
    revision: AtomicU32,
    refs: AtomicI32,
    bytes: AtomicI64,
    /// The image's name and its bindless handle, 0 until it lands.
    name: AtomicU32,
    handle: AtomicU64,
    pend: AtomicU8,
    state: AtomicU8,
    detached: AtomicU8,
    /// The name is the preview's: the slot still loads.
    preview: AtomicU8,
    /// What the resource tables resolved the name to, and what was asked for.
    kind: AtomicU8,
    asked: AtomicU8,
    /// A diffuse whose alpha cuts its part.
    cuts: AtomicU8,
    coverage: AtomicU8,
    /// Quantized fractions of holes and of graded alpha.
    holes: AtomicU8,
    graded: AtomicU8,
    bumpy: AtomicU8,
    env_map: AtomicU8,
    plt_layers: AtomicU16,
    clamp: AtomicU8,
    nearest: AtomicU8,
    mipmap: AtomicU8,
    /// The sampler still owed to the slot's image, and the axes an object set, which a `.txi` does not overwrite.
    wish: AtomicU8,
    overrides: AtomicU8,
    txi_blend: AtomicU8,
    txi_decal: AtomicU8,
    /// The slot runs a flipbook.
    flipbook: AtomicU8,
    /// The slot ripples.
    ripple: AtomicU8,
    /// An urgent job is queued for the slot.
    urgent: AtomicU8,
    /// A busy retry waits for the slot, whether it goes the urgent way, and how many there were.
    busy: AtomicU8,
    busy_urgent: AtomicU8,
    attempts: AtomicU8,
    /// Watches the game thread sets: the next landing or failure moves a caster's mask; 1 when only an alpha matters, 2 for any.
    mask_watch: AtomicU8,
    stream_watch: AtomicU8,
    /// The next located file is to be named in the log.
    reset_source: AtomicU8,
    mean_ok: AtomicU8,
    mean_r: AtomicU32,
    mean_g: AtomicU32,
    mean_b: AtomicU32,
}

/// The owner of one [`Shared`]. A raw pointer and not a box: C# reads through its own copy of the address, which a
/// box's unique claim would deny.
pub struct Lent(NonNull<Shared>);

// SAFETY: it is memory of atomics alone, reached by shared reference.
unsafe impl Send for Lent {}
// SAFETY: as above.
unsafe impl Sync for Lent {}

impl Lent {
    pub fn new() -> Self {
        let layout = Layout::new::<Shared>();
        // SAFETY: the layout is not empty, and zeroes are a value of every field.
        let at = unsafe { alloc_zeroed(layout) };
        Self(NonNull::new(at.cast()).unwrap_or_else(|| handle_alloc_error(layout)))
    }
}

impl Default for Lent {
    fn default() -> Self {
        Self::new()
    }
}

impl Deref for Lent {
    type Target = Shared;
    fn deref(&self) -> &Shared {
        // SAFETY: made in `new`, freed only in `drop`.
        unsafe { self.0.as_ref() }
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        // SAFETY: allocated in `new` with this layout.
        unsafe { dealloc(self.0.as_ptr().cast(), Layout::new::<Shared>()) };
    }
}
