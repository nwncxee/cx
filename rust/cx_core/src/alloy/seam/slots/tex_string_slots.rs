//! Verus-verified pure domain logic for `TexSeam` and `StringSlots`:
//! `.txi` sampler attribute parsing, `MaterialParams` classification & 16-byte resref matching,
//! and overflow-free `GetTextLine` ring buffer slot planning.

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

/// ASCII case-insensitive equality against a lowercase literal slice.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= buf.len(),
    ensures
        r ==> (end - start == lit.len()),
))]
fn eq_icase_slice(buf: &[u8], start: usize, end: usize, lit: &[u8]) -> bool {
    if end - start != lit.len() {
        return false;
    }
    let mut k: usize = 0;
    while k < lit.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= lit.len(),
                end - start == lit.len(),
                end <= buf.len(),
            ]);
            verus_builtin::decreases(lit.len() - k);
        });
        if ascii_lower(buf[start + k]) != lit[k] {
            return false;
        }
        k += 1;
    }
    true
}

/// `.txi` truthy test (`TexSeam.Truthy`): false for empty, `"0"`, or `"false"` (case-insensitive).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= buf.len(),
    ensures
        start == end ==> !r,
))]
fn txi_truthy(buf: &[u8], start: usize, end: usize) -> bool {
    let len = end - start;
    if len == 0 {
        return false;
    }
    if len == 1 && buf[start] == b'0' {
        return false;
    }
    if eq_icase_slice(buf, start, end, b"false") {
        return false;
    }
    true
}

