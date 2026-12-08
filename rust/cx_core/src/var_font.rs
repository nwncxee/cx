//! Verus-verified SFNT directory parser, `gvar` packed point/delta decoders,
//! `glyf` simple/composite outline decoders, and SFNT checksum/header helpers
//! (`managed/Ui/VarFont.cs`, `managed/Ui/FontCatalog.cs` `Sfnt`).
//!
//! Guarantees zero panics, zero OOB reads, and termination on arbitrary untrusted
//! TrueType/variable-font byte streams.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_TRUETYPE: u32 = 0x0001_0000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_OTTO: u32 = 0x4F54_544F;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_TRUEMAC: u32 = 0x7472_7565;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_TTCF: u32 = 0x7474_6366;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TTC_FONTS: usize = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_COMPONENTS: usize = 4096;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_FONT_BYTES: usize = 16 * 1024 * 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SFNT_TABLES: usize = 256;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const TAG_HEAD: u32 = 0x6865_6164;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const TAG_HHEA: u32 = 0x6868_6561;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const TAG_MAXP: u32 = 0x6D61_7870;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const TAG_HMTX: u32 = 0x686D_7478;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const TAG_CMAP: u32 = 0x636D_6170;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const TAG_LOCA: u32 = 0x6C6F_6361;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const TAG_GLYF: u32 = 0x676C_7966;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const TAG_CFF: u32 = 0x4346_4620;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const ARG_WORDS: u16 = 0x0001;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const ARGS_XY: u16 = 0x0002;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const SCALE: u16 = 0x0008;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const MORE: u16 = 0x0020;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const XY_SCALE: u16 = 0x0040;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const TWO_BY_TWO: u16 = 0x0080;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SfntTableRec {
    pub tag: u32,
    pub off: i32,
    pub len: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CompositePart {
    pub flags: i32,
    pub glyph: i32,
    pub a1: i32,
    pub a2: i32,
    pub transform_off: i32,
    pub transform_len: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SfntHeaderParams {
    pub num_tables: u16,
    pub search_range: u16,
    pub entry_selector: u16,
    pub range_shift: u16,
}

pub struct SimpleGlyphOut {
    pub ends: Vec<i32>,
    pub xs: Vec<i32>,
    pub ys: Vec<i32>,
    pub on_curve: Vec<u8>,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExSfntTableRec(SfntTableRec);

    #[verifier::external_type_specification]
    pub struct ExCompositePart(CompositePart);

    #[verifier::external_type_specification]
    pub struct ExSfntHeaderParams(SfntHeaderParams);

    #[verifier::external_type_specification]
    pub struct ExSimpleGlyphOut(SimpleGlyphOut);
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 2 <= b.len(),
    ensures
        true,
))]
fn read_u16_be(b: &[u8], off: usize) -> u16 {
    ((b[off] as u16) << 8) | (b[off + 1] as u16)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 2 <= b.len(),
    ensures
        true,
))]
fn read_i16_be(b: &[u8], off: usize) -> i16 {
    read_u16_be(b, off) as i16
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 4 <= b.len(),
    ensures
        true,
))]
fn read_u32_be(b: &[u8], off: usize) -> u32 {
    ((b[off] as u32) << 24)
        | ((b[off + 1] as u32) << 16)
        | ((b[off + 2] as u32) << 8)
        | (b[off + 3] as u32)
}

/// Number of fonts in an sfnt or TTC file (`0..=256`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r <= MAX_TTC_FONTS as i32,
))]
pub fn sfnt_count(b: &[u8]) -> i32 {
    if b.len() < 12 {
        return 0;
    }
    let tag = read_u32_be(b, 0);
    if tag == TAG_TTCF {
        let n = read_u32_be(b, 8);
        if n > MAX_TTC_FONTS as u32 {
            MAX_TTC_FONTS as i32
        } else {
            n as i32
        }
    } else if tag == TAG_TRUETYPE || tag == TAG_OTTO || tag == TAG_TRUEMAC {
        1
    } else {
        0
    }
}

/// Byte offset of font `index`'s offset table inside `b`, validated so `at + 12 <= b.len()`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> r.unwrap() + 12 <= b.len(),
))]
pub fn sfnt_font_offset(b: &[u8], index: i32) -> Option<usize> {
    if b.len() < 12 || index < 0 {
        return None;
    }
    let tag = read_u32_be(b, 0);
    let at: usize = if tag == TAG_TTCF {
        let idx = index as usize;
        if idx > (b.len() - 12) / 4 {
            return None;
        }
        let rec_off = 12 + idx * 4;
        if 4 > b.len() - rec_off {
            return None;
        }
        read_u32_be(b, rec_off) as usize
    } else if index == 0 {
        0
    } else {
        return None;
    };
    if at > b.len() - 12 {
        return None;
    }
    Some(at)
}

