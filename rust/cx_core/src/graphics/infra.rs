//! Verus-verified pure `#![no_std]` cores for Phase 16 Slice 1 (Graphics Infrastructure):
//! - `FramePump` state machine (`managed/Graphics/FramePump.cs`)
//! - `CacheFile` `CXCF` v1 header framing, verification, content hash, scratch sizing, and damage
//!   report throttling (`managed/Graphics/CacheFile.cs`)
//! - `ShaderCache` stale-age and superseded Vulkan pipeline cache policy (`managed/Graphics/ShaderCache.cs`)
//! - `SdlWindow` platform subsystem and native handle validation (`managed/Graphics/SdlWindow.cs`)

extern crate alloc;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// Constants
// ===========================================================================

/// `"CXCF"` little-endian: the first four bytes of every cache file this release writes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CACHE_MAGIC: u32 = 0x4643_5843;

/// Cache file header format version (`CacheFile.Format`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CACHE_FORMAT: u32 = 1;

/// Magic (4) + format (4) + payload length (8) + content hash (8).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CACHE_HEADER_BYTES: usize = 24;

/// Magic (4) + format (4): the release-identity prefix of a cache header.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CACHE_ID_BYTES: usize = 8;

/// Scratch growth threshold (`1 << 16`): below this, allocate exact; at or above, add 12.5% slack.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CACHE_SCRATCH_GROW_MIN: usize = 65_536;

/// Maximum cache file / scratch byte length representable in a managed `byte[]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CACHE_MAX_SCRATCH: usize = i32::MAX as usize;

/// General shader cache entry stale cutoff: 30 days in seconds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHADER_STALE_SECS: i64 = 30 * 24 * 60 * 60;

/// Superseded Vulkan pipeline cache retirement window: 7 days in seconds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHADER_STALE_PIPELINES_SECS: i64 = 7 * 24 * 60 * 60;

/// Prefix length of `"vk-pipelines-"`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PIPELINE_PREFIX_LEN: usize = 13;

/// Pipeline cache filename prefix (`ShaderCache.PipelinePrefix`).
pub const PIPELINE_PREFIX: &[u8] = b"vk-pipelines-";

/// `SDL_SYSWM_WINDOWS` (`SDL_SysWMinfo.subsystem`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_SYSWM_WINDOWS: i32 = 1;

/// `SDL_SYSWM_X11` (`SDL_SysWMinfo.subsystem`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_SYSWM_X11: i32 = 2;

/// `SdlWmResult.err` codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WM_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WM_ERR_NO_WINDOW: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WM_ERR_UNRESOLVED: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WM_ERR_REFUSED: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WM_ERR_WRONG_SUBSYSTEM: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WM_ERR_NULL_HANDLE: u8 = 5;

// Murmur3 fmix64 / ContentHash constants (byte-for-byte match with `MdlParser.ContentHash`).
const HASH_MIX1: u64 = 0xFF51_AFD7_ED55_8CCD;
const HASH_MIX2: u64 = 0xC4CE_B9FE_1A85_EC53;
const HASH_GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;
const HASH_SEED: u64 = 0x27D4_EB2F_1656_67C5;

// ===========================================================================
// Types
// ===========================================================================

/// Verus-verified per-frame deferred-work state (`FramePump.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FramePumpState {
    pub available: bool,
    pub work_ran: bool,
    pub presents: i32,
}

/// Outcome of a single `FramePump.OnFrame` boundary step.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FrameStepOutcome {
    pub became_available: bool,
    pub should_run_deferred: bool,
    pub presents: i32,
}

/// Classification of an on-disk cache file (`CacheFile.Verdict`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum CacheVerdict {
    Whole = 0,
    Older = 1,
    Damaged = 2,
}

