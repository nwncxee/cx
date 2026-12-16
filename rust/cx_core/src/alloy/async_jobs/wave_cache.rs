//! Verus-verified `WaveAsync` domain logic (`managed/Alloy/WaveAsync.cs`):
//! - `ResRefKey` canonicalization (ASCII lowercase folding, `<= 16` bytes, NUL-stop)
//! - `BMU V1.0` wrapper header detection
//! - 46-byte PCM RIFF/WAVE header validation, construction & overflow-free decode sizing
//! - Bounded 128 MiB PCM LRU cache capacity, monotonic eviction & zero-underflow accounting
//! - Decode prepare-state transition machine & batched float->s16 PCM frame conversion

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

// ===========================================================================
// 1. ResRefKey Canonicalization & Round-Trip
// ===========================================================================

/// ASCII uppercase-to-lowercase fold (`'A'..='Z'` -> `'a'..='z'`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(c),
        !spec_is_ascii_upper(r),
        c != 0u8 ==> r != 0u8,
))]
pub const fn wave_ascii_lower(c: u8) -> u8 {
    if c >= b'A' && c <= b'Z' {
        c + 32
    } else {
        c
    }
}

/// Canonicalize a raw `CResRef` byte slice into a 16-byte lowercase NUL-padded buffer:
/// stops at the first `0u8` or at 16 bytes, folds ASCII `'A'..='Z'` to `'a'..='z'`,
/// and zeroes any trailing bytes up to `WAVE_RESREF_MAX`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(rn =>
    requires
        dst.len() >= WAVE_RESREF_MAX,
    ensures
        rn <= WAVE_RESREF_MAX,
        rn <= raw.len(),
        final(dst).len() == old(dst).len(),
        forall|k: int| 0 <= k < rn as int ==> (
            raw@[k] != 0u8
            && final(dst)@[k] == spec_ascii_lower(raw@[k])
            && final(dst)@[k] != 0u8
            && !spec_is_ascii_upper(final(dst)@[k])
        ),
        forall|k: int| rn as int <= k < WAVE_RESREF_MAX as int ==> final(dst)@[k] == 0u8,
        (rn < raw.len() && rn < WAVE_RESREF_MAX) ==> raw@[rn as int] == 0u8,
))]
pub fn wave_canonicalize_resref_bytes(raw: &[u8], dst: &mut [u8]) -> usize {
    let limit = if raw.len() < WAVE_RESREF_MAX {
        raw.len()
    } else {
        WAVE_RESREF_MAX
    };
    let mut i: usize = 0;
    while i < limit && raw[i] != 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= limit,
                limit <= raw.len(),
                limit <= WAVE_RESREF_MAX,
                dst.len() >= WAVE_RESREF_MAX,
                dst.len() == old(dst).len(),
                forall|k: int| 0 <= k < i as int ==> (
                    raw@[k] != 0u8
                    && dst@[k] == spec_ascii_lower(raw@[k])
                    && dst@[k] != 0u8
                    && !spec_is_ascii_upper(dst@[k])
                ),
            ]);
            verus_builtin::decreases(limit - i);
        });
        dst[i] = wave_ascii_lower(raw[i]);
        i += 1;
    }
    let rn = i;
    let mut z = rn;
    while z < WAVE_RESREF_MAX {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                rn <= z,
                z <= WAVE_RESREF_MAX,
                rn <= limit,
                limit <= raw.len(),
                limit <= WAVE_RESREF_MAX,
                dst.len() >= WAVE_RESREF_MAX,
                dst.len() == old(dst).len(),
                forall|k: int| 0 <= k < rn as int ==> (
                    raw@[k] != 0u8
                    && dst@[k] == spec_ascii_lower(raw@[k])
                    && dst@[k] != 0u8
                    && !spec_is_ascii_upper(dst@[k])
                ),
                forall|k: int| rn as int <= k < z as int ==> dst@[k] == 0u8,
            ]);
            verus_builtin::decreases(WAVE_RESREF_MAX - z);
        });
        dst[z] = 0;
        z += 1;
    }
    rn
}