/// Parse font `index`'s table directory, verifying every entry's `[off..off+len)` lies inside `b`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        b.len() <= i32::MAX as usize,
    ensures
        out.is_some() ==> (
            forall|k: int| 0 <= k < out.unwrap().len() as int ==> (
                0 <= out.unwrap()[k].off
                && 0 <= out.unwrap()[k].len
                && (out.unwrap()[k].off as usize) + (out.unwrap()[k].len as usize) <= b.len()
            )
        ),
))]
pub fn sfnt_table_dir(b: &[u8], index: i32) -> Option<Vec<SfntTableRec>> {
    let at = match sfnt_font_offset(b, index) {
        Some(v) => v,
        None => return None,
    };
    let n = read_u16_be(b, at + 4) as usize;
    let dir_start = at + 12;
    if n > (b.len() - dir_start) / 16 {
        return None;
    }
    let mut out: Vec<SfntTableRec> = Vec::new();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                dir_start + n * 16 <= b.len(),
                b.len() <= i32::MAX as usize,
                forall|k: int| 0 <= k < out.len() as int ==> (
                    0 <= out[k].off
                    && 0 <= out[k].len
                    && (out[k].off as usize) + (out[k].len as usize) <= b.len()
                ),
            ]);
            verus_builtin::decreases(n - i);
        });
        let rec = dir_start + i * 16;
        let tag = read_u32_be(b, rec);
        let off = read_u32_be(b, rec + 8) as usize;
        let len = read_u32_be(b, rec + 12) as usize;
        if off > b.len() || len > b.len() - off {
            return None;
        }
        out.push(SfntTableRec {
            tag,
            off: off as i32,
            len: len as i32,
        });
        i = i + 1;
    }
    Some(out)
}

/// Decode `gvar` packed point numbers starting at `start_p` inside `b`.
/// Returns `Some((true, next_p, empty))` when count == 0 ("all points"),
/// `Some((false, next_p, pts))` on explicit point list, or `None` on truncated input.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> r.unwrap().1 <= b.len(),
))]
pub fn decode_gvar_points(b: &[u8], start_p: usize) -> Option<(bool, usize, Vec<i32>)> {
    if start_p >= b.len() {
        return None;
    }
    let mut p = start_p;
    let first = b[p] as usize;
    p = p + 1;
    if first == 0 {
        return Some((true, p, Vec::new()));
    }
    let count: usize = if (first & 0x80) != 0 {
        if p >= b.len() {
            return None;
        }
        let low = b[p] as usize;
        p = p + 1;
        ((first & 0x7F) << 8) | low
    } else {
        first
    };
    let mut pts: Vec<i32> = Vec::new();
    let mut v: i32 = 0;
    let mut i: usize = 0;
    while i < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= count,
                p <= b.len(),
                pts.len() == i,
            ]);
            verus_builtin::decreases(count - i);
        });
        if p >= b.len() {
            return None;
        }
        let control = b[p];
        p = p + 1;
        let words = (control & 0x80) != 0;
        let run_raw = ((control & 0x7F) as usize) + 1;
        let remain = count - i;
        let take = if run_raw < remain { run_raw } else { remain };
        let mut r: usize = 0;
        while r < take {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    r <= take,
                    take >= 1,
                    i + take <= count,
                    p <= b.len(),
                    pts.len() == i + r,
                ]);
                verus_builtin::decreases(take - r);
            });
            let step: i32 = if words {
                if b.len() - p < 2 {
                    return None;
                }
                let u = read_u16_be(b, p) as i32;
                p = p + 2;
                u
            } else {
                if p >= b.len() {
                    return None;
                }
                let u = b[p] as i32;
                p = p + 1;
                u
            };
            v = v.wrapping_add(step);
            pts.push(v);
            r = r + 1;
        }
        i = i + take;
    }
    Some((false, p, pts))
}