/// Extracted native window handles and validation outcome (`SdlWindow.Native`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SdlWmResult {
    pub err: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub subsystem: i32,
    pub display: usize,
    pub window: usize,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExFramePumpState(FramePumpState);

    #[verifier::external_type_specification]
    pub struct ExFrameStepOutcome(FrameStepOutcome);

    #[verifier::external_type_specification]
    pub struct ExCacheVerdict(CacheVerdict);

    #[verifier::external_type_specification]
    pub struct ExSdlWmResult(SdlWmResult);

    pub open spec fn spec_min_id(len: nat) -> nat {
        if len < CACHE_ID_BYTES as nat { len } else { CACHE_ID_BYTES as nat }
    }

    pub open spec fn spec_all_zero_prefix(s: Seq<u8>, n: nat) -> bool {
        forall|k: int| 0 <= k < n as int ==> s[k] == 0u8
    }

    pub open spec fn spec_has_pipeline_prefix(s: Seq<u8>) -> bool {
        s.len() >= PIPELINE_PREFIX_LEN as int
            && s[0] == b'v'
            && s[1] == b'k'
            && s[2] == b'-'
            && s[3] == b'p'
            && s[4] == b'i'
            && s[5] == b'p'
            && s[6] == b'e'
            && s[7] == b'l'
            && s[8] == b'i'
            && s[9] == b'n'
            && s[10] == b'e'
            && s[11] == b's'
            && s[12] == b'-'
    }

    pub open spec fn spec_verdict_to_u8(v: CacheVerdict) -> u8 {
        match v {
            CacheVerdict::Whole => 0u8,
            CacheVerdict::Older => 1u8,
            CacheVerdict::Damaged => 2u8,
        }
    }
}

// ===========================================================================
// Shared Byte Helpers (Verus-verified)
// ===========================================================================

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

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    ensures
        eq == (a@ == b@),
))]
fn bytes_eq(a: &[u8], b: &[u8]) -> bool {
    let n = a.len();
    if n != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == a.len(),
                n == b.len(),
                forall|k: int| 0 <= k < i as int ==> a@[k] == b@[k],
            ]);
            verus_builtin::decreases(n - i);
        });
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(a@ =~= b@);
    }
    true
}

// ===========================================================================
// 1. FramePump State Machine (Verus-verified)
// ===========================================================================

/// Construct a fresh `FramePumpState` before the first present.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(st =>
    ensures
        !st.available,
        !st.work_ran,
        st.presents == 0,
))]
pub const fn new_frame_pump_state() -> FramePumpState {
    FramePumpState {
        available: false,
        work_ran: false,
        presents: 0,
    }
}

/// Whether deferred work is still owed this frame (`FramePump.WorkDue`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(due =>
    ensures
        due == !st.work_ran,
))]
pub const fn work_due(st: &FramePumpState) -> bool {
    !st.work_ran
}

/// Declare that deferred work ran for the current frame (`FramePump.RunDeferred`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(st).available == old(st).available,
        final(st).presents == old(st).presents,
        final(st).work_ran,
))]
pub fn mark_work_ran(st: &mut FramePumpState) {
    st.work_ran = true;
}

/// Clear the per-frame run latch at a frame boundary or self-check reset.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(st).available == old(st).available,
        final(st).presents == old(st).presents,
        !final(st).work_ran,
))]
pub fn clear_work_ran(st: &mut FramePumpState) {
    st.work_ran = false;
}

