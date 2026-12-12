//! Area-scoped lifetime containers (`AreaEpoch`, `AreaSlot<T>`, `AreaOwned<T>`) that make leaking
//! per-area state across area transitions structurally impossible in Rust controllers.
//!
//! - [`AreaEpoch`] is a Verus-verified strictly monotonic area counter (never zero).
//! - [`AreaSlot<T>`] pairs a value with the epoch it was populated in; reading in a new epoch
//!   replaces the value with a fresh default before handing out `&mut T`.
//! - [`AreaOwned<T>`] owns an `Option<(u32, T)>` for the active area scene id and drops the
//!   previous area's `T` whole on `leave_area` or when entering a different scene.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Monotonic per-area epoch counter (starts at `1`; `0` is reserved for uninitialized slots).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct AreaEpoch {
    pub value: u64,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExAreaEpoch(AreaEpoch);
}

/// Create a fresh area epoch clock starting at `1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.value == 1u64,
        r.value > 0u64,
))]
pub fn new_area_epoch() -> AreaEpoch {
    AreaEpoch { value: 1 }
}

impl AreaEpoch {
    /// Create a fresh clock at epoch `1`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self { value: 1 }
    }

    /// Current non-zero area epoch.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == self.value,
    ))]
    pub fn current(&self) -> u64 {
        self.value
    }

    /// Advance to the next area epoch, invalidating every live [`AreaSlot`].
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).value > 0u64,
            old(self).value < u64::MAX,
        ensures
            final(self).value == old(self).value + 1u64,
            final(self).value > old(self).value,
            r == final(self).value,
    ))]
    pub fn advance(&mut self) -> u64 {
        self.value += 1;
        self.value
    }
}

#[cfg(not(verus_keep_ghost))]
impl Default for AreaEpoch {
    fn default() -> Self {
        Self::new()
    }
}

/// Returns whether a slot stamped with `slot_epoch` must reset when accessed under `clock_epoch`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        clock_epoch > 0u64,
    ensures
        r == (slot_epoch != clock_epoch),
        (slot_epoch == 0u64) ==> r,
))]
pub fn slot_needs_reset(slot_epoch: u64, clock_epoch: u64) -> bool {
    slot_epoch != clock_epoch
}

