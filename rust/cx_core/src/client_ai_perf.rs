//! Verus-verified spatial caches, 2D segment-circle line queries, NPC look-at priority/cadence
//! scheduling, and wind state deduplication for hot client AI leaf paths.
//!
//! Pure `#![no_std]` + `alloc` logic backing `cx_host::services::perf_ai_leaves`:
//! - [`SpatialGridIndex`] & [`CellRangeIter`]: overflow-free, cycle-free 2D uniform spatial index.
//! - [`AreaSpatialCache`]: per-frame snapshot of area creatures, active talkers, and visible players.
//! - [`segment_hits_circle_2d`]: exact isotropic 2D segment-circle test without slope division or `sqrt`.
//! - [`within_look_at_cone`] & [`select_look_at_slot`]: 110-degree forward cone test without `acos`
//!   plus deterministic staggered NPC look-at cadence ([`should_eval_npc_look_at`]).
//! - [`WindStateCache`]: bounded-probe open-addressed deduplication table keyed by gob address and
//!   area epoch.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Sentinel invalid game object identifier (`OBJECT_INVALID`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJECT_INVALID: u32 = 0x7f00_0000;

/// Default uniform spatial grid cell width in world meters.
pub const DEFAULT_CELL_SIZE_M: f32 = 8.0;

/// Fallback area extent in meters when area tile dimensions are unavailable.
pub const DEFAULT_AREA_EXTENT_M: f32 = 320.0;

/// Minimum spatial grid dimension along either axis.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_GRID_DIM: usize = 1;

/// Maximum spatial grid dimension along either axis (`64 x 64 = 4096` cells).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_GRID_DIM: usize = 64;

/// Maximum total cells in a [`SpatialGridIndex`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_GRID_CELLS: usize = 4096;

/// Upper bound on indexed entries per frame snapshot.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_GRID_ENTRIES: usize = 65_536;

/// Empty cell / end-of-chain sentinel for intrusive cell lists.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CELL_EMPTY: i32 = -1;

/// Upper bound on area object list scan per frame snapshot.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_AREA_OBJECTS: usize = 65_536;

/// Upper bound on perception list nodes inspected per creature.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PERCEPTION_SCAN: usize = 4096;

/// Upper bound on player list entries inspected per frame snapshot.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PLAYERS_SCAN: usize = 1024;

/// Number of look-at priority slots on a creature (`0..4`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOK_AT_SLOT_COUNT: usize = 4;

/// Sentinel slot index indicating no look-at slot matched.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOK_AT_SLOT_NONE: u8 = 4;

/// Default NPC look-at evaluation cadence stride (frames).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOK_AT_DEFAULT_STRIDE: u32 = 8;

/// Maximum configurable NPC look-at cadence stride (frames).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOK_AT_MAX_STRIDE: u32 = 64;

/// Visibility node flag bit for "seen".
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VIS_MARK_SEEN: u8 = 1;

/// Visibility node flag bit for "heard".
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VIS_MARK_HEARD: u8 = 2;

/// Number of slots in [`WindStateCache`] (power of two).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WIND_CACHE_SIZE: usize = 2048;

/// Bitmask for [`WindStateCache`] slot indexing (`WIND_CACHE_SIZE - 1`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WIND_CACHE_MASK: usize = 2047;

/// Maximum linear probe window length in [`WindStateCache`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WIND_MAX_PROBES: usize = 16;

/// Number of slots in [`NpcLookAtStateTable`] (power of two).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NPC_STATE_TABLE_SIZE: usize = 1024;

/// Bitmask for [`NpcLookAtStateTable`] indexing (`NPC_STATE_TABLE_SIZE - 1`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NPC_STATE_TABLE_MASK: u32 = 1023;

/// Maximum range (meters) for look-at talker search (slot 2) and non-player slots (`0..3`).
pub const LOOK_AT_TALKER_RANGE: f32 = 8.0;

/// Squared range for look-at talker search (`8.0^2`).
pub const LOOK_AT_TALKER_RANGE_SQ: f64 = 64.0;

/// Maximum range (meters) for NPC look-at player search (slot 3).
pub const LOOK_AT_PLAYER_RANGE: f32 = 5.0;

/// Squared range for NPC look-at player search (`5.0^2`).
pub const LOOK_AT_PLAYER_RANGE_SQ: f64 = 25.0;

/// Squared 3D distance below which the 110-degree forward cone check is skipped (`0.0001^2`).
pub const LOOK_AT_NEAR_SKIP_DIST_SQ: f64 = 1.0e-8;

/// `cos(110 deg)^2 = (-0.34202014332566871)^2` for exact algebraic 110-degree cone testing.
pub const COS_110_DEG_SQ: f64 = 0.116_977_778_440_510_96;

/// Clamped inclusive 2D cell AABB over a `grid_w x grid_h` uniform grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellRange {
    pub min_x: usize,
    pub max_x: usize,
    pub min_y: usize,
    pub max_y: usize,
    pub grid_w: usize,
    pub grid_h: usize,
}

/// Verified row-major iterator over every flat cell index inside a [`CellRange`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellRangeIter {
    pub range: CellRange,
    pub cur_x: usize,
    pub cur_y: usize,
    pub done: bool,
}

/// Intrusive per-cell singly-linked index over `0..count` frame snapshot entries.
///
/// Entries are pushed in strictly increasing index order (`0, 1, 2, ...`) and linked to the head
/// of their cell, guaranteeing `next[i] < i` for every linked entry and therefore acyclicity and
/// unconditional loop termination.
#[derive(Clone, Debug)]
pub struct SpatialGridIndex {
    pub grid_w: usize,
    pub grid_h: usize,
    pub head: Vec<i32>,
    pub next: Vec<i32>,
    pub count: usize,
}

/// Compact representation of a `CNWVisibilityNode` entry (`oid`, `marks`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PerceptionNode {
    pub oid: u32,
    pub marks: u8,
}

/// Result of evaluating the four creature look-at priority slots (`0..4`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LookAtSlotChoice {
    pub slots: [u32; LOOK_AT_SLOT_COUNT],
    pub chosen_slot: u8,
    pub chosen_oid: u32,
}

/// Deduplication decision returned by [`WindStateCache::check_and_update`].
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindUpdate {
    Unchanged = 0,
    Changed = 1,
}

/// One slot in [`WindStateCache`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindSlot {
    pub gob_ptr: usize,
    pub enabled: u8,
    pub intensity_bits: u32,
    pub epoch: u32,
}

/// Bounded-probe open-addressed cache of last applied `(enabled, intensity_bits)` per gob pointer.
#[derive(Clone, Debug)]
pub struct WindStateCache {
    pub slots: Vec<WindSlot>,
    pub epoch: u32,
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
}

/// One slot in [`NpcLookAtStateTable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NpcLookAtSig {
    pub oid: u32,
    pub sig: u64,
    pub epoch: u32,
}

/// Direct-mapped per-NPC look-at input signature cache for immediate wakeup on state change.
#[derive(Clone, Debug)]
pub struct NpcLookAtStateTable {
    pub slots: Vec<NpcLookAtSig>,
    pub epoch: u32,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExCellRange(CellRange);

#[verifier::external_type_specification]
pub struct ExCellRangeIter(CellRangeIter);

#[verifier::external_type_specification]
pub struct ExSpatialGridIndex(SpatialGridIndex);

#[verifier::external_type_specification]
pub struct ExPerceptionNode(PerceptionNode);

#[verifier::external_type_specification]
pub struct ExLookAtSlotChoice(LookAtSlotChoice);

#[verifier::external_type_specification]
pub struct ExWindUpdate(WindUpdate);

#[verifier::external_type_specification]
pub struct ExWindSlot(WindSlot);

#[verifier::external_type_specification]
pub struct ExWindStateCache(WindStateCache);

#[verifier::external_type_specification]
pub struct ExNpcLookAtSig(NpcLookAtSig);

#[verifier::external_type_specification]
pub struct ExNpcLookAtStateTable(NpcLookAtStateTable);

pub open spec fn spec_clamp_cell(raw: i32, dim: usize) -> usize {
    if raw <= 0 {
        0
    } else if raw >= dim as i32 {
        (dim - 1) as usize
    } else {
        raw as usize
    }
}

pub open spec fn cell_range_wf(r: &CellRange) -> bool {
    MIN_GRID_DIM <= r.grid_w && r.grid_w <= MAX_GRID_DIM
        && MIN_GRID_DIM <= r.grid_h && r.grid_h <= MAX_GRID_DIM
        && r.min_x <= r.max_x && r.max_x < r.grid_w
        && r.min_y <= r.max_y && r.max_y < r.grid_h
}

pub open spec fn cell_iter_wf(it: &CellRangeIter) -> bool {
    cell_range_wf(&it.range)
        && (it.done || (
            it.range.min_x <= it.cur_x && it.cur_x <= it.range.max_x
                && it.range.min_y <= it.cur_y && it.cur_y <= it.range.max_y
        ))
}

pub open spec fn cell_iter_remaining(it: &CellRangeIter) -> nat {
    if it.done {
        0
    } else {
        let span_x = (it.range.max_x - it.range.min_x + 1) as nat;
        let rows_left = (it.range.max_y - it.cur_y) as nat;
        let cols_left = (it.range.max_x - it.cur_x + 1) as nat;
        rows_left * span_x + cols_left
    }
}

/// True iff entry `target` appears in the strictly decreasing intrusive chain starting at `cur`.
pub open spec fn spec_in_chain(next: Seq<i32>, count: usize, cur: i32, target: usize) -> bool
    decreases (if cur >= 0 { (cur + 1) as nat } else { 0nat }),
{
    if cur < 0 || (cur as usize) >= count || (count as int) > next.len() {
        false
    } else if (cur as usize) == target {
        true
    } else if next[cur as int] >= cur {
        false
    } else {
        spec_in_chain(next, count, next[cur as int], target)
    }
}

/// True iff entry `target` belongs to flat cell `cell` of `g`.
pub open spec fn spec_entry_in_cell(g: &SpatialGridIndex, cell: int, target: usize) -> bool {
    0 <= cell < g.head@.len()
        && spec_in_chain(g.next@, g.count, g.head@[cell], target)
}

/// True iff flat cell `cell` lies within `range`.
pub open spec fn spec_cell_in_range(range: CellRange, cell: int) -> bool {
    let gw = range.grid_w as int;
    gw > 0
        && cell >= 0
        && (range.min_x as int) <= (cell % gw) && (cell % gw) <= (range.max_x as int)
        && (range.min_y as int) <= (cell / gw) && (cell / gw) <= (range.max_y as int)
}

/// True iff flat cell `cell` has already been visited by `it` in row-major order.
pub open spec fn spec_cell_before_iter(it: &CellRangeIter, cell: int) -> bool {
    let gw = it.range.grid_w as int;
    spec_cell_in_range(it.range, cell)
        && (it.done || (
            (cell / gw) < (it.cur_y as int)
                || ((cell / gw) == (it.cur_y as int) && (cell % gw) < (it.cur_x as int))
        ))
}

pub open spec fn spatial_grid_wf(g: &SpatialGridIndex) -> bool {
    MIN_GRID_DIM <= g.grid_w && g.grid_w <= MAX_GRID_DIM
        && MIN_GRID_DIM <= g.grid_h && g.grid_h <= MAX_GRID_DIM
        && g.head.len() == g.grid_w * g.grid_h
        && g.count <= g.next.len()
        && g.count <= MAX_GRID_ENTRIES
        && (forall|c: int| 0 <= c < g.head.len() as int ==> (
            g.head[c] == CELL_EMPTY || (0 <= g.head[c] && (g.head[c] as usize) < g.count)
        ))
        && (forall|i: int| 0 <= i < g.count as int ==> (
            g.next[i] == CELL_EMPTY || (0 <= g.next[i] && g.next[i] < i)
        ))
        && (forall|c1: int, c2: int, target: usize|
            #![trigger spec_entry_in_cell(g, c1, target), spec_entry_in_cell(g, c2, target)]
            0 <= c1 < g.head@.len() && 0 <= c2 < g.head@.len() && c1 != c2
                && spec_entry_in_cell(g, c1, target)
            ==> !spec_entry_in_cell(g, c2, target))
}

proof fn lemma_in_chain_le_cur(next: Seq<i32>, count: usize, cur: i32, target: usize)
    requires
        spec_in_chain(next, count, cur, target),
    ensures
        0 <= cur,
        (target as int) <= (cur as int),
        target < count,
    decreases (if cur >= 0 { (cur + 1) as nat } else { 0nat }),
{
    if (cur as usize) != target {
        lemma_in_chain_le_cur(next, count, next[cur as int], target);
    }
}

proof fn lemma_in_chain_frame(
    old_next: Seq<i32>,
    new_next: Seq<i32>,
    old_count: usize,
    new_count: usize,
    cur: i32,
    target: usize,
)
    requires
        cur < old_count as i32,
        old_count <= new_count,
        (old_count as int) <= old_next.len(),
        (new_count as int) <= new_next.len(),
        forall|k: int| 0 <= k < old_count as int ==> new_next[k] == old_next[k],
    ensures
        spec_in_chain(new_next, new_count, cur, target)
            == spec_in_chain(old_next, old_count, cur, target),
    decreases (if cur >= 0 { (cur + 1) as nat } else { 0nat }),
{
    if cur >= 0 && (cur as usize) != target && old_next[cur as int] < cur {
        lemma_in_chain_frame(old_next, new_next, old_count, new_count, old_next[cur as int], target);
    }
}

proof fn lemma_seq_push_has_elem(s: Seq<usize>, x: usize, lo: int, hi: int, target: usize)
    requires
        0 <= lo <= hi <= s.len(),
        exists|k: int| lo <= k < hi && s[k] == target,
    ensures
        exists|k: int| lo <= k < hi && s.push(x)[k] == target,
        exists|k: int| lo <= k < s.push(x).len() && s.push(x)[k] == target,
{
    let k = choose|k: int| lo <= k < hi && s[k] == target;
    assert(s.push(x)[k] == s[k]);
}

proof fn lemma_iter_step_cells(old_it: &CellRangeIter, new_it: &CellRangeIter, cell: usize)
    requires
        cell_iter_wf(old_it),
        cell_iter_wf(new_it),
        !old_it.done,
        new_it.range == old_it.range,
        cell == old_it.cur_y * old_it.range.grid_w + old_it.cur_x,
        old_it.cur_x < old_it.range.max_x ==> (
            !new_it.done && new_it.cur_x == old_it.cur_x + 1 && new_it.cur_y == old_it.cur_y
        ),
        (old_it.cur_x == old_it.range.max_x && old_it.cur_y < old_it.range.max_y) ==> (
            !new_it.done && new_it.cur_x == old_it.range.min_x && new_it.cur_y == old_it.cur_y + 1
        ),
        (old_it.cur_x == old_it.range.max_x && old_it.cur_y == old_it.range.max_y) ==> new_it.done,
    ensures
        !spec_cell_before_iter(old_it, cell as int),
        forall|c: int| spec_cell_before_iter(new_it, c)
            <==> (spec_cell_before_iter(old_it, c) || c == cell as int),
{
    let gw = old_it.range.grid_w as int;
    assert((cell as int) == gw * (old_it.cur_y as int) + (old_it.cur_x as int)) by (nonlinear_arith)
        requires (cell as int) == (old_it.cur_y as int) * gw + (old_it.cur_x as int);
    vstd::arithmetic::div_mod::lemma_fundamental_div_mod_converse(
        cell as int,
        gw,
        old_it.cur_y as int,
        old_it.cur_x as int,
    );
    assert((cell as int) / gw == old_it.cur_y as int && (cell as int) % gw == old_it.cur_x as int);
    assert(spec_cell_in_range(old_it.range, cell as int));
    assert(!spec_cell_before_iter(old_it, cell as int));

    assert forall|c: int| spec_cell_before_iter(new_it, c)
        == (spec_cell_before_iter(old_it, c) || c == cell as int)
    by {
        if spec_cell_in_range(old_it.range, c) {
            vstd::arithmetic::div_mod::lemma_fundamental_div_mod(c, gw);
            let cx = c % gw;
            let cy = c / gw;
            if cx == old_it.cur_x as int && cy == old_it.cur_y as int {
                assert(c == cell as int);
            }
        }
    }
}

pub open spec fn spec_entry_in_range(g: &SpatialGridIndex, r: CellRange, target: usize) -> bool {
    exists|c: int| #![trigger spec_entry_in_cell(g, c, target)]
        spec_cell_in_range(r, c) && spec_entry_in_cell(g, c, target)
}

pub open spec fn spec_entry_before_iter(g: &SpatialGridIndex, it: &CellRangeIter, target: usize) -> bool {
    exists|c: int| #![trigger spec_entry_in_cell(g, c, target)]
        spec_cell_before_iter(it, c) && spec_entry_in_cell(g, c, target)
}

pub open spec fn is_stationary_spec(anim: u16) -> bool {
    !(anim == 2u16
        || anim == 3u16
        || anim == 4u16
        || anim == 0x4eu16
        || anim == 0x4fu16
        || anim == 0x54u16
        || anim == 0x55u16
        || anim == 0x56u16
        || anim == 0x57u16)
}

pub open spec fn spec_npc_state_index(oid: u32) -> usize {
    ((oid ^ (oid >> 10u32)) & NPC_STATE_TABLE_MASK) as usize
}

pub open spec fn spec_wind_hash_index(gob_ptr: usize) -> usize {
    let k: u64 = gob_ptr as u64;
    ((k ^ (k >> 4u64) ^ (k >> 15u64) ^ (k >> 29u64)) & (WIND_CACHE_MASK as u64)) as usize
}

pub open spec fn spec_wind_probe_index(base: usize, step: usize) -> usize {
    if base + step >= WIND_CACHE_SIZE {
        (base + step - WIND_CACHE_SIZE) as usize
    } else {
        (base + step) as usize
    }
}

pub open spec fn wind_cache_wf(c: &WindStateCache) -> bool {
    c.slots.len() == WIND_CACHE_SIZE
        && (forall|i: int| 0 <= i < WIND_CACHE_SIZE as int ==> (
            c.slots[i].gob_ptr == 0 || c.slots[i].epoch <= c.epoch
        ))
        && (forall|i: int, j: int| #![trigger c.slots[i], c.slots[j]]
            0 <= i < WIND_CACHE_SIZE as int && 0 <= j < WIND_CACHE_SIZE as int && i != j
                && c.slots[i].gob_ptr != 0 && c.slots[i].epoch == c.epoch
                && c.slots[j].gob_ptr != 0 && c.slots[j].epoch == c.epoch
            ==> c.slots[i].gob_ptr != c.slots[j].gob_ptr)
        && (forall|i: int| #![trigger c.slots[i]]
            0 <= i < WIND_CACHE_SIZE as int
                && c.slots[i].gob_ptr != 0 && c.slots[i].epoch == c.epoch
            ==> exists|step: usize| step < WIND_MAX_PROBES
                && i == spec_wind_probe_index(spec_wind_hash_index(c.slots[i].gob_ptr), step) as int)
}

pub open spec fn wind_slot_matches(
    slot: WindSlot,
    gob_ptr: usize,
    enabled: u8,
    intensity_bits: u32,
    epoch: u32,
) -> bool {
    slot.gob_ptr == gob_ptr
        && gob_ptr != 0
        && slot.enabled == enabled
        && slot.intensity_bits == intensity_bits
        && slot.epoch == epoch
}

pub open spec fn npc_state_table_wf(t: &NpcLookAtStateTable) -> bool {
    t.slots.len() == NPC_STATE_TABLE_SIZE
        && (forall|i: int| 0 <= i < NPC_STATE_TABLE_SIZE as int ==> (
            t.slots[i].oid == OBJECT_INVALID || t.slots[i].epoch <= t.epoch
        ))
}

pub open spec fn spec_pow2_cadence_hit(oid: u32, base_frame: u32, stride: u32, k: u32) -> bool {
    (((oid ^ ((base_frame + k) as u32)) & ((stride - 1) as u32)) == 0u32)
}

pub open spec fn spec_pow2_cadence_hit_wrap(oid: u32, base_frame: u32, stride: u32, k: u32) -> bool {
    (((oid ^ add(base_frame, k)) & sub(stride, 1u32)) == 0u32)
}

pub open spec fn spec_general_cadence_hit(oid: u32, base_frame: u32, stride: u32, k: u32) -> bool {
    (((base_frame + k) as int) % (stride as int) == (oid as int) % (stride as int))
}

/// Proves that for any power-of-two cadence `stride` (`2..=64`) and ANY `base_frame`
/// (including across `u32::MAX -> 0` wraparound), every OID triggers evaluation at
/// EXACTLY ONE offset `k` in `[0, stride)`.
pub proof fn lemma_pow2_cadence_unique(oid: u32, base_frame: u32, stride: u32)
    requires
        stride >= 2u32,
        stride <= LOOK_AT_MAX_STRIDE,
        (stride & sub(stride, 1u32)) == 0u32,
    ensures
        exists|k: u32|
            k < stride
                && #[trigger] spec_pow2_cadence_hit_wrap(oid, base_frame, stride, k),
        forall|k1: u32, k2: u32|
            k1 < stride && k2 < stride
                && #[trigger] spec_pow2_cadence_hit_wrap(oid, base_frame, stride, k1)
                && #[trigger] spec_pow2_cadence_hit_wrap(oid, base_frame, stride, k2)
            ==> k1 == k2,
{
    let mask: u32 = sub(stride, 1u32);
    let want: u32 = oid & mask;
    let cur: u32 = base_frame & mask;
    let sw: u32 = add(stride, want);
    let k: u32 = if want >= cur { sub(want, cur) } else { sub(sw, cur) };
    assert(k < stride && (((oid ^ add(base_frame, k)) & mask) == 0u32)) by (bit_vector)
        requires
            stride >= 2u32,
            stride <= 64u32,
            mask == sub(stride, 1u32),
            (stride & mask) == 0u32,
            want == (oid & mask),
            cur == (base_frame & mask),
            sw == add(stride, want),
            k == if want >= cur { sub(want, cur) } else { sub(sw, cur) };
    assert(k < stride && spec_pow2_cadence_hit_wrap(oid, base_frame, stride, k));

    assert forall|k1: u32, k2: u32|
        k1 < stride && k2 < stride
            && #[trigger] spec_pow2_cadence_hit_wrap(oid, base_frame, stride, k1)
            && #[trigger] spec_pow2_cadence_hit_wrap(oid, base_frame, stride, k2)
        implies k1 == k2
    by {
        assert(k1 == k2) by (bit_vector)
            requires
                stride >= 2u32,
                stride <= 64u32,
                (stride & sub(stride, 1u32)) == 0u32,
                k1 < stride,
                k2 < stride,
                (((oid ^ add(base_frame, k1)) & sub(stride, 1u32)) == 0u32),
                (((oid ^ add(base_frame, k2)) & sub(stride, 1u32)) == 0u32);
    }
}

/// Proves that for any power-of-two cadence `stride` (`2..=64`), every OID triggers evaluation at
/// least once within any contiguous window of `stride` frames `[base_frame, base_frame + stride)`.
pub proof fn lemma_pow2_cadence_visited(oid: u32, base_frame: u32, stride: u32)
    requires
        stride >= 2u32,
        stride <= LOOK_AT_MAX_STRIDE,
        (stride & ((stride - 1) as u32)) == 0u32,
        base_frame <= 0xffff_ffffu32 - stride,
    ensures
        exists|k: u32|
            k < stride
                && #[trigger] spec_pow2_cadence_hit(oid, base_frame, stride, k),
{
    let mask: u32 = (stride - 1) as u32;
    let want: u32 = oid & mask;
    let cur: u32 = base_frame & mask;
    assert(want < stride && cur < stride) by (bit_vector)
        requires
            stride >= 2u32,
            stride <= 64u32,
            mask == sub(stride, 1u32),
            (stride & mask) == 0u32,
            want == (oid & mask),
            cur == (base_frame & mask);
    let sw: u32 = (stride + want) as u32;
    let k: u32 = if want >= cur {
        (want - cur) as u32
    } else {
        (sw - cur) as u32
    };
    assert(k < stride);
    let f: u32 = (base_frame + k) as u32;
    assert(k < stride && (((oid ^ f) & mask) == 0u32)) by (bit_vector)
        requires
            stride >= 2u32,
            stride <= 64u32,
            mask == sub(stride, 1u32),
            (stride & mask) == 0u32,
            want == (oid & mask),
            cur == (base_frame & mask),
            want < stride,
            cur < stride,
            sw == add(stride, want),
            k == if want >= cur { sub(want, cur) } else { sub(sw, cur) },
            k < stride,
            f == add(base_frame, k);
    assert(k < stride && spec_pow2_cadence_hit(oid, base_frame, stride, k));
}

/// Proves that for any general cadence `stride` (`2..=64`), every OID triggers modular evaluation
/// at least once within any contiguous window of `stride` frames `[base_frame, base_frame + stride)`.
pub proof fn lemma_general_cadence_visited(oid: u32, base_frame: u32, stride: u32)
    requires
        stride >= 2u32,
        stride <= LOOK_AT_MAX_STRIDE,
        base_frame <= 0xffff_ffffu32 - stride,
    ensures
        exists|k: u32|
            k < stride
                && #[trigger] spec_general_cadence_hit(oid, base_frame, stride, k),
{
    let want: u32 = oid % stride;
    let cur: u32 = base_frame % stride;
    let k: u32 = if want >= cur {
        (want - cur) as u32
    } else {
        (stride + want - cur) as u32
    };
    assert(k < stride);
    let q: int = (base_frame as int) / (stride as int);
    vstd::arithmetic::div_mod::lemma_fundamental_div_mod(base_frame as int, stride as int);
    assert((stride as int) * q == q * (stride as int)) by (nonlinear_arith);
    assert(q >= 0);
    assert(0 <= (want as int) && (want as int) < (stride as int));
    if want >= cur {
        assert((base_frame as int) + (k as int) == q * (stride as int) + (want as int));
        assert((base_frame as int) + (k as int) == (stride as int) * q + (want as int));
        vstd::arithmetic::div_mod::lemma_fundamental_div_mod_converse(
            (base_frame as int) + (k as int),
            stride as int,
            q,
            want as int,
        );
    } else {
        assert((base_frame as int) + (k as int) == (q + 1) * (stride as int) + (want as int)
            && (base_frame as int) + (k as int) == (stride as int) * (q + 1) + (want as int))
            by (nonlinear_arith)
            requires
                (base_frame as int) == (stride as int) * q + (cur as int),
                (k as int) == (stride as int) + (want as int) - (cur as int);
        vstd::arithmetic::div_mod::lemma_fundamental_div_mod_converse(
            (base_frame as int) + (k as int),
            stride as int,
            q + 1,
            want as int,
        );
    }
    assert(k < stride && spec_general_cadence_hit(oid, base_frame, stride, k));
}

} // verus!

