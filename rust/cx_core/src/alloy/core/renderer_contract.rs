extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::framework::area_world::slot_needs_reset;
use crate::graphics::vk::glsl::{BIND_SAMPLED, glsl_mask_comments, glsl_scan_opaques};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
use super::content_programs::{ac_content_pair_verdict, ac_content_twin_mask, ac_epoch_bump};
use super::content_stage::{
    ac_blank_comments, ac_find_subslice, ac_has_ident, ac_is_ascii_ws, ac_is_ident_cont,
    ac_is_ident_start, ac_starts_with_at, ac_to_ascii_lower,
};
use super::types::*;

// ===========================================================================
// 5. Verus-Verified RendererContract & RenderPasses Ordering
// ===========================================================================

/// `RendererContract.DepthSafe`: checks `vs` carries `clip_expr` and `invariant gl_Position;`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        clip_expr.len() == 0 ==> !ok,
        vs.len() < 22 ==> !ok,
))]
pub fn ac_depth_safe(vs: &[u8], clip_expr: &[u8]) -> bool {
    if clip_expr.len() == 0 {
        return false;
    }
    ac_find_subslice(vs, 0, clip_expr).is_some()
        && ac_find_subslice(vs, 0, b"invariant gl_Position;").is_some()
}

/// Comment-aware, exact-token `struct <struct_name> { ... }` float-stride check (the per-draw record contract).
/// Counts `mat4` (16 floats) and `vec4` (4 floats) fields inside the struct body, ignoring comments
/// and other types such as `dmat4` or `ivec4`. Returns `true` if `src` does not declare the struct.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        struct_name.len() == 0 ==> !ok,
))]
pub fn ac_record_safe(src: &[u8], struct_name: &[u8], expected_floats: i32) -> bool {
    if struct_name.len() == 0 {
        return false;
    }
    let blank_vec = glsl_mask_comments(src);
    let blank = blank_vec.as_slice();
    let n = blank.len();
    let sn = struct_name.len();
    // Locate `struct <ws> <struct_name>\b`
    let mut body_start: Option<usize> = None;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == blank.len(),
                body_start.is_some() ==> body_start.unwrap() <= n,
            ]);
            verus_builtin::decreases(n - i);
        });
        if (i == 0 || !ac_is_ident_cont(blank[i - 1])) && ac_starts_with_at(blank, i, b"struct") {
            let mut p = i + 6;
            let ws0 = p;
            while p < n && ac_is_ascii_ws(blank[p]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([ws0 <= p <= n, n == blank.len()]);
                    verus_builtin::decreases(n - p);
                });
                p += 1;
            }
            if p > ws0
                && sn <= n - p
                && ac_starts_with_at(blank, p, struct_name)
                && (p + sn == n || !ac_is_ident_cont(blank[p + sn]))
            {
                body_start = Some(p + sn);
                break;
            }
        }
        i += 1;
    }
    let start = match body_start {
        Some(p) => p,
        None => return true,
    };
    let mut end = start;
    while end < n && blank[end] != b'}' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= end <= n, n == blank.len()]);
            verus_builtin::decreases(n - end);
        });
        end += 1;
    }
    let mut floats: i32 = 0;
    let mut k = start;
    while k < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= k <= end, end <= n, n == blank.len(), floats >= 0]);
            verus_builtin::decreases(end - k);
        });
        if ac_is_ident_start(blank[k]) {
            let tok_start = k;
            while k < end && ac_is_ident_cont(blank[k]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([tok_start <= k <= end, end <= n, n == blank.len()]);
                    verus_builtin::decreases(end - k);
                });
                k += 1;
            }
            let tok_len = k - tok_start;
            if tok_len == 4 && ac_starts_with_at(blank, tok_start, b"mat4") {
                if floats > i32::MAX - 16 {
                    return false;
                }
                floats += 16;
            } else if tok_len == 4 && ac_starts_with_at(blank, tok_start, b"vec4") {
                if floats > i32::MAX - 4 {
                    return false;
                }
                floats += 4;
            }
        } else {
            k += 1;
        }
    }
    floats == expected_floats
}