/// Pack a raw `CResRef` byte slice into a zero-allocation `WaveResRefKey` `(lo, hi, len)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(key =>
    ensures
        key.len as usize <= WAVE_RESREF_MAX,
        key.len as usize <= raw.len(),
        (raw.len() == 0 || raw@[0] == 0u8) ==> (key.lo == 0 && key.hi == 0 && key.len == 0),
))]
pub fn wave_pack_resref_key(raw: &[u8]) -> WaveResRefKey {
    if raw.is_empty() || raw[0] == 0 {
        return WaveResRefKey {
            lo: 0,
            hi: 0,
            len: 0,
            _pad: [0; 7],
        };
    }
    let limit = if raw.len() < WAVE_RESREF_MAX {
        raw.len()
    } else {
        WAVE_RESREF_MAX
    };
    let mut lo: u64 = 0;
    let mut hi: u64 = 0;
    let mut i: usize = 0;
    while i < limit && raw[i] != 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= limit,
                limit <= raw.len(),
                limit <= WAVE_RESREF_MAX,
            ]);
            verus_builtin::decreases(limit - i);
        });
        let c = wave_ascii_lower(raw[i]) as u64;
        if i < 8 {
            lo = lo | (c << ((i * 8) as u64));
        } else {
            hi = hi | (c << (((i - 8) * 8) as u64));
        }
        i += 1;
    }
    WaveResRefKey {
        lo,
        hi,
        len: i as u8,
        _pad: [0; 7],
    }
}

/// True iff `(lo, hi)` represents the empty `ResRefKey`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (lo == 0 && hi == 0),
))]
pub const fn wave_resref_is_empty(lo: u64, hi: u64) -> bool {
    lo == 0 && hi == 0
}

/// Extract the `i`-th byte (`0 <= i < 16`) from a packed `(lo, hi)` `ResRefKey`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        i < WAVE_RESREF_MAX,
))]
const fn resref_byte_at(lo: u64, hi: u64, i: usize) -> u8 {
    if i < 8 {
        ((lo >> ((i * 8) as u64)) & 0xff) as u8
    } else {
        ((hi >> (((i - 8) * 8) as u64)) & 0xff) as u8
    }
}

/// Unpack a `ResRefKey` `(lo, hi)` back into ASCII bytes in `dst`, stopping at the first NUL.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    ensures
        n <= WAVE_RESREF_MAX,
        n <= old(dst).len(),
        final(dst).len() == old(dst).len(),
        forall|k: int| 0 <= k < n as int ==> final(dst)@[k] != 0u8,
))]
pub fn wave_resref_write_ascii(lo: u64, hi: u64, dst: &mut [u8]) -> usize {
    let limit = if dst.len() < WAVE_RESREF_MAX {
        dst.len()
    } else {
        WAVE_RESREF_MAX
    };
    let mut i: usize = 0;
    while i < limit {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= limit,
                limit <= WAVE_RESREF_MAX,
                limit <= dst.len(),
                dst.len() == old(dst).len(),
                forall|k: int| 0 <= k < i as int ==> dst@[k] != 0u8,
            ]);
            verus_builtin::decreases(limit - i);
        });
        let b = resref_byte_at(lo, hi, i);
        if b == 0 {
            break;
        }
        dst[i] = b;
        i += 1;
    }
    i
}

// ===========================================================================
// 2. BMU V1.0 Header Detection & 46-Byte RIFF/WAVE Header Construction
// ===========================================================================

/// True iff `raw` begins with the exact 8-byte `BMU V1.0` MP3 wrapper signature.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (
            raw.len() >= 8
            && raw@[0] == b'B'
            && raw@[1] == b'M'
            && raw@[2] == b'U'
            && raw@[3] == b' '
            && raw@[4] == b'V'
            && raw@[5] == b'1'
            && raw@[6] == b'.'
            && raw@[7] == b'0'
        ),
))]
pub fn wave_is_bmu_header(raw: &[u8]) -> bool {
    raw.len() >= 8
        && raw[0] == b'B'
        && raw[1] == b'M'
        && raw[2] == b'U'
        && raw[3] == b' '
        && raw[4] == b'V'
        && raw[5] == b'1'
        && raw[6] == b'.'
        && raw[7] == b'0'
}