/// Parse a `.txi` sampler attribute fragment (`TexSeam.Parse`, `TexSeam.cs:154-176`) for
/// `clamp`, `filter` (inverted to `nearest`), and `mipmap`.
/// Records the first unknown key span with guaranteed `unknown_start + unknown_len <= attrs.len()`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.ok == 0 || out.ok == 1,
        out.clamp == TXI_TRI_UNSET || out.clamp == TXI_TRI_FALSE || out.clamp == TXI_TRI_TRUE,
        out.nearest == TXI_TRI_UNSET || out.nearest == TXI_TRI_FALSE || out.nearest == TXI_TRI_TRUE,
        out.mipmap == TXI_TRI_UNSET || out.mipmap == TXI_TRI_FALSE || out.mipmap == TXI_TRI_TRUE,
        out.unknown_start <= attrs.len(),
        out.unknown_len <= attrs.len() - out.unknown_start,
        out.ok == 1 ==> out.unknown_len == 0,
        out.ok == 0 ==> out.unknown_len > 0,
))]
pub fn tex_seam_parse_txi_attrs(attrs: &[u8]) -> TxiSamplerParse {
    let mut clamp = TXI_TRI_UNSET;
    let mut nearest = TXI_TRI_UNSET;
    let mut mipmap = TXI_TRI_UNSET;
    let mut ok: u8 = 1;
    let mut unknown_start: usize = 0;
    let mut unknown_len: usize = 0;

    let mut pos: usize = 0;
    let n = attrs.len();
    while pos < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= n && n == attrs.len(),
                ok == 0 || ok == 1,
                clamp == TXI_TRI_UNSET || clamp == TXI_TRI_FALSE || clamp == TXI_TRI_TRUE,
                nearest == TXI_TRI_UNSET || nearest == TXI_TRI_FALSE || nearest == TXI_TRI_TRUE,
                mipmap == TXI_TRI_UNSET || mipmap == TXI_TRI_FALSE || mipmap == TXI_TRI_TRUE,
                unknown_start <= n,
                unknown_len <= n - unknown_start,
                ok == 1 ==> unknown_len == 0,
                ok == 0 ==> unknown_len > 0,
            ]);
            verus_builtin::decreases(n - pos);
        });
        // Find line end '\n' or '\r'.
        let line_start = pos;
        let mut line_end = pos;
        while line_end < n && attrs[line_end] != b'\n' && attrs[line_end] != b'\r' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([line_start <= line_end && line_end <= n && n == attrs.len()]);
                verus_builtin::decreases(n - line_end);
            });
            line_end += 1;
        }
        // Advance pos past line + at least one delimiter if present.
        pos = if line_end < n { line_end + 1 } else { n };

        // Trim leading spaces/tabs on line.
        let mut s = line_start;
        while s < line_end && (attrs[s] == b' ' || attrs[s] == b'\t') {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([line_start <= s && s <= line_end && line_end <= n && n == attrs.len()]);
                verus_builtin::decreases(line_end - s);
            });
            s += 1;
        }
        // Trim trailing spaces/tabs.
        let mut e = line_end;
        while e > s && (attrs[e - 1] == b' ' || attrs[e - 1] == b'\t') {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    s <= e && e <= line_end && line_end <= n && n == attrs.len(),
                    s < line_end ==> (attrs[s as int] != b' ' && attrs[s as int] != b'\t'),
                ]);
                verus_builtin::decreases(e - s);
            });
            e -= 1;
        }
        if s == e {
            continue;
        }
        // Split key and value at first ' ' or '\t'.
        let mut sp = s;
        while sp < e && attrs[sp] != b' ' && attrs[sp] != b'\t' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    s <= sp && sp <= e && e <= n && n == attrs.len(),
                    (sp > s) || (sp == s && s < e && attrs[s as int] != b' ' && attrs[s as int] != b'\t'),
                ]);
                verus_builtin::decreases(e - sp);
            });
            sp += 1;
        }
        let mut vs = sp;
        while vs < e && (attrs[vs] == b' ' || attrs[vs] == b'\t') {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    s < sp && sp <= vs && vs <= e && e <= n && n == attrs.len(),
                ]);
                verus_builtin::decreases(e - vs);
            });
            vs += 1;
        }

        if eq_icase_slice(attrs, s, sp, b"clamp") {
            clamp = if txi_truthy(attrs, vs, e) {
                TXI_TRI_TRUE
            } else {
                TXI_TRI_FALSE
            };
        } else if eq_icase_slice(attrs, s, sp, b"filter") {
            nearest = if txi_truthy(attrs, vs, e) {
                TXI_TRI_FALSE
            } else {
                TXI_TRI_TRUE
            };
        } else if eq_icase_slice(attrs, s, sp, b"mipmap") {
            mipmap = if txi_truthy(attrs, vs, e) {
                TXI_TRI_TRUE
            } else {
                TXI_TRI_FALSE
            };
        } else {
            if ok == 1 {
                unknown_start = s;
                unknown_len = sp - s;
            }
            ok = 0;
        }
    }

    TxiSamplerParse {
        clamp,
        nearest,
        mipmap,
        ok,
        _pad: [0; 4],
        unknown_start,
        unknown_len,
    }
}

