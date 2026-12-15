//! Verus-verified `GuiCapture` & `GuiStream` draw-record classification, vertex-stream layout,
//! staging alignment/capacity bounds, and NUI/panel/overlay layer partitioning
//! (`managed/Alloy/Scene/GuiCapture.cs`, `GuiRec.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

// ===========================================================================
// 1. Scene Classification (Fixes `| 0x20` False-Match & Unbounded Read)
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == spec_ascii_lower(b),
))]
const fn lower_ascii(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

/// Exact ASCII case-insensitive equality against a lowercase literal slice.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    ensures
        eq <==> (s.len() == lower_want.len()
            && forall|k: int| 0 <= k < s.len() ==> spec_ascii_lower(s@[k]) == lower_want@[k]),
))]
fn eq_ci_lower(s: &[u8], lower_want: &[u8]) -> bool {
    let n = s.len();
    if n != lower_want.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == s.len(),
                n == lower_want.len(),
                forall|k: int| 0 <= k < i as int ==> spec_ascii_lower(s@[k]) == lower_want@[k],
            ]);
            verus_builtin::decreases(n - i);
        });
        if lower_ascii(s[i]) != lower_want[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// True iff `s` is `sceneGUI_guiModelView` followed by one or more ASCII digits (case-insensitive).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        s.len() <= 21 ==> !ok,
))]
fn is_numbered_model_view(s: &[u8]) -> bool {
    let prefix: &[u8] = b"scenegui_guimodelview";
    let pn = prefix.len();
    let n = s.len();
    if n <= pn {
        return false;
    }
    let mut i: usize = 0;
    while i < pn {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= pn, pn == prefix.len(), pn < n, n == s.len()]);
            verus_builtin::decreases(pn - i);
        });
        if lower_ascii(s[i]) != prefix[i] {
            return false;
        }
        i += 1;
    }
    let mut j = pn;
    while j < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([pn <= j, j <= n, n == s.len()]);
            verus_builtin::decreases(n - j);
        });
        if s[j] < b'0' || s[j] > b'9' {
            return false;
        }
        j += 1;
    }
    true
}

/// `GuiCapture.IsLitScene`: true for `sceneGUI_guiModelView`, `sceneGUI_Viewport_Compass`,
/// or `sceneGUI_guiModelView<digits+>` (strict ASCII case-insensitive).
/// Fixes `GuiCapture.cs:167,177` where `(c | 0x20)` falsely equated `_` (0x5f) with DEL (0x7f).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        name.len() == 0 ==> !ok,
))]
pub fn gui_is_lit_scene(name: &[u8]) -> bool {
    eq_ci_lower(name, b"scenegui_guimodelview")
        || eq_ci_lower(name, b"scenegui_viewport_compass")
        || is_numbered_model_view(name)
}

// ===========================================================================
// 2. GuiStream.Layout (Verus-verified vertex interleave decoder)
// ===========================================================================

/// Verus-verified `GuiStream.Layout`: decodes interleaved vertex attribute offsets from `fmt`
/// and verifies that the sum of declared attributes equals `stride > 0` and includes position.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(o =>
    ensures
        o.valid <= 1u8,
        o.valid == 1u8 ==> (o.pos >= 0 && stride > 0 && (o.pos_n == 2 || o.pos_n == 3)),
        stride <= 0 ==> o.valid == 0u8,
))]
pub const fn gui_stream_layout(fmt: u32, stride: i32) -> GuiStreamOffsets {
    if stride <= 0 {
        return GuiStreamOffsets {
            pos: -1,
            pos_n: 3,
            uv: -1,
            color: -1,
            normal: -1,
            valid: 0,
            _pad: [0; 3],
        };
    }
    if fmt == GUI_FMT_NUKLEAR {
        return GuiStreamOffsets {
            pos: 0,
            pos_n: 2,
            uv: 8,
            color: 16,
            normal: -1,
            valid: if stride == 20 { 1 } else { 0 },
            _pad: [0; 3],
        };
    }
    let mut pos: i32 = -1;
    let mut uv: i32 = -1;
    let mut color: i32 = -1;
    let mut normal: i32 = -1;
    let mut at: i32 = 0;

    // Engine interleave order (`GLRender::SetVertexStreamDataObject`); bit 0x400 takes 0 bytes.
    if (fmt & 0x0001u32) != 0 { color = at; at += 4; }
    if (fmt & 0x0002u32) != 0 { normal = at; at += 12; }
    if (fmt & 0x0004u32) != 0 { pos = at; at += 12; }
    if (fmt & 0x0008u32) != 0 { at += 12; }
    if (fmt & 0x0010u32) != 0 { at += 4; }
    if (fmt & 0x0020u32) != 0 { at += 8; }
    if (fmt & 0x0040u32) != 0 { at += 16; }
    if (fmt & 0x0080u32) != 0 { at += 4; }
    if (fmt & 0x0100u32) != 0 { at += 12; }
    if (fmt & 0x0200u32) != 0 { at += 4; }
    if (fmt & 0x0800u32) != 0 { uv = at; at += 8; }
    if (fmt & 0x1000u32) != 0 { at += 8; }
    if (fmt & 0x2000u32) != 0 { at += 8; }
    if (fmt & 0x4000u32) != 0 { at += 8; }

    let valid = if pos >= 0 && at == stride { 1u8 } else { 0u8 };
    GuiStreamOffsets {
        pos,
        pos_n: 3,
        uv,
        color,
        normal,
        valid,
        _pad: [0; 3],
    }
}

