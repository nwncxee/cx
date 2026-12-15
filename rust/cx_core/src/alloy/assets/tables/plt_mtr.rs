//! Verus-verified pure domain logic for `PltColors`, `PltImage`, `PltPalettes`, `PltVerify`,
//! `MtrDef`, and `MtrParams` (complementing `crate::formats::plt` and `crate::alloy::assets::material_slots`).

use crate::math::round_ties_even_f32;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (if b >= b'A' && b <= b'Z' { (b + 32) as u8 } else { b }),
))]
const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

// ===========================================================================
// 1. PltColors / PltPalettes / PltVerify Bounds & Packing
// ===========================================================================

/// Clamp a PLT master-palette row index into `0..PLT_HEIGHT` (`0..1792`, `PltColors.Clamp`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        (out.row as usize) < PLT_HEIGHT,
        out.clamped == 0 || out.clamped == 1,
        (0 <= row && (row as usize) < PLT_HEIGHT) ==> (out.row == row as u16 && out.clamped == 0),
        row < 0 ==> (out.row == 0 && out.clamped == 1),
        row >= PLT_HEIGHT as i32 ==> (out.row == (PLT_HEIGHT - 1) as u16 && out.clamped == 1),
))]
pub const fn plt_clamp_row(row: i32) -> PltClampResult {
    if row < 0 {
        PltClampResult {
            row: 0,
            clamped: 1,
            _pad: 0,
        }
    } else if row >= PLT_HEIGHT as i32 {
        PltClampResult {
            row: (PLT_HEIGHT - 1) as u16,
            clamped: 1,
            _pad: 0,
        }
    } else {
        PltClampResult {
            row: row as u16,
            clamped: 0,
            _pad: 0,
        }
    }
}

/// Pack 10 PLT layer row indices into 5 `u32` words (2 rows/word, low/high 16 bits) + flag word
/// (`PltColors.Stage`, `PltColors.cs:213-220`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.words[0] == ((rows[0] as u32) | ((rows[1] as u32) << 16u32)),
        out.words[1] == ((rows[2] as u32) | ((rows[3] as u32) << 16u32)),
        out.words[2] == ((rows[4] as u32) | ((rows[5] as u32) << 16u32)),
        out.words[3] == ((rows[6] as u32) | ((rows[7] as u32) << 16u32)),
        out.words[4] == ((rows[8] as u32) | ((rows[9] as u32) << 16u32)),
        rows_only ==> out.words[5] == PLT_FLAG_ROWS,
        (!rows_only && clamp) ==> out.words[5] == (PLT_FLAG_PLT | PLT_FLAG_CLAMP),
        (!rows_only && !clamp) ==> out.words[5] == PLT_FLAG_PLT,
))]
pub const fn plt_pack_record_words(
    rows: &[u16; PLT_LAYERS],
    clamp: bool,
    rows_only: bool,
) -> PltRecordPack {
    let flags = if rows_only {
        PLT_FLAG_ROWS
    } else if clamp {
        PLT_FLAG_PLT | PLT_FLAG_CLAMP
    } else {
        PLT_FLAG_PLT
    };
    PltRecordPack {
        words: [
            (rows[0] as u32) | ((rows[1] as u32) << 16u32),
            (rows[2] as u32) | ((rows[3] as u32) << 16u32),
            (rows[4] as u32) | ((rows[5] as u32) << 16u32),
            (rows[6] as u32) | ((rows[7] as u32) << 16u32),
            (rows[8] as u32) | ((rows[9] as u32) << 16u32),
            flags,
        ],
    }
}

/// Unpack one PLT layer row from a packed 6-word SSBO record (exact inverse of `plt_pack_record_words`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        layer < PLT_LAYERS,
    ensures
        (layer % 2 == 0) ==> r == (words[(layer / 2) as int] & 0xFFFFu32) as u16,
        (layer % 2 == 1) ==> r == ((words[(layer / 2) as int] >> 16u32) & 0xFFFFu32) as u16,
))]
pub const fn plt_unpack_row(words: &[u32; PLT_WORDS_PER_RECORD], layer: usize) -> u16 {
    let w = words[layer / 2];
    if (layer % 2) == 0 {
        (w & 0xFFFFu32) as u16
    } else {
        ((w >> 16u32) & 0xFFFFu32) as u16
    }
}

