//! Verus-verified Pass & Pool CPU tails (`CullPass`, `CasterPass.Stage`, `StageResources`, `StagePool`).
//!
//! Formally verifies:
//! - HLOD chunk-tag bit encoding/decoding bijectivity & finite normal float invariant
//! - `CullPass` record packing, overflow-free buffer byte sizing, and `ceil(n / workgroup)` dispatch groups
//! - `CasterPass.Stage` batch-idle predicate, dynamic-source copy/audit bounds, incremental budget guards,
//!   and bounded 8-probe texture-mask census table
//! - `StageResources` resref/gap/unit/token/identifier/extent/mip/byte-budget bounds
//! - `StagePool` chunk clamping (`<= MaxChunks`), overflow-free chunk partitioning, and capacity growth

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::alloy::pass::lighting::{
    CASTER_ALL_FACES, caster_faces_of, caster_in_fit,
};
use crate::math::sqrt_f32;

use super::types::*;

// ===========================================================================
// 1. CullPass (Verus-Verified Integer/Bit Core + NaN-Guarded Frustum Math)
// ===========================================================================

/// Encode 4x4 tile chunk coords (`cx, cy` clamped to `[-128, 127]`) and `mode` (`1` = member,
/// `2` = proxy; `0` or out-of-range -> `0`) into IEEE-754 `f32` bits in `[1.0, 1.03125)` (or `0`).
/// Fixes C# `CullPass.EncodeHlod` where unvalidated `mode >= 3` or out-of-range `cx`/`cy` aliased.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bits =>
    ensures
        (mode != CULL_HLOD_MEMBER && mode != CULL_HLOD_PROXY) ==> bits == 0u32,
        (mode == CULL_HLOD_MEMBER || mode == CULL_HLOD_PROXY) ==> (
            bits >= CULL_HLOD_EXP_BITS && bits < 0x3f84_0000u32
        ),
        (CULL_HLOD_COORD_MIN <= cx && cx <= CULL_HLOD_COORD_MAX
            && CULL_HLOD_COORD_MIN <= cy && cy <= CULL_HLOD_COORD_MAX
            && (mode == CULL_HLOD_MEMBER || mode == CULL_HLOD_PROXY))
            ==> bits == (CULL_HLOD_EXP_BITS | ((mode as u32) << 16u32) | (((cy + 128) as u32) << 8u32) | ((cx + 128) as u32)),
))]
pub fn cull_encode_hlod_bits(cx: i32, cy: i32, mode: i32) -> u32 {
    if mode != CULL_HLOD_MEMBER && mode != CULL_HLOD_PROXY {
        return 0u32;
    }
    let ccx = if cx < CULL_HLOD_COORD_MIN {
        CULL_HLOD_COORD_MIN
    } else if cx > CULL_HLOD_COORD_MAX {
        CULL_HLOD_COORD_MAX
    } else {
        cx
    };
    let ccy = if cy < CULL_HLOD_COORD_MIN {
        CULL_HLOD_COORD_MIN
    } else if cy > CULL_HLOD_COORD_MAX {
        CULL_HLOD_COORD_MAX
    } else {
        cy
    };
    let bx: u32 = (ccx + 128) as u32;
    let by: u32 = (ccy + 128) as u32;
    let bm: u32 = mode as u32;
    let bits: u32 = CULL_HLOD_EXP_BITS | (bm << 16u32) | (by << 8u32) | bx;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(bx <= 255u32 && by <= 255u32 && (bm == 1u32 || bm == 2u32));
        assert(
            (0x3f80_0000u32 | (bm << 16u32) | (by << 8u32) | bx) >= 0x3f80_0000u32
            && (0x3f80_0000u32 | (bm << 16u32) | (by << 8u32) | bx) < 0x3f84_0000u32
        ) by(bit_vector)
            requires bx <= 255u32, by <= 255u32, (bm == 1u32 || bm == 2u32);
    }
    bits
}

/// Decode IEEE-754 bits previously produced by `cull_encode_hlod_bits`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(dec =>
    ensures
        dec.mode == CULL_HLOD_NONE || dec.mode == CULL_HLOD_MEMBER || dec.mode == CULL_HLOD_PROXY,
        dec.mode == CULL_HLOD_NONE ==> (dec.cx == 0 && dec.cy == 0),
        (((bits >> 16u32) & 3u32) == 1u32 || ((bits >> 16u32) & 3u32) == 2u32) ==> (
            dec.mode == (((bits >> 16u32) & 3u32) as i32)
            && dec.cx == ((bits & 0xffu32) as i32) - 128
            && dec.cy == (((bits >> 8u32) & 0xffu32) as i32) - 128
        ),
        dec.mode != CULL_HLOD_NONE ==> (
            CULL_HLOD_COORD_MIN <= dec.cx && dec.cx <= CULL_HLOD_COORD_MAX
            && CULL_HLOD_COORD_MIN <= dec.cy && dec.cy <= CULL_HLOD_COORD_MAX
        ),
))]
pub fn cull_decode_hlod_bits(bits: u32) -> HlodDecoded {
    let m: u32 = (bits >> 16u32) & 3u32;
    if m != 1u32 && m != 2u32 {
        return HlodDecoded {
            cx: 0,
            cy: 0,
            mode: CULL_HLOD_NONE,
        };
    }
    let bx: u32 = bits & 0xffu32;
    let by: u32 = (bits >> 8u32) & 0xffu32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((bits & 0xffu32) <= 255u32) by(bit_vector);
        assert(((bits >> 8u32) & 0xffu32) <= 255u32) by(bit_vector);
    }
    HlodDecoded {
        cx: (bx as i32) - 128,
        cy: (by as i32) - 128,
        mode: m as i32,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cull_encode_hlod(cx: i32, cy: i32, mode: i32) -> f32 {
    f32::from_bits(cull_encode_hlod_bits(cx, cy, mode))
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cull_decode_hlod(w: f32) -> HlodDecoded {
    cull_decode_hlod_bits(w.to_bits())
}

/// Pack one `CullPass` source draw record (`CullPass.Pack`), clamping negative counts/offsets to 0
/// and converting 2-byte index byte offsets into element indices without signed wraparound.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        idx_count < 0 ==> r.index_count == 0u32,
        byte_off < 0 ==> r.first_index == 0u32,
        idx_count1 < 0 ==> r.index_count1 == 0u32,
        byte_off1 < 0 ==> r.first_index1 == 0u32,
        idx_count2 < 0 ==> r.index_count2 == 0u32,
        byte_off2 < 0 ==> r.first_index2 == 0u32,
        (byte_off >= 0 && (byte_off / 2) <= u32::MAX as i64) ==> r.first_index == (byte_off / 2) as u32,
))]
pub const fn cull_pack_src_rec(
    idx_count: i32,
    byte_off: i64,
    base_vertex: i32,
    slot: i32,
    batch: i32,
    batch_start: i32,
    idx_count1: i32,
    byte_off1: i64,
    idx_count2: i32,
    byte_off2: i64,
) -> CullSrcRecPod {
    let elem0 = if byte_off <= 0 {
        0u32
    } else {
        let h = byte_off / 2;
        if h > u32::MAX as i64 { u32::MAX } else { h as u32 }
    };
    let elem1 = if byte_off1 <= 0 {
        0u32
    } else {
        let h = byte_off1 / 2;
        if h > u32::MAX as i64 { u32::MAX } else { h as u32 }
    };
    let elem2 = if byte_off2 <= 0 {
        0u32
    } else {
        let h = byte_off2 / 2;
        if h > u32::MAX as i64 { u32::MAX } else { h as u32 }
    };
    CullSrcRecPod {
        index_count: if idx_count > 0 { idx_count as u32 } else { 0u32 },
        first_index: elem0,
        base_vertex: if base_vertex > 0 { base_vertex as u32 } else { 0u32 },
        slot: if slot > 0 { slot as u32 } else { 0u32 },
        batch: if batch > 0 { batch as u32 } else { 0u32 },
        out_base: if batch_start > 0 { batch_start as u32 } else { 0u32 },
        index_count1: if idx_count1 > 0 { idx_count1 as u32 } else { 0u32 },
        first_index1: elem1,
        index_count2: if idx_count2 > 0 { idx_count2 as u32 } else { 0u32 },
        first_index2: elem2,
    }
}

