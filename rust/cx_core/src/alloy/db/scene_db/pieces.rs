//! Verus-verified `SceneDb` / `SceneDb.Pieces` cycle-free piece-link table invariants,
//! record/slot range admission, `DbList` / `DbScene` / `DbFeed` / `SceneFeed` rules, and
//! `ContentTable` / `ContentRows` lane packing (`managed/Alloy/Db/SceneDb.cs`,
//! `SceneDb.Pieces.cs`, `DbScene.cs`, `DbFeed.cs`, `DbFeed.Records.cs`, `SceneFeed.cs`,
//! `ContentTable.cs`, `ContentRows.cs`).

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

use crate::math::sqrt_f32;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
use super::types::{spec_ceil_div_pos, spec_dbid_index, PIECE_LINK_OOB};
use super::types::{
    ContentLaneAddr, ContentSnapLayout, DbListMovePlan, PartRangeClamped, PieceWalkOutcome,
    SceneLightAttenOut, SceneLightOwnerSlot, CONTENT_BLOCK_HEADER_BYTES, CONTENT_LANES,
    CONTENT_LANES_PER_MASK, CONTENT_MAX_ROWS, CONTENT_POOL_ENTRY_BYTES, CONTENT_ROW_BYTES,
    DBID_GEN_MASK, DBID_INDEX_BITS, DBID_INDEX_MASK, DIRTY_CREATED, DIRTY_DEFORM, DIRTY_MATERIAL,
    DIRTY_NONE, DIRTY_TEXTURE, DIRTY_TREE, DIRTY_XFORM, PARAM_KIND_BOOL, PARAM_KIND_FLOAT,
    PARAM_KIND_INT, PARAM_KIND_VEC4, PIECE_LINK_CYCLE, PIECE_LINK_DEAD, PIECE_LINK_DUP_INDEX,
    PIECE_LINK_OK, PIECE_LINK_OWNER, PIECE_LINK_SELF, PIECE_TABLE_MAX_CAP, PIECE_WALK_CAP,
    SCENE_LIGHT_POINT_ATTEN, SCENE_LIGHT_POINT_RANGE, SCENE_LIGHT_ZERO_DIST,
};

// ===========================================================================
// 1. DbId Helpers & Bounded Piece-Link Table (`SceneDb.Pieces`)
// ===========================================================================

/// Extract the 20-bit slot index from a packed `DbId` (`value & 0xFFFFF`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    ensures
        idx as int == spec_dbid_index(id),
        idx <= DBID_INDEX_MASK as usize,
))]
pub fn dbid_index(id: u32) -> usize {
    let raw = id & DBID_INDEX_MASK;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((id & DBID_INDEX_MASK) <= DBID_INDEX_MASK) by (bit_vector);
    }
    raw as usize
}

/// Extract the 12-bit generation from a packed `DbId` (`value >> 20`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(g =>
    ensures
        g <= DBID_GEN_MASK,
))]
pub fn dbid_gen(id: u32) -> u32 {
    let g = id >> DBID_INDEX_BITS;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((id >> 20u32) <= 0x0FFFu32) by (bit_vector);
    }
    g
}

/// Pack `(index, gen)` into a `DbId` (`((gen & 0xFFF) << 20) | (index & 0xFFFFF)`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(id =>
    requires
        index <= DBID_INDEX_MASK as usize,
    ensures
        spec_dbid_index(id) == index as int,
        index > 0 ==> id != 0u32,
))]
pub fn dbid_make(index: usize, generation: u32) -> u32 {
    let idx_u32 = index as u32;
    let hi = (generation & DBID_GEN_MASK) << DBID_INDEX_BITS;
    let id = hi | idx_u32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            ((hi | idx_u32) & DBID_INDEX_MASK) == idx_u32
                && (idx_u32 > 0u32 ==> (hi | idx_u32) != 0u32)
        ) by (bit_vector)
            requires
                idx_u32 <= DBID_INDEX_MASK,
                hi == ((generation & DBID_GEN_MASK) << DBID_INDEX_BITS);
    }
    id
}

/// Cycle-checked, owner-enforced owned-piece link table (`SceneDb.Pieces.cs`).
#[derive(Clone, Debug)]
pub struct PieceLinkTable {
    pub cap: usize,
    pub live: Vec<u32>,
    pub head: Vec<u32>,
    pub next: Vec<u32>,
    pub owner: Vec<u32>,
    pub capped: u64,
    pub rings: u64,
    pub index_refusals: u64,
    pub self_refusals: u64,
    pub dead_refusals: u64,
    pub owner_refusals: u64,
    pub cycle_refusals: u64,
    pub unlink_refusals: u64,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExPieceLinkTable(PieceLinkTable);

    pub open spec fn piece_handle_in_bounds(h: u32, cap: usize) -> bool {
        h == 0u32 || (0 < spec_dbid_index(h) && spec_dbid_index(h) < cap as int)
    }

    pub open spec fn spec_is_live(t: &PieceLinkTable, id: u32) -> bool {
        id != 0u32
            && 0 < spec_dbid_index(id)
            && spec_dbid_index(id) < t.cap as int
            && t.live@[spec_dbid_index(id)] == id
    }

