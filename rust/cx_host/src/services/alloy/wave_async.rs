//! Live pure-Rust `RustService` and lifetime owner for `CX.Alloy.WaveAsync`
//! (`managed/Alloy/WaveAsync.cs`).
//!
//! Owns the bounded 128 MiB decoded PCM LRU cache (`Vec<u8>` buffers held off the managed LOH),
//! urgent/prefetch decode job queues, content-edge generation tracking, and period telemetry inside
//! a single `LazyGlobal<SpinMutex<WaveAsyncState>>` owner (zero loose top-level mutable statics).

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;

use cx_core::alloy::async_jobs::{
    WAVE_ENTRY_ABSENT, WAVE_ENTRY_DECODED, WAVE_ENTRY_IN_FLIGHT, WAVE_ENTRY_PLAIN,
    WAVE_MAX_CACHE_BYTES, WaveJobMetaOut, WaveProbeOut, WaveTelemetrySnapshot, wave_lru_can_admit,
    wave_lru_insert_safe, wave_lru_remove_safe, wave_prep_transition,
};

use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::service::{HostContext, RustService};

const NONE: usize = usize::MAX;

/// Status returned in `WaveJobMetaOut.found` when the caller's path buffer is too small for the
/// peeked job's path (the job remains at the head of the queue for retry).
pub const WAVE_DEQUEUE_PATH_TOO_SMALL: u8 = 2;

struct CacheSlot {
    key: (u64, u64),
    kind: u8,
    urgent: bool,
    pcm: Vec<u8>,
    lru_prev: usize,
    lru_next: usize,
    in_lru: bool,
    occupied: bool,
}

struct WaveQueuedJob {
    key: (u64, u64),
    generation: i32,
    urgent: bool,
    loc_kind: u8,
    loc_table_id: u32,
    loc_offset: i64,
    loc_stored_size: i32,
    loc_plain_size: i32,
    loc_compressed: bool,
    loc_res_type: u16,
    path: Vec<u8>,
}

/// Lifetime owner for all `WaveAsync` cache, queue, generation, and telemetry state.
struct WaveAsyncState {
    armed: bool,
    edge: i64,
    generation: i32,
    max_cache_bytes: u64,
    cached_bytes: u64,
    index: BTreeMap<(u64, u64), usize>,
    slots: Vec<CacheSlot>,
    free_slots: Vec<usize>,
    /// Buffers no entry holds any more, freed by `with_state` once the lock is released.
    dropped: Vec<Vec<u8>>,
    lru_head: usize,
    lru_tail: usize,
    urgent_q: VecDeque<WaveQueuedJob>,
    prefetch_q: VecDeque<WaveQueuedJob>,
    prefetched: u64,
    decoded: u64,
    plain_seen: u64,
    cache_hits: u64,
    sync_captured: u64,
    deferred_plays: u64,
    evicted: u64,
    decoded_bytes: u64,
}

impl WaveAsyncState {
    fn new() -> Self {
        Self {
            armed: false,
            edge: i64::MIN,
            generation: 0,
            max_cache_bytes: WAVE_MAX_CACHE_BYTES,
            cached_bytes: 0,
            index: BTreeMap::new(),
            slots: Vec::new(),
            free_slots: Vec::new(),
            dropped: Vec::new(),
            lru_head: NONE,
            lru_tail: NONE,
            urgent_q: VecDeque::new(),
            prefetch_q: VecDeque::new(),
            prefetched: 0,
            decoded: 0,
            plain_seen: 0,
            cache_hits: 0,
            sync_captured: 0,
            deferred_plays: 0,
            evicted: 0,
            decoded_bytes: 0,
        }
    }