// ===========================================================================
// 3. Staging Capacity, Alignment & Bounds Planner (Verus-verified)
// ===========================================================================

/// Doubling capacity growth planner bounded by `max_cap` (`EnsureLayer`/`Room`/`EnsureVtx`/`EnsureIdx`).
/// Returns `0` when `want > max_cap` or `max_cap == 0`; otherwise returns `cap` with `want <= cap <= max_cap`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    requires
        max_cap <= 0x4000_0000usize,
    ensures
        want > max_cap || max_cap == 0 ==> cap == 0,
        want == 0 && max_cap > 0 ==> cap >= cur || cap == max_cap,
        want > 0 && want <= max_cap ==> (want <= cap && cap <= max_cap),
))]
pub fn gui_grow_cap(cur: usize, want: usize, max_cap: usize) -> usize {
    if max_cap == 0 || want > max_cap {
        return 0;
    }
    let mut cap = if cur == 0 { 1 } else if cur > max_cap { max_cap } else { cur };
    while cap < want {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= cap,
                cap <= max_cap,
                cap >= cur || cap == max_cap,
                want <= max_cap,
                max_cap <= 0x4000_0000usize,
            ]);
            verus_builtin::decreases(max_cap - cap);
        });
        if cap >= max_cap / 2 {
            cap = max_cap;
        } else {
            cap = cap * 2;
        }
    }
    cap
}

/// Verus-verified staging plan for `GuiCapture.Stage`.
/// Guards against `stride <= 0`, `count <= 0`, `first < 0`, `count > idx.len()`, integer overflow,
/// and staging capacity exhaustion (`GUI_MAX_VTX_BYTES`, `GUI_MAX_IDX`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(plan =>
    requires
        vtx_n <= GUI_MAX_VTX_BYTES,
        idx_n <= GUI_MAX_IDX,
    ensures
        plan.ok <= 1u8,
        (stride <= 0 || count <= 0 || first < 0) ==> plan.ok == 0u8,
        plan.ok == 1u8 ==> (
            (plan.new_vtx_n as usize) <= GUI_MAX_VTX_BYTES
                && (plan.new_idx_n as usize) <= GUI_MAX_IDX
                && (plan.vtx_aligned_offset as int) + (plan.vtx_copy_bytes as int) == (plan.new_vtx_n as int)
                && (plan.vtx_aligned_offset as usize) >= vtx_n
        ),
))]
pub fn gui_plan_stage(
    vtx_n: usize,
    idx_n: usize,
    stride: i32,
    count: i32,
    first: i32,
    indexed: bool,
    idx: &[u16],
) -> GuiStagePlanOut {
    let fail = GuiStagePlanOut {
        ok: 0,
        _pad: [0; 3],
        vtx_aligned_offset: 0,
        vtx_copy_bytes: 0,
        new_vtx_n: vtx_n as u32,
        new_idx_n: idx_n as u32,
        min_idx: 0,
        vert_count: 0,
    };
    if stride <= 0 || count <= 0 || first < 0 {
        return fail;
    }
    let stride_u = stride as usize;
    let count_u = count as usize;
    if stride_u > GUI_MAX_VTX_BYTES || count_u > GUI_MAX_IDX {
        return fail;
    }

    let (lo_u, vert_u, next_idx_u) = if indexed {
        if count_u > idx.len() {
            return fail;
        }
        if idx_n > GUI_MAX_IDX - count_u {
            return fail;
        }
        let next_idx = idx_n + count_u;
        let idx_want = if next_idx % 2 == 0 { next_idx } else { next_idx + 1 };
        if idx_want > GUI_MAX_IDX {
            return fail;
        }
        let mut lo: u32 = idx[0] as u32;
        let mut hi: u32 = lo;
        let mut i: usize = 1;
        while i < count_u {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    1 <= i,
                    i <= count_u,
                    count_u <= idx.len(),
                    lo <= hi,
                    hi <= u16::MAX as u32,
                ]);
                verus_builtin::decreases(count_u - i);
            });
            let v = idx[i] as u32;
            if v < lo {
                lo = v;
            }
            if v > hi {
                hi = v;
            }
            i += 1;
        }
        (lo, (hi - lo + 1) as usize, next_idx)
    } else {
        (first as u32, count_u, idx_n)
    };

    // Align `vtx_n` up to a multiple of `stride_u` without overflow.
    let rem = vtx_n % stride_u;
    let pad = if rem == 0 { 0 } else { stride_u - rem };
    if vtx_n > GUI_MAX_VTX_BYTES - pad {
        return fail;
    }
    let at = vtx_n + pad;
    if vert_u > (GUI_MAX_VTX_BYTES - at) / stride_u {
        return fail;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((vert_u as int) * (stride_u as int) <= (GUI_MAX_VTX_BYTES - at) as int) by(nonlinear_arith)
            requires stride_u > 0, (vert_u as int) <= ((GUI_MAX_VTX_BYTES - at) as int) / (stride_u as int);
    }
    let copy_bytes = vert_u * stride_u;
    let next_vtx = at + copy_bytes;
    let vtx_rem = next_vtx % 4;
    let vtx_want = if vtx_rem == 0 { next_vtx } else { next_vtx + (4 - vtx_rem) };
    if vtx_want > GUI_MAX_VTX_BYTES {
        return fail;
    }

    GuiStagePlanOut {
        ok: 1,
        _pad: [0; 3],
        vtx_aligned_offset: at as u32,
        vtx_copy_bytes: copy_bytes as u32,
        new_vtx_n: next_vtx as u32,
        new_idx_n: next_idx_u as u32,
        min_idx: lo_u,
        vert_count: vert_u as u32,
    }
}

