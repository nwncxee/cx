//! Verus-verified `OwnedTextures` & `VkTextures` residency, budget, retire, drip/eviction,
//! transcode scheduling, and cell-packing invariants.
//!
//! Formally verifies:
//! - Non-negative byte-budget accounting (`0 <= idle <= total <= peak <= MAX_BUDGET_BYTES`)
//!   without `i64` overflow across replace, discard, mark-idle, un-idle, and high-water checks
//! - Ownership & retire discipline (borrowed textures never minted as owned; never double-retiring
//!   an already-idle or absent entry; engine-held names never driver-deleted by Alloy)
//! - Defer-ring slot safety (`write_slot < 4`, `due_slot < 4`, `due_slot != write_slot`)
//! - Eviction & transcode drip budget termination and anti-starvation monotonicity
//! - `VkTextures` synthetic name range, handle bijection, 16-byte level alignment, format/sampler
//!   classification, and overflow/OOB-free uncompressed cell packing

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::{
    BCN_FAIL_CAP, BORROW_KINDS, BudgetTransitionOut, CELL_MASK, CENSUS_SETTLE_FRAMES, DEFER_FRAMES,
    DEFER_RING_LEN, DeferRingSlotsOut, FNV1A_BASIS, FNV1A_PRIME, GL_CLAMP_TO_EDGE, GL_LINEAR,
    GL_LINEAR_MIPMAP_LINEAR, GL_LINEAR_MIPMAP_NEAREST, GL_NEAREST_MIPMAP_LINEAR,
    GL_NEAREST_MIPMAP_NEAREST, MAX_BUDGET_BYTES, MAX_CELLS, MAX_STALE_DRAIN_PER_FRAME,
    MAX_TEX_SIDE, MAX_WARM_CELLS, ONE_MIB, OwnedRetireActionOut, PackCheckOut, TRANS_PIXEL_CAP,
    TRANS_QUEUE_CAP, TRANSCODE_FLOOR, TranscodeDripStepOut, VK_FILTER_LINEAR, VK_FILTER_NEAREST,
    VK_FIRST_NAME, VK_FMT_BC1, VK_FMT_BC1A, VK_FMT_BC2, VK_FMT_BC3, VK_FMT_BC4, VK_FMT_BC4S,
    VK_FMT_BC5, VK_FMT_BC5S, VK_FMT_BC6S, VK_FMT_BC6U, VK_FMT_BC7, VK_FMT_R8, VK_FMT_RG8,
    VK_FMT_RGBA8, VK_FMT_UNKNOWN, VK_HANDLE_BIT, VK_LEVEL_ALIGN, VK_MAX_NAME, VK_MIP_LINEAR,
    VK_MIP_NEAREST, VK_MIP_NONE, VK_WRAP_CLAMP, VK_WRAP_REPEAT, VkSamplerDescPod,
};

#[cfg(verus_keep_ghost)]
use super::types::{spec_budget_wf, spec_clamp_budget, spec_max_i64, spec_min_i64};

// ===========================================================================
// 1. Byte-Budget Accounting (Verus-Verified)
// ===========================================================================

/// Clamp an untrusted byte measurement into `[0, MAX_BUDGET_BYTES]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r <= MAX_BUDGET_BYTES,
        r as int == spec_clamp_budget(bytes as int),
))]
pub const fn budget_clamp_bytes(bytes: i64) -> i64 {
    if bytes <= 0 {
        0
    } else if bytes > MAX_BUDGET_BYTES {
        MAX_BUDGET_BYTES
    } else {
        bytes
    }
}

/// Update `(total, peak, idle)` when adopting `new_bytes` under a content key (optionally
/// replacing an existing entry of `old_bytes`).
///
/// Formally preserves `0 <= idle <= total <= peak <= MAX_BUDGET_BYTES` without `i64` overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        spec_budget_wf(total, peak, idle),
    ensures
        spec_budget_wf(out.total_bytes, out.peak_bytes, out.idle_bytes),
        out.peak_bytes >= peak,
        out.peak_bytes >= out.total_bytes,
))]
pub const fn budget_on_replace(
    total: i64,
    peak: i64,
    idle: i64,
    had_old: bool,
    old_bytes: i64,
    old_was_idle: bool,
    new_bytes: i64,
    preserve_idle: bool,
) -> BudgetTransitionOut {
    let nb = budget_clamp_bytes(new_bytes);
    let ob = if had_old { budget_clamp_bytes(old_bytes) } else { 0 };

    // Remove old entry from total (saturating at 0).
    let base_total = if ob >= total { 0 } else { total - ob };
    // Add new entry to total (clamped at MAX_BUDGET_BYTES; base_total + nb <= 2 * MAX_BUDGET_BYTES < i64::MAX).
    let sum_total = base_total + nb;
    let next_total = if sum_total > MAX_BUDGET_BYTES {
        MAX_BUDGET_BYTES
    } else {
        sum_total
    };

    // Update idle bytes: remove old idle contribution if present, add new if preserving idle state.
    let base_idle = if had_old && old_was_idle {
        if ob >= idle { 0 } else { idle - ob }
    } else {
        idle
    };
    let raw_idle = if had_old && old_was_idle && preserve_idle {
        base_idle + nb
    } else {
        base_idle
    };
    let next_idle = if raw_idle > next_total {
        next_total
    } else {
        raw_idle
    };

    let next_peak = if next_total > peak { next_total } else { peak };

    BudgetTransitionOut {
        total_bytes: next_total,
        peak_bytes: next_peak,
        idle_bytes: next_idle,
    }
}

