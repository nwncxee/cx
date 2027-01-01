//! **Where everything stands**: the world matrix of every object and part, who is carried by whom, which level of detail an object shows and
//! who is out of the world's view.
//!
//! An object is composed when something of it changed since: its place, its turn, its size, the scale of whoever carries it, or a mark that
//! says so ([`flag::MOVED`]). What rides a part is put there first, which composes its carrier before it, and whoever is composed takes along
//! what it carries ([`compose`]). C# calls for one object, for all that is marked, or for a frame's end; it reads and writes the [`Row`]s in
//! place and hears of the rest through [`Event`]s, in the order they came up, for the step's lists, the skins, the pointer's boxes and the log
//! are its own.
//!
//! What only the engine's memory can say is asked for: a call comes back with a question ([`ask`]), C# writes the answer where the question
//! was and calls [`Xforms::answered`]. The work goes on where it stopped, for its stack is a list here and not the processor's: a chain of
//! 256 carriers is no deeper for it than one.

use alloc::alloc::{alloc_zeroed, dealloc, handle_alloc_error};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::alloc::Layout;
use core::ops::{Deref, DerefMut, Index, IndexMut};

use compose::Halt;

mod attach;
mod audit;
mod compose;
mod levels;
pub(crate) mod math;
mod view;
mod world;

pub use levels::Level;
pub(super) use math::{abs, add, dot, dot4, sub, times};
#[cfg(test)]
pub(super) use math::build;
pub use math::{Mat, Quat, V3};
pub use view::{Gate, Looks};
pub(in crate::alloy::db) use world::{CREATURE, WIND};
pub use world::{Shell, World};

/// `ObjAnim`, the marks of the animation step on an object.
pub mod flag {
    /// Something wrote its pose or its place since it was composed.
    pub const MOVED: u32 = 1 << 5;
    pub const SKIN_DUE: u32 = 1 << 6;
    /// It was not posed yet.
    pub const POSE_OWED: u32 = 1 << 7;
    /// It was composed without what it carries, which is owed.
    pub const CHILDREN_DUE: u32 = 1 << 8;
}

/// [`Row::marks`].
pub mod mark {
    /// The game gave it a visual transform, whose values lie in the engine's memory.
    pub const ADJUSTED: u8 = 1;
    /// That is still on its way.
    pub const TRAVELS: u8 = 1 << 1;
    /// A behaviour that has run at least once puts it where it is.
    pub const PLACING: u8 = 1 << 2;
    /// It waits for its carrier to be composed.
    pub const WAITS: u8 = 1 << 3;
    /// [`Row::told_pos`] is somewhere.
    pub const TOLD: u8 = 1 << 4;
}

/// [`Row::model`].
pub mod model {
    pub const NONE: u8 = 0;
    pub const SOME: u8 = 1;
    pub const EFFECT: u8 = 2;
}

/// What an object was composed from, and whom it hangs with. Two cache lines, the first of which says whether anything is to be done.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C, align(64))]
pub struct Row {
    pub flags: u32,
    /// [`Head::pose_gen`] when it was composed, 0 for never.
    pub composed_at: i32,
    pub from_pos: V3,
    pub from_rot: Quat,
    pub from_scale: f32,
    /// The scale of whoever carries it.
    pub from_attach: f32,
    /// By how much it grows what it carries.
    pub vis_scale: f32,
    /// The first it carries, the next that the same one carries, and who that is; 0 for nobody.
    pub kid_head: i32,
    pub kid_next: i32,
    pub kid_of: i32,
    pub marks: u8,
    /// [`Self::snap_part`]'s, as the object rode it.
    pub snap_mode: u8,
    /// Somebody was attached to it at some time.
    pub carried: u8,
    pub model: u8,
    /// The clock of the parts' poses when it was composed.
    pub parts_at: i64,
    /// The part it was last put on, that part's and the scales' numbers then, and the object it was attached to, 0 for none.
    pub snap_part: i32,
    pub snap_gen: u32,
    pub snap_scales: u32,
    pub snap_to: u32,
    /// How often anything of its tree was composed.
    pub tree_gen: u32,
    /// How far its model reaches around its origin.
    pub bound: f32,
    /// Where it was when it was last marked for having moved.
    pub told_pos: V3,
    pub told_rot: Quat,
    pub pad: u32,
}