/// Epoch-guarded container for per-area state: reading under a new [`AreaEpoch`] resets the inner
/// payload to a fresh value before returning `&mut T`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug)]
pub struct AreaSlot<T> {
    epoch: u64,
    value: T,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl<T> AreaSlot<T> {
    /// Wrap an initial value in an unattached slot (epoch `0`, so the first access resets it).
    pub const fn new(value: T) -> Self {
        Self { epoch: 0, value }
    }

    /// True iff this slot has already been populated in `clock`'s current epoch.
    pub fn is_current(&self, clock: AreaEpoch) -> bool {
        !slot_needs_reset(self.epoch, clock.current())
    }

    /// Borrow the current area's state, invoking `fresh` to replace the payload if `clock` moved.
    pub fn get_or_reset(&mut self, clock: AreaEpoch, fresh: impl FnOnce() -> T) -> &mut T {
        if slot_needs_reset(self.epoch, clock.current()) {
            self.value = fresh();
            self.epoch = clock.current();
        }
        &mut self.value
    }

    /// Borrow the current area's state, resetting to `T::default()` if `clock` moved.
    pub fn get(&mut self, clock: AreaEpoch) -> &mut T
    where
        T: Default,
    {
        self.get_or_reset(clock, T::default)
    }

    /// Explicitly drop and reset this slot without advancing the global [`AreaEpoch`].
    pub fn reset(&mut self)
    where
        T: Default,
    {
        self.epoch = 0;
        self.value = T::default();
    }
}

#[cfg(not(verus_keep_ghost))]
impl<T: Default> Default for AreaSlot<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

/// Drop-and-replace owner for an entire area's state keyed by `scene_id`.
/// Entering a new `scene_id` or calling [`leave_area`](Self::leave_area) drops the old `T` whole,
/// guaranteeing by Rust ownership that no field from the departed area can survive.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug)]
pub struct AreaOwned<T> {
    active: Option<(u32, T)>,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl<T> AreaOwned<T> {
    /// Start outside any area.
    pub const fn new() -> Self {
        Self { active: None }
    }

    /// Active scene id, or `None` when outside an area.
    pub fn scene_id(&self) -> Option<u32> {
        self.active.as_ref().map(|(id, _)| *id)
    }

    /// Enter `scene_id`: keeps the existing state if `scene_id` matches, otherwise drops the old
    /// area's state whole and constructs a fresh one with `init`.
    pub fn enter_area(&mut self, scene_id: u32, init: impl FnOnce() -> T) -> &mut T {
        let same = matches!(self.active, Some((id, _)) if id == scene_id);
        if !same {
            self.active = None;
            self.active = Some((scene_id, init()));
        }
        &mut self.active.as_mut().expect("active area set above").1
    }

    /// Leave the current area, dropping its entire state immediately.
    pub fn leave_area(&mut self) {
        self.active = None;
    }

    /// Immutable access to the active area's state, if any.
    pub fn current(&self) -> Option<&T> {
        self.active.as_ref().map(|(_, v)| v)
    }

    /// Mutable access to the active area's state, if any.
    pub fn current_mut(&mut self) -> Option<&mut T> {
        self.active.as_mut().map(|(_, v)| v)
    }
}

#[cfg(not(verus_keep_ghost))]
impl<T> Default for AreaOwned<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    #[derive(Default, Debug, Eq, PartialEq)]
    struct DummyArea {
        water_boxes: u32,
        underwater: bool,
    }

    #[test]
    fn area_slot_auto_resets_on_epoch_advance() {
        let mut clock = AreaEpoch::new();
        let mut slot = AreaSlot::<DummyArea>::default();
        assert!(!slot.is_current(clock));

        {
            let a = slot.get(clock);
            assert_eq!(a.water_boxes, 0);
            assert!(!a.underwater);
            a.water_boxes = 6;
            a.underwater = true;
        }
        assert!(slot.is_current(clock));
        assert_eq!(slot.get(clock).water_boxes, 6);

        let e2 = clock.advance();
        assert_eq!(e2, 2);
        assert!(!slot.is_current(clock));

        let fresh = slot.get(clock);
        assert_eq!(fresh.water_boxes, 0);
        assert!(!fresh.underwater);
        assert!(slot.is_current(clock));
    }

    #[test]
    fn area_owned_drops_departed_area_whole() {
        let drops = Cell::new(0u32);
        struct DropTracker<'a> {
            drops: &'a Cell<u32>,
            tag: u32,
        }
        impl Drop for DropTracker<'_> {
            fn drop(&mut self) {
                self.drops.set(self.drops.get() + 1);
            }
        }

        let mut world = AreaOwned::new();
        assert_eq!(world.scene_id(), None);
        {
            let a = world.enter_area(10, || DropTracker { drops: &drops, tag: 1 });
            assert_eq!(a.tag, 1);
        }
        // Same scene preserves state without dropping.
        assert_eq!(world.enter_area(10, || DropTracker { drops: &drops, tag: 99 }).tag, 1);
        assert_eq!(drops.get(), 0);

        // Entering a new scene drops the old area BEFORE creating the new one.
        let b = world.enter_area(20, || DropTracker { drops: &drops, tag: 2 });
        assert_eq!(b.tag, 2);
        assert_eq!(drops.get(), 1);
        assert_eq!(world.scene_id(), Some(20));

        world.leave_area();
        assert_eq!(drops.get(), 2);
        assert_eq!(world.scene_id(), None);
        assert!(world.current().is_none());
    }
}
