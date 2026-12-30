//! Pure-Rust lifetime owner for `OwnedTextures`, `DdsReader.Formats`, and `VkTextures` CPU
//! residency tables (Phase 19 Slice 4).
//!
//! All mutable runtime state lives inside a single `LazyGlobal<SpinMutex<OwnedTexHostState>>`
//! owner (zero loose top-level mutable statics; `tools/gates/rust-statics.sh` clean).
//!
//! Eliminates C# `Dictionary`/`HashSet`/`List` churn on render-thread upload/draw/retire/evict
//! paths via cache-friendly flat open-addressed tables (`FlatMap`) and pre-allocated reusable
//! scratch vectors.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use cx_core::alloy::db::stand_in::{STAND_INS, StandIn};
use cx_core::alloy::tex_owned::{
    BORROW_FUNNEL, BORROW_KINDS, BORROW_PRE_CONTEXT, CELL_MASK, DEFER_RING_LEN, DdsInfoPod,
    MAX_WARM_CELLS, OwnedCensusSnap, OwnedDrainCountsOut, OwnedDrawOut,
    OwnedDropHandlesCountsOut, OwnedFilterRetireOut, OwnedIndexEntryPod, OwnedReplaceOut,
    OwnedResEntryPod, OwnedStatsSnap, OwnedTexMetaPod, OwnedTexStatPod, OwnedTransSnap,
    VK_FIRST_NAME, VkEvictCandidatePod, VkSamplerDescPod, VkTexEntryMetaPod, VkTexStatsSnap,
    borrow_kind_index, budget_clamp_bytes, budget_on_discard, budget_on_mark_idle,
    budget_on_replace, budget_on_unidle, budget_should_log_high_water, census_should_settle,
    dds_admitted_mask, evict_should_continue, owned_defer_ring_slots, owned_retire_action,
    plt_reclear_step, transcode_on_fail, validate_warm_cells, vk_evict_eligible, vk_is_world_name,
    vk_next_name,
};

use super::kept_texels::KeptTexels;
use crate::platform::sync::{LazyGlobal, SpinMutex};

// ===========================================================================
// 1. Zero-Alloc-On-Probe Open-Addressed FlatMap (Safe Rust, #![no_std]+alloc)
// ===========================================================================

const SLOT_EMPTY: u8 = 0;
const SLOT_OCCUPIED: u8 = 1;
const SLOT_TOMBSTONE: u8 = 2;

trait FlatKey: Copy + Eq {
    fn hash64(self) -> u64;
}

impl FlatKey for u64 {
    #[inline]
    fn hash64(self) -> u64 {
        let mut x = self.wrapping_add(0x9E37_79B9_7F4A_7C15);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ (x >> 31)
    }
}

impl FlatKey for u32 {
    #[inline]
    fn hash64(self) -> u64 {
        (self as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 16
    }
}

impl FlatKey for i32 {
    #[inline]
    fn hash64(self) -> u64 {
        (self as u32).hash64()
    }
}

impl FlatKey for usize {
    #[inline]
    fn hash64(self) -> u64 {
        (self as u64).hash64()
    }
}

#[derive(Clone, Copy)]
struct FlatSlot<K: Copy, V: Copy> {
    state: u8,
    key: K,
    val: V,
}

struct FlatMap<K: FlatKey + Default, V: Copy + Default> {
    slots: Vec<FlatSlot<K, V>>,
    len: usize,
    tombstones: usize,
}

impl<K: FlatKey + Default, V: Copy + Default> FlatMap<K, V> {
    fn with_capacity(min_cap: usize) -> Self {
        let cap = min_cap.max(16).next_power_of_two();
        Self {
            slots: vec![
                FlatSlot {
                    state: SLOT_EMPTY,
                    key: K::default(),
                    val: V::default(),
                };
                cap
            ],
            len: 0,
            tombstones: 0,
        }
    }

    #[inline]
    fn len(&self) -> usize {
        self.len
    }

    #[inline]
    fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn clear(&mut self) {
        if self.len == 0 && self.tombstones == 0 {
            return;
        }
        for s in &mut self.slots {
            s.state = SLOT_EMPTY;
        }
        self.len = 0;
        self.tombstones = 0;
    }

    fn rehash(&mut self, new_cap: usize) {
        let cap = new_cap.max(16).next_power_of_two();
        let mask = cap - 1;
        let mut next = vec![
            FlatSlot {
                state: SLOT_EMPTY,
                key: K::default(),
                val: V::default(),
            };
            cap
        ];
        for s in &self.slots {
            if s.state != SLOT_OCCUPIED {
                continue;
            }
            let mut idx = (s.key.hash64() as usize) & mask;
            while next[idx].state == SLOT_OCCUPIED {
                idx = (idx + 1) & mask;
            }
            next[idx] = *s;
        }
        self.slots = next;
        self.tombstones = 0;
    }

    #[inline]
    fn maybe_grow(&mut self) {
        let cap = self.slots.len();
        // Keep load + tombstones <= 62.5% so probe chains stay tiny.
        if (self.len + self.tombstones + 1) * 8 >= cap * 5 {
            let target = if self.len * 4 >= cap { cap * 2 } else { cap };
            self.rehash(target);
        }
    }

    #[inline]
    fn find_slot(&self, key: K) -> Option<usize> {
        if self.len == 0 {
            return None;
        }
        let mask = self.slots.len() - 1;
        let mut idx = (key.hash64() as usize) & mask;
        loop {
            let s = &self.slots[idx];
            if s.state == SLOT_EMPTY {
                return None;
            }
            if s.state == SLOT_OCCUPIED && s.key == key {
                return Some(idx);
            }
            idx = (idx + 1) & mask;
        }
    }

    #[inline]
    fn get(&self, key: K) -> Option<&V> {
        self.find_slot(key).map(|i| &self.slots[i].val)
    }

    #[inline]
    fn get_mut(&mut self, key: K) -> Option<&mut V> {
        self.find_slot(key).map(|i| &mut self.slots[i].val)
    }

    #[inline]
    fn contains_key(&self, key: K) -> bool {
        self.find_slot(key).is_some()
    }

    /// Inserts `(key, val)`. Returns previous value if `key` was already present.
    fn insert(&mut self, key: K, val: V) -> Option<V> {
        self.maybe_grow();
        let mask = self.slots.len() - 1;
        let mut idx = (key.hash64() as usize) & mask;
        let mut first_tomb: Option<usize> = None;
        loop {
            let st = self.slots[idx].state;
            if st == SLOT_EMPTY {
                let dst = first_tomb.unwrap_or(idx);
                if first_tomb.is_some() {
                    self.tombstones -= 1;
                }
                self.slots[dst] = FlatSlot {
                    state: SLOT_OCCUPIED,
                    key,
                    val,
                };
                self.len += 1;
                return None;
            }
            if st == SLOT_TOMBSTONE {
                if first_tomb.is_none() {
                    first_tomb = Some(idx);
                }
            } else if self.slots[idx].key == key {
                let prev = self.slots[idx].val;
                self.slots[idx].val = val;
                return Some(prev);
            }
            idx = (idx + 1) & mask;
        }
    }

    fn remove(&mut self, key: K) -> Option<V> {
        let idx = self.find_slot(key)?;
        let prev = self.slots[idx].val;
        self.slots[idx].state = SLOT_TOMBSTONE;
        self.len -= 1;
        self.tombstones += 1;
        Some(prev)
    }

    fn iter(&self) -> impl Iterator<Item = (K, V)> + '_ {
        self.slots
            .iter()
            .filter(|s| s.state == SLOT_OCCUPIED)
            .map(|s| (s.key, s.val))
    }
}

// ===========================================================================
// 2. Host State Sub-Structures
// ===========================================================================

#[derive(Clone, Copy, Default)]
struct ResEntry {
    owned: u32,
    bytes: i64,
    generation: u32,
    idle: i32,
}

struct OwnedState {
    armed: bool,
    single: bool,
    bcn: bool,
    bcn_wanted: bool,
    bcn_fails: i32,
    trans_budget: i32,
    tex_delete: i32,
    _handle_drop: bool,
    delete_noted: bool,
    budget_override_bytes: i64,
    budget_cfg_mb: i32,

    res: FlatMap<u64, ResEntry>,
    index: FlatMap<i32, u64>,
    owned: FlatMap<u32, ()>,
    borrowed: FlatMap<i32, ()>,
    engine_held: FlatMap<u32, ()>,
    stats: FlatMap<u32, OwnedTexStatPod>,
    meta: FlatMap<u64, OwnedTexMetaPod>,
    in_flight: FlatMap<u64, i32>,

    pending: Vec<u32>,
    pending_handles: FlatMap<u32, ()>,
    pending_forget: FlatMap<u32, ()>,
    pending_marked: bool,
    deferred: [Vec<u32>; DEFER_RING_LEN],
    vk_forget_pending: Vec<u32>,
    vk_forget_deferred: [Vec<u32>; DEFER_RING_LEN],
    drain_seq: u64,

    // Borrow ledger
    borrow_why: FlatMap<i32, u8>,
    borrow_count: [i64; BORROW_KINDS],
    borrow_pre_ctx: i32,
    borrow_refreshed: bool,
    borrow_max_tex: i32,
    borrow_empty: i64,
    borrow_cutout_chains: i64,

    // Stand-in texture names, by `StandIn`
    stand_ins: [u32; STAND_INS],

    // Budget & counters
    total_bytes: i64,
    peak_bytes: i64,
    logged_peak_bytes: i64,
    idle_bytes: i64,
    uploads: i32,
    reuploads: i32,
    peak_count: i32,
    retired: i64,
    drip_frame: i32,
    evict_due: bool,
    flush_all: bool,
    cache_hits: i64,
    cache_misses: i64,
    cache_evicted: i64,
    cache_kept: i64,
    cache_flushes: i64,
    index_stale: i64,
    single_uploads: i64,
    dds_fmt_uploads: i64,
    dds_fmt_failed: i64,

    // PLT hold counters
    plt_forced: i64,
    plt_diag_left: i32,

    // Transcode counters
    trans_n: i32,
    trans_pixel_bytes: i64,
    trans_ctx: i32,
    trans_done: i64,
    trans_dropped: i64,
    trans_stale: i64,
    trans_failed: i64,

    // Area upload census
    census: OwnedCensusSnap,

    // Reusable scratch buffers (zero allocations on steady-state Drain/Evict/DropDeadHandles)
    scratch_ref_keys: FlatMap<u64, ()>,
    scratch_unidle: Vec<u64>,
    scratch_evict: Vec<(i32, u64, ResEntry)>,
    scratch_due: Vec<u32>,
    scratch_due_vk: Vec<u32>,
    scratch_drop_pending: Vec<u32>,
    scratch_drop_handles: Vec<u32>,
    scratch_drop_forget: Vec<u32>,
}

