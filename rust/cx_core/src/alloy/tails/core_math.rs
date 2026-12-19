//! Verus-verified Core CPU tails (`FrameGraph`, `FrameInputs`, `PassRegistry`, `Std140`,
//! `ShaderSource`, `ShaderBinary`, `TextureSlots`) and NaN/Inf-guarded `#![no_std]` math
//! (`ShadowMath`, `SkyMath`, `WorldDepth`).
//!
//! Formally verifies:
//! - `FrameGraph` pass ordering (strictly ascending, 2 contiguous phases, `PostStack` adjacent to
//!   `PostProcess`) and transient resource lifetime/aliasing interval invariants
//! - `Std140` alignment/round-up/stride soundness (power-of-two alignment, `aligned >= offset`,
//!   `aligned % align == 0`, overflow-free member offset scanner fixing suffix & malformed-array bugs)
//! - `ShaderSource` expansion budget bounds & `#include` slice bounds
//! - `ShaderBinary` SPIR-V header & instruction-stream walker (zero-alloc `"main"` check)
//! - `TextureSlots` pairwise unit-range disjointness across every program bracket

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::{
    abs_f32, clamp_f32, cos_f32, max_f32, min_f32, quat_transform, round_ties_even_f32, sin_f32,
    sqrt_f32, tan_f32, v3_cross, v3_dot, v3_sub,
};

use super::cull_stage::stage_ring_grow_cap;
use super::types::*;

// ===========================================================================
// 1. FrameGraph & PassRegistry & FrameInputs (Verus-Verified)
// ===========================================================================

/// Validate `FrameGraph.Passes`: exact pass count, strictly ascending `pass_ids`, non-decreasing
/// contiguous `brackets` summing to `expected_phases`, and `post_stack_id` immediately following
/// `post_process_id`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.ok == 0u8 || r.ok == 1u8,
        (pass_ids.len() != brackets.len() || pass_ids.len() != expected_passes || expected_passes == 0)
            ==> r.ok == 0u8,
        r.ok == 1u8 ==> r.phases == expected_phases,
))]
pub fn frame_graph_validate(
    pass_ids: &[u8],
    brackets: &[u8],
    expected_passes: usize,
    expected_phases: i32,
    post_process_id: u8,
    post_stack_id: u8,
) -> FrameGraphCheckOut {
    let n = pass_ids.len();
    if n != brackets.len() || n != expected_passes || n == 0 || expected_phases <= 0 {
        return FrameGraphCheckOut {
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            phases: 0,
            fail_code: 1,
        };
    }
    let mut ok = true;
    let mut fail_code: i32 = 0;
    let mut phases: i32 = 1;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == pass_ids.len(),
                n == brackets.len(),
                n == expected_passes,
                n > 0,
                1 <= phases && phases <= (i as int) + 1,
            ]);
            verus_builtin::decreases(n - i);
        });
        if (pass_ids[i] as usize) >= expected_passes {
            ok = false;
            if fail_code == 0 {
                fail_code = 2;
            }
        }
        if i > 0 {
            if pass_ids[i] <= pass_ids[i - 1] {
                ok = false;
                if fail_code == 0 {
                    fail_code = 3;
                }
            }
            if brackets[i] < brackets[i - 1] {
                ok = false;
                if fail_code == 0 {
                    fail_code = 4;
                }
            }
            if brackets[i] != brackets[i - 1] {
                if phases < i32::MAX {
                    phases += 1;
                } else {
                    ok = false;
                }
            }
            if pass_ids[i] == post_stack_id && pass_ids[i - 1] != post_process_id {
                ok = false;
                if fail_code == 0 {
                    fail_code = 5;
                }
            }
        } else if pass_ids[0] == post_stack_id {
            ok = false;
            if fail_code == 0 {
                fail_code = 5;
            }
        }
        i += 1;
    }
    if phases != expected_phases {
        ok = false;
        if fail_code == 0 {
            fail_code = 6;
        }
    }
    FrameGraphCheckOut {
        ok: if ok { 1 } else { 0 },
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        phases,
        fail_code,
    }
}

/// Validate transient resource lifetime intervals against `pass_count`:
/// proves `first_use[i] <= last_use[i] < pass_count` for every resource `i`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(valid =>
    ensures
        valid <==> (
            first_use.len() == last_use.len()
            && forall|k: int| 0 <= k < first_use.len() as int ==> (
                first_use@[k] <= last_use@[k] && last_use@[k] < pass_count
            )
        ),
))]
pub fn frame_graph_validate_lifetimes(
    pass_count: u32,
    first_use: &[u32],
    last_use: &[u32],
) -> bool {
    let n = first_use.len();
    if n != last_use.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == first_use.len(),
                n == last_use.len(),
                forall|k: int| 0 <= k < i as int ==> (
                    first_use@[k] <= last_use@[k] && last_use@[k] < pass_count
                ),
            ]);
            verus_builtin::decreases(n - i);
        });
        if first_use[i] > last_use[i] || last_use[i] >= pass_count {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg(verus_keep_ghost)]
verus! {
    pub open spec fn spec_in_interval(p: u32, lo: u32, hi: u32) -> bool {
        lo <= p && p <= hi
    }
}

/// Disjointness check for aliasing two transient `FrameGraph` resources `[a_first, a_last]`
/// and `[b_first, b_last]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(disjoint =>
    requires
        a_first <= a_last,
        b_first <= b_last,
    ensures
        disjoint <==> (a_last < b_first || b_last < a_first),
        disjoint ==> forall|p: u32| !((#[trigger] spec_in_interval(p, a_first, a_last)) && spec_in_interval(p, b_first, b_last)),
))]
pub const fn frame_graph_intervals_disjoint(
    a_first: u32,
    a_last: u32,
    b_first: u32,
    b_last: u32,
) -> bool {
    a_last < b_first || b_last < a_first
}

/// Overflow-free `FrameInputs` light-array growth (`RecordLocalLight`, `RecordAreaLight`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    ensures
        1 <= next && next <= FRAME_INPUTS_MAX_LIGHTS,
        (need >= 1 && need <= FRAME_INPUTS_MAX_LIGHTS) ==> next >= need,
))]
pub fn frame_inputs_next_cap(cur: i32, need: i32) -> i32 {
    stage_ring_grow_cap(cur, need, FRAME_INPUTS_MAX_LIGHTS)
}

/// Monotonic `PassRegistry` admission guard: once sealed or at cap, registration is refused.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        is_sealed ==> !ok,
        ok <==> (!is_sealed && count >= 0 && max_passes > 0 && count < max_passes),
))]
pub const fn pass_registry_can_register(is_sealed: bool, count: i32, max_passes: i32) -> bool {
    !is_sealed && count >= 0 && max_passes > 0 && count < max_passes
}

// ===========================================================================
// 2. Std140 Alignment, Stride & Member Offset Calculator (Verus-Verified)
// ===========================================================================

/// Verified round-up of `offset` to a multiple of `align` without `u32` overflow.
/// Proves `aligned >= offset`, `aligned % align == 0`, and `aligned - offset < align`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        align >= 1u32,
    ensures
        match res {
            Some(a) => a >= offset && (a % align) == 0u32 && (a - offset) < align,
            None => (offset as int) + (align as int) - 1 > u32::MAX as int,
        },
))]
pub fn std140_align_up(offset: u32, align: u32) -> Option<u32> {
    let rem = offset % align;
    if rem == 0 {
        return Some(offset);
    }
    let add = align - rem;
    if offset > u32::MAX - add {
        return None;
    }
    let aligned = offset + add;
    #[cfg(verus_keep_ghost)]
    proof! {
        let q: int = (offset as int) / (align as int);
        assert((offset as int) == q * (align as int) + (rem as int)) by(nonlinear_arith)
            requires align >= 1u32, rem == offset % align, q == (offset as int) / (align as int);
        assert((aligned as int) == (q + 1) * (align as int)) by(nonlinear_arith)
            requires (offset as int) == q * (align as int) + (rem as int),
                     add == align - rem, rem < align, aligned == offset + add;
        vstd::arithmetic::div_mod::lemma_mod_multiples_basic(q + 1, align as int);
    }
    Some(aligned)
}

