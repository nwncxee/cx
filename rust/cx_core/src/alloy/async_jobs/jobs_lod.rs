//! Verus-verified async job tables, model-load/area-key/verify utilities, mesh LOD,
//! chart ledger, cube-strip transforms, movie-frame row/I420 validation, and frame-diff
//! metrics (`SlotJobTable.cs`, `ModelLoad.cs`, `ModelLoad.AreaKey.cs`, `ModelVerify.cs`,
//! `MeshLod.cs`, `MeshChart.Ledger.cs`, `CubeStrip.cs`, `MovieFrame.cs`, `FrameDiff.cs`).

use crate::math::{abs_f32, clamp_f32, max_f32, min_f32, round_ties_even_f32, sqrt_f64};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;
use super::wave_cache::wave_ascii_lower;

// ===========================================================================
// 1. SlotJobTable (`managed/Alloy/SlotJobTable.cs`)
// ===========================================================================

/// Pack `(slot, item)` into a 64-bit table key (`SlotJobTable.KeyOf`).
#[inline]
pub const fn slot_key_pack(slot: i32, item: i32) -> i64 {
    ((slot as i64) << 32) | ((item as u32) as i64)
}

/// Extract the `slot` half from a packed `SlotJobTable` key.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        s == (key >> 32) as i32,
))]
pub const fn slot_key_slot(key: i64) -> i32 {
    (key >> 32) as i32
}

/// Extract the `item` half from a packed `SlotJobTable` key.
#[inline]
pub const fn slot_key_item(key: i64) -> i32 {
    key as i32
}

#[cfg(verus_keep_ghost)]
verus! {
    /// Formal bit-vector proof that `slot_key_pack` / `slot_key_slot` / `slot_key_item` is bijective.
    pub proof fn lemma_slot_key_roundtrip(slot: i32, item: i32)
        ensures
            ((((slot as i64) << 32i64) | ((item as u32) as i64)) >> 32i64) as i32 == slot,
            (((slot as i64) << 32i64) | ((item as u32) as i64)) as i32 == item,
    {
        assert(
            ((((slot as i64) << 32i64) | ((item as u32) as i64)) >> 32i64) as i32 == slot
            && (((slot as i64) << 32i64) | ((item as u32) as i64)) as i32 == item
        ) by (bit_vector);
    }

    pub open spec fn spec_slot_in_flight(queued: u32, running: u32, completed: u32) -> int {
        (queued as int) + (running as int) + (completed as int)
    }

    pub open spec fn spec_slot_counters_wf(
        generation: u64,
        max_pending: u32,
        queued: u32,
        running: u32,
        completed: u32,
        stale_running: u32,
    ) -> bool {
        generation >= 1
        && max_pending >= 1
        && max_pending <= SLOT_QUEUE_MAX_PENDING_CAP
        && queued <= max_pending
        && running <= SLOT_QUEUE_MAX_PENDING_CAP
        && completed <= SLOT_QUEUE_MAX_PENDING_CAP
        && stale_running <= SLOT_QUEUE_MAX_PENDING_CAP
    }
}

/// Initialize `SlotQueueCounters` with `gen = 1` and clamped `max_pending in 1..=SLOT_QUEUE_MAX_PENDING_CAP`.
/// Fixes C# `maxPending <= 0` permanently blocking `QueueHasRoom` or throwing in `PriorityQueue`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    ensures
        spec_slot_counters_wf(c.generation, c.max_pending, c.queued, c.running, c.completed, c.stale_running),
        spec_slot_in_flight(c.queued, c.running, c.completed) == 0,
        c.generation == 1,
))]
pub const fn slot_queue_new(max_pending: i32) -> SlotQueueCounters {
    let cap = if max_pending <= 0 {
        1
    } else if (max_pending as u32) > SLOT_QUEUE_MAX_PENDING_CAP {
        SLOT_QUEUE_MAX_PENDING_CAP
    } else {
        max_pending as u32
    };
    SlotQueueCounters {
        generation: 1,
        max_pending: cap,
        queued: 0,
        running: 0,
        completed: 0,
        stale_running: 0,
        _pad0: 0,
    }
}

/// True iff the pending input queue has room (`queued < max_pending`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        spec_slot_counters_wf(c.generation, c.max_pending, c.queued, c.running, c.completed, c.stale_running),
    ensures
        ok <==> (c.queued < c.max_pending),
))]
pub const fn slot_queue_has_room(c: &SlotQueueCounters) -> bool {
    c.queued < c.max_pending
}

/// Total live-generation in-flight jobs (`queued + running + completed`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    requires
        spec_slot_counters_wf(c.generation, c.max_pending, c.queued, c.running, c.completed, c.stale_running),
    ensures
        n as int == spec_slot_in_flight(c.queued, c.running, c.completed),
))]
pub const fn slot_queue_in_flight(c: &SlotQueueCounters) -> u64 {
    (c.queued as u64) + (c.running as u64) + (c.completed as u64)
}

/// Record an offered job into the input queue if within budget.
/// Proves `in_flight` increases by exactly 1 on admission and stays unchanged on refusal.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        spec_slot_counters_wf(old(c).generation, old(c).max_pending, old(c).queued, old(c).running, old(c).completed, old(c).stale_running),
    ensures
        spec_slot_counters_wf(final(c).generation, final(c).max_pending, final(c).queued, final(c).running, final(c).completed, final(c).stale_running),
        final(c).generation == old(c).generation,
        final(c).max_pending == old(c).max_pending,
        ok ==> (
            final(c).queued == old(c).queued + 1
            && spec_slot_in_flight(final(c).queued, final(c).running, final(c).completed)
                == spec_slot_in_flight(old(c).queued, old(c).running, old(c).completed) + 1
        ),
        !ok ==> (
            final(c).queued == old(c).queued
            && final(c).running == old(c).running
            && final(c).completed == old(c).completed
            && final(c).stale_running == old(c).stale_running
        ),
))]
pub fn slot_queue_offer(c: &mut SlotQueueCounters) -> bool {
    if c.queued >= c.max_pending {
        return false;
    }
    c.queued += 1;
    true
}

/// Worker claims one queued job: transfers 1 from `queued` to `running`, conserving `in_flight`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        spec_slot_counters_wf(old(c).generation, old(c).max_pending, old(c).queued, old(c).running, old(c).completed, old(c).stale_running),
    ensures
        spec_slot_counters_wf(final(c).generation, final(c).max_pending, final(c).queued, final(c).running, final(c).completed, final(c).stale_running),
        final(c).generation == old(c).generation,
        ok ==> (
            old(c).queued > 0
            && final(c).queued == old(c).queued - 1
            && final(c).running == old(c).running + 1
            && spec_slot_in_flight(final(c).queued, final(c).running, final(c).completed)
                == spec_slot_in_flight(old(c).queued, old(c).running, old(c).completed)
        ),
        !ok ==> (
            final(c).queued == old(c).queued
            && final(c).running == old(c).running
            && final(c).completed == old(c).completed
            && final(c).stale_running == old(c).stale_running
        ),
))]
pub fn slot_queue_claim_worker(c: &mut SlotQueueCounters) -> bool {
    if c.queued == 0 || c.running >= SLOT_QUEUE_MAX_PENDING_CAP {
        return false;
    }
    c.queued -= 1;
    c.running += 1;
    true
}

/// Withdraw one unclaimed queued job from the input queue (`in_flight` decreases by 1).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        spec_slot_counters_wf(old(c).generation, old(c).max_pending, old(c).queued, old(c).running, old(c).completed, old(c).stale_running),
    ensures
        spec_slot_counters_wf(final(c).generation, final(c).max_pending, final(c).queued, final(c).running, final(c).completed, final(c).stale_running),
        ok ==> (
            old(c).queued > 0
            && final(c).queued == old(c).queued - 1
            && spec_slot_in_flight(final(c).queued, final(c).running, final(c).completed)
                == spec_slot_in_flight(old(c).queued, old(c).running, old(c).completed) - 1
        ),
        !ok ==> (
            final(c).queued == old(c).queued
            && final(c).running == old(c).running
            && final(c).completed == old(c).completed
            && final(c).stale_running == old(c).stale_running
        ),
))]
pub fn slot_queue_withdraw(c: &mut SlotQueueCounters) -> bool {
    if c.queued == 0 {
        return false;
    }
    c.queued -= 1;
    true
}

/// Worker finishes a job stamped with `job_gen`.
/// - Current generation (`job_gen == c.gen`): moves 1 from `running` to `completed` (conserves `in_flight`)
///   and returns `SLOT_FINISH_LIVE`.
/// - Stale pre-`Revoke` generation (`job_gen != c.gen`): drops the stale job safely without polluting
///   current-generation `completed` and returns `SLOT_FINISH_STALE`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(status =>
    requires
        spec_slot_counters_wf(old(c).generation, old(c).max_pending, old(c).queued, old(c).running, old(c).completed, old(c).stale_running),
    ensures
        spec_slot_counters_wf(final(c).generation, final(c).max_pending, final(c).queued, final(c).running, final(c).completed, final(c).stale_running),
        final(c).generation == old(c).generation,
        status == SLOT_FINISH_LIVE || status == SLOT_FINISH_STALE,
        job_gen != old(c).generation ==> (
            status == SLOT_FINISH_STALE
            && final(c).completed == old(c).completed
            && spec_slot_in_flight(final(c).queued, final(c).running, final(c).completed)
                == spec_slot_in_flight(old(c).queued, old(c).running, old(c).completed)
        ),
        (status == SLOT_FINISH_LIVE) ==> (
            job_gen == old(c).generation
            && old(c).running > 0
            && final(c).running == old(c).running - 1
            && final(c).completed == old(c).completed + 1
            && spec_slot_in_flight(final(c).queued, final(c).running, final(c).completed)
                == spec_slot_in_flight(old(c).queued, old(c).running, old(c).completed)
        ),
))]
pub fn slot_queue_worker_finish(c: &mut SlotQueueCounters, job_gen: u64) -> u8 {
    if job_gen != c.generation {
        if c.stale_running > 0 {
            c.stale_running -= 1;
        }
        return SLOT_FINISH_STALE;
    }
    if c.running == 0 || c.completed >= SLOT_QUEUE_MAX_PENDING_CAP {
        return SLOT_FINISH_STALE;
    }
    c.running -= 1;
    c.completed += 1;
    SLOT_FINISH_LIVE
}

/// Main thread dequeues one completed current-generation job (`in_flight` decreases by 1).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        spec_slot_counters_wf(old(c).generation, old(c).max_pending, old(c).queued, old(c).running, old(c).completed, old(c).stale_running),
    ensures
        spec_slot_counters_wf(final(c).generation, final(c).max_pending, final(c).queued, final(c).running, final(c).completed, final(c).stale_running),
        ok ==> (
            old(c).completed > 0
            && final(c).completed == old(c).completed - 1
            && spec_slot_in_flight(final(c).queued, final(c).running, final(c).completed)
                == spec_slot_in_flight(old(c).queued, old(c).running, old(c).completed) - 1
        ),
        !ok ==> (
            final(c).queued == old(c).queued
            && final(c).running == old(c).running
            && final(c).completed == old(c).completed
            && final(c).stale_running == old(c).stale_running
        ),
))]
pub fn slot_queue_take(c: &mut SlotQueueCounters) -> bool {
    if c.completed == 0 {
        return false;
    }
    c.completed -= 1;
    true
}

/// World-edge `Revoke`: advances `gen` (wrapping safely away from `0`), moves any active worker
/// count into `stale_running` (clamped at cap), and clears `queued` & `completed`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        spec_slot_counters_wf(old(c).generation, old(c).max_pending, old(c).queued, old(c).running, old(c).completed, old(c).stale_running),
    ensures
        spec_slot_counters_wf(final(c).generation, final(c).max_pending, final(c).queued, final(c).running, final(c).completed, final(c).stale_running),
        final(c).generation != old(c).generation,
        final(c).generation >= 1,
        final(c).queued == 0,
        final(c).running == 0,
        final(c).completed == 0,
        spec_slot_in_flight(final(c).queued, final(c).running, final(c).completed) == 0,
))]
pub fn slot_queue_revoke(c: &mut SlotQueueCounters) {
    c.generation = if c.generation == u64::MAX { 1 } else { c.generation + 1 };
    let moved = (c.stale_running as u64) + (c.running as u64);
    c.stale_running = if moved > (SLOT_QUEUE_MAX_PENDING_CAP as u64) {
        SLOT_QUEUE_MAX_PENDING_CAP
    } else {
        moved as u32
    };
    c.queued = 0;
    c.running = 0;
    c.completed = 0;
}