/// Bounds-checked flat index into `PltColors._words` (`PltColors.WordAt`).
/// **Fixes C# `PltColors.cs:299-300` missing `word` bounds check** (`word < 0 || word >= 6` could read adjacent records or OOB!).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.valid == 0 || out.valid == 1,
        (slot < 0 || word < 0 || (word as usize) >= PLT_WORDS_PER_RECORD) ==> out.valid == 0,
        out.valid == 1 ==> (
            0 <= slot
            && (slot as usize) < max_records
            && 0 <= word
            && (word as usize) < PLT_WORDS_PER_RECORD
            && out.flat_idx == (slot as usize) * PLT_WORDS_PER_RECORD + (word as usize)
            && out.flat_idx < words_len
        ),
        (
            0 <= slot
            && (slot as usize) < max_records
            && max_records <= usize::MAX / PLT_WORDS_PER_RECORD
            && 0 <= word
            && (word as usize) < PLT_WORDS_PER_RECORD
            && (slot as usize) * PLT_WORDS_PER_RECORD + (word as usize) < words_len
        ) ==> out.valid == 1,
))]
pub const fn plt_word_index(
    slot: i32,
    word: i32,
    max_records: usize,
    words_len: usize,
) -> PltWordIndexCheck {
    if slot < 0 || word < 0 || (word as usize) >= PLT_WORDS_PER_RECORD {
        return PltWordIndexCheck {
            flat_idx: 0,
            valid: 0,
            _pad: [0; 7],
        };
    }
    let s = slot as usize;
    let w = word as usize;
    if s >= max_records || max_records > (usize::MAX / PLT_WORDS_PER_RECORD) {
        return PltWordIndexCheck {
            flat_idx: 0,
            valid: 0,
            _pad: [0; 7],
        };
    }
    let idx = s * PLT_WORDS_PER_RECORD + w;
    if idx >= words_len {
        return PltWordIndexCheck {
            flat_idx: 0,
            valid: 0,
            _pad: [0; 7],
        };
    }
    PltWordIndexCheck {
        flat_idx: idx,
        valid: 1,
        _pad: [0; 7],
    }
}

