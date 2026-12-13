//! Verus-verified 2-level paged flat lookup table mirroring `CGameObjectArray`.
//!
//! Eliminates modulo bucket hashing and linked-list pointer chasing in
//! `CGameObjectArray::GetGameObject` while faithfully preserving NWN's two
//! 31-bit object-ID namespaces (bit 31 clear vs bit 31 set) and both ascending
//! normal IDs (`0..0x7F000000`) and descending character IDs (`0x7FFFFFFF` down
//! to `0x7F000001`).

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Sentinel object ID representing no object (`OBJECT_INVALID`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJECT_INVALID: u32 = 0x7F00_0000;

/// Bit 31 selecting the client/upper object-ID namespace.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLIENT_BIT: u32 = 0x8000_0000;

/// Lower 31-bit object-ID mask (`id & 0x7FFF_FFFF`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STRIPPED_MASK: u32 = 0x7FFF_FFFF;

/// Start of the descending character-ID zone inside each 31-bit half.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHAR_ZONE_START: u32 = 0x7F00_0000;

/// Log2 entries per leaf page (`1 << 12 = 4096` entries = 32 KiB per page on 64-bit).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAGE_SHIFT: u32 = 12;

/// Number of pointer slots per allocated leaf page.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAGE_SIZE: usize = 4096;

/// Intra-page offset mask (`PAGE_SIZE - 1`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAGE_MASK: u32 = 0x0FFF;

/// Maximum directory length for the ascending normal zone (`0x7F00_0000 >> 12`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_NORMAL_PAGES: usize = 0x7F000;

/// Maximum directory length for the descending character zone (`0x0100_0000 >> 12`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CHAR_PAGES: usize = 0x1000;

/// Maximum page index across any directory (`MAX_NORMAL_PAGES`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PAGES: usize = MAX_NORMAL_PAGES;

/// `CGameObjectArray` return code on lookup/mutation success.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_ARRAY_SUCCESS: u8 = 0;

/// `CGameObjectArray` return code when an object ID is absent or invalid.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_ARRAY_BAD_ID: u8 = 1;

/// Decomposed 2-level page address for any 32-bit NWN `OBJECT_ID`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ObjKey {
    pub is_client: bool,
    pub is_char_zone: bool,
    pub page: usize,
    pub off: usize,
}

/// One lazily allocated leaf page of `PAGE_SIZE` raw object pointers (`0` = empty slot).
/// The slot array exists only while the page holds a live slot: clearing the last one frees it.
#[derive(Clone, Debug)]
pub struct ObjPage {
    pub slots: Vec<usize>,
    /// Non-zero slots in `slots` (`0` while unallocated).
    pub live: usize,
}

/// Growable page directory covering one `(is_client, is_char_zone)` quadrant.
#[derive(Clone, Debug)]
pub struct ObjPageDir {
    pub pages: Vec<ObjPage>,
    pub max_pages: usize,
}

/// 2-level paged flat mirror of a single `CGameObjectArray` instance.
#[derive(Clone, Debug)]
pub struct ObjPageTable {
    pub srv_normal: ObjPageDir,
    pub srv_char: ObjPageDir,
    pub cli_normal: ObjPageDir,
    pub cli_char: ObjPageDir,
    pub live_count: usize,
    /// Leaf pages currently allocated across all four directories. Host-side accounting for
    /// its per-mirror page cap; not part of `table_wf`.
    pub alloc_pages: usize,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExObjKey(ObjKey);

    #[verifier::external_type_specification]
    pub struct ExObjPage(ObjPage);

    #[verifier::external_type_specification]
    pub struct ExObjPageDir(ObjPageDir);

    #[verifier::external_type_specification]
    pub struct ExObjPageTable(ObjPageTable);

    pub open spec fn spec_slot_of(id: u32) -> u32 {
        let stripped = id & 0x7FFF_FFFFu32;
        if stripped < 0x7F00_0000u32 {
            stripped
        } else {
            (0x7FFF_FFFFu32 - stripped) as u32
        }
    }

    pub open spec fn spec_decompose(id: u32) -> ObjKey {
        let is_client = (id & 0x8000_0000u32) != 0u32;
        let stripped = id & 0x7FFF_FFFFu32;
        let is_char_zone = stripped >= 0x7F00_0000u32;
        let slot = spec_slot_of(id);
        ObjKey {
            is_client,
            is_char_zone,
            page: (slot >> 12u32) as usize,
            off: (slot & 0x0FFFu32) as usize,
        }
    }

    pub open spec fn key_wf(k: ObjKey) -> bool {
        k.off < PAGE_SIZE
            && (!k.is_char_zone ==> k.page < MAX_NORMAL_PAGES)
            && (k.is_char_zone ==> k.page < MAX_CHAR_PAGES)
            && k.page < MAX_PAGES
    }

    pub proof fn lemma_decompose_bounds(id: u32)
        ensures
            key_wf(spec_decompose(id)),
    {
        let stripped = id & 0x7FFF_FFFFu32;
        assert(stripped <= 0x7FFF_FFFFu32) by (bit_vector)
            requires stripped == (id & 0x7FFF_FFFFu32);
        if stripped < 0x7F00_0000u32 {
            let slot = stripped;
            assert((slot >> 12u32) < 0x7F000u32 && (slot & 0x0FFFu32) < 4096u32) by (bit_vector)
                requires slot < 0x7F00_0000u32;
        } else {
            let slot = (0x7FFF_FFFFu32 - stripped) as u32;
            assert(slot <= 0x00FF_FFFFu32);
            assert((slot >> 12u32) < 0x1000u32 && (slot & 0x0FFFu32) < 4096u32) by (bit_vector)
                requires slot <= 0x00FF_FFFFu32;
        }
    }

    /// Decomposition is strictly injective across all `2^32` possible `u32` object IDs.
    pub proof fn lemma_decompose_injective(a: u32, b: u32)
        requires
            spec_decompose(a) == spec_decompose(b),
        ensures
            a == b,
    {
        let sa = spec_slot_of(a);
        let sb = spec_slot_of(b);
        let ka = spec_decompose(a);
        let kb = spec_decompose(b);
        assert((sa >> 12u32) == (sb >> 12u32) && (sa & 0x0FFFu32) == (sb & 0x0FFFu32)) by {
            assert(ka.page == kb.page && ka.off == kb.off);
        }
        assert(sa == sb) by (bit_vector)
            requires
                (sa >> 12u32) == (sb >> 12u32),
                (sa & 0x0FFFu32) == (sb & 0x0FFFu32);
        let st_a = a & 0x7FFF_FFFFu32;
        let st_b = b & 0x7FFF_FFFFu32;
        assert(st_a <= 0x7FFF_FFFFu32 && st_b <= 0x7FFF_FFFFu32) by (bit_vector)
            requires st_a == (a & 0x7FFF_FFFFu32), st_b == (b & 0x7FFF_FFFFu32);
        if st_a < 0x7F00_0000u32 {
            assert(!ka.is_char_zone && !kb.is_char_zone);
            assert(st_b < 0x7F00_0000u32);
            assert(st_a == st_b);
        } else {
            assert(ka.is_char_zone && kb.is_char_zone);
            assert(st_b >= 0x7F00_0000u32);
            assert(st_a == st_b);
        }
        assert(a == b) by (bit_vector)
            requires
                ((a & 0x8000_0000u32) != 0u32) == ((b & 0x8000_0000u32) != 0u32),
                (a & 0x7FFF_FFFFu32) == (b & 0x7FFF_FFFFu32);
    }

    /// Flipping bit 31 always yields a distinct key (`id` and `id ^ 0x80000000` never collide).
    pub proof fn lemma_client_bit_distinct(id: u32)
        ensures
            spec_decompose(id) != spec_decompose(id ^ 0x8000_0000u32),
    {
        let flipped = id ^ 0x8000_0000u32;
        assert(flipped != id) by (bit_vector)
            requires flipped == (id ^ 0x8000_0000u32);
        if spec_decompose(id) == spec_decompose(flipped) {
            lemma_decompose_injective(id, flipped);
        }
    }

    pub open spec fn spec_reconstruct(k: ObjKey) -> u32 {
        let p_u32 = k.page as u32;
        let o_u32 = k.off as u32;
        let slot = (p_u32 << 12u32) | o_u32;
        let stripped = if !k.is_char_zone {
            slot
        } else {
            (0x7FFF_FFFFu32 - slot) as u32
        };
        if k.is_client {
            stripped | 0x8000_0000u32
        } else {
            stripped
        }
    }

