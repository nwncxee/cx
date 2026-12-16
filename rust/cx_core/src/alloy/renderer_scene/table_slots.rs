//! Verus-verified ownership table capacity, slot-mask bit composition (`< 1 << 24` exact `f32`),
//! sky-block partitioning, 64-bit packed order-key encoding/sorting/merging, open-addressed
//! handle-table probing & generation monotonicity/invalidation, and bulk texture-retirement scans.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::{
    HANDLE_HASH_MUL, HANDLE_TABLE_CAP, HANDLE_TOMBSTONE, MAT_PARAM_NAME_BYTES, ORDER_CLS_MOD,
    ORDER_FEAT_MOD, ORDER_SLOT_MOD, ORDER_SORT_MOD, ORDER_TEX_MOD, ORDER_WASH_MOD,
    SCENE_ALLOY_CLASS_COUNT, SCENE_MAP_SLOTS, SCENE_MATERIAL_SLOTS, SCENE_MAX_OWNED,
    SCENE_MAX_SKY_DRAWS, SCENE_REC_OWN_CAP_CHUNK, SLOT_AO_BIT, SLOT_ENV_BIT,
    SLOT_F32_EXACT_LIMIT, SLOT_PAL_BIT0, SLOT_PAL_MOD, SLOT_SILHOUETTE_MOD, SceneHandleGenOut,
    SceneHandleProbeOut, SceneOrderMergeOut, SceneRetireScanOut, SceneRouteGate,
    SceneSlotAllocOut, SceneSwapScanOut,
};

#[cfg(verus_keep_ghost)]
use super::types::{
    ORDER_CLS_MUL, ORDER_FEAT_MUL, ORDER_SORT_MUL, ORDER_TEX_MUL, ORDER_WASH_MUL,
    SCENE_MAX_RECORDS, SLOT_AO_INDEX, SLOT_BORDER_BIT, SLOT_F32_EXACT_MASK, SLOT_NO_SHADOW_BIT,
    SLOT_NO_SNOW_BIT, SLOT_NO_WET_BIT, SLOT_SILHOUETTE_MUL,
};

/// Divisor equal to `1 << (32 - HANDLE_HASH_BITS) = 1 << 17 = 131_072`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const HANDLE_SHIFT_DIV: u32 = 131_072;

// ===========================================================================
// 1. Frozen Slot-Mask Bit Layout & IEEE-754 f32 Exactness (< 1 << 24)
// ===========================================================================

/// Mask bit of map slot `s` (`AlloyRenderer.SlotBit`):
/// - `0..=5`: `1 << s` (normal, spec, rough, height, illum, flow)
/// - `6` (`AoSlot`): `AoBit = 128` (`1 << 7`), deliberately skipping frozen `EnvSlot = 64` (`1 << 6`)
/// - any other index: `0` (fixes C# shift wraparound on negative or out-of-range `s`)
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < SLOT_F32_EXACT_LIMIT,
        r != SLOT_ENV_BIT,
        s == SLOT_AO_INDEX ==> r == SLOT_AO_BIT,
        s == 0 ==> r == 1u32,
        s == 1 ==> r == 2u32,
        s == 2 ==> r == 4u32,
        s == 3 ==> r == 8u32,
        s == 4 ==> r == 16u32,
        s == 5 ==> r == 32u32,
        (s < 0 || s > 6) ==> r == 0u32,
))]
pub const fn slot_bit(s: i32) -> u32 {
    match s {
        0 => 1,
        1 => 2,
        2 => 4,
        3 => 8,
        4 => 16,
        5 => 32,
        6 => SLOT_AO_BIT,
        _ => 0,
    }
}

/// Mask bit of palette slot `k` (`AlloyRenderer.PalSlotBit`, `k` in `0..4`).
/// Out-of-range `k` returns `0` instead of wrapping shift width or colliding with silhouette/weather bits.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < SLOT_F32_EXACT_LIMIT,
        r != SLOT_ENV_BIT,
        r != SLOT_AO_BIT,
        r != SLOT_NO_SHADOW_BIT,
        k == 0 ==> r == SLOT_PAL_BIT0,
        k == 1 ==> r == 1024u32,
        k == 2 ==> r == 2048u32,
        k == 3 ==> r == 4096u32,
        (k < 0 || k >= 4) ==> r == 0u32,
        (0 <= k && k < 4) ==> (SLOT_PAL_BIT0 <= r && r < SLOT_SILHOUETTE_MUL),
))]
pub const fn pal_slot_bit(k: i32) -> u32 {
    match k {
        0 => SLOT_PAL_BIT0,
        1 => 1_024,
        2 => 2_048,
        3 => 4_096,
        _ => 0,
    }
}