    fn alloc_slot(&mut self, key: (u64, u64), kind: u8, urgent: bool) -> usize {
        if let Some(idx) = self.free_slots.pop() {
            let s = &mut self.slots[idx];
            s.key = key;
            s.kind = kind;
            s.urgent = urgent;
            s.pcm.clear();
            s.lru_prev = NONE;
            s.lru_next = NONE;
            s.in_lru = false;
            s.occupied = true;
            idx
        } else {
            let idx = self.slots.len();
            self.slots.push(CacheSlot {
                key,
                kind,
                urgent,
                pcm: Vec::new(),
                lru_prev: NONE,
                lru_next: NONE,
                in_lru: false,
                occupied: true,
            });
            idx
        }
    }

    fn lru_unlink(&mut self, idx: usize) {
        if !self.slots[idx].in_lru {
            return;
        }
        let prev = self.slots[idx].lru_prev;
        let next = self.slots[idx].lru_next;
        if prev != NONE {
            self.slots[prev].lru_next = next;
        } else {
            self.lru_head = next;
        }
        if next != NONE {
            self.slots[next].lru_prev = prev;
        } else {
            self.lru_tail = prev;
        }
        self.slots[idx].lru_prev = NONE;
        self.slots[idx].lru_next = NONE;
        self.slots[idx].in_lru = false;
    }

    fn lru_push_front(&mut self, idx: usize) {
        debug_assert!(!self.slots[idx].in_lru);
        let old_head = self.lru_head;
        self.slots[idx].lru_prev = NONE;
        self.slots[idx].lru_next = old_head;
        self.slots[idx].in_lru = true;
        if old_head != NONE {
            self.slots[old_head].lru_prev = idx;
        } else {
            self.lru_tail = idx;
        }
        self.lru_head = idx;
    }

    fn lru_touch(&mut self, idx: usize) {
        if self.slots[idx].in_lru && self.lru_head != idx {
            self.lru_unlink(idx);
            self.lru_push_front(idx);
        }
    }

    fn evict_for(&mut self, need_bytes: u64) {
        while self.cached_bytes.saturating_add(need_bytes) > self.max_cache_bytes
            && self.lru_tail != NONE
        {
            let victim = self.lru_tail;
            self.lru_unlink(victim);
            let vbytes = self.slots[victim].pcm.len() as u64;
            self.cached_bytes = wave_lru_remove_safe(self.cached_bytes, vbytes);
            let vkey = self.slots[victim].key;
            self.dropped.push(core::mem::take(&mut self.slots[victim].pcm));
            self.slots[victim].occupied = false;
            self.index.remove(&vkey);
            self.free_slots.push(victim);
            self.evicted = self.evicted.saturating_add(1);
        }
    }

    fn clear_cache(&mut self) {
        self.index.clear();
        for slot in self.slots.drain(..) {
            if !slot.pcm.is_empty() {
                self.dropped.push(slot.pcm);
            }
        }
        self.free_slots.clear();
        self.lru_head = NONE;
        self.lru_tail = NONE;
        self.urgent_q.clear();
        self.prefetch_q.clear();
        self.cached_bytes = 0;
        self.generation = self.generation.wrapping_add(1);
    }

    fn mark_plain(&mut self, key: (u64, u64), generation: i32) {
        if generation != self.generation {
            return;
        }
        if let Some(&idx) = self.index.get(&key) {
            if self.slots[idx].kind == WAVE_ENTRY_DECODED {
                return;
            }
            self.slots[idx].kind = WAVE_ENTRY_PLAIN;
        } else {
            let idx = self.alloc_slot(key, WAVE_ENTRY_PLAIN, false);
            self.index.insert(key, idx);
        }
        self.plain_seen = self.plain_seen.saturating_add(1);
    }

