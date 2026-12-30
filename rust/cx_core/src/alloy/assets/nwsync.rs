#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::mdl_tokens::{icase_at_3, icase_at_4, icase_at_5, mdl_ascii_lower, mdl_cstr_len};
use super::types::*;

// ===========================================================================
// 3. NwSyncReader Validators & Framing (`managed/Alloy/NwSyncReader.cs`)
// ===========================================================================

/// Decode a single ASCII hex digit into `0..=15`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() <==> spec_is_hex(c),
        r.is_some() ==> r.unwrap() < 16,
))]
pub const fn nwsync_hex_nibble(c: u8) -> Option<u8> {
    if c >= b'0' && c <= b'9' {
        Some(c - b'0')
    } else if c >= b'a' && c <= b'f' {
        Some(c - b'a' + 10)
    } else if c >= b'A' && c <= b'F' {
        Some(c - b'A' + 10)
    } else {
        None
    }
}

/// Validate a 40-character ASCII hex SHA-1 digest (fixes unchecked `NwSyncReader.ReadHex`/`Open`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (s.len() == NWSYNC_HEX_LEN && forall|k: int| 0 <= k < NWSYNC_HEX_LEN as int ==> spec_is_hex(s@[k])),
))]
pub fn nwsync_is_valid_sha1_hex(s: &[u8]) -> bool {
    if s.len() != NWSYNC_HEX_LEN {
        return false;
    }
    let mut i: usize = 0;
    while i < NWSYNC_HEX_LEN {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= NWSYNC_HEX_LEN,
                s.len() == NWSYNC_HEX_LEN,
                forall|k: int| 0 <= k < i as int ==> spec_is_hex(s@[k]),
            ]);
            verus_builtin::decreases(NWSYNC_HEX_LEN - i);
        });
        if nwsync_hex_nibble(s[i]).is_none() {
            return false;
        }
        i += 1;
    }
    true
}

/// Pack the first 16 ASCII hex digits of a SHA-1 into a 64-bit shard-index key (`NwSyncReader.ShaKey`),
/// rejecting non-hex bytes rather than silently miscomputing.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        s.len() < 16 ==> r.is_none(),
        r.is_some() ==> (s.len() >= 16 && forall|k: int| 0 <= k < 16 ==> spec_is_hex(s@[k])),
))]
pub fn nwsync_sha1_prefix_u64(s: &[u8]) -> Option<u64> {
    if s.len() < 16 {
        return None;
    }
    let mut k: u64 = 0;
    let mut i: usize = 0;
    while i < 16 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= 16,
                s.len() >= 16,
                forall|j: int| 0 <= j < i as int ==> spec_is_hex(s@[j]),
            ]);
            verus_builtin::decreases(16 - i);
        });
        let nib = match nwsync_hex_nibble(s[i]) {
            Some(d) => d as u64,
            None => return None,
        };
        k = (k << 4) | nib;
        i += 1;
    }
    Some(k)
}

/// Parse all 40 ASCII hex digits of a SHA-1 into a 160-bit `NwSyncPackKey` (`NwSyncReader.TryParsePackKey`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (r.ok != 0) <==> (s.len() >= NWSYNC_HEX_LEN && forall|k: int| 0 <= k < NWSYNC_HEX_LEN as int ==> spec_is_hex(s@[k])),
))]
pub fn nwsync_parse_pack_key(s: &[u8]) -> NwSyncPackKey {
    if s.len() < NWSYNC_HEX_LEN {
        return NwSyncPackKey {
            a: 0,
            b: 0,
            c: 0,
            ok: 0,
            _pad: [0; 3],
        };
    }
    let mut a: u64 = 0;
    let mut b: u64 = 0;
    let mut c: u32 = 0;
    let mut i: usize = 0;
    while i < NWSYNC_HEX_LEN {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= NWSYNC_HEX_LEN,
                s.len() >= NWSYNC_HEX_LEN,
                forall|j: int| 0 <= j < i as int ==> spec_is_hex(s@[j]),
            ]);
            verus_builtin::decreases(NWSYNC_HEX_LEN - i);
        });
        let nib = match nwsync_hex_nibble(s[i]) {
            Some(d) => d,
            None => {
                return NwSyncPackKey {
                    a: 0,
                    b: 0,
                    c: 0,
                    ok: 0,
                    _pad: [0; 3],
                };
            }
        };
        if i < 16 {
            a = (a << 4) | (nib as u64);
        } else if i < 32 {
            b = (b << 4) | (nib as u64);
        } else {
            c = (c << 4) | (nib as u32);
        }
        i += 1;
    }
    NwSyncPackKey {
        a,
        b,
        c,
        ok: 1,
        _pad: [0; 3],
    }
}