/// Classify a `Gob::SetMaterialParam` call (`TexSeam.cs` `MaterialParams.ParamOf` + reset check).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.is_reset == 0 || out.is_reset == 1,
        out.is_content == 0 || out.is_content == 1,
        out.param_id <= MAT_PARAM_CX_STRAND_SECOND,
        value.len() == 0 ==> (out.is_reset == 1 && out.param_id == MAT_PARAM_NONE && out.is_content == 0),
        (value.len() > 0 && name.len() == 0) ==> (out.is_reset == 0 && out.param_id == MAT_PARAM_NONE && out.is_content == 0),
        out.is_content == 1 ==> out.param_id == MAT_PARAM_NONE,
))]
pub fn tex_seam_classify_mat_param(name: &[u8], value: &[u8]) -> MatParamKind {
    if value.is_empty() {
        return MatParamKind {
            param_id: MAT_PARAM_NONE,
            is_reset: 1,
            is_content: 0,
            _pad: 0,
        };
    }
    if name.is_empty() {
        return MatParamKind {
            param_id: MAT_PARAM_NONE,
            is_reset: 0,
            is_content: 0,
            _pad: 0,
        };
    }
    let n = name.len();
    let id = if eq_icase_slice(name, 0, n, b"specularity") {
        MAT_PARAM_SPECULARITY
    } else if eq_icase_slice(name, 0, n, b"roughness") {
        MAT_PARAM_ROUGHNESS
    } else if eq_icase_slice(name, 0, n, b"metallicness") {
        MAT_PARAM_METALLICNESS
    } else if eq_icase_slice(name, 0, n, b"customspecularcolor") {
        MAT_PARAM_CUSTOM_SPECULAR_COLOR
    } else if eq_icase_slice(name, 0, n, b"cxmetallic") {
        MAT_PARAM_CX_METALLIC
    } else if eq_icase_slice(name, 0, n, b"cxroughness") {
        MAT_PARAM_CX_ROUGHNESS
    } else if eq_icase_slice(name, 0, n, b"cxclearcoat") {
        MAT_PARAM_CX_CLEARCOAT
    } else if eq_icase_slice(name, 0, n, b"cxclearcoatroughness") {
        MAT_PARAM_CX_CLEARCOAT_ROUGHNESS
    } else if eq_icase_slice(name, 0, n, b"cxsheencolor") {
        MAT_PARAM_CX_SHEEN_COLOR
    } else if eq_icase_slice(name, 0, n, b"cxsheenroughness") {
        MAT_PARAM_CX_SHEEN_ROUGHNESS
    } else if eq_icase_slice(name, 0, n, b"cxemissivestrength") {
        MAT_PARAM_CX_EMISSIVE_STRENGTH
    } else if eq_icase_slice(name, 0, n, b"cxorm") {
        MAT_PARAM_CX_ORM
    } else if eq_icase_slice(name, 0, n, b"cxsnowcover") {
        MAT_PARAM_CX_SNOW_COVER
    } else if eq_icase_slice(name, 0, n, b"cxrainwetness") {
        MAT_PARAM_CX_RAIN_WETNESS
    } else if eq_icase_slice(name, 0, n, b"cxfootprints") {
        MAT_PARAM_CX_FOOTPRINTS
    } else if eq_icase_slice(name, 0, n, b"cxskin") {
        MAT_PARAM_CX_SKIN
    } else if eq_icase_slice(name, 0, n, b"cxskinsoftness") {
        MAT_PARAM_CX_SKIN_SOFTNESS
    } else if eq_icase_slice(name, 0, n, b"cxthinness") {
        MAT_PARAM_CX_THINNESS
    } else if eq_icase_slice(name, 0, n, b"cxstrand") {
        MAT_PARAM_CX_STRAND
    } else if eq_icase_slice(name, 0, n, b"cxstrandroughness") {
        MAT_PARAM_CX_STRAND_ROUGHNESS
    } else if eq_icase_slice(name, 0, n, b"cxstrandangle") {
        MAT_PARAM_CX_STRAND_ANGLE
    } else if eq_icase_slice(name, 0, n, b"cxstrandsecond") {
        MAT_PARAM_CX_STRAND_SECOND
    } else {
        MAT_PARAM_NONE
    };
    MatParamKind {
        param_id: id,
        is_reset: 0,
        is_content: if id == MAT_PARAM_NONE { 1 } else { 0 },
        _pad: 0,
    }
}