    /// Explicit left-inverse lemma: reconstructing any decomposed ID recovers `id`.
    pub proof fn lemma_reconstruct_decompose_left_inverse(id: u32)
        ensures
            spec_reconstruct(spec_decompose(id)) == id,
    {
        lemma_decompose_bounds(id);
        let k = spec_decompose(id);
        let r = spec_reconstruct(k);
        let p_u32 = k.page as u32;
        let o_u32 = k.off as u32;
        let slot = (p_u32 << 12u32) | o_u32;
        if !k.is_char_zone {
            assert(slot < 0x7F00_0000u32 && (slot >> 12u32) == p_u32 && (slot & 0x0FFFu32) == o_u32) by (bit_vector)
                requires p_u32 < 0x7F000u32, o_u32 < 4096u32, slot == ((p_u32 << 12u32) | o_u32);
            let stripped = slot;
            if k.is_client {
                assert((r & 0x8000_0000u32) != 0u32 && (r & 0x7FFF_FFFFu32) == stripped) by (bit_vector)
                    requires stripped < 0x7F00_0000u32, r == (stripped | 0x8000_0000u32);
            } else {
                assert((r & 0x8000_0000u32) == 0u32 && (r & 0x7FFF_FFFFu32) == stripped) by (bit_vector)
                    requires stripped < 0x7F00_0000u32, r == stripped;
            }
        } else {
            assert(slot <= 0x00FF_FFFFu32 && (slot >> 12u32) == p_u32 && (slot & 0x0FFFu32) == o_u32) by (bit_vector)
                requires p_u32 < 0x1000u32, o_u32 < 4096u32, slot == ((p_u32 << 12u32) | o_u32);
            let stripped = (0x7FFF_FFFFu32 - slot) as u32;
            assert(stripped >= 0x7F00_0000u32 && stripped <= 0x7FFF_FFFFu32 && (0x7FFF_FFFFu32 - stripped) as u32 == slot);
            if k.is_client {
                assert((r & 0x8000_0000u32) != 0u32 && (r & 0x7FFF_FFFFu32) == stripped) by (bit_vector)
                    requires stripped >= 0x7F00_0000u32, stripped <= 0x7FFF_FFFFu32, r == (stripped | 0x8000_0000u32);
            } else {
                assert((r & 0x8000_0000u32) == 0u32 && (r & 0x7FFF_FFFFu32) == stripped) by (bit_vector)
                    requires stripped >= 0x7F00_0000u32, stripped <= 0x7FFF_FFFFu32, r == stripped;
            }
        }
        assert(spec_decompose(r) == k);
        lemma_decompose_injective(r, id);
    }

    pub open spec fn spec_seq_count_nonzero(slots: Seq<usize>, hi: int) -> int
        decreases if hi > 0 { hi } else { 0 },
    {
        if hi <= 0 {
            0
        } else {
            spec_seq_count_nonzero(slots, hi - 1)
                + if slots[hi - 1] != 0usize { 1int } else { 0int }
        }
    }

    pub open spec fn spec_page_count_nonzero(p: &ObjPage) -> int {
        if p.slots@.len() == PAGE_SIZE {
            spec_seq_count_nonzero(p.slots@, PAGE_SIZE as int)
        } else {
            0
        }
    }

    pub open spec fn spec_pages_count_nonzero(pages: Seq<ObjPage>, hi: int) -> int
        decreases if hi > 0 { hi } else { 0 },
    {
        if hi <= 0 {
            0
        } else {
            spec_pages_count_nonzero(pages, hi - 1) + spec_page_count_nonzero(&pages[hi - 1])
        }
    }

    pub open spec fn spec_dir_count_nonzero(d: &ObjPageDir) -> int {
        spec_pages_count_nonzero(d.pages@, d.pages@.len() as int)
    }

    pub open spec fn spec_count_nonzero(t: &ObjPageTable) -> int {
        spec_dir_count_nonzero(&t.srv_normal)
            + spec_dir_count_nonzero(&t.srv_char)
            + spec_dir_count_nonzero(&t.cli_normal)
            + spec_dir_count_nonzero(&t.cli_char)
    }

    pub proof fn lemma_seq_count_nonzero_bounds(slots: Seq<usize>, hi: int)
        requires
            0 <= hi <= slots.len(),
        ensures
            0 <= spec_seq_count_nonzero(slots, hi) <= hi,
        decreases hi,
    {
        if hi > 0 {
            lemma_seq_count_nonzero_bounds(slots, hi - 1);
        }
    }

    pub proof fn lemma_seq_count_nonzero_all_zero(slots: Seq<usize>, hi: int)
        requires
            0 <= hi <= slots.len(),
            forall|k: int| 0 <= k < hi ==> slots[k] == 0usize,
        ensures
            spec_seq_count_nonzero(slots, hi) == 0,
        decreases hi,
    {
        if hi > 0 {
            lemma_seq_count_nonzero_all_zero(slots, hi - 1);
        }
    }

    pub proof fn lemma_seq_count_nonzero_zero_implies_all_zero(slots: Seq<usize>, hi: int)
        requires
            0 <= hi <= slots.len(),
            spec_seq_count_nonzero(slots, hi) == 0,
        ensures
            forall|k: int| 0 <= k < hi ==> slots[k] == 0usize,
        decreases hi,
    {
        if hi > 0 {
            lemma_seq_count_nonzero_bounds(slots, hi - 1);
            lemma_seq_count_nonzero_zero_implies_all_zero(slots, hi - 1);
        }
    }

    pub proof fn lemma_seq_count_nonzero_eq_prefix(a: Seq<usize>, b: Seq<usize>, hi: int)
        requires
            0 <= hi <= a.len(),
            hi <= b.len(),
            forall|k: int| 0 <= k < hi ==> a[k] == b[k],
        ensures
            spec_seq_count_nonzero(a, hi) == spec_seq_count_nonzero(b, hi),
        decreases hi,
    {
        if hi > 0 {
            lemma_seq_count_nonzero_eq_prefix(a, b, hi - 1);
        }
    }

    pub proof fn lemma_seq_count_nonzero_update(slots: Seq<usize>, hi: int, idx: int, val: usize)
        requires
            0 <= idx < hi <= slots.len(),
        ensures
            spec_seq_count_nonzero(slots.update(idx, val), hi)
                == spec_seq_count_nonzero(slots, hi)
                    + (if val != 0usize { 1int } else { 0int })
                    - (if slots[idx] != 0usize { 1int } else { 0int }),
        decreases hi,
    {
        if idx < hi - 1 {
            lemma_seq_count_nonzero_update(slots, hi - 1, idx, val);
        } else {
            lemma_seq_count_nonzero_eq_prefix(slots.update(idx, val), slots, hi - 1);
        }
    }

    pub proof fn lemma_pages_count_nonzero_nonneg(pages: Seq<ObjPage>, hi: int)
        requires
            0 <= hi <= pages.len(),
        ensures
            spec_pages_count_nonzero(pages, hi) >= 0,
        decreases hi,
    {
        if hi > 0 {
            lemma_pages_count_nonzero_nonneg(pages, hi - 1);
            if pages[hi - 1].slots@.len() == PAGE_SIZE {
                lemma_seq_count_nonzero_bounds(pages[hi - 1].slots@, PAGE_SIZE as int);
            }
        }
    }

    pub proof fn lemma_pages_count_nonzero_eq_prefix(a: Seq<ObjPage>, b: Seq<ObjPage>, hi: int)
        requires
            0 <= hi <= a.len(),
            hi <= b.len(),
            forall|k: int| 0 <= k < hi ==> a[k] == b[k],
        ensures
            spec_pages_count_nonzero(a, hi) == spec_pages_count_nonzero(b, hi),
        decreases hi,
    {
        if hi > 0 {
            lemma_pages_count_nonzero_eq_prefix(a, b, hi - 1);
        }
    }

    pub proof fn lemma_pages_count_nonzero_push_empty(pages: Seq<ObjPage>, empty: ObjPage)
        requires
            empty.slots@.len() == 0,
        ensures
            spec_pages_count_nonzero(pages.push(empty), (pages.len() + 1) as int)
                == spec_pages_count_nonzero(pages, pages.len() as int),
    {
        let p2 = pages.push(empty);
        assert(p2[pages.len() as int] == empty);
        assert(spec_page_count_nonzero(&empty) == 0);
        lemma_pages_count_nonzero_eq_prefix(p2, pages, pages.len() as int);
    }

