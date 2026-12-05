//! Verus-verified lightmap bake cache (`CXLP` v15) header/rect-table framing
//! and union plane addressing (`managed/Alloy/Pass/LightmapBake.Cache.cs`).
//!
//! Guarantees block-alignment, page/dimension bounds, overflow-free union byte
//! sizing, and exact version vs truncation error classification.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CXLP_MAGIC: u32 = 0x504c_5843; // "CXLP" LE
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CXLP_VERSION: i32 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAGE_SIZE: i32 = 4096;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PAGES: i32 = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLOCK: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXEL_BYTES: i32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ENTRIES: i32 = 1_048_576; // 1 << 20
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HEADER_BYTES: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENTRY_BYTES: usize = 24;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_VERSION: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_TRUNCATION: u8 = 2;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct BakeEntry {
    pub key: u64,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct BakeHeader {
    pub err: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub page: i32,
    pub x0: i32,
    pub y0: i32,
    pub uw: i32,
    pub uh: i32,
    pub entry_count: i32,
    pub payload_off: i32,
    pub union_bytes: i32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExBakeEntry(BakeEntry);

    #[verifier::external_type_specification]
    pub struct ExBakeHeader(BakeHeader);
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 4 <= b.len(),
    ensures
        true,
))]
fn read_u32_le(b: &[u8], off: usize) -> u32 {
    (b[off] as u32)
        | ((b[off + 1] as u32) << 8)
        | ((b[off + 2] as u32) << 16)
        | ((b[off + 3] as u32) << 24)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 8 <= b.len(),
    ensures
        true,
))]
fn read_u64_le(b: &[u8], off: usize) -> u64 {
    (read_u32_le(b, off) as u64) | ((read_u32_le(b, off + 4) as u64) << 32)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        off + 4 <= old(out).len(),
    ensures
        final(out).len() == old(out).len(),
))]
fn write_u32_le(out: &mut [u8], off: usize, v: u32) {
    out[off] = (v & 0xFF) as u8;
    out[off + 1] = ((v >> 8) & 0xFF) as u8;
    out[off + 2] = ((v >> 16) & 0xFF) as u8;
    out[off + 3] = ((v >> 24) & 0xFF) as u8;
}