/// Update `(total, peak, idle)` when discarding a resource of `entry_bytes`.
///
/// Fixes C# `Retire()` bug where discarding an already-idle entry failed to subtract `entry_bytes`
/// from `_idleBytes`. Preserves `0 <= idle <= total <= peak <= MAX_BUDGET_BYTES`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        spec_budget_wf(total, peak, idle),
    ensures
        spec_budget_wf(out.total_bytes, out.peak_bytes, out.idle_bytes),
        out.total_bytes <= total,
        out.idle_bytes <= idle,
        out.peak_bytes == peak,
))]
pub const fn budget_on_discard(
    total: i64,
    peak: i64,
    idle: i64,
    entry_bytes: i64,
    was_idle: bool,
) -> BudgetTransitionOut {
    let eb = budget_clamp_bytes(entry_bytes);
    let next_total = if eb >= total { 0 } else { total - eb };
    let dec_idle = if was_idle {
        if eb >= idle { 0 } else { idle - eb }
    } else {
        idle
    };
    let next_idle = if dec_idle > next_total {
        next_total
    } else {
        dec_idle
    };
    BudgetTransitionOut {
        total_bytes: next_total,
        peak_bytes: peak,
        idle_bytes: next_idle,
    }
}

/// Update `idle` when an active resource transitions to idle.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_budget_wf(total, peak, idle),
    ensures
        idle <= r <= total,
        spec_budget_wf(total, peak, r),
))]
pub const fn budget_on_mark_idle(total: i64, peak: i64, idle: i64, entry_bytes: i64) -> i64 {
    let _ = peak;
    let eb = budget_clamp_bytes(entry_bytes);
    let sum = idle + eb;
    if sum > total { total } else { sum }
}

/// Update `idle` when an idle resource is resurrected (warm hand-back or still-referenced un-idle).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_budget_wf(total, peak, idle),
    ensures
        0 <= r <= idle,
        spec_budget_wf(total, peak, r),
))]
pub const fn budget_on_unidle(total: i64, peak: i64, idle: i64, entry_bytes: i64) -> i64 {
    let _ = (total, peak);
    let eb = budget_clamp_bytes(entry_bytes);
    if eb >= idle { 0 } else { idle - eb }
}

/// Whether current resident bytes exceed the last logged high-water mark by more than 1 MiB.
/// Overflow-free for all `i64`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= total <= MAX_BUDGET_BYTES,
        0 <= logged_peak <= MAX_BUDGET_BYTES,
    ensures
        r == ((total as int) > (logged_peak as int) + (ONE_MIB as int)),
))]
pub const fn budget_should_log_high_water(total: i64, logged_peak: i64) -> bool {
    total > logged_peak + ONE_MIB
}

// ===========================================================================
// 2. Ownership, Retire & Defer-Ring Invariants (Verus-Verified)
// ===========================================================================

/// Whether an engine texture id is valid (`> 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (tid > 0),
))]
pub const fn owned_is_valid_tid(tid: i32) -> bool {
    tid > 0
}

/// Whether Alloy may mint a bindless handle on `tid`: requires `tid > 0`, and when `armed` is true
/// strictly requires `is_owned && !is_borrowed`. Formally guarantees a borrowed texture is never
/// minted as owned.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        tid <= 0 ==> !r,
        armed && is_borrowed ==> !r,
        armed && !is_owned ==> !r,
        r == (tid > 0 && (!armed || (is_owned && !is_borrowed))),
))]
pub const fn owned_can_mint_handle(tid: i32, armed: bool, is_owned: bool, is_borrowed: bool) -> bool {
    tid > 0 && (!armed || (is_owned && !is_borrowed))
}