/// Compose the full 24-bit per-draw slot mask (`DrawRecordBlock.Slots`).
///
/// Bit layout (every field strictly disjoint, total strictly `< 2^24` for exact `f32` storage):
/// - bits 0..5:   `map_bits_0_5` (`0..64`)
/// - bit  6:      `EnvSlot = 64` (frozen)
/// - bit  7:      `AoBit = 128`
/// - bit  8:      `NoShadowBit = 256`
/// - bits 9..12:  `PalBit0..3` (`0..16` * 512)
/// - bits 13..20: `Silhouette` (`0..256` * 8192)
/// - bit  21:     `NoSnowBit`
/// - bit  22:     `NoWetBit`
/// - bit  23:     `BorderBit`
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < SLOT_F32_EXACT_LIMIT,
        r % 64u32 == map_bits_0_5 % 64u32,
        (r / SLOT_ENV_BIT) % 2u32 == (if env { 1u32 } else { 0u32 }),
        (r / SLOT_AO_BIT) % 2u32 == (if ao { 1u32 } else { 0u32 }),
        (r / SLOT_NO_SHADOW_BIT) % 2u32 == (if no_shadow { 1u32 } else { 0u32 }),
        (r / SLOT_PAL_BIT0) % SLOT_PAL_MOD == pal_bits_0_3 % SLOT_PAL_MOD,
        (r / SLOT_SILHOUETTE_MUL) % SLOT_SILHOUETTE_MOD == silhouette % SLOT_SILHOUETTE_MOD,
        (r / SLOT_NO_SNOW_BIT) % 2u32 == (if no_snow { 1u32 } else { 0u32 }),
        (r / SLOT_NO_WET_BIT) % 2u32 == (if no_wet { 1u32 } else { 0u32 }),
        (r / SLOT_BORDER_BIT) % 2u32 == (if border { 1u32 } else { 0u32 }),
))]
pub const fn compose_slot_mask(
    map_bits_0_5: u32,
    env: bool,
    ao: bool,
    no_shadow: bool,
    pal_bits_0_3: u32,
    silhouette: u32,
    no_snow: bool,
    no_wet: bool,
    border: bool,
) -> u32 {
    let m: u32 = map_bits_0_5 % 64;
    let e_b: u32 = if env { 1 } else { 0 };
    let a_b: u32 = if ao { 1 } else { 0 };
    let ns_b: u32 = if no_shadow { 1 } else { 0 };
    let p_b: u32 = pal_bits_0_3 % SLOT_PAL_MOD;
    let sil_b: u32 = silhouette % SLOT_SILHOUETTE_MOD;
    let sn_b: u32 = if no_snow { 1 } else { 0 };
    let wt_b: u32 = if no_wet { 1 } else { 0 };
    let br_b: u32 = if border { 1 } else { 0 };

    let h7: u32 = br_b * 2 + wt_b;
    let h6: u32 = h7 * 2 + sn_b;
    let h5: u32 = h6 * SLOT_SILHOUETTE_MOD + sil_b;
    let h4: u32 = h5 * SLOT_PAL_MOD + p_b;
    let h3: u32 = h4 * 2 + ns_b;
    let h2: u32 = h3 * 2 + a_b;
    let h1: u32 = h2 * 2 + e_b;
    let r: u32 = h1 * 64 + m;
    #[cfg(verus_keep_ghost)]
    proof! {
        use vstd::arithmetic::div_mod::lemma_fundamental_div_mod_converse;
        lemma_fundamental_div_mod_converse(r as int, 64, h1 as int, m as int);
        lemma_fundamental_div_mod_converse(h1 as int, 2, h2 as int, e_b as int);
        lemma_fundamental_div_mod_converse(r as int, SLOT_AO_BIT as int, h2 as int, (e_b * 64 + m) as int);
        lemma_fundamental_div_mod_converse(h2 as int, 2, h3 as int, a_b as int);
        lemma_fundamental_div_mod_converse(r as int, SLOT_NO_SHADOW_BIT as int, h3 as int, (a_b * 128 + e_b * 64 + m) as int);
        lemma_fundamental_div_mod_converse(h3 as int, 2, h4 as int, ns_b as int);
        lemma_fundamental_div_mod_converse(r as int, SLOT_PAL_BIT0 as int, h4 as int, (ns_b * 256 + a_b * 128 + e_b * 64 + m) as int);
        lemma_fundamental_div_mod_converse(h4 as int, SLOT_PAL_MOD as int, h5 as int, p_b as int);
        lemma_fundamental_div_mod_converse(r as int, SLOT_SILHOUETTE_MUL as int, h5 as int, (p_b * 512 + ns_b * 256 + a_b * 128 + e_b * 64 + m) as int);
        lemma_fundamental_div_mod_converse(h5 as int, SLOT_SILHOUETTE_MOD as int, h6 as int, sil_b as int);
        lemma_fundamental_div_mod_converse(r as int, SLOT_NO_SNOW_BIT as int, h6 as int, (sil_b * 8192 + p_b * 512 + ns_b * 256 + a_b * 128 + e_b * 64 + m) as int);
        lemma_fundamental_div_mod_converse(h6 as int, 2, h7 as int, sn_b as int);
        lemma_fundamental_div_mod_converse(r as int, SLOT_NO_WET_BIT as int, h7 as int, (sn_b * 2_097_152 + sil_b * 8192 + p_b * 512 + ns_b * 256 + a_b * 128 + e_b * 64 + m) as int);
        lemma_fundamental_div_mod_converse(h7 as int, 2, br_b as int, wt_b as int);
        lemma_fundamental_div_mod_converse(r as int, SLOT_BORDER_BIT as int, br_b as int, (wt_b * 4_194_304 + sn_b * 2_097_152 + sil_b * 8192 + p_b * 512 + ns_b * 256 + a_b * 128 + e_b * 64 + m) as int);
    }
    r
}

/// Set or clear frozen `EnvSlot` (bit 6 = 64) on a 24-bit slot mask without disturbing any other bit
/// and guaranteeing `< 1 << 24` (`f32`-exact).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < SLOT_F32_EXACT_LIMIT,
        (r / SLOT_ENV_BIT) % 2u32 == (if env { 1u32 } else { 0u32 }),
        r % SLOT_ENV_BIT == (slots % SLOT_F32_EXACT_LIMIT) % SLOT_ENV_BIT,
        r / SLOT_AO_BIT == (slots % SLOT_F32_EXACT_LIMIT) / SLOT_AO_BIT,
))]
pub const fn toggle_env_slot(slots: u32, env: bool) -> u32 {
    let clamped = slots % SLOT_F32_EXACT_LIMIT;
    let has_env = (clamped / SLOT_ENV_BIT) % 2 == 1;
    if env {
        if has_env { clamped } else { clamped + SLOT_ENV_BIT }
    } else if has_env {
        clamped - SLOT_ENV_BIT
    } else {
        clamped
    }
}

/// Clamp any raw slot-mask word to the 24-bit IEEE-754 `f32`-exact domain (`0..16_777_216`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r < SLOT_F32_EXACT_LIMIT as i32,
))]
pub const fn clamp_slot_mask_f32(raw: i32) -> i32 {
    ((raw as u32) % SLOT_F32_EXACT_LIMIT) as i32
}

// ===========================================================================
// 2. Ownership Table Capacity, Allocation & Sky-Block Partitioning
// ===========================================================================