    fn store_decoded(&mut self, key: (u64, u64), pcm: Vec<u8>, generation: i32, from_sync: bool) -> bool {
        let len = pcm.len() as u64;
        if !wave_lru_can_admit(len) || len > self.max_cache_bytes {
            self.mark_plain(key, generation);
            self.dropped.push(pcm);
            return false;
        }
        if generation != self.generation {
            self.dropped.push(pcm);
            return false;
        }
        if let Some(&idx) = self.index.get(&key) {
            if self.slots[idx].kind == WAVE_ENTRY_DECODED {
                self.lru_touch(idx);
                self.dropped.push(pcm);
                return true;
            }
        }
        self.evict_for(len);
        let Some(next_cached) = wave_lru_insert_safe(self.cached_bytes, len, self.max_cache_bytes)
        else {
            self.dropped.push(pcm);
            return false;
        };
        let idx = if let Some(&existing) = self.index.get(&key) {
            self.lru_unlink(existing);
            existing
        } else {
            let fresh = self.alloc_slot(key, WAVE_ENTRY_DECODED, false);
            self.index.insert(key, fresh);
            fresh
        };
        self.slots[idx].kind = WAVE_ENTRY_DECODED;
        self.slots[idx].pcm = pcm;
        self.lru_push_front(idx);
        self.cached_bytes = next_cached;
        if from_sync {
            self.sync_captured = self.sync_captured.saturating_add(1);
        } else {
            self.decoded = self.decoded.saturating_add(1);
            self.decoded_bytes = self.decoded_bytes.saturating_add(len);
        }
        true
    }

    fn snapshot(&self) -> WaveTelemetrySnapshot {
        WaveTelemetrySnapshot {
            armed: u8::from(self.armed),
            _pad: [0; 3],
            generation: self.generation,
            edge: self.edge,
            cached_bytes: self.cached_bytes,
            entry_count: self.index.len() as u64,
            queued_urgent: self.urgent_q.len() as u64,
            queued_prefetch: self.prefetch_q.len() as u64,
            prefetched: self.prefetched,
            decoded: self.decoded,
            plain_seen: self.plain_seen,
            cache_hits: self.cache_hits,
            sync_captured: self.sync_captured,
            deferred_plays: self.deferred_plays,
            evicted: self.evicted,
            decoded_bytes: self.decoded_bytes,
        }
    }
}

static STATE: LazyGlobal<SpinMutex<WaveAsyncState>> = LazyGlobal::new();

#[inline]
fn state_lock() -> &'static SpinMutex<WaveAsyncState> {
    STATE.get_or_init(|| SpinMutex::new(WaveAsyncState::new()))
}

/// Run `f` on the state, then free the waves it let go of with the lock released: the game thread spins on this
/// lock in its sound hooks, and giving a decoded wave's memory back takes milliseconds.
fn with_state<R>(f: impl FnOnce(&mut WaveAsyncState) -> R) -> R {
    let mut st = state_lock().lock();
    let out = f(&mut st);
    let dropped = core::mem::take(&mut st.dropped);
    drop(st);
    drop(dropped);
    out
}

/// Pure-Rust `RustService` backing `CX.Alloy.WaveAsync`.
pub struct WaveAsyncRustService;

impl RustService for WaveAsyncRustService {
    fn name(&self) -> &'static str {
        "WaveAsync"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        state_lock().lock().armed = true;
        ctx.log
            .info("WaveAsync: Rust PCM LRU cache & decode job queue service armed");
        Ok(())
    }
}

#[inline]
pub fn wave_async_set_armed(armed: bool) {
    state_lock().lock().armed = armed;
}

#[inline]
pub fn wave_async_is_armed() -> bool {
    state_lock().lock().armed
}

/// Synchronize content edge (`NwSyncReader.ContentEdge`), clearing the cache and bumping `gen`
/// whenever the edge changes. Returns the current generation.
#[inline]
pub fn wave_async_sync_edge(edge: i64) -> i32 {
    with_state(|st| {
        if st.edge != edge {
            st.clear_cache();
            st.edge = edge;
        }
        st.generation
    })
}