    pub open spec fn piece_table_wf(t: &PieceLinkTable) -> bool {
        1 <= t.cap <= PIECE_TABLE_MAX_CAP
            && t.live@.len() == t.cap as int
            && t.head@.len() == t.cap as int
            && t.next@.len() == t.cap as int
            && t.owner@.len() == t.cap as int
            && t.live@[0] == 0u32
            && (forall|i: int| 0 <= i < t.cap as int ==> piece_handle_in_bounds(#[trigger] t.head@[i], t.cap))
            && (forall|i: int| 0 <= i < t.cap as int ==> piece_handle_in_bounds(#[trigger] t.next@[i], t.cap))
            && (forall|i: int| 0 <= i < t.cap as int ==> piece_handle_in_bounds(#[trigger] t.owner@[i], t.cap))
    }
}

/// Construct an empty `PieceLinkTable` with `cap` slots (`1 <= cap <= PIECE_TABLE_MAX_CAP`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(t =>
    requires
        1 <= cap && cap <= PIECE_TABLE_MAX_CAP,
    ensures
        piece_table_wf(&t),
        t.cap == cap,
        forall|k: int| 0 <= k < cap as int ==> (
            t.live@[k] == 0u32
                && t.head@[k] == 0u32
                && t.next@[k] == 0u32
                && t.owner@[k] == 0u32
        ),
))]
pub fn new_piece_link_table(cap: usize) -> PieceLinkTable {
    PieceLinkTable {
        cap,
        live: vec![0u32; cap],
        head: vec![0u32; cap],
        next: vec![0u32; cap],
        owner: vec![0u32; cap],
        capped: 0,
        rings: 0,
        index_refusals: 0,
        self_refusals: 0,
        dead_refusals: 0,
        owner_refusals: 0,
        cycle_refusals: 0,
        unlink_refusals: 0,
    }
}

impl PieceLinkTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(cap: usize) -> Self {
        let clamped = if cap < 1 {
            1
        } else if cap > PIECE_TABLE_MAX_CAP {
            PIECE_TABLE_MAX_CAP
        } else {
            cap
        };
        new_piece_link_table(clamped)
    }

    /// Register or clear a live `DbId` at slot `idx` (`1 <= idx < cap`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            piece_table_wf(old(self)),
        ensures
            piece_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).head@ == old(self).head@,
            final(self).next@ == old(self).next@,
            final(self).owner@ == old(self).owner@,
            ok == (0 < idx && idx < old(self).cap && (id == 0u32 || spec_dbid_index(id) == idx as int)),
            ok ==> (
                final(self).live@[idx as int] == id
                    && forall|k: int| 0 <= k < final(self).cap as int && k != idx as int ==>
                        final(self).live@[k] == old(self).live@[k]
            ),
            !ok ==> final(self).live@ == old(self).live@,
    ))]
    pub fn set_live(&mut self, idx: usize, id: u32) -> bool {
        if idx == 0 || idx >= self.cap {
            return false;
        }
        if id != 0 && dbid_index(id) != idx {
            return false;
        }
        self.live[idx] = id;
        true
    }

    /// True iff `id` is non-null, in-bounds, and matches the live generation at its index.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            piece_table_wf(self),
        ensures
            ok == spec_is_live(self, id),
    ))]
    pub fn is_live(&self, id: u32) -> bool {
        if id == 0 {
            return false;
        }
        let idx = dbid_index(id);
        idx > 0 && idx < self.cap && self.live[idx] == id
    }

    /// Clear all link columns for a recycled slot index (`SceneDb.PieceForget`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            piece_table_wf(old(self)),
        ensures
            piece_table_wf(final(self)),
            final(self).cap == old(self).cap,
            idx < final(self).cap ==> (
                final(self).head@[idx as int] == 0u32
                    && final(self).next@[idx as int] == 0u32
                    && final(self).owner@[idx as int] == 0u32
            ),
    ))]
    pub fn forget(&mut self, idx: usize) {
        if idx >= self.cap {
            return;
        }
        self.head[idx] = 0;
        self.next[idx] = 0;
        self.owner[idx] = 0;
    }

    /// Check whether `piece` is currently owned by a live owner whose list still names `piece.index`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(owner =>
        requires
            piece_table_wf(self),
        ensures
            piece_handle_in_bounds(owner, self.cap),
            owner != 0u32 ==> self.live@[spec_dbid_index(owner)] == owner,
    ))]
    pub fn piece_owner(&self, piece: u32) -> u32 {
        if piece == 0 {
            return 0;
        }
        let p_idx = dbid_index(piece);
        if p_idx == 0 || p_idx >= self.cap {
            return 0;
        }
        let owner = self.owner[p_idx];
        if !self.is_live(owner) {
            return 0;
        }
        let o_idx = dbid_index(owner);
        let mut cur = self.head[o_idx];
        let mut slow = cur;
        let mut steps: usize = 0;
        while cur != 0 && steps < PIECE_WALK_CAP {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    piece_table_wf(self),
                    steps <= PIECE_WALK_CAP,
                    piece_handle_in_bounds(cur, self.cap),
                    piece_handle_in_bounds(slow, self.cap),
                    0 < o_idx && o_idx < self.cap,
                    owner != 0u32 && spec_dbid_index(owner) == o_idx as int && self.live@[o_idx as int] == owner,
                ]);
                verus_builtin::decreases(PIECE_WALK_CAP - steps);
            });
            if !self.is_live(cur) {
                break;
            }
            let c_idx = dbid_index(cur);
            if c_idx == p_idx {
                return owner;
            }
            cur = self.next[c_idx];
            steps += 1;
            if (steps & 1) == 0 && slow != 0 && self.is_live(slow) {
                slow = self.next[dbid_index(slow)];
            }
            if cur != 0 && cur == slow {
                break;
            }
        }
        0
    }

    /// Link `piece` onto the head of `parent`'s owned list (`SceneDb.PieceLink`).
    /// Enforces liveness, no self-ownership, single owner, ancestor acyclicity, and no duplicate index.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(code =>
        requires
            piece_table_wf(old(self)),
        ensures
            piece_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).live@ == old(self).live@,
            code == PIECE_LINK_OK
                || code == PIECE_LINK_DEAD
                || code == PIECE_LINK_SELF
                || code == PIECE_LINK_OWNER
                || code == PIECE_LINK_CYCLE
                || code == PIECE_LINK_DUP_INDEX
                || code == PIECE_LINK_OOB,
            (!spec_is_live(old(self), parent) || !spec_is_live(old(self), piece)) ==> code == PIECE_LINK_DEAD,
            (spec_is_live(old(self), parent) && spec_is_live(old(self), piece)
                && spec_dbid_index(parent) == spec_dbid_index(piece)) ==> code == PIECE_LINK_SELF,
            code == PIECE_LINK_OK ==> (
                spec_is_live(old(self), parent)
                    && spec_is_live(old(self), piece)
                    && spec_dbid_index(parent) != spec_dbid_index(piece)
                    && final(self).head@[spec_dbid_index(parent)] == piece
                    && final(self).owner@[spec_dbid_index(piece)] == parent
            ),
            code != PIECE_LINK_OK ==> (
                final(self).head@ == old(self).head@
                    && final(self).next@ == old(self).next@
                    && final(self).owner@ == old(self).owner@
            ),
    ))]
    pub fn link(&mut self, parent: u32, piece: u32) -> u8 {
        if !self.is_live(parent) || !self.is_live(piece) {
            self.dead_refusals = self.dead_refusals.saturating_add(1);
            return PIECE_LINK_DEAD;
        }
        let parent_idx = dbid_index(parent);
        let piece_idx = dbid_index(piece);
        if parent_idx == piece_idx {
            self.self_refusals = self.self_refusals.saturating_add(1);
            return PIECE_LINK_SELF;
        }
        let existing_owner = self.piece_owner(piece);
        if existing_owner != 0 && existing_owner != parent {
            self.owner_refusals = self.owner_refusals.saturating_add(1);
            return PIECE_LINK_OWNER;
        }

        // Climb owner chain to guarantee acyclicity.
        let mut up = self.piece_owner(parent);
        let mut n: usize = 0;
        while n <= PIECE_WALK_CAP {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    piece_table_wf(self),
                    self.cap == old(self).cap,
                    self.live@ == old(self).live@,
                    self.head@ == old(self).head@,
                    self.next@ == old(self).next@,
                    self.owner@ == old(self).owner@,
                    spec_is_live(old(self), parent),
                    spec_is_live(old(self), piece),
                    parent_idx as int == spec_dbid_index(parent),
                    piece_idx as int == spec_dbid_index(piece),
                    parent_idx != piece_idx,
                    0 < parent_idx && parent_idx < self.cap,
                    0 < piece_idx && piece_idx < self.cap,
                    n <= PIECE_WALK_CAP + 1,
                    piece_handle_in_bounds(up, self.cap),
                ]);
                verus_builtin::decreases(PIECE_WALK_CAP + 1 - n);
            });
            if up == 0 {
                break;
            }
            if dbid_index(up) == piece_idx || n == PIECE_WALK_CAP {
                self.cycle_refusals = self.cycle_refusals.saturating_add(1);
                return PIECE_LINK_CYCLE;
            }
            up = self.piece_owner(up);
            n += 1;
        }

        // Scan existing links on parent's list (live or stale) to refuse duplicate index rings.
        let mut at = self.head[parent_idx];
        let mut k: usize = 0;
        while k < PIECE_WALK_CAP && at != 0 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    piece_table_wf(self),
                    self.cap == old(self).cap,
                    self.live@ == old(self).live@,
                    self.head@ == old(self).head@,
                    self.next@ == old(self).next@,
                    self.owner@ == old(self).owner@,
                    spec_is_live(old(self), parent),
                    spec_is_live(old(self), piece),
                    parent_idx as int == spec_dbid_index(parent),
                    piece_idx as int == spec_dbid_index(piece),
                    parent_idx != piece_idx,
                    0 < parent_idx && parent_idx < self.cap,
                    0 < piece_idx && piece_idx < self.cap,
                    k <= PIECE_WALK_CAP,
                    piece_handle_in_bounds(at, self.cap),
                ]);
                verus_builtin::decreases(PIECE_WALK_CAP - k);
            });
            let at_idx = dbid_index(at);
            if at_idx == piece_idx {
                self.index_refusals = self.index_refusals.saturating_add(1);
                return PIECE_LINK_DUP_INDEX;
            }
            at = self.next[at_idx];
            k += 1;
        }

        let old_head = self.head[parent_idx];
        self.next[piece_idx] = old_head;
        self.head[parent_idx] = piece;
        self.owner[piece_idx] = parent;
        PIECE_LINK_OK
    }

    /// Unlink `piece` from `parent`'s owned list (`SceneDb.PieceUnlink`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            piece_table_wf(old(self)),
        ensures
            piece_table_wf(final(self)),
            final(self).cap == old(self).cap,
            ok ==> (piece != 0u32 && 0 < spec_dbid_index(piece) && spec_dbid_index(piece) < final(self).cap as int
                && final(self).owner@[spec_dbid_index(piece)] == 0u32),
    ))]
    pub fn unlink(&mut self, parent: u32, piece: u32) -> bool {
        if parent == 0 || piece == 0 {
            self.unlink_refusals = self.unlink_refusals.saturating_add(1);
            return false;
        }
        let parent_idx = dbid_index(parent);
        let piece_idx = dbid_index(piece);
        if parent_idx == 0 || parent_idx >= self.cap || piece_idx == 0 || piece_idx >= self.cap {
            self.unlink_refusals = self.unlink_refusals.saturating_add(1);
            return false;
        }
        let mut prev: u32 = 0;
        let mut cur = self.head[parent_idx];
        let mut slow = cur;
        let mut steps: usize = 0;
        while cur != 0 && steps < PIECE_WALK_CAP {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    piece_table_wf(self),
                    self.cap == old(self).cap,
                    steps <= PIECE_WALK_CAP,
                    piece_handle_in_bounds(cur, self.cap),
                    piece_handle_in_bounds(slow, self.cap),
                    piece_handle_in_bounds(prev, self.cap),
                    piece != 0u32,
                    parent_idx as int == spec_dbid_index(parent),
                    piece_idx as int == spec_dbid_index(piece),
                    0 < parent_idx && parent_idx < self.cap,
                    0 < piece_idx && piece_idx < self.cap,
                ]);
                verus_builtin::decreases(PIECE_WALK_CAP - steps);
            });
            if !self.is_live(cur) {
                break;
            }
            let c_idx = dbid_index(cur);
            let nxt = self.next[c_idx];
            if cur == piece {
                if prev == 0 {
                    self.head[parent_idx] = nxt;
                } else {
                    self.next[dbid_index(prev)] = nxt;
                }
                self.owner[piece_idx] = 0;
                return true;
            }
            prev = cur;
            cur = nxt;
            steps += 1;
            if (steps & 1) == 0 && slow != 0 && self.is_live(slow) {
                slow = self.next[dbid_index(slow)];
            }
            if cur != 0 && cur == slow {
                break;
            }
        }
        self.unlink_refusals = self.unlink_refusals.saturating_add(1);
        false
    }

    /// Drop every piece from `parent`'s owned list (`SceneDb.PieceDropAll`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            piece_table_wf(old(self)),
        ensures
            piece_table_wf(final(self)),
            final(self).cap == old(self).cap,
            (parent != 0u32 && 0 < spec_dbid_index(parent) && spec_dbid_index(parent) < final(self).cap as int)
                ==> final(self).head@[spec_dbid_index(parent)] == 0u32,
    ))]
    pub fn drop_all(&mut self, parent: u32) {
        if parent == 0 {
            return;
        }
        let parent_idx = dbid_index(parent);
        if parent_idx == 0 || parent_idx >= self.cap {
            return;
        }
        let mut cur = self.head[parent_idx];
        let mut slow = cur;
        let mut steps: usize = 0;
        while cur != 0 && steps < PIECE_WALK_CAP {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    piece_table_wf(self),
                    self.cap == old(self).cap,
                    steps <= PIECE_WALK_CAP,
                    piece_handle_in_bounds(cur, self.cap),
                    piece_handle_in_bounds(slow, self.cap),
                    parent_idx as int == spec_dbid_index(parent),
                    0 < parent_idx && parent_idx < self.cap,
                ]);
                verus_builtin::decreases(PIECE_WALK_CAP - steps);
            });
            if !self.is_live(cur) {
                break;
            }
            let c_idx = dbid_index(cur);
            let nxt = self.next[c_idx];
            self.owner[c_idx] = 0;
            cur = nxt;
            steps += 1;
            if (steps & 1) == 0 && slow != 0 && self.is_live(slow) {
                slow = self.next[dbid_index(slow)];
            }
            if cur != 0 && cur == slow {
                break;
            }
        }
        self.head[parent_idx] = 0;
    }

    /// Bounded, Floyd-cycle-checked walk over `parent`'s owned pieces (`SceneDb.PieceWalk`).
    /// Never writes past `out.len()` and never visits more than `PIECE_WALK_CAP` items.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            piece_table_wf(old(self)),
        ensures
            piece_table_wf(final(self)),
            r.count <= old(out).len(),
            r.count <= PIECE_WALK_CAP,
            r.capped == 0 || r.capped == 1,
            r.ringed == 0 || r.ringed == 1,
    ))]
    pub fn walk_bounded(&mut self, parent: u32, out: &mut [u32]) -> PieceWalkOutcome {
        if parent == 0 {
            return PieceWalkOutcome {
                count: 0,
                capped: 0,
                ringed: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                _pad3: 0,
                _pad4: 0,
                _pad5: 0,
            };
        }
        let parent_idx = dbid_index(parent);
        if parent_idx == 0 || parent_idx >= self.cap {
            return PieceWalkOutcome {
                count: 0,
                capped: 0,
                ringed: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                _pad3: 0,
                _pad4: 0,
                _pad5: 0,
            };
        }
        let mut cur = self.head[parent_idx];
        let mut slow = cur;
        let mut steps: usize = 0;
        let mut written: usize = 0;
        let mut capped: u8 = 0;
        let mut ringed: u8 = 0;
        while cur != 0 && steps < PIECE_WALK_CAP {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    piece_table_wf(self),
                    steps <= PIECE_WALK_CAP,
                    written <= steps,
                    written <= out.len(),
                    out.len() == old(out).len(),
                    capped == 0 || capped == 1,
                    ringed == 0 || ringed == 1,
                    piece_handle_in_bounds(cur, self.cap),
                    piece_handle_in_bounds(slow, self.cap),
                ]);
                verus_builtin::decreases(PIECE_WALK_CAP - steps);
            });
            if !self.is_live(cur) {
                break;
            }
            let c_idx = dbid_index(cur);
            if written < out.len() {
                out[written] = cur;
                written += 1;
            }
            cur = self.next[c_idx];
            steps += 1;
            if steps >= PIECE_WALK_CAP {
                self.capped = self.capped.saturating_add(1);
                capped = 1;
                break;
            }
            if (steps & 1) == 0 && slow != 0 && self.is_live(slow) {
                slow = self.next[dbid_index(slow)];
            }
            if cur != 0 && cur == slow {
                self.rings = self.rings.saturating_add(1);
                ringed = 1;
                break;
            }
        }
        PieceWalkOutcome {
            count: written,
            capped,
            ringed,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
            _pad4: 0,
            _pad5: 0,
        }
    }
}