/// Grow persistent per-draw SSBO ownership capacity in `RecOwnCapChunk` (4096) chunks,
/// clamped to `MaxOwned` (`AlloyRenderer.NextRecordOwnCap`).
///
/// Fixes C# signed 32-bit overflow in `ownCount + RecOwnCapChunk - 1` and `currentCap + RecOwnCapChunk`,
/// and sanitizes negative inputs.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r <= SCENE_MAX_OWNED as i32,
        (0 <= current_cap && current_cap <= SCENE_MAX_OWNED as i32 && own_count <= current_cap)
            ==> r == current_cap,
        (0 <= own_count && own_count <= SCENE_MAX_OWNED as i32) ==> r >= own_count,
        (0 <= current_cap && current_cap <= SCENE_MAX_OWNED as i32) ==> r >= current_cap,
        (r as int) + (SCENE_MAX_SKY_DRAWS as int) <= SCENE_MAX_RECORDS as int,
))]
pub const fn next_record_own_cap(own_count: i32, current_cap: i32) -> i32 {
    let max_o: i64 = SCENE_MAX_OWNED as i64;
    let own: i64 = if own_count <= 0 {
        0
    } else if (own_count as i64) > max_o {
        max_o
    } else {
        own_count as i64
    };
    let cur: i64 = if current_cap <= 0 {
        0
    } else if (current_cap as i64) > max_o {
        max_o
    } else {
        current_cap as i64
    };
    if own <= cur {
        return cur as i32;
    }
    let chunk: i64 = SCENE_REC_OWN_CAP_CHUNK as i64;
    let rounded: i64 = ((own + chunk - 1) / chunk) * chunk;
    let min_grow: i64 = cur + chunk;
    let cand: i64 = if rounded > min_grow { rounded } else { min_grow };
    if cand > max_o {
        max_o as i32
    } else {
        cand as i32
    }
}

/// Partitioned sky record index (`_recOwnCap + _skyN`) with bounds and zero-collision proof:
/// world records live in `[0, rec_own_cap)` (`<= MaxOwned`) and sky records live in
/// `[rec_own_cap, rec_own_cap + MaxSkyDraws)` (`< MaxRecords`), so the two ranges are strictly disjoint.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(srec =>
    ensures
        (0 <= rec_own_cap && rec_own_cap <= SCENE_MAX_OWNED as i32
            && 0 <= sky_n && sky_n < SCENE_MAX_SKY_DRAWS as i32) ==> (
            srec == rec_own_cap + sky_n
            && srec >= rec_own_cap
            && srec < SCENE_MAX_RECORDS as i32
        ),
        !(0 <= rec_own_cap && rec_own_cap <= SCENE_MAX_OWNED as i32
            && 0 <= sky_n && sky_n < SCENE_MAX_SKY_DRAWS as i32) ==> srec == -1,
))]
pub const fn sky_record_slot(rec_own_cap: i32, sky_n: i32) -> i32 {
    if rec_own_cap < 0
        || rec_own_cap > SCENE_MAX_OWNED as i32
        || sky_n < 0
        || sky_n >= SCENE_MAX_SKY_DRAWS as i32
    {
        return -1;
    }
    rec_own_cap + sky_n
}