/// Verified `Std140.BlockBytes`: rounds `struct_size` up to a 16-byte vec4 multiple without
/// signed 32-bit overflow (`(size + 15) & ~15` overflows in C# near `i32::MAX`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bytes =>
    ensures
        struct_size <= 0 ==> bytes == 0,
        (struct_size > 0 && struct_size <= i32::MAX - 15) ==> (
            bytes >= struct_size
            && bytes % 16 == 0
            && bytes - struct_size < 16
        ),
        struct_size > i32::MAX - 15 ==> bytes == -1,
))]
pub fn std140_block_bytes(struct_size: i32) -> i32 {
    if struct_size <= 0 {
        return 0;
    }
    if struct_size > i32::MAX - 15 {
        return -1;
    }
    match std140_align_up(struct_size as u32, 16u32) {
        Some(a) => a as i32,
        None => -1,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    requires
        start <= end && end <= a.len(),
    ensures
        eq <==> (end - start == lit.len()
            && forall|k: int| 0 <= k < (end - start) as int ==> a@[start as int + k] == lit@[k]),
))]
fn eq_slice_range(a: &[u8], start: usize, end: usize, lit: &[u8]) -> bool {
    let len = end - start;
    if len != lit.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= len,
                len == end - start,
                start <= end && end <= a.len(),
                len == lit.len(),
                forall|k: int| 0 <= k < i as int ==> a@[start as int + k] == lit@[k],
            ]);
            verus_builtin::decreases(len - i);
        });
        if a[start + i] != lit[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Resolve `(base_align, base_bytes)` for a GLSL block member type under std140 or scalar layout.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= body.len(),
    ensures
        r.0 == -1 || (
            (r.0 == 4 || r.0 == 8 || r.0 == 16)
            && (r.1 == 4 || r.1 == 8 || r.1 == 12 || r.1 == 16 || r.1 == 64)
        ),
))]
fn std140_type_layout(body: &[u8], start: usize, end: usize, scalar_layout: bool) -> (i32, i32) {
    let (align, bytes) = if eq_slice_range(body, start, end, b"float")
        || eq_slice_range(body, start, end, b"int")
        || eq_slice_range(body, start, end, b"uint")
    {
        (4, 4)
    } else if eq_slice_range(body, start, end, b"vec2")
        || eq_slice_range(body, start, end, b"ivec2")
        || eq_slice_range(body, start, end, b"uvec2")
    {
        (8, 8)
    } else if eq_slice_range(body, start, end, b"vec3")
        || eq_slice_range(body, start, end, b"ivec3")
        || eq_slice_range(body, start, end, b"uvec3")
    {
        (16, 12)
    } else if eq_slice_range(body, start, end, b"vec4")
        || eq_slice_range(body, start, end, b"ivec4")
        || eq_slice_range(body, start, end, b"uvec4")
    {
        (16, 16)
    } else if eq_slice_range(body, start, end, b"mat4") {
        (16, 64)
    } else {
        return (-1, 0);
    };
    if scalar_layout {
        (4, bytes)
    } else {
        (align, bytes)
    }
}

/// Parse non-negative array length inside `[ ... ]` with overflow guard. Returns `-1` on invalid.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(v =>
    requires
        start <= end && end <= s.len(),
    ensures
        v == -1 || (0 <= v && v <= 1_000_000),
))]
fn parse_array_count(s: &[u8], start: usize, end: usize) -> i32 {
    if start >= end || end - start > 7 {
        return -1;
    }
    let mut acc: i64 = 0;
    let mut i: usize = start;
    while i < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= i && i <= end,
                end <= s.len(),
                end - start <= 7,
                0 <= acc && acc <= 1_000_000,
            ]);
            verus_builtin::decreases(end - i);
        });
        let b = s[i];
        if b < b'0' || b > b'9' {
            return -1;
        }
        let next = acc * 10i64 + ((b - b'0') as i64);
        if next > 1_000_000 {
            return -1;
        }
        acc = next;
        i += 1;
    }
    acc as i32
}

/// Compute byte offset, byte size, and alignment of `member_name` in a compacted `Std140.Members`
/// GLSL uniform block body (`Std140.Offset`).
/// Returns `offset = -1` when absent, `-2` when an unknown type, malformed array, or overflow occurs.
/// **Fixes three C# bugs**:
/// 1. Exact member-name matching (`m[u..name_end] == name`), preventing false suffix matches
///    (e.g., `uEye` matching `uCullEye`).
/// 2. Missing `{` returns `-1` cleanly instead of scanning the layout header.
/// 3. Malformed `[...` or overflowing array counts return `-2` instead of throwing or wrapping.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.offset == -1 || r.offset == -2 || (r.offset >= 0 && r.size >= 0 && r.align >= 4 && (r.offset % r.align) == 0),
))]
pub fn std140_member_offset(
    body: &[u8],
    member_name: &[u8],
    scalar_layout: bool,
) -> Std140OffsetOut {
    let n = body.len();
    // Locate opening '{'
    let mut brace: usize = 0;
    while brace < n && body[brace] != b'{' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([brace <= n, n == body.len()]);
            verus_builtin::decreases(n - brace);
        });
        brace += 1;
    }
    if brace >= n {
        return Std140OffsetOut {
            offset: -1,
            size: 0,
            align: 0,
        };
    }
    let mut pos: usize = brace + 1;
    let mut off: u32 = 0;
    while pos < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([pos <= n, n == body.len()]);
            verus_builtin::decreases(n - pos);
        });
        let seg_start = pos;
        while pos < n && body[pos] != b';' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([seg_start <= pos && pos <= n, n == body.len()]);
                verus_builtin::decreases(n - pos);
            });
            pos += 1;
        }
        let seg_end = pos;
        if pos < n {
            pos += 1; // skip ';'
        }
        if seg_end <= seg_start {
            continue;
        }
        // Find first `u<Upper>` separating GLSL type from member name
        let mut u: usize = seg_start;
        while u < seg_end - 1 && !(body[u] == b'u' && body[u + 1] >= b'A' && body[u + 1] <= b'Z') {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([seg_start <= u && u <= seg_end, seg_end <= n, n == body.len(), seg_end > seg_start]);
                verus_builtin::decreases(seg_end - u);
            });
            u += 1;
        }
        if u >= seg_end - 1 {
            return Std140OffsetOut {
                offset: -2,
                size: 0,
                align: 0,
            };
        }
        let (mut align, base_bytes) = std140_type_layout(body, seg_start, u, scalar_layout);
        if align < 0 {
            return Std140OffsetOut {
                offset: -2,
                size: 0,
                align: 0,
            };
        }
        // Check for optional `[count]`
        let mut lb: usize = u;
        while lb < seg_end && body[lb] != b'[' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([u <= lb && lb <= seg_end, seg_end <= n, n == body.len()]);
                verus_builtin::decreases(seg_end - lb);
            });
            lb += 1;
        }
        let name_end = lb;
        let bytes64: i64 = if lb < seg_end {
            let mut rb: usize = lb + 1;
            while rb < seg_end && body[rb] != b']' {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([lb + 1 <= rb && rb <= seg_end, seg_end <= n, n == body.len()]);
                    verus_builtin::decreases(seg_end - rb);
                });
                rb += 1;
            }
            if rb >= seg_end {
                return Std140OffsetOut {
                    offset: -2,
                    size: 0,
                    align: 0,
                };
            }
            let cnt = parse_array_count(body, lb + 1, rb);
            if cnt < 0 {
                return Std140OffsetOut {
                    offset: -2,
                    size: 0,
                    align: 0,
                };
            }
            if scalar_layout {
                let bb = base_bytes as i64;
                let c64 = cnt as i64;
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(0 <= bb * c64 && bb * c64 <= 64_000_000i64) by(nonlinear_arith)
                        requires 4 <= bb && bb <= 64, 0 <= c64 && c64 <= 1_000_000;
                }
                bb * c64
            } else {
                align = 16;
                let elem_stride: i64 = (((base_bytes as i64) + 15i64) / 16i64) * 16i64;
                let c64 = cnt as i64;
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(16 <= elem_stride && elem_stride <= 64) by(nonlinear_arith)
                        requires 4 <= base_bytes && base_bytes <= 64,
                                 elem_stride == (((base_bytes as int) + 15int) / 16int) * 16int;
                    assert(0 <= elem_stride * c64 && elem_stride * c64 <= 64_000_000i64) by(nonlinear_arith)
                        requires 16 <= elem_stride && elem_stride <= 64, 0 <= c64 && c64 <= 1_000_000;
                }
                elem_stride * c64
            }
        } else {
            base_bytes as i64
        };
        if bytes64 > i32::MAX as i64 {
            return Std140OffsetOut {
                offset: -2,
                size: 0,
                align: 0,
            };
        }
        let aligned = match std140_align_up(off, align as u32) {
            Some(a) if a <= i32::MAX as u32 => a,
            _ => {
                return Std140OffsetOut {
                    offset: -2,
                    size: 0,
                    align: 0,
                };
            }
        };
        if eq_slice_range(body, u, name_end, member_name) {
            return Std140OffsetOut {
                offset: aligned as i32,
                size: bytes64 as i32,
                align,
            };
        }
        let next_off = (aligned as u64) + (bytes64 as u64);
        if next_off > i32::MAX as u64 {
            return Std140OffsetOut {
                offset: -2,
                size: 0,
                align: 0,
            };
        }
        off = next_off as u32;
    }
    Std140OffsetOut {
        offset: -1,
        size: 0,
        align: 0,
    }
}

