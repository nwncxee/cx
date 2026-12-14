#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

// ===========================================================================
// 5. RasterReader, ModelLoad.Objects & ModelLoad.Tiles Policy / State Machines
// ===========================================================================

/// Post-parse TGA classification checks (`RasterReader.Classify`):
/// rejects zero-pixel dimensions and image-id offsets that overrun `file_len`.
/// Returns `RASTER_POST_OK`, `RASTER_POST_NO_PIXELS`, or `RASTER_POST_ID_OVERRUN`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(code =>
    ensures
        code == RASTER_POST_OK || code == RASTER_POST_NO_PIXELS || code == RASTER_POST_ID_OVERRUN,
        code == RASTER_POST_OK ==> (
            w > 0 && h > 0 && px > 0 && (RASTER_TGA_HEADER_LEN + (id_len as usize)) <= file_len
        ),
))]
pub fn raster_tga_post_classify(
    w: i32,
    h: i32,
    px: i32,
    id_len: u8,
    file_len: usize,
) -> u8 {
    if w <= 0 || h <= 0 || px <= 0 {
        return RASTER_POST_NO_PIXELS;
    }
    let wu = w as u64;
    let hu = h as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((wu as int) * (hu as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires 1 <= wu <= (i32::MAX as u64), 1 <= hu <= (i32::MAX as u64);
    }
    let wh = wu * hu;
    let px_u = px as u64;
    if wh > (i32::MAX as u64) / px_u {
        return RASTER_POST_NO_PIXELS;
    }
    let cmap_off = RASTER_TGA_HEADER_LEN + (id_len as usize);
    if cmap_off > file_len {
        return RASTER_POST_ID_OVERRUN;
    }
    RASTER_POST_OK
}

/// Pure `CResTGA` field-agreement check (`RasterReader.FieldsAgree`).
#[inline]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        !header_eq ==> !ok,
        parsed != 1 ==> !ok,
))]
pub const fn raster_tga_fields_agree(
    header_eq: bool,
    cmap_off: i64,
    expected_cmap_off: i32,
    parsed: i32,
    img_type: i32,
    tga_size: i32,
    tga_src_size: i32,
    tga_compressed: i32,
    tga_owned: i32,
    tga_color_mapped: i32,
    px_off: i64,
    file_len: i32,
    t_bytes: i32,
    t_offset: i32,
) -> bool {
    if !header_eq || cmap_off != (expected_cmap_off as i64) || parsed != 1 {
        return false;
    }
    let tail_len = (file_len as i64) - (t_offset as i64);
    if img_type == 10 {
        tga_size == t_bytes
            && (tga_src_size as i64) == tail_len
            && tga_compressed == 1
            && tga_owned == 1
    } else {
        (tga_size as i64) == tail_len
            && px_off == (t_offset as i64)
            && tga_compressed == 0
            && tga_owned == 0
            && tga_color_mapped == 0
    }
}