/// Allocate one ownership slot with the mid-walk `free_avail` floor (`AlloyRenderer.AllocSlot`):
/// - Offers only slots at index `< free_avail` (so mid-walk releases are never re-tenanted mid-walk).
/// - Swaps the top of the free stack (`free_count - 1`) into the popped hole (`free_avail - 1`).
/// - Falls back to `own_count++` only while `own_count < MaxOwned` (fixes unchecked C# overflow).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        old(free_slots).len() == SCENE_MAX_OWNED,
        0 <= free_avail && free_avail <= free_count && free_count <= SCENE_MAX_OWNED as i32,
        0 <= own_count && own_count <= SCENE_MAX_OWNED as i32,
        0 <= own_live && own_live <= SCENE_MAX_OWNED as i32,
        forall|k: int| 0 <= k < free_count as int ==>
            (0 <= old(free_slots)@[k] && old(free_slots)@[k] < SCENE_MAX_OWNED as i32),
    ensures
        final(free_slots).len() == SCENE_MAX_OWNED,
        0 <= out.new_free_avail && out.new_free_avail <= out.new_free_count
            && out.new_free_count <= SCENE_MAX_OWNED as i32,
        0 <= out.new_own_count && out.new_own_count <= SCENE_MAX_OWNED as i32,
        out.ok == 1u8 ==> (0 <= out.slot && out.slot < SCENE_MAX_OWNED as i32),
        out.ok == 0u8 ==> out.slot == -1,
        free_avail > 0 ==> (
            out.ok == 1u8
            && out.slot == old(free_slots)@[(free_avail - 1) as int]
            && out.new_free_avail == free_avail - 1
            && out.new_free_count == free_count - 1
            && out.new_own_count == own_count
        ),
        (free_avail == 0 && own_count < SCENE_MAX_OWNED as i32) ==> (
            out.ok == 1u8
            && out.slot == own_count
            && out.new_own_count == own_count + 1
            && out.new_free_avail == 0
            && out.new_free_count == free_count
        ),
        (free_avail == 0 && own_count == SCENE_MAX_OWNED as i32) ==> (
            out.ok == 0u8 && out.slot == -1
        ),
))]
pub fn alloc_slot_step(
    own_count: i32,
    free_count: i32,
    free_avail: i32,
    own_live: i32,
    free_slots: &mut [i32],
) -> SceneSlotAllocOut {
    if free_avail == 0 {
        if own_count >= SCENE_MAX_OWNED as i32 {
            return SceneSlotAllocOut {
                slot: -1,
                new_own_count: own_count,
                new_free_count: free_count,
                new_free_avail: 0,
                new_own_live: own_live,
                swapped_from: -1,
                ok: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        let next_live = if own_live < SCENE_MAX_OWNED as i32 {
            own_live + 1
        } else {
            SCENE_MAX_OWNED as i32
        };
        return SceneSlotAllocOut {
            slot: own_count,
            new_own_count: own_count + 1,
            new_free_count: free_count,
            new_free_avail: 0,
            new_own_live: next_live,
            swapped_from: -1,
            ok: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let new_avail = free_avail - 1;
    let new_free = free_count - 1;
    let s = free_slots[new_avail as usize];
    let top = free_slots[new_free as usize];
    free_slots[new_avail as usize] = top;
    let next_live = if own_live < SCENE_MAX_OWNED as i32 {
        own_live + 1
    } else {
        SCENE_MAX_OWNED as i32
    };
    SceneSlotAllocOut {
        slot: s,
        new_own_count: own_count,
        new_free_count: new_free,
        new_free_avail: new_avail,
        new_own_live: next_live,
        swapped_from: top,
        ok: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Push a retired ownership slot onto the free list with strict bounds checks
/// (`AlloyRenderer.FreeSlot`), preventing out-of-range slot writes or negative `own_live`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        old(free_slots).len() == SCENE_MAX_OWNED,
        0 <= free_count && free_count <= SCENE_MAX_OWNED as i32,
        0 <= own_count && own_count <= SCENE_MAX_OWNED as i32,
        0 <= own_live && own_live <= SCENE_MAX_OWNED as i32,
    ensures
        final(free_slots).len() == SCENE_MAX_OWNED,
        0 <= out.new_free_count && out.new_free_count <= SCENE_MAX_OWNED as i32,
        0 <= out.new_own_live && out.new_own_live <= SCENE_MAX_OWNED as i32,
        (0 <= slot && slot < SCENE_MAX_OWNED as i32 && free_count < SCENE_MAX_OWNED as i32) ==> (
            out.ok == 1u8
            && out.new_free_count == free_count + 1
            && final(free_slots)@[free_count as int] == slot
        ),
        !(0 <= slot && slot < SCENE_MAX_OWNED as i32 && free_count < SCENE_MAX_OWNED as i32) ==> (
            out.ok == 0u8 && out.new_free_count == free_count
        ),
))]
pub fn free_slot_step(
    slot: i32,
    own_count: i32,
    free_count: i32,
    own_live: i32,
    free_slots: &mut [i32],
) -> SceneSlotAllocOut {
    if slot < 0 || slot >= SCENE_MAX_OWNED as i32 || free_count >= SCENE_MAX_OWNED as i32 {
        return SceneSlotAllocOut {
            slot: -1,
            new_own_count: own_count,
            new_free_count: free_count,
            new_free_avail: 0,
            new_own_live: own_live,
            swapped_from: -1,
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    free_slots[free_count as usize] = slot;
    let next_live = if own_live > 0 { own_live - 1 } else { 0 };
    SceneSlotAllocOut {
        slot,
        new_own_count: own_count,
        new_free_count: free_count + 1,
        new_free_avail: 0,
        new_own_live: next_live,
        swapped_from: -1,
        ok: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

// ===========================================================================
// 3. 64-Bit Packed Order Key, Radix Sort & Static/Dynamic Linear Merge
// ===========================================================================

/// Pack all five radix digits and the 18-bit slot tie-breaker into one `u64`
/// (`AlloyRenderer.PackOrderKey`):
/// `cls(3) | wash(2) | sortKey(14) | featPrim(13) | texKey(14) | slot(18)`.
///
/// Clamps/masks every field to its bit width so out-of-range inputs can never bleed into
/// adjacent sort digits (fixing unmasked C# bit shifts).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    ensures
        k % ORDER_SLOT_MOD == (if slot < 0 { 0u64 } else { (slot as u64) % ORDER_SLOT_MOD }),
        (k / ORDER_TEX_MUL) % ORDER_TEX_MOD == (if tex_key < 0 { 0u64 } else { (tex_key as u64) % ORDER_TEX_MOD }),
        (k / ORDER_FEAT_MUL) % ORDER_FEAT_MOD == (if feat_prim < 0 { 0u64 } else { (feat_prim as u64) % ORDER_FEAT_MOD }),
        (k / ORDER_SORT_MUL) % ORDER_SORT_MOD == (if sort_key < 0 { 0u64 } else { (sort_key as u64) % ORDER_SORT_MOD }),
        (k / ORDER_WASH_MUL) % ORDER_WASH_MOD == (if wash < 0 { 0u64 } else if wash > 3 { 3u64 } else { wash as u64 }),
        (k / ORDER_CLS_MUL) == (cls as u64) % ORDER_CLS_MOD,
))]
pub const fn pack_order_key(
    slot: i32,
    cls: u8,
    wash: i32,
    sort_key: i32,
    feat_prim: i32,
    tex_key: i32,
) -> u64 {
    let s: u64 = if slot < 0 { 0 } else { (slot as u64) % ORDER_SLOT_MOD };
    let t: u64 = if tex_key < 0 { 0 } else { (tex_key as u64) % ORDER_TEX_MOD };
    let fp: u64 = if feat_prim < 0 { 0 } else { (feat_prim as u64) % ORDER_FEAT_MOD };
    let sk: u64 = if sort_key < 0 { 0 } else { (sort_key as u64) % ORDER_SORT_MOD };
    let w: u64 = if wash < 0 {
        0
    } else if wash > 3 {
        3
    } else {
        wash as u64
    };
    let c: u64 = (cls as u64) % ORDER_CLS_MOD;
    let k1: u64 = c * ORDER_WASH_MOD + w;
    let k2: u64 = k1 * ORDER_SORT_MOD + sk;
    let k3: u64 = k2 * ORDER_FEAT_MOD + fp;
    let k4: u64 = k3 * ORDER_TEX_MOD + t;
    let k: u64 = k4 * ORDER_SLOT_MOD + s;
    #[cfg(verus_keep_ghost)]
    proof! {
        use vstd::arithmetic::div_mod::lemma_fundamental_div_mod_converse;
        lemma_fundamental_div_mod_converse(k as int, ORDER_SLOT_MOD as int, k4 as int, s as int);
        lemma_fundamental_div_mod_converse(k4 as int, ORDER_TEX_MOD as int, k3 as int, t as int);
        lemma_fundamental_div_mod_converse(k as int, ORDER_FEAT_MUL as int, k3 as int, (t * ORDER_TEX_MUL + s) as int);
        lemma_fundamental_div_mod_converse(k3 as int, ORDER_FEAT_MOD as int, k2 as int, fp as int);
        lemma_fundamental_div_mod_converse(k as int, ORDER_SORT_MUL as int, k2 as int, (fp * ORDER_FEAT_MUL + t * ORDER_TEX_MUL + s) as int);
        lemma_fundamental_div_mod_converse(k2 as int, ORDER_SORT_MOD as int, k1 as int, sk as int);
        lemma_fundamental_div_mod_converse(k as int, ORDER_WASH_MUL as int, k1 as int, (sk * ORDER_SORT_MUL + fp * ORDER_FEAT_MUL + t * ORDER_TEX_MUL + s) as int);
        lemma_fundamental_div_mod_converse(k1 as int, ORDER_WASH_MOD as int, c as int, w as int);
        lemma_fundamental_div_mod_converse(k as int, ORDER_CLS_MUL as int, c as int, (w * ORDER_WASH_MUL + sk * ORDER_SORT_MUL + fp * ORDER_FEAT_MUL + t * ORDER_TEX_MUL + s) as int);
    }
    k
}

/// Stable LSD radix sort over packed 64-bit order keys (`RadixSortOrderKeys` / `RadixSortOrderKeysFull`).
/// Returns `true` if the final sorted output resides in `keys_b`, `false` if it remains in `keys_a`.
/// Skips any digit slice whose bits are constant across all keys (`diff`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn radix_sort_order_keys(
    keys_a: &mut [u64],
    keys_b: &mut [u64],
    live: usize,
    diff: u64,
    full_64: bool,
) -> bool {
    if live <= 1 || live > keys_a.len() || live > keys_b.len() {
        return false;
    }
    let passes_full: [(u32, u32); 7] = [
        (0, 9),
        (9, 9),
        (18, 9),
        (27, 9),
        (36, 11),
        (47, 10),
        (57, 7),
    ];
    let passes_hi: [(u32, u32); 5] = [(18, 9), (27, 9), (36, 11), (47, 10), (57, 7)];
    let passes: &[(u32, u32)] = if full_64 { &passes_full } else { &passes_hi };

    let mut counts = [0usize; 2048];
    let mut in_b = false;

    for &(shift, bits) in passes {
        let mask: u64 = (1u64 << bits) - 1;
        if ((diff >> shift) & mask) == 0 {
            continue;
        }
        let buckets = 1usize << bits;
        let c = &mut counts[..buckets];
        c.fill(0);
        let (src, dst): (&[u64], &mut [u64]) = if in_b {
            (&keys_b[..live], &mut keys_a[..live])
        } else {
            (&keys_a[..live], &mut keys_b[..live])
        };
        for &v in src {
            c[((v >> shift) & mask) as usize] += 1;
        }
        let mut at = 0usize;
        for slot_c in c.iter_mut() {
            let n = *slot_c;
            *slot_c = at;
            at += n;
        }
        for &v in src {
            let b = ((v >> shift) & mask) as usize;
            let pos = c[b];
            dst[pos] = v;
            c[b] = pos + 1;
        }
        in_b = !in_b;
    }
    in_b
}

/// Linear-merge sorted cached static order keys with sorted dynamic mover order keys,
/// populating `order`, `order_rank`, `dyn_list`, and per-class `[cls_start, cls_end)` ranges in one pass.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn merge_static_and_dyn_order(
    static_keys: &[u64],
    dyn_keys: &[u64],
    order: &mut [i32],
    order_rank: &mut [i32],
    dyn_list: &mut [i32],
    cls_count: &[i32; SCENE_ALLOY_CLASS_COUNT],
    cls_start: &mut [i32; SCENE_ALLOY_CLASS_COUNT],
    cls_end: &mut [i32; SCENE_ALLOY_CLASS_COUNT],
) -> SceneOrderMergeOut {
    let slot_mask: u64 = ORDER_SLOT_MOD - 1;
    let static_n = static_keys.len();
    let dyn_n_in = dyn_keys.len();
    let max_out = order.len();
    let max_rank = order_rank.len();
    let max_dyn = dyn_list.len();

    let mut si = 0usize;
    let mut di = 0usize;
    let mut out_k = 0usize;
    let mut dyn_out = 0usize;

    while si < static_n && di < dyn_n_in && out_k < max_out {
        let sk = static_keys[si];
        let dk = dyn_keys[di];
        if sk < dk {
            let slot = (sk & slot_mask) as usize;
            order[out_k] = slot as i32;
            if slot < max_rank {
                order_rank[slot] = out_k as i32;
            }
            out_k += 1;
            si += 1;
        } else {
            let slot = (dk & slot_mask) as usize;
            order[out_k] = slot as i32;
            if slot < max_rank {
                order_rank[slot] = out_k as i32;
            }
            if dyn_out < max_dyn {
                dyn_list[dyn_out] = slot as i32;
                dyn_out += 1;
            }
            out_k += 1;
            di += 1;
        }
    }
    while si < static_n && out_k < max_out {
        let slot = (static_keys[si] & slot_mask) as usize;
        order[out_k] = slot as i32;
        if slot < max_rank {
            order_rank[slot] = out_k as i32;
        }
        out_k += 1;
        si += 1;
    }
    while di < dyn_n_in && out_k < max_out {
        let slot = (dyn_keys[di] & slot_mask) as usize;
        order[out_k] = slot as i32;
        if slot < max_rank {
            order_rank[slot] = out_k as i32;
        }
        if dyn_out < max_dyn {
            dyn_list[dyn_out] = slot as i32;
            dyn_out += 1;
        }
        out_k += 1;
        di += 1;
    }

    let mut at = 0i32;
    for c in 0..SCENE_ALLOY_CLASS_COUNT {
        cls_start[c] = at;
        let cnt = if cls_count[c] > 0 { cls_count[c] } else { 0 };
        at = at.saturating_add(cnt);
        cls_end[c] = at;
    }

    SceneOrderMergeOut {
        order_count: out_k as i32,
        dyn_count: dyn_out as i32,
    }
}

// ===========================================================================
// 4. Open-Addressed Handle Table, Generation Monotonicity & Bulk Scans
// ===========================================================================

/// Fibonacci hash bucket for a texture id (`AlloyRenderer.Slot`).
/// Equivalent to `((uint)tid * 0x9E3779B9u) >> (32 - 15)`, strictly `< HANDLE_TABLE_CAP`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(h =>
    ensures
        h < HANDLE_TABLE_CAP,
))]
pub const fn handle_table_slot(tid: i32) -> usize {
    let prod: u64 = ((tid as u32) as u64) * (HANDLE_HASH_MUL as u64);
    let low32: u32 = (prod % 4_294_967_296u64) as u32;
    (low32 / HANDLE_SHIFT_DIV) as usize
}