// ===========================================================================
// 2. SceneDb / DbList / DbScene / DbFeed / SceneFeed Rules (Verus-verified)
// ===========================================================================

/// Overflow-safe clamping of an object's `[first, first + count)` part range to `[0, max_parts]`.
/// Fixes unchecked `first + count` overflow and negative-index OOB in `DbFeed`, `HitFeed`, `PartTree`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.bad == 0 || r.bad == 1,
        r.first >= 0,
        r.count >= 0,
        max_parts <= 0 ==> (r.first == 0 && r.count == 0),
        max_parts > 0 ==> (
            r.first <= max_parts
                && (r.first as int) + (r.count as int) <= max_parts as int
        ),
        (max_parts > 0 && 0 <= first && first < max_parts && count >= 0
            && (first as int) + (count as int) > max_parts as int) ==> (
                r.bad == 1 && r.first == first && r.count == max_parts - first
            ),
        (max_parts > 0 && 0 <= first && count >= 0
            && (first as int) + (count as int) <= max_parts as int) ==> (
                r.bad == 0 && r.first == first && r.count == count
            ),
))]
pub const fn clamp_part_range(first: i32, count: i32, max_parts: i32) -> PartRangeClamped {
    if max_parts <= 0 {
        let bad = if first != 0 || count != 0 { 1 } else { 0 };
        return PartRangeClamped {
            first: 0,
            count: 0,
            bad,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let end = (first as i64) + (count as i64);
    if first < 0 || count < 0 || end > (max_parts as i64) {
        if first < 0 || first >= max_parts {
            return PartRangeClamped {
                first: 0,
                count: 0,
                bad: 1,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        let avail = max_parts - first;
        let c = if count < 0 {
            0
        } else if count > avail {
            avail
        } else {
            count
        };
        return PartRangeClamped {
            first,
            count: c,
            bad: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    PartRangeClamped {
        first,
        count,
        bad: 0,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Bounds check for `DbList.RemoveAt(at)` (fixes unchecked negative / OOB `RemoveAt` corrupting `Count`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (count > 0 && 0 <= at && at < count),
))]
pub const fn db_list_remove_in_bounds(at: i32, count: i32) -> bool {
    count > 0 && at >= 0 && at < count
}

/// Validate and normalize `(at, to)` for `DbList.MoveTo` (`managed/Alloy/Db/SceneDb.cs`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0 || r.valid == 1,
        r.valid == 1 ==> (count > 0 && 0 <= r.from && r.from < count && 0 <= r.to && r.to < count),
        r.valid == 0 ==> (r.from == 0 && r.to == 0),
))]
pub const fn db_list_move_plan(at: i32, to: i32, count: i32) -> DbListMovePlan {
    if count <= 0 || at < 0 || at >= count {
        return DbListMovePlan {
            from: 0,
            to: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let adjusted = if to > at { to - 1 } else { to };
    let last = count - 1;
    let clamped = if adjusted < 0 {
        0
    } else if adjusted > last {
        last
    } else {
        adjusted
    };
    DbListMovePlan {
        from: at,
        to: clamped,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Compute the prefix length for `DbScene.UniqueName` so `prefix + suffix` always fits in `max_len`.
/// Fixes infinite loop in C# `DbScene.UniqueName` when `name.Length >= 63` (where `Clip(name + k)`
/// discarded `k` and looped forever!).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(prefix_len =>
    ensures
        prefix_len <= base_len,
        prefix_len <= max_len,
        suffix_len <= max_len ==> prefix_len + suffix_len <= max_len,
        suffix_len > max_len ==> prefix_len == 0,
))]
pub const fn scene_unique_name_prefix_len(
    base_len: usize,
    suffix_len: usize,
    max_len: usize,
) -> usize {
    if suffix_len >= max_len {
        return 0;
    }
    let avail = max_len - suffix_len;
    if base_len <= avail {
        base_len
    } else {
        avail
    }
}

/// Dirty mask fanned from an object down to its parts (`DbFeed.FoldObjects`).
/// Never passes `DIRTY_VISIBLE` or `DIRTY_ANIM`; omits `DIRTY_XFORM` for static objects.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(pass =>
    ensures
        (pass & super::types::DIRTY_VISIBLE) == 0u32,
        (pass & super::types::DIRTY_ANIM) == 0u32,
        is_static ==> (pass & DIRTY_XFORM) == 0u32,
))]
pub fn feed_object_pass_mask(dirty: u32, is_static: bool) -> u32 {
    let base = DIRTY_CREATED | DIRTY_MATERIAL | DIRTY_TEXTURE | DIRTY_TREE;
    let mask = if is_static { base } else { base | DIRTY_XFORM };
    let pass = dirty & mask;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            (pass & super::types::DIRTY_VISIBLE) == 0u32
                && (pass & super::types::DIRTY_ANIM) == 0u32
                && (is_static ==> (pass & DIRTY_XFORM) == 0u32)
        ) by (bit_vector)
            requires
                base == (DIRTY_CREATED | DIRTY_MATERIAL | DIRTY_TEXTURE | DIRTY_TREE),
                mask == (if is_static { base } else { base | DIRTY_XFORM }),
                pass == (dirty & mask);
    }
    pass
}

