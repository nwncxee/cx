//! Verus-verified Vulkan descriptor-set cache and pool retirement state machine
//! (`managed/Graphics/Vulkan/VkBackend.SetCache.cs`).

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SETS_PER_POOL: u32 = 4096;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CACHE_BUCKETS: usize = 4096;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CACHE_BUCKET_MASK: usize = CACHE_BUCKETS - 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CACHE_ENTRIES: usize = 1_048_576;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CACHE_KEYS: usize = 16_777_216;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BindingKey {
    pub binding: u32,
    pub desc_type: u32,
    pub layout: u32,
    pub _pad: u32,
    pub object: u64,
    pub sampler: u64,
    pub offset: u64,
    pub range: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheEntry {
    pub at: usize,
    pub len: usize,
    pub set: u64,
    pub hash: u32,
    pub next: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SparePool {
    pub at: i64,
    pub pool: u64,
}

#[derive(Debug)]
pub struct SetCache {
    pub buckets: Vec<i32>,
    pub entries: Vec<CacheEntry>,
    pub keys: Vec<BindingKey>,
}

#[derive(Debug)]
pub struct SetPoolBook {
    pub pool: u64,
    pub left: u32,
    pub stale: bool,
    pub retired: i32,
    pub spare: Vec<SparePool>,
    pub cache: SetCache,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExBindingKey(BindingKey);

    #[verifier::external_type_specification]
    pub struct ExCacheEntry(CacheEntry);

    #[verifier::external_type_specification]
    pub struct ExSparePool(SparePool);

    #[verifier::external_type_specification]
    pub struct ExSetCache(SetCache);

    #[verifier::external_type_specification]
    pub struct ExSetPoolBook(SetPoolBook);

    pub open spec fn binding_key_eq(a: BindingKey, b: BindingKey) -> bool {
        a.binding == b.binding
            && a.desc_type == b.desc_type
            && a.layout == b.layout
            && a.object == b.object
            && a.sampler == b.sampler
            && a.offset == b.offset
            && a.range == b.range
    }

    pub open spec fn slice_matches_entry(keys: Seq<BindingKey>, e: CacheEntry, query: Seq<BindingKey>) -> bool {
        e.len == query.len()
            && (e.at as int) + (e.len as int) <= keys.len()
            && (forall|k: int| 0 <= k < query.len() ==> binding_key_eq(keys[(e.at as int) + k], query[k]))
    }

    pub open spec fn entry_has_object(keys: Seq<BindingKey>, e: CacheEntry, obj: u64) -> bool {
        exists|j: int| #![trigger keys[j]]
            (e.at as int) <= j && j < (e.at as int) + (e.len as int) && j < keys.len() && keys[j].object == obj
    }

    pub open spec fn entry_has_sampler(keys: Seq<BindingKey>, e: CacheEntry, sampler: u64) -> bool {
        exists|j: int| #![trigger keys[j]]
            (e.at as int) <= j && j < (e.at as int) + (e.len as int) && j < keys.len() && keys[j].sampler == sampler
    }

    pub open spec fn set_cache_wf(c: &SetCache) -> bool {
        c.buckets.len() == CACHE_BUCKETS
            && c.entries.len() <= MAX_CACHE_ENTRIES
            && c.keys.len() <= MAX_CACHE_KEYS
            && (forall|b: int| 0 <= b < CACHE_BUCKETS as int ==>
                -1 <= c.buckets[b] && (c.buckets[b] as int) < c.entries.len() as int)
            && (forall|i: int| 0 <= i < c.entries.len() as int ==> (
                (c.entries[i].at as int) + (c.entries[i].len as int) <= c.keys.len() as int
                    && -1 <= c.entries[i].next
                    && (c.entries[i].next as int) < i
            ))
    }

    pub open spec fn set_pool_wf(p: &SetPoolBook) -> bool {
        p.left <= SETS_PER_POOL
            && set_cache_wf(&p.cache)
    }

    proof fn lemma_bucket_mask(h: u32)
        ensures
            ((h as usize) & CACHE_BUCKET_MASK) < CACHE_BUCKETS,
    {
        assert(((h as usize) & 4095usize) < 4096usize) by (bit_vector);
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == binding_key_eq(a, b),
))]
fn key_eq(a: BindingKey, b: BindingKey) -> bool {
    a.binding == b.binding
        && a.desc_type == b.desc_type
        && a.layout == b.layout
        && a.object == b.object
        && a.sampler == b.sampler
        && a.offset == b.offset
        && a.range == b.range
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn hash_keys(keys: &[BindingKey]) -> u32 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325u64;
    let mut i: usize = 0;
    while i < keys.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= keys.len()]);
            verus_builtin::decreases(keys.len() - i);
        });
        let k = keys[i];
        let w0 = (k.binding as u64) | ((k.desc_type as u64) << 32);
        let w1 = k.layout as u64;
        h = (h ^ w0).wrapping_mul(0x0000_0100_0000_01b3u64);
        h = (h ^ w1).wrapping_mul(0x0000_0100_0000_01b3u64);
        h = (h ^ k.object).wrapping_mul(0x0000_0100_0000_01b3u64);
        h = (h ^ k.sampler).wrapping_mul(0x0000_0100_0000_01b3u64);
        h = (h ^ k.offset).wrapping_mul(0x0000_0100_0000_01b3u64);
        h = (h ^ k.range).wrapping_mul(0x0000_0100_0000_01b3u64);
        i += 1;
    }
    (h ^ (h >> 32)) as u32
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        set_cache_wf(&r),
        r.entries.len() == 0,
        r.keys.len() == 0,
))]
pub fn new_set_cache() -> SetCache {
    SetCache {
        buckets: vec![-1i32; CACHE_BUCKETS],
        entries: Vec::new(),
        keys: Vec::new(),
    }
}

