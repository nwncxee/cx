//! Pure retired-ghost collision guard state machine and AI-list partitioner.
//!
//! Vanilla NWN:EE keeps server-deleted in-area objects (`bNotInArea == 0`) alive for 45 s
//! (`FadeHoldMs = 45000`) after their 2 s fade detaches the gob from the scene (`Visible == 0`):
//! - Retired `CNWCPlaceable` instances keep their `.pwk` walkmesh in `CNWArea` until `~CNWCPlaceable()`.
//! - Retired `CNWCCreature` instances stay in `CClientAIList` and are checked by
//!   `CClientAIMaster::NoCreaturesOnLine` with no check on `Retired` or `Visible`.
//!
//! Both cause invisible, non-walkable walls that block WASD (`mode 2`), mouse-hold (`mode 1`), and
//! (for placeables) single-click `EvaluateNewWayPoints`, then dissolve 45 s later when `FadeObject` expires.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// `CNWCObject::visible` value once fade-out has landed and `FadeObject` has detached the gob.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FADE_STATE_OUT: u8 = 0;

/// Sanity cap on `CClientAIList::m_nLength` before scanning for retired creature ghosts.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_AI_LIST_OBJECTS: usize = 65_536;

/// Stack-allocated swap log cap for masking retired invisible creatures during one `NoCreaturesOnLine` call.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CREATURE_GHOST_SWAPS: usize = 256;

/// Fixed-capacity tracker for retired placeables whose `.pwk` walkmesh was unloaded while invisible
/// so a pre-expiry server re-add restores the walkmesh via `CNWCPlaceable::UpdateWalkMesh`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UNLOADED_WALKMESH_CAP: usize = 1024;

/// Returns `true` when an object is retired, set to expire, and already faded out (gob detached).
///
/// `PlaceableHold`-held placeables clear `fade_expire = 0` before the fade lands, so they always
/// return `false` and keep their walkmesh while held visible.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (retired != 0 && fade_expire != 0 && visible == FADE_STATE_OUT),
))]
pub fn is_invisible_retired(retired: i32, fade_expire: i32, visible: u8) -> bool {
    retired != 0 && fade_expire != 0 && visible == FADE_STATE_OUT
}

/// Action to take on a `CNWCPlaceable`'s walkmesh after `CNWCObject::FadeObject` steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceableWalkMeshAction {
    /// Leave the placeable's walkmesh state unchanged.
    None,
    /// Unload the placeable's `.pwk` walkmesh from `CNWArea` and set `staticObjectIndex = -1`.
    Unload,
    /// Re-register the placeable's `.pwk` walkmesh via `CNWCPlaceable::UpdateWalkMesh`.
    Reload,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExPlaceableWalkMeshAction(PlaceableWalkMeshAction);

} // verus!

/// Fixed-capacity set of placeable OIDs whose walkmesh was unloaded while retired and invisible.
/// Zero heap allocations; automatically resets when the active area pointer changes.
pub struct UnloadedWalkMeshSet {
    oids: [u32; UNLOADED_WALKMESH_CAP],
    len: usize,
    area_ptr: usize,
}

impl UnloadedWalkMeshSet {
    pub const fn new() -> Self {
        Self {
            oids: [0; UNLOADED_WALKMESH_CAP],
            len: 0,
            area_ptr: 0,
        }
    }