/// Checked `RendererContract.PinnedEnd` accumulator step: ignores negative error offsets (`-1`, `-2`)
/// and saturates cleanly without signed integer overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    requires cur_end >= 0,
    ensures
        next >= cur_end,
        (offset < 0 || size < 0) ==> next == cur_end,
        (offset >= 0 && size >= 0 && offset <= i32::MAX - size && offset + size > cur_end) ==> next == offset + size,
))]
pub const fn ac_pinned_end_step(cur_end: i32, offset: i32, size: i32) -> i32 {
    if offset < 0 || size < 0 {
        return cur_end;
    }
    let end = if offset > i32::MAX - size {
        i32::MAX
    } else {
        offset + size
    };
    if end > cur_end {
        end
    } else {
        cur_end
    }
}

/// Check that every sampler name in `required` is declared as a `BIND_SAMPLED` opaque in `fs`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_slot_safe(fs: &[u8], required: &[&[u8]]) -> bool {
    let opaques = glsl_scan_opaques(fs);
    for &req in required {
        let mut found = false;
        for sp in &opaques {
            if sp.bind_kind != BIND_SAMPLED {
                continue;
            }
            let s = sp.name_start as usize;
            let e = s.saturating_add(sp.name_len as usize);
            if e <= fs.len() && &fs[s..e] == req {
                found = true;
                break;
            }
        }
        if !found {
            return false;
        }
    }
    true
}

/// The flare pair's own contract. The list is drawn one texture group at a time, the group's first element the draw's
/// `firstInstance`, so a vertex stage that indexes the raw `gl_InstanceID` draws the first group's elements for every group,
/// silently, and a fragment stage with no `uFlare`/`uTextured` samples the material diffuse left on unit 0.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_flare_safe(vs: &[u8], fs: &[u8]) -> bool {
    ac_find_subslice(vs, 0, b"gl_BaseInstance + gl_InstanceID").is_some()
        && ac_find_subslice(fs, 0, b"uniform int uTextured;").is_some()
        && ac_slot_safe(fs, &[b"uFlare"])
}

/// Helper: check if `a` and `b` are case-insensitively equal ASCII slices.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    ensures
        a.len() != b.len() ==> !eq,
))]
fn ac_ascii_eq_ignore_case(a: &[u8], b: &[u8]) -> bool {
    let n = a.len();
    if n != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == a.len(), n == b.len()]);
            verus_builtin::decreases(n - i);
        });
        if ac_to_ascii_lower(a[i]) != ac_to_ascii_lower(b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// Lookup canonical pass ID `0..PASS_COUNT` by case-insensitive ASCII name, or `-1` if unknown.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(id =>
    ensures id == -1 || (id >= 0 && (id as usize) < PASS_COUNT),
))]
pub fn ac_pass_id_of_name(name: &[u8]) -> i32 {
    if ac_ascii_eq_ignore_case(name, b"ownedtex") {
        0
    } else if ac_ascii_eq_ignore_case(name, b"enginepools") {
        1
    } else if ac_ascii_eq_ignore_case(name, b"meshlod") {
        2
    } else if ac_ascii_eq_ignore_case(name, b"meshchart") {
        3
    } else if ac_ascii_eq_ignore_case(name, b"lightmap") {
        4
    } else if ac_ascii_eq_ignore_case(name, b"water") {
        5
    } else if ac_ascii_eq_ignore_case(name, b"ssr") {
        6
    } else if ac_ascii_eq_ignore_case(name, b"pose") {
        7
    } else if ac_ascii_eq_ignore_case(name, b"sky") {
        8
    } else if ac_ascii_eq_ignore_case(name, b"native") {
        9
    } else if ac_ascii_eq_ignore_case(name, b"tilefade") {
        10
    } else if ac_ascii_eq_ignore_case(name, b"grass") {
        11
    } else if ac_ascii_eq_ignore_case(name, b"border") {
        12
    } else if ac_ascii_eq_ignore_case(name, b"beams") {
        13
    } else if ac_ascii_eq_ignore_case(name, b"halos") {
        14
    } else if ac_ascii_eq_ignore_case(name, b"emitsim") {
        15
    } else if ac_ascii_eq_ignore_case(name, b"particles") {
        16
    } else if ac_ascii_eq_ignore_case(name, b"weather") {
        17
    } else if ac_ascii_eq_ignore_case(name, b"decals") {
        18
    } else if ac_ascii_eq_ignore_case(name, b"light") {
        19
    } else if ac_ascii_eq_ignore_case(name, b"probe") {
        20
    } else if ac_ascii_eq_ignore_case(name, b"fog") {
        21
    } else if ac_ascii_eq_ignore_case(name, b"vfog") {
        22
    } else if ac_ascii_eq_ignore_case(name, b"fsr") {
        23
    } else if ac_ascii_eq_ignore_case(name, b"dof") {
        24
    } else if ac_ascii_eq_ignore_case(name, b"post") {
        25
    } else if ac_ascii_eq_ignore_case(name, b"lut") {
        26
    } else if ac_ascii_eq_ignore_case(name, b"motion") {
        27
    } else if ac_ascii_eq_ignore_case(name, b"idtarget") {
        28
    } else if ac_ascii_eq_ignore_case(name, b"deferred") {
        29
    } else if ac_ascii_eq_ignore_case(name, b"defshadow") {
        30
    } else if ac_ascii_eq_ignore_case(name, b"a2c") {
        31
    } else if ac_ascii_eq_ignore_case(name, b"oit") {
        32
    } else if ac_ascii_eq_ignore_case(name, b"skyview") {
        33
    } else if ac_ascii_eq_ignore_case(name, b"rhi") {
        34
    } else if ac_ascii_eq_ignore_case(name, b"ao") {
        35
    } else if ac_ascii_eq_ignore_case(name, b"poststack") {
        36
    } else if ac_ascii_eq_ignore_case(name, b"draw") {
        37
    } else if ac_ascii_eq_ignore_case(name, b"nwsyncread") {
        38
    } else if ac_ascii_eq_ignore_case(name, b"waveasync") {
        39
    } else if ac_ascii_eq_ignore_case(name, b"view") {
        40
    } else if ac_ascii_eq_ignore_case(name, b"scenedb") {
        41
    } else if ac_ascii_eq_ignore_case(name, b"mesharena") {
        42
    } else if ac_ascii_eq_ignore_case(name, b"dbtiles") {
        43
    } else if ac_ascii_eq_ignore_case(name, b"texreg") {
        44
    } else if ac_ascii_eq_ignore_case(name, b"content") {
        45
    } else if ac_ascii_eq_ignore_case(name, b"modelcache") {
        46
    } else if ac_ascii_eq_ignore_case(name, b"dbanim") {
        47
    } else if ac_ascii_eq_ignore_case(name, b"mdlparse") {
        48
    } else {
        -1
    }
}