/// Whether a finished job may be filed under an existing table claim.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (has_entry && claim_sig == job_sig && job_gen == cur_gen),
))]
pub const fn slot_file_matches(
    has_entry: bool,
    claim_sig: u64,
    job_sig: u64,
    job_gen: u64,
    cur_gen: u64,
) -> bool {
    has_entry && claim_sig == job_sig && job_gen == cur_gen
}

/// Batch-filter `keys` matching `slot` into `out_keys`, returning the count written.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    ensures
        n <= keys.len(),
        n <= old(out_keys).len(),
        final(out_keys).len() == old(out_keys).len(),
))]
pub fn slot_filter_keys_for_slot(keys: &[i64], slot: i32, out_keys: &mut [i64]) -> usize {
    let mut i: usize = 0;
    let mut out_n: usize = 0;
    while i < keys.len() && out_n < out_keys.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= keys.len(),
                out_n <= i,
                out_n <= out_keys.len(),
                out_keys.len() == old(out_keys).len(),
            ]);
            verus_builtin::decreases(keys.len() - i);
        });
        let k = keys[i];
        if slot_key_slot(k) == slot {
            out_keys[out_n] = k;
            out_n += 1;
        }
        i += 1;
    }
    out_n
}

// ===========================================================================
// 2. ModelLoad & ModelLoad.AreaKey (`managed/Alloy/ModelLoad*.cs`)
// ===========================================================================

/// True iff `ext` (optional leading `.`) is case-insensitively `"mdl"` followed by NUL or end.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ext.len() < 3 ==> !ok,
))]
pub fn model_is_mdl_ext(ext: &[u8]) -> bool {
    if ext.is_empty() {
        return false;
    }
    let o: usize = if ext[0] == b'.' { 1 } else { 0 };
    if o + 3 > ext.len() {
        return false;
    }
    let m = wave_ascii_lower(ext[o]) == b'm';
    let d = wave_ascii_lower(ext[o + 1]) == b'd';
    let l = wave_ascii_lower(ext[o + 2]) == b'l';
    let end_ok = (o + 3 == ext.len()) || (ext[o + 3] == 0);
    m && d && l && end_ok
}

/// Extract a binary MDL's supermodel resref (`modelData+0xa8`, `char[64]`) into `out_name`
/// (with trailing NUL). Returns byte length (`0` if ASCII, absent, `"null"`, or `> 16`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    requires
        out_name.len() >= MDL_RESREF_CHARS + 1,
    ensures
        n <= MDL_RESREF_CHARS,
        final(out_name).len() == old(out_name).len(),
        final(out_name)@[n as int] == 0u8,
        n > 0 ==> forall|k: int| 0 <= k < n as int ==> final(out_name)@[k] != 0u8,
))]
pub fn model_extract_supermodel(raw: &[u8], out_name: &mut [u8]) -> usize {
    out_name[0] = 0;
    let at = MDL_WRAPPER_BYTES + MDL_SUPERMODEL_AT;
    let need = at + MDL_SUPERMODEL_CHARS;
    if raw.len() < need {
        return 0;
    }
    // Binary MDL opens with a zero u32 wrapper dword.
    if raw[0] != 0 || raw[1] != 0 || raw[2] != 0 || raw[3] != 0 {
        return 0;
    }
    let mut len: usize = 0;
    while len < MDL_SUPERMODEL_CHARS && raw[at + len] != 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                len <= MDL_SUPERMODEL_CHARS,
                at + MDL_SUPERMODEL_CHARS <= raw.len(),
                forall|k: int| 0 <= k < len as int ==> #[trigger] raw@[(at + k) as int] != 0u8,
            ]);
            verus_builtin::decreases(MDL_SUPERMODEL_CHARS - len);
        });
        len += 1;
    }
    if len == 0 || len > MDL_RESREF_CHARS {
        return 0;
    }
    if len == 4
        && wave_ascii_lower(raw[at]) == b'n'
        && wave_ascii_lower(raw[at + 1]) == b'u'
        && wave_ascii_lower(raw[at + 2]) == b'l'
        && wave_ascii_lower(raw[at + 3]) == b'l'
    {
        return 0;
    }
    let mut i: usize = 0;
    while i < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= len,
                len <= MDL_RESREF_CHARS,
                at + MDL_SUPERMODEL_CHARS <= raw.len(),
                out_name.len() >= MDL_RESREF_CHARS + 1,
                out_name.len() == old(out_name).len(),
                forall|k: int| 0 <= k < len as int ==> #[trigger] raw@[(at + k) as int] != 0u8,
                forall|k: int| 0 <= k < i as int ==> out_name@[k] != 0u8,
            ]);
            verus_builtin::decreases(len - i);
        });
        out_name[i] = raw[at + i];
        i += 1;
    }
    out_name[len] = 0;
    len
}

/// Checked allocation size for `ModelLoad.Keep` (`prefix_bytes + raw_len`), returning `0` on
/// empty/oversized/overflowing inputs.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(total =>
    ensures
        (raw_len == 0 || raw_len > MDL_MAX_FILE_BYTES || prefix_bytes > 256) ==> total == 0,
        total != 0 ==> total == prefix_bytes + raw_len,
))]
pub const fn model_alloc_bytes(prefix_bytes: usize, raw_len: usize) -> usize {
    if raw_len == 0 || raw_len > MDL_MAX_FILE_BYTES || prefix_bytes > 256 {
        0
    } else {
        prefix_bytes + raw_len
    }
}

/// Zero-underflow subtraction for `ModelLoad._held`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    ensures
        next >= 0,
        (held >= 0 && freed >= 0) ==> next <= held,
))]
pub const fn model_held_sub(held: i64, freed: i32) -> i64 {
    if held <= 0 {
        return 0;
    }
    if freed <= 0 {
        return held;
    }
    let f = freed as i64;
    if f >= held { 0 } else { held - f }
}

/// Whether a prepared `ModelLoad` entry should be swept on this drip.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(sweep =>
    ensures
        (!has_data || is_out) ==> !sweep,
        (has_data && !is_out && over_budget) ==> sweep,
))]
pub const fn model_should_sweep_entry(
    has_data: bool,
    is_out: bool,
    over_budget: bool,
    drip: i64,
    entry_drip: i64,
) -> bool {
    if !has_data || is_out {
        return false;
    }
    if over_budget {
        return true;
    }
    if entry_drip <= 0 && drip > i64::MAX + entry_drip {
        return true;
    }
    if entry_drip > 0 && drip < i64::MIN + entry_drip {
        return false;
    }
    drip - entry_drip >= MDL_MAX_AGE_DRIPS
}

/// Single FNV-1a 64-bit fold step (`ModelLoad.Fold`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub const fn area_key_fold_i64(h: u64, v: i64) -> u64 {
    (h ^ (v as u64)).wrapping_mul(AREA_KEY_FNV_PRIME)
}

/// Case-folded FNV-1a hash of a `CResRef` tileset name (`ModelLoad.AreaKeyTileset`),
/// stopping at NUL or 16 bytes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        true,
))]
pub fn area_key_fold_tileset(resref: &[u8]) -> u64 {
    let limit = if resref.len() < MDL_RESREF_CHARS {
        resref.len()
    } else {
        MDL_RESREF_CHARS
    };
    let mut h = AREA_KEY_FNV_SEED;
    let mut i: usize = 0;
    while i < limit && resref[i] != 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= limit,
                limit <= resref.len(),
                limit <= MDL_RESREF_CHARS,
            ]);
            verus_builtin::decreases(limit - i);
        });
        let c = wave_ascii_lower(resref[i]) as i64;
        h = area_key_fold_i64(h, c);
        i += 1;
    }
    h
}

/// Validate `ModelLoad.OnLoadAreaEnd` preconditions in exact priority order, returning
/// `AREA_KEY_OK (0)` or the specific `AREA_KEY_*` refusal code.
#[inline]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(code =>
    ensures
        code <= AREA_KEY_ATTEN_UNLATCHED,
        code == AREA_KEY_OK ==> (
            load_ok
            && has_area
            && tileset_ok
            && !tile_block_off
            && tile_key_ok
            && (tile_fold_n as i64) == (tile_w as i64) * (tile_h as i64)
            && !obj_block_off
            && (obj_key_ok || static_placeable_count <= 0)
            && (!obj_key_ok || obj_fold_n == static_placeable_count)
            && atten_latched
        ),
))]
pub const fn area_key_validate_end(
    load_ok: bool,
    has_area: bool,
    tileset_ok: bool,
    tile_block_off: bool,
    tile_key_ok: bool,
    tile_fold_n: i32,
    tile_w: i32,
    tile_h: i32,
    obj_block_off: bool,
    obj_key_ok: bool,
    obj_fold_n: i32,
    static_placeable_count: i32,
    atten_latched: bool,
) -> u8 {
    if !load_ok {
        return AREA_KEY_LOAD_FAILED;
    }
    if !has_area {
        return AREA_KEY_NO_AREA;
    }
    if !tileset_ok {
        return AREA_KEY_NO_TILESET;
    }
    if tile_block_off {
        return AREA_KEY_TILE_BLOCK_OFF;
    }
    if !tile_key_ok {
        return AREA_KEY_NO_TILE_KEY;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((tile_w as int) * (tile_h as int) >= i64::MIN as int
            && (tile_w as int) * (tile_h as int) <= i64::MAX as int) by (nonlinear_arith)
            requires i32::MIN as int <= tile_w as int <= i32::MAX as int,
                i32::MIN as int <= tile_h as int <= i32::MAX as int;
    }
    let grid = (tile_w as i64) * (tile_h as i64);
    if (tile_fold_n as i64) != grid {
        return AREA_KEY_TILE_COUNT_MISMATCH;
    }
    if obj_block_off {
        return AREA_KEY_OBJ_BLOCK_OFF;
    }
    if !obj_key_ok && static_placeable_count > 0 {
        return AREA_KEY_NO_OBJ_KEY;
    }
    if obj_key_ok && obj_fold_n != static_placeable_count {
        return AREA_KEY_OBJ_COUNT_MISMATCH;
    }
    if !atten_latched {
        return AREA_KEY_ATTEN_UNLATCHED;
    }
    AREA_KEY_OK
}

// ---- Zero-allocation FIPS 180-4 SHA-256 streamer (for AreaKey) ----

const SHA256_K: [u32; 64] = [
    0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4,
    0xab1c_5ed5, 0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe,
    0x9bdc_06a7, 0xc19b_f174, 0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f,
    0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da, 0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7,
    0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967, 0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc,
    0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85, 0xa2bf_e8a1, 0xa81a_664b,
    0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070, 0x19a4_c116,
    0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
    0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7,
    0xc671_78f2,
];

const SHA256_H0: [u32; 8] = [
    0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a, 0x510e_527f, 0x9b05_688c, 0x1f83_d9ab,
    0x5be0_cd19,
];

struct Sha256Streamer {
    h: [u32; 8],
    buf: [u8; 64],
    len: usize,
    total_bytes: u64,
}

