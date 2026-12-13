//! Verus-verified O(1) indexed border-2DA matcher and overflow-free perimeter coordinate
//! planner for `CNWCArea::LoadBorder` / `CNWCArea::ReloadBorder`.
//!
//! Replaces O(perimeter * rows * 6) repeated string allocations and linear 2DA scans with
//! a flat open-addressed hash table keyed on lowercased `(Corner1, Corner2, Edge)` tuples.
//! Preserves exact row-priority and direct-before-swapped tie-breaking semantics.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Maximum playable area dimension along X or Y (engine limit: `1..=32` tiles).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_AREA_DIM: usize = 32;

/// Border ring thickness in tiles on each side of the playable area.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BORDER_RING: i32 = 5;

/// Maximum `<tileset>_Edge.2da` rows indexed in one border table.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_BORDER_ROWS: usize = 4096;

/// Maximum length in bytes of a single corner or edge key string.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_KEY_BYTES: usize = 64;

/// Maximum length in bytes of a border model ResRef/name string.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_MODEL_BYTES: usize = 64;

/// Minimum power-of-two slot capacity for `BorderTableIndex`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_TABLE_CAP: usize = 16;

/// Maximum power-of-two slot capacity (`16384 = 2^14`, holding up to `2 * 4096` keys at <= 50% load).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TABLE_CAP: usize = 16_384;

/// Maximum arena byte budget per border table (2 MiB).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ARENA_BYTES: usize = 2 * 1024 * 1024;

/// Perimeter strip identifiers matching `CNWCArea::LoadBorder` pass order.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STRIP_WEST: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STRIP_EAST: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STRIP_SOUTH: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STRIP_NORTH: u8 = 3;

/// Packed `(Corner1, Corner2, Edge)` slice offsets inside the contiguous lowercase byte arena.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeySpan {
    pub off: u32,
    pub c1_len: u16,
    pub c2_len: u16,
    pub edge_len: u16,
}

/// One open-addressed hash table slot storing a direct or swapped border 2DA entry.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BorderSlot {
    pub hash: u64,
    pub key: KeySpan,
    pub row: u32,
    pub height: i32,
    pub model_off: u32,
    pub model_len: u16,
    pub swapped: bool,
    pub occupied: bool,
}

/// Result of an O(1) `(Corner1, Corner2, Edge)` lookup.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BorderMatch {
    pub row: u32,
    pub swapped: bool,
    pub height: i32,
    pub model_off: u32,
    pub model_len: u16,
}

/// One perimeter tile placement with verified reference index into the playable `w * h` tile array.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BorderCoord {
    pub strip: u8,
    pub grid_x: i32,
    pub grid_y: i32,
    pub ref_tile_idx: usize,
    pub corner1_present: bool,
    pub corner2_present: bool,
    pub edge_present: bool,
}

/// Flat open-addressed hash index for `<tileset>_Edge.2da` border lookups.
#[derive(Clone, Debug)]
pub struct BorderTableIndex {
    pub slots: Vec<BorderSlot>,
    pub arena: Vec<u8>,
    pub cap: usize,
    pub mask: usize,
    pub len: usize,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExKeySpan(KeySpan);

    #[verifier::external_type_specification]
    pub struct ExBorderSlot(BorderSlot);

    #[verifier::external_type_specification]
    pub struct ExBorderMatch(BorderMatch);

    #[verifier::external_type_specification]
    pub struct ExBorderCoord(BorderCoord);

    #[verifier::external_type_specification]
    pub struct ExBorderTableIndex(BorderTableIndex);

    pub open spec fn spec_ascii_lower(b: u8) -> u8 {
        if 65u8 <= b && b <= 90u8 { (b + 32) as u8 } else { b }
    }

    pub open spec fn is_pow2(n: usize) -> bool {
        n > 0 && (n & sub(n, 1usize)) == 0usize
    }

    pub open spec fn spec_mul64(a: u64, b: u64) -> u64 {
        (((a as int) * (b as int)) % ((u64::MAX as int) + 1)) as u64
    }

    pub open spec fn spec_fnv1a_byte(h: u64, b: u8) -> u64 {
        spec_mul64(h ^ (b as u64), 0x0000_0100_0000_01b3u64)
    }

    pub open spec fn spec_fnv1a_lower_prefix(s: Seq<u8>, len: int, init: u64) -> u64
        decreases if len > 0 { len } else { 0 },
    {
        if len <= 0 {
            init
        } else {
            spec_fnv1a_byte(
                spec_fnv1a_lower_prefix(s, len - 1, init),
                spec_ascii_lower(s[len - 1]),
            )
        }
    }

    pub open spec fn spec_hash_border_key(c1: Seq<u8>, c2: Seq<u8>, edge: Seq<u8>) -> u64 {
        let h0 = 0xcbf2_9ce4_8422_2325u64;
        let h1 = spec_fnv1a_lower_prefix(c1, c1.len() as int, h0);
        let h2 = spec_fnv1a_byte(h1, 0xFFu8);
        let h3 = spec_fnv1a_lower_prefix(c2, c2.len() as int, h2);
        let h4 = spec_fnv1a_byte(h3, 0xFFu8);
        spec_fnv1a_lower_prefix(edge, edge.len() as int, h4)
    }

    pub open spec fn spec_slice_eq_icase(a: Seq<u8>, b: Seq<u8>) -> bool {
        a.len() == b.len()
            && forall|k: int| 0 <= k < a.len() ==> spec_ascii_lower(a[k]) == spec_ascii_lower(b[k])
    }

    pub open spec fn spec_bytes_are_lower(s: Seq<u8>) -> bool {
        forall|k: int| 0 <= k < s.len() ==> spec_ascii_lower(s[k]) == s[k]
    }

    pub open spec fn spec_slot_c1(arena: Seq<u8>, s: BorderSlot) -> Seq<u8> {
        arena.subrange(s.key.off as int, s.key.off as int + s.key.c1_len as int)
    }

    pub open spec fn spec_slot_c2(arena: Seq<u8>, s: BorderSlot) -> Seq<u8> {
        let off1 = s.key.off as int + s.key.c1_len as int;
        arena.subrange(off1, off1 + s.key.c2_len as int)
    }

    pub open spec fn spec_slot_edge(arena: Seq<u8>, s: BorderSlot) -> Seq<u8> {
        let off2 = s.key.off as int + s.key.c1_len as int + s.key.c2_len as int;
        arena.subrange(off2, off2 + s.key.edge_len as int)
    }

    pub open spec fn spec_slot_matches_key(
        arena: Seq<u8>,
        s: BorderSlot,
        c1: Seq<u8>,
        c2: Seq<u8>,
        edge: Seq<u8>,
    ) -> bool {
        s.occupied
            && spec_slice_eq_icase(spec_slot_c1(arena, s), c1)
            && spec_slice_eq_icase(spec_slot_c2(arena, s), c2)
            && spec_slice_eq_icase(spec_slot_edge(arena, s), edge)
    }

    pub open spec fn spec_hash_home(hash: u64, mask: usize) -> int {
        (hash & (mask as u64)) as int
    }

    pub open spec fn spec_cyc_idx(start: int, step: int, cap: int) -> int {
        if start + step < cap {
            start + step
        } else {
            start + step - cap
        }
    }

    pub open spec fn spec_probe_dist(home: int, pos: int, cap: int) -> int {
        if pos >= home {
            pos - home
        } else {
            pos + cap - home
        }
    }

    pub open spec fn spec_probe_slot(slots: Seq<BorderSlot>, start: int, step: int) -> BorderSlot {
        slots[spec_cyc_idx(start, step, slots.len() as int)]
    }