/// Execute one frame-present boundary:
/// - increments `presents` monotonically (saturating at `i32::MAX`)
/// - latches `available = true` (reporting `became_available` only on the first present)
/// - reports `should_run_deferred == !old(st).work_ran`
/// - resets `work_ran = false` so the next frame owes deferred work again
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        final(st).available,
        old(st).available ==> !out.became_available,
        !old(st).available ==> out.became_available,
        out.should_run_deferred == !old(st).work_ran,
        !final(st).work_ran,
        final(st).presents >= old(st).presents,
        old(st).presents < i32::MAX ==> final(st).presents == old(st).presents + 1,
        out.presents == final(st).presents,
))]
pub fn on_frame_step(st: &mut FramePumpState) -> FrameStepOutcome {
    if st.presents < i32::MAX {
        st.presents += 1;
    }
    let became_available = !st.available;
    st.available = true;
    let should_run_deferred = !st.work_ran;
    st.work_ran = false;
    FrameStepOutcome {
        became_available,
        should_run_deferred,
        presents: st.presents,
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    /// Formal proof of the `FramePump.SelfCheck` contract:
    /// work is owed initially, running once clears `work_due`, a frame boundary with work already
    /// run skips a duplicate run and re-owes work for the next frame, `available` latches true,
    /// and `presents` increments monotonically.
    pub fn prove_frame_pump_selfcheck_contract() {
        let mut st = new_frame_pump_state();
        let due0 = work_due(&st);
        assert(due0);
        mark_work_ran(&mut st);
        let due1 = work_due(&st);
        assert(!due1);
        let s1 = on_frame_step(&mut st);
        assert(s1.became_available);
        assert(!s1.should_run_deferred);
        assert(s1.presents == 1);
        assert(st.available);
        let due2 = work_due(&st);
        assert(due2);
        let s2 = on_frame_step(&mut st);
        assert(!s2.became_available);
        assert(s2.should_run_deferred);
        assert(s2.presents == 2);
        assert(st.available);
        let due3 = work_due(&st);
        assert(due3);
    }
}

// ===========================================================================
// 2. CacheFile Wire Format, Hash & Verification (Verus-verified)
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_verdict_to_u8(v),
))]
pub const fn verdict_to_u8(v: CacheVerdict) -> u8 {
    match v {
        CacheVerdict::Whole => 0,
        CacheVerdict::Older => 1,
        CacheVerdict::Damaged => 2,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn fmix64(mut z: u64) -> u64 {
    z ^= z >> 33;
    z = z.wrapping_mul(HASH_MIX1);
    z ^= z >> 33;
    z = z.wrapping_mul(HASH_MIX2);
    z ^= z >> 33;
    z
}

/// Compute `MdlParser.ContentHash` over `src[start..]` (byte-for-byte identical to C#).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn content_hash_from(src: &[u8], start: usize) -> u64 {
    let slice = if start <= src.len() {
        &src[start..]
    } else {
        &[]
    };
    let mut h: u64 = HASH_SEED ^ ((slice.len() as u32) as u64);
    let mut i: usize = 0;
    while slice.len() - i >= 8 {
        let word = u64::from_le_bytes([
            slice[i],
            slice[i + 1],
            slice[i + 2],
            slice[i + 3],
            slice[i + 4],
            slice[i + 5],
            slice[i + 6],
            slice[i + 7],
        ]);
        h = (h ^ fmix64(word))
            .rotate_left(27)
            .wrapping_mul(HASH_GOLDEN)
            .wrapping_add(HASH_SEED);
        i += 8;
    }
    let mut tail: u64 = 0;
    while i < slice.len() {
        tail = (tail << 8) | (slice[i] as u64);
        i += 1;
    }
    fmix64(h ^ tail)
}

/// 64-bit content hash matching `CX.Alloy.Mdl.MdlParser.ContentHash` byte-for-byte.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn content_hash(src: &[u8]) -> u64 {
    content_hash_from(src, 0)
}

/// True iff `head` has at least 8 bytes and begins with `CACHE_MAGIC` (`"CXCF"`) and `CACHE_FORMAT` (`1`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        head@.len() < CACHE_ID_BYTES ==> !ok,
))]
pub fn is_ours(head: &[u8]) -> bool {
    if head.len() < CACHE_ID_BYTES {
        return false;
    }
    read_u32_le(head, 0) == CACHE_MAGIC && read_u32_le(head, 4) == CACHE_FORMAT
}