impl Sha256Streamer {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn new() -> Self {
        Self {
            h: SHA256_H0,
            buf: [0u8; 64],
            len: 0,
            total_bytes: 0,
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    fn compress(h: &mut [u32; 8], block: &[u8]) {
        let mut w = [0u32; 64];
        let mut i = 0usize;
        while i < 16 {
            let off = i * 4;
            w[i] = u32::from_be_bytes([block[off], block[off + 1], block[off + 2], block[off + 3]]);
            i += 1;
        }
        while i < 64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
            i += 1;
        }
        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];
        let mut r = 0usize;
        while r < 64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[r])
                .wrapping_add(w[r]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
            r += 1;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn update(&mut self, data: &[u8]) {
        self.total_bytes = self.total_bytes.wrapping_add(data.len() as u64);
        let mut off = 0usize;
        if self.len > 0 {
            let take = (64 - self.len).min(data.len());
            self.buf[self.len..self.len + take].copy_from_slice(&data[..take]);
            self.len += take;
            off += take;
            if self.len == 64 {
                Self::compress(&mut self.h, &self.buf);
                self.len = 0;
            }
        }
        while data.len() - off >= 64 {
            Self::compress(&mut self.h, &data[off..off + 64]);
            off += 64;
        }
        let rem = data.len() - off;
        if rem > 0 {
            self.buf[..rem].copy_from_slice(&data[off..]);
            self.len = rem;
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn finish_u64_le(mut self) -> u64 {
        let bits = self.total_bytes.wrapping_mul(8);
        let padded = if self.len < 56 { 64 } else { 128 };
        let mut last = [0u8; 128];
        if self.len > 0 {
            last[..self.len].copy_from_slice(&self.buf[..self.len]);
        }
        last[self.len] = 0x80;
        last[padded - 8..padded].copy_from_slice(&bits.to_be_bytes());
        Self::compress(&mut self.h, &last[..64]);
        if padded == 128 {
            Self::compress(&mut self.h, &last[64..128]);
        }
        let mut out = [0u8; 8];
        out[0..4].copy_from_slice(&self.h[0].to_be_bytes());
        out[4..8].copy_from_slice(&self.h[1].to_be_bytes());
        u64::from_le_bytes(out)
    }
}

/// Sanitize and quantize one float coordinate for `area_key_fold_placeables`, matching C#
/// `(long)MathF.Round(v / step)` on finite values while preventing UB/drift on NaN/Inf.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn quantize_placeable_float(v: f32, step: f32) -> i64 {
    if !v.is_finite() || !step.is_finite() || step <= 0.0 {
        return 0;
    }
    let scaled = v / step;
    if !scaled.is_finite() {
        return if scaled.is_sign_negative() {
            i64::MIN
        } else {
            i64::MAX
        };
    }
    let rounded = round_ties_even_f32(scaled);
    if !rounded.is_finite() {
        return 0;
    }
    if rounded >= (i64::MAX as f32) {
        i64::MAX
    } else if rounded <= (i64::MIN as f32) {
        i64::MIN
    } else {
        rounded as i64
    }
}

/// Zero-allocation streaming SHA-256 fold of a static-placeable message block
/// (`ModelLoad.FoldPlaceables`).
///
/// Fixes C# issues:
/// - Eliminates the temporary `new byte[4 + count * 50]` heap allocation
/// - Prevents `uint` overflow in `k * stride` and `int` overflow in buffer allocation
/// - Validates `at >= PlainAppearanceAt` and full per-record bounds against `buf.len()`
/// - Sanitizes NaN/Inf floats deterministically
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn area_key_fold_placeables(
    buf: &[u8],
    rec0: u32,
    count: u32,
    stride: u32,
    at: u32,
) -> Option<u64> {
    if at < AREA_KEY_PLAIN_APPEARANCE_AT || stride == 0 {
        return None;
    }
    let ty = (at - AREA_KEY_PLAIN_APPEARANCE_AT) as u64;
    let first = 6u64.checked_add(ty.checked_mul(2)?)?;
    let step = 4u64.checked_add(ty)?;
    let last_float_end = first.checked_add(step.checked_mul(5)?)?.checked_add(4)?;
    let app_end = (at as u64).checked_add(2)?;
    let rec_need = last_float_end.max(app_end);
    if rec_need > stride as u64 {
        return None;
    }
    let total_span = (count as u64).checked_mul(stride as u64)?;
    let end = (rec0 as u64).checked_add(total_span)?;
    if end > buf.len() as u64 {
        return None;
    }
    let mut sha = Sha256Streamer::new();
    sha.update(&count.to_le_bytes());
    let mut k = 0u64;
    while k < count as u64 {
        let rec = (rec0 as u64 + k * stride as u64) as usize;
        let app_off = rec + (at as usize);
        let app = u16::from_le_bytes([buf[app_off], buf[app_off + 1]]);
        sha.update(&app.to_le_bytes());
        let mut j = 0u64;
        while j < 6 {
            let foff = rec + (first + j * step) as usize;
            let raw_f = f32::from_le_bytes([
                buf[foff],
                buf[foff + 1],
                buf[foff + 2],
                buf[foff + 3],
            ]);
            let q = quantize_placeable_float(
                raw_f,
                if j < 3 {
                    AREA_KEY_POS_QUANTUM
                } else {
                    AREA_KEY_ORIENT_QUANTUM
                },
            );
            sha.update(&q.to_le_bytes());
            j += 1;
        }
        k += 1;
    }
    Some(sha.finish_u64_le())
}

/// Zero-allocation final 52-byte SHA-256 area key (`ModelLoad.OnLoadAreaEnd`).
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn area_key_compute_final(
    tileset_fold: u64,
    tile_w: i32,
    tile_h: i32,
    tile_fold: u64,
    obj_fold: u64,
    obj_fold_n: i32,
    area_flags: u32,
    settings_hash: u64,
) -> u64 {
    let mut key_buf = [0u8; 52];
    key_buf[0..8].copy_from_slice(&tileset_fold.to_le_bytes());
    key_buf[8..12].copy_from_slice(&tile_w.to_le_bytes());
    key_buf[12..16].copy_from_slice(&tile_h.to_le_bytes());
    key_buf[16..24].copy_from_slice(&tile_fold.to_le_bytes());
    key_buf[24..32].copy_from_slice(&obj_fold.to_le_bytes());
    key_buf[32..36].copy_from_slice(&obj_fold_n.to_le_bytes());
    key_buf[36..40].copy_from_slice(&area_flags.to_le_bytes());
    key_buf[40..48].copy_from_slice(&settings_hash.to_le_bytes());
    key_buf[48..52].copy_from_slice(&AREA_KEY_VERSION_TAG.to_le_bytes());
    let mut sha = Sha256Streamer::new();
    sha.update(&key_buf);
    sha.finish_u64_le()
}

// ===========================================================================
// 3. ModelVerify (`managed/Alloy/ModelVerify.cs`)
// ===========================================================================

/// Bounded NUL-terminated ASCII name length (`<= MODEL_VERIFY_NAME_CHARS = 64`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    ensures
        n <= MODEL_VERIFY_NAME_CHARS,
        n <= bytes.len(),
        forall|k: int| 0 <= k < n as int ==> bytes@[k] != 0u8,
        (n < bytes.len() && n < MODEL_VERIFY_NAME_CHARS) ==> bytes@[n as int] == 0u8,
))]
pub fn model_verify_name_len(bytes: &[u8]) -> usize {
    let limit = if bytes.len() < MODEL_VERIFY_NAME_CHARS {
        bytes.len()
    } else {
        MODEL_VERIFY_NAME_CHARS
    };
    let mut n: usize = 0;
    while n < limit && bytes[n] != 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n <= limit,
                limit <= bytes.len(),
                limit <= MODEL_VERIFY_NAME_CHARS,
                forall|k: int| 0 <= k < n as int ==> bytes@[k] != 0u8,
            ]);
            verus_builtin::decreases(limit - n);
        });
        n += 1;
    }
    n
}

/// Supermodel chain depth guard (`0 <= depth < MODEL_VERIFY_MAX_CHAIN`), preventing infinite
/// walks on cyclic supermodel graphs (fixes uncapped walk in `ModelVerify.Sample`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (0 <= depth && depth < MODEL_VERIFY_MAX_CHAIN),
))]
pub const fn model_verify_chain_step(depth: i32) -> bool {
    depth >= 0 && depth < MODEL_VERIFY_MAX_CHAIN
}

/// Validate structural vertex/index counts for a model mesh without overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (
            vert_count > 0
            && vert_count <= MODEL_VERIFY_MAX_VERTS
            && idx_count > 0
            && idx_count <= MODEL_VERIFY_MAX_INDICES
            && idx_count % 3 == 0
        ),
))]
pub const fn model_verify_mesh_bounds_ok(vert_count: i32, idx_count: i32) -> bool {
    vert_count > 0
        && vert_count <= MODEL_VERIFY_MAX_VERTS
        && idx_count > 0
        && idx_count <= MODEL_VERIFY_MAX_INDICES
        && idx_count % 3 == 0
}

/// Formally verified structural index-buffer check: verifies `indices.len() % 3 == 0`, every
/// index `< vert_count`, and (when `reject_degenerate` is true) every triangle has 3 distinct vertices.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (
            indices.len() % 3 == 0
            && forall|k: int| 0 <= k < indices.len() as int ==> (indices@[k] as usize) < vert_count
            && (reject_degenerate ==> forall|t: int| 0 <= t < (indices.len() / 3) as int ==> (
                #[trigger] indices@[3 * t] != indices@[3 * t + 1]
                && indices@[3 * t + 1] != indices@[3 * t + 2]
                && indices@[3 * t] != indices@[3 * t + 2]
            ))
        ),
))]
pub fn model_verify_index_bounds_ok(
    indices: &[u16],
    vert_count: usize,
    reject_degenerate: bool,
) -> bool {
    if indices.len() % 3 != 0 || vert_count == 0 {
        return false;
    }
    let tri_count = indices.len() / 3;
    let mut t: usize = 0;
    while t < tri_count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                t <= tri_count,
                tri_count * 3 == indices.len(),
                forall|k: int| 0 <= k < (t * 3) as int ==> (indices@[k] as usize) < vert_count,
                reject_degenerate ==> forall|j: int| 0 <= j < t as int ==> (
                    #[trigger] indices@[3 * j] != indices@[3 * j + 1]
                    && indices@[3 * j + 1] != indices@[3 * j + 2]
                    && indices@[3 * j] != indices@[3 * j + 2]
                ),
            ]);
            verus_builtin::decreases(tri_count - t);
        });
        let base = t * 3;
        let a = indices[base];
        let b = indices[base + 1];
        let c = indices[base + 2];
        if (a as usize) >= vert_count || (b as usize) >= vert_count || (c as usize) >= vert_count {
            return false;
        }
        if reject_degenerate && (a == b || b == c || a == c) {
            return false;
        }
        t += 1;
    }
    true
}

/// NaN/Inf-guarded animation scale comparison (`ModelVerify.One`).
/// Fixes C# bug where `NaN` or `Inf - Inf = NaN` made `MathF.Abs(ms - es) > ...` false and
/// silently reported PASS!
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn model_verify_scale_agrees(cx_scale: f32, eng_scale: f32, eps: f32) -> bool {
    if !cx_scale.is_finite() || !eng_scale.is_finite() || !eps.is_finite() || eps < 0.0 {
        return false;
    }
    let tol = eps * max_f32(1.0, abs_f32(eng_scale));
    abs_f32(cx_scale - eng_scale) <= tol
}

/// Consolidated verdict for `ModelVerify.One`: returns `MODEL_VERIFY_PASS`, `_FAIL_FOUND`,
/// `_FAIL_SCALE`, or `_FAIL_MEMO` with strict NaN/Inf rejection.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn model_verify_eval_lookup(
    mine_ptr: u64,
    eng_ptr: u64,
    mine_scale: f32,
    eng_scale: f32,
    memo_matches_ptr: bool,
    memo_scale: f32,
    eps: f32,
) -> u8 {
    if mine_ptr != eng_ptr {
        return MODEL_VERIFY_FAIL_FOUND;
    }
    if mine_ptr == 0 {
        return MODEL_VERIFY_PASS;
    }
    if !model_verify_scale_agrees(mine_scale, eng_scale, eps) {
        return MODEL_VERIFY_FAIL_SCALE;
    }
    if !memo_matches_ptr || !model_verify_scale_agrees(memo_scale, mine_scale, eps) {
        return MODEL_VERIFY_FAIL_MEMO;
    }
    MODEL_VERIFY_PASS
}

// ===========================================================================
// 4. MeshLod (`managed/Alloy/MeshLod.cs`)
// ===========================================================================

/// Verus-verified LOD tier selection over non-negative integer thresholds (`0 = base`, `1 = mid`, `2 = coarse`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(tier =>
    ensures
        tier == spec_lod_tier(metric, t1, t2),
        tier <= 2u8,
        (t1 == 0 && t2 == 0) ==> tier == 0u8,
))]
pub const fn mesh_lod_tier_u64(metric: u64, t1: u64, t2: u64) -> u8 {
    let t2_eff = if t2 <= t1 { t2 } else { t1 };
    if metric >= t1 {
        0
    } else if metric >= t2_eff {
        1
    } else {
        2
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    /// Formal monotonicity proof: a larger screen/texel metric NEVER selects a coarser LOD tier.
    pub proof fn lemma_mesh_lod_tier_monotone(m_lo: u64, m_hi: u64, t1: u64, t2: u64)
        requires
            m_lo <= m_hi,
        ensures
            spec_lod_tier(m_hi, t1, t2) <= spec_lod_tier(m_lo, t1, t2),
    {
    }
}

/// Checked non-negative triangle tally update (`MeshLod.Drew`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    requires
        cur_tris >= 0,
    ensures
        next >= cur_tris,
))]
pub const fn mesh_lod_drawn_add(cur_tris: i64, indices: i32) -> i64 {
    if indices <= 0 {
        return cur_tris;
    }
    let tris = (indices / 3) as i64;
    if cur_tris > i64::MAX - tris {
        i64::MAX
    } else {
        cur_tris + tris
    }
}