/// Decide the exact state transition when the engine deletes `name` under either cache mode
/// (`FilterRetire`, `cache_mode == true`) or immediate retire mode (`Retire`, `cache_mode == false`).
///
/// Proves:
/// - Never keeps AND passes the same name to the driver (`keep_name != pass_to_driver`).
/// - Never double-retires an already-idle entry in cache mode (`cache_mode && already_idle ==> mark_idle == 0`).
/// - Never discards or marks idle when the resource is absent (`!in_res ==> mark_idle == 0 && discard_res == 0`).
/// - In immediate mode, when the engine deletes our own name (`same_name`), `forget_only == 1` and
///   Alloy never queues a duplicate driver delete (`discard_res == 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.keep_name <= 1 && out.pass_to_driver <= 1,
        out.mark_idle <= 1 && out.discard_res <= 1 && out.forget_only <= 1,
        out.queue_handle_drop <= 1 && out.queue_vk_forget <= 1,
        out.keep_name + out.pass_to_driver == 1,
        !cache_mode ==> out.keep_name == 0 && out.mark_idle == 0,
        !in_res ==> out.mark_idle == 0 && out.discard_res == 0 && out.forget_only == 0,
        cache_mode && already_idle ==> out.mark_idle == 0,
        !(out.discard_res == 1 && out.forget_only == 1),
        !(out.mark_idle == 1 && out.discard_res == 1),
        (!cache_mode && in_index && in_res && same_name) ==> (out.forget_only == 1 && out.discard_res == 0),
        (!cache_mode && in_index && in_res && !same_name) ==> (out.discard_res == 1 && out.forget_only == 0),
))]
pub const fn owned_retire_action(
    cache_mode: bool,
    is_owned_name: bool,
    was_engine_held: bool,
    in_index: bool,
    in_res: bool,
    already_idle: bool,
    same_name: bool,
    on_vulkan: bool,
) -> OwnedRetireActionOut {
    if cache_mode {
        let keep = if is_owned_name { 1 } else { 0 };
        let pass = if is_owned_name { 0 } else { 1 };
        let vk_forget = if !is_owned_name && was_engine_held && on_vulkan { 1 } else { 0 };
        let mark_idle = if in_index && in_res && !already_idle { 1 } else { 0 };
        OwnedRetireActionOut {
            keep_name: keep,
            pass_to_driver: pass,
            mark_idle,
            discard_res: 0,
            forget_only: 0,
            queue_handle_drop: mark_idle,
            queue_vk_forget: vk_forget,
            _pad0: 0,
        }
    } else {
        let has_res = in_index && in_res;
        let forget_only = if has_res && same_name { 1 } else { 0 };
        let discard_res = if has_res && !same_name { 1 } else { 0 };
        let vk_forget = if on_vulkan && ((has_res && same_name) || was_engine_held) {
            1
        } else {
            0
        };
        OwnedRetireActionOut {
            keep_name: 0,
            pass_to_driver: 1,
            mark_idle: 0,
            discard_res,
            forget_only,
            queue_handle_drop: 0,
            queue_vk_forget: vk_forget,
            _pad0: 0,
        }
    }
}

/// Compute the write slot and due slot in the 4-bucket defer ring (`DEFER_FRAMES = 3`).
///
/// Fixes C# signed `_drainSeq++ % _deferred.Length` negative-index wraparound bug.
/// Formally proves `write_slot < 4`, `due_slot < 4`, and `due_slot != write_slot`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        (out.write_slot as usize) < DEFER_RING_LEN,
        (out.due_slot as usize) < DEFER_RING_LEN,
        out.due_slot != out.write_slot,
))]
pub const fn owned_defer_ring_slots(drain_seq: u64) -> DeferRingSlotsOut {
    let len = DEFER_RING_LEN as u64;
    let defer = DEFER_FRAMES as u64;
    let write_slot = (drain_seq % len) as u32;
    let due_slot = (((write_slot as u64) + len - defer) % len) as u32;
    DeferRingSlotsOut { write_slot, due_slot }
}

// ===========================================================================
// 3. Eviction, Transcode Drip, Census & PLT Policy (Verus-Verified)
// ===========================================================================

/// Whether an eviction sweep should evict the next oldest idle candidate.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        remaining == 0 ==> !r,
        !flush_all && total_bytes <= budget_bytes ==> !r,
        r == (remaining > 0 && (flush_all || total_bytes > budget_bytes)),
))]
pub const fn evict_should_continue(
    flush_all: bool,
    total_bytes: i64,
    budget_bytes: i64,
    remaining: usize,
) -> bool {
    remaining > 0 && (flush_all || total_bytes > budget_bytes)
}