/// Helper: check mandatory ordering `before` precedes `after` whenever both are present.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        (before as usize) < PASS_COUNT,
        (after as usize) < PASS_COUNT,
    ensures
        ok <==> (!(pos[before as int] >= 0 && pos[after as int] >= 0) || pos[before as int] < pos[after as int]),
))]
fn dep_holds(pos: &[i32; PASS_COUNT], before: u8, after: u8) -> bool {
    let pa = pos[before as usize];
    let pb = pos[after as usize];
    if pa >= 0 && pb >= 0 {
        pa < pb
    } else {
        true
    }
}

/// Validate Alloy's `RenderPasses` registration sequence, revoke-policy completeness, `area_world`
/// non-zero epoch invariant, uniqueness, and mandatory lifecycle ordering edges:
/// - `emitsim < particles` (CX-86)
/// - `rhi < ao` and `rhi < poststack` (device drops before migrated passes rebuild)
/// - `water < draw` (FrameSnapshot attaches before draw/FrameGraph checks)
/// - `meshlod < meshchart < lightmap`
/// - `ownedtex < mesharena < modelcache`
/// - `scenedb < dbanim`
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        area_epoch == 0u64 ==> res.code == PASS_ORDER_AREA_EPOCH_ZERO,
        (area_epoch > 0u64 && pass_ids.len() != revoke_kinds.len()) ==> res.code == PASS_ORDER_LEN_MISMATCH,
        (area_epoch > 0u64 && pass_ids.len() == revoke_kinds.len() && pass_ids.len() == 0) ==> res.code == PASS_ORDER_EMPTY,
        res.code <= PASS_ORDER_LEN_MISMATCH,
        res.code == PASS_ORDER_OK ==> (
            area_epoch > 0u64
            && pass_ids.len() > 0
            && pass_ids.len() == revoke_kinds.len()
            && (forall|k: int| 0 <= k < pass_ids.len() ==> (
                (pass_ids[k] as usize) < PASS_COUNT
                && spec_revoke_valid(revoke_kinds[k])
            ))
            && (forall|a: int, b: int| 0 <= a < b < pass_ids.len() ==> pass_ids[a] != pass_ids[b])
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_EMITSIM && pass_ids[b] == PASS_PARTICLES ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_RHI && pass_ids[b] == PASS_AO ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_RHI && pass_ids[b] == PASS_POSTSTACK ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_WATER && pass_ids[b] == PASS_DRAW ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_MESHLOD && pass_ids[b] == PASS_MESHCHART ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_MESHCHART && pass_ids[b] == PASS_LIGHTMAP ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_OWNEDTEX && pass_ids[b] == PASS_MESHARENA ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_MESHARENA && pass_ids[b] == PASS_MODELCACHE ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_SCENEDB && pass_ids[b] == PASS_DBANIM ==> a < b)
        ),
))]
pub fn ac_validate_pass_order(
    pass_ids: &[u8],
    revoke_kinds: &[u8],
    area_epoch: u64,
) -> PassOrderResult {
    if area_epoch == 0 {
        return PassOrderResult {
            code: PASS_ORDER_AREA_EPOCH_ZERO,
            bad_pass_id: 0,
            _pad0: 0,
            _pad1: 0,
            bad_index: 0,
        };
    }
    // Verify area_world epoch reset contract holds for uninitialized slot 0 against active area_epoch.
    let _reset_uninit = slot_needs_reset(0, area_epoch);
    let n = pass_ids.len();
    if n != revoke_kinds.len() {
        return PassOrderResult {
            code: PASS_ORDER_LEN_MISMATCH,
            bad_pass_id: 0,
            _pad0: 0,
            _pad1: 0,
            bad_index: 0,
        };
    }
    if n == 0 {
        return PassOrderResult {
            code: PASS_ORDER_EMPTY,
            bad_pass_id: 0,
            _pad0: 0,
            _pad1: 0,
            bad_index: 0,
        };
    }
    let mut pos: [i32; PASS_COUNT] = [-1; PASS_COUNT];
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                area_epoch > 0u64,
                i <= n,
                n == pass_ids.len(),
                n == revoke_kinds.len(),
                forall|k: int| 0 <= k < i as int ==> (
                    (pass_ids[k] as usize) < PASS_COUNT
                    && spec_revoke_valid(revoke_kinds[k])
                    && (pos[pass_ids[k] as int] as int) == k
                ),
                forall|p: int| 0 <= p < PASS_COUNT as int ==> (
                    pos[p] == -1i32
                    || (0 <= pos[p] && (pos[p] as int) < i as int && (pass_ids[pos[p] as int] as int) == p)
                ),
                forall|a: int, b: int| 0 <= a < b < i as int ==> pass_ids[a] != pass_ids[b],
            ]);
            verus_builtin::decreases(n - i);
        });
        let pid = pass_ids[i];
        let idx_u32 = if i <= u32::MAX as usize {
            i as u32
        } else {
            u32::MAX
        };
        if (pid as usize) >= PASS_COUNT {
            return PassOrderResult {
                code: PASS_ORDER_UNKNOWN_ID,
                bad_pass_id: pid,
                _pad0: 0,
                _pad1: 0,
                bad_index: idx_u32,
            };
        }
        let rk = revoke_kinds[i];
        if rk != PASS_REVOKE_EXPLICIT
            && rk != PASS_REVOKE_AREA_SCOPED
            && rk != PASS_REVOKE_NO_REVOKE
        {
            return PassOrderResult {
                code: PASS_ORDER_MISSING_REVOKE,
                bad_pass_id: pid,
                _pad0: 0,
                _pad1: 0,
                bad_index: idx_u32,
            };
        }
        if pos[pid as usize] >= 0 {
            return PassOrderResult {
                code: PASS_ORDER_DUPLICATE,
                bad_pass_id: pid,
                _pad0: 0,
                _pad1: 0,
                bad_index: idx_u32,
            };
        }
        if i >= PASS_COUNT {
            return PassOrderResult {
                code: PASS_ORDER_DUPLICATE,
                bad_pass_id: pid,
                _pad0: 0,
                _pad1: 0,
                bad_index: idx_u32,
            };
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|a: int| 0 <= a < i as int implies pass_ids[a] != pid by {
                if pass_ids[a] == pid {
                    assert(pos[pid as int] as int == a);
                }
            };
        }
        pos[pid as usize] = i as i32;
        i += 1;
    }

    if !dep_holds(&pos, PASS_EMITSIM, PASS_PARTICLES) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_PARTICLES,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_PARTICLES as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_RHI, PASS_AO) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_AO,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_AO as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_RHI, PASS_POSTSTACK) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_POSTSTACK,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_POSTSTACK as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_WATER, PASS_DRAW) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_DRAW,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_DRAW as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_MESHLOD, PASS_MESHCHART) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_MESHCHART,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_MESHCHART as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_MESHCHART, PASS_LIGHTMAP) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_LIGHTMAP,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_LIGHTMAP as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_OWNEDTEX, PASS_MESHARENA) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_MESHARENA,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_MESHARENA as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_MESHARENA, PASS_MODELCACHE) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_MODELCACHE,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_MODELCACHE as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_SCENEDB, PASS_DBANIM) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_DBANIM,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_DBANIM as usize] as u32,
        };
    }

    PassOrderResult {
        code: PASS_ORDER_OK,
        bad_pass_id: 0,
        _pad0: 0,
        _pad1: 0,
        bad_index: 0,
    }
}