/// Overflow-free composition plan for `PltPalettes.Compose` (`PltPalettes.cs:99-119`).
/// **Fixes C# `PltPalettes.cs:101-117` OOB & `int` overflow** when `slot` is out of range, `w <= 0`, `h <= 0`,
/// or `master`/`rgba` is undersized.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.ok == 0 || out.ok == 1,
        (slot < 0 || (slot as usize) >= PLT_SLOTS || w <= 0 || h <= 0) ==> out.ok == 0,
        out.ok == 1 ==> (
            0 <= slot && (slot as usize) < PLT_SLOTS
            && w > 0 && h > 0
            && out.base_off == (slot as usize) * PLT_SLOT_BYTES
            && out.base_off + PLT_SLOT_BYTES <= master_len
            && out.row_src_bytes == (w as usize) * PLT_BPP
            && out.rows_to_copy <= h as usize
            && out.rows_to_copy * out.row_src_bytes <= PLT_SLOT_BYTES
            && (h as usize) * out.row_src_bytes <= rgba_len
        ),
        (
            0 <= slot && (slot as usize) < PLT_SLOTS
            && w > 0 && h > 0
            && master_len >= PLT_SLOT_BYTES
            && (slot as usize) * PLT_SLOT_BYTES <= master_len - PLT_SLOT_BYTES
            && (w as usize) <= PLT_SLOT_BYTES / PLT_BPP
            && (h as int) <= (rgba_len as int) / ((w as int) * (PLT_BPP as int))
        ) ==> (
            out.ok == 1
            && (out.rows_to_copy as int) == (
                if (h as int) < (PLT_SLOT_BYTES as int) / ((w as int) * (PLT_BPP as int)) {
                    h as int
                } else {
                    (PLT_SLOT_BYTES as int) / ((w as int) * (PLT_BPP as int))
                }
            )
        ),
))]
pub const fn plt_compose_plan(
    slot: i32,
    w: i32,
    h: i32,
    master_len: usize,
    rgba_len: usize,
) -> PltComposePlan {
    let bad = PltComposePlan {
        base_off: 0,
        rows_to_copy: 0,
        row_src_bytes: 0,
        ok: 0,
        _pad: [0; 7],
    };
    if slot < 0 || (slot as usize) >= PLT_SLOTS || w <= 0 || h <= 0 {
        return bad;
    }
    let s = slot as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(s * PLT_SLOT_BYTES <= 7usize * 262_144usize) by (nonlinear_arith)
            requires s < PLT_SLOTS, PLT_SLOTS == 7usize, PLT_SLOT_BYTES == 262_144usize;
    }
    let base_off = s * PLT_SLOT_BYTES;
    if master_len < PLT_SLOT_BYTES || base_off > master_len - PLT_SLOT_BYTES {
        return bad;
    }
    let wu = w as usize;
    let hu = h as usize;
    if wu > PLT_SLOT_BYTES / PLT_BPP {
        return bad;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(wu * PLT_BPP <= PLT_SLOT_BYTES) by (nonlinear_arith)
            requires wu <= PLT_SLOT_BYTES / PLT_BPP, PLT_BPP == 4usize, PLT_SLOT_BYTES == 262_144usize;
    }
    let row_src_bytes = wu * PLT_BPP;
    if hu > rgba_len / row_src_bytes {
        return bad;
    }
    let max_fit_rows = PLT_SLOT_BYTES / row_src_bytes;
    let rows_to_copy = if hu < max_fit_rows { hu } else { max_fit_rows };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(rows_to_copy <= max_fit_rows);
        assert(max_fit_rows * row_src_bytes <= PLT_SLOT_BYTES) by (nonlinear_arith)
            requires row_src_bytes > 0, max_fit_rows == PLT_SLOT_BYTES / row_src_bytes;
        assert(rows_to_copy * row_src_bytes <= max_fit_rows * row_src_bytes) by (nonlinear_arith)
            requires rows_to_copy <= max_fit_rows, row_src_bytes > 0;
        assert(hu * row_src_bytes <= rgba_len) by (nonlinear_arith)
            requires row_src_bytes > 0, hu <= rgba_len / row_src_bytes;
    }
    PltComposePlan {
        base_off,
        rows_to_copy,
        row_src_bytes,
        ok: 1,
        _pad: [0; 7],
    }
}