/// Whether an uncompressed upload is eligible to enqueue for BCn transcoding.
/// Overflow-free in `i64` for all `pixel_bytes` and `add_bytes`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (w < TRANSCODE_FLOOR || h < TRANSCODE_FLOOR) ==> !r,
        in_flight >= TRANS_QUEUE_CAP ==> !r,
        (add_bytes <= 0 || add_bytes > TRANS_PIXEL_CAP) ==> !r,
        (pixel_bytes < 0 || pixel_bytes > TRANS_PIXEL_CAP) ==> !r,
        r ==> (
            w >= TRANSCODE_FLOOR
            && h >= TRANSCODE_FLOOR
            && in_flight < TRANS_QUEUE_CAP
            && 0 <= pixel_bytes
            && 0 < add_bytes
            && (pixel_bytes as int) + (add_bytes as int) <= (TRANS_PIXEL_CAP as int)
        ),
))]
pub const fn transcode_can_enqueue(
    w: i32,
    h: i32,
    in_flight: i32,
    pixel_bytes: i64,
    add_bytes: i64,
) -> bool {
    if w < TRANSCODE_FLOOR || h < TRANSCODE_FLOOR {
        return false;
    }
    if in_flight < 0 || in_flight >= TRANS_QUEUE_CAP {
        return false;
    }
    if pixel_bytes < 0 || pixel_bytes > TRANS_PIXEL_CAP {
        return false;
    }
    if add_bytes <= 0 || add_bytes > TRANS_PIXEL_CAP {
        return false;
    }
    pixel_bytes <= TRANS_PIXEL_CAP - add_bytes
}

/// Evaluate one dequeued finished transcode job against the per-frame upload budget.
///
/// Fixes C# transcode starvation bug: stale jobs (from evicted/re-uploaded textures or context
/// loss) do NOT consume live GPU upload budget (`spent`), while a hard per-frame stale cap
/// (`MAX_STALE_DRAIN_PER_FRAME = 64`) guarantees strict bounded termination.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        spent >= 0,
        stale >= 0,
        spent < i32::MAX,
        stale < i32::MAX,
    ensures
        out.should_continue <= 1 && out.charge_upload <= 1,
        is_live ==> (out.charge_upload == 1 && out.new_spent == spent + 1 && out.new_stale == stale),
        !is_live ==> (out.charge_upload == 0 && out.new_spent == spent && out.new_stale == stale + 1),
        (out.new_spent as int) + (out.new_stale as int) == (spent as int) + (stale as int) + 1,
        out.should_continue == 1 ==> (out.new_spent < budget && out.new_stale < MAX_STALE_DRAIN_PER_FRAME),
))]
pub const fn transcode_drip_step(
    spent: i32,
    budget: i32,
    stale: i32,
    is_live: bool,
) -> TranscodeDripStepOut {
    let (charge_upload, new_spent, new_stale) = if is_live {
        (1u8, spent + 1, stale)
    } else {
        (0u8, spent, stale + 1)
    };
    let should_continue = if new_spent < budget && new_stale < MAX_STALE_DRAIN_PER_FRAME {
        1u8
    } else {
        0u8
    };
    TranscodeDripStepOut {
        should_continue,
        charge_upload,
        _pad0: 0,
        _pad1: 0,
        new_spent,
        new_stale,
    }
}

/// Record one BCn upload refusal; returns `(new_fails, should_disable_bcn)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        bcn_fails >= 0,
    ensures
        r.0 >= bcn_fails,
        r.0 <= BCN_FAIL_CAP || r.0 == bcn_fails,
        r.1 == (r.0 >= BCN_FAIL_CAP),
))]
pub const fn transcode_on_fail(bcn_fails: i32) -> (i32, bool) {
    let next = if bcn_fails >= BCN_FAIL_CAP {
        bcn_fails
    } else {
        bcn_fails + 1
    };
    (next, next >= BCN_FAIL_CAP)
}

/// Whether the area upload census window has been quiet for `CENSUS_SETTLE_FRAMES`.
/// Overflow-free via `i64` difference.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        reported ==> !r,
        (raw as int) + (bcn as int) <= 0 ==> !r,
        r == (!reported
            && (raw as int) + (bcn as int) > 0
            && (drip_frame as int) - (last_upload as int) >= (CENSUS_SETTLE_FRAMES as int)),
))]
pub const fn census_should_settle(
    reported: bool,
    raw: i32,
    bcn: i32,
    drip_frame: i32,
    last_upload: i32,
) -> bool {
    if reported {
        return false;
    }
    let total: i64 = (raw as i64) + (bcn as i64);
    if total <= 0 {
        return false;
    }
    (drip_frame as i64) - (last_upload as i64) >= (CENSUS_SETTLE_FRAMES as i64)
}