    pub open spec fn spec_slot_reachable(slots: Seq<BorderSlot>, mask: usize, pos: int) -> bool {
        let cap = slots.len() as int;
        let home = spec_hash_home(slots[pos].hash, mask);
        let dist = spec_probe_dist(home, pos, cap);
        forall|d: int| 0 <= d < dist ==> (#[trigger] spec_probe_slot(slots, home, d)).occupied
    }

    pub open spec fn spec_count_occupied(slots: Seq<BorderSlot>, hi: int) -> int
        decreases if hi > 0 { hi } else { 0 },
    {
        if hi <= 0 {
            0
        } else {
            spec_count_occupied(slots, hi - 1) + if slots[hi - 1].occupied { 1int } else { 0int }
        }
    }

    pub open spec fn slot_wf(s: BorderSlot, arena: Seq<u8>) -> bool {
        !s.occupied || (
            (s.key.off as int)
                + (s.key.c1_len as int)
                + (s.key.c2_len as int)
                + (s.key.edge_len as int)
                <= arena.len()
            && (s.model_off as int) + (s.model_len as int) <= arena.len()
            && spec_bytes_are_lower(spec_slot_c1(arena, s))
            && spec_bytes_are_lower(spec_slot_c2(arena, s))
            && spec_bytes_are_lower(spec_slot_edge(arena, s))
            && s.hash == spec_hash_border_key(
                spec_slot_c1(arena, s),
                spec_slot_c2(arena, s),
                spec_slot_edge(arena, s),
            )
        )
    }

    pub open spec fn spec_slots_distinct_keys(slots: Seq<BorderSlot>, arena: Seq<u8>) -> bool {
        forall|i: int, j: int| #![trigger slots[i], slots[j]]
            0 <= i < slots.len() && 0 <= j < slots.len() && i != j
                && slots[i].occupied && slots[j].occupied
            ==> !(
                spec_slice_eq_icase(spec_slot_c1(arena, slots[i]), spec_slot_c1(arena, slots[j]))
                && spec_slice_eq_icase(spec_slot_c2(arena, slots[i]), spec_slot_c2(arena, slots[j]))
                && spec_slice_eq_icase(spec_slot_edge(arena, slots[i]), spec_slot_edge(arena, slots[j]))
            )
    }

    pub open spec fn table_wf(t: &BorderTableIndex) -> bool {
        MIN_TABLE_CAP <= t.cap
            && t.cap <= MAX_TABLE_CAP
            && is_pow2(t.cap)
            && t.mask == t.cap - 1
            && t.slots.len() == t.cap
            && t.arena.len() <= MAX_ARENA_BYTES
            && t.len <= t.cap
            && (t.len as int) == spec_count_occupied(t.slots@, t.cap as int)
            && (forall|i: int| 0 <= i < t.cap as int ==> slot_wf(#[trigger] t.slots@[i], t.arena@))
            && spec_slots_distinct_keys(t.slots@, t.arena@)
            && (forall|p: int| #![trigger t.slots@[p]]
                0 <= p < t.cap as int && t.slots@[p].occupied
                    ==> spec_slot_reachable(t.slots@, t.mask, p))
    }

    pub open spec fn spec_clamp_coord(v: i32, dim: usize) -> usize {
        if v <= 0 {
            0
        } else if v >= dim as i32 {
            (dim - 1) as usize
        } else {
            v as usize
        }
    }

    pub open spec fn spec_perimeter_ref_tx(w: usize, strip: u8, x: i32) -> usize {
        if strip == STRIP_WEST {
            0
        } else if strip == STRIP_EAST {
            (w - 1) as usize
        } else {
            spec_clamp_coord(x, w)
        }
    }

    pub open spec fn spec_perimeter_ref_ty(h: usize, strip: u8, y: i32) -> usize {
        if strip == STRIP_SOUTH {
            0
        } else if strip == STRIP_NORTH {
            (h - 1) as usize
        } else {
            spec_clamp_coord(y, h)
        }
    }

    pub proof fn lemma_ascii_lower_idempotent(b: u8)
        ensures
            spec_ascii_lower(spec_ascii_lower(b)) == spec_ascii_lower(b),
    {}

    pub proof fn lemma_slice_eq_icase_symm(a: Seq<u8>, b: Seq<u8>)
        requires
            spec_slice_eq_icase(a, b),
        ensures
            spec_slice_eq_icase(b, a),
    {}

    pub proof fn lemma_slice_eq_icase_trans(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>)
        requires
            spec_slice_eq_icase(a, b),
            spec_slice_eq_icase(b, c),
        ensures
            spec_slice_eq_icase(a, c),
    {}

    proof fn lemma_fnv1a_lower_prefix_icase(a: Seq<u8>, b: Seq<u8>, len: int, init: u64)
        requires
            0 <= len <= a.len(),
            a.len() == b.len(),
            forall|k: int| 0 <= k < len ==> spec_ascii_lower(a[k]) == spec_ascii_lower(b[k]),
        ensures
            spec_fnv1a_lower_prefix(a, len, init) == spec_fnv1a_lower_prefix(b, len, init),
        decreases if len > 0 { len } else { 0 },
    {
        if len > 0 {
            lemma_fnv1a_lower_prefix_icase(a, b, len - 1, init);
        }
    }

    /// Proves `spec_hash_border_key` is strictly ASCII-case-invariant across all three fields.
    pub proof fn lemma_hash_border_key_icase(
        c1a: Seq<u8>,
        c2a: Seq<u8>,
        ea: Seq<u8>,
        c1b: Seq<u8>,
        c2b: Seq<u8>,
        eb: Seq<u8>,
    )
        requires
            spec_slice_eq_icase(c1a, c1b),
            spec_slice_eq_icase(c2a, c2b),
            spec_slice_eq_icase(ea, eb),
        ensures
            spec_hash_border_key(c1a, c2a, ea) == spec_hash_border_key(c1b, c2b, eb),
    {
        let h0 = 0xcbf2_9ce4_8422_2325u64;
        lemma_fnv1a_lower_prefix_icase(c1a, c1b, c1a.len() as int, h0);
        let h1 = spec_fnv1a_lower_prefix(c1a, c1a.len() as int, h0);
        let h2 = spec_fnv1a_byte(h1, 0xFFu8);
        lemma_fnv1a_lower_prefix_icase(c2a, c2b, c2a.len() as int, h2);
        let h3 = spec_fnv1a_lower_prefix(c2a, c2a.len() as int, h2);
        let h4 = spec_fnv1a_byte(h3, 0xFFu8);
        lemma_fnv1a_lower_prefix_icase(ea, eb, ea.len() as int, h4);
    }

    proof fn lemma_slot_arena_extend(s: BorderSlot, old_arena: Seq<u8>, new_arena: Seq<u8>)
        requires
            slot_wf(s, old_arena),
            old_arena.len() <= new_arena.len(),
            forall|k: int| 0 <= k < old_arena.len() ==> new_arena[k] == old_arena[k],
        ensures
            slot_wf(s, new_arena),
            s.occupied ==> (
                spec_slot_c1(new_arena, s) =~= spec_slot_c1(old_arena, s)
                && spec_slot_c2(new_arena, s) =~= spec_slot_c2(old_arena, s)
                && spec_slot_edge(new_arena, s) =~= spec_slot_edge(old_arena, s)
            ),
    {
        if s.occupied {
            assert(spec_slot_c1(new_arena, s) =~= spec_slot_c1(old_arena, s));
            assert(spec_slot_c2(new_arena, s) =~= spec_slot_c2(old_arena, s));
            assert(spec_slot_edge(new_arena, s) =~= spec_slot_edge(old_arena, s));
        }
    }

    proof fn lemma_count_occupied_bounds(slots: Seq<BorderSlot>, hi: int)
        requires
            0 <= hi <= slots.len(),
        ensures
            0 <= spec_count_occupied(slots, hi) <= hi,
        decreases hi,
    {
        if hi > 0 {
            lemma_count_occupied_bounds(slots, hi - 1);
        }
    }

    proof fn lemma_count_occupied_all_empty(slots: Seq<BorderSlot>, hi: int)
        requires
            0 <= hi <= slots.len(),
            forall|k: int| 0 <= k < hi ==> !slots[k].occupied,
        ensures
            spec_count_occupied(slots, hi) == 0,
        decreases hi,
    {
        if hi > 0 {
            lemma_count_occupied_all_empty(slots, hi - 1);
        }
    }

    proof fn lemma_count_occupied_update(
        slots: Seq<BorderSlot>,
        hi: int,
        pos: int,
        val: BorderSlot,
    )
        requires
            0 <= pos < slots.len(),
            0 <= hi <= slots.len(),
        ensures
            pos < hi ==> spec_count_occupied(slots.update(pos, val), hi)
                == spec_count_occupied(slots, hi)
                    + (if val.occupied { 1int } else { 0int })
                    - (if slots[pos].occupied { 1int } else { 0int }),
            pos >= hi ==> spec_count_occupied(slots.update(pos, val), hi) == spec_count_occupied(slots, hi),
        decreases hi,
    {
        if hi > 0 {
            lemma_count_occupied_update(slots, hi - 1, pos, val);
        }
    }

    proof fn lemma_count_occupied_lt_if_empty(slots: Seq<BorderSlot>, hi: int, idx: int)
        requires
            0 <= idx < hi <= slots.len(),
            !slots[idx].occupied,
        ensures
            spec_count_occupied(slots, hi) < hi,
        decreases hi,
    {
        lemma_count_occupied_bounds(slots, hi - 1);
        if idx < hi - 1 {
            lemma_count_occupied_lt_if_empty(slots, hi - 1, idx);
        }
    }

    proof fn lemma_count_occupied_lt_implies_empty(slots: Seq<BorderSlot>, hi: int)
        requires
            0 <= hi <= slots.len(),
            spec_count_occupied(slots, hi) < hi,
        ensures
            exists|e: int| #![trigger slots[e]] 0 <= e < hi && !slots[e].occupied,
        decreases hi,
    {
        if hi > 0 {
            if !slots[hi - 1].occupied {
                assert(0 <= hi - 1 < hi && !slots[hi - 1].occupied);
            } else {
                lemma_count_occupied_lt_implies_empty(slots, hi - 1);
            }
        }
    }

    proof fn lemma_cyc_surjective(start: int, cap: int, target: int)
        requires
            cap > 0,
            0 <= start < cap,
            0 <= target < cap,
        ensures
            0 <= spec_probe_dist(start, target, cap) < cap,
            spec_cyc_idx(start, spec_probe_dist(start, target, cap), cap) == target,
    {}

    proof fn lemma_hash_home_lt_cap(hash: u64, mask: usize)
        requires
            mask < MAX_TABLE_CAP,
        ensures
            0 <= spec_hash_home(hash, mask) <= mask as int,
    {
        let m64: u64 = mask as u64;
        assert((hash & m64) <= m64) by (bit_vector);
    }

    proof fn lemma_probe_not_found_empty(
        slots: Seq<BorderSlot>,
        arena: Seq<u8>,
        mask: usize,
        home: int,
        steps: int,
        idx: int,
        c1: Seq<u8>,
        c2: Seq<u8>,
        edge: Seq<u8>,
        key_hash: u64,
    )
        requires
            MIN_TABLE_CAP as int <= slots.len() <= MAX_TABLE_CAP as int,
            mask as int == slots.len() - 1,
            key_hash == spec_hash_border_key(c1, c2, edge),
            0 <= home < slots.len(),
            home == spec_hash_home(key_hash, mask),
            0 <= steps < slots.len(),
            0 <= idx < slots.len(),
            idx == spec_cyc_idx(home, steps, slots.len() as int),
            !slots[idx].occupied,
            forall|p: int| 0 <= p < slots.len() ==> slot_wf(#[trigger] slots[p], arena),
            forall|p: int| #![trigger slots[p]]
                0 <= p < slots.len() && slots[p].occupied ==> spec_slot_reachable(slots, mask, p),
            forall|d: int| 0 <= d < steps ==> (#[trigger] spec_probe_slot(slots, home, d)).occupied,
            forall|d: int| 0 <= d < steps
                ==> !spec_slot_matches_key(arena, #[trigger] spec_probe_slot(slots, home, d), c1, c2, edge),
        ensures
            forall|p: int| 0 <= p < slots.len()
                ==> !spec_slot_matches_key(arena, #[trigger] slots[p], c1, c2, edge),
    {
        let cap = slots.len() as int;
        assert forall|p: int| 0 <= p < cap
            implies !spec_slot_matches_key(arena, #[trigger] slots[p], c1, c2, edge)
        by {
            if spec_slot_matches_key(arena, slots[p], c1, c2, edge) {
                assert(slot_wf(slots[p], arena));
                lemma_hash_border_key_icase(
                    spec_slot_c1(arena, slots[p]),
                    spec_slot_c2(arena, slots[p]),
                    spec_slot_edge(arena, slots[p]),
                    c1,
                    c2,
                    edge,
                );
                assert(slots[p].hash == key_hash);
                assert(spec_slot_reachable(slots, mask, p));
                lemma_cyc_surjective(home, cap, p);
                let dist = spec_probe_dist(home, p, cap);
                if dist < steps {
                    assert(spec_probe_slot(slots, home, dist) == slots[p]);
                    assert(false);
                } else if dist == steps {
                    assert(p == idx);
                    assert(false);
                } else {
                    assert(spec_probe_slot(slots, home, steps).occupied);
                    assert(slots[idx].occupied);
                    assert(false);
                }
            }
        }
    }

    proof fn lemma_insert_slot_reachable(
        old_slots: Seq<BorderSlot>,
        new_slots: Seq<BorderSlot>,
        mask: usize,
        home: int,
        steps: int,
        idx: int,
        new_slot: BorderSlot,
    )
        requires
            MIN_TABLE_CAP as int <= old_slots.len() <= MAX_TABLE_CAP as int,
            mask as int == old_slots.len() - 1,
            0 <= home < old_slots.len(),
            home == spec_hash_home(new_slot.hash, mask),
            0 <= steps < old_slots.len(),
            0 <= idx < old_slots.len(),
            idx == spec_cyc_idx(home, steps, old_slots.len() as int),
            new_slot.occupied,
            forall|p: int| #![trigger old_slots[p]]
                0 <= p < old_slots.len() && old_slots[p].occupied
                ==> spec_slot_reachable(old_slots, mask, p),
            forall|d: int| 0 <= d < steps ==> (#[trigger] spec_probe_slot(old_slots, home, d)).occupied,
            new_slots == old_slots.update(idx, new_slot),
        ensures
            forall|p: int| #![trigger new_slots[p]]
                0 <= p < new_slots.len() && new_slots[p].occupied
                ==> spec_slot_reachable(new_slots, mask, p),
    {
        let cap = old_slots.len() as int;
        assert forall|p: int| #![trigger new_slots[p]]
            0 <= p < cap && new_slots[p].occupied
            implies spec_slot_reachable(new_slots, mask, p)
        by {
            if p == idx {
                let dist = spec_probe_dist(home, p, cap);
                assert(dist == steps);
                assert forall|d: int| 0 <= d < dist
                    implies (#[trigger] spec_probe_slot(new_slots, home, d)).occupied
                by {
                    let q = spec_cyc_idx(home, d, cap);
                    assert(spec_probe_slot(old_slots, home, d).occupied);
                    assert(old_slots[q].occupied);
                    if q != idx {
                        assert(new_slots[q] == old_slots[q]);
                    }
                }
            } else {
                assert(old_slots[p].occupied);
                assert(spec_slot_reachable(old_slots, mask, p));
                let phome = spec_hash_home(new_slots[p].hash, mask);
                let dist = spec_probe_dist(phome, p, cap);
                assert forall|d: int| 0 <= d < dist
                    implies (#[trigger] spec_probe_slot(new_slots, phome, d)).occupied
                by {
                    let q = spec_cyc_idx(phome, d, cap);
                    assert(spec_probe_slot(old_slots, phome, d).occupied);
                    if q != idx {
                        assert(new_slots[q] == old_slots[q]);
                    }
                }
            }
        }
    }
}

/// Detect NWN's 2DA blank-cell sentinel `"****"`, which `C2DA::Load2DArray` maps to empty.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (
            cell.len() == 4
            && cell@[0] == b'*'
            && cell@[1] == b'*'
            && cell@[2] == b'*'
            && cell@[3] == b'*'
        ),
))]
#[inline]
pub fn is_2da_blank(cell: &[u8]) -> bool {
    cell.len() == 4
        && cell[0] == b'*'
        && cell[1] == b'*'
        && cell[2] == b'*'
        && cell[3] == b'*'
}

/// Normalize a raw 2DA cell slice, turning `"****"` into `&[]` to match `C2DA::Load2DArray`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn normalize_2da_cell(cell: &[u8]) -> &[u8] {
    if is_2da_blank(cell) { b"" } else { cell }
}

/// Fold a single ASCII uppercase byte (`'A'..='Z'`) to lowercase without affecting any other byte.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(b),
        (b'A' <= b && b <= b'Z') ==> r == b + 32,
        !(b'A' <= b && b <= b'Z') ==> r == b,
))]
#[inline]
pub const fn ascii_lower_byte(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

/// Compute a power-of-two table capacity keeping load factor `<= 50%` for `row_count` 2DA rows
/// (up to `2 * row_count` direct + swapped keys).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        MIN_TABLE_CAP <= r,
        r <= MAX_TABLE_CAP,
        is_pow2(r),
        row_count <= MAX_BORDER_ROWS ==> r >= row_count * 4,
        row_count > MAX_BORDER_ROWS ==> r == MAX_TABLE_CAP,
))]
pub fn next_pow2_cap(row_count: usize) -> usize {
    let target: usize = if row_count <= MAX_BORDER_ROWS {
        row_count * 4
    } else {
        MAX_TABLE_CAP
    };
    let mut cap: usize = MIN_TABLE_CAP;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((16usize & sub(16usize, 1usize)) == 0usize) by (bit_vector);
    }
    while cap < target && cap < MAX_TABLE_CAP {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                MIN_TABLE_CAP <= cap,
                cap <= MAX_TABLE_CAP,
                is_pow2(cap),
            ]);
            verus_builtin::decreases(MAX_TABLE_CAP - cap);
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(
                cap <= 8192usize
                && (cap << 1usize) > cap
                && (cap << 1usize) <= 16384usize
                && ((cap << 1usize) & sub(cap << 1usize, 1usize)) == 0usize
            ) by (bit_vector)
                requires cap >= 16usize, cap < 16384usize, (cap & sub(cap, 1usize)) == 0usize;
        }
        cap = cap << 1usize;
    }
    cap
}

/// Validate and pack `(c1_len, c2_len, edge_len)` at `arena_len` without overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        arena_len <= MAX_ARENA_BYTES,
    ensures
        match r {
            Some(pair) => {
                let span = pair.0;
                let end = pair.1;
                c1_len <= MAX_KEY_BYTES
                    && c2_len <= MAX_KEY_BYTES
                    && edge_len <= MAX_KEY_BYTES
                    && (span.off as usize) == arena_len
                    && (span.c1_len as usize) == c1_len
                    && (span.c2_len as usize) == c2_len
                    && (span.edge_len as usize) == edge_len
                    && end == arena_len + c1_len + c2_len + edge_len
                    && end <= MAX_ARENA_BYTES
            }
            None =>
                c1_len > MAX_KEY_BYTES
                || c2_len > MAX_KEY_BYTES
                || edge_len > MAX_KEY_BYTES
                || c1_len + c2_len + edge_len > MAX_ARENA_BYTES - arena_len,
        },
))]
#[inline]
pub fn pack_key_span(
    arena_len: usize,
    c1_len: usize,
    c2_len: usize,
    edge_len: usize,
) -> Option<(KeySpan, usize)> {
    if c1_len > MAX_KEY_BYTES || c2_len > MAX_KEY_BYTES || edge_len > MAX_KEY_BYTES {
        return None;
    }
    let total = c1_len + c2_len + edge_len;
    if total > MAX_ARENA_BYTES - arena_len {
        return None;
    }
    let span = KeySpan {
        off: arena_len as u32,
        c1_len: c1_len as u16,
        c2_len: c2_len as u16,
        edge_len: edge_len as u16,
    };
    Some((span, arena_len + total))
}