/// Normalize a resref for NWSync binary-collated lookup: length in `1..=16`, stop at first NUL,
/// ASCII-lowercase into `dst`. Returns normalized length (`0` = invalid/empty).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(rn =>
    requires
        dst.len() >= NWSYNC_RESREF_MAX,
    ensures
        rn <= NWSYNC_RESREF_MAX,
        final(dst).len() == old(dst).len(),
        (src.len() == 0 || src.len() > NWSYNC_RESREF_MAX) ==> rn == 0,
        rn > 0 ==> (rn <= src.len()
            && forall|k: int| 0 <= k < rn as int ==> final(dst)@[k] == spec_ascii_lower(src@[k]) && src@[k] != 0u8),
))]
pub fn nwsync_normalize_resref(src: &[u8], dst: &mut [u8]) -> usize {
    if src.is_empty() || src.len() > NWSYNC_RESREF_MAX {
        return 0;
    }
    let n = src.len();
    let mut i: usize = 0;
    while i < n && src[i] != 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == src.len(),
                n <= NWSYNC_RESREF_MAX,
                dst.len() >= NWSYNC_RESREF_MAX,
                dst.len() == old(dst).len(),
                forall|k: int| 0 <= k < i as int ==> dst@[k] == spec_ascii_lower(src@[k]) && src@[k] != 0u8,
            ]);
            verus_builtin::decreases(n - i);
        });
        dst[i] = mdl_ascii_lower(src[i]);
        i += 1;
    }
    i
}

/// Classify a SQLite path as `NWSYNC_DB_META` (`nwsyncmeta.sqlite3`), `NWSYNC_DB_SHARD`
/// (`nwsyncdata_<digits>.sqlite3`), or `NWSYNC_DB_NONE` (`NwSyncReader.ClassifySqlitePath`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(kind =>
    ensures
        kind == NWSYNC_DB_NONE || kind == NWSYNC_DB_META || kind == NWSYNC_DB_SHARD,
))]
pub fn nwsync_classify_sqlite_path(path: &[u8]) -> u8 {
    let limit = mdl_cstr_len(path);
    let mut start: usize = 0;
    let mut idx = limit;
    while idx > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= limit && limit <= path.len(),
                start <= limit,
            ]);
            verus_builtin::decreases(idx);
        });
        idx -= 1;
        let c = path[idx];
        if c == b'/' || c == b'\\' {
            start = idx + 1;
            break;
        }
    }
    let name_len = limit - start;
    // ".sqlite3" suffix (8 bytes) is common to both meta and shard names.
    if name_len < 18 {
        return NWSYNC_DB_NONE;
    }
    let suf = limit - 8;
    let has_sqlite3 = icase_at_4(path, suf, limit, b'.', b's', b'q', b'l')
        && icase_at_4(path, suf + 4, limit, b'i', b't', b'e', b'3');
    if !has_sqlite3 {
        return NWSYNC_DB_NONE;
    }
    // Check "nwsync" prefix (6 bytes)
    let has_nwsync = icase_at_3(path, start, limit, b'n', b'w', b's')
        && icase_at_3(path, start + 3, limit, b'y', b'n', b'c');
    if !has_nwsync {
        return NWSYNC_DB_NONE;
    }
    // "nwsyncmeta.sqlite3" (6 + 4 + 8 = 18)
    if name_len == 18 && icase_at_4(path, start + 6, limit, b'm', b'e', b't', b'a') {
        return NWSYNC_DB_META;
    }
    // "nwsyncdata_<digits>.sqlite3" (6 + 5 + 1+ + 8 > 19)
    if name_len > 19 && icase_at_5(path, start + 6, limit, b'd', b'a', b't', b'a', b'_') {
        let mut p = start + 11;
        while p < suf {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    start + 11 <= p && p <= suf && suf <= limit && limit <= path.len(),
                ]);
                verus_builtin::decreases(suf - p);
            });
            if path[p] < b'0' || path[p] > b'9' {
                return NWSYNC_DB_NONE;
            }
            p += 1;
        }
        return NWSYNC_DB_SHARD;
    }
    NWSYNC_DB_NONE
}