/// Step PLT re-clear counters when `g_bGeneratePLTOnGPU` was found non-zero:
/// returns `(new_forced, new_diag_left, should_log)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        forced >= 0,
        forced < i64::MAX,
        diag_left >= 0,
    ensures
        r.0 == forced + 1,
        r.2 ==> (forced > 0 && diag_left > 0 && r.1 == diag_left - 1),
        !r.2 ==> r.1 == diag_left,
        r.1 >= 0,
))]
pub const fn plt_reclear_step(forced: i64, diag_left: i32) -> (i64, i32, bool) {
    let next_forced = forced + 1;
    if forced > 0 && diag_left > 0 {
        (next_forced, diag_left - 1, true)
    } else {
        (next_forced, diag_left, false)
    }
}

/// Validate borrow kind index is in `0..BORROW_KINDS`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < BORROW_KINDS,
        (kind as usize) < BORROW_KINDS ==> r == (kind as usize),
        (kind as usize) >= BORROW_KINDS ==> r == 0,
))]
pub const fn borrow_kind_index(kind: u8) -> usize {
    if (kind as usize) < BORROW_KINDS {
        kind as usize
    } else {
        0
    }
}

// ===========================================================================
// 4. Content Key Hashing & Grid Cell Validation
// ===========================================================================

/// 64-bit FNV-1a over ASCII-lowercased `name` (stopping at first NUL byte if any) and optional
/// PLT `schemes`, placing `cell & CELL_MASK` in the low 16 bits. Exact match with
/// `OwnedTextures.Key` and `OwnedTextures.PlainKey`.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn content_key_fnv1a(name: &[u8], schemes: &[i32], cell: u32) -> u64 {
    let mut h = FNV1A_BASIS;
    for &b in name {
        if b == 0 {
            break;
        }
        let mut c = b as u32;
        if c.wrapping_sub(b'A' as u32) < 26 {
            c += 32;
        }
        h = (h ^ (c as u64)).wrapping_mul(FNV1A_PRIME);
    }
    let n = schemes.len() as i16 as i32 as u32;
    h = (h ^ (n as u64)).wrapping_mul(FNV1A_PRIME);
    for &s in schemes {
        h = (h ^ ((s as u32) as u64)).wrapping_mul(FNV1A_PRIME);
    }
    (h & !CELL_MASK) | ((cell as u64) & CELL_MASK)
}

/// Validate `(nx, ny, cell)` for an atlas texture grid without signed 32-bit overflow.
///
/// Fixes C# `int n = b.NumX * b.NumY` accepting negative `nx < 0 && ny < 0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> (
            nx > 0 && ny > 0
            && (nx as int) * (ny as int) <= (MAX_CELLS as int)
            && 0 <= cell
            && (cell as int) < (nx as int) * (ny as int)
        ),
))]
pub fn validate_grid_cell(nx: i32, ny: i32, cell: i32) -> bool {
    if nx <= 0 || ny <= 0 || cell < 0 {
        return false;
    }
    if nx > MAX_CELLS || ny > MAX_CELLS {
        return false;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(nx as int, ny as int, MAX_CELLS as int, MAX_CELLS as int);
    }
    let n: i64 = (nx as i64) * (ny as i64);
    n <= (MAX_CELLS as i64) && (cell as i64) < n
}

/// Validate warm-cache cell count `(nx, ny)` against `MAX_WARM_CELLS` (`4096`).
/// Returns the exact cell count in `1..=MAX_WARM_CELLS`, or `0` if invalid.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r <= MAX_WARM_CELLS,
        r > 0 ==> (nx > 0 && ny > 0 && (r as int) == (nx as int) * (ny as int)),
))]
pub fn validate_warm_cells(nx: i32, ny: i32) -> i32 {
    if nx <= 0 || ny <= 0 || nx > MAX_WARM_CELLS || ny > MAX_WARM_CELLS {
        return 0;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(nx as int, ny as int, MAX_WARM_CELLS as int, MAX_WARM_CELLS as int);
    }
    let n: i64 = (nx as i64) * (ny as i64);
    if n > (MAX_WARM_CELLS as i64) {
        0
    } else {
        n as i32
    }
}

// ===========================================================================
// 5. VkTextures Name Allocation, Handle Bijection, Alignment & Packing
// ===========================================================================