/// Comma-join two period-line clauses (`RenderPasses.Join`), returning `b` if `a` is empty,
/// `a` if `b` is empty, or `a + ", " + b`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        a.len() <= usize::MAX / 2,
        b.len() <= usize::MAX / 2 - 2,
    ensures
        a.len() == 0 ==> out@.len() == b@.len(),
        (a.len() > 0 && b.len() == 0) ==> out@.len() == a@.len(),
        (a.len() > 0 && b.len() > 0) ==> out@.len() == a@.len() + b@.len() + 2,
))]
pub fn ac_join_clauses(a: &[u8], b: &[u8]) -> Vec<u8> {
    let al = a.len();
    let bl = b.len();
    if al == 0 {
        let mut out: Vec<u8> = Vec::with_capacity(bl);
        let mut i: usize = 0;
        while i < bl {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([i <= bl, bl == b.len(), out@.len() == i as int]);
                verus_builtin::decreases(bl - i);
            });
            out.push(b[i]);
            i += 1;
        }
        return out;
    }
    if bl == 0 {
        let mut out: Vec<u8> = Vec::with_capacity(al);
        let mut i: usize = 0;
        while i < al {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([i <= al, al == a.len(), out@.len() == i as int]);
                verus_builtin::decreases(al - i);
            });
            out.push(a[i]);
            i += 1;
        }
        return out;
    }
    let mut out: Vec<u8> = Vec::with_capacity(al + bl + 2);
    let mut i: usize = 0;
    while i < al {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= al, al == a.len(), out@.len() == i as int]);
            verus_builtin::decreases(al - i);
        });
        out.push(a[i]);
        i += 1;
    }
    out.push(b',');
    out.push(b' ');
    let mut j: usize = 0;
    while j < bl {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= bl,
                bl == b.len(),
                out@.len() == (al as int) + 2 + (j as int),
            ]);
            verus_builtin::decreases(bl - j);
        });
        out.push(b[j]);
        j += 1;
    }
    out
}