/// Validate 46-byte PCM RIFF/WAVE header parameters without `u32`/`u16`/`u64` overflow.
///
/// Formally verifies:
/// - `WAVE_MAX_SINGLE_BYTES <= WAVE_MAX_CACHE_BYTES`
/// - `pcm_bytes + 38` (`riff_size`) and `pcm_bytes + 46` (`total_bytes`) never overflow
/// - `total_bytes <= WAVE_MAX_SINGLE_BYTES`
/// - `sample_rate * channels * 2` (`byte_rate`) never overflows `u32`
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        WAVE_MAX_SINGLE_BYTES <= WAVE_MAX_CACHE_BYTES,
        out.valid != 0 ==> (
            pcm_bytes > 0
            && pcm_bytes <= WAVE_MAX_PCM_BYTES
            && (channels == 1 || channels == 2)
            && sample_rate > 0
            && sample_rate <= WAVE_MAX_SAMPLE_RATE
            && (out.riff_size as int) == (pcm_bytes as int) + (WAVE_RIFF_OVERHEAD as int)
            && (out.total_bytes as int) == (pcm_bytes as int) + (WAVE_HEADER_BYTES as int)
            && out.total_bytes >= WAVE_HEADER_BYTES as u64
            && out.total_bytes <= WAVE_MAX_SINGLE_BYTES
            && (out.block_align as int) == (channels as int) * 2
            && (out.byte_rate as int) == (sample_rate as int) * (channels as int) * 2
        ),
))]
pub const fn wave_validate_riff_params(
    pcm_bytes: u32,
    channels: u16,
    sample_rate: u32,
) -> WaveRiffParamsOut {
    if pcm_bytes == 0
        || pcm_bytes > WAVE_MAX_PCM_BYTES
        || (channels != 1 && channels != 2)
        || sample_rate == 0
        || sample_rate > WAVE_MAX_SAMPLE_RATE
    {
        return WaveRiffParamsOut {
            valid: 0,
            _pad0: 0,
            channels: 0,
            pcm_bytes: 0,
            riff_size: 0,
            sample_rate: 0,
            byte_rate: 0,
            block_align: 0,
            _pad1: 0,
            total_bytes: 0,
        };
    }
    let block_align = channels * 2;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((sample_rate as int) * (block_align as int) <= u32::MAX as int
            && (sample_rate as int) * (block_align as int) == (sample_rate as int) * (channels as int) * 2) by (nonlinear_arith)
            requires sample_rate > 0, sample_rate <= WAVE_MAX_SAMPLE_RATE,
                channels == 1 || channels == 2,
                block_align == channels * 2;
    }
    let byte_rate = sample_rate * (block_align as u32);
    let riff_size = pcm_bytes + WAVE_RIFF_OVERHEAD;
    let total_bytes = (pcm_bytes as u64) + (WAVE_HEADER_BYTES as u64);
    WaveRiffParamsOut {
        valid: 1,
        _pad0: 0,
        channels,
        pcm_bytes,
        riff_size,
        sample_rate,
        byte_rate,
        block_align,
        _pad1: 0,
        total_bytes,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        off + 4 <= dst.len(),
    ensures
        final(dst).len() == old(dst).len(),
        forall|k: int| 0 <= k < old(dst).len() && (k < off as int || k >= (off + 4) as int) ==> final(dst)@[k] == old(dst)@[k],
))]
fn put_u32_le(dst: &mut [u8], off: usize, v: u32) {
    dst[off] = (v & 0xff) as u8;
    dst[off + 1] = ((v >> 8) & 0xff) as u8;
    dst[off + 2] = ((v >> 16) & 0xff) as u8;
    dst[off + 3] = ((v >> 24) & 0xff) as u8;
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        off + 2 <= dst.len(),
    ensures
        final(dst).len() == old(dst).len(),
        forall|k: int| 0 <= k < old(dst).len() && (k < off as int || k >= (off + 2) as int) ==> final(dst)@[k] == old(dst)@[k],
))]
fn put_u16_le(dst: &mut [u8], off: usize, v: u16) {
    dst[off] = (v & 0xff) as u8;
    dst[off + 1] = ((v >> 8) & 0xff) as u8;
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        off + 4 <= dst.len(),
    ensures
        final(dst).len() == old(dst).len(),
        final(dst)@[off as int] == b0,
        final(dst)@[(off + 1) as int] == b1,
        final(dst)@[(off + 2) as int] == b2,
        final(dst)@[(off + 3) as int] == b3,
        forall|k: int| 0 <= k < old(dst).len() && (k < off as int || k >= (off + 4) as int) ==> final(dst)@[k] == old(dst)@[k],
))]
fn put_fourcc(dst: &mut [u8], off: usize, b0: u8, b1: u8, b2: u8, b3: u8) {
    dst[off] = b0;
    dst[off + 1] = b1;
    dst[off + 2] = b2;
    dst[off + 3] = b3;
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        off + 4 <= src.len(),
))]
fn get_u32_le(src: &[u8], off: usize) -> u32 {
    (src[off] as u32)
        | ((src[off + 1] as u32) << 8)
        | ((src[off + 2] as u32) << 16)
        | ((src[off + 3] as u32) << 24)
}