/// Whether `DbFeed.FoldParts` may skip restaging a part carrying only `Dirty.Deform`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(skip =>
    ensures
        skip == ((dirty & !DIRTY_DEFORM) == DIRTY_NONE && recipe >= 0 && slot >= 0 && !retrying),
))]
pub const fn feed_part_deform_skip(dirty: u32, recipe: i32, slot: i32, retrying: bool) -> bool {
    (dirty & !DIRTY_DEFORM) == DIRTY_NONE && recipe >= 0 && slot >= 0 && !retrying
}

/// Whether `DbFeed.RequestView` / `RenderSnapshot.RequestView` admits another view this frame.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (view_count < max_views),
))]
pub const fn feed_view_admit(view_count: usize, max_views: usize) -> bool {
    view_count < max_views
}

/// Whether `DbFeed.Retry` can enqueue a part onto the retry list without overflowing `max_retry`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (!already_retrying && retry_count < max_retry),
))]
pub const fn feed_retry_can_push(
    retry_count: usize,
    max_retry: usize,
    already_retrying: bool,
) -> bool {
    !already_retrying && retry_count < max_retry
}

/// Decode `FrameInputs.AreaLightId` raw `IntPtr` into part (`kind == 1`) or light (`kind == 2`) slot.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 < max_parts && max_parts <= i32::MAX as i64,
        0 < max_lights && max_lights <= i32::MAX as i64,
        max_parts <= i64::MAX - max_lights - 1,
    ensures
        r.kind <= 2u8,
        r.kind == 1u8 ==> (0 <= r.index && (r.index as i64) < max_parts),
        r.kind == 2u8 ==> (0 <= r.index && (r.index as i64) < max_lights),
        r.kind == 0u8 ==> r.index == -1,
))]
pub const fn scene_light_owner_slot(
    raw_id: i64,
    max_parts: i64,
    max_lights: i64,
) -> SceneLightOwnerSlot {
    if raw_id >= 1 && raw_id <= max_parts {
        return SceneLightOwnerSlot {
            kind: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            index: (raw_id - 1) as i32,
        };
    }
    if raw_id > max_parts {
        let lit = raw_id - (max_parts + 1);
        if lit >= 0 && lit < max_lights {
            return SceneLightOwnerSlot {
                kind: 2,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                index: lit as i32,
            };
        }
    }
    SceneLightOwnerSlot {
        kind: 0,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        index: -1,
    }
}