    pub proof fn lemma_pages_count_nonzero_update(
        pages: Seq<ObjPage>,
        hi: int,
        idx: int,
        new_page: ObjPage,
    )
        requires
            0 <= idx < hi <= pages.len(),
        ensures
            spec_pages_count_nonzero(pages.update(idx, new_page), hi)
                == spec_pages_count_nonzero(pages, hi)
                    + spec_page_count_nonzero(&new_page)
                    - spec_page_count_nonzero(&pages[idx]),
        decreases hi,
    {
        if idx < hi - 1 {
            lemma_pages_count_nonzero_update(pages, hi - 1, idx, new_page);
        } else {
            lemma_pages_count_nonzero_eq_prefix(pages.update(idx, new_page), pages, hi - 1);
        }
    }

    /// A page is either unallocated or holds at least one live slot, so allocated leaf pages
    /// never outnumber live objects.
    pub open spec fn page_wf(p: &ObjPage) -> bool {
        (p.slots@.len() == 0 && p.live == 0usize)
            || (p.slots@.len() == PAGE_SIZE
                && p.live > 0usize
                && p.live as int == spec_seq_count_nonzero(p.slots@, PAGE_SIZE as int))
    }

    pub open spec fn page_read(p: &ObjPage, off: int) -> usize {
        if p.slots@.len() == PAGE_SIZE && 0 <= off && off < PAGE_SIZE as int {
            p.slots@[off]
        } else {
            0usize
        }
    }

    pub open spec fn dir_wf(d: &ObjPageDir) -> bool {
        d.pages@.len() <= d.max_pages as int
            && (forall|p: int| 0 <= p < d.pages@.len() ==> page_wf(&d.pages@[p]))
    }

    pub open spec fn dir_read(d: &ObjPageDir, page: int, off: int) -> usize {
        if 0 <= page && page < d.pages@.len() {
            page_read(&d.pages@[page], off)
        } else {
            0usize
        }
    }

    pub open spec fn dir_page_allocated(d: &ObjPageDir, page: int) -> bool {
        0 <= page && page < d.pages@.len() && d.pages@[page].slots@.len() == PAGE_SIZE
    }

    pub open spec fn table_page_allocated(t: &ObjPageTable, k: ObjKey) -> bool {
        if !k.is_client {
            if !k.is_char_zone {
                dir_page_allocated(&t.srv_normal, k.page as int)
            } else {
                dir_page_allocated(&t.srv_char, k.page as int)
            }
        } else {
            if !k.is_char_zone {
                dir_page_allocated(&t.cli_normal, k.page as int)
            } else {
                dir_page_allocated(&t.cli_char, k.page as int)
            }
        }
    }

    pub open spec fn table_wf(t: &ObjPageTable) -> bool {
        dir_wf(&t.srv_normal) && t.srv_normal.max_pages == MAX_NORMAL_PAGES
            && dir_wf(&t.srv_char) && t.srv_char.max_pages == MAX_CHAR_PAGES
            && dir_wf(&t.cli_normal) && t.cli_normal.max_pages == MAX_NORMAL_PAGES
            && dir_wf(&t.cli_char) && t.cli_char.max_pages == MAX_CHAR_PAGES
            && t.live_count as int == spec_count_nonzero(t)
    }

    pub open spec fn table_read(t: &ObjPageTable, id: u32) -> usize {
        let k = spec_decompose(id);
        if !k.is_client {
            if !k.is_char_zone {
                dir_read(&t.srv_normal, k.page as int, k.off as int)
            } else {
                dir_read(&t.srv_char, k.page as int, k.off as int)
            }
        } else {
            if !k.is_char_zone {
                dir_read(&t.cli_normal, k.page as int, k.off as int)
            } else {
                dir_read(&t.cli_char, k.page as int, k.off as int)
            }
        }
    }
}

/// Decompose any 32-bit NWN `OBJECT_ID` into `(is_client, is_char_zone, page, off)`
/// using shift/mask only (no modulo division).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_decompose(id),
        key_wf(r),
))]
pub fn decompose_object_id(id: u32) -> ObjKey {
    let is_client = (id & CLIENT_BIT) != 0;
    let stripped = id & STRIPPED_MASK;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(stripped <= STRIPPED_MASK) by (bit_vector)
            requires stripped == (id & STRIPPED_MASK);
    }
    let is_char_zone = stripped >= CHAR_ZONE_START;
    let slot: u32 = if !is_char_zone {
        stripped
    } else {
        STRIPPED_MASK - stripped
    };
    let page = (slot >> PAGE_SHIFT) as usize;
    let off = (slot & PAGE_MASK) as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_decompose_bounds(id);
    }
    ObjKey {
        is_client,
        is_char_zone,
        page,
        off,
    }
}

/// Inverse of [`decompose_object_id`]: reconstruct the unique `u32` object ID for a well-formed key.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        key_wf(k),
    ensures
        r == spec_reconstruct(k),
        spec_decompose(r) == k,
        forall|id: u32| k == spec_decompose(id) ==> r == id,
))]
pub fn reconstruct_object_id(k: ObjKey) -> u32 {
    let p_u32 = k.page as u32;
    let o_u32 = k.off as u32;
    let slot = (p_u32 << PAGE_SHIFT) | o_u32;
    #[cfg(verus_keep_ghost)]
    proof! {
        if !k.is_char_zone {
            assert(slot < 0x7F00_0000u32 && (slot >> 12u32) == p_u32 && (slot & 0x0FFFu32) == o_u32) by (bit_vector)
                requires p_u32 < 0x7F000u32, o_u32 < 4096u32, slot == ((p_u32 << 12u32) | o_u32);
        } else {
            assert(slot <= 0x00FF_FFFFu32 && (slot >> 12u32) == p_u32 && (slot & 0x0FFFu32) == o_u32) by (bit_vector)
                requires p_u32 < 0x1000u32, o_u32 < 4096u32, slot == ((p_u32 << 12u32) | o_u32);
        }
    }
    let stripped: u32 = if !k.is_char_zone {
        slot
    } else {
        STRIPPED_MASK - slot
    };
    let r: u32 = if k.is_client {
        stripped | CLIENT_BIT
    } else {
        stripped
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        if !k.is_char_zone {
            if k.is_client {
                assert((r & 0x8000_0000u32) != 0u32 && (r & 0x7FFF_FFFFu32) == stripped) by (bit_vector)
                    requires stripped < 0x7F00_0000u32, r == (stripped | 0x8000_0000u32);
            } else {
                assert((r & 0x8000_0000u32) == 0u32 && (r & 0x7FFF_FFFFu32) == stripped) by (bit_vector)
                    requires stripped < 0x7F00_0000u32, r == stripped;
            }
        } else {
            assert(stripped >= 0x7F00_0000u32 && stripped <= 0x7FFF_FFFFu32 && (0x7FFF_FFFFu32 - stripped) as u32 == slot);
            if k.is_client {
                assert((r & 0x8000_0000u32) != 0u32 && (r & 0x7FFF_FFFFu32) == stripped) by (bit_vector)
                    requires stripped >= 0x7F00_0000u32, stripped <= 0x7FFF_FFFFu32, r == (stripped | 0x8000_0000u32);
            } else {
                assert((r & 0x8000_0000u32) == 0u32 && (r & 0x7FFF_FFFFu32) == stripped) by (bit_vector)
                    requires stripped >= 0x7F00_0000u32, stripped <= 0x7FFF_FFFFu32, r == stripped;
            }
        }
        assert forall|id: u32| k == spec_decompose(id) implies r == id by {
            lemma_decompose_injective(r, id);
        }
    }
    r
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        page_wf(&r),
        r.slots@.len() == 0,
        spec_page_count_nonzero(&r) == 0,
        forall|o: int| page_read(&r, o) == 0usize,
))]
pub fn obj_page_empty() -> ObjPage {
    ObjPage {
        slots: Vec::new(),
        live: 0,
    }
}

