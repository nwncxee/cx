//! Verus-verified DrawRecipe slot lifecycle, 2-pump quarantine, user refcounts,
//! orphan deferral, and deduplicated range-wait queue (`managed/Alloy/Db/DrawRecipe.cs`).

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(not(miri))]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_RECIPES: usize = 65536;
/// Under Miri a table of the real size takes gigabytes and minutes before a test's first line.
#[cfg(miri)]
pub const MAX_RECIPES: usize = 256;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATE_UNALLOC: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATE_HELD: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATE_RETIRING: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATE_COOLING: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATE_FREE: u8 = 4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RETIRE_IGNORED: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RETIRE_NOT_HELD: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RETIRE_ORPHANED: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RETIRE_NOW: u8 = 3;

#[derive(Debug)]
pub struct RecipeSlots {
    pub state: Vec<u8>,
    pub orphan: Vec<bool>,
    pub users: Vec<u32>,
    pub slot_gen: Vec<u32>,
    pub range_queued: Vec<bool>,
    pub retiring: Vec<u32>,
    pub cooling: Vec<u32>,
    pub free: Vec<u32>,
    pub range_wait: Vec<u32>,
    pub high: usize,
    pub cap_override: usize,
    pub held_count: usize,
    pub spilled: u32,
    pub retired_total: u32,
    pub retired_in_use: u32,
    pub double_retire: u32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExRecipeSlots(RecipeSlots);

    #[verifier::opaque]
    pub open spec fn slots_basic_ok(
        state: Seq<u8>,
        orphan: Seq<bool>,
        users: Seq<u32>,
        slot_gen: Seq<u32>,
        range_queued: Seq<bool>,
        high: usize,
        cap_override: usize,
    ) -> bool {
        state.len() == MAX_RECIPES
            && orphan.len() == MAX_RECIPES
            && users.len() == MAX_RECIPES
            && slot_gen.len() == MAX_RECIPES
            && range_queued.len() == MAX_RECIPES
            && high <= MAX_RECIPES
            && cap_override <= MAX_RECIPES
            && (forall|r: int| 0 <= r < MAX_RECIPES as int ==> {
                if r >= high as int {
                    state[r] == STATE_UNALLOC
                        && !orphan[r]
                        && users[r] == 0
                        && !range_queued[r]
                } else {
                    (state[r] == STATE_HELD
                        || state[r] == STATE_RETIRING
                        || state[r] == STATE_COOLING
                        || state[r] == STATE_FREE)
                        && (state[r] != STATE_HELD ==> (!orphan[r] && users[r] == 0 && !range_queued[r]))
                        && (orphan[r] ==> (state[r] == STATE_HELD && users[r] > 0))
                }
            })
    }

    pub open spec fn vec_distinct_u32(v: Seq<u32>) -> bool {
        forall|i: int, j: int| 0 <= i < v.len() && 0 <= j < v.len() && i != j ==> v[i] != v[j]
    }

    #[verifier::opaque]
    pub open spec fn list_matches_state(v: Seq<u32>, state: Seq<u8>, high: usize, tag: u8) -> bool {
        state.len() == MAX_RECIPES
            && high <= MAX_RECIPES
            && v.len() <= high
            && vec_distinct_u32(v)
            && (forall|i: int| 0 <= i < v.len() ==>
                (v[i] as int) < high as int && state[v[i] as int] == tag)
            && (forall|r: int| 0 <= r < high as int && state[r] == tag ==>
                exists|i: int| 0 <= i < v.len() && v[i] as int == r)
    }

    #[verifier::opaque]
    pub open spec fn list_matches_bool(v: Seq<u32>, flags: Seq<bool>, high: usize) -> bool {
        flags.len() == MAX_RECIPES
            && high <= MAX_RECIPES
            && v.len() <= high
            && vec_distinct_u32(v)
            && (forall|i: int| 0 <= i < v.len() ==>
                (v[i] as int) < high as int && flags[v[i] as int])
            && (forall|r: int| 0 <= r < high as int && flags[r] ==>
                exists|i: int| 0 <= i < v.len() && v[i] as int == r)
    }

    pub open spec fn count_state(state: Seq<u8>, n: int, tag: u8) -> int
        decreases n,
    {
        if n <= 0 {
            0
        } else {
            count_state(state, n - 1, tag) + if state[n - 1] == tag { 1int } else { 0int }
        }
    }

    pub open spec fn recipe_slots_wf(s: &RecipeSlots) -> bool {
        slots_basic_ok(
            s.state@,
            s.orphan@,
            s.users@,
            s.slot_gen@,
            s.range_queued@,
            s.high,
            s.cap_override,
        )
            && list_matches_state(s.retiring@, s.state@, s.high, STATE_RETIRING)
            && list_matches_state(s.cooling@, s.state@, s.high, STATE_COOLING)
            && list_matches_state(s.free@, s.state@, s.high, STATE_FREE)
            && list_matches_bool(s.range_wait@, s.range_queued@, s.high)
            && s.held_count as int == count_state(s.state@, s.high as int, STATE_HELD)
    }

    pub open spec fn spec_cap(s: &RecipeSlots) -> usize {
        if s.cap_override > 0 && s.cap_override <= MAX_RECIPES {
            s.cap_override
        } else {
            MAX_RECIPES
        }
    }

    proof fn lemma_count_state_bounds(state: Seq<u8>, n: int, tag: u8)
        requires
            0 <= n <= state.len(),
        ensures
            0 <= count_state(state, n, tag) <= n,
        decreases n,
    {
        if n > 0 {
            lemma_count_state_bounds(state, n - 1, tag);
        }
    }

    proof fn lemma_count_state_eq(a: Seq<u8>, b: Seq<u8>, n: int, tag: u8)
        requires
            0 <= n <= a.len(),
            n <= b.len(),
            forall|i: int| 0 <= i < n ==> a[i] == b[i],
        ensures
            count_state(a, n, tag) == count_state(b, n, tag),
        decreases n,
    {
        if n > 0 {
            lemma_count_state_eq(a, b, n - 1, tag);
        }
    }

    proof fn lemma_count_state_tag_equiv(a: Seq<u8>, b: Seq<u8>, n: int, tag: u8)
        requires
            0 <= n <= a.len(),
            n <= b.len(),
            forall|i: int| 0 <= i < n ==> (a[i] == tag <==> b[i] == tag),
        ensures
            count_state(a, n, tag) == count_state(b, n, tag),
        decreases n,
    {
        if n > 0 {
            lemma_count_state_tag_equiv(a, b, n - 1, tag);
        }
    }

    proof fn lemma_count_state_update(state: Seq<u8>, n: int, idx: int, old_tag: u8, new_tag: u8, tag: u8)
        requires
            0 <= idx < n <= state.len(),
            state[idx] == old_tag,
        ensures
            count_state(state.update(idx, new_tag), n, tag)
                == count_state(state, n, tag)
                    + (if new_tag == tag { 1int } else { 0int })
                    - (if old_tag == tag { 1int } else { 0int }),
        decreases n,
    {
        if n - 1 == idx {
            lemma_count_state_eq(state.update(idx, new_tag), state, n - 1, tag);
        } else {
            lemma_count_state_update(state, n - 1, idx, old_tag, new_tag, tag);
        }
    }

    proof fn lemma_count_state_zero(state: Seq<u8>, n: int, tag: u8)
        requires
            0 <= n <= state.len(),
            forall|i: int| 0 <= i < n ==> state[i] != tag,
        ensures
            count_state(state, n, tag) == 0,
        decreases n,
    {
        if n > 0 {
            lemma_count_state_zero(state, n - 1, tag);
        }
    }