/// Write a validated 46-byte PCM RIFF/WAVE header matching `CResWave::GetWaveInfo` and
/// `OpenAL_SDL_LoadWAV_RW` into `dst[0..46]`. Returns `false` if `dst` is too small or any
/// parameter fails overflow/range validation.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        final(dst).len() == old(dst).len(),
        old(dst).len() < WAVE_HEADER_BYTES as usize ==> !ok,
        ok ==> (
            old(dst).len() >= WAVE_HEADER_BYTES as usize
            && pcm_bytes > 0
            && pcm_bytes <= WAVE_MAX_PCM_BYTES
            && (channels == 1 || channels == 2)
            && sample_rate > 0
            && sample_rate <= WAVE_MAX_SAMPLE_RATE
            && final(dst)@[0] == b'R'
            && final(dst)@[1] == b'I'
            && final(dst)@[2] == b'F'
            && final(dst)@[3] == b'F'
            && final(dst)@[8] == b'W'
            && final(dst)@[9] == b'A'
            && final(dst)@[10] == b'V'
            && final(dst)@[11] == b'E'
            && final(dst)@[12] == b'f'
            && final(dst)@[13] == b'm'
            && final(dst)@[14] == b't'
            && final(dst)@[15] == b' '
            && final(dst)@[38] == b'd'
            && final(dst)@[39] == b'a'
            && final(dst)@[40] == b't'
            && final(dst)@[41] == b'a'
        ),
))]
pub fn wave_write_riff_header(
    dst: &mut [u8],
    pcm_bytes: u32,
    channels: u16,
    sample_rate: u32,
) -> bool {
    if dst.len() < WAVE_HEADER_BYTES as usize {
        return false;
    }
    let p = wave_validate_riff_params(pcm_bytes, channels, sample_rate);
    if p.valid == 0 {
        return false;
    }
    put_fourcc(dst, 0, b'R', b'I', b'F', b'F');
    put_u32_le(dst, 4, p.riff_size);
    put_fourcc(dst, 8, b'W', b'A', b'V', b'E');
    put_fourcc(dst, 12, b'f', b'm', b't', b' ');
    put_u32_le(dst, 16, 18);
    put_u16_le(dst, 20, 1);
    put_u16_le(dst, 22, p.channels);
    put_u32_le(dst, 24, p.sample_rate);
    put_u32_le(dst, 28, p.byte_rate);
    put_u16_le(dst, 32, p.block_align);
    put_u16_le(dst, 34, 16);
    put_u16_le(dst, 36, 0);
    put_fourcc(dst, 38, b'd', b'a', b't', b'a');
    put_u32_le(dst, 42, p.pcm_bytes);
    true
}

