//! Verus-verified Vulkan alias-group ownership, liveness, fault detection, and
//! `Behind` allocation non-UAF retirement state machine
//! (`managed/Graphics/Vulkan/VkBackend.Alias.cs`).

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::graphics::vk::barriers::{
    LAYOUT_GENERAL, LAYOUT_SHADER_READ_ONLY_OPTIMAL, LAYOUT_TRANSFER_SRC_OPTIMAL,
};

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLAIM_FAULT_NONE: u8 = 0;
/// Non-overwriting read of a member after another member claimed (or moved) the group's memory.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLAIM_FAULT_READ_AFTER_LOST: u8 = 1;
/// Claiming the group while the previous owner still holds an unread write (`live == true`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLAIM_FAULT_DISCARD_UNREAD: u8 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachCheck {
    pub no_shared_type: u8,
    pub fits: u8,
    pub bits: u32,
    pub need_size: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClaimResult {
    pub claimed: u8,
    pub fault: u8,
    pub prev_owner: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AliasMember {
    pub id: u32,
    pub home_alloc: u64,
    pub live: bool,
    pub in_frame: bool,
}

#[derive(Debug)]
pub struct AliasGroupState {
    pub members: Vec<AliasMember>,
    pub alloc: u64,
    pub size: u64,
    pub align: u64,
    pub type_bits: u32,
    pub owner: u32,
    pub shrink: bool,
    pub move_back: bool,
    pub behind: Vec<u64>,
    pub next_member_id: u32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExAttachCheck(AttachCheck);

    #[verifier::external_type_specification]
    pub struct ExClaimResult(ClaimResult);

    #[verifier::external_type_specification]
    pub struct ExAliasMember(AliasMember);

    #[verifier::external_type_specification]
    pub struct ExAliasGroupState(AliasGroupState);

    pub open spec fn spec_overwrites(layout: u32, writes: bool) -> bool {
        if layout == LAYOUT_SHADER_READ_ONLY_OPTIMAL || layout == LAYOUT_TRANSFER_SRC_OPTIMAL {
            false
        } else if layout == LAYOUT_GENERAL {
            writes
        } else {
            true
        }
    }

    pub open spec fn members_distinct(members: Seq<AliasMember>) -> bool {
        forall|i: int, j: int|
            0 <= i < members.len() && 0 <= j < members.len() && i != j
                ==> members[i].id != members[j].id
    }

    pub open spec fn has_member(members: Seq<AliasMember>, id: u32) -> bool {
        exists|i: int| 0 <= i < members.len() && members[i].id == id
    }

    pub open spec fn alloc_held_by_member(members: Seq<AliasMember>, alloc: u64) -> bool {
        exists|i: int| 0 <= i < members.len() && members[i].home_alloc == alloc
    }

    pub open spec fn alias_group_wf(g: &AliasGroupState) -> bool {
        g.next_member_id >= 1
            && members_distinct(g.members@)
            && (forall|i: int| 0 <= i < g.members.len() as int ==>
                g.members[i].id != 0u32 && g.members[i].id < g.next_member_id)
            && (g.owner != 0u32 ==> has_member(g.members@, g.owner))
    }
}

/// Whether transitioning an alias member into `layout` (with `writes` for `GENERAL`)
/// overwrites its contents (starting a live write) versus reading prior contents.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_overwrites(layout, writes),
))]
pub fn layout_overwrites(layout: u32, writes: bool) -> bool {
    match layout {
        LAYOUT_SHADER_READ_ONLY_OPTIMAL | LAYOUT_TRANSFER_SRC_OPTIMAL => false,
        LAYOUT_GENERAL => writes,
        _ => true,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        alias_group_wf(&r),
        r.members.len() == 0,
        r.owner == 0,
        r.alloc == 0,
        r.behind.len() == 0,
))]
pub fn new_alias_group() -> AliasGroupState {
    AliasGroupState {
        members: Vec::new(),
        alloc: 0,
        size: 0,
        align: 0,
        type_bits: 0,
        owner: 0,
        shrink: false,
        move_back: false,
        behind: Vec::new(),
        next_member_id: 1,
    }
}