/// NaN/Inf-guarded screen-space LOD picker (`MeshLod.Level`).
/// Fixes C# bug where `NaN` in `r`/`dist`/`scale` bypassed `<= 0` and fell through to LOD 2,
/// and computes the projected pixel diameter in `f64` to avoid premature `f32` overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn mesh_lod_level(r: f32, dist: f32, scale: f32, px1: f32, px2: f32, bias: f32) -> i32 {
    if !r.is_finite() || !dist.is_finite() || !scale.is_finite() {
        return 0;
    }
    if r <= 0.0 || dist <= 0.0 || scale <= 0.0 {
        return 0;
    }
    if !px1.is_finite() || !px2.is_finite() {
        return 0;
    }
    let b = if bias.is_finite() {
        max_f32(bias, 0.01) as f64
    } else {
        1.0
    };
    let px = (2.0 * (r as f64) * (scale as f64) / (dist as f64)) * b;
    if !px.is_finite() {
        return 0;
    }
    let t1 = px1 as f64;
    let t2 = min_f32(px2, px1) as f64;
    if px >= t1 {
        0
    } else if px >= t2 {
        1
    } else {
        2
    }
}

/// Batch LOD selection over arrays of `(radii, dists)` in one Rust call (eliminates per-part P/Invoke chatter).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn mesh_lod_level_batch(
    radii: &[f32],
    dists: &[f32],
    scale: f32,
    px1: f32,
    px2: f32,
    bias: f32,
    out_levels: &mut [u8],
) -> usize {
    let n = radii.len().min(dists.len()).min(out_levels.len());
    let mut i = 0usize;
    while i < n {
        out_levels[i] = mesh_lod_level(radii[i], dists[i], scale, px1, px2, bias) as u8;
        i += 1;
    }
    n
}

/// Shadow-view LOD thresholds (`MeshLod.ShadowThresholds`), NaN/Inf-guarded with `0 <= r2 <= r1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mesh_lod_shadow_thresholds(
    on: bool,
    texel: f32,
    px1: f32,
    px2: f32,
    bias: f32,
) -> MeshLodShadowThreshOut {
    if !on || !(texel > 0.0) || !texel.is_finite() || !px1.is_finite() || !px2.is_finite() {
        return MeshLodShadowThreshOut { r1: 0.0, r2: 0.0 };
    }
    let b = if bias.is_finite() {
        max_f32(bias, 0.01) as f64
    } else {
        1.0
    };
    let k = 2.0 * b / (texel as f64);
    if !(k > 0.0) || !k.is_finite() {
        return MeshLodShadowThreshOut { r1: 0.0, r2: 0.0 };
    }
    let p1 = max_f32(px1, 0.0) as f64;
    let p2 = max_f32(min_f32(px2, px1), 0.0) as f64;
    let r1 = (p1 / k) as f32;
    let r2 = (p2 / k) as f32;
    if !r1.is_finite() || !r2.is_finite() {
        return MeshLodShadowThreshOut { r1: 0.0, r2: 0.0 };
    }
    MeshLodShadowThreshOut {
        r1,
        r2: min_f32(r2, r1),
    }
}

/// NaN-safe shadow-view LOD level (`MeshLod.ShadowLevel`), enforcing `r2 <= r1` monotonicity.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn mesh_lod_shadow_level(q: f32, r1: f32, r2: f32) -> i32 {
    if q.is_nan() || r1.is_nan() || r2.is_nan() {
        return 0;
    }
    let r2_eff = min_f32(r2, r1);
    if q >= r1 {
        0
    } else if q >= r2_eff {
        1
    } else {
        2
    }
}

/// Verus-verified character/player LOD tier resolution (`MeshLod.CharacterLevel`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(tier =>
    ensures
        !is_char ==> tier == world_tier,
        (is_char && !chars_on) ==> tier == 0u8,
        (is_char && is_player && player_full) ==> tier == 0u8,
        (is_char && chars_on && !(is_player && player_full)) ==> tier == char_tier,
))]
pub const fn mesh_lod_resolve_char_tier(
    is_char: bool,
    is_player: bool,
    chars_on: bool,
    player_full: bool,
    world_tier: u8,
    char_tier: u8,
) -> u8 {
    if !is_char {
        world_tier
    } else if !chars_on || (is_player && player_full) {
        0
    } else {
        char_tier
    }
}

/// Verus-verified `CullBox.Max.W` flag bits (`AlloyRenderer.CullBoxFlags`).
/// Characters and the player never carry `CULL_BOX_FLAG_SMALL_PROP`, and `is_player`
/// always implies `CULL_BOX_FLAG_CHARACTER`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(flags =>
    ensures
        is_player ==> flags == (CULL_BOX_FLAG_CHARACTER | CULL_BOX_FLAG_PLAYER),
        (!is_player && is_char) ==> flags == CULL_BOX_FLAG_CHARACTER,
        (!is_player && !is_char && is_small_prop) ==> flags == CULL_BOX_FLAG_SMALL_PROP,
        (!is_player && !is_char && !is_small_prop) ==> flags == 0u32,
        (is_player || is_char) ==> (flags & CULL_BOX_FLAG_SMALL_PROP) == 0u32,
))]
pub const fn mesh_lod_box_flags(is_char: bool, is_player: bool, is_small_prop: bool) -> u32 {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((((2u32 | 4u32) & 1u32) == 0u32) && ((2u32 & 1u32) == 0u32)) by (bit_vector);
    }
    if is_player {
        CULL_BOX_FLAG_CHARACTER | CULL_BOX_FLAG_PLAYER
    } else if is_char {
        CULL_BOX_FLAG_CHARACTER
    } else if is_small_prop {
        CULL_BOX_FLAG_SMALL_PROP
    } else {
        0
    }
}

/// NaN/Inf-guarded character screen-space LOD picker (`MeshLod.CharacterLevel`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
#[allow(clippy::too_many_arguments)]
pub fn mesh_lod_character_level(
    r: f32,
    dist: f32,
    scale: f32,
    chars_on: bool,
    player_full: bool,
    is_player: bool,
    char_px1: f32,
    char_px2: f32,
    bias: f32,
) -> i32 {
    if !chars_on || (player_full && is_player) {
        return 0;
    }
    mesh_lod_level(r, dist, scale, char_px1, char_px2, bias)
}

/// Effective GPU cull LOD thresholds for world and character draws (`MeshLod.CullThresholds`),
/// NaN/Inf-guarded and already divided by `max(bias, 0.01)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn mesh_lod_cull_thresholds(
    on: bool,
    px1: f32,
    px2: f32,
    chars_on: bool,
    player_full: bool,
    char_px1: f32,
    char_px2: f32,
    bias: f32,
) -> MeshLodCullThreshOut {
    let pf = if player_full { 1 } else { 0 };
    if !on {
        return MeshLodCullThreshOut {
            lod_px1: 0.0,
            lod_px2: 0.0,
            char_lod_px1: 0.0,
            char_lod_px2: 0.0,
            player_full: pf,
        };
    }
    let b = if bias.is_finite() {
        max_f32(bias, 0.01) as f64
    } else {
        1.0
    };
    let pair = |p1: f32, p2: f32| -> (f32, f32) {
        if !p1.is_finite() || !p2.is_finite() || !(p1 > 0.0) {
            return (0.0, 0.0);
        }
        let t1 = (p1 as f64 / b) as f32;
        let t2 = (max_f32(min_f32(p2, p1), 0.0) as f64 / b) as f32;
        if !t1.is_finite() || !t2.is_finite() {
            return (0.0, 0.0);
        }
        (t1, min_f32(t2, t1))
    };
    let (lod_px1, lod_px2) = pair(px1, px2);
    let (char_lod_px1, char_lod_px2) = if chars_on {
        pair(char_px1, char_px2)
    } else {
        (0.0, 0.0)
    };
    MeshLodCullThreshOut {
        lod_px1,
        lod_px2,
        char_lod_px1,
        char_lod_px2,
        player_full: pf,
    }
}

// ===========================================================================
// 5. MeshChart.Ledger (`managed/Alloy/MeshChart.Ledger.cs`)
// ===========================================================================

/// Overflow-free exact serialized byte length for a `MeshChart.Ledger` blob.
/// Fixes C# signed `int` overflow in `hdrBytes + nv * 10 + (ni + n1 + n2) * 2`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.is_some() ==> (
            ver >= CHART_LEDGER_MIN_VERSION
            && ver <= CHART_LEDGER_VERSION
            && nv > 0 && nv <= CHART_MAX_VERTS
            && ni >= 0 && ni <= CHART_MAX_INDICES
            && n1 >= 0 && n1 <= ni && n1 % 3 == 0
            && n2 >= 0 && n2 <= ni && n2 % 3 == 0
            && res.unwrap() <= (i32::MAX as u64)
        ),
))]
pub const fn chart_ledger_expected_bytes(
    ver: i32,
    nv: i32,
    ni: i32,
    n1: i32,
    n2: i32,
) -> Option<u64> {
    if ver < CHART_LEDGER_MIN_VERSION || ver > CHART_LEDGER_VERSION {
        return None;
    }
    if nv <= 0 || nv > CHART_MAX_VERTS || ni < 0 || ni > CHART_MAX_INDICES {
        return None;
    }
    if n1 < 0 || n1 > ni || n1 % 3 != 0 || n2 < 0 || n2 > ni || n2 % 3 != 0 {
        return None;
    }
    let hdr = if ver == 2 {
        CHART_HEADER_BYTES_V2 as u64
    } else {
        CHART_HEADER_BYTES as u64
    };
    let vert_bytes = (nv as u64) * 10;
    let idx_bytes = ((ni as u64) + (n1 as u64) + (n2 as u64)) * 2;
    Some(hdr + vert_bytes + idx_bytes)
}

/// Overflow-free byte budget of one share of the chart and bake cache.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(budget =>
    requires
        percent <= 100,
    ensures
        budget >= min_bytes,
))]
pub fn chart_ledger_budget_bytes(total_bytes: i64, percent: u64, min_bytes: u64) -> u64 {
    if total_bytes <= 0 || percent == 0 {
        return min_bytes;
    }
    let tb = total_bytes as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(((tb % 100) as int) * (percent as int) <= 10_000
            && ((tb / 100) as int) * (percent as int) + (((tb % 100) as int) * (percent as int)) / 100 <= (tb as int)) by (nonlinear_arith)
            requires percent <= 100, tb <= (i64::MAX as u64);
    }
    let share = (tb / 100) * percent + ((tb % 100) * percent) / 100;
    if share > min_bytes { share } else { min_bytes }
}

/// What a cache may hold on a disk with `free` bytes left: its `limit`, or less where filling up to that would leave
/// everything else under [`CHART_DISK_RESERVE`]. `held` is what the cache holds now.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <= limit,
        res < limit ==> res == 0 || res + CHART_DISK_RESERVE <= held + free,
))]
pub fn chart_ledger_disk_limit(limit: u64, held: u64, free: u64) -> u64 {
    let all = if held > u64::MAX - free { u64::MAX } else { held + free };
    let room = if all > CHART_DISK_RESERVE { all - CHART_DISK_RESERVE } else { 0 };
    if room < limit { room } else { limit }
}

/// The budgets `(charts, bakes)` of a cache set to `limit` bytes that holds `held`, on a disk with `free` left.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.0 >= CHART_MIN_BUDGET_BYTES,
        res.1 >= BAKE_MIN_BUDGET_BYTES,
))]
pub fn chart_ledger_shares(limit: i64, held: u64, free: u64) -> (u64, u64) {
    let set = if limit > 0 { limit as u64 } else { 0 };
    let limit = chart_ledger_disk_limit(set, held, free) as i64;
    (
        chart_ledger_budget_bytes(limit, CHART_BUDGET_PERCENT, CHART_MIN_BUDGET_BYTES),
        chart_ledger_budget_bytes(limit, 100 - CHART_BUDGET_PERCENT, BAKE_MIN_BUDGET_BYTES),
    )
}

/// What the chart and bake cache holds, as far as is known without listing its folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChartTally {
    pub charts: u64,
    pub bakes: u64,
    /// Unix seconds of the last count of the folder.
    pub counted: i64,
}