/// Validate the 12-byte `RIFF` + `riffSize` + `WAVE` prefix read during synchronous
/// `CaptureAfterSyncDemand`. Returns the total byte length (`46..=48 MiB`), or `0` if invalid.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(total =>
    ensures
        hdr.len() < 12 ==> total == 0,
        total != 0 ==> (
            hdr.len() >= 12
            && total >= WAVE_HEADER_BYTES as u64
            && total <= WAVE_MAX_SINGLE_BYTES
            && total <= WAVE_MAX_CACHE_BYTES
        ),
))]
pub fn wave_validate_sync_capture_header(hdr: &[u8]) -> u64 {
    if hdr.len() < 12 {
        return 0;
    }
    let m0 = get_u32_le(hdr, 0);
    let riff_sz = get_u32_le(hdr, 4);
    let m2 = get_u32_le(hdr, 8);
    if m0 != WAVE_RIFF_MAGIC || m2 != WAVE_WAVE_MAGIC {
        return 0;
    }
    let total = (riff_sz as u64) + 8;
    if total < (WAVE_HEADER_BYTES as u64) || total > WAVE_MAX_SINGLE_BYTES {
        return 0;
    }
    total
}

/// Overflow-free initial decode buffer capacity estimate (`clamp(raw_size * 12 + 46, 64 KiB, 48 MiB)`).
/// Fixes C# `rawSize * 12 + WavHeaderBytes` signed 32-bit overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    ensures
        cap >= WAVE_MIN_DECODE_CAP as usize,
        cap <= WAVE_MAX_SINGLE_BYTES as usize,
))]
pub const fn wave_estimate_decode_cap(raw_size: usize) -> usize {
    let max_raw_before_cap: usize = (WAVE_MAX_SINGLE_BYTES as usize) / 12;
    if raw_size >= max_raw_before_cap {
        return WAVE_MAX_SINGLE_BYTES as usize;
    }
    let est = raw_size * 12 + (WAVE_HEADER_BYTES as usize);
    if est < (WAVE_MIN_DECODE_CAP as usize) {
        WAVE_MIN_DECODE_CAP as usize
    } else if est > (WAVE_MAX_SINGLE_BYTES as usize) {
        WAVE_MAX_SINGLE_BYTES as usize
    } else {
        est
    }
}

/// Compute PCM bytes emitted by one MP3 frame (clamped to `WAVE_MAX_SAMPLES_PER_FRAME = 1152`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bytes =>
    ensures
        bytes <= WAVE_MAX_SAMPLES_PER_FRAME * 4,
        mono ==> bytes <= WAVE_MAX_SAMPLES_PER_FRAME * 2,
))]
pub const fn wave_frame_pcm_bytes(sample_count: u32, mono: bool) -> u32 {
    let clamped = if sample_count > WAVE_MAX_SAMPLES_PER_FRAME {
        WAVE_MAX_SAMPLES_PER_FRAME
    } else {
        sample_count
    };
    clamped * if mono { 2 } else { 4 }
}

/// Advance decode write cursor safely; returns `0` if `pos` is invalid or `pos + frame_bytes`
/// would exceed `WAVE_MAX_SINGLE_BYTES`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    ensures
        next == 0 || (
            pos >= WAVE_HEADER_BYTES as u64
            && next >= pos
            && next <= WAVE_MAX_SINGLE_BYTES
            && (next as int) == (pos as int) + (frame_bytes as int)
        ),
))]
pub const fn wave_next_decode_pos(pos: u64, frame_bytes: u32) -> u64 {
    if pos < (WAVE_HEADER_BYTES as u64) || pos > WAVE_MAX_SINGLE_BYTES {
        return 0;
    }
    let fb = frame_bytes as u64;
    if fb > WAVE_MAX_SINGLE_BYTES - pos {
        return 0;
    }
    pos + fb
}