// ===========================================================================
// 3. ShaderSource & ShaderBinary (Verus-Verified)
// ===========================================================================

/// Verified `ShaderSource.ExpansionBudget.TakeExpansion` step.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.1 ==> (r.0 <= SHADER_MAX_EXPANSIONS && !exceeded && expansions >= 0 && expansions < SHADER_MAX_EXPANSIONS),
))]
pub const fn shader_budget_take_expansion(expansions: i32, exceeded: bool) -> (i32, bool) {
    if exceeded || expansions < 0 || expansions >= SHADER_MAX_EXPANSIONS {
        (expansions, false)
    } else {
        (expansions + 1, true)
    }
}

/// Verified `ShaderSource.ExpansionBudget.TakeChars` step without signed overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.1 ==> (r.0 >= 0 && r.0 <= SHADER_MAX_EXPANDED_CHARS && !exceeded && count >= 0),
))]
pub const fn shader_budget_take_chars(chars: i32, count: i32, exceeded: bool) -> (i32, bool) {
    if exceeded || chars < 0 || count < 0 || chars > SHADER_MAX_EXPANDED_CHARS {
        return (chars, false);
    }
    if count > SHADER_MAX_EXPANDED_CHARS - chars {
        (chars, false)
    } else {
        (chars + count, true)
    }
}

/// Locate the `<name>.glsl` slice inside a single `#include "<name>.glsl"` line (`ShaderSource.Included`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        line.len() <= i32::MAX as usize,
    ensures
        r.found == 0u8 || (
            r.found == 1u8
            && r.start >= 0
            && r.len >= 5
            && (r.start as usize) + (r.len as usize) <= line.len()
        ),
))]
pub fn shader_parse_include_line(line: &[u8]) -> ShaderSliceBoundsOut {
    let n = line.len();
    let mut lo: usize = 0;
    while lo < n && (line[lo] == b' ' || line[lo] == b'\t' || line[lo] == b'\r' || line[lo] == b'\n') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= n, n == line.len()]);
            verus_builtin::decreases(n - lo);
        });
        lo += 1;
    }
    let mut hi: usize = n;
    while hi > lo
        && (line[hi - 1] == b' '
            || line[hi - 1] == b'\t'
            || line[hi - 1] == b'\r'
            || line[hi - 1] == b'\n')
    {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= hi && hi <= n, n == line.len()]);
            verus_builtin::decreases(hi - lo);
        });
        hi -= 1;
    }
    // Must be `#include "` (10 bytes) + `...` + `.glsl"` (6 bytes) -> at least 16 bytes
    if hi - lo < 16 {
        return ShaderSliceBoundsOut { start: 0, len: 0, found: 0, _pad0: 0, _pad1: 0, _pad2: 0 };
    }
    if !eq_slice_range(line, lo, lo + 10, b"#include \"")
        || !eq_slice_range(line, hi - 6, hi, b".glsl\"")
    {
        return ShaderSliceBoundsOut { start: 0, len: 0, found: 0, _pad0: 0, _pad1: 0, _pad2: 0 };
    }
    let inc_start = lo + 10;
    let inc_end = hi - 1;
    ShaderSliceBoundsOut {
        start: inc_start as i32,
        len: (inc_end - inc_start) as i32,
        found: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Validate an embedded `.glsl` resource name (`cx_*.glsl` with resref `<= 16` chars).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (name.len() >= 8 && name.len() <= STAGE_RES_RESREF_MAX + 5),
))]
pub fn shader_is_valid_embedded_name(name: &[u8]) -> bool {
    let n = name.len();
    if n < 8 || n > STAGE_RES_RESREF_MAX + 5 {
        return false;
    }
    eq_slice_range(name, 0, 3, b"cx_") && eq_slice_range(name, n - 5, n, b".glsl")
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        off + 4 <= bytes.len(),
))]
fn read_le_u32(bytes: &[u8], off: usize) -> u32 {
    (bytes[off] as u32)
        | ((bytes[off + 1] as u32) << 8u32)
        | ((bytes[off + 2] as u32) << 16u32)
        | ((bytes[off + 3] as u32) << 24u32)
}

/// True iff `bytes` opens with little-endian SPIR-V magic (`0x07230203`) (`ShaderBinary.IsModule`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        bytes.len() < 4 ==> !ok,
))]
pub fn spirv_is_module(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && read_le_u32(bytes, 0) == SPIRV_MAGIC
}

/// Map `ShaderStage` discriminant (`0=Vertex, 1=Geometry, 2=Fragment, 3=Compute`) to SPIR-V
/// ExecutionModel (`0, 3, 4, 5`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(m =>
    ensures
        m == 0u32 || m == 3u32 || m == 4u32 || m == 5u32,
))]
pub const fn spirv_exec_model_for_stage(stage: u8) -> u32 {
    if stage == 0 {
        0u32 // Vertex
    } else if stage == 1 {
        3u32 // Geometry
    } else if stage == 2 {
        4u32 // Fragment
    } else {
        5u32 // GLCompute
    }
}

/// Verus-verified SPIR-V header, instruction-stream, capability, and `"main"` entry-point validator
/// (`ShaderBinary.Validate`).
/// **Fixes C# `ShaderBinary.Name` stack-overflow vulnerability**: checks `"main\0"` directly on the
/// instruction's literal words with zero stack allocation (`C# stackalloc char[w.Length * 4]` could
/// allocate 512 KB+ on crafted instructions) and zero `i + n` signed overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        bytes.len() <= i32::MAX as usize,
    ensures
        r.valid == 0u8 || r.valid == 1u8,
        (r.valid == 1u8) <==> (r.err_code == SPIRV_ERR_OK),
        r.valid == 1u8 ==> (
            bytes.len() >= (SPIRV_HEADER_WORDS + 1) * 4
            && bytes.len() % 4 == 0
        ),
))]
pub fn spirv_validate_module(bytes: &[u8], expected_exec_model: u32) -> SpirvValidateOut {
    let blen = bytes.len();
    if !spirv_is_module(bytes) {
        return SpirvValidateOut {
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            err_code: SPIRV_ERR_MAGIC,
            detail0: 0,
            detail1: 0,
            word_count: 0,
        };
    }
    if blen % 4 != 0 || blen < (SPIRV_HEADER_WORDS + 1) * 4 {
        return SpirvValidateOut {
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            err_code: SPIRV_ERR_LENGTH,
            detail0: blen as u32,
            detail1: 0,
            word_count: 0,
        };
    }
    let words: usize = blen / 4;
    let ver = read_le_u32(bytes, 4);
    let major = (ver >> 16u32) & 0xFFu32;
    let minor = (ver >> 8u32) & 0xFFu32;
    if major != SPIRV_MAX_MAJOR || minor > SPIRV_MAX_MINOR {
        return SpirvValidateOut {
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            err_code: SPIRV_ERR_VERSION,
            detail0: major,
            detail1: minor,
            word_count: words as i32,
        };
    }
    let id_bound = read_le_u32(bytes, 12);
    let schema = read_le_u32(bytes, 16);
    if id_bound == 0 || schema != 0 {
        return SpirvValidateOut {
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            err_code: SPIRV_ERR_HEADER_BOUND_SCHEMA,
            detail0: id_bound,
            detail1: schema,
            word_count: words as i32,
        };
    }

    let mut has_shader = false;
    let mut has_entry = false;
    let mut i: usize = SPIRV_HEADER_WORDS;
    while i < words {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                SPIRV_HEADER_WORDS <= i && i <= words,
                words == blen / 4,
                blen == bytes.len(),
                blen % 4 == 0,
                blen <= i32::MAX as usize,
                words >= SPIRV_HEADER_WORDS + 1,
            ]);
            verus_builtin::decreases(words - i);
        });
        let head = read_le_u32(bytes, i * 4);
        let op = head & 0xFFFFu32;
        let wc = (head >> 16u32) as usize;
        if wc == 0 || wc > words - i {
            return SpirvValidateOut {
                valid: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                err_code: SPIRV_ERR_MALFORMED_STREAM,
                detail0: i as u32,
                detail1: wc as u32,
                word_count: words as i32,
            };
        }
        if op == SPIRV_OP_CAPABILITY && wc >= 2 {
            let cap = read_le_u32(bytes, (i + 1) * 4);
            if cap == SPIRV_CAP_SHADER {
                has_shader = true;
            }
        }
        if op == SPIRV_OP_ENTRY_POINT && wc >= 4 {
            let model = read_le_u32(bytes, (i + 1) * 4);
            if model != expected_exec_model {
                return SpirvValidateOut {
                    valid: 0,
                    _pad0: 0,
                    _pad1: 0,
                    _pad2: 0,
                    err_code: SPIRV_ERR_EXEC_MODEL,
                    detail0: model,
                    detail1: expected_exec_model,
                    word_count: words as i32,
                };
            }
            // Literal "main\0" is exact word0 == 0x6E69_616D ("main") followed by a word whose
            // low byte is NUL (0x00) — or wc == 4 is impossible for 4 chars + NUL (needs >= 5 words,
            // i.e., >= 2 name words: word[i+3] == "main", word[i+4] & 0xFF == 0).
            // Note: if wc == 4 (only 1 name word), the C# Name() loop stops at end of slice and
            // STILL returns "main" when word[i+3] == 0x6E69616D! Preserve exact parity with C# Name():
            // word[i+3] == 0x6E69_616D && (wc == 4 || (word[i+4] & 0xFF) == 0).
            let name_w0 = read_le_u32(bytes, (i + 3) * 4);
            let name_ok = if name_w0 != 0x6E69_616Du32 {
                false
            } else if wc == 4 {
                true
            } else {
                (read_le_u32(bytes, (i + 4) * 4) & 0xFFu32) == 0u32
            };
            if !name_ok {
                return SpirvValidateOut {
                    valid: 0,
                    _pad0: 0,
                    _pad1: 0,
                    _pad2: 0,
                    err_code: SPIRV_ERR_ENTRY_NAME,
                    detail0: i as u32,
                    detail1: wc as u32,
                    word_count: words as i32,
                };
            }
            has_entry = true;
        }
        i += wc;
    }
    if !has_shader {
        return SpirvValidateOut {
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            err_code: SPIRV_ERR_NO_SHADER_CAP,
            detail0: 0,
            detail1: 0,
            word_count: words as i32,
        };
    }
    if !has_entry {
        return SpirvValidateOut {
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            err_code: SPIRV_ERR_NO_ENTRY,
            detail0: 0,
            detail1: 0,
            word_count: words as i32,
        };
    }
    SpirvValidateOut {
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        err_code: SPIRV_ERR_OK,
        detail0: major,
        detail1: minor,
        word_count: words as i32,
    }
}