/// Advance the synthetic Vulkan texture name generator strictly within `[VK_FIRST_NAME, VK_MAX_NAME]`.
/// Guarantees a name never wraps to `0` or into the engine GL range (`< VK_FIRST_NAME`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        VK_FIRST_NAME <= r <= VK_MAX_NAME,
        (VK_FIRST_NAME - 1 <= cur && cur < VK_MAX_NAME) ==> r == cur + 1,
))]
pub const fn vk_next_name(cur: u32) -> u32 {
    if cur < VK_FIRST_NAME - 1 {
        VK_FIRST_NAME
    } else if cur < VK_MAX_NAME {
        cur + 1
    } else {
        VK_FIRST_NAME
    }
}

/// Whether `gl` is a synthetic world texture name (`>= VK_FIRST_NAME`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (gl >= VK_FIRST_NAME),
))]
pub const fn vk_is_world_name(gl: u32) -> bool {
    gl >= VK_FIRST_NAME
}

/// Encode a Vulkan-owned texture name into a 64-bit record-table handle (`0 -> 0`, else `VK_HANDLE_BIT | gl`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        gl == 0 ==> r == 0,
        gl > 0 ==> r == VK_HANDLE_BIT + (gl as u64),
))]
pub const fn vk_handle_of(gl: u32) -> u64 {
    if gl == 0 {
        0
    } else {
        VK_HANDLE_BIT + (gl as u64)
    }
}

/// Decode a record-table handle back to its Vulkan texture name (`0` if the Vulkan bit is clear).
/// Proven exact inverse of `vk_handle_of` for all `gl: u32`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        handle < VK_HANDLE_BIT ==> r == 0,
        handle >= VK_HANDLE_BIT && handle - VK_HANDLE_BIT <= u32::MAX as u64 ==>
            r as u64 == handle - VK_HANDLE_BIT,
))]
pub const fn vk_gl_of_handle(handle: u64) -> u32 {
    if handle < VK_HANDLE_BIT {
        0
    } else {
        (handle - VK_HANDLE_BIT) as u32
    }
}

/// Align a mip-level byte size up to `VK_LEVEL_ALIGN` (`16`) bytes without overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= n <= MAX_BUDGET_BYTES,
    ensures
        r >= n,
        r < n + VK_LEVEL_ALIGN,
        r % VK_LEVEL_ALIGN == 0,
))]
pub const fn vk_align_level(n: i64) -> i64 {
    ((n + VK_LEVEL_ALIGN - 1) / VK_LEVEL_ALIGN) * VK_LEVEL_ALIGN
}

/// Map a GL compressed internal format token to our ABI format code (`VK_FMT_*`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= VK_FMT_BC7,
        gl == 0x83F0 ==> r == VK_FMT_BC1,
        gl == 0x83F3 ==> r == VK_FMT_BC3,
        gl == 0x8DBD ==> r == VK_FMT_BC5,
        gl == 0x8E8C ==> r == VK_FMT_BC7,
        gl == 0x9274 ==> r == VK_FMT_UNKNOWN,
))]
pub const fn vk_compressed_format(gl: u32) -> u8 {
    match gl {
        0x83F0 => VK_FMT_BC1,
        0x83F1 => VK_FMT_BC1A,
        0x83F2 => VK_FMT_BC2,
        0x83F3 => VK_FMT_BC3,
        0x8DBB => VK_FMT_BC4,
        0x8DBC => VK_FMT_BC4S,
        0x8DBD => VK_FMT_BC5,
        0x8DBE => VK_FMT_BC5S,
        0x8E8F => VK_FMT_BC6U,
        0x8E8E => VK_FMT_BC6S,
        0x8E8C => VK_FMT_BC7,
        _ => VK_FMT_UNKNOWN,
    }
}