pub fn chart_tally_encode(t: &ChartTally) -> [u8; CHART_TALLY_BYTES] {
    let mut b = [0u8; CHART_TALLY_BYTES];
    b[0..4].copy_from_slice(&CHART_TALLY_VERSION.to_le_bytes());
    b[4..12].copy_from_slice(&t.charts.to_le_bytes());
    b[12..20].copy_from_slice(&t.bakes.to_le_bytes());
    b[20..28].copy_from_slice(&t.counted.to_le_bytes());
    b
}

pub fn chart_tally_decode(b: &[u8]) -> Option<ChartTally> {
    if b.len() != CHART_TALLY_BYTES || rd_u32_le(b, 0) != CHART_TALLY_VERSION {
        return None;
    }
    Some(ChartTally {
        charts: rd_u64_le(b, 4),
        bakes: rd_u64_le(b, 12),
        counted: rd_u64_le(b, 20) as i64,
    })
}

/// The `saved` tally with `charts` and `bakes` bytes written since (below zero: deleted). None when the folder has to be
/// counted instead: no tally was saved or it cannot be read, its count is too old, or a share is past its budget.
pub fn chart_tally_add(
    saved: &[u8],
    charts: i64,
    bakes: i64,
    limit: i64,
    free: u64,
    now: i64,
) -> Option<ChartTally> {
    let t = chart_tally_decode(saved)?;
    if t.counted > now || now.saturating_sub(t.counted) > CHART_TALLY_GOOD_SECS {
        return None;
    }
    let t = ChartTally {
        charts: t.charts.saturating_add_signed(charts),
        bakes: t.bakes.saturating_add_signed(bakes),
        counted: t.counted,
    };
    let (may_charts, may_bakes) = chart_ledger_shares(limit, t.charts.saturating_add(t.bakes), free);
    (t.charts <= may_charts && t.bakes <= may_bakes).then_some(t)
}

/// Oldest-first directory pruning plan over `sizes_oldest_first`: returns `(delete_count, remaining_bytes)`.
/// Past the budget it goes on to nine tenths of it: a folder kept exactly at its limit is pruned again for every file
/// that joins it. Proves zero underflow and that a plan which spares a file has reached that target.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.0 <= sizes_oldest_first.len(),
        res.0 == 0 ==> res.1 <= budget,
        (0 < res.0 && res.0 < sizes_oldest_first.len()) ==> res.1 <= budget - budget / 10,
))]
pub fn chart_ledger_prune_plan(sizes_oldest_first: &[u64], budget: u64) -> (usize, u64) {
    let mut sum: u64 = 0;
    let mut i: usize = 0;
    while i < sizes_oldest_first.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= sizes_oldest_first.len(),
                i == 0 ==> sum == 0,
            ]);
            verus_builtin::decreases(sizes_oldest_first.len() - i);
        });
        let s = sizes_oldest_first[i];
        sum = if sum > u64::MAX - s { u64::MAX } else { sum + s };
        i += 1;
    }
    if sum <= budget {
        return (0, sum);
    }
    let target = budget - budget / 10;
    let mut del: usize = 0;
    while del < sizes_oldest_first.len() && sum > target {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                del <= sizes_oldest_first.len(),
                sizes_oldest_first.len() > 0,
                target == budget - budget / 10,
                del == 0 ==> sum > target,
            ]);
            verus_builtin::decreases(sizes_oldest_first.len() - del);
        });
        let s = sizes_oldest_first[del];
        sum = if s <= sum { sum - s } else { 0 };
        del += 1;
    }
    (del, sum)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        off + 4 <= src.len(),
))]
fn rd_u32_le(src: &[u8], off: usize) -> u32 {
    (src[off] as u32)
        | ((src[off + 1] as u32) << 8)
        | ((src[off + 2] as u32) << 16)
        | ((src[off + 3] as u32) << 24)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        off + 2 <= src.len(),
))]
fn rd_u16_le(src: &[u8], off: usize) -> u16 {
    (src[off] as u16) | ((src[off + 1] as u16) << 8)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        off + 8 <= src.len(),
))]
fn rd_u64_le(src: &[u8], off: usize) -> u64 {
    (rd_u32_le(src, off) as u64) | ((rd_u32_le(src, off + 4) as u64) << 32)
}

/// Verus-verified header parser and size validator for `MeshChart.Ledger.Deserialize`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.status == CHART_DESER_OK || out.status == CHART_DESER_VERSION
            || out.status == CHART_DESER_KEY || out.status == CHART_DESER_TRUNCATION,
        out.status == CHART_DESER_OK ==> (
            out.version >= CHART_LEDGER_MIN_VERSION
            && out.version <= CHART_LEDGER_VERSION
            && out.content == expected_content
            && out.in_verts == expected_verts
            && out.in_indices == expected_indices
            && out.out_verts > 0 && out.out_verts <= CHART_MAX_VERTS
            && out.out0_n == expected_indices
            && out.out1_n >= 0 && out.out1_n <= out.out0_n && out.out1_n % 3 == 0
            && out.out2_n >= 0 && out.out2_n <= out.out0_n && out.out2_n % 3 == 0
            && out.w > 0 && out.h > 0
            && out.expected_bytes == (blob.len() as u64)
            && (out.hdr_bytes as usize) <= blob.len()
        ),
))]
pub fn chart_ledger_validate_header(
    blob: &[u8],
    expected_content: u64,
    expected_verts: i32,
    expected_indices: i32,
) -> ChartLedgerHeaderOut {
    let mut out = ChartLedgerHeaderOut {
        status: CHART_DESER_VERSION,
        has_lods: 0,
        _pad0: 0,
        version: 0,
        content: 0,
        expected_bytes: 0,
        hdr_bytes: 0,
        in_verts: 0,
        in_indices: 0,
        out_verts: 0,
        out0_n: 0,
        out1_n: 0,
        out2_n: 0,
        w: 0,
        h: 0,
    };
    if blob.len() < 8 || rd_u32_le(blob, 0) != CHART_LEDGER_MAGIC {
        return out;
    }
    let ver = rd_u32_le(blob, 4) as i32;
    if ver < CHART_LEDGER_MIN_VERSION || ver > CHART_LEDGER_VERSION {
        return out;
    }
    let hdr_bytes = if ver == 2 {
        CHART_HEADER_BYTES_V2
    } else {
        CHART_HEADER_BYTES
    };
    if blob.len() < hdr_bytes {
        out.status = CHART_DESER_TRUNCATION;
        return out;
    }
    let content = rd_u64_le(blob, 8);
    if content != expected_content {
        out.status = CHART_DESER_KEY;
        return out;
    }
    let in_v = rd_u32_le(blob, 16) as i32;
    let in_i = rd_u32_le(blob, 20) as i32;
    let nv = rd_u32_le(blob, 24) as i32;
    let ni = rd_u32_le(blob, 28) as i32;
    let (n1, n2, wh_off) = if ver == 2 {
        (0i32, 0i32, 32usize)
    } else {
        (rd_u32_le(blob, 32) as i32, rd_u32_le(blob, 36) as i32, 40usize)
    };
    let w = rd_u16_le(blob, wh_off);
    let h = rd_u16_le(blob, wh_off + 2);
    if in_v != expected_verts || in_i != expected_indices {
        out.status = CHART_DESER_KEY;
        return out;
    }
    if ni != expected_indices || w == 0 || h == 0 {
        out.status = CHART_DESER_TRUNCATION;
        return out;
    }
    let exp = match chart_ledger_expected_bytes(ver, nv, ni, n1, n2) {
        Some(v) => v,
        None => {
            out.status = CHART_DESER_TRUNCATION;
            return out;
        }
    };
    if (blob.len() as u64) != exp {
        out.status = CHART_DESER_TRUNCATION;
        return out;
    }
    ChartLedgerHeaderOut {
        status: CHART_DESER_OK,
        has_lods: if ver >= CHART_LEDGER_VERSION { 1 } else { 0 },
        _pad0: 0,
        version: ver,
        content,
        expected_bytes: exp,
        hdr_bytes: hdr_bytes as i32,
        in_verts: in_v,
        in_indices: in_i,
        out_verts: nv,
        out0_n: ni,
        out1_n: n1,
        out2_n: n2,
        w,
        h,
    }
}

/// Single-pass binary serializer for `MeshChart.Ledger.Serialize` (no `MemoryStream`/`BinaryWriter`).
/// Returns bytes written, or `0` on invalid counts or insufficient `dst`.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn chart_ledger_serialize(
    content: u64,
    in_verts: i32,
    in_indices: i32,
    out_verts: i32,
    out0_n: i32,
    out1_n: i32,
    out2_n: i32,
    w: u16,
    h: u16,
    xref: &[u16],
    chart_uv: &[f32],
    out0: &[u16],
    out1: &[u16],
    out2: &[u16],
    dst: &mut [u8],
) -> usize {
    let Some(expected) =
        chart_ledger_expected_bytes(CHART_LEDGER_VERSION, out_verts, out0_n, out1_n, out2_n)
    else {
        return 0;
    };
    let need = expected as usize;
    let nv = out_verts as usize;
    let n0 = out0_n as usize;
    let n1 = out1_n as usize;
    let n2 = out2_n as usize;
    if dst.len() < need
        || xref.len() < nv
        || chart_uv.len() < nv * 2
        || out0.len() < n0
        || out1.len() < n1
        || out2.len() < n2
    {
        return 0;
    }
    dst[0..4].copy_from_slice(&CHART_LEDGER_MAGIC.to_le_bytes());
    dst[4..8].copy_from_slice(&CHART_LEDGER_VERSION.to_le_bytes());
    dst[8..16].copy_from_slice(&content.to_le_bytes());
    dst[16..20].copy_from_slice(&in_verts.to_le_bytes());
    dst[20..24].copy_from_slice(&in_indices.to_le_bytes());
    dst[24..28].copy_from_slice(&out_verts.to_le_bytes());
    dst[28..32].copy_from_slice(&out0_n.to_le_bytes());
    dst[32..36].copy_from_slice(&out1_n.to_le_bytes());
    dst[36..40].copy_from_slice(&out2_n.to_le_bytes());
    dst[40..42].copy_from_slice(&w.to_le_bytes());
    dst[42..44].copy_from_slice(&h.to_le_bytes());
    let mut pos = CHART_HEADER_BYTES;
    let mut i = 0usize;
    while i < nv {
        dst[pos..pos + 2].copy_from_slice(&xref[i].to_le_bytes());
        dst[pos + 2..pos + 6].copy_from_slice(&chart_uv[i * 2].to_le_bytes());
        dst[pos + 6..pos + 10].copy_from_slice(&chart_uv[i * 2 + 1].to_le_bytes());
        pos += 10;
        i += 1;
    }
    for &idx in &out0[..n0] {
        dst[pos..pos + 2].copy_from_slice(&idx.to_le_bytes());
        pos += 2;
    }
    for &idx in &out1[..n1] {
        dst[pos..pos + 2].copy_from_slice(&idx.to_le_bytes());
        pos += 2;
    }
    for &idx in &out2[..n2] {
        dst[pos..pos + 2].copy_from_slice(&idx.to_le_bytes());
        pos += 2;
    }
    pos
}