impl AliasGroupState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_alias_group()
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            alias_group_wf(self),
        ensures
            r.is_some() ==> (
                (r.unwrap() as usize) < self.members.len()
                    && self.members[r.unwrap() as int].id == id
            ),
            r.is_none() ==> !has_member(self.members@, id),
    ))]
    fn find_member(&self, id: u32) -> Option<usize> {
        let mut i: usize = 0;
        while i < self.members.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    alias_group_wf(self),
                    i <= self.members.len(),
                    forall|k: int| 0 <= k < i as int ==> self.members[k].id != id,
                ]);
                verus_builtin::decreases(self.members.len() - i);
            });
            if self.members[i].id == id {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            alias_group_wf(self),
        ensures
            r.no_shared_type != 0 ==> r.bits == 0u32 && r.fits == 0u8,
            r.fits != 0 ==> (
                r.no_shared_type == 0u8
                    && self.alloc != 0u64
                    && req_size <= self.size
                    && req_align <= self.align
                    && r.bits == self.type_bits
            ),
            r.need_size >= req_size && r.need_size >= self.size,
    ))]
    pub fn attach_check(&self, req_size: u64, req_align: u64, req_type_bits: u32) -> AttachCheck {
        let bits = if self.members.is_empty() {
            req_type_bits
        } else {
            self.type_bits & req_type_bits
        };
        let need_size = if req_size > self.size { req_size } else { self.size };
        if bits == 0 {
            return AttachCheck {
                no_shared_type: 1,
                fits: 0,
                bits: 0,
                need_size,
            };
        }
        let fits = self.alloc != 0
            && req_size <= self.size
            && req_align <= self.align
            && bits == self.type_bits;
        AttachCheck {
            no_shared_type: 0,
            fits: if fits { 1 } else { 0 },
            bits,
            need_size,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            alias_group_wf(old(self)),
            old(self).next_member_id < u32::MAX,
        ensures
            alias_group_wf(final(self)),
            r != 0u32,
            r == old(self).next_member_id,
            final(self).members.len() == old(self).members.len() + 1,
            has_member(final(self).members@, r),
    ))]
    pub fn add_member(&mut self) -> u32 {
        let id = self.next_member_id;
        self.next_member_id = id + 1;
        self.members.push(AliasMember {
            id,
            home_alloc: 0,
            live: false,
            in_frame: false,
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.members[(self.members.len() - 1) as int].id == id);
            if self.owner != 0u32 {
                let oi = choose|k: int| 0 <= k < old(self).members.len() as int && old(self).members[k].id == self.owner;
                assert(self.members[oi].id == self.owner);
            }
        }
        id
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            alias_group_wf(old(self)),
        ensures
            alias_group_wf(final(self)),
            final(self).members.len() == old(self).members.len(),
            final(self).owner == old(self).owner,
    ))]
    pub fn bind_member(&mut self, member_id: u32) {
        if let Some(i) = self.find_member(member_id) {
            let mut m = self.members[i];
            m.home_alloc = self.alloc;
            self.members[i] = m;
            #[cfg(verus_keep_ghost)]
            proof! {
                if self.owner != 0u32 {
                    let oi = choose|k: int| 0 <= k < old(self).members.len() as int && old(self).members[k].id == self.owner;
                    assert(self.members[oi].id == self.owner);
                }
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            alias_group_wf(old(self)),
        ensures
            alias_group_wf(final(self)),
            final(self).alloc == new_alloc,
            final(self).size == new_size,
            final(self).align == new_align,
            final(self).type_bits == new_type_bits,
            !final(self).shrink,
            old(self).alloc != 0u64 ==> (
                final(self).behind.len() == old(self).behind.len() + 1
                    && final(self).behind[old(self).behind.len() as int] == old(self).alloc
            ),
    ))]
    pub fn rehome_install(
        &mut self,
        new_alloc: u64,
        new_size: u64,
        new_align: u64,
        new_type_bits: u32,
    ) {
        if self.alloc != 0 {
            self.behind.push(self.alloc);
        }
        self.alloc = new_alloc;
        self.size = new_size;
        self.align = new_align;
        self.type_bits = new_type_bits;
        self.shrink = false;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            alias_group_wf(self),
        ensures
            fresh_id == 0u32 ==> !r,
            member_id == fresh_id ==> !r,
    ))]
    pub fn rehome_should_skip(&self, member_id: u32, fresh_id: u32) -> bool {
        if member_id == fresh_id || fresh_id == 0 {
            return false;
        }
        match self.find_member(member_id) {
            Some(i) => self.members[i].in_frame,
            None => false,
        }
    }

    /// Drain every `behind` allocation that NO remaining member is bound into.
    /// Proves zero UAF: every allocation pushed into `out_free` is unreferenced by all members.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            alias_group_wf(old(self)),
        ensures
            alias_group_wf(final(self)),
            final(self).members@ == old(self).members@,
            final(self).owner == old(self).owner,
            final(self).alloc == old(self).alloc,
            forall|k: int| old(out_free).len() <= k < final(out_free).len() ==>
                !alloc_held_by_member(final(self).members@, final(out_free)[k]),
            final(self).members.len() == 0 ==> final(self).behind.len() == 0,
    ))]
    pub fn release_behind(&mut self, out_free: &mut Vec<u64>) {
        let mut i: usize = self.behind.len();
        while i > 0 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    alias_group_wf(self),
                    self.members@ == old(self).members@,
                    self.owner == old(self).owner,
                    self.alloc == old(self).alloc,
                    i <= self.behind.len(),
                    old(out_free).len() <= out_free.len(),
                    forall|k: int| old(out_free).len() <= k < out_free.len() ==>
                        !alloc_held_by_member(self.members@, out_free[k]),
                    self.members.len() == 0 ==> self.behind.len() == i,
                ]);
                verus_builtin::decreases(i);
            });
            i -= 1;
            let a = self.behind[i];
            let mut held = false;
            let mut j: usize = 0;
            while j < self.members.len() {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        j <= self.members.len(),
                        self.members.len() == 0 ==> !held,
                        !held ==> (forall|m: int| 0 <= m < j as int ==> self.members[m].home_alloc != a),
                    ]);
                    verus_builtin::decreases(self.members.len() - j);
                });
                if self.members[j].home_alloc == a {
                    held = true;
                }
                j += 1;
            }
            if !held {
                self.behind.remove(i);
                out_free.push(a);
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            alias_group_wf(old(self)),
        ensures
            alias_group_wf(final(self)),
            forall|k: int| old(out_free).len() <= k < final(out_free).len() ==>
                !alloc_held_by_member(final(self).members@, final(out_free)[k]),
    ))]
    pub fn rehome_finish(&mut self, out_free: &mut Vec<u64>) {
        if self.owner != 0 {
            if let Some(i) = self.find_member(self.owner) {
                if self.members[i].home_alloc == self.alloc {
                    self.owner = 0;
                }
            }
        }
        self.release_behind(out_free);
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            alias_group_wf(old(self)),
            member_id != 0u32,
        ensures
            alias_group_wf(final(self)),
            !has_member(final(self).members@, member_id),
            final(self).owner != member_id,
    ))]
    pub fn remove_member(&mut self, member_id: u32) {
        if self.owner == member_id {
            self.owner = 0;
        }
        if let Some(idx) = self.find_member(member_id) {
            #[cfg(verus_keep_ghost)]
            proof! {
                if self.owner != 0u32 {
                    let oi = choose|k: int| 0 <= k < self.members.len() as int && self.members[k].id == self.owner;
                    assert(oi != idx as int);
                }
            }
            self.members.remove(idx);
            #[cfg(verus_keep_ghost)]
            proof! {
                if self.owner != 0u32 {
                    let oi = choose|k: int| 0 <= k < old(self).members.len() as int && old(self).members[k].id == self.owner;
                    if oi < idx as int {
                        assert(self.members[oi].id == self.owner);
                    } else {
                        assert(self.members[oi - 1].id == self.owner);
                    }
                }
            }
        }
    }

    /// Remove a destroyed member. Returns `true` when the group is now empty and every
    /// allocation (including `self.alloc`) has been drained into `out_free`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            alias_group_wf(old(self)),
            member_id != 0u32,
        ensures
            alias_group_wf(final(self)),
            !has_member(final(self).members@, member_id),
            r == (final(self).members.len() == 0),
            r ==> (final(self).alloc == 0u64 && final(self).behind.len() == 0 && final(self).owner == 0u32),
            forall|k: int| old(out_free).len() <= k < final(out_free).len() ==>
                !alloc_held_by_member(final(self).members@, final(out_free)[k]),
    ))]
    pub fn leave_member(&mut self, member_id: u32, out_free: &mut Vec<u64>) -> bool {
        self.remove_member(member_id);
        if !self.members.is_empty() {
            self.shrink = true;
            self.release_behind(out_free);
            return false;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.owner == 0u32);
        }
        if self.alloc != 0 {
            self.behind.push(self.alloc);
            self.alloc = 0;
        }
        self.release_behind(out_free);
        true
    }

    /// Make `member_id` the group's owner and update its liveness; detect and report any
    /// simultaneous-liveness hazard (`CLAIM_FAULT_READ_AFTER_LOST` or `CLAIM_FAULT_DISCARD_UNREAD`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            alias_group_wf(old(self)),
            has_member(old(self).members@, member_id),
        ensures
            alias_group_wf(final(self)),
            final(self).owner == member_id,
            r.claimed == (if old(self).owner != member_id { 1u8 } else { 0u8 }),
            r.prev_owner == old(self).owner,
            old(self).owner == member_id ==> r.fault == CLAIM_FAULT_NONE,
            forall|i: int| 0 <= i < final(self).members.len() as int && final(self).members[i].id == member_id ==> (
                final(self).members[i].in_frame
                    && final(self).members[i].live == spec_overwrites(to_layout, writes)
            ),
            (old(self).owner != member_id
                && !spec_overwrites(to_layout, writes)
                && (old(self).owner != 0u32
                    || (exists|i: int| 0 <= i < old(self).members.len() as int
                        && old(self).members[i].id == member_id && old(self).members[i].live)))
                ==> r.fault == CLAIM_FAULT_READ_AFTER_LOST,
    ))]
    pub fn claim(&mut self, member_id: u32, to_layout: u32, writes: bool) -> ClaimResult {
        let idx = match self.find_member(member_id) {
            Some(i) => i,
            None => {
                return ClaimResult {
                    claimed: 0,
                    fault: CLAIM_FAULT_NONE,
                    prev_owner: self.owner,
                };
            }
        };
        let overwrites = layout_overwrites(to_layout, writes);
        let prev_owner = self.owner;
        let old_member_live = self.members[idx].live;
        let mut fault = CLAIM_FAULT_NONE;
        let claimed = prev_owner != member_id;
        if claimed {
            if !overwrites && (prev_owner != 0 || old_member_live) {
                fault = CLAIM_FAULT_READ_AFTER_LOST;
            } else if prev_owner != 0 {
                if let Some(oi) = self.find_member(prev_owner) {
                    if self.members[oi].live {
                        fault = CLAIM_FAULT_DISCARD_UNREAD;
                    }
                }
            }
            self.owner = member_id;
        }
        let mut m = self.members[idx];
        m.in_frame = true;
        m.live = overwrites;
        self.members[idx] = m;
        ClaimResult {
            claimed: if claimed { 1 } else { 0 },
            fault,
            prev_owner,
        }
    }

    /// End of frame: no member retains contents into the next frame.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            alias_group_wf(old(self)),
        ensures
            alias_group_wf(final(self)),
            final(self).owner == 0u32,
            final(self).members.len() == old(self).members.len(),
            forall|i: int| 0 <= i < final(self).members.len() as int ==>
                !final(self).members[i].live && !final(self).members[i].in_frame,
    ))]
    pub fn end_frame(&mut self) {
        self.owner = 0;
        let mut i: usize = 0;
        while i < self.members.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    alias_group_wf(self),
                    self.owner == 0u32,
                    self.members.len() == old(self).members.len(),
                    i <= self.members.len(),
                    forall|k: int| 0 <= k < self.members.len() as int ==>
                        self.members[k].id == old(self).members[k].id,
                    forall|k: int| 0 <= k < i as int ==>
                        !self.members[k].live && !self.members[k].in_frame,
                ]);
                verus_builtin::decreases(self.members.len() - i);
            });
            let mut m = self.members[i];
            m.live = false;
            m.in_frame = false;
            self.members[i] = m;
            i += 1;
        }
    }

    /// Undo a refused recording's claim/live state on `member_id`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            alias_group_wf(old(self)),
        ensures
            alias_group_wf(final(self)),
            final(self).owner == 0u32,
            forall|i: int| 0 <= i < final(self).members.len() as int && final(self).members[i].id == member_id ==>
                !final(self).members[i].live,
    ))]
    pub fn on_undo(&mut self, member_id: u32) {
        self.owner = 0;
        if let Some(i) = self.find_member(member_id) {
            let mut m = self.members[i];
            m.live = false;
            self.members[i] = m;
        }
    }
}