/// Overflow-free 1D compute dispatch workgroup count `ceil(draw_n / group_size)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(g =>
    ensures
        (draw_n == 0 || group_size == 0) ==> g == 0u32,
        (draw_n > 0 && group_size > 0) ==> (
            (g as int) == spec_ceil_div_u64(draw_n as int, group_size as int)
            && (g as int) * (group_size as int) >= (draw_n as int)
            && ((g as int) - 1) * (group_size as int) < (draw_n as int)
        ),
))]
pub fn cull_dispatch_groups(draw_n: u32, group_size: u32) -> u32 {
    if draw_n == 0 || group_size == 0 {
        return 0u32;
    }
    let n64: u64 = draw_n as u64;
    let gs64: u64 = group_size as u64;
    let q: u64 = (n64 + gs64 - 1u64) / gs64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(q <= n64) by(nonlinear_arith)
            requires n64 >= 1u64, gs64 >= 1u64, q == ((n64 as int) + (gs64 as int) - 1int) / (gs64 as int);
        assert(q * gs64 >= n64 && (q - 1u64) * gs64 < n64) by(nonlinear_arith)
            requires n64 >= 1u64, gs64 >= 1u64, q == ((n64 as int) + (gs64 as int) - 1int) / (gs64 as int);
    }
    q as u32
}

/// Overflow-free GPU buffer byte sizes for `CullPass` SSBOs (`Src`, `Cmd`, `Slot`, `Key`, `Rej`,
/// `Cnt`, `Sph`, `Box`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        s.src_bytes == (draw_n as u64) * CULL_SRC_BYTES,
        s.cmd_bytes == (draw_n as u64) * CULL_CMD_BYTES,
        s.slot_bytes == (draw_n as u64) * 4u64,
        s.key_bytes == (draw_n as u64) * 4u64,
        s.rej_bytes == (draw_n as u64) * 4u64,
        s.cnt_bytes == (group_count as u64) * 4u64,
        s.sph_bytes == (sphere_slots as u64) * 16u64,
        s.box_bytes == (sphere_slots as u64) * 32u64,
))]
pub fn cull_buffer_sizes(draw_n: u32, group_count: u32, sphere_slots: u32) -> CullBufferSizes {
    let d: u64 = draw_n as u64;
    let g: u64 = group_count as u64;
    let sp: u64 = sphere_slots as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(d * CULL_SRC_BYTES <= u64::MAX) by(nonlinear_arith) requires d <= u32::MAX as u64;
        assert(d * CULL_CMD_BYTES <= u64::MAX) by(nonlinear_arith) requires d <= u32::MAX as u64;
        assert(d * 4u64 <= u64::MAX) by(nonlinear_arith) requires d <= u32::MAX as u64;
        assert(g * 4u64 <= u64::MAX) by(nonlinear_arith) requires g <= u32::MAX as u64;
        assert(sp * 32u64 <= u64::MAX) by(nonlinear_arith) requires sp <= u32::MAX as u64;
    }
    CullBufferSizes {
        src_bytes: d * CULL_SRC_BYTES,
        cmd_bytes: d * CULL_CMD_BYTES,
        slot_bytes: d * 4u64,
        key_bytes: d * 4u64,
        rej_bytes: d * 4u64,
        cnt_bytes: g * 4u64,
        sph_bytes: sp * 16u64,
        box_bytes: sp * 32u64,
    }
}

/// Extract 6 normalized Gribb-Hartmann frustum planes from a row-major `view * proj` matrix
/// (`CullPass.Planes`). Degenerate or non-finite planes fall back to keep-everything `(0, 0, 1, +inf)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cull_extract_frustum_planes(vp: &[f32; 16]) -> [CullPlanePod; 6] {
    let mut out = [CullPlanePod {
        nx: 0.0,
        ny: 0.0,
        nz: 1.0,
        offset: f32::INFINITY,
    }; 6];
    let mut i = 0usize;
    while i < 6 {
        let c = i >> 1;
        let s = if (i & 1) == 0 { 1.0f32 } else { -1.0f32 };
        let x = vp[3] + s * vp[c];
        let y = vp[7] + s * vp[4 + c];
        let z = vp[11] + s * vp[8 + c];
        let w = vp[15] + s * vp[12 + c];
        let len_sq = x * x + y * y + z * z;
        if len_sq.is_finite() && len_sq > 0.0 && w.is_finite() {
            let len = sqrt_f32(len_sq);
            if len > 1e-12 && len.is_finite() {
                let inv = 1.0 / len;
                out[i] = CullPlanePod {
                    nx: x * inv,
                    ny: y * inv,
                    nz: z * inv,
                    offset: w * inv,
                };
            }
        }
        i += 1;
    }
    out
}