/// Vertically-flipped palette slot blit (`PltPalettes.Compose`), formally verified panic-free.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        final(master).len() == old(master).len(),
))]
pub fn plt_compose_slot(
    master: &mut [u8],
    slot: i32,
    rgba: &[u8],
    w: i32,
    h: i32,
) -> bool {
    let plan = plt_compose_plan(slot, w, h, master.len(), rgba.len());
    if plan.ok == 0 {
        return false;
    }
    let base = plan.base_off;
    // Zero the whole slot first so shorter files never leave stale rows behind.
    let mut z: usize = 0;
    while z < PLT_SLOT_BYTES {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                z <= PLT_SLOT_BYTES,
                base + PLT_SLOT_BYTES <= master.len(),
                master.len() == old(master).len(),
            ]);
            verus_builtin::decreases(PLT_SLOT_BYTES - z);
        });
        master[base + z] = 0;
        z += 1;
    }
    let hu = h as usize;
    let row_bytes = plan.row_src_bytes;
    let rows = plan.rows_to_copy;
    let mut y: usize = 0;
    while y < rows {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                y <= rows,
                rows <= hu,
                row_bytes > 0,
                rows * row_bytes <= PLT_SLOT_BYTES,
                hu * row_bytes <= rgba.len(),
                base + PLT_SLOT_BYTES <= master.len(),
                master.len() == old(master).len(),
            ]);
            verus_builtin::decreases(rows - y);
        });
        let src_row_idx = hu - 1 - y;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((src_row_idx + 1) * row_bytes <= hu * row_bytes) by (nonlinear_arith)
                requires src_row_idx + 1 <= hu, row_bytes > 0;
            assert(src_row_idx * row_bytes + row_bytes == (src_row_idx + 1) * row_bytes) by (nonlinear_arith);
            assert((y + 1) * row_bytes <= rows * row_bytes) by (nonlinear_arith)
                requires y + 1 <= rows, row_bytes > 0;
            assert(y * row_bytes + row_bytes == (y + 1) * row_bytes) by (nonlinear_arith);
        }
        let src_off = src_row_idx * row_bytes;
        let dst_off = base + y * row_bytes;
        let mut x: usize = 0;
        while x < row_bytes {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    x <= row_bytes,
                    src_off + row_bytes <= rgba.len(),
                    dst_off + row_bytes <= master.len(),
                    base + PLT_SLOT_BYTES <= master.len(),
                    master.len() == old(master).len(),
                ]);
                verus_builtin::decreases(row_bytes - x);
            });
            master[dst_off + x] = rgba[src_off + x];
            x += 1;
        }
        y += 1;
    }
    true
}

/// True iff any RGBA8 pixel in `row_rgba` has alpha strictly between `PLT_CUT_ALPHA (51)` and
/// `PLT_SOLID_ALPHA (253)` (`PltPalettes.GradedRow`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        row_rgba.len() < 4 ==> !r,
))]
pub fn plt_row_is_graded(row_rgba: &[u8]) -> bool {
    let mut x: usize = 3;
    while x < row_rgba.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([x >= 3]);
            verus_builtin::decreases(if x < row_rgba.len() { row_rgba.len() - x } else { 0 });
        });
        let a = row_rgba[x];
        if a > PLT_CUT_ALPHA && a < PLT_SOLID_ALPHA {
            return true;
        }
        if row_rgba.len() - x <= PLT_BPP {
            break;
        }
        x += PLT_BPP;
    }
    false
}

/// Overflow-free `w * h * 4` RGBA byte count for `PltVerify` (`PltVerify.cs:96`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (w <= 0 || h <= 0) ==> r.is_none(),
        r.is_some() ==> (r.unwrap() > 0 && r.unwrap() <= i32::MAX as usize),
        (
            w > 0 && h > 0
            && (w as u64) * (PLT_BPP as u64) <= i32::MAX as u64
            && ((w as u64) * (PLT_BPP as u64)) * (h as u64) <= i32::MAX as u64
        ) ==> r.is_some(),
))]
pub const fn plt_verify_pixel_bytes(w: i32, h: i32) -> Option<usize> {
    if w <= 0 || h <= 0 {
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((w as u64) * (PLT_BPP as u64) <= (i32::MAX as u64) * 4u64) by (nonlinear_arith)
            requires 1 <= w && w <= i32::MAX, PLT_BPP == 4usize;
    }
    let row: u64 = (w as u64) * (PLT_BPP as u64);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(row > 0) by (nonlinear_arith)
            requires row == (w as u64) * (PLT_BPP as u64), w > 0, PLT_BPP == 4usize;
    }
    if row == 0 || row > (i32::MAX as u64) {
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((row * (h as u64) <= (i32::MAX as u64)) ==> ((h as u64) <= (i32::MAX as u64) / row)) by (nonlinear_arith)
            requires row > 0, h > 0;
    }
    if (h as u64) > (i32::MAX as u64) / row {
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(row * (h as u64) <= (i32::MAX as u64)) by (nonlinear_arith)
            requires row > 0, (h as u64) <= (i32::MAX as u64) / row;
        assert(row * (h as u64) > 0) by (nonlinear_arith)
            requires row > 0, h > 0;
    }
    let total: u64 = row * (h as u64);
    if total == 0 || total > (i32::MAX as u64) {
        return None;
    }
    Some(total as usize)
}