/// Mask `(hash + step)` into `0..=mask` for open-addressed linear probing.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        mask < MAX_TABLE_CAP,
    ensures
        r <= mask,
        r < mask + 1,
        (mask + 1 >= MIN_TABLE_CAP && is_pow2((mask + 1) as usize) && step <= mask) ==>
            (r as int) == spec_cyc_idx(spec_hash_home(hash, mask), step as int, (mask + 1) as int),
))]
#[inline]
pub fn probe_slot_index(hash: u64, step: usize, mask: usize) -> usize {
    let m64: u64 = mask as u64;
    let h64: u64 = hash & m64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(h64 <= m64) by (bit_vector)
            requires h64 == (hash & m64);
    }
    let h: usize = h64 as usize;
    let step_mod: usize = step & mask;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(step_mod <= mask) by (bit_vector)
            requires step_mod == (step & mask);
    }
    let sum: usize = h + step_mod;
    let idx: usize = sum & mask;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(idx <= mask) by (bit_vector)
            requires idx == (sum & mask);
        let cap: usize = (mask + 1) as usize;
        if cap >= MIN_TABLE_CAP && is_pow2(cap) && step <= mask {
            assert(
                step_mod == step
                && idx == if sum < cap { sum } else { sub(sum, cap) }
            ) by (bit_vector)
                requires
                    16usize <= cap,
                    cap <= 16384usize,
                    mask == sub(cap, 1usize),
                    (cap & mask) == 0usize,
                    h <= mask,
                    step <= mask,
                    step_mod == (step & mask),
                    sum == add(h, step_mod),
                    idx == (sum & mask);
        }
    }
    idx
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_mul64(a, b),
))]
fn mul64_wrap(a: u64, b: u64) -> u64 {
    let a128: u128 = a as u128;
    let b128: u128 = b as u128;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((a128 as int) * (b128 as int) <= u128::MAX as int) by (nonlinear_arith)
            requires 0 <= a128 <= u64::MAX as u128, 0 <= b128 <= u64::MAX as u128;
    }
    let prod: u128 = a128 * b128;
    let rem: u128 = prod % 0x1_0000_0000_0000_0000u128;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0x1_0000_0000_0000_0000u128 as int == (u64::MAX as int) + 1);
    }
    rem as u64
}

/// FNV-1a 64-bit hash over case-folded `(corner1, corner2, edge)` bytes with `0xFF` separators.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_hash_border_key(c1@, c2@, edge@),
))]
pub fn hash_border_key(c1: &[u8], c2: &[u8], edge: &[u8]) -> u64 {
    let h0: u64 = 0xcbf2_9ce4_8422_2325u64;
    let prime: u64 = 0x0000_0100_0000_01b3u64;
    let mut h: u64 = h0;

    let mut i: usize = 0;
    while i < c1.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= c1.len(),
                prime == 0x0000_0100_0000_01b3u64,
                h == spec_fnv1a_lower_prefix(c1@, i as int, h0),
            ]);
            verus_builtin::decreases(c1.len() - i);
        });
        h = mul64_wrap(h ^ (ascii_lower_byte(c1[i]) as u64), prime);
        i = i + 1;
    }
    h = mul64_wrap(h ^ 0xFFu64, prime);
    let h_after_c1: u64 = h;
    let _ = h_after_c1;

    let mut j: usize = 0;
    while j < c2.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= c2.len(),
                prime == 0x0000_0100_0000_01b3u64,
                h == spec_fnv1a_lower_prefix(c2@, j as int, h_after_c1),
            ]);
            verus_builtin::decreases(c2.len() - j);
        });
        h = mul64_wrap(h ^ (ascii_lower_byte(c2[j]) as u64), prime);
        j = j + 1;
    }
    h = mul64_wrap(h ^ 0xFFu64, prime);
    let h_after_c2: u64 = h;
    let _ = h_after_c2;

    let mut k: usize = 0;
    while k < edge.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= edge.len(),
                prime == 0x0000_0100_0000_01b3u64,
                h == spec_fnv1a_lower_prefix(edge@, k as int, h_after_c2),
            ]);
            verus_builtin::decreases(edge.len() - k);
        });
        h = mul64_wrap(h ^ (ascii_lower_byte(edge[k]) as u64), prime);
        k = k + 1;
    }
    h
}

/// ASCII case-insensitive equality between two byte slices.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_slice_eq_icase(a@, b@),
))]
fn eq_icase_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < a.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= a.len(),
                a.len() == b.len(),
                forall|k: int| 0 <= k < i as int ==> spec_ascii_lower(a@[k]) == spec_ascii_lower(b@[k]),
            ]);
            verus_builtin::decreases(a.len() - i);
        });
        if ascii_lower_byte(a[i]) != ascii_lower_byte(b[i]) {
            return false;
        }
        i = i + 1;
    }
    true
}

/// Compare lowercase bytes stored in `arena[off..off + part.len()]` against `part` case-insensitively.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + part.len() <= arena.len(),
    ensures
        r <==> (forall|k: int| 0 <= k < part.len() as int ==> arena[off + k] == spec_ascii_lower(part[k])),
))]
pub fn slice_eq_lower(arena: &[u8], off: usize, part: &[u8]) -> bool {
    let mut i: usize = 0;
    while i < part.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= part.len(),
                off + part.len() <= arena.len(),
                forall|k: int| 0 <= k < i as int ==> arena[off + k] == spec_ascii_lower(part[k]),
            ]);
            verus_builtin::decreases(part.len() - i);
        });
        if arena[off + i] != ascii_lower_byte(part[i]) {
            return false;
        }
        i = i + 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + part.len() <= arena.len(),
    ensures
        r <==> (forall|k: int| 0 <= k < part.len() as int ==> arena[off + k] == spec_ascii_lower(part[k])),
))]
fn vec_eq_lower(arena: &Vec<u8>, off: usize, part: &[u8]) -> bool {
    let mut i: usize = 0;
    while i < part.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= part.len(),
                off + part.len() <= arena.len(),
                forall|k: int| 0 <= k < i as int ==> arena[off + k] == spec_ascii_lower(part[k]),
            ]);
            verus_builtin::decreases(part.len() - i);
        });
        if arena[off + i] != ascii_lower_byte(part[i]) {
            return false;
        }
        i = i + 1;
    }
    true
}

/// Check whether an occupied slot's arena-backed lowercased key equals `(c1, c2, edge)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        slot.occupied,
        slot_wf(slot, arena@),
    ensures
        r <==> spec_slot_matches_key(arena@, slot, c1@, c2@, edge@),
))]
fn slot_matches_key(
    arena: &Vec<u8>,
    slot: BorderSlot,
    c1: &[u8],
    c2: &[u8],
    edge: &[u8],
) -> bool {
    if (slot.key.c1_len as usize) != c1.len()
        || (slot.key.c2_len as usize) != c2.len()
        || (slot.key.edge_len as usize) != edge.len()
    {
        return false;
    }
    let off0 = slot.key.off as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        let alen = arena.len();
        assert((off0 as int) + (c1.len() as int) + (c2.len() as int) + (edge.len() as int) <= alen as int);
    }
    let off1 = off0 + c1.len();
    let off2 = off1 + c2.len();
    let m1 = vec_eq_lower(arena, off0, c1);
    let m2 = vec_eq_lower(arena, off1, c2);
    let m3 = vec_eq_lower(arena, off2, edge);
    #[cfg(verus_keep_ghost)]
    proof! {
        let sc1 = spec_slot_c1(arena@, slot);
        let sc2 = spec_slot_c2(arena@, slot);
        let se = spec_slot_edge(arena@, slot);
        assert(m1 <==> spec_slice_eq_icase(sc1, c1@)) by {
            assert forall|k: int| 0 <= k < c1.len() as int
                implies (arena@[off0 as int + k] == spec_ascii_lower(c1@[k]))
                    == (spec_ascii_lower(sc1[k]) == spec_ascii_lower(c1@[k]))
            by {
                assert(sc1[k] == arena@[off0 as int + k]);
                assert(spec_ascii_lower(sc1[k]) == sc1[k]);
            }
        }
        assert(m2 <==> spec_slice_eq_icase(sc2, c2@)) by {
            assert forall|k: int| 0 <= k < c2.len() as int
                implies (arena@[off1 as int + k] == spec_ascii_lower(c2@[k]))
                    == (spec_ascii_lower(sc2[k]) == spec_ascii_lower(c2@[k]))
            by {
                assert(sc2[k] == arena@[off1 as int + k]);
                assert(spec_ascii_lower(sc2[k]) == sc2[k]);
            }
        }
        assert(m3 <==> spec_slice_eq_icase(se, edge@)) by {
            assert forall|k: int| 0 <= k < edge.len() as int
                implies (arena@[off2 as int + k] == spec_ascii_lower(edge@[k]))
                    == (spec_ascii_lower(se[k]) == spec_ascii_lower(edge@[k]))
            by {
                assert(se[k] == arena@[off2 as int + k]);
                assert(spec_ascii_lower(se[k]) == se[k]);
            }
        }
    }
    m1 && m2 && m3
}

/// Allocate an empty well-formed `BorderTableIndex` sized for `expected_rows` 2DA entries.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        table_wf(&r),
        r.len == 0,
        forall|p: int| 0 <= p < r.cap as int ==> !r.slots@[p].occupied,
))]
pub fn new_border_table(expected_rows: usize) -> BorderTableIndex {
    let cap = next_pow2_cap(expected_rows);
    let empty_slot = BorderSlot {
        hash: 0,
        key: KeySpan {
            off: 0,
            c1_len: 0,
            c2_len: 0,
            edge_len: 0,
        },
        row: 0,
        height: 0,
        model_off: 0,
        model_len: 0,
        swapped: false,
        occupied: false,
    };
    let mut slots: Vec<BorderSlot> = Vec::with_capacity(cap);
    let mut i: usize = 0;
    while i < cap {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= cap,
                !empty_slot.occupied,
                slots@.len() == i as int,
                forall|k: int| 0 <= k < i as int ==> !slots@[k].occupied,
            ]);
            verus_builtin::decreases(cap - i);
        });
        slots.push(empty_slot);
        i = i + 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_count_occupied_all_empty(slots@, cap as int);
    }
    BorderTableIndex {
        slots,
        arena: Vec::new(),
        cap,
        mask: cap - 1,
        len: 0,
    }
}

/// Open-addressed linear-probe lookup proving termination (`decreases t.cap - step`),
/// completeness (`None <==> !exists`), and in-bounds slot + arena model slice validity.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        table_wf(t),
        key_hash == spec_hash_border_key(c1@, c2@, edge@),
    ensures
        match r {
            Some(idx) =>
                idx < t.cap
                && t.slots@[idx as int].occupied
                && t.slots@[idx as int].hash == key_hash
                && spec_slot_matches_key(t.arena@, t.slots@[idx as int], c1@, c2@, edge@)
                && (t.slots@[idx as int].model_off as usize)
                    + (t.slots@[idx as int].model_len as usize)
                    <= t.arena.len(),
            None =>
                forall|p: int| 0 <= p < t.cap as int
                    ==> !spec_slot_matches_key(t.arena@, #[trigger] t.slots@[p], c1@, c2@, edge@),
        },
))]
pub fn probe_lookup_slot(
    t: &BorderTableIndex,
    c1: &[u8],
    c2: &[u8],
    edge: &[u8],
    key_hash: u64,
) -> Option<usize> {
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_hash_home_lt_cap(key_hash, t.mask);
    }
    let mut step: usize = 0;
    while step < t.cap {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                step <= t.cap,
                table_wf(t),
                key_hash == spec_hash_border_key(c1@, c2@, edge@),
                0 <= spec_hash_home(key_hash, t.mask) < t.cap as int,
                forall|d: int| 0 <= d < step as int
                    ==> (#[trigger] spec_probe_slot(t.slots@, spec_hash_home(key_hash, t.mask), d)).occupied,
                forall|d: int| 0 <= d < step as int
                    ==> !spec_slot_matches_key(
                        t.arena@,
                        #[trigger] spec_probe_slot(t.slots@, spec_hash_home(key_hash, t.mask), d),
                        c1@,
                        c2@,
                        edge@,
                    ),
            ]);
            verus_builtin::decreases(t.cap - step);
        });
        let idx = probe_slot_index(key_hash, step, t.mask);
        let slot = t.slots[idx];
        if !slot.occupied {
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_probe_not_found_empty(
                    t.slots@,
                    t.arena@,
                    t.mask,
                    spec_hash_home(key_hash, t.mask),
                    step as int,
                    idx as int,
                    c1@,
                    c2@,
                    edge@,
                    key_hash,
                );
            }
            return None;
        }
        if slot.hash == key_hash && slot_matches_key(&t.arena, slot, c1, c2, edge) {
            return Some(idx);
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            if spec_slot_matches_key(t.arena@, slot, c1@, c2@, edge@) {
                lemma_hash_border_key_icase(
                    spec_slot_c1(t.arena@, slot),
                    spec_slot_c2(t.arena@, slot),
                    spec_slot_edge(t.arena@, slot),
                    c1@,
                    c2@,
                    edge@,
                );
                assert(slot.hash == key_hash);
                assert(false);
            }
            assert(spec_probe_slot(t.slots@, spec_hash_home(key_hash, t.mask), step as int) == slot);
        }
        step = step + 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        let home = spec_hash_home(key_hash, t.mask);
        assert forall|p: int| 0 <= p < t.cap as int
            implies !spec_slot_matches_key(t.arena@, #[trigger] t.slots@[p], c1@, c2@, edge@)
        by {
            lemma_cyc_surjective(home, t.cap as int, p);
            let dist = spec_probe_dist(home, p, t.cap as int);
            assert(spec_probe_slot(t.slots@, home, dist) == t.slots@[p]);
        }
    }
    None
}

/// Append a slice lowercased into `arena`, proving prefix preservation and exact written bytes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        old(arena).len() + part.len() <= MAX_ARENA_BYTES,
    ensures
        final(arena).len() == old(arena).len() + part.len(),
        final(arena).len() <= MAX_ARENA_BYTES,
        forall|k: int| 0 <= k < old(arena).len() as int ==> final(arena)@[k] == old(arena)@[k],
        forall|k: int| 0 <= k < part.len() as int
            ==> final(arena)@[old(arena).len() as int + k] == spec_ascii_lower(part@[k]),
))]
fn push_lower_bytes(arena: &mut Vec<u8>, part: &[u8]) {
    let base_len = arena.len();
    let _ = base_len;
    let mut i: usize = 0;
    while i < part.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= part.len(),
                base_len == old(arena).len(),
                arena.len() == base_len + i,
                base_len + part.len() <= MAX_ARENA_BYTES,
                forall|k: int| 0 <= k < base_len as int ==> arena@[k] == old(arena)@[k],
                forall|k: int| 0 <= k < i as int
                    ==> arena@[base_len as int + k] == spec_ascii_lower(part@[k]),
            ]);
            verus_builtin::decreases(part.len() - i);
        });
        arena.push(ascii_lower_byte(part[i]));
        i = i + 1;
    }
}