/// Conservative sphere-vs-6-plane frustum test. Non-finite inputs return `true` (never silently cull).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cull_sphere_in_frustum(
    planes: &[CullPlanePod; 6],
    cx: f32,
    cy: f32,
    cz: f32,
    r: f32,
) -> bool {
    if !cx.is_finite() || !cy.is_finite() || !cz.is_finite() || !r.is_finite() || r >= 1e29 {
        return true;
    }
    let rr = if r < 0.0 { 0.0 } else { r };
    let mut i = 0usize;
    while i < 6 {
        let p = planes[i];
        let dist = p.nx * cx + p.ny * cy + p.nz * cz + p.offset;
        if dist < -rr {
            return false;
        }
        i += 1;
    }
    true
}

/// Conservative AABB-vs-6-plane frustum test (positive-vertex rule).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cull_aabb_in_frustum(planes: &[CullPlanePod; 6], lo: [f32; 3], hi: [f32; 3]) -> bool {
    if !lo[0].is_finite()
        || !lo[1].is_finite()
        || !lo[2].is_finite()
        || !hi[0].is_finite()
        || !hi[1].is_finite()
        || !hi[2].is_finite()
        || lo[0] > hi[0]
        || lo[1] > hi[1]
        || lo[2] > hi[2]
    {
        return true;
    }
    let mut i = 0usize;
    while i < 6 {
        let p = planes[i];
        let px = if p.nx > 0.0 { hi[0] } else { lo[0] };
        let py = if p.ny > 0.0 { hi[1] } else { lo[1] };
        let pz = if p.nz > 0.0 { hi[2] } else { lo[2] };
        let dist = p.nx * px + p.ny * py + p.nz * pz + p.offset;
        if dist < 0.0 {
            return false;
        }
        i += 1;
    }
    true
}

// ===========================================================================
// 2. CasterPass.Stage (Verus-Verified Staging, Dynamic Copy/Audit & Batched Events)
// ===========================================================================

/// Per-batch set-occupancy skip predicate (`CasterPass.BatchIdle`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idle =>
    ensures
        sets_mask == CASTER_STAGE_SET_DYNAMIC_BIT ==> (idle <==> dyn_n == 0),
        sets_mask == CASTER_STAGE_SET_STATIC_BIT ==> (idle <==> dyn_n >= group_len),
        (sets_mask != CASTER_STAGE_SET_DYNAMIC_BIT && sets_mask != CASTER_STAGE_SET_STATIC_BIT) ==> !idle,
))]
pub const fn caster_stage_batch_idle(dyn_n: i32, group_len: i32, sets_mask: i32) -> bool {
    if sets_mask == CASTER_STAGE_SET_DYNAMIC_BIT {
        dyn_n == 0
    } else if sets_mask == CASTER_STAGE_SET_STATIC_BIT {
        dyn_n >= group_len
    } else {
        false
    }
}

/// Whether the dynamic source copy is worth publishing (`0 < m <= max_dyn && 2 * m <= total_staged`).
/// Fixes C# `m * 2 > _gN` signed 32-bit overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(use_dyn =>
    ensures
        use_dyn <==> (
            mover_staged > 0
            && total_staged > 0
            && max_dyn > 0
            && mover_staged <= max_dyn
            && (mover_staged as int) * 2 <= (total_staged as int)
        ),
))]
pub const fn caster_stage_use_dyn_src(mover_staged: i32, total_staged: i32, max_dyn: i32) -> bool {
    if mover_staged <= 0 || total_staged <= 0 || max_dyn <= 0 || mover_staged > max_dyn {
        return false;
    }
    (mover_staged as i64) * 2i64 <= (total_staged as i64)
}

/// Overflow-free budget check for incremental tail-group appends (`CasterPass.AppendSortedTail`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (
            cur_n >= 0 && add_n >= 0 && cur_groups >= 0 && new_groups >= 0
            && cur_tail_groups >= 0 && max_casters > 0
            && (cur_n as int) + (add_n as int) <= (max_casters as int)
            && (cur_groups as int) + (new_groups as int) <= (max_casters as int)
            && (cur_tail_groups as int) + (new_groups as int) <= (CASTER_STAGE_MAX_TAIL_GROUPS as int)
        ),
))]
pub const fn caster_stage_inc_can_append(
    cur_n: i32,
    add_n: i32,
    cur_groups: i32,
    new_groups: i32,
    cur_tail_groups: i32,
    max_casters: i32,
) -> bool {
    if cur_n < 0
        || add_n < 0
        || cur_groups < 0
        || new_groups < 0
        || cur_tail_groups < 0
        || max_casters <= 0
    {
        return false;
    }
    (cur_n as i64) + (add_n as i64) <= (max_casters as i64)
        && (cur_groups as i64) + (new_groups as i64) <= (max_casters as i64)
        && (cur_tail_groups as i64) + (new_groups as i64) <= (CASTER_STAGE_MAX_TAIL_GROUPS as i64)
}

/// Overflow-free budget check for incremental streaming mask-move tombstones (`CasterPass.TryStageMaskMoves`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (
            cur_tombs >= 0 && add_tombs >= 0 && cur_n >= 0 && add_n >= 0 && max_casters > 0
            && (cur_tombs as int) + (add_tombs as int) <= (CASTER_STAGE_MAX_TOMBSTONES as int)
            && (cur_n as int) + (add_n as int) <= (max_casters as int)
        ),
))]
pub const fn caster_stage_inc_can_tombstone(
    cur_tombs: i32,
    add_tombs: i32,
    cur_n: i32,
    add_n: i32,
    max_casters: i32,
) -> bool {
    if cur_tombs < 0 || add_tombs < 0 || cur_n < 0 || add_n < 0 || max_casters <= 0 {
        return false;
    }
    (cur_tombs as i64) + (add_tombs as i64) <= (CASTER_STAGE_MAX_TOMBSTONES as i64)
        && (cur_n as i64) + (add_n as i64) <= (max_casters as i64)
}