/// Drop cached PCM waves on a module transition and record the new content edge.
#[inline]
pub fn wave_async_module_edge(edge: i64) -> i32 {
    with_state(|st| {
        st.clear_cache();
        st.edge = edge;
        st.generation
    })
}

/// Clear cache entries & queues and bump generation without altering `edge`. Returns new `gen`.
#[inline]
pub fn wave_async_clear_cache() -> i32 {
    with_state(|st| {
        st.clear_cache();
        st.generation
    })
}

/// Current generation stamp.
#[inline]
pub fn wave_async_current_gen() -> i32 {
    state_lock().lock().generation
}

/// Hot-path O(1) probe for `SetResRef` / `Play`: touches LRU on hit and reports whether the caller
/// must resolve `TexLocation` and call `wave_async_enqueue`.
#[inline]
pub fn wave_async_probe(key_lo: u64, key_hi: u64, req_urgent: bool) -> WaveProbeOut {
    let mut st = state_lock().lock();
    let key = (key_lo, key_hi);
    let (kind, entry_urgent) = if let Some(&idx) = st.index.get(&key) {
        let k = st.slots[idx].kind;
        let u = st.slots[idx].urgent;
        if k == WAVE_ENTRY_DECODED {
            st.lru_touch(idx);
        }
        (k, u)
    } else {
        (WAVE_ENTRY_ABSENT, false)
    };
    let tr = wave_prep_transition(kind, entry_urgent, req_urgent);
    WaveProbeOut {
        prep_state: tr.prep_state,
        need_locate: tr.need_locate,
        upgraded_urgent: tr.mark_urgent,
        _pad0: 0,
        generation: st.generation,
    }
}

/// Enqueue a located decode job (or upgrade an existing `InFlight` entry to urgent).
/// Returns `true` iff a job was pushed and the background worker should be woken.
#[allow(clippy::too_many_arguments)]
pub fn wave_async_enqueue(
    key_lo: u64,
    key_hi: u64,
    generation: i32,
    urgent: bool,
    loc_kind: u8,
    loc_table_id: u32,
    loc_offset: i64,
    loc_stored_size: i32,
    loc_plain_size: i32,
    loc_compressed: bool,
    loc_res_type: u16,
    path: &[u8],
) -> bool {
    let mut st = state_lock().lock();
    if generation != st.generation {
        return false;
    }
    let key = (key_lo, key_hi);
    if let Some(&idx) = st.index.get(&key) {
        let kind = st.slots[idx].kind;
        if kind == WAVE_ENTRY_DECODED || kind == WAVE_ENTRY_PLAIN {
            return false;
        }
        // InFlight: only enqueue a duplicate urgent job when upgrading from prefetch -> urgent.
        if !urgent || st.slots[idx].urgent {
            return false;
        }
        st.slots[idx].urgent = true;
        st.urgent_q.push_back(WaveQueuedJob {
            key,
            generation,
            urgent: true,
            loc_kind,
            loc_table_id,
            loc_offset,
            loc_stored_size,
            loc_plain_size,
            loc_compressed,
            loc_res_type,
            path: path.to_vec(),
        });
        return true;
    }
    let idx = st.alloc_slot(key, WAVE_ENTRY_IN_FLIGHT, urgent);
    st.index.insert(key, idx);
    let job = WaveQueuedJob {
        key,
        generation,
        urgent,
        loc_kind,
        loc_table_id,
        loc_offset,
        loc_stored_size,
        loc_plain_size,
        loc_compressed,
        loc_res_type,
        path: path.to_vec(),
    };
    if urgent {
        st.urgent_q.push_back(job);
    } else {
        st.prefetch_q.push_back(job);
    }
    st.prefetched = st.prefetched.saturating_add(1);
    true
}

