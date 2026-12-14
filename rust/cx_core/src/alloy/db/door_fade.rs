//! Verus-verified `DoorFade` cache table, lifecycle, and NaN/Inf-safe sightline/fade math
//! (`managed/Alloy/Scene/DoorFade.cs`).

extern crate alloc;

use alloc::vec::Vec;

use crate::math::{abs_f32, max_f32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
use super::types::{DOOR_MAX_CACHE, DOOR_MAX_OBJECTS};
use super::types::{DOOR_FADE_SECONDS, DOOR_OPAQUE_DOT};

/// Bijective door-fade cache index table (`DoorFade`) with area-epoch reset that guarantees
/// zero stale `obj_to_slot_plus1` entries survive door destruction or scene transitions.
#[derive(Clone, Debug)]
pub struct DoorFadeTable {
    pub slots_obj: Vec<usize>,
    pub obj_to_slot_plus1: Vec<usize>,
    pub active_count: usize,
    pub cap: usize,
    pub max_obj: usize,
    pub scene_epoch: u64,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExDoorFadeTable(DoorFadeTable);

    pub open spec fn door_fade_table_wf(t: &DoorFadeTable) -> bool {
        t.cap <= DOOR_MAX_CACHE
            && t.max_obj <= DOOR_MAX_OBJECTS
            && t.slots_obj@.len() == t.active_count as int
            && t.active_count <= t.cap
            && t.obj_to_slot_plus1@.len() == t.max_obj as int
            && (forall|k: int| 0 <= k < t.active_count as int ==>
                (#[trigger] t.slots_obj@[k] as int) < t.max_obj as int
                    && t.obj_to_slot_plus1@[t.slots_obj@[k] as int] as int == k + 1)
            && (forall|o: int| 0 <= o < t.max_obj as int && (#[trigger] t.obj_to_slot_plus1@[o]) != 0usize ==> {
                let k = (t.obj_to_slot_plus1@[o] as int) - 1;
                0 <= k < t.active_count as int && t.slots_obj@[k] as int == o
            })
    }
}

// ===========================================================================
// 2. DoorFade Table & Lifecycle (Verus-verified)
// ===========================================================================

/// Allocate an empty `DoorFadeTable` with bounded cache capacity and object index range.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(t =>
    requires
        cap <= DOOR_MAX_CACHE,
        max_obj <= DOOR_MAX_OBJECTS,
    ensures
        door_fade_table_wf(&t),
        t.cap == cap,
        t.max_obj == max_obj,
        t.active_count == 0,
        t.scene_epoch == 0,
))]
pub fn new_door_fade_table(cap: usize, max_obj: usize) -> DoorFadeTable {
    let obj_to_slot_plus1: Vec<usize> = alloc::vec![0usize; max_obj];
    DoorFadeTable {
        slots_obj: Vec::new(),
        obj_to_slot_plus1,
        active_count: 0,
        cap,
        max_obj,
        scene_epoch: 0,
    }
}