// ===========================================================================
// 4. TextureSlots Unit-Range Disjointness (Verus-Verified)
// ===========================================================================

/// Runtime + Verus-verified check that the canonical `TextureSlots` constants satisfy every
/// bracket non-overlap and `< ResourceBase` invariant.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == true,
))]
pub const fn tex_slots_check_contract() -> bool {
    let map_ok = TEX_SLOT_MAP_BASE > TEX_SLOT_LOCAL_SHADOW
        && TEX_SLOT_MAP_BASE + TEX_SLOT_MAP_COUNT <= TEX_SLOT_POST_HDR;
    let asc_ok = TEX_SLOT_DIFFUSE < TEX_SLOT_SUN_SHADOW
        && TEX_SLOT_SUN_SHADOW < TEX_SLOT_LOCAL_SHADOW
        && TEX_SLOT_POST_HDR < TEX_SLOT_POST_BLOOM
        && TEX_SLOT_POST_BLOOM < TEX_SLOT_PROBE
        && TEX_SLOT_PROBE < TEX_SLOT_SNAPSHOT_COLOR
        && TEX_SLOT_SNAPSHOT_COLOR < TEX_SLOT_SNAPSHOT_DEPTH
        && TEX_SLOT_SNAPSHOT_DEPTH < TEX_SLOT_SCENE_DEPTH
        && TEX_SLOT_SCENE_DEPTH < TEX_SLOT_LOCAL_SHADOW_RAW
        && TEX_SLOT_LOCAL_SHADOW_RAW < TEX_SLOT_LOCAL_SHADOW_DYN_RAW
        && TEX_SLOT_LOCAL_SHADOW_DYN_RAW < TEX_SLOT_WET_MAP
        && TEX_SLOT_WET_MAP < TEX_SLOT_PLT_PALETTE
        && TEX_SLOT_PLT_PALETTE < TEX_SLOT_FLUID_FLOW_FIELD
        && TEX_SLOT_FLUID_FLOW_FIELD < TEX_SLOT_FLUID_VEL
        && TEX_SLOT_FLUID_VEL < TEX_SLOT_FLUID_NS_PRES
        && TEX_SLOT_FLUID_NS_PRES < TEX_SLOT_FLUID_NS_DIV
        && TEX_SLOT_FLUID_NS_DIV < TEX_SLOT_LIGHT_REC
        && TEX_SLOT_LIGHT_REC < TEX_SLOT_FLUID_GROUND_WET
        && TEX_SLOT_FLUID_GROUND_WET < TEX_SLOT_SUN_SHADOW_RAW
        && TEX_SLOT_SUN_SHADOW_RAW < TEX_SLOT_SUN_SHADOW_DYN_RAW
        && TEX_SLOT_SUN_SHADOW_DYN_RAW < TEX_SLOT_SKY_MAP
        && TEX_SLOT_SKY_MAP < TEX_SLOT_VFOG
        && TEX_SLOT_VFOG < TEX_SLOT_CONTENT_FB_COLOR
        && TEX_SLOT_CONTENT_FB_COLOR < TEX_SLOT_CONTENT_FB_DEPTH
        && TEX_SLOT_CONTENT_FB_DEPTH < TEX_SLOT_RESOURCE_BASE;
    map_ok && asc_ok
}

/// Detect the first texture-unit collision among a program's `(unit, name_hash)` declarations:
/// returns `-1` if no two distinct samplers claim the same unit, else the second declaration's index.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    requires
        units.len() == name_hashes.len(),
        units.len() <= i32::MAX as usize,
    ensures
        idx == -1 || (0 <= idx && (idx as usize) < units.len()),
        idx == -1 ==> forall|a: int, b: int| 0 <= a < b < units.len() as int ==>
            (units@[a] != units@[b] || name_hashes@[a] == name_hashes@[b]),
))]
pub fn tex_slots_find_collision(units: &[u32], name_hashes: &[u64]) -> i32 {
    let n = units.len();
    let mut b: usize = 0;
    while b < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                b <= n,
                n == units.len(),
                n == name_hashes.len(),
                n <= i32::MAX as usize,
                forall|p: int, q: int| 0 <= p < q < b as int ==>
                    (units@[p] != units@[q] || name_hashes@[p] == name_hashes@[q]),
            ]);
            verus_builtin::decreases(n - b);
        });
        let mut a: usize = 0;
        while a < b {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    a <= b,
                    b < n,
                    n == units.len(),
                    n == name_hashes.len(),
                    n <= i32::MAX as usize,
                    forall|p: int| 0 <= p < a as int ==>
                        (units@[p] != units@[b as int] || name_hashes@[p] == name_hashes@[b as int]),
                ]);
                verus_builtin::decreases(b - a);
            });
            if units[a] == units[b] && name_hashes[a] != name_hashes[b] {
                return b as i32;
            }
            a += 1;
        }
        b += 1;
    }
    -1
}

// ===========================================================================
// 5. Pure `#![no_std]` Float Helpers (`ln_f64`, `exp_f64`, `pow_f32`, Mat4)
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(crate) fn abs_f64(x: f64) -> f64 {
    f64::from_bits(x.to_bits() & 0x7FFF_FFFF_FFFF_FFFF)
}

/// Pure `#![no_std]` natural logarithm for positive finite `f64`, accurate to ~1e-13.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(crate) fn ln_f64(x: f64) -> f64 {
    if !x.is_finite() || x <= 0.0 {
        return f64::NAN;
    }
    let bits = x.to_bits();
    let mut e = ((bits >> 52) & 0x7FF) as i32 - 1023;
    let mut m = f64::from_bits((bits & 0x000F_FFFF_FFFF_FFFF) | (1023u64 << 52));
    if m > 1.414_213_562_373_095_1 {
        m *= 0.5;
        e += 1;
    }
    let y = (m - 1.0) / (m + 1.0);
    let y2 = y * y;
    let mut term = y;
    let mut sum = y;
    let mut k = 1i32;
    while k <= 11 {
        term *= y2;
        sum += term / ((2 * k + 1) as f64);
        k += 1;
    }
    2.0 * sum + (e as f64) * core::f64::consts::LN_2
}