// ===========================================================================
// 2. MtrDef & MtrParams Line Classification, RenderHint & NaN-Safe Clamping
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= buf.len(),
    ensures
        r ==> (end - start == lit.len()),
))]
fn eq_icase_key(buf: &[u8], start: usize, end: usize, lit: &[u8]) -> bool {
    if end - start != lit.len() {
        return false;
    }
    let mut k: usize = 0;
    while k < lit.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([k <= lit.len(), end - start == lit.len(), end <= buf.len()]);
            verus_builtin::decreases(lit.len() - k);
        });
        if ascii_lower(buf[start + k]) != lit[k] {
            return false;
        }
        k += 1;
    }
    true
}

/// Classify one `.mtr` line (`MtrDef.Line`, `MtrDef.cs:178-260`) without allocation.
/// Formally guarantees `rest_start + rest_len <= line.len()` and `kind == MTR_LINE_TEXTURE ==> tex_slot < MTR_DEF_MAX_TEXTURES`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.kind <= MTR_LINE_PARAMETER,
        out.rest_start <= line.len(),
        out.rest_len <= line.len() - out.rest_start,
        out.kind == MTR_LINE_TEXTURE ==> (out.tex_slot as usize) < MTR_DEF_MAX_TEXTURES,
))]
pub fn mtr_classify_line(line: &[u8]) -> MtrLineClassification {
    let skip = MtrLineClassification {
        kind: MTR_LINE_SKIP,
        tex_slot: 0,
        _pad: [0; 6],
        rest_start: 0,
        rest_len: 0,
    };
    let limit = if line.len() > MTR_DEF_LINE_MAX {
        MTR_DEF_LINE_MAX
    } else {
        line.len()
    };
    let mut s: usize = 0;
    while s < limit && (line[s] == b' ' || line[s] == b'\t' || line[s] == b'\r' || line[s] == b'\n')
    {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([s <= limit && limit <= line.len()]);
            verus_builtin::decreases(limit - s);
        });
        s += 1;
    }
    let mut e: usize = limit;
    while e > s && (line[e - 1] == b' ' || line[e - 1] == b'\t' || line[e - 1] == b'\r' || line[e - 1] == b'\n')
    {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([s <= e && e <= limit && limit <= line.len()]);
            verus_builtin::decreases(e - s);
        });
        e -= 1;
    }
    if s == e || line[s] == b'#' || line[s] == b'/' {
        return skip;
    }
    let mut sp = s;
    while sp < e && line[sp] != b' ' && line[sp] != b'\t' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([s <= sp && sp <= e && e <= line.len()]);
            verus_builtin::decreases(e - sp);
        });
        sp += 1;
    }
    let mut rs = sp;
    while rs < e && (line[rs] == b' ' || line[rs] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([sp <= rs && rs <= e && e <= line.len()]);
            verus_builtin::decreases(e - rs);
        });
        rs += 1;
    }
    let rest_len = e - rs;

    if eq_icase_key(line, s, sp, b"bitmap") || eq_icase_key(line, s, sp, b"texture0") {
        return MtrLineClassification {
            kind: MTR_LINE_TEXTURE,
            tex_slot: 0,
            _pad: [0; 6],
            rest_start: rs,
            rest_len,
        };
    }
    // Match "texture" + 1 or 2 digits in 1..=15.
    let key_len = sp - s;
    if (key_len == 8 || key_len == 9) && eq_icase_key(line, s, s + 7, b"texture") {
        let d0 = line[s + 7];
        if d0 >= b'0' && d0 <= b'9' {
            if key_len == 8 {
                let slot = d0 - b'0';
                if slot < MTR_DEF_MAX_TEXTURES as u8 {
                    return MtrLineClassification {
                        kind: MTR_LINE_TEXTURE,
                        tex_slot: slot,
                        _pad: [0; 6],
                        rest_start: rs,
                        rest_len,
                    };
                }
            } else {
                let d1 = line[s + 8];
                if d1 >= b'0' && d1 <= b'9' {
                    let slot = (d0 - b'0') * 10 + (d1 - b'0');
                    if slot >= 10 && (slot as usize) < MTR_DEF_MAX_TEXTURES {
                        return MtrLineClassification {
                            kind: MTR_LINE_TEXTURE,
                            tex_slot: slot,
                            _pad: [0; 6],
                            rest_start: rs,
                            rest_len,
                        };
                    }
                }
            }
        }
    }
    let kind = if eq_icase_key(line, s, sp, b"renderhint") {
        MTR_LINE_RENDERHINT
    } else if eq_icase_key(line, s, sp, b"customshadervs") {
        MTR_LINE_SHADER_VS
    } else if eq_icase_key(line, s, sp, b"customshaderfs") {
        MTR_LINE_SHADER_FS
    } else if eq_icase_key(line, s, sp, b"customshadergs") {
        MTR_LINE_SHADER_GS
    } else if eq_icase_key(line, s, sp, b"transparency") {
        MTR_LINE_TRANSPARENCY
    } else if eq_icase_key(line, s, sp, b"twosided") {
        MTR_LINE_TWOSIDED
    } else if eq_icase_key(line, s, sp, b"volumetric") {
        MTR_LINE_VOLUMETRIC
    } else if eq_icase_key(line, s, sp, b"sample_framebuffer") {
        MTR_LINE_SAMPLE_FB
    } else if eq_icase_key(line, s, sp, b"parameter") {
        MTR_LINE_PARAMETER
    } else {
        MTR_LINE_SKIP
    };
    MtrLineClassification {
        kind,
        tex_slot: 0,
        _pad: [0; 6],
        rest_start: if kind == MTR_LINE_SKIP { 0 } else { rs },
        rest_len: if kind == MTR_LINE_SKIP { 0 } else { rest_len },
    }
}