/// Pop the next live `InFlight` decode job (urgent before prefetch), skipping stale-generation
/// or already-completed entries. If `path_out` is smaller than the job's path, leaves the job at
/// the head of its queue and returns `found = WAVE_DEQUEUE_PATH_TOO_SMALL (2)` with required `path_len`.
pub fn wave_async_dequeue(path_out: &mut [u8]) -> WaveJobMetaOut {
    let mut st = state_lock().lock();
    loop {
        let from_urgent = !st.urgent_q.is_empty();
        let peek = if from_urgent {
            st.urgent_q.front()
        } else {
            st.prefetch_q.front()
        };
        let Some(front) = peek else {
            return WaveJobMetaOut::default();
        };
        let stale = front.generation != st.generation
            || st
                .index
                .get(&front.key)
                .is_some_and(|&idx| st.slots[idx].kind != WAVE_ENTRY_IN_FLIGHT);
        if stale {
            if from_urgent {
                st.urgent_q.pop_front();
            } else {
                st.prefetch_q.pop_front();
            }
            continue;
        }
        let plen = front.path.len();
        if plen > path_out.len() {
            return WaveJobMetaOut {
                found: WAVE_DEQUEUE_PATH_TOO_SMALL,
                path_len: plen as u32,
                ..Default::default()
            };
        }
        let job = if from_urgent {
            st.urgent_q.pop_front().unwrap()
        } else {
            st.prefetch_q.pop_front().unwrap()
        };
        if plen > 0 {
            path_out[..plen].copy_from_slice(&job.path);
        }
        return WaveJobMetaOut {
            found: 1,
            loc_kind: job.loc_kind,
            loc_compressed: u8::from(job.loc_compressed),
            urgent: u8::from(job.urgent),
            loc_res_type: job.loc_res_type,
            _pad0: 0,
            key_lo: job.key.0,
            key_hi: job.key.1,
            loc_offset: job.loc_offset,
            loc_table_id: job.loc_table_id,
            generation: job.generation,
            loc_stored_size: job.loc_stored_size,
            loc_plain_size: job.loc_plain_size,
            path_len: plen as u32,
            _pad1: 0,
        };
    }
}

/// Mark a resref key as plain (uncompressed / unreadable / oversized) under `gen`.
#[inline]
pub fn wave_async_mark_plain(key_lo: u64, key_hi: u64, generation: i32) {
    state_lock().lock().mark_plain((key_lo, key_hi), generation);
}

/// Store a decoded RIFF/WAVE PCM byte slice into the bounded LRU cache under `gen`.
pub fn wave_async_store_decoded(
    key_lo: u64,
    key_hi: u64,
    pcm: &[u8],
    generation: i32,
    from_sync: bool,
) -> bool {
    // Copied before the lock is taken, for the same reason `with_state` frees after it is released.
    let pcm = pcm.to_vec();
    with_state(|st| st.store_decoded((key_lo, key_hi), pcm, generation, from_sync))
}

/// Hot-path O(1) cache lookup: touches LRU and returns cached PCM byte length (`0` on miss).
#[inline]
pub fn wave_async_lookup_len(key_lo: u64, key_hi: u64) -> usize {
    let mut st = state_lock().lock();
    if let Some(&idx) = st.index.get(&(key_lo, key_hi)) {
        if st.slots[idx].kind == WAVE_ENTRY_DECODED && !st.slots[idx].pcm.is_empty() {
            st.lru_touch(idx);
            return st.slots[idx].pcm.len();
        }
    }
    0
}

/// Hot-path copy from Rust's off-LOH LRU cache directly into the engine's `r.Data` buffer.
/// Returns bytes copied (`0` if evicted/missing or `dst` too small).
#[inline]
pub fn wave_async_copy_cached(key_lo: u64, key_hi: u64, dst: &mut [u8]) -> usize {
    let mut st = state_lock().lock();
    if let Some(&idx) = st.index.get(&(key_lo, key_hi)) {
        if st.slots[idx].kind == WAVE_ENTRY_DECODED {
            let len = st.slots[idx].pcm.len();
            if len > 0 && dst.len() >= len {
                st.lru_touch(idx);
                dst[..len].copy_from_slice(&st.slots[idx].pcm);
                return len;
            }
        }
    }
    0
}