/// Single-pass binary body unpacker & validator for `MeshChart.Ledger.Deserialize`,
/// verifying all `xref < in_verts`, all output indices `< out_verts`, and all chart UVs finite.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn chart_ledger_unpack_body(
    blob: &[u8],
    hdr: &ChartLedgerHeaderOut,
    xref: &mut [u16],
    chart_uv: &mut [f32],
    out0: &mut [u16],
    out1: &mut [u16],
    out2: &mut [u16],
) -> u8 {
    if hdr.status != CHART_DESER_OK {
        return hdr.status;
    }
    if (blob.len() as u64) != hdr.expected_bytes || hdr.hdr_bytes < 0 {
        return CHART_DESER_TRUNCATION;
    }
    let nv = hdr.out_verts as usize;
    let n0 = hdr.out0_n as usize;
    let n1 = hdr.out1_n as usize;
    let n2 = hdr.out2_n as usize;
    let keep_lods = hdr.has_lods != 0;
    if xref.len() < nv || chart_uv.len() < nv * 2 || out0.len() < n0 {
        return CHART_DESER_TRUNCATION;
    }
    if keep_lods && (out1.len() < n1 || out2.len() < n2) {
        return CHART_DESER_TRUNCATION;
    }
    let mut pos = hdr.hdr_bytes as usize;
    let in_verts = hdr.in_verts;
    let mut i = 0usize;
    while i < nv {
        let x = u16::from_le_bytes([blob[pos], blob[pos + 1]]);
        if (x as i32) >= in_verts {
            return CHART_DESER_TRUNCATION;
        }
        let u = f32::from_le_bytes([blob[pos + 2], blob[pos + 3], blob[pos + 4], blob[pos + 5]]);
        let v = f32::from_le_bytes([blob[pos + 6], blob[pos + 7], blob[pos + 8], blob[pos + 9]]);
        if !u.is_finite() || !v.is_finite() {
            return CHART_DESER_TRUNCATION;
        }
        xref[i] = x;
        chart_uv[i * 2] = u;
        chart_uv[i * 2 + 1] = v;
        pos += 10;
        i += 1;
    }
    let mut k = 0usize;
    while k < n0 {
        let x = u16::from_le_bytes([blob[pos], blob[pos + 1]]);
        if (x as usize) >= nv {
            return CHART_DESER_TRUNCATION;
        }
        out0[k] = x;
        pos += 2;
        k += 1;
    }
    if keep_lods {
        let mut a = 0usize;
        while a < n1 {
            let x = u16::from_le_bytes([blob[pos], blob[pos + 1]]);
            if (x as usize) >= nv {
                return CHART_DESER_TRUNCATION;
            }
            out1[a] = x;
            pos += 2;
            a += 1;
        }
        let mut b = 0usize;
        while b < n2 {
            let x = u16::from_le_bytes([blob[pos], blob[pos + 1]]);
            if (x as usize) >= nv {
                return CHART_DESER_TRUNCATION;
            }
            out2[b] = x;
            pos += 2;
            b += 1;
        }
    } else {
        let mut skip = 0usize;
        let total_skip = n1 + n2;
        while skip < total_skip {
            let x = u16::from_le_bytes([blob[pos], blob[pos + 1]]);
            if (x as usize) >= nv {
                return CHART_DESER_TRUNCATION;
            }
            pos += 2;
            skip += 1;
        }
    }
    CHART_DESER_OK
}

// ===========================================================================
// 6. CubeStrip (`managed/Alloy/CubeStrip.cs`)
// ===========================================================================

/// Strip slot index for GL cube face `face` (`[1, 0, 2, 3, 4, 5]`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
    requires
        face < CUBE_STRIP_FACES,
    ensures
        slot < CUBE_STRIP_FACES,
        slot == spec_cube_slot(face),
))]
pub const fn cube_strip_slot(face: usize) -> usize {
    if face == 0 {
        1
    } else if face == 1 {
        0
    } else {
        face
    }
}

/// Quarter turns applied by the engine for GL cube face `face` (`[1, 3, 0, 2, 2, 0]`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(turns =>
    requires
        face < CUBE_STRIP_FACES,
    ensures
        turns < 4,
        turns == spec_cube_turns(face),
))]
pub const fn cube_strip_turns(face: usize) -> u32 {
    if face == 0 {
        1
    } else if face == 1 {
        3
    } else if face == 2 {
        0
    } else if face == 3 || face == 4 {
        2
    } else {
        0
    }
}

/// Inverse quarter-turn count `(4 - turns) & 3` used by `CubeStrip.Place`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(inv =>
    requires
        face < CUBE_STRIP_FACES,
    ensures
        inv < 4,
        ((spec_cube_turns(face) as int) + (inv as int)) % 4 == 0,
))]
pub const fn cube_strip_inv_turns(face: usize) -> u32 {
    let t = cube_strip_turns(face);
    if t == 0 { 0 } else { 4 - t }
}

/// Quarter-turn coordinate mapping for an `n x n` square (`CubeStrip.Rotate`):
/// maps `(x, y)` to `(row, col)` strictly inside `[0, n) x [0, n)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(rc =>
    requires
        n > 0,
        x < n,
        y < n,
    ensures
        rc.0 < n,
        rc.1 < n,
        (turns % 4 == 0) ==> (rc.0 == y && rc.1 == x),
        (turns % 4 == 1) ==> (rc.0 == x && rc.1 == n - 1 - y),
        (turns % 4 == 2) ==> (rc.0 == n - 1 - y && rc.1 == n - 1 - x),
        (turns % 4 == 3) ==> (rc.0 == n - 1 - x && rc.1 == y),
))]
pub const fn cube_strip_rotate_coord(x: usize, y: usize, n: usize, turns: u32) -> (usize, usize) {
    let t = turns % 4;
    if t == 0 {
        (y, x)
    } else if t == 1 {
        (x, n - 1 - y)
    } else if t == 2 {
        (n - 1 - y, n - 1 - x)
    } else {
        (n - 1 - x, y)
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    pub open spec fn spec_rot_coord(x: int, y: int, n: int, turns: int) -> (int, int) {
        let t = turns % 4;
        if t == 0 { (y, x) }
        else if t == 1 { (x, n - 1 - y) }
        else if t == 2 { (n - 1 - y, n - 1 - x) }
        else { (n - 1 - x, y) }
    }

    /// Formal invertibility proof: applying `turns` then `4 - (turns % 4)` restores `(row=y, col=x)`.
    pub proof fn lemma_cube_strip_rotate_inverse(x: int, y: int, n: int, turns: int)
        requires
            n > 0,
            0 <= x < n,
            0 <= y < n,
            0 <= turns < 4,
        ensures
            ({
                let (r1, c1) = spec_rot_coord(x, y, n, turns);
                let inv = if turns == 0 { 0 } else { 4 - turns };
                let (r2, c2) = spec_rot_coord(c1, r1, n, inv);
                r2 == y && c2 == x
            }),
    {
    }
}

/// Checked texel byte offset `(row * n + col) * px` within an `n x n` face (`px` bytes/texel).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(off =>
    requires
        n > 0 && n <= CUBE_STRIP_MAX_EDGE,
        px > 0 && px <= CUBE_STRIP_MAX_PX,
        row < n,
        col < n,
    ensures
        (off as int) + (px as int) <= (n as int) * (n as int) * (px as int),
))]
pub fn cube_strip_texel_offset(row: usize, col: usize, n: usize, px: usize) -> usize {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((n as int) * (n as int) <= (CUBE_STRIP_MAX_EDGE as int) * (CUBE_STRIP_MAX_EDGE as int)
            && (row as int) * (n as int) <= (n as int) * (n as int)
            && (row as int) * (n as int) + (col as int) + 1 <= (n as int) * (n as int)) by (nonlinear_arith)
            requires 0 <= row < n, 0 <= col < n, 1 <= n <= (CUBE_STRIP_MAX_EDGE as int);
        assert(((row as int) * (n as int) + (col as int)) * (px as int) + (px as int)
                == ((row as int) * (n as int) + (col as int) + 1) * (px as int)
            && ((row as int) * (n as int) + (col as int)) * (px as int) <= (n as int) * (n as int) * (px as int)
            && ((row as int) * (n as int) + (col as int) + 1) * (px as int) <= (n as int) * (n as int) * (px as int)) by (nonlinear_arith)
            requires (row as int) * (n as int) + (col as int) + 1 <= (n as int) * (n as int), 1 <= px <= (CUBE_STRIP_MAX_PX as int);
        assert((n as int) * (n as int) * (px as int) <= (u32::MAX as int)) by (nonlinear_arith)
            requires 1 <= n <= (CUBE_STRIP_MAX_EDGE as int), 1 <= px <= (CUBE_STRIP_MAX_PX as int);
    }
    (row * n + col) * px
}

/// Checked byte `(start, len)` of a face's strip slot inside a `6 * n * n * px` vertical strip.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.is_some() ==> (
            face < CUBE_STRIP_FACES
            && n > 0 && n <= CUBE_STRIP_MAX_EDGE
            && px > 0 && px <= CUBE_STRIP_MAX_PX
            && (res.unwrap().0 as int) + (res.unwrap().1 as int) <= 6 * (n as int) * (n as int) * (px as int)
        ),
))]
pub fn cube_strip_place_range(face: usize, n: usize, px: usize) -> Option<(usize, usize)> {
    if face >= CUBE_STRIP_FACES || n == 0 || n > CUBE_STRIP_MAX_EDGE || px == 0 || px > CUBE_STRIP_MAX_PX {
        return None;
    }
    let slot = cube_strip_slot(face);
    let max_face_for_6 = (u32::MAX as usize) / 6;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((n as int) * (n as int) <= (CUBE_STRIP_MAX_EDGE as int) * (CUBE_STRIP_MAX_EDGE as int)) by (nonlinear_arith)
            requires 1 <= n <= (CUBE_STRIP_MAX_EDGE as int);
    }
    let n2 = n * n;
    if n2 > max_face_for_6 / px {
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((n2 as int) * (px as int) <= (max_face_for_6 as int)) by (nonlinear_arith)
            requires n2 <= max_face_for_6 / px, px >= 1;
        assert((slot as int) * ((n2 as int) * (px as int)) + (n2 as int) * (px as int) <= 6 * (n as int) * (n as int) * (px as int)) by (nonlinear_arith)
            requires 0 <= slot < 6, (n2 as int) == (n as int) * (n as int), (n2 as int) >= 0, (px as int) >= 1;
        assert(6 * (max_face_for_6 as int) <= (u32::MAX as int));
    }
    let face_bytes = n2 * px;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((slot as int) * (face_bytes as int) <= (u32::MAX as int)) by (nonlinear_arith)
            requires 0 <= slot < 6, face_bytes <= max_face_for_6, 6 * (max_face_for_6 as int) <= (u32::MAX as int);
    }
    Some((slot * face_bytes, face_bytes))
}

/// Bounds-checked square quarter-turn rotation (`CubeStrip.Rotate`).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn cube_strip_rotate(src: &[u8], n: usize, px: usize, turns: i32, dst: &mut [u8]) -> bool {
    if n == 0 || px == 0 {
        return false;
    }
    let Some(face_bytes) = n.checked_mul(n).and_then(|v| v.checked_mul(px)) else {
        return false;
    };
    if src.len() < face_bytes || dst.len() < face_bytes {
        return false;
    }
    let t = (turns as u32) & 3;
    let mut y = 0usize;
    while y < n {
        let mut x = 0usize;
        while x < n {
            let (row, col) = cube_strip_rotate_coord(x, y, n, t);
            let s = (y * n + x) * px;
            let d = (row * n + col) * px;
            dst[d..d + px].copy_from_slice(&src[s..s + px]);
            x += 1;
        }
        y += 1;
    }
    true
}

/// Bounds-checked face placement into its vertical strip slot (`CubeStrip.Place`).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn cube_strip_place(
    face_src: &[u8],
    n: usize,
    px: usize,
    face_idx: usize,
    strip_dst: &mut [u8],
) -> bool {
    if face_idx >= CUBE_STRIP_FACES || n == 0 || px == 0 {
        return false;
    }
    let Some(face_bytes) = n.checked_mul(n).and_then(|v| v.checked_mul(px)) else {
        return false;
    };
    let slot = cube_strip_slot(face_idx);
    let Some(start) = slot.checked_mul(face_bytes) else {
        return false;
    };
    let Some(end) = start.checked_add(face_bytes) else {
        return false;
    };
    if face_src.len() < face_bytes || strip_dst.len() < end {
        return false;
    }
    let inv = cube_strip_inv_turns(face_idx) as i32;
    cube_strip_rotate(&face_src[..face_bytes], n, px, inv, &mut strip_dst[start..end])
}

/// Single-pass fused cut + quarter-turn rotation directly from sheet `img` into `dst`
/// (`CubeStrip.Cut`), eliminating the intermediate `new byte[n * n * px]` heap allocation.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn cube_strip_cut(
    img: &[u8],
    w: usize,
    slot_h: usize,
    px: usize,
    nx: usize,
    ny: usize,
    cell: usize,
    face_idx: usize,
    dst: &mut [u8],
) -> bool {
    if face_idx >= CUBE_STRIP_FACES
        || w == 0
        || slot_h == 0
        || px == 0
        || nx == 0
        || ny == 0
        || w % nx != 0
        || slot_h % ny != 0
    {
        return false;
    }
    let Some(total_cells) = nx.checked_mul(ny) else {
        return false;
    };
    if cell >= total_cells {
        return false;
    }
    let n = w / nx;
    let cell_h = slot_h / ny;
    if n == 0 || n > cell_h {
        return false;
    }
    let Some(face_bytes) = n.checked_mul(n).and_then(|v| v.checked_mul(px)) else {
        return false;
    };
    if dst.len() < face_bytes {
        return false;
    }
    let slot = cube_strip_slot(face_idx);
    let x0 = (cell % nx) * n;
    let Some(y0) = slot
        .checked_mul(slot_h)
        .and_then(|v| v.checked_add((cell / nx).checked_mul(cell_h)?))
    else {
        return false;
    };
    // Verify the deepest byte accessed in `img`: row `y0 + n - 1`, col `x0 + n - 1`.
    let Some(last_row) = y0.checked_add(n - 1) else {
        return false;
    };
    let Some(last_off) = last_row
        .checked_mul(w)
        .and_then(|v| v.checked_add(x0 + n))
        .and_then(|v| v.checked_mul(px))
    else {
        return false;
    };
    if img.len() < last_off {
        return false;
    }
    let turns = cube_strip_turns(face_idx);
    let mut y = 0usize;
    while y < n {
        let src_row_base = (y0 + y) * w + x0;
        let mut x = 0usize;
        while x < n {
            let (row, col) = cube_strip_rotate_coord(x, y, n, turns);
            let s = (src_row_base + x) * px;
            let d = (row * n + col) * px;
            dst[d..d + px].copy_from_slice(&img[s..s + px]);
            x += 1;
        }
        y += 1;
    }
    true
}