/// Decode `n` `gvar` packed deltas starting at `start_p` inside `b`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (r.unwrap().0 <= b.len() && r.unwrap().1.len() == n),
))]
pub fn decode_gvar_deltas(b: &[u8], start_p: usize, n: usize) -> Option<(usize, Vec<i32>)> {
    if start_p > b.len() {
        return None;
    }
    let mut p = start_p;
    let mut out: Vec<i32> = Vec::new();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                p <= b.len(),
                out.len() == i,
            ]);
            verus_builtin::decreases(n - i);
        });
        if p >= b.len() {
            return None;
        }
        let control = b[p];
        p = p + 1;
        let run_raw = ((control & 0x3F) as usize) + 1;
        let remain = n - i;
        let take = if run_raw < remain { run_raw } else { remain };
        let is_zero = (control & 0x80) != 0;
        let is_word = (control & 0x40) != 0;
        let mut r: usize = 0;
        while r < take {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    r <= take,
                    take >= 1,
                    i + take <= n,
                    p <= b.len(),
                    out.len() == i + r,
                ]);
                verus_builtin::decreases(take - r);
            });
            let d: i32 = if is_zero {
                0
            } else if is_word {
                if b.len() - p < 2 {
                    return None;
                }
                let s = read_i16_be(b, p) as i32;
                p = p + 2;
                s
            } else {
                if p >= b.len() {
                    return None;
                }
                let s = (b[p] as i8) as i32;
                p = p + 1;
                s
            };
            out.push(d);
            r = r + 1;
        }
        i = i + take;
    }
    Some((p, out))
}

/// Decode a TrueType simple glyph at `at` (starting at its 10-byte glyph header) inside `b`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (
            r.unwrap().xs.len() == r.unwrap().ys.len()
            && r.unwrap().xs.len() == r.unwrap().on_curve.len()
        ),
))]
pub fn decode_simple_glyph(b: &[u8], at: usize, contours: i32) -> Option<SimpleGlyphOut> {
    if contours < 0 || at > b.len() || b.len() - at < 10 {
        return None;
    }
    let c_u = contours as usize;
    let ends_start = at + 10;
    if c_u > (b.len() - ends_start) / 2 {
        return None;
    }
    let mut ends: Vec<i32> = Vec::new();
    let mut ci: usize = 0;
    let mut prev_end: i32 = -1;
    while ci < c_u {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                ci <= c_u,
                ends_start + c_u * 2 <= b.len(),
                ends.len() == ci,
            ]);
            verus_builtin::decreases(c_u - ci);
        });
        let e = read_u16_be(b, ends_start + ci * 2) as i32;
        if ci > 0 && e <= prev_end {
            return None;
        }
        prev_end = e;
        ends.push(e);
        ci = ci + 1;
    }
    let count: usize = if c_u == 0 {
        0
    } else {
        let last = ends[c_u - 1];
        if last < 0 {
            return None;
        }
        (last as usize) + 1
    };

    let mut p = ends_start + c_u * 2;
    if b.len() - p < 2 {
        return None;
    }
    let instr_len = read_u16_be(b, p) as usize;
    p = p + 2;
    if instr_len > b.len() - p {
        return None;
    }
    p = p + instr_len;

    let mut flags: Vec<u8> = Vec::new();
    let mut i: usize = 0;
    while i < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= count,
                p <= b.len(),
                flags.len() == i,
            ]);
            verus_builtin::decreases(count - i);
        });
        if p >= b.len() {
            return None;
        }
        let fb = b[p];
        p = p + 1;
        flags.push(fb);
        i = i + 1;
        if (fb & 8) != 0 {
            if p >= b.len() {
                return None;
            }
            let rep = b[p] as usize;
            p = p + 1;
            let remain = count - i;
            let take = if rep < remain { rep } else { remain };
            let mut r: usize = 0;
            while r < take {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        r <= take,
                        i + take <= count,
                        flags.len() == i + r,
                    ]);
                    verus_builtin::decreases(take - r);
                });
                flags.push(fb);
                r = r + 1;
            }
            i = i + take;
        }
    }

    let mut xs: Vec<i32> = Vec::new();
    let mut vx: i32 = 0;
    let mut ix: usize = 0;
    while ix < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                ix <= count,
                flags.len() == count,
                xs.len() == ix,
                p <= b.len(),
            ]);
            verus_builtin::decreases(count - ix);
        });
        let f = flags[ix];
        if (f & 2) != 0 {
            if p >= b.len() {
                return None;
            }
            let d = b[p] as i32;
            p = p + 1;
            vx = if (f & 16) != 0 { vx.wrapping_add(d) } else { vx.wrapping_sub(d) };
        } else if (f & 16) == 0 {
            if b.len() - p < 2 {
                return None;
            }
            let d = read_i16_be(b, p) as i32;
            p = p + 2;
            vx = vx.wrapping_add(d);
        }
        xs.push(vx);
        ix = ix + 1;
    }

    let mut ys: Vec<i32> = Vec::new();
    let mut vy: i32 = 0;
    let mut iy: usize = 0;
    while iy < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                iy <= count,
                flags.len() == count,
                ys.len() == iy,
                p <= b.len(),
            ]);
            verus_builtin::decreases(count - iy);
        });
        let f = flags[iy];
        if (f & 4) != 0 {
            if p >= b.len() {
                return None;
            }
            let d = b[p] as i32;
            p = p + 1;
            vy = if (f & 32) != 0 { vy.wrapping_add(d) } else { vy.wrapping_sub(d) };
        } else if (f & 32) == 0 {
            if b.len() - p < 2 {
                return None;
            }
            let d = read_i16_be(b, p) as i32;
            p = p + 2;
            vy = vy.wrapping_add(d);
        }
        ys.push(vy);
        iy = iy + 1;
    }

    let mut on_curve: Vec<u8> = Vec::new();
    let mut io: usize = 0;
    while io < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                io <= count,
                flags.len() == count,
                on_curve.len() == io,
            ]);
            verus_builtin::decreases(count - io);
        });
        on_curve.push(flags[io] & 1);
        io = io + 1;
    }

    Some(SimpleGlyphOut { ends, xs, ys, on_curve })
}