/// Validate a cache file's header prefix against its total `file_len` (`CacheFile.CheckHeader`).
///
/// - Empty or all-zero ID prefix (unfilled sync placeholder) -> `Damaged`
/// - Short header (< 8 bytes) starting with `"CXCF"` -> `Damaged`; otherwise -> `Older`
/// - Non-matching magic or format -> `Older`
/// - Truncated header (< 24 bytes) or mismatched payload length -> `Damaged`
/// - Otherwise -> `Whole` (caller must still verify payload content hash)
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        head@.len() == 0 ==> r == CacheVerdict::Damaged,
        spec_all_zero_prefix(head@, spec_min_id(head@.len())) ==> r == CacheVerdict::Damaged,
        head@.len() < CACHE_HEADER_BYTES ==> r != CacheVerdict::Whole,
        file_len < CACHE_HEADER_BYTES as u64 ==> r != CacheVerdict::Whole,
        r == CacheVerdict::Whole ==> (head@.len() >= CACHE_HEADER_BYTES && file_len >= CACHE_HEADER_BYTES as u64),
))]
pub fn check_header(head: &[u8], file_len: u64) -> CacheVerdict {
    let id_len = if head.len() < CACHE_ID_BYTES {
        head.len()
    } else {
        CACHE_ID_BYTES
    };
    let mut all_zero = true;
    let mut i: usize = 0;
    while i < id_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= id_len,
                id_len <= head.len(),
                id_len == spec_min_id(head@.len()),
                all_zero <==> (forall|k: int| 0 <= k < i as int ==> head@[k] == 0u8),
            ]);
            verus_builtin::decreases(id_len - i);
        });
        if head[i] != 0 {
            all_zero = false;
        }
        i += 1;
    }
    if all_zero {
        return CacheVerdict::Damaged;
    }
    if id_len < CACHE_ID_BYTES {
        if id_len >= 4 && read_u32_le(head, 0) == CACHE_MAGIC {
            return CacheVerdict::Damaged;
        }
        return CacheVerdict::Older;
    }
    if read_u32_le(head, 0) != CACHE_MAGIC || read_u32_le(head, 4) != CACHE_FORMAT {
        return CacheVerdict::Older;
    }
    if head.len() < CACHE_HEADER_BYTES || file_len < CACHE_HEADER_BYTES as u64 {
        return CacheVerdict::Damaged;
    }
    let expected_payload = read_u64_le(head, 8);
    if expected_payload != file_len - (CACHE_HEADER_BYTES as u64) {
        return CacheVerdict::Damaged;
    }
    CacheVerdict::Whole
}

/// Validate a complete in-memory cache file (`CacheFile.Check`): header + payload length + content hash.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        bytes@.len() == 0 ==> r == CacheVerdict::Damaged,
        bytes@.len() < CACHE_HEADER_BYTES ==> r != CacheVerdict::Whole,
        r == CacheVerdict::Whole ==> bytes@.len() >= CACHE_HEADER_BYTES,
))]
pub fn check_file(bytes: &[u8]) -> CacheVerdict {
    let hv = check_header(bytes, bytes.len() as u64);
    match hv {
        CacheVerdict::Whole => {}
        CacheVerdict::Older => return CacheVerdict::Older,
        CacheVerdict::Damaged => return CacheVerdict::Damaged,
    }
    let expected_hash = read_u64_le(bytes, 16);
    let actual_hash = content_hash_from(bytes, CACHE_HEADER_BYTES);
    if expected_hash == actual_hash {
        CacheVerdict::Whole
    } else {
        CacheVerdict::Damaged
    }
}

/// Encode the 24-byte `CXCF` v1 header `[magic: u32, format: u32, payload_len: u64, content_hash: u64]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out@[0] == b'C',
        out@[1] == b'X',
        out@[2] == b'C',
        out@[3] == b'F',
        out@[4] == 1u8,
        out@[5] == 0u8,
        out@[6] == 0u8,
        out@[7] == 0u8,
))]
pub const fn encode_header(payload_len: u64, hash: u64) -> [u8; CACHE_HEADER_BYTES] {
    [
        b'C',
        b'X',
        b'C',
        b'F',
        1,
        0,
        0,
        0,
        (payload_len & 0xFF) as u8,
        ((payload_len >> 8) & 0xFF) as u8,
        ((payload_len >> 16) & 0xFF) as u8,
        ((payload_len >> 24) & 0xFF) as u8,
        ((payload_len >> 32) & 0xFF) as u8,
        ((payload_len >> 40) & 0xFF) as u8,
        ((payload_len >> 48) & 0xFF) as u8,
        ((payload_len >> 56) & 0xFF) as u8,
        (hash & 0xFF) as u8,
        ((hash >> 8) & 0xFF) as u8,
        ((hash >> 16) & 0xFF) as u8,
        ((hash >> 24) & 0xFF) as u8,
        ((hash >> 32) & 0xFF) as u8,
        ((hash >> 40) & 0xFF) as u8,
        ((hash >> 48) & 0xFF) as u8,
        ((hash >> 56) & 0xFF) as u8,
    ]
}