/// Reject path traversal, NULs, absolute paths, and Windows drive prefixes in untrusted relative paths.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(safe =>
    ensures
        path.len() == 0 ==> !safe,
        safe ==> (forall|k: int| 0 <= k < path.len() as int ==> path@[k] != 0u8),
        safe ==> (path@[0] != b'/' && path@[0] != b'\\'),
        safe ==> (path.len() < 2 || path@[1] != b':'),
        safe ==> spec_no_dotdot_segment(path@),
))]
pub fn nwsync_is_safe_rel_path(path: &[u8]) -> bool {
    let n = path.len();
    if n == 0 {
        return false;
    }
    if path[0] == b'/' || path[0] == b'\\' {
        return false;
    }
    if n >= 2 && path[1] == b':' {
        return false;
    }
    let mut i: usize = 0;
    let mut seg_start: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                seg_start <= i,
                n == path.len(),
                seg_start == 0 || spec_is_path_sep(path@[seg_start as int - 1]),
                forall|k: int| 0 <= k < i as int ==> path@[k] != 0u8,
                forall|k: int| seg_start as int <= k < i as int ==> !spec_is_path_sep(path@[k]),
                forall|s: int|
                    0 <= s && s + 2 < i as int
                    && (s == 0 || spec_is_path_sep(path@[s - 1]))
                    && spec_is_path_sep(path@[s + 2])
                    ==> !(#[trigger] path@[s] == b'.' && path@[s + 1] == b'.'),
            ]);
            verus_builtin::decreases(n - i);
        });
        let c = path[i];
        if c == 0 {
            return false;
        }
        if c == b'/' || c == b'\\' {
            let seg_len = i - seg_start;
            if seg_len == 2 && path[seg_start] == b'.' && path[seg_start + 1] == b'.' {
                return false;
            }
            seg_start = i + 1;
        }
        i += 1;
    }
    let tail_len = n - seg_start;
    if tail_len == 2 && path[seg_start] == b'.' && path[seg_start + 1] == b'.' {
        return false;
    }
    true
}

/// Whether a foreground NWSync read of `restype` should probe `CachePack` (`NwSyncReader.IsPackableResType`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        background ==> !ok,
))]
pub const fn nwsync_is_packable_restype(restype: u16, background: bool) -> bool {
    if background {
        return false;
    }
    restype == RESTYPE_MDL
        || restype == RESTYPE_MTR
        || restype == RESTYPE_WOK
        || restype == RESTYPE_DWK
        || restype == RESTYPE_PWK
        || restype == RESTYPE_SHD
        || restype == RESTYPE_TXI
        || restype == RESTYPE_2DA
        || restype == RESTYPE_SSF
        || restype == RESTYPE_LOD
        || restype == RESTYPE_WAV
        || restype == RESTYPE_TGA
        || restype == RESTYPE_PLT
}

/// Whether a fetched NWSync blob should be queued into `CachePack` (`NwSyncReader.ShouldEnqueuePack`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        background ==> !ok,
        blob_len <= 0 ==> !ok,
        blob_len > max_record_bytes ==> !ok,
))]
pub const fn nwsync_should_enqueue_pack(
    restype: u16,
    blob_len: i32,
    max_record_bytes: i32,
    background: bool,
) -> bool {
    if blob_len <= 0 || blob_len > max_record_bytes || !nwsync_is_packable_restype(restype, background) {
        return false;
    }
    if (restype == RESTYPE_WAV || restype == RESTYPE_TGA || restype == RESTYPE_PLT)
        && blob_len > NWSYNC_MAX_SMALL_MEDIA_PACK
    {
        return false;
    }
    true
}