/// Decode a TrueType composite glyph's component records starting at `start_p` (`at + 10`).
/// Capped at `MAX_COMPONENTS` to guarantee termination even on cyclic/corrupt `MORE` flags.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        b.len() <= i32::MAX as usize,
    ensures
        r.is_some() ==> (
            forall|k: int| 0 <= k < r.unwrap().len() as int ==> (
                0 <= r.unwrap()[k].transform_off
                && 0 <= r.unwrap()[k].transform_len
                && (r.unwrap()[k].transform_off as usize) + (r.unwrap()[k].transform_len as usize) <= b.len()
            )
        ),
))]
pub fn decode_composite_glyph(b: &[u8], start_p: usize) -> Option<Vec<CompositePart>> {
    if start_p > b.len() {
        return None;
    }
    let mut p = start_p;
    let mut parts: Vec<CompositePart> = Vec::new();
    let mut iter: usize = 0;
    while iter < MAX_COMPONENTS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                iter <= MAX_COMPONENTS,
                p <= b.len(),
                b.len() <= i32::MAX as usize,
                forall|k: int| 0 <= k < parts.len() as int ==> (
                    0 <= parts[k].transform_off
                    && 0 <= parts[k].transform_len
                    && (parts[k].transform_off as usize) + (parts[k].transform_len as usize) <= b.len()
                ),
            ]);
            verus_builtin::decreases(MAX_COMPONENTS - iter);
        });
        if b.len() - p < 4 {
            return None;
        }
        let flags = read_u16_be(b, p);
        let glyph = read_u16_be(b, p + 2) as i32;
        p = p + 4;

        let signed = (flags & ARGS_XY) != 0;
        let a1: i32;
        let a2: i32;
        if (flags & ARG_WORDS) != 0 {
            if b.len() - p < 4 {
                return None;
            }
            if signed {
                a1 = read_i16_be(b, p) as i32;
                a2 = read_i16_be(b, p + 2) as i32;
            } else {
                a1 = read_u16_be(b, p) as i32;
                a2 = read_u16_be(b, p + 2) as i32;
            }
            p = p + 4;
        } else {
            if b.len() - p < 2 {
                return None;
            }
            if signed {
                a1 = (b[p] as i8) as i32;
                a2 = (b[p + 1] as i8) as i32;
            } else {
                a1 = b[p] as i32;
                a2 = b[p + 1] as i32;
            }
            p = p + 2;
        }

        let tlen: usize = if (flags & SCALE) != 0 {
            2
        } else if (flags & XY_SCALE) != 0 {
            4
        } else if (flags & TWO_BY_TWO) != 0 {
            8
        } else {
            0
        };
        if tlen > b.len() - p {
            return None;
        }
        let toff = p;
        p = p + tlen;
        parts.push(CompositePart {
            flags: flags as i32,
            glyph,
            a1,
            a2,
            transform_off: toff as i32,
            transform_len: tlen as i32,
        });
        iter = iter + 1;
        if (flags & MORE) == 0 {
            return Some(parts);
        }
    }
    None
}

/// TrueType big-endian 4-byte-padded table checksum (`VarFont.Pack`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn sfnt_table_checksum(table: &[u8]) -> u32 {
    let mut sum: u32 = 0;
    let mut i: usize = 0;
    while i < table.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= table.len(),
            ]);
            verus_builtin::decreases(table.len() - i);
        });
        let rem = table.len() - i;
        let b0 = table[i] as u32;
        let b1 = if rem > 1 { table[i + 1] as u32 } else { 0 };
        let b2 = if rem > 2 { table[i + 2] as u32 } else { 0 };
        let b3 = if rem > 3 { table[i + 3] as u32 } else { 0 };
        let word = (b0 << 24) | (b1 << 16) | (b2 << 8) | b3;
        sum = sum.wrapping_add(word);
        if rem <= 4 {
            break;
        }
        i = i + 4;
    }
    sum
}