// ===========================================================================
// 3. Bounded 128 MiB LRU Cache Accounting, Eviction & Prepare State Machine
// ===========================================================================

/// Whether a decoded wave buffer of `entry_bytes` is eligible to enter the LRU cache.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        WAVE_MAX_SINGLE_BYTES <= WAVE_MAX_CACHE_BYTES,
        ok <==> (entry_bytes >= WAVE_HEADER_BYTES as u64 && entry_bytes <= WAVE_MAX_SINGLE_BYTES),
))]
pub const fn wave_lru_can_admit(entry_bytes: u64) -> bool {
    entry_bytes >= (WAVE_HEADER_BYTES as u64) && entry_bytes <= WAVE_MAX_SINGLE_BYTES
}

/// Single LRU eviction accounting step: strictly decreases `cached_bytes` without underflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    requires
        victim_bytes > 0,
        victim_bytes <= cached_bytes,
    ensures
        next == cached_bytes - victim_bytes,
        next < cached_bytes,
))]
pub const fn wave_lru_evict_step(cached_bytes: u64, victim_bytes: u64) -> u64 {
    cached_bytes - victim_bytes
}

/// Zero-underflow removal accounting for LRU clear/eviction.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    ensures
        next <= cached_bytes,
        victim_bytes <= cached_bytes ==> next == cached_bytes - victim_bytes,
        victim_bytes > cached_bytes ==> next == 0,
))]
pub const fn wave_lru_remove_safe(cached_bytes: u64, victim_bytes: u64) -> u64 {
    if victim_bytes <= cached_bytes {
        cached_bytes - victim_bytes
    } else {
        0
    }
}

/// Capacity-preserving LRU insertion accounting: succeeds iff `cached_bytes + entry_bytes <= max_cache`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        cached_bytes <= max_cache,
    ensures
        res.is_some() <==> (entry_bytes <= max_cache && cached_bytes <= max_cache - entry_bytes),
        res.is_some() ==> (
            res.unwrap() == cached_bytes + entry_bytes
            && res.unwrap() <= max_cache
        ),
))]
pub const fn wave_lru_insert_safe(
    cached_bytes: u64,
    entry_bytes: u64,
    max_cache: u64,
) -> Option<u64> {
    if entry_bytes > max_cache || cached_bytes > max_cache - entry_bytes {
        None
    } else {
        Some(cached_bytes + entry_bytes)
    }
}

/// Plan oldest-first LRU eviction over `victim_sizes` (tail-to-head byte counts) until
/// `new_cached + need_bytes <= max_cache`.
///
/// Formally verifies:
/// - `evicted <= victim_sizes.len()`
/// - `new_cached <= cached_bytes <= max_cache` (zero underflow, capacity bounded)
/// - Stops strictly at the first prefix that restores budget (no over-eviction)
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        cached_bytes <= max_cache,
        need_bytes <= max_cache,
    ensures
        res.0 <= victim_sizes.len(),
        res.1 <= cached_bytes,
        res.1 <= max_cache,
        (res.0 < victim_sizes.len()) ==> (res.1 <= max_cache - need_bytes),
))]
pub fn wave_lru_plan_eviction(
    cached_bytes: u64,
    need_bytes: u64,
    max_cache: u64,
    victim_sizes: &[u64],
) -> (usize, u64) {
    let limit = max_cache - need_bytes;
    let mut cur = cached_bytes;
    let mut evicted: usize = 0;
    while cur > limit && evicted < victim_sizes.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                evicted <= victim_sizes.len(),
                cur <= cached_bytes,
                cached_bytes <= max_cache,
                need_bytes <= max_cache,
                limit == max_cache - need_bytes,
            ]);
            verus_builtin::decreases(victim_sizes.len() - evicted);
        });
        let v = victim_sizes[evicted];
        cur = wave_lru_remove_safe(cur, v);
        evicted += 1;
    }
    (evicted, cur)
}