/// Worker-side TGA eligibility check (`RasterReader.PrepareTga`), fixing missing `bytes <= 0` and
/// `bytes + TgaTagTail` overflow checks.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(code =>
    ensures
        code == RASTER_PREP_OK ==> (
            verdict == 0
            && (!beyond || own)
            && (px == 1 || px == 3 || px == 4)
            && w > 0 && h > 0
        ),
))]
pub fn raster_prepare_tga_eligible(
    verdict: u8,
    beyond: bool,
    own: bool,
    px: i32,
    w: i32,
    h: i32,
) -> u8 {
    if verdict != 0 {
        return RASTER_PREP_NOT_PIXELS;
    }
    if beyond && !own {
        return RASTER_PREP_BEYOND_NOT_OWNED;
    }
    if px != 1 && px != 3 && px != 4 {
        return RASTER_PREP_BAD_PX;
    }
    if w <= 0 || h <= 0 {
        return RASTER_PREP_EMPTY_OR_OVERFLOW;
    }
    let wu = w as u64;
    let hu = h as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((wu as int) * (hu as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires 1 <= wu <= (i32::MAX as u64), 1 <= hu <= (i32::MAX as u64);
    }
    let wh = wu * hu;
    let max_bytes = (i32::MAX as u64) - (RASTER_TGA_TAG_TAIL as u64);
    let px_u = px as u64;
    if wh > max_bytes / px_u {
        return RASTER_PREP_EMPTY_OR_OVERFLOW;
    }
    RASTER_PREP_OK
}

/// Validate PLT composite inputs (`RasterReader.Decode`), fixing:
/// - negative `layers`
/// - ignored `palette_height` upper bound
/// - signed `int` overflow of `(top + 1) * 1024`
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.ok != 0 ==> (
            w > 0 && h > 0
            && 0 <= layers && layers <= RASTER_PLT_MAX_LAYERS
            && (layers as usize) <= rows.len()
            && res.pixel_count > 0
            && res.pixel_count <= i32::MAX / 4
            && res.palette_bytes >= RASTER_PLT_ROW_BYTES as i32
            && res.palette_bytes <= i32::MAX
            && res.err == RASTER_PLT_OK
        ),
))]
pub fn raster_validate_plt_inputs(
    w: i32,
    h: i32,
    palette_height: i32,
    rows: &[i32],
    layers: i32,
) -> RasterPltCheck {
    if w <= 0 || h <= 0 {
        return RasterPltCheck {
            ok: 0,
            err: RASTER_PLT_BAD_DIMS,
            _pad: [0; 2],
            pixel_count: 0,
            palette_bytes: 0,
            bad_layer_idx: -1,
            bad_row: 0,
            _pad2: 0,
        };
    }
    let wu = w as u64;
    let hu = h as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((wu as int) * (hu as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires 1 <= wu <= (i32::MAX as u64), 1 <= hu <= (i32::MAX as u64);
    }
    let wh = wu * hu;
    let max_px = (i32::MAX / 4) as u64;
    if wh == 0 || wh > max_px {
        return RasterPltCheck {
            ok: 0,
            err: RASTER_PLT_BAD_DIMS,
            _pad: [0; 2],
            pixel_count: 0,
            palette_bytes: 0,
            bad_layer_idx: -1,
            bad_row: 0,
            _pad2: 0,
        };
    }
    if layers < 0 || layers > RASTER_PLT_MAX_LAYERS || (layers as usize) > rows.len() {
        return RasterPltCheck {
            ok: 0,
            err: RASTER_PLT_BAD_LAYERS,
            _pad: [0; 2],
            pixel_count: 0,
            palette_bytes: 0,
            bad_layer_idx: -1,
            bad_row: 0,
            _pad2: 0,
        };
    }
    let n_layers = layers as usize;
    let max_top_for_i32 = (i32::MAX / (RASTER_PLT_ROW_BYTES as i32)) - 1;
    let mut top: i32 = 0;
    let mut i: usize = 0;
    while i < n_layers {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n_layers,
                n_layers <= rows.len(),
                0 <= top && top <= max_top_for_i32,
            ]);
            verus_builtin::decreases(n_layers - i);
        });
        let r = rows[i];
        if r < 0 {
            return RasterPltCheck {
                ok: 0,
                err: RASTER_PLT_NEG_ROW,
                _pad: [0; 2],
                pixel_count: 0,
                palette_bytes: 0,
                bad_layer_idx: i as i32,
                bad_row: r,
                _pad2: 0,
            };
        }
        if (palette_height > 0 && r >= palette_height) || r > max_top_for_i32 {
            return RasterPltCheck {
                ok: 0,
                err: RASTER_PLT_ROW_OOB,
                _pad: [0; 2],
                pixel_count: 0,
                palette_bytes: 0,
                bad_layer_idx: i as i32,
                bad_row: r,
                _pad2: 0,
            };
        }
        if r > top {
            top = r;
        }
        i += 1;
    }
    let palette_bytes = (top + 1) * (RASTER_PLT_ROW_BYTES as i32);
    RasterPltCheck {
        ok: 1,
        err: RASTER_PLT_OK,
        _pad: [0; 2],
        pixel_count: wh as i32,
        palette_bytes,
        bad_layer_idx: -1,
        bad_row: 0,
        _pad2: 0,
    }
}