/// Why an object is composed, as `ComposeCause` numbers it.
pub mod cause {
    pub const OTHER: u8 = 0;
    pub const STEPPED: u8 = 1;
    pub const DIRTY_LIST: u8 = 2;
    pub const PART_MARK: u8 = 3;
    pub const CHILD: u8 = 4;
    pub const PARENT: u8 = 5;
    pub const COUNT: usize = 6;
}

/// How [`Xforms::one`] goes about it.
pub mod how {
    /// What it carries is owed instead of placed.
    pub const ALONE: u8 = 1;
    /// Only what it carries is placed.
    pub const CARRIED: u8 = 2;
    /// Only when something of it changed.
    pub const IF_STALE: u8 = 3;
}

/// What C# is asked, in [`Head::ask`].
pub mod ask {
    pub const NOTHING: i32 = 0;
    /// On which part behaviour `word` puts object `obj`: `part`, or [`super::NO_PART`] or [`super::FOREIGN`], and `pos`, how far beside it.
    pub const BEHAVIOUR: i32 = 1;
    /// What the visual transform of object `id` makes of `pos`, `rot` and `scale`, and whether it still `travels`.
    pub const VISUAL: i32 = 2;
    /// The `scale` that the visual transform of `id` has.
    pub const VISUAL_SCALE: i32 = 3;
    /// The `scale` of the interface.
    pub const INTERFACE: i32 = 4;
}

/// The behaviour names no part; it is none that attaches.
pub const NO_PART: i32 = -1;
pub const FOREIGN: i32 = -2;

/// A question, and its answer in the same place.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Ask {
    pub word: usize,
    pub obj: i32,
    pub id: u32,
    pub part: i32,
    pub travels: i32,
    pub pos: V3,
    pub rot: Quat,
    pub scale: f32,
}

/// What C# has to do after a call that is done, in this order. It calls for nothing meanwhile.
pub mod event {
    /// The object moved: it is stepped from now on if there is anything to do on it, or in any case when `value` is not 0.
    pub const MOVED: i32 = 1;
    /// The object is stepped from now on.
    pub const ACTIVE: i32 = 2;
    /// The object moved and was composed: its skin is due.
    pub const SKIN: i32 = 3;
    /// The object was carried along: its box for the pointer is another.
    pub const CARRIED: i32 = 4;
    /// The part object `obj` rides on `told` is gone; it rides the root instead.
    pub const LOST: i32 = 5;
    pub const ROOTED: i32 = 6;
    /// The chain of `obj` closes on itself; it is too long.
    pub const RING: i32 = 7;
    pub const DEEP: i32 = 8;
    /// `obj` is part of a tree and has scale `value`, so that nothing of it is drawn.
    pub const VANISHED: i32 = 9;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Event {
    pub what: i32,
    pub obj: i32,
    pub told: u32,
    pub value: f32,
}

/// What C# reads and writes of the whole.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Head {
    pub events: *const Event,
    pub events_n: i32,
    /// A new number says that everything has to be composed again.
    pub pose_gen: i32,
    /// Objects composed since the beginning.
    pub total: i64,
    /// Placed on a part; too deep, no part, a ring; off a behaviour, off none that attaches; moved beside it; carried, too deep to carry; found
    /// on the part they were on; on a part of a piece of the tree.
    pub snaps: i64,
    pub too_deep: i64,
    pub no_part: i64,
    pub rings: i64,
    pub by_behaviour: i64,
    pub foreign: i64,
    pub beside: i64,
    pub placed: i64,
    pub deep_kids: i64,
    pub unchanged: i64,
    pub on_piece: i64,
    /// By the manner of attachment.
    pub by_mode: [i64; 8],
    /// By [`cause`].
    pub by_cause: [i32; cause::COUNT],
    pub composed: i32,
    pub parts: i32,
    /// One more whenever an object shows another level of detail.
    pub lod_gen: i32,
    /// How many objects have levels.
    pub lod_n: i32,
    pub lod_swaps: i32,
    pub lod_held: i32,
    pub lod_settled: i32,
    /// One more whenever the scale of somebody who carries others changes.
    pub scales: u32,
    /// How far the lists of marked objects and parts were gone through, and whether that says nothing.
    pub objects_to: i32,
    pub parts_to: i32,
    pub unsettled: i32,
    /// The interface's scale that everybody on it was placed by.
    pub interface: f32,
    /// The eye the levels were chosen from, and the list of marks as it was then.
    pub lod_eye: V3,
    pub lod_mark: i64,
    pub ask: Ask,
}