impl OwnedState {
    fn new() -> Self {
        Self {
            armed: false,
            single: true,
            bcn: false,
            bcn_wanted: false,
            bcn_fails: 0,
            trans_budget: 1,
            tex_delete: -1,
            _handle_drop: true,
            delete_noted: false,
            budget_override_bytes: -1,
            budget_cfg_mb: -1,

            res: FlatMap::with_capacity(2048),
            index: FlatMap::with_capacity(2048),
            owned: FlatMap::with_capacity(2048),
            borrowed: FlatMap::with_capacity(256),
            engine_held: FlatMap::with_capacity(2048),
            stats: FlatMap::with_capacity(2048),
            meta: FlatMap::with_capacity(2048),
            in_flight: FlatMap::with_capacity(256),

            pending: Vec::with_capacity(1024),
            pending_handles: FlatMap::with_capacity(256),
            pending_forget: FlatMap::with_capacity(256),
            pending_marked: false,
            deferred: [
                Vec::with_capacity(256),
                Vec::with_capacity(256),
                Vec::with_capacity(256),
                Vec::with_capacity(256),
            ],
            vk_forget_pending: Vec::with_capacity(256),
            vk_forget_deferred: [
                Vec::with_capacity(128),
                Vec::with_capacity(128),
                Vec::with_capacity(128),
                Vec::with_capacity(128),
            ],
            drain_seq: 0,

            borrow_why: FlatMap::with_capacity(256),
            borrow_count: [0; BORROW_KINDS],
            borrow_pre_ctx: 0,
            borrow_refreshed: false,
            borrow_max_tex: 0,
            borrow_empty: 0,
            borrow_cutout_chains: 0,

            stand_ins: [0; STAND_INS],

            total_bytes: 0,
            peak_bytes: 0,
            logged_peak_bytes: 0,
            idle_bytes: 0,
            uploads: 0,
            reuploads: 0,
            peak_count: 0,
            retired: 0,
            drip_frame: 0,
            evict_due: false,
            flush_all: false,
            cache_hits: 0,
            cache_misses: 0,
            cache_evicted: 0,
            cache_kept: 0,
            cache_flushes: 0,
            index_stale: 0,
            single_uploads: 0,
            dds_fmt_uploads: 0,
            dds_fmt_failed: 0,

            plt_forced: 0,
            plt_diag_left: 8,

            trans_n: 0,
            trans_pixel_bytes: 0,
            trans_ctx: 0,
            trans_done: 0,
            trans_dropped: 0,
            trans_stale: 0,
            trans_failed: 0,

            census: OwnedCensusSnap::default(),

            scratch_ref_keys: FlatMap::with_capacity(2048),
            scratch_unidle: Vec::with_capacity(128),
            scratch_evict: Vec::with_capacity(256),
            scratch_due: Vec::with_capacity(256),
            scratch_due_vk: Vec::with_capacity(128),
            scratch_drop_pending: Vec::with_capacity(256),
            scratch_drop_handles: Vec::with_capacity(256),
            scratch_drop_forget: Vec::with_capacity(128),
        }
    }

    fn forget_borrow(&mut self, tid: i32) {
        self.borrowed.remove(tid);
        self.borrow_why.remove(tid);
    }

    fn discard_entry(&mut self, e: ResEntry) {
        if e.owned == 0 {
            return;
        }
        self.owned.remove(e.owned);
        self.stats.remove(e.owned);
        if self.engine_held.contains_key(e.owned) {
            self.pending_handles.insert(e.owned, ());
        } else {
            self.pending.push(e.owned);
            self.pending_marked = false;
        }
        let next = budget_on_discard(
            self.total_bytes,
            self.peak_bytes,
            self.idle_bytes,
            e.bytes,
            e.idle != 0,
        );
        self.total_bytes = next.total_bytes;
        self.peak_bytes = next.peak_bytes;
        self.idle_bytes = next.idle_bytes;
    }

    fn replace(
        &mut self,
        key: u64,
        etid: i32,
        owned: u32,
        bytes: i64,
        preserve_idle: bool,
    ) -> OwnedReplaceOut {
        let clamped_bytes = budget_clamp_bytes(bytes);
        let mut generation: u32 = 0;
        let mut idle: i32 = 0;
        let mut old_owned: u32 = 0;
        let mut had_old: u8 = 0;

        if let Some(old) = self.res.get(key).copied() {
            had_old = 1;
            old_owned = old.owned;
            generation = old.generation.wrapping_add(1);
            if preserve_idle {
                idle = old.idle;
            }
            // Discard old name (handles owned/stats/pending, without double-charging budget).
            if old.owned != 0 {
                self.owned.remove(old.owned);
                self.stats.remove(old.owned);
                if self.engine_held.contains_key(old.owned) {
                    self.pending_handles.insert(old.owned, ());
                } else {
                    self.pending.push(old.owned);
                    self.pending_marked = false;
                }
            }
            let next = budget_on_replace(
                self.total_bytes,
                self.peak_bytes,
                self.idle_bytes,
                true,
                old.bytes,
                old.idle != 0,
                clamped_bytes,
                preserve_idle,
            );
            self.total_bytes = next.total_bytes;
            self.peak_bytes = next.peak_bytes;
            self.idle_bytes = next.idle_bytes;
            self.reuploads = self.reuploads.saturating_add(1);
        } else {
            let next = budget_on_replace(
                self.total_bytes,
                self.peak_bytes,
                self.idle_bytes,
                false,
                0,
                false,
                clamped_bytes,
                false,
            );
            self.total_bytes = next.total_bytes;
            self.peak_bytes = next.peak_bytes;
            self.idle_bytes = next.idle_bytes;
        }

        self.res.insert(
            key,
            ResEntry {
                owned,
                bytes: clamped_bytes,
                generation,
                idle,
            },
        );
        self.evict_due = true;
        self.owned.insert(owned, ());
        if !preserve_idle || idle == 0 {
            self.index.insert(etid, key);
            self.forget_borrow(etid);
        }
        self.uploads = self.uploads.saturating_add(1);
        let res_count = self.res.len() as i32;
        if res_count > self.peak_count {
            self.peak_count = res_count;
        }
        OwnedReplaceOut {
            old_owned,
            new_gen: generation,
            new_idle: idle,
            had_old,
            swapped: had_old,
            _pad0: 0,
            _pad1: 0,
        }
    }

    fn draw(&mut self, engine_tid: i32) -> OwnedDrawOut {
        if !self.armed || engine_tid <= 0 {
            return OwnedDrawOut {
                tex_id: engine_tid,
                borrowed_new: 0,
                borrow_kind: BORROW_FUNNEL,
                _pad0: 0,
                _pad1: 0,
            };
        }
        if let Some(&key) = self.index.get(engine_tid) {
            if let Some(e) = self.res.get(key) {
                return OwnedDrawOut {
                    tex_id: e.owned as i32,
                    borrowed_new: 0,
                    borrow_kind: BORROW_FUNNEL,
                    _pad0: 0,
                    _pad1: 0,
                };
            }
        }
        let is_new = self.borrowed.insert(engine_tid, ()).is_none();
        if is_new {
            let kind = self.borrow_why.get(engine_tid).copied().unwrap_or(BORROW_FUNNEL);
            let idx = borrow_kind_index(kind);
            self.borrow_count[idx] = self.borrow_count[idx].saturating_add(1);
            return OwnedDrawOut {
                tex_id: engine_tid,
                borrowed_new: 1,
                borrow_kind: idx as u8,
                _pad0: 0,
                _pad1: 0,
            };
        }
        OwnedDrawOut {
            tex_id: engine_tid,
            borrowed_new: 0,
            borrow_kind: BORROW_FUNNEL,
            _pad0: 0,
            _pad1: 0,
        }
    }

    fn filter_retire(
        &mut self,
        names: &[u32],
        on_vulkan: bool,
        out_pass: Option<&mut [u32]>,
        out_scrub: Option<&mut [u32]>,
    ) -> OwnedFilterRetireOut {
        let mut kept: u32 = 0;
        let mut pass_n: u32 = 0;
        let mut pass_slice = out_pass;
        let mut scrub_slice = out_scrub;
        let mut scrub_n: usize = 0;

        for &name in names {
            let was_held = self.engine_held.remove(name).is_some();
            let ours = self.owned.contains_key(name);
            let idx_key = self.index.get(name as i32).copied();
            let res_entry = idx_key.and_then(|k| self.res.get(k).copied());
            let act = owned_retire_action(
                true,
                ours,
                was_held,
                idx_key.is_some(),
                res_entry.is_some(),
                res_entry.map(|e| e.idle != 0).unwrap_or(false),
                res_entry.map(|e| e.owned == name).unwrap_or(false),
                on_vulkan,
            );
            if act.keep_name != 0 {
                kept += 1;
                self.cache_kept = self.cache_kept.saturating_add(1);
                if let Some(ref mut sc) = scrub_slice {
                    if scrub_n < sc.len() {
                        sc[scrub_n] = name;
                        scrub_n += 1;
                    }
                }
            } else {
                if let Some(ref mut ps) = pass_slice {
                    if (pass_n as usize) < ps.len() {
                        ps[pass_n as usize] = name;
                    }
                }
                pass_n += 1;
                self.forget_borrow(name as i32);
                if act.queue_vk_forget != 0 {
                    self.vk_forget_pending.push(name);
                }
            }
            let Some(key) = idx_key else { continue };
            self.index.remove(name as i32);
            self.retired = self.retired.saturating_add(1);
            if act.mark_idle != 0 {
                if let Some(e) = res_entry {
                    let stamp = if self.drip_frame > 1 { self.drip_frame } else { 1 };
                    self.res.insert(
                        key,
                        ResEntry {
                            owned: e.owned,
                            bytes: e.bytes,
                            generation: e.generation,
                            idle: stamp,
                        },
                    );
                    self.idle_bytes = budget_on_mark_idle(
                        self.total_bytes,
                        self.peak_bytes,
                        self.idle_bytes,
                        e.bytes,
                    );
                    self.pending_handles.insert(e.owned, ());
                    self.evict_due = true;
                }
            }
        }
        OwnedFilterRetireOut {
            kept,
            pass_count: pass_n,
        }
    }

    fn retire(&mut self, names: &[u32], on_vulkan: bool) {
        for &name in names {
            let was_held = self.engine_held.remove(name).is_some();
            self.forget_borrow(name as i32);
            let idx_key = self.index.remove(name as i32);
            let Some(key) = idx_key else {
                if was_held && on_vulkan {
                    self.vk_forget_pending.push(name);
                }
                continue;
            };
            self.retired = self.retired.saturating_add(1);
            let Some(e) = self.res.remove(key) else {
                if was_held && on_vulkan {
                    self.vk_forget_pending.push(name);
                }
                continue;
            };
            let act = owned_retire_action(
                false,
                e.owned == name,
                was_held,
                true,
                true,
                e.idle != 0,
                e.owned == name,
                on_vulkan,
            );
            if act.forget_only != 0 {
                self.owned.remove(e.owned);
                self.stats.remove(e.owned);
                let next = budget_on_discard(
                    self.total_bytes,
                    self.peak_bytes,
                    self.idle_bytes,
                    e.bytes,
                    e.idle != 0,
                );
                self.total_bytes = next.total_bytes;
                self.peak_bytes = next.peak_bytes;
                self.idle_bytes = next.idle_bytes;
                self.pending_forget.insert(e.owned, ());
                if act.queue_vk_forget != 0 {
                    self.vk_forget_pending.push(e.owned);
                }
            } else {
                if was_held && on_vulkan {
                    self.vk_forget_pending.push(name);
                }
                self.discard_entry(e);
            }
        }
    }

