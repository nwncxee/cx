//! Verus-verified single-owner and priority-chain hook collision planner
//! (`managed/Framework/HookService.cs`).
//!
//! Enforces strict mutual exclusion between single-owner `Install` targets and `Chain`
//! groups, deterministic ordering by `(priority DESC, seq ASC)`, exact trampoline-tail
//! wiring steps, and idempotent commit transitions.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum HookPlanErr {
    ZeroArg = 1,
    Committed = 2,
    DuplicateTarget = 3,
    SingleOwnerConflict = 4,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ChainLink {
    pub priority: i32,
    pub _pad: i32,
    pub seq: u64,
    pub handler: u64,
    pub slot_addr: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct WireStep {
    pub slot_addr: u64,
    pub next_target: u64,
}

pub struct ChainGroup {
    pub target: u64,
    pub links: Vec<ChainLink>,
}

pub struct ChainCommit {
    pub target: u64,
    pub outermost_handler: u64,
    pub steps: Vec<WireStep>,
}

pub struct HookPlanner {
    pub singles: Vec<u64>,
    pub chain_targets: Vec<u64>,
    pub chain_links: Vec<Vec<ChainLink>>,
    pub next_seq: u64,
    pub committed: bool,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExHookPlanErr(HookPlanErr);

    #[verifier::external_type_specification]
    pub struct ExChainLink(ChainLink);

    #[verifier::external_type_specification]
    pub struct ExWireStep(WireStep);

    #[verifier::external_type_specification]
    pub struct ExChainGroup(ChainGroup);

    #[verifier::external_type_specification]
    pub struct ExChainCommit(ChainCommit);

    #[verifier::external_type_specification]
    pub struct ExHookPlanner(HookPlanner);

    pub open spec fn link_comes_before(a: ChainLink, b: ChainLink) -> bool {
        a.priority > b.priority || (a.priority == b.priority && a.seq <= b.seq)
    }

    pub open spec fn links_ordered_up_to(s: Seq<ChainLink>, len: int) -> bool {
        forall|i: int, j: int| 0 <= i && i < j && j < len ==> #[trigger] link_comes_before(s[i], s[j])
    }

    pub open spec fn links_ordered(s: Seq<ChainLink>) -> bool {
        links_ordered_up_to(s, s.len() as int)
    }

    pub open spec fn vec_contains_u64(v: Seq<u64>, target: u64) -> bool {
        exists|i: int| 0 <= i < v.len() && v[i] == target
    }

    proof fn lemma_seq_contains_u64(v: Seq<u64>, idx: usize, target: u64)
        requires
            (idx as int) < v.len(),
            v[idx as int] == target,
        ensures
            vec_contains_u64(v, target),
    {}

    proof fn lemma_seq_last_contains_u64(v: Seq<u64>, target: u64)
        requires
            v.len() > 0,
            v[v.len() - 1] == target,
        ensures
            vec_contains_u64(v, target),
    {}

    pub open spec fn vec_unique_u64(v: Seq<u64>) -> bool {
        forall|i: int, j: int| 0 <= i && i < j && j < v.len() ==> v[i] != v[j]
    }

    pub open spec fn planner_wf(p: &HookPlanner) -> bool {
        p.chain_targets.len() == p.chain_links.len()
            && vec_unique_u64(p.singles@)
            && vec_unique_u64(p.chain_targets@)
            && (forall|i: int| 0 <= i < p.singles@.len() ==> p.singles@[i] != 0)
            && (forall|i: int, j: int| 0 <= i < p.singles@.len() && 0 <= j < p.chain_targets@.len() ==> p.singles@[i] != p.chain_targets@[j])
            && (forall|i: int| 0 <= i < p.chain_targets@.len() ==> (
                p.chain_targets@[i] != 0 && p.chain_links@[i]@.len() > 0
            ))
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        planner_wf(&r),
        !r.committed,
))]
pub fn new_hook_planner() -> HookPlanner {
    HookPlanner {
        singles: Vec::new(),
        chain_targets: Vec::new(),
        chain_links: Vec::new(),
        next_seq: 0,
        committed: false,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    ensures
        match idx {
            Some(i) => i < v.len() && v@[i as int] == target,
            None => !vec_contains_u64(v@, target),
        },
))]
fn find_u64(v: &[u64], target: u64) -> Option<usize> {
    let n = v.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == v.len(),
                forall|k: int| 0 <= k < i as int ==> v@[k] != target,
            ]);
            verus_builtin::decreases(n - i);
        });
        if v[i] == target {
            return Some(i);
        }
        i = i + 1;
    }
    None
}