/// First differing byte index between `a` and `b` (`RasterReader.FirstDiff`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    ensures
        idx <= a.len() && idx <= b.len(),
        forall|k: int| 0 <= k < idx as int ==> a@[k] == b@[k],
        (idx < a.len() && idx < b.len()) ==> a@[idx as int] != b@[idx as int],
))]
pub fn raster_first_diff(a: &[u8], b: &[u8]) -> usize {
    let n = if a.len() < b.len() { a.len() } else { b.len() };
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n <= a.len() && n <= b.len(),
                forall|k: int| 0 <= k < i as int ==> a@[k] == b@[k],
            ]);
            verus_builtin::decreases(n - i);
        });
        if a[i] != b[i] {
            return i;
        }
        i += 1;
    }
    n
}

// ---- ModelLoad.Objects ----

/// Reset per-block object read-ahead fields while preserving `block_off` and `stood`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(st).peeked == 0,
        final(st).seen == 0,
        final(st).count == 0,
        final(st).rec0 == 0,
        final(st).stride == 0,
        final(st).appearance_at == 0,
        final(st).block_off == old(st).block_off,
        final(st).stood == old(st).stood,
))]
pub fn obj_block_reset(st: &mut ObjBlockState) {
    st.peeked = 0;
    st.seen = 0;
    st.count = 0;
    st.rec0 = 0;
    st.stride = 0;
    st.appearance_at = 0;
}

/// Stand down the static-placeable read-ahead for the current area (`ModelLoad.Stand`).
/// Saturates `stood` to avoid signed wraparound and returns `true` iff the stand-down should be logged.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(should_log =>
    ensures
        final(st).block_off == 1,
        final(st).peeked == 0,
        final(st).stood >= old(st).stood,
        should_log == (old(st).stood < OBJ_STAND_DOWN_LOG_CAP),
))]
pub fn obj_stand_down(st: &mut ObjBlockState) -> bool {
    obj_block_reset(st);
    st.block_off = 1;
    let should_log = st.stood < OBJ_STAND_DOWN_LOG_CAP;
    if st.stood < i32::MAX {
        st.stood += 1;
    }
    should_log
}

/// Overflow-free static-placeable block shape check (`ModelLoad.Shape`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.ok == 0 || res.ok == 1,
        res.ok != 0 ==> (
            stride >= 2 && app_at >= 0 && app_at <= stride - 2
            && res.count >= 1 && res.count <= OBJ_MAX_RECORDS
            && (res.rec0 as u64) + (res.count as u64) * (stride as u64) <= buf.len() as u64
        ),
))]
pub fn obj_shape_match(
    buf: &[u8],
    cursor: u32,
    appearance: u16,
    stride: i32,
    app_at: i32,
) -> ObjShapeResult {
    let fail = ObjShapeResult {
        ok: 0,
        _pad: [0; 3],
        rec0: 0,
        count: 0,
        _pad2: 0,
    };
    if stride < 2 || app_at < 0 || app_at > stride - 2 {
        return fail;
    }
    let len = buf.len() as u64;
    let cur = cursor as u64;
    let stride_u = stride as u64;
    let min_cur = stride_u + (OBJ_COUNT_BYTES as u64);
    if cur > len || cur < min_cur {
        return fail;
    }
    let rec0 = cur - stride_u;
    let app_off = rec0 + (app_at as u64);
    if app_off + 2 > len || app_off > usize::MAX as u64 - 2 {
        return fail;
    }
    if read_u16_le(buf, app_off as usize) != appearance {
        return fail;
    }
    let cnt_off = rec0 - (OBJ_COUNT_BYTES as u64);
    let count = read_u16_le(buf, cnt_off as usize) as u32;
    if count == 0 || count > OBJ_MAX_RECORDS {
        return fail;
    }
    let cnt_u = count as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((cnt_u as int) * (stride_u as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires 1 <= cnt_u <= (OBJ_MAX_RECORDS as u64), 2 <= stride_u <= (i32::MAX as u64);
    }
    let total_bytes = cnt_u * stride_u;
    if total_bytes > len - rec0 {
        return fail;
    }
    ObjShapeResult {
        ok: 1,
        _pad: [0; 3],
        rec0: rec0 as u32,
        count,
        _pad2: 0,
    }
}

/// Read record `k`'s `u16` appearance from a validated static-placeable block, overflow-free.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        (stride <= 0 || app_at < 0) ==> res.is_none(),
))]
pub fn obj_record_appearance(
    buf: &[u8],
    rec0: u32,
    k: u32,
    stride: i32,
    app_at: i32,
) -> Option<u16> {
    if stride <= 0 || app_at < 0 {
        return None;
    }
    let ku = k as u64;
    let su = stride as u64;
    let ru = rec0 as u64;
    let au = app_at as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((ru as int) + (ku as int) * (su as int) + (au as int) + 2 <= (u64::MAX as int)) by (nonlinear_arith)
            requires
                0 <= ru <= (u32::MAX as u64),
                0 <= ku <= (u32::MAX as u64),
                1 <= su <= (i32::MAX as u64),
                0 <= au <= (i32::MAX as u64);
    }
    let off = ru + ku * su + au;
    if off + 2 > buf.len() as u64 || off > usize::MAX as u64 - 2 {
        return None;
    }
    Some(read_u16_le(buf, off as usize))
}