impl Head {
    const NEW: Self = Self {
        events: core::ptr::null(), events_n: 0, pose_gen: 1, total: 0, snaps: 0, too_deep: 0, no_part: 0, rings: 0, by_behaviour: 0, foreign: 0, beside: 0, placed: 0, deep_kids: 0,
        unchanged: 0, on_piece: 0, by_mode: [0; 8], by_cause: [0; cause::COUNT], composed: 0, parts: 0, lod_gen: 0, lod_n: 0, lod_swaps: 0, lod_held: 0, lod_settled: 0, scales: 1,
        objects_to: 0, parts_to: 0, unsettled: 1, interface: 1.0, lod_eye: [f32::NAN; 3], lod_mark: -1,
        ask: Ask { word: 0, obj: 0, id: 0, part: 0, travels: 0, pos: [0.0; 3], rot: [0.0; 4], scale: 0.0 },
    };
}

/// Where C# finds all of it. None of it ever moves.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct View {
    pub head: *mut Head,
    pub rows: *mut Row,
    /// How often each object was composed.
    pub counts: *const i32,
    pub levels: *mut Level,
    /// The objects with levels, [`Head::lod_n`] of them.
    pub lod_list: *const i32,
    pub gate: *mut Gate,
}

/// Rows that are nought until they are first written, and cost nothing until then.
pub(super) struct Rows<T> {
    at: *mut T,
    n: usize,
}

/// What nought in every byte is a value of.
///
/// # Safety
/// It is one.
pub(super) unsafe trait Nought: Copy {}
// SAFETY: numbers and arrays of numbers.
unsafe impl Nought for u32 {}
// SAFETY: as above.
unsafe impl Nought for i32 {}
// SAFETY: as above.
unsafe impl Nought for f32 {}
// SAFETY: as above.
unsafe impl Nought for Row {}
// SAFETY: as above.
unsafe impl Nought for Level {}

impl<T: Nought> Rows<T> {
    pub(super) fn new(n: usize) -> Self {
        let n = n.max(1);
        let layout = Self::layout(n);
        // SAFETY: at least one row of a type that has a size.
        let at = unsafe { alloc_zeroed(layout) }.cast::<T>();
        if at.is_null() {
            handle_alloc_error(layout);
        }
        Self { at, n }
    }

    fn layout(n: usize) -> Layout {
        let Ok(l) = Layout::array::<T>(n).and_then(|l| l.align_to(64)) else { unreachable!("as many rows as the scene has") };
        l
    }
}

impl<T> Rows<T> {
    pub(super) fn len(&self) -> usize {
        self.n
    }

    /// Where they lie for as long as this lives.
    pub(super) fn lent(&self) -> *mut T {
        self.at
    }

    pub(super) fn get(&self, i: usize) -> Option<&T> {
        // SAFETY: a row; nobody writes one while this is in a call.
        (i < self.n).then(|| unsafe { &*self.at.add(i) })
    }
}

impl<T> Drop for Rows<T> {
    fn drop(&mut self) {
        let Ok(l) = Layout::array::<T>(self.n).and_then(|l| l.align_to(64)) else { return };
        // SAFETY: allocated in `new` as this.
        unsafe { dealloc(self.at.cast(), l) };
    }
}

impl<T> Index<usize> for Rows<T> {
    type Output = T;
    #[inline(always)]
    fn index(&self, i: usize) -> &T {
        assert!(i < self.n, "no such row");
        // SAFETY: a row; nobody writes one while this is in a call.
        unsafe { &*self.at.add(i) }
    }
}

impl<T> IndexMut<usize> for Rows<T> {
    #[inline(always)]
    fn index_mut(&mut self, i: usize) -> &mut T {
        assert!(i < self.n, "no such row");
        // SAFETY: as above.
        unsafe { &mut *self.at.add(i) }
    }
}

/// What C# reads and writes between two calls: in a place of its own, for a call has all of [`Xforms`] to itself and C#'s pointer would be
/// no good after it.
pub struct One<T>(*mut T);

impl<T> One<T> {
    pub(super) fn new(v: T) -> Self {
        Self(Box::into_raw(Box::new(v)))
    }

    /// Where it lies for as long as this lives.
    pub(super) fn lent(&self) -> *mut T {
        self.0
    }
}

impl<T> Drop for One<T> {
    fn drop(&mut self) {
        // SAFETY: made in `new`.
        drop(unsafe { Box::from_raw(self.0) });
    }
}

impl<T> Deref for One<T> {
    type Target = T;
    #[inline(always)]
    fn deref(&self) -> &T {
        // SAFETY: it lies there until this is dropped, and C# does not touch it while this is in a call.
        unsafe { &*self.0 }
    }
}