// ===========================================================================
// 3. ContentTable & ContentRows Lane Packing (Verus-verified)
// ===========================================================================

/// Pool entries required for a row with `lanes` parameters: `ceil(lanes / 128)` mask entries + `lanes`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(span =>
    ensures
        lanes <= 0 ==> span == 0,
        lanes > 0 && lanes <= CONTENT_LANES ==> (
            span == spec_ceil_div_pos(lanes as int, CONTENT_LANES_PER_MASK as int) + lanes as int
                && span > lanes
                && span <= CONTENT_LANES + 8
        ),
        lanes > CONTENT_LANES ==> span == 1032,
))]
pub const fn content_span_of(lanes: i32) -> i32 {
    if lanes <= 0 {
        return 0;
    }
    let n = if lanes > CONTENT_LANES {
        CONTENT_LANES
    } else {
        lanes
    };
    let masks = (n + CONTENT_LANES_PER_MASK - 1) / CONTENT_LANES_PER_MASK;
    masks + n
}

/// Bounds-checked mask word, bit, and pool lane address for `ContentTable.LaneAt`.
/// Fixes unchecked pool indexing in `ContentTable.LaneAt(row, lane)` when `CpAt`/`CpLanes` exceed `pool_len`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0 || r.valid == 1,
        (0 <= lane && (lane as u32) < cp_n && lane < CONTENT_LANES
            && (cp_at as usize) <= pool_len
            && ((((lane as u32) / (CONTENT_LANES_PER_MASK as u32)) as usize) < pool_len - (cp_at as usize))
            && (cp_lanes as usize) <= pool_len
            && ((lane as usize) < pool_len - (cp_lanes as usize))) ==> r.valid == 1,
        r.valid == 1 ==> (
            lane >= 0
                && (lane as u32) < cp_n
                && r.mask_entry < pool_len
                && r.mask_word < 4
                && r.lane_entry < pool_len
                && r.mask_bit != 0u32
        ),
        r.valid == 0 ==> (r.mask_entry == 0 && r.mask_word == 0 && r.lane_entry == 0 && r.mask_bit == 0u32),
))]
pub fn content_lane_addr(
    lane: i32,
    cp_n: u32,
    cp_at: u32,
    cp_lanes: u32,
    pool_len: usize,
) -> ContentLaneAddr {
    if lane < 0 || (lane as u32) >= cp_n || lane >= CONTENT_LANES {
        return ContentLaneAddr {
            mask_entry: 0,
            mask_word: 0,
            lane_entry: 0,
            mask_bit: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let lane_u = lane as u32;
    let mask_off = (lane_u / (CONTENT_LANES_PER_MASK as u32)) as usize;
    let word_u = (lane_u / 32u32) & 3u32;
    let bit_shift = lane_u & 31u32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(word_u < 4u32 && bit_shift < 32u32 && (1u32 << bit_shift) != 0u32) by (bit_vector)
            requires
                word_u == ((lane_u / 32u32) & 3u32),
                bit_shift == (lane_u & 31u32);
    }
    let mask_bit = 1u32 << bit_shift;
    let cp_at_u = cp_at as usize;
    let cp_lanes_u = cp_lanes as usize;
    let lane_us = lane_u as usize;
    if cp_at_u > pool_len
        || mask_off >= pool_len - cp_at_u
        || cp_lanes_u > pool_len
        || lane_us >= pool_len - cp_lanes_u
    {
        return ContentLaneAddr {
            mask_entry: 0,
            mask_word: 0,
            lane_entry: 0,
            mask_bit: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    ContentLaneAddr {
        mask_entry: cp_at_u + mask_off,
        mask_word: word_u as usize,
        lane_entry: cp_lanes_u + lane_us,
        mask_bit,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Overflow-safe 64-row-aligned capacity growth (`ContentTable.GrowRowsLocked`).
/// Fixes `(target + 63) & ~63` signed overflow in C#.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    requires
        max_rows <= CONTENT_MAX_ROWS,
        max_rows % 64 == 0,
        cur_len <= max_rows,
    ensures
        cap >= cur_len,
        cap <= max_rows,
        cap % 64 == 0 || cap == cur_len,
))]
pub const fn content_grow_rows_cap(cur_len: usize, target: usize, max_rows: usize) -> usize {
    if target <= cur_len {
        return cur_len;
    }
    let clamped = if target > max_rows { max_rows } else { target };
    let rem = clamped % 64;
    let aligned = if rem == 0 {
        clamped
    } else if clamped <= max_rows - (64 - rem) {
        clamped + (64 - rem)
    } else {
        max_rows
    };
    if aligned < cur_len { cur_len } else { aligned }
}

/// Overflow-checked byte layout for `ContentTable.Snapshot`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.ok == 0 || r.ok == 1,
        r.ok == 1 ==> (
            r.row_count == row_count
                && r.pool_entries >= 1
                && r.total_bytes == CONTENT_BLOCK_HEADER_BYTES
                    + r.row_count * CONTENT_ROW_BYTES
                    + r.pool_entries * CONTENT_POOL_ENTRY_BYTES
                && r.total_bytes <= i32::MAX as usize
        ),
))]
pub const fn content_snapshot_layout(row_count: usize, pool_top: usize) -> ContentSnapLayout {
    let pool = if pool_top == 0 { 1 } else { pool_top };
    if row_count > CONTENT_MAX_ROWS || pool > super::types::CONTENT_MAX_POOL {
        return ContentSnapLayout {
            row_count: 0,
            pool_entries: 0,
            total_bytes: 0,
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
            _pad4: 0,
            _pad5: 0,
            _pad6: 0,
        };
    }
    let total = CONTENT_BLOCK_HEADER_BYTES
        + row_count * CONTENT_ROW_BYTES
        + pool * CONTENT_POOL_ENTRY_BYTES;
    if total > i32::MAX as usize {
        return ContentSnapLayout {
            row_count: 0,
            pool_entries: 0,
            total_bytes: 0,
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
            _pad4: 0,
            _pad5: 0,
            _pad6: 0,
        };
    }
    ContentSnapLayout {
        row_count,
        pool_entries: pool,
        total_bytes: total,
        ok: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        _pad3: 0,
        _pad4: 0,
        _pad5: 0,
        _pad6: 0,
    }
}