    fn evict(&mut self, external_budget: i64) -> u32 {
        self.evict_due = false;
        let all = self.flush_all;
        self.flush_all = false;
        let eff_budget = if all {
            0
        } else if self.budget_override_bytes >= 0 {
            self.budget_override_bytes
        } else {
            external_budget
        };
        if !all && (eff_budget <= 0 || self.total_bytes <= eff_budget) {
            return 0;
        }

        // Reuse scratch tables (zero heap allocations after first pass).
        self.scratch_ref_keys.clear();
        for (_, k) in self.index.iter() {
            self.scratch_ref_keys.insert(k, ());
        }
        self.scratch_unidle.clear();
        self.scratch_evict.clear();
        for (k, e) in self.res.iter() {
            if e.idle == 0 {
                continue;
            }
            if self.scratch_ref_keys.contains_key(k) {
                self.idle_bytes = budget_on_unidle(
                    self.total_bytes,
                    self.peak_bytes,
                    self.idle_bytes,
                    e.bytes,
                );
                self.pending_handles.remove(e.owned);
                self.scratch_unidle.push(k);
            } else {
                self.scratch_evict.push((e.idle, k, e));
            }
        }
        for i in 0..self.scratch_unidle.len() {
            let k = self.scratch_unidle[i];
            if let Some(e) = self.res.get_mut(k) {
                e.idle = 0;
            }
        }
        self.scratch_unidle.clear();

        // Sort oldest idle first.
        self.scratch_evict.sort_unstable_by_key(|a| a.0);

        let mut evicted: u32 = 0;
        let total_cands = self.scratch_evict.len();
        for idx in 0..total_cands {
            let remaining = total_cands - idx;
            if !evict_should_continue(all, self.total_bytes, eff_budget, remaining) {
                break;
            }
            let (_, k, e) = self.scratch_evict[idx];
            self.res.remove(k);
            self.meta.remove(k & !CELL_MASK);
            self.discard_entry(e);
            evicted += 1;
        }
        self.scratch_evict.clear();
        self.cache_evicted = self.cache_evicted.saturating_add(evicted as i64);
        evicted
    }