/// Pure prepare-state transition for `WaveAsync` hot hooks (`SetResRef` / `Play`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        entry_kind == WAVE_ENTRY_DECODED ==> (
            out.prep_state == WAVE_PREP_READY && out.need_locate == 0 && out.mark_urgent == 0
        ),
        entry_kind == WAVE_ENTRY_PLAIN ==> (
            out.prep_state == WAVE_PREP_PLAIN && out.need_locate == 0 && out.mark_urgent == 0
        ),
        entry_kind == WAVE_ENTRY_IN_FLIGHT ==> (
            out.prep_state == WAVE_PREP_IN_FLIGHT
            && out.mark_urgent == (if req_urgent && !entry_urgent { 1u8 } else { 0u8 })
            && out.need_locate == out.mark_urgent
        ),
        entry_kind == WAVE_ENTRY_ABSENT ==> (
            out.prep_state == WAVE_PREP_IN_FLIGHT && out.need_locate == 1 && out.mark_urgent == 0
        ),
))]
pub const fn wave_prep_transition(
    entry_kind: u8,
    entry_urgent: bool,
    req_urgent: bool,
) -> WavePrepTransitionOut {
    if entry_kind == WAVE_ENTRY_DECODED {
        WavePrepTransitionOut {
            prep_state: WAVE_PREP_READY,
            need_locate: 0,
            mark_urgent: 0,
            _pad0: 0,
        }
    } else if entry_kind == WAVE_ENTRY_PLAIN {
        WavePrepTransitionOut {
            prep_state: WAVE_PREP_PLAIN,
            need_locate: 0,
            mark_urgent: 0,
            _pad0: 0,
        }
    } else if entry_kind == WAVE_ENTRY_IN_FLIGHT {
        let up: u8 = if req_urgent && !entry_urgent { 1 } else { 0 };
        WavePrepTransitionOut {
            prep_state: WAVE_PREP_IN_FLIGHT,
            need_locate: up,
            mark_urgent: up,
            _pad0: 0,
        }
    } else {
        WavePrepTransitionOut {
            prep_state: WAVE_PREP_IN_FLIGHT,
            need_locate: 1,
            mark_urgent: 0,
            _pad0: 0,
        }
    }
}

// ===========================================================================
// 4. Float -> PCM s16 Clipping & Batched Frame Conversion (External to Verus)
// ===========================================================================

/// Clamp an IEEE-754 float sample into `i16`, mapping `NaN` to `0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn wave_clip_to_i16(v: f32) -> i16 {
    if !(v > -32768.0) {
        if v.is_nan() { 0 } else { i16::MIN }
    } else if v >= 32767.0 {
        i16::MAX
    } else {
        v as i16
    }
}

/// Convert `count` decoded MP3 float samples from `(left, right)` into little-endian 16-bit PCM
/// inside `dst`, returning the number of bytes written (`0` if `dst`/inputs are too small).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn wave_convert_pcm_frame(
    left: &[f32],
    right: &[f32],
    count: usize,
    mono: bool,
    dst: &mut [u8],
) -> usize {
    let n = count.min(WAVE_MAX_SAMPLES_PER_FRAME as usize);
    if n == 0 || left.len() < n || right.len() < n {
        return 0;
    }
    let bytes = n * if mono { 2 } else { 4 };
    if dst.len() < bytes {
        return 0;
    }
    if mono {
        let mut i = 0usize;
        while i < n {
            let s = wave_clip_to_i16((left[i] + right[i]) * 16384.0).to_le_bytes();
            let off = i * 2;
            dst[off] = s[0];
            dst[off + 1] = s[1];
            i += 1;
        }
    } else {
        let mut i = 0usize;
        while i < n {
            let sl = wave_clip_to_i16(left[i] * 32767.0).to_le_bytes();
            let sr = wave_clip_to_i16(right[i] * 32767.0).to_le_bytes();
            let off = i * 4;
            dst[off] = sl[0];
            dst[off + 1] = sl[1];
            dst[off + 2] = sr[0];
            dst[off + 3] = sr[1];
            i += 1;
        }
    }
    bytes
}