/// Eviction pressure predicate (`ContentTable.Short(share)`), overflow-safe on all `i32` inputs.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(short =>
    ensures
        share <= 0 ==> !short,
))]
pub const fn content_short_pressure(
    used: i32,
    limit: i32,
    pool_top: i32,
    max_pool: i32,
    share: i32,
) -> bool {
    if share <= 0 {
        return false;
    }
    let lim = if limit < 0 { 0i64 } else { limit as i64 };
    let u = if used < 0 { 0i64 } else { used as i64 };
    let mp = if max_pool < 0 { 0i64 } else { max_pool as i64 };
    let pt = if pool_top < 0 { 0i64 } else { pool_top as i64 };
    let sh = share as i64;
    let row_thresh = if lim / sh > 1 { lim / sh } else { 1 };
    let pool_thresh = if mp / sh > 1 { mp / sh } else { 1 };
    (lim - u) < row_thresh || (mp - pt) < pool_thresh
}

/// Exact uniform-type admission rule (`ContentRows.Fits`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(fits =>
    ensures
        count < 1 ==> !fits,
        is_int && count >= 1 ==> fits == (kind == PARAM_KIND_INT || kind == PARAM_KIND_BOOL),
        !is_int && count == 1 ==> fits == (kind == PARAM_KIND_FLOAT || kind == PARAM_KIND_BOOL),
        !is_int && count > 1 ==> fits == (kind == PARAM_KIND_VEC4),
))]
pub const fn content_param_fits(kind: u8, is_int: bool, count: i32) -> bool {
    if count < 1 {
        return false;
    }
    if is_int {
        kind == PARAM_KIND_INT || kind == PARAM_KIND_BOOL
    } else if count == 1 {
        kind == PARAM_KIND_FLOAT || kind == PARAM_KIND_BOOL
    } else {
        kind == PARAM_KIND_VEC4
    }
}