/// Parse and validate a `CXLP` v15 header and rect table from `raw`.
/// `validate_union`: when true (full deserialize), enforces `PageSize`, `MaxPages`, and `Block`
/// alignment and computes `union_bytes`; when false (`ReadTable`), checks magic, version, and table bounds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        raw.len() <= i32::MAX as usize,
    ensures
        r.0.err == ERR_OK ==> (
            1 <= r.0.entry_count && r.0.entry_count <= MAX_ENTRIES
            && r.1.len() == r.0.entry_count as usize
            && HEADER_BYTES <= r.0.payload_off as usize
            && r.0.payload_off as usize <= raw.len()
            && (validate_union ==> (
                0 <= r.0.page && r.0.page < MAX_PAGES
                && 0 <= r.0.x0 && r.0.x0 <= PAGE_SIZE
                && 0 <= r.0.y0 && r.0.y0 <= PAGE_SIZE
                && 0 < r.0.uw && r.0.uw <= PAGE_SIZE
                && 0 < r.0.uh && r.0.uh <= PAGE_SIZE
                && r.0.uw % BLOCK == 0 && r.0.uh % BLOCK == 0
                && r.0.x0 % BLOCK == 0 && r.0.y0 % BLOCK == 0
                && r.0.union_bytes == r.0.uw * r.0.uh * TEXEL_BYTES
                && r.0.union_bytes > 0
            ))
        ),
))]
pub fn parse_cxlp(raw: &[u8], validate_union: bool) -> (BakeHeader, Vec<BakeEntry>) {
    let mut h = BakeHeader {
        err: ERR_TRUNCATION,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        page: 0,
        x0: 0,
        y0: 0,
        uw: 0,
        uh: 0,
        entry_count: 0,
        payload_off: 0,
        union_bytes: 0,
    };
    if raw.len() < HEADER_BYTES {
        return (h, Vec::new());
    }
    let magic = read_u32_le(raw, 0);
    let version = read_u32_le(raw, 4) as i32;
    if magic != CXLP_MAGIC || version != CXLP_VERSION {
        h.err = ERR_VERSION;
        return (h, Vec::new());
    }
    let page = read_u32_le(raw, 8) as i32;
    let x0 = read_u32_le(raw, 12) as i32;
    let y0 = read_u32_le(raw, 16) as i32;
    let uw = read_u32_le(raw, 20) as i32;
    let uh = read_u32_le(raw, 24) as i32;
    let n = read_u32_le(raw, 28) as i32;

    if n <= 0 || n > MAX_ENTRIES {
        return (h, Vec::new());
    }
    if validate_union {
        if uw <= 0
            || uh <= 0
            || uw > PAGE_SIZE
            || uh > PAGE_SIZE
            || uw % BLOCK != 0
            || uh % BLOCK != 0
            || x0 < 0
            || y0 < 0
            || x0 > PAGE_SIZE
            || y0 > PAGE_SIZE
            || x0 % BLOCK != 0
            || y0 % BLOCK != 0
            || page < 0
            || page >= MAX_PAGES
        {
            return (h, Vec::new());
        }
    }

    let n_u = n as usize;
    let rem = raw.len() - HEADER_BYTES;
    if n_u > rem / ENTRY_BYTES {
        return (h, Vec::new());
    }
    let table_bytes = n_u * ENTRY_BYTES;
    let mut entries: Vec<BakeEntry> = Vec::new();
    let mut i: usize = 0;
    while i < n_u {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n_u,
                HEADER_BYTES + n_u * ENTRY_BYTES <= raw.len(),
                entries.len() == i,
            ]);
            verus_builtin::decreases(n_u - i);
        });
        let at = HEADER_BYTES + i * ENTRY_BYTES;
        entries.push(BakeEntry {
            key: read_u64_le(raw, at),
            x: read_u32_le(raw, at + 8) as i32,
            y: read_u32_le(raw, at + 12) as i32,
            w: read_u32_le(raw, at + 16) as i32,
            h: read_u32_le(raw, at + 20) as i32,
        });
        i = i + 1;
    }

    let union_bytes: i32 = if validate_union {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(1 <= (uw as int) * (uh as int) && (uw as int) * (uh as int) <= 4096 * 4096) by (nonlinear_arith)
                requires 1 <= uw <= 4096, 1 <= uh <= 4096;
        }
        (uw * uh) * TEXEL_BYTES
    } else {
        0
    };

    h.err = ERR_OK;
    h.page = page;
    h.x0 = x0;
    h.y0 = y0;
    h.uw = uw;
    h.uh = uh;
    h.entry_count = n;
    h.payload_off = (HEADER_BYTES + table_bytes) as i32;
    h.union_bytes = union_bytes;
    (h, entries)
}

/// Serialize `CXLP` v15 header + rect table into `out`; returns bytes written or `None` if `out` is too small.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (
            r.unwrap() == HEADER_BYTES + entries.len() * ENTRY_BYTES
            && r.unwrap() <= old(out).len()
        ),
))]
pub fn encode_cxlp_header_table(
    page: i32,
    x0: i32,
    y0: i32,
    uw: i32,
    uh: i32,
    entries: &[BakeEntry],
    out: &mut [u8],
) -> Option<usize> {
    if entries.len() > MAX_ENTRIES as usize {
        return None;
    }
    let need = HEADER_BYTES + entries.len() * ENTRY_BYTES;
    if out.len() < need {
        return None;
    }
    write_u32_le(out, 0, CXLP_MAGIC);
    write_u32_le(out, 4, CXLP_VERSION as u32);
    write_u32_le(out, 8, page as u32);
    write_u32_le(out, 12, x0 as u32);
    write_u32_le(out, 16, y0 as u32);
    write_u32_le(out, 20, uw as u32);
    write_u32_le(out, 24, uh as u32);
    write_u32_le(out, 28, entries.len() as u32);

    let n = entries.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == entries.len(),
                out.len() == old(out).len(),
                HEADER_BYTES + n * ENTRY_BYTES <= out.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        let at = HEADER_BYTES + i * ENTRY_BYTES;
        let e = entries[i];
        write_u32_le(out, at, (e.key & 0xFFFF_FFFF) as u32);
        write_u32_le(out, at + 4, ((e.key >> 32) & 0xFFFF_FFFF) as u32);
        write_u32_le(out, at + 8, e.x as u32);
        write_u32_le(out, at + 12, e.y as u32);
        write_u32_le(out, at + 16, e.w as u32);
        write_u32_le(out, at + 20, e.h as u32);
        i = i + 1;
    }
    Some(need)
}