/// Translate GL filter/wrap enums into `VkSamplerDescPod` (`VkTextures.Sampler`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn vk_translate_sampler(
    min: i32,
    mag: i32,
    wrap_s: i32,
    wrap_t: i32,
    aniso: f32,
) -> VkSamplerDescPod {
    let min_f = if min == GL_LINEAR || min == GL_LINEAR_MIPMAP_LINEAR || min == GL_LINEAR_MIPMAP_NEAREST {
        VK_FILTER_LINEAR
    } else {
        VK_FILTER_NEAREST
    };
    let mag_f = if mag == GL_LINEAR || mag == GL_LINEAR_MIPMAP_LINEAR || mag == GL_LINEAR_MIPMAP_NEAREST {
        VK_FILTER_LINEAR
    } else {
        VK_FILTER_NEAREST
    };
    let mip = if min == GL_LINEAR_MIPMAP_LINEAR || min == GL_NEAREST_MIPMAP_LINEAR {
        VK_MIP_LINEAR
    } else if min == GL_NEAREST_MIPMAP_NEAREST || min == GL_LINEAR_MIPMAP_NEAREST {
        VK_MIP_NEAREST
    } else {
        VK_MIP_NONE
    };
    let ws = if wrap_s == GL_CLAMP_TO_EDGE {
        VK_WRAP_CLAMP
    } else {
        VK_WRAP_REPEAT
    };
    let wt = if wrap_t == GL_CLAMP_TO_EDGE {
        VK_WRAP_CLAMP
    } else {
        VK_WRAP_REPEAT
    };
    VkSamplerDescPod {
        aniso,
        min: min_f,
        mag: mag_f,
        mip,
        wrap_s: ws,
        wrap_t: wt,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Output bytes per texel and Vulkan format code for `VkTextures.PackStride`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 == 1 || r.0 == 2 || r.0 == 4,
        r.0 == 1 ==> r.1 == VK_FMT_R8,
        r.0 == 2 ==> r.1 == VK_FMT_RG8,
        r.0 == 4 ==> r.1 == VK_FMT_RGBA8,
))]
pub const fn vk_pack_stride(channels: i32, nibbles: bool) -> (u8, u8) {
    if channels == 1 {
        (1, VK_FMT_R8)
    } else if channels == 2 && !nibbles {
        (2, VK_FMT_RG8)
    } else {
        (4, VK_FMT_RGBA8)
    }
}

/// Validate all dimensions, coordinates, strides, and buffer lengths for `VkTextures.PackInto` / `Pack`.
///
/// Formally prevents integer overflow and OOB reads/writes on corrupt or oversized sheets.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.out_px == 1 || out.out_px == 2 || out.out_px == 4,
        out.ok <= 1,
        out.ok == 1 ==> (
            1 <= channels && channels <= 4
            && 1 <= w && w <= MAX_TEX_SIDE
            && 1 <= h && h <= MAX_TEX_SIDE
            && 0 <= x0 && 0 <= y0
            && (x0 as int) + (w as int) <= (row_pixels as int)
            && (y0 as int) + (h as int) <= (MAX_TEX_SIDE as int)
            && (row_pixels as int) <= (MAX_TEX_SIDE as int)
            && out.dst_bytes > 0
            && (out.dst_bytes as int) == (w as int) * (h as int) * (out.out_px as int)
            && (out.dst_bytes as usize) <= dst_len
            && out.src_min_bytes > 0
            && (out.src_min_bytes as int) == ((y0 as int) + (h as int)) * (row_pixels as int) * (channels as int)
            && (!has_src || (out.src_min_bytes as usize) <= src_len)
        ),
))]
#[allow(clippy::too_many_arguments)]
pub fn vk_validate_pack(
    row_pixels: i32,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    channels: i32,
    nibbles: bool,
    has_src: bool,
    src_len: usize,
    dst_len: usize,
) -> PackCheckOut {
    let (out_px, vk_fmt) = vk_pack_stride(channels, nibbles);
    if channels < 1 || channels > 4 {
        return PackCheckOut { dst_bytes: 0, src_min_bytes: 0, ok: 0, out_px, vk_fmt, _pad0: 0 };
    }
    if w <= 0 || h <= 0 || w > MAX_TEX_SIDE || h > MAX_TEX_SIDE {
        return PackCheckOut { dst_bytes: 0, src_min_bytes: 0, ok: 0, out_px, vk_fmt, _pad0: 0 };
    }
    if x0 < 0 || y0 < 0 || row_pixels <= 0 || row_pixels > MAX_TEX_SIDE {
        return PackCheckOut { dst_bytes: 0, src_min_bytes: 0, ok: 0, out_px, vk_fmt, _pad0: 0 };
    }
    let end_x: i64 = (x0 as i64) + (w as i64);
    let end_y: i64 = (y0 as i64) + (h as i64);
    if end_x > (row_pixels as i64) || end_y > (MAX_TEX_SIDE as i64) {
        return PackCheckOut { dst_bytes: 0, src_min_bytes: 0, ok: 0, out_px, vk_fmt, _pad0: 0 };
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(w as int, h as int, MAX_TEX_SIDE as int, MAX_TEX_SIDE as int);
        lemma_mul_bound_i64(end_y as int, row_pixels as int, MAX_TEX_SIDE as int, MAX_TEX_SIDE as int);
    }
    let wh: i64 = (w as i64) * (h as i64);
    let src_px: i64 = end_y * (row_pixels as i64);
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(wh as int, out_px as int, 268_435_456, 4);
        lemma_mul_bound_i64(src_px as int, channels as int, 268_435_456, 4);
    }
    let dst_bytes_64: i64 = wh * (out_px as i64);
    let src_min_64: i64 = src_px * (channels as i64);
    if dst_bytes_64 <= 0 || dst_bytes_64 > (i32::MAX as i64) || (dst_bytes_64 as usize) > dst_len {
        return PackCheckOut { dst_bytes: 0, src_min_bytes: 0, ok: 0, out_px, vk_fmt, _pad0: 0 };
    }
    if src_min_64 <= 0 || src_min_64 > (i32::MAX as i64) || (has_src && (src_min_64 as usize) > src_len) {
        return PackCheckOut { dst_bytes: 0, src_min_bytes: 0, ok: 0, out_px, vk_fmt, _pad0: 0 };
    }
    PackCheckOut {
        dst_bytes: dst_bytes_64 as i32,
        src_min_bytes: src_min_64 as i32,
        ok: 1,
        out_px,
        vk_fmt,
        _pad0: 0,
    }
}