/// Probe the open-addressed handle table (`AlloyRenderer.Probe`).
///
/// Guarantees:
/// - Rejects sentinel keys `0` (empty) and `-1` (`HANDLE_TOMBSTONE`) safely.
/// - Always terminates in at most `HANDLE_TABLE_CAP` probes.
/// - Preserves chain reachability across tombstones while recording the first tombstone for reuse.
/// - Returns valid in-bounds indices (`< HANDLE_TABLE_CAP`) whenever `found == 1` or `free >= 0`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        h_tid.len() == HANDLE_TABLE_CAP,
    ensures
        out.found == 0u8 || out.found == 1u8,
        (tid == 0 || tid == HANDLE_TOMBSTONE) ==> (out.found == 0u8 && out.hit == -1 && out.free == -1),
        out.found == 1u8 ==> (
            0 <= out.hit
            && (out.hit as usize) < HANDLE_TABLE_CAP
            && h_tid@[out.hit as int] == tid
        ),
        out.found == 0u8 ==> out.hit == -1,
        out.free >= 0 ==> (
            (out.free as usize) < HANDLE_TABLE_CAP
            && (h_tid@[out.free as int] == 0 || h_tid@[out.free as int] == HANDLE_TOMBSTONE)
        ),
))]
pub fn handle_table_probe(h_tid: &[i32], tid: i32) -> SceneHandleProbeOut {
    if tid == 0 || tid == HANDLE_TOMBSTONE {
        return SceneHandleProbeOut {
            found: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            hit: -1,
            free: -1,
        };
    }
    let mut h: usize = handle_table_slot(tid);
    let mut free: i32 = -1;
    let mut probes: usize = 0;
    while probes < HANDLE_TABLE_CAP {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                probes <= HANDLE_TABLE_CAP,
                h < HANDLE_TABLE_CAP,
                h_tid.len() == HANDLE_TABLE_CAP,
                tid != 0 && tid != HANDLE_TOMBSTONE,
                free == -1 || (
                    0 <= free
                    && (free as usize) < HANDLE_TABLE_CAP
                    && (h_tid@[free as int] == 0 || h_tid@[free as int] == HANDLE_TOMBSTONE)
                ),
            ]);
            verus_builtin::decreases(HANDLE_TABLE_CAP - probes);
        });
        let k = h_tid[h];
        if k == HANDLE_TOMBSTONE {
            if free < 0 {
                free = h as i32;
            }
        } else if k == tid {
            return SceneHandleProbeOut {
                found: 1,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                hit: h as i32,
                free,
            };
        } else if k == 0 {
            if free < 0 {
                free = h as i32;
            }
            return SceneHandleProbeOut {
                found: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                hit: -1,
                free,
            };
        }
        h = if h + 1 == HANDLE_TABLE_CAP { 0 } else { h + 1 };
        probes = probes + 1;
    }
    SceneHandleProbeOut {
        found: 0,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        hit: -1,
        free,
    }
}