/// Append raw bytes (such as model ResRef names) into `arena` within `MAX_ARENA_BYTES`,
/// proving prefix preservation and exact written bytes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        old(arena).len() + part.len() <= MAX_ARENA_BYTES,
    ensures
        final(arena).len() == old(arena).len() + part.len(),
        final(arena).len() <= MAX_ARENA_BYTES,
        forall|k: int| 0 <= k < old(arena).len() as int ==> final(arena)@[k] == old(arena)@[k],
        forall|k: int| 0 <= k < part.len() as int
            ==> final(arena)@[old(arena).len() as int + k] == part@[k],
))]
fn push_raw_bytes(arena: &mut Vec<u8>, part: &[u8]) {
    let base_len = arena.len();
    let _ = base_len;
    let mut i: usize = 0;
    while i < part.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= part.len(),
                base_len == old(arena).len(),
                arena.len() == base_len + i,
                base_len + part.len() <= MAX_ARENA_BYTES,
                forall|k: int| 0 <= k < base_len as int ==> arena@[k] == old(arena)@[k],
                forall|k: int| 0 <= k < i as int ==> arena@[base_len as int + k] == part@[k],
            ]);
            verus_builtin::decreases(part.len() - i);
        });
        arena.push(part[i]);
        i = i + 1;
    }
}

/// Insert a single `(c1, c2, edge)` entry if not already present (first-inserted wins).
#[cfg_attr(verus_keep_ghost, verifier::spinoff_prover)]
#[cfg_attr(verus_keep_ghost, verifier::rlimit(120))]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        table_wf(old(t)),
        (model_off as usize) + (model_len as usize) <= old(t).arena.len(),
    ensures
        table_wf(final(t)),
        final(t).cap == old(t).cap,
        final(t).mask == old(t).mask,
        final(t).arena.len() >= old(t).arena.len(),
        forall|k: int| 0 <= k < old(t).arena.len() as int ==> final(t).arena@[k] == old(t).arena@[k],
        forall|p: int| 0 <= p < old(t).cap as int && old(t).slots@[p].occupied ==> (
            final(t).slots@[p] == old(t).slots@[p]
            && spec_slot_c1(final(t).arena@, final(t).slots@[p]) == spec_slot_c1(old(t).arena@, old(t).slots@[p])
            && spec_slot_c2(final(t).arena@, final(t).slots@[p]) == spec_slot_c2(old(t).arena@, old(t).slots@[p])
            && spec_slot_edge(final(t).arena@, final(t).slots@[p]) == spec_slot_edge(old(t).arena@, old(t).slots@[p])
        ),
        r <==> (
            old(t).len < old(t).cap
            && c1.len() <= MAX_KEY_BYTES
            && c2.len() <= MAX_KEY_BYTES
            && edge.len() <= MAX_KEY_BYTES
            && c1.len() + c2.len() + edge.len() <= MAX_ARENA_BYTES - old(t).arena.len()
            && (forall|p: int| 0 <= p < old(t).cap as int
                ==> !spec_slot_matches_key(old(t).arena@, #[trigger] old(t).slots@[p], c1@, c2@, edge@))
        ),
        !r ==> (
            final(t).slots@ == old(t).slots@
            && final(t).arena@ == old(t).arena@
            && final(t).len == old(t).len
        ),
        r ==> (
            final(t).len == old(t).len + 1
            && final(t).arena.len() == old(t).arena.len() + c1.len() + c2.len() + edge.len()
            && exists|p: int| 0 <= p < final(t).cap as int
                && !old(t).slots@[p].occupied
                && spec_slot_matches_key(final(t).arena@, #[trigger] final(t).slots@[p], c1@, c2@, edge@)
                && final(t).slots@[p].row == row
                && final(t).slots@[p].height == height
                && final(t).slots@[p].model_off == model_off
                && final(t).slots@[p].model_len == model_len
                && final(t).slots@[p].swapped == swapped
                && (forall|q: int| 0 <= q < final(t).cap as int && q != p
                    ==> final(t).slots@[q] == old(t).slots@[q])
        ),
))]
pub fn insert_border_key(
    t: &mut BorderTableIndex,
    c1: &[u8],
    c2: &[u8],
    edge: &[u8],
    row: u32,
    height: i32,
    model_off: u32,
    model_len: u16,
    swapped: bool,
) -> bool {
    let key_hash = hash_border_key(c1, c2, edge);
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_hash_home_lt_cap(key_hash, t.mask);
    }
    let mut step: usize = 0;
    while step < t.cap {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                step <= t.cap,
                table_wf(t),
                t.cap == old(t).cap,
                t.mask == old(t).mask,
                t.len == old(t).len,
                t.slots@ == old(t).slots@,
                t.arena@ == old(t).arena@,
                key_hash == spec_hash_border_key(c1@, c2@, edge@),
                0 <= spec_hash_home(key_hash, t.mask) < t.cap as int,
                (model_off as usize) + (model_len as usize) <= t.arena.len(),
                forall|d: int| 0 <= d < step as int
                    ==> (#[trigger] spec_probe_slot(t.slots@, spec_hash_home(key_hash, t.mask), d)).occupied,
                forall|d: int| 0 <= d < step as int
                    ==> !spec_slot_matches_key(
                        t.arena@,
                        #[trigger] spec_probe_slot(t.slots@, spec_hash_home(key_hash, t.mask), d),
                        c1@,
                        c2@,
                        edge@,
                    ),
            ]);
            verus_builtin::decreases(t.cap - step);
        });
        let idx = probe_slot_index(key_hash, step, t.mask);
        let slot = t.slots[idx];
        if !slot.occupied {
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_probe_not_found_empty(
                    t.slots@,
                    t.arena@,
                    t.mask,
                    spec_hash_home(key_hash, t.mask),
                    step as int,
                    idx as int,
                    c1@,
                    c2@,
                    edge@,
                    key_hash,
                );
                lemma_count_occupied_lt_if_empty(t.slots@, t.cap as int, idx as int);
                assert(t.len < t.cap);
            }
            let span = match pack_key_span(t.arena.len(), c1.len(), c2.len(), edge.len()) {
                Some((s, _end)) => s,
                None => return false,
            };
            let off0 = t.arena.len();
            let _ = off0;
            push_lower_bytes(&mut t.arena, c1);
            push_lower_bytes(&mut t.arena, c2);
            push_lower_bytes(&mut t.arena, edge);
            let new_slot = BorderSlot {
                hash: key_hash,
                key: span,
                row,
                height,
                model_off,
                model_len,
                swapped,
                occupied: true,
            };
            #[cfg(verus_keep_ghost)]
            proof! {
                let sc1 = spec_slot_c1(t.arena@, new_slot);
                let sc2 = spec_slot_c2(t.arena@, new_slot);
                let se = spec_slot_edge(t.arena@, new_slot);
                assert(spec_bytes_are_lower(sc1) && spec_slice_eq_icase(sc1, c1@)) by {
                    assert forall|k: int| 0 <= k < c1.len() as int
                        implies spec_ascii_lower(sc1[k]) == sc1[k] && spec_ascii_lower(sc1[k]) == spec_ascii_lower(c1@[k])
                    by {
                        assert(sc1[k] == t.arena@[off0 as int + k]);
                        assert(sc1[k] == spec_ascii_lower(c1@[k]));
                        lemma_ascii_lower_idempotent(c1@[k]);
                    }
                }
                assert(spec_bytes_are_lower(sc2) && spec_slice_eq_icase(sc2, c2@)) by {
                    assert forall|k: int| 0 <= k < c2.len() as int
                        implies spec_ascii_lower(sc2[k]) == sc2[k] && spec_ascii_lower(sc2[k]) == spec_ascii_lower(c2@[k])
                    by {
                        assert(sc2[k] == t.arena@[off0 as int + c1.len() as int + k]);
                        assert(sc2[k] == spec_ascii_lower(c2@[k]));
                        lemma_ascii_lower_idempotent(c2@[k]);
                    }
                }
                assert(spec_bytes_are_lower(se) && spec_slice_eq_icase(se, edge@)) by {
                    assert forall|k: int| 0 <= k < edge.len() as int
                        implies spec_ascii_lower(se[k]) == se[k] && spec_ascii_lower(se[k]) == spec_ascii_lower(edge@[k])
                    by {
                        assert(se[k] == t.arena@[off0 as int + c1.len() as int + c2.len() as int + k]);
                        assert(se[k] == spec_ascii_lower(edge@[k]));
                        lemma_ascii_lower_idempotent(edge@[k]);
                    }
                }
                lemma_hash_border_key_icase(sc1, sc2, se, c1@, c2@, edge@);
                assert(slot_wf(new_slot, t.arena@));
                assert(spec_slot_matches_key(t.arena@, new_slot, c1@, c2@, edge@));

                let next_slots = t.slots@.update(idx as int, new_slot);
                lemma_count_occupied_update(t.slots@, t.cap as int, idx as int, new_slot);
                lemma_insert_slot_reachable(
                    t.slots@,
                    next_slots,
                    t.mask,
                    spec_hash_home(key_hash, t.mask),
                    step as int,
                    idx as int,
                    new_slot,
                );
                assert forall|p: int| 0 <= p < t.cap as int
                    implies slot_wf(#[trigger] next_slots[p], t.arena@)
                by {
                    if p != idx as int {
                        lemma_slot_arena_extend(old(t).slots@[p], old(t).arena@, t.arena@);
                    }
                }
                assert forall|p: int| 0 <= p < old(t).cap as int && old(t).slots@[p].occupied
                    implies (
                        next_slots[p] == old(t).slots@[p]
                        && spec_slot_c1(t.arena@, next_slots[p]) == spec_slot_c1(old(t).arena@, old(t).slots@[p])
                        && spec_slot_c2(t.arena@, next_slots[p]) == spec_slot_c2(old(t).arena@, old(t).slots@[p])
                        && spec_slot_edge(t.arena@, next_slots[p]) == spec_slot_edge(old(t).arena@, old(t).slots@[p])
                    )
                by {
                    lemma_slot_arena_extend(old(t).slots@[p], old(t).arena@, t.arena@);
                }
                assert(spec_slots_distinct_keys(next_slots, t.arena@)) by {
                    assert forall|i: int, j: int| #![trigger next_slots[i], next_slots[j]]
                        0 <= i < t.cap as int && 0 <= j < t.cap as int && i != j
                            && next_slots[i].occupied && next_slots[j].occupied
                        implies !(
                            spec_slice_eq_icase(spec_slot_c1(t.arena@, next_slots[i]), spec_slot_c1(t.arena@, next_slots[j]))
                            && spec_slice_eq_icase(spec_slot_c2(t.arena@, next_slots[i]), spec_slot_c2(t.arena@, next_slots[j]))
                            && spec_slice_eq_icase(spec_slot_edge(t.arena@, next_slots[i]), spec_slot_edge(t.arena@, next_slots[j]))
                        )
                    by {
                        if i != idx as int {
                            lemma_slot_arena_extend(old(t).slots@[i], old(t).arena@, t.arena@);
                        }
                        if j != idx as int {
                            lemma_slot_arena_extend(old(t).slots@[j], old(t).arena@, t.arena@);
                        }
                        if i == idx as int {
                            assert(old(t).slots@[j].occupied);
                            let jc1 = spec_slot_c1(old(t).arena@, old(t).slots@[j]);
                            let jc2 = spec_slot_c2(old(t).arena@, old(t).slots@[j]);
                            let je = spec_slot_edge(old(t).arena@, old(t).slots@[j]);
                            if spec_slice_eq_icase(sc1, jc1)
                                && spec_slice_eq_icase(sc2, jc2)
                                && spec_slice_eq_icase(se, je)
                            {
                                lemma_slice_eq_icase_symm(sc1, jc1);
                                lemma_slice_eq_icase_symm(sc2, jc2);
                                lemma_slice_eq_icase_symm(se, je);
                                lemma_slice_eq_icase_trans(jc1, sc1, c1@);
                                lemma_slice_eq_icase_trans(jc2, sc2, c2@);
                                lemma_slice_eq_icase_trans(je, se, edge@);
                                assert(spec_slot_matches_key(old(t).arena@, old(t).slots@[j], c1@, c2@, edge@));
                                assert(false);
                            }
                        } else if j == idx as int {
                            assert(old(t).slots@[i].occupied);
                            let ic1 = spec_slot_c1(old(t).arena@, old(t).slots@[i]);
                            let ic2 = spec_slot_c2(old(t).arena@, old(t).slots@[i]);
                            let ie = spec_slot_edge(old(t).arena@, old(t).slots@[i]);
                            if spec_slice_eq_icase(ic1, sc1)
                                && spec_slice_eq_icase(ic2, sc2)
                                && spec_slice_eq_icase(ie, se)
                            {
                                lemma_slice_eq_icase_trans(ic1, sc1, c1@);
                                lemma_slice_eq_icase_trans(ic2, sc2, c2@);
                                lemma_slice_eq_icase_trans(ie, se, edge@);
                                assert(spec_slot_matches_key(old(t).arena@, old(t).slots@[i], c1@, c2@, edge@));
                                assert(false);
                            }
                        }
                    }
                }
            }
            t.slots[idx] = new_slot;
            t.len = t.len + 1;
            return true;
        }
        if slot.hash == key_hash && slot_matches_key(&t.arena, slot, c1, c2, edge) {
            // Earlier row (or direct match within the same row) already owns this key.
            return false;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            if spec_slot_matches_key(t.arena@, slot, c1@, c2@, edge@) {
                lemma_hash_border_key_icase(
                    spec_slot_c1(t.arena@, slot),
                    spec_slot_c2(t.arena@, slot),
                    spec_slot_edge(t.arena@, slot),
                    c1@,
                    c2@,
                    edge@,
                );
                assert(slot.hash == key_hash);
                assert(false);
            }
            assert(spec_probe_slot(t.slots@, spec_hash_home(key_hash, t.mask), step as int) == slot);
        }
        step = step + 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        if t.len < t.cap {
            lemma_count_occupied_lt_implies_empty(t.slots@, t.cap as int);
            let e = choose|e: int| 0 <= e < t.cap as int && !t.slots@[e].occupied;
            let home = spec_hash_home(key_hash, t.mask);
            lemma_cyc_surjective(home, t.cap as int, e);
            let dist = spec_probe_dist(home, e, t.cap as int);
            assert(spec_probe_slot(t.slots@, home, dist).occupied);
            assert(t.slots@[e].occupied);
            assert(false);
        }
    }
    false
}