/// Advance static-placeable verification by one record (`ModelLoad.Track`).
/// Fixes C# 32-bit `at + CountBytes` wraparound check by using 64-bit bounds arithmetic.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == TRACK_MISMATCH || res == TRACK_CONTINUE || res == TRACK_COMPLETE,
        res == TRACK_COMPLETE ==> final(st).peeked == 0,
))]
pub fn obj_track_step(st: &mut ObjBlockState, buf: &[u8], appearance: u16) -> u8 {
    if st.peeked == 0 || st.count == 0 || st.seen < 0 || st.seen == i32::MAX {
        return TRACK_MISMATCH;
    }
    st.seen += 1;
    let seen_u = st.seen as u32;
    if seen_u >= st.count {
        return TRACK_MISMATCH;
    }
    match obj_record_appearance(buf, st.rec0, seen_u, st.stride, st.appearance_at) {
        Some(got) if got == appearance => {
            if seen_u == st.count - 1 {
                obj_block_reset(st);
                TRACK_COMPLETE
            } else {
                TRACK_CONTINUE
            }
        }
        _ => TRACK_MISMATCH,
    }
}

// ---- ModelLoad.Tiles ----

/// Validate area tile grid dimensions (`ModelLoad.Tiles.PeekTiles`), fixing `(-w) * (-h) > 0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        (width <= 0 || height <= 0) ==> res.is_none(),
        res.is_some() ==> (
            width > 0 && height > 0
            && res.unwrap() >= 1
            && res.unwrap() <= MAX_TILE_RECORDS
            && (res.unwrap() as int) == (width as int) * (height as int)
        ),
))]
pub fn tiles_grid_count(width: i32, height: i32) -> Option<usize> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let w = width as u64;
    let h = height as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((w as int) * (h as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires 1 <= w <= (i32::MAX as u64), 1 <= h <= (i32::MAX as u64);
    }
    let grid = w * h;
    if grid == 0 || grid > MAX_TILE_RECORDS as u64 {
        None
    } else {
        Some(grid as usize)
    }
}