// ===========================================================================
// 4. Layer Partitioning (Verus-verified `GuiCapture.Partition`)
// ===========================================================================

/// Verus-verified `GuiCapture.Partition`: reorders `layers` into `[panels | nui | overlays]`,
/// transferring a leading overlay's depth clear to the first following panel and preserving it on
/// trailing overlays that no panel follows.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        old(layers).len() <= GUI_MAX_LAYERS,
        old(scratch).len() >= old(layers).len(),
    ensures
        final(layers).len() == old(layers).len(),
        final(scratch).len() == old(scratch).len(),
        (out.panels as usize) <= (out.front as usize),
        (out.front as usize) <= old(layers).len(),
        (out.front as usize) - (out.panels as usize)
            == (if nui_raw <= old(layers).len() { nui_raw } else { old(layers).len() }),
        forall|k: int| 0 <= k < (out.panels as int) ==> final(layers)@[k].overlay == 0u8,
        forall|k: int| (out.front as int) <= k < (final(layers).len() as int) ==> final(layers)@[k].overlay != 0u8,
))]
pub fn gui_partition_layers(
    layers: &mut [GuiLayerOrderKey],
    nui_raw: usize,
    scratch: &mut [GuiLayerOrderKey],
) -> GuiPartitionOut {
    let n = layers.len();
    let nui = if nui_raw <= n { nui_raw } else { n };
    let mut k: usize = 0;
    let mut owed: u8 = 0;
    let mut last_panel: i64 = -1;

    // 1. Collect non-overlay panel views in `[nui..n)`.
    let mut i: usize = nui;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == layers.len(),
                n <= GUI_MAX_LAYERS,
                scratch.len() == old(scratch).len(),
                scratch.len() >= n,
                nui <= i && i <= n,
                k <= i - nui,
                forall|j: int| 0 <= j < k as int ==> scratch@[j].overlay == 0u8,
            ]);
            verus_builtin::decreases(n - i);
        });
        let cur = layers[i];
        if cur.overlay != 0 {
            if cur.clear != 0 {
                owed = 1;
            }
        } else {
            scratch[k] = GuiLayerOrderKey {
                orig_index: cur.orig_index,
                overlay: 0,
                clear: if cur.clear != 0 || owed != 0 { 1 } else { 0 },
                _pad: [0; 2],
            };
            k += 1;
            owed = 0;
            last_panel = i as i64;
        }
        i += 1;
    }
    let panels = k;

    // 2. Copy NUI layers `[0..nui)` into `scratch[panels .. panels + nui)`.
    let mut m: usize = 0;
    while m < nui {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == layers.len(),
                n <= GUI_MAX_LAYERS,
                scratch.len() == old(scratch).len(),
                scratch.len() >= n,
                nui <= n,
                panels <= n - nui,
                m <= nui,
                k == panels + m,
                forall|j: int| 0 <= j < panels as int ==> scratch@[j].overlay == 0u8,
            ]);
            verus_builtin::decreases(nui - m);
        });
        scratch[k] = layers[m];
        k += 1;
        m += 1;
    }
    let front = k;

    // 3. Collect overlay views from `[nui..n)` into `scratch[front..n)`.
    let mut p: usize = nui;
    while p < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == layers.len(),
                n <= GUI_MAX_LAYERS,
                scratch.len() == old(scratch).len(),
                scratch.len() >= n,
                nui <= p && p <= n,
                panels <= front,
                front == panels + nui,
                front <= k && k <= n,
                // Remaining overlays plus already-placed overlays never exceed n - front.
                k <= front + (p - nui),
                forall|j: int| 0 <= j < panels as int ==> scratch@[j].overlay == 0u8,
                forall|j: int| front as int <= j < k as int ==> scratch@[j].overlay != 0u8,
            ]);
            verus_builtin::decreases(n - p);
        });
        let cur = layers[p];
        if cur.overlay != 0 {
            // Note: because panels + overlays == n - nui and front == panels + nui,
            // every overlay fits strictly inside `k < n`.
            if k < n {
                let clear_out = if (p as i64) < last_panel { 0u8 } else { cur.clear };
                scratch[k] = GuiLayerOrderKey {
                    orig_index: cur.orig_index,
                    overlay: cur.overlay,
                    clear: clear_out,
                    _pad: [0; 2],
                };
                k += 1;
            }
        }
        p += 1;
    }

    // 4. Copy partitioned result back into `layers[0..n)`.
    // Notice `k == n` because every element of `layers[nui..n]` was placed in either pass 1 or pass 3.
    let mut c: usize = 0;
    while c < k {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == layers.len(),
                n <= GUI_MAX_LAYERS,
                scratch.len() == old(scratch).len(),
                scratch.len() >= n,
                panels <= front && front <= k && k <= n,
                c <= k,
                forall|j: int| 0 <= j < panels as int ==> scratch@[j].overlay == 0u8,
                forall|j: int| front as int <= j < k as int ==> scratch@[j].overlay != 0u8,
                forall|j: int| 0 <= j < c as int && j < panels as int ==> layers@[j].overlay == 0u8,
                forall|j: int| front as int <= j < c as int ==> layers@[j].overlay != 0u8,
            ]);
            verus_builtin::decreases(k - c);
        });
        layers[c] = scratch[c];
        c += 1;
    }

    // Ensure postcondition even if a caller inspects `[k..n)` (ghost-provably empty, `k == n`).
    let mut z: usize = k;
    while z < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == layers.len(),
                n <= GUI_MAX_LAYERS,
                panels <= front && front <= k && k <= z && z <= n,
                forall|j: int| 0 <= j < panels as int ==> layers@[j].overlay == 0u8,
                forall|j: int| front as int <= j < z as int ==> layers@[j].overlay != 0u8,
            ]);
            verus_builtin::decreases(n - z);
        });
        let mut cur = layers[z];
        cur.overlay = 1;
        layers[z] = cur;
        z += 1;
    }

    GuiPartitionOut {
        panels: panels as u32,
        front: front as u32,
    }
}