    proof fn lemma_count_state_partition(state: Seq<u8>, n: int)
        requires
            0 <= n <= state.len(),
            forall|i: int| 0 <= i < n ==>
                state[i] == STATE_HELD
                || state[i] == STATE_RETIRING
                || state[i] == STATE_COOLING
                || state[i] == STATE_FREE,
        ensures
            count_state(state, n, STATE_HELD)
                + count_state(state, n, STATE_RETIRING)
                + count_state(state, n, STATE_COOLING)
                + count_state(state, n, STATE_FREE) == n,
        decreases n,
    {
        if n > 0 {
            lemma_count_state_partition(state, n - 1);
        }
    }

    proof fn lemma_count_state_elem_pos(state: Seq<u8>, n: int, idx: int, tag: u8)
        requires
            0 <= idx < n <= state.len(),
            state[idx] == tag,
        ensures
            count_state(state, n, tag) >= 1,
        decreases n,
    {
        if idx < n - 1 {
            lemma_count_state_elem_pos(state, n - 1, idx, tag);
        } else {
            lemma_count_state_bounds(state, n - 1, tag);
        }
    }

    proof fn lemma_distinct_u32_len_le_count(v: Seq<u32>, state: Seq<u8>, n: int, tag: u8)
        requires
            0 <= n <= state.len(),
            vec_distinct_u32(v),
            forall|i: int| 0 <= i < v.len() ==> (v[i] as int) < n && state[v[i] as int] == tag,
        ensures
            v.len() <= count_state(state, n, tag),
        decreases v.len(),
    {
        if v.len() == 0 {
            lemma_count_state_bounds(state, n, tag);
        } else {
            let last = v[v.len() - 1] as int;
            let prefix = v.subrange(0, v.len() - 1);
            let dummy: u8 = if tag == STATE_UNALLOC { STATE_HELD } else { STATE_UNALLOC };
            let st2 = state.update(last, dummy);
            assert(vec_distinct_u32(prefix));
            assert forall|i: int| 0 <= i < prefix.len() implies
                (prefix[i] as int) < n && st2[prefix[i] as int] == tag by {
                assert(prefix[i] == v[i]);
                assert(v[i] != v[v.len() - 1]);
            };
            lemma_distinct_u32_len_le_count(prefix, st2, n, tag);
            lemma_count_state_update(state, n, last, tag, dummy, tag);
        }
    }

    proof fn lemma_list_matches_state_len_eq_count(v: Seq<u32>, state: Seq<u8>, high: usize, tag: u8)
        requires
            list_matches_state(v, state, high, tag),
        ensures
            v.len() == count_state(state, high as int, tag),
        decreases v.len(),
    {
        reveal(list_matches_state);
        if v.len() == 0 {
            assert forall|r: int| 0 <= r < high as int implies state[r] != tag by {
                if state[r] == tag {
                    let i = choose|i: int| 0 <= i < v.len() && v[i] as int == r;
                    assert(false);
                }
            };
            lemma_count_state_zero(state, high as int, tag);
        } else {
            let last = v[v.len() - 1] as int;
            let prefix = v.subrange(0, v.len() - 1);
            let dummy: u8 = if tag == STATE_UNALLOC { STATE_HELD } else { STATE_UNALLOC };
            let st2 = state.update(last, dummy);
            assert(vec_distinct_u32(prefix));
            assert forall|i: int| 0 <= i < prefix.len() implies
                (prefix[i] as int) < high as int && st2[prefix[i] as int] == tag by {
                assert(prefix[i] == v[i]);
                assert(v[i] != v[v.len() - 1]);
            };
            assert forall|r: int| 0 <= r < high as int && st2[r] == tag implies
                exists|i: int| 0 <= i < prefix.len() && prefix[i] as int == r by {
                assert(r != last);
                assert(state[r] == tag);
                let i = choose|i: int| 0 <= i < v.len() && v[i] as int == r;
                assert(i < v.len() - 1);
                assert(prefix[i] == v[i]);
            };
            assert(list_matches_state(prefix, st2, high, tag)) by {
                reveal(list_matches_state);
            };
            lemma_list_matches_state_len_eq_count(prefix, st2, high, tag);
            lemma_count_state_update(state, high as int, last, tag, dummy, tag);
        }
    }

    proof fn lemma_distinct_bool_len_le_high(v: Seq<u32>, flags: Seq<bool>, n: int)
        requires
            0 <= n <= flags.len(),
            vec_distinct_u32(v),
            forall|i: int| 0 <= i < v.len() ==> (v[i] as int) < n && flags[v[i] as int],
        ensures
            v.len() <= n,
    {
        let st = Seq::new(flags.len(), |i: int| if flags[i] { 1u8 } else { 0u8 });
        lemma_distinct_u32_len_le_count(v, st, n, 1u8);
        lemma_count_state_bounds(st, n, 1u8);
    }

    /// Exact slot conservation theorem: every allocated slot `< high` is in
    /// exactly one of `{held, retiring, cooling, free}`.
    pub proof fn lemma_conservation(s: &RecipeSlots)
        requires
            recipe_slots_wf(s),
        ensures
            s.held_count + s.retiring@.len() + s.cooling@.len() + s.free@.len() == s.high,
    {
        reveal(slots_basic_ok);
        lemma_list_matches_state_len_eq_count(s.retiring@, s.state@, s.high, STATE_RETIRING);
        lemma_list_matches_state_len_eq_count(s.cooling@, s.state@, s.high, STATE_COOLING);
        lemma_list_matches_state_len_eq_count(s.free@, s.state@, s.high, STATE_FREE);
        lemma_count_state_partition(s.state@, s.high as int);
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        recipe_slots_wf(&res),
        res.high == 0,
        res.held_count == 0,
        res.retiring@.len() == 0,
        res.cooling@.len() == 0,
        res.free@.len() == 0,
        res.range_wait@.len() == 0,
))]
pub fn new_recipe_slots() -> RecipeSlots {
    let res = RecipeSlots {
        state: vec![STATE_UNALLOC; MAX_RECIPES],
        orphan: vec![false; MAX_RECIPES],
        users: vec![0u32; MAX_RECIPES],
        slot_gen: vec![0u32; MAX_RECIPES],
        range_queued: vec![false; MAX_RECIPES],
        retiring: Vec::new(),
        cooling: Vec::new(),
        free: Vec::new(),
        range_wait: Vec::new(),
        high: 0,
        cap_override: 0,
        held_count: 0,
        spilled: 0,
        retired_total: 0,
        retired_in_use: 0,
        double_retire: 0,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        reveal(slots_basic_ok);
        reveal(list_matches_state);
        reveal(list_matches_bool);
    }
    res
}