/// Unaligned-safe validation of an NSYC + zstd framed blob (`NwSyncReader.Unframe`).
/// Fixes unaligned struct pointer cast AND rejects 0-byte frames before allocating `plain_size` bytes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(info =>
    ensures
        blob.len() < NSYC_TOTAL_HEADER ==> info.err == NSYC_ERR_SHORT,
        info.err == NSYC_ERR_OK ==> (
            info.magic == NSYC_MAGIC
            && info.version == NSYC_VERSION
            && info.provider == NSYC_PROVIDER_ZSTD
            && info.plain_size >= 1
            && info.plain_size <= NWSYNC_MAX_PLAIN
            && info.zstd_tag == 1
            && info.zstd_dict == 0
            && info.frame_offset == NSYC_TOTAL_HEADER
            && info.frame_len > 0
            && info.frame_offset + info.frame_len == blob.len()
        ),
))]
pub fn nwsync_validate_nsyc_header(blob: &[u8]) -> NsycFrameInfo {
    if blob.len() < NSYC_TOTAL_HEADER {
        return NsycFrameInfo {
            err: NSYC_ERR_SHORT,
            _pad: [0; 3],
            magic: 0,
            version: 0,
            provider: 0,
            plain_size: 0,
            zstd_tag: 0,
            zstd_dict: 0,
            frame_offset: 0,
            frame_len: 0,
        };
    }
    let magic = read_u32_le(blob, 0);
    let version = read_u32_le(blob, 4);
    let provider = read_u32_le(blob, 8);
    let plain_size = read_u32_le(blob, 12);
    let zstd_tag = read_u32_le(blob, 16);
    let zstd_dict = read_u32_le(blob, 20);
    let mut info = NsycFrameInfo {
        err: NSYC_ERR_OK,
        _pad: [0; 3],
        magic,
        version,
        provider,
        plain_size,
        zstd_tag,
        zstd_dict,
        frame_offset: NSYC_TOTAL_HEADER,
        frame_len: blob.len() - NSYC_TOTAL_HEADER,
    };
    if magic != NSYC_MAGIC || version != NSYC_VERSION {
        info.err = NSYC_ERR_HEADER;
        return info;
    }
    if provider != NSYC_PROVIDER_ZSTD {
        info.err = NSYC_ERR_PROVIDER;
        return info;
    }
    if plain_size == 0 || plain_size > NWSYNC_MAX_PLAIN {
        info.err = NSYC_ERR_PLAIN_SIZE;
        return info;
    }
    if zstd_tag != 1 || zstd_dict != 0 {
        info.err = NSYC_ERR_ZSTD_SUB;
        return info;
    }
    if info.frame_len == 0 {
        info.err = NSYC_ERR_EMPTY_FRAME;
        return info;
    }
    info
}

/// Effective concurrent background I/O permit cap (`NwSyncReader.IoPriorityState.EffectiveBgCap`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    ensures
        cap >= 1,
        override_cap > 0 ==> cap == override_cap,
        (override_cap <= 0 && loading) ==> cap == NWSYNC_LOAD_BG_CAP,
        (override_cap <= 0 && !loading) ==> cap == NWSYNC_PLAY_BG_CAP,
))]
pub const fn nwsync_effective_bg_cap(override_cap: i32, loading: bool) -> i32 {
    if override_cap > 0 {
        override_cap
    } else if loading {
        NWSYNC_LOAD_BG_CAP
    } else {
        NWSYNC_PLAY_BG_CAP
    }
}

/// SQLite busy/locked result classifier (`SQLITE_BUSY = 5` or `SQLITE_LOCKED = 6`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (rc == 5 || rc == 6),
))]
pub const fn nwsync_is_sqlite_busy(rc: i32) -> bool {
    rc == 5 || rc == 6
}

// ===========================================================================
// SQLite record location: where a shard keeps one row's blob, so the reader can fetch it in one request
// ===========================================================================

/// The database header's length, and the part of page 1 that comes before its own B-tree header.
pub const SQLITE_HEADER_BYTES: usize = 100;
const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";
const SQLITE_TABLE_INTERIOR: u8 = 5;
const SQLITE_TABLE_LEAF: u8 = 13;

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn be16_at(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at.checked_add(2)?)?;
    Some(u32::from(u16::from_be_bytes([s[0], s[1]])))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn be32_at(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

/// SQLite's variable-length integer at `at`: the value and the offset past it.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn sqlite_varint(b: &[u8], at: usize) -> Option<(u64, usize)> {
    let mut v: u64 = 0;
    for i in 0..9usize {
        let pos = at.checked_add(i)?;
        let x = *b.get(pos)?;
        if i == 8 {
            return Some(((v << 8) | u64::from(x), pos + 1));
        }
        v = (v << 7) | u64::from(x & 0x7f);
        if x & 0x80 == 0 {
            return Some((v, pos + 1));
        }
    }
    None
}