/// Compute TrueType sfnt directory search parameters for `num_tables` (capped to valid u16 range).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        1 <= num_tables && num_tables <= 4095,
    ensures
        r.num_tables == num_tables,
        r.search_range <= num_tables * 16,
        r.range_shift == num_tables * 16 - r.search_range,
))]
pub fn sfnt_header_params(num_tables: u16) -> SfntHeaderParams {
    let mut entry: u16 = 1;
    let mut log: u16 = 0;
    while entry <= num_tables / 2 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= entry && entry <= num_tables,
                num_tables <= 4095,
                log < entry,
            ]);
            verus_builtin::decreases(num_tables - entry);
        });
        entry = entry * 2;
        log = log + 1;
    }
    let search_range = entry * 16;
    let range_shift = num_tables * 16 - search_range;
    SfntHeaderParams {
        num_tables,
        search_range,
        entry_selector: log,
        range_shift,
    }
}

#[allow(unused_variables)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        forall|k: int| 0 <= k < tables.len() as int ==> (
            0 <= tables[k].off
            && 0 <= tables[k].len
            && (tables[k].off as usize) + (tables[k].len as usize) <= b_len
        ),
    ensures
        r.is_some() ==> (r.unwrap().0 + r.unwrap().1 <= b_len),
))]
fn find_sfnt_table(tables: &[SfntTableRec], tag: u32, b_len: usize) -> Option<(usize, usize)> {
    let mut i: usize = 0;
    while i < tables.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= tables.len(),
                forall|k: int| 0 <= k < tables.len() as int ==> (
                    0 <= tables[k].off
                    && 0 <= tables[k].len
                    && (tables[k].off as usize) + (tables[k].len as usize) <= b_len
                ),
            ]);
            verus_builtin::decreases(tables.len() - i);
        });
        if tables[i].tag == tag {
            return Some((tables[i].off as usize, tables[i].len as usize));
        }
        i = i + 1;
    }
    None
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= b.len(),
    ensures
        true,
))]
fn validate_simple_glyph_bounds(b: &[u8], start: usize, end: usize, contours: usize) -> bool {
    if contours == 0 {
        return end - start >= 10;
    }
    if end - start < 10 {
        return false;
    }
    let ends_start = start + 10;
    if contours > (end - ends_start) / 2 {
        return false;
    }
    let mut ci: usize = 0;
    let mut prev_end: i32 = -1;
    while ci < contours {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                ci <= contours,
                ends_start + contours * 2 <= end,
                end <= b.len(),
                prev_end <= 65535,
            ]);
            verus_builtin::decreases(contours - ci);
        });
        let e = read_u16_be(b, ends_start + ci * 2) as i32;
        if ci > 0 && e <= prev_end {
            return false;
        }
        prev_end = e;
        ci = ci + 1;
    }
    if prev_end < 0 {
        return false;
    }
    let count = (prev_end as usize) + 1;
    let mut p = ends_start + contours * 2;
    if end - p < 2 {
        return false;
    }
    let instr_len = read_u16_be(b, p) as usize;
    p = p + 2;
    if instr_len > end - p {
        return false;
    }
    p = p + instr_len;

    let mut x_bytes: usize = 0;
    let mut y_bytes: usize = 0;
    let mut i: usize = 0;
    while i < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= count,
                p <= end,
                end <= b.len(),
                x_bytes <= i * 2,
                y_bytes <= i * 2,
                count <= 65536,
            ]);
            verus_builtin::decreases(count - i);
        });
        if p >= end {
            return false;
        }
        let fb = b[p];
        p = p + 1;
        let x_step: usize = if (fb & 2) != 0 { 1 } else if (fb & 16) == 0 { 2 } else { 0 };
        let y_step: usize = if (fb & 4) != 0 { 1 } else if (fb & 32) == 0 { 2 } else { 0 };
        let mut run: usize = 1;
        if (fb & 8) != 0 {
            if p >= end {
                return false;
            }
            let rep = b[p] as usize;
            p = p + 1;
            if rep > count - i - 1 {
                return false;
            }
            run = run + rep;
        }
        x_bytes = x_bytes + run * x_step;
        y_bytes = y_bytes + run * y_step;
        i = i + run;
    }
    x_bytes <= end - p && y_bytes <= (end - p) - x_bytes
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= b.len(),
    ensures
        true,
))]
fn validate_composite_glyph_bounds(b: &[u8], start: usize, end: usize, num_glyphs: usize) -> bool {
    let mut p = start;
    let mut iter: usize = 0;
    while iter < MAX_COMPONENTS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                iter <= MAX_COMPONENTS,
                p <= end,
                end <= b.len(),
            ]);
            verus_builtin::decreases(MAX_COMPONENTS - iter);
        });
        if end - p < 4 {
            return false;
        }
        let flags = read_u16_be(b, p);
        let glyph = read_u16_be(b, p + 2) as usize;
        p = p + 4;
        if glyph >= num_glyphs {
            return false;
        }
        let arg_bytes: usize = if (flags & ARG_WORDS) != 0 { 4 } else { 2 };
        if arg_bytes > end - p {
            return false;
        }
        p = p + arg_bytes;
        let tlen: usize = if (flags & SCALE) != 0 {
            2
        } else if (flags & XY_SCALE) != 0 {
            4
        } else if (flags & TWO_BY_TWO) != 0 {
            8
        } else {
            0
        };
        if tlen > end - p {
            return false;
        }
        p = p + tlen;
        iter = iter + 1;
        if (flags & MORE) == 0 {
            return true;
        }
    }
    false
}