// ===========================================================================
// Verified Grid Coordinate & Cell Range Arithmetic
// ===========================================================================

/// Clamp a requested grid dimension into `[MIN_GRID_DIM, MAX_GRID_DIM]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        MIN_GRID_DIM <= r && r <= MAX_GRID_DIM,
        raw <= MIN_GRID_DIM as i32 ==> r == MIN_GRID_DIM,
        raw >= MAX_GRID_DIM as i32 ==> r == MAX_GRID_DIM,
        (MIN_GRID_DIM as i32 <= raw && raw <= MAX_GRID_DIM as i32) ==> r == raw as usize,
))]
pub fn clamp_grid_dim(raw: i32) -> usize {
    if raw <= MIN_GRID_DIM as i32 {
        MIN_GRID_DIM
    } else if raw >= MAX_GRID_DIM as i32 {
        MAX_GRID_DIM
    } else {
        raw as usize
    }
}

/// Clamp a signed cell coordinate into `[0, dim)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        MIN_GRID_DIM <= dim && dim <= MAX_GRID_DIM,
    ensures
        r == spec_clamp_cell(raw, dim),
        r < dim,
        raw <= 0 ==> r == 0,
        raw >= dim as i32 ==> r == dim - 1,
        (0 <= raw && raw < dim as i32) ==> r == raw as usize,
))]
pub fn clamp_cell_coord(raw: i32, dim: usize) -> usize {
    if raw <= 0 {
        0
    } else if raw >= dim as i32 {
        dim - 1
    } else {
        raw as usize
    }
}

/// Compute row-major flat cell index `cy * grid_w + cx`, proven strictly below `grid_w * grid_h`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        MIN_GRID_DIM <= grid_w && grid_w <= MAX_GRID_DIM,
        MIN_GRID_DIM <= grid_h && grid_h <= MAX_GRID_DIM,
        cx < grid_w,
        cy < grid_h,
    ensures
        r == cy * grid_w + cx,
        r < grid_w * grid_h,
        r < MAX_GRID_CELLS,
))]
pub fn flat_cell_index(cx: usize, cy: usize, grid_w: usize, grid_h: usize) -> usize {
    let _ = grid_h;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            (cy as int) * (grid_w as int) + (cx as int) < (grid_h as int) * (grid_w as int)
                && (grid_h as int) * (grid_w as int) <= MAX_GRID_CELLS as int
        ) by (nonlinear_arith)
            requires
                1 <= grid_w && grid_w <= 64,
                1 <= grid_h && grid_h <= 64,
                cx < grid_w,
                cy < grid_h;
    }
    cy * grid_w + cx
}

/// Clamp an arbitrary signed 2D cell box into a valid, non-empty [`CellRange`] within `grid_w x grid_h`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        MIN_GRID_DIM <= grid_w && grid_w <= MAX_GRID_DIM,
        MIN_GRID_DIM <= grid_h && grid_h <= MAX_GRID_DIM,
    ensures
        cell_range_wf(&r),
        r.grid_w == grid_w,
        r.grid_h == grid_h,
        ({
            let x0 = spec_clamp_cell(raw_min_x, grid_w);
            let x1 = spec_clamp_cell(raw_max_x, grid_w);
            let y0 = spec_clamp_cell(raw_min_y, grid_h);
            let y1 = spec_clamp_cell(raw_max_y, grid_h);
            r.min_x == (if x0 <= x1 { x0 } else { x1 })
                && r.max_x == (if x0 <= x1 { x1 } else { x0 })
                && r.min_y == (if y0 <= y1 { y0 } else { y1 })
                && r.max_y == (if y0 <= y1 { y1 } else { y0 })
        }),
))]
pub fn clamp_cell_range(
    raw_min_x: i32,
    raw_max_x: i32,
    raw_min_y: i32,
    raw_max_y: i32,
    grid_w: usize,
    grid_h: usize,
) -> CellRange {
    let x0 = clamp_cell_coord(raw_min_x, grid_w);
    let x1 = clamp_cell_coord(raw_max_x, grid_w);
    let y0 = clamp_cell_coord(raw_min_y, grid_h);
    let y1 = clamp_cell_coord(raw_max_y, grid_h);
    let (min_x, max_x) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
    let (min_y, max_y) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
    CellRange {
        min_x,
        max_x,
        min_y,
        max_y,
        grid_w,
        grid_h,
    }
}

/// Construct a verified row-major cell iterator covering every cell in `range`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(it =>
    requires
        cell_range_wf(&range),
    ensures
        cell_iter_wf(&it),
        it.range == range,
        it.cur_x == range.min_x,
        it.cur_y == range.min_y,
        !it.done,
))]
pub fn new_cell_range_iter(range: CellRange) -> CellRangeIter {
    CellRangeIter {
        cur_x: range.min_x,
        cur_y: range.min_y,
        range,
        done: false,
    }
}

impl CellRangeIter {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    #[inline]
    pub fn new(range: CellRange) -> Self {
        new_cell_range_iter(range)
    }

    /// Yield the next flat cell index in row-major order, strictly decreasing [`cell_iter_remaining`] by 1.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            cell_iter_wf(old(self)),
        ensures
            cell_iter_wf(final(self)),
            final(self).range == old(self).range,
            old(self).done ==> (r.is_none() && final(self).done && cell_iter_remaining(final(self)) == 0),
            !old(self).done ==> (
                r.is_some()
                    && (r.unwrap() as int) == (old(self).cur_y as int) * (old(self).range.grid_w as int) + (old(self).cur_x as int)
                    && r.unwrap() < final(self).range.grid_w * final(self).range.grid_h
                    && r.unwrap() < MAX_GRID_CELLS
                    && cell_iter_remaining(final(self)) == cell_iter_remaining(old(self)) - 1
                    && (old(self).cur_x < old(self).range.max_x ==> (
                        !final(self).done
                            && final(self).cur_x == old(self).cur_x + 1
                            && final(self).cur_y == old(self).cur_y
                    ))
                    && ((old(self).cur_x == old(self).range.max_x && old(self).cur_y < old(self).range.max_y) ==> (
                        !final(self).done
                            && final(self).cur_x == old(self).range.min_x
                            && final(self).cur_y == old(self).cur_y + 1
                    ))
                    && ((old(self).cur_x == old(self).range.max_x && old(self).cur_y == old(self).range.max_y) ==> (
                        final(self).done
                    ))
            ),
    ))]
    pub fn next_cell(&mut self) -> Option<usize> {
        if self.done {
            return None;
        }
        let cx = self.cur_x;
        let cy = self.cur_y;
        let idx = flat_cell_index(cx, cy, self.range.grid_w, self.range.grid_h);
        if cx < self.range.max_x {
            self.cur_x = cx + 1;
        } else if cy < self.range.max_y {
            self.cur_x = self.range.min_x;
            self.cur_y = cy + 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                let span_x = (self.range.max_x - self.range.min_x + 1) as nat;
                let old_rows = (self.range.max_y - cy) as nat;
                let new_rows = (self.range.max_y - (cy + 1)) as nat;
                assert(new_rows * span_x + span_x == old_rows * span_x) by (nonlinear_arith)
                    requires
                        span_x >= 1,
                        old_rows >= 1,
                        new_rows + 1 == old_rows;
            }
        } else {
            self.done = true;
            #[cfg(verus_keep_ghost)]
            proof! {
                let span_x = (self.range.max_x - self.range.min_x + 1) as nat;
                let old_rows = (self.range.max_y - cy) as nat;
                assert(old_rows * span_x == 0nat) by (nonlinear_arith)
                    requires
                        old_rows == 0nat;
            }
        }
        Some(idx)
    }
}

// ===========================================================================
// Verified Intrusive Uniform Spatial Grid Index
// ===========================================================================

/// Allocate a fresh empty [`SpatialGridIndex`] of size `grid_w x grid_h`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(g =>
    requires
        MIN_GRID_DIM <= grid_w && grid_w <= MAX_GRID_DIM,
        MIN_GRID_DIM <= grid_h && grid_h <= MAX_GRID_DIM,
    ensures
        spatial_grid_wf(&g),
        g.grid_w == grid_w,
        g.grid_h == grid_h,
        g.count == 0,
        forall|c: int, target: usize| !spec_entry_in_cell(&g, c, target),
))]
pub fn new_spatial_grid_index(grid_w: usize, grid_h: usize) -> SpatialGridIndex {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((grid_w as int) * (grid_h as int) <= MAX_GRID_CELLS as int) by (nonlinear_arith)
            requires 1 <= grid_w && grid_w <= 64, 1 <= grid_h && grid_h <= 64;
    }
    let cells = grid_w * grid_h;
    SpatialGridIndex {
        grid_w,
        grid_h,
        head: vec![CELL_EMPTY; cells],
        next: Vec::new(),
        count: 0,
    }
}

impl SpatialGridIndex {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(grid_w: usize, grid_h: usize) -> Self {
        new_spatial_grid_index(grid_w, grid_h)
    }