impl<T> DerefMut for One<T> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: as above.
        unsafe { &mut *self.0 }
    }
}

/// How deep a chain of carriers may be.
pub const MAX_CHAIN: u32 = if cfg!(miri) { 9 } else { 256 };

pub struct Xforms {
    pub head: One<Head>,
    pub gate: One<Gate>,
    rows: Rows<Row>,
    counts: Rows<i32>,
    /// By part, a number that changes when its matrix does while somebody rides its object.
    part_gen: Rows<u32>,
    part_seq: u32,
    levels: Rows<Level>,
    lod_list: Rows<i32>,
    events: Vec<Event>,
    work: compose::Work,
    audit: audit::Audit,
}

impl Xforms {
    /// How often object `i` was composed.
    #[cfg(test)]
    pub(super) fn composed_of(&self, i: usize) -> i32 {
        self.counts[i]
    }

    /// For `objects` objects and `parts` parts.
    pub fn new(objects: usize, parts: usize) -> Self {
        Self {
            head: One::new(Head::NEW),
            gate: One::new(Gate::NONE),
            rows: Rows::new(objects),
            counts: Rows::new(objects),
            part_gen: Rows::new(parts),
            part_seq: 1,
            levels: Rows::new(objects),
            lod_list: Rows::new(objects),
            events: Vec::with_capacity(256),
            work: compose::Work::default(),
            audit: audit::Audit::default(),
        }
    }

    /// Where it lies; `self` stays where it is from now on.
    pub fn view(&mut self) -> View {
        View { head: self.head.0, rows: self.rows.at, counts: self.counts.at, levels: self.levels.at, lod_list: self.lod_list.at, gate: self.gate.0 }
    }

    pub fn row(&mut self, i: usize) -> Option<&mut Row> {
        (i < self.rows.n).then(|| &mut self.rows[i])
    }

    /// The `k`th of what a call that is done says. (One that found nothing to do leaves the list as it was, and says that it has none.)
    #[inline]
    pub(super) fn said(&self, k: usize) -> Option<Event> {
        self.events[..self.head.events_n as usize].get(k).copied()
    }

    fn say(&mut self, what: i32, obj: usize, told: u32, value: f32) {
        self.events.push(Event { what, obj: obj as i32, told, value });
    }

    /// A new object has row `i`, that nothing is known of.
    pub fn seat(&mut self, w: &World, i: usize) {
        self.let_go(w, i);
        let r = &mut self.rows[i];
        *r = Row { flags: r.flags, vis_scale: 1.0, from_pos: [f32::NAN; 3], from_scale: f32::NAN, from_attach: r.from_attach, model: r.model, bound: r.bound, tree_gen: r.tree_gen, ..Row::default() };
        self.levels[i].near = 0.0;
        self.levels[i].far = 0.0;
    }

    /// Row `i` is off its carrier, carries nobody, was on no part, and has no levels. Who had a scale of it is composed without.
    pub fn let_go(&mut self, w: &World, i: usize) {
        self.unlink(i);
        self.forget_levels(w, i);
        let r = &mut self.rows[i];
        r.snap_part = -1;
        r.snap_to = 0;
        r.marks &= !mark::TOLD;
        let mut c = core::mem::take(&mut r.kid_head) as usize;
        while c != 0 {
            let k = &mut self.rows[c];
            k.kid_of = 0;
            let next = core::mem::take(&mut k.kid_next) as usize;
            // (a piece may be as large as before when who is on it is not)
            if (k.from_attach != 1.0 || w.is_piece(c)) && w.objects().live_at(c) {
                w.mark_object(c, compose::XFORM);
            }
            c = next;
        }
    }

    /// The tree of object `i` is another; `parts` are the rows of the one it had.
    pub fn new_tree(&mut self, i: usize, parts: core::ops::Range<usize>) {
        let end = parts.end.min(self.part_gen.n);
        if parts.start < end {
            self.part_seq = self.part_seq.wrapping_add(1);
            for p in parts.start..end {
                self.part_gen[p] = self.part_seq;
            }
        }
        let r = &mut self.rows[i];
        r.snap_part = -1;
        r.snap_to = 0;
    }
}

#[cfg(test)]
mod churn_tests;
#[cfg(test)]
mod levels_tests;
#[cfg(test)]
mod step_tests;
#[cfg(test)]
pub(super) mod tests;
#[cfg(test)]
mod told_tests;
#[cfg(test)]
mod view_tests;