/// Validate an untrusted SFNT/TTF/TTC font buffer before passing it to `stb_truetype` (which takes no
/// length parameter and performs unchecked pointer reads and 32-bit `w * h` allocations).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> (b.len() >= 12 && b.len() <= MAX_FONT_BYTES),
))]
pub fn sfnt_validate_for_stb(b: &[u8], index: i32) -> bool {
    if b.len() < 12 || b.len() > MAX_FONT_BYTES {
        return false;
    }
    let at = match sfnt_font_offset(b, index) {
        Some(v) => v,
        None => return false,
    };
    let sfnt_tag = read_u32_be(b, at);
    if sfnt_tag != TAG_TRUETYPE && sfnt_tag != TAG_TRUEMAC && sfnt_tag != TAG_OTTO {
        return false;
    }
    let tables = match sfnt_table_dir(b, index) {
        Some(v) => v,
        None => return false,
    };
    if tables.is_empty() || tables.len() > MAX_SFNT_TABLES {
        return false;
    }

    let (head_off, head_len) = match find_sfnt_table(&tables, TAG_HEAD, b.len()) {
        Some(v) => v,
        None => return false,
    };
    if head_len < 54 {
        return false;
    }
    let units_per_em = read_u16_be(b, head_off + 18);
    if units_per_em < 16 || units_per_em > 16384 {
        return false;
    }
    let hx0 = read_i16_be(b, head_off + 36);
    let hy0 = read_i16_be(b, head_off + 38);
    let hx1 = read_i16_be(b, head_off + 40);
    let hy1 = read_i16_be(b, head_off + 42);
    if hx0 > hx1 || hy0 > hy1 {
        return false;
    }
    let loca_fmt = read_i16_be(b, head_off + 50);
    if loca_fmt != 0 && loca_fmt != 1 {
        return false;
    }

    let (hhea_off, hhea_len) = match find_sfnt_table(&tables, TAG_HHEA, b.len()) {
        Some(v) => v,
        None => return false,
    };
    if hhea_len < 36 {
        return false;
    }
    let ascent = read_i16_be(b, hhea_off + 4) as i32;
    let descent = read_i16_be(b, hhea_off + 6) as i32;
    if ascent - descent <= 0 {
        return false;
    }
    let num_hmetrics = read_u16_be(b, hhea_off + 34) as usize;
    if num_hmetrics == 0 {
        return false;
    }

    let (maxp_off, maxp_len) = match find_sfnt_table(&tables, TAG_MAXP, b.len()) {
        Some(v) => v,
        None => return false,
    };
    if maxp_len < 6 {
        return false;
    }
    let num_glyphs = read_u16_be(b, maxp_off + 4) as usize;
    if num_glyphs == 0 || num_hmetrics > num_glyphs {
        return false;
    }

    let (_hmtx_off, hmtx_len) = match find_sfnt_table(&tables, TAG_HMTX, b.len()) {
        Some(v) => v,
        None => return false,
    };
    let need_hmtx = num_hmetrics * 4 + (num_glyphs - num_hmetrics) * 2;
    if hmtx_len < need_hmtx {
        return false;
    }

    let (cmap_off, cmap_len) = match find_sfnt_table(&tables, TAG_CMAP, b.len()) {
        Some(v) => v,
        None => return false,
    };
    if cmap_len < 4 {
        return false;
    }
    let cmap_tables = read_u16_be(b, cmap_off + 2) as usize;
    if cmap_tables > (cmap_len - 4) / 8 {
        return false;
    }
    let mut ci: usize = 0;
    while ci < cmap_tables {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                ci <= cmap_tables,
                cmap_off + cmap_len <= b.len(),
                cmap_len >= 4,
                cmap_tables <= (cmap_len - 4) / 8,
            ]);
            verus_builtin::decreases(cmap_tables - ci);
        });
        let rec = cmap_off + 4 + ci * 8;
        let sub_rel = read_u32_be(b, rec + 4) as usize;
        if sub_rel > cmap_len || cmap_len - sub_rel < 2 {
            return false;
        }
        let sub_rem = cmap_len - sub_rel;
        let sub_at = cmap_off + sub_rel;
        let fmt = read_u16_be(b, sub_at);
        if fmt == 0 {
            if sub_rem < 262 {
                return false;
            }
        } else if fmt == 4 {
            if sub_rem < 16 {
                return false;
            }
            let seg_x2 = read_u16_be(b, sub_at + 6) as usize;
            if seg_x2 < 2 || (seg_x2 & 1) != 0 || seg_x2 > (sub_rem - 16) / 4 {
                return false;
            }
        } else if fmt == 6 {
            if sub_rem < 10 {
                return false;
            }
            let entry_cnt = read_u16_be(b, sub_at + 8) as usize;
            if entry_cnt > (sub_rem - 10) / 2 {
                return false;
            }
        } else if fmt == 12 || fmt == 13 {
            if sub_rem < 16 {
                return false;
            }
            let n_groups = read_u32_be(b, sub_at + 12) as usize;
            if n_groups > (sub_rem - 16) / 12 {
                return false;
            }
        }
        ci = ci + 1;
    }

    if sfnt_tag == TAG_OTTO {
        let (cff_off, cff_len) = match find_sfnt_table(&tables, TAG_CFF, b.len()) {
            Some(v) => v,
            None => return false,
        };
        if cff_len < 4 {
            return false;
        }
        let hdr_size = b[cff_off + 2] as usize;
        return hdr_size >= 4 && hdr_size <= cff_len;
    }

    let (loca_off, loca_len) = match find_sfnt_table(&tables, TAG_LOCA, b.len()) {
        Some(v) => v,
        None => return false,
    };
    let (glyf_off, glyf_len) = match find_sfnt_table(&tables, TAG_GLYF, b.len()) {
        Some(v) => v,
        None => return false,
    };
    let entry_size: usize = if loca_fmt == 1 { 4 } else { 2 };
    let loca_entries = num_glyphs + 1;
    if loca_entries > loca_len / entry_size {
        return false;
    }

    let mut g: usize = 0;
    while g < num_glyphs {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                g <= num_glyphs,
                loca_off + loca_len <= b.len(),
                glyf_off + glyf_len <= b.len(),
                loca_fmt == 1 ==> entry_size == 4,
                loca_fmt != 1 ==> entry_size == 2,
                (num_glyphs + 1) * entry_size <= loca_len,
                num_glyphs <= 65535,
            ]);
            verus_builtin::decreases(num_glyphs - g);
        });
        let off0: usize = if loca_fmt == 1 {
            read_u32_be(b, loca_off + g * 4) as usize
        } else {
            (read_u16_be(b, loca_off + g * 2) as usize) * 2
        };
        let off1: usize = if loca_fmt == 1 {
            read_u32_be(b, loca_off + (g + 1) * 4) as usize
        } else {
            (read_u16_be(b, loca_off + (g + 1) * 2) as usize) * 2
        };
        if off0 > off1 || off1 > glyf_len {
            return false;
        }
        if off1 > off0 {
            let g_start = glyf_off + off0;
            let g_end = glyf_off + off1;
            if g_end - g_start < 10 {
                return false;
            }
            let contours = read_i16_be(b, g_start);
            let gx0 = read_i16_be(b, g_start + 2);
            let gy0 = read_i16_be(b, g_start + 4);
            let gx1 = read_i16_be(b, g_start + 6);
            let gy1 = read_i16_be(b, g_start + 8);
            if gx0 > gx1 || gy0 > gy1 {
                return false;
            }
            if contours >= 0 {
                if !validate_simple_glyph_bounds(b, g_start, g_end, contours as usize) {
                    return false;
                }
            } else if contours == -1 {
                if !validate_composite_glyph_bounds(b, g_start + 10, g_end, num_glyphs) {
                    return false;
                }
            } else {
                return false;
            }
        }
        g = g + 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn gvar_points_and_deltas_roundtrip() {
        // Count = 0 -> all points
        let (all, next, pts) = decode_gvar_points(&[0], 0).unwrap();
        assert!(all);
        assert_eq!(next, 1);
        assert!(pts.is_empty());

        // Count = 3, byte run of 3 deltas: +2, +3, +5 -> [2, 5, 10]
        let (all, next, pts) = decode_gvar_points(&[3, 2, 2, 3, 5], 0).unwrap();
        assert!(!all);
        assert_eq!(next, 5);
        assert_eq!(pts, vec![2, 5, 10]);

        // Deltas: 2 zeros (0x81), 1 i8 (-5 = 0xFB), 1 i16 (300 = 0x012C)
        let (next, ds) = decode_gvar_deltas(&[0x81, 0x00, 0xFB, 0x40, 0x01, 0x2C], 0, 4).unwrap();
        assert_eq!(next, 6);
        assert_eq!(ds, vec![0, 0, -5, 300]);

        // Truncated rejected cleanly
        assert!(decode_gvar_points(&[0x80], 0).is_none());
        assert!(decode_gvar_deltas(&[0x40, 0x01], 0, 1).is_none());
    }

    #[test]
    fn sfnt_checksum_and_header() {
        assert_eq!(sfnt_table_checksum(&[0x01, 0x02, 0x03, 0x04, 0x05]), 0x0602_0304);
        let p = sfnt_header_params(12);
        assert_eq!(p.search_range, 8 * 16);
        assert_eq!(p.entry_selector, 3);
        assert_eq!(p.range_shift, 4 * 16);
    }

    #[test]
    fn decode_simple_glyph_rejects_non_monotonic_ends() {
        // 10-byte glyph header + 2 contours with ends [5, 2] (non-monotonic)
        let mut g = vec![0u8; 20];
        g[10..12].copy_from_slice(&5u16.to_be_bytes());
        g[12..14].copy_from_slice(&2u16.to_be_bytes());
        assert!(decode_simple_glyph(&g, 0, 2).is_none());
    }

    #[test]
    fn sfnt_validate_for_stb_accepts_minimal_valid_and_rejects_corrupt() {
        fn build_minimal_ttf(units_per_em: u16, ascent: i16, descent: i16, loca_end_override: Option<u32>) -> Vec<u8> {
            let mut head = vec![0u8; 54];
            head[18..20].copy_from_slice(&units_per_em.to_be_bytes());
            head[50..52].copy_from_slice(&1i16.to_be_bytes()); // long loca
            let mut hhea = vec![0u8; 36];
            hhea[4..6].copy_from_slice(&ascent.to_be_bytes());
            hhea[6..8].copy_from_slice(&descent.to_be_bytes());
            hhea[34..36].copy_from_slice(&1u16.to_be_bytes()); // 1 hmetric
            let mut maxp = vec![0u8; 6];
            maxp[4..6].copy_from_slice(&1u16.to_be_bytes()); // 1 glyph
            let hmtx = vec![0u8; 4];
            let cmap = vec![0u8; 4]; // 0 subtables
            let glyf = vec![0u8; 16];
            let mut loca = vec![0u8; 8];
            let end = loca_end_override.unwrap_or(0);
            loca[4..8].copy_from_slice(&end.to_be_bytes());
            let tables: &[(u32, &[u8])] = &[
                (TAG_CMAP, &cmap),
                (TAG_GLYF, &glyf),
                (TAG_HEAD, &head),
                (TAG_HHEA, &hhea),
                (TAG_HMTX, &hmtx),
                (TAG_LOCA, &loca),
                (TAG_MAXP, &maxp),
            ];
            let n = tables.len();
            let mut out = vec![0u8; 12 + n * 16];
            out[0..4].copy_from_slice(&TAG_TRUETYPE.to_be_bytes());
            out[4..6].copy_from_slice(&(n as u16).to_be_bytes());
            for (i, &(tag, data)) in tables.iter().enumerate() {
                let off = out.len() as u32;
                let rec = 12 + i * 16;
                out[rec..rec + 4].copy_from_slice(&tag.to_be_bytes());
                out[rec + 8..rec + 12].copy_from_slice(&off.to_be_bytes());
                out[rec + 12..rec + 16].copy_from_slice(&(data.len() as u32).to_be_bytes());
                out.extend_from_slice(data);
            }
            out
        }

        assert!(sfnt_validate_for_stb(&build_minimal_ttf(1000, 800, -200, None), 0));
        assert!(!sfnt_validate_for_stb(&build_minimal_ttf(0, 800, -200, None), 0));
        assert!(!sfnt_validate_for_stb(&build_minimal_ttf(1000, 100, 100, None), 0));
        assert!(!sfnt_validate_for_stb(&build_minimal_ttf(1000, 800, -200, Some(999)), 0));
        assert!(!sfnt_validate_for_stb(&[], 0));
    }
}