/// Drop `tid` from the open-addressed handle table (`AlloyRenderer.DropHandle`),
/// replacing the matched entry with `HANDLE_TOMBSTONE` (preserving downstream probe chains)
/// and returning its previous handle value (`0` if not cached).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(old_val =>
    requires
        old(h_tid).len() == HANDLE_TABLE_CAP,
        old(h_val).len() == HANDLE_TABLE_CAP,
    ensures
        final(h_tid).len() == HANDLE_TABLE_CAP,
        final(h_val).len() == HANDLE_TABLE_CAP,
        (tid == 0 || tid == HANDLE_TOMBSTONE) ==> old_val == 0u64,
))]
pub fn handle_table_drop(h_tid: &mut [i32], h_val: &mut [u64], tid: i32) -> u64 {
    if tid == 0 || tid == HANDLE_TOMBSTONE {
        return 0;
    }
    let mut h: usize = handle_table_slot(tid);
    let mut probes: usize = 0;
    while probes < HANDLE_TABLE_CAP {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                probes <= HANDLE_TABLE_CAP,
                h < HANDLE_TABLE_CAP,
                tid != 0 && tid != HANDLE_TOMBSTONE,
                h_tid.len() == HANDLE_TABLE_CAP,
                h_val.len() == HANDLE_TABLE_CAP,
            ]);
            verus_builtin::decreases(HANDLE_TABLE_CAP - probes);
        });
        let k = h_tid[h];
        if k == 0 {
            return 0;
        }
        if k == tid {
            let v = h_val[h];
            h_tid[h] = HANDLE_TOMBSTONE;
            h_val[h] = 0;
            return v;
        }
        h = if h + 1 == HANDLE_TABLE_CAP { 0 } else { h + 1 };
        probes = probes + 1;
    }
    0
}

/// Monotonic non-zero handle generation advance (`u32::MAX` wraps to `1`, never `0`).
/// Guarantees every invalidation produces a distinct non-zero generation that rejects all stale handles.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    ensures
        next != 0u32,
        next != cur_gen,
        cur_gen < u32::MAX ==> next == cur_gen + 1u32,
        cur_gen == u32::MAX ==> next == 1u32,
))]
pub const fn handle_gen_advance(cur_gen: u32) -> u32 {
    if cur_gen == u32::MAX { 1 } else { cur_gen + 1 }
}

/// Handle generation validation predicate: generation `0` is always invalid (unallocated/revoked).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (slot_gen != 0u32 && handle_gen != 0u32 && slot_gen == handle_gen),
        slot_gen == 0u32 ==> !ok,
        handle_gen == 0u32 ==> !ok,
))]
pub const fn handle_gen_is_valid(slot_gen: u32, handle_gen: u32) -> bool {
    slot_gen != 0 && handle_gen != 0 && slot_gen == handle_gen
}