/// Pure `#![no_std]` `e^x` in `f64` for `pow_f32`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(crate) fn exp_f64(xd: f64) -> f64 {
    if xd.is_nan() {
        return f64::NAN;
    }
    if xd > 709.0 {
        return f64::INFINITY;
    }
    if xd < -745.0 {
        return 0.0;
    }
    const LN2: f64 = core::f64::consts::LN_2;
    const INV_LN2: f64 = core::f64::consts::LOG2_E;
    let kf = xd * INV_LN2;
    let k = if kf >= 0.0 {
        (kf + 0.5) as i32
    } else {
        (kf - 0.5) as i32
    };
    let r = xd - (k as f64) * LN2;
    let mut sum = 1.0;
    let mut term = 1.0;
    let mut n = 1i32;
    while n <= 16 {
        term *= r / (n as f64);
        sum += term;
        n += 1;
    }
    if k > -1022 && k < 1024 {
        sum * f64::from_bits(((1023 + k) as u64) << 52)
    } else {
        0.0
    }
}

/// Pure `#![no_std]` `base^exp` for non-negative finite `base`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn pow_f32(base: f32, exp: f32) -> f32 {
    if !base.is_finite() || !exp.is_finite() {
        return 0.0;
    }
    if exp == 0.0 {
        return 1.0;
    }
    if base <= 0.0 {
        return 0.0;
    }
    if base == 1.0 {
        return 1.0;
    }
    let r = exp_f64((exp as f64) * ln_f64(base as f64)) as f32;
    if r.is_finite() { r } else { 0.0 }
}

/// Row-major `4x4` matrix multiplication (`a * b`), matching `System.Numerics.Matrix4x4`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mat4_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut o = [0.0f32; 16];
    let mut r = 0usize;
    while r < 4 {
        let ro = r * 4;
        let a0 = a[ro];
        let a1 = a[ro + 1];
        let a2 = a[ro + 2];
        let a3 = a[ro + 3];
        let mut c = 0usize;
        while c < 4 {
            o[ro + c] = a0 * b[c] + a1 * b[4 + c] + a2 * b[8 + c] + a3 * b[12 + c];
            c += 1;
        }
        r += 1;
    }
    o
}

/// Row-vector transform `[x, y, z, w] * m`, matching `Vector4.Transform(v, m)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vec4_transform_row(v: [f32; 4], m: &[f32; 16]) -> [f32; 4] {
    [
        v[0] * m[0] + v[1] * m[4] + v[2] * m[8] + v[3] * m[12],
        v[0] * m[1] + v[1] * m[5] + v[2] * m[9] + v[3] * m[13],
        v[0] * m[2] + v[1] * m[6] + v[2] * m[10] + v[3] * m[14],
        v[0] * m[3] + v[1] * m[7] + v[2] * m[11] + v[3] * m[15],
    ]
}

/// General 4x4 matrix inverse (adjugate/cofactor in `f64`), matching `Matrix4x4.Invert`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mat4_invert(m: &[f32; 16]) -> Option<[f32; 16]> {
    let a = m[0] as f64;
    let b = m[1] as f64;
    let c = m[2] as f64;
    let d = m[3] as f64;
    let e = m[4] as f64;
    let f = m[5] as f64;
    let g = m[6] as f64;
    let h = m[7] as f64;
    let i = m[8] as f64;
    let j = m[9] as f64;
    let k = m[10] as f64;
    let l = m[11] as f64;
    let m0 = m[12] as f64;
    let n = m[13] as f64;
    let o = m[14] as f64;
    let p = m[15] as f64;

    let kp_lo = k * p - l * o;
    let jp_ln = j * p - l * n;
    let jo_kn = j * o - k * n;
    let ip_lm = i * p - l * m0;
    let io_km = i * o - k * m0;
    let in_jm = i * n - j * m0;

    let a11 = f * kp_lo - g * jp_ln + h * jo_kn;
    let a12 = -(e * kp_lo - g * ip_lm + h * io_km);
    let a13 = e * jp_ln - f * ip_lm + h * in_jm;
    let a14 = -(e * jo_kn - f * io_km + g * in_jm);

    let det = a * a11 + b * a12 + c * a13 + d * a14;
    if !det.is_finite() || abs_f64(det) <= 1e-20 {
        return None;
    }
    let inv = 1.0 / det;

    let gp_ho = g * p - h * o;
    let fp_hn = f * p - h * n;
    let fo_gn = f * o - g * n;
    let ep_hm = e * p - h * m0;
    let eo_gm = e * o - g * m0;
    let en_fm = e * n - f * m0;

    let gl_hk = g * l - h * k;
    let fl_hj = f * l - h * j;
    let fk_gj = f * k - g * j;
    let el_hi = e * l - h * i;
    let ek_gi = e * k - g * i;
    let ej_fi = e * j - f * i;

    let out = [
        (a11 * inv) as f32,
        (-(b * kp_lo - c * jp_ln + d * jo_kn) * inv) as f32,
        ((b * gp_ho - c * fp_hn + d * fo_gn) * inv) as f32,
        (-(b * gl_hk - c * fl_hj + d * fk_gj) * inv) as f32,
        (a12 * inv) as f32,
        ((a * kp_lo - c * ip_lm + d * io_km) * inv) as f32,
        (-(a * gp_ho - c * ep_hm + d * eo_gm) * inv) as f32,
        ((a * gl_hk - c * el_hi + d * ek_gi) * inv) as f32,
        (a13 * inv) as f32,
        (-(a * jp_ln - b * ip_lm + d * in_jm) * inv) as f32,
        ((a * fp_hn - b * ep_hm + d * en_fm) * inv) as f32,
        (-(a * fl_hj - b * el_hi + d * ej_fi) * inv) as f32,
        (a14 * inv) as f32,
        ((a * jo_kn - b * io_km + c * in_jm) * inv) as f32,
        (-(a * fo_gn - b * eo_gm + c * en_fm) * inv) as f32,
        ((a * fk_gj - b * ek_gi + c * ej_fi) * inv) as f32,
    ];
    Some(out)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn mat4_look_at_rh(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> [f32; 16] {
    let z = v3_norm_safe(v3_sub(eye, target), [0.0, 0.0, 1.0]);
    let x = v3_norm_safe(v3_cross(up, z), [1.0, 0.0, 0.0]);
    let y = v3_cross(z, x);
    [
        x[0], y[0], z[0], 0.0,
        x[1], y[1], z[1], 0.0,
        x[2], y[2], z[2], 0.0,
        -v3_dot(x, eye), -v3_dot(y, eye), -v3_dot(z, eye), 1.0,
    ]
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn mat4_ortho_rh_d3d(w: f32, h: f32, z_near: f32, z_far: f32) -> [f32; 16] {
    let sw = if w.is_finite() && abs_f32(w) > 1e-6 { w } else { 1.0 };
    let sh = if h.is_finite() && abs_f32(h) > 1e-6 { h } else { 1.0 };
    let dz = z_near - z_far;
    let sdz = if dz.is_finite() && abs_f32(dz) > 1e-6 { dz } else { -1.0 };
    [
        2.0 / sw, 0.0, 0.0, 0.0,
        0.0, 2.0 / sh, 0.0, 0.0,
        0.0, 0.0, 1.0 / sdz, 0.0,
        0.0, 0.0, z_near / sdz, 1.0,
    ]
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn mat4_persp_fov_rh_d3d(fov: f32, aspect: f32, z_near: f32, z_far: f32) -> [f32; 16] {
    let half = clamp_f32(fov * 0.5, 1e-4, core::f32::consts::FRAC_PI_2 - 1e-4);
    let y_scale = 1.0 / tan_f32(half);
    let asp = if aspect.is_finite() && aspect > 1e-4 { aspect } else { 1.0 };
    let x_scale = y_scale / asp;
    let dz = z_near - z_far;
    let sdz = if dz.is_finite() && abs_f32(dz) > 1e-6 { dz } else { -1.0 };
    [
        x_scale, 0.0, 0.0, 0.0,
        0.0, y_scale, 0.0, 0.0,
        0.0, 0.0, z_far / sdz, -1.0,
        0.0, 0.0, (z_near * z_far) / sdz, 0.0,
    ]
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
const D3D_TO_GL_CLIP_Z: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0,
    0.0, 1.0, 0.0, 0.0,
    0.0, 0.0, 2.0, 0.0,
    0.0, 0.0, -1.0, 1.0,
];

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn v3_norm_safe(v: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    if !v[0].is_finite() || !v[1].is_finite() || !v[2].is_finite() {
        return fallback;
    }
    let lsq = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if !lsq.is_finite() || lsq <= 1e-12 {
        return fallback;
    }
    let inv = 1.0 / sqrt_f32(lsq);
    [v[0] * inv, v[1] * inv, v[2] * inv]
}

// ===========================================================================
// 6. ShadowMath (`managed/Alloy/Core/ShadowMath.cs`)
// ===========================================================================

/// Verus-verified cascade divisor bit-shift (`0..=30`), fixing C# `1 << (count - 1 - i)`
/// shift-wraparound and negative `1 << 31` bug when `count >= 32`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(sh =>
    ensures
        sh <= 30u32,
))]
pub const fn shadow_cascade_shift(i: i32, count: i32) -> u32 {
    let c = if count < 1 { 1 } else { count };
    let ci = if i < 0 {
        0
    } else if i >= c {
        c - 1
    } else {
        i
    };
    let diff = (c as i64) - 1i64 - (ci as i64);
    if diff <= 0 {
        0u32
    } else if diff > 30 {
        30u32
    } else {
        diff as u32
    }
}