    /// Reset all cells to empty for a new frame snapshot, reusing allocations when dimensions match.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            spatial_grid_wf(old(self)),
            MIN_GRID_DIM <= grid_w && grid_w <= MAX_GRID_DIM,
            MIN_GRID_DIM <= grid_h && grid_h <= MAX_GRID_DIM,
        ensures
            spatial_grid_wf(final(self)),
            final(self).grid_w == grid_w,
            final(self).grid_h == grid_h,
            final(self).count == 0,
            forall|c: int, target: usize| !spec_entry_in_cell(final(self), c, target),
    ))]
    pub fn reset(&mut self, grid_w: usize, grid_h: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((grid_w as int) * (grid_h as int) <= MAX_GRID_CELLS as int) by (nonlinear_arith)
                requires 1 <= grid_w && grid_w <= 64, 1 <= grid_h && grid_h <= 64;
        }
        let cells = grid_w * grid_h;
        if self.head.len() != cells {
            self.head = vec![CELL_EMPTY; cells];
        } else {
            let mut c: usize = 0;
            while c < cells {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        c <= cells,
                        self.head.len() == cells,
                        forall|k: int| 0 <= k < c as int ==> self.head[k] == CELL_EMPTY,
                    ]);
                    verus_builtin::decreases(cells - c);
                });
                self.head[c] = CELL_EMPTY;
                c = c + 1;
            }
        }
        self.grid_w = grid_w;
        self.grid_h = grid_h;
        self.count = 0;
    }

    /// Link the next sequential entry index (`self.count`) into cell `(cx, cy)`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            spatial_grid_wf(old(self)),
            cx < old(self).grid_w,
            cy < old(self).grid_h,
        ensures
            spatial_grid_wf(final(self)),
            final(self).grid_w == old(self).grid_w,
            final(self).grid_h == old(self).grid_h,
            old(self).count < MAX_GRID_ENTRIES ==> (
                r == Some(old(self).count)
                && final(self).count == old(self).count + 1
                && (forall|c: int, target: usize| #![trigger spec_entry_in_cell(final(self), c, target)]
                    0 <= c < final(self).head@.len() ==> (
                        spec_entry_in_cell(final(self), c, target) <==> (
                            (c == (cy * old(self).grid_w + cx) as int && target == old(self).count)
                            || spec_entry_in_cell(old(self), c, target)
                        )
                    ))
            ),
            old(self).count >= MAX_GRID_ENTRIES ==> (
                r.is_none()
                && final(self).count == old(self).count
                && final(self).head@ == old(self).head@
                && final(self).next@ == old(self).next@
            ),
    ))]
    pub fn insert(&mut self, cx: usize, cy: usize) -> Option<usize> {
        if self.count >= MAX_GRID_ENTRIES {
            return None;
        }
        let idx = self.count;
        let cell = flat_cell_index(cx, cy, self.grid_w, self.grid_h);
        let old_head = self.head[cell];
        if idx < self.next.len() {
            self.next[idx] = old_head;
        } else {
            self.next.push(old_head);
        }
        self.head[cell] = idx as i32;
        self.count = idx + 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|c: int, target: usize| #![trigger spec_entry_in_cell(self, c, target)]
                0 <= c < self.head@.len()
                implies spec_entry_in_cell(self, c, target) == (
                    (c == cell as int && target == idx)
                    || spec_entry_in_cell(old(self), c, target)
                )
            by {
                if c == cell as int {
                    assert(self.head@[c] == idx as i32);
                    if target == idx {
                        assert(spec_in_chain(self.next@, self.count, idx as i32, idx));
                    } else {
                        assert(self.next@[idx as int] == old_head);
                        assert(old_head < idx as i32);
                        lemma_in_chain_frame(old(self).next@, self.next@, idx, self.count, old_head, target);
                    }
                } else {
                    assert(self.head@[c] == old(self).head@[c]);
                    assert(old(self).head@[c] < idx as i32);
                    lemma_in_chain_frame(old(self).next@, self.next@, idx, self.count, old(self).head@[c], target);
                }
            }
            assert forall|c1: int, c2: int, target: usize|
                #![trigger spec_entry_in_cell(self, c1, target), spec_entry_in_cell(self, c2, target)]
                0 <= c1 < self.head@.len() && 0 <= c2 < self.head@.len() && c1 != c2
                    && spec_entry_in_cell(self, c1, target)
                implies !spec_entry_in_cell(self, c2, target)
            by {
                if target == idx {
                    if spec_entry_in_cell(old(self), c1, idx) {
                        lemma_in_chain_le_cur(old(self).next@, idx, old(self).head@[c1], idx);
                        assert(false);
                    }
                    assert(c1 == cell as int);
                    if spec_entry_in_cell(self, c2, idx) {
                        assert(c2 != cell as int);
                        assert(spec_entry_in_cell(old(self), c2, idx));
                        lemma_in_chain_le_cur(old(self).next@, idx, old(self).head@[c2], idx);
                        assert(false);
                    }
                } else {
                    assert(spec_entry_in_cell(old(self), c1, target));
                    if spec_entry_in_cell(self, c2, target) {
                        assert(spec_entry_in_cell(old(self), c2, target));
                        assert(false);
                    }
                }
            }
        }
        Some(idx)
    }

    /// Read the head entry index for flat cell `cell`, or [`CELL_EMPTY`].
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            spatial_grid_wf(self),
            cell < self.head.len(),
        ensures
            r == self.head@[cell as int],
            r == CELL_EMPTY || (0 <= r && (r as usize) < self.count),
    ))]
    pub fn cell_head(&self, cell: usize) -> i32 {
        self.head[cell]
    }

    /// Read the strictly smaller predecessor entry index in the same cell chain, or [`CELL_EMPTY`].
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            spatial_grid_wf(self),
            idx < self.count,
        ensures
            r == self.next@[idx as int],
            r == CELL_EMPTY || (0 <= r && (r as usize) < idx),
    ))]
    pub fn next_entry(&self, idx: usize) -> i32 {
        self.next[idx]
    }

    /// Append every entry index located in `range` to `out`, proving termination, prefix
    /// preservation, soundness, completeness, and duplicate-freedom.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            spatial_grid_wf(self),
            cell_range_wf(&range),
            range.grid_w == self.grid_w,
            range.grid_h == self.grid_h,
        ensures
            old(out).len() <= final(out).len(),
            forall|k: int| 0 <= k < old(out).len() as int ==> final(out)@[k] == old(out)@[k],
            forall|k: int| old(out).len() <= k < final(out).len() as int ==> final(out)@[k] < self.count,
            forall|k: int| #![trigger final(out)@[k]]
                old(out).len() <= k < final(out).len() as int ==>
                    spec_entry_in_range(self, range, final(out)@[k]),
            forall|c: int, target: usize|
                #![trigger spec_cell_in_range(range, c), spec_entry_in_cell(self, c, target)]
                spec_cell_in_range(range, c) && spec_entry_in_cell(self, c, target) ==>
                    exists|k: int| old(out).len() <= k < final(out).len() as int && final(out)@[k] == target,
            forall|a: int, b: int| #![trigger final(out)@[a], final(out)@[b]]
                old(out).len() as int <= a < b < final(out).len() as int ==> final(out)@[a] != final(out)@[b],
    ))]
    pub fn collect_range(&self, range: CellRange, out: &mut Vec<usize>) {
        let mut it = new_cell_range_iter(range);
        while !it.done {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    spatial_grid_wf(self),
                    cell_iter_wf(&it),
                    it.range == range,
                    it.range.grid_w == self.grid_w,
                    it.range.grid_h == self.grid_h,
                    old(out).len() <= out.len(),
                    forall|k: int| 0 <= k < old(out).len() as int ==> out@[k] == old(out)@[k],
                    forall|k: int| old(out).len() <= k < out.len() as int ==> out@[k] < self.count,
                    forall|k: int| #![trigger out@[k]]
                        old(out).len() <= k < out.len() as int ==>
                            spec_entry_before_iter(self, &it, out@[k]),
                    forall|c: int, target: usize|
                        #![trigger spec_cell_before_iter(&it, c), spec_entry_in_cell(self, c, target)]
                        spec_cell_before_iter(&it, c) && spec_entry_in_cell(self, c, target) ==>
                            exists|k: int| old(out).len() <= k < out.len() as int && out@[k] == target,
                    forall|a: int, b: int| #![trigger out@[a], out@[b]]
                        old(out).len() as int <= a < b < out.len() as int ==> out@[a] != out@[b],
                ]);
                verus_builtin::decreases(cell_iter_remaining(&it));
            });
            let prev_it = it;
            let _ = prev_it;
            if let Some(cell) = it.next_cell() {
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_iter_step_cells(&prev_it, &it, cell);
                }
                let pre_len = out.len();
                let _ = pre_len;
                let mut cur = self.cell_head(cell);
                while cur >= 0 {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            spatial_grid_wf(self),
                            cell_iter_wf(&prev_it),
                            cell_iter_wf(&it),
                            prev_it.range == range,
                            it.range == range,
                            (cell as int) < self.head@.len(),
                            !spec_cell_before_iter(&prev_it, cell as int),
                            forall|c: int| spec_cell_before_iter(&it, c)
                                <==> (spec_cell_before_iter(&prev_it, c) || c == cell as int),
                            cur >= CELL_EMPTY,
                            cur < self.count as i32,
                            old(out).len() <= pre_len,
                            pre_len <= out.len(),
                            forall|k: int| 0 <= k < old(out).len() as int ==> out@[k] == old(out)@[k],
                            forall|k: int| old(out).len() <= k < out.len() as int ==> out@[k] < self.count,
                            forall|k: int| #![trigger out@[k]]
                                old(out).len() <= k < pre_len as int ==>
                                    spec_entry_before_iter(self, &prev_it, out@[k]),
                            forall|k: int| pre_len as int <= k < out.len() as int ==> (
                                spec_entry_in_cell(self, cell as int, #[trigger] out@[k])
                                && (cur < 0 || (out@[k] as int) > (cur as int))
                            ),
                            forall|c: int, target: usize|
                                #![trigger spec_cell_before_iter(&prev_it, c), spec_entry_in_cell(self, c, target)]
                                spec_cell_before_iter(&prev_it, c) && spec_entry_in_cell(self, c, target) ==>
                                    exists|k: int| old(out).len() <= k < pre_len as int && out@[k] == target,
                            forall|target: usize| #[trigger] spec_in_chain(self.next@, self.count, cur, target) ==>
                                spec_entry_in_cell(self, cell as int, target),
                            forall|target: usize| #[trigger] spec_entry_in_cell(self, cell as int, target) ==> (
                                spec_in_chain(self.next@, self.count, cur, target)
                                || exists|k: int| pre_len as int <= k < out.len() as int && out@[k] == target
                            ),
                            forall|a: int, b: int| #![trigger out@[a], out@[b]]
                                old(out).len() as int <= a < b < out.len() as int ==> out@[a] != out@[b],
                        ]);
                        verus_builtin::decreases(cur + 1);
                    });
                    let idx = cur as usize;
                    let next_cur = self.next_entry(idx);
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert(spec_in_chain(self.next@, self.count, cur, idx));
                        assert(spec_entry_in_cell(self, cell as int, idx));
                        assert forall|k: int| old(out).len() as int <= k < out.len() as int
                            implies out@[k] != idx
                        by {
                            if k < pre_len as int {
                                assert(spec_entry_before_iter(self, &prev_it, out@[k]));
                                let c0 = choose|c0: int| #![trigger spec_entry_in_cell(self, c0, out@[k])]
                                    spec_cell_before_iter(&prev_it, c0)
                                    && spec_entry_in_cell(self, c0, out@[k]);
                                assert(c0 != cell as int);
                                if out@[k] == idx {
                                    assert(spec_entry_in_cell(self, c0, idx));
                                    assert(spec_entry_in_cell(self, cell as int, idx));
                                    assert(false);
                                }
                            } else {
                                assert((out@[k] as int) > (cur as int));
                            }
                        }
                        assert forall|k: int| #![trigger out@.push(idx)[k]]
                            old(out).len() as int <= k < pre_len as int
                            implies spec_entry_before_iter(self, &prev_it, out@.push(idx)[k])
                        by {
                            assert(out@.push(idx)[k] == out@[k]);
                            assert(spec_entry_before_iter(self, &prev_it, out@[k]));
                        }
                        assert forall|c: int, target: usize|
                            #![trigger spec_cell_before_iter(&prev_it, c), spec_entry_in_cell(self, c, target)]
                            spec_cell_before_iter(&prev_it, c) && spec_entry_in_cell(self, c, target)
                            implies exists|k: int| old(out).len() as int <= k < pre_len as int && out@.push(idx)[k] == target
                        by {
                            lemma_seq_push_has_elem(out@, idx, old(out).len() as int, pre_len as int, target);
                        }
                        assert forall|target: usize| #[trigger] spec_in_chain(self.next@, self.count, next_cur, target)
                            implies spec_entry_in_cell(self, cell as int, target)
                        by {
                            lemma_in_chain_le_cur(self.next@, self.count, next_cur, target);
                            assert(target != idx);
                            assert(spec_in_chain(self.next@, self.count, cur, target));
                        }
                        assert forall|target: usize| #[trigger] spec_entry_in_cell(self, cell as int, target)
                            implies (
                                spec_in_chain(self.next@, self.count, next_cur, target)
                                || exists|k: int| pre_len as int <= k < out@.push(idx).len() && out@.push(idx)[k] == target
                            )
                        by {
                            if target == idx {
                                let last = out@.len() as int;
                                assert(pre_len as int <= last < out@.push(idx).len() && out@.push(idx)[last] == idx);
                            } else if spec_in_chain(self.next@, self.count, cur, target) {
                                assert(spec_in_chain(self.next@, self.count, next_cur, target));
                            } else {
                                lemma_seq_push_has_elem(out@, idx, pre_len as int, out@.len() as int, target);
                            }
                        }
                    }
                    out.push(idx);
                    cur = next_cur;
                }
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert forall|k: int| #![trigger out@[k]]
                        old(out).len() as int <= k < out.len() as int
                        implies spec_entry_before_iter(self, &it, out@[k])
                    by {
                        if k < pre_len as int {
                            assert(spec_entry_before_iter(self, &prev_it, out@[k]));
                            let c0 = choose|c0: int| #![trigger spec_entry_in_cell(self, c0, out@[k])]
                                spec_cell_before_iter(&prev_it, c0)
                                && spec_entry_in_cell(self, c0, out@[k]);
                            assert(spec_cell_before_iter(&it, c0));
                            assert(spec_entry_in_cell(self, c0, out@[k]));
                        } else {
                            assert(spec_cell_before_iter(&it, cell as int));
                            assert(spec_entry_in_cell(self, cell as int, out@[k]));
                        }
                    }
                    assert forall|c: int, target: usize|
                        #![trigger spec_cell_before_iter(&it, c), spec_entry_in_cell(self, c, target)]
                        spec_cell_before_iter(&it, c) && spec_entry_in_cell(self, c, target)
                        implies exists|k: int| old(out).len() as int <= k < out.len() as int && out@[k] == target
                    by {
                        if c == cell as int {
                            assert(!spec_in_chain(self.next@, self.count, cur, target));
                            let k = choose|k: int| pre_len as int <= k < out.len() as int && out@[k] == target;
                            assert(old(out).len() as int <= k < out.len() as int && out@[k] == target);
                        } else {
                            assert(spec_cell_before_iter(&prev_it, c));
                            let k = choose|k: int| old(out).len() as int <= k < pre_len as int && out@[k] == target;
                            assert(old(out).len() as int <= k < out.len() as int && out@[k] == target);
                        }
                    }
                }
            }
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|c: int| spec_cell_before_iter(&it, c) <==> spec_cell_in_range(range, c) by {}
            assert forall|k: int| #![trigger out@[k]]
                old(out).len() as int <= k < out.len() as int
                implies spec_entry_in_range(self, range, out@[k])
            by {
                assert(spec_entry_before_iter(self, &it, out@[k]));
                let c0 = choose|c0: int| #![trigger spec_entry_in_cell(self, c0, out@[k])]
                    spec_cell_before_iter(&it, c0) && spec_entry_in_cell(self, c0, out@[k]);
                assert(spec_cell_in_range(range, c0));
                assert(spec_entry_in_cell(self, c0, out@[k]));
            }
            assert forall|c: int, target: usize|
                #![trigger spec_cell_in_range(range, c), spec_entry_in_cell(self, c, target)]
                spec_cell_in_range(range, c) && spec_entry_in_cell(self, c, target)
                implies exists|k: int| old(out).len() as int <= k < out.len() as int && out@[k] == target
            by {
                assert(spec_cell_before_iter(&it, c));
            }
        }
    }
}

// ===========================================================================
// Verified NPC UpdateLookAt Predicate, Priority Slots, Perception & Cadence
// ===========================================================================

/// Exact stationary animation predicate matching `CNWCObject::AnimationStationary`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == is_stationary_spec(anim),
))]
pub fn is_animation_stationary(anim: u16) -> bool {
    !((anim >= 2 && anim <= 4)
        || (anim >= 0x4e && anim <= 0x4f)
        || (anim >= 0x54 && anim <= 0x57))
}

/// Gate matching `CNWCCreature::UpdateLookAt`: creature must have both lower AI bits set (`& 3 == 3`)
/// and must not be playing a stationary animation other than pause (`0`) or sit (`0x24`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((ai_flags & 3u16) == 3u16
            && !(is_stationary_spec(cur_anim) && cur_anim != 0u16 && cur_anim != 0x24u16)),
))]
pub fn is_look_at_allowed(ai_flags: u16, cur_anim: u16) -> bool {
    if (ai_flags & 3u16) != 3u16 {
        return false;
    }
    if is_animation_stationary(cur_anim) && cur_anim != 0u16 && cur_anim != 0x24u16 {
        return false;
    }
    true
}

/// Compute look-at priority slot 0 from `ai_flags` and `ai_target`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == if (ai_flags & 2u16) != 0u16 { ai_target } else { OBJECT_INVALID },
))]
pub fn slot0_ai_target(ai_flags: u16, ai_target: u32) -> u32 {
    if (ai_flags & 2u16) != 0u16 {
        ai_target
    } else {
        OBJECT_INVALID
    }
}