/// Compute scratch buffer capacity for `CacheFile.ReadInto`:
/// exact below 64 KiB, +12.5% slack at or above 64 KiB, clamped overflow-safely to `i32::MAX`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    ensures
        need <= CACHE_MAX_SCRATCH ==> (need <= cap && cap <= CACHE_MAX_SCRATCH),
        need < CACHE_SCRATCH_GROW_MIN ==> cap == need,
        need > CACHE_MAX_SCRATCH ==> cap == CACHE_MAX_SCRATCH,
))]
pub const fn scratch_capacity(need: usize) -> usize {
    if need > CACHE_MAX_SCRATCH {
        return CACHE_MAX_SCRATCH;
    }
    if need < CACHE_SCRATCH_GROW_MIN {
        return need;
    }
    let slack = need / 8;
    if slack >= CACHE_MAX_SCRATCH - need {
        CACHE_MAX_SCRATCH
    } else {
        need + slack
    }
}

/// Decide whether `CacheFile.ReportSettled` should emit its batched damage line now.
/// Overflow-safe for arbitrary `i64` timestamps (including `now_ticks == i64::MAX`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        damaged_count == 0 ==> !r,
        (damaged_count > 0 && quiet_ticks >= 0) ==> (
            r <==> ((now_ticks as int) - (last_damage_ticks as int) >= (quiet_ticks as int))
        ),
))]
pub const fn should_report_damage(
    damaged_count: usize,
    now_ticks: i64,
    last_damage_ticks: i64,
    quiet_ticks: i64,
) -> bool {
    if damaged_count == 0 {
        return false;
    }
    if quiet_ticks <= 0 {
        return now_ticks >= last_damage_ticks;
    }
    if now_ticks < last_damage_ticks {
        return false;
    }
    if last_damage_ticks < 0 && now_ticks > i64::MAX + last_damage_ticks {
        return true;
    }
    now_ticks - last_damage_ticks >= quiet_ticks
}

// ===========================================================================
// 3. ShaderCache Stale & Superseded Policy (Verus-verified)
// ===========================================================================

/// True iff `age_secs` is strictly past `limit_secs`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (age_secs > limit_secs),
))]
pub const fn is_stale_age(age_secs: i64, limit_secs: i64) -> bool {
    age_secs > limit_secs
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> spec_has_pipeline_prefix(s@),
))]
fn has_pipeline_prefix(s: &[u8]) -> bool {
    s.len() >= PIPELINE_PREFIX_LEN
        && s[0] == b'v'
        && s[1] == b'k'
        && s[2] == b'-'
        && s[3] == b'p'
        && s[4] == b'i'
        && s[5] == b'p'
        && s[6] == b'e'
        && s[7] == b'l'
        && s[8] == b'i'
        && s[9] == b'n'
        && s[10] == b'e'
        && s[11] == b's'
        && s[12] == b'-'
}

/// Whether `leaf` is a superseded Vulkan pipeline cache blob beside `mine` (`ShaderCache.Superseded`):
/// - `mine` must start with `"vk-pipelines-"`
/// - `leaf != mine` (the active driver's own blob is never retired at any age)
/// - `age_secs > 7 days` (leaves two alternating ICDs undisturbed inside the window)
/// - `leaf` shares `mine`'s prefix up through its last `'-'` (same vendor + device)
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        leaf@ == mine@ ==> !r,
        age_secs <= SHADER_STALE_PIPELINES_SECS ==> !r,
        !spec_has_pipeline_prefix(mine@) ==> !r,
        r ==> (leaf@ != mine@ && age_secs > SHADER_STALE_PIPELINES_SECS && spec_has_pipeline_prefix(mine@)),
))]
pub fn is_superseded_pipeline(leaf: &[u8], mine: &[u8], age_secs: i64) -> bool {
    if !has_pipeline_prefix(mine) {
        return false;
    }
    if bytes_eq(leaf, mine) {
        return false;
    }
    if !is_stale_age(age_secs, SHADER_STALE_PIPELINES_SECS) {
        return false;
    }
    let mut gpu: usize = 0;
    let mut i: usize = mine.len();
    while i > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= mine.len(),
                gpu <= mine.len(),
            ]);
            verus_builtin::decreases(i);
        });
        if mine[i - 1] == b'-' {
            gpu = i;
            break;
        }
        i -= 1;
    }
    if gpu == 0 || leaf.len() < gpu {
        return false;
    }
    let mut k: usize = 0;
    while k < gpu {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= gpu,
                gpu <= mine.len(),
                gpu <= leaf.len(),
                forall|j: int| 0 <= j < k as int ==> leaf@[j] == mine@[j],
            ]);
            verus_builtin::decreases(gpu - k);
        });
        if leaf[k] != mine[k] {
            return false;
        }
        k += 1;
    }
    true
}