/// Half-extent of sun cascade `i` of `count` (`ShadowMath.CascadeRadius`), guarded against
/// shift overflow and non-finite/negative `max_dist`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_cascade_radius(i: i32, count: i32, max_dist: f32) -> f32 {
    if !max_dist.is_finite() || max_dist <= 0.0 {
        return 0.0;
    }
    let sh = shadow_cascade_shift(i, count);
    max_dist / ((1u32 << sh) as f32)
}

/// Sun penumbra scale in texels per unit stored depth (`ShadowMath.SunPenumbraScale`).
/// Fixes C# `Tan(>=90deg)` Inf/negative blowup and NaN propagation.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_sun_penumbra_scale(angle_deg: f32, map_size: i32) -> f32 {
    if !angle_deg.is_finite() || angle_deg <= 0.0 || map_size <= 0 {
        return 0.0;
    }
    let clamped = min_f32(angle_deg, 179.0);
    tan_f32(clamped * (core::f32::consts::PI / 360.0)) * (map_size as f32)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_normalize_dir(v: [f32; 3]) -> [f32; 3] {
    v3_norm_safe(v, [0.0, 0.0, -1.0])
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_perpendicular_up(dir: [f32; 3]) -> [f32; 3] {
    if abs_f32(dir[2]) < 0.99 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    }
}

/// Hysteresis on +Z/+X up-axis switch (`ShadowMath.LatchUpX`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_latch_up_x(up_x: bool, light_dir: [f32; 3]) -> bool {
    let z = abs_f32(shadow_normalize_dir(light_dir)[2]);
    if up_x {
        !(z < 0.98)
    } else {
        z >= 0.99
    }
}