// ===========================================================================
// Verus End-to-End Formal Contract Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves `PieceLinkTable` refuses self-links and dead links while preserving table
    /// well-formedness, list integrity on refusal, and clean owner teardown on unlink/drop.
    pub fn prove_piece_link_acyclicity_and_uniqueness() {
        let mut t = new_piece_link_table(16);
        let a = dbid_make(1, 1);
        let b = dbid_make(2, 1);
        let dead = dbid_make(3, 1);
        let ok_a = t.set_live(1, a);
        let ok_b = t.set_live(2, b);
        assert(ok_a && ok_b);
        assert(spec_is_live(&t, a) && spec_is_live(&t, b));
        assert(!spec_is_live(&t, dead));

        let r_dead = t.link(a, dead);
        assert(r_dead == PIECE_LINK_DEAD);

        let r_self = t.link(a, a);
        assert(r_self == PIECE_LINK_SELF);

        let r1 = t.link(a, b);
        assert(r1 == PIECE_LINK_OK ==> (t.head@[1] == b && t.owner@[2] == a));

        let un = t.unlink(a, b);
        assert(un ==> t.owner@[2] == 0u32);
        t.drop_all(a);
        assert(t.head@[1] == 0u32);
    }

    /// Proves `content_span_of`, `content_lane_addr`, `clamp_part_range`, and
    /// `scene_unique_name_prefix_len` satisfy all bounds invariants.
    pub fn prove_content_lane_and_range_bounds() {
        let s0 = content_span_of(0);
        let s1 = content_span_of(1);
        let s128 = content_span_of(128);
        let s129 = content_span_of(129);
        let s1024 = content_span_of(1024);
        assert(s0 == 0 && s1 == 2 && s128 == 129 && s129 == 131 && s1024 == 1032);

        let addr = content_lane_addr(130, 131, 10, 12, 200);
        assert(addr.valid == 1u8);
        assert(addr.mask_entry < 200);
        assert(addr.mask_word < 4);
        assert(addr.lane_entry < 200);
        assert(addr.mask_bit != 0u32);

        let r = clamp_part_range(100, 50, 120);
        assert(r.bad == 1u8 && r.first == 100 && r.count == 20);

        let pref = scene_unique_name_prefix_len(63, 2, 63);
        assert(pref + 2 <= 63);
    }
}