/// Byte offset of block-aligned `(x, y)` in a union readback (`LightmapBake.UnionOffset`):
/// plane 0 = A and 1 = B (16-byte 4x4 blocks, row-major); plane 2 = C (4-byte half-res texels after A+B).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= plane && plane <= 2,
        0 <= uw && uw <= PAGE_SIZE,
        0 <= uh && uh <= PAGE_SIZE,
        0 <= x && x <= uw,
        0 <= y && y <= uh,
    ensures
        r >= 0,
        plane == 0 ==> r as int == (y as int) * (uw as int) + 4 * (x as int),
        plane == 1 ==> r as int == (uw as int) * (uh as int) + (y as int) * (uw as int) + 4 * (x as int),
        plane == 2 ==> r as int == 2 * ((uw as int) * (uh as int)) + (((y as int) / 2) * ((uw as int) / 2) + (x as int) / 2) * 4,
))]
pub fn union_offset(plane: i32, x: i32, y: i32, uw: i32, uh: i32) -> i64 {
    let uw64 = uw as i64;
    let uh64 = uh as i64;
    let x64 = x as i64;
    let y64 = y as i64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= uw64 * uh64 && uw64 * uh64 <= 4096 * 4096) by (nonlinear_arith)
            requires 0 <= uw64 <= 4096, 0 <= uh64 <= 4096;
        assert(0 <= y64 * uw64 && y64 * uw64 <= 4096 * 4096) by (nonlinear_arith)
            requires 0 <= y64 <= 4096, 0 <= uw64 <= 4096;
        assert(0 <= (y64 / 2) * (uw64 / 2) && (y64 / 2) * (uw64 / 2) <= 2048 * 2048) by (nonlinear_arith)
            requires 0 <= y64 <= 4096, 0 <= uw64 <= 4096;
    }
    if plane == 0 {
        y64 * uw64 + 4 * x64
    } else if plane == 1 {
        uw64 * uh64 + y64 * uw64 + 4 * x64
    } else {
        2 * (uw64 * uh64) + ((y64 / 2) * (uw64 / 2) + x64 / 2) * 4
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn cxlp_roundtrip_and_refusals() {
        let entries = [
            BakeEntry { key: 0x1234, x: 8, y: 4, w: 16, h: 8 },
            BakeEntry { key: 0x5678, x: 0, y: 12, w: 32, h: 4 },
        ];
        let mut buf = vec![0u8; HEADER_BYTES + entries.len() * ENTRY_BYTES];
        let written = encode_cxlp_header_table(3, 512, 256, 32, 16, &entries, &mut buf).unwrap();
        assert_eq!(written, buf.len());
        let (h, back) = parse_cxlp(&buf, true);
        assert_eq!(h.err, ERR_OK);
        assert_eq!(h.page, 3);
        assert_eq!(h.x0, 512);
        assert_eq!(h.y0, 256);
        assert_eq!(h.uw, 32);
        assert_eq!(h.uh, 16);
        assert_eq!(h.union_bytes, 32 * 16 * 3);
        assert_eq!(back, entries);

        // Version mismatch
        buf[4] ^= 1;
        assert_eq!(parse_cxlp(&buf, true).0.err, ERR_VERSION);
        buf[4] ^= 1;

        // Truncated table
        assert_eq!(parse_cxlp(&buf[..buf.len() - 1], true).0.err, ERR_TRUNCATION);

        // Non-block-aligned union refused
        let mut odd = vec![0u8; buf.len()];
        encode_cxlp_header_table(0, 0, 0, 30, 16, &entries, &mut odd).unwrap();
        assert_eq!(parse_cxlp(&odd, true).0.err, ERR_TRUNCATION);

        // UnionOffset oracle from BakeCache.SelfCheck
        assert_eq!(union_offset(0, 8, 4, 32, 16), 160);
        assert_eq!(union_offset(1, 8, 4, 32, 16), 512 + 160);
        assert_eq!(union_offset(2, 8, 4, 32, 16), 1024 + 144);
        assert_eq!(
            union_offset(2, 4, 8, 4096, 4096),
            2 * 4096 * 4096 + (4 * 2048 + 2) * 4
        );
    }
}