impl ObjPage {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn empty() -> ObjPage {
        obj_page_empty()
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            page_wf(self),
            off < PAGE_SIZE,
        ensures
            r == page_read(self, off as int),
    ))]
    pub fn get(&self, off: usize) -> usize {
        if self.slots.len() == PAGE_SIZE {
            self.slots[off]
        } else {
            0
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(prev =>
        requires
            page_wf(old(self)),
            off < PAGE_SIZE,
        ensures
            page_wf(final(self)),
            prev == page_read(old(self), off as int),
            page_read(final(self), off as int) == val,
            spec_page_count_nonzero(final(self))
                == spec_page_count_nonzero(old(self))
                    + (if val != 0usize { 1int } else { 0int })
                    - (if prev != 0usize { 1int } else { 0int }),
            val == 0usize ==> final(self).slots@.len() <= old(self).slots@.len(),
            val != 0usize ==> final(self).slots@.len() == PAGE_SIZE,
            forall|k: int| 0 <= k < PAGE_SIZE as int && k != off as int ==>
                page_read(final(self), k) == page_read(old(self), k),
    ))]
    pub fn set(&mut self, off: usize, val: usize) -> usize {
        if self.slots.len() == 0 {
            if val == 0 {
                return 0;
            }
            let z = vec![0usize; PAGE_SIZE];
            self.slots = z;
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_seq_count_nonzero_all_zero(self.slots@, PAGE_SIZE as int);
                lemma_seq_count_nonzero_update(self.slots@, PAGE_SIZE as int, off as int, val);
            }
            self.slots[off] = val;
            self.live = 1;
            0
        } else {
            let prev = self.slots[off];
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_seq_count_nonzero_update(self.slots@, PAGE_SIZE as int, off as int, val);
                lemma_seq_count_nonzero_bounds(self.slots@.update(off as int, val), PAGE_SIZE as int);
            }
            self.slots[off] = val;
            if prev == 0 && val != 0 {
                self.live = self.live + 1;
            } else if prev != 0 && val == 0 {
                self.live = self.live - 1;
                if self.live == 0 {
                    // Last live slot cleared: release the 32 KiB slot array.
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        lemma_seq_count_nonzero_zero_implies_all_zero(self.slots@, PAGE_SIZE as int);
                        assert forall|k: int| 0 <= k < PAGE_SIZE as int && k != off as int implies
                            old(self).slots@[k] == 0usize by {
                            assert(self.slots@[k] == 0usize);
                            assert(self.slots@[k] == old(self).slots@[k]);
                        }
                    }
                    self.slots = Vec::new();
                }
            }
            prev
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        dir_wf(&r),
        r.max_pages == max_pages,
        r.pages@.len() == 0,
        spec_dir_count_nonzero(&r) == 0,
        forall|p: int, o: int| dir_read(&r, p, o) == 0usize,
))]
pub fn obj_page_dir_new(max_pages: usize) -> ObjPageDir {
    ObjPageDir {
        pages: Vec::new(),
        max_pages,
    }
}

impl ObjPageDir {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new_dir(max_pages: usize) -> ObjPageDir {
        obj_page_dir_new(max_pages)
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            dir_wf(self),
            page < self.max_pages,
            off < PAGE_SIZE,
        ensures
            r == dir_read(self, page as int, off as int),
    ))]
    pub fn get(&self, page: usize, off: usize) -> usize {
        if page < self.pages.len() {
            self.pages[page].get(off)
        } else {
            0
        }
    }

    /// Whether leaf page `page` currently owns a slot array.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == dir_page_allocated(self, page as int),
    ))]
    pub fn page_allocated(&self, page: usize) -> bool {
        page < self.pages.len() && self.pages[page].slots.len() == PAGE_SIZE
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            dir_wf(old(self)),
            page < old(self).max_pages,
        ensures
            dir_wf(final(self)),
            final(self).max_pages == old(self).max_pages,
            page < final(self).pages.len(),
            spec_dir_count_nonzero(final(self)) == spec_dir_count_nonzero(old(self)),
            forall|p: int, o: int| dir_read(final(self), p, o) == dir_read(old(self), p, o),
    ))]
    fn ensure_page(&mut self, page: usize) {
        while self.pages.len() <= page {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    dir_wf(self),
                    self.max_pages == old(self).max_pages,
                    page < self.max_pages,
                    self.pages@.len() >= old(self).pages@.len(),
                    spec_dir_count_nonzero(self) == spec_dir_count_nonzero(old(self)),
                    forall|p: int| 0 <= p < old(self).pages@.len() ==> self.pages@[p] == old(self).pages@[p],
                    forall|p: int| old(self).pages@.len() <= p < self.pages@.len() ==> self.pages@[p].slots@.len() == 0,
                ]);
                verus_builtin::decreases((page + 1) - self.pages.len());
            });
            let empty = obj_page_empty();
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_pages_count_nonzero_push_empty(self.pages@, empty);
            }
            self.pages.push(empty);
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|p: int, o: int| dir_read(self, p, o) == dir_read(old(self), p, o) by {
                if 0 <= p && p < old(self).pages@.len() {
                    assert(self.pages@[p] == old(self).pages@[p]);
                } else if old(self).pages@.len() <= p && p < self.pages@.len() {
                    assert(self.pages@[p].slots@.len() == 0);
                }
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(prev =>
        requires
            dir_wf(old(self)),
            page < old(self).pages.len(),
            off < PAGE_SIZE,
        ensures
            dir_wf(final(self)),
            final(self).max_pages == old(self).max_pages,
            final(self).pages@.len() == old(self).pages@.len(),
            prev == dir_read(old(self), page as int, off as int),
            dir_read(final(self), page as int, off as int) == val,
            spec_dir_count_nonzero(final(self))
                == spec_dir_count_nonzero(old(self))
                    + (if val != 0usize { 1int } else { 0int })
                    - (if prev != 0usize { 1int } else { 0int }),
            val == 0usize ==> forall|p: int| 0 <= p < final(self).pages@.len() ==>
                final(self).pages@[p].slots@.len() <= old(self).pages@[p].slots@.len(),
            forall|p2: int, o2: int|
                (0 <= p2 < final(self).max_pages as int
                    && 0 <= o2 < PAGE_SIZE as int
                    && (p2 != page as int || o2 != off as int)) ==>
                    dir_read(final(self), p2, o2) == dir_read(old(self), p2, o2),
    ))]
    fn set_in_bounds(&mut self, page: usize, off: usize, val: usize) -> usize {
        let prev = self.pages[page].set(off, val);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.pages@ =~= old(self).pages@.update(page as int, self.pages@[page as int]));
            lemma_pages_count_nonzero_update(
                old(self).pages@,
                old(self).pages@.len() as int,
                page as int,
                self.pages@[page as int],
            );
            assert forall|p: int| 0 <= p < self.pages@.len() implies page_wf(&self.pages@[p]) by {
                if p != page as int {
                    assert(self.pages@[p] == old(self).pages@[p]);
                }
            }
            assert forall|p: int| 0 <= p < self.pages@.len() && val == 0usize implies
                self.pages@[p].slots@.len() <= old(self).pages@[p].slots@.len() by {
                if p != page as int {
                    assert(self.pages@[p] == old(self).pages@[p]);
                }
            }
            assert forall|p2: int, o2: int|
                (0 <= p2 < self.max_pages as int
                    && 0 <= o2 < PAGE_SIZE as int
                    && (p2 != page as int || o2 != off as int)) implies
                    dir_read(self, p2, o2) == dir_read(old(self), p2, o2) by {
                if p2 < self.pages@.len() {
                    if p2 != page as int {
                        assert(self.pages@[p2] == old(self).pages@[p2]);
                    }
                }
            }
        }
        prev
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(prev =>
        requires
            dir_wf(old(self)),
            page < old(self).max_pages,
            off < PAGE_SIZE,
        ensures
            dir_wf(final(self)),
            final(self).max_pages == old(self).max_pages,
            prev == dir_read(old(self), page as int, off as int),
            dir_read(final(self), page as int, off as int) == val,
            spec_dir_count_nonzero(final(self))
                == spec_dir_count_nonzero(old(self))
                    + (if val != 0usize { 1int } else { 0int })
                    - (if prev != 0usize { 1int } else { 0int }),
            val == 0usize ==> final(self).pages@.len() == old(self).pages@.len(),
            val == 0usize ==> forall|p: int| 0 <= p < final(self).pages@.len() ==>
                final(self).pages@[p].slots@.len() <= old(self).pages@[p].slots@.len(),
            forall|p2: int, o2: int|
                (0 <= p2 < final(self).max_pages as int
                    && 0 <= o2 < PAGE_SIZE as int
                    && (p2 != page as int || o2 != off as int)) ==>
                    dir_read(final(self), p2, o2) == dir_read(old(self), p2, o2),
    ))]
    pub fn set(&mut self, page: usize, off: usize, val: usize) -> usize {
        if page >= self.pages.len() {
            if val == 0 {
                return 0;
            }
            self.ensure_page(page);
        }
        self.set_in_bounds(page, off, val)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            dir_wf(old(self)),
        ensures
            dir_wf(final(self)),
            final(self).max_pages == old(self).max_pages,
            final(self).pages@.len() == 0,
            spec_dir_count_nonzero(final(self)) == 0,
            forall|p: int, o: int| dir_read(final(self), p, o) == 0usize,
    ))]
    pub fn clear(&mut self) {
        self.pages = Vec::new();
    }
}