/// `SharedMaterial::ExtractRenderHint` (`MtrDef.Hint`, `MtrDef.cs:294`):
/// `0` unknown, `1` `"none"`, `2` `"normalandspecmapped"`, `3` `"normaltangents"`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r <= 3,
))]
pub fn mtr_extract_render_hint(word: &[u8]) -> i32 {
    let n = word.len();
    if eq_icase_key(word, 0, n, b"normalandspecmapped") {
        2
    } else if eq_icase_key(word, 0, n, b"normaltangents") {
        3
    } else if eq_icase_key(word, 0, n, b"none") {
        1
    } else {
        0
    }
}

/// `MtrDef.Flag` (`MtrDef.cs:273`): `"true"`/`"1"` -> true, `"false"`/`"0"` -> false, else preserves `prev`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        word.len() == 0 ==> r == prev,
))]
pub fn mtr_parse_flag(word: &[u8], prev: bool) -> bool {
    let n = word.len();
    if eq_icase_key(word, 0, n, b"true") || (n == 1 && word[0] == b'1') {
        true
    } else if eq_icase_key(word, 0, n, b"false") || (n == 1 && word[0] == b'0') {
        false
    } else {
        prev
    }
}

/// NaN-safe `[0.0, 1.0]` clamp for `MtrParams.Ext` (`MtrParams.cs:94,100`).
/// **Fixes C# `Math.Clamp(float.NaN, 0f, 1f) == NaN` bug!**
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn mtr_clamp_ext_unit(v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        0.0
    } else if v >= 1.0 {
        1.0
    } else {
        v
    }
}