/// Append raw model bytes into `t.arena` while preserving `table_wf` and all existing slot keys.
#[cfg_attr(verus_keep_ghost, verifier::spinoff_prover)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        table_wf(old(t)),
        model.len() <= MAX_MODEL_BYTES,
        model.len() <= MAX_ARENA_BYTES - old(t).arena.len(),
    ensures
        table_wf(final(t)),
        final(t).cap == old(t).cap,
        final(t).mask == old(t).mask,
        final(t).len == old(t).len,
        final(t).slots@ == old(t).slots@,
        final(t).arena@.len() == old(t).arena@.len() + model@.len(),
        forall|k: int| 0 <= k < old(t).arena@.len() ==> final(t).arena@[k] == old(t).arena@[k],
        r.0 as usize == old(t).arena.len(),
        r.1 as usize == model.len(),
        (r.0 as usize) + (r.1 as usize) <= final(t).arena.len(),
        forall|p: int| 0 <= p < old(t).cap as int && old(t).slots@[p].occupied ==> (
            spec_slot_c1(final(t).arena@, final(t).slots@[p]) == spec_slot_c1(old(t).arena@, old(t).slots@[p])
            && spec_slot_c2(final(t).arena@, final(t).slots@[p]) == spec_slot_c2(old(t).arena@, old(t).slots@[p])
            && spec_slot_edge(final(t).arena@, final(t).slots@[p]) == spec_slot_edge(old(t).arena@, old(t).slots@[p])
        ),
))]
fn append_model_bytes(t: &mut BorderTableIndex, model: &[u8]) -> (u32, u16) {
    let model_off = t.arena.len() as u32;
    let model_len = model.len() as u16;
    push_raw_bytes(&mut t.arena, model);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|p: int| 0 <= p < t.cap as int
            implies slot_wf(#[trigger] t.slots@[p], t.arena@)
        by {
            lemma_slot_arena_extend(old(t).slots@[p], old(t).arena@, t.arena@);
        }
        assert forall|p: int| 0 <= p < old(t).cap as int && old(t).slots@[p].occupied
            implies (
                spec_slot_c1(t.arena@, t.slots@[p]) == spec_slot_c1(old(t).arena@, old(t).slots@[p])
                && spec_slot_c2(t.arena@, t.slots@[p]) == spec_slot_c2(old(t).arena@, old(t).slots@[p])
                && spec_slot_edge(t.arena@, t.slots@[p]) == spec_slot_edge(old(t).arena@, old(t).slots@[p])
            )
        by {
            lemma_slot_arena_extend(old(t).slots@[p], old(t).arena@, t.arena@);
        }
        assert(spec_slots_distinct_keys(t.slots@, t.arena@)) by {
            assert forall|i: int, j: int| #![trigger t.slots@[i], t.slots@[j]]
                0 <= i < t.cap as int && 0 <= j < t.cap as int && i != j
                    && t.slots@[i].occupied && t.slots@[j].occupied
                implies !(
                    spec_slice_eq_icase(spec_slot_c1(t.arena@, t.slots@[i]), spec_slot_c1(t.arena@, t.slots@[j]))
                    && spec_slice_eq_icase(spec_slot_c2(t.arena@, t.slots@[i]), spec_slot_c2(t.arena@, t.slots@[j]))
                    && spec_slice_eq_icase(spec_slot_edge(t.arena@, t.slots@[i]), spec_slot_edge(t.arena@, t.slots@[j]))
                )
            by {
                lemma_slot_arena_extend(old(t).slots@[i], old(t).arena@, t.arena@);
                lemma_slot_arena_extend(old(t).slots@[j], old(t).arena@, t.arena@);
            }
        }
    }
    (model_off, model_len)
}

/// Commit the pre-budgeted direct and/or swapped keys for a row after its model bytes have been
/// appended to `t.arena`.
#[cfg_attr(verus_keep_ghost, verifier::spinoff_prover)]
#[cfg_attr(verus_keep_ghost, verifier::rlimit(40))]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        table_wf(old(t)),
        corner1.len() <= MAX_KEY_BYTES,
        corner2.len() <= MAX_KEY_BYTES,
        edge.len() <= MAX_KEY_BYTES,
        (model_off as usize) + (model_len as usize) <= old(t).arena.len(),
        symmetric <==> spec_slice_eq_icase(corner1@, corner2@),
        symmetric ==> !swapped_absent,
        direct_absent || swapped_absent,
        old(t).cap - old(t).len >= (if direct_absent { 1usize } else { 0usize })
            + (if swapped_absent { 1usize } else { 0usize }),
        (if direct_absent { corner1.len() + corner2.len() + edge.len() } else { 0int })
            + (if swapped_absent { corner1.len() + corner2.len() + edge.len() } else { 0int })
            <= MAX_ARENA_BYTES - old(t).arena.len(),
        direct_absent ==> forall|p: int| 0 <= p < old(t).cap as int ==>
            !spec_slot_matches_key(old(t).arena@, #[trigger] old(t).slots@[p], corner1@, corner2@, edge@),
        !direct_absent ==> exists|p: int| 0 <= p < old(t).cap as int
            && spec_slot_matches_key(old(t).arena@, #[trigger] old(t).slots@[p], corner1@, corner2@, edge@),
        swapped_absent ==> forall|p: int| 0 <= p < old(t).cap as int ==>
            !spec_slot_matches_key(old(t).arena@, #[trigger] old(t).slots@[p], corner2@, corner1@, edge@),
        (!symmetric && !swapped_absent) ==> exists|p: int| 0 <= p < old(t).cap as int
            && spec_slot_matches_key(old(t).arena@, #[trigger] old(t).slots@[p], corner2@, corner1@, edge@),
    ensures
        r,
        table_wf(final(t)),
        final(t).cap == old(t).cap,
        forall|k: int| 0 <= k < old(t).arena.len() as int ==> final(t).arena@[k] == old(t).arena@[k],
        forall|p: int| 0 <= p < old(t).cap as int && old(t).slots@[p].occupied ==> (
            final(t).slots@[p] == old(t).slots@[p]
            && spec_slot_c1(final(t).arena@, final(t).slots@[p]) == spec_slot_c1(old(t).arena@, old(t).slots@[p])
            && spec_slot_c2(final(t).arena@, final(t).slots@[p]) == spec_slot_c2(old(t).arena@, old(t).slots@[p])
            && spec_slot_edge(final(t).arena@, final(t).slots@[p]) == spec_slot_edge(old(t).arena@, old(t).slots@[p])
        ),
        exists|p: int| 0 <= p < final(t).cap as int
            && spec_slot_matches_key(final(t).arena@, #[trigger] final(t).slots@[p], corner1@, corner2@, edge@),
        exists|p: int| 0 <= p < final(t).cap as int
            && spec_slot_matches_key(final(t).arena@, #[trigger] final(t).slots@[p], corner2@, corner1@, edge@),
))]
fn insert_border_row_commit(
    t: &mut BorderTableIndex,
    row: u32,
    corner1: &[u8],
    corner2: &[u8],
    edge: &[u8],
    height: i32,
    model_off: u32,
    model_len: u16,
    direct_absent: bool,
    swapped_absent: bool,
    symmetric: bool,
) -> bool {
    let _ = symmetric;
    // Direct entry MUST be inserted before swapped so symmetric corners resolve as direct.
    let direct_ok = if direct_absent {
        insert_border_key(t, corner1, corner2, edge, row, height, model_off, model_len, false)
    } else {
        false
    };

    #[cfg(verus_keep_ghost)]
    proof! {
        if direct_absent {
            assert(direct_ok);
        }
        if swapped_absent {
            assert(!symmetric);
            assert forall|p: int| 0 <= p < t.cap as int
                implies !spec_slot_matches_key(t.arena@, #[trigger] t.slots@[p], corner2@, corner1@, edge@)
            by {
                if old(t).slots@[p].occupied {
                    assert(t.slots@[p] == old(t).slots@[p]);
                    lemma_slot_arena_extend(old(t).slots@[p], old(t).arena@, t.arena@);
                } else if t.slots@[p].occupied {
                    assert(direct_absent);
                    let p0 = choose|p0: int| 0 <= p0 < t.cap as int
                        && !old(t).slots@[p0].occupied
                        && spec_slot_matches_key(t.arena@, t.slots@[p0], corner1@, corner2@, edge@)
                        && (forall|q: int| 0 <= q < t.cap as int && q != p0
                            ==> t.slots@[q] == old(t).slots@[q]);
                    assert(p == p0);
                    if spec_slot_matches_key(t.arena@, t.slots@[p], corner2@, corner1@, edge@) {
                        let sc1 = spec_slot_c1(t.arena@, t.slots@[p]);
                        lemma_slice_eq_icase_symm(sc1, corner1@);
                        lemma_slice_eq_icase_trans(corner1@, sc1, corner2@);
                        assert(false);
                    }
                }
            }
        }
    }

    let swapped_ok = if swapped_absent {
        insert_border_key(t, corner2, corner1, edge, row, height, model_off, model_len, true)
    } else {
        false
    };

    #[cfg(verus_keep_ghost)]
    proof! {
        if swapped_absent {
            assert(swapped_ok);
        }
        assert(direct_ok || swapped_ok);
        if !direct_absent {
            let p = choose|p: int| 0 <= p < old(t).cap as int
                && spec_slot_matches_key(old(t).arena@, old(t).slots@[p], corner1@, corner2@, edge@);
            assert(t.slots@[p] == old(t).slots@[p]);
            lemma_slot_arena_extend(old(t).slots@[p], old(t).arena@, t.arena@);
            assert(spec_slot_matches_key(t.arena@, t.slots@[p], corner1@, corner2@, edge@));
        }
        assert forall|p: int| 0 <= p < old(t).cap as int && old(t).slots@[p].occupied
            implies (
                t.slots@[p] == old(t).slots@[p]
                && spec_slot_c1(t.arena@, t.slots@[p]) == spec_slot_c1(old(t).arena@, old(t).slots@[p])
                && spec_slot_c2(t.arena@, t.slots@[p]) == spec_slot_c2(old(t).arena@, old(t).slots@[p])
                && spec_slot_edge(t.arena@, t.slots@[p]) == spec_slot_edge(old(t).arena@, old(t).slots@[p])
            )
        by {
            lemma_slot_arena_extend(old(t).slots@[p], old(t).arena@, t.arena@);
        }
        if symmetric {
            let p = choose|p: int| 0 <= p < t.cap as int
                && spec_slot_matches_key(t.arena@, t.slots@[p], corner1@, corner2@, edge@);
            let sc1 = spec_slot_c1(t.arena@, t.slots@[p]);
            let sc2 = spec_slot_c2(t.arena@, t.slots@[p]);
            lemma_slice_eq_icase_symm(corner1@, corner2@);
            lemma_slice_eq_icase_trans(sc1, corner1@, corner2@);
            lemma_slice_eq_icase_trans(sc2, corner2@, corner1@);
            assert(spec_slot_matches_key(t.arena@, t.slots@[p], corner2@, corner1@, edge@));
        } else if !swapped_absent {
            let p = choose|p: int| 0 <= p < old(t).cap as int
                && spec_slot_matches_key(old(t).arena@, old(t).slots@[p], corner2@, corner1@, edge@);
            assert(t.slots@[p] == old(t).slots@[p]);
            lemma_slot_arena_extend(old(t).slots@[p], old(t).arena@, t.arena@);
            assert(spec_slot_matches_key(t.arena@, t.slots@[p], corner2@, corner1@, edge@));
        }
    }

    direct_ok || swapped_ok
}

/// Validate lengths, probe direct & swapped keys, and check atomic slot/arena budget without mutating `t`.
#[cfg_attr(verus_keep_ghost, verifier::spinoff_prover)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        table_wf(t),
    ensures
        match r {
            Some(plan) => {
                let direct_absent = plan.0;
                let swapped_absent = plan.1;
                let symmetric = plan.2;
                corner1.len() <= MAX_KEY_BYTES
                    && corner2.len() <= MAX_KEY_BYTES
                    && edge.len() <= MAX_KEY_BYTES
                    && model.len() <= MAX_MODEL_BYTES
                    && (symmetric <==> spec_slice_eq_icase(corner1@, corner2@))
                    && (symmetric ==> !swapped_absent)
                    && (direct_absent || swapped_absent)
                    && (t.cap - t.len >= (if direct_absent { 1usize } else { 0usize })
                        + (if swapped_absent { 1usize } else { 0usize }))
                    && (model.len()
                        + (if direct_absent { corner1.len() + corner2.len() + edge.len() } else { 0int })
                        + (if swapped_absent { corner1.len() + corner2.len() + edge.len() } else { 0int })
                        <= MAX_ARENA_BYTES - t.arena.len())
                    && (direct_absent ==> forall|p: int| 0 <= p < t.cap as int ==>
                        !spec_slot_matches_key(t.arena@, #[trigger] t.slots@[p], corner1@, corner2@, edge@))
                    && (!direct_absent ==> exists|p: int| 0 <= p < t.cap as int
                        && spec_slot_matches_key(t.arena@, #[trigger] t.slots@[p], corner1@, corner2@, edge@))
                    && (swapped_absent ==> forall|p: int| 0 <= p < t.cap as int ==>
                        !spec_slot_matches_key(t.arena@, #[trigger] t.slots@[p], corner2@, corner1@, edge@))
                    && ((!symmetric && !swapped_absent) ==> exists|p: int| 0 <= p < t.cap as int
                        && spec_slot_matches_key(t.arena@, #[trigger] t.slots@[p], corner2@, corner1@, edge@))
            }
            None => true,
        },
))]
fn plan_border_row_insert(
    t: &BorderTableIndex,
    corner1: &[u8],
    corner2: &[u8],
    edge: &[u8],
    model: &[u8],
) -> Option<(bool, bool, bool)> {
    if corner1.len() > MAX_KEY_BYTES
        || corner2.len() > MAX_KEY_BYTES
        || edge.len() > MAX_KEY_BYTES
        || model.len() > MAX_MODEL_BYTES
    {
        return None;
    }

    let h_direct = hash_border_key(corner1, corner2, edge);
    let direct_absent = probe_lookup_slot(t, corner1, corner2, edge, h_direct).is_none();
    let symmetric = eq_icase_bytes(corner1, corner2);
    let swapped_absent = if symmetric {
        false
    } else {
        let h_swapped = hash_border_key(corner2, corner1, edge);
        probe_lookup_slot(t, corner2, corner1, edge, h_swapped).is_none()
    };

    let slots_needed: usize = (if direct_absent { 1 } else { 0 })
        + (if swapped_absent { 1 } else { 0 });
    if slots_needed == 0 {
        return None;
    }
    if t.cap - t.len < slots_needed {
        return None;
    }

    let key_bytes = corner1.len() + corner2.len() + edge.len();
    let key_arena = (if direct_absent { key_bytes } else { 0usize })
        + (if swapped_absent { key_bytes } else { 0usize });
    let arena_needed = model.len() + key_arena;
    if arena_needed > MAX_ARENA_BYTES - t.arena.len() {
        return None;
    }

    Some((direct_absent, swapped_absent, symmetric))
}

/// Insert one `<tileset>_Edge.2da` row atomically, registering both its direct `(c1, c2, edge)`
/// and swapped `(c2, c1, edge)` orientations in exact vanilla precedence order.
///
/// Pre-computes the exact slot and arena byte budget before mutating `t` so a full table or
/// nearly full arena can never leave a half-committed row.
#[cfg_attr(verus_keep_ghost, verifier::spinoff_prover)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        table_wf(old(t)),
    ensures
        table_wf(final(t)),
        final(t).cap == old(t).cap,
        forall|k: int| 0 <= k < old(t).arena.len() as int ==> final(t).arena@[k] == old(t).arena@[k],
        forall|p: int| 0 <= p < old(t).cap as int && old(t).slots@[p].occupied ==> (
            final(t).slots@[p] == old(t).slots@[p]
            && spec_slot_c1(final(t).arena@, final(t).slots@[p]) == spec_slot_c1(old(t).arena@, old(t).slots@[p])
            && spec_slot_c2(final(t).arena@, final(t).slots@[p]) == spec_slot_c2(old(t).arena@, old(t).slots@[p])
            && spec_slot_edge(final(t).arena@, final(t).slots@[p]) == spec_slot_edge(old(t).arena@, old(t).slots@[p])
        ),
        !r ==> (
            final(t).slots@ == old(t).slots@
            && final(t).arena@ == old(t).arena@
            && final(t).len == old(t).len
        ),
        r ==> (
            (exists|p: int| 0 <= p < final(t).cap as int
                && spec_slot_matches_key(final(t).arena@, #[trigger] final(t).slots@[p], corner1@, corner2@, edge@))
            && (exists|p: int| 0 <= p < final(t).cap as int
                && spec_slot_matches_key(final(t).arena@, #[trigger] final(t).slots@[p], corner2@, corner1@, edge@))
        ),
))]
pub fn insert_border_row(
    t: &mut BorderTableIndex,
    row: u32,
    corner1: &[u8],
    corner2: &[u8],
    edge: &[u8],
    model: &[u8],
    height: i32,
) -> bool {
    let (direct_absent, swapped_absent, symmetric) = match plan_border_row_insert(t, corner1, corner2, edge, model) {
        Some(plan) => plan,
        None => return false,
    };

    let (model_off, model_len) = append_model_bytes(t, model);

    #[cfg(verus_keep_ghost)]
    proof! {
        if !direct_absent {
            let p = choose|p: int| 0 <= p < old(t).cap as int
                && spec_slot_matches_key(old(t).arena@, old(t).slots@[p], corner1@, corner2@, edge@);
            assert(spec_slot_matches_key(t.arena@, t.slots@[p], corner1@, corner2@, edge@));
        }
        if !symmetric && !swapped_absent {
            let p = choose|p: int| 0 <= p < old(t).cap as int
                && spec_slot_matches_key(old(t).arena@, old(t).slots@[p], corner2@, corner1@, edge@);
            assert(spec_slot_matches_key(t.arena@, t.slots@[p], corner2@, corner1@, edge@));
        }
    }

    insert_border_row_commit(
        t,
        row,
        corner1,
        corner2,
        edge,
        height,
        model_off,
        model_len,
        direct_absent,
        swapped_absent,
        symmetric,
    )
}

impl BorderTableIndex {
    /// Construct a new empty index sized for `expected_rows` rows.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn with_row_capacity(expected_rows: usize) -> Self {
        new_border_table(expected_rows)
    }

    /// Insert one 2DA row in ascending row order (`0, 1, 2, ...`).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn insert_row(
        &mut self,
        row: u32,
        corner1: &[u8],
        corner2: &[u8],
        edge: &[u8],
        model: &[u8],
        height: i32,
    ) -> bool {
        insert_border_row(self, row, corner1, corner2, edge, model, height)
    }

    /// Look up `(corner1, corner2, edge)` in O(1) with zero heap allocations.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            table_wf(self),
        ensures
            match r {
                Some(m) =>
                    (m.model_off as usize) + (m.model_len as usize) <= self.arena.len()
                    && exists|p: int| 0 <= p < self.cap as int
                        && spec_slot_matches_key(self.arena@, #[trigger] self.slots@[p], c1@, c2@, edge@)
                        && m.row == self.slots@[p].row
                        && m.swapped == self.slots@[p].swapped
                        && m.height == self.slots@[p].height
                        && m.model_off == self.slots@[p].model_off
                        && m.model_len == self.slots@[p].model_len,
                None =>
                    forall|p: int| 0 <= p < self.cap as int
                        ==> !spec_slot_matches_key(self.arena@, #[trigger] self.slots@[p], c1@, c2@, edge@),
            },
    ))]
    pub fn lookup(&self, c1: &[u8], c2: &[u8], edge: &[u8]) -> Option<BorderMatch> {
        let h = hash_border_key(c1, c2, edge);
        match probe_lookup_slot(self, c1, c2, edge, h) {
            Some(idx) => {
                let slot = self.slots[idx];
                Some(BorderMatch {
                    row: slot.row,
                    swapped: slot.swapped,
                    height: slot.height,
                    model_off: slot.model_off,
                    model_len: slot.model_len,
                })
            }
            None => None,
        }
    }

    /// Resolve the stored model name slice for a `BorderMatch` produced by this table.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    #[inline]
    pub fn model_bytes(&self, m: BorderMatch) -> &[u8] {
        let start = m.model_off as usize;
        let end = start.saturating_add(m.model_len as usize);
        if end <= self.arena.len() {
            &self.arena[start..end]
        } else {
            &[]
        }
    }
}

// ---------------------------------------------------------------------------
// Verified area dimension validation and perimeter coordinate generation
// ---------------------------------------------------------------------------

/// Validate playable area dimensions `(w, h)` within `1..=MAX_AREA_DIM` without overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(dims) =>
                1 <= dims.0 && dims.0 <= MAX_AREA_DIM
                && 1 <= dims.1 && dims.1 <= MAX_AREA_DIM
                && dims.0 == w as usize
                && dims.1 == h as usize
                && dims.0 * dims.1 <= MAX_AREA_DIM * MAX_AREA_DIM,
            None => w < 1 || h < 1 || w > MAX_AREA_DIM as i32 || h > MAX_AREA_DIM as i32,
        },
))]
#[inline]
pub fn validate_area_dims(w: i32, h: i32) -> Option<(usize, usize)> {
    if w < 1 || h < 1 || w > MAX_AREA_DIM as i32 || h > MAX_AREA_DIM as i32 {
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((w as usize) * (h as usize) <= MAX_AREA_DIM * MAX_AREA_DIM) by (nonlinear_arith)
            requires 1 <= w as usize, w as usize <= MAX_AREA_DIM, 1 <= h as usize, h as usize <= MAX_AREA_DIM;
    }
    Some((w as usize, h as usize))
}

/// Exact number of border tiles emitted around a `w x h` area (`10 * (w + h) + 100`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        1 <= w && w <= MAX_AREA_DIM,
        1 <= h && h <= MAX_AREA_DIM,
    ensures
        r == 10 * (w + h) + 100,
        r <= 740,
))]
#[inline]
pub fn border_tile_count(w: usize, h: usize) -> usize {
    10 * (w + h) + 100
}