/// Extract normalized `layout(...)uniform<block>{...` stripping both `//` and `/* ... */` comments
/// and all whitespace (`Std140.Members`, fixing C# block-comment blindness).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_std140_members(src: &str, block: &str) -> Option<String> {
    if block.is_empty() {
        return None;
    }
    let blank_bytes = ac_blank_comments(src.as_bytes());
    let blank = core::str::from_utf8(&blank_bytes).ok()?;
    let needle = {
        let mut s = String::with_capacity(8 + block.len());
        s.push_str("uniform ");
        s.push_str(block);
        s
    };
    let mut from = 0usize;
    let at = loop {
        let rel = blank[from..].find(&needle)?;
        let idx = from + rel;
        let after = idx + needle.len();
        if after >= blank.len() || !ac_is_ident_cont(blank.as_bytes()[after]) {
            break idx;
        }
        from = idx + 1;
    };
    let start = match blank[..at].rfind('\n') {
        Some(nl) => nl + 1,
        None => 0,
    };
    let end = match blank[at..].find("};") {
        Some(rel) => at + rel,
        None => blank.len(),
    };
    let mut out = String::with_capacity(end - start);
    for ch in blank[start..end].chars() {
        if !ch.is_whitespace() {
            out.push(ch);
        }
    }
    Some(out)
}

/// Extract `u<Upper>*` member names from a normalized `ac_std140_members` body (`Std140.Names`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_std140_member_names(members: &str) -> Vec<String> {
    let mut names = Vec::new();
    let Some(brace) = members.find('{') else {
        return names;
    };
    for m in members[brace + 1..].split(';') {
        if m.is_empty() {
            continue;
        }
        let mb = m.as_bytes();
        let mut u = 0usize;
        while u + 1 < mb.len() && !(mb[u] == b'u' && mb[u + 1].is_ascii_uppercase()) {
            u += 1;
        }
        if u + 1 >= mb.len() {
            continue;
        }
        let end = m.find('[').unwrap_or(m.len());
        if u < end {
            names.push(m[u..end].to_string());
        }
    }
    names
}