/// Advance a slot generation and check whether `prior_handle_gen` remains valid (always invalid after advance).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.new_gen != 0u32,
        out.new_gen != slot_gen,
        slot_gen < u32::MAX ==> out.new_gen == slot_gen + 1u32,
        slot_gen == u32::MAX ==> out.new_gen == 1u32,
        out.valid == (if out.new_gen != 0u32 && prior_handle_gen != 0u32 && out.new_gen == prior_handle_gen { 1u8 } else { 0u8 }),
        prior_handle_gen == slot_gen ==> out.valid == 0u8,
))]
pub const fn handle_gen_invalidate(slot_gen: u32, prior_handle_gen: u32) -> SceneHandleGenOut {
    let next = handle_gen_advance(slot_gen);
    let still_ok = handle_gen_is_valid(next, prior_handle_gen);
    SceneHandleGenOut {
        valid: if still_ok { 1 } else { 0 },
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        new_gen: next,
    }
}

/// Case-insensitive ASCII compare of a 0x40-byte `MaterialParameter` name buffer against `name`
/// (`AlloyRenderer.NameIs`), bounded to `MAT_PARAM_NAME_BYTES` (64) so long `name` inputs never overread.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    ensures
        name.len() >= MAT_PARAM_NAME_BYTES ==> !eq,
        name.len() >= rec.len() ==> !eq,
))]
pub fn ascii_name_eq_64(rec: &[u8], name: &[u8]) -> bool {
    let n = name.len();
    if n >= MAT_PARAM_NAME_BYTES || n >= rec.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == name.len(),
                n < MAT_PARAM_NAME_BYTES,
                n < rec.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        let mut a = rec[i];
        let mut b = name[i];
        if a >= b'A' && a <= b'Z' {
            a = a + 32;
        }
        if b >= b'A' && b <= b'Z' {
            b = b + 32;
        }
        if a != b {
            return false;
        }
        i = i + 1;
    }
    rec[n] == 0
}

// ===========================================================================
// 5. Flat-Span Bulk Texture-Name Swap, Retire & Zero-Handle Scans
// ===========================================================================

/// Bulk-replace `old_name -> new_name` across `rec_tid[0..own_count]` and `rec_tid_s[0..own_count * 7]`
/// (`AlloyRenderer.NoteOwnedNameSwapped`), queuing affected slots without duplicate entries.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scan_swap_tids(
    own_count: usize,
    old_name: i32,
    new_name: i32,
    rec_tid: &mut [i32],
    rec_tid_s: &mut [i32],
    rec_swapped: &mut [u8],
    swap_slots: &mut [i32],
    mut swap_n: usize,
    mut overflow: bool,
) -> SceneSwapScanOut {
    let n = own_count
        .min(rec_tid.len())
        .min(rec_swapped.len())
        .min(rec_tid_s.len() / SCENE_MAP_SLOTS);
    let swap_cap = swap_slots.len();
    for i in 0..n {
        let mut hit = false;
        if rec_tid[i] == old_name {
            rec_tid[i] = new_name;
            hit = true;
        }
        let base = i * SCENE_MAP_SLOTS;
        for s in 0..SCENE_MAP_SLOTS {
            if rec_tid_s[base + s] == old_name {
                rec_tid_s[base + s] = new_name;
                hit = true;
            }
        }
        if hit && rec_swapped[i] == 0 {
            rec_swapped[i] = 1;
            if swap_n < swap_cap {
                swap_slots[swap_n] = i as i32;
                swap_n += 1;
            } else {
                overflow = true;
            }
        }
    }
    SceneSwapScanOut {
        swapped_count: swap_n as i32,
        overflow: u8::from(overflow),
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Bulk-mark records referencing any retired texture name in `names` as `TexStale = 1`
/// and reset `_recTexStamp[i] = 0` (`NoteOwnedNameRetired` / `NoteOwnedNamesRetired`).
/// Avoids C# `HashSet<int>` probing for small/medium batches via direct linear scan.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scan_retire_tids(
    own_count: usize,
    names: &[i32],
    rec_tid: &[i32],
    rec_tid_s: &[i32],
    gates: &mut [SceneRouteGate],
    rec_tex_stamp: &mut [i32],
) -> SceneRetireScanOut {
    let n = own_count
        .min(rec_tid.len())
        .min(gates.len())
        .min(rec_tex_stamp.len())
        .min(rec_tid_s.len() / SCENE_MAP_SLOTS);
    if n == 0 || names.is_empty() {
        return SceneRetireScanOut::default();
    }
    let mut matches = 0i32;
    if names.len() == 1 {
        let target = names[0];
        if target == 0 {
            return SceneRetireScanOut::default();
        }
        for i in 0..n {
            let mut hit = rec_tid[i] == target;
            if !hit {
                let base = i * SCENE_MAP_SLOTS;
                for s in 0..SCENE_MAP_SLOTS {
                    if rec_tid_s[base + s] == target {
                        hit = true;
                        break;
                    }
                }
            }
            if hit {
                gates[i].tex_stale = 1;
                rec_tex_stamp[i] = 0;
                matches += 1;
            }
        }
    } else {
        for i in 0..n {
            let t0 = rec_tid[i];
            let mut hit = t0 != 0 && names.contains(&t0);
            if !hit {
                let base = i * SCENE_MAP_SLOTS;
                for s in 0..SCENE_MAP_SLOTS {
                    let ts = rec_tid_s[base + s];
                    if ts != 0 && names.contains(&ts) {
                        hit = true;
                        break;
                    }
                }
            }
            if hit {
                gates[i].tex_stale = 1;
                rec_tex_stamp[i] = 0;
                matches += 1;
            }
        }
    }
    SceneRetireScanOut {
        matched: u8::from(matches > 0),
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        match_count: matches,
        zeroed_count: 0,
    }
}

/// Bulk-zero dying bindless handles across `_dTexH[0..own_count * 8]`, marking matching
/// records `TexStale = 1`, resetting `_recTexStamp[j] = 0`, and writing dirty slot indices
/// into `out_dirty_slots` (`ZeroHandle` / `ZeroHandles`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scan_zero_handles(
    own_count: usize,
    handles: &[u32],
    d_tex_h: &mut [u32],
    gates: &mut [SceneRouteGate],
    rec_tex_stamp: &mut [i32],
    out_dirty_slots: &mut [i32],
) -> SceneRetireScanOut {
    let n = own_count
        .min(gates.len())
        .min(rec_tex_stamp.len())
        .min(d_tex_h.len() / SCENE_MATERIAL_SLOTS);
    if n == 0 || handles.is_empty() {
        return SceneRetireScanOut::default();
    }
    let dirty_cap = out_dirty_slots.len();
    let mut dirty_n = 0usize;
    let mut zeroed = 0i32;

    if handles.len() == 1 {
        let target = handles[0];
        if target == 0 {
            return SceneRetireScanOut::default();
        }
        for j in 0..n {
            let base = j * SCENE_MATERIAL_SLOTS;
            for s in 0..SCENE_MATERIAL_SLOTS {
                if d_tex_h[base + s] != target {
                    continue;
                }
                d_tex_h[base + s] = 0;
                gates[j].tex_stale = 1;
                rec_tex_stamp[j] = 0;
                if dirty_n < dirty_cap {
                    out_dirty_slots[dirty_n] = j as i32;
                    dirty_n += 1;
                }
                zeroed += 1;
            }
        }
    } else {
        for j in 0..n {
            let base = j * SCENE_MATERIAL_SLOTS;
            for s in 0..SCENE_MATERIAL_SLOTS {
                let h = d_tex_h[base + s];
                if h == 0 || !handles.contains(&h) {
                    continue;
                }
                d_tex_h[base + s] = 0;
                gates[j].tex_stale = 1;
                rec_tex_stamp[j] = 0;
                if dirty_n < dirty_cap {
                    out_dirty_slots[dirty_n] = j as i32;
                    dirty_n += 1;
                }
                zeroed += 1;
            }
        }
    }

    SceneRetireScanOut {
        matched: u8::from(zeroed > 0),
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        match_count: dirty_n as i32,
        zeroed_count: zeroed,
    }
}