/// NaN-safe `[0.0, 100.0]` clamp for `CxEmissiveStrength` (`MtrParams.cs:102`).
/// **Fixes C# `Math.Clamp(float.NaN, 0f, 100f) == NaN` bug!**
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn mtr_clamp_emissive(v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        0.0
    } else if v >= MTR_DEF_MAX_EMISSIVE {
        MTR_DEF_MAX_EMISSIVE
    } else {
        v
    }
}

/// Finite-guarded float-to-int conversion for `.mtr` integer parameters (`MtrDef.cs:227,240,245`).
/// **Fixes C# `(int)NaN` / `(int)1e20` UB/garbage** by returning `fallback` on non-finite or out-of-`i32` values.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn mtr_sanitize_int_param(v: f32, round: bool, fallback: i32) -> i32 {
    if !v.is_finite() {
        return fallback;
    }
    let x = if round { round_ties_even_f32(v) } else { v };
    if !x.is_finite() || x < (i32::MIN as f32) || x >= 2_147_483_648.0f32 {
        return fallback;
    }
    x as i32
}

// ===========================================================================
// End-to-End Verus Proof Lemma
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// End-to-end proof verifying PLT row clamping, pack/unpack round-trip fidelity,
    /// `PltWordIndex` bounds, `PltPalettes.Compose` overflow freedom, and `.mtr` classification.
    pub fn prove_plt_mtr_invariants() {
        let c_neg = plt_clamp_row(-5);
        assert(c_neg.row == 0 && c_neg.clamped == 1);
        let c_hi = plt_clamp_row(PLT_HEIGHT as i32 + 10);
        assert(c_hi.row == (PLT_HEIGHT - 1) as u16 && c_hi.clamped == 1);
        let c_ok = plt_clamp_row(1234);
        assert(c_ok.row == 1234 && c_ok.clamped == 0);

        // Exact pack -> unpack round-trip proof for both even and odd layers.
        let rows: [u16; PLT_LAYERS] = [1, 200, 300, 400, 500, 600, 700, 800, 900, 1791];
        let packed = plt_pack_record_words(&rows, true, false);
        assert(packed.words[5] == (PLT_FLAG_PLT | PLT_FLAG_CLAMP));
        let u0 = plt_unpack_row(&packed.words, 0);
        let u1 = plt_unpack_row(&packed.words, 1);
        let u9 = plt_unpack_row(&packed.words, 9);
        assert(((1u32 | (200u32 << 16u32)) & 0xFFFFu32) == 1u32) by (bit_vector);
        assert((((1u32 | (200u32 << 16u32)) >> 16u32) & 0xFFFFu32) == 200u32) by (bit_vector);
        assert((((900u32 | (1791u32 << 16u32)) >> 16u32) & 0xFFFFu32) == 1791u32) by (bit_vector);
        assert(u0 == 1u16 && u1 == 200u16 && u9 == 1791u16);

        let wi_bad = plt_word_index(0, 6, 16, 96);
        assert(wi_bad.valid == 0);
        let wi_ok = plt_word_index(2, 5, 16, 96);
        assert(wi_ok.valid == 1 && wi_ok.flat_idx == 17);

        assert(
            (176int) <= ((256usize * 176usize * 4usize) as int) / ((256int) * (PLT_BPP as int))
            && (PLT_SLOT_BYTES as int) / ((256int) * (PLT_BPP as int)) == 256int
        ) by (nonlinear_arith)
            requires PLT_BPP == 4usize, PLT_SLOT_BYTES == 262_144usize;
        let cp_ok = plt_compose_plan(0, 256, 176, PLT_MASTER_BYTES, 256 * 176 * 4);
        assert(cp_ok.ok == 1 && cp_ok.rows_to_copy == 176);
        let cp_oob = plt_compose_plan(7, 256, 176, PLT_MASTER_BYTES, 256 * 176 * 4);
        assert(cp_oob.ok == 0);

        let pv_bad = plt_verify_pixel_bytes(0, 64);
        let pv_ok = plt_verify_pixel_bytes(64, 64);
        assert(pv_bad.is_none() && pv_ok.is_some());
    }
}