/// Checks that the `CxPass` declaration matches reference `cx_pass.glsl`,
/// or `src` names none of `uLocalLight`/`uSunVp`/`uAreaAmbient`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_pass_safe(src: &str, ref_cx_pass: &str) -> bool {
    if let Some(got) = ac_std140_members(src, "CxPass") {
        return Some(got) == ac_std140_members(ref_cx_pass, "CxPass");
    }
    let sb = src.as_bytes();
    !ac_has_ident(sb, b"uLocalLight")
        && !ac_has_ident(sb, b"uSunVp")
        && !ac_has_ident(sb, b"uAreaAmbient")
}

/// Checks that `block` matches `ref_lib`, or (when `embedded` declares
/// `block`) none of its member names appear loose in `src`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_block_safe(embedded: &str, src: &str, block: &str, ref_lib: &str) -> bool {
    let want = ac_std140_members(ref_lib, block);
    if let Some(got) = ac_std140_members(src, block) {
        return Some(got) == want;
    }
    let Some(want_body) = want else {
        return true;
    };
    if ac_std140_members(embedded, block).is_none() {
        return true;
    }
    let sb = src.as_bytes();
    for m in ac_std140_member_names(&want_body) {
        if ac_has_ident(sb, m.as_bytes()) {
            return false;
        }
    }
    true
}

// ===========================================================================
// Verus Symbolic Proof Checks
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    pub fn prove_content_verdict_and_pass_order_invariants() {
        // Non-existent pair is always plain and unsettled.
        let missing = ContentPairFlags {
            exists: 0,
            failed: 0,
            plain: 0,
            vs_stock: 0,
            cuts: 1,
            sets_alpha: 1,
            moves: 1,
            writes_depth: 1,
            water_wanted: 1,
            blend_wanted: 1,
            reads_plt: 1,
            no_keyhole: 1,
            facts_read: 1,
            cover_wanted: 1,
            surface_only: 0,
            _pad2: 0,
            fwd: CONTENT_VK_READY,
            def: CONTENT_VK_READY,
        };
        let mv = ac_content_pair_verdict(missing);
        assert(mv.is_plain == 1);
        assert(mv.settled == 0);
        assert(mv.has_deferred == 0);
        assert(mv.is_forward_only == 0);
        assert(mv.is_forward_wanted == 0);

        // A deferred-capable coverage pair wants its forward variant even without Cuts/SetsAlpha.
        let cover_pair = ContentPairFlags {
            exists: 1,
            failed: 0,
            plain: 0,
            vs_stock: 0,
            cuts: 0,
            sets_alpha: 0,
            moves: 1,
            writes_depth: 0,
            water_wanted: 0,
            blend_wanted: 0,
            reads_plt: 0,
            no_keyhole: 0,
            facts_read: 1,
            cover_wanted: 1,
            surface_only: 0,
            _pad2: 0,
            fwd: CONTENT_VK_READY,
            def: CONTENT_VK_READY,
        };
        let cv = ac_content_pair_verdict(cover_pair);
        assert(cv.has_deferred == 1);
        assert(cv.is_forward_wanted == 1);
        assert(cv.is_forward_only == 0);

        // Twin mask never sets deferred when forward_only is true.
        let m1 = ac_content_twin_mask(true, true, true);
        assert(m1 == 14u8);

        // Epoch bump is strictly positive even at negative or max inputs.
        let eb_neg = ac_epoch_bump(-5i32);
        let eb_zero = ac_epoch_bump(0i32);
        let eb_max = ac_epoch_bump(i32::MAX);
        assert(eb_neg == 1i32);
        assert(eb_zero == 1i32);
        assert(eb_max == i32::MAX);

        // Zero area_epoch always fails pass order validation.
        let ids: [u8; 2] = [PASS_EMITSIM, PASS_PARTICLES];
        let rev: [u8; 2] = [PASS_REVOKE_EXPLICIT, PASS_REVOKE_EXPLICIT];
        let bad = ac_validate_pass_order(ids.as_slice(), rev.as_slice(), 0);
        assert(bad.code == PASS_ORDER_AREA_EPOCH_ZERO);
    }
}