impl RecipeSlots {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_recipe_slots()
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires recipe_slots_wf(self),
        ensures r == self.high && r <= MAX_RECIPES,
    ))]
    pub fn high(&self) -> usize {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(slots_basic_ok); }
        self.high
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires recipe_slots_wf(self),
        ensures
            r == self.held_count,
            r + self.retiring@.len() + self.cooling@.len() + self.free@.len() == self.high,
    ))]
    pub fn count(&self) -> usize {
        #[cfg(verus_keep_ghost)]
        proof! { lemma_conservation(self); }
        self.held_count
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires recipe_slots_wf(self),
        ensures r == spec_cap(self) && 1 <= r <= MAX_RECIPES,
    ))]
    pub fn cap(&self) -> usize {
        if self.cap_override > 0 && self.cap_override <= MAX_RECIPES {
            self.cap_override
        } else {
            MAX_RECIPES
        }
    }

    /// Set cap override (`0` clears override back to `MAX_RECIPES`; values `> MAX_RECIPES` clamp to `MAX_RECIPES`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires recipe_slots_wf(old(self)),
        ensures recipe_slots_wf(final(self)),
    ))]
    pub fn set_cap_override(&mut self, cap: usize) {
        self.cap_override = if cap > MAX_RECIPES { MAX_RECIPES } else { cap };
        #[cfg(verus_keep_ghost)]
        proof! { reveal(slots_basic_ok); }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires recipe_slots_wf(self),
        ensures ok <==> (r < self.high && self.state@[r as int] == STATE_HELD),
    ))]
    pub fn is_held(&self, r: usize) -> bool {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(slots_basic_ok); }
        r < self.high && self.state[r] == STATE_HELD
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires recipe_slots_wf(self),
        ensures ok <==> (r < self.high && self.orphan@[r as int]),
    ))]
    pub fn is_orphan(&self, r: usize) -> bool {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(slots_basic_ok); }
        r < self.high && self.orphan[r]
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(g =>
        requires recipe_slots_wf(self),
        ensures g == if r < MAX_RECIPES { self.slot_gen@[r as int] } else { 0u32 },
    ))]
    pub fn gen_of(&self, r: usize) -> u32 {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(slots_basic_ok); }
        if r < MAX_RECIPES { self.slot_gen[r] } else { 0 }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(u =>
        requires recipe_slots_wf(self),
        ensures u == if r < self.high { self.users@[r as int] } else { 0u32 },
    ))]
    pub fn users_of(&self, r: usize) -> u32 {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(slots_basic_ok); }
        if r < self.high { self.users[r] } else { 0 }
    }

    pub fn spilled(&self) -> u32 { self.spilled }
    pub fn retired_total(&self) -> u32 { self.retired_total }
    pub fn retired_in_use(&self) -> u32 { self.retired_in_use }
    pub fn double_retire(&self) -> u32 { self.double_retire }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
        requires recipe_slots_wf(self),
        ensures n == self.range_wait@.len() && n <= MAX_RECIPES,
    ))]
    pub fn range_wait_len(&self) -> usize {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(list_matches_bool); }
        self.range_wait.len()
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires recipe_slots_wf(old(self)),
        ensures recipe_slots_wf(final(self)),
    ))]
    pub fn reset_session_counts(&mut self) {
        self.spilled = 0;
        self.retired_total = 0;
        self.retired_in_use = 0;
        self.double_retire = 0;
    }

    /// Take a slot for a new recipe: pops from `free` (past its 2-pump quarantine),
    /// else bumps `high`. Returns `-1` when at `cap` or exhausted (and bumps `spilled`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
        requires
            recipe_slots_wf(old(self)),
        ensures
            recipe_slots_wf(final(self)),
            res >= -1 && res < MAX_RECIPES as i32,
            res < 0 ==> final(self).held_count == old(self).held_count,
            res >= 0 ==> (
                (res as usize) < final(self).high
                && final(self).state@[res as int] == STATE_HELD
                && !final(self).orphan@[res as int]
                && final(self).users@[res as int] == 0
                && final(self).slot_gen@[res as int] == old(self).slot_gen@[res as int].wrapping_add(1)
                && final(self).held_count == old(self).held_count + 1
                && (old(self).free@.len() > 0 ==>
                    old(self).state@[res as int] == STATE_FREE
                    && final(self).high == old(self).high)
                && (old(self).free@.len() == 0 ==>
                    res as usize == old(self).high
                    && final(self).high == old(self).high + 1)
            ),
    ))]
    pub fn take(&mut self) -> i32 {
        let cap = self.cap();
        if self.held_count >= cap {
            self.spilled = self.spilled.saturating_add(1);
            return -1;
        }
        #[cfg(verus_keep_ghost)]
        proof! { lemma_conservation(self); }
        if let Some(r_u32) = self.free.pop() {
            let r = r_u32 as usize;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(slots_basic_ok);
                reveal(list_matches_state);
                assert(old(self).free@[old(self).free@.len() - 1] == r_u32);
                assert(r < self.high);
                assert(old(self).state@[r as int] == STATE_FREE);
            }
            self.state[r] = STATE_HELD;
            self.orphan[r] = false;
            self.users[r] = 0;
            self.slot_gen[r] = self.slot_gen[r].wrapping_add(1);
            self.held_count = self.held_count + 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(slots_basic_ok);
                reveal(list_matches_state);
                reveal(list_matches_bool);
                lemma_count_state_update(old(self).state@, self.high as int, r as int, STATE_FREE, STATE_HELD, STATE_HELD);
                assert(self.free@ =~= old(self).free@.subrange(0, old(self).free@.len() - 1));
                assert forall|i: int| 0 <= i < self.free@.len() implies
                    (self.free@[i] as int) < self.high as int && self.state@[self.free@[i] as int] == STATE_FREE by {
                    assert(self.free@[i] == old(self).free@[i]);
                    assert(old(self).free@[i] != old(self).free@[old(self).free@.len() - 1]);
                };
                assert forall|s: int| 0 <= s < self.high as int && self.state@[s] == STATE_FREE implies
                    exists|i: int| 0 <= i < self.free@.len() && self.free@[i] as int == s by {
                    assert(s != r as int);
                    assert(old(self).state@[s] == STATE_FREE);
                    let i = choose|i: int| 0 <= i < old(self).free@.len() && old(self).free@[i] as int == s;
                    assert(i < old(self).free@.len() - 1);
                    assert(self.free@[i] == old(self).free@[i]);
                };
                assert forall|i: int| 0 <= i < self.retiring@.len() implies
                    (self.retiring@[i] as int) < self.high as int && self.state@[self.retiring@[i] as int] == STATE_RETIRING by {
                    assert(old(self).state@[self.retiring@[i] as int] == STATE_RETIRING);
                    assert(self.retiring@[i] as int != r as int);
                };
                assert forall|i: int| 0 <= i < self.cooling@.len() implies
                    (self.cooling@[i] as int) < self.high as int && self.state@[self.cooling@[i] as int] == STATE_COOLING by {
                    assert(old(self).state@[self.cooling@[i] as int] == STATE_COOLING);
                    assert(self.cooling@[i] as int != r as int);
                };
            }
            r as i32
        } else if self.high < MAX_RECIPES {
            let r = self.high;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(slots_basic_ok);
                assert(old(self).state@[r as int] == STATE_UNALLOC);
            }
            self.high = r + 1;
            self.state[r] = STATE_HELD;
            self.orphan[r] = false;
            self.users[r] = 0;
            self.slot_gen[r] = self.slot_gen[r].wrapping_add(1);
            self.held_count = self.held_count + 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(slots_basic_ok);
                reveal(list_matches_state);
                reveal(list_matches_bool);
                lemma_count_state_eq(self.state@, old(self).state@, old(self).high as int, STATE_HELD);
                assert(count_state(self.state@, self.high as int, STATE_HELD)
                    == count_state(self.state@, old(self).high as int, STATE_HELD) + 1);
                assert forall|s: int| 0 <= s < self.high as int && self.state@[s] == STATE_RETIRING implies
                    exists|i: int| 0 <= i < self.retiring@.len() && self.retiring@[i] as int == s by {
                    assert(s < old(self).high as int);
                    assert(old(self).state@[s] == STATE_RETIRING);
                    let i = choose|i: int| 0 <= i < old(self).retiring@.len() && old(self).retiring@[i] as int == s;
                    assert(self.retiring@[i] as int == s);
                };
                assert forall|s: int| 0 <= s < self.high as int && self.state@[s] == STATE_COOLING implies
                    exists|i: int| 0 <= i < self.cooling@.len() && self.cooling@[i] as int == s by {
                    assert(s < old(self).high as int);
                    assert(old(self).state@[s] == STATE_COOLING);
                    let i = choose|i: int| 0 <= i < old(self).cooling@.len() && old(self).cooling@[i] as int == s;
                    assert(self.cooling@[i] as int == s);
                };
                assert forall|s: int| 0 <= s < self.high as int && self.state@[s] == STATE_FREE implies
                    exists|i: int| 0 <= i < self.free@.len() && self.free@[i] as int == s by {
                    assert(s < old(self).high as int);
                    assert(old(self).state@[s] == STATE_FREE);
                    let i = choose|i: int| 0 <= i < old(self).free@.len() && old(self).free@[i] as int == s;
                    assert(self.free@[i] as int == s);
                };
                assert forall|s: int| 0 <= s < self.high as int && self.range_queued@[s] implies
                    exists|i: int| 0 <= i < self.range_wait@.len() && self.range_wait@[i] as int == s by {
                    assert(s < old(self).high as int);
                    assert(old(self).range_queued@[s]);
                    let i = choose|i: int| 0 <= i < old(self).range_wait@.len() && old(self).range_wait@[i] as int == s;
                    assert(self.range_wait@[i] as int == s);
                };
            }
            r as i32
        } else {
            self.spilled = self.spilled.saturating_add(1);
            -1
        }
    }

    /// Remove `r` from `range_wait` if queued (swap-remove).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            recipe_slots_wf(old(self)),
            r < old(self).high,
        ensures
            recipe_slots_wf(final(self)),
            !final(self).range_queued@[r as int],
            final(self).state@ == old(self).state@,
            final(self).orphan@ == old(self).orphan@,
            final(self).users@ == old(self).users@,
            final(self).slot_gen@ == old(self).slot_gen@,
            final(self).retiring@ == old(self).retiring@,
            final(self).cooling@ == old(self).cooling@,
            final(self).free@ == old(self).free@,
            final(self).high == old(self).high,
            final(self).cap_override == old(self).cap_override,
            final(self).held_count == old(self).held_count,
    ))]
    fn dequeue_range_wait(&mut self, r: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_basic_ok);
            reveal(list_matches_bool);
        }
        if !self.range_queued[r] {
            return;
        }
        let target = r as u32;
        let len = self.range_wait.len();
        let mut idx: usize = 0;
        let mut found: bool = false;
        while idx < len && !found {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    idx <= len,
                    len == self.range_wait@.len(),
                    self.range_wait@ == old(self).range_wait@,
                    !found ==> forall|j: int| 0 <= j < idx as int ==> self.range_wait@[j] != target,
                    found ==> (idx < len && self.range_wait@[idx as int] == target),
                ]);
                verus_builtin::decreases((len - idx, if found { 0int } else { 1int }));
            });
            if self.range_wait[idx] == target {
                found = true;
            } else {
                idx += 1;
            }
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            if !found {
                reveal(list_matches_bool);
                assert(idx == len);
                let k = choose|k: int| 0 <= k < self.range_wait@.len() && self.range_wait@[k] as int == r as int;
                assert(self.range_wait@[k] != target);
                assert(self.range_wait@[k] == target);
                assert(false);
            }
        }
        let last = self.range_wait.pop();
        if idx < self.range_wait.len() {
            if let Some(last_v) = last {
                self.range_wait[idx] = last_v;
            }
        }
        self.range_queued[r] = false;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_basic_ok);
            reveal(list_matches_bool);
            let old_wait = old(self).range_wait@;
            let old_queued = old(self).range_queued@;
            assert(self.range_wait@.len() == old_wait.len() - 1);
            assert forall|i: int| 0 <= i < self.range_wait@.len() implies
                (self.range_wait@[i] as int) < self.high as int
                && self.range_queued@[self.range_wait@[i] as int] by {
                if i == idx as int {
                    assert(self.range_wait@[i] == old_wait[old_wait.len() - 1]);
                    assert(old_wait[old_wait.len() - 1] != old_wait[idx as int]);
                } else {
                    assert(self.range_wait@[i] == old_wait[i]);
                    assert(old_wait[i] != old_wait[idx as int]);
                }
            };
            assert(vec_distinct_u32(self.range_wait@)) by {
                assert forall|i: int, j: int|
                    0 <= i < self.range_wait@.len()
                    && 0 <= j < self.range_wait@.len()
                    && i != j
                    implies self.range_wait@[i] != self.range_wait@[j] by {
                    let oi = if i == idx as int { old_wait.len() - 1 } else { i };
                    let oj = if j == idx as int { old_wait.len() - 1 } else { j };
                    assert(0 <= oi < old_wait.len());
                    assert(0 <= oj < old_wait.len());
                    assert(oi != oj);
                    assert(self.range_wait@[i] == old_wait[oi]);
                    assert(self.range_wait@[j] == old_wait[oj]);
                };
            };
            assert forall|s: int| 0 <= s < self.high as int && self.range_queued@[s] implies
                exists|i: int| 0 <= i < self.range_wait@.len() && self.range_wait@[i] as int == s by {
                assert(s != r as int);
                assert(old_queued[s]);
                let k = choose|k: int| 0 <= k < old_wait.len() && old_wait[k] as int == s;
                assert(k != idx as int);
                if k == old_wait.len() - 1 {
                    assert(idx < self.range_wait@.len());
                    assert(self.range_wait@[idx as int] as int == s);
                } else {
                    assert(k < self.range_wait@.len());
                    assert(self.range_wait@[k] as int == s);
                }
            };
        }
    }

    /// Internal transition: `STATE_HELD` (with `users[r] == 0`) -> `STATE_RETIRING`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            recipe_slots_wf(old(self)),
            r < old(self).high,
            old(self).state@[r as int] == STATE_HELD,
            old(self).users@[r as int] == 0,
        ensures
            recipe_slots_wf(final(self)),
            final(self).high == old(self).high,
            final(self).state@[r as int] == STATE_RETIRING,
            !final(self).orphan@[r as int],
            final(self).users@[r as int] == 0,
            !final(self).range_queued@[r as int],
            final(self).held_count == old(self).held_count - 1,
            final(self).retiring@ == old(self).retiring@.push(r as u32),
            final(self).cooling@ == old(self).cooling@,
            final(self).free@ == old(self).free@,
    ))]
    fn retire_held_inner(&mut self, r: usize) {
        self.dequeue_range_wait(r);
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_conservation(self);
            reveal(slots_basic_ok);
            reveal(list_matches_state);
            lemma_count_state_elem_pos(old(self).state@, self.high as int, r as int, STATE_HELD);
            assert(self.held_count >= 1);
            assert(old(self).retiring@.len() < self.high);
            assert forall|i: int| 0 <= i < old(self).retiring@.len() implies old(self).retiring@[i] as int != r as int by {
                assert(old(self).state@[old(self).retiring@[i] as int] == STATE_RETIRING);
            };
        }
        self.state[r] = STATE_RETIRING;
        self.orphan[r] = false;
        self.held_count = self.held_count - 1;
        self.retiring.push(r as u32);
        self.retired_total = self.retired_total.saturating_add(1);
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_basic_ok);
            reveal(list_matches_state);
            reveal(list_matches_bool);
            let old_state = old(self).state@;
            let old_retiring = old(self).retiring@;
            lemma_count_state_update(old_state, self.high as int, r as int, STATE_HELD, STATE_RETIRING, STATE_HELD);
            assert(vec_distinct_u32(self.retiring@)) by {
                assert forall|i: int, j: int|
                    0 <= i < self.retiring@.len()
                    && 0 <= j < self.retiring@.len()
                    && i != j
                    implies self.retiring@[i] != self.retiring@[j] by {
                    if i == old_retiring.len() {
                        assert(old_retiring[j] as int != r as int);
                    } else if j == old_retiring.len() {
                        assert(old_retiring[i] as int != r as int);
                    } else {
                        assert(old_retiring[i] != old_retiring[j]);
                    }
                };
            };
            assert forall|s: int| 0 <= s < self.high as int && self.state@[s] == STATE_RETIRING implies
                exists|i: int| 0 <= i < self.retiring@.len() && self.retiring@[i] as int == s by {
                if s == r as int {
                    assert(self.retiring@[old_retiring.len() as int] as int == r as int);
                } else {
                    assert(old_state[s] == STATE_RETIRING);
                    let i = choose|i: int| 0 <= i < old_retiring.len() && old_retiring[i] as int == s;
                    assert(self.retiring@[i] as int == s);
                }
            };
            assert forall|i: int| 0 <= i < self.cooling@.len() implies
                (self.cooling@[i] as int) < self.high as int && self.state@[self.cooling@[i] as int] == STATE_COOLING by {
                assert(old_state[self.cooling@[i] as int] == STATE_COOLING);
                assert(self.cooling@[i] as int != r as int);
            };
            assert forall|i: int| 0 <= i < self.free@.len() implies
                (self.free@[i] as int) < self.high as int && self.state@[self.free@[i] as int] == STATE_FREE by {
                assert(old_state[self.free@[i] as int] == STATE_FREE);
                assert(self.free@[i] as int != r as int);
            };
        }
    }

    /// Update per-slot user counts when a part switches from `old_r` to `new_r` (`-1` = none).
    /// Returns `old_r` if detaching it dropped an orphaned slot's user count to 0 and retired it;
    /// otherwise returns `-1`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(retired =>
        requires
            recipe_slots_wf(old(self)),
        ensures
            recipe_slots_wf(final(self)),
            final(self).high == old(self).high,
            retired == -1 || (retired == old_r && 0 <= retired < final(self).high as i32
                && final(self).state@[retired as int] == STATE_RETIRING),
    ))]
    pub fn assign_delta(&mut self, old_r: i32, new_r: i32) -> i32 {
        if old_r == new_r {
            return -1;
        }
        #[cfg(verus_keep_ghost)]
        proof! { reveal(slots_basic_ok); }
        if new_r >= 0 && (new_r as usize) < self.high {
            let nr = new_r as usize;
            if self.state[nr] == STATE_HELD {
                self.users[nr] = self.users[nr].saturating_add(1);
                #[cfg(verus_keep_ghost)]
                proof! {
                    reveal(slots_basic_ok);
                    reveal(list_matches_state);
                    reveal(list_matches_bool);
                }
            }
        }
        if old_r >= 0 && (old_r as usize) < self.high {
            let or = old_r as usize;
            if self.state[or] == STATE_HELD {
                let u = self.users[or];
                if u > 0 {
                    let next_u = u - 1;
                    self.users[or] = next_u;
                    if next_u == 0 && self.orphan[or] {
                        self.orphan[or] = false;
                        #[cfg(verus_keep_ghost)]
                        proof! {
                            reveal(slots_basic_ok);
                            reveal(list_matches_state);
                            reveal(list_matches_bool);
                        }
                        self.retire_held_inner(or);
                        return old_r;
                    }
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        reveal(slots_basic_ok);
                        reveal(list_matches_state);
                        reveal(list_matches_bool);
                    }
                }
            }
        }
        -1
    }

    /// Request retiring slot `r` (called by `Forget(ModelDef)` and `ReleaseForCheck`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(outcome =>
        requires
            recipe_slots_wf(old(self)),
        ensures
            recipe_slots_wf(final(self)),
            final(self).high == old(self).high,
            outcome == RETIRE_NOT_HELD || outcome == RETIRE_ORPHANED || outcome == RETIRE_NOW,
            outcome == RETIRE_NOW ==> (r < final(self).high && final(self).state@[r as int] == STATE_RETIRING),
            outcome == RETIRE_ORPHANED ==> (r < final(self).high && final(self).orphan@[r as int] && final(self).users@[r as int] > 0),
    ))]
    pub fn request_retire(&mut self, r: usize) -> u8 {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(slots_basic_ok); }
        if r >= self.high || self.state[r] != STATE_HELD {
            self.double_retire = self.double_retire.saturating_add(1);
            return RETIRE_NOT_HELD;
        }
        if self.users[r] > 0 {
            self.orphan[r] = true;
            self.retired_in_use = self.retired_in_use.saturating_add(1);
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(slots_basic_ok);
                reveal(list_matches_state);
                reveal(list_matches_bool);
            }
            return RETIRE_ORPHANED;
        }
        self.retire_held_inner(r);
        RETIRE_NOW
    }

    /// Retire a dynamic slot `(r, expected_gen)`. Stale generation or non-held slot is ignored
    /// (does NOT bump `double_retire`). Held slot with live users is marked orphan without bumping `retired_in_use`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(outcome =>
        requires
            recipe_slots_wf(old(self)),
        ensures
            recipe_slots_wf(final(self)),
            final(self).high == old(self).high,
            outcome == RETIRE_IGNORED || outcome == RETIRE_ORPHANED || outcome == RETIRE_NOW,
            outcome == RETIRE_NOW ==> (r < final(self).high && final(self).state@[r as int] == STATE_RETIRING),
            outcome == RETIRE_ORPHANED ==> (r < final(self).high && final(self).orphan@[r as int] && final(self).users@[r as int] > 0),
    ))]
    pub fn retire_dynamic(&mut self, r: usize, expected_gen: u32) -> u8 {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(slots_basic_ok); }
        if r >= self.high || self.slot_gen[r] != expected_gen || self.state[r] != STATE_HELD {
            return RETIRE_IGNORED;
        }
        if self.users[r] > 0 {
            self.orphan[r] = true;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(slots_basic_ok);
                reveal(list_matches_state);
                reveal(list_matches_bool);
            }
            return RETIRE_ORPHANED;
        }
        self.retire_held_inner(r);
        RETIRE_NOW
    }

    /// Step 1 of quarantine pump: move every `cooling` slot to `free`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            recipe_slots_wf(old(self)),
        ensures
            recipe_slots_wf(final(self)),
            final(self).high == old(self).high,
            final(self).held_count == old(self).held_count,
            final(self).retiring@ == old(self).retiring@,
            final(self).cooling@.len() == 0,
            final(self).free@ == old(self).free@ + old(self).cooling@,
    ))]
    fn pump_cooling_to_free(&mut self) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_basic_ok);
            reveal(list_matches_state);
            reveal(list_matches_bool);
        }
        let c_len = self.cooling.len();
        let mut ci: usize = 0;
        while ci < c_len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    ci <= c_len,
                    c_len == old(self).cooling@.len(),
                    self.cooling@ == old(self).cooling@,
                    self.retiring@ == old(self).retiring@,
                    self.high == old(self).high,
                    self.cap_override == old(self).cap_override,
                    self.held_count == old(self).held_count,
                    self.orphan@ == old(self).orphan@,
                    self.users@ == old(self).users@,
                    self.slot_gen@ == old(self).slot_gen@,
                    self.range_queued@ == old(self).range_queued@,
                    self.range_wait@ == old(self).range_wait@,
                    self.state@.len() == MAX_RECIPES,
                    self.high <= MAX_RECIPES,
                    self.free@ =~= old(self).free@ + old(self).cooling@.subrange(0, ci as int),
                    forall|j: int| 0 <= j < ci as int ==>
                        (old(self).cooling@[j] as int) < self.high as int
                        && self.state@[old(self).cooling@[j] as int] == STATE_FREE,
                    forall|j: int| ci as int <= j < c_len as int ==>
                        (old(self).cooling@[j] as int) < self.high as int
                        && self.state@[old(self).cooling@[j] as int] == STATE_COOLING,
                    forall|s: int| 0 <= s < MAX_RECIPES as int ==> {
                        (forall|j: int| 0 <= j < ci as int ==> old(self).cooling@[j] as int != s)
                            ==> self.state@[s] == old(self).state@[s]
                    },
                    recipe_slots_wf(old(self)),
                ]);
                verus_builtin::decreases(c_len - ci);
            });
            let slot_u32 = self.cooling[ci];
            let slot = slot_u32 as usize;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(list_matches_state);
                assert(slot < self.high);
                assert(old(self).state@[slot as int] == STATE_COOLING);
            }
            self.state[slot] = STATE_FREE;
            self.free.push(slot_u32);
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(list_matches_state);
                assert(self.free@ =~= old(self).free@ + old(self).cooling@.subrange(0, (ci + 1) as int));
                assert forall|j: int| (ci + 1) as int <= j < c_len as int implies
                    self.state@[old(self).cooling@[j] as int] == STATE_COOLING by {
                    assert(old(self).cooling@[j] != old(self).cooling@[ci as int]);
                };
            }
            ci += 1;
        }
        self.cooling.clear();
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_basic_ok);
            reveal(list_matches_state);
            reveal(list_matches_bool);
            let old_state0 = old(self).state@;
            let old_free0 = old(self).free@;
            let old_cooling0 = old(self).cooling@;
            assert(old_cooling0.subrange(0, c_len as int) =~= old_cooling0);
            assert(self.free@ =~= old_free0 + old_cooling0);
            assert(vec_distinct_u32(self.free@)) by {
                assert forall|i: int, j: int|
                    0 <= i < self.free@.len() && 0 <= j < self.free@.len() && i != j
                    implies self.free@[i] != self.free@[j] by {
                    if i < old_free0.len() && j < old_free0.len() {
                        assert(old_free0[i] != old_free0[j]);
                    } else if i >= old_free0.len() && j >= old_free0.len() {
                        assert(old_cooling0[i - old_free0.len()] != old_cooling0[j - old_free0.len()]);
                    } else if i < old_free0.len() && j >= old_free0.len() {
                        assert(old_state0[old_free0[i] as int] == STATE_FREE);
                        assert(old_state0[old_cooling0[j - old_free0.len()] as int] == STATE_COOLING);
                    } else {
                        assert(old_state0[old_free0[j] as int] == STATE_FREE);
                        assert(old_state0[old_cooling0[i - old_free0.len()] as int] == STATE_COOLING);
                    }
                };
            };
            assert forall|s: int| 0 <= s < self.high as int implies self.state@[s] != STATE_COOLING by {
                if old_state0[s] == STATE_COOLING {
                    let j = choose|j: int| 0 <= j < old_cooling0.len() && old_cooling0[j] as int == s;
                    assert(self.state@[s] == STATE_FREE);
                } else {
                    assert forall|j: int| 0 <= j < old_cooling0.len() implies old_cooling0[j] as int != s by {
                        assert(old_state0[old_cooling0[j] as int] == STATE_COOLING);
                    };
                    assert(self.state@[s] == old_state0[s]);
                }
            };
            assert forall|i: int| 0 <= i < self.free@.len() implies
                (self.free@[i] as int) < self.high as int && self.state@[self.free@[i] as int] == STATE_FREE by {
                if i < old_free0.len() {
                    let s = old_free0[i] as int;
                    assert(old_state0[s] == STATE_FREE);
                    assert forall|j: int| 0 <= j < old_cooling0.len() implies old_cooling0[j] as int != s by {
                        assert(old_state0[old_cooling0[j] as int] == STATE_COOLING);
                    };
                    assert(self.state@[s] == STATE_FREE);
                } else {
                    assert(self.free@[i] == old_cooling0[i - old_free0.len()]);
                }
            };
            assert forall|s: int| 0 <= s < self.high as int && self.state@[s] == STATE_FREE implies
                exists|i: int| 0 <= i < self.free@.len() && self.free@[i] as int == s by {
                if old_state0[s] == STATE_FREE {
                    let i = choose|i: int| 0 <= i < old_free0.len() && old_free0[i] as int == s;
                    assert(self.free@[i] as int == s);
                } else {
                    assert(old_state0[s] == STATE_COOLING);
                    let j = choose|j: int| 0 <= j < old_cooling0.len() && old_cooling0[j] as int == s;
                    assert(self.free@[old_free0.len() + j] as int == s);
                }
            };
            assert forall|i: int| 0 <= i < self.retiring@.len() implies
                (self.retiring@[i] as int) < self.high as int && self.state@[self.retiring@[i] as int] == STATE_RETIRING by {
                let s = self.retiring@[i] as int;
                assert(old_state0[s] == STATE_RETIRING);
                assert forall|j: int| 0 <= j < old_cooling0.len() implies old_cooling0[j] as int != s by {
                    assert(old_state0[old_cooling0[j] as int] == STATE_COOLING);
                };
                assert(self.state@[s] == STATE_RETIRING);
            };
            assert forall|s: int| 0 <= s < MAX_RECIPES as int implies
                (self.state@[s] == STATE_HELD <==> old_state0[s] == STATE_HELD) by {
                if old_state0[s] == STATE_HELD {
                    assert forall|j: int| 0 <= j < old_cooling0.len() implies old_cooling0[j] as int != s by {
                        assert(old_state0[old_cooling0[j] as int] == STATE_COOLING);
                    };
                    assert(self.state@[s] == STATE_HELD);
                } else if self.state@[s] == STATE_HELD {
                    assert forall|j: int| 0 <= j < old_cooling0.len() implies old_cooling0[j] as int != s by {
                        if old_cooling0[j] as int == s {
                            assert(self.state@[s] == STATE_FREE);
                        }
                    };
                    assert(self.state@[s] == old_state0[s]);
                }
            };
            assert forall|s: int| self.high as int <= s < MAX_RECIPES as int implies
                self.state@[s] == STATE_UNALLOC by {
                assert forall|j: int| 0 <= j < old_cooling0.len() implies old_cooling0[j] as int != s by {
                    assert((old_cooling0[j] as int) < self.high as int);
                };
                assert(self.state@[s] == old_state0[s]);
            };
            lemma_distinct_u32_len_le_count(self.free@, self.state@, self.high as int, STATE_FREE);
            lemma_count_state_bounds(self.state@, self.high as int, STATE_FREE);
            lemma_count_state_tag_equiv(self.state@, old_state0, self.high as int, STATE_HELD);
        }
    }

    /// Step 2 of quarantine pump: move every `retiring` slot into (empty) `cooling`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            recipe_slots_wf(old(self)),
            old(self).cooling@.len() == 0,
        ensures
            recipe_slots_wf(final(self)),
            final(self).high == old(self).high,
            final(self).held_count == old(self).held_count,
            final(self).retiring@.len() == 0,
            final(self).cooling@ == old(self).retiring@,
            final(self).free@ == old(self).free@,
    ))]
    fn pump_retiring_to_cooling(&mut self) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_basic_ok);
            reveal(list_matches_state);
            reveal(list_matches_bool);
        }
        let r_len = self.retiring.len();
        let mut ri: usize = 0;
        while ri < r_len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    ri <= r_len,
                    r_len == old(self).retiring@.len(),
                    self.retiring@ == old(self).retiring@,
                    self.cooling@ =~= old(self).retiring@.subrange(0, ri as int),
                    self.free@ == old(self).free@,
                    self.high == old(self).high,
                    self.cap_override == old(self).cap_override,
                    self.held_count == old(self).held_count,
                    self.orphan@ == old(self).orphan@,
                    self.users@ == old(self).users@,
                    self.slot_gen@ == old(self).slot_gen@,
                    self.range_queued@ == old(self).range_queued@,
                    self.range_wait@ == old(self).range_wait@,
                    self.state@.len() == MAX_RECIPES,
                    self.high <= MAX_RECIPES,
                    forall|j: int| 0 <= j < ri as int ==>
                        (old(self).retiring@[j] as int) < self.high as int
                        && self.state@[old(self).retiring@[j] as int] == STATE_COOLING,
                    forall|j: int| ri as int <= j < r_len as int ==>
                        (old(self).retiring@[j] as int) < self.high as int
                        && self.state@[old(self).retiring@[j] as int] == STATE_RETIRING,
                    forall|s: int| 0 <= s < MAX_RECIPES as int ==> {
                        (forall|j: int| 0 <= j < ri as int ==> old(self).retiring@[j] as int != s)
                            ==> self.state@[s] == old(self).state@[s]
                    },
                    recipe_slots_wf(old(self)),
                    old(self).cooling@.len() == 0,
                ]);
                verus_builtin::decreases(r_len - ri);
            });
            let slot_u32 = self.retiring[ri];
            let slot = slot_u32 as usize;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(list_matches_state);
                assert(slot < self.high);
            }
            self.state[slot] = STATE_COOLING;
            self.cooling.push(slot_u32);
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(list_matches_state);
                assert(self.cooling@ =~= old(self).retiring@.subrange(0, (ri + 1) as int));
                assert forall|j: int| (ri + 1) as int <= j < r_len as int implies
                    self.state@[old(self).retiring@[j] as int] == STATE_RETIRING by {
                    assert(old(self).retiring@[j] != old(self).retiring@[ri as int]);
                };
            }
            ri += 1;
        }
        self.retiring.clear();
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_basic_ok);
            reveal(list_matches_state);
            reveal(list_matches_bool);
            let old_state0 = old(self).state@;
            let old_retiring0 = old(self).retiring@;
            assert(old_retiring0.subrange(0, r_len as int) =~= old_retiring0);
            assert(self.cooling@ =~= old_retiring0);
            assert forall|s: int| 0 <= s < self.high as int implies self.state@[s] != STATE_RETIRING by {
                if old_state0[s] == STATE_RETIRING {
                    let j = choose|j: int| 0 <= j < old_retiring0.len() && old_retiring0[j] as int == s;
                    assert(self.state@[s] == STATE_COOLING);
                } else {
                    assert forall|j: int| 0 <= j < old_retiring0.len() implies old_retiring0[j] as int != s by {
                        assert(old_state0[old_retiring0[j] as int] == STATE_RETIRING);
                    };
                    assert(self.state@[s] == old_state0[s]);
                }
            };
            assert forall|s: int| 0 <= s < self.high as int && self.state@[s] == STATE_COOLING implies
                exists|i: int| 0 <= i < self.cooling@.len() && self.cooling@[i] as int == s by {
                if old_state0[s] == STATE_COOLING {
                    let k = choose|k: int| 0 <= k < old(self).cooling@.len() && old(self).cooling@[k] as int == s;
                    assert(false);
                }
                assert(old_state0[s] == STATE_RETIRING);
                let j = choose|j: int| 0 <= j < old_retiring0.len() && old_retiring0[j] as int == s;
                assert(self.cooling@[j] as int == s);
            };
            assert forall|i: int| 0 <= i < self.free@.len() implies
                (self.free@[i] as int) < self.high as int && self.state@[self.free@[i] as int] == STATE_FREE by {
                let s = self.free@[i] as int;
                assert(old_state0[s] == STATE_FREE);
                assert forall|j: int| 0 <= j < old_retiring0.len() implies old_retiring0[j] as int != s by {
                    assert(old_state0[old_retiring0[j] as int] == STATE_RETIRING);
                };
                assert(self.state@[s] == STATE_FREE);
            };
            assert forall|s: int| 0 <= s < self.high as int && self.state@[s] == STATE_FREE implies
                exists|i: int| 0 <= i < self.free@.len() && self.free@[i] as int == s by {
                assert(old_state0[s] == STATE_FREE);
            };
            assert forall|s: int| 0 <= s < MAX_RECIPES as int implies
                (self.state@[s] == STATE_HELD <==> old_state0[s] == STATE_HELD) by {
                if old_state0[s] == STATE_HELD {
                    assert forall|j: int| 0 <= j < old_retiring0.len() implies old_retiring0[j] as int != s by {
                        assert(old_state0[old_retiring0[j] as int] == STATE_RETIRING);
                    };
                    assert(self.state@[s] == STATE_HELD);
                } else if self.state@[s] == STATE_HELD {
                    assert forall|j: int| 0 <= j < old_retiring0.len() implies old_retiring0[j] as int != s by {
                        if old_retiring0[j] as int == s {
                            assert(self.state@[s] == STATE_COOLING);
                        }
                    };
                    assert(self.state@[s] == old_state0[s]);
                }
            };
            assert forall|s: int| self.high as int <= s < MAX_RECIPES as int implies
                self.state@[s] == STATE_UNALLOC by {
                assert forall|j: int| 0 <= j < old_retiring0.len() implies old_retiring0[j] as int != s by {
                    assert((old_retiring0[j] as int) < self.high as int);
                };
                assert(self.state@[s] == old_state0[s]);
            };
            lemma_count_state_tag_equiv(self.state@, old_state0, self.high as int, STATE_HELD);
        }
    }

    /// Advance the 2-pump quarantine:
    /// - every `cooling` slot moves to `free` (now reusable by `take()`),
    /// - every `retiring` slot moves to `cooling` (still quarantined for one more pump),
    /// - `retiring` becomes empty.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            recipe_slots_wf(old(self)),
        ensures
            recipe_slots_wf(final(self)),
            final(self).high == old(self).high,
            final(self).held_count == old(self).held_count,
            final(self).retiring@.len() == 0,
            final(self).cooling@ == old(self).retiring@,
            final(self).free@ == old(self).free@ + old(self).cooling@,
    ))]
    pub fn pump_quarantine(&mut self) {
        self.pump_cooling_to_free();
        self.pump_retiring_to_cooling();
    }

    /// Enqueue held slot `r` onto `range_wait` if not already queued.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(added =>
        requires
            recipe_slots_wf(old(self)),
        ensures
            recipe_slots_wf(final(self)),
            added ==> (r < final(self).high && final(self).range_queued@[r as int]),
    ))]
    pub fn enqueue_range_wait(&mut self, r: usize) -> bool {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_basic_ok);
            reveal(list_matches_bool);
        }
        if r >= self.high || self.state[r] != STATE_HELD || self.range_queued[r] {
            return false;
        }
        self.range_queued[r] = true;
        self.range_wait.push(r as u32);
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_basic_ok);
            reveal(list_matches_bool);
            let old_wait = old(self).range_wait@;
            let old_queued = old(self).range_queued@;
            assert forall|i: int| 0 <= i < old_wait.len() implies old_wait[i] as int != r as int by {
                assert(old_queued[old_wait[i] as int]);
            };
            assert(vec_distinct_u32(self.range_wait@)) by {
                assert forall|i: int, j: int|
                    0 <= i < self.range_wait@.len()
                    && 0 <= j < self.range_wait@.len()
                    && i != j
                    implies self.range_wait@[i] != self.range_wait@[j] by {
                    if i == old_wait.len() {
                        assert(old_wait[j] as int != r as int);
                    } else if j == old_wait.len() {
                        assert(old_wait[i] as int != r as int);
                    } else {
                        assert(old_wait[i] != old_wait[j]);
                    }
                };
            };
            lemma_distinct_bool_len_le_high(self.range_wait@, self.range_queued@, self.high as int);
            assert forall|s: int| 0 <= s < self.high as int && self.range_queued@[s] implies
                exists|i: int| 0 <= i < self.range_wait@.len() && self.range_wait@[i] as int == s by {
                if s == r as int {
                    assert(self.range_wait@[old_wait.len() as int] as int == r as int);
                } else {
                    assert(old_queued[s]);
                    let i = choose|i: int| 0 <= i < old_wait.len() && old_wait[i] as int == s;
                    assert(self.range_wait@[i] as int == s);
                }
            };
        }
        true
    }

    /// Drain all queued `range_wait` slot indices into `out` (up to `out.len()`) and clear the queue.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(written =>
        requires
            recipe_slots_wf(old(self)),
        ensures
            recipe_slots_wf(final(self)),
            final(self).range_wait@.len() == 0,
            written <= old(out)@.len(),
            written <= old(self).range_wait@.len(),
            forall|i: int| 0 <= i < written as int ==> (final(out)@[i] as usize) < final(self).high,
    ))]
    pub fn drain_range_wait(&mut self, out: &mut [u32]) -> usize {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_basic_ok);
            reveal(list_matches_bool);
        }
        let len = self.range_wait.len();
        let cap = out.len();
        let mut written: usize = 0;
        let mut i: usize = 0;
        while i < len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= len,
                    len == old(self).range_wait@.len(),
                    self.range_wait@ == old(self).range_wait@,
                    written <= i,
                    written <= cap,
                    cap == out@.len(),
                    cap == old(out)@.len(),
                    self.high == old(self).high,
                    self.cap_override == old(self).cap_override,
                    self.held_count == old(self).held_count,
                    self.state@ == old(self).state@,
                    self.orphan@ == old(self).orphan@,
                    self.users@ == old(self).users@,
                    self.slot_gen@ == old(self).slot_gen@,
                    self.retiring@ == old(self).retiring@,
                    self.cooling@ == old(self).cooling@,
                    self.free@ == old(self).free@,
                    self.range_queued@.len() == MAX_RECIPES,
                    self.high <= MAX_RECIPES,
                    recipe_slots_wf(old(self)),
                    forall|j: int| 0 <= j < i as int ==> !self.range_queued@[old(self).range_wait@[j] as int],
                    forall|s: int| 0 <= s < MAX_RECIPES as int ==> {
                        (forall|j: int| 0 <= j < i as int ==> old(self).range_wait@[j] as int != s)
                            ==> self.range_queued@[s] == old(self).range_queued@[s]
                    },
                    forall|k: int| 0 <= k < written as int ==> (out@[k] as usize) < self.high,
                ]);
                verus_builtin::decreases(len - i);
            });
            let r_u32 = self.range_wait[i];
            let r = r_u32 as usize;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(list_matches_bool);
                assert(r < self.high);
            }
            self.range_queued[r] = false;
            if written < cap {
                out[written] = r_u32;
                written += 1;
            }
            i += 1;
        }
        self.range_wait.clear();
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_basic_ok);
            reveal(list_matches_bool);
            let old_wait = old(self).range_wait@;
            assert forall|s: int| 0 <= s < MAX_RECIPES as int implies !self.range_queued@[s] by {
                if old(self).range_queued@[s] {
                    assert(s < self.high as int);
                    let j = choose|j: int| 0 <= j < old_wait.len() && old_wait[j] as int == s;
                    assert(!self.range_queued@[s]);
                } else if self.range_queued@[s] {
                    assert(false);
                }
            };
        }
        written
    }
}