/// Returns `true` iff `slot` is the player-proximity priority slot (`3`, 5.0m range vs 8.0m).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        slot < LOOK_AT_SLOT_COUNT,
    ensures
        r <==> (slot == 3),
))]
pub fn look_at_slot_is_player(slot: usize) -> bool {
    slot == 3
}

/// Bounded perception-list check matching `CNWCCreature::UpdateLookAt`:
/// returns `false` when `nodes` is empty or any inspected node for `target_oid` has neither
/// `VIS_MARK_SEEN` nor `VIS_MARK_HEARD` set.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        nodes.len() == 0 ==> !r,
        nodes.len() > 0 ==> (
            r <==> (forall|k: int| 0 <= k < (if nodes.len() > MAX_PERCEPTION_SCAN { MAX_PERCEPTION_SCAN } else { nodes.len() }) as int ==> !(
                nodes[k].oid == target_oid
                    && (nodes[k].marks & VIS_MARK_SEEN) == 0u8
                    && (nodes[k].marks & VIS_MARK_HEARD) == 0u8
            ))
        ),
))]
pub fn is_target_perceived(nodes: &[PerceptionNode], target_oid: u32) -> bool {
    if nodes.len() == 0 {
        return false;
    }
    let limit = if nodes.len() > MAX_PERCEPTION_SCAN {
        MAX_PERCEPTION_SCAN
    } else {
        nodes.len()
    };
    let mut i: usize = 0;
    while i < limit {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= limit,
                limit <= nodes.len(),
                limit == if nodes.len() > MAX_PERCEPTION_SCAN { MAX_PERCEPTION_SCAN } else { nodes.len() },
                forall|k: int| 0 <= k < i as int ==> !(
                    nodes[k].oid == target_oid
                        && (nodes[k].marks & VIS_MARK_SEEN) == 0u8
                        && (nodes[k].marks & VIS_MARK_HEARD) == 0u8
                ),
            ]);
            verus_builtin::decreases(limit - i);
        });
        let node = nodes[i];
        if node.oid == target_oid
            && (node.marks & VIS_MARK_SEEN) == 0u8
            && (node.marks & VIS_MARK_HEARD) == 0u8
        {
            return false;
        }
        i = i + 1;
    }
    true
}

/// Evaluate look-at priority slots `0..4` in order: clears any self-referencing slot encountered
/// before a match and returns the highest-priority valid slot whose target lies inside the cone.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.chosen_slot <= LOOK_AT_SLOT_NONE,
        res.chosen_slot < LOOK_AT_SLOT_NONE ==> (
            (res.chosen_slot as usize) < LOOK_AT_SLOT_COUNT
                && res.chosen_oid == slots[res.chosen_slot as int]
                && res.chosen_oid != self_oid
                && res.chosen_oid != OBJECT_INVALID
                && in_cone[res.chosen_slot as int]
                && (forall|j: int| 0 <= j < res.chosen_slot as int ==> (
                    slots[j] == self_oid || slots[j] == OBJECT_INVALID || !in_cone[j]
                ))
                && (forall|j: int| 0 <= j < res.chosen_slot as int ==> (
                    res.slots[j] == if slots[j] == self_oid { OBJECT_INVALID } else { slots[j] }
                ))
                && (forall|j: int| res.chosen_slot as int <= j < LOOK_AT_SLOT_COUNT as int ==> (
                    res.slots[j] == slots[j]
                ))
        ),
        res.chosen_slot == LOOK_AT_SLOT_NONE ==> (
            res.chosen_oid == OBJECT_INVALID
                && (forall|j: int| 0 <= j < LOOK_AT_SLOT_COUNT as int ==> (
                    res.slots[j] == (if slots[j] == self_oid { OBJECT_INVALID } else { slots[j] })
                        && (slots[j] != self_oid ==> (slots[j] == OBJECT_INVALID || !in_cone[j]))
                ))
        ),
))]
pub fn select_look_at_slot(
    slots: [u32; LOOK_AT_SLOT_COUNT],
    self_oid: u32,
    in_cone: [bool; LOOK_AT_SLOT_COUNT],
) -> LookAtSlotChoice {
    let mut out = slots;
    let mut i: usize = 0;
    while i < LOOK_AT_SLOT_COUNT {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= LOOK_AT_SLOT_COUNT,
                forall|j: int| 0 <= j < i as int ==> (
                    out[j] == (if slots[j] == self_oid { OBJECT_INVALID } else { slots[j] })
                        && (slots[j] != self_oid ==> (slots[j] == OBJECT_INVALID || !in_cone[j]))
                ),
                forall|j: int| i as int <= j < LOOK_AT_SLOT_COUNT as int ==> out[j] == slots[j],
            ]);
            verus_builtin::decreases(LOOK_AT_SLOT_COUNT - i);
        });
        let oid = out[i];
        if oid == self_oid {
            out[i] = OBJECT_INVALID;
        } else if oid != OBJECT_INVALID && in_cone[i] {
            return LookAtSlotChoice {
                slots: out,
                chosen_slot: i as u8,
                chosen_oid: oid,
            };
        }
        i = i + 1;
    }
    LookAtSlotChoice {
        slots: out,
        chosen_slot: LOOK_AT_SLOT_NONE,
        chosen_oid: OBJECT_INVALID,
    }
}

/// Clamp user-configured NPC look-at cadence stride into `[0, LOOK_AT_MAX_STRIDE]`.
/// `0` and `1` both evaluate every frame.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= LOOK_AT_MAX_STRIDE,
        raw <= LOOK_AT_MAX_STRIDE ==> r == raw,
        raw > LOOK_AT_MAX_STRIDE ==> r == LOOK_AT_MAX_STRIDE,
))]
pub fn clamp_look_at_stride(raw: u32) -> u32 {
    if raw > LOOK_AT_MAX_STRIDE {
        LOOK_AT_MAX_STRIDE
    } else {
        raw
    }
}

/// Deterministic staggered NPC look-at cadence scheduler.
///
/// - Always evaluates immediately when `stride <= 1` or `state_changed` is `true`.
/// - For power-of-two `stride` (including the default `8`): evaluates iff `((oid ^ frame) & (stride - 1)) == 0`.
/// - For non-power-of-two `stride >= 2`: evaluates iff `(frame % stride) == (oid % stride)`.
///
/// Both cases are proven via [`lemma_pow2_cadence_visited`] and [`lemma_general_cadence_visited`]
/// to visit every OID at least once every `stride` consecutive frames.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (stride <= 1u32 || state_changed) ==> r,
        (stride >= 2u32 && !state_changed && (stride & ((stride - 1) as u32)) == 0u32) ==> (
            r <==> (((oid ^ frame) & ((stride - 1) as u32)) == 0u32)
        ),
        (stride >= 2u32 && !state_changed && (stride & ((stride - 1) as u32)) != 0u32) ==> (
            r <==> ((frame % stride) == (oid % stride))
        ),
))]
pub fn should_eval_npc_look_at(oid: u32, frame: u32, stride: u32, state_changed: bool) -> bool {
    if stride <= 1u32 || state_changed {
        return true;
    }
    let mask = stride - 1u32;
    if (stride & mask) == 0u32 {
        ((oid ^ frame) & mask) == 0u32
    } else {
        (frame % stride) == (oid % stride)
    }
}

/// Hash an OID into `[0, NPC_STATE_TABLE_SIZE)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_npc_state_index(oid),
        r < NPC_STATE_TABLE_SIZE,
))]
pub fn npc_state_index(oid: u32) -> usize {
    let h: u32 = (oid ^ (oid >> 10u32)) & NPC_STATE_TABLE_MASK;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(h < 1024u32) by (bit_vector)
            requires h == ((oid ^ (oid >> 10u32)) & 1023u32);
    }
    h as usize
}

/// Allocate an empty [`NpcLookAtStateTable`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(t =>
    ensures
        npc_state_table_wf(&t),
        t.epoch == 1,
))]
pub fn new_npc_look_at_state_table() -> NpcLookAtStateTable {
    let mut slots: Vec<NpcLookAtSig> = Vec::new();
    let mut i: usize = 0;
    while i < NPC_STATE_TABLE_SIZE {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= NPC_STATE_TABLE_SIZE,
                slots.len() == i,
                forall|k: int| 0 <= k < i as int ==> slots[k].oid == OBJECT_INVALID,
            ]);
            verus_builtin::decreases(NPC_STATE_TABLE_SIZE - i);
        });
        slots.push(NpcLookAtSig {
            oid: OBJECT_INVALID,
            sig: 0,
            epoch: 0,
        });
        i = i + 1;
    }
    NpcLookAtStateTable { slots, epoch: 1 }
}

impl NpcLookAtStateTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_npc_look_at_state_table()
    }

    /// Clear all cached NPC signatures.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            npc_state_table_wf(old(self)),
        ensures
            npc_state_table_wf(final(self)),
            final(self).epoch == old(self).epoch,
            forall|i: int| 0 <= i < NPC_STATE_TABLE_SIZE as int ==> final(self).slots[i].oid == OBJECT_INVALID,
    ))]
    pub fn clear(&mut self) {
        let mut i: usize = 0;
        while i < NPC_STATE_TABLE_SIZE {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= NPC_STATE_TABLE_SIZE,
                    self.slots.len() == NPC_STATE_TABLE_SIZE,
                    self.epoch == old(self).epoch,
                    forall|k: int| 0 <= k < i as int ==> self.slots[k].oid == OBJECT_INVALID,
                ]);
                verus_builtin::decreases(NPC_STATE_TABLE_SIZE - i);
            });
            self.slots[i] = NpcLookAtSig {
                oid: OBJECT_INVALID,
                sig: 0,
                epoch: 0,
            };
            i = i + 1;
        }
    }

    /// Synchronize table epoch with `area_epoch`, invalidating prior entries in O(1) when monotonic.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            npc_state_table_wf(old(self)),
        ensures
            npc_state_table_wf(final(self)),
            final(self).epoch == area_epoch,
            old(self).epoch != area_epoch ==> (
                forall|i: int| 0 <= i < NPC_STATE_TABLE_SIZE as int ==> (
                    final(self).slots[i].oid == OBJECT_INVALID
                        || final(self).slots[i].epoch != final(self).epoch
                )
            ),
    ))]
    pub fn sync_epoch(&mut self, area_epoch: u32) {
        if self.epoch == area_epoch {
            return;
        }
        if area_epoch < self.epoch {
            self.clear();
        }
        self.epoch = area_epoch;
    }

    /// Check whether `oid`'s input signature `sig` changed since last recorded in the current epoch.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(changed =>
        requires
            npc_state_table_wf(old(self)),
        ensures
            npc_state_table_wf(final(self)),
            final(self).epoch == old(self).epoch,
            oid == OBJECT_INVALID ==> (changed && final(self).slots@ == old(self).slots@),
            !changed ==> final(self).slots@ == old(self).slots@,
            oid != OBJECT_INVALID ==> (
                (!changed <==> (
                    old(self).slots@[spec_npc_state_index(oid) as int].oid == oid
                        && old(self).slots@[spec_npc_state_index(oid) as int].sig == sig
                        && old(self).slots@[spec_npc_state_index(oid) as int].epoch == old(self).epoch
                ))
                && final(self).slots@[spec_npc_state_index(oid) as int].oid == oid
                && final(self).slots@[spec_npc_state_index(oid) as int].sig == sig
                && final(self).slots@[spec_npc_state_index(oid) as int].epoch == final(self).epoch
                && (forall|k: int| 0 <= k < NPC_STATE_TABLE_SIZE as int
                    && k != spec_npc_state_index(oid) as int
                    ==> final(self).slots@[k] == old(self).slots@[k])
            ),
    ))]
    pub fn check_and_record(&mut self, oid: u32, sig: u64) -> bool {
        if oid == OBJECT_INVALID {
            return true;
        }
        let idx = npc_state_index(oid);
        let cur = self.slots[idx];
        if cur.oid == oid && cur.sig == sig && cur.epoch == self.epoch {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(
                    0 <= idx as int
                        && (idx as int) < NPC_STATE_TABLE_SIZE as int
                        && old(self).slots[idx as int].oid == oid
                        && old(self).slots[idx as int].sig == sig
                        && old(self).slots[idx as int].epoch == old(self).epoch
                );
            }
            return false;
        }
        self.slots[idx] = NpcLookAtSig {
            oid,
            sig,
            epoch: self.epoch,
        };
        true
    }
}

// ===========================================================================
// Verified SetWind Dirty-State Deduplication Table
// ===========================================================================

/// Hash a gob pointer into `[0, WIND_CACHE_SIZE)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_wind_hash_index(gob_ptr),
        r < WIND_CACHE_SIZE,
))]
pub fn wind_hash_index(gob_ptr: usize) -> usize {
    let k: u64 = gob_ptr as u64;
    let h: u64 = (k ^ (k >> 4u64) ^ (k >> 15u64) ^ (k >> 29u64)) & (WIND_CACHE_MASK as u64);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(h < 2048u64) by (bit_vector)
            requires h == ((k ^ (k >> 4u64) ^ (k >> 15u64) ^ (k >> 29u64)) & 2047u64);
    }
    h as usize
}

/// Compute wrapped linear probe slot `(base + step) mod WIND_CACHE_SIZE`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        base < WIND_CACHE_SIZE,
        step < WIND_MAX_PROBES,
    ensures
        r == spec_wind_probe_index(base, step),
        r < WIND_CACHE_SIZE,
        r == if base + step >= WIND_CACHE_SIZE { base + step - WIND_CACHE_SIZE } else { base + step },
))]
pub fn wind_probe_index(base: usize, step: usize) -> usize {
    let sum = base + step;
    if sum >= WIND_CACHE_SIZE {
        sum - WIND_CACHE_SIZE
    } else {
        sum
    }
}

/// Allocate an empty [`WindStateCache`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    ensures
        wind_cache_wf(&c),
        c.epoch == 1,
        c.hits == 0,
        c.misses == 0,
        c.evictions == 0,
))]
pub fn new_wind_state_cache() -> WindStateCache {
    let mut slots: Vec<WindSlot> = Vec::new();
    let mut i: usize = 0;
    while i < WIND_CACHE_SIZE {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= WIND_CACHE_SIZE,
                slots.len() == i,
                forall|k: int| 0 <= k < i as int ==> slots[k].gob_ptr == 0,
            ]);
            verus_builtin::decreases(WIND_CACHE_SIZE - i);
        });
        slots.push(WindSlot {
            gob_ptr: 0,
            enabled: 0,
            intensity_bits: 0,
            epoch: 0,
        });
        i = i + 1;
    }
    WindStateCache {
        slots,
        epoch: 1,
        hits: 0,
        misses: 0,
        evictions: 0,
    }
}