/// Batched verbatim copy of dynamic movers into `dst` (`CasterPass.CopyDynamicSource`).
/// Returns `-1` when staged movers exceed `dst.len()`, otherwise `0..=dst.len()`.
/// Fixes C# potential OOB when `mover_idx[q]` or `g_at[live]` is negative or out of bounds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(copied =>
    requires
        dst.len() <= i32::MAX as usize,
    ensures
        copied == -1 || (0 <= copied && (copied as usize) <= old(dst).len()),
        final(dst).len() == old(dst).len(),
))]
pub fn caster_stage_copy_dyn_src(
    mover_idx: &[i32],
    g_at: &[i32],
    src: &[CasterSrcRecPod],
    dst: &mut [CasterSrcRecPod],
) -> i32 {
    let mut m: usize = 0;
    let mut q: usize = 0;
    let n = mover_idx.len();
    let cap = dst.len();
    while q < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                q <= n,
                n == mover_idx.len(),
                m <= cap,
                cap == dst.len(),
                dst.len() == old(dst).len(),
                cap <= i32::MAX as usize,
            ]);
            verus_builtin::decreases(n - q);
        });
        let live = mover_idx[q];
        if live >= 0 && (live as usize) < g_at.len() {
            let d = g_at[live as usize];
            if d >= 0 && (d as usize) < src.len() {
                if m >= cap {
                    return -1;
                }
                dst[m] = src[d as usize];
                m += 1;
            }
        }
        q += 1;
    }
    m as i32
}

/// Batched audit of dynamic source copy against staged source (`CasterPass.AuditDynamicSource`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        staged_n <= src.len(),
        dyn_m <= dst.len(),
        staged_n <= i32::MAX as usize,
        dyn_m <= i32::MAX as usize,
    ensures
        0 <= r.want && (r.want as usize) <= staged_n,
        0 <= r.dyn_count && (r.dyn_count as usize) <= dyn_m,
        0 <= r.extra && (r.extra as usize) <= dyn_m,
        (r.dyn_count as int) + (r.extra as int) <= (dyn_m as int),
))]
pub fn caster_stage_audit_dyn_src(
    src: &[CasterSrcRecPod],
    staged_n: usize,
    dst: &[CasterSrcRecPod],
    dyn_m: usize,
) -> CasterAuditOut {
    let mut want: i32 = 0;
    let mut d: usize = 0;
    while d < staged_n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                d <= staged_n,
                staged_n <= src.len(),
                staged_n <= i32::MAX as usize,
                0 <= want && (want as usize) <= d,
            ]);
            verus_builtin::decreases(staged_n - d);
        });
        let rec = src[d];
        if rec.set_flag != 0u32 && rec.index_count != 0u32 {
            want += 1;
        }
        d += 1;
    }
    let mut dyn_count: i32 = 0;
    let mut extra: i32 = 0;
    let mut k: usize = 0;
    while k < dyn_m {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= dyn_m,
                dyn_m <= dst.len(),
                dyn_m <= i32::MAX as usize,
                0 <= dyn_count,
                0 <= extra,
                (dyn_count as int) + (extra as int) <= k as int,
            ]);
            verus_builtin::decreases(dyn_m - k);
        });
        let rec = dst[k];
        if rec.set_flag == 0u32 {
            extra += 1;
        } else if rec.index_count != 0u32 {
            dyn_count += 1;
        }
        k += 1;
    }
    CasterAuditOut {
        want,
        dyn_count,
        extra,
    }
}

/// Bounded 8-probe open-addressed insert into DB texture-mask census table (`CasterPass.TallyDbTexMask`).
/// Returns `true` iff `tex` was newly inserted (caller increments `_texQueried` and optional `_texWithAlpha`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(inserted =>
    requires
        old(keys).len() <= u32::MAX as usize,
    ensures
        final(keys).len() == old(keys).len(),
        (tex <= 0 || old(keys).len() == 0) ==> !inserted,
))]
pub fn caster_stage_tally_tex_mask(keys: &mut [i32], tex: i32) -> bool {
    let cap = keys.len();
    if tex <= 0 || cap == 0 {
        return false;
    }
    let t64: u64 = (tex as u32) as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(t64 * 2_654_435_761u64 <= u64::MAX) by(nonlinear_arith)
            requires t64 <= u32::MAX as u64;
    }
    let h64: u64 = (t64 * 2_654_435_761u64) & 0xFFFF_FFFFu64;
    let base: usize = (h64 % (cap as u64)) as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(base < cap) by(nonlinear_arith)
            requires cap > 0, cap <= u32::MAX as usize, base == (h64 % (cap as u64)) as usize;
    }
    let mut probe: usize = 0;
    while probe < 8 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                probe <= 8,
                tex > 0,
                cap == keys.len(),
                keys.len() == old(keys).len(),
                cap > 0,
                cap <= u32::MAX as usize,
                base < cap,
            ]);
            verus_builtin::decreases(8 - probe);
        });
        let k: usize = ((base as u64 + probe as u64) % (cap as u64)) as usize;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(k < cap) by(nonlinear_arith)
                requires cap > 0, cap <= u32::MAX as usize,
                         k == ((base as int + probe as int) % (cap as int));
        }
        if keys[k] == tex {
            return false;
        }
        if keys[k] == 0 {
            keys[k] = tex;
            return true;
        }
        probe += 1;
    }
    false
}

/// Batched cube event-face mask over coarse mover spheres (`CasterPass.EventFaces`, ev phase).
/// Short-circuits immediately once all 6 faces (`0x3F`) are marked.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn caster_stage_event_faces_spheres(
    pos: [f32; 3],
    far: f32,
    spheres: &[MoverSpherePod],
    init_mask: i32,
) -> i32 {
    let mut mask = init_mask & CASTER_ALL_FACES;
    let mut q = 0usize;
    while q < spheres.len() && mask != CASTER_ALL_FACES {
        let s = spheres[q];
        mask |= caster_faces_of(pos, far, s.cx, s.cy, s.cz, s.radius);
        q += 1;
    }
    mask & CASTER_ALL_FACES
}