// ===========================================================================
// 7. MovieFrame (`managed/Alloy/MovieFrame.cs`) — GL Rows & I420 Planes
// ===========================================================================

/// Verus-verified GL sub-texture row shape (`MovieRows.Of`), fixing signed `int` overflow in
/// `Pitch` and `RgbaVk`'s `Width * Height * 4`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.ok != 0 ==> (
            width > 0 && width <= MOVIE_MAX_DIM
            && height > 0 && height <= MOVIE_MAX_DIM
            && (align == 1 || align == 2 || align == 4 || align == 8)
            && (out.bpp == 2 || out.bpp == 3 || out.bpp == 4)
            && (out.pitch as int) >= (width as int) * (out.bpp as int)
            && (out.pitch as int) < (width as int) * (out.bpp as int) + (align as int)
            && (out.pitch as int) % (align as int) == 0
            && out.bytes == (out.pitch as i64) * ((height as i64) - 1) + (width as i64) * (out.bpp as i64)
            && out.bytes > 0
            && out.bytes <= (i32::MAX as i64)
            && out.rgba_bytes == (width as i64) * (height as i64) * 4
            && out.rgba_bytes <= (i32::MAX as i64)
        ),
        out.ok == 0 ==> (out.bpp == 0 && out.pitch == 0 && out.bytes == 0 && out.rgba_bytes == 0),
))]
pub fn movie_rows_of(
    selector: i32,
    ext_format: i32,
    width: i32,
    height: i32,
    align: i32,
) -> MovieRowsOut {
    let empty = MovieRowsOut {
        ok: 0,
        _pad0: [0; 3],
        format: 0,
        ty: 0,
        bpp: 0,
        width: 0,
        height: 0,
        align: 0,
        pitch: 0,
        bytes: 0,
        rgba_bytes: 0,
    };
    if width <= 0 || width > MOVIE_MAX_DIM || height <= 0 || height > MOVIE_MAX_DIM {
        return empty;
    }
    if align != 1 && align != 2 && align != 4 && align != 8 {
        return empty;
    }
    let (format, ty, bpp): (u32, u32, i32) = if selector == MOVIE_RGB565_SELECTOR {
        (GL_RGB, GL_UNSIGNED_SHORT_5_6_5, 2)
    } else if selector == 10 || selector == 11 || selector == 16 || selector == 17 {
        return empty;
    } else if ext_format == 0 {
        (GL_RGBA, GL_UNSIGNED_BYTE, 4)
    } else if ext_format == 1 {
        (GL_RGB, GL_UNSIGNED_BYTE, 3)
    } else {
        return empty;
    };
    let row_raw: i32 = width * bpp;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((((row_raw as int) + (align as int) - 1) / (align as int)) * (align as int) >= (row_raw as int)
            && (((row_raw as int) + (align as int) - 1) / (align as int)) * (align as int) < (row_raw as int) + (align as int)) by (nonlinear_arith)
            requires row_raw == width * bpp,
                1 <= width <= MOVIE_MAX_DIM,
                2 <= bpp <= 4,
                align == 1 || align == 2 || align == 4 || align == 8;
    }
    let pitch: i32 = ((row_raw + align - 1) / align) * align;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((pitch as int) >= (row_raw as int)
            && (pitch as int) < (row_raw as int) + (align as int)
            && (pitch as int) % (align as int) == 0) by (nonlinear_arith)
            requires row_raw == width * bpp,
                1 <= width <= MOVIE_MAX_DIM,
                2 <= bpp <= 4,
                align == 1 || align == 2 || align == 4 || align == 8,
                pitch == (((row_raw as int) + (align as int) - 1) / (align as int)) * (align as int);
        assert((pitch as int) * ((height as int) - 1) >= 0
            && (pitch as int) * ((height as int) - 1) + (row_raw as int) > 0
            && (pitch as int) * ((height as int) - 1) + (row_raw as int) <= (i32::MAX as int)) by (nonlinear_arith)
            requires 1 <= height <= MOVIE_MAX_DIM,
                2 <= row_raw <= MOVIE_MAX_DIM * 4,
                row_raw <= pitch <= row_raw + 7;
        assert((width as int) * (height as int) * 4 <= (i32::MAX as int)) by (nonlinear_arith)
            requires 1 <= width <= MOVIE_MAX_DIM,
                1 <= height <= MOVIE_MAX_DIM;
    }
    let bytes: i64 = (pitch as i64) * ((height as i64) - 1) + (row_raw as i64);
    let rgba_bytes: i64 = (width as i64) * (height as i64) * 4;
    MovieRowsOut {
        ok: 1,
        _pad0: [0; 3],
        format,
        ty,
        bpp,
        width,
        height,
        align,
        pitch,
        bytes,
        rgba_bytes,
    }
}

/// Verus-verified I420 planar Y/U/V buffer plane offset, stride, overflow & disjointness validator.
///
/// Formally verifies:
/// - `1 <= width, height <= MOVIE_MAX_DIM` and chroma dims `cw = (width + 1) / 2`, `ch = (height + 1) / 2`
/// - `y_stride >= width`, `u_stride >= cw`, `v_stride >= cw`
/// - Exact GL-style plane byte footprints (`(h - 1) * stride + w`) without `u64` overflow
/// - All three planes fit inside `[0, buf_len)` and are pairwise disjoint!
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.ok != 0 ==> (
            width > 0 && width <= MOVIE_MAX_DIM
            && height > 0 && height <= MOVIE_MAX_DIM
            && (out.chroma_w as int) == ((width as int) + 1) / 2
            && (out.chroma_h as int) == ((height as int) + 1) / 2
            && (y_stride as int) >= (width as int)
            && (u_stride as int) >= (out.chroma_w as int)
            && (v_stride as int) >= (out.chroma_w as int)
            && (y_offset as int) + (out.y_bytes as int) <= (buf_len as int)
            && (u_offset as int) + (out.u_bytes as int) <= (buf_len as int)
            && (v_offset as int) + (out.v_bytes as int) <= (buf_len as int)
            && spec_ranges_disjoint(y_offset as int, out.y_bytes as int, u_offset as int, out.u_bytes as int)
            && spec_ranges_disjoint(y_offset as int, out.y_bytes as int, v_offset as int, out.v_bytes as int)
            && spec_ranges_disjoint(u_offset as int, out.u_bytes as int, v_offset as int, out.v_bytes as int)
            && out.total_bytes == out.y_bytes + out.u_bytes + out.v_bytes
        ),
))]
pub fn movie_i420_validate_planes(
    width: i32,
    height: i32,
    y_stride: u32,
    u_stride: u32,
    v_stride: u32,
    y_offset: u64,
    u_offset: u64,
    v_offset: u64,
    buf_len: u64,
) -> MovieI420LayoutOut {
    let bad = MovieI420LayoutOut {
        ok: 0,
        _pad0: [0; 3],
        chroma_w: 0,
        chroma_h: 0,
        _pad1: 0,
        y_bytes: 0,
        u_bytes: 0,
        v_bytes: 0,
        total_bytes: 0,
    };
    if width <= 0 || width > MOVIE_MAX_DIM || height <= 0 || height > MOVIE_MAX_DIM {
        return bad;
    }
    let w = width as u32;
    let h = height as u32;
    let cw = (w + 1) / 2;
    let ch = (h + 1) / 2;
    let max_stride: u32 = (MOVIE_MAX_DIM as u32) * 4;
    if y_stride < w
        || y_stride > max_stride
        || u_stride < cw
        || u_stride > max_stride
        || v_stride < cw
        || v_stride > max_stride
    {
        return bad;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(((h - 1) as int) * (y_stride as int) + (w as int) <= (u32::MAX as int)
            && ((ch - 1) as int) * (u_stride as int) + (cw as int) <= (u32::MAX as int)
            && ((ch - 1) as int) * (v_stride as int) + (cw as int) <= (u32::MAX as int)) by (nonlinear_arith)
            requires 1 <= w <= (MOVIE_MAX_DIM as u32),
                1 <= h <= (MOVIE_MAX_DIM as u32),
                1 <= cw <= (MOVIE_MAX_DIM as u32),
                1 <= ch <= (MOVIE_MAX_DIM as u32),
                y_stride <= max_stride,
                u_stride <= max_stride,
                v_stride <= max_stride,
                max_stride == (MOVIE_MAX_DIM as u32) * 4;
    }
    let y_bytes = ((h - 1) as u64) * (y_stride as u64) + (w as u64);
    let u_bytes = ((ch - 1) as u64) * (u_stride as u64) + (cw as u64);
    let v_bytes = ((ch - 1) as u64) * (v_stride as u64) + (cw as u64);
    if y_offset > buf_len || y_bytes > buf_len - y_offset {
        return bad;
    }
    if u_offset > buf_len || u_bytes > buf_len - u_offset {
        return bad;
    }
    if v_offset > buf_len || v_bytes > buf_len - v_offset {
        return bad;
    }
    let y_end = y_offset + y_bytes;
    let u_end = u_offset + u_bytes;
    let v_end = v_offset + v_bytes;
    if !(y_end <= u_offset || u_end <= y_offset) {
        return bad;
    }
    if !(y_end <= v_offset || v_end <= y_offset) {
        return bad;
    }
    if !(u_end <= v_offset || v_end <= u_offset) {
        return bad;
    }
    MovieI420LayoutOut {
        ok: 1,
        _pad0: [0; 3],
        chroma_w: cw,
        chroma_h: ch,
        _pad1: 0,
        y_bytes,
        u_bytes,
        v_bytes,
        total_bytes: y_bytes + u_bytes + v_bytes,
    }
}

/// Tightly packed I420 layout helper (Y at 0, U at `w*h`, V at `w*h + cw*ch`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.ok != 0 ==> (
            width > 0 && width <= MOVIE_MAX_DIM
            && height > 0 && height <= MOVIE_MAX_DIM
            && out.total_bytes == out.y_bytes + out.u_bytes + out.v_bytes
        ),
))]
pub fn movie_i420_packed_layout(width: i32, height: i32) -> MovieI420LayoutOut {
    if width <= 0 || width > MOVIE_MAX_DIM || height <= 0 || height > MOVIE_MAX_DIM {
        return MovieI420LayoutOut {
            ok: 0,
            _pad0: [0; 3],
            chroma_w: 0,
            chroma_h: 0,
            _pad1: 0,
            y_bytes: 0,
            u_bytes: 0,
            v_bytes: 0,
            total_bytes: 0,
        };
    }
    let w = width as u32;
    let h = height as u32;
    let cw = (w + 1) / 2;
    let ch = (h + 1) / 2;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((w as int) * (h as int) <= (u32::MAX as int)
            && (cw as int) * (ch as int) <= (u32::MAX as int)) by (nonlinear_arith)
            requires 1 <= w <= (MOVIE_MAX_DIM as u32),
                1 <= h <= (MOVIE_MAX_DIM as u32),
                1 <= cw <= (MOVIE_MAX_DIM as u32),
                1 <= ch <= (MOVIE_MAX_DIM as u32);
    }
    let y_bytes = (w as u64) * (h as u64);
    let c_bytes = (cw as u64) * (ch as u64);
    let total = y_bytes + c_bytes + c_bytes;
    movie_i420_validate_planes(width, height, w, cw, cw, 0, y_bytes, y_bytes + c_bytes, total)
}