impl WindStateCache {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_wind_state_cache()
    }

    /// Clear every slot in the wind cache.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            wind_cache_wf(old(self)),
        ensures
            wind_cache_wf(final(self)),
            final(self).epoch == old(self).epoch,
            forall|i: int| 0 <= i < WIND_CACHE_SIZE as int ==> final(self).slots[i].gob_ptr == 0,
    ))]
    pub fn clear(&mut self) {
        let mut i: usize = 0;
        while i < WIND_CACHE_SIZE {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= WIND_CACHE_SIZE,
                    self.slots.len() == WIND_CACHE_SIZE,
                    self.epoch == old(self).epoch,
                    forall|k: int| 0 <= k < i as int ==> self.slots[k].gob_ptr == 0,
                ]);
                verus_builtin::decreases(WIND_CACHE_SIZE - i);
            });
            self.slots[i] = WindSlot {
                gob_ptr: 0,
                enabled: 0,
                intensity_bits: 0,
                epoch: 0,
            };
            i = i + 1;
        }
    }

    /// Invalidate all cached wind states on area transition (O(1) until 32-bit wraparound).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            wind_cache_wf(old(self)),
        ensures
            wind_cache_wf(final(self)),
            final(self).epoch != old(self).epoch,
            forall|i: int| 0 <= i < WIND_CACHE_SIZE as int ==> (
                final(self).slots[i].gob_ptr == 0
                    || final(self).slots[i].epoch != final(self).epoch
            ),
    ))]
    pub fn bump_epoch(&mut self) {
        if self.epoch == u32::MAX {
            self.clear();
            self.epoch = 1;
        } else {
            self.epoch = self.epoch + 1;
        }
    }

    /// Synchronize the wind cache epoch with an external `area_epoch`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            wind_cache_wf(old(self)),
        ensures
            wind_cache_wf(final(self)),
            final(self).epoch == area_epoch,
            old(self).epoch != area_epoch ==> (
                forall|i: int| 0 <= i < WIND_CACHE_SIZE as int ==> (
                    final(self).slots[i].gob_ptr == 0
                        || final(self).slots[i].epoch != final(self).epoch
                )
            ),
    ))]
    pub fn sync_epoch(&mut self, area_epoch: u32) {
        if self.epoch == area_epoch {
            return;
        }
        if area_epoch < self.epoch {
            self.clear();
        }
        self.epoch = area_epoch;
    }

    /// Check whether `(gob_ptr, enabled, intensity_bits)` matches the cached state for the current
    /// epoch, updating the table on miss or value change.
    ///
    /// Proves:
    /// - Probe loop terminates within [`WIND_MAX_PROBES`] iterations and stays in bounds.
    /// - Returns [`WindUpdate::Unchanged`] only when `gob_ptr != 0` and an exact matching slot for
    ///   the current epoch already existed in the cache.
    /// - Returns [`WindUpdate::Changed`] on null `gob_ptr`, epoch bump, or any value mismatch, and
    ///   records the new state when `gob_ptr != 0`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            wind_cache_wf(old(self)),
        ensures
            wind_cache_wf(final(self)),
            final(self).epoch == old(self).epoch,
            gob_ptr == 0 ==> (r == WindUpdate::Changed && final(self).slots@ == old(self).slots@),
            (r == WindUpdate::Unchanged) <==> (
                gob_ptr != 0
                    && exists|idx: int| 0 <= idx < WIND_CACHE_SIZE as int
                        && wind_slot_matches(old(self).slots[idx], gob_ptr, enabled, intensity_bits, old(self).epoch)
            ),
            r == WindUpdate::Unchanged ==> final(self).slots@ == old(self).slots@,
            (r == WindUpdate::Changed && gob_ptr != 0) ==> (
                exists|idx: int| 0 <= idx < WIND_CACHE_SIZE as int
                    && wind_slot_matches(final(self).slots[idx], gob_ptr, enabled, intensity_bits, final(self).epoch)
            ),
            (gob_ptr != 0 && exists|step: usize| step < WIND_MAX_PROBES
                && wind_slot_matches(
                    old(self).slots[spec_wind_probe_index(spec_wind_hash_index(gob_ptr), step) as int],
                    gob_ptr,
                    enabled,
                    intensity_bits,
                    old(self).epoch,
                )) ==> r == WindUpdate::Unchanged,
    ))]
    pub fn check_and_update(
        &mut self,
        gob_ptr: usize,
        enabled: u8,
        intensity_bits: u32,
    ) -> WindUpdate {
        if gob_ptr == 0 {
            if self.misses < u64::MAX {
                self.misses = self.misses + 1;
            }
            return WindUpdate::Changed;
        }
        let base = wind_hash_index(gob_ptr);
        let cur_epoch = self.epoch;
        let mut first_free: usize = WIND_CACHE_SIZE;
        let mut step: usize = 0;
        while step < WIND_MAX_PROBES {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    step <= WIND_MAX_PROBES,
                    gob_ptr != 0,
                    wind_cache_wf(self),
                    self.epoch == old(self).epoch,
                    cur_epoch == self.epoch,
                    self.slots@ == old(self).slots@,
                    base == spec_wind_hash_index(gob_ptr),
                    base < WIND_CACHE_SIZE,
                    first_free <= WIND_CACHE_SIZE,
                    first_free < WIND_CACHE_SIZE ==> exists|d: usize|
                        d < step && first_free == spec_wind_probe_index(base, d),
                    forall|d: usize| #![trigger spec_wind_probe_index(base, d)]
                        d < step ==> !(
                            self.slots@[spec_wind_probe_index(base, d) as int].gob_ptr == gob_ptr
                                && self.slots@[spec_wind_probe_index(base, d) as int].epoch == cur_epoch
                        ),
                ]);
                verus_builtin::decreases(WIND_MAX_PROBES - step);
            });
            let idx = wind_probe_index(base, step);
            let slot = self.slots[idx];
            if slot.gob_ptr == gob_ptr && slot.epoch == cur_epoch {
                if slot.enabled == enabled && slot.intensity_bits == intensity_bits {
                    if self.hits < u64::MAX {
                        self.hits = self.hits + 1;
                    }
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert(wind_slot_matches(
                            old(self).slots[idx as int],
                            gob_ptr,
                            enabled,
                            intensity_bits,
                            old(self).epoch,
                        ));
                    }
                    return WindUpdate::Unchanged;
                }
                self.slots[idx] = WindSlot {
                    gob_ptr,
                    enabled,
                    intensity_bits,
                    epoch: cur_epoch,
                };
                if self.misses < u64::MAX {
                    self.misses = self.misses + 1;
                }
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(wind_slot_matches(
                        self.slots[idx as int],
                        gob_ptr,
                        enabled,
                        intensity_bits,
                        self.epoch,
                    ));
                    assert(step < WIND_MAX_PROBES && (idx as int) == spec_wind_probe_index(spec_wind_hash_index(gob_ptr), step) as int);
                    assert forall|i: int, j: int| #![trigger self.slots@[i], self.slots@[j]]
                        0 <= i < WIND_CACHE_SIZE as int && 0 <= j < WIND_CACHE_SIZE as int && i != j
                            && self.slots@[i].gob_ptr != 0 && self.slots@[i].epoch == self.epoch
                            && self.slots@[j].gob_ptr != 0 && self.slots@[j].epoch == self.epoch
                        implies self.slots@[i].gob_ptr != self.slots@[j].gob_ptr
                    by {
                        assert(self.slots@[i].gob_ptr == old(self).slots@[i].gob_ptr);
                        assert(self.slots@[i].epoch == old(self).slots@[i].epoch);
                        assert(self.slots@[j].gob_ptr == old(self).slots@[j].gob_ptr);
                        assert(self.slots@[j].epoch == old(self).slots@[j].epoch);
                    }
                    assert forall|i: int| #![trigger self.slots@[i]]
                        0 <= i < WIND_CACHE_SIZE as int
                            && self.slots@[i].gob_ptr != 0 && self.slots@[i].epoch == self.epoch
                        implies exists|st: usize| st < WIND_MAX_PROBES
                            && i == spec_wind_probe_index(spec_wind_hash_index(self.slots@[i].gob_ptr), st) as int
                    by {
                        if i == idx as int {
                            assert(step < WIND_MAX_PROBES
                                && i == spec_wind_probe_index(spec_wind_hash_index(self.slots@[i].gob_ptr), step) as int);
                        } else {
                            assert(self.slots@[i] == old(self).slots@[i]);
                        }
                    }
                    assert forall|p: int| 0 <= p < WIND_CACHE_SIZE as int
                        implies !wind_slot_matches(old(self).slots[p], gob_ptr, enabled, intensity_bits, old(self).epoch)
                    by {
                        if wind_slot_matches(old(self).slots[p], gob_ptr, enabled, intensity_bits, old(self).epoch) {
                            assert(p != idx as int);
                            assert(old(self).slots[p].gob_ptr == old(self).slots[idx as int].gob_ptr);
                            assert(false);
                        }
                    }
                }
                return WindUpdate::Changed;
            }
            if first_free == WIND_CACHE_SIZE && (slot.gob_ptr == 0 || slot.epoch != cur_epoch) {
                first_free = idx;
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(step < step + 1 && first_free == spec_wind_probe_index(base, step));
                }
            }
            step = step + 1;
        }

        let target = if first_free < WIND_CACHE_SIZE {
            first_free
        } else {
            let ev = self.evictions;
            let ev_step_u64: u64 = ev & 15u64;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(ev_step_u64 < 16u64) by (bit_vector)
                    requires ev_step_u64 == (ev & 15u64);
            }
            if self.evictions < u64::MAX {
                self.evictions = self.evictions + 1;
            }
            let ev_idx = wind_probe_index(base, ev_step_u64 as usize);
            #[cfg(verus_keep_ghost)]
            proof! {
                assert((ev_step_u64 as usize) < WIND_MAX_PROBES
                    && ev_idx == spec_wind_probe_index(base, ev_step_u64 as usize));
            }
            ev_idx
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(exists|d: usize| d < WIND_MAX_PROBES && target == spec_wind_probe_index(base, d));
            assert forall|p: int| 0 <= p < WIND_CACHE_SIZE as int
                implies !(old(self).slots[p].gob_ptr == gob_ptr && old(self).slots[p].epoch == cur_epoch)
            by {
                if old(self).slots[p].gob_ptr == gob_ptr && old(self).slots[p].epoch == cur_epoch {
                    let d = choose|d: usize| d < WIND_MAX_PROBES
                        && p == spec_wind_probe_index(spec_wind_hash_index(gob_ptr), d) as int;
                    assert(spec_wind_probe_index(base, d) as int == p);
                    assert(false);
                }
            }
        }
        self.slots[target] = WindSlot {
            gob_ptr,
            enabled,
            intensity_bits,
            epoch: cur_epoch,
        };
        if self.misses < u64::MAX {
            self.misses = self.misses + 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(wind_slot_matches(
                self.slots[target as int],
                gob_ptr,
                enabled,
                intensity_bits,
                self.epoch,
            ));
            assert forall|i: int, j: int| #![trigger self.slots@[i], self.slots@[j]]
                0 <= i < WIND_CACHE_SIZE as int && 0 <= j < WIND_CACHE_SIZE as int && i != j
                    && self.slots@[i].gob_ptr != 0 && self.slots@[i].epoch == self.epoch
                    && self.slots@[j].gob_ptr != 0 && self.slots@[j].epoch == self.epoch
                implies self.slots@[i].gob_ptr != self.slots@[j].gob_ptr
            by {
                if i == target as int {
                    assert(self.slots@[j] == old(self).slots@[j]);
                } else if j == target as int {
                    assert(self.slots@[i] == old(self).slots@[i]);
                } else {
                    assert(self.slots@[i] == old(self).slots@[i]);
                    assert(self.slots@[j] == old(self).slots@[j]);
                }
            }
            assert forall|i: int| #![trigger self.slots@[i]]
                0 <= i < WIND_CACHE_SIZE as int
                    && self.slots@[i].gob_ptr != 0 && self.slots@[i].epoch == self.epoch
                implies exists|st: usize| st < WIND_MAX_PROBES
                    && i == spec_wind_probe_index(spec_wind_hash_index(self.slots@[i].gob_ptr), st) as int
            by {
                if i == target as int {
                    let d = choose|d: usize| d < WIND_MAX_PROBES && target == spec_wind_probe_index(base, d);
                    assert(d < WIND_MAX_PROBES
                        && i == spec_wind_probe_index(spec_wind_hash_index(self.slots@[i].gob_ptr), d) as int);
                } else {
                    assert(self.slots@[i] == old(self).slots@[i]);
                }
            }
        }
        WindUpdate::Changed
    }
}

// ===========================================================================
// Float Geometry Leaves & Canonicalization (No-Std, Zero Sqrt/Acos/Slope-Div)
// ===========================================================================

/// Canonicalize `(enabled, intensity)` for wind state deduplication.
///
/// Non-finite intensities normalize to `0.0`, disabled wind always normalizes to `(0, +0.0)`,
/// and `-0.0` canonicalizes to `+0.0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn canonicalize_wind_intensity(enabled: bool, intensity: f32) -> (u8, u32) {
    if !enabled {
        return (0, 0.0f32.to_bits());
    }
    let clean = if !intensity.is_finite() || intensity == 0.0 {
        0.0f32
    } else {
        intensity
    };
    (1, clean.to_bits())
}

/// Exact squared 2D Euclidean distance from point `(px, py)` to closed segment `[(x1, y1), (x2, y2)]`.
///
/// Computed in `f64` with zero slope division, zero vertical special cases, and zero `sqrt`.
/// Returns `None` if any coordinate is non-finite.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn segment_point_dist_sq_2d(
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    px: f32,
    py: f32,
) -> Option<f64> {
    if !x1.is_finite()
        || !y1.is_finite()
        || !x2.is_finite()
        || !y2.is_finite()
        || !px.is_finite()
        || !py.is_finite()
    {
        return None;
    }
    let ax = x1 as f64;
    let ay = y1 as f64;
    let bx = x2 as f64;
    let by = y2 as f64;
    let qx = px as f64;
    let qy = py as f64;

    let abx = bx - ax;
    let aby = by - ay;
    let apx = qx - ax;
    let apy = qy - ay;
    let ab_len_sq = abx * abx + aby * aby;
    if ab_len_sq == 0.0 {
        return Some(apx * apx + apy * apy);
    }
    let t_raw = (apx * abx + apy * aby) / ab_len_sq;
    let t = if t_raw < 0.0 {
        0.0
    } else if t_raw > 1.0 {
        1.0
    } else {
        t_raw
    };
    let cx = ax + t * abx;
    let cy = ay + t * aby;
    let dx = qx - cx;
    let dy = qy - cy;
    Some(dx * dx + dy * dy)
}

/// Exact 2D segment-circle intersection check matching `CClientAIMaster::NoCreaturesOnLine`.
///
/// - Zero-length segments (`x1 == x2 && y1 == y2`) return `false` (clear).
/// - Non-finite inputs or negative `combined_radius` return `false`.
/// - Exact vertical segments (`x1 == x2`) test both endpoints and interior horizontal distance.
/// - Non-vertical segments test perpendicular distance while the projection lies in `[0, 1]` and
///   the destination endpoint `(x2, y2)` cap (`<= combined_radius`), omitting the backward start
///   hemisphere (`t < 0` outside the destination cap) so overlapping creatures can walk apart.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn segment_hits_circle_2d(
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    cx: f32,
    cy: f32,
    combined_radius: f32,
) -> bool {
    if !x1.is_finite()
        || !y1.is_finite()
        || !x2.is_finite()
        || !y2.is_finite()
        || !cx.is_finite()
        || !cy.is_finite()
        || !combined_radius.is_finite()
        || combined_radius < 0.0
    {
        return false;
    }
    if x1 == x2 && y1 == y2 {
        return false;
    }

    let r = combined_radius as f64;
    let r_sq = r * r;
    let qx = cx as f64;
    let qy = cy as f64;

    if x1 == x2 {
        let min_y = if y1 <= y2 { y1 } else { y2 } as f64;
        let max_y = if y1 >= y2 { y1 } else { y2 } as f64;
        let dx = qx - (x1 as f64);
        if qy <= min_y {
            let dy = qy - min_y;
            return dx * dx + dy * dy <= r_sq;
        }
        if qy >= max_y {
            let dy = qy - max_y;
            return dx * dx + dy * dy <= r_sq;
        }
        return dx * dx <= r_sq;
    }

    let ax = x1 as f64;
    let ay = y1 as f64;
    let bx = x2 as f64;
    let by = y2 as f64;
    let abx = bx - ax;
    let aby = by - ay;
    let ab_len_sq = abx * abx + aby * aby;
    let apx = qx - ax;
    let apy = qy - ay;
    let t = (apx * abx + apy * aby) / ab_len_sq;
    if (0.0..=1.0).contains(&t) {
        let px = ax + t * abx;
        let py = ay + t * aby;
        let dx = qx - px;
        let dy = qy - py;
        if dx * dx + dy * dy <= r_sq {
            return true;
        }
    }

    let ex = qx - bx;
    let ey = qy - by;
    ex * ex + ey * ey <= r_sq
}

/// Algebraic 110-degree forward horizontal cone check matching `CNWCCreature::UpdateLookAt`.
///
/// - Returns `false` if any coordinate or orientation component is non-finite.
/// - Skips the cone test when 3D distance is strictly below `0.0001`m (`dist3_sq < 1e-8`).
/// - Avoids `acos`, `sqrt`, and division: because `cos(110 deg) < 0`, `dot >= 0` always passes,
///   and `dot < 0` passes iff `dot^2 <= cos(110 deg)^2 * |orient_xy|^2 * |delta_xy|^2`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn within_look_at_cone(
    sx: f32,
    sy: f32,
    sz: f32,
    ox: f32,
    oy: f32,
    tx: f32,
    ty: f32,
    tz: f32,
) -> bool {
    if !sx.is_finite()
        || !sy.is_finite()
        || !sz.is_finite()
        || !ox.is_finite()
        || !oy.is_finite()
        || !tx.is_finite()
        || !ty.is_finite()
        || !tz.is_finite()
    {
        return false;
    }
    let dx = (tx as f64) - (sx as f64);
    let dy = (ty as f64) - (sy as f64);
    let dz = (tz as f64) - (sz as f64);
    let dist3_sq = dx * dx + dy * dy + dz * dz;
    if dist3_sq < LOOK_AT_NEAR_SKIP_DIST_SQ {
        return true;
    }
    let d2_sq = dx * dx + dy * dy;
    let oxf = ox as f64;
    let oyf = oy as f64;
    let o2_sq = oxf * oxf + oyf * oyf;
    if d2_sq <= 1.0e-16 || o2_sq <= 1.0e-16 {
        return true;
    }
    let dot = oxf * dx + oyf * dy;
    if dot >= 0.0 {
        true
    } else {
        dot * dot <= COS_110_DEG_SQ * o2_sq * d2_sq
    }
}

/// Convert a world coordinate to a signed cell coordinate before verified clamping.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn world_to_cell_i32(coord: f32, inv_cell_size: f32) -> i32 {
    if !coord.is_finite() || !inv_cell_size.is_finite() || inv_cell_size <= 0.0 {
        return 0;
    }
    let scaled = (coord as f64) * (inv_cell_size as f64);
    if !scaled.is_finite() || scaled < 0.0 {
        return -1;
    }
    let max_d = MAX_GRID_DIM as f64;
    if scaled >= max_d {
        return MAX_GRID_DIM as i32;
    }
    scaled as i32
}

/// Compute clamped `(grid_w, grid_h, inv_cell_size)` for an area of extent `area_w_m x area_h_m`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn grid_dims_for_area(area_w_m: f32, area_h_m: f32) -> (usize, usize, f32) {
    let w_m = if area_w_m.is_finite() && area_w_m > 0.0 {
        area_w_m
    } else {
        DEFAULT_AREA_EXTENT_M
    };
    let h_m = if area_h_m.is_finite() && area_h_m > 0.0 {
        area_h_m
    } else {
        DEFAULT_AREA_EXTENT_M
    };
    let max_extent = if w_m > h_m { w_m } else { h_m };
    let max_default = DEFAULT_CELL_SIZE_M * (MAX_GRID_DIM as f32);
    let cell_size = if max_extent > max_default {
        max_extent / (MAX_GRID_DIM as f32)
    } else {
        DEFAULT_CELL_SIZE_M
    };
    let inv = 1.0f32 / cell_size;
    let raw_w = ceil_positive_i32((w_m as f64) / (cell_size as f64));
    let raw_h = ceil_positive_i32((h_m as f64) / (cell_size as f64));
    (clamp_grid_dim(raw_w), clamp_grid_dim(raw_h), inv)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn ceil_positive_i32(x: f64) -> i32 {
    if !x.is_finite() || x <= 1.0 {
        return 1;
    }
    let max_d = MAX_GRID_DIM as f64;
    if x >= max_d {
        return MAX_GRID_DIM as i32;
    }
    let t = x as i32;
    if (t as f64) < x {
        t + 1
    } else {
        t
    }
}

// ===========================================================================
// Per-Frame Area Spatial Cache (Creatures, Talkers, Players)
// ===========================================================================

/// Cached creature record for spatial line-of-movement checks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreatureEntry {
    pub oid: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub radius: f32,
    pub is_player: bool,
    pub area_ptr: usize,
}

/// Cached talking object record for O(|talkers|) look-at slot 2 queries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TalkerEntry {
    pub oid: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// Cached non-DM player record for O(1)-cell NPC look-at slot 3 queries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerEntry {
    pub oid: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub is_creature: bool,
    pub list_order: u32,
}