/// The page size and the usable bytes per page from a database's first 100 bytes, or `None` when they are not a
/// SQLite 3 header.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sqlite_page_layout(header: &[u8]) -> Option<(u32, u32)> {
    if header.len() < SQLITE_HEADER_BYTES || !header.starts_with(SQLITE_MAGIC) {
        return None;
    }
    let page = match be16_at(header, 16)? {
        1 => 65536,
        n => n,
    };
    let usable = page.checked_sub(u32::from(header[20]))?;
    (page.is_power_of_two() && page >= 512 && usable >= 480).then_some((page, usable))
}

/// One step of a rowid lookup through a table B-tree. `page` holds page `page_no`.
/// Every offset is bounds-checked: a page caught mid-write ends the lookup instead of being trusted.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sqlite_rowid_step(page: &[u8], page_no: u32, usable: u32, rowid: i64) -> SqlitePageStep {
    sqlite_rowid_step_inner(page, page_no, usable, rowid).unwrap_or_default()
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn sqlite_rowid_step_inner(
    page: &[u8],
    page_no: u32,
    usable: u32,
    rowid: i64,
) -> Option<SqlitePageStep> {
    let h = if page_no == 1 { SQLITE_HEADER_BYTES } else { 0 };
    let kind = *page.get(h)?;
    let cells = be16_at(page, h + 3)? as usize;
    let (pointers, key_skip) = match kind {
        SQLITE_TABLE_INTERIOR => (h + 12, 4),
        SQLITE_TABLE_LEAF => (h + 8, 0),
        _ => return None,
    };
    let cell = |i: usize| be16_at(page, pointers + 2 * i).map(|o| o as usize);
    let key = |i: usize| -> Option<i64> {
        let mut at = cell(i)? + key_skip;
        if kind == SQLITE_TABLE_LEAF {
            at = sqlite_varint(page, at)?.1;
        }
        Some(sqlite_varint(page, at)?.0 as i64)
    };
    let (mut lo, mut hi) = (0usize, cells);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if key(mid)? < rowid {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if kind == SQLITE_TABLE_INTERIOR {
        let child = if lo < cells {
            be32_at(page, cell(lo)?)?
        } else {
            be32_at(page, h + 8)?
        };
        return (child != 0).then_some(SqlitePageStep {
            kind: SQLITE_STEP_CHILD,
            page: child,
            pages: 0,
        });
    }
    if lo == cells || key(lo)? != rowid {
        return None;
    }
    let (payload, at) = sqlite_varint(page, cell(lo)?)?;
    let (_, body) = sqlite_varint(page, at)?;
    let (payload, usable) = (u32::try_from(payload).ok()?, usable.max(480));
    let max_local = usable - 35;
    if payload <= max_local {
        return Some(SqlitePageStep { kind: SQLITE_STEP_FOUND, page: 0, pages: 0 });
    }
    // The file format's own split: the leaf keeps between min_local and max_local bytes, and the overflow
    // pages after the first come out full.
    let min_local = (usable - 12) * 32 / 255 - 23;
    let spill = min_local + (payload - min_local) % (usable - 4);
    let local = if spill <= max_local { spill } else { min_local };
    let first = be32_at(page, body.checked_add(local as usize)?)?;
    (first != 0).then_some(SqlitePageStep {
        kind: SQLITE_STEP_FOUND,
        page: first,
        pages: (payload - local).div_ceil(usable - 4),
    })
}

/// How many pages at the start of `buf` continue one overflow chain in file order, beginning at `first`, and the
/// page the chain goes to after them (0 at its end).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sqlite_overflow_run(buf: &[u8], page_size: u32, first: u32) -> (u32, u32) {
    if page_size < 4 {
        return (0, 0);
    }
    let (mut count, mut at) = (0u32, first);
    for page in buf.chunks_exact(page_size as usize) {
        let next = u32::from_be_bytes([page[0], page[1], page[2], page[3]]);
        count += 1;
        if next == 0 || at.checked_add(1) != Some(next) {
            return (count, next);
        }
        at = next;
    }
    (count, if count == 0 { 0 } else { at })
}