/// Batched cube event-face mask over indexed live static-set events (`CasterPass.EventFaces`, sMover phase).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn caster_stage_event_faces_indexed(
    pos: [f32; 3],
    far: f32,
    indices: &[i32],
    start: usize,
    live_cx: &[f32],
    live_cy: &[f32],
    live_cz: &[f32],
    live_r: &[f32],
    init_mask: i32,
) -> i32 {
    let mut mask = init_mask & CASTER_ALL_FACES;
    let live_len = live_cx
        .len()
        .min(live_cy.len())
        .min(live_cz.len())
        .min(live_r.len());
    let mut q = start;
    while q < indices.len() && mask != CASTER_ALL_FACES {
        let idx = indices[q];
        if idx >= 0 && (idx as usize) < live_len {
            let m = idx as usize;
            mask |= caster_faces_of(pos, far, live_cx[m], live_cy[m], live_cz[m], live_r[m]);
        }
        q += 1;
    }
    mask & CASTER_ALL_FACES
}

/// Batched cube event-face mask over raw parallel SoA ghost arrays (`CasterPass.EventFaces`, ghost phase).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn caster_stage_event_faces_raw(
    pos: [f32; 3],
    far: f32,
    cx: &[f32],
    cy: &[f32],
    cz: &[f32],
    r: &[f32],
    init_mask: i32,
) -> i32 {
    let mut mask = init_mask & CASTER_ALL_FACES;
    let n = cx.len().min(cy.len()).min(cz.len()).min(r.len());
    let mut q = 0usize;
    while q < n && mask != CASTER_ALL_FACES {
        mask |= caster_faces_of(pos, far, cx[q], cy[q], cz[q], r[q]);
        q += 1;
    }
    mask & CASTER_ALL_FACES
}

/// Batched directional-fit check over coarse event spheres (`CasterPass.MovingEventInFit`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn caster_stage_moving_event_in_fit(
    c: [f32; 3],
    dir: [f32; 3],
    radius: f32,
    margin: f32,
    spheres: &[MoverSpherePod],
) -> bool {
    let along = radius + margin;
    let mut q = 0usize;
    while q < spheres.len() {
        let s = spheres[q];
        if caster_in_fit(
            s.cx - c[0],
            s.cy - c[1],
            s.cz - c[2],
            s.radius,
            dir,
            radius,
            along,
        ) {
            return true;
        }
        q += 1;
    }
    false
}

// ===========================================================================
// 3. StageResources (Verus-Verified Grammar, Units, Extents, Mips & Budgets)
// ===========================================================================

/// Whether `"cx_" + stage` fits in a 16-byte NWN resref (`StageResources.Fits`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (stage_len <= STAGE_RES_RESREF_MAX - STAGE_RES_PREFIX_LEN),
))]
pub const fn stage_res_fits(stage_len: usize) -> bool {
    stage_len <= STAGE_RES_RESREF_MAX - STAGE_RES_PREFIX_LEN
}

/// Whether frame `now_frame` is NOT strictly `last_frame + 1` (`StageResources.Gap`).
/// Fixes C# signed 32-bit underflow when `now_frame == i32::MIN`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(is_gap =>
    ensures
        is_gap <==> (last_frame == i32::MIN || (last_frame as int) + 1 != (now_frame as int)),
))]
pub const fn stage_res_gap(last_frame: i32, now_frame: i32) -> bool {
    last_frame == i32::MIN || (last_frame as i64) + 1i64 != (now_frame as i64)
}

/// Whether `ran_frame` is recent enough (`ran_frame >= frame_seq - 1`) without `i32::MIN` underflow
/// (`StageResources.FogColour`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(fresh =>
    ensures
        fresh <==> ((ran_frame as int) >= (frame_seq as int) - 1),
))]
pub const fn stage_res_fog_fresh(ran_frame: i32, frame_seq: i32) -> bool {
    (ran_frame as i64) >= (frame_seq as i64) - 1i64
}

/// Overflow-free texture unit allocation for a stage's declared images (`StageResources.Units`).
/// Returns `Some(new_next)` if within `unit_limit`, else `None`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        match res {
            Some(nn) => unit_limit > 0 && nn >= next_unit && (nn as int) <= (unit_limit as int)
                && (nn as int) == (next_unit as int) + (image_count as int) + (history_count as int),
            None => unit_limit <= 0
                || (next_unit as int) + (image_count as int) + (history_count as int) > (unit_limit as int),
        },
))]
pub fn stage_res_alloc_units(
    next_unit: u32,
    image_count: u32,
    history_count: u32,
    unit_limit: i32,
) -> Option<u32> {
    if unit_limit <= 0 {
        return None;
    }
    let total: u64 = (next_unit as u64) + (image_count as u64) + (history_count as u64);
    if total > (unit_limit as u64) {
        None
    } else {
        Some(total as u32)
    }
}

/// GLSL preprocessor-safe declaration token: pure ASCII decimal integer OR ASCII identifier
/// (`StageResources.PlainToken`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        s.len() == 0 ==> !ok,
))]
pub fn stage_res_plain_token(s: &[u8]) -> bool {
    let n = s.len();
    if n == 0 {
        return false;
    }
    let c0 = s[0];
    let digits = c0 >= b'0' && c0 <= b'9';
    if !digits && !((c0 >= b'a' && c0 <= b'z') || (c0 >= b'A' && c0 <= b'Z') || c0 == b'_') {
        return false;
    }
    let mut i: usize = 1;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == s.len()]);
            verus_builtin::decreases(n - i);
        });
        let c = s[i];
        let is_digit = c >= b'0' && c <= b'9';
        let is_ident = is_digit || (c >= b'a' && c <= b'z') || (c >= b'A' && c <= b'Z') || c == b'_';
        if digits {
            if !is_digit {
                return false;
            }
        } else if !is_ident {
            return false;
        }
        i += 1;
    }
    true
}