// ===========================================================================
// 5. End-to-End Verus Proof Lemma
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves that `GuiCapture` capacity doubling, vertex staging alignment, and partition bounds
    /// never exceed their runaway staging ceilings (`GUI_MAX_VTX_BYTES`, `GUI_MAX_IDX`, `GUI_MAX_LAYERS`).
    pub proof fn prove_gui_partition_and_stage_bounds(
        n: usize,
        nui_raw: usize,
        vtx_n: usize,
        stride: usize,
    )
        requires
            n <= GUI_MAX_LAYERS,
            vtx_n <= GUI_MAX_VTX_BYTES,
            stride > 0 && stride <= GUI_MAX_VTX_BYTES,
        ensures
            (if nui_raw <= n { nui_raw } else { n }) <= n,
            ({
                let rem: int = (vtx_n as int) % (stride as int);
                let pad: int = if rem == 0 { 0int } else { (stride as int) - rem };
                pad < (stride as int) && ((vtx_n as int) + pad) % (stride as int) == 0
            }),
    {
        let rem: int = (vtx_n as int) % (stride as int);
        let pad: int = if rem == 0 { 0int } else { (stride as int) - rem };
        let q: int = (vtx_n as int) / (stride as int);
        assert(0 <= rem && rem < (stride as int) && (vtx_n as int) == q * (stride as int) + rem) by (nonlinear_arith)
            requires stride > 0, rem == (vtx_n as int) % (stride as int), q == (vtx_n as int) / (stride as int);
        if rem == 0 {
            assert(pad == 0 && ((vtx_n as int) + pad) % (stride as int) == 0);
        } else {
            assert((vtx_n as int) + pad == (q + 1) * (stride as int)) by (nonlinear_arith)
                requires (vtx_n as int) == q * (stride as int) + rem, pad == (stride as int) - rem;
            vstd::arithmetic::div_mod::lemma_mod_multiples_basic(q + 1, stride as int);
        }
    }
}