#[cfg(not(verus_keep_ghost))]
impl Default for AliasGroupState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::vk::barriers::{
        LAYOUT_COLOR_ATTACHMENT_OPTIMAL, LAYOUT_SHADER_READ_ONLY_OPTIMAL,
    };

    #[test]
    fn alias_claim_faults_and_behind_retirement() {
        let mut g = AliasGroupState::new();
        let m1 = g.add_member();
        let m2 = g.add_member();
        g.rehome_install(1001, 4096, 64, 0xFF);
        g.bind_member(m1);
        g.bind_member(m2);

        // m1 writes -> becomes owner & live
        let r1 = g.claim(m1, LAYOUT_COLOR_ATTACHMENT_OPTIMAL, true);
        assert_eq!(r1.claimed, 1);
        assert_eq!(r1.fault, CLAIM_FAULT_NONE);

        // m2 overwrites while m1 is still unread -> DISCARD_UNREAD fault
        let r2 = g.claim(m2, LAYOUT_COLOR_ATTACHMENT_OPTIMAL, true);
        assert_eq!(r2.claimed, 1);
        assert_eq!(r2.fault, CLAIM_FAULT_DISCARD_UNREAD);
        assert_eq!(r2.prev_owner, m1);

        // m1 tries to read after m2 took ownership -> READ_AFTER_LOST fault
        let r3 = g.claim(m1, LAYOUT_SHADER_READ_ONLY_OPTIMAL, false);
        assert_eq!(r3.claimed, 1);
        assert_eq!(r3.fault, CLAIM_FAULT_READ_AFTER_LOST);
        assert_eq!(r3.prev_owner, m2);

        // Rehome while m1 is in_frame: old alloc 1001 stays held by m1, NOT freed yet
        g.rehome_install(2002, 8192, 64, 0xFF);
        assert!(g.rehome_should_skip(m1, m2));
        g.bind_member(m2);
        let mut freed = Vec::new();
        g.rehome_finish(&mut freed);
        assert!(freed.is_empty());

        // End frame, bind m1 onto 2002 -> 1001 is now unreferenced and freed
        g.end_frame();
        g.bind_member(m1);
        g.rehome_finish(&mut freed);
        assert_eq!(freed, alloc::vec![1001]);

        // Leaving both members frees 2002 on last member
        freed.clear();
        assert!(!g.leave_member(m1, &mut freed));
        assert!(freed.is_empty());
        assert!(g.leave_member(m2, &mut freed));
        assert_eq!(freed, alloc::vec![2002]);
    }
}