/// Sort `links` by `(priority DESC, seq ASC)` and produce `WireStep`s ending in `tramp`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(steps =>
    ensures
        links_ordered(final(links)@),
        final(links)@.len() == old(links)@.len(),
        steps@.len() == old(links)@.len(),
        forall|k: int| 0 <= k < steps@.len() ==> steps@[k].slot_addr == final(links)@[k].slot_addr,
))]
pub fn order_and_wire(links: &mut [ChainLink], tramp: u64) -> Vec<WireStep> {
    let n = links.len();
    if n == 0 {
        return Vec::new();
    }
    let mut i: usize = 1;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == links.len(),
                1 <= i && i <= n,
                links_ordered_up_to(links@, i as int),
            ]);
            verus_builtin::decreases(n - i);
        });
        let key = links[i];
        let mut j: usize = i;
        let mut done = false;
        while j > 0 && !done {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    links.len() == n,
                    j <= i && i < n,
                    done ==> (j > 0 && link_comes_before(links@[j as int - 1], key)),
                    forall|b: int| j < b && b <= i ==> (!#[trigger] link_comes_before(links@[b], key) && link_comes_before(key, links@[b])),
                    forall|a: int, b: int| 0 <= a && a < b && b <= i && a != j && b != j ==> #[trigger] link_comes_before(links@[a], links@[b]),
                ]);
                verus_builtin::decreases(j + (if done { 0usize } else { 1usize }));
            });
            let prev = links[j - 1];
            let ok = prev.priority > key.priority || (prev.priority == key.priority && prev.seq <= key.seq);
            if ok {
                done = true;
            } else {
                links[j] = prev;
                j = j - 1;
            }
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            let jj = j as int;
            assert forall|a: int| 0 <= a && a < jj implies #[trigger] link_comes_before(links@[a], key) by {
                if a < jj - 1 {
                    assert(link_comes_before(links@[a], links@[jj - 1]));
                }
            }
            let updated = links@.update(jj, key);
            assert forall|a: int, b: int| 0 <= a && a < b && b <= i as int implies #[trigger] link_comes_before(updated[a], updated[b]) by {
                if b == jj {
                    assert(updated[a] == links@[a]);
                    assert(updated[b] == key);
                    assert(link_comes_before(links@[a], key));
                } else if a == jj {
                    assert(updated[a] == key);
                    assert(updated[b] == links@[b]);
                    assert(!link_comes_before(links@[b], key));
                } else {
                    assert(updated[a] == links@[a]);
                    assert(updated[b] == links@[b]);
                    assert(link_comes_before(links@[a], links@[b]));
                }
            }
        }
        links[j] = key;
        i = i + 1;
    }

    let mut steps: Vec<WireStep> = Vec::new();
    let mut k: usize = 0;
    while k < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= n,
                n == links.len(),
                steps@.len() == k,
                forall|m: int| 0 <= m < k as int ==> steps@[m].slot_addr == links@[m].slot_addr,
            ]);
            verus_builtin::decreases(n - k);
        });
        let next_target = if k + 1 < n { links[k + 1].handler } else { tramp };
        steps.push(WireStep {
            slot_addr: links[k].slot_addr,
            next_target,
        });
        k = k + 1;
    }
    steps
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out@.len() == src.len(),
))]
fn clone_links(src: &[ChainLink]) -> Vec<ChainLink> {
    let n = src.len();
    let mut out: Vec<ChainLink> = Vec::new();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == src.len(),
                out@.len() == i,
            ]);
            verus_builtin::decreases(n - i);
        });
        out.push(src[i]);
        i = i + 1;
    }
    out
}