impl DoorFadeTable {
    /// Allocate an empty `DoorFadeTable` with bounded cache capacity and object index range.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(cap: usize, max_obj: usize) -> Self {
        new_door_fade_table(cap, max_obj)
    }

    /// Look up the cache slot (`0..active_count`) of `obj`, or `usize::MAX` if not cached.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            door_fade_table_wf(self),
        ensures
            obj >= self.max_obj ==> r == usize::MAX,
            r != usize::MAX ==> (r as int) < self.active_count as int
                && self.slots_obj@[r as int] == obj
                && self.obj_to_slot_plus1@[obj as int] as int == (r as int) + 1,
            r == usize::MAX && obj < self.max_obj ==> self.obj_to_slot_plus1@[obj as int] == 0usize,
    ))]
    pub fn lookup(&self, obj: usize) -> usize {
        if obj >= self.max_obj {
            return usize::MAX;
        }
        let p1 = self.obj_to_slot_plus1[obj];
        if p1 == 0 {
            usize::MAX
        } else {
            p1 - 1
        }
    }

    /// Track `obj` in the cache table, returning its slot index (`< cap`) or `usize::MAX` if full/OOB.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
        requires
            door_fade_table_wf(old(self)),
        ensures
            door_fade_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).max_obj == old(self).max_obj,
            final(self).scene_epoch == old(self).scene_epoch,
            slot != usize::MAX ==> (slot as int) < final(self).active_count as int
                && final(self).slots_obj@[slot as int] == obj
                && final(self).obj_to_slot_plus1@[obj as int] as int == (slot as int) + 1,
            (obj < old(self).max_obj && old(self).active_count < old(self).cap) ==> slot != usize::MAX,
    ))]
    pub fn track(&mut self, obj: usize) -> usize {
        if obj >= self.max_obj {
            return usize::MAX;
        }
        let existing = self.obj_to_slot_plus1[obj];
        if existing != 0 {
            return existing - 1;
        }
        if self.active_count >= self.cap {
            return usize::MAX;
        }
        let slot = self.active_count;
        self.slots_obj.push(obj);
        self.obj_to_slot_plus1[obj] = slot + 1;
        self.active_count = slot + 1;
        slot
    }

    /// Untrack a destroyed or evicted door in O(1) via swap-remove, leaving ZERO stale index mapping.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(removed =>
        requires
            door_fade_table_wf(old(self)),
        ensures
            door_fade_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).max_obj == old(self).max_obj,
            final(self).scene_epoch == old(self).scene_epoch,
            obj < final(self).max_obj ==> final(self).obj_to_slot_plus1@[obj as int] == 0usize,
            removed ==> final(self).active_count + 1 == old(self).active_count,
            !removed ==> final(self).active_count == old(self).active_count,
    ))]
    pub fn untrack(&mut self, obj: usize) -> bool {
        if obj >= self.max_obj {
            return false;
        }
        let p1 = self.obj_to_slot_plus1[obj];
        if p1 == 0 {
            return false;
        }
        let slot = p1 - 1;
        let last = self.active_count - 1;
        if slot < last {
            let moved_obj = self.slots_obj[last];
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(self.obj_to_slot_plus1@[moved_obj as int] as int == (last as int) + 1);
                assert(self.obj_to_slot_plus1@[obj as int] as int == (slot as int) + 1);
                assert(moved_obj != obj);
            }
            self.slots_obj[slot] = moved_obj;
            self.obj_to_slot_plus1[moved_obj] = slot + 1;
        }
        let _ = self.slots_obj.pop();
        self.obj_to_slot_plus1[obj] = 0;
        self.active_count = last;
        true
    }

    /// Reset all tracked door cache mappings for a new scene/area epoch.
    /// Fixes C# `DoorFade.RebuildDoorList` stale `CacheIdxPlus1` leaks across door destruction / area transitions.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            door_fade_table_wf(old(self)),
        ensures
            door_fade_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).max_obj == old(self).max_obj,
            final(self).active_count == 0,
            final(self).scene_epoch == new_epoch,
            forall|o: int| 0 <= o < final(self).max_obj as int ==> final(self).obj_to_slot_plus1@[o] == 0usize,
    ))]
    pub fn reset_for_scene(&mut self, new_epoch: u64) {
        let n = self.active_count;
        let mut i: usize = 0;
        while i < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= n,
                    n == self.active_count,
                    self.slots_obj@.len() == n as int,
                    self.obj_to_slot_plus1@.len() == self.max_obj as int,
                    forall|k: int| 0 <= k < n as int ==> (self.slots_obj@[k] as int) < self.max_obj as int,
                    forall|k: int| 0 <= k < i as int ==> self.obj_to_slot_plus1@[self.slots_obj@[k] as int] == 0usize,
                    forall|k: int| i as int <= k < n as int ==> self.obj_to_slot_plus1@[self.slots_obj@[k] as int] as int == k + 1,
                    forall|o: int| 0 <= o < self.max_obj as int && self.obj_to_slot_plus1@[o] != 0usize ==> {
                        let k = (self.obj_to_slot_plus1@[o] as int) - 1;
                        i as int <= k < n as int && self.slots_obj@[k] as int == o
                    },
                ]);
                verus_builtin::decreases(n - i);
            });
            let o = self.slots_obj[i];
            self.obj_to_slot_plus1[o] = 0;
            i += 1;
        }
        self.slots_obj = Vec::new();
        self.active_count = 0;
        self.scene_epoch = new_epoch;
    }
}

/// Whether `DoorFade` must clear its door cache for a scene transition.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(changed =>
    ensures
        changed == (cur_scene != new_scene),
))]
pub const fn door_fade_scene_changed(cur_scene: i32, new_scene: i32) -> bool {
    cur_scene != new_scene
}

// ===========================================================================
// Verus End-to-End Formal Contract Proof
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves `DoorFadeTable` area-transition reset wipes every stale object-to-slot mapping.
    pub fn prove_door_fade_area_reset_no_stale_alias() {
        let mut t = new_door_fade_table(16, 64);
        let s1 = t.track(7);
        assert(s1 != usize::MAX);
        let l1 = t.lookup(7);
        assert(l1 == s1);
        t.reset_for_scene(2);
        assert(t.active_count == 0);
        assert(t.scene_epoch == 2);
        let l2 = t.lookup(7);
        assert(l2 == usize::MAX);
    }
}

// ===========================================================================
// NaN/Inf-Safe Float Math (`verifier::external`)
// ===========================================================================