/// GLSL identifier bounded to `<= STAGE_RES_MAX_NAME_CHARS (31)` and not starting with `"gl_"`
/// (`StageResources.Identifier`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (s.len() >= 1 && s.len() <= STAGE_RES_MAX_NAME_CHARS),
))]
pub fn stage_res_is_ident(s: &[u8]) -> bool {
    let n = s.len();
    if n == 0 || n > STAGE_RES_MAX_NAME_CHARS {
        return false;
    }
    if s[0] >= b'0' && s[0] <= b'9' {
        return false;
    }
    if !stage_res_plain_token(s) {
        return false;
    }
    if n >= 3 && s[0] == b'g' && s[1] == b'l' && s[2] == b'_' {
        return false;
    }
    true
}

/// Parse a bounded non-negative ASCII decimal integer in `[min_v, max_v]` without overflow
/// (`StageResources.Side`, `StageResources.Coord`). Returns `-1` on invalid input or out of range.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(v =>
    requires
        0 <= min_v && min_v <= max_v && max_v <= 1_000_000,
    ensures
        v == -1 || (min_v <= v && v <= max_v),
))]
pub fn stage_res_parse_bounded_dec(s: &[u8], min_v: i32, max_v: i32) -> i32 {
    let n = s.len();
    if n == 0 || n > 10 {
        return -1;
    }
    let mut acc: i64 = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == s.len(),
                n <= 10,
                0 <= acc && acc <= (max_v as i64),
                0 <= min_v && min_v <= max_v && max_v <= 1_000_000,
            ]);
            verus_builtin::decreases(n - i);
        });
        let b = s[i];
        if b < b'0' || b > b'9' {
            return -1;
        }
        let next = acc * 10i64 + ((b - b'0') as i64);
        if next > (max_v as i64) {
            return -1;
        }
        acc = next;
        i += 1;
    }
    if acc < (min_v as i64) {
        -1
    } else {
        acc as i32
    }
}

/// Match a `cx_image` format keyword to `(GL internal format token, bytes per pixel)`
/// (`StageResources.ParseFormat`). Returns `(0, 0)` on unknown format.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(f =>
    ensures
        f.bpp == 0 || f.bpp == 1 || f.bpp == 2 || f.bpp == 4 || f.bpp == 8 || f.bpp == 16,
        (f.bpp == 0) <==> (f.gl_format == 0u32),
))]
pub fn stage_res_parse_format(s: &[u8]) -> StageResFormatOut {
    let n = s.len();
    if n == 2 && s[0] == b'r' && s[1] == b'8' {
        return StageResFormatOut { gl_format: 0x8229, bpp: 1 }; // GL_R8
    }
    if n == 3 && s[0] == b'r' && s[1] == b'g' && s[2] == b'8' {
        return StageResFormatOut { gl_format: 0x822B, bpp: 2 }; // GL_RG8
    }
    if n == 4 && s[0] == b'r' && s[1] == b'1' && s[2] == b'6' && s[3] == b'f' {
        return StageResFormatOut { gl_format: 0x822D, bpp: 2 }; // GL_R16F
    }
    if n == 4 && s[0] == b'r' && s[1] == b'3' && s[2] == b'2' && s[3] == b'f' {
        return StageResFormatOut { gl_format: 0x822E, bpp: 4 }; // GL_R32F
    }
    if n == 5 && s[0] == b'r' && s[1] == b'g' && s[2] == b'b' && s[3] == b'a' && s[4] == b'8' {
        return StageResFormatOut { gl_format: 0x8058, bpp: 4 }; // GL_RGBA8
    }
    if n == 5 && s[0] == b'r' && s[1] == b'g' && s[2] == b'1' && s[3] == b'6' && s[4] == b'f' {
        return StageResFormatOut { gl_format: 0x822F, bpp: 4 }; // GL_RG16F
    }
    if n == 7
        && s[0] == b'r'
        && s[1] == b'g'
        && s[2] == b'b'
        && s[3] == b'a'
        && s[4] == b'1'
        && s[5] == b'6'
        && s[6] == b'f'
    {
        return StageResFormatOut { gl_format: 0x881A, bpp: 8 }; // GL_RGBA16F
    }
    if n == 7
        && s[0] == b'r'
        && s[1] == b'g'
        && s[2] == b'b'
        && s[3] == b'a'
        && s[4] == b'3'
        && s[5] == b'2'
        && s[6] == b'f'
    {
        return StageResFormatOut { gl_format: 0x8814, bpp: 16 }; // GL_RGBA32F
    }
    if n == 14
        && s[0] == b'r'
        && s[1] == b'1'
        && s[2] == b'1'
        && s[3] == b'f'
        && s[4] == b'_'
        && s[5] == b'g'
        && s[6] == b'1'
        && s[7] == b'1'
        && s[8] == b'f'
        && s[9] == b'_'
        && s[10] == b'b'
        && s[11] == b'1'
        && s[12] == b'0'
        && s[13] == b'f'
    {
        return StageResFormatOut { gl_format: 0x8C3A, bpp: 4 }; // GL_R11F_G11F_B10F
    }
    StageResFormatOut {
        gl_format: 0,
        bpp: 0,
    }
}

/// Declared image extent at view `(vw, vh)` (`StageResources.Extent`), guaranteed `>= 1` on every axis.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(e =>
    ensures
        e.w >= 1 && e.h >= 1 && e.d >= 1,
))]
pub const fn stage_res_extent(
    shape: u8,
    w: i32,
    h: i32,
    d: i32,
    div: i32,
    vw: i32,
    vh: i32,
) -> StageResExtentOut {
    let (rw, rh, rd) = if shape == STAGE_RES_SHAPE_VIEW {
        let dv: i64 = if div < 1 { 1 } else { div as i64 };
        let cw: i64 = if vw < 1 { 1 } else { vw as i64 };
        let ch: i64 = if vh < 1 { 1 } else { vh as i64 };
        let ow = (cw + dv - 1i64) / dv;
        let oh = (ch + dv - 1i64) / dv;
        (
            if ow > i32::MAX as i64 { i32::MAX } else { ow as i32 },
            if oh > i32::MAX as i64 { i32::MAX } else { oh as i32 },
            1i32,
        )
    } else {
        (w, h, d)
    };
    StageResExtentOut {
        w: if rw < 1 { 1 } else { rw },
        h: if rh < 1 { 1 } else { rh },
        d: if rd < 1 { 1 } else { rd },
    }
}