    fn prepare_drop_dead_handles(&mut self) -> OwnedDropHandlesCountsOut {
        if self.pending_forget.is_empty() && self.pending_handles.is_empty() && self.pending_marked
        {
            return OwnedDropHandlesCountsOut::default();
        }
        self.scratch_drop_pending.clear();
        self.scratch_drop_pending.extend_from_slice(&self.pending);

        self.scratch_drop_forget.clear();
        for (f, _) in self.pending_forget.iter() {
            self.scratch_drop_forget.push(f);
        }
        for &f in &self.scratch_drop_forget {
            self.pending_handles.insert(f, ());
        }
        self.scratch_drop_handles.clear();
        for (h, _) in self.pending_handles.iter() {
            self.scratch_drop_handles.push(h);
        }

        self.pending_forget.clear();
        self.pending_handles.clear();
        self.pending_marked = true;

        OwnedDropHandlesCountsOut {
            pending_count: self.scratch_drop_pending.len() as u32,
            handles_count: self.scratch_drop_handles.len() as u32,
            forget_count: self.scratch_drop_forget.len() as u32,
            any: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    }

    fn drain_advance(&mut self) -> OwnedDrainCountsOut {
        let slots = owned_defer_ring_slots(self.drain_seq);
        self.drain_seq = self.drain_seq.wrapping_add(1);
        let w_slot = slots.write_slot as usize;
        let d_slot = slots.due_slot as usize;

        if !self.pending.is_empty() {
            self.deferred[w_slot].extend_from_slice(&self.pending);
            self.pending.clear();
        }
        if !self.vk_forget_pending.is_empty() {
            self.vk_forget_deferred[w_slot].extend_from_slice(&self.vk_forget_pending);
            self.vk_forget_pending.clear();
        }

        self.scratch_due.clear();
        if !self.deferred[d_slot].is_empty() {
            self.scratch_due.extend_from_slice(&self.deferred[d_slot]);
            self.deferred[d_slot].clear();
        }
        // Forget index/borrow entries for every due owned name immediately.
        for i in 0..self.scratch_due.len() {
            let name = self.scratch_due[i];
            self.index.remove(name as i32);
            self.forget_borrow(name as i32);
        }

        self.scratch_due_vk.clear();
        if !self.vk_forget_deferred[d_slot].is_empty() {
            self.scratch_due_vk
                .extend_from_slice(&self.vk_forget_deferred[d_slot]);
            self.vk_forget_deferred[d_slot].clear();
        }

        let due_count = self.scratch_due.len() as u32;
        let due_vk_count = self.scratch_due_vk.len() as u32;
        OwnedDrainCountsOut {
            due_count,
            due_vk_count,
            evicted_count: 0,
            had_work: if due_count > 0 || due_vk_count > 0 { 1 } else { 0 },
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    }

    fn context_lost(&mut self) {
        self.res.clear();
        self.index.clear();
        self.owned.clear();
        self.borrowed.clear();
        self.borrow_why.clear();
        self.borrow_count = [0; BORROW_KINDS];
        self.borrow_pre_ctx = 0;
        self.borrow_refreshed = false;
        self.borrow_max_tex = 0;
        self.borrow_empty = 0;
        self.borrow_cutout_chains = 0;
        self.pending.clear();
        self.pending_forget.clear();
        self.pending_handles.clear();
        self.pending_marked = false;
        for d in &mut self.deferred {
            d.clear();
        }
        self.vk_forget_pending.clear();
        for d in &mut self.vk_forget_deferred {
            d.clear();
        }
        self.trans_ctx = self.trans_ctx.wrapping_add(1);
        self.stats.clear();
        self.meta.clear();
        self.in_flight.clear();
        self.engine_held.clear();
        self.total_bytes = 0;
        self.idle_bytes = 0;
        self.evict_due = false;
        self.drip_frame = 0;
        self.stand_ins = [0; STAND_INS];
        self.census = OwnedCensusSnap::default();
        self.bcn_fails = 0;
        self.bcn = self.bcn_wanted && self.armed;
    }

    fn stats_snap(&self) -> OwnedStatsSnap {
        OwnedStatsSnap {
            total_bytes: self.total_bytes,
            peak_bytes: self.peak_bytes,
            idle_bytes: self.idle_bytes,
            retired: self.retired,
            cache_hits: self.cache_hits,
            cache_misses: self.cache_misses,
            cache_evicted: self.cache_evicted,
            cache_kept: self.cache_kept,
            cache_flushes: self.cache_flushes,
            index_stale: self.index_stale,
            single_uploads: self.single_uploads,
            dds_fmt_uploads: self.dds_fmt_uploads,
            dds_fmt_failed: self.dds_fmt_failed,
            plt_forced: self.plt_forced,
            empty_count: self.borrow_empty,
            cutout_chains: self.borrow_cutout_chains,
            uploads: self.uploads,
            reuploads: self.reuploads,
            peak_count: self.peak_count,
            res_count: self.res.len() as i32,
            borrowed_count: self.borrowed.len() as i32,
            meta_count: self.meta.len() as i32,
            drip_frame: self.drip_frame,
            pre_ctx: self.borrow_pre_ctx,
        }
    }
}

struct DdsAnswersState {
    answers: FlatMap<usize, DdsInfoPod>,
    probed_mask: i32,
    beyond: i64,
    beyond_refused: i64,
}

impl DdsAnswersState {
    fn new() -> Self {
        Self {
            answers: FlatMap::with_capacity(512),
            probed_mask: -1,
            beyond: 0,
            beyond_refused: 0,
        }
    }
}

struct VkTexHostState {
    next_name: u32,
    by_name: FlatMap<u32, VkTexEntryMetaPod>,
    refs: FlatMap<u32, i32>,
    parked: Vec<u32>,
    texels: KeptTexels,
    mirrored: i64,
    refused: i64,
    evictions: i64,
    generation: i64,
    mutate_gen: i64,
    world_mutate_gen: i64,
    evict_sort_scratch: Vec<(i64, VkEvictCandidatePod)>,
    evict_scratch: Vec<VkEvictCandidatePod>,
}

impl VkTexHostState {
    fn new() -> Self {
        Self {
            next_name: VK_FIRST_NAME - 1,
            by_name: FlatMap::with_capacity(2048),
            refs: FlatMap::with_capacity(2048),
            parked: Vec::with_capacity(128),
            texels: KeptTexels::new(),
            mirrored: 0,
            refused: 0,
            evictions: 0,
            generation: 0,
            mutate_gen: 0,
            world_mutate_gen: 0,
            evict_sort_scratch: Vec::with_capacity(256),
            evict_scratch: Vec::with_capacity(256),
        }
    }

    fn attach_device(&mut self) {
        self.by_name.clear();
        self.refs.clear();
        self.parked.clear();
        self.texels.clear();
        self.mirrored = 0;
        self.refused = 0;
        self.evictions = 0;
        self.generation = self.generation.wrapping_add(1);
        self.mutate_gen = self.mutate_gen.wrapping_add(1);
        self.world_mutate_gen = self.world_mutate_gen.wrapping_add(1);
    }

    fn next_name(&mut self) -> u32 {
        let next = vk_next_name(self.next_name);
        self.next_name = next;
        next
    }

    fn forget(&mut self, gl: u32) -> (bool, u32, u32) {
        let Some(e) = self.by_name.remove(gl) else {
            return (false, 0, 0);
        };
        self.texels.drop_of(gl);
        self.generation = self.generation.wrapping_add(1);
        self.mutate_gen = self.mutate_gen.wrapping_add(1);
        if vk_is_world_name(gl) {
            self.world_mutate_gen = self.world_mutate_gen.wrapping_add(1);
        }
        if e.image_id == 0 {
            if let Some(pos) = self.parked.iter().position(|&x| x == gl) {
                self.parked.remove(pos);
            }
            return (true, 0, 0);
        }
        let unbind_handle = e.handle;
        let next_refs = self.refs.get(e.image_id).copied().unwrap_or(0) - 1;
        if next_refs > 0 {
            self.refs.insert(e.image_id, next_refs);
            (true, unbind_handle, 0)
        } else {
            self.refs.remove(e.image_id);
            (true, unbind_handle, e.image_id)
        }
    }

    fn seat(&mut self, mut entry: VkTexEntryMetaPod, mutated: bool, count_mirrored: bool) {
        let img = entry.image_id;
        entry.wanted = 0;
        self.refs.insert(img, 1);
        self.generation = self.generation.wrapping_add(1);
        if mutated {
            self.mutate_gen = self.mutate_gen.wrapping_add(1);
            if vk_is_world_name(entry.gl) {
                self.world_mutate_gen = self.world_mutate_gen.wrapping_add(1);
            }
        }
        self.by_name.insert(entry.gl, entry);
        if count_mirrored {
            self.mirrored = self.mirrored.saturating_add(1);
        }
    }

    fn park(&mut self, mut entry: VkTexEntryMetaPod, count_refusal: bool, label: &[u8]) {
        self.texels.wait(entry.gl, entry.mips.max(0) as usize, label);
        entry.image_id = 0;
        entry.handle = 0;
        self.by_name.insert(entry.gl, entry);
        if !self.parked.contains(&entry.gl) {
            self.parked.push(entry.gl);
        }
        if count_refusal {
            self.refused = self.refused.saturating_add(1);
        }
        self.generation = self.generation.wrapping_add(1);
    }

    fn clone_entry(
        &mut self,
        src_gl: u32,
        dst_gl: u32,
        handle: u32,
        sampler_id: u32,
        sampler: VkSamplerDescPod,
    ) -> (bool, u32, u32) {
        let Some(src) = self.by_name.get(src_gl).copied() else {
            return (false, 0, 0);
        };
        if src.image_id == 0 {
            if let Some(s) = self.by_name.get_mut(src_gl) {
                s.wanted = 1;
            }
            return (false, 0, 0);
        }
        let (_, old_handle, old_img) = self.forget(dst_gl);
        let cloned = VkTexEntryMetaPod {
            bytes: src.bytes,
            drawn: i64::MIN,
            retry_at: 0,
            gl: dst_gl,
            image_id: src.image_id,
            handle,
            sampler_id,
            w: src.w,
            h: src.h,
            mips: src.mips,
            aniso: sampler.aniso,
            fmt: src.fmt,
            grey: src.grey,
            gen_mips: 0,
            wanted: 0,
            min: sampler.min,
            mag: sampler.mag,
            mip: sampler.mip,
            wrap_s: sampler.wrap_s,
            wrap_t: sampler.wrap_t,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
        };
        self.by_name.insert(dst_gl, cloned);
        self.generation = self.generation.wrapping_add(1);
        self.mutate_gen = self.mutate_gen.wrapping_add(1);
        if vk_is_world_name(dst_gl) {
            self.world_mutate_gen = self.world_mutate_gen.wrapping_add(1);
        }
        let next_refs = self.refs.get(src.image_id).copied().unwrap_or(0) + 1;
        self.refs.insert(src.image_id, next_refs);
        (true, old_handle, old_img)
    }

    fn select_evict(&mut self, bytes_needed: i64, idle_before: i64) -> usize {
        self.texels.left();
        self.evict_scratch.clear();
        self.evict_sort_scratch.clear();
        if bytes_needed <= 0 {
            return 0;
        }
        // Single O(N) pass collecting eligible entries into reusable scratch buffer (zero allocs).
        for (_, e) in self.by_name.iter() {
            let refc = if e.image_id != 0 {
                self.refs.get(e.image_id).copied().unwrap_or(0)
            } else {
                0
            };
            if vk_evict_eligible(e.image_id != 0, e.drawn, idle_before, refc) {
                self.evict_sort_scratch.push((
                    e.drawn,
                    VkEvictCandidatePod {
                        bytes: e.bytes,
                        readback_off: 0,
                        gl: e.gl,
                        image_id: e.image_id,
                        handle: e.handle,
                        w: e.w,
                        h: e.h,
                        mips: e.mips,
                        fmt: e.fmt,
                        grey: e.grey,
                        _pad0: 0,
                        _pad1: 0,
                        _pad2: 0,
                    },
                ));
            }
        }
        self.evict_sort_scratch.sort_unstable_by_key(|a| a.0);
        let mut freed: i64 = 0;
        for i in 0..self.evict_sort_scratch.len() {
            let cand = self.evict_sort_scratch[i].1;
            self.evict_scratch.push(cand);
            freed = freed.saturating_add(cand.bytes.max(0));
            if freed >= bytes_needed {
                break;
            }
        }
        self.evict_sort_scratch.clear();
        self.evict_scratch.len()
    }

    /// Whether every victim still is what was chosen: under its name, on its own image, which no other name shares.
    fn evict_intact(&self, victims: &[VkEvictCandidatePod]) -> bool {
        victims.iter().all(|v| {
            self.by_name.get(v.gl).is_some_and(|e| (e.image_id, e.handle) == (v.image_id, v.handle))
                && self.refs.get(v.image_id).copied() == Some(1)
        })
    }

    /// The change is told of once, by [`Self::evicted`], however many pieces the eviction came in.
    fn free_victims(&mut self, gls: &[u32], frame: i64) {
        self.texels.freed(gls);
        for &gl in gls {
            if let Some(e) = self.by_name.get_mut(gl) {
                if e.image_id != 0 {
                    self.refs.remove(e.image_id);
                }
                e.image_id = 0;
                e.handle = 0;
                e.gen_mips = 0;
                e.retry_at = frame;
                if !self.parked.contains(&gl) {
                    self.parked.push(gl);
                }
                self.evictions = self.evictions.saturating_add(1);
            }
        }
    }

    fn evicted(&mut self, freed: &[u32]) {
        self.texels.left();
        if !freed.is_empty() {
            self.generation = self.generation.wrapping_add(1);
            self.mutate_gen = self.mutate_gen.wrapping_add(1);
            if freed.iter().any(|&gl| vk_is_world_name(gl)) {
                self.world_mutate_gen = self.world_mutate_gen.wrapping_add(1);
            }
        }
    }

    fn stats_snap(&self) -> VkTexStatsSnap {
        VkTexStatsSnap {
            mirrored: self.mirrored,
            refused: self.refused,
            evictions: self.evictions,
            generation: self.generation,
            mutate_gen: self.mutate_gen,
            world_mutate_gen: self.world_mutate_gen,
            by_name_count: self.by_name.len() as i32,
            parked_count: self.parked.len() as i32,
        }
    }
}

/// Single lifetime owner for all Phase 19 Slice 4 host state (zero loose mutable statics).
struct OwnedTexHostState {
    owned: OwnedState,
    dds: DdsAnswersState,
    vk: VkTexHostState,
}

impl OwnedTexHostState {
    fn new() -> Self {
        Self {
            owned: OwnedState::new(),
            dds: DdsAnswersState::new(),
            vk: VkTexHostState::new(),
        }
    }
}

static STATE: LazyGlobal<SpinMutex<OwnedTexHostState>> = LazyGlobal::new();

#[inline]
fn host_lock() -> &'static SpinMutex<OwnedTexHostState> {
    STATE.get_or_init(|| SpinMutex::new(OwnedTexHostState::new()))
}

// ===========================================================================
// 3. Public Host API — OwnedTextures
// ===========================================================================

pub fn owned_configure_boot(
    armed: bool,
    bcn_wanted: bool,
    trans_budget: i32,
    budget_cfg_mb: i32,
    single: bool,
    tex_delete: i32,
    handle_drop: bool,
) {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    s.armed = armed;
    s.bcn_wanted = bcn_wanted;
    s.bcn = bcn_wanted && armed;
    s.trans_budget = trans_budget;
    s.budget_cfg_mb = budget_cfg_mb;
    s.single = single;
    s.tex_delete = tex_delete;
    s._handle_drop = handle_drop;
}

pub fn owned_is_armed() -> bool {
    host_lock().lock().owned.armed
}

pub fn owned_set_armed(on: bool) -> bool {
    let mut g = host_lock().lock();
    let was = g.owned.armed;
    g.owned.armed = on;
    was
}

pub fn owned_is_single() -> bool {
    host_lock().lock().owned.single
}

pub fn owned_is_owned(name: i32) -> bool {
    if name <= 0 {
        return false;
    }
    host_lock().lock().owned.owned.contains_key(name as u32)
}

pub fn owned_draw(engine_tid: i32) -> OwnedDrawOut {
    host_lock().lock().owned.draw(engine_tid)
}

pub fn owned_replace(
    key: u64,
    etid: i32,
    owned: u32,
    bytes: i64,
    preserve_idle: bool,
) -> OwnedReplaceOut {
    host_lock()
        .lock()
        .owned
        .replace(key, etid, owned, bytes, preserve_idle)
}

pub fn owned_fresh_name(name: u32) -> bool {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    if !s.owned.contains_key(name) && s.index.remove(name as i32).is_some() {
        s.index_stale = s.index_stale.saturating_add(1);
        return true;
    }
    false
}

pub fn owned_forget(name: u32) {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    s.index.remove(name as i32);
    s.forget_borrow(name as i32);
}

pub fn owned_mark_single_adopt(old_etid: u32, new_dst: u32, on_vulkan: bool) {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    if s.engine_held.remove(old_etid).is_some() && !s.owned.contains_key(old_etid) && on_vulkan {
        s.vk_forget_pending.push(old_etid);
    }
    s.engine_held.insert(new_dst, ());
    s.forget_borrow(old_etid as i32);
    s.single_uploads = s.single_uploads.saturating_add(1);
}

pub fn owned_is_engine_held(name: u32) -> bool {
    host_lock().lock().owned.engine_held.contains_key(name)
}

pub fn owned_set_stat(owned: u32, has_stat: bool, holes: f32, graded: f32) {
    let mut g = host_lock().lock();
    if has_stat {
        g.owned.stats.insert(owned, OwnedTexStatPod { holes, graded });
    } else {
        g.owned.stats.remove(owned);
    }
}

pub fn owned_try_stat(tid: i32) -> Option<OwnedTexStatPod> {
    if tid <= 0 {
        return None;
    }
    let g = host_lock().lock();
    let s = &g.owned;
    if let Some(&st) = s.stats.get(tid as u32) {
        return Some(st);
    }
    if let Some(&key) = s.index.get(tid) {
        if let Some(e) = s.res.get(key) {
            if let Some(&st) = s.stats.get(e.owned) {
                return Some(st);
            }
        }
    }
    None
}

pub fn owned_filter_retire(
    names: &[u32],
    on_vulkan: bool,
    out_pass: Option<&mut [u32]>,
    out_scrub: Option<&mut [u32]>,
) -> OwnedFilterRetireOut {
    host_lock()
        .lock()
        .owned
        .filter_retire(names, on_vulkan, out_pass, out_scrub)
}

pub fn owned_retire(names: &[u32], on_vulkan: bool) {
    host_lock().lock().owned.retire(names, on_vulkan);
}

pub fn owned_evict(external_budget: i64) -> u32 {
    host_lock().lock().owned.evict(external_budget)
}

pub fn owned_evict_if_due(external_budget: i64) -> u32 {
    let mut g = host_lock().lock();
    if g.owned.evict_due {
        g.owned.evict(external_budget)
    } else {
        0
    }
}

pub fn owned_prepare_drop_dead_handles() -> OwnedDropHandlesCountsOut {
    host_lock().lock().owned.prepare_drop_dead_handles()
}

pub fn owned_copy_drop_dead_handles(
    pending_out: &mut [u32],
    handles_out: &mut [u32],
    forget_out: &mut [u32],
) {
    let g = host_lock().lock();
    let s = &g.owned;
    let np = pending_out.len().min(s.scratch_drop_pending.len());
    pending_out[..np].copy_from_slice(&s.scratch_drop_pending[..np]);
    let nh = handles_out.len().min(s.scratch_drop_handles.len());
    handles_out[..nh].copy_from_slice(&s.scratch_drop_handles[..nh]);
    let nf = forget_out.len().min(s.scratch_drop_forget.len());
    forget_out[..nf].copy_from_slice(&s.scratch_drop_forget[..nf]);
}

pub fn owned_drain_advance() -> OwnedDrainCountsOut {
    host_lock().lock().owned.drain_advance()
}

pub fn owned_copy_drain_due(due_out: &mut [u32], due_vk_out: &mut [u32]) {
    let g = host_lock().lock();
    let s = &g.owned;
    let nd = due_out.len().min(s.scratch_due.len());
    due_out[..nd].copy_from_slice(&s.scratch_due[..nd]);
    let nv = due_vk_out.len().min(s.scratch_due_vk.len());
    due_vk_out[..nv].copy_from_slice(&s.scratch_due_vk[..nv]);
}

pub fn owned_module_unloaded() {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    s.meta.clear();
    s.flush_all = true;
    s.evict_due = true;
    s.cache_flushes = s.cache_flushes.saturating_add(1);
}

pub fn owned_context_lost() {
    host_lock().lock().owned.context_lost();
}

pub fn owned_drip_tick() -> i32 {
    let mut g = host_lock().lock();
    g.owned.drip_frame = g.owned.drip_frame.wrapping_add(1);
    g.owned.drip_frame
}

pub fn owned_get_drip_frame() -> i32 {
    host_lock().lock().owned.drip_frame
}

pub fn owned_set_drip_frame(frame: i32) {
    host_lock().lock().owned.drip_frame = frame;
}

pub fn owned_get_retired() -> i64 {
    host_lock().lock().owned.retired
}

pub fn owned_set_retired(val: i64) {
    host_lock().lock().owned.retired = val;
}

pub fn owned_high_water_check() -> bool {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    if budget_should_log_high_water(s.total_bytes, s.logged_peak_bytes) {
        s.logged_peak_bytes = s.total_bytes;
        if s.total_bytes > s.peak_bytes {
            s.peak_bytes = s.total_bytes;
        }
        return true;
    }
    false
}

pub fn owned_get_stats_snap() -> OwnedStatsSnap {
    host_lock().lock().owned.stats_snap()
}

pub fn owned_get_budget_override() -> i64 {
    host_lock().lock().owned.budget_override_bytes
}

pub fn owned_set_budget_override(bytes: i64) {
    host_lock().lock().owned.budget_override_bytes = bytes;
}

pub fn owned_get_budget_cfg_mb() -> i32 {
    host_lock().lock().owned.budget_cfg_mb
}

pub fn owned_set_budget_cfg_mb(mb: i32) {
    host_lock().lock().owned.budget_cfg_mb = mb;
}

pub fn owned_get_tex_delete() -> i32 {
    host_lock().lock().owned.tex_delete
}

pub fn owned_note_delete_disabled() -> bool {
    let mut g = host_lock().lock();
    if !g.owned.delete_noted {
        g.owned.delete_noted = true;
        true
    } else {
        false
    }
}

pub fn owned_note_dds_format_result(ok: bool) -> (i64, i64) {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    if ok {
        s.dds_fmt_uploads = s.dds_fmt_uploads.saturating_add(1);
    } else {
        s.dds_fmt_failed = s.dds_fmt_failed.saturating_add(1);
    }
    (s.dds_fmt_uploads, s.dds_fmt_failed)
}

// ---- Warm cache metadata & cell hand-back ----

pub fn owned_meta_set(k0: u64, meta: OwnedTexMetaPod) {
    host_lock().lock().owned.meta.insert(k0, meta);
}

pub fn owned_meta_remove(k0: u64) {
    host_lock().lock().owned.meta.remove(k0);
}

pub fn owned_meta_clear() {
    host_lock().lock().owned.meta.clear();
}

pub fn owned_meta_count() -> i32 {
    host_lock().lock().owned.meta.len() as i32
}

pub fn owned_meta_check_warm(
    k0: u64,
    now_rt: u16,
    now_r0: u32,
    now_r1: u32,
    now_r2: u32,
    now_r3: u32,
) -> Option<OwnedTexMetaPod> {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    let m = s.meta.get(k0).copied()?;
    let now_non_default = now_rt != 0 || now_r0 != 0 || now_r1 != 0 || now_r2 != 0 || now_r3 != 0;
    if now_non_default
        && m.res_type == now_rt
        && m.r0 == now_r0
        && m.r1 == now_r1
        && m.r2 == now_r2
        && m.r3 == now_r3
    {
        return Some(m);
    }
    s.meta.remove(k0);
    None
}

pub fn owned_capture_check_cells(cell_names: &[u32]) -> bool {
    let g = host_lock().lock();
    let s = &g.owned;
    for &c in cell_names {
        let Some(&k) = s.index.get(c as i32) else {
            return false;
        };
        if !s.res.contains_key(k) {
            return false;
        }
    }
    true
}

/// Resolve all cell owned names for warm hand-back. Returns cell count (`> 0`) if every cell is
/// resident and not in-flight; `0` on miss (incrementing `cache_misses`).
pub fn owned_warm_resolve_cells(k0: u64, nx: i32, ny: i32, out_names: &mut [u32]) -> i32 {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    let cells = validate_warm_cells(nx, ny);
    if cells <= 0 || (cells as usize) > out_names.len() || cells > MAX_WARM_CELLS {
        return 0;
    }
    let base = k0 & !CELL_MASK;
    for c in 0..(cells as usize) {
        let k = base | (c as u64);
        if s.in_flight.contains_key(k) {
            s.cache_misses = s.cache_misses.saturating_add(1);
            return 0;
        }
        let Some(e) = s.res.get(k) else {
            s.cache_misses = s.cache_misses.saturating_add(1);
            return 0;
        };
        out_names[c] = e.owned;
    }
    cells
}

/// Commit a warm hand-back after engine `operator new[]` succeeded: marks cells engine-held,
/// re-indexes them, un-idles any idle entries, and bumps `cache_hits`.
pub fn owned_warm_commit_cells(k0: u64, names: &[u32]) {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    let base = k0 & !CELL_MASK;
    for (c, &name) in names.iter().enumerate() {
        s.engine_held.insert(name, ());
        let k = base | ((c as u64) & CELL_MASK);
        s.index.insert(name as i32, k);
        if let Some(e) = s.res.get_mut(k) {
            if e.idle != 0 {
                let bytes = e.bytes;
                let owned = e.owned;
                e.idle = 0;
                s.idle_bytes = budget_on_unidle(s.total_bytes, s.peak_bytes, s.idle_bytes, bytes);
                s.pending_handles.remove(owned);
            }
        }
    }
    s.cache_hits = s.cache_hits.saturating_add(1);
}

pub fn owned_record_cache_miss() {
    let mut g = host_lock().lock();
    g.owned.cache_misses = g.owned.cache_misses.saturating_add(1);
}

// ---- Borrow ledger ----

pub fn owned_borrow_declined(etid: i32, why: u8) {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    let kind = borrow_kind_index(why) as u8;
    s.borrow_why.insert(etid, kind);
    if kind == BORROW_PRE_CONTEXT {
        s.borrow_pre_ctx = s.borrow_pre_ctx.saturating_add(1);
    }
}

pub fn owned_borrow_forget(tid: i32) {
    host_lock().lock().owned.forget_borrow(tid);
}

pub fn owned_borrow_add(tid: i32) -> bool {
    host_lock().lock().owned.borrowed.insert(tid, ()).is_none()
}

pub fn owned_borrow_count_kind(kind: i32) -> i64 {
    if kind < 0 || (kind as usize) >= BORROW_KINDS {
        return 0;
    }
    host_lock().lock().owned.borrow_count[kind as usize]
}

pub fn owned_borrow_has_why(etid: i32) -> bool {
    host_lock().lock().owned.borrow_why.contains_key(etid)
}

pub fn owned_borrow_get_why(etid: i32) -> u8 {
    host_lock()
        .lock()
        .owned
        .borrow_why
        .get(etid)
        .copied()
        .unwrap_or(BORROW_FUNNEL)
}

pub fn owned_borrow_pre_ctx() -> i32 {
    host_lock().lock().owned.borrow_pre_ctx
}

pub fn owned_borrow_refreshed() -> bool {
    host_lock().lock().owned.borrow_refreshed
}

pub fn owned_borrow_set_refreshed(v: bool) {
    host_lock().lock().owned.borrow_refreshed = v;
}

pub fn owned_borrow_max_tex() -> i32 {
    host_lock().lock().owned.borrow_max_tex
}

pub fn owned_borrow_set_max_tex(v: i32) {
    host_lock().lock().owned.borrow_max_tex = v;
}

pub fn owned_borrow_inc_empty() -> i64 {
    let mut g = host_lock().lock();
    g.owned.borrow_empty = g.owned.borrow_empty.saturating_add(1);
    g.owned.borrow_empty
}

pub fn owned_borrow_inc_cutout_chains() -> i64 {
    let mut g = host_lock().lock();
    g.owned.borrow_cutout_chains = g.owned.borrow_cutout_chains.saturating_add(1);
    g.owned.borrow_cutout_chains
}

pub fn owned_borrow_reset_ledger() {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    s.borrow_why.clear();
    s.borrow_count = [0; BORROW_KINDS];
    s.borrow_pre_ctx = 0;
    s.borrow_refreshed = false;
    s.borrow_max_tex = 0;
    s.borrow_empty = 0;
    s.borrow_cutout_chains = 0;
}

pub fn owned_borrow_snapshot(
    counts_out: &mut [i64; BORROW_KINDS],
    scalars_out: &mut [i64; 5],
    why_tids_out: &mut [i32],
    why_kinds_out: &mut [u8],
) -> usize {
    let g = host_lock().lock();
    let s = &g.owned;
    *counts_out = s.borrow_count;
    scalars_out[0] = s.borrow_pre_ctx as i64;
    scalars_out[1] = if s.borrow_refreshed { 1 } else { 0 };
    scalars_out[2] = s.borrow_max_tex as i64;
    scalars_out[3] = s.borrow_empty;
    scalars_out[4] = s.borrow_cutout_chains;
    let mut n = 0usize;
    let cap = why_tids_out.len().min(why_kinds_out.len());
    for (tid, kind) in s.borrow_why.iter() {
        if n < cap {
            why_tids_out[n] = tid;
            why_kinds_out[n] = kind;
            n += 1;
        }
    }
    s.borrow_why.len()
}

pub fn owned_borrow_restore(
    counts: &[i64; BORROW_KINDS],
    scalars: &[i64; 5],
    why_tids: &[i32],
    why_kinds: &[u8],
) {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    s.borrow_count = *counts;
    s.borrow_pre_ctx = scalars[0] as i32;
    s.borrow_refreshed = scalars[1] != 0;
    s.borrow_max_tex = scalars[2] as i32;
    s.borrow_empty = scalars[3];
    s.borrow_cutout_chains = scalars[4];
    s.borrow_why.clear();
    let n = why_tids.len().min(why_kinds.len());
    for i in 0..n {
        s.borrow_why.insert(why_tids[i], why_kinds[i]);
    }
}

// ---- Stand-in names ----

/// The name of the stand-in with number `which` ([`StandIn`]), 0 before one was made on this device.
pub fn owned_stand_in(which: usize) -> u32 {
    host_lock().lock().owned.stand_ins.get(which).copied().unwrap_or(0)
}

pub fn owned_stand_in_set(which: usize, t: u32) {
    let mut g = host_lock().lock();
    if let Some(to) = g.owned.stand_ins.get_mut(which) {
        *to = t;
        if t != 0 {
            g.owned.owned.insert(t, ());
        }
    }
}

/// The white one and the black one.
pub fn owned_stand_in_get() -> (u32, u32) {
    let g = host_lock().lock();
    (g.owned.stand_ins[StandIn::White as usize], g.owned.stand_ins[StandIn::Black as usize])
}

pub fn owned_stand_in_set_black(t: u32) {
    owned_stand_in_set(StandIn::Black as usize, t);
}

// ---- PLT hold counters ----

pub fn owned_plt_on_reclear() -> (i64, bool) {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    let (next_forced, next_diag, log) = plt_reclear_step(s.plt_forced, s.plt_diag_left.max(0));
    s.plt_forced = next_forced;
    s.plt_diag_left = next_diag;
    (next_forced, log)
}

pub fn owned_plt_get() -> (i64, i32) {
    let g = host_lock().lock();
    (g.owned.plt_forced, g.owned.plt_diag_left)
}

pub fn owned_plt_set(forced: i64, diag_left: i32) {
    let mut g = host_lock().lock();
    g.owned.plt_forced = forced;
    g.owned.plt_diag_left = diag_left;
}

// ---- Transcode accounting & Census ----

pub fn owned_trans_snap() -> OwnedTransSnap {
    let g = host_lock().lock();
    let s = &g.owned;
    OwnedTransSnap {
        done: s.trans_done,
        dropped: s.trans_dropped,
        stale: s.trans_stale,
        failed: s.trans_failed,
        pixel_bytes: s.trans_pixel_bytes,
        in_flight: s.trans_n,
        ctx: s.trans_ctx,
        bcn_fails: s.bcn_fails,
        budget: s.trans_budget,
        bcn_active: if s.bcn { 1 } else { 0 },
        bcn_wanted: if s.bcn_wanted { 1 } else { 0 },
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Reserve a transcode slot if eligible. Returns `(accepted, ctx)`.
pub fn owned_trans_enqueue(key: u64, w: i32, h: i32, pixel_len: i64) -> (bool, i32) {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    if w < cx_core::alloy::tex_owned::TRANSCODE_FLOOR
        || h < cx_core::alloy::tex_owned::TRANSCODE_FLOOR
    {
        return (false, s.trans_ctx);
    }
    if !cx_core::alloy::tex_owned::transcode_can_enqueue(
        w,
        h,
        s.trans_n,
        s.trans_pixel_bytes,
        pixel_len,
    ) {
        s.trans_dropped = s.trans_dropped.saturating_add(1);
        return (false, s.trans_ctx);
    }
    s.trans_n += 1;
    s.trans_pixel_bytes += pixel_len;
    let prev = s.in_flight.get(key).copied().unwrap_or(0);
    s.in_flight.insert(key, prev + 1);
    (true, s.trans_ctx)
}

pub fn owned_trans_release(key: u64, job_ctx: i32, pixel_len: i64) {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    s.trans_n = (s.trans_n - 1).max(0);
    s.trans_pixel_bytes = (s.trans_pixel_bytes - pixel_len.max(0)).max(0);
    if job_ctx == s.trans_ctx {
        if let Some(&n) = s.in_flight.get(key) {
            if n <= 1 {
                s.in_flight.remove(key);
            } else {
                s.in_flight.insert(key, n - 1);
            }
        }
    }
}

/// Check if a completed transcode job still matches the live resource (`ctx` + `res[key].owned == src`).
/// If stale, increments `trans_stale` and returns `false`.
pub fn owned_trans_check_live(key: u64, job_ctx: i32, src_owned: u32) -> bool {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    let live = job_ctx == s.trans_ctx
        && s.res
            .get(key)
            .map(|e| e.owned == src_owned)
            .unwrap_or(false);
    if !live {
        s.trans_stale = s.trans_stale.saturating_add(1);
    }
    live
}

pub fn owned_trans_note_stale() {
    let mut g = host_lock().lock();
    g.owned.trans_stale = g.owned.trans_stale.saturating_add(1);
}

/// Record BCn upload failure; returns `(bcn_fails, disabled_now)`.
pub fn owned_trans_note_fail() -> (i32, bool) {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    s.trans_failed = s.trans_failed.saturating_add(1);
    let (next_fails, disable) = transcode_on_fail(s.bcn_fails.max(0));
    s.bcn_fails = next_fails;
    if disable {
        s.bcn = false;
    }
    (next_fails, disable)
}

pub fn owned_trans_note_done(raw_bytes: i64, compressed_bytes: i64, chained: bool) {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    if chained {
        s.borrow_cutout_chains = s.borrow_cutout_chains.saturating_add(1);
    }
    s.trans_done = s.trans_done.saturating_add(1);
    s.census.trans = s.census.trans.saturating_add(1);
    if raw_bytes > compressed_bytes {
        s.census.saved_bytes = s
            .census
            .saved_bytes
            .saturating_add(raw_bytes - compressed_bytes);
    }
}

pub fn owned_census_tally(bcn: bool, bytes: i64, trans_saved: i64, grid_n: i32, cell: i32) {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    if s.census.reported != 0 {
        s.census = OwnedCensusSnap::default();
    }
    if bcn {
        s.census.bcn = s.census.bcn.saturating_add(1);
        s.census.bcn_bytes = s.census.bcn_bytes.saturating_add(bytes.max(0));
    } else {
        s.census.raw = s.census.raw.saturating_add(1);
        s.census.raw_bytes = s.census.raw_bytes.saturating_add(bytes.max(0));
    }
    if trans_saved > 0 {
        s.census.trans = s.census.trans.saturating_add(1);
        s.census.saved_bytes = s.census.saved_bytes.saturating_add(trans_saved);
    }
    if grid_n > 1 {
        if cell == 0 {
            s.census.grid = s.census.grid.saturating_add(1);
            s.census.grid_cells = s.census.grid_cells.saturating_add(grid_n);
        }
        s.census.grid_bytes = s.census.grid_bytes.saturating_add(bytes.max(0));
    }
    s.census.last_upload = s.drip_frame;
}

pub fn owned_census_settle_check() -> Option<OwnedCensusSnap> {
    let mut g = host_lock().lock();
    let s = &mut g.owned;
    if census_should_settle(
        s.census.reported != 0,
        s.census.raw,
        s.census.bcn,
        s.drip_frame,
        s.census.last_upload,
    ) {
        s.census.reported = 1;
        return Some(s.census);
    }
    None
}

pub fn owned_census_get() -> OwnedCensusSnap {
    host_lock().lock().owned.census
}

pub fn owned_census_set(snap: OwnedCensusSnap) {
    host_lock().lock().owned.census = snap;
}

// ---- Table inspection/mutation helpers (used by SelfCheck / SelfCheckCache view adapters) ----

pub fn owned_res_len() -> usize {
    host_lock().lock().owned.res.len()
}

pub fn owned_res_clear() {
    host_lock().lock().owned.res.clear();
}

pub fn owned_res_contains(key: u64) -> bool {
    host_lock().lock().owned.res.contains_key(key)
}

pub fn owned_res_get(key: u64) -> Option<OwnedResEntryPod> {
    host_lock().lock().owned.res.get(key).map(|e| OwnedResEntryPod {
        key,
        bytes: e.bytes,
        owned: e.owned,
        generation: e.generation,
        idle: e.idle,
        _pad0: 0,
    })
}

pub fn owned_res_set(entry: OwnedResEntryPod) {
    host_lock().lock().owned.res.insert(
        entry.key,
        ResEntry {
            owned: entry.owned,
            bytes: entry.bytes,
            generation: entry.generation,
            idle: entry.idle,
        },
    );
}

pub fn owned_res_copy_all(out: &mut [OwnedResEntryPod]) -> usize {
    let g = host_lock().lock();
    let mut n = 0usize;
    for (key, e) in g.owned.res.iter() {
        if n < out.len() {
            out[n] = OwnedResEntryPod {
                key,
                bytes: e.bytes,
                owned: e.owned,
                generation: e.generation,
                idle: e.idle,
                _pad0: 0,
            };
            n += 1;
        }
    }
    n
}

pub fn owned_index_len() -> usize {
    host_lock().lock().owned.index.len()
}

pub fn owned_index_clear() {
    host_lock().lock().owned.index.clear();
}

pub fn owned_index_contains(etid: i32) -> bool {
    host_lock().lock().owned.index.contains_key(etid)
}

pub fn owned_index_get(etid: i32) -> Option<u64> {
    host_lock().lock().owned.index.get(etid).copied()
}

pub fn owned_index_set(etid: i32, key: u64) {
    host_lock().lock().owned.index.insert(etid, key);
}

pub fn owned_index_copy_all(out: &mut [OwnedIndexEntryPod]) -> usize {
    let g = host_lock().lock();
    let mut n = 0usize;
    for (etid, key) in g.owned.index.iter() {
        if n < out.len() {
            out[n] = OwnedIndexEntryPod {
                key,
                etid,
                _pad0: 0,
            };
            n += 1;
        }
    }
    n
}

pub fn owned_set_len() -> usize {
    host_lock().lock().owned.owned.len()
}

pub fn owned_set_clear() {
    host_lock().lock().owned.owned.clear();
}

pub fn owned_set_add(name: u32) -> bool {
    host_lock().lock().owned.owned.insert(name, ()).is_none()
}

pub fn owned_set_copy_all(out: &mut [u32]) -> usize {
    let g = host_lock().lock();
    let mut n = 0usize;
    for (name, _) in g.owned.owned.iter() {
        if n < out.len() {
            out[n] = name;
            n += 1;
        }
    }
    n
}

pub fn owned_borrowed_len() -> usize {
    host_lock().lock().owned.borrowed.len()
}

pub fn owned_borrowed_clear() {
    host_lock().lock().owned.borrowed.clear();
}

pub fn owned_borrowed_copy_all(out: &mut [i32]) -> usize {
    let g = host_lock().lock();
    let mut n = 0usize;
    for (tid, _) in g.owned.borrowed.iter() {
        if n < out.len() {
            out[n] = tid;
            n += 1;
        }
    }
    n
}

pub fn owned_pending_len() -> usize {
    host_lock().lock().owned.pending.len()
}

pub fn owned_pending_at(idx: usize) -> Option<u32> {
    host_lock().lock().owned.pending.get(idx).copied()
}

pub fn owned_pending_remove_range(start: usize, count: usize) {
    let mut g = host_lock().lock();
    let p = &mut g.owned.pending;
    if start >= p.len() || count == 0 {
        return;
    }
    let end = start.saturating_add(count).min(p.len());
    p.drain(start..end);
}

pub fn owned_pending_handles_len() -> usize {
    host_lock().lock().owned.pending_handles.len()
}

pub fn owned_pending_handles_contains(name: u32) -> bool {
    host_lock().lock().owned.pending_handles.contains_key(name)
}

pub fn owned_pending_handles_remove(name: u32) {
    host_lock().lock().owned.pending_handles.remove(name);
}

pub fn owned_bytes_state_get() -> (i64, i64, bool, bool) {
    let g = host_lock().lock();
    (
        g.owned.total_bytes,
        g.owned.idle_bytes,
        g.owned.evict_due,
        g.owned.flush_all,
    )
}

pub fn owned_bytes_state_set(total: i64, idle: i64, evict_due: bool, flush_all: bool) {
    let mut g = host_lock().lock();
    let t = budget_clamp_bytes(total);
    let i = budget_clamp_bytes(idle).min(t);
    g.owned.total_bytes = t;
    g.owned.idle_bytes = i;
    if t > g.owned.peak_bytes {
        g.owned.peak_bytes = t;
    }
    g.owned.evict_due = evict_due;
    g.owned.flush_all = flush_all;
}

pub fn owned_meta_copy_all(keys_out: &mut [u64], metas_out: &mut [OwnedTexMetaPod]) -> usize {
    let g = host_lock().lock();
    let cap = keys_out.len().min(metas_out.len());
    let mut n = 0usize;
    for (k, m) in g.owned.meta.iter() {
        if n < cap {
            keys_out[n] = k;
            metas_out[n] = m;
            n += 1;
        }
    }
    n
}

// ===========================================================================
// 4. Public Host API — DdsReader.Formats Answers & Admission
// ===========================================================================

pub fn dds_answers_put(ptr: usize, info: DdsInfoPod) {
    host_lock().lock().dds.answers.insert(ptr, info);
}

pub fn dds_answers_lookup(ptr: usize) -> Option<DdsInfoPod> {
    host_lock().lock().dds.answers.get(ptr).copied()
}

pub fn dds_answers_remove(ptr: usize) {
    host_lock().lock().dds.answers.remove(ptr);
}

/// Probe BCn formats once. Returns `(mask, probed_now)`.
pub fn dds_probe_once() -> (i32, bool) {
    let mut g = host_lock().lock();
    if g.dds.probed_mask >= 0 {
        return (g.dds.probed_mask, false);
    }
    let m = dds_admitted_mask();
    g.dds.probed_mask = m;
    (m, true)
}

pub fn dds_probed_mask() -> i32 {
    host_lock().lock().dds.probed_mask
}

pub fn dds_note_beyond(accepted: bool) -> (i64, i64) {
    let mut g = host_lock().lock();
    if accepted {
        g.dds.beyond = g.dds.beyond.saturating_add(1);
    } else {
        g.dds.beyond_refused = g.dds.beyond_refused.saturating_add(1);
    }
    (g.dds.beyond, g.dds.beyond_refused)
}

pub fn dds_beyond_counts() -> (i64, i64) {
    let g = host_lock().lock();
    (g.dds.beyond, g.dds.beyond_refused)
}

// ===========================================================================
// 5. Public Host API — VkTextures CPU Residency Table
// ===========================================================================

pub fn vk_attach_device() {
    host_lock().lock().vk.attach_device();
}

pub fn vk_alloc_name() -> u32 {
    host_lock().lock().vk.next_name()
}

pub fn vk_seat(entry: VkTexEntryMetaPod, mutated: bool, count_mirrored: bool) {
    host_lock().lock().vk.seat(entry, mutated, count_mirrored);
}

/// `entry` waits for room; its texels are to come through [`vk_keep_level`]. `label` is what the log calls it.
pub fn vk_park(entry: VkTexEntryMetaPod, count_refusal: bool, label: &[u8]) {
    host_lock().lock().vk.park(entry, count_refusal, label);
}

/// A level's texels, kept until `gl` has room. False when it does not wait or there is no memory.
pub fn vk_keep_level(gl: u32, level: usize, texels: &[u8]) -> bool {
    host_lock().lock().vk.texels.keep(gl, level, texels)
}

/// Where an eviction reads a victim's level into, null where there is no memory for it. Good until [`vk_evicted`],
/// which every eviction ends with, freed or not, and while [`vk_evict_intact`] holds.
pub fn vk_evict_level(gl: u32, mips: usize, level: usize, bytes: usize) -> *mut u8 {
    host_lock().lock().vk.texels.leave(gl, mips, level, bytes).map_or(core::ptr::null_mut(), <[u8]>::as_mut_ptr)
}

/// A level kept for `gl`, good until the texture goes back or its name dies: null for one that never came.
pub fn vk_kept_level(gl: u32, level: usize) -> (*const u8, usize) {
    let g = host_lock().lock();
    let kept = g.vk.texels.of(gl).and_then(|(_, levels)| levels.get(level)?.as_deref());
    kept.map_or((core::ptr::null(), 0), |b| (b.as_ptr(), b.len()))
}

/// What the log calls a texture that waits, `None` when no texels are kept for `gl`. One put out by an eviction has only
/// its number.
pub fn vk_kept_label(gl: u32) -> Option<String> {
    let g = host_lock().lock();
    let (label, _) = g.vk.texels.of(gl)?;
    Some(if label.is_empty() { format!("owned {gl}") } else { String::from_utf8_lossy(label).into_owned() })
}

/// The bytes kept for all that wait, and under how many names.
pub fn vk_kept_sums() -> (usize, usize) {
    host_lock().lock().vk.texels.sums()
}

pub fn vk_park_synthetic(gl: u32) {
    let entry = VkTexEntryMetaPod {
        drawn: i64::MIN,
        gl,
        ..VkTexEntryMetaPod::default()
    };
    host_lock().lock().vk.by_name.insert(gl, entry);
}

pub fn vk_seat_synthetic(gl: u32, image_id: u32) {
    let entry = VkTexEntryMetaPod {
        drawn: i64::MIN,
        gl,
        image_id,
        ..VkTexEntryMetaPod::default()
    };
    host_lock().lock().vk.by_name.insert(gl, entry);
}

/// A texture for a check, whose place among those a shader indexes is `index`; 0 waits for room.
pub fn vk_index_synthetic(gl: u32, index: u32) {
    let entry = VkTexEntryMetaPod {
        drawn: i64::MIN,
        gl,
        image_id: index,
        handle: index,
        ..VkTexEntryMetaPod::default()
    };
    host_lock().lock().vk.by_name.insert(gl, entry);
}

pub fn vk_unpark_synthetic(gl: u32) {
    let mut g = host_lock().lock();
    g.vk.by_name.remove(gl);
    if let Some(pos) = g.vk.parked.iter().position(|&x| x == gl) {
        g.vk.parked.remove(pos);
    }
}

pub fn vk_forget(gl: u32) -> (bool, u32, u32) {
    host_lock().lock().vk.forget(gl)
}

pub fn vk_has(gl: u32) -> bool {
    host_lock().lock().vk.by_name.contains_key(gl)
}

pub fn vk_resident(gl: u32) -> bool {
    host_lock()
        .lock()
        .vk
        .by_name
        .get(gl)
        .map(|e| e.image_id != 0)
        .unwrap_or(false)
}

pub fn vk_bytes(gl: u32) -> i64 {
    host_lock()
        .lock()
        .vk
        .by_name
        .get(gl)
        .map(|e| e.bytes)
        .unwrap_or(0)
}

pub fn vk_get_meta(gl: u32) -> Option<VkTexEntryMetaPod> {
    host_lock().lock().vk.by_name.get(gl).copied()
}

pub fn vk_mark_drawn(gl: u32, has_dev: bool, frame: i64) -> (bool, u32, u32) {
    let mut g = host_lock().lock();
    let Some(e) = g.vk.by_name.get_mut(gl) else {
        return (false, 0, 0);
    };
    if has_dev {
        e.drawn = frame;
    }
    if e.image_id == 0 {
        e.wanted = 1;
    }
    (true, e.image_id, e.handle)
}

/// Calls `f` with how often a texture moved and with what looks a texture's place among those a shader indexes up, 0 for one that waits
/// for room. It marks as [`vk_mark_drawn`] does, in `frame` when there is a device, and the table is locked once for all of it.
pub fn vk_places<R>(frame: Option<i64>, f: impl FnOnce(i64, &mut dyn FnMut(u32) -> u32) -> R) -> R {
    let mut g = host_lock().lock();
    let vk = &mut g.vk;
    let moved = vk.mutate_gen;
    f(moved, &mut |gl| {
        let Some(e) = vk.by_name.get_mut(gl) else { return 0 };
        if let Some(frame) = frame {
            e.drawn = frame;
        }
        if e.image_id == 0 {
            e.wanted = 1;
        }
        e.handle
    })
}

/// The bindless index behind record-table handle `handle`, 0 when it has none or waits for room. Marks it as
/// [`vk_mark_drawn`] does, in `frame` when there is a device.
pub fn vk_index_of_handle(handle: u64, frame: Option<i64>) -> u32 {
    let gl = cx_core::alloy::tex_owned::vk_gl_of_handle(handle);
    if gl == 0 { 0 } else { vk_mark_drawn(gl, frame.is_some(), frame.unwrap_or(0)).2 }
}

/// The image and sampler a bound read of `gl` goes through, both 0 when it has no image to read. As
/// [`vk_mark_drawn`] does, it marks the entry drawn in `frame`, and wanted when it is parked, which brings it back.
pub fn vk_bound(gl: u32, frame: i64) -> (u32, u32) {
    let mut g = host_lock().lock();
    let Some(e) = g.vk.by_name.get_mut(gl) else {
        return (0, 0);
    };
    e.drawn = frame;
    if e.image_id == 0 {
        e.wanted = 1;
        return (0, 0);
    }
    (e.image_id, e.sampler_id)
}

pub fn vk_mark_held(gl: u32, frame: i64) {
    let mut g = host_lock().lock();
    if let Some(e) = g.vk.by_name.get_mut(gl) {
        e.drawn = frame;
    }
}

pub fn vk_resident_image(gl: u32) -> u32 {
    host_lock()
        .lock()
        .vk
        .by_name
        .get(gl)
        .map(|e| e.image_id)
        .unwrap_or(0)
}

pub fn vk_sampler_id_of(gl: u32) -> u32 {
    host_lock()
        .lock()
        .vk
        .by_name
        .get(gl)
        .map(|e| if e.image_id != 0 { e.sampler_id } else { 0 })
        .unwrap_or(0)
}

pub fn vk_is_wanted(gl: u32) -> bool {
    host_lock()
        .lock()
        .vk
        .by_name
        .get(gl)
        .map(|e| e.wanted != 0)
        .unwrap_or(false)
}

pub fn vk_set_gen_mips_parked(gl: u32) -> (bool, u32) {
    let mut g = host_lock().lock();
    let Some(e) = g.vk.by_name.get_mut(gl) else {
        return (false, 0);
    };
    if e.mips < 2 {
        return (false, 0);
    }
    if e.image_id != 0 {
        (true, e.image_id)
    } else {
        e.gen_mips = 1;
        (true, 0)
    }
}

pub fn vk_clone_entry(
    src_gl: u32,
    dst_gl: u32,
    handle: u32,
    sampler_id: u32,
    sampler: VkSamplerDescPod,
) -> (bool, u32, u32) {
    host_lock()
        .lock()
        .vk
        .clone_entry(src_gl, dst_gl, handle, sampler_id, sampler)
}

pub fn vk_note_refusal() -> i64 {
    let mut g = host_lock().lock();
    g.vk.refused = g.vk.refused.saturating_add(1);
    g.vk.refused
}

pub fn vk_select_evict(bytes_needed: i64, idle_before: i64) -> usize {
    host_lock()
        .lock()
        .vk
        .select_evict(bytes_needed, idle_before)
}

pub fn vk_copy_evict_candidates(out: &mut [VkEvictCandidatePod]) -> usize {
    let g = host_lock().lock();
    let n = out.len().min(g.vk.evict_scratch.len());
    out[..n].copy_from_slice(&g.vk.evict_scratch[..n]);
    n
}

/// False once anything forgot, replaced or copied one of `victims`, or another device took the names: neither its image nor
/// where its levels are read into is the eviction's any more.
pub fn vk_evict_intact(victims: &[VkEvictCandidatePod]) -> bool {
    host_lock().lock().vk.evict_intact(victims)
}

/// These victims' images are gone and their texels wait here, while the eviction goes on with the others.
pub fn vk_free_victims(gls: &[u32], frame: i64) {
    host_lock().lock().vk.free_victims(gls, frame);
}

/// The eviction is over: `freed` names all it freed, and what was read of the other victims goes.
pub fn vk_evicted(freed: &[u32]) {
    host_lock().lock().vk.evicted(freed);
}

pub fn vk_parked_len() -> usize {
    host_lock().lock().vk.parked.len()
}

pub fn vk_copy_due_restores(frame: i64, out: &mut [VkTexEntryMetaPod]) -> usize {
    let g = host_lock().lock();
    let mut n = 0usize;
    for &gl in g.vk.parked.iter().rev() {
        if let Some(&e) = g.vk.by_name.get(gl) {
            if e.wanted != 0 && frame >= e.retry_at {
                if n < out.len() {
                    out[n] = e;
                    n += 1;
                }
            }
        }
    }
    n
}

pub fn vk_commit_restore(gl: u32, image_id: u32, handle: u32, frame: i64) -> bool {
    let mut g = host_lock().lock();
    let v = &mut g.vk;
    if let Some(pos) = v.parked.iter().position(|&x| x == gl) {
        v.parked.remove(pos);
    }
    let Some(mut e) = v.by_name.get(gl).copied() else {
        return false;
    };
    v.texels.drop_of(gl);
    e.image_id = image_id;
    e.handle = handle;
    e.wanted = 0;
    e.drawn = frame;
    v.seat(e, true, false);
    true
}

pub fn vk_defer_restore(gl: u32, next_retry_at: i64) {
    let mut g = host_lock().lock();
    if let Some(e) = g.vk.by_name.get_mut(gl) {
        e.retry_at = next_retry_at;
    }
}

pub fn vk_stats_snap() -> VkTexStatsSnap {
    host_lock().lock().vk.stats_snap()
}

/// Reset all host state (test-only helper).
#[cfg(test)]
pub fn reset_for_tests() {
    let mut g = host_lock().lock();
    *g = OwnedTexHostState::new();
}

// ===========================================================================
// 6. Host Unit Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::alloy::tex_owned::{MAX_BUDGET_BYTES, ONE_MIB};

    // Both tests start by resetting the one host state and then read it back, and cargo runs them on two
    // threads. Each holds this for its whole length, so neither resets the state under the other.
    static TEST_GUARD: SpinMutex<()> = SpinMutex::new(());

    #[test]
    fn owned_residency_cache_evict_and_drain_lifecycle() {
        let _g = TEST_GUARD.lock();
        reset_for_tests();
        owned_configure_boot(true, true, 1, 1, true, -1, true);
        owned_set_budget_override(ONE_MIB);

        // Borrowed draw records shape and counts once per distinct tid.
        owned_borrow_declined(12, BORROW_PRE_CONTEXT);
        let d1 = owned_draw(12);
        assert_eq!(d1.tex_id, 12);
        assert_eq!(d1.borrowed_new, 1);
        assert_eq!(d1.borrow_kind, BORROW_PRE_CONTEXT);
        let d2 = owned_draw(12);
        assert_eq!(d2.borrowed_new, 0);
        assert_eq!(owned_borrow_count_kind(BORROW_PRE_CONTEXT as i32), 1);

        // Adopt kA and kB (600 KiB each > 1 MiB budget).
        let k_a = 0xA000_0000_0000u64;
        let k_b = 0xB000_0000_0000u64;
        owned_replace(k_a, 11, 101, 600 * 1024, false);
        owned_set_drip_frame(10);
        owned_replace(k_b, 12, 102, 600 * 1024, false);
        owned_index_set(13, k_b); // second live index onto kB
        owned_set_drip_frame(20);

        let mut pass = [0u32; 3];
        let mut scrub = [0u32; 3];
        let fr = owned_filter_retire(&[11, 102, 12], true, Some(&mut pass), Some(&mut scrub));
        assert_eq!(fr.kept, 1);
        assert_eq!(fr.pass_count, 2);
        assert_eq!(scrub[0], 102);
        assert_eq!(owned_res_get(k_a).unwrap().idle, 20);
        assert_eq!(owned_res_get(k_b).unwrap().idle, 20);

        // Evict un-idles referenced kB and evicts unreferenced kA.
        let ev = owned_evict(ONE_MIB);
        assert_eq!(ev, 1);
        assert!(!owned_res_contains(k_a));
        assert_eq!(owned_res_get(k_b).unwrap().idle, 0);
        let snap = owned_get_stats_snap();
        assert_eq!(snap.total_bytes, 600 * 1024);
        assert_eq!(snap.idle_bytes, 0);
        assert!(snap.peak_bytes >= snap.total_bytes);

        // Module unload flushes remaining idle entry regardless of budget.
        owned_filter_retire(&[13], true, None, None);
        owned_module_unloaded();
        let ev2 = owned_evict(MAX_BUDGET_BYTES);
        assert_eq!(ev2, 1);
        assert!(!owned_res_contains(k_b));
        assert_eq!(owned_get_stats_snap().total_bytes, 0);

        // Defer ring holds names for 3 drains before releasing on the 4th.
        let mut released = 0u32;
        for _ in 0..4 {
            let dc = owned_drain_advance();
            released += dc.due_count;
        }
        assert_eq!(released, 2);
    }

    #[test]
    fn vk_residency_clone_evict_restore_lifecycle() {
        let _g = TEST_GUARD.lock();
        reset_for_tests();
        vk_attach_device();
        let n1 = vk_alloc_name();
        let n2 = vk_alloc_name();
        assert_eq!(n1, VK_FIRST_NAME);
        assert_eq!(n2, VK_FIRST_NAME + 1);

        let e1 = VkTexEntryMetaPod {
            bytes: 4096,
            drawn: 5,
            gl: n1,
            image_id: 77,
            handle: 11,
            sampler_id: 3,
            w: 64,
            h: 64,
            mips: 1,
            fmt: cx_core::alloy::tex_owned::VK_FMT_RGBA8,
            ..VkTexEntryMetaPod::default()
        };
        vk_seat(e1, false, true);
        assert!(vk_resident(n1));
        assert_eq!(vk_bytes(n1), 4096);
        assert_eq!(vk_resident_image(n1), 77);

        // Clone shares image_id (refs == 2), so n1 is not evictable while cloned.
        let (cloned, _, _) = vk_clone_entry(n1, n2, 12, 4, VkSamplerDescPod::default());
        assert!(cloned);
        assert_eq!(vk_select_evict(4096, 100), 0);

        // Forgetting clone decrements refs to 1 without destroying image_id 77.
        let (found, unbind_h, destroy_img) = vk_forget(n2);
        assert!(found);
        assert_eq!(unbind_h, 12);
        assert_eq!(destroy_img, 0);

        // Now n1 is eligible for eviction.
        assert_eq!(vk_select_evict(4096, 100), 1);
        let mut cands = [VkEvictCandidatePod::default(); 2];
        assert_eq!(vk_copy_evict_candidates(&mut cands), 1);
        assert_eq!(cands[0].gl, n1);
        vk_free_victims(&[n1], 101);
        vk_evicted(&[n1]);
        assert!(!vk_resident(n1));
        assert_eq!(vk_parked_len(), 1);

        // Draw marks parked entry wanted, and restore seats it back.
        let (found_d, img_d, _) = vk_mark_drawn(n1, true, 102);
        assert!(found_d);
        assert_eq!(img_d, 0);
        assert!(vk_is_wanted(n1));
        let mut due = [VkTexEntryMetaPod::default(); 2];
        assert_eq!(vk_copy_due_restores(102, &mut due), 1);
        assert_eq!(due[0].gl, n1);
        assert!(vk_commit_restore(n1, 88, 22, 102));
        assert!(vk_resident(n1));
        assert_eq!(vk_parked_len(), 0);
    }

    /// Hours of loading, drawing, running out of room and losing the device, against a map of what each name should hold:
    /// a texture has its texels here exactly while it waits, they are the ones it was given, and nothing else is kept.
    #[test]
    fn texels_are_kept_exactly_while_their_texture_waits() {
        use alloc::collections::BTreeMap;
        const MIPS: usize = 3;
        let (steps, names) = if cfg!(miri) { (45, 12) } else { (60_000, 40) };
        let _g = TEST_GUARD.lock();
        reset_for_tests();
        vk_attach_device();
        // The oracle: a name's texels level by level, and whether it is on the device.
        let mut want: BTreeMap<u32, (bool, [Vec<u8>; MIPS])> = BTreeMap::new();
        let (mut x, mut image, mut seen) = (0x9E37_79B9_7F4A_7C15u64, 0u32, [0u32; 7]);
        let mut roll = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        let texels = |r: u64| core::array::from_fn(|l| alloc::vec![r as u8 ^ l as u8; 1 + (r as usize >> l) % 97]);
        for step in 0..steps {
            let gl = 1 + roll(names) as u32;
            let what = [0, 0, 1, 1, 2, 3, 3, 4, 5, 5, 5][roll(11) as usize];
            image += 1;
            let mut entry = VkTexEntryMetaPod { bytes: 100, drawn: step, gl, mips: MIPS as i32, ..Default::default() };
            match what {
                // A new texture has room, or waits for it with what it was given.
                0 | 1 => {
                    vk_forget(gl);
                    let t: [Vec<u8>; MIPS] = texels(roll(1 << 20));
                    if what == 0 {
                        (entry.image_id, entry.handle) = (image, image);
                        vk_seat(entry, false, true);
                    } else {
                        vk_park(entry, true, b"new");
                        assert!((0..MIPS).all(|l| vk_keep_level(gl, l, &t[l])));
                    }
                    want.insert(gl, (what == 0, t));
                }
                2 => {
                    vk_forget(gl);
                    want.remove(&gl);
                }
                // An eviction reads all its victims and frees the first few, as one the device refuses half way does.
                3 => {
                    let n = vk_select_evict(100 * (1 + roll(5) as i64), step - 20);
                    let mut c = alloc::vec![VkEvictCandidatePod::default(); n];
                    assert_eq!(vk_copy_evict_candidates(&mut c), n);
                    for v in &c {
                        for (l, t) in want[&v.gl].1.iter().enumerate() {
                            let to = vk_evict_level(v.gl, MIPS, l, t.len());
                            // SAFETY: room for `t.len()` bytes, good until the end of the eviction below.
                            unsafe { core::ptr::copy_nonoverlapping(t.as_ptr(), to, t.len()) };
                        }
                    }
                    let freed: Vec<u32> = c.iter().take(roll(n as u64 + 1) as usize).map(|v| v.gl).collect();
                    vk_free_victims(&freed, step);
                    vk_evicted(&freed);
                    for gl in freed {
                        want.get_mut(&gl).unwrap().0 = false;
                        seen[6] += 1;
                    }
                }
                // Rarely, the device is lost, and every texture with it.
                4 if roll(200) == 0 => {
                    vk_attach_device();
                    want.clear();
                }
                4 => {}
                // Draws ask for what waits, and the frame's end puts back what is due unless the device refuses again.
                _ => {
                    vk_mark_drawn(gl, true, step);
                    let mut due = [VkTexEntryMetaPod::default(); 40];
                    let n = vk_copy_due_restores(step, &mut due);
                    for e in &due[..n] {
                        let (on, t) = want.get_mut(&e.gl).unwrap();
                        assert!(!*on);
                        for (l, t) in t.iter().enumerate() {
                            let (at, len) = vk_kept_level(e.gl, l);
                            // SAFETY: a level kept for a name that waits, read before anything is dropped.
                            assert_eq!(unsafe { core::slice::from_raw_parts(at, len) }, &t[..]);
                        }
                        if roll(3) == 0 {
                            vk_defer_restore(e.gl, step + 30);
                        } else {
                            image += 1;
                            assert!(vk_commit_restore(e.gl, image, image, step));
                            *on = true;
                        }
                    }
                }
            }
            seen[what] += 1;
            let waits = want.values().filter(|w| !w.0);
            let bytes: usize = waits.clone().flat_map(|w| &w.1).map(Vec::len).sum();
            assert_eq!((vk_kept_sums(), vk_parked_len()), ((bytes, waits.clone().count()), waits.count()), "step {step}, {what}");
            assert!(want.iter().all(|(&gl, w)| vk_resident(gl) == w.0));
        }
        assert!(cfg!(miri) || seen.iter().all(|&n| n > 5), "{seen:?}");
        vk_attach_device();
        assert_eq!((vk_kept_sums(), vk_parked_len()), ((0, 0), 0), "the device takes them all with it");
    }
}