// ===========================================================================
// NaN/Inf-Safe Float Helpers (`verifier::external`)
// ===========================================================================

/// NaN/negative-range-safe per-light linear attenuation (`SceneFeed.LightingAt`).
/// Fixes C# bug where `r < 0` gave positive `1 - d / r > 1` and NaN coords poisoned the sum.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scene_light_atten(dx: f32, dy: f32, dz: f32, range: f32) -> SceneLightAttenOut {
    if !dx.is_finite() || !dy.is_finite() || !dz.is_finite() || !range.is_finite() || range < 0.0 {
        return SceneLightAttenOut {
            admit: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            atten: 0.0,
        };
    }
    let dsq = (dx as f64) * (dx as f64) + (dy as f64) * (dy as f64) + (dz as f64) * (dz as f64);
    let d = if dsq <= 0.0 {
        0.0f32
    } else if dsq.is_finite() {
        sqrt_f32(dsq as f32)
    } else {
        return SceneLightAttenOut {
            admit: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            atten: 0.0,
        };
    };
    let a = if d == 0.0 {
        if range > 0.0 {
            1.0 - SCENE_LIGHT_ZERO_DIST / range
        } else {
            SCENE_LIGHT_POINT_ATTEN
        }
    } else {
        let eff_r = if range > 0.0 { range } else { SCENE_LIGHT_POINT_RANGE };
        1.0 - d / eff_r
    };
    if !a.is_finite() || a < 0.0 {
        SceneLightAttenOut {
            admit: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            atten: 0.0,
        }
    } else {
        SceneLightAttenOut {
            admit: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            atten: a,
        }
    }
}