/// Construct an empty, well-formed [`ObjPageTable`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        table_wf(&r),
        r.live_count == 0,
        forall|id: u32| table_read(&r, id) == 0usize,
))]
pub fn new_obj_page_table() -> ObjPageTable {
    ObjPageTable {
        srv_normal: obj_page_dir_new(MAX_NORMAL_PAGES),
        srv_char: obj_page_dir_new(MAX_CHAR_PAGES),
        cli_normal: obj_page_dir_new(MAX_NORMAL_PAGES),
        cli_char: obj_page_dir_new(MAX_CHAR_PAGES),
        live_count: 0,
        alloc_pages: 0,
    }
}

impl ObjPageTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_obj_page_table()
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            table_wf(self),
        ensures
            r == if table_read(self, id) == 0usize { None } else { Some(table_read(self, id)) },
    ))]
    pub fn get(&self, id: u32) -> Option<usize> {
        let k = decompose_object_id(id);
        let ptr = if !k.is_client {
            if !k.is_char_zone {
                self.srv_normal.get(k.page, k.off)
            } else {
                self.srv_char.get(k.page, k.off)
            }
        } else if !k.is_char_zone {
            self.cli_normal.get(k.page, k.off)
        } else {
            self.cli_char.get(k.page, k.off)
        };
        if ptr == 0 {
            None
        } else {
            Some(ptr)
        }
    }

    /// Whether the leaf page addressed by `k` currently owns a slot array.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == table_page_allocated(self, k),
    ))]
    fn key_page_allocated(&self, k: ObjKey) -> bool {
        if !k.is_client {
            if !k.is_char_zone {
                self.srv_normal.page_allocated(k.page)
            } else {
                self.srv_char.page_allocated(k.page)
            }
        } else if !k.is_char_zone {
            self.cli_normal.page_allocated(k.page)
        } else {
            self.cli_char.page_allocated(k.page)
        }
    }

    /// Insert or overwrite `id -> ptr` (`ptr == 0` delegates to [`Self::delete`] so `live_count`
    /// never drifts and zero pages are allocated). Returns previous pointer if present.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(prev =>
        requires
            table_wf(old(self)),
            (ptr != 0usize && table_read(old(self), id) == 0usize) ==> old(self).live_count < usize::MAX,
        ensures
            table_wf(final(self)),
            table_read(final(self), id) == ptr,
            final(self).live_count as int == spec_count_nonzero(final(self)),
            prev == if table_read(old(self), id) == 0usize { None } else { Some(table_read(old(self), id)) },
            (ptr != 0usize && prev.is_none()) ==> final(self).live_count == old(self).live_count + 1,
            (ptr != 0usize && prev.is_some()) ==> final(self).live_count == old(self).live_count,
            (ptr == 0usize && prev.is_some()) ==> final(self).live_count + 1 == old(self).live_count,
            (ptr == 0usize && prev.is_none()) ==> final(self).live_count == old(self).live_count,
            ptr == 0usize ==> (
                final(self).srv_normal.pages@.len() == old(self).srv_normal.pages@.len()
                && final(self).srv_char.pages@.len() == old(self).srv_char.pages@.len()
                && final(self).cli_normal.pages@.len() == old(self).cli_normal.pages@.len()
                && final(self).cli_char.pages@.len() == old(self).cli_char.pages@.len()
                && (forall|p: int| 0 <= p < final(self).srv_normal.pages@.len() ==>
                    final(self).srv_normal.pages@[p].slots@.len() <= old(self).srv_normal.pages@[p].slots@.len())
                && (forall|p: int| 0 <= p < final(self).srv_char.pages@.len() ==>
                    final(self).srv_char.pages@[p].slots@.len() <= old(self).srv_char.pages@[p].slots@.len())
                && (forall|p: int| 0 <= p < final(self).cli_normal.pages@.len() ==>
                    final(self).cli_normal.pages@[p].slots@.len() <= old(self).cli_normal.pages@[p].slots@.len())
                && (forall|p: int| 0 <= p < final(self).cli_char.pages@.len() ==>
                    final(self).cli_char.pages@[p].slots@.len() <= old(self).cli_char.pages@[p].slots@.len())
            ),
            forall|other: u32| other != id ==> table_read(final(self), other) == table_read(old(self), other),
    ))]
    pub fn insert(&mut self, id: u32, ptr: usize) -> Option<usize> {
        if ptr == 0 {
            return self.delete(id);
        }
        let k = decompose_object_id(id);
        if !self.key_page_allocated(k) && self.alloc_pages < usize::MAX {
            // A non-zero store always leaves the page allocated.
            self.alloc_pages = self.alloc_pages + 1;
        }
        let old_ptr = if !k.is_client {
            if !k.is_char_zone {
                self.srv_normal.set(k.page, k.off, ptr)
            } else {
                self.srv_char.set(k.page, k.off, ptr)
            }
        } else if !k.is_char_zone {
            self.cli_normal.set(k.page, k.off, ptr)
        } else {
            self.cli_char.set(k.page, k.off, ptr)
        };
        if old_ptr == 0 && self.live_count < usize::MAX {
            self.live_count = self.live_count + 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|other: u32| other != id implies
                table_read(self, other) == table_read(old(self), other) by {
                lemma_decompose_bounds(other);
                let ko = spec_decompose(other);
                if ko == k {
                    lemma_decompose_injective(other, id);
                }
            }
        }
        if old_ptr == 0 {
            None
        } else {
            Some(old_ptr)
        }
    }

    /// Remove `id` from the page table without allocating pages or slot arrays, freeing the
    /// leaf page when `id` was its last live slot. Returns the removed pointer if present.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(prev =>
        requires
            table_wf(old(self)),
        ensures
            table_wf(final(self)),
            table_read(final(self), id) == 0usize,
            final(self).live_count as int == spec_count_nonzero(final(self)),
            prev == if table_read(old(self), id) == 0usize { None } else { Some(table_read(old(self), id)) },
            prev.is_some() ==> final(self).live_count + 1 == old(self).live_count,
            prev.is_none() ==> final(self).live_count == old(self).live_count,
            final(self).srv_normal.pages@.len() == old(self).srv_normal.pages@.len(),
            final(self).srv_char.pages@.len() == old(self).srv_char.pages@.len(),
            final(self).cli_normal.pages@.len() == old(self).cli_normal.pages@.len(),
            final(self).cli_char.pages@.len() == old(self).cli_char.pages@.len(),
            forall|p: int| 0 <= p < final(self).srv_normal.pages@.len() ==>
                final(self).srv_normal.pages@[p].slots@.len() <= old(self).srv_normal.pages@[p].slots@.len(),
            forall|p: int| 0 <= p < final(self).srv_char.pages@.len() ==>
                final(self).srv_char.pages@[p].slots@.len() <= old(self).srv_char.pages@[p].slots@.len(),
            forall|p: int| 0 <= p < final(self).cli_normal.pages@.len() ==>
                final(self).cli_normal.pages@[p].slots@.len() <= old(self).cli_normal.pages@[p].slots@.len(),
            forall|p: int| 0 <= p < final(self).cli_char.pages@.len() ==>
                final(self).cli_char.pages@[p].slots@.len() <= old(self).cli_char.pages@[p].slots@.len(),
            forall|other: u32| other != id ==> table_read(final(self), other) == table_read(old(self), other),
    ))]
    pub fn delete(&mut self, id: u32) -> Option<usize> {
        let k = decompose_object_id(id);
        let was_allocated = self.key_page_allocated(k);
        let old_ptr = if !k.is_client {
            if !k.is_char_zone {
                self.srv_normal.set(k.page, k.off, 0)
            } else {
                self.srv_char.set(k.page, k.off, 0)
            }
        } else if !k.is_char_zone {
            self.cli_normal.set(k.page, k.off, 0)
        } else {
            self.cli_char.set(k.page, k.off, 0)
        };
        if was_allocated && !self.key_page_allocated(k) && self.alloc_pages > 0 {
            self.alloc_pages = self.alloc_pages - 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_pages_count_nonzero_nonneg(self.srv_normal.pages@, self.srv_normal.pages@.len() as int);
            lemma_pages_count_nonzero_nonneg(self.srv_char.pages@, self.srv_char.pages@.len() as int);
            lemma_pages_count_nonzero_nonneg(self.cli_normal.pages@, self.cli_normal.pages@.len() as int);
            lemma_pages_count_nonzero_nonneg(self.cli_char.pages@, self.cli_char.pages@.len() as int);
        }
        if old_ptr != 0 && self.live_count > 0 {
            self.live_count = self.live_count - 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|other: u32| other != id implies
                table_read(self, other) == table_read(old(self), other) by {
                lemma_decompose_bounds(other);
                let ko = spec_decompose(other);
                if ko == k {
                    lemma_decompose_injective(other, id);
                }
            }
        }
        if old_ptr == 0 {
            None
        } else {
            Some(old_ptr)
        }
    }

    /// Drop all allocated pages and reset `live_count` to zero.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            table_wf(old(self)),
        ensures
            table_wf(final(self)),
            final(self).live_count == 0,
            spec_count_nonzero(final(self)) == 0,
            forall|id: u32| table_read(final(self), id) == 0usize,
    ))]
    pub fn clear(&mut self) {
        self.srv_normal.clear();
        self.srv_char.clear();
        self.cli_normal.clear();
        self.cli_char.clear();
        self.live_count = 0;
        self.alloc_pages = 0;
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == self.live_count,
    ))]
    pub fn live_count(&self) -> usize {
        self.live_count
    }

    /// Leaf pages currently allocated (`PAGE_SIZE` slots each).
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == self.alloc_pages,
    ))]
    pub fn alloc_pages(&self) -> usize {
        self.alloc_pages
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Default for ObjPageTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

/// Multi-instance registry mapping live `CGameObjectArray*` addresses to independent
/// [`ObjPageTable`] mirrors (supporting simultaneous client + SP internal server arrays).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug, Default)]
pub struct ObjTableRegistry {
    entries: Vec<(usize, ObjPageTable)>,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl ObjTableRegistry {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn get(&self, array_ptr: usize) -> Option<&ObjPageTable> {
        for (ptr, tbl) in &self.entries {
            if *ptr == array_ptr {
                return Some(tbl);
            }
        }
        None
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn get_mut(&mut self, array_ptr: usize) -> Option<&mut ObjPageTable> {
        for (ptr, tbl) in &mut self.entries {
            if *ptr == array_ptr {
                return Some(tbl);
            }
        }
        None
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn get_or_create(&mut self, array_ptr: usize) -> &mut ObjPageTable {
        if let Some(pos) = self.entries.iter().position(|(p, _)| *p == array_ptr) {
            return &mut self.entries[pos].1;
        }
        self.entries.push((array_ptr, ObjPageTable::new()));
        let last = self.entries.len() - 1;
        &mut self.entries[last].1
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn remove(&mut self, array_ptr: usize) -> bool {
        if let Some(pos) = self.entries.iter().position(|(p, _)| *p == array_ptr) {
            self.entries.swap_remove(pos);
            true
        } else {
            false
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decompose_and_reconstruct_bijection_across_all_zones() {
        let samples = [
            0u32,
            1,
            4095,
            4096,
            0x0012_3456,
            0x7EFF_FFFF,
            OBJECT_INVALID,
            0x7F00_0001,
            0x7FFF_FFFE,
            0x7FFF_FFFF,
            0x8000_0000,
            0x8000_0001,
            0x8000_1000,
            0xFEFF_FFFF,
            0xFF00_0000,
            0xFF00_0001,
            0xFFFF_FFFE,
            0xFFFF_FFFF,
        ];
        for &id in &samples {
            let k = decompose_object_id(id);
            assert!(k.off < PAGE_SIZE);
            assert_eq!(reconstruct_object_id(k), id);
            let flipped = decompose_object_id(id ^ CLIENT_BIT);
            assert_ne!(k, flipped, "bit 31 must separate namespaces for {id:#x}");
        }
    }

    #[test]
    fn bit31_namespaces_never_collide() {
        let mut tbl = ObjPageTable::new();
        assert_eq!(tbl.insert(0x0000_0001, 0x1000), None);
        assert_eq!(tbl.insert(0x8000_0001, 0x2000), None);
        assert_eq!(tbl.insert(0x7FFF_FFFF, 0x3000), None);
        assert_eq!(tbl.insert(0xFFFF_FFFF, 0x4000), None);

        assert_eq!(tbl.get(0x0000_0001), Some(0x1000));
        assert_eq!(tbl.get(0x8000_0001), Some(0x2000));
        assert_eq!(tbl.get(0x7FFF_FFFF), Some(0x3000));
        assert_eq!(tbl.get(0xFFFF_FFFF), Some(0x4000));
        assert_eq!(tbl.live_count(), 4);

        // Deleting server ID leaves client ID intact
        assert_eq!(tbl.delete(0x0000_0001), Some(0x1000));
        assert_eq!(tbl.get(0x0000_0001), None);
        assert_eq!(tbl.get(0x8000_0001), Some(0x2000));
        assert_eq!(tbl.live_count(), 3);

        // Deleting descending char ID leaves client char ID intact
        assert_eq!(tbl.delete(0x7FFF_FFFF), Some(0x3000));
        assert_eq!(tbl.get(0x7FFF_FFFF), None);
        assert_eq!(tbl.get(0xFFFF_FFFF), Some(0x4000));
        assert_eq!(tbl.live_count(), 2);

        // Deleting absent ID does not allocate pages or underflow live_count
        assert_eq!(tbl.delete(0x1234_5678), None);
        assert_eq!(tbl.live_count(), 2);

        tbl.clear();
        assert_eq!(tbl.live_count(), 0);
        assert_eq!(tbl.get(0x8000_0001), None);
        assert_eq!(tbl.get(0xFFFF_FFFF), None);
    }

    #[test]
    fn registry_isolates_client_and_server_arrays() {
        let mut reg = ObjTableRegistry::new();
        let client_arr = 0xAA00usize;
        let server_arr = 0xBB00usize;

        reg.get_or_create(client_arr).insert(42, 0x1111);
        reg.get_or_create(server_arr).insert(42, 0x2222);

        assert_eq!(reg.len(), 2);
        assert_eq!(reg.get(client_arr).and_then(|t| t.get(42)), Some(0x1111));
        assert_eq!(reg.get(server_arr).and_then(|t| t.get(42)), Some(0x2222));

        assert!(reg.remove(client_arr));
        assert!(reg.get(client_arr).is_none());
        assert_eq!(reg.get(server_arr).and_then(|t| t.get(42)), Some(0x2222));
    }
}

#[cfg(test)]
mod edge_case_tests {
    use super::*;
    use alloc::collections::BTreeMap;

    #[test]
    fn differential_oracle_against_btreemap_across_all_four_zones() {
        let mut tbl = ObjPageTable::new();
        let mut oracle: BTreeMap<u32, usize> = BTreeMap::new();

        // Explicit boundary IDs across all 4 quadrants and page boundaries (pages 0..=2).
        let ids: [u32; 20] = [
            0,
            1,
            4095,
            4096,
            4097,
            8191,
            8192,
            0x7FFF_FFFF, // srv_char page 0 off 0
            0x7FFF_F000, // srv_char page 0 off 4095
            0x7FFF_EFFF, // srv_char page 1 off 0
            0x7FFF_E000, // srv_char page 1 off 4095
            0x8000_0000, // cli_normal page 0 off 0
            0x8000_0FFF, // cli_normal page 0 off 4095
            0x8000_1000, // cli_normal page 1 off 0
            0x8000_2000, // cli_normal page 2 off 0
            0xFFFF_FFFF, // cli_char page 0 off 0
            0xFFFF_F000, // cli_char page 0 off 4095
            0xFFFF_EFFF, // cli_char page 1 off 0
            0xFFFF_E000, // cli_char page 1 off 4095
            0x0000_002A,
        ];

        // Deterministic LCG driving interleaved insert, overwrite, delete, and lookup ops.
        let mut state: u64 = 0x1234_5678_9ABC_DEF1;
        for step in 0..400usize {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let id = ids[((state >> 32) as usize) % ids.len()];
            let op = ((state >> 16) as usize) % 3;
            match op {
                0 => {
                    let ptr = 0x10000 + step * 16;
                    let got = tbl.insert(id, ptr);
                    let exp = oracle.insert(id, ptr);
                    assert_eq!(got, exp, "insert step={step} id={id:#x}");
                }
                1 => {
                    let got = tbl.delete(id);
                    let exp = oracle.remove(&id);
                    assert_eq!(got, exp, "delete step={step} id={id:#x}");
                }
                _ => {
                    assert_eq!(tbl.get(id), oracle.get(&id).copied(), "get step={step} id={id:#x}");
                }
            }
            assert_eq!(tbl.live_count(), oracle.len(), "live_count step={step}");
        }

        for &id in &ids {
            assert_eq!(tbl.get(id), oracle.get(&id).copied());
        }
        tbl.clear();
        oracle.clear();
        assert_eq!(tbl.live_count(), 0);
        for &id in &ids {
            assert_eq!(tbl.get(id), None);
        }
    }

    #[test]
    fn overwrite_and_double_delete_preserve_live_count() {
        let mut tbl = ObjPageTable::new();
        assert_eq!(tbl.insert(7, 0x100), None);
        assert_eq!(tbl.live_count(), 1);
        // Overwriting an existing ID returns the previous pointer and keeps live_count == 1.
        assert_eq!(tbl.insert(7, 0x200), Some(0x100));
        assert_eq!(tbl.live_count(), 1);
        assert_eq!(tbl.get(7), Some(0x200));

        // First delete returns 0x200 and decrements; second delete is a no-op.
        assert_eq!(tbl.delete(7), Some(0x200));
        assert_eq!(tbl.live_count(), 0);
        assert_eq!(tbl.delete(7), None);
        assert_eq!(tbl.live_count(), 0);
    }

    #[test]
    fn high_page_lookup_and_delete_do_not_allocate_directory_pages() {
        let mut tbl = ObjPageTable::new();
        let extreme_ids = [
            0x7EFF_FFFFu32,
            OBJECT_INVALID,
            0x7F00_0001u32,
            0xFEFF_FFFFu32,
            0xFF00_0000u32,
            0xFF00_0001u32,
        ];
        for id in extreme_ids {
            assert_eq!(tbl.get(id), None);
            assert_eq!(tbl.delete(id), None);
        }
        assert_eq!(tbl.live_count(), 0);
        assert!(tbl.srv_normal.pages.is_empty());
        assert!(tbl.srv_char.pages.is_empty());
        assert!(tbl.cli_normal.pages.is_empty());
        assert!(tbl.cli_char.pages.is_empty());
    }

    #[test]
    fn registry_multi_array_swap_remove_and_reuse() {
        let mut reg = ObjTableRegistry::new();
        assert!(reg.is_empty());
        for (i, addr) in [0x1000usize, 0x2000, 0x3000, 0x4000].into_iter().enumerate() {
            reg.get_or_create(addr).insert(i as u32, addr + 0x10);
        }
        assert_eq!(reg.len(), 4);
        assert!(!reg.remove(0x9999));
        // Remove middle element (triggers swap_remove of last element 0x4000 into slot 1).
        assert!(reg.remove(0x2000));
        assert_eq!(reg.len(), 3);
        assert!(reg.get(0x2000).is_none());
        assert_eq!(reg.get(0x1000).and_then(|t| t.get(0)), Some(0x1010));
        assert_eq!(reg.get(0x3000).and_then(|t| t.get(2)), Some(0x3010));
        assert_eq!(reg.get(0x4000).and_then(|t| t.get(3)), Some(0x4010));

        // Re-creating a removed address yields a fresh empty table.
        assert_eq!(reg.get_or_create(0x2000).live_count(), 0);
        reg.clear();
        assert!(reg.is_empty());
    }

    #[test]
    fn insert_zero_ptr_acts_as_delete_and_preserves_live_count_and_lazy_alloc() {
        let mut tbl = ObjPageTable::new();
        let high_ids = [
            0x0010_0000u32,
            0x7F00_0001u32,
            0x8010_0000u32,
            0xFF00_0001u32,
        ];
        // Inserting ptr == 0 on absent IDs must NOT increment live_count or allocate any pages.
        for &id in &high_ids {
            assert_eq!(tbl.insert(id, 0), None);
            assert_eq!(tbl.get(id), None);
            assert_eq!(tbl.live_count(), 0);
        }
        assert!(tbl.srv_normal.pages.is_empty());
        assert!(tbl.srv_char.pages.is_empty());
        assert!(tbl.cli_normal.pages.is_empty());
        assert!(tbl.cli_char.pages.is_empty());

        // Inserting ptr == 0 on an existing ID removes it cleanly and decrements live_count.
        assert_eq!(tbl.insert(42, 0x1234), None);
        assert_eq!(tbl.insert(0x8000_002A, 0x5678), None);
        assert_eq!(tbl.live_count(), 2);

        assert_eq!(tbl.insert(42, 0), Some(0x1234));
        assert_eq!(tbl.get(42), None);
        assert_eq!(tbl.live_count(), 1);
        // Second insert(42, 0) is an idempotent no-op.
        assert_eq!(tbl.insert(42, 0), None);
        assert_eq!(tbl.live_count(), 1);
        assert_eq!(tbl.get(0x8000_002A), Some(0x5678));

        assert_eq!(tbl.insert(0x8000_002A, 0), Some(0x5678));
        assert_eq!(tbl.live_count(), 0);
        assert_eq!(tbl.get(0x8000_002A), None);
    }

    #[test]
    fn randomized_sparse_high_pages_differential_against_btreemap() {
        let mut tbl = ObjPageTable::new();
        let mut oracle: BTreeMap<u32, usize> = BTreeMap::new();

        // Build candidate IDs across all 4 quadrants on sparse pages {0, 1, 15, 64, 255}.
        let sparse_pages: [usize; 5] = [0, 1, 15, 64, 255];
        let offsets: [usize; 6] = [0, 1, 2047, 2048, 4094, 4095];
        let mut ids = Vec::new();
        for &is_client in &[false, true] {
            for &is_char_zone in &[false, true] {
                for &page in &sparse_pages {
                    for &off in &offsets {
                        let k = ObjKey {
                            is_client,
                            is_char_zone,
                            page,
                            off,
                        };
                        let id = reconstruct_object_id(k);
                        assert_eq!(decompose_object_id(id), k);
                        ids.push(id);
                    }
                }
            }
        }

        // Untouched high-page probes (page 500) that must never allocate directory entries on delete/zero-insert.
        let untouched_high_ids: [u32; 4] = [
            reconstruct_object_id(ObjKey { is_client: false, is_char_zone: false, page: 500, off: 7 }),
            reconstruct_object_id(ObjKey { is_client: false, is_char_zone: true, page: 500, off: 7 }),
            reconstruct_object_id(ObjKey { is_client: true, is_char_zone: false, page: 500, off: 7 }),
            reconstruct_object_id(ObjKey { is_client: true, is_char_zone: true, page: 500, off: 7 }),
        ];

        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let ops = if cfg!(miri) { 400usize } else { 1500usize };
        for step in 0..ops {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let id = ids[(state as usize) % ids.len()];
            match ((state >> 32) as usize) % 5 {
                0 | 1 => {
                    let ptr = 0x20_0000 + step * 8;
                    assert_eq!(tbl.insert(id, ptr), oracle.insert(id, ptr), "step={step}");
                }
                2 => {
                    assert_eq!(tbl.delete(id), oracle.remove(&id), "delete step={step}");
                }
                3 => {
                    // `insert(id, 0)` must agree with `oracle.remove(&id)`.
                    assert_eq!(tbl.insert(id, 0), oracle.remove(&id), "zero-insert step={step}");
                }
                _ => {
                    assert_eq!(tbl.get(id), oracle.get(&id).copied(), "get step={step}");
                }
            }
            assert_eq!(tbl.live_count(), oracle.len(), "live_count step={step}");

            if step % 50 == 0 {
                let hi = untouched_high_ids[(step / 50) % untouched_high_ids.len()];
                assert_eq!(tbl.delete(hi), None);
                assert_eq!(tbl.insert(hi, 0), None);
                assert_eq!(tbl.get(hi), None);
            }
        }

        // Verify full agreement across every ID and lazy non-allocation of untouched pages.
        for &id in &ids {
            assert_eq!(tbl.get(id), oracle.get(&id).copied());
        }
        assert!(tbl.srv_normal.pages.len() <= 256);
        assert!(tbl.srv_char.pages.len() <= 256);
        assert!(tbl.cli_normal.pages.len() <= 256);
        assert!(tbl.cli_char.pages.len() <= 256);
        // Untouched intermediate page 30 (between 15 and 64) must never have allocated leaf slots.
        for dir in [&tbl.srv_normal, &tbl.srv_char, &tbl.cli_normal, &tbl.cli_char] {
            if dir.pages.len() > 30 {
                assert!(dir.pages[30].slots.is_empty());
            }
        }

        tbl.clear();
        assert_eq!(tbl.live_count(), 0);
        for &id in &ids {
            assert_eq!(tbl.get(id), None);
        }
    }

    #[test]
    fn randomized_registry_differential_against_nested_btreemap() {
        let mut reg = ObjTableRegistry::new();
        let mut oracle: BTreeMap<usize, BTreeMap<u32, usize>> = BTreeMap::new();

        let arrays: [usize; 8] = [
            0x1000, 0x2000, 0x3000, 0x4000, 0x5000, 0x6000, 0x7000, 0x8000,
        ];
        let obj_ids: [u32; 12] = [
            0,
            1,
            4095,
            4096,
            0x7FFF_FFFF,
            0x7FFF_E000,
            0x8000_0000,
            0x8000_1001,
            0xFFFF_FFFF,
            0xFFFF_EFFF,
            0x0000_F001,
            0x8000_F002,
        ];

        let mut state: u64 = 0x517C_C1B7_2722_0A95;
        let ops = if cfg!(miri) { 250usize } else { 600usize };
        for step in 0..ops {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let arr = arrays[(state as usize) % arrays.len()];
            let id = obj_ids[((state >> 16) as usize) % obj_ids.len()];
            match ((state >> 32) as usize) % 6 {
                0 | 1 => {
                    let ptr = 0x10000 + step * 16;
                    let got = reg.get_or_create(arr).insert(id, ptr);
                    let exp = oracle.entry(arr).or_default().insert(id, ptr);
                    assert_eq!(got, exp, "reg insert step={step}");
                }
                2 => {
                    let got = reg.get_mut(arr).and_then(|t| t.delete(id));
                    let exp = oracle.get_mut(&arr).and_then(|m| m.remove(&id));
                    assert_eq!(got, exp, "reg delete step={step}");
                }
                3 => {
                    let got = reg.get(arr).and_then(|t| t.get(id));
                    let exp = oracle.get(&arr).and_then(|m| m.get(&id).copied());
                    assert_eq!(got, exp, "reg get step={step}");
                }
                4 => {
                    let got = reg.remove(arr);
                    let exp = oracle.remove(&arr).is_some();
                    assert_eq!(got, exp, "reg remove step={step}");
                }
                _ => {
                    if let Some(t) = reg.get_mut(arr) {
                        t.clear();
                    }
                    if let Some(m) = oracle.get_mut(&arr) {
                        m.clear();
                    }
                }
            }
            assert_eq!(reg.len(), oracle.len(), "reg len step={step}");
            assert_eq!(reg.is_empty(), oracle.is_empty());
            for &a in &arrays {
                assert_eq!(
                    reg.get(a).map(|t| t.live_count()),
                    oracle.get(&a).map(|m| m.len()),
                    "live_count mismatch arr={a:#x} step={step}"
                );
            }
        }
        reg.clear();
        oracle.clear();
        assert!(reg.is_empty());
    }

    fn allocated_leaf_pages(tbl: &ObjPageTable) -> usize {
        [&tbl.srv_normal, &tbl.srv_char, &tbl.cli_normal, &tbl.cli_char]
            .iter()
            .map(|d| d.pages.iter().filter(|p| !p.slots.is_empty()).count())
            .sum()
    }

    /// Every allocated leaf page holds a live slot, and the counters match the slot arrays.
    fn assert_pages_track_live_slots(tbl: &ObjPageTable) {
        for dir in [&tbl.srv_normal, &tbl.srv_char, &tbl.cli_normal, &tbl.cli_char] {
            for page in &dir.pages {
                let nonzero = page.slots.iter().filter(|&&s| s != 0).count();
                assert_eq!(page.live, nonzero);
                if !page.slots.is_empty() {
                    assert_eq!(page.slots.len(), PAGE_SIZE);
                    assert!(page.live > 0, "allocated leaf page without a live slot");
                }
            }
        }
        assert_eq!(tbl.alloc_pages(), allocated_leaf_pages(tbl));
        assert!(tbl.alloc_pages() <= tbl.live_count());
    }

    #[test]
    fn deleting_last_live_slot_frees_its_leaf_page() {
        let mut tbl = ObjPageTable::new();
        assert_eq!(tbl.insert(0x1000, 0xA0), None);
        assert_eq!(tbl.insert(0x1FFF, 0xA1), None);
        assert_eq!(tbl.insert(0x8000_5000, 0xA2), None);
        assert_eq!(tbl.alloc_pages(), 2);
        assert_pages_track_live_slots(&tbl);

        // Overwriting neither allocates nor frees.
        assert_eq!(tbl.insert(0x1000, 0xB0), Some(0xA0));
        assert_eq!(tbl.alloc_pages(), 2);

        // The page survives while a neighbour on it is live.
        assert_eq!(tbl.delete(0x1000), Some(0xB0));
        assert_eq!(tbl.alloc_pages(), 2);
        assert_eq!(tbl.get(0x1FFF), Some(0xA1));
        assert_eq!(tbl.srv_normal.pages[1].slots.len(), PAGE_SIZE);

        // Clearing its last live slot releases the slot array.
        assert_eq!(tbl.delete(0x1FFF), Some(0xA1));
        assert_eq!(tbl.alloc_pages(), 1);
        assert!(tbl.srv_normal.pages[1].slots.is_empty());
        assert_eq!(tbl.srv_normal.pages[1].slots.capacity(), 0);
        assert_eq!(tbl.get(0x1FFF), None);
        assert_eq!(tbl.get(0x1000), None);
        assert_eq!(tbl.delete(0x1FFF), None);
        assert_eq!(tbl.alloc_pages(), 1);
        assert_pages_track_live_slots(&tbl);

        // A freed page is reusable, and `insert(id, 0)` frees like `delete`.
        assert_eq!(tbl.insert(0x1234, 0xC0), None);
        assert_eq!(tbl.alloc_pages(), 2);
        assert_eq!(tbl.get(0x1234), Some(0xC0));
        assert_eq!(tbl.insert(0x1234, 0), Some(0xC0));
        assert_eq!(tbl.insert(0x8000_5000, 0), Some(0xA2));
        assert_eq!(tbl.alloc_pages(), 0);
        assert_eq!(tbl.live_count(), 0);
        assert_eq!(allocated_leaf_pages(&tbl), 0);
    }

    #[test]
    fn create_destroy_churn_across_id_space_keeps_memory_bounded_by_live_objects() {
        let mut tbl = ObjPageTable::new();
        assert_eq!(tbl.insert(1, 0xBEEF), None);

        // One object stays alive while IDs on thousands of other pages come and go.
        let pages = if cfg!(miri) { 48usize } else { 3000usize };
        for &is_client in &[false, true] {
            for &is_char_zone in &[false, true] {
                for page in 1..=pages {
                    let id = reconstruct_object_id(ObjKey {
                        is_client,
                        is_char_zone,
                        page,
                        off: page & 0x0FFF,
                    });
                    assert_eq!(tbl.insert(id, 0x10_0000 + page), None);
                    assert_eq!(tbl.alloc_pages(), 2);
                    assert_eq!(tbl.delete(id), Some(0x10_0000 + page));
                    assert_eq!(tbl.alloc_pages(), 1);
                }
            }
        }
        assert_eq!(allocated_leaf_pages(&tbl), 1);
        assert_eq!(tbl.live_count(), 1);
        assert_eq!(tbl.get(1), Some(0xBEEF));
        assert_pages_track_live_slots(&tbl);

        tbl.clear();
        assert_eq!(tbl.alloc_pages(), 0);
        assert_eq!(allocated_leaf_pages(&tbl), 0);
    }

    #[test]
    fn randomized_page_reclamation_matches_btreemap_and_live_slot_invariant() {
        let mut tbl = ObjPageTable::new();
        let mut oracle: BTreeMap<u32, usize> = BTreeMap::new();

        // Few offsets on few pages, so pages empty out and refill often.
        let mut ids = Vec::new();
        for &is_client in &[false, true] {
            for &is_char_zone in &[false, true] {
                for &page in &[0usize, 3, 9] {
                    for &off in &[0usize, 77, 4095] {
                        ids.push(reconstruct_object_id(ObjKey {
                            is_client,
                            is_char_zone,
                            page,
                            off,
                        }));
                    }
                }
            }
        }

        let mut state: u64 = 0xD1B5_4A32_D192_ED03;
        let ops = if cfg!(miri) { 300usize } else { 4000usize };
        for step in 0..ops {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let id = ids[(state as usize) % ids.len()];
            if (state >> 40) % 5 < 2 {
                let ptr = 0x40_0000 + step * 8;
                assert_eq!(tbl.insert(id, ptr), oracle.insert(id, ptr), "insert step={step}");
            } else {
                assert_eq!(tbl.delete(id), oracle.remove(&id), "delete step={step}");
            }
            assert_eq!(tbl.live_count(), oracle.len(), "live_count step={step}");
            if step % 16 == 0 {
                assert_pages_track_live_slots(&tbl);
                for &probe in &ids {
                    assert_eq!(tbl.get(probe), oracle.get(&probe).copied(), "get step={step}");
                }
            }
        }
        assert_pages_track_live_slots(&tbl);
        for id in oracle.keys().copied().collect::<Vec<_>>() {
            assert!(tbl.delete(id).is_some());
        }
        assert_eq!(tbl.alloc_pages(), 0);
        assert_eq!(allocated_leaf_pages(&tbl), 0);
    }
}