impl SetCache {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_set_cache()
    }

    /// Look up `query` under precomputed `hash`. Returns `Some(set)` only when a non-tombstoned
    /// entry with identical binding-key sequence exists in the cache.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            set_cache_wf(self),
        ensures
            r.is_some() ==> (exists|idx: int|
                0 <= idx < self.entries.len() as int
                    && self.entries[idx].set != 0u64
                    && self.entries[idx].set == r.unwrap()
                    && slice_matches_entry(self.keys@, self.entries[idx], query@)),
            self.entries.len() == 0 ==> r.is_none(),
    ))]
    pub fn try_get_hashed(&self, query: &[BindingKey], hash: u32) -> Option<u64> {
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_bucket_mask(hash);
        }
        let b = (hash as usize) & CACHE_BUCKET_MASK;
        let mut i: i32 = self.buckets[b];
        while i >= 0 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    set_cache_wf(self),
                    -1 <= i && (i as int) < self.entries.len() as int,
                ]);
                verus_builtin::decreases(i + 1);
            });
            let idx = i as usize;
            let e = self.entries[idx];
            if e.set != 0 && e.hash == hash && e.len == query.len() {
                let mut same = true;
                let mut k: usize = 0;
                while k < query.len() && same {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            set_cache_wf(self),
                            idx < self.entries.len(),
                            e == self.entries[idx as int],
                            e.set != 0u64,
                            e.len == query.len(),
                            e.at + e.len <= self.keys.len(),
                            k <= query.len(),
                            same ==> (forall|j: int| 0 <= j < k as int ==> binding_key_eq(self.keys@[(e.at as int) + j], query@[j])),
                        ]);
                        verus_builtin::decreases(query.len() - k);
                    });
                    if !key_eq(self.keys[e.at + k], query[k]) {
                        same = false;
                    }
                    k += 1;
                }
                if same {
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert(k == query.len());
                        assert(slice_matches_entry(self.keys@, self.entries[idx as int], query@));
                    }
                    return Some(e.set);
                }
            }
            i = e.next;
        }
        None
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            set_cache_wf(self),
        ensures
            r.is_some() ==> (exists|idx: int|
                0 <= idx < self.entries.len() as int
                    && self.entries[idx].set != 0u64
                    && self.entries[idx].set == r.unwrap()
                    && slice_matches_entry(self.keys@, self.entries[idx], query@)),
            self.entries.len() == 0 ==> r.is_none(),
    ))]
    pub fn try_get(&self, query: &[BindingKey]) -> Option<u64> {
        let h = hash_keys(query);
        self.try_get_hashed(query, h)
    }

    /// Insert `(query, set)` under `hash`. Returns `false` if the cache hit its safety cap.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            set_cache_wf(old(self)),
        ensures
            set_cache_wf(final(self)),
            r ==> (
                final(self).entries.len() == old(self).entries.len() + 1
                    && final(self).keys.len() == old(self).keys.len() + query.len()
                    && final(self).entries[old(self).entries.len() as int].set == set
                    && slice_matches_entry(final(self).keys@, final(self).entries[old(self).entries.len() as int], query@)
            ),
    ))]
    pub fn add_hashed(&mut self, query: &[BindingKey], hash: u32, set: u64) -> bool {
        if self.entries.len() >= MAX_CACHE_ENTRIES || query.len() > MAX_CACHE_KEYS - self.keys.len() {
            return false;
        }
        let at = self.keys.len();
        let mut k: usize = 0;
        while k < query.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    k <= query.len(),
                    at == old(self).keys.len(),
                    self.keys.len() == at + k,
                    self.entries@ == old(self).entries@,
                    self.buckets@ == old(self).buckets@,
                    set_cache_wf(old(self)),
                    at + query.len() <= MAX_CACHE_KEYS,
                    forall|j: int| 0 <= j < at as int ==> self.keys[j] == old(self).keys[j],
                    forall|j: int| 0 <= j < k as int ==> binding_key_eq(self.keys[(at as int) + j], query[j]),
                ]);
                verus_builtin::decreases(query.len() - k);
            });
            self.keys.push(query[k]);
            k += 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_bucket_mask(hash);
            assert(self.entries.len() < MAX_CACHE_ENTRIES);
            assert(MAX_CACHE_ENTRIES <= i32::MAX as usize);
        }
        let b = (hash as usize) & CACHE_BUCKET_MASK;
        let prev = self.buckets[b];
        let idx = self.entries.len();
        self.entries.push(CacheEntry {
            at,
            len: query.len(),
            set,
            hash,
            next: prev,
        });
        self.buckets[b] = idx as i32;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.entries.len() == idx + 1);
            assert(forall|j: int| 0 <= j < idx as int ==> (
                self.entries[j] == old(self).entries[j]
                    && (self.entries[j].at as int) + (self.entries[j].len as int) <= self.keys.len() as int
                    && -1 <= self.entries[j].next
                    && (self.entries[j].next as int) < j
            ));
            assert((self.entries[idx as int].at as int) + (self.entries[idx as int].len as int) <= self.keys.len() as int);
            assert(-1 <= self.entries[idx as int].next && (self.entries[idx as int].next as int) < idx as int);
            assert(slice_matches_entry(self.keys@, self.entries[idx as int], query@));
        }
        true
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            set_cache_wf(old(self)),
        ensures
            set_cache_wf(final(self)),
            r ==> (
                final(self).entries.len() == old(self).entries.len() + 1
                    && final(self).entries[old(self).entries.len() as int].set == set
                    && slice_matches_entry(final(self).keys@, final(self).entries[old(self).entries.len() as int], query@)
            ),
    ))]
    pub fn add(&mut self, query: &[BindingKey], set: u64) -> bool {
        let h = hash_keys(query);
        self.add_hashed(query, h, set)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            set_cache_wf(old(self)),
        ensures
            set_cache_wf(final(self)),
            final(self).entries.len() == 0,
            final(self).keys.len() == 0,
            forall|b: int| 0 <= b < CACHE_BUCKETS as int ==> final(self).buckets[b] == -1,
    ))]
    pub fn clear(&mut self) {
        self.entries.clear();
        self.keys.clear();
        let mut i: usize = 0;
        while i < CACHE_BUCKETS {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    self.buckets.len() == CACHE_BUCKETS,
                    self.entries.len() == 0,
                    self.keys.len() == 0,
                    i <= CACHE_BUCKETS,
                    forall|b: int| 0 <= b < i as int ==> self.buckets[b] == -1,
                ]);
                verus_builtin::decreases(CACHE_BUCKETS - i);
            });
            self.buckets[i] = -1;
            i += 1;
        }
    }

    /// Tombstone every cached entry whose binding-key sequence references Vulkan object `obj`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            set_cache_wf(old(self)),
        ensures
            set_cache_wf(final(self)),
            final(self).buckets@ == old(self).buckets@,
            final(self).keys@ == old(self).keys@,
            final(self).entries.len() == old(self).entries.len(),
            forall|i: int|
                #![trigger final(self).entries@[i]]
                #![trigger old(self).entries@[i]]
                0 <= i < final(self).entries.len() as int ==> (
                    final(self).entries@[i].at == old(self).entries@[i].at
                        && final(self).entries@[i].len == old(self).entries@[i].len
                        && final(self).entries@[i].hash == old(self).entries@[i].hash
                        && final(self).entries@[i].next == old(self).entries@[i].next
                        && (entry_has_object(old(self).keys@, old(self).entries@[i], obj)
                            ==> final(self).entries@[i].set == 0u64)
                        && (!entry_has_object(old(self).keys@, old(self).entries@[i], obj)
                            ==> final(self).entries@[i].set == old(self).entries@[i].set)
                ),
    ))]
    pub fn invalidate_object(&mut self, obj: u64) {
        let n = self.entries.len();
        let mut i: usize = 0;
        while i < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    set_cache_wf(self),
                    self.buckets@ == old(self).buckets@,
                    self.keys@ == old(self).keys@,
                    n == self.entries.len(),
                    self.entries.len() == old(self).entries.len(),
                    i <= n,
                    forall|idx: int|
                        #![trigger self.entries@[idx]]
                        #![trigger old(self).entries@[idx]]
                        0 <= idx < i as int ==> (
                            self.entries@[idx].at == old(self).entries@[idx].at
                                && self.entries@[idx].len == old(self).entries@[idx].len
                                && self.entries@[idx].hash == old(self).entries@[idx].hash
                                && self.entries@[idx].next == old(self).entries@[idx].next
                                && (entry_has_object(old(self).keys@, old(self).entries@[idx], obj)
                                    ==> self.entries@[idx].set == 0u64)
                                && (!entry_has_object(old(self).keys@, old(self).entries@[idx], obj)
                                    ==> self.entries@[idx].set == old(self).entries@[idx].set)
                        ),
                    forall|idx: int|
                        #![trigger self.entries@[idx]]
                        i as int <= idx < n as int ==> self.entries@[idx] == old(self).entries@[idx],
                ]);
                verus_builtin::decreases(n - i);
            });
            let mut e = self.entries[i];
            if e.set != 0 {
                let mut k: usize = 0;
                let mut hit = false;
                while k < e.len && !hit {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            set_cache_wf(self),
                            i < self.entries.len(),
                            e == self.entries@[i as int],
                            e.at + e.len <= self.keys.len(),
                            k <= e.len,
                            hit ==> entry_has_object(self.keys@, e, obj),
                            !hit ==> (forall|j: int|
                                #![trigger self.keys@[j]]
                                (e.at as int) <= j && j < (e.at as int) + (k as int) ==> self.keys@[j].object != obj),
                        ]);
                        verus_builtin::decreases(e.len - k);
                    });
                    if self.keys[e.at + k].object == obj {
                        hit = true;
                        #[cfg(verus_keep_ghost)]
                        proof! {
                            let j0: int = (e.at as int) + (k as int);
                            assert((e.at as int) <= j0 && j0 < (e.at as int) + (e.len as int) && j0 < self.keys.len() && self.keys@[j0].object == obj);
                            assert(entry_has_object(self.keys@, e, obj));
                        }
                    }
                    k += 1;
                }
                #[cfg(verus_keep_ghost)]
                proof! {
                    if !hit {
                        assert(k == e.len);
                        assert(!entry_has_object(self.keys@, e, obj));
                    }
                }
                if hit {
                    e.set = 0;
                    self.entries[i] = e;
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert(set_cache_wf(self));
                    }
                }
            }
            i += 1;
        }
    }

    /// Tombstone every cached entry whose binding-key sequence references Vulkan sampler `sampler`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            set_cache_wf(old(self)),
        ensures
            set_cache_wf(final(self)),
            final(self).buckets@ == old(self).buckets@,
            final(self).keys@ == old(self).keys@,
            final(self).entries.len() == old(self).entries.len(),
            forall|i: int|
                #![trigger final(self).entries@[i]]
                #![trigger old(self).entries@[i]]
                0 <= i < final(self).entries.len() as int ==> (
                    final(self).entries@[i].at == old(self).entries@[i].at
                        && final(self).entries@[i].len == old(self).entries@[i].len
                        && final(self).entries@[i].hash == old(self).entries@[i].hash
                        && final(self).entries@[i].next == old(self).entries@[i].next
                        && (entry_has_sampler(old(self).keys@, old(self).entries@[i], sampler)
                            ==> final(self).entries@[i].set == 0u64)
                        && (!entry_has_sampler(old(self).keys@, old(self).entries@[i], sampler)
                            ==> final(self).entries@[i].set == old(self).entries@[i].set)
                ),
    ))]
    pub fn invalidate_sampler(&mut self, sampler: u64) {
        let n = self.entries.len();
        let mut i: usize = 0;
        while i < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    set_cache_wf(self),
                    self.buckets@ == old(self).buckets@,
                    self.keys@ == old(self).keys@,
                    n == self.entries.len(),
                    self.entries.len() == old(self).entries.len(),
                    i <= n,
                    forall|idx: int|
                        #![trigger self.entries@[idx]]
                        #![trigger old(self).entries@[idx]]
                        0 <= idx < i as int ==> (
                            self.entries@[idx].at == old(self).entries@[idx].at
                                && self.entries@[idx].len == old(self).entries@[idx].len
                                && self.entries@[idx].hash == old(self).entries@[idx].hash
                                && self.entries@[idx].next == old(self).entries@[idx].next
                                && (entry_has_sampler(old(self).keys@, old(self).entries@[idx], sampler)
                                    ==> self.entries@[idx].set == 0u64)
                                && (!entry_has_sampler(old(self).keys@, old(self).entries@[idx], sampler)
                                    ==> self.entries@[idx].set == old(self).entries@[idx].set)
                        ),
                    forall|idx: int|
                        #![trigger self.entries@[idx]]
                        i as int <= idx < n as int ==> self.entries@[idx] == old(self).entries@[idx],
                ]);
                verus_builtin::decreases(n - i);
            });
            let mut e = self.entries[i];
            if e.set != 0 {
                let mut k: usize = 0;
                let mut hit = false;
                while k < e.len && !hit {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            set_cache_wf(self),
                            i < self.entries.len(),
                            e == self.entries@[i as int],
                            e.at + e.len <= self.keys.len(),
                            k <= e.len,
                            hit ==> entry_has_sampler(self.keys@, e, sampler),
                            !hit ==> (forall|j: int|
                                #![trigger self.keys@[j]]
                                (e.at as int) <= j && j < (e.at as int) + (k as int) ==> self.keys@[j].sampler != sampler),
                        ]);
                        verus_builtin::decreases(e.len - k);
                    });
                    if self.keys[e.at + k].sampler == sampler {
                        hit = true;
                        #[cfg(verus_keep_ghost)]
                        proof! {
                            let j0: int = (e.at as int) + (k as int);
                            assert((e.at as int) <= j0 && j0 < (e.at as int) + (e.len as int) && j0 < self.keys.len() && self.keys@[j0].sampler == sampler);
                            assert(entry_has_sampler(self.keys@, e, sampler));
                        }
                    }
                    k += 1;
                }
                #[cfg(verus_keep_ghost)]
                proof! {
                    if !hit {
                        assert(k == e.len);
                        assert(!entry_has_sampler(self.keys@, e, sampler));
                    }
                }
                if hit {
                    e.set = 0;
                    self.entries[i] = e;
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert(set_cache_wf(self));
                    }
                }
            }
            i += 1;
        }
    }
}