impl Default for RecipeSlots {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarantine_two_pumps_and_orphan_deferral() {
        let mut s = RecipeSlots::new();
        let r0 = s.take();
        assert_eq!(r0, 0);
        assert_eq!(s.gen_of(0), 1);
        assert_eq!(s.count(), 1);

        // Retire while unused -> enters retiring.
        assert_eq!(s.request_retire(0), RETIRE_NOW);
        assert_eq!(s.count(), 0);
        assert!(!s.is_held(0));
        // Double retire rejected & counted.
        assert_eq!(s.request_retire(0), RETIRE_NOT_HELD);
        assert_eq!(s.double_retire(), 1);

        // Pump 1: retiring -> cooling (slot 0 NOT reused yet).
        s.pump_quarantine();
        let r1 = s.take();
        assert_eq!(r1, 1);

        // Pump 2: cooling -> free (slot 0 now reused, gen bumps to 2).
        s.pump_quarantine();
        let r2 = s.take();
        assert_eq!(r2, 0);
        assert_eq!(s.gen_of(0), 2);

        // Assign user to slot 0, then request retire -> orphaned.
        assert_eq!(s.assign_delta(-1, 0), -1);
        assert_eq!(s.users_of(0), 1);
        assert_eq!(s.request_retire(0), RETIRE_ORPHANED);
        assert!(s.is_held(0));
        assert!(s.is_orphan(0));
        assert_eq!(s.retired_in_use(), 1);