/// Case-insensitive comparison over the first `MAT_RESREF_BYTES` (16) bytes (`MaterialParams.ContentOverride.SameMaterial`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (a.len() == 0 && b.len() == 0) ==> r,
))]
pub fn tex_seam_same_material(a: &[u8], b: &[u8]) -> bool {
    let la = if a.len() < MAT_RESREF_BYTES {
        a.len()
    } else {
        MAT_RESREF_BYTES
    };
    let lb = if b.len() < MAT_RESREF_BYTES {
        b.len()
    } else {
        MAT_RESREF_BYTES
    };
    if la != lb {
        return false;
    }
    let mut i: usize = 0;
    while i < la {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= la,
                la <= a.len(),
                la <= b.len(),
                la <= MAT_RESREF_BYTES,
            ]);
            verus_builtin::decreases(la - i);
        });
        if ascii_lower(a[i]) != ascii_lower(b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

// ===========================================================================
// StringSlots: Line Ring Slot & Capacity Plan
// ===========================================================================

/// Valid `CAurString` vtable slot index (`0..STRING_SLOTS_COUNT`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (0 <= slot && (slot as usize) < STRING_SLOTS_COUNT),
))]
pub const fn string_slot_index_valid(slot: i32) -> bool {
    slot >= 0 && (slot as usize) < STRING_SLOTS_COUNT
}

/// Compute the next ring slot and overflow-free native buffer capacity for `StringSlots.GetTextLine`
/// (`StringSlots.cs:422-432`). Rejects `src_len >= STRING_LINE_MAX_CAP` instead of overflowing `src_len + 1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.ok == 0 || out.ok == 1,
        out.slot == next % STRING_LINE_RING_SIZE,
        (out.next as int) == (((next % STRING_LINE_RING_SIZE) as int) + 1) % (STRING_LINE_RING_SIZE as int),
        out.slot < STRING_LINE_RING_SIZE,
        out.next < STRING_LINE_RING_SIZE,
        src_len >= STRING_LINE_MAX_CAP ==> out.ok == 0,
        src_len < STRING_LINE_MAX_CAP ==> out.ok == 1,
        (src_len < STRING_LINE_MAX_CAP && cur_cap < STRING_LINE_MIN_CAP && src_len + 1 <= STRING_LINE_MIN_CAP)
            ==> out.alloc_cap == STRING_LINE_MIN_CAP,
        out.ok == 1 ==> (
            out.alloc_cap > src_len
            && out.alloc_cap >= STRING_LINE_MIN_CAP
            && out.alloc_cap <= STRING_LINE_MAX_CAP
        ),
))]
pub const fn string_line_ring_plan(next: usize, cur_cap: usize, src_len: usize) -> LineRingSlotPlan {
    let slot = next % STRING_LINE_RING_SIZE;
    let next_idx = (slot + 1) % STRING_LINE_RING_SIZE;
    if src_len >= STRING_LINE_MAX_CAP {
        return LineRingSlotPlan {
            slot,
            next: next_idx,
            alloc_cap: 0,
            ok: 0,
            _pad: [0; 7],
        };
    }
    let need = src_len + 1;
    let base = if need < STRING_LINE_MIN_CAP {
        STRING_LINE_MIN_CAP
    } else {
        need
    };
    let alloc_cap = if cur_cap >= need && cur_cap <= STRING_LINE_MAX_CAP && cur_cap >= STRING_LINE_MIN_CAP {
        cur_cap
    } else {
        base
    };
    LineRingSlotPlan {
        slot,
        next: next_idx,
        alloc_cap,
        ok: 1,
        _pad: [0; 7],
    }
}

// ===========================================================================
// End-to-End Verus Proof Lemma
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// End-to-end proof covering `TexSeam` and `StringSlots` bounds invariants.
    pub fn prove_tex_string_slots_invariants() {
        let s0 = string_slot_index_valid(0);
        let s51 = string_slot_index_valid(51);
        let s52 = string_slot_index_valid(52);
        assert(s0 && s51 && !s52);

        let p0 = string_line_ring_plan(15, 0, 10);
        assert(p0.ok == 1 && p0.slot == 15 && p0.next == 0 && p0.alloc_cap == STRING_LINE_MIN_CAP);
        let p_big = string_line_ring_plan(0, 0, STRING_LINE_MAX_CAP);
        assert(p_big.ok == 0);

        let reset = tex_seam_classify_mat_param(b"CxRoughness", b"");
        assert(reset.is_reset == 1 && reset.param_id == MAT_PARAM_NONE);
    }
}