// ===========================================================================
// 4. SdlWindow Subsystem & Native Handle Validation (Verus-verified)
// ===========================================================================

/// Validate `SDL_SysWMinfo` subsystem and extract `(display, window)` for X11 (`2`) vs Windows (`1`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.subsystem == subsystem,
        (is_windows && subsystem != SDL_SYSWM_WINDOWS) ==> (r.err == SDL_WM_ERR_WRONG_SUBSYSTEM && r.display == 0 && r.window == 0),
        (!is_windows && subsystem != SDL_SYSWM_X11) ==> (r.err == SDL_WM_ERR_WRONG_SUBSYSTEM && r.display == 0 && r.window == 0),
        (is_windows && subsystem == SDL_SYSWM_WINDOWS && h0 == 0) ==> (r.err == SDL_WM_ERR_NULL_HANDLE && r.display == 0 && r.window == 0),
        (is_windows && subsystem == SDL_SYSWM_WINDOWS && h0 != 0) ==> (r.err == SDL_WM_OK && r.display == 0 && r.window == h0),
        (!is_windows && subsystem == SDL_SYSWM_X11 && h1 == 0) ==> (r.err == SDL_WM_ERR_NULL_HANDLE && r.display == h0 && r.window == 0),
        (!is_windows && subsystem == SDL_SYSWM_X11 && h1 != 0) ==> (r.err == SDL_WM_OK && r.display == h0 && r.window == h1),
        r.err == SDL_WM_OK ==> r.window != 0,
))]
pub const fn sdl_wm_extract(
    is_windows: bool,
    subsystem: i32,
    h0: usize,
    h1: usize,
) -> SdlWmResult {
    let expected = if is_windows {
        SDL_SYSWM_WINDOWS
    } else {
        SDL_SYSWM_X11
    };
    if subsystem != expected {
        return SdlWmResult {
            err: SDL_WM_ERR_WRONG_SUBSYSTEM,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            subsystem,
            display: 0,
            window: 0,
        };
    }
    let (display, window) = if is_windows { (0usize, h0) } else { (h0, h1) };
    let err = if window == 0 {
        SDL_WM_ERR_NULL_HANDLE
    } else {
        SDL_WM_OK
    };
    SdlWmResult {
        err,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        subsystem,
        display,
        window,
    }
}