        // Pumps while still held by user must not recycle slot 0.
        s.pump_quarantine();
        s.pump_quarantine();
        assert!(s.is_held(0));

        // Detaching last user auto-retires slot 0.
        assert_eq!(s.assign_delta(0, -1), 0);
        assert!(!s.is_held(0));
        assert_eq!(s.users_of(0), 0);
    }

    #[test]
    fn cap_override_and_range_wait_dedup() {
        let mut s = RecipeSlots::new();
        s.set_cap_override(2);
        let a = s.take();
        let b = s.take();
        assert_eq!((a, b), (0, 1));
        assert_eq!(s.take(), -1);
        assert_eq!(s.spilled(), 1);

        assert!(s.enqueue_range_wait(0));
        assert!(!s.enqueue_range_wait(0)); // dedup
        assert!(s.enqueue_range_wait(1));
        assert_eq!(s.range_wait_len(), 2);

        // Retiring slot 0 removes it from range_wait automatically.
        assert_eq!(s.request_retire(0), RETIRE_NOW);
        assert_eq!(s.range_wait_len(), 1);

        let mut buf = [0u32; 4];
        let n = s.drain_range_wait(&mut buf);
        assert_eq!(n, 1);
        assert_eq!(buf[0], 1);
        assert_eq!(s.range_wait_len(), 0);
    }
}