    /// Clears tracked OIDs whenever the active `CNWCArea` changes (previous area objects are gone).
    #[inline]
    pub fn sync_area(&mut self, area_ptr: usize) {
        if self.area_ptr != area_ptr {
            self.len = 0;
            self.area_ptr = area_ptr;
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn contains(&self, oid: u32) -> bool {
        let mut i = 0;
        while i < self.len {
            if self.oids[i] == oid {
                return true;
            }
            i += 1;
        }
        false
    }

    /// Inserts `oid` idempotently. Returns `false` only if the table is full and `oid` was not present.
    #[inline]
    pub fn insert(&mut self, oid: u32) -> bool {
        if self.contains(oid) {
            return true;
        }
        if self.len >= UNLOADED_WALKMESH_CAP {
            return false;
        }
        self.oids[self.len] = oid;
        self.len += 1;
        true
    }

    /// Removes `oid` via swap-remove. Returns `true` if `oid` was present.
    #[inline]
    pub fn remove(&mut self, oid: u32) -> bool {
        let mut i = 0;
        while i < self.len {
            if self.oids[i] == oid {
                self.len -= 1;
                self.oids[i] = self.oids[self.len];
                return true;
            }
            i += 1;
        }
        false
    }

    /// Evaluates one `CNWCPlaceable` after `CNWCObject::FadeObject` returns `fade_expired`.
    #[inline]
    pub fn step_fade(
        &mut self,
        oid: u32,
        fade_expired: bool,
        retired: i32,
        fade_expire: i32,
        visible: u8,
        static_object_index: i32,
    ) -> PlaceableWalkMeshAction {
        if fade_expired {
            self.remove(oid);
            return PlaceableWalkMeshAction::None;
        }
        if is_invisible_retired(retired, fade_expire, visible) {
            if static_object_index >= 0 && self.insert(oid) {
                return PlaceableWalkMeshAction::Unload;
            }
            return PlaceableWalkMeshAction::None;
        }
        if retired == 0 && self.remove(oid) {
            if static_object_index < 0 {
                return PlaceableWalkMeshAction::Reload;
            }
        }
        PlaceableWalkMeshAction::None
    }
}

/// Temporarily moves retired-invisible creature OIDs to the tail of `oids`, recording each swap in
/// `swaps` so [`restore_ghost_creatures`] restores `oids` to its exact prior order.
///
/// Checks `cursor` first so the blocking creature pointed at by `CClientAIList::m_nCurrentObject`
/// is always masked first even if more than `swaps.len()` ghosts exist simultaneously.
/// Returns `(active_len, swap_count)`.
pub fn partition_ghost_creatures<F>(
    oids: &mut [u32],
    cursor: i32,
    swaps: &mut [(usize, usize)],
    mut is_ghost: F,
) -> (usize, usize)
where
    F: FnMut(u32) -> bool,
{
    let mut active_len = oids.len();
    let mut swap_count = 0usize;
    if active_len == 0 || swaps.is_empty() {
        return (active_len, 0);
    }

    if cursor >= 0 {
        let c = cursor as usize;
        if c < active_len && is_ghost(oids[c]) {
            let tail = active_len - 1;
            if c != tail {
                oids.swap(c, tail);
            }
            swaps[swap_count] = (c, tail);
            swap_count += 1;
            active_len = tail;
        }
    }

    let mut i = active_len;
    while i > 0 {
        i -= 1;
        if swap_count >= swaps.len() {
            break;
        }
        if is_ghost(oids[i]) {
            let tail = active_len - 1;
            if i != tail {
                oids.swap(i, tail);
            }
            swaps[swap_count] = (i, tail);
            swap_count += 1;
            active_len = tail;
        }
    }

    (active_len, swap_count)
}

/// Replays recorded swaps in reverse order so `oids` returns bit-for-bit to its original order.
pub fn restore_ghost_creatures(oids: &mut [u32], swaps: &[(usize, usize)]) {
    let mut k = swaps.len();
    while k > 0 {
        k -= 1;
        let (a, b) = swaps[k];
        if a != b && a < oids.len() && b < oids.len() {
            oids.swap(a, b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invisible_retired_predicate() {
        // Live object.
        assert!(!is_invisible_retired(0, 0, 1));
        assert!(!is_invisible_retired(0, 1, 0));
        // PlaceableHold-held placeable (retired=1, fade_expire=0, visible=0).
        assert!(!is_invisible_retired(1, 0, 0));
        // Still fading out (visible=3).
        assert!(!is_invisible_retired(1, 1, 3));
        // Retired + expiring + detached/invisible.
        assert!(is_invisible_retired(1, 1, 0));
    }

    #[test]
    fn placeable_unload_and_readd_lifecycle() {
        let mut set = UnloadedWalkMeshSet::new();
        set.sync_area(0x1000);

        // Still fading out -> no action.
        assert_eq!(
            set.step_fade(42, false, 1, 1, 3, 7),
            PlaceableWalkMeshAction::None
        );
        // Faded out while retired + expiring with valid walkmesh -> Unload once.
        assert_eq!(
            set.step_fade(42, false, 1, 1, 0, 7),
            PlaceableWalkMeshAction::Unload
        );
        assert!(set.contains(42));
        // Subsequent ticks while staticObjectIndex == -1 -> None.
        assert_eq!(
            set.step_fade(42, false, 1, 1, 0, -1),
            PlaceableWalkMeshAction::None
        );
        // Server re-adds before 45 s expiry (retired=0) -> Reload once and clear from set.
        assert_eq!(
            set.step_fade(42, false, 0, 0, 0, -1),
            PlaceableWalkMeshAction::Reload
        );
        assert!(!set.contains(42));
        // Next tick after reload -> None.
        assert_eq!(
            set.step_fade(42, false, 0, 0, 2, 9),
            PlaceableWalkMeshAction::None
        );
    }

    #[test]
    fn placeable_without_walkmesh_is_never_tracked() {
        let mut set = UnloadedWalkMeshSet::new();
        set.sync_area(0x1000);
        assert_eq!(
            set.step_fade(99, false, 1, 1, 0, -1),
            PlaceableWalkMeshAction::None
        );
        assert!(set.is_empty());
        // Re-add on a placeable that never had a walkmesh does not spuriously call UpdateWalkMesh.
        assert_eq!(
            set.step_fade(99, false, 0, 0, 0, -1),
            PlaceableWalkMeshAction::None
        );
    }

    #[test]
    fn placeable_held_by_placeable_hold_is_never_unloaded() {
        let mut set = UnloadedWalkMeshSet::new();
        set.sync_area(0x1000);
        assert_eq!(
            set.step_fade(77, false, 1, 0, 0, 5),
            PlaceableWalkMeshAction::None
        );
        assert!(set.is_empty());
    }

    #[test]
    fn placeable_expiry_and_area_change_clean_up() {
        let mut set = UnloadedWalkMeshSet::new();
        set.sync_area(0x1000);
        assert_eq!(
            set.step_fade(10, false, 1, 1, 0, 1),
            PlaceableWalkMeshAction::Unload
        );
        assert_eq!(
            set.step_fade(20, false, 1, 1, 0, 2),
            PlaceableWalkMeshAction::Unload
        );
        assert_eq!(set.len(), 2);

        // 45 s expiry drops OID 10.
        assert_eq!(
            set.step_fade(10, true, 1, 1, 0, -1),
            PlaceableWalkMeshAction::None
        );
        assert!(!set.contains(10));
        assert!(set.contains(20));

        // Area transition clears all remaining OIDs.
        set.sync_area(0x2000);
        assert!(set.is_empty());
    }

    #[test]
    fn partition_and_restore_preserves_exact_order() {
        let original = [100u32, 200, 300, 400, 500, 600];
        let is_ghost = |oid: u32| matches!(oid, 100 | 300 | 600);

        for cursor in -1..=7 {
            let mut oids = original;
            let mut swaps = [(0usize, 0usize); 16];
            let (active, n) = partition_ghost_creatures(&mut oids, cursor, &mut swaps, is_ghost);
            assert_eq!(active, 3);
            assert_eq!(n, 3);
            for &oid in &oids[..active] {
                assert!(!is_ghost(oid), "ghost {oid} leaked into active prefix (cursor={cursor})");
            }
            for &oid in &oids[active..] {
                assert!(is_ghost(oid), "live {oid} moved into ghost tail (cursor={cursor})");
            }
            restore_ghost_creatures(&mut oids, &swaps[..n]);
            assert_eq!(oids, original, "order mismatch after restore (cursor={cursor})");
        }
    }

    #[test]
    fn partition_all_ghosts_and_cap_respects_cursor() {
        let original = [1u32, 2, 3, 4, 5];
        let mut oids = original;
        let mut swaps = [(0usize, 0usize); 2];
        // Cap of 2: cursor=1 (oid=2) must be masked first, then tail scan masks another.
        let (active, n) = partition_ghost_creatures(&mut oids, 1, &mut swaps, |_| true);
        assert_eq!(n, 2);
        assert_eq!(active, 3);
        assert!(oids[active..].contains(&2));
        restore_ghost_creatures(&mut oids, &swaps[..n]);
        assert_eq!(oids, original);
    }

    #[test]
    fn partition_no_ghosts_performs_zero_swaps() {
        let original = [10u32, 20, 30];
        let mut oids = original;
        let mut swaps = [(0usize, 0usize); 8];
        let (active, n) = partition_ghost_creatures(&mut oids, 1, &mut swaps, |_| false);
        assert_eq!(active, 3);
        assert_eq!(n, 0);
        assert_eq!(oids, original);
    }
}