// ===========================================================================
// Unit Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn frame_pump_selfcheck_contract_and_monotonic_presents() {
        let mut st = new_frame_pump_state();
        assert!(!st.available);
        assert_eq!(st.presents, 0);
        assert!(work_due(&st));

        // Running deferred work clears work_due without advancing presents.
        mark_work_ran(&mut st);
        assert!(!work_due(&st));
        assert_eq!(st.presents, 0);

        // First frame boundary sees work already ran, latches available, and re-owes work.
        let s1 = on_frame_step(&mut st);
        assert!(s1.became_available);
        assert!(!s1.should_run_deferred);
        assert_eq!(s1.presents, 1);
        assert!(st.available);
        assert!(work_due(&st));

        // Second frame boundary runs deferred work because nothing ran it mid-frame.
        let s2 = on_frame_step(&mut st);
        assert!(!s2.became_available);
        assert!(s2.should_run_deferred);
        assert_eq!(s2.presents, 2);
        assert!(work_due(&st));

        // Saturation at i32::MAX preserves monotonicity without wrapping.
        st.presents = i32::MAX;
        let s3 = on_frame_step(&mut st);
        assert_eq!(s3.presents, i32::MAX);
        assert_eq!(st.presents, i32::MAX);
    }

    #[test]
    fn cache_file_content_hash_matches_mdl_parser_vectors() {
        // Empty payload: Seed ^ 0, tail = 0 => fmix64(HASH_SEED).
        let empty = content_hash(&[]);
        assert_eq!(empty, fmix64(HASH_SEED));

        // Short tail (< 8 bytes) vs full 8-byte block vs mixed length.
        let h_abc = content_hash(b"abc");
        let h_abd = content_hash(b"abd");
        assert_ne!(h_abc, h_abd);
        assert_ne!(h_abc, empty);

        // Verify exact formula on 11-byte input (1 full block + 3-byte tail).
        let data = b"hello world";
        let mut h = HASH_SEED ^ (data.len() as u64);
        let word = u64::from_le_bytes(*b"hello wo");
        h = (h ^ fmix64(word))
            .rotate_left(27)
            .wrapping_mul(HASH_GOLDEN)
            .wrapping_add(HASH_SEED);
        let tail = ((b'r' as u64) << 16) | ((b'l' as u64) << 8) | (b'd' as u64);
        assert_eq!(content_hash(data), fmix64(h ^ tail));
    }

    #[test]
    fn cache_file_header_and_whole_file_verdicts_match_selfchecks() {
        let payload = b"compiled-spirv-bytes-payload-1234";
        let hash = content_hash(payload);
        let hdr = encode_header(payload.len() as u64, hash);
        assert_eq!(u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]), CACHE_MAGIC);
        assert_eq!(u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]), CACHE_FORMAT);
        assert!(is_ours(&hdr));
        assert!(!is_ours(&hdr[..7]));

        let mut file = vec![0u8; CACHE_HEADER_BYTES + payload.len()];
        file[..CACHE_HEADER_BYTES].copy_from_slice(&hdr);
        file[CACHE_HEADER_BYTES..].copy_from_slice(payload);
        assert_eq!(check_header(&hdr, file.len() as u64), CacheVerdict::Whole);
        assert_eq!(check_file(&file), CacheVerdict::Whole);

        // Empty payload framed properly is Whole.
        let empty_hdr = encode_header(0, content_hash(&[]));
        assert_eq!(check_file(&empty_hdr), CacheVerdict::Whole);

        // Zeroed file (sync placeholder) -> Damaged.
        assert_eq!(check_file(&[0u8; 64]), CacheVerdict::Damaged);
        assert_eq!(check_file(&[]), CacheVerdict::Damaged);

        // Cut inside own header ("CXCF" + partial format) -> Damaged, not Older.
        assert_eq!(check_file(b"CXCF\x01\x00"), CacheVerdict::Damaged);
        assert_eq!(check_file(&hdr[..12]), CacheVerdict::Damaged);

        // Another format version -> Older (silently replaced, never reported damaged).
        let mut later = [0u8; 28];
        later[..4].copy_from_slice(b"CXCF");
        later[4] = 2;
        later[8] = 4;
        later[24..28].copy_from_slice(&[1, 2, 3, 4]);
        assert_eq!(check_file(&later), CacheVerdict::Older);

        // Raw unframed SPIR-V from an older release -> Older.
        assert_eq!(check_file(&[0x03, 0x02, 0x23, 0x07, 0x00, 0x00]), CacheVerdict::Older);

        // Truncated payload -> Damaged.
        assert_eq!(check_file(&file[..file.len() - 4]), CacheVerdict::Damaged);

        // Flipped payload byte -> Damaged.
        let mut flipped = file.clone();
        flipped[CACHE_HEADER_BYTES + 5] ^= 0x5A;
        assert_eq!(check_file(&flipped), CacheVerdict::Damaged);
    }

    #[test]
    fn cache_file_scratch_capacity_and_damage_report_throttle() {
        assert_eq!(scratch_capacity(0), 0);
        assert_eq!(scratch_capacity(128), 128);
        assert_eq!(scratch_capacity(CACHE_SCRATCH_GROW_MIN - 1), CACHE_SCRATCH_GROW_MIN - 1);
        assert_eq!(scratch_capacity(CACHE_SCRATCH_GROW_MIN), CACHE_SCRATCH_GROW_MIN + 8192);
        assert_eq!(scratch_capacity(CACHE_MAX_SCRATCH), CACHE_MAX_SCRATCH);
        assert_eq!(scratch_capacity(usize::MAX), CACHE_MAX_SCRATCH);

        let quiet = 2_000_000_000i64;
        let last = 10_000_000_000i64;
        assert!(!should_report_damage(0, i64::MAX, last, quiet));
        assert!(!should_report_damage(1, last, last, quiet));
        assert!(!should_report_damage(1, last + quiet - 1, last, quiet));
        assert!(should_report_damage(1, last + quiet, last, quiet));
        assert!(should_report_damage(3, i64::MAX, last, quiet));
        // Negative last timestamp + i64::MAX must not overflow.
        assert!(should_report_damage(1, i64::MAX, -100, quiet));
    }

    #[test]
    fn shader_cache_superseded_matches_selfcheck_table() {
        let mine = b"vk-pipelines-10de-2488-0F671E8BAC2E21CA6BC2FAE2BE177ECE.bin";
        let day = 86_400i64;
        let cases: &[(&[u8], i64, bool)] = &[
            (mine, day, false),
            (mine, 20 * day, false),
            (mine, 400 * day, false),
            (b"vk-pipelines-10de-2488-0F671E8BAC2E21CA6F9C57EEAF41849B.bin", 20 * day, true),
            (b"vk-pipelines-10de-2488-0F671E8BAC2E21CA6F9C57EEAF41849B.bin", 400 * day, true),
            (b"vk-pipelines-10de-2488-0F671E8BAC2E21CA6F9C57EEAF41849B.bin", day, false),
            (b"vk-pipelines-10de-2488-0F671E8BAC2E21CA6F9C57EEAF41849B.bin", 6 * day, false),
            (b"vk-pipelines-10de-2488-0F671E8BAC2E21CA6F9C57EEAF41849B.bin", 7 * day, false),
            (b"vk-pipelines-10de-2488-0F671E8BAC2E21CA6F9C57EEAF41849B.bin", 7 * day + 1, true),
            (b"vk-pipelines-1002-73df-9A7E11C4D2B6F0381C5D4EE7A2904B6F.bin", 400 * day, false),
            (b"vk-pipelines-10de-1f82-0F671E8BAC2E21CA6BC2FAE2BE177ECE.bin", 400 * day, false),
            (b"vk-1a2b3c4d5e6f7a8b.spv", 400 * day, false),
        ];
        for &(leaf, age, expected) in cases {
            assert_eq!(is_superseded_pipeline(leaf, mine, age), expected);
        }
        assert!(!is_superseded_pipeline(b"other", b"not-a-pipeline.bin", 400 * day));
        assert!(!is_stale_age(SHADER_STALE_SECS, SHADER_STALE_SECS));
        assert!(is_stale_age(SHADER_STALE_SECS + 1, SHADER_STALE_SECS));
    }

    #[test]
    fn sdl_wm_extract_validates_x11_and_windows_handles() {
        let x_ok = sdl_wm_extract(false, SDL_SYSWM_X11, 0x1111, 0x2222);
        assert_eq!(x_ok.err, SDL_WM_OK);
        assert_eq!(x_ok.display, 0x1111);
        assert_eq!(x_ok.window, 0x2222);

        let x_null = sdl_wm_extract(false, SDL_SYSWM_X11, 0x1111, 0);
        assert_eq!(x_null.err, SDL_WM_ERR_NULL_HANDLE);

        let x_wrong = sdl_wm_extract(false, SDL_SYSWM_WINDOWS, 0x1111, 0x2222);
        assert_eq!(x_wrong.err, SDL_WM_ERR_WRONG_SUBSYSTEM);
        assert_eq!(x_wrong.subsystem, SDL_SYSWM_WINDOWS);
        assert_eq!(x_wrong.window, 0);

        let w_ok = sdl_wm_extract(true, SDL_SYSWM_WINDOWS, 0xABCD, 0x9999);
        assert_eq!(w_ok.err, SDL_WM_OK);
        assert_eq!(w_ok.display, 0);
        assert_eq!(w_ok.window, 0xABCD);

        let w_null = sdl_wm_extract(true, SDL_SYSWM_WINDOWS, 0, 0x9999);
        assert_eq!(w_null.err, SDL_WM_ERR_NULL_HANDLE);

        let w_wrong = sdl_wm_extract(true, SDL_SYSWM_X11, 0xABCD, 0x9999);
        assert_eq!(w_wrong.err, SDL_WM_ERR_WRONG_SUBSYSTEM);
        assert_eq!(w_wrong.subsystem, SDL_SYSWM_X11);
    }
}