/// Directional light view-projection with texel snapping (`ShadowMath.DirectionalLightViewProj`).
/// `up_x_mode`: `< 0` auto (`PerpendicularUp`), `0` force `+Z`, `> 0` force `+X`.
/// Fixes C# divide-by-zero/NaN when `radius <= 0` or non-finite inputs arrive.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_directional_vp(
    light_dir: [f32; 3],
    center: [f32; 3],
    radius: f32,
    upstream_margin: f32,
    map_size: i32,
    up_x_mode: i8,
) -> [f32; 16] {
    let dir = shadow_normalize_dir(light_dir);
    let r = if radius.is_finite() && radius > 1e-4 {
        radius
    } else {
        1.0
    };
    let margin = if upstream_margin.is_finite() && upstream_margin >= 0.0 {
        upstream_margin
    } else {
        0.0
    };
    let mut c = [
        if center[0].is_finite() { center[0] } else { 0.0 },
        if center[1].is_finite() { center[1] } else { 0.0 },
        if center[2].is_finite() { center[2] } else { 0.0 },
    ];
    let up0 = if up_x_mode < 0 {
        shadow_perpendicular_up(dir)
    } else if up_x_mode > 0 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let right = v3_norm_safe(v3_cross(up0, dir), [1.0, 0.0, 0.0]);
    let up = v3_cross(dir, right);
    if map_size > 0 {
        let texel = (2.0 * r) / (map_size as f32);
        if texel.is_finite() && texel > 1e-9 {
            let cr = round_ties_even_f32(v3_dot(c, right) / texel) * texel;
            let cu = round_ties_even_f32(v3_dot(c, up) / texel) * texel;
            let cd = round_ties_even_f32(v3_dot(c, dir) / texel) * texel;
            c = [
                right[0] * cr + up[0] * cu + dir[0] * cd,
                right[1] * cr + up[1] * cu + dir[1] * cd,
                right[2] * cr + up[2] * cu + dir[2] * cd,
            ];
        }
    }
    let dist = r + margin;
    let eye = [c[0] - dir[0] * dist, c[1] - dir[1] * dist, c[2] - dir[2] * dist];
    let view = mat4_look_at_rh(eye, c, up);
    let proj = mat4_ortho_rh_d3d(2.0 * r, 2.0 * r, 0.0, 2.0 * r + margin);
    let vp = mat4_mul(&view, &proj);
    mat4_mul(&vp, &D3D_TO_GL_CLIP_Z)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_cube_face_basis(face: i32) -> ([f32; 3], [f32; 3]) {
    match face {
        0 => ([1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
        1 => ([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
        2 => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        3 => ([0.0, -1.0, 0.0], [0.0, 0.0, -1.0]),
        4 => ([0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
        _ => ([0.0, 0.0, -1.0], [0.0, -1.0, 0.0]),
    }
}

/// Point-light 90deg cube face view-projection (`ShadowMath.PointLightFaceViewProj`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_point_face_vp(light_pos: [f32; 3], face: i32, near: f32, far: f32) -> [f32; 16] {
    let (fwd, up) = shadow_cube_face_basis(face);
    let target = [
        light_pos[0] + fwd[0],
        light_pos[1] + fwd[1],
        light_pos[2] + fwd[2],
    ];
    let n = if near.is_finite() && near > 1e-4 { near } else { 0.1 };
    let f = if far.is_finite() && far > n + 1e-4 { far } else { n + 1.0 };
    let view = mat4_look_at_rh(light_pos, target, up);
    let proj = mat4_persp_fov_rh_d3d(core::f32::consts::FRAC_PI_2, 1.0, n, f);
    let vp = mat4_mul(&view, &proj);
    mat4_mul(&vp, &D3D_TO_GL_CLIP_Z)
}

/// Cube face view matrix alone (`ShadowMath.CubeFaceView`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_cube_face_view(eye: [f32; 3], face: i32) -> [f32; 16] {
    let (fwd, up) = shadow_cube_face_basis(face);
    mat4_look_at_rh(eye, [eye[0] + fwd[0], eye[1] + fwd[1], eye[2] + fwd[2]], up)
}

/// Linearize point-light face depth (`ShadowMath.LinearizeFaceDepth`), guarded against div-by-zero & NaN.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_linearize_face_depth(sd: f32, near: f32, far: f32) -> f32 {
    if !sd.is_finite() || !near.is_finite() || !far.is_finite() || near <= 0.0 || far <= 0.0 {
        return 0.0;
    }
    let denom = far - sd * (far - near);
    if !denom.is_finite() || abs_f32(denom) < 1e-7 {
        far
    } else {
        (near * far) / denom
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn shadow_camera_basis(
    cam_fwd: [f32; 3],
    fovy: f32,
    aspect: f32,
) -> ([f32; 3], [f32; 3], [f32; 3], f32, f32) {
    let fwd = v3_norm_safe(cam_fwd, [0.0, 0.0, -1.0]);
    let raw_r = v3_cross(fwd, [0.0, 0.0, 1.0]);
    let right = if v3_dot(raw_r, raw_r) < 1e-6 {
        [1.0, 0.0, 0.0]
    } else {
        v3_norm_safe(raw_r, [1.0, 0.0, 0.0])
    };
    let up = v3_cross(right, fwd);
    let safe_fovy = if fovy.is_finite() && fovy > 0.0 {
        fovy
    } else {
        45.0
    };
    let raw_half = safe_fovy * if safe_fovy > 3.2 { core::f32::consts::PI / 360.0 } else { 0.5 };
    let half_y = clamp_f32(raw_half, 1e-4, core::f32::consts::FRAC_PI_2 - 1e-4);
    let tan_y = tan_f32(half_y);
    let asp = if aspect.is_finite() && aspect > 1e-4 { aspect } else { 1.0 };
    (fwd, right, up, tan_y * asp, tan_y)
}

/// Sphere-vs-camera-frustum test (`ShadowMath.SphereInCameraFrustum`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_sphere_in_frustum(
    p: [f32; 3],
    r: f32,
    cam_pos: [f32; 3],
    look_at: [f32; 3],
    fovy: f32,
    aspect: f32,
    near: f32,
    far: f32,
) -> bool {
    let fwd_raw = v3_sub(look_at, cam_pos);
    let flsq = v3_dot(fwd_raw, fwd_raw);
    if !flsq.is_finite() || flsq < 1e-8 || !r.is_finite() {
        return true;
    }
    let (fwd, right, up, tan_x, tan_y) = shadow_camera_basis(fwd_raw, fovy, aspect);
    let d = v3_sub(p, cam_pos);
    let vx = v3_dot(d, right);
    let vy = v3_dot(d, up);
    let depth = v3_dot(d, fwd);
    if depth + r < near || depth - r > far {
        return false;
    }
    if (abs_f32(vx) - depth * tan_x) / sqrt_f32(1.0 + tan_x * tan_x) > r {
        return false;
    }
    if (abs_f32(vy) - depth * tan_y) / sqrt_f32(1.0 + tan_y * tan_y) > r {
        return false;
    }
    true
}

/// Build 6 inward-facing receiver frustum planes (`ShadowMath.ReceiverPlanes`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_receiver_planes(
    cam_pos: [f32; 3],
    cam_fwd: [f32; 3],
    fovy: f32,
    aspect: f32,
    near: f32,
    far: f32,
    slack: f32,
) -> [CullPlanePod; 6] {
    let keep_all = CullPlanePod {
        nx: 0.0,
        ny: 0.0,
        nz: 1.0,
        offset: f32::INFINITY,
    };
    let flsq = v3_dot(cam_fwd, cam_fwd);
    if !flsq.is_finite() || flsq < 1e-8 {
        return [keep_all; 6];
    }
    let s = if slack.is_finite() { slack } else { 0.0 };
    let (fwd, right, up, tan_x, tan_y) = shadow_camera_basis(cam_fwd, fovy, aspect);
    let nl = v3_norm_safe(
        [
            fwd[0] * tan_x + right[0],
            fwd[1] * tan_x + right[1],
            fwd[2] * tan_x + right[2],
        ],
        right,
    );
    let nr = v3_norm_safe(
        [
            fwd[0] * tan_x - right[0],
            fwd[1] * tan_x - right[1],
            fwd[2] * tan_x - right[2],
        ],
        [-right[0], -right[1], -right[2]],
    );
    let nb = v3_norm_safe(
        [
            fwd[0] * tan_y + up[0],
            fwd[1] * tan_y + up[1],
            fwd[2] * tan_y + up[2],
        ],
        up,
    );
    let nt = v3_norm_safe(
        [
            fwd[0] * tan_y - up[0],
            fwd[1] * tan_y - up[1],
            fwd[2] * tan_y - up[2],
        ],
        [-up[0], -up[1], -up[2]],
    );
    [
        CullPlanePod {
            nx: fwd[0],
            ny: fwd[1],
            nz: fwd[2],
            offset: -v3_dot(fwd, cam_pos) - near + s,
        },
        CullPlanePod {
            nx: -fwd[0],
            ny: -fwd[1],
            nz: -fwd[2],
            offset: v3_dot(fwd, cam_pos) + far + s,
        },
        CullPlanePod {
            nx: nl[0],
            ny: nl[1],
            nz: nl[2],
            offset: s - v3_dot(nl, cam_pos),
        },
        CullPlanePod {
            nx: nr[0],
            ny: nr[1],
            nz: nr[2],
            offset: s - v3_dot(nr, cam_pos),
        },
        CullPlanePod {
            nx: nb[0],
            ny: nb[1],
            nz: nb[2],
            offset: s - v3_dot(nb, cam_pos),
        },
        CullPlanePod {
            nx: nt[0],
            ny: nt[1],
            nz: nt[2],
            offset: s - v3_dot(nt, cam_pos),
        },
    ]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_reaches(
    planes: &[CullPlanePod; 6],
    p0: [f32; 3],
    r0: f32,
    p1: [f32; 3],
    r1: f32,
) -> bool {
    let mut i = 0usize;
    while i < 6 {
        let pl = planes[i];
        let d0 = pl.nx * p0[0] + pl.ny * p0[1] + pl.nz * p0[2] + pl.offset;
        let d1 = pl.nx * p1[0] + pl.ny * p1[1] + pl.nz * p1[2] + pl.offset;
        if d0 < -r0 && d1 < -r1 {
            return false;
        }
        i += 1;
    }
    true
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_sun_reaches(
    planes: &[CullPlanePod; 6],
    c: [f32; 3],
    r: f32,
    dir: [f32; 3],
    focus: [f32; 3],
    along: f32,
) -> bool {
    if !r.is_finite() || !along.is_finite() {
        return true;
    }
    let t = v3_dot(v3_sub(c, focus), dir);
    let ext = max_f32(0.0, along - t);
    let p1 = [c[0] + dir[0] * ext, c[1] + dir[1] * ext, c[2] + dir[2] * ext];
    shadow_reaches(planes, c, r, p1, r)
}

/// Local-light tangent-cone receiver test (`ShadowMath.CubeShadowReaches`).
/// Fixes C# NaN/tiny-denominator blowup when `dist` is NaN or `dist - r < 1e-6`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_cube_reaches(
    planes: &[CullPlanePod; 6],
    c: [f32; 3],
    r: f32,
    light: [f32; 3],
    reach: f32,
) -> bool {
    if !r.is_finite() || !reach.is_finite() || reach <= 0.0 {
        return true;
    }
    let d = v3_sub(c, light);
    let dist = sqrt_f32(v3_dot(d, d));
    if !dist.is_finite() || dist <= r + 1e-6 {
        return true;
    }
    let k = 1.0 / (dist - r);
    let s = reach / dist;
    let p1 = [light[0] + d[0] * s, light[1] + d[1] * s, light[2] + d[2] * s];
    shadow_reaches(planes, c, r * dist * k, p1, r * reach * k)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_camera_ground_focus(cam_pos: [f32; 3], cam_rot: [f32; 4], dist: f32) -> [f32; 3] {
    if !dist.is_finite() || dist <= 0.0 {
        return cam_pos;
    }
    let fwd = quat_transform(cam_rot, [0.0, 0.0, -1.0]);
    [
        cam_pos[0] + fwd[0] * dist,
        cam_pos[1] + fwd[1] * dist,
        cam_pos[2] + fwd[2] * dist,
    ]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shadow_world_to_light_ndc(vp: &[f32; 16], world: [f32; 3]) -> [f32; 3] {
    let c = vec4_transform_row([world[0], world[1], world[2], 1.0], vp);
    if c[3].is_finite() && abs_f32(c[3]) > 1e-12 {
        [c[0] / c[3], c[1] / c[3], c[2] / c[3]]
    } else {
        [c[0], c[1], c[2]]
    }
}

// ===========================================================================
// 7. SkyMath (`managed/Alloy/Core/SkyMath.cs`)
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sky_radius(k: i32, range_m: f32) -> f32 {
    let rm = if range_m.is_finite() && range_m > SKY_NEAR_M {
        range_m
    } else {
        SKY_NEAR_M
    };
    let t = (k as f32) / ((SKY_STEPS - 1) as f32);
    SKY_NEAR_M * pow_f32(rm / SKY_NEAR_M, t)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sky_dir(j: i32) -> [f32; 2] {
    let a = (j as f32) * (core::f32::consts::TAU / (SKY_DIRS as f32));
    [cos_f32(a), sin_f32(a)]
}

/// Cosine-weighted sky openness from `SKY_DIRS * SKY_STEPS (32)` height taps (`SkyMath.Openness`).
/// Fixes C# OOB panic on short slices and NaN propagation on non-finite heights.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sky_openness(z: f32, heights: &[f32], range_m: f32) -> f32 {
    if !z.is_finite() || heights.len() < SKY_DIRS * SKY_STEPS {
        return 1.0;
    }
    let mut radii = [1.0f32; SKY_STEPS];
    let mut k = 0usize;
    while k < SKY_STEPS {
        radii[k] = max_f32(sky_radius(k as i32, range_m), 1e-4);
        k += 1;
    }
    let mut sum = 0.0f32;
    let mut j = 0usize;
    while j < SKY_DIRS {
        let mut tmax = 0.0f32;
        let mut s = 0usize;
        while s < SKY_STEPS {
            let h = heights[j * SKY_STEPS + s];
            if h.is_finite() {
                let e = (h - z) / radii[s];
                if e > tmax {
                    tmax = e;
                }
            }
            s += 1;
        }
        sum += 1.0 / (1.0 + tmax * tmax);
        j += 1;
    }
    sum / (SKY_DIRS as f32)
}

/// NaN-safe sky ambient scale (`SkyMath.Term`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sky_term(
    dz: f32,
    open: f32,
    strength: f32,
    step_m: f32,
    cover_m: f32,
    rise_m: f32,
) -> f32 {
    if !dz.is_finite() || !open.is_finite() || !strength.is_finite() {
        return 1.0;
    }
    let r = if rise_m.is_finite() { max_f32(rise_m, 1e-3) } else { 1e-3 };
    let c = if cover_m.is_finite() { max_f32(cover_m, 1e-3) } else { 1e-3 };
    let st = if step_m.is_finite() { step_m } else { 0.0 };
    let t_rise = clamp_f32((dz - st) / r, 0.0, 1.0);
    let mut v = open + (1.0 - open) * t_rise;
    v *= 1.0 - clamp_f32(-dz / c, 0.0, 1.0);
    1.0 - strength * (1.0 - v)
}

/// Overhead sky-view fit (`SkyMath.Fit`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sky_fit(extent_x: f32, extent_y: f32, map_size: i32, pad_m: f32) -> SkyFitOut {
    if !extent_x.is_finite()
        || !extent_y.is_finite()
        || extent_x <= 0.0
        || extent_y <= 0.0
        || map_size <= 0
    {
        return SkyFitOut::default();
    }
    let pad = if pad_m.is_finite() && pad_m > 0.0 { pad_m } else { 0.0 };
    let radius = max_f32(max_f32(extent_x, extent_y) * 0.5 + pad, SKY_MIN_RADIUS_M);
    let centre = [extent_x * 0.5, extent_y * 0.5, 0.0];
    let vp = shadow_directional_vp([0.0, 0.0, -1.0], centre, radius, radius, map_size, 1);
    let inv = match mat4_invert(&vp) {
        Some(m) => m,
        None => return SkyFitOut::default(),
    };
    let w0 = vec4_transform_row([0.0, 0.0, -1.0, 1.0], &inv);
    let w1 = vec4_transform_row([0.0, 0.0, 1.0, 1.0], &inv);
    if abs_f32(w0[3]) < 1e-12 || abs_f32(w1[3]) < 1e-12 {
        return SkyFitOut::default();
    }
    let z0 = w0[2] / w0[3];
    let z1 = w1[2] / w1[3];
    SkyFitOut {
        vp,
        z_at0: z0,
        z_per_depth: z1 - z0,
        uv_per_metre: 0.5 / radius,
        centre_x: centre[0],
        centre_y: centre[1],
        centre_z: centre[2],
        radius,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Map world point into overhead sky-fit UV (`SkyMath.Uv`), guarded against `w == 0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sky_uv(vp: &[f32; 16], p: [f32; 3]) -> [f32; 2] {
    let c = vec4_transform_row([p[0], p[1], p[2], 1.0], vp);
    if !c[3].is_finite() || abs_f32(c[3]) < 1e-12 {
        return [0.5, 0.5];
    }
    [(c[0] / c[3]) * 0.5 + 0.5, (c[1] / c[3]) * 0.5 + 0.5]
}

// ===========================================================================
// 8. WorldDepth Reversed-Z ADR 0053 (`managed/Alloy/Core/WorldDepth.cs`)
// ===========================================================================

/// Reversed-Z depth decode terms `(A, B)` for `linear = A / (d + B)` (`WorldDepth.Decode`).
/// Fixes C# divide-by-zero / NaN when `far <= near` or inputs are non-finite.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn world_depth_decode(near: f32, far: f32) -> WorldDepthDecodeOut {
    if !near.is_finite() || !far.is_finite() || near <= 0.0 || far <= near {
        return WorldDepthDecodeOut { a: 0.0, b: 0.0 };
    }
    let span = (far as f64) - (near as f64);
    if span <= 1e-12 {
        return WorldDepthDecodeOut { a: 0.0, b: 0.0 };
    }
    WorldDepthDecodeOut {
        a: (((far as f64) * (near as f64)) / span) as f32,
        b: ((near as f64) / span) as f32,
    }
}

/// Linearize reversed-Z depth `d` in `[0, 1]` to metres from eye (`A / (d + B)`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn world_depth_linearize(d: f32, near: f32, far: f32) -> f32 {
    if !d.is_finite() || !near.is_finite() || !far.is_finite() || near <= 0.0 || far <= near {
        return far;
    }
    let dec = world_depth_decode(near, far);
    let denom = d + dec.b;
    if !denom.is_finite() || abs_f32(denom) < 1e-9 {
        far
    } else {
        clamp_f32(dec.a / denom, near, far)
    }
}

/// Fold GL projection/VP into reversed-Z `[1..0]` in `f64` (`WorldDepth.Fold`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn world_depth_fold(gl: &[f32; 16]) -> [f32; 16] {
    let mut m = *gl;
    m[2] = (0.5 * ((gl[3] as f64) - (gl[2] as f64))) as f32;
    m[6] = (0.5 * ((gl[7] as f64) - (gl[6] as f64))) as f32;
    m[10] = (0.5 * ((gl[11] as f64) - (gl[10] as f64))) as f32;
    m[14] = (0.5 * ((gl[15] as f64) - (gl[14] as f64))) as f32;
    m
}

/// Inverse of `world_depth_fold` back to GL clip `[-1..1]` (`WorldDepth.Unfold`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn world_depth_unfold(folded: &[f32; 16]) -> [f32; 16] {
    let mut m = *folded;
    m[2] = ((folded[3] as f64) - 2.0 * (folded[2] as f64)) as f32;
    m[6] = ((folded[7] as f64) - 2.0 * (folded[6] as f64)) as f32;
    m[10] = ((folded[11] as f64) - 2.0 * (folded[10] as f64)) as f32;
    m[14] = ((folded[15] as f64) - 2.0 * (folded[14] as f64)) as f32;
    m
}

/// Fold GL matrix into GL window depth `[0..1]` (`WorldDepth.FoldGl`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn world_depth_fold_gl(gl: &[f32; 16]) -> [f32; 16] {
    let mut m = *gl;
    m[2] = (0.5 * ((gl[2] as f64) + (gl[3] as f64))) as f32;
    m[6] = (0.5 * ((gl[6] as f64) + (gl[7] as f64))) as f32;
    m[10] = (0.5 * ((gl[10] as f64) + (gl[11] as f64))) as f32;
    m[14] = (0.5 * ((gl[14] as f64) + (gl[15] as f64))) as f32;
    m
}

/// Eye-pull clip-z bias (`WorldDepth.Pull`), guarded against `far == +inf` / non-finite planes.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn world_depth_pull(near: f32, far: f32) -> f32 {
    if !near.is_finite() || !far.is_finite() || near <= 0.0 || far <= near {
        return 0.0;
    }
    let dec = world_depth_decode(near, far);
    dec.a * (WORLD_DEPTH_EYE_PULL / (1.0 - WORLD_DEPTH_EYE_PULL))
}

// ===========================================================================
// 9. End-to-End Verus Proof Lemmas
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves `Std140` alignment soundness across all GLSL power-of-two alignments (4, 8, 16),
    /// `FrameGraph` transient interval aliasing disjointness, and `TextureSlots` non-collision.
    pub fn prove_std140_framegraph_and_slots(
        offset: u32,
        align: u32,
        a_first: u32,
        a_last: u32,
        b_first: u32,
        b_last: u32,
    )
        requires
            spec_is_pow2_u32(align),
            offset <= u32::MAX - align,
            a_first <= a_last,
            b_first <= b_last,
    {
        let aligned = std140_align_up(offset, align);
        assert(aligned.is_some());
        let a = aligned.unwrap();
        assert(a >= offset && a % align == 0u32 && a - offset < align);

        let disj = frame_graph_intervals_disjoint(a_first, a_last, b_first, b_last);
        if disj {
            assert(a_last < b_first || b_last < a_first);
        }

        // Canonical TextureSlots contract holds unconditionally (zero collisions across brackets)
        let ok = tex_slots_check_contract();
        assert(ok);
        // Verify map block [3..10) is strictly disjoint from LocalShadow (2) and PostHdr (10)
        assert(TEX_SLOT_LOCAL_SHADOW < TEX_SLOT_MAP_BASE);
        assert(TEX_SLOT_MAP_BASE + TEX_SLOT_MAP_COUNT <= TEX_SLOT_POST_HDR);
        // Verify all fixed lit/post/content slots sit strictly below dynamic ResourceBase (35)
        assert(TEX_SLOT_VFOG < TEX_SLOT_CONTENT_FB_COLOR);
        assert(TEX_SLOT_CONTENT_FB_DEPTH < TEX_SLOT_RESOURCE_BASE);
    }
}