/// Compute the border tile orientation byte (`0..4`) for a strip and direct/swapped match.
///
/// West/East strips use `0` (direct) / `2` (swapped); South/North strips use `1` (direct) / `3` (swapped).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        strip < 4,
    ensures
        r < 4,
        (strip == STRIP_WEST || strip == STRIP_EAST) ==> (r == if swapped { 2u8 } else { 0u8 }),
        (strip == STRIP_SOUTH || strip == STRIP_NORTH) ==> (r == if swapped { 3u8 } else { 1u8 }),
))]
#[inline]
pub const fn strip_orientation(strip: u8, swapped: bool) -> u8 {
    if strip == STRIP_WEST || strip == STRIP_EAST {
        if swapped { 2 } else { 0 }
    } else if swapped {
        3
    } else {
        1
    }
}

/// Clamp an arbitrary perimeter coordinate `(x, y)` on `strip` to its exact reference tile
/// index in the playable `w * h` tile array, proven strictly `< w * h` and overflow-free.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        1 <= w && w <= MAX_AREA_DIM,
        1 <= h && h <= MAX_AREA_DIM,
        strip < 4,
    ensures
        r == spec_perimeter_ref_ty(h, strip, y) * w + spec_perimeter_ref_tx(w, strip, x),
        r < w * h,
))]
#[inline]
pub fn perimeter_ref_tile_index(w: usize, h: usize, strip: u8, x: i32, y: i32) -> usize {
    let tx: usize = if strip == STRIP_WEST {
        0
    } else if strip == STRIP_EAST {
        w - 1
    } else if x <= 0 {
        0
    } else if x >= w as i32 {
        w - 1
    } else {
        x as usize
    };

    let ty: usize = if strip == STRIP_SOUTH {
        0
    } else if strip == STRIP_NORTH {
        h - 1
    } else if y <= 0 {
        0
    } else if y >= h as i32 {
        h - 1
    } else {
        y as usize
    };

    #[cfg(verus_keep_ghost)]
    proof! {
        assert(ty * w < h * w && ty * w + tx < h * w && h * w <= 1024) by (nonlinear_arith)
            requires ty < h, tx < w, 1 <= w, w <= 32, 1 <= h, h <= 32;
        assert(h * w == w * h) by (nonlinear_arith);
    }
    ty * w + tx
}