/// Exact mip-chain level count for an image (`StageResources.Levels`), bounded to `1..=32`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(levels =>
    ensures
        1 <= levels && levels <= 32,
        !mips ==> levels == 1,
))]
pub fn stage_res_mip_levels(mips: bool, shape: u8, w: i32, h: i32, d: i32) -> i32 {
    if !mips {
        return 1;
    }
    let cw = if w < 1 { 1 } else { w };
    let ch = if h < 1 { 1 } else { h };
    let cd = if shape == STAGE_RES_SHAPE_3D && d > 1 { d } else { 1 };
    let m1 = if cw > ch { cw } else { ch };
    let mut side: i32 = if m1 > cd { m1 } else { cd };
    let mut n: i32 = 1;
    while side > 1 && n < 32 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([1 <= n && n <= 32, side >= 1]);
            verus_builtin::decreases(32 - n);
        });
        side = side / 2;
        n += 1;
    }
    n
}

/// Overflow-free image memory footprint in bytes (`StageResources.Bytes`), including mips & history.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bytes =>
    requires
        1 <= w && w <= 16384,
        1 <= h && h <= 16384,
        1 <= d && d <= 512,
        1 <= bpp && bpp <= 16,
    ensures
        bytes > 0,
))]
pub fn stage_res_image_bytes(
    mips: bool,
    shape: u8,
    history: bool,
    w: i32,
    h: i32,
    d: i32,
    bpp: i32,
) -> i64 {
    let levels = stage_res_mip_levels(mips, shape, w, h, d);
    let mut total: i64 = 0;
    let mut cw: i64 = w as i64;
    let mut ch: i64 = h as i64;
    let mut cd: i64 = if shape == STAGE_RES_SHAPE_3D { d as i64 } else { 1i64 };
    let bpp64: i64 = bpp as i64;
    let mut l: i32 = 0;
    while l < levels {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= l && l <= levels,
                1 <= levels && levels <= 32,
                1 <= cw && cw <= 16384,
                1 <= ch && ch <= 16384,
                1 <= cd && cd <= 512,
                1 <= bpp64 && bpp64 <= 16,
                0 <= total,
                l > 0 ==> total > 0,
                total <= (l as i64) * 16384i64 * 16384i64 * 512i64 * 16i64,
            ]);
            verus_builtin::decreases(levels - l);
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(cw * ch >= 1 && cw * ch <= 16384i64 * 16384i64) by(nonlinear_arith)
                requires 1 <= cw && cw <= 16384, 1 <= ch && ch <= 16384;
            assert((cw * ch) * cd >= 1 && (cw * ch) * cd <= 16384i64 * 16384i64 * 512i64) by(nonlinear_arith)
                requires 1 <= cw * ch && cw * ch <= 16384i64 * 16384i64, 1 <= cd && cd <= 512;
            assert(((cw * ch) * cd) * bpp64 >= 1 && ((cw * ch) * cd) * bpp64 <= 16384i64 * 16384i64 * 512i64 * 16i64)
                by(nonlinear_arith)
                requires 1 <= (cw * ch) * cd && (cw * ch) * cd <= 16384i64 * 16384i64 * 512i64,
                         1 <= bpp64 && bpp64 <= 16;
        }
        let level_bytes = ((cw * ch) * cd) * bpp64;
        total += level_bytes;
        cw = if cw > 1 { cw / 2 } else { 1 };
        ch = if ch > 1 { ch / 2 } else { 1 };
        cd = if cd > 1 { cd / 2 } else { 1 };
        l += 1;
    }
    if history { total * 2i64 } else { total }
}

/// Compute workgroup count for `StageResources.Groups`: `ceil(max(extent, 0) / max(group, 1))`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(g =>
    ensures
        extent <= 0 ==> g == 0u32,
        extent > 0 ==> (
            (g as int) * (if group < 1 { 1int } else { group as int }) >= extent as int
            && ((g as int) - 1) * (if group < 1 { 1int } else { group as int }) < extent as int
        ),
))]
pub fn stage_res_dispatch_groups(extent: i32, group: i32) -> u32 {
    if extent <= 0 {
        return 0u32;
    }
    let gs: u32 = if group < 1 { 1u32 } else { group as u32 };
    cull_dispatch_groups(extent as u32, gs)
}

// ===========================================================================
// 4. StagePool & Overflow-Free Capacity Growth (Verus-Verified)
// ===========================================================================

/// Clamp requested worker chunks into `1..=min(max(1, processor_count), STAGE_POOL_MAX_CHUNKS)`.
/// **Fixes C# `StagePool.Run`/`Prewake` OOB crash on >8-core CPUs when `requested > MaxChunks`.**
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    ensures
        1 <= c && c <= STAGE_POOL_MAX_CHUNKS,
        c <= (if processor_count < 1 { 1 } else { processor_count }),
))]
pub const fn stage_pool_clamp_chunks(requested: i32, processor_count: i32) -> i32 {
    let procs = if processor_count < 1 { 1 } else { processor_count };
    let cap = if procs < STAGE_POOL_MAX_CHUNKS {
        procs
    } else {
        STAGE_POOL_MAX_CHUNKS
    };
    if requested < 1 {
        1
    } else if requested > cap {
        cap
    } else {
        requested
    }
}