// ===========================================================================
// 6. Verus Proof Lemmas
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves that every slot-mask bitfield is strictly non-overlapping, preserves frozen
    /// `EnvSlot = 64`, and fits in `< 1 << 24` for exact IEEE-754 `f32` representability.
    pub fn prove_slot_mask_non_overlap_and_f32_exact(
        map_bits: u32,
        env: bool,
        ao: bool,
        no_shadow: bool,
        pal_bits: u32,
        silhouette: u32,
        no_snow: bool,
        no_wet: bool,
        border: bool,
    ) {
        let m = compose_slot_mask(
            map_bits, env, ao, no_shadow, pal_bits, silhouette, no_snow, no_wet, border,
        );
        assert(m < SLOT_F32_EXACT_LIMIT);
        assert(m <= SLOT_F32_EXACT_MASK);
        // EnvSlot is frozen at 64 and never collided with by slot_bit or pal_slot_bit.
        let sb0 = slot_bit(0);
        let sb5 = slot_bit(5);
        let sb6 = slot_bit(6);
        let pb0 = pal_slot_bit(0);
        let pb3 = pal_slot_bit(3);
        assert(sb0 == 1u32 && sb5 == 32u32 && sb6 == SLOT_AO_BIT);
        assert(sb6 != SLOT_ENV_BIT);
        assert(pb0 == SLOT_PAL_BIT0 && pb3 == 4096u32);
        // Toggling EnvSlot preserves all other bits and stays < 2^24.
        let m_on = toggle_env_slot(m, true);
        let m_off = toggle_env_slot(m, false);
        assert(m_on < SLOT_F32_EXACT_LIMIT && m_off < SLOT_F32_EXACT_LIMIT);
        assert((m_on / SLOT_ENV_BIT) % 2u32 == 1u32);
        assert((m_off / SLOT_ENV_BIT) % 2u32 == 0u32);
        assert(m_on % SLOT_ENV_BIT == m % SLOT_ENV_BIT);
        assert(m_off / SLOT_AO_BIT == m / SLOT_AO_BIT);
    }

    /// Proves ownership capacity growth and sky-block partitioning never collide and stay in bounds.
    pub fn prove_ownership_and_sky_partition_disjoint(
        own_count: i32,
        current_cap: i32,
        world_slot: i32,
        sky_n: i32,
    )
        requires
            0 <= own_count && own_count <= SCENE_MAX_OWNED as i32,
            0 <= current_cap && current_cap <= SCENE_MAX_OWNED as i32,
            0 <= world_slot && world_slot < own_count,
            0 <= sky_n && sky_n < SCENE_MAX_SKY_DRAWS as i32,
    {
        let cap = next_record_own_cap(own_count, current_cap);
        assert(own_count <= cap && cap <= SCENE_MAX_OWNED as i32);
        let srec = sky_record_slot(cap, sky_n);
        assert(srec >= cap);
        assert(srec < SCENE_MAX_RECORDS as i32);
        // Zero collision between world record slots [0, own_count) and sky slots [cap, cap + MaxSkyDraws).
        assert(world_slot < srec);
    }

    /// Proves packed 64-bit order keys preserve strict class ordering and round-trip every digit.
    pub fn prove_order_key_ordering(
        slot: i32,
        wash: i32,
        sort_key: i32,
        feat_prim: i32,
        tex_key: i32,
    )
        requires
            0 <= slot && slot < SCENE_MAX_OWNED as i32,
    {
        let k0 = pack_order_key(slot, 0, wash, sort_key, feat_prim, tex_key);
        let k1 = pack_order_key(slot, 1, wash, sort_key, feat_prim, tex_key);
        let k2 = pack_order_key(slot, 2, wash, sort_key, feat_prim, tex_key);
        assert(k0 < k1 && k1 < k2);
        assert(k0 % ORDER_SLOT_MOD == slot as u64);
    }

    /// Proves handle generation monotonicity and invalidation soundness.
    pub fn prove_handle_gen_monotonic_and_sound(cur_gen: u32) {
        let next = handle_gen_advance(cur_gen);
        let v_old = handle_gen_is_valid(next, cur_gen);
        let v_zero = handle_gen_is_valid(next, 0u32);
        let v_new = handle_gen_is_valid(next, next);
        assert(next != 0u32 && next != cur_gen);
        assert(!v_old && !v_zero && v_new);
        let inv = handle_gen_invalidate(cur_gen, cur_gen);
        assert(inv.valid == 0u8 && inv.new_gen == next);
    }
}