#[inline]
pub fn wave_async_record_cache_hit() {
    let mut st = state_lock().lock();
    st.cache_hits = st.cache_hits.saturating_add(1);
}

#[inline]
pub fn wave_async_record_deferred_play() {
    let mut st = state_lock().lock();
    st.deferred_plays = st.deferred_plays.saturating_add(1);
}

#[inline]
pub fn wave_async_snapshot() -> WaveTelemetrySnapshot {
    state_lock().lock().snapshot()
}

/// Restore selected telemetry counters (used by `WaveAsync.SelfCheck` to keep session totals clean).
#[inline]
pub fn wave_async_restore_telemetry(decoded: u64, decoded_bytes: u64, plain_seen: u64, evicted: u64) {
    let mut st = state_lock().lock();
    st.decoded = decoded;
    st.decoded_bytes = decoded_bytes;
    st.plain_seen = plain_seen;
    st.evicted = evicted;
}

/// Override max cache bytes for deterministic LRU eviction testing (clamped to `<= WAVE_MAX_CACHE_BYTES`).
pub fn wave_async_set_max_cache_bytes_for_test(max_bytes: u64) {
    let mut st = state_lock().lock();
    st.max_cache_bytes = max_bytes.min(WAVE_MAX_CACHE_BYTES);
}

#[cfg(test)]
pub fn reset_for_test() {
    *state_lock().lock() = WaveAsyncState::new();
}