/// NaN/Inf-safe `DoorFade.Clamp(alpha, floor)`.
/// Preserves exact `DoorFade.SelfCheck` precedence (cap at `1.0` first, then `floor` wins),
/// while recovering cleanly to `max(floor, 0.0)` when `alpha` is NaN/Inf.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn door_fade_clamp(alpha: f32, floor: f32) -> f32 {
    let f = if floor.is_finite() { floor } else { 0.0 };
    if !alpha.is_finite() {
        return max_f32(f, 0.0);
    }
    let capped = if alpha < 1.0 { alpha } else { 1.0 };
    if capped > f { capped } else { f }
}

/// Advance door fade alpha smoothly toward `1.0` (opaque) or `floor` (faded) over `dt` seconds.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn door_fade_step(alpha: f32, dt: f32, opaque: bool, floor: f32) -> f32 {
    let cur = door_fade_clamp(alpha, floor);
    let safe_dt = if dt.is_finite() && dt > 0.0 {
        if dt > 1.0 { 1.0 } else { dt }
    } else {
        0.0
    };
    let delta = safe_dt / DOOR_FADE_SECONDS;
    let next = if opaque { cur + delta } else { cur - delta };
    door_fade_clamp(next, floor)
}

/// Which face of local AABB `[min, max]` the segment `a -> b` enters (`DoorFade.BoxEnterFace`).
/// Returns `-1` if `a` is inside, `0` on miss/NaN, or `1..=6` (`-x, +x, -y, +y, -z, +z`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn door_box_enter_face(
    ax: f32,
    ay: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
    minx: f32,
    miny: f32,
    minz: f32,
    maxx: f32,
    maxy: f32,
    maxz: f32,
) -> i32 {
    if !ax.is_finite()
        || !ay.is_finite()
        || !az.is_finite()
        || !bx.is_finite()
        || !by.is_finite()
        || !bz.is_finite()
        || !minx.is_finite()
        || !miny.is_finite()
        || !minz.is_finite()
        || !maxx.is_finite()
        || !maxy.is_finite()
        || !maxz.is_finite()
    {
        return 0;
    }
    if ax >= minx && ax <= maxx && ay >= miny && ay <= maxy && az >= minz && az <= maxz {
        return -1;
    }
    let cross = |pa: f32, pb: f32, plane: f32, u0: f32, u1: f32, umin: f32, umax: f32, v0: f32, v1: f32, vmin: f32, vmax: f32| -> bool {
        let d = pb - pa;
        if !d.is_finite() || abs_f32(d) < 1e-12 {
            return false;
        }
        let t = (plane - pa) / d;
        if !(t >= 0.0 && t <= 1.0) {
            return false;
        }
        let u = u0 + t * (u1 - u0);
        let v = v0 + t * (v1 - v0);
        u >= umin && u <= umax && v >= vmin && v <= vmax
    };
    if ax < minx && bx >= minx && cross(ax, bx, minx, ay, by, miny, maxy, az, bz, minz, maxz) {
        return 1;
    }
    if ax > maxx && bx <= maxx && cross(ax, bx, maxx, ay, by, miny, maxy, az, bz, minz, maxz) {
        return 2;
    }
    if ay < miny && by >= miny && cross(ay, by, miny, ax, bx, minx, maxx, az, bz, minz, maxz) {
        return 3;
    }
    if ay > maxy && by <= maxy && cross(ay, by, maxy, ax, bx, minx, maxx, az, bz, minz, maxz) {
        return 4;
    }
    if az < minz && bz >= minz && cross(az, bz, minz, ax, bx, minx, maxx, ay, by, miny, maxy) {
        return 5;
    }
    if az > maxz && bz <= maxz && cross(az, bz, maxz, ax, bx, minx, maxx, ay, by, miny, maxy) {
        return 6;
    }
    0
}

/// Whether a door stays opaque for a camera->target sightline (`DoorFade.Opaque`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn door_opaque(
    ax: f32,
    ay: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
    minx: f32,
    miny: f32,
    minz: f32,
    maxx: f32,
    maxy: f32,
    maxz: f32,
    nx: f32,
    ny: f32,
    nz: f32,
    has_norm: bool,
) -> bool {
    let face = door_box_enter_face(ax, ay, az, bx, by, bz, minx, miny, minz, maxx, maxy, maxz);
    if face == 0 {
        return true;
    }
    if face < 0 {
        return false;
    }
    if !has_norm || !nx.is_finite() || !ny.is_finite() || !nz.is_finite() {
        return false;
    }
    let dot = match face {
        1 => -nx,
        2 => nx,
        3 => -ny,
        4 => ny,
        5 => -nz,
        6 => nz,
        _ => 0.0,
    };
    dot < -DOOR_OPAQUE_DOT
}