/// Fast single-call widening of GL movie rows (RGBA / RGB / RGB565 with arbitrary pitch) to tight RGBA8
/// (`MovieRows.Widen`).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn movie_rows_widen_rgba8(
    bpp: i32,
    width: i32,
    height: i32,
    pitch: i32,
    src: &[u8],
    dst: &mut [u8],
) -> bool {
    if width <= 0 || height <= 0 || pitch <= 0 || (bpp != 2 && bpp != 3 && bpp != 4) {
        return false;
    }
    let w = width as usize;
    let h = height as usize;
    let p = pitch as usize;
    let b = bpp as usize;
    let Some(row_bytes) = w.checked_mul(b) else {
        return false;
    };
    if p < row_bytes {
        return false;
    }
    let Some(src_need) = (h - 1).checked_mul(p).and_then(|v| v.checked_add(row_bytes)) else {
        return false;
    };
    let Some(dst_need) = w.checked_mul(h).and_then(|v| v.checked_mul(4)) else {
        return false;
    };
    if src.len() < src_need || dst.len() < dst_need {
        return false;
    }
    let mut y = 0usize;
    while y < h {
        let srow = &src[y * p..y * p + row_bytes];
        let mut d = y * w * 4;
        if b == 4 {
            let mut x = 0usize;
            while x < w {
                let s = x * 4;
                dst[d] = srow[s];
                dst[d + 1] = srow[s + 1];
                dst[d + 2] = srow[s + 2];
                dst[d + 3] = 255;
                d += 4;
                x += 1;
            }
        } else if b == 3 {
            let mut x = 0usize;
            while x < w {
                let s = x * 3;
                dst[d] = srow[s];
                dst[d + 1] = srow[s + 1];
                dst[d + 2] = srow[s + 2];
                dst[d + 3] = 255;
                d += 4;
                x += 1;
            }
        } else {
            let mut x = 0usize;
            while x < w {
                let s = x * 2;
                let v = (srow[s] as u32) | ((srow[s + 1] as u32) << 8);
                dst[d] = (((v >> 11) * 255) / 31) as u8;
                dst[d + 1] = ((((v >> 5) & 63) * 255) / 63) as u8;
                dst[d + 2] = (((v & 31) * 255) / 31) as u8;
                dst[d + 3] = 255;
                d += 4;
                x += 1;
            }
        }
        y += 1;
    }
    true
}

// ===========================================================================
// 8. FrameDiff (`managed/Alloy/FrameDiff.cs`)
// ===========================================================================

/// Verus-verified trigger gate for `FrameDiff.FrameDiffDump` (overflow-free pass counter).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        (want <= 0 || done) ==> (out.should_dump == 0 && out.pass_count == pass_count && out.done == (if done { 1u8 } else { 0u8 })),
        out.should_dump != 0 ==> (want > 0 && !done && out.done == 1),
))]
pub const fn framediff_step_gate(want: i32, pass_count: i64, done: bool) -> FrameDiffGateOut {
    if want <= 0 || done {
        return FrameDiffGateOut {
            should_dump: 0,
            done: if done { 1 } else { 0 },
            _pad0: [0; 6],
            pass_count,
        };
    }
    let next = if pass_count == i64::MAX {
        i64::MAX
    } else {
        pass_count + 1
    };
    if next < (want as i64) {
        FrameDiffGateOut {
            should_dump: 0,
            done: 0,
            _pad0: [0; 6],
            pass_count: next,
        }
    } else {
        FrameDiffGateOut {
            should_dump: 1,
            done: 1,
            _pad0: [0; 6],
            pass_count: next,
        }
    }
}

/// NaN/Inf-guarded CPU keyhole term evaluation (`FrameDiff.KeyholeTerms`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn framediff_keyhole_terms(
    dia_b: f32,
    min_z: f32,
    cam_dist: f32,
    cam_pitch: f32,
    player_z: f32,
) -> FrameDiffKeyholeTermsOut {
    let depth = cam_dist * 0.5;
    let off = if cam_dist.is_finite() && cam_pitch.is_finite() {
        depth - cam_dist + (90.0 - cam_pitch) / 45.0
    } else {
        f32::NAN
    };
    let roof_z = player_z + 3.0;
    let raw_floor = roof_z - min_z - player_z;
    let floor_term = if raw_floor.is_finite() {
        clamp_f32(raw_floor, 0.0, 1.0)
    } else {
        0.0
    };
    let off_ok = u8::from(off.is_finite() && off < 0.0);
    let floor_ok = u8::from(floor_term.is_finite() && floor_term > 0.0);
    let aperture_ok = u8::from(dia_b.is_finite() && dia_b > 0.0);
    FrameDiffKeyholeTermsOut {
        off,
        floor_term,
        off_ok,
        floor_ok,
        aperture_ok,
        _pad0: 0,
    }
}

/// NaN/Inf-guarded centre-ray AABB slab intersection (`FrameDiff.CentreRayHits`).
/// Fixes C# bug where a single NaN coordinate bypassed the empty-box guard and returned `true` (`t = 0`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn framediff_centre_ray_aabb(
    eye: [f32; 3],
    fwd: [f32; 3],
    bmin: [f32; 3],
    bmax: [f32; 3],
) -> FrameDiffRayHitOut {
    let miss = FrameDiffRayHitOut {
        hit: 0,
        _pad0: [0; 3],
        t: 0.0,
    };
    let mut a = 0usize;
    while a < 3 {
        if !eye[a].is_finite()
            || !fwd[a].is_finite()
            || !bmin[a].is_finite()
            || !bmax[a].is_finite()
        {
            return miss;
        }
        a += 1;
    }
    if !(bmax[0] > bmin[0]) && !(bmax[1] > bmin[1]) && !(bmax[2] > bmin[2]) {
        return miss;
    }
    let mut lo: f32 = 0.0;
    let mut hi: f32 = f32::MAX;
    let mut axis = 0usize;
    while axis < 3 {
        let o = eye[axis];
        let d = fwd[axis];
        let mn = bmin[axis];
        let mx = bmax[axis];
        if abs_f32(d) < 1e-6 {
            if o < mn || o > mx {
                return miss;
            }
            axis += 1;
            continue;
        }
        let mut t0 = (mn - o) / d;
        let mut t1 = (mx - o) / d;
        if !t0.is_finite() || !t1.is_finite() {
            return miss;
        }
        if t0 > t1 {
            let tmp = t0;
            t0 = t1;
            t1 = tmp;
        }
        if t0 > lo {
            lo = t0;
        }
        if t1 < hi {
            hi = t1;
        }
        if lo > hi {
            return miss;
        }
        axis += 1;
    }
    FrameDiffRayHitOut {
        hit: 1,
        _pad0: [0; 3],
        t: lo,
    }
}

/// NaN/Inf and divide-by-zero hardened CPU keyhole probe evaluation (`FrameDiff.KeyholeColumn`).
/// Fixes C# `t == 0` -> `0 / 0 = NaN` in `rad` and `-Inf * 0 = NaN` in `lvl`.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn framediff_keyhole_probe_eval(
    t: f32,
    cam_dist: f32,
    cam_pitch: f32,
    dia_a: f32,
    dia_b: f32,
    eye_z: f32,
    fwd_z: f32,
    player_z: f32,
    dissolve: f32,
) -> FrameDiffKeyholeProbeOut {
    let off = if t.is_finite() && cam_dist.is_finite() && cam_pitch.is_finite() {
        t - cam_dist + (90.0 - cam_pitch) / 45.0
    } else {
        0.0
    };
    let (dlo, dhi) = if dia_a.is_finite() && dia_b.is_finite() {
        (min_f32(dia_a, dia_b), max_f32(dia_a, dia_b))
    } else {
        (0.0, 0.0)
    };
    let rad = if !t.is_finite() || t <= 0.0 {
        if dhi > dlo && dlo > 0.0 {
            dhi
        } else {
            dlo
        }
    } else {
        let raw = (dhi - dlo) * dlo * 12.5 / t + dlo;
        if raw.is_finite() {
            clamp_f32(raw, dlo, dhi)
        } else if raw.is_sign_negative() {
            dlo
        } else {
            dhi
        }
    };
    let world_z = if eye_z.is_finite() && fwd_z.is_finite() && t.is_finite() {
        eye_z + fwd_z * t
    } else {
        0.0
    };
    let raw_ft = world_z - 1.0 - player_z;
    let floor_term = if raw_ft.is_finite() {
        clamp_f32(raw_ft, 0.0, 1.0)
    } else {
        0.0
    };
    let lvl = if floor_term <= 0.0 {
        0.0
    } else {
        let off_term = if off < -1e-6 {
            0.5 / off
        } else if off < 0.0 {
            -500_000.0
        } else {
            0.0
        };
        (1.0 - 0.5 * 0.35 + off_term) * floor_term
    };
    let dis_ok = dissolve.is_finite() && dissolve > 0.0;
    let punch = dis_ok && off < 0.0 && rad > 0.0 && lvl.is_finite() && lvl >= 0.3;
    let verdict = if punch {
        KH_VERDICT_PUNCH
    } else if !dis_ok {
        KH_VERDICT_NOT_ENABLED
    } else if off >= 0.0 {
        KH_VERDICT_OFF_GE_ZERO
    } else if floor_term <= 0.0 {
        KH_VERDICT_FLOOR_CLAMP
    } else {
        KH_VERDICT_LEVEL_LOW
    };
    FrameDiffKeyholeProbeOut {
        off,
        rad,
        world_z,
        floor_term,
        lvl,
        punch: u8::from(punch),
        verdict,
        _pad0: 0,
    }
}

/// Select the `k` smallest finite keys (ascending sorted) from `(keys, indices)` into
/// `(out_indices, out_keys)`, skipping any `NaN`/`Inf` entries so non-finite distances never
/// poison top-K sampling or break sort order.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn framediff_select_top_k(
    keys: &[f32],
    indices: &[i32],
    k: usize,
    out_indices: &mut [i32],
    out_keys: &mut [f32],
) -> usize {
    let cap = k.min(out_indices.len()).min(out_keys.len());
    let len = keys.len().min(indices.len());
    if cap == 0 || len == 0 {
        return 0;
    }
    let mut n = 0usize;
    let mut i = 0usize;
    while i < len {
        let kq = keys[i];
        if !kq.is_finite() {
            i += 1;
            continue;
        }
        let idx = indices[i];
        if n < cap {
            out_indices[n] = idx;
            out_keys[n] = kq;
            n += 1;
        } else {
            let mut worst = 0usize;
            let mut q = 1usize;
            while q < cap {
                if out_keys[q] > out_keys[worst] {
                    worst = q;
                }
                q += 1;
            }
            if kq < out_keys[worst] {
                out_indices[worst] = idx;
                out_keys[worst] = kq;
            }
        }
        i += 1;
    }
    let mut a = 1usize;
    while a < n {
        let pi = out_indices[a];
        let pk = out_keys[a];
        let mut b = a;
        while b > 0 && out_keys[b - 1] > pk {
            out_indices[b] = out_indices[b - 1];
            out_keys[b] = out_keys[b - 1];
            b -= 1;
        }
        out_indices[b] = pi;
        out_keys[b] = pk;
        a += 1;
    }
    n
}

/// NaN/Inf-guarded frame-diff comparison metrics (`max_abs`, `mean_abs`, `rmse`, `nan_count`)
/// over two equal-length float buffers.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn framediff_compare_metrics(a: &[f32], b: &[f32]) -> FrameDiffMetricsOut {
    let n = a.len().min(b.len());
    let mut valid_count: u64 = 0;
    let mut nan_count: u64 = 0;
    let mut max_abs: f64 = 0.0;
    let mut sum_abs: f64 = 0.0;
    let mut sum_sq: f64 = 0.0;
    let mut i = 0usize;
    while i < n {
        let va = a[i];
        let vb = b[i];
        if !va.is_finite() || !vb.is_finite() {
            nan_count += 1;
            i += 1;
            continue;
        }
        let d = (va as f64) - (vb as f64);
        let ad = if d < 0.0 { -d } else { d };
        if ad > max_abs {
            max_abs = ad;
        }
        sum_abs += ad;
        sum_sq += ad * ad;
        valid_count += 1;
        i += 1;
    }
    let (mean_abs, rmse) = if valid_count == 0 {
        (0.0f32, 0.0f32)
    } else {
        let denom = valid_count as f64;
        ((sum_abs / denom) as f32, sqrt_f64(sum_sq / denom) as f32)
    };
    FrameDiffMetricsOut {
        valid_count,
        nan_count,
        max_abs: max_abs as f32,
        mean_abs,
        rmse,
        _pad0: 0,
    }
}