// ===========================================================================
// Unit Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use cx_core::alloy::async_jobs::{
        WAVE_HEADER_BYTES, WAVE_PREP_IN_FLIGHT, WAVE_PREP_PLAIN, WAVE_PREP_READY,
        wave_pack_resref_key, wave_write_riff_header,
    };

    use crate::platform::image::ImageIdentity;
    use crate::runtime::hooks::FunchookApi;
    use crate::runtime::log::NullLogSink;
    use crate::runtime::service::{HostRuntime, RustService};

    fn test_runtime() -> HostRuntime {
        let id = ImageIdentity {
            key: alloc::string::String::from(if cfg!(target_os = "windows") {
                "29431F05E0F2461A8BECCFC9E80D8F271"
            } else {
                "3e2500a82e0c32008d24c3e74bbff3021da5e1b7"
            }),
            image_lo: 0x0040_0000,
            image_hi: 0x0400_0000,
            pe_stamp: 0x68E4_08BC,
            base: 0x0040_0000,
        };
        HostRuntime::with_sources(
            &[(
                "builds/test.tsv",
                "name\t8193.37-17\nlinux\t3e2500a82e0c32008d24c3e74bbff3021da5e1b7\nwindows\t29431F05E0F2461A8BECCFC9E80D8F271\n",
            )],
            id,
            FunchookApi::default(),
        )
    }

    fn make_wav(pcm_len: usize) -> Vec<u8> {
        let mut buf = vec![0x5Au8; (WAVE_HEADER_BYTES as usize) + pcm_len];
        assert!(wave_write_riff_header(&mut buf, pcm_len as u32, 2, 44100));
        buf
    }

    #[test]
    fn wave_async_service_lru_eviction_priority_and_module_edge() {
        reset_for_test();
        let mut rt = test_runtime();
        let mut svc = WaveAsyncRustService;
        let mut svcs: [&mut dyn RustService; 1] = [&mut svc];
        assert_eq!(rt.init_services(&mut svcs, &NullLogSink), 1);
        assert!(wave_async_is_armed());

        // Cap cache to 300 bytes so 3x 146-byte waves force deterministic LRU eviction.
        wave_async_set_max_cache_bytes_for_test(300);
        let generation = wave_async_sync_edge(1);

        let ka = wave_pack_resref_key(b"wave_a");
        let kb = wave_pack_resref_key(b"wave_b");
        let kc = wave_pack_resref_key(b"wave_c");

        // Probe -> Enqueue -> Urgent upgrade -> Dequeue (urgent first!)
        let pa = wave_async_probe(ka.lo, ka.hi, false);
        assert_eq!(pa.prep_state, WAVE_PREP_IN_FLIGHT);
        assert_eq!(pa.need_locate, 1);
        assert!(wave_async_enqueue(
            ka.lo, ka.hi, generation, false, 1, 7, 100, 50, 50, false, 4, b"a.bif"
        ));
        let pb = wave_async_probe(kb.lo, kb.hi, true);
        assert_eq!(pb.need_locate, 1);
        assert!(wave_async_enqueue(
            kb.lo, kb.hi, generation, true, 2, 8, 200, 60, 60, false, 4, b"b.hak"
        ));

        // Path too small leaves job queued
        let mut tiny = [0u8; 2];
        let small = wave_async_dequeue(&mut tiny);
        assert_eq!(small.found, WAVE_DEQUEUE_PATH_TOO_SMALL);
        assert_eq!(small.path_len, 5);

        // Urgent job B dequeues before prefetch job A
        let mut pbuf = [0u8; 32];
        let j1 = wave_async_dequeue(&mut pbuf);
        assert_eq!(j1.found, 1);
        assert_eq!((j1.key_lo, j1.key_hi), (kb.lo, kb.hi));
        assert_eq!(&pbuf[..j1.path_len as usize], b"b.hak");

        let j2 = wave_async_dequeue(&mut pbuf);
        assert_eq!(j2.found, 1);
        assert_eq!((j2.key_lo, j2.key_hi), (ka.lo, ka.hi));

        // Store A (146 B) and B (146 B) -> total 292 B <= 300 B
        let wa = make_wav(100);
        let wb = make_wav(100);
        let wc = make_wav(100);
        assert!(wave_async_store_decoded(ka.lo, ka.hi, &wa, generation, false));
        assert!(wave_async_store_decoded(kb.lo, kb.hi, &wb, generation, false));
        assert_eq!(wave_async_snapshot().cached_bytes, 292);

        // Touch A so B becomes least-recently-used; storing C evicts B and retains A + C.
        assert_eq!(wave_async_lookup_len(ka.lo, ka.hi), 146);
        assert!(wave_async_store_decoded(kc.lo, kc.hi, &wc, generation, false));
        assert_eq!(wave_async_lookup_len(kb.lo, kb.hi), 0);
        assert_eq!(wave_async_lookup_len(ka.lo, ka.hi), 146);
        assert_eq!(wave_async_lookup_len(kc.lo, kc.hi), 146);
        assert_eq!(wave_async_snapshot().evicted, 1);
        assert_eq!(wave_async_snapshot().cached_bytes, 292);

        // Copy cached PCM directly into destination
        let mut copy = vec![0u8; 146];
        assert_eq!(wave_async_copy_cached(ka.lo, ka.hi, &mut copy), 146);
        assert_eq!(copy, wa);

        // Plain entry is reported as Plain and does not overwrite Decoded
        let kp = wave_pack_resref_key(b"plain_x");
        wave_async_mark_plain(kp.lo, kp.hi, generation);
        assert_eq!(wave_async_probe(kp.lo, kp.hi, false).prep_state, WAVE_PREP_PLAIN);
        assert_eq!(wave_async_probe(ka.lo, ka.hi, false).prep_state, WAVE_PREP_READY);

        // ModuleEdge wipes cache & bumps gen
        let gen2 = wave_async_module_edge(2);
        assert_ne!(gen2, generation);
        assert_eq!(wave_async_lookup_len(ka.lo, ka.hi), 0);
        assert_eq!(wave_async_snapshot().cached_bytes, 0);

        reset_for_test();
    }
}