impl HookPlanner {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_hook_planner()
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == self.committed,
    ))]
    pub fn is_committed(&self) -> bool {
        self.committed
    }

    /// Claim exclusive single-owner hook rights on `target`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
        requires
            planner_wf(old(self)),
        ensures
            planner_wf(final(self)),
            final(self).committed == old(self).committed,
            res.is_ok() ==> vec_contains_u64(final(self).singles@, target),
    ))]
    pub fn register_single(&mut self, target: u64) -> Result<(), HookPlanErr> {
        if target == 0 {
            return Err(HookPlanErr::ZeroArg);
        }
        if self.committed {
            return Err(HookPlanErr::Committed);
        }
        if find_u64(self.singles.as_slice(), target).is_some()
            || find_u64(self.chain_targets.as_slice(), target).is_some()
        {
            return Err(HookPlanErr::DuplicateTarget);
        }
        self.singles.push(target);
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_seq_last_contains_u64(self.singles@, target);
        }
        Ok(())
    }

    /// Subscribe `handler` + `slot_addr` onto `target`'s chain at `priority`; returns 1-based layer count.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
        requires
            planner_wf(old(self)),
        ensures
            planner_wf(final(self)),
            final(self).committed == old(self).committed,
            res.is_ok() ==> vec_contains_u64(final(self).chain_targets@, target),
    ))]
    pub fn register_chain(
        &mut self,
        target: u64,
        priority: i32,
        handler: u64,
        slot_addr: u64,
    ) -> Result<usize, HookPlanErr> {
        if target == 0 || handler == 0 || slot_addr == 0 {
            return Err(HookPlanErr::ZeroArg);
        }
        if self.committed {
            return Err(HookPlanErr::Committed);
        }
        if find_u64(self.singles.as_slice(), target).is_some() {
            return Err(HookPlanErr::SingleOwnerConflict);
        }
        if self.next_seq == u64::MAX {
            return Err(HookPlanErr::Committed);
        }
        let seq = self.next_seq;
        self.next_seq = seq + 1;
        let link = ChainLink {
            priority,
            _pad: 0,
            seq,
            handler,
            slot_addr,
        };
        match find_u64(self.chain_targets.as_slice(), target) {
            Some(idx) => {
                self.chain_links[idx].push(link);
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_seq_contains_u64(self.chain_targets@, idx, target);
                    assert(self.chain_links.len() == old(self).chain_links.len());
                    assert(self.chain_links@[idx as int]@.len() == old(self).chain_links@[idx as int]@.len() + 1);
                    assert forall|i: int| 0 <= i && i < self.chain_targets@.len() implies (
                        self.chain_targets@[i] != 0 && self.chain_links@[i]@.len() > 0
                    ) by {
                        assert(self.chain_targets@[i] == old(self).chain_targets@[i]);
                        if i == idx as int {
                            assert(self.chain_links@[i]@.len() > 0);
                        } else {
                            assert(self.chain_links@[i]@ == old(self).chain_links@[i]@);
                        }
                    }
                    assert(planner_wf(self));
                }
                Ok(self.chain_links[idx].len())
            }
            None => {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert forall|i: int| 0 <= i && i < self.singles@.len() implies self.singles@[i] != target by {
                        if self.singles@[i] == target {
                            assert(0 <= i && i < self.singles@.len() && self.singles@[i] == target);
                        }
                    }
                    assert forall|i: int| 0 <= i && i < self.chain_targets@.len() implies self.chain_targets@[i] != target by {
                        if self.chain_targets@[i] == target {
                            assert(0 <= i && i < self.chain_targets@.len() && self.chain_targets@[i] == target);
                        }
                    }
                }
                self.chain_targets.push(target);
                let mut v = Vec::new();
                v.push(link);
                self.chain_links.push(v);
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_seq_last_contains_u64(self.chain_targets@, target);
                    assert(planner_wf(self));
                }
                Ok(1)
            }
        }
    }

    /// Compute the one-shot commit plan for all chained targets (idempotent after first call).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(commits =>
        requires
            planner_wf(old(self)),
        ensures
            planner_wf(final(self)),
            final(self).committed,
            old(self).committed ==> commits@.len() == 0,
    ))]
    pub fn plan_commit(&mut self) -> Vec<ChainCommit> {
        if self.committed {
            return Vec::new();
        }
        self.committed = true;
        let n = self.chain_targets.len();
        let mut out: Vec<ChainCommit> = Vec::new();
        let mut i: usize = 0;
        while i < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= n,
                    n == self.chain_targets.len(),
                    planner_wf(self),
                    self.committed,
                ]);
                verus_builtin::decreases(n - i);
            });
            let target = self.chain_targets[i];
            let mut links = clone_links(self.chain_links[i].as_slice());
            let steps = order_and_wire(links.as_mut_slice(), 0);
            let outermost = links[0].handler;
            out.push(ChainCommit {
                target,
                outermost_handler: outermost,
                steps,
            });
            i = i + 1;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hookservice_selfcheck_chain_order_and_wiring() {
        let mut links = [
            ChainLink { priority: 10, _pad: 0, seq: 0, handler: 0xA0, slot_addr: 100 },
            ChainLink { priority: 90, _pad: 0, seq: 1, handler: 0xB0, slot_addr: 101 },
            ChainLink { priority: 90, _pad: 0, seq: 2, handler: 0xC0, slot_addr: 102 },
        ];
        let steps = order_and_wire(&mut links, 0xEE);
        assert_eq!(links[0].handler, 0xB0);
        assert_eq!(links[1].handler, 0xC0);
        assert_eq!(links[2].handler, 0xA0);
        assert_eq!(
            steps,
            vec![
                WireStep { slot_addr: 101, next_target: 0xC0 },
                WireStep { slot_addr: 102, next_target: 0xA0 },
                WireStep { slot_addr: 100, next_target: 0xEE },
            ]
        );
    }

    #[test]
    fn enforces_mutual_exclusion_and_idempotent_commit() {
        let mut p = HookPlanner::new();
        assert_eq!(p.register_single(0), Err(HookPlanErr::ZeroArg));
        assert_eq!(p.register_single(0x1000), Ok(()));
        assert_eq!(p.register_single(0x1000), Err(HookPlanErr::DuplicateTarget));
        assert_eq!(p.register_chain(0x1000, 1, 0xAA, 0xBB), Err(HookPlanErr::SingleOwnerConflict));

        assert_eq!(p.register_chain(0x2000, 5, 0x10, 0x01), Ok(1));
        assert_eq!(p.register_chain(0x2000, 10, 0x20, 0x02), Ok(2));
        assert_eq!(p.register_single(0x2000), Err(HookPlanErr::DuplicateTarget));

        let c1 = p.plan_commit();
        assert_eq!(c1.len(), 1);
        assert_eq!(c1[0].target, 0x2000);
        assert_eq!(c1[0].outermost_handler, 0x20);
        assert_eq!(
            c1[0].steps,
            vec![
                WireStep { slot_addr: 0x02, next_target: 0x10 },
                WireStep { slot_addr: 0x01, next_target: 0 },
            ]
        );
        assert!(p.is_committed());
        assert!(p.plan_commit().is_empty());
        assert_eq!(p.register_single(0x3000), Err(HookPlanErr::Committed));
        assert_eq!(p.register_chain(0x3000, 0, 1, 2), Err(HookPlanErr::Committed));
    }
}