/// Zero-allocation uncompressed cell packer (`VkTextures.PackInto`), guarded by `vk_validate_pack`.
/// Returns `VK_FMT_*` on success, or `VK_FMT_UNKNOWN` if validation fails.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
#[allow(clippy::too_many_arguments)]
pub fn vk_pack_cell(
    src: &[u8],
    row_pixels: i32,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    channels: i32,
    nibbles: bool,
    dst: &mut [u8],
) -> u8 {
    let chk = vk_validate_pack(
        row_pixels,
        x0,
        y0,
        w,
        h,
        channels,
        nibbles,
        true,
        src.len(),
        dst.len(),
    );
    if chk.ok == 0 {
        return VK_FMT_UNKNOWN;
    }
    let ch = channels as usize;
    let out_px = chk.out_px as usize;
    let rp = row_pixels as usize;
    let x0u = x0 as usize;
    let y0u = y0 as usize;
    let wu = w as usize;
    let hu = h as usize;
    let mut y = 0usize;
    while y < hu {
        let mut at = ((y0u + y) * rp + x0u) * ch;
        let mut o = y * wu * out_px;
        let mut x = 0usize;
        while x < wu {
            match ch {
                1 => {
                    dst[o] = src[at];
                }
                2 if !nibbles => {
                    dst[o] = src[at];
                    dst[o + 1] = src[at + 1];
                }
                3 => {
                    dst[o] = src[at];
                    dst[o + 1] = src[at + 1];
                    dst[o + 2] = src[at + 2];
                    dst[o + 3] = 255;
                }
                4 => {
                    dst[o] = src[at];
                    dst[o + 1] = src[at + 1];
                    dst[o + 2] = src[at + 2];
                    dst[o + 3] = src[at + 3];
                }
                _ => {
                    // 4_4_4_4: native-endian u16, R in high nibble down to A in low nibble.
                    let v = (src[at] as u32) | ((src[at + 1] as u32) << 8);
                    dst[o] = (((v >> 12) & 15) * 17) as u8;
                    dst[o + 1] = (((v >> 8) & 15) * 17) as u8;
                    dst[o + 2] = (((v >> 4) & 15) * 17) as u8;
                    dst[o + 3] = ((v & 15) * 17) as u8;
                }
            }
            o += out_px;
            at += ch;
            x += 1;
        }
        y += 1;
    }
    chk.vk_fmt
}

/// Whether a `VkTextures` entry is eligible for idle VRAM eviction.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (has_image && drawn_frame < idle_before && ref_count == 1),
))]
pub const fn vk_evict_eligible(
    has_image: bool,
    drawn_frame: i64,
    idle_before: i64,
    ref_count: i32,
) -> bool {
    has_image && drawn_frame < idle_before && ref_count == 1
}

/// Whether a parked `VkTextures` entry is due for restore on `frame`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (wanted && frame >= retry_at),
))]
pub const fn vk_retry_due(wanted: bool, frame: i64, retry_at: i64) -> bool {
    wanted && frame >= retry_at
}

// Pure spec helper lemmas (ensures nonlinear products stay strictly bounded in Verus).
#[cfg(verus_keep_ghost)]
verus! {
    pub proof fn lemma_mul_bound_i64(a: int, b: int, ma: int, mb: int)
        requires
            1 <= a <= ma,
            1 <= b <= mb,
        ensures
            1 <= a * b,
            a * b <= ma * mb,
    {
        assert(1 <= a * b && a * b <= ma * mb) by (nonlinear_arith)
            requires
                1 <= a <= ma,
                1 <= b <= mb;
    }

    proof fn lemma_budget_helpers_coherent(a: int, b: int)
        ensures
            spec_max_i64(a, b) >= a && spec_max_i64(a, b) >= b,
            spec_min_i64(a, b) <= a && spec_min_i64(a, b) <= b,
    {}
}