/// Generate all `10 * (w + h) + 100` border tile coordinates in exact `CNWCArea::LoadBorder`
/// strip order (West, East, South, North), proving every `ref_tile_idx < w * h`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        1 <= w && w <= MAX_AREA_DIM,
        1 <= h && h <= MAX_AREA_DIM,
    ensures
        r.len() == 10 * (w + h) + 100,
        forall|k: int| 0 <= k < r.len() as int ==> (
            r[k].strip < 4 && r[k].ref_tile_idx < w * h
        ),
))]
pub fn generate_border_coords(w: usize, h: usize) -> Vec<BorderCoord> {
    let mut out: Vec<BorderCoord> = Vec::new();

    // 1. West strip: y in -5..h+5, x in -5..0
    let mut yi: usize = 0;
    while yi < h + 10 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= w && w <= MAX_AREA_DIM,
                1 <= h && h <= MAX_AREA_DIM,
                yi <= h + 10,
                out.len() == yi * 5,
                forall|k: int| 0 <= k < out.len() as int ==> (
                    out[k].strip < 4 && out[k].ref_tile_idx < w * h
                ),
            ]);
            verus_builtin::decreases((h + 10) - yi);
        });
        let gy: i32 = (yi as i32) - BORDER_RING;
        let ref_idx = perimeter_ref_tile_index(w, h, STRIP_WEST, -BORDER_RING, gy);
        let c1_present = gy >= 0;
        let c2_present = gy < h as i32;
        let e_present = gy >= 0 && gy < h as i32;

        let mut xi: usize = 0;
        while xi < 5 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    1 <= w && w <= MAX_AREA_DIM,
                    1 <= h && h <= MAX_AREA_DIM,
                    yi < h + 10,
                    xi <= 5,
                    ref_idx < w * h,
                    out.len() == yi * 5 + xi,
                    forall|k: int| 0 <= k < out.len() as int ==> (
                        out[k].strip < 4 && out[k].ref_tile_idx < w * h
                    ),
                ]);
                verus_builtin::decreases(5 - xi);
            });
            out.push(BorderCoord {
                strip: STRIP_WEST,
                grid_x: (xi as i32) - BORDER_RING,
                grid_y: gy,
                ref_tile_idx: ref_idx,
                corner1_present: c1_present,
                corner2_present: c2_present,
                edge_present: e_present,
            });
            xi = xi + 1;
        }
        yi = yi + 1;
    }

    // 2. East strip: y in -5..h+5, x in w..w+5
    let west_total = (h + 10) * 5;
    let _ = west_total;
    let mut ey: usize = 0;
    while ey < h + 10 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= w && w <= MAX_AREA_DIM,
                1 <= h && h <= MAX_AREA_DIM,
                west_total == (h + 10) * 5,
                ey <= h + 10,
                out.len() == west_total + ey * 5,
                forall|k: int| 0 <= k < out.len() as int ==> (
                    out[k].strip < 4 && out[k].ref_tile_idx < w * h
                ),
            ]);
            verus_builtin::decreases((h + 10) - ey);
        });
        let gy: i32 = (ey as i32) - BORDER_RING;
        let ref_idx = perimeter_ref_tile_index(w, h, STRIP_EAST, w as i32, gy);
        let c1_present = gy < h as i32;
        let c2_present = gy >= 0;
        let e_present = gy >= 0 && gy < h as i32;

        let mut ex: usize = 0;
        while ex < 5 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    1 <= w && w <= MAX_AREA_DIM,
                    1 <= h && h <= MAX_AREA_DIM,
                    west_total == (h + 10) * 5,
                    ey < h + 10,
                    ex <= 5,
                    ref_idx < w * h,
                    out.len() == west_total + ey * 5 + ex,
                    forall|k: int| 0 <= k < out.len() as int ==> (
                        out[k].strip < 4 && out[k].ref_tile_idx < w * h
                    ),
                ]);
                verus_builtin::decreases(5 - ex);
            });
            out.push(BorderCoord {
                strip: STRIP_EAST,
                grid_x: (w as i32) + (ex as i32),
                grid_y: gy,
                ref_tile_idx: ref_idx,
                corner1_present: c1_present,
                corner2_present: c2_present,
                edge_present: e_present,
            });
            ex = ex + 1;
        }
        ey = ey + 1;
    }

    // 3. South strip: y in -5..0, x in 0..w
    let we_total = 10 * h + 100;
    let _ = we_total;
    let mut sy: usize = 0;
    while sy < 5 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= w && w <= MAX_AREA_DIM,
                1 <= h && h <= MAX_AREA_DIM,
                we_total == 10 * h + 100,
                sy <= 5,
                out.len() == we_total + sy * w,
                forall|k: int| 0 <= k < out.len() as int ==> (
                    out[k].strip < 4 && out[k].ref_tile_idx < w * h
                ),
            ]);
            verus_builtin::decreases(5 - sy);
        });
        let gy: i32 = (sy as i32) - BORDER_RING;
        let mut sx: usize = 0;
        while sx < w {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    1 <= w && w <= MAX_AREA_DIM,
                    1 <= h && h <= MAX_AREA_DIM,
                    we_total == 10 * h + 100,
                    sy < 5,
                    sx <= w,
                    out.len() == we_total + sy * w + sx,
                    forall|k: int| 0 <= k < out.len() as int ==> (
                        out[k].strip < 4 && out[k].ref_tile_idx < w * h
                    ),
                ]);
                verus_builtin::decreases(w - sx);
            });
            let ref_idx = perimeter_ref_tile_index(w, h, STRIP_SOUTH, sx as i32, gy);
            out.push(BorderCoord {
                strip: STRIP_SOUTH,
                grid_x: sx as i32,
                grid_y: gy,
                ref_tile_idx: ref_idx,
                corner1_present: true,
                corner2_present: true,
                edge_present: true,
            });
            sx = sx + 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(sy * w + w == (sy + 1) * w) by (nonlinear_arith);
        }
        sy = sy + 1;
    }

    // 4. North strip: y in h..h+5, x in 0..w
    let wes_total = 10 * h + 5 * w + 100;
    let _ = wes_total;
    let mut ny: usize = 0;
    while ny < 5 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= w && w <= MAX_AREA_DIM,
                1 <= h && h <= MAX_AREA_DIM,
                wes_total == 10 * h + 5 * w + 100,
                ny <= 5,
                out.len() == wes_total + ny * w,
                forall|k: int| 0 <= k < out.len() as int ==> (
                    out[k].strip < 4 && out[k].ref_tile_idx < w * h
                ),
            ]);
            verus_builtin::decreases(5 - ny);
        });
        let gy: i32 = (h as i32) + (ny as i32);
        let mut nx: usize = 0;
        while nx < w {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    1 <= w && w <= MAX_AREA_DIM,
                    1 <= h && h <= MAX_AREA_DIM,
                    wes_total == 10 * h + 5 * w + 100,
                    ny < 5,
                    nx <= w,
                    out.len() == wes_total + ny * w + nx,
                    forall|k: int| 0 <= k < out.len() as int ==> (
                        out[k].strip < 4 && out[k].ref_tile_idx < w * h
                    ),
                ]);
                verus_builtin::decreases(w - nx);
            });
            let ref_idx = perimeter_ref_tile_index(w, h, STRIP_NORTH, nx as i32, gy);
            out.push(BorderCoord {
                strip: STRIP_NORTH,
                grid_x: nx as i32,
                grid_y: gy,
                ref_tile_idx: ref_idx,
                corner1_present: true,
                corner2_present: true,
                edge_present: true,
            });
            nx = nx + 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(ny * w + w == (ny + 1) * w) by (nonlinear_arith);
        }
        ny = ny + 1;
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct RawBorderRow<'a> {
        c1: &'a [u8],
        c2: &'a [u8],
        edge: &'a [u8],
        model: &'a [u8],
        height: i32,
    }

    fn eq_icase(a: &[u8], b: &[u8]) -> bool {
        a.len() == b.len() && a.iter().zip(b.iter()).all(|(&x, &y)| ascii_lower_byte(x) == ascii_lower_byte(y))
    }

    /// Independent linear-scan oracle mirroring `CNWCArea::LoadBorder` row-by-row matching.
    fn linear_oracle<'a>(
        rows: &'a [RawBorderRow<'a>],
        c1: &[u8],
        c2: &[u8],
        edge: &[u8],
    ) -> Option<(u32, bool, &'a [u8], i32)> {
        for (i, r) in rows.iter().enumerate() {
            if !eq_icase(r.edge, edge) {
                continue;
            }
            if eq_icase(r.c1, c1) && eq_icase(r.c2, c2) {
                return Some((i as u32, false, r.model, r.height));
            }
            if eq_icase(r.c1, c2) && eq_icase(r.c2, c1) {
                return Some((i as u32, true, r.model, r.height));
            }
        }
        None
    }

    #[test]
    fn table_matches_linear_oracle_on_precedence_swaps_and_case() {
        let rows = [
            // Row 0: symmetric corners -> must always resolve direct (swapped=false).
            RawBorderRow {
                c1: b"Grass",
                c2: b"Grass",
                edge: b"Plain",
                model: b"ttr01_e01_01",
                height: 0,
            },
            // Row 1: asymmetric corners -> direct for (Grass, Cliff), swapped for (Cliff, Grass).
            RawBorderRow {
                c1: b"Grass",
                c2: b"Cliff",
                edge: b"Slope",
                model: b"ttr01_e02_01",
                height: 1,
            },
            // Row 2: reversed order of Row 1 -> Row 1 swapped must STILL win over Row 2 direct!
            RawBorderRow {
                c1: b"Cliff",
                c2: b"Grass",
                edge: b"Slope",
                model: b"ttr01_e99_99",
                height: 9,
            },
            // Row 3: outer corner entry with empty corner1 and empty edge.
            RawBorderRow {
                c1: b"",
                c2: b"Water",
                edge: b"",
                model: b"ttr01_c01_01",
                height: -1,
            },
        ];

        let mut table = BorderTableIndex::with_row_capacity(rows.len());
        for (i, r) in rows.iter().enumerate() {
            table.insert_row(i as u32, r.c1, r.c2, r.edge, r.model, r.height);
        }

        let queries: &[(&[u8], &[u8], &[u8])] = &[
            (b"GRASS", b"grass", b"PLAIN"),
            (b"grass", b"CLIFF", b"slope"),
            (b"cliff", b"GRASS", b"SLOPE"),
            (b"", b"WATER", b""),
            (b"water", b"", b""),
            (b"Grass", b"Water", b"Plain"),
            (b"", b"", b""),
        ];

        for &(c1, c2, edge) in queries {
            let expected = linear_oracle(&rows, c1, c2, edge);
            let got = table.lookup(c1, c2, edge);
            match (expected, got) {
                (None, None) => {}
                (Some((erow, eswap, emodel, eheight)), Some(m)) => {
                    assert_eq!(m.row, erow);
                    assert_eq!(m.swapped, eswap);
                    assert_eq!(m.height, eheight);
                    assert_eq!(table.model_bytes(m), emodel);
                }
                (e, g) => panic!("mismatch for ({:?}, {:?}, {:?}): expected {:?}, got {:?}", c1, c2, edge, e, g),
            }
        }
    }

    #[test]
    fn strip_orientations_match_engine_convention() {
        assert_eq!(strip_orientation(STRIP_WEST, false), 0);
        assert_eq!(strip_orientation(STRIP_WEST, true), 2);
        assert_eq!(strip_orientation(STRIP_EAST, false), 0);
        assert_eq!(strip_orientation(STRIP_EAST, true), 2);
        assert_eq!(strip_orientation(STRIP_SOUTH, false), 1);
        assert_eq!(strip_orientation(STRIP_SOUTH, true), 3);
        assert_eq!(strip_orientation(STRIP_NORTH, false), 1);
        assert_eq!(strip_orientation(STRIP_NORTH, true), 3);
    }

    #[test]
    fn perimeter_coords_and_area_dims_validation() {
        assert_eq!(validate_area_dims(0, 4), None);
        assert_eq!(validate_area_dims(4, 0), None);
        assert_eq!(validate_area_dims(-1, 4), None);
        assert_eq!(validate_area_dims(33, 4), None);
        assert_eq!(validate_area_dims(i32::MAX, i32::MAX), None);
        assert_eq!(validate_area_dims(1, 1), Some((1, 1)));
        assert_eq!(validate_area_dims(32, 32), Some((32, 32)));

        for &(w, h) in &[(1usize, 1usize), (4, 6), (32, 32)] {
            let coords = generate_border_coords(w, h);
            assert_eq!(coords.len(), border_tile_count(w, h));
            assert_eq!(coords.len(), 10 * (w + h) + 100);
            for c in &coords {
                assert!(c.strip < 4);
                assert!(c.ref_tile_idx < w * h);
            }
        }
    }

    #[test]
    fn high_collision_table_preserves_every_key() {
        let count = 200usize;
        let mut table = BorderTableIndex::with_row_capacity(count);
        for i in 0..count {
            let c1 = alloc::format!("CornerA_{i}");
            let c2 = alloc::format!("CornerB_{i}");
            let edge = alloc::format!("Edge_{}", i % 7);
            let model = alloc::format!("mod_{i:04}");
            assert!(table.insert_row(i as u32, c1.as_bytes(), c2.as_bytes(), edge.as_bytes(), model.as_bytes(), i as i32));
        }
        for i in 0..count {
            let c1 = alloc::format!("cornera_{i}");
            let c2 = alloc::format!("CORNERB_{i}");
            let edge = alloc::format!("edge_{}", i % 7);
            let model = alloc::format!("mod_{i:04}");

            let direct = table.lookup(c1.as_bytes(), c2.as_bytes(), edge.as_bytes()).unwrap();
            assert_eq!(direct.row, i as u32);
            assert!(!direct.swapped);
            assert_eq!(direct.height, i as i32);
            assert_eq!(table.model_bytes(direct), model.as_bytes());

            let swapped = table.lookup(c2.as_bytes(), c1.as_bytes(), edge.as_bytes()).unwrap();
            assert_eq!(swapped.row, i as u32);
            assert!(swapped.swapped);
            assert_eq!(table.model_bytes(swapped), model.as_bytes());
        }
    }

    #[test]
    fn duplicate_oversized_and_full_table_do_not_leak_arena_or_loop() {
        let mut table = BorderTableIndex::with_row_capacity(1);
        assert_eq!(table.cap, MIN_TABLE_CAP);

        // First insert succeeds.
        assert!(table.insert_row(0, b"Grass", b"Cliff", b"Plain", b"m_0", 1));
        let arena_after_first = table.arena.len();
        // Exact duplicate & swapped duplicate must be rejected with zero arena growth.
        assert!(!table.insert_row(1, b"GRASS", b"CLIFF", b"PLAIN", b"m_dup", 2));
        assert!(!table.insert_row(2, b"cliff", b"grass", b"plain", b"m_dup2", 3));
        assert_eq!(table.arena.len(), arena_after_first);

        // Oversized key / model rejected with zero arena growth.
        let long_key = [b'a'; MAX_KEY_BYTES + 1];
        let long_model = [b'm'; MAX_MODEL_BYTES + 1];
        assert!(!table.insert_row(3, &long_key, b"b", b"e", b"m", 0));
        assert!(!table.insert_row(4, b"a", &long_key, b"e", b"m", 0));
        assert!(!table.insert_row(5, b"a", b"b", &long_key, b"m", 0));
        assert!(!table.insert_row(6, b"a", b"b", b"e", &long_model, 0));
        assert_eq!(table.arena.len(), arena_after_first);

        // Fill remaining 14 slots to 100% occupancy (16/16) using symmetric keys (1 slot each).
        for k in 0..(MIN_TABLE_CAP - 2) {
            let s = alloc::format!("k{k}");
            assert!(table.insert_row(10 + k as u32, s.as_bytes(), s.as_bytes(), b"e", b"m", 0));
        }
        assert_eq!(table.len, table.cap);
        let arena_at_full = table.arena.len();

        // Additional insert on full table returns false with zero arena growth.
        assert!(!table.insert_row(99, b"extra", b"extra", b"e", b"m_extra", 0));
        assert_eq!(table.arena.len(), arena_at_full);

        // Lookup of absent key on 100% full table terminates cleanly and returns None.
        assert_eq!(table.lookup(b"absent", b"absent", b"e"), None);
        // Existing keys still resolve accurately.
        assert_eq!(table.lookup(b"grass", b"cliff", b"plain").unwrap().row, 0);
        assert_eq!(table.lookup(b"k0", b"k0", b"e").unwrap().row, 10);
    }

    #[test]
    fn blank_2da_sentinel_non_ascii_and_perimeter_presence_flags() {
        assert!(is_2da_blank(b"****"));
        assert_eq!(normalize_2da_cell(b"****"), b"");
        assert!(!is_2da_blank(b"***"));
        assert!(!is_2da_blank(b"*****"));
        assert!(!is_2da_blank(b"*** "));
        assert_eq!(normalize_2da_cell(b"Grass"), b"Grass");

        // Boundary ASCII bytes around 'A'..='Z' plus high bytes 0x80..=0xFF.
        assert_eq!(ascii_lower_byte(b'@'), b'@');
        assert_eq!(ascii_lower_byte(b'A'), b'a');
        assert_eq!(ascii_lower_byte(b'Z'), b'z');
        assert_eq!(ascii_lower_byte(b'['), b'[');
        assert_eq!(ascii_lower_byte(0xC0), 0xC0);
        assert_eq!(ascii_lower_byte(0xFF), 0xFF);

        let mut tbl = BorderTableIndex::with_row_capacity(4);
        let raw_c1 = normalize_2da_cell(b"****");
        let raw_c2 = b"T\xC3\xA9st_09";
        let raw_e = normalize_2da_cell(b"****");
        assert!(tbl.insert_row(0, raw_c1, raw_c2, raw_e, b"mod_utf8", -3));
        let m = tbl.lookup(b"", b"t\xC3\xA9ST_09", b"").unwrap();
        assert_eq!(m.row, 0);
        assert!(!m.swapped);
        assert_eq!(m.height, -3);
        assert_eq!(tbl.model_bytes(m), b"mod_utf8");

        // Verify exact hand-computed strip coordinates & corner presence on a 3x2 area.
        let coords = generate_border_coords(3, 2);
        assert_eq!(coords.len(), 10 * (3 + 2) + 100);
        // First tile: West strip, grid_x=-5, grid_y=-5 -> clamped ref (0, 0)=0, c1=false, c2=true, edge=false.
        let w_bot = coords[0];
        assert_eq!((w_bot.strip, w_bot.grid_x, w_bot.grid_y, w_bot.ref_tile_idx), (STRIP_WEST, -5, -5, 0));
        assert_eq!((w_bot.corner1_present, w_bot.corner2_present, w_bot.edge_present), (false, true, false));
        // West strip inside playable y=1 (yi=6): ref (0, 1)=3, all present.
        let w_mid = coords[6 * 5];
        assert_eq!((w_mid.strip, w_mid.grid_y, w_mid.ref_tile_idx), (STRIP_WEST, 1, 3));
        assert_eq!((w_mid.corner1_present, w_mid.corner2_present, w_mid.edge_present), (true, true, true));
        // West strip above playable y=2 (yi=7): ref (0, 1)=3, c1=true, c2=false, edge=false.
        let w_top = coords[7 * 5];
        assert_eq!((w_top.strip, w_top.grid_y, w_top.ref_tile_idx), (STRIP_WEST, 2, 3));
        assert_eq!((w_top.corner1_present, w_top.corner2_present, w_top.edge_present), (true, false, false));

        // East strip starts at (2 + 10) * 5 = 60: y=-5 has c1=true, c2=false (flipped vs West), ref (2, 0)=2.
        let e_bot = coords[60];
        assert_eq!((e_bot.strip, e_bot.grid_x, e_bot.grid_y, e_bot.ref_tile_idx), (STRIP_EAST, 3, -5, 2));
        assert_eq!((e_bot.corner1_present, e_bot.corner2_present, e_bot.edge_present), (true, false, false));
        // East strip y=2 (ey=7): ref (2, 1)=5, c1=false, c2=true.
        let e_top = coords[60 + 7 * 5];
        assert_eq!((e_top.strip, e_top.grid_y, e_top.ref_tile_idx), (STRIP_EAST, 2, 5));
        assert_eq!((e_top.corner1_present, e_top.corner2_present, e_top.edge_present), (false, true, false));

        // South strip starts at 120: x=2, y=-5 -> ref (2, 0)=2.
        let s_tile = coords[120 + 2];
        assert_eq!((s_tile.strip, s_tile.grid_x, s_tile.grid_y, s_tile.ref_tile_idx), (STRIP_SOUTH, 2, -5, 2));
        // North strip starts at 120 + 15 = 135: x=1, y=2 -> ref (1, 1)=4.
        let n_tile = coords[135 + 1];
        assert_eq!((n_tile.strip, n_tile.grid_x, n_tile.grid_y, n_tile.ref_tile_idx), (STRIP_NORTH, 1, 2, 4));
    }

    #[test]
    fn regression_atomic_asymmetric_insert_on_last_slot_and_tight_arena() {
        // Bug #1 regression: asymmetric row when only 1 free slot remains (`t.len == t.cap - 1`).
        let mut table = BorderTableIndex::with_row_capacity(1);
        assert_eq!(table.cap, MIN_TABLE_CAP);
        for k in 0..(MIN_TABLE_CAP - 1) {
            let s = alloc::format!("sym_{k:02}");
            assert!(table.insert_row(k as u32, s.as_bytes(), s.as_bytes(), b"e", b"m_sym", 0));
        }
        assert_eq!(table.len, table.cap - 1);
        let arena_before = table.arena.len();

        // Asymmetric row needs 2 slots -> MUST fail atomically with ZERO partial commit or arena growth!
        assert!(!table.insert_row(99, b"AsymLeft", b"AsymRight", b"Cliff", b"mod_asym", 5));
        assert_eq!(table.len, table.cap - 1);
        assert_eq!(table.arena.len(), arena_before);
        assert_eq!(table.lookup(b"AsymLeft", b"AsymRight", b"Cliff"), None);
        assert_eq!(table.lookup(b"AsymRight", b"AsymLeft", b"Cliff"), None);

        // Symmetric row needs only 1 slot -> MUST still succeed cleanly in the final slot!
        assert!(table.insert_row(100, b"SymLast", b"SYMLAST", b"Cliff", b"mod_last", 7));
        assert_eq!(table.len, table.cap);
        let m = table.lookup(b"symlast", b"symlast", b"cliff").unwrap();
        assert_eq!(m.row, 100);
        assert!(!m.swapped);
        assert_eq!(table.model_bytes(m), b"mod_last");

        // Bug #2 regression: asymmetric row when `MAX_ARENA_BYTES - t.arena.len() == model.len() + key_bytes`
        // (enough for model + 1 key copy, NOT model + 2 key copies).
        let mut tight = BorderTableIndex::with_row_capacity(4);
        let c1 = b"GrassCorner";
        let c2 = b"StoneCorner";
        let edge = b"RiverEdge";
        let model = b"ttr01_e77_01";
        let key_bytes = c1.len() + c2.len() + edge.len();
        let one_key_budget = model.len() + key_bytes;
        tight.arena.resize(MAX_ARENA_BYTES - one_key_budget, 0u8);
        let tight_arena_before = tight.arena.len();
        let tight_len_before = tight.len;

        assert!(!tight.insert_row(77, c1, c2, edge, model, 3));
        assert_eq!(tight.len, tight_len_before);
        assert_eq!(tight.arena.len(), tight_arena_before);
        assert_eq!(tight.lookup(c1, c2, edge), None);
        assert_eq!(tight.lookup(c2, c1, edge), None);

        // A symmetric row with identical `model.len() + key_bytes` fits in exact remaining arena!
        let sc = b"SymmetricKey"; // 12 bytes
        let se = b"EdgeName";     // 8 bytes -> key_bytes = 12 + 12 + 8 = 32
        let sm = b"m_exact";      // 7 bytes -> total = 39
        assert!(sm.len() + sc.len() * 2 + se.len() <= one_key_budget);
        assert!(tight.insert_row(78, sc, sc, se, sm, 4));
        let ms = tight.lookup(sc, sc, se).unwrap();
        assert_eq!(ms.row, 78);
        assert!(!ms.swapped);
        assert_eq!(tight.model_bytes(ms), sm);
    }

    #[test]
    fn randomized_1000_row_and_near_full_probe_chain_differential_oracle() {
        use alloc::string::String;

        let mut rng: u64 = 0x1357_9BDF_2468_ACE0;
        let mut next_u64 = || {
            rng = rng
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            rng
        };

        let vocab = [
            "Grass", "GRASS", "Cliff", "cliff", "Water", "WATER", "Road", "Sand", "Snow",
            "Swamp", "Lava", "Stone", "Chasm", "Forest", "Mud", "",
        ];

        // 1. 1,000-row randomized differential test vs linear_oracle.
        let n_rows = if cfg!(miri) { 120usize } else { 1000usize };
        let mut owned: Vec<(String, String, String, String, i32)> = Vec::with_capacity(n_rows);
        for i in 0..n_rows {
            let a = vocab[(next_u64() as usize) % vocab.len()];
            let b = vocab[(next_u64() as usize) % vocab.len()];
            let e = vocab[(next_u64() as usize) % vocab.len()];
            let c1 = alloc::format!("{a}_{}", (next_u64() as usize) % 24);
            let c2 = alloc::format!("{b}_{}", (next_u64() as usize) % 24);
            let edge = alloc::format!("{e}_{}", (next_u64() as usize) % 8);
            let model = alloc::format!("mdl_{i:04}");
            let h = ((next_u64() >> 48) as i32) - 32768;
            owned.push((c1, c2, edge, model, h));
        }

        let raw_rows: Vec<RawBorderRow<'_>> = owned
            .iter()
            .map(|(c1, c2, edge, model, h)| RawBorderRow {
                c1: c1.as_bytes(),
                c2: c2.as_bytes(),
                edge: edge.as_bytes(),
                model: model.as_bytes(),
                height: *h,
            })
            .collect();

        let mut table = BorderTableIndex::with_row_capacity(n_rows);
        for (i, r) in raw_rows.iter().enumerate() {
            table.insert_row(i as u32, r.c1, r.c2, r.edge, r.model, r.height);
        }

        let flip_case = |s: &[u8], seed: u64| -> Vec<u8> {
            s.iter()
                .enumerate()
                .map(|(k, &ch)| {
                    if ((seed >> (k & 63)) & 1) != 0 {
                        if ch.is_ascii_lowercase() {
                            ch - 32
                        } else if ch.is_ascii_uppercase() {
                            ch + 32
                        } else {
                            ch
                        }
                    } else {
                        ch
                    }
                })
                .collect()
        };

        let check_query = |tbl: &BorderTableIndex, rows: &[RawBorderRow<'_>], c1: &[u8], c2: &[u8], edge: &[u8]| {
            let expected = linear_oracle(rows, c1, c2, edge);
            let got = tbl.lookup(c1, c2, edge);
            match (expected, got) {
                (None, None) => {}
                (Some((erow, eswap, emodel, eheight)), Some(m)) => {
                    assert_eq!(m.row, erow);
                    assert_eq!(m.swapped, eswap);
                    assert_eq!(m.height, eheight);
                    assert_eq!(tbl.model_bytes(m), emodel);
                }
                (e, g) => panic!("oracle mismatch: expected {:?}, got {:?}", e, g),
            }
        };

        // Query every row in direct + swapped order with randomized case flips, plus absent keys.
        for (i, r) in raw_rows.iter().enumerate() {
            let qc1 = flip_case(r.c1, next_u64());
            let qc2 = flip_case(r.c2, next_u64());
            let qe = flip_case(r.edge, next_u64());
            check_query(&table, &raw_rows, &qc1, &qc2, &qe);
            check_query(&table, &raw_rows, &qc2, &qc1, &qe);
            if i % 5 == 0 {
                let miss = alloc::format!("absent_{i}");
                check_query(&table, &raw_rows, miss.as_bytes(), &qc2, &qe);
            }
        }

        // 2. Near-100% load test: `with_row_capacity(4)` (cap = 16) with 18 attempted rows forcing
        //    long linear probe chains and verifying exact parity on every accepted row.
        let mut tiny = BorderTableIndex::with_row_capacity(4);
        assert_eq!(tiny.cap, MIN_TABLE_CAP);
        let mut accepted_owned: Vec<(u32, String, String, String, String, i32)> = Vec::new();
        for i in 0..18usize {
            let sym = i % 3 == 0;
            let c1 = alloc::format!("T{i}");
            let c2 = if sym { c1.clone() } else { alloc::format!("U{i}") };
            let edge = alloc::format!("E{}", i % 2);
            let model = alloc::format!("tm_{i:02}");
            let ok = tiny.insert_row(i as u32, c1.as_bytes(), c2.as_bytes(), edge.as_bytes(), model.as_bytes(), i as i32);
            if ok {
                accepted_owned.push((i as u32, c1, c2, edge, model, i as i32));
            }
        }
        assert!(tiny.len >= 14, "expected near-full load factor, got {}/{}", tiny.len, tiny.cap);

        // Every accepted row MUST resolve identically in both direct and swapped orientations.
        for (row_id, c1, c2, edge, model, h) in &accepted_owned {
            let d = tiny.lookup(c1.as_bytes(), c2.as_bytes(), edge.as_bytes()).unwrap();
            assert_eq!(d.row, *row_id);
            assert!(!d.swapped);
            assert_eq!(d.height, *h);
            assert_eq!(tiny.model_bytes(d), model.as_bytes());

            let s = tiny.lookup(c2.as_bytes(), c1.as_bytes(), edge.as_bytes()).unwrap();
            assert_eq!(s.row, *row_id);
            assert_eq!(s.swapped, !eq_icase(c1.as_bytes(), c2.as_bytes()));
            assert_eq!(tiny.model_bytes(s), model.as_bytes());
        }
        assert_eq!(tiny.lookup(b"NeverInserted", b"Nope", b"E0"), None);
    }

    #[test]
    fn generate_border_coords_full_geometric_set_oracle() {
        use alloc::collections::BTreeSet;

        let dims = [1usize, 2, 5, 32];
        for &w in &dims {
            for &h in &dims {
                let coords = generate_border_coords(w, h);
                let wi = w as i32;
                let hi = h as i32;

                // Build exact geometric perimeter ring `[-5..w+5) x [-5..h+5) \ [0..w) x [0..h)`.
                let mut expected: BTreeSet<(i32, i32)> = BTreeSet::new();
                for y in -BORDER_RING..(hi + BORDER_RING) {
                    for x in -BORDER_RING..(wi + BORDER_RING) {
                        if x < 0 || x >= wi || y < 0 || y >= hi {
                            expected.insert((x, y));
                        }
                    }
                }

                assert_eq!(
                    coords.len(),
                    expected.len(),
                    "tile count mismatch for ({w}x{h})"
                );

                let mut seen: BTreeSet<(i32, i32)> = BTreeSet::new();
                for c in &coords {
                    assert!(
                        seen.insert((c.grid_x, c.grid_y)),
                        "duplicate coordinate ({}, {}) for ({w}x{h})",
                        c.grid_x,
                        c.grid_y
                    );

                    // Exact clamped reference tile index.
                    let exp_tx = c.grid_x.clamp(0, wi - 1) as usize;
                    let exp_ty = c.grid_y.clamp(0, hi - 1) as usize;
                    assert_eq!(
                        c.ref_tile_idx,
                        exp_ty * w + exp_tx,
                        "ref_tile_idx mismatch at ({}, {}) for ({w}x{h})",
                        c.grid_x,
                        c.grid_y
                    );

                    // Exact strip assignment and corner/edge presence flags.
                    if c.grid_x < 0 {
                        assert_eq!(c.strip, STRIP_WEST);
                        assert_eq!(c.corner1_present, c.grid_y >= 0);
                        assert_eq!(c.corner2_present, c.grid_y < hi);
                        assert_eq!(c.edge_present, c.grid_y >= 0 && c.grid_y < hi);
                    } else if c.grid_x >= wi {
                        assert_eq!(c.strip, STRIP_EAST);
                        assert_eq!(c.corner1_present, c.grid_y < hi);
                        assert_eq!(c.corner2_present, c.grid_y >= 0);
                        assert_eq!(c.edge_present, c.grid_y >= 0 && c.grid_y < hi);
                    } else if c.grid_y < 0 {
                        assert_eq!(c.strip, STRIP_SOUTH);
                        assert!(c.corner1_present && c.corner2_present && c.edge_present);
                    } else {
                        assert_eq!(c.strip, STRIP_NORTH);
                        assert!(c.corner1_present && c.corner2_present && c.edge_present);
                    }
                }
                assert_eq!(seen, expected, "coordinate set mismatch for ({w}x{h})");
            }
        }
    }
}