/// Walk `count` variable-stride tile records from `buf` anchored at `cursor` (`ModelLoad.WalkTiles`),
/// validating `cursor <= buf.len()` (fixing C# missing upper bound!), positive `count`/`tile_count`,
/// every tile id `< tile_count`, and returning the exact FNV-1a area-key fold.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        final(out_ids).len() == old(out_ids).len(),
        out.ok == 0 || out.ok == 1,
        (count <= 0 || count as usize > MAX_TILE_RECORDS || tile_count <= 0) ==> out.ok == 0,
        (cursor as usize > buf.len()) ==> out.ok == 0,
        out.ok != 0 ==> (count > 0 && (count as usize) <= old(out_ids).len()),
        out.ok == 1 ==> (forall|j: int| 0 <= j < count as int ==>
            0 <= final(out_ids)@[j] && final(out_ids)@[j] < tile_count),
))]
pub fn tiles_walk(
    buf: &[u8],
    cursor: u32,
    first_id: i32,
    typed: bool,
    count: i32,
    tile_count: i32,
    out_ids: &mut [i32],
) -> TileWalkOutcome {
    let fail = TileWalkOutcome {
        ok: 0,
        _pad: [0; 7],
        fold: 0,
    };
    if count <= 0 || tile_count <= 0 {
        return fail;
    }
    let n = count as usize;
    if n > MAX_TILE_RECORDS || n > out_ids.len() {
        return fail;
    }
    let ty: u64 = if typed { 1 } else { 0 };
    let step: u64 = 4 + ty;
    let ints: u64 = (TILE_INTS as u64) * step;
    let word: u64 = 2 + ty;
    let len = buf.len() as u64;
    let cur = cursor as u64;
    if cur > len || cur < ints {
        return fail;
    }
    let mut p: u64 = cur - ints;
    if p + ty + 4 > len || p > usize::MAX as u64 - 16 {
        return fail;
    }
    if read_i32_le(buf, (p + ty) as usize) != first_id {
        return fail;
    }
    let mut fold: u64 = FNV1A_SEED;
    let mut k: usize = 0;
    while k < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                fail.ok == 0,
                count > 0 && (count as usize) <= MAX_TILE_RECORDS && tile_count > 0,
                (cursor as usize) <= buf.len(),
                k <= n,
                n == count as usize,
                n <= out_ids.len(),
                out_ids.len() == old(out_ids).len(),
                p <= len,
                len == buf.len() as u64,
                ty <= 1,
                step == 4 + ty,
                ints == 3 * step,
                word == 2 + ty,
                forall|j: int| 0 <= j < k as int ==> 0 <= out_ids@[j] && out_ids@[j] < tile_count,
            ]);
            verus_builtin::decreases(n - k);
        });
        if ints + word > len - p {
            return fail;
        }
        let pu = p as usize;
        let tyu = ty as usize;
        let stepu = step as usize;
        let t = read_i32_le(buf, pu + tyu);
        if t < 0 || t >= tile_count {
            return fail;
        }
        out_ids[k] = t;
        let orient = read_i32_le(buf, pu + stepu + tyu);
        let height = read_i32_le(buf, pu + 2 * stepu + tyu);
        fold = fnv1a_fold(fnv1a_fold(fnv1a_fold(fold, t as i64), orient as i64), height as i64);
        p += ints;
        let flags_raw = read_u16_le(buf, (p as usize) + tyu);
        let flags_byte = (flags_raw & (TILE_FLAG_MASK as u16)) as u8;
        let flags_u32 = flags_byte as u32;
        fold = fnv1a_fold(fold, flags_u32 as i64);
        let pc = popcount_u8(flags_byte) as u64;
        let extra = if ty == 0 { pc } else { pc + pc };
        let advance = word + extra;
        if advance > len - p {
            return fail;
        }
        p += advance;
        k += 1;
    }
    TileWalkOutcome {
        ok: 1,
        _pad: [0; 7],
        fold,
    }
}

/// Reset per-area tile block tracking state while preserving `block_off` and `stood`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(st).peeked == 0,
        final(st).seen == 0,
        final(st).total == 0,
        final(st).block_off == old(st).block_off,
        final(st).stood == old(st).stood,
))]
pub fn tile_block_reset(st: &mut TileBlockState) {
    st.peeked = 0;
    st.seen = 0;
    st.total = 0;
}

/// Stand down tile read-ahead for the current area (`ModelLoad.StandTile`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(should_log =>
    ensures
        final(st).block_off == 1,
        final(st).peeked == 0,
        final(st).stood >= old(st).stood,
        should_log == (old(st).stood < OBJ_STAND_DOWN_LOG_CAP),
))]
pub fn tile_stand_down(st: &mut TileBlockState) -> bool {
    tile_block_reset(st);
    st.block_off = 1;
    let should_log = st.stood < OBJ_STAND_DOWN_LOG_CAP;
    if st.stood < i32::MAX {
        st.stood += 1;
    }
    should_log
}

/// Advance tile verification by one record (`ModelLoad.TrackTile`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == TRACK_MISMATCH || res == TRACK_CONTINUE || res == TRACK_COMPLETE,
        res == TRACK_COMPLETE ==> final(st).peeked == 0,
))]
pub fn tile_track_step(st: &mut TileBlockState, ids: &[i32], id: i32) -> u8 {
    if st.peeked == 0 || st.total <= 0 || st.seen < 0 || st.seen == i32::MAX {
        return TRACK_MISMATCH;
    }
    st.seen += 1;
    let seen_u = st.seen as usize;
    if st.seen >= st.total || seen_u >= ids.len() || ids[seen_u] != id {
        return TRACK_MISMATCH;
    }
    if st.seen == st.total - 1 {
        tile_block_reset(st);
        TRACK_COMPLETE
    } else {
        TRACK_CONTINUE
    }
}