/// Per-frame spatial snapshot of creatures, talking objects, and players in the active area.
///
/// Reuses all backing `Vec` buffers across frames so steady-state rebuilds and queries perform
/// zero heap allocations.
pub struct AreaSpatialCache {
    pub creatures_gen: u64,
    pub creatures_area: usize,
    pub creatures_source_len: usize,
    pub creatures_inv_cell: f32,
    pub max_creature_radius: f32,
    pub creatures: Vec<CreatureEntry>,
    pub grid: SpatialGridIndex,

    pub lookat_gen: u64,
    pub lookat_area: usize,
    pub lookat_inv_cell: f32,
    pub talkers: Vec<TalkerEntry>,
    pub players: Vec<PlayerEntry>,
    pub player_grid: SpatialGridIndex,
    pub all_player_oids: Vec<u32>,
}

impl AreaSpatialCache {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        let (gw, gh, inv) = grid_dims_for_area(DEFAULT_AREA_EXTENT_M, DEFAULT_AREA_EXTENT_M);
        Self {
            creatures_gen: 0,
            creatures_area: 0,
            creatures_source_len: 0,
            creatures_inv_cell: inv,
            max_creature_radius: 0.0,
            creatures: Vec::new(),
            grid: new_spatial_grid_index(gw, gh),
            lookat_gen: 0,
            lookat_area: 0,
            lookat_inv_cell: inv,
            talkers: Vec::new(),
            players: Vec::new(),
            player_grid: new_spatial_grid_index(gw, gh),
            all_player_oids: Vec::new(),
        }
    }

    /// Drop cached generation stamps on area transition without freeing backing capacity.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn invalidate(&mut self) {
        self.creatures_gen = 0;
        self.creatures_area = 0;
        self.creatures_source_len = 0;
        self.max_creature_radius = 0.0;
        self.creatures.clear();
        self.grid.reset(self.grid.grid_w, self.grid.grid_h);

        self.lookat_gen = 0;
        self.lookat_area = 0;
        self.talkers.clear();
        self.players.clear();
        self.all_player_oids.clear();
        self.player_grid
            .reset(self.player_grid.grid_w, self.player_grid.grid_h);
    }

    /// Returns `true` when the creature spatial index matches `(frame_gen, area_ptr, source_len)`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn creatures_valid(&self, frame_gen: u64, area_ptr: usize, source_len: usize) -> bool {
        frame_gen != 0
            && self.creatures_gen == frame_gen
            && self.creatures_area == area_ptr
            && self.creatures_source_len == source_len
    }

    /// Returns `true` when the look-at talker/player snapshot matches `(frame_gen, area_ptr)`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn lookat_valid(&self, frame_gen: u64, area_ptr: usize) -> bool {
        frame_gen != 0 && self.lookat_gen == frame_gen && self.lookat_area == area_ptr
    }

    /// Reset creature storage for a new frame snapshot.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn begin_creatures_frame(
        &mut self,
        frame_gen: u64,
        area_ptr: usize,
        source_len: usize,
        area_w_m: f32,
        area_h_m: f32,
    ) {
        let (gw, gh, inv) = grid_dims_for_area(area_w_m, area_h_m);
        self.creatures_gen = frame_gen;
        self.creatures_area = area_ptr;
        self.creatures_source_len = source_len;
        self.creatures_inv_cell = inv;
        self.max_creature_radius = 0.0;
        self.creatures.clear();
        self.grid.reset(gw, gh);
    }

    /// Reset talker and player storage for a new frame snapshot.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn begin_lookat_frame(
        &mut self,
        frame_gen: u64,
        area_ptr: usize,
        area_w_m: f32,
        area_h_m: f32,
    ) {
        let (gw, gh, inv) = grid_dims_for_area(area_w_m, area_h_m);
        self.lookat_gen = frame_gen;
        self.lookat_area = area_ptr;
        self.lookat_inv_cell = inv;
        self.talkers.clear();
        self.players.clear();
        self.all_player_oids.clear();
        self.player_grid.reset(gw, gh);
    }

    /// Insert a creature into the spatial grid. Skips non-finite entries and negative radii.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn push_creature(&mut self, entry: CreatureEntry) -> bool {
        if !entry.x.is_finite()
            || !entry.y.is_finite()
            || !entry.z.is_finite()
            || !entry.radius.is_finite()
            || entry.radius < 0.0
        {
            return false;
        }
        let cx = clamp_cell_coord(
            world_to_cell_i32(entry.x, self.creatures_inv_cell),
            self.grid.grid_w,
        );
        let cy = clamp_cell_coord(
            world_to_cell_i32(entry.y, self.creatures_inv_cell),
            self.grid.grid_h,
        );
        if self.grid.insert(cx, cy).is_none() {
            return false;
        }
        if entry.radius > self.max_creature_radius {
            self.max_creature_radius = entry.radius;
        }
        self.creatures.push(entry);
        true
    }

    /// Record a currently talking object in area scan order. Skips non-finite positions.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn push_talker(&mut self, entry: TalkerEntry) -> bool {
        if !entry.x.is_finite() || !entry.y.is_finite() || !entry.z.is_finite() {
            return false;
        }
        if self.talkers.len() >= MAX_AREA_OBJECTS {
            return false;
        }
        self.talkers.push(entry);
        true
    }

    /// Record a player creature OID (including DMs) for O(1) player membership tests.
    /// Deduplicates already-recorded OIDs so repeated pushes cannot exhaust `MAX_PLAYERS_SCAN`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn push_any_player_oid(&mut self, oid: u32) {
        if oid == OBJECT_INVALID || self.is_any_player_oid(oid) {
            return;
        }
        if self.all_player_oids.len() < MAX_PLAYERS_SCAN {
            self.all_player_oids.push(oid);
        }
    }

    /// Insert a non-DM, look-at-eligible player in the active area into `player_grid`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn push_player(&mut self, entry: PlayerEntry) -> bool {
        if !entry.x.is_finite() || !entry.y.is_finite() || !entry.z.is_finite() {
            return false;
        }
        let cx = clamp_cell_coord(
            world_to_cell_i32(entry.x, self.lookat_inv_cell),
            self.player_grid.grid_w,
        );
        let cy = clamp_cell_coord(
            world_to_cell_i32(entry.y, self.lookat_inv_cell),
            self.player_grid.grid_h,
        );
        if self.player_grid.insert(cx, cy).is_none() {
            return false;
        }
        self.players.push(entry);
        true
    }

    /// Returns `true` iff `oid` belongs to any connected player in `PlayerList`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn is_any_player_oid(&self, oid: u32) -> bool {
        let mut i = 0;
        while i < self.all_player_oids.len() {
            if self.all_player_oids[i] == oid {
                return true;
            }
            i += 1;
        }
        false
    }

    /// Spatial-grid accelerated replacement for `CClientAIMaster::NoCreaturesOnLine`.
    ///
    /// Returns `true` (`1`) when no creature (other than `exclude_oid`) intersects the swept
    /// 2D segment `[(x1, y1), (x2, y2)]`, and `false` (`0`) when blocked. Performs zero allocations.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn no_creatures_on_line(
        &self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        exclude_oid: u32,
        radius: f32,
    ) -> bool {
        if !x1.is_finite()
            || !y1.is_finite()
            || !x2.is_finite()
            || !y2.is_finite()
            || !radius.is_finite()
        {
            return true;
        }
        if x1 == x2 && y1 == y2 {
            return true;
        }
        if self.creatures.is_empty() {
            return true;
        }

        let r_pos = if radius > 0.0 { radius } else { 0.0 };
        let pad = r_pos + self.max_creature_radius;
        let min_x = if x1 < x2 { x1 } else { x2 } - pad;
        let max_x = if x1 > x2 { x1 } else { x2 } + pad;
        let min_y = if y1 < y2 { y1 } else { y2 } - pad;
        let max_y = if y1 > y2 { y1 } else { y2 } + pad;

        let range = if pad.is_finite()
            && min_x.is_finite()
            && max_x.is_finite()
            && min_y.is_finite()
            && max_y.is_finite()
        {
            clamp_cell_range(
                world_to_cell_i32(min_x, self.creatures_inv_cell),
                world_to_cell_i32(max_x, self.creatures_inv_cell),
                world_to_cell_i32(min_y, self.creatures_inv_cell),
                world_to_cell_i32(max_y, self.creatures_inv_cell),
                self.grid.grid_w,
                self.grid.grid_h,
            )
        } else {
            clamp_cell_range(
                0,
                self.grid.grid_w as i32,
                0,
                self.grid.grid_h as i32,
                self.grid.grid_w,
                self.grid.grid_h,
            )
        };

        let mut it = new_cell_range_iter(range);
        while let Some(cell) = it.next_cell() {
            let mut cur = self.grid.cell_head(cell);
            while cur >= 0 {
                let idx = cur as usize;
                if let Some(c) = self.creatures.get(idx) {
                    if c.oid != exclude_oid
                        && segment_hits_circle_2d(x1, y1, x2, y2, c.x, c.y, radius + c.radius)
                    {
                        return false;
                    }
                }
                cur = self.grid.next_entry(idx);
            }
        }
        true
    }

    /// Find the nearest talking object strictly within 8.0m in 3D, matching `UpdateLookAt` slot 2.
    ///
    /// Preserves area-order tie-breaking and self-talker cancellation (`best == self_oid` ->
    /// `OBJECT_INVALID`).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn find_nearest_talker(&self, self_oid: u32, sx: f32, sy: f32, sz: f32) -> u32 {
        if self.talkers.is_empty() || !sx.is_finite() || !sy.is_finite() || !sz.is_finite() {
            return OBJECT_INVALID;
        }
        let mut best_dist_sq = LOOK_AT_TALKER_RANGE_SQ;
        let mut best_oid = OBJECT_INVALID;
        let mut i = 0;
        while i < self.talkers.len() {
            let t = self.talkers[i];
            let dx = (t.x as f64) - (sx as f64);
            let dy = (t.y as f64) - (sy as f64);
            let dz = (t.z as f64) - (sz as f64);
            let d2 = dx * dx + dy * dy + dz * dz;
            if d2 < best_dist_sq {
                best_dist_sq = d2;
                best_oid = t.oid;
            }
            i += 1;
        }
        if best_oid != self_oid {
            best_oid
        } else {
            OBJECT_INVALID
        }
    }

    /// Returns `true` if any eligible non-DM player is within `radius_m` horizontally in the grid.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn has_player_near(&self, sx: f32, sy: f32, radius_m: f32) -> bool {
        if self.players.is_empty()
            || !sx.is_finite()
            || !sy.is_finite()
            || !radius_m.is_finite()
            || radius_m <= 0.0
        {
            return false;
        }
        let min_x = sx - radius_m;
        let max_x = sx + radius_m;
        let min_y = sy - radius_m;
        let max_y = sy + radius_m;
        let range = if min_x.is_finite()
            && max_x.is_finite()
            && min_y.is_finite()
            && max_y.is_finite()
        {
            clamp_cell_range(
                world_to_cell_i32(min_x, self.lookat_inv_cell),
                world_to_cell_i32(max_x, self.lookat_inv_cell),
                world_to_cell_i32(min_y, self.lookat_inv_cell),
                world_to_cell_i32(max_y, self.lookat_inv_cell),
                self.player_grid.grid_w,
                self.player_grid.grid_h,
            )
        } else {
            clamp_cell_range(
                0,
                self.player_grid.grid_w as i32,
                0,
                self.player_grid.grid_h as i32,
                self.player_grid.grid_w,
                self.player_grid.grid_h,
            )
        };
        let r2 = (radius_m as f64) * (radius_m as f64);
        let mut it = new_cell_range_iter(range);
        while let Some(cell) = it.next_cell() {
            let mut cur = self.player_grid.cell_head(cell);
            while cur >= 0 {
                let idx = cur as usize;
                if let Some(p) = self.players.get(idx) {
                    let dx = (p.x as f64) - (sx as f64);
                    let dy = (p.y as f64) - (sy as f64);
                    if dx * dx + dy * dy <= r2 {
                        return true;
                    }
                }
                cur = self.player_grid.next_entry(idx);
            }
        }
        false
    }

    /// Find the nearest perceived non-DM player strictly within 5.0m in 3D, matching `UpdateLookAt`
    /// slot 3. Only invokes `is_perceived(oid, is_creature)` for players inside the 5.0m sphere.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn find_nearest_visible_player<F>(
        &self,
        sx: f32,
        sy: f32,
        sz: f32,
        mut is_perceived: F,
    ) -> u32
    where
        F: FnMut(u32, bool) -> bool,
    {
        if self.players.is_empty() || !sx.is_finite() || !sy.is_finite() || !sz.is_finite() {
            return OBJECT_INVALID;
        }
        let min_x = sx - LOOK_AT_PLAYER_RANGE;
        let max_x = sx + LOOK_AT_PLAYER_RANGE;
        let min_y = sy - LOOK_AT_PLAYER_RANGE;
        let max_y = sy + LOOK_AT_PLAYER_RANGE;
        let range = if min_x.is_finite()
            && max_x.is_finite()
            && min_y.is_finite()
            && max_y.is_finite()
        {
            clamp_cell_range(
                world_to_cell_i32(min_x, self.lookat_inv_cell),
                world_to_cell_i32(max_x, self.lookat_inv_cell),
                world_to_cell_i32(min_y, self.lookat_inv_cell),
                world_to_cell_i32(max_y, self.lookat_inv_cell),
                self.player_grid.grid_w,
                self.player_grid.grid_h,
            )
        } else {
            clamp_cell_range(
                0,
                self.player_grid.grid_w as i32,
                0,
                self.player_grid.grid_h as i32,
                self.player_grid.grid_w,
                self.player_grid.grid_h,
            )
        };

        let mut best_dist_sq = LOOK_AT_PLAYER_RANGE_SQ;
        let mut best_order = u32::MAX;
        let mut best_oid = OBJECT_INVALID;

        let mut it = new_cell_range_iter(range);
        while let Some(cell) = it.next_cell() {
            let mut cur = self.player_grid.cell_head(cell);
            while cur >= 0 {
                let idx = cur as usize;
                if let Some(p) = self.players.get(idx) {
                    let dx = (p.x as f64) - (sx as f64);
                    let dy = (p.y as f64) - (sy as f64);
                    let dz = (p.z as f64) - (sz as f64);
                    let d2 = dx * dx + dy * dy + dz * dz;
                    if d2 < best_dist_sq
                        || (d2 == best_dist_sq && d2 < LOOK_AT_PLAYER_RANGE_SQ && p.list_order < best_order)
                    {
                        if is_perceived(p.oid, p.is_creature) {
                            best_dist_sq = d2;
                            best_order = p.list_order;
                            best_oid = p.oid;
                        }
                    }
                }
                cur = self.player_grid.next_entry(idx);
            }
        }
        best_oid
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Default for AreaSpatialCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Default for WindStateCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Default for NpcLookAtStateTable {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_circle_vertical_horizontal_diagonal_and_near_vertical() {
        // Vertical segment (x = 5, y in [0, 10])
        assert!(segment_hits_circle_2d(5.0, 0.0, 5.0, 10.0, 5.5, 5.0, 0.5)); // exact tangent
        assert!(!segment_hits_circle_2d(5.0, 0.0, 5.0, 10.0, 5.51, 5.0, 0.5)); // outside
        assert!(segment_hits_circle_2d(5.0, 0.0, 5.0, 10.0, 5.0, 10.5, 0.5)); // top endpoint tangent
        assert!(segment_hits_circle_2d(5.0, 0.0, 5.0, 10.0, 5.0, -0.5, 0.5)); // bottom endpoint tangent
        assert!(!segment_hits_circle_2d(5.0, 0.0, 5.0, 10.0, 5.0, 10.51, 0.5));

        // Near-vertical segment with tiny dx = 1e-7 where slope (dy/dx) = 1e8 would overflow f32^2
        assert!(segment_hits_circle_2d(5.0, 0.0, 5.0 + 1e-7, 10.0, 5.4, 5.0, 0.5));
        assert!(!segment_hits_circle_2d(5.0, 0.0, 5.0 + 1e-7, 10.0, 5.6, 5.0, 0.5));

        // Horizontal segment (x in [0, 10], y = 3)
        assert!(segment_hits_circle_2d(0.0, 3.0, 10.0, 3.0, 4.0, 3.25, 0.25));
        assert!(!segment_hits_circle_2d(0.0, 3.0, 10.0, 3.0, 4.0, 3.26, 0.25));

        // 3-4-5 diagonal from (0, 0) to (6, 8); point (0, 5) has perp distance 3.0 to line
        // Hand oracle: ab = (6, 8), |ab| = 10; ap = (0, 5), dot = 40 -> t = 0.4, closest = (2.4, 3.2)
        // delta = (-2.4, 1.8), dist = sqrt(5.76 + 3.24) = 3.0 exact!
        let d2 = segment_point_dist_sq_2d(0.0, 0.0, 6.0, 8.0, 0.0, 5.0).unwrap();
        assert!((d2 - 9.0).abs() < 1e-12);
        assert!(segment_hits_circle_2d(0.0, 0.0, 6.0, 8.0, 0.0, 5.0, 3.0));
        assert!(!segment_hits_circle_2d(0.0, 0.0, 6.0, 8.0, 0.0, 5.0, 2.999));

        // Point past segment endpoint (6, 8): at (9, 12), dist to (6, 8) is 5.0 exact
        let d2_end = segment_point_dist_sq_2d(0.0, 0.0, 6.0, 8.0, 9.0, 12.0).unwrap();
        assert!((d2_end - 25.0).abs() < 1e-12);
        assert!(segment_hits_circle_2d(0.0, 0.0, 6.0, 8.0, 9.0, 12.0, 5.0));
        assert!(!segment_hits_circle_2d(0.0, 0.0, 6.0, 8.0, 9.0, 12.0, 4.999));
    }

    #[test]
    fn segment_circle_zero_length_negative_and_non_finite() {
        // Zero-length segment always reports clear (matches engine early exit)
        assert!(!segment_hits_circle_2d(3.0, 4.0, 3.0, 4.0, 3.0, 4.0, 10.0));
        // Negative combined radius never hits
        assert!(!segment_hits_circle_2d(0.0, 0.0, 10.0, 0.0, 5.0, 0.0, -0.1));
        // Zero combined radius hits only exactly on segment
        assert!(segment_hits_circle_2d(0.0, 0.0, 10.0, 0.0, 5.0, 0.0, 0.0));
        assert!(!segment_hits_circle_2d(0.0, 0.0, 10.0, 0.0, 5.0, 0.001, 0.0));
        // NaN and Inf inputs safely return false
        assert!(!segment_hits_circle_2d(f32::NAN, 0.0, 10.0, 0.0, 5.0, 0.0, 1.0));
        assert!(!segment_hits_circle_2d(0.0, 0.0, f32::INFINITY, 0.0, 5.0, 0.0, 1.0));
        assert!(!segment_hits_circle_2d(0.0, 0.0, 10.0, 0.0, f32::NAN, 0.0, 1.0));
        assert!(!segment_hits_circle_2d(0.0, 0.0, 10.0, 0.0, 5.0, 0.0, f32::NAN));
        assert!(!segment_hits_circle_2d(0.0, 0.0, 10.0, 0.0, 5.0, 0.0, f32::INFINITY));
    }

    #[test]
    fn look_at_cone_110_deg_boundary_and_edge_cases() {
        // Facing +X (1, 0) from origin
        assert!(within_look_at_cone(0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0)); // 0 deg
        assert!(within_look_at_cone(0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0)); // 90 deg

        // 109.9 deg -> inside cone
        let a_in = 109.9_f64.to_radians();
        assert!(within_look_at_cone(
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            a_in.cos() as f32,
            a_in.sin() as f32,
            0.0
        ));
        // 110.1 deg -> outside cone
        let a_out = 110.1_f64.to_radians();
        assert!(!within_look_at_cone(
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            a_out.cos() as f32,
            a_out.sin() as f32,
            0.0
        ));
        // 180 deg (directly behind) -> outside cone
        assert!(!within_look_at_cone(0.0, 0.0, 0.0, 1.0, 0.0, -5.0, 0.0, 0.0));

        // Unnormalized orientation vector (length > 1) must NOT produce acos domain NaN
        assert!(within_look_at_cone(0.0, 0.0, 0.0, 2.5, 0.0, 3.0, 0.0, 0.0));
        assert!(!within_look_at_cone(0.0, 0.0, 0.0, 2.5, 0.0, -3.0, 0.0, 0.0));

        // Near-zero 3D distance (< 0.0001m) skips cone even if behind
        assert!(within_look_at_cone(0.0, 0.0, 0.0, 1.0, 0.0, -1e-5, 0.0, 0.0));

        // Non-finite inputs are rejected cleanly (never skip cone)
        assert!(!within_look_at_cone(f32::NAN, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0));
        assert!(!within_look_at_cone(0.0, 0.0, 0.0, f32::NAN, 0.0, 1.0, 0.0, 0.0));
        assert!(!within_look_at_cone(0.0, 0.0, 0.0, 1.0, 0.0, 1.0, f32::INFINITY, 0.0));
    }

    #[test]
    fn spatial_cache_no_creatures_on_line_matches_bruteforce_oracle() {
        let mut cache = AreaSpatialCache::new();
        cache.begin_creatures_frame(1, 0x1000, 6, 160.0, 160.0);
        let entries = [
            CreatureEntry { oid: 10, x: 5.0, y: 5.0, z: 0.0, radius: 0.4, is_player: true, area_ptr: 0x1000 },
            CreatureEntry { oid: 11, x: 20.0, y: 20.0, z: 0.0, radius: 0.6, is_player: false, area_ptr: 0x1000 },
            CreatureEntry { oid: 12, x: -3.0, y: 12.0, z: 0.0, radius: 0.5, is_player: false, area_ptr: 0x1000 }, // negative coord
            CreatureEntry { oid: 13, x: 180.0, y: 180.0, z: 0.0, radius: 1.2, is_player: false, area_ptr: 0x1000 }, // past area edge
            CreatureEntry { oid: 14, x: 50.0, y: 50.0, z: 0.0, radius: 4.5, is_player: false, area_ptr: 0x1000 }, // huge dragon
            CreatureEntry { oid: 15, x: f32::NAN, y: 10.0, z: 0.0, radius: 0.5, is_player: false, area_ptr: 0x1000 }, // invalid
        ];
        for e in entries {
            cache.push_creature(e);
        }
        assert_eq!(cache.creatures.len(), 5);

        let queries = [
            // Segment hitting creature 11
            (15.0, 20.0, 25.0, 20.0, 10, 0.4, false),
            // Same segment excluding creature 11 -> clear
            (15.0, 20.0, 25.0, 20.0, 11, 0.4, true),
            // Segment grazing huge dragon (14) across cell boundary (50, 50) r=4.5 + 0.5 = 5.0
            (40.0, 54.9, 60.0, 54.9, 10, 0.5, false),
            (40.0, 55.1, 60.0, 55.1, 10, 0.5, true),
            // Negative coordinate creature 12
            (-5.0, 10.0, -1.0, 14.0, 10, 0.4, false),
            // Out-of-bounds area-edge creature 13
            (175.0, 180.0, 185.0, 180.0, 10, 0.4, false),
            // Zero-length segment
            (20.0, 20.0, 20.0, 20.0, 10, 1.0, true),
            // NaN query
            (f32::NAN, 0.0, 20.0, 20.0, 10, 1.0, true),
        ];

        for (x1, y1, x2, y2, excl, rad, expect) in queries {
            let got = cache.no_creatures_on_line(x1, y1, x2, y2, excl, rad);
            assert_eq!(got, expect, "query ({x1},{y1})->({x2},{y2}) excl={excl} r={rad}");
        }

        // Randomized brute-force O(N) differential oracle across non-pow2 dimensions (700 x 530),
        // negative/out-of-area coords, large max_creature_radius dragons, and equal-distance tie-breaking.
        let mut rng: u64 = 0xBEEF_FACE_1234_9876;
        let mut next_u64 = || {
            rng = rng
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            rng
        };
        let mut rand_f32 = |lo: f32, hi: f32| -> f32 {
            let u = ((next_u64() >> 40) as f32) / ((1u32 << 24) as f32);
            lo + u * (hi - lo)
        };

        let mut dif = AreaSpatialCache::new();
        dif.begin_creatures_frame(2, 0x2000, 120, 700.0, 530.0);
        dif.begin_lookat_frame(2, 0x2000, 700.0, 530.0);

        let n_creatures = if cfg!(miri) { 35usize } else { 120usize };
        let mut oracle_creatures = Vec::with_capacity(n_creatures);
        for i in 0..n_creatures {
            let (x, y) = match i % 7 {
                0 => (rand_f32(-40.0, 0.0), rand_f32(-30.0, 560.0)),      // negative X
                1 => (rand_f32(700.0, 780.0), rand_f32(-20.0, 580.0)),    // past right edge
                2 => (rand_f32(-20.0, 740.0), rand_f32(530.0, 600.0)),    // past top edge
                _ => (rand_f32(0.0, 700.0), rand_f32(0.0, 530.0)),        // interior
            };
            let radius = if i % 15 == 0 {
                rand_f32(4.0, 7.5) // giant dragon pushing max_creature_radius well across cells
            } else {
                rand_f32(0.25, 1.4)
            };
            let entry = CreatureEntry {
                oid: 1000 + i as u32,
                x,
                y,
                z: rand_f32(-2.0, 5.0),
                radius,
                is_player: false,
                area_ptr: 0x2000,
            };
            assert!(dif.push_creature(entry));
            oracle_creatures.push(entry);
        }

        let n_queries = if cfg!(miri) { 60usize } else { 300usize };
        for q in 0..n_queries {
            let x1 = rand_f32(-50.0, 790.0);
            let y1 = rand_f32(-40.0, 610.0);
            let x2 = if q % 10 == 0 { x1 } else { x1 + rand_f32(-45.0, 45.0) }; // include exact vertical
            let y2 = y1 + rand_f32(-45.0, 45.0);
            let excl = if q % 4 == 0 {
                oracle_creatures[q % oracle_creatures.len()].oid
            } else {
                OBJECT_INVALID
            };
            let rad = rand_f32(0.1, 2.0);
            let brute_clear = !oracle_creatures.iter().any(|c| {
                c.oid != excl && segment_hits_circle_2d(x1, y1, x2, y2, c.x, c.y, rad + c.radius)
            });
            let got = dif.no_creatures_on_line(x1, y1, x2, y2, excl, rad);
            assert_eq!(got, brute_clear, "noline oracle mismatch at q={q}");
        }

        // Players for `has_player_near` and `find_nearest_visible_player` (with exact equal-distance ties).
        let mut oracle_players = Vec::new();
        // Deliberately push higher `list_order` BEFORE lower `list_order` at exact equal distance from (100, 100, 0).
        let tie_players = [
            PlayerEntry { oid: 5003, x: 103.0, y: 100.0, z: 0.0, is_creature: true, list_order: 30 },
            PlayerEntry { oid: 5001, x: 97.0, y: 100.0, z: 0.0, is_creature: true, list_order: 10 },
            PlayerEntry { oid: 5002, x: 100.0, y: 103.0, z: 0.0, is_creature: true, list_order: 20 },
            PlayerEntry { oid: 5000, x: 100.0, y: 97.0, z: 0.0, is_creature: true, list_order: 5 },
        ];
        for p in tie_players {
            assert!(dif.push_player(p));
            oracle_players.push(p);
        }
        let extra_players = if cfg!(miri) { 20usize } else { 60usize };
        for i in 0..extra_players {
            let p = PlayerEntry {
                oid: 6000 + i as u32,
                x: rand_f32(-30.0, 740.0),
                y: rand_f32(-30.0, 560.0),
                z: rand_f32(-1.0, 2.0),
                is_creature: (i % 3) != 0,
                list_order: (100 + extra_players - i) as u32,
            };
            assert!(dif.push_player(p));
            oracle_players.push(p);
        }

        // Exact equal-distance tie-break: oid 5000 has lowest list_order (5) -> must win!
        assert_eq!(dif.find_nearest_visible_player(100.0, 100.0, 0.0, |_, _| true), 5000);
        // Hide 5000 -> next lowest list_order (10, oid 5001) must win!
        assert_eq!(
            dif.find_nearest_visible_player(100.0, 100.0, 0.0, |oid, _| oid != 5000),
            5001
        );

        for q in 0..n_queries {
            let sx = if q % 5 == 0 {
                oracle_players[q % oracle_players.len()].x + rand_f32(-6.0, 6.0)
            } else {
                rand_f32(-40.0, 760.0)
            };
            let sy = if q % 5 == 0 {
                oracle_players[q % oracle_players.len()].y + rand_f32(-6.0, 6.0)
            } else {
                rand_f32(-40.0, 580.0)
            };
            let sz = rand_f32(-1.0, 2.0);
            let near_r = rand_f32(1.0, 14.0);
            let r2 = (near_r as f64) * (near_r as f64);

            let brute_near = oracle_players.iter().any(|p| {
                let dx = (p.x as f64) - (sx as f64);
                let dy = (p.y as f64) - (sy as f64);
                dx * dx + dy * dy <= r2
            });
            assert_eq!(dif.has_player_near(sx, sy, near_r), brute_near, "has_player_near mismatch at q={q}");

            let mask_bit = (q as u32) & 1;
            let perc = |oid: u32, is_cre: bool| -> bool { !is_cre || ((oid & 1) == mask_bit) };
            let mut best_d2 = LOOK_AT_PLAYER_RANGE_SQ;
            let mut best_ord = u32::MAX;
            let mut brute_oid = OBJECT_INVALID;
            for p in &oracle_players {
                let dx = (p.x as f64) - (sx as f64);
                let dy = (p.y as f64) - (sy as f64);
                let dz = (p.z as f64) - (sz as f64);
                let d2 = dx * dx + dy * dy + dz * dz;
                if (d2 < best_d2 || (d2 == best_d2 && d2 < LOOK_AT_PLAYER_RANGE_SQ && p.list_order < best_ord))
                    && perc(p.oid, p.is_creature)
                {
                    best_d2 = d2;
                    best_ord = p.list_order;
                    brute_oid = p.oid;
                }
            }
            let got_oid = dif.find_nearest_visible_player(sx, sy, sz, perc);
            assert_eq!(got_oid, brute_oid, "nearest_visible_player mismatch at q={q}");
        }
    }

    #[test]
    fn talker_self_cancellation_and_player_visibility_queries() {
        let mut cache = AreaSpatialCache::new();
        cache.begin_lookat_frame(1, 0x2000, 80.0, 80.0);
        cache.push_talker(TalkerEntry { oid: 100, x: 10.0, y: 10.0, z: 0.0 });
        cache.push_talker(TalkerEntry { oid: 101, x: 15.0, y: 10.0, z: 0.0 });

        // NPC at (12, 10) sees nearer talker 100 (dist 2 < 3 < 8)
        assert_eq!(cache.find_nearest_talker(200, 12.0, 10.0, 0.0), 100);
        // Self is talking (oid 100 at 10, 10): dist 0 beats 101, then self-cancellation returns INVALID
        assert_eq!(cache.find_nearest_talker(100, 10.0, 10.0, 0.0), OBJECT_INVALID);
        // Out of 8.0m range -> INVALID
        assert_eq!(cache.find_nearest_talker(200, 30.0, 30.0, 0.0), OBJECT_INVALID);

        cache.push_player(PlayerEntry { oid: 300, x: 11.0, y: 10.0, z: 0.0, is_creature: true, list_order: 0 });
        cache.push_player(PlayerEntry { oid: 301, x: 13.0, y: 10.0, z: 0.0, is_creature: true, list_order: 1 });

        // Nearest player 300 is unseen+unheard -> falls through to perceived player 301
        let nodes = [
            PerceptionNode { oid: 300, marks: 0 },
            PerceptionNode { oid: 301, marks: VIS_MARK_SEEN },
        ];
        let picked = cache.find_nearest_visible_player(10.0, 10.0, 0.0, |oid, is_cre| {
            !is_cre || is_target_perceived(&nodes, oid)
        });
        assert_eq!(picked, 301);
        assert!(cache.has_player_near(10.0, 10.0, 5.5));
        assert!(!cache.has_player_near(40.0, 40.0, 5.5));
    }

    #[test]
    fn look_at_slot_selection_and_perception_rules() {
        assert!(!is_target_perceived(&[], 1));
        assert!(!is_target_perceived(&[PerceptionNode { oid: 1, marks: 0 }], 1));
        assert!(is_target_perceived(&[PerceptionNode { oid: 1, marks: VIS_MARK_SEEN }], 1));
        assert!(is_target_perceived(&[PerceptionNode { oid: 1, marks: VIS_MARK_HEARD }], 1));
        assert!(is_target_perceived(&[PerceptionNode { oid: 2, marks: 0 }], 1));

        // Slot 0 equals self -> cleared; slot 1 outside cone -> skipped; slot 2 matches!
        let choice = select_look_at_slot(
            [50, 60, 70, 80],
            50,
            [true, false, true, true],
        );
        assert_eq!(choice.slots[0], OBJECT_INVALID);
        assert_eq!(choice.chosen_slot, 2);
        assert_eq!(choice.chosen_oid, 70);

        // No match -> clears self slot and returns NONE
        let none = select_look_at_slot(
            [OBJECT_INVALID, 50, 70, 80],
            50,
            [true, true, false, false],
        );
        assert_eq!(none.slots[1], OBJECT_INVALID);
        assert_eq!(none.chosen_slot, LOOK_AT_SLOT_NONE);
        assert_eq!(none.chosen_oid, OBJECT_INVALID);
    }

    #[test]
    fn cadence_visits_every_oid_within_stride_frames() {
        for stride in [1u32, 2, 3, 5, 8, 12, 16, 64] {
            for oid in [0u32, 1, 7, 13, 42, 0x0012_3456, 0x7eff_ffff] {
                for base in [0u32, 5, 17, 1000] {
                    let mut hits = 0u32;
                    for k in 0..stride {
                        if should_eval_npc_look_at(oid, base + k, stride, false) {
                            hits += 1;
                        }
                    }
                    assert_eq!(hits, 1, "stride={stride} oid={oid} base={base}");
                }
            }
        }
        // State change or stride 0 always evaluates immediately
        assert!(should_eval_npc_look_at(1, 5, 8, true));
        assert!(should_eval_npc_look_at(1, 5, 0, false));
    }

    #[test]
    fn wind_cache_dedup_epoch_bump_wraparound_and_eviction() {
        let mut cache = WindStateCache::new();
        let (e1, b1) = canonicalize_wind_intensity(true, 1.5);
        assert_eq!(cache.check_and_update(0x1000, e1, b1), WindUpdate::Changed);
        assert_eq!(cache.check_and_update(0x1000, e1, b1), WindUpdate::Unchanged);
        assert_eq!(cache.hits, 1);

        // Canonicalization: -0.0 and +0.0 deduplicate, NaN normalizes to 0.0
        let (ez, bz_pos) = canonicalize_wind_intensity(true, 0.0);
        let (ez2, bz_neg) = canonicalize_wind_intensity(true, -0.0);
        let (ez3, bz_nan) = canonicalize_wind_intensity(true, f32::NAN);
        assert_eq!((ez, bz_pos), (ez2, bz_neg));
        assert_eq!((ez, bz_pos), (ez3, bz_nan));

        // Value change invalidates
        let (e2, b2) = canonicalize_wind_intensity(true, 2.0);
        assert_eq!(cache.check_and_update(0x1000, e2, b2), WindUpdate::Changed);
        assert_eq!(cache.check_and_update(0x1000, e2, b2), WindUpdate::Unchanged);

        // Epoch bump invalidates in O(1)
        cache.bump_epoch();
        assert_eq!(cache.check_and_update(0x1000, e2, b2), WindUpdate::Changed);
        assert_eq!(cache.check_and_update(0x1000, e2, b2), WindUpdate::Unchanged);

        // Epoch u32::MAX wraparound safely clears and never false-hits
        cache.sync_epoch(u32::MAX);
        assert_eq!(cache.check_and_update(0x2000, e1, b1), WindUpdate::Changed);
        cache.bump_epoch();
        assert_eq!(cache.epoch, 1);
        assert_eq!(cache.check_and_update(0x2000, e1, b1), WindUpdate::Changed);

        // Null gob pointer is never cached
        assert_eq!(cache.check_and_update(0, 0, 0), WindUpdate::Changed);
        assert_eq!(cache.check_and_update(0, 0, 0), WindUpdate::Changed);

        // Collision eviction when > WIND_MAX_PROBES distinct keys hash to the same base slot
        let mut evicted_cache = WindStateCache::new();
        let target_base = wind_hash_index(0x10000);
        let mut colliding = Vec::new();
        let mut cand: usize = 0x10000;
        while colliding.len() < WIND_MAX_PROBES + 4 {
            if wind_hash_index(cand) == target_base {
                colliding.push(cand);
            }
            cand += 16;
        }
        for &ptr in &colliding {
            assert_eq!(evicted_cache.check_and_update(ptr, 1, 0x3f80_0000), WindUpdate::Changed);
        }
        assert!(evicted_cache.evictions >= 4);
    }

    #[test]
    fn grid_collect_range_returns_all_entries_in_box() {
        let mut g = SpatialGridIndex::new(8, 8);
        let i0 = g.insert(1, 1).unwrap();
        let i1 = g.insert(1, 1).unwrap();
        let i2 = g.insert(2, 2).unwrap();
        let _i3 = g.insert(7, 7).unwrap();

        let range = clamp_cell_range(1, 2, 1, 2, 8, 8);
        let mut out = Vec::new();
        g.collect_range(range, &mut out);
        out.sort_unstable();
        assert_eq!(out, vec![i0, i1, i2]);
    }
}

#[cfg(test)]
mod edge_case_tests {
    use super::*;

    #[test]
    fn segment_hits_circle_non_vertical_omits_backward_hemisphere_except_dest() {
        // Creature slightly behind start (0,0) while walking right to (10,0): t < 0, dist to dest > r -> clear.
        assert!(!segment_hits_circle_2d(0.0, 0.0, 10.0, 0.0, -0.3, 0.0, 0.8));
        // Walking diagonally away from creature behind start: ab = (3, 4), ap = (-0.3, -0.4), t = -0.1 -> clear.
        assert!(!segment_hits_circle_2d(0.0, 0.0, 3.0, 4.0, -0.3, -0.4, 1.0));
        // Short step where creature behind start still overlaps destination (0.2, 0.0): dist = 0.5 <= 0.8 -> blocked.
        assert!(segment_hits_circle_2d(0.0, 0.0, 0.2, 0.0, -0.3, 0.0, 0.8));
        // Creature directly perpendicular to start (t == 0.0) within radius -> blocked.
        assert!(segment_hits_circle_2d(0.0, 0.0, 10.0, 0.0, 0.0, 0.5, 0.8));
        // Creature past destination within radius -> blocked.
        assert!(segment_hits_circle_2d(0.0, 0.0, 10.0, 0.0, 10.5, 0.0, 0.8));
        // Exact vertical segment checks BOTH start and destination endpoints.
        assert!(segment_hits_circle_2d(5.0, 0.0, 5.0, 10.0, 5.0, -0.4, 0.5));
        assert!(segment_hits_circle_2d(5.0, 10.0, 5.0, 0.0, 5.0, 10.4, 0.5));
        assert!(!segment_hits_circle_2d(5.0, 0.0, 5.0, 10.0, 5.0, -0.51, 0.5));
        // Negative zero coordinates match positive zero.
        assert!(segment_hits_circle_2d(-0.0, -0.0, 10.0, -0.0, 5.0, -0.0, 0.1));
        assert!(!segment_hits_circle_2d(-0.0, 0.0, 0.0, -0.0, 0.0, 0.0, 1.0));
    }

    #[test]
    fn has_player_near_and_visible_player_handle_extreme_finite_overflow() {
        let mut cache = AreaSpatialCache::new();
        cache.begin_lookat_frame(1, 0x3000, 160.0, 160.0);
        // Place players near f32::MAX and f32::MIN where coord +/- range overflows to +/-inf.
        cache.push_player(PlayerEntry {
            oid: 901,
            x: f32::MAX,
            y: 10.0,
            z: 0.0,
            is_creature: false,
            list_order: 0,
        });
        cache.push_player(PlayerEntry {
            oid: 902,
            x: f32::MIN,
            y: 10.0,
            z: 0.0,
            is_creature: false,
            list_order: 1,
        });

        assert!(cache.has_player_near(f32::MAX, 10.0, 5.0));
        assert!(cache.has_player_near(f32::MIN, 10.0, 5.0));
        assert_eq!(
            cache.find_nearest_visible_player(f32::MAX, 10.0, 0.0, |_, _| true),
            901
        );
        assert_eq!(
            cache.find_nearest_visible_player(f32::MIN, 10.0, 0.0, |_, _| true),
            902
        );
        // Non-finite / non-positive query radii return false cleanly.
        assert!(!cache.has_player_near(10.0, 10.0, 0.0));
        assert!(!cache.has_player_near(10.0, 10.0, -1.0));
        assert!(!cache.has_player_near(10.0, 10.0, f32::NAN));
        assert!(!cache.has_player_near(10.0, 10.0, f32::INFINITY));
    }

    #[test]
    fn look_at_cone_degenerate_and_boundary_vectors() {
        // Purely vertical separation (d2_sq == 0, dist3_sq >= 1e-8) passes cone.
        assert!(within_look_at_cone(0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 3.0));
        // Zero orientation vector passes cone (cannot reject without a facing direction).
        assert!(within_look_at_cone(0.0, 0.0, 0.0, 0.0, 0.0, -4.0, 0.0, 0.0));
        // Negative zero orientation and position behave identically to +0.0.
        assert!(within_look_at_cone(-0.0, -0.0, -0.0, -0.0, 1.0, 0.0, 2.0, -0.0));
        assert!(!within_look_at_cone(0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -2.0, 0.0));
        // Directly behind just outside near-skip radius (dx = -0.001 -> dist3_sq = 1e-6 >= 1e-8) fails.
        assert!(!within_look_at_cone(0.0, 0.0, 0.0, 1.0, 0.0, -0.001, 0.0, 0.0));
        // Directly behind just inside near-skip radius (dx = -5e-5 -> dist3_sq = 2.5e-9 < 1e-8) passes.
        assert!(within_look_at_cone(0.0, 0.0, 0.0, 1.0, 0.0, -5e-5, 0.0, 0.0));
        // Tight bracket around 110 deg from facing -Y (0, -1).
        let in_rad = 109.95_f64.to_radians();
        let out_rad = 110.05_f64.to_radians();
        assert!(within_look_at_cone(
            0.0,
            0.0,
            0.0,
            0.0,
            -1.0,
            in_rad.sin() as f32,
            -(in_rad.cos() as f32),
            0.0
        ));
        assert!(!within_look_at_cone(
            0.0,
            0.0,
            0.0,
            0.0,
            -1.0,
            out_rad.sin() as f32,
            -(out_rad.cos() as f32),
            0.0
        ));
    }

    #[test]
    fn stationary_animation_and_look_at_allowed_oracle() {
        // Non-stationary (moving) animations per CNWCObject::AnimationStationary:
        // 2..=4, 0x4e..=0x4f (78..=79), 0x54..=0x57 (84..=87).
        let expected_stationary = |a: u16| -> bool {
            !matches!(a, 2..=4 | 0x4e..=0x4f | 0x54..=0x57)
        };
        let expected_allowed = |a: u16| -> bool {
            !expected_stationary(a) || a == 0 || a == 0x24
        };
        for anim in 0u16..=128 {
            assert_eq!(
                is_animation_stationary(anim),
                expected_stationary(anim),
                "anim={anim}"
            );
            assert_eq!(
                is_look_at_allowed(3, anim),
                expected_allowed(anim),
                "anim={anim}"
            );
            assert!(!is_look_at_allowed(0, anim));
            assert!(!is_look_at_allowed(1, anim));
            assert!(!is_look_at_allowed(2, anim));
            assert_eq!(is_look_at_allowed(0xFFFF, anim), expected_allowed(anim));
        }
        assert!(is_animation_stationary(u16::MAX));
        assert!(!is_look_at_allowed(3, u16::MAX));
    }

    #[test]
    fn npc_state_table_collisions_and_epoch_wraparound() {
        let mut tbl = NpcLookAtStateTable::new();
        assert!(tbl.check_and_record(10, 0x1111));
        assert!(!tbl.check_and_record(10, 0x1111));
        assert!(tbl.check_and_record(10, 0x2222));
        // OBJECT_INVALID always reports changed.
        assert!(tbl.check_and_record(OBJECT_INVALID, 0));
        assert!(tbl.check_and_record(OBJECT_INVALID, 0));

        // Two distinct OIDs mapping to the same direct-mapped bucket:
        // flipping bit 10 and bit 0 preserves (oid ^ (oid >> 10)) & 1023.
        let oid_a = 5u32;
        let oid_b = oid_a ^ ((1u32 << 10) | 1u32);
        assert_ne!(oid_a, oid_b);
        assert_eq!(npc_state_index(oid_a), npc_state_index(oid_b));
        assert!(tbl.check_and_record(oid_a, 0xaaaa));
        assert!(!tbl.check_and_record(oid_a, 0xaaaa));
        assert!(tbl.check_and_record(oid_b, 0xbbbb));
        // Re-checking oid_a sees a miss (changed) since oid_b evicted the slot.
        assert!(tbl.check_and_record(oid_a, 0xaaaa));

        // Epoch wraparound from u32::MAX -> 1 clears slots so old signatures never match.
        tbl.sync_epoch(u32::MAX);
        assert!(tbl.check_and_record(oid_a, 0xaaaa));
        assert!(!tbl.check_and_record(oid_a, 0xaaaa));
        tbl.sync_epoch(1);
        assert_eq!(tbl.epoch, 1);
        assert!(tbl.check_and_record(oid_a, 0xaaaa));
    }

    #[test]
    fn spatial_grid_dims_clamping_and_resize_oracle() {
        // Non-finite or non-positive extents fall back to DEFAULT_AREA_EXTENT_M (320m / 8m = 40 cells).
        assert_eq!(grid_dims_for_area(0.0, 0.0), (40, 40, 0.125));
        assert_eq!(grid_dims_for_area(-50.0, f32::NAN), (40, 40, 0.125));
        assert_eq!(grid_dims_for_area(f32::INFINITY, 10.0), (40, 2, 0.125));
        // Huge area scales cell size so dimensions stay clamped at MAX_GRID_DIM (64).
        let (gw, gh, inv) = grid_dims_for_area(1024.0, 512.0);
        assert_eq!((gw, gh), (64, 32));
        assert!((inv - (64.0 / 1024.0)).abs() < 1e-6);

        // Inverted min > max cell range orders cleanly so min <= max.
        let r = clamp_cell_range(10, 2, 9, 1, 16, 16);
        assert_eq!((r.min_x, r.max_x, r.min_y, r.max_y), (2, 10, 1, 9));

        // Reset with resized grid clears previous chains cleanly.
        let mut g = SpatialGridIndex::new(4, 4);
        assert_eq!(g.insert(3, 3), Some(0));
        assert_eq!(g.insert(3, 3), Some(1));
        g.reset(2, 6);
        assert_eq!(g.count, 0);
        assert_eq!((g.grid_w, g.grid_h), (2, 6));
        assert_eq!(g.cell_head(0), CELL_EMPTY);
        assert_eq!(g.insert(1, 5), Some(0));
    }

    #[test]
    fn wind_cache_stale_slot_reuse_and_disabled_canonicalization() {
        // Disabled wind ALWAYS canonicalizes to (0, +0.0) regardless of finite/NaN/Inf intensity.
        assert_eq!(canonicalize_wind_intensity(false, 5.0), (0, 0.0f32.to_bits()));
        assert_eq!(canonicalize_wind_intensity(false, -3.5), (0, 0.0f32.to_bits()));
        assert_eq!(canonicalize_wind_intensity(false, f32::NAN), (0, 0.0f32.to_bits()));
        assert_eq!(canonicalize_wind_intensity(false, f32::INFINITY), (0, 0.0f32.to_bits()));
        assert_eq!(canonicalize_wind_intensity(false, f32::NEG_INFINITY), (0, 0.0f32.to_bits()));
        assert_eq!(canonicalize_wind_intensity(true, f32::INFINITY), (1, 0.0f32.to_bits()));
        assert_eq!(canonicalize_wind_intensity(true, f32::NEG_INFINITY), (1, 0.0f32.to_bits()));

        // Probe-window stale-slot reuse: fill 4 colliding slots in epoch 1, bump epoch to 2,
        // and verify fresh insertions reuse the stale epoch-1 slots with ZERO evictions,
        // while updating an active epoch-2 key past a stale slot updates in place (no duplicate).
        let mut cache = WindStateCache::new();
        let target_base = wind_hash_index(0x20000);
        let mut keys = Vec::new();
        let mut cand = 0x20000usize;
        while keys.len() < 6 {
            if wind_hash_index(cand) == target_base {
                keys.push(cand);
            }
            cand += 16;
        }

        // Fill base+0..base+4 in epoch 1.
        for &k in &keys[..4] {
            assert_eq!(cache.check_and_update(k, 1, 1.0f32.to_bits()), WindUpdate::Changed);
        }
        assert_eq!(cache.evictions, 0);

        // Bump to epoch 2: all 4 old slots become stale and reusable without eviction.
        cache.bump_epoch();
        assert_eq!(cache.check_and_update(keys[4], 1, 2.0f32.to_bits()), WindUpdate::Changed);
        assert_eq!(cache.check_and_update(keys[5], 1, 3.0f32.to_bits()), WindUpdate::Changed);
        assert_eq!(cache.evictions, 0);
        assert_eq!(cache.slots[target_base].gob_ptr, keys[4]);
        assert_eq!(cache.slots[wind_probe_index(target_base, 1)].gob_ptr, keys[5]);

        // Now mark slot 0 stale again (epoch 1), keeping slot 1 live in epoch 2:
        // updating keys[5] MUST hit/update slot 1 in place instead of inserting a duplicate at slot 0!
        cache.slots[target_base].epoch = 1;
        assert_eq!(cache.check_and_update(keys[5], 1, 3.0f32.to_bits()), WindUpdate::Unchanged);
        assert_eq!(cache.check_and_update(keys[5], 1, 4.0f32.to_bits()), WindUpdate::Changed);
        assert_eq!(cache.slots[wind_probe_index(target_base, 1)].intensity_bits, 4.0f32.to_bits());
        assert_eq!(cache.slots[target_base].gob_ptr, keys[4]);
        assert_eq!(cache.check_and_update(keys[5], 1, 4.0f32.to_bits()), WindUpdate::Unchanged);
    }

    #[test]
    fn cadence_wraparound_around_u32_max_and_player_oid_dedup_and_radius_reject() {
        // Power-of-two cadence hits EXACTLY ONCE per window even across u32::MAX -> 0 wraparound.
        for stride in [2u32, 4, 8, 16, 32, 64] {
            for oid in [0u32, 1, 13, 0xDEAD_BEEF, u32::MAX] {
                for start_off in [1u32, 3, stride - 1] {
                    let base = u32::MAX.wrapping_sub(start_off);
                    let mut hits = 0u32;
                    for k in 0..stride {
                        if should_eval_npc_look_at(oid, base.wrapping_add(k), stride, false) {
                            hits += 1;
                        }
                    }
                    assert_eq!(hits, 1, "wraparound cadence mismatch stride={stride} oid={oid} base={base:#x}");
                }
            }
        }

        // push_any_player_oid deduplicates repeated OIDs so pushing one OID > MAX_PLAYERS_SCAN times
        // does not exhaust capacity and subsequent distinct players are still recorded.
        let mut cache = AreaSpatialCache::new();
        cache.begin_lookat_frame(1, 0x4000, 160.0, 160.0);
        cache.push_any_player_oid(OBJECT_INVALID);
        assert!(cache.all_player_oids.is_empty());

        for _ in 0..(MAX_PLAYERS_SCAN + 200) {
            cache.push_any_player_oid(42);
        }
        assert_eq!(cache.all_player_oids.len(), 1);
        for extra in 100u32..110u32 {
            cache.push_any_player_oid(extra);
        }
        assert_eq!(cache.all_player_oids.len(), 11);
        assert!(cache.is_any_player_oid(42));
        for extra in 100u32..110u32 {
            assert!(cache.is_any_player_oid(extra));
        }

        // push_creature rejects negative, NaN, and Inf radii without corrupting max_creature_radius.
        cache.begin_creatures_frame(1, 0x4000, 10, 160.0, 160.0);
        for bad_r in [-10.0f32, -0.0001, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let ok = cache.push_creature(CreatureEntry {
                oid: 700,
                x: 10.0,
                y: 10.0,
                z: 0.0,
                radius: bad_r,
                is_player: false,
                area_ptr: 0x4000,
            });
            assert!(!ok, "radius={bad_r} must be rejected");
        }
        assert!(cache.creatures.is_empty());
        assert_eq!(cache.max_creature_radius, 0.0);

        // Zero (including -0.0) and positive finite radii are accepted normally.
        assert!(cache.push_creature(CreatureEntry {
            oid: 701,
            x: 10.0,
            y: 10.0,
            z: 0.0,
            radius: -0.0,
            is_player: false,
            area_ptr: 0x4000,
        }));
        assert!(cache.push_creature(CreatureEntry {
            oid: 702,
            x: 12.0,
            y: 10.0,
            z: 0.0,
            radius: 1.25,
            is_player: false,
            area_ptr: 0x4000,
        }));
        assert_eq!(cache.creatures.len(), 2);
        assert_eq!(cache.max_creature_radius, 1.25);
    }
}