/// Overflow-free disjoint partition `[from, to)` of `[0, total)` for `worker` of `chunks`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r.from && r.from <= r.to,
        total <= 0 ==> (r.from == 0 && r.to == 0),
        (total > 0 && chunks > 0 && 0 <= worker && worker < chunks) ==> (
            r.to <= total
            && (worker == 0 ==> r.from == 0)
            && (worker + 1 == chunks ==> r.to == total)
        ),
))]
pub fn stage_pool_chunk_range(total: i32, worker: i32, chunks: i32) -> StagePoolRangeOut {
    if total <= 0 || chunks <= 0 || worker < 0 || worker >= chunks {
        return StagePoolRangeOut { from: 0, to: 0 };
    }
    let t64 = total as i64;
    let w64 = worker as i64;
    let c64 = chunks as i64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= t64 * w64 && t64 * w64 <= i64::MAX
            && 0 <= t64 * (w64 + 1i64) && t64 * (w64 + 1i64) <= i64::MAX) by(nonlinear_arith)
            requires 1 <= t64 && t64 <= i32::MAX as i64,
                     1 <= c64 && c64 <= i32::MAX as i64,
                     0 <= w64 && w64 < c64;
    }
    let from64 = (t64 * w64) / c64;
    let to64 = (t64 * (w64 + 1i64)) / c64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= from64 && from64 <= to64 && to64 <= t64) by(nonlinear_arith)
            requires t64 > 0, c64 > 0, 0 <= w64, w64 < c64,
                     from64 == ((t64 as int) * (w64 as int)) / (c64 as int), to64 == ((t64 as int) * ((w64 as int) + 1int)) / (c64 as int);
        assert(w64 == 0 ==> from64 == 0) by(nonlinear_arith)
            requires c64 > 0, from64 == ((t64 as int) * (w64 as int)) / (c64 as int);
        assert(w64 + 1i64 == c64 ==> to64 == t64) by(nonlinear_arith)
            requires t64 > 0, c64 > 0, to64 == ((t64 as int) * ((w64 as int) + 1int)) / (c64 as int);
    }
    StagePoolRangeOut {
        from: from64 as i32,
        to: to64 as i32,
    }
}

/// Overflow-free doubling buffer/ring capacity growth (`cur` -> `>= need`, capped at `max_cap`).
/// Fixes signed `i32` doubling overflow in `StageIncState.EnsureAddCap`, `FrameInputs`, `TileBuild.Fade`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    requires
        max_cap >= 1,
    ensures
        1 <= next && next <= max_cap,
        (need <= max_cap && need >= 1) ==> next >= need,
        (cur >= 1 && cur <= max_cap) ==> next >= cur,
))]
pub fn stage_ring_grow_cap(cur: i32, need: i32, max_cap: i32) -> i32 {
    let target = if need <= 1 {
        1
    } else if need >= max_cap {
        max_cap
    } else {
        need
    };
    let mut cap: i64 = if cur < 1 {
        1i64
    } else if cur >= max_cap {
        return max_cap;
    } else {
        cur as i64
    };
    let target64 = target as i64;
    let max64 = max_cap as i64;
    let mut iters: i32 = 0;
    while cap < target64 && iters < 32 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= cap && cap <= max64,
                target64 <= max64,
                max64 == max_cap as i64,
                max_cap >= 1,
                0 <= iters && iters <= 32,
                (cur >= 1 && cur <= max_cap) ==> cap >= cur as i64,
            ]);
            verus_builtin::decreases(32 - iters);
        });
        let doubled = cap * 2i64;
        if doubled >= max64 {
            cap = max64;
            break;
        }
        cap = doubled;
        iters += 1;
    }
    if cap < target64 {
        target
    } else {
        cap as i32
    }
}

/// Overflow-free monotonic timestamp deadline (`now + limit_us * freq / 1_000_000`), saturated to `i64::MAX`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(dl =>
    ensures
        dl >= now,
))]
pub fn stage_pool_deadline_ticks(now: i64, freq: i64, limit_us: i64) -> i64 {
    if freq <= 0 || limit_us <= 0 {
        return now;
    }
    let lu: i128 = limit_us as i128;
    let fr: i128 = freq as i128;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(lu * fr >= 0 && lu * fr <= (i64::MAX as i128) * (i64::MAX as i128)) by(nonlinear_arith)
            requires 1 <= lu && lu <= i64::MAX as i128, 1 <= fr && fr <= i64::MAX as i128;
    }
    let prod: i128 = lu * fr;
    let delta128: i128 = prod / 1_000_000i128;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= delta128 && delta128 <= prod) by(nonlinear_arith)
            requires prod >= 0, delta128 == prod / 1_000_000i128;
    }
    let sum128: i128 = (now as i128) + delta128;
    if sum128 > i64::MAX as i128 {
        i64::MAX
    } else {
        sum128 as i64
    }
}

// ===========================================================================
// 5. End-to-End Verus Proof Lemma
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves HLOD encode/decode round-trip bijectivity across all valid coordinates and modes,
    /// plus `StagePool` chunk-clamping & dispatch-group ceiling soundness.
    pub fn prove_cull_stage_and_pool_invariants(
        cx: i32,
        cy: i32,
        mode: i32,
        draw_n: u32,
        req_chunks: i32,
        procs: i32,
    )
        requires
            CULL_HLOD_COORD_MIN <= cx && cx <= CULL_HLOD_COORD_MAX,
            CULL_HLOD_COORD_MIN <= cy && cy <= CULL_HLOD_COORD_MAX,
            mode == CULL_HLOD_MEMBER || mode == CULL_HLOD_PROXY,
    {
        let bits = cull_encode_hlod_bits(cx, cy, mode);
        let dec = cull_decode_hlod_bits(bits);
        let bx: u32 = (cx + 128) as u32;
        let by: u32 = (cy + 128) as u32;
        let bm: u32 = mode as u32;
        proof {
            assert(
                ((0x3f80_0000u32 | (bm << 16u32) | (by << 8u32) | bx) & 0xffu32) == bx
                && (((0x3f80_0000u32 | (bm << 16u32) | (by << 8u32) | bx) >> 8u32) & 0xffu32) == by
                && (((0x3f80_0000u32 | (bm << 16u32) | (by << 8u32) | bx) >> 16u32) & 3u32) == bm
            ) by(bit_vector)
                requires bx <= 255u32, by <= 255u32, (bm == 1u32 || bm == 2u32);
        }
        assert(dec.cx == cx && dec.cy == cy && dec.mode == mode);

        let g = cull_dispatch_groups(draw_n, CULL_GROUP_SIZE);
        assert((g as int) * (CULL_GROUP_SIZE as int) >= draw_n as int);
        let c = stage_pool_clamp_chunks(req_chunks, procs);
        assert(1 <= c && c <= STAGE_POOL_MAX_CHUNKS);
    }
}