#[cfg(not(verus_keep_ghost))]
impl Default for SetCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        set_pool_wf(&r),
        r.pool == initial_pool,
        r.left == SETS_PER_POOL,
        !r.stale,
        r.retired == 0,
        r.spare.len() == 0,
))]
pub fn new_set_pool_book(initial_pool: u64) -> SetPoolBook {
    SetPoolBook {
        pool: initial_pool,
        left: SETS_PER_POOL,
        stale: false,
        retired: 0,
        spare: Vec::new(),
        cache: new_set_cache(),
    }
}

impl SetPoolBook {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(initial_pool: u64) -> Self {
        new_set_pool_book(initial_pool)
    }

    /// Pop the most recently added spare descriptor pool whose timeline stamp `at <= completed`.
    /// Never returns a pool still reachable by an in-flight submit.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            set_pool_wf(old(self)),
        ensures
            set_pool_wf(final(self)),
            r.is_some() ==> (exists|idx: int|
                0 <= idx < old(self).spare.len() as int
                    && old(self).spare[idx].at <= completed
                    && old(self).spare[idx].pool == r.unwrap()),
            r.is_none() ==> (
                final(self).spare@ == old(self).spare@
                    && (forall|idx: int| 0 <= idx < old(self).spare.len() as int ==> old(self).spare[idx].at > completed)
            ),
    ))]
    pub fn take_spare_if_passed(&mut self, completed: i64) -> Option<u64> {
        let mut i: usize = self.spare.len();
        while i > 0 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    set_pool_wf(self),
                    self.spare@ == old(self).spare@,
                    i <= self.spare.len(),
                    forall|j: int| i as int <= j < self.spare.len() as int ==> self.spare[j].at > completed,
                ]);
                verus_builtin::decreases(i);
            });
            i -= 1;
            if self.spare[i].at <= completed {
                let sp = self.spare.remove(i);
                return Some(sp.pool);
            }
        }
        None
    }

    /// Retire the current descriptor pool under `retire_at`, install `fresh_pool`,
    /// clear the set cache, and reset `left` and `stale`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            set_pool_wf(old(self)),
        ensures
            set_pool_wf(final(self)),
            final(self).pool == fresh_pool,
            final(self).left == SETS_PER_POOL,
            !final(self).stale,
            final(self).cache.entries.len() == 0,
            final(self).spare.len() == old(self).spare.len() + 1,
            final(self).spare[old(self).spare.len() as int] == (SparePool { at: retire_at, pool: old(self).pool }),
    ))]
    pub fn install_fresh_pool(&mut self, fresh_pool: u64, retire_at: i64) {
        let old_pool = self.pool;
        self.spare.push(SparePool {
            at: retire_at,
            pool: old_pool,
        });
        self.pool = fresh_pool;
        self.cache.clear();
        self.left = SETS_PER_POOL;
        self.stale = false;
        if self.retired < i32::MAX {
            self.retired += 1;
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            set_pool_wf(old(self)),
            old(self).left > 0,
        ensures
            set_pool_wf(final(self)),
            final(self).left == old(self).left - 1,
    ))]
    pub fn consume_set(&mut self) {
        self.left -= 1;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            set_pool_wf(old(self)),
        ensures
            set_pool_wf(final(self)),
            r == old(self).retired,
            final(self).retired == 0,
    ))]
    pub fn take_retired(&mut self) -> i32 {
        let r = self.retired;
        self.retired = 0;
        r
    }

    /// Tombstone every cached set referencing Vulkan object `obj` without retiring the active pool.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            set_pool_wf(old(self)),
        ensures
            set_pool_wf(final(self)),
            final(self).pool == old(self).pool,
            final(self).left == old(self).left,
            final(self).stale == old(self).stale,
            final(self).retired == old(self).retired,
            final(self).spare@ == old(self).spare@,
            final(self).cache.buckets@ == old(self).cache.buckets@,
            final(self).cache.keys@ == old(self).cache.keys@,
            final(self).cache.entries.len() == old(self).cache.entries.len(),
            forall|i: int|
                #![trigger final(self).cache.entries@[i]]
                #![trigger old(self).cache.entries@[i]]
                0 <= i < final(self).cache.entries.len() as int ==> (
                    (entry_has_object(old(self).cache.keys@, old(self).cache.entries@[i], obj)
                        ==> final(self).cache.entries@[i].set == 0u64)
                    && (!entry_has_object(old(self).cache.keys@, old(self).cache.entries@[i], obj)
                        ==> final(self).cache.entries@[i].set == old(self).cache.entries@[i].set)
                ),
    ))]
    pub fn invalidate_object(&mut self, obj: u64) {
        self.cache.invalidate_object(obj);
    }

    /// Tombstone every cached set referencing Vulkan sampler `sampler` without retiring the active pool.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            set_pool_wf(old(self)),
        ensures
            set_pool_wf(final(self)),
            final(self).pool == old(self).pool,
            final(self).left == old(self).left,
            final(self).stale == old(self).stale,
            final(self).retired == old(self).retired,
            final(self).spare@ == old(self).spare@,
            final(self).cache.buckets@ == old(self).cache.buckets@,
            final(self).cache.keys@ == old(self).cache.keys@,
            final(self).cache.entries.len() == old(self).cache.entries.len(),
            forall|i: int|
                #![trigger final(self).cache.entries@[i]]
                #![trigger old(self).cache.entries@[i]]
                0 <= i < final(self).cache.entries.len() as int ==> (
                    (entry_has_sampler(old(self).cache.keys@, old(self).cache.entries@[i], sampler)
                        ==> final(self).cache.entries@[i].set == 0u64)
                    && (!entry_has_sampler(old(self).cache.keys@, old(self).cache.entries@[i], sampler)
                        ==> final(self).cache.entries@[i].set == old(self).cache.entries@[i].set)
                ),
    ))]
    pub fn invalidate_sampler(&mut self, sampler: u64) {
        self.cache.invalidate_sampler(sampler);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(binding: u32, obj: u64) -> BindingKey {
        BindingKey {
            binding,
            desc_type: 1,
            layout: 5,
            _pad: 0,
            object: obj,
            sampler: 3,
            offset: 0,
            range: 0,
        }
    }

    fn key_with_sampler(binding: u32, obj: u64, sampler: u64) -> BindingKey {
        BindingKey {
            binding,
            desc_type: 1,
            layout: 5,
            _pad: 0,
            object: obj,
            sampler,
            offset: 0,
            range: 0,
        }
    }

    #[test]
    fn set_cache_matches_selfcheck_contract() {
        let mut c = SetCache::new();
        let a = [key(1, 7), key(2, 7), key(3, 7), key(4, 7)];
        let b = [key(1, 7), key(2, 7), key(3, 7), key(4, 8)];
        let ext = [key(1, 7), key(2, 7), key(3, 7), key(4, 7), key(5, 7)];
        assert_eq!(c.try_get(&a), None);
        assert!(c.add(&a, 11));
        assert_eq!(c.try_get(&a), Some(11));
        assert_eq!(c.try_get(&b), None);
        assert_eq!(c.try_get(&a[..3]), None);
        assert_eq!(c.try_get(&ext), None);
        assert!(c.add(&b, 12));
        assert!(c.add_hashed(&a[..1], 7, 13));
        assert!(c.add_hashed(&a[..2], 7, 14));
        assert_eq!(c.try_get_hashed(&a[..1], 7), Some(13));
        assert_eq!(c.try_get_hashed(&a[..2], 7), Some(14));
        assert_eq!(c.try_get(&a), Some(11));
        assert_eq!(c.try_get(&b), Some(12));
        c.clear();
        assert_eq!(c.try_get(&a), None);
        assert_eq!(c.try_get(&b), None);
        assert_eq!(c.try_get_hashed(&a[..1], 7), None);
        assert!(c.add(&b, 21));
        assert_eq!(c.try_get(&b), Some(21));
        assert_eq!(c.try_get(&a), None);
    }

    #[test]
    fn set_cache_invalidate_object_and_sampler_selective() {
        let mut p = SetPoolBook::new(100);
        let a = [key_with_sampler(1, 7, 3), key_with_sampler(2, 9, 3)];
        let b = [key_with_sampler(1, 7, 3), key_with_sampler(2, 8, 4)];
        let c = [key_with_sampler(1, 10, 4), key_with_sampler(2, 11, 5)];

        // Share hash bucket 7 across colliding keys so tombstoning preserves next links.
        assert!(p.cache.add_hashed(&a, 7, 11));
        assert!(p.cache.add_hashed(&b, 7, 12));
        assert!(p.cache.add(&c, 13));

        // Invalidating object 8 tombstones only `b`, leaving `a` (same bucket) and `c` intact.
        p.invalidate_object(8);
        assert!(!p.stale);
        assert_eq!(p.cache.try_get_hashed(&a, 7), Some(11));
        assert_eq!(p.cache.try_get_hashed(&b, 7), None);
        assert_eq!(p.cache.try_get(&c), Some(13));

        // Re-adding `b` after tombstone works cleanly.
        assert!(p.cache.add_hashed(&b, 7, 14));
        assert_eq!(p.cache.try_get_hashed(&b, 7), Some(14));
        assert_eq!(p.cache.try_get_hashed(&a, 7), Some(11));

        // Invalidating sampler 4 tombstones `b` and `c`, leaving `a` intact.
        p.invalidate_sampler(4);
        assert!(!p.stale);
        assert_eq!(p.cache.try_get_hashed(&a, 7), Some(11));
        assert_eq!(p.cache.try_get_hashed(&b, 7), None);
        assert_eq!(p.cache.try_get(&c), None);
    }

    #[test]
    fn set_pool_spare_retirement_respects_timeline() {
        let mut p = SetPoolBook::new(100);
        p.stale = true;
        p.install_fresh_pool(200, 10);
        assert_eq!(p.pool, 200);
        assert!(!p.stale);
        assert_eq!(p.left, SETS_PER_POOL);
        assert_eq!(p.take_spare_if_passed(9), None);
        assert_eq!(p.take_spare_if_passed(10), Some(100));
        assert_eq!(p.take_spare_if_passed(100), None);
    }
}
