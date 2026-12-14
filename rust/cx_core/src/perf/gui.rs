//! Verus-verified GUI/picking hit-check memoization and O(B log B) sweep-and-prune bubble layout.
//!
//! Covers two pure-logic performance kernels:
//! 1. [`HitMemoCache`]: epoch-, modal-, capture-, fresh-, and TTL-gated memoization for
//!    `CGuiMan::GuiObjectHitCheck` and `CClientExoAppInternal::FeedbackHitCheck*`.
//! 2. [`bump_bubbles_sweep_with_scratch`]: overflow-free `i64` sorted-X sweep-and-prune layout
//!    replacing the quadratic scan in `CGuiInGamePopUpBubble::BumpAllBubbles`.

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::multiset::Multiset;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Default hover picking memoization TTL in milliseconds (~30 Hz refresh under stationary cursor).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEFAULT_FEEDBACK_TTL_MS: u64 = 33;

/// Hard upper bound on feedback memoization TTL in milliseconds (`250 ms`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_FEEDBACK_TTL_MS: u64 = 250;

/// Maximum consecutive frames a feedback hit result may be reused before forced refresh.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEFAULT_FEEDBACK_MAX_FRAME_AGE: u64 = 4;

/// Feedback memoization slot selectors.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEEDBACK_MODE_DISPATCH: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEEDBACK_MODE_HOSTILE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEEDBACK_MODE_NON_HOSTILE: u8 = 2;

/// Maximum bubble count processed in one sweep-and-prune pass.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_BUBBLES: usize = 4096;

/// Clamped input coordinate magnitude for bubble anchors (`[-1_000_000, 1_000_000]`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COORD_LIMIT: i32 = 1_000_000;

/// Clamped input dimension magnitude for bubble width/height (`[0, 65_536]`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIM_LIMIT: i32 = 65_536;

/// Maximum horizontal padding added in `s_nChatBubbleMode == 2`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAD_LIMIT: i32 = 1024;

/// Chat bubble mode value that adds 40 px horizontal separation in `BumpAllBubbles`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUBBLE_CHAT_MODE_ALL: i32 = 2;

/// Horizontal separation padding used when `s_nChatBubbleMode == 2`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUBBLE_MODE2_PAD_X: i32 = 40;

/// Maximum single-pair X overlap step: `(DIM_LIMIT + DIM_LIMIT + PAD_LIMIT) / 2`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_STEP_X: i64 = 66_048;

/// Maximum single-pair Y overlap step: `(DIM_LIMIT + DIM_LIMIT) / 2`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_STEP_Y: i64 = 65_536;

/// Strict upper bound on any `i64` coordinate during a full `MAX_BUBBLES` sweep (`< i32::MAX`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUMP_COORD_BOUND: i64 = 300_000_000;

/// Sentinel unconstrained clearance cap (`10^12`, strictly above any possible overlap).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAP_INF: i64 = 1_000_000_000_000;

/// Horizontal sweep-and-prune margin (`2 * MAX_STEP_X`) in doubled-coordinate units.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PRUNE_MARGIN: i64 = 132_096;

/// Lookup key for `CGuiMan::GuiObjectHitCheck` memoization.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GuiHitKey {
    pub x: i32,
    pub y: i32,
    pub filter_mask: i32,
    pub modal_count: i32,
    pub gui_epoch: u64,
    pub mouse_capture: usize,
}

/// Single-entry memoization slot for `CGuiMan::GuiObjectHitCheck`.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GuiHitMemo {
    pub valid: bool,
    pub key: GuiHitKey,
    pub hit_ptr: usize,
}

/// Lookup key for `CClientExoAppInternal::FeedbackHitCheck*` memoization.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FeedbackHitKey {
    pub mouse_x: i32,
    pub mouse_y: i32,
    pub camera_pose_bits: u64,
    pub area_epoch: u64,
    pub extra_arg: i32,
    pub mode: u8,
    pub _pad0: [u8; 3],
}

/// Cached result of a `FeedbackHitCheck*` call (pure integer representation for Verus).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FeedbackHitResult {
    pub verdict: i32,
    pub hit_obj_ptr: usize,
    pub hit_obj_id: u32,
    pub hit_point_bits: [u32; 3],
    pub out_flag: i32,
    pub has_obj: u8,
    pub has_out_flag: u8,
    pub has_point: u8,
    pub _pad0: u8,
}

/// Single-entry TTL-bounded memoization slot for `FeedbackHitCheck*`.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FeedbackHitMemo {
    pub valid: bool,
    pub key: FeedbackHitKey,
    pub result: FeedbackHitResult,
    pub stored_at_ms: u64,
    pub stored_frame_gen: u64,
}

/// Combined GUI + picking memoization cache with independent slots per feedback mode.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct HitMemoCache {
    pub gui: GuiHitMemo,
    pub fb_dispatch: FeedbackHitMemo,
    pub fb_hostile: FeedbackHitMemo,
    pub fb_non_hostile: FeedbackHitMemo,
}

/// Integer-quantized popup bubble rectangle for `bump_bubbles_sweep`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct BubbleRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub active: u8,
    pub moved: u8,
    pub _pad0: [u8; 2],
}

/// Per-bubble placement cursor tracking clearance caps and cumulative displacement in `i64`.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct BubbleCursor {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
    pub moved_x: i64,
    pub moved_y: i64,
    pub cap_neg_x: i64,
    pub cap_pos_x: i64,
    pub cap_neg_y: i64,
    pub cap_pos_y: i64,
    pub moved: bool,
}

/// Reusable scratch buffers for zero-allocation steady-state `bump_bubbles_sweep_with_scratch`.
#[derive(Clone, Debug, Default)]
pub struct BubbleSweepScratch {
    pub active_orig: Vec<usize>,
    pub left_keys: Vec<i64>,
    pub order: Vec<usize>,
    pub merge_tmp: Vec<usize>,
    pub placed_x: Vec<i64>,
    pub placed_y: Vec<i64>,
    pub placed_w: Vec<i64>,
    pub placed_h: Vec<i64>,
    pub prefix_max_right: Vec<i64>,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExGuiHitKey(GuiHitKey);

    #[verifier::external_type_specification]
    pub struct ExGuiHitMemo(GuiHitMemo);

    #[verifier::external_type_specification]
    pub struct ExFeedbackHitKey(FeedbackHitKey);

    #[verifier::external_type_specification]
    pub struct ExFeedbackHitResult(FeedbackHitResult);

    #[verifier::external_type_specification]
    pub struct ExFeedbackHitMemo(FeedbackHitMemo);

    #[verifier::external_type_specification]
    pub struct ExHitMemoCache(HitMemoCache);

    #[verifier::external_type_specification]
    pub struct ExBubbleRect(BubbleRect);

    #[verifier::external_type_specification]
    pub struct ExBubbleCursor(BubbleCursor);

    #[verifier::external_type_specification]
    pub struct ExBubbleSweepScratch(BubbleSweepScratch);

    pub open spec fn spec_gui_key_eq(a: GuiHitKey, b: GuiHitKey) -> bool {
        a.x == b.x
            && a.y == b.y
            && a.filter_mask == b.filter_mask
            && a.modal_count == b.modal_count
            && a.gui_epoch == b.gui_epoch
            && a.mouse_capture == b.mouse_capture
    }

    pub open spec fn spec_fb_key_eq(a: FeedbackHitKey, b: FeedbackHitKey) -> bool {
        a.mouse_x == b.mouse_x
            && a.mouse_y == b.mouse_y
            && a.camera_pose_bits == b.camera_pose_bits
            && a.area_epoch == b.area_epoch
            && a.extra_arg == b.extra_arg
            && a.mode == b.mode
    }

    pub open spec fn spec_clamp_ttl(ttl_ms: u64) -> u64 {
        if ttl_ms > MAX_FEEDBACK_TTL_MS { MAX_FEEDBACK_TTL_MS } else { ttl_ms }
    }

    pub open spec fn spec_fb_slot_of(cache: HitMemoCache, mode: u8) -> FeedbackHitMemo {
        if mode == FEEDBACK_MODE_HOSTILE {
            cache.fb_hostile
        } else if mode == FEEDBACK_MODE_NON_HOSTILE {
            cache.fb_non_hostile
        } else {
            cache.fb_dispatch
        }
    }

    pub open spec fn spec_fb_memo_hit(
        memo: FeedbackHitMemo,
        key: FeedbackHitKey,
        now_ms: u64,
        ttl_ms: u64,
        frame_gen: u64,
        max_frame_age: u64,
    ) -> bool {
        memo.valid
            && ttl_ms > 0u64
            && spec_fb_key_eq(memo.key, key)
            && now_ms >= memo.stored_at_ms
            && now_ms - memo.stored_at_ms <= spec_clamp_ttl(ttl_ms)
            && frame_gen >= memo.stored_frame_gen
            && frame_gen - memo.stored_frame_gen <= max_frame_age
    }

    pub open spec fn spec_canonical_f32_bits(bits: u32) -> u32 {
        if bits == 0x8000_0000u32 { 0u32 } else { bits }
    }

    pub open spec fn spec_mul64(a: u64, b: u64) -> u64 {
        (((a as int) * (b as int)) % ((u64::MAX as int) + 1)) as u64
    }

    pub open spec fn spec_fnv1a_u32(h: u64, word: u32) -> u64 {
        spec_mul64(h ^ (spec_canonical_f32_bits(word) as u64), 0x0000_0100_0000_01B3u64)
    }

    pub open spec fn spec_hash_camera_pose_bits(
        pos_bits: [u32; 3],
        rot_bits: [u32; 4],
        fov_bits: u32,
    ) -> u64 {
        let h0 = 0xCBF2_9CE4_8422_2325u64;
        let h1 = spec_fnv1a_u32(h0, pos_bits[0]);
        let h2 = spec_fnv1a_u32(h1, pos_bits[1]);
        let h3 = spec_fnv1a_u32(h2, pos_bits[2]);
        let h4 = spec_fnv1a_u32(h3, rot_bits[0]);
        let h5 = spec_fnv1a_u32(h4, rot_bits[1]);
        let h6 = spec_fnv1a_u32(h5, rot_bits[2]);
        let h7 = spec_fnv1a_u32(h6, rot_bits[3]);
        spec_fnv1a_u32(h7, fov_bits)
    }

    /// Proves `-0.0f32` (`0x8000_0000`) and `+0.0f32` (`0x0000_0000`) hash identically in every lane.
    pub proof fn lemma_hash_camera_pose_neg_zero_invariant(
        pos_a: [u32; 3],
        rot_a: [u32; 4],
        fov_a: u32,
        pos_b: [u32; 3],
        rot_b: [u32; 4],
        fov_b: u32,
    )
        requires
            forall|i: int| 0 <= i < 3 ==> spec_canonical_f32_bits(pos_a[i]) == spec_canonical_f32_bits(pos_b[i]),
            forall|i: int| 0 <= i < 4 ==> spec_canonical_f32_bits(rot_a[i]) == spec_canonical_f32_bits(rot_b[i]),
            spec_canonical_f32_bits(fov_a) == spec_canonical_f32_bits(fov_b),
        ensures
            spec_hash_camera_pose_bits(pos_a, rot_a, fov_a)
                == spec_hash_camera_pose_bits(pos_b, rot_b, fov_b),
    {
        assert(spec_canonical_f32_bits(pos_a[0]) == spec_canonical_f32_bits(pos_b[0]));
        assert(spec_canonical_f32_bits(pos_a[1]) == spec_canonical_f32_bits(pos_b[1]));
        assert(spec_canonical_f32_bits(pos_a[2]) == spec_canonical_f32_bits(pos_b[2]));
        assert(spec_canonical_f32_bits(rot_a[0]) == spec_canonical_f32_bits(rot_b[0]));
        assert(spec_canonical_f32_bits(rot_a[1]) == spec_canonical_f32_bits(rot_b[1]));
        assert(spec_canonical_f32_bits(rot_a[2]) == spec_canonical_f32_bits(rot_b[2]));
        assert(spec_canonical_f32_bits(rot_a[3]) == spec_canonical_f32_bits(rot_b[3]));
    }

    pub open spec fn spec_bubble_ox(
        cur_x: int,
        cur_w: int,
        other_x: int,
        other_w: int,
        pad_x: int,
    ) -> int {
        let dx = cur_x - other_x;
        let abs_dx = if dx < 0 { -dx } else { dx };
        let half_w = (other_w + cur_w + pad_x) / 2;
        half_w - abs_dx
    }

    pub open spec fn spec_count_moved(bubbles: Seq<BubbleRect>, hi: int) -> int
        decreases if hi > 0 { hi } else { 0 },
    {
        if hi <= 0 {
            0
        } else {
            spec_count_moved(bubbles, hi - 1) + if bubbles[hi - 1].moved != 0u8 { 1int } else { 0int }
        }
    }

    proof fn lemma_count_moved_all_zero(bubbles: Seq<BubbleRect>, hi: int)
        requires
            0 <= hi <= bubbles.len(),
            forall|k: int| 0 <= k < hi ==> bubbles[k].moved == 0u8,
        ensures
            spec_count_moved(bubbles, hi) == 0,
        decreases hi,
    {
        if hi > 0 {
            lemma_count_moved_all_zero(bubbles, hi - 1);
        }
    }

    proof fn lemma_count_moved_update(
        bubbles: Seq<BubbleRect>,
        hi: int,
        pos: int,
        val: BubbleRect,
    )
        requires
            0 <= pos < bubbles.len(),
            0 <= hi <= bubbles.len(),
        ensures
            pos < hi ==> spec_count_moved(bubbles.update(pos, val), hi)
                == spec_count_moved(bubbles, hi)
                    + (if val.moved != 0u8 { 1int } else { 0int })
                    - (if bubbles[pos].moved != 0u8 { 1int } else { 0int }),
            pos >= hi ==> spec_count_moved(bubbles.update(pos, val), hi) == spec_count_moved(bubbles, hi),
        decreases hi,
    {
        if hi > 0 {
            lemma_count_moved_update(bubbles, hi - 1, pos, val);
        }
    }

    pub proof fn lemma_nondecreasing_le(s: Seq<i64>, k: int, q: int)
        requires
            spec_nondecreasing_i64(s),
            0 <= k <= q < s.len(),
        ensures
            s[k] <= s[q],
        decreases q - k,
    {
        if k < q {
            lemma_nondecreasing_le(s, k, q - 1);
        }
    }

    /// Sweep-and-prune soundness theorem: if `prefix_max_right[q] <= cur_left - PRUNE_MARGIN`,
    /// then EVERY previously placed bubble `k <= q` has `ox(cur, k) <= -MAX_STEP_X <= 0`
    /// and therefore CANNOT overlap `cur`.
    pub proof fn lemma_sweep_prune_sound(
        cur_x: int,
        cur_w: int,
        other_x: int,
        other_w: int,
        pad_x: int,
        max_r: int,
    )
        requires
            0 <= cur_w && cur_w <= DIM_LIMIT as int,
            0 <= other_w && other_w <= DIM_LIMIT as int,
            0 <= pad_x && pad_x <= PAD_LIMIT as int,
            max_r >= 2 * other_x + other_w + pad_x,
            max_r <= (2 * cur_x - cur_w - pad_x) - (PRUNE_MARGIN as int),
        ensures
            spec_bubble_ox(cur_x, cur_w, other_x, other_w, pad_x) <= 0,
            spec_bubble_ox(cur_x, cur_w, other_x, other_w, pad_x) <= -(MAX_STEP_X as int),
    {
        let sum_w = other_w + cur_w + pad_x;
        let half_w = sum_w / 2;
        let dx = cur_x - other_x;
        assert(2 * half_w <= sum_w);
        assert(2 * dx >= sum_w + pad_x + (PRUNE_MARGIN as int));
        assert(PRUNE_MARGIN as int == 2 * (MAX_STEP_X as int));
        assert(dx >= 0);
        assert(half_w - dx <= -(MAX_STEP_X as int));
    }

    proof fn lemma_empty_seq_to_multiset()
        ensures
            Seq::<usize>::empty().to_multiset() == Multiset::<usize>::empty(),
    {
        broadcast use vstd::seq_lib::group_to_multiset_ensures;
        assert(Seq::<usize>::empty().len() == 0);
        assert(Seq::<usize>::empty().to_multiset() =~= Multiset::<usize>::empty());
    }

    proof fn lemma_push_to_multiset(s: Seq<usize>, x: usize)
        ensures
            s.push(x).to_multiset() == s.to_multiset().insert(x),
    {
        broadcast use vstd::seq_lib::group_to_multiset_ensures;
        assert(s.push(x).drop_last() =~= s);
        assert(s.push(x).to_multiset() =~= s.to_multiset().insert(x));
    }

    proof fn lemma_subrange_split_multiset(s: Seq<usize>, a: int, b: int, c: int)
        requires
            0 <= a <= b <= c <= s.len(),
        ensures
            s.subrange(a, c).to_multiset()
                == s.subrange(a, b).to_multiset().add(s.subrange(b, c).to_multiset()),
        decreases c - b,
    {
        broadcast use vstd::seq_lib::group_to_multiset_ensures;
        if b == c {
            assert(s.subrange(b, c) =~= Seq::empty());
            lemma_empty_seq_to_multiset();
            assert(s.subrange(a, c) =~= s.subrange(a, b));
            assert(s.subrange(a, b).to_multiset().add(Multiset::empty()) =~= s.subrange(a, b).to_multiset());
        } else {
            lemma_subrange_split_multiset(s, a, b, c - 1);
            let s_ac_prev = s.subrange(a, c - 1);
            let s_bc_prev = s.subrange(b, c - 1);
            let x = s[c - 1];
            assert(s.subrange(a, c) =~= s_ac_prev.push(x));
            assert(s.subrange(b, c) =~= s_bc_prev.push(x));
            lemma_push_to_multiset(s_ac_prev, x);
            lemma_push_to_multiset(s_bc_prev, x);
            assert(
                s.subrange(a, b).to_multiset().add(s_bc_prev.to_multiset()).insert(x)
                    =~= s.subrange(a, b).to_multiset().add(s_bc_prev.to_multiset().insert(x))
            );
        }
    }

    proof fn lemma_merge_step_left_multiset(
        old_dst: Seq<usize>,
        new_dst: Seq<usize>,
        src: Seq<usize>,
        left: int,
        mid: int,
        i: int,
        j: int,
        w: int,
    )
        requires
            0 <= left <= i < mid <= j <= src.len(),
            left <= w < new_dst.len(),
            old_dst.len() == new_dst.len(),
            new_dst == old_dst.update(w, src[i]),
            old_dst.subrange(left, w).to_multiset()
                == src.subrange(left, i).to_multiset().add(src.subrange(mid, j).to_multiset()),
        ensures
            new_dst.subrange(left, w + 1).to_multiset()
                == src.subrange(left, i + 1).to_multiset().add(src.subrange(mid, j).to_multiset()),
    {
        let pick = src[i];
        assert(new_dst.subrange(left, w + 1) =~= old_dst.subrange(left, w).push(pick));
        assert(src.subrange(left, i + 1) =~= src.subrange(left, i).push(pick));
        lemma_push_to_multiset(old_dst.subrange(left, w), pick);
        lemma_push_to_multiset(src.subrange(left, i), pick);
        assert(
            src.subrange(left, i).to_multiset().add(src.subrange(mid, j).to_multiset()).insert(pick)
                =~= src.subrange(left, i).to_multiset().insert(pick).add(src.subrange(mid, j).to_multiset())
        );
    }

    proof fn lemma_merge_step_right_multiset(
        old_dst: Seq<usize>,
        new_dst: Seq<usize>,
        src: Seq<usize>,
        left: int,
        mid: int,
        i: int,
        j: int,
        w: int,
    )
        requires
            0 <= left <= i <= mid <= j < src.len(),
            left <= w < new_dst.len(),
            old_dst.len() == new_dst.len(),
            new_dst == old_dst.update(w, src[j]),
            old_dst.subrange(left, w).to_multiset()
                == src.subrange(left, i).to_multiset().add(src.subrange(mid, j).to_multiset()),
        ensures
            new_dst.subrange(left, w + 1).to_multiset()
                == src.subrange(left, i).to_multiset().add(src.subrange(mid, j + 1).to_multiset()),
    {
        let pick = src[j];
        assert(new_dst.subrange(left, w + 1) =~= old_dst.subrange(left, w).push(pick));
        assert(src.subrange(mid, j + 1) =~= src.subrange(mid, j).push(pick));
        lemma_push_to_multiset(old_dst.subrange(left, w), pick);
        lemma_push_to_multiset(src.subrange(mid, j), pick);
        assert(
            src.subrange(left, i).to_multiset().add(src.subrange(mid, j).to_multiset()).insert(pick)
                =~= src.subrange(left, i).to_multiset().add(src.subrange(mid, j).to_multiset().insert(pick))
        );
    }

    proof fn lemma_seq_elem_in_multiset(s: Seq<usize>, idx: int)
        requires
            0 <= idx < s.len(),
        ensures
            s.to_multiset().count(s[idx]) >= 1,
    {
        lemma_subrange_split_multiset(s, 0, idx, s.len() as int);
        lemma_subrange_split_multiset(s, idx, idx + 1, s.len() as int);
        assert(s.subrange(0, s.len() as int) =~= s);
        assert(s.subrange(idx, idx + 1) =~= Seq::<usize>::empty().push(s[idx]));
        lemma_empty_seq_to_multiset();
        lemma_push_to_multiset(Seq::<usize>::empty(), s[idx]);
        assert(s.subrange(idx, idx + 1).to_multiset().count(s[idx]) == 1);
    }

    proof fn lemma_multiset_count_le_one_distinct(s: Seq<usize>)
        requires
            forall|x: usize| #[trigger] s.to_multiset().count(x) <= 1,
        ensures
            forall|a: int, b: int| #![trigger s[a], s[b]] 0 <= a < b < s.len() ==> s[a] != s[b],
    {
        assert forall|a: int, b: int| #![trigger s[a], s[b]] 0 <= a < b < s.len() implies s[a] != s[b] by {
            if s[a] == s[b] {
                let x = s[a];
                lemma_subrange_split_multiset(s, 0, a + 1, s.len() as int);
                assert(s.subrange(0, s.len() as int) =~= s);
                let left = s.subrange(0, a + 1);
                let right = s.subrange(a + 1, s.len() as int);
                assert(left[a] == x);
                assert(right[b - (a + 1)] == x);
                lemma_seq_elem_in_multiset(left, a);
                lemma_seq_elem_in_multiset(right, b - (a + 1));
                assert(s.to_multiset().count(x) == left.to_multiset().count(x) + right.to_multiset().count(x));
                assert(s.to_multiset().count(x) >= 2);
            }
        }
    }

    pub open spec fn spec_bubble_in_range(b: BubbleRect) -> bool {
        -COORD_LIMIT <= b.x && b.x <= COORD_LIMIT
            && -COORD_LIMIT <= b.y && b.y <= COORD_LIMIT
            && 0 <= b.w && b.w <= DIM_LIMIT
            && 0 <= b.h && b.h <= DIM_LIMIT
    }

    pub open spec fn spec_bubble_output_in_range(b: BubbleRect) -> bool {
        -(BUMP_COORD_BOUND as int) <= (b.x as int) && (b.x as int) <= (BUMP_COORD_BOUND as int)
            && -(BUMP_COORD_BOUND as int) <= (b.y as int) && (b.y as int) <= (BUMP_COORD_BOUND as int)
            && 0 <= b.w && b.w <= DIM_LIMIT
            && 0 <= b.h && b.h <= DIM_LIMIT
    }

    pub open spec fn spec_indices_in_bounds(idxs: Seq<usize>, limit: int) -> bool {
        forall|k: int| 0 <= k < idxs.len() ==> (#[trigger] idxs[k] as int) < limit
    }

    pub open spec fn spec_adj_sorted(idxs: Seq<usize>, keys: Seq<i64>, lo: int, hi: int) -> bool {
        forall|k: int| lo <= k && k + 1 < hi
            ==> keys[#[trigger] idxs[k] as int] <= keys[idxs[k + 1] as int]
    }

    pub open spec fn spec_run_lo(width: int, r: int) -> int {
        r * width
    }

    pub open spec fn spec_run_hi(width: int, r: int, n: int) -> int {
        if (r + 1) * width < n { (r + 1) * width } else { n }
    }

    pub open spec fn spec_run_sorted(idxs: Seq<usize>, keys: Seq<i64>, width: int, r: int) -> bool {
        spec_adj_sorted(idxs, keys, spec_run_lo(width, r), spec_run_hi(width, r, idxs.len() as int))
    }

    pub open spec fn spec_prefix_runs_sorted(idxs: Seq<usize>, keys: Seq<i64>, step: int, run_pair: int) -> bool {
        forall|p: int| 0 <= p < run_pair ==> #[trigger] spec_run_sorted(idxs, keys, step, p)
    }

    pub open spec fn spec_nondecreasing_i64(s: Seq<i64>) -> bool {
        forall|k: int| 0 <= k && k + 1 < s.len() ==> #[trigger] s[k] <= s[k + 1]
    }
}

// ---------------------------------------------------------------------------
// Part 1: Hit-Check Memoization Cache
// ---------------------------------------------------------------------------

/// Canonicalize negative zero (`0x8000_0000`) to positive zero (`0`) before hashing.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_canonical_f32_bits(bits),
        bits == 0x8000_0000u32 ==> r == 0u32,
        bits != 0x8000_0000u32 ==> r == bits,
))]
pub fn canonical_f32_bits(bits: u32) -> u32 {
    if bits == 0x8000_0000u32 { 0u32 } else { bits }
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

/// FNV-1a 64-bit hash of camera pose bit representations (`pos`, `rot`, `view_angle`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_hash_camera_pose_bits(pos_bits, rot_bits, fov_bits),
))]
pub fn hash_camera_pose_bits(pos_bits: [u32; 3], rot_bits: [u32; 4], fov_bits: u32) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325u64;
    let prime: u64 = 0x0000_0100_0000_01B3u64;
    h = mul64_wrap(h ^ (canonical_f32_bits(pos_bits[0]) as u64), prime);
    h = mul64_wrap(h ^ (canonical_f32_bits(pos_bits[1]) as u64), prime);
    h = mul64_wrap(h ^ (canonical_f32_bits(pos_bits[2]) as u64), prime);
    h = mul64_wrap(h ^ (canonical_f32_bits(rot_bits[0]) as u64), prime);
    h = mul64_wrap(h ^ (canonical_f32_bits(rot_bits[1]) as u64), prime);
    h = mul64_wrap(h ^ (canonical_f32_bits(rot_bits[2]) as u64), prime);
    h = mul64_wrap(h ^ (canonical_f32_bits(rot_bits[3]) as u64), prime);
    mul64_wrap(h ^ (canonical_f32_bits(fov_bits) as u64), prime)
}

/// Field-by-field key comparison for [`GuiHitKey`].
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_gui_key_eq(*a, *b),
))]
pub fn gui_hit_key_eq(a: &GuiHitKey, b: &GuiHitKey) -> bool {
    a.x == b.x
        && a.y == b.y
        && a.filter_mask == b.filter_mask
        && a.modal_count == b.modal_count
        && a.gui_epoch == b.gui_epoch
        && a.mouse_capture == b.mouse_capture
}

/// Field-by-field key comparison for [`FeedbackHitKey`].
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_fb_key_eq(*a, *b),
))]
pub fn feedback_hit_key_eq(a: &FeedbackHitKey, b: &FeedbackHitKey) -> bool {
    a.mouse_x == b.mouse_x
        && a.mouse_y == b.mouse_y
        && a.camera_pose_bits == b.camera_pose_bits
        && a.area_epoch == b.area_epoch
        && a.extra_arg == b.extra_arg
        && a.mode == b.mode
}

impl GuiHitKey {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn zeroed() -> Self {
        Self {
            x: 0,
            y: 0,
            filter_mask: 0,
            modal_count: 0,
            gui_epoch: 0,
            mouse_capture: 0,
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !r.valid && r.hit_ptr == 0,
))]
pub fn gui_hit_memo_new() -> GuiHitMemo {
    GuiHitMemo {
        valid: false,
        key: GuiHitKey {
            x: 0,
            y: 0,
            filter_mask: 0,
            modal_count: 0,
            gui_epoch: 0,
            mouse_capture: 0,
        },
        hit_ptr: 0,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !r.valid && r.result.hit_obj_ptr == 0,
))]
pub fn feedback_hit_memo_new() -> FeedbackHitMemo {
    FeedbackHitMemo {
        valid: false,
        key: FeedbackHitKey {
            mouse_x: 0,
            mouse_y: 0,
            camera_pose_bits: 0,
            area_epoch: 0,
            extra_arg: 0,
            mode: 0,
            _pad0: [0, 0, 0],
        },
        result: FeedbackHitResult {
            verdict: 0,
            hit_obj_ptr: 0,
            hit_obj_id: 0,
            hit_point_bits: [0, 0, 0],
            out_flag: 0,
            has_obj: 0,
            has_out_flag: 0,
            has_point: 0,
            _pad0: 0,
        },
        stored_at_ms: 0,
        stored_frame_gen: 0,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !r.gui.valid && !r.fb_dispatch.valid && !r.fb_hostile.valid && !r.fb_non_hostile.valid,
))]
pub fn hit_memo_cache_new() -> HitMemoCache {
    HitMemoCache {
        gui: gui_hit_memo_new(),
        fb_dispatch: feedback_hit_memo_new(),
        fb_hostile: feedback_hit_memo_new(),
        fb_non_hostile: feedback_hit_memo_new(),
    }
}

impl GuiHitMemo {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn empty() -> Self {
        Self {
            valid: false,
            key: GuiHitKey::zeroed(),
            hit_ptr: 0,
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        gui_hit_memo_new()
    }

    /// Look up a cached `GuiObjectHitCheck` result.
    ///
    /// Guarantees:
    /// - `fresh != 0` always misses.
    /// - Key or `gui_epoch` mismatch always misses.
    /// - Cached pointer (null or non-null) must still match live `engine_hit_ptr` (`CGuiMan::hit_object`),
    ///   since vanilla `GuiObjectHitCheck` immediately returns non-null `m_pHitObject` when `fresh == 0`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r.is_some() <==> (
                fresh == 0i32
                && self.valid
                && spec_gui_key_eq(self.key, key)
                && self.hit_ptr == engine_hit_ptr
            ),
            r.is_some() ==> r == Some(self.hit_ptr),
    ))]
    pub fn lookup(&self, key: GuiHitKey, fresh: i32, engine_hit_ptr: usize) -> Option<usize> {
        if fresh != 0 || !self.valid {
            return None;
        }
        if !gui_hit_key_eq(&self.key, &key) {
            return None;
        }
        if self.hit_ptr != engine_hit_ptr {
            return None;
        }
        Some(self.hit_ptr)
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).valid,
            spec_gui_key_eq(final(self).key, key),
            final(self).hit_ptr == hit_ptr,
    ))]
    pub fn store(&mut self, key: GuiHitKey, hit_ptr: usize) {
        self.valid = true;
        self.key = key;
        self.hit_ptr = hit_ptr;
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            !final(self).valid,
            final(self).hit_ptr == 0,
    ))]
    pub fn invalidate(&mut self) {
        self.valid = false;
        self.hit_ptr = 0;
    }
}

impl FeedbackHitKey {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn zeroed() -> Self {
        Self {
            mouse_x: 0,
            mouse_y: 0,
            camera_pose_bits: 0,
            area_epoch: 0,
            extra_arg: 0,
            mode: 0,
            _pad0: [0; 3],
        }
    }
}

impl FeedbackHitResult {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn zeroed() -> Self {
        Self {
            verdict: 0,
            hit_obj_ptr: 0,
            hit_obj_id: 0,
            hit_point_bits: [0; 3],
            out_flag: 0,
            has_obj: 0,
            has_out_flag: 0,
            has_point: 0,
            _pad0: 0,
        }
    }
}

impl FeedbackHitMemo {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn empty() -> Self {
        Self {
            valid: false,
            key: FeedbackHitKey::zeroed(),
            result: FeedbackHitResult::zeroed(),
            stored_at_ms: 0,
            stored_frame_gen: 0,
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        feedback_hit_memo_new()
    }

    /// Look up a cached `FeedbackHitCheck*` result under strict key, epoch, frame-age, and TTL bounds.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r.is_some() <==> spec_fb_memo_hit(*self, key, now_ms, ttl_ms, frame_gen, max_frame_age),
            r.is_some() ==> r == Some(self.result),
    ))]
    pub fn lookup(
        &self,
        key: FeedbackHitKey,
        now_ms: u64,
        ttl_ms: u64,
        frame_gen: u64,
        max_frame_age: u64,
    ) -> Option<FeedbackHitResult> {
        if !self.valid || ttl_ms == 0u64 {
            return None;
        }
        if !feedback_hit_key_eq(&self.key, &key) {
            return None;
        }
        let eff_ttl = if ttl_ms > MAX_FEEDBACK_TTL_MS {
            MAX_FEEDBACK_TTL_MS
        } else {
            ttl_ms
        };
        if now_ms < self.stored_at_ms || now_ms - self.stored_at_ms > eff_ttl {
            return None;
        }
        if frame_gen < self.stored_frame_gen || frame_gen - self.stored_frame_gen > max_frame_age {
            return None;
        }
        Some(self.result)
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).valid,
            spec_fb_key_eq(final(self).key, key),
            final(self).result == result,
            final(self).stored_at_ms == now_ms,
            final(self).stored_frame_gen == frame_gen,
    ))]
    pub fn store(
        &mut self,
        key: FeedbackHitKey,
        result: FeedbackHitResult,
        now_ms: u64,
        frame_gen: u64,
    ) {
        self.valid = true;
        self.key = key;
        self.result = result;
        self.stored_at_ms = now_ms;
        self.stored_frame_gen = frame_gen;
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            !final(self).valid,
            final(self).result.hit_obj_ptr == 0,
    ))]
    pub fn invalidate(&mut self) {
        self.valid = false;
        self.result.hit_obj_ptr = 0;
        self.result.hit_obj_id = 0;
    }
}

impl HitMemoCache {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn empty() -> Self {
        Self {
            gui: GuiHitMemo::empty(),
            fb_dispatch: FeedbackHitMemo::empty(),
            fb_hostile: FeedbackHitMemo::empty(),
            fb_non_hostile: FeedbackHitMemo::empty(),
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        hit_memo_cache_new()
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r.is_some() <==> (
                fresh == 0i32
                && self.gui.valid
                && spec_gui_key_eq(self.gui.key, key)
                && self.gui.hit_ptr == engine_hit_ptr
            ),
            r.is_some() ==> r == Some(self.gui.hit_ptr),
    ))]
    pub fn lookup_gui(&self, key: GuiHitKey, fresh: i32, engine_hit_ptr: usize) -> Option<usize> {
        self.gui.lookup(key, fresh, engine_hit_ptr)
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).gui.valid,
            spec_gui_key_eq(final(self).gui.key, key),
            final(self).gui.hit_ptr == hit_ptr,
            final(self).fb_dispatch == old(self).fb_dispatch,
            final(self).fb_hostile == old(self).fb_hostile,
            final(self).fb_non_hostile == old(self).fb_non_hostile,
    ))]
    pub fn store_gui(&mut self, key: GuiHitKey, hit_ptr: usize) {
        self.gui.store(key, hit_ptr);
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            ({
                let slot = spec_fb_slot_of(*self, key.mode);
                (r.is_some() <==> spec_fb_memo_hit(slot, key, now_ms, ttl_ms, frame_gen, max_frame_age))
                    && (r.is_some() ==> r == Some(slot.result))
            }),
    ))]
    pub fn lookup_feedback(
        &self,
        key: FeedbackHitKey,
        now_ms: u64,
        ttl_ms: u64,
        frame_gen: u64,
        max_frame_age: u64,
    ) -> Option<FeedbackHitResult> {
        if key.mode == FEEDBACK_MODE_HOSTILE {
            self.fb_hostile.lookup(key, now_ms, ttl_ms, frame_gen, max_frame_age)
        } else if key.mode == FEEDBACK_MODE_NON_HOSTILE {
            self.fb_non_hostile.lookup(key, now_ms, ttl_ms, frame_gen, max_frame_age)
        } else {
            self.fb_dispatch.lookup(key, now_ms, ttl_ms, frame_gen, max_frame_age)
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).gui == old(self).gui,
            spec_fb_slot_of(*final(self), key.mode).valid,
            spec_fb_key_eq(spec_fb_slot_of(*final(self), key.mode).key, key),
            spec_fb_slot_of(*final(self), key.mode).result == result,
            spec_fb_slot_of(*final(self), key.mode).stored_at_ms == now_ms,
            spec_fb_slot_of(*final(self), key.mode).stored_frame_gen == frame_gen,
            key.mode == FEEDBACK_MODE_HOSTILE ==> (
                final(self).fb_dispatch == old(self).fb_dispatch
                && final(self).fb_non_hostile == old(self).fb_non_hostile
            ),
            key.mode == FEEDBACK_MODE_NON_HOSTILE ==> (
                final(self).fb_dispatch == old(self).fb_dispatch
                && final(self).fb_hostile == old(self).fb_hostile
            ),
            (key.mode != FEEDBACK_MODE_HOSTILE && key.mode != FEEDBACK_MODE_NON_HOSTILE) ==> (
                final(self).fb_hostile == old(self).fb_hostile
                && final(self).fb_non_hostile == old(self).fb_non_hostile
            ),
    ))]
    pub fn store_feedback(
        &mut self,
        key: FeedbackHitKey,
        result: FeedbackHitResult,
        now_ms: u64,
        frame_gen: u64,
    ) {
        if key.mode == FEEDBACK_MODE_HOSTILE {
            self.fb_hostile.store(key, result, now_ms, frame_gen);
        } else if key.mode == FEEDBACK_MODE_NON_HOSTILE {
            self.fb_non_hostile.store(key, result, now_ms, frame_gen);
        } else {
            self.fb_dispatch.store(key, result, now_ms, frame_gen);
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            !final(self).gui.valid,
            final(self).gui.hit_ptr == 0,
            final(self).fb_dispatch == old(self).fb_dispatch,
            final(self).fb_hostile == old(self).fb_hostile,
            final(self).fb_non_hostile == old(self).fb_non_hostile,
    ))]
    pub fn invalidate_gui(&mut self) {
        self.gui.invalidate();
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).gui == old(self).gui,
            !final(self).fb_dispatch.valid,
            !final(self).fb_hostile.valid,
            !final(self).fb_non_hostile.valid,
    ))]
    pub fn invalidate_feedback(&mut self) {
        self.fb_dispatch.invalidate();
        self.fb_hostile.invalidate();
        self.fb_non_hostile.invalidate();
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            !final(self).gui.valid,
            !final(self).fb_dispatch.valid,
            !final(self).fb_hostile.valid,
            !final(self).fb_non_hostile.valid,
    ))]
    pub fn invalidate_all(&mut self) {
        self.invalidate_gui();
        self.invalidate_feedback();
    }
}

// ---------------------------------------------------------------------------
// Part 2: Sweep-and-Prune Popup Bubble Layout (`BumpAllBubbles`)
// ---------------------------------------------------------------------------

/// Sanitize floating-point engine bubble geometry into an overflow-safe [`BubbleRect`].
///
/// Non-finite or inactive entries yield an inactive zeroed rectangle; finite coordinates and
/// dimensions are clamped to `[-COORD_LIMIT, COORD_LIMIT]` and `[0, DIM_LIMIT]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_bubble_in_range(r),
        r.moved == 0u8,
))]
pub fn bubble_from_f32(x: f32, y: f32, w: f32, h: f32, active: bool) -> BubbleRect {
    if !active || !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() {
        return BubbleRect {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            active: 0,
            moved: 0,
            _pad0: [0, 0],
        };
    }
    let lim_c = COORD_LIMIT as f32;
    let lim_d = DIM_LIMIT as f32;
    let cx = if x < -lim_c {
        -COORD_LIMIT
    } else if x > lim_c {
        COORD_LIMIT
    } else {
        x as i32
    };
    let cy = if y < -lim_c {
        -COORD_LIMIT
    } else if y > lim_c {
        COORD_LIMIT
    } else {
        y as i32
    };
    let cw = if w <= 0.0 {
        0
    } else if w > lim_d {
        DIM_LIMIT
    } else {
        w as i32
    };
    let ch = if h <= 0.0 {
        0
    } else if h > lim_d {
        DIM_LIMIT
    } else {
        h as i32
    };
    BubbleRect {
        x: cx,
        y: cy,
        w: cw,
        h: ch,
        active: 1,
        moved: 0,
        _pad0: [0, 0],
    }
}

/// Horizontal separation padding corresponding to `CGuiInGamePopUpBubble::s_nChatBubbleMode`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r <= PAD_LIMIT,
))]
pub fn bubble_pad_for_mode(chat_bubble_mode: i32) -> i32 {
    if chat_bubble_mode == BUBBLE_CHAT_MODE_ALL {
        BUBBLE_MODE2_PAD_X
    } else {
        0
    }
}

/// Merge two adjacent sorted runs `src[left..mid]` and `src[mid..right]` into `dst[left..right]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        src.len() == old(dst).len(),
        src.len() == keys.len(),
        left <= mid && mid <= right && right <= src.len(),
        spec_indices_in_bounds(src@, keys.len() as int),
        spec_adj_sorted(src@, keys@, left as int, mid as int),
        spec_adj_sorted(src@, keys@, mid as int, right as int),
    ensures
        final(dst).len() == old(dst).len(),
        forall|k: int| 0 <= k < left as int ==> #[trigger] final(dst)@[k] == old(dst)@[k],
        forall|k: int| right as int <= k < final(dst).len() ==> #[trigger] final(dst)@[k] == old(dst)@[k],
        forall|k: int| left as int <= k < right as int ==> (#[trigger] final(dst)@[k] as int) < keys.len(),
        spec_adj_sorted(final(dst)@, keys@, left as int, right as int),
        final(dst)@.subrange(left as int, right as int).to_multiset()
            == src@.subrange(left as int, right as int).to_multiset(),
        old(dst)@.subrange(0, left as int).to_multiset() == src@.subrange(0, left as int).to_multiset()
            ==> final(dst)@.subrange(0, right as int).to_multiset()
                == src@.subrange(0, right as int).to_multiset(),
        forall|step: int, rp: int|
            step >= 1 && rp >= 0 && rp * step <= left as int
                && #[trigger] spec_prefix_runs_sorted(old(dst)@, keys@, step, rp)
            ==> spec_prefix_runs_sorted(final(dst)@, keys@, step, rp),
))]
fn merge_two_runs(
    src: &Vec<usize>,
    dst: &mut Vec<usize>,
    keys: &Vec<i64>,
    left: usize,
    mid: usize,
    right: usize,
) {
    let mut i = left;
    let mut j = mid;
    let mut w = left;

    #[cfg(verus_keep_ghost)]
    proof! {
        assert(dst@.subrange(left as int, left as int) =~= Seq::empty());
        assert(src@.subrange(left as int, left as int) =~= Seq::empty());
        assert(src@.subrange(mid as int, mid as int) =~= Seq::empty());
        lemma_empty_seq_to_multiset();
        assert(Multiset::<usize>::empty().add(Multiset::<usize>::empty()) =~= Multiset::<usize>::empty());
    }

    while w < right {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                left <= i && i <= mid,
                mid <= j && j <= right,
                right <= src.len(),
                src.len() == keys.len(),
                dst.len() == src.len(),
                w == left + (i - left) + (j - mid),
                spec_indices_in_bounds(src@, keys.len() as int),
                spec_adj_sorted(src@, keys@, left as int, mid as int),
                spec_adj_sorted(src@, keys@, mid as int, right as int),
                forall|k: int| 0 <= k < left as int ==> #[trigger] dst@[k] == old(dst)@[k],
                forall|k: int| right as int <= k < dst.len() ==> #[trigger] dst@[k] == old(dst)@[k],
                forall|k: int| left as int <= k < w as int ==> (#[trigger] dst@[k] as int) < keys.len(),
                spec_adj_sorted(dst@, keys@, left as int, w as int),
                (w > left && i < mid) ==> keys@[dst@[(w - 1) as int] as int] <= keys@[src@[i as int] as int],
                (w > left && j < right) ==> keys@[dst@[(w - 1) as int] as int] <= keys@[src@[j as int] as int],
                dst@.subrange(left as int, w as int).to_multiset()
                    == src@.subrange(left as int, i as int).to_multiset()
                        .add(src@.subrange(mid as int, j as int).to_multiset()),
            ]);
            verus_builtin::decreases(right - w);
        });

        let take_left = if i < mid {
            if j < right {
                keys[src[i]] <= keys[src[j]]
            } else {
                true
            }
        } else {
            false
        };

        if take_left {
            let pick = src[i];
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_merge_step_left_multiset(
                    dst@,
                    dst@.update(w as int, pick),
                    src@,
                    left as int,
                    mid as int,
                    i as int,
                    j as int,
                    w as int,
                );
            }
            dst[w] = pick;
            i = i + 1;
        } else {
            let pick = src[j];
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_merge_step_right_multiset(
                    dst@,
                    dst@.update(w as int, pick),
                    src@,
                    left as int,
                    mid as int,
                    i as int,
                    j as int,
                    w as int,
                );
            }
            dst[w] = pick;
            j = j + 1;
        }
        w = w + 1;
    }

    #[cfg(verus_keep_ghost)]
    proof! {
        assert(i == mid && j == right);
        lemma_subrange_split_multiset(src@, left as int, mid as int, right as int);
        assert(dst@.subrange(0, left as int) =~= old(dst)@.subrange(0, left as int));
        lemma_subrange_split_multiset(dst@, 0, left as int, right as int);
        lemma_subrange_split_multiset(src@, 0, left as int, right as int);
        assert forall|step: int, rp: int|
            step >= 1 && rp >= 0 && rp * step <= left as int
                && #[trigger] spec_prefix_runs_sorted(old(dst)@, keys@, step, rp)
            implies spec_prefix_runs_sorted(dst@, keys@, step, rp)
        by {
            assert forall|p: int| 0 <= p < rp
                implies #[trigger] spec_run_sorted(dst@, keys@, step, p)
            by {
                assert(0 <= p * step && (p + 1) * step <= rp * step) by (nonlinear_arith)
                    requires 0 <= p, p < rp, step >= 1;
                assert(spec_run_sorted(old(dst)@, keys@, step, p));
                assert forall|k: int| spec_run_lo(step, p) <= k
                    && k + 1 < spec_run_hi(step, p, dst@.len() as int)
                    implies keys@[#[trigger] dst@[k] as int] <= keys@[dst@[k + 1] as int]
                by {
                    assert(0 <= k && k + 1 < left as int);
                    assert(dst@[k] == old(dst)@[k]);
                    assert(dst@[k + 1] == old(dst)@[k + 1]);
                }
            }
        }
    }
}

/// Bottom-up O(m log m) merge sort of `indices` ordered by `keys[indices[k]]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        keys.len() <= MAX_BUBBLES,
        old(indices).len() == keys.len(),
        old(scratch).len() == keys.len(),
        spec_indices_in_bounds(old(indices)@, keys.len() as int),
    ensures
        final(indices).len() == keys.len(),
        final(scratch).len() == keys.len(),
        spec_indices_in_bounds(final(indices)@, keys.len() as int),
        spec_adj_sorted(final(indices)@, keys@, 0, keys.len() as int),
        final(indices)@.to_multiset() == old(indices)@.to_multiset(),
))]
pub fn sort_bubble_indices(keys: &Vec<i64>, indices: &mut Vec<usize>, scratch: &mut Vec<usize>) {
    let n = keys.len();
    if n <= 1 {
        return;
    }

    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|r: int| 0 <= r && r * 1 < n as int
            implies #[trigger] spec_run_sorted(indices@, keys@, 1, r)
        by {
            assert(spec_run_lo(1, r) == r);
            assert(spec_run_hi(1, r, n as int) == r + 1);
        }
    }

    let mut width: usize = 1;
    while width < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= width && width <= n,
                n == keys.len(),
                n <= MAX_BUBBLES,
                indices.len() == n,
                scratch.len() == n,
                spec_indices_in_bounds(indices@, n as int),
                indices@.to_multiset() == old(indices)@.to_multiset(),
                forall|r: int| 0 <= r && r * (width as int) < n as int
                    ==> #[trigger] spec_run_sorted(indices@, keys@, width as int, r),
            ]);
            verus_builtin::decreases(n - width);
        });

        let step = width + width;
        let mut run_pair: usize = 0;
        let mut left: usize = 0;

        #[cfg(verus_keep_ghost)]
        proof! {
            assert(scratch@.subrange(0, 0) =~= Seq::empty());
            assert(indices@.subrange(0, 0) =~= Seq::empty());
        }

        while left < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    1 <= width && width < n,
                    step == width + width,
                    n == keys.len(),
                    n <= MAX_BUBBLES,
                    indices.len() == n,
                    scratch.len() == n,
                    left <= n,
                    run_pair <= left,
                    left < n ==> (left as int) == (run_pair as int) * (step as int),
                    left == n ==> (run_pair as int) * (step as int) >= n as int,
                    spec_indices_in_bounds(indices@, n as int),
                    indices@.to_multiset() == old(indices)@.to_multiset(),
                    forall|r: int| 0 <= r && r * (width as int) < n as int
                        ==> #[trigger] spec_run_sorted(indices@, keys@, width as int, r),
                    forall|k: int| 0 <= k < left as int ==> (#[trigger] scratch@[k] as int) < n,
                    spec_prefix_runs_sorted(scratch@, keys@, step as int, run_pair as int),
                    scratch@.subrange(0, left as int).to_multiset()
                        == indices@.subrange(0, left as int).to_multiset(),
                ]);
                verus_builtin::decreases(n - left);
            });

            let mid = if n - left > width { left + width } else { n };
            let right = if n - left > step { left + step } else { n };

            #[cfg(verus_keep_ghost)]
            proof! {
                let r0: int = 2 * (run_pair as int);
                let r1: int = r0 + 1;
                assert(r0 * (width as int) == left as int) by (nonlinear_arith)
                    requires (left as int) == (run_pair as int) * (step as int),
                             (step as int) == 2 * (width as int),
                             r0 == 2 * (run_pair as int);
                assert((r0 + 1) * (width as int) == (left as int) + (width as int)) by (nonlinear_arith)
                    requires r0 * (width as int) == left as int;
                assert(spec_run_sorted(indices@, keys@, width as int, r0));
                assert(spec_adj_sorted(indices@, keys@, left as int, mid as int));

                if mid < right {
                    assert(r1 * (width as int) == mid as int) by (nonlinear_arith)
                        requires (left as int) == (run_pair as int) * (step as int),
                                 (step as int) == 2 * (width as int),
                                 r1 == 2 * (run_pair as int) + 1,
                                 (mid as int) == (left as int) + (width as int);
                    assert((r1 + 1) * (width as int) == (left as int) + (step as int)) by (nonlinear_arith)
                        requires r1 * (width as int) == (left as int) + (width as int),
                                 (step as int) == 2 * (width as int);
                    assert(spec_run_sorted(indices@, keys@, width as int, r1));
                    assert(spec_adj_sorted(indices@, keys@, mid as int, right as int));
                }
            }

            merge_two_runs(indices, scratch, keys, left, mid, right);

            #[cfg(verus_keep_ghost)]
            proof! {
                assert((run_pair as int + 1) * (step as int) == (left as int) + (step as int))
                    by (nonlinear_arith)
                    requires (left as int) == (run_pair as int) * (step as int);
                assert(spec_prefix_runs_sorted(scratch@, keys@, step as int, run_pair as int));
                assert(spec_run_sorted(scratch@, keys@, step as int, run_pair as int));
                assert(spec_prefix_runs_sorted(scratch@, keys@, step as int, run_pair as int + 1));
            }

            left = right;
            run_pair = run_pair + 1;
        }

        #[cfg(verus_keep_ghost)]
        proof! {
            assert(scratch@.subrange(0, n as int) =~= scratch@);
            assert(indices@.subrange(0, n as int) =~= indices@);
            assert(scratch@.to_multiset() == old(indices)@.to_multiset());
            assert forall|p: int| 0 <= p && p * (step as int) < n as int
                implies #[trigger] spec_run_sorted(scratch@, keys@, step as int, p)
            by {
                assert(p < run_pair as int) by (nonlinear_arith)
                    requires p * (step as int) < n as int,
                             (run_pair as int) * (step as int) >= n as int,
                             step >= 1;
            }
        }

        // Copy merged runs from `scratch` back to `indices`.
        let mut c: usize = 0;
        while c < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    c <= n,
                    n == keys.len(),
                    indices.len() == n,
                    scratch.len() == n,
                    spec_indices_in_bounds(scratch@, n as int),
                    scratch@.to_multiset() == old(indices)@.to_multiset(),
                    forall|p: int| 0 <= p && p * (step as int) < n as int
                        ==> #[trigger] spec_run_sorted(scratch@, keys@, step as int, p),
                    forall|k: int| 0 <= k < c as int ==> #[trigger] indices@[k] == scratch@[k],
                ]);
                verus_builtin::decreases(n - c);
            });
            indices[c] = scratch[c];
            c = c + 1;
        }

        let next_width = if step < n { step } else { n };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(indices@ =~= scratch@);
            assert forall|p: int| 0 <= p && p * (next_width as int) < n as int
                implies #[trigger] spec_run_sorted(indices@, keys@, next_width as int, p)
            by {
                if step < n {
                    assert(next_width == step);
                    assert(spec_run_sorted(scratch@, keys@, step as int, p));
                } else {
                    assert(p == 0) by (nonlinear_arith)
                        requires 0 <= p, p * (n as int) < n as int, n >= 2;
                    assert(spec_run_sorted(scratch@, keys@, step as int, 0));
                    assert(spec_run_lo(step as int, 0) == 0);
                    assert(spec_run_hi(step as int, 0, n as int) == n as int);
                }
            }
        }
        width = next_width;
    }

    #[cfg(verus_keep_ghost)]
    proof! {
        assert(width == n);
        assert(spec_run_sorted(indices@, keys@, n as int, 0));
        assert(spec_run_lo(n as int, 0) == 0);
        assert(spec_run_hi(n as int, 0, n as int) == n as int);
    }
}

/// Overflow-free `i64` pairwise bubble overlap resolution matching `CGuiInGamePopUpBubble::BumpAllBubbles`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        -BUMP_COORD_BOUND <= cur.x && cur.x <= BUMP_COORD_BOUND,
        -BUMP_COORD_BOUND <= cur.y && cur.y <= BUMP_COORD_BOUND,
        0 <= cur.w && cur.w <= DIM_LIMIT as i64,
        0 <= cur.h && cur.h <= DIM_LIMIT as i64,
        0 <= cur.moved_x && cur.moved_x <= BUMP_COORD_BOUND,
        0 <= cur.moved_y && cur.moved_y <= BUMP_COORD_BOUND,
        -MAX_STEP_X <= cur.cap_neg_x && cur.cap_neg_x <= CAP_INF,
        -MAX_STEP_X <= cur.cap_pos_x && cur.cap_pos_x <= CAP_INF,
        -MAX_STEP_Y <= cur.cap_neg_y && cur.cap_neg_y <= CAP_INF,
        -MAX_STEP_Y <= cur.cap_pos_y && cur.cap_pos_y <= CAP_INF,
        -BUMP_COORD_BOUND <= other_x && other_x <= BUMP_COORD_BOUND,
        -BUMP_COORD_BOUND <= other_y && other_y <= BUMP_COORD_BOUND,
        0 <= other_w && other_w <= DIM_LIMIT as i64,
        0 <= other_h && other_h <= DIM_LIMIT as i64,
        0 <= pad_x && pad_x <= PAD_LIMIT as i64,
    ensures
        r.w == cur.w && r.h == cur.h,
        cur.moved_x <= r.moved_x && r.moved_x <= cur.moved_x + MAX_STEP_X,
        cur.moved_y <= r.moved_y && r.moved_y <= cur.moved_y + MAX_STEP_Y,
        r.x - cur.x <= MAX_STEP_X && cur.x - r.x <= MAX_STEP_X,
        r.y - cur.y <= MAX_STEP_Y && cur.y - r.y <= MAX_STEP_Y,
        -MAX_STEP_X <= r.cap_neg_x && r.cap_neg_x <= CAP_INF,
        -MAX_STEP_X <= r.cap_pos_x && r.cap_pos_x <= CAP_INF,
        -MAX_STEP_Y <= r.cap_neg_y && r.cap_neg_y <= CAP_INF,
        -MAX_STEP_Y <= r.cap_pos_y && r.cap_pos_y <= CAP_INF,
        !r.moved ==> (!cur.moved && r.x == cur.x && r.y == cur.y),
))]
pub fn resolve_bubble_pair_i64(
    cur: BubbleCursor,
    other_x: i64,
    other_y: i64,
    other_w: i64,
    other_h: i64,
    pad_x: i64,
) -> BubbleCursor {
    let mut c = cur;
    let dx = c.x - other_x;
    let abs_dx = if dx < 0 { -dx } else { dx };
    let half_w = (other_w + c.w + pad_x) / 2;
    let ox = half_w - abs_dx;

    let dy = (c.h - other_h) / 2 + (c.y - other_y);
    let abs_dy = if dy < 0 { -dy } else { dy };
    let half_h = (other_h + c.h) / 2;
    let oy = half_h - abs_dy;

    if ox > 0 || oy > 0 {
        let clear_x = -ox;
        if dx < 0 {
            if clear_x < c.cap_pos_x {
                c.cap_pos_x = clear_x;
            }
        } else if clear_x < c.cap_neg_x {
            c.cap_neg_x = clear_x;
        }

        let clear_y = -oy;
        if dy < 0 {
            if clear_y < c.cap_pos_y {
                c.cap_pos_y = clear_y;
            }
        } else if clear_y < c.cap_neg_y {
            c.cap_neg_y = clear_y;
        }
    }

    if ox > 0 && oy > 0 {
        let mut try_x = true;
        let mut try_y = true;
        let mut done = false;
        let mut attempt: usize = 0;

        while attempt < 2 && !done && (try_x || try_y) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    attempt <= 2,
                    c.w == cur.w && c.h == cur.h,
                    -BUMP_COORD_BOUND <= cur.x && cur.x <= BUMP_COORD_BOUND,
                    -BUMP_COORD_BOUND <= cur.y && cur.y <= BUMP_COORD_BOUND,
                    0 <= cur.moved_x && cur.moved_x <= BUMP_COORD_BOUND,
                    0 <= cur.moved_y && cur.moved_y <= BUMP_COORD_BOUND,
                    0 < ox && ox <= MAX_STEP_X,
                    0 < oy && oy <= MAX_STEP_Y,
                    !done ==> (
                        c.x == cur.x && c.y == cur.y
                        && c.moved_x == cur.moved_x && c.moved_y == cur.moved_y
                        && c.moved == cur.moved
                    ),
                    done ==> (
                        c.moved
                        && cur.moved_x <= c.moved_x && c.moved_x <= cur.moved_x + MAX_STEP_X
                        && cur.moved_y <= c.moved_y && c.moved_y <= cur.moved_y + MAX_STEP_Y
                        && c.x - cur.x <= MAX_STEP_X && cur.x - c.x <= MAX_STEP_X
                        && c.y - cur.y <= MAX_STEP_Y && cur.y - c.y <= MAX_STEP_Y
                    ),
                    -MAX_STEP_X <= c.cap_neg_x && c.cap_neg_x <= CAP_INF,
                    -MAX_STEP_X <= c.cap_pos_x && c.cap_pos_x <= CAP_INF,
                    -MAX_STEP_Y <= c.cap_neg_y && c.cap_neg_y <= CAP_INF,
                    -MAX_STEP_Y <= c.cap_pos_y && c.cap_pos_y <= CAP_INF,
                ]);
                verus_builtin::decreases(2 - attempt);
            });

            let prefer_x = try_x && (!try_y || (ox + c.moved_x < oy + c.moved_y));
            if prefer_x {
                if dx < 0 {
                    if ox <= c.cap_neg_x {
                        c.x = c.x - ox;
                        c.moved_x = c.moved_x + ox;
                        c.moved = true;
                        done = true;
                    } else {
                        try_x = false;
                    }
                } else if ox <= c.cap_pos_x {
                    c.x = c.x + ox;
                    c.moved_x = c.moved_x + ox;
                    c.moved = true;
                    done = true;
                } else {
                    try_x = false;
                }
            } else if dy < 0 {
                if oy <= c.cap_neg_y {
                    c.y = c.y - oy;
                    c.moved_y = c.moved_y + oy;
                    c.moved = true;
                    done = true;
                } else {
                    try_y = false;
                }
            } else if oy <= c.cap_pos_y {
                c.y = c.y + oy;
                c.moved_y = c.moved_y + oy;
                c.moved = true;
                done = true;
            } else {
                try_y = false;
            }
            attempt = attempt + 1;
        }
    }

    c
}

/// Sweep-and-prune popup bubble overlap layout using reusable `scratch` buffers.
///
/// Resets `moved = 0` on every bubble, sorts active bubbles in O(B log B) by horizontal left edge,
/// maintains a monotonically non-decreasing `prefix_max_right` envelope for sound early sweep pruning,
/// resolves overlaps in overflow-free `i64` arithmetic, writes updated `(x, y, moved)` back to
/// `bubbles`, and returns the exact number of bubbles moved.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        old(bubbles).len() <= MAX_BUBBLES,
        0 <= pad_x && pad_x <= PAD_LIMIT,
        forall|k: int| 0 <= k < old(bubbles).len() ==> spec_bubble_in_range(#[trigger] old(bubbles)@[k]),
    ensures
        final(bubbles).len() == old(bubbles).len(),
        r <= old(bubbles).len(),
        r as int == spec_count_moved(final(bubbles)@, final(bubbles).len() as int),
        forall|k: int| 0 <= k < final(bubbles).len()
            ==> spec_bubble_output_in_range(#[trigger] final(bubbles)@[k]),
        forall|k: int| 0 <= k < final(bubbles).len() ==> (
            final(bubbles)@[k].w == old(bubbles)@[k].w
            && final(bubbles)@[k].h == old(bubbles)@[k].h
            && final(bubbles)@[k].active == old(bubbles)@[k].active
            && (final(bubbles)@[k].moved == 0u8 || final(bubbles)@[k].moved == 1u8)
        ),
        forall|k: int| 0 <= k < final(bubbles).len() && old(bubbles)@[k].active == 0u8 ==> (
            final(bubbles)@[k].x == old(bubbles)@[k].x
            && final(bubbles)@[k].y == old(bubbles)@[k].y
            && final(bubbles)@[k].moved == 0u8
        ),
        forall|k: int| 0 <= k < final(bubbles).len() && final(bubbles)@[k].moved == 0u8 ==> (
            final(bubbles)@[k].x == old(bubbles)@[k].x
            && final(bubbles)@[k].y == old(bubbles)@[k].y
        ),
        old(bubbles).len() <= 1 ==> (
            r == 0
            && forall|k: int| 0 <= k < final(bubbles).len() ==> (
                final(bubbles)@[k].moved == 0u8
                && final(bubbles)@[k].x == old(bubbles)@[k].x
                && final(bubbles)@[k].y == old(bubbles)@[k].y
            )
        ),
))]
pub fn bump_bubbles_sweep_with_scratch(
    bubbles: &mut Vec<BubbleRect>,
    pad_x: i32,
    scratch: &mut BubbleSweepScratch,
) -> usize {
    let n = bubbles.len();
    scratch.active_orig.clear();
    scratch.left_keys.clear();
    scratch.order.clear();
    scratch.merge_tmp.clear();
    scratch.placed_x.clear();
    scratch.placed_y.clear();
    scratch.placed_w.clear();
    scratch.placed_h.clear();
    scratch.prefix_max_right.clear();

    let pad_x64 = pad_x as i64;
    let mut idx: usize = 0;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(scratch.order@ =~= Seq::empty());
        lemma_empty_seq_to_multiset();
    }
    while idx < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= n,
                n == bubbles.len(),
                n == old(bubbles).len(),
                n <= MAX_BUBBLES,
                pad_x64 == pad_x as i64,
                0 <= pad_x64 && pad_x64 <= PAD_LIMIT as i64,
                scratch.active_orig.len() <= idx,
                scratch.left_keys.len() == scratch.active_orig.len(),
                scratch.order.len() == scratch.active_orig.len(),
                scratch.merge_tmp.len() == scratch.active_orig.len(),
                forall|k: int| 0 <= k < n as int ==> (
                    bubbles@[k].x == old(bubbles)@[k].x
                    && bubbles@[k].y == old(bubbles)@[k].y
                    && bubbles@[k].w == old(bubbles)@[k].w
                    && bubbles@[k].h == old(bubbles)@[k].h
                    && bubbles@[k].active == old(bubbles)@[k].active
                    && spec_bubble_in_range(#[trigger] bubbles@[k])
                ),
                forall|k: int| 0 <= k < idx as int ==> #[trigger] bubbles@[k].moved == 0u8,
                forall|k: int| 0 <= k < scratch.active_orig.len() as int ==> (
                    (#[trigger] scratch.active_orig@[k] as int) < idx as int
                    && old(bubbles)@[scratch.active_orig@[k] as int].active != 0u8
                ),
                forall|a: int, b: int| #![trigger scratch.active_orig@[a], scratch.active_orig@[b]]
                    0 <= a < b < scratch.active_orig.len() as int
                        ==> scratch.active_orig@[a] < scratch.active_orig@[b],
                forall|k: int| 0 <= k < scratch.order.len() as int
                    ==> (#[trigger] scratch.order@[k] as int) < scratch.active_orig.len(),
                forall|v: usize| #[trigger] scratch.order@.to_multiset().count(v)
                    == (if (v as int) < scratch.order@.len() { 1nat } else { 0nat }),
            ]);
            verus_builtin::decreases(n - idx);
        });
        let b = bubbles[idx];
        bubbles[idx] = BubbleRect {
            x: b.x,
            y: b.y,
            w: b.w,
            h: b.h,
            active: b.active,
            moved: 0,
            _pad0: b._pad0,
        };
        if b.active != 0 {
            let m = scratch.active_orig.len();
            let left_key = (b.x as i64) * 2 - (b.w as i64) - pad_x64;
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_push_to_multiset(scratch.order@, m);
            }
            scratch.active_orig.push(idx);
            scratch.left_keys.push(left_key);
            scratch.order.push(m);
            scratch.merge_tmp.push(m);
        }
        idx = idx + 1;
    }

    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_count_moved_all_zero(bubbles@, n as int);
    }

    let m = scratch.active_orig.len();
    if m <= 1 {
        return 0;
    }

    sort_bubble_indices(&scratch.left_keys, &mut scratch.order, &mut scratch.merge_tmp);

    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_multiset_count_le_one_distinct(scratch.order@);
    }

    let mut moved_count: usize = 0;
    let mut p: usize = 0;
    while p < m {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                p <= m,
                m <= n,
                n == bubbles.len(),
                n == old(bubbles).len(),
                n <= MAX_BUBBLES,
                moved_count <= p,
                moved_count as int == spec_count_moved(bubbles@, n as int),
                pad_x64 == pad_x as i64,
                0 <= pad_x64 && pad_x64 <= PAD_LIMIT as i64,
                scratch.active_orig.len() == m,
                scratch.order.len() == m,
                scratch.placed_x.len() == p,
                scratch.placed_y.len() == p,
                scratch.placed_w.len() == p,
                scratch.placed_h.len() == p,
                scratch.prefix_max_right.len() == p,
                spec_indices_in_bounds(scratch.active_orig@, n as int),
                spec_indices_in_bounds(scratch.order@, m as int),
                spec_nondecreasing_i64(scratch.prefix_max_right@),
                forall|k: int| 0 <= k < m as int
                    ==> old(bubbles)@[#[trigger] scratch.active_orig@[k] as int].active != 0u8,
                forall|a: int, b: int| #![trigger scratch.active_orig@[a], scratch.active_orig@[b]]
                    0 <= a < b < m as int ==> scratch.active_orig@[a] < scratch.active_orig@[b],
                forall|a: int, b: int| #![trigger scratch.order@[a], scratch.order@[b]]
                    0 <= a < b < m as int ==> scratch.order@[a] != scratch.order@[b],
                forall|k: int| 0 <= k < n as int ==> (
                    spec_bubble_output_in_range(#[trigger] bubbles@[k])
                    && bubbles@[k].w == old(bubbles)@[k].w
                    && bubbles@[k].h == old(bubbles)@[k].h
                    && bubbles@[k].active == old(bubbles)@[k].active
                    && (bubbles@[k].moved == 0u8 || bubbles@[k].moved == 1u8)
                ),
                forall|k: int| 0 <= k < n as int && old(bubbles)@[k].active == 0u8 ==> (
                    bubbles@[k].x == old(bubbles)@[k].x
                    && bubbles@[k].y == old(bubbles)@[k].y
                    && bubbles@[k].moved == 0u8
                ),
                forall|k: int| 0 <= k < n as int && bubbles@[k].moved == 0u8 ==> (
                    bubbles@[k].x == old(bubbles)@[k].x
                    && bubbles@[k].y == old(bubbles)@[k].y
                ),
                forall|q: int| p as int <= q < m as int ==>
                    bubbles@[scratch.active_orig@[#[trigger] scratch.order@[q] as int] as int].moved == 0u8,
                forall|k: int| 0 <= k < p as int ==> (
                    -BUMP_COORD_BOUND <= #[trigger] scratch.placed_x@[k]
                    && scratch.placed_x@[k] <= BUMP_COORD_BOUND
                    && -BUMP_COORD_BOUND <= scratch.placed_y@[k]
                    && scratch.placed_y@[k] <= BUMP_COORD_BOUND
                    && 0 <= scratch.placed_w@[k] && scratch.placed_w@[k] <= DIM_LIMIT as i64
                    && 0 <= scratch.placed_h@[k] && scratch.placed_h@[k] <= DIM_LIMIT as i64
                    && scratch.prefix_max_right@[k] >= 2 * scratch.placed_x@[k] + scratch.placed_w@[k] + pad_x64
                ),
            ]);
            verus_builtin::decreases(m - p);
        });

        let active_slot = scratch.order[p];
        let orig_idx = scratch.active_orig[active_slot];
        let b = bubbles[orig_idx];
        let orig_x = b.x as i64;
        let orig_y = b.y as i64;
        // Clamp starting anchor if an input slot were ever duplicated in a caller slice.
        let start_x = if orig_x < -(COORD_LIMIT as i64) {
            -(COORD_LIMIT as i64)
        } else if orig_x > (COORD_LIMIT as i64) {
            COORD_LIMIT as i64
        } else {
            orig_x
        };
        let start_y = if orig_y < -(COORD_LIMIT as i64) {
            -(COORD_LIMIT as i64)
        } else if orig_y > (COORD_LIMIT as i64) {
            COORD_LIMIT as i64
        } else {
            orig_y
        };

        let mut cur = BubbleCursor {
            x: start_x,
            y: start_y,
            w: b.w as i64,
            h: b.h as i64,
            moved_x: 0,
            moved_y: 0,
            cap_neg_x: CAP_INF,
            cap_pos_x: CAP_INF,
            cap_neg_y: CAP_INF,
            cap_pos_y: CAP_INF,
            moved: false,
        };

        let mut rem: usize = p;
        let mut pruned = false;
        while rem > 0 && !pruned {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    rem <= p,
                    p < m,
                    m <= MAX_BUBBLES,
                    pad_x64 == pad_x as i64,
                    0 <= pad_x64 && pad_x64 <= PAD_LIMIT as i64,
                    scratch.placed_x.len() == p,
                    scratch.placed_y.len() == p,
                    scratch.placed_w.len() == p,
                    scratch.placed_h.len() == p,
                    scratch.prefix_max_right.len() == p,
                    spec_nondecreasing_i64(scratch.prefix_max_right@),
                    0 <= cur.w && cur.w <= DIM_LIMIT as i64,
                    0 <= cur.h && cur.h <= DIM_LIMIT as i64,
                    0 <= cur.moved_x && (cur.moved_x as int) <= ((p - rem) as int) * (MAX_STEP_X as int),
                    0 <= cur.moved_y && (cur.moved_y as int) <= ((p - rem) as int) * (MAX_STEP_Y as int),
                    -(COORD_LIMIT as int) - ((p - rem) as int) * (MAX_STEP_X as int) <= (cur.x as int),
                    (cur.x as int) <= (COORD_LIMIT as int) + ((p - rem) as int) * (MAX_STEP_X as int),
                    -(COORD_LIMIT as int) - ((p - rem) as int) * (MAX_STEP_Y as int) <= (cur.y as int),
                    (cur.y as int) <= (COORD_LIMIT as int) + ((p - rem) as int) * (MAX_STEP_Y as int),
                    -MAX_STEP_X <= cur.cap_neg_x && cur.cap_neg_x <= CAP_INF,
                    -MAX_STEP_X <= cur.cap_pos_x && cur.cap_pos_x <= CAP_INF,
                    -MAX_STEP_Y <= cur.cap_neg_y && cur.cap_neg_y <= CAP_INF,
                    -MAX_STEP_Y <= cur.cap_pos_y && cur.cap_pos_y <= CAP_INF,
                    forall|k: int| 0 <= k < p as int ==> (
                        -BUMP_COORD_BOUND <= #[trigger] scratch.placed_x@[k]
                        && scratch.placed_x@[k] <= BUMP_COORD_BOUND
                        && -BUMP_COORD_BOUND <= scratch.placed_y@[k]
                        && scratch.placed_y@[k] <= BUMP_COORD_BOUND
                        && 0 <= scratch.placed_w@[k] && scratch.placed_w@[k] <= DIM_LIMIT as i64
                        && 0 <= scratch.placed_h@[k] && scratch.placed_h@[k] <= DIM_LIMIT as i64
                        && scratch.prefix_max_right@[k] >= 2 * scratch.placed_x@[k] + scratch.placed_w@[k] + pad_x64
                    ),
                ]);
                verus_builtin::decreases(rem);
            });

            let q = rem - 1;
            let cur_left = cur.x * 2 - cur.w - pad_x64;
            let max_r = scratch.prefix_max_right[q];
            if max_r <= cur_left - PRUNE_MARGIN {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert forall|k: int| 0 <= k <= q as int
                        implies spec_bubble_ox(
                            cur.x as int,
                            cur.w as int,
                            scratch.placed_x@[k] as int,
                            scratch.placed_w@[k] as int,
                            pad_x64 as int,
                        ) <= 0
                    by {
                        lemma_nondecreasing_le(scratch.prefix_max_right@, k, q as int);
                        assert(scratch.prefix_max_right@[k] <= max_r);
                        lemma_sweep_prune_sound(
                            cur.x as int,
                            cur.w as int,
                            scratch.placed_x@[k] as int,
                            scratch.placed_w@[k] as int,
                            pad_x64 as int,
                            max_r as int,
                        );
                    }
                }
                pruned = true;
            } else {
                cur = resolve_bubble_pair_i64(
                    cur,
                    scratch.placed_x[q],
                    scratch.placed_y[q],
                    scratch.placed_w[q],
                    scratch.placed_h[q],
                    pad_x64,
                );
            }
            rem = q;
        }

        let placed_right = cur.x * 2 + cur.w + pad_x64;
        let new_max_right = if p == 0 {
            placed_right
        } else {
            let prev = scratch.prefix_max_right[p - 1];
            if placed_right > prev { placed_right } else { prev }
        };

        scratch.placed_x.push(cur.x);
        scratch.placed_y.push(cur.y);
        scratch.placed_w.push(cur.w);
        scratch.placed_h.push(cur.h);
        scratch.prefix_max_right.push(new_max_right);

        if cur.moved {
            let updated = BubbleRect {
                x: cur.x as i32,
                y: cur.y as i32,
                w: b.w,
                h: b.h,
                active: b.active,
                moved: 1,
                _pad0: [0, 0],
            };
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(bubbles@[orig_idx as int].moved == 0u8);
                lemma_count_moved_update(bubbles@, n as int, orig_idx as int, updated);
            }
            bubbles[orig_idx] = updated;
            moved_count = moved_count + 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|q: int| (p + 1) as int <= q < m as int
                    implies bubbles@[scratch.active_orig@[#[trigger] scratch.order@[q] as int] as int].moved == 0u8
                by {
                    let s1 = scratch.order@[p as int] as int;
                    let s2 = scratch.order@[q] as int;
                    assert(s1 != s2);
                    if s1 < s2 {
                        assert(scratch.active_orig@[s1] < scratch.active_orig@[s2]);
                    } else {
                        assert(scratch.active_orig@[s2] < scratch.active_orig@[s1]);
                    }
                }
            }
        }

        p = p + 1;
    }

    moved_count
}

/// Convenience wrapper allocating temporary scratch storage for [`bump_bubbles_sweep_with_scratch`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        old(bubbles).len() <= MAX_BUBBLES,
        0 <= pad_x && pad_x <= PAD_LIMIT,
        forall|k: int| 0 <= k < old(bubbles).len() ==> spec_bubble_in_range(#[trigger] old(bubbles)@[k]),
    ensures
        final(bubbles).len() == old(bubbles).len(),
        r <= old(bubbles).len(),
        r as int == spec_count_moved(final(bubbles)@, final(bubbles).len() as int),
        forall|k: int| 0 <= k < final(bubbles).len()
            ==> spec_bubble_output_in_range(#[trigger] final(bubbles)@[k]),
        forall|k: int| 0 <= k < final(bubbles).len() ==> (
            final(bubbles)@[k].w == old(bubbles)@[k].w
            && final(bubbles)@[k].h == old(bubbles)@[k].h
            && final(bubbles)@[k].active == old(bubbles)@[k].active
            && (final(bubbles)@[k].moved == 0u8 || final(bubbles)@[k].moved == 1u8)
        ),
        forall|k: int| 0 <= k < final(bubbles).len() && old(bubbles)@[k].active == 0u8 ==> (
            final(bubbles)@[k].x == old(bubbles)@[k].x
            && final(bubbles)@[k].y == old(bubbles)@[k].y
            && final(bubbles)@[k].moved == 0u8
        ),
        forall|k: int| 0 <= k < final(bubbles).len() && final(bubbles)@[k].moved == 0u8 ==> (
            final(bubbles)@[k].x == old(bubbles)@[k].x
            && final(bubbles)@[k].y == old(bubbles)@[k].y
        ),
))]
pub fn bump_bubbles_sweep(bubbles: &mut Vec<BubbleRect>, pad_x: i32) -> usize {
    let mut scratch = BubbleSweepScratch {
        active_orig: Vec::new(),
        left_keys: Vec::new(),
        order: Vec::new(),
        merge_tmp: Vec::new(),
        placed_x: Vec::new(),
        placed_y: Vec::new(),
        placed_w: Vec::new(),
        placed_h: Vec::new(),
        prefix_max_right: Vec::new(),
    };
    bump_bubbles_sweep_with_scratch(bubbles, pad_x, &mut scratch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn gui_hit_memo_enforces_fresh_epoch_modal_capture_and_engine_ptr() {
        let mut cache = HitMemoCache::new();
        let k1 = GuiHitKey {
            x: 320,
            y: 240,
            filter_mask: 1,
            modal_count: 0,
            gui_epoch: 10,
            mouse_capture: 0,
        };
        assert_eq!(cache.lookup_gui(k1, 0, 0), None);

        // Null miss caches and hits only when live CGuiMan::hit_object() is still null
        // (when engine_hit_ptr != 0, vanilla GuiObjectHitCheck returns engine_hit_ptr immediately).
        cache.store_gui(k1, 0);
        assert_eq!(cache.lookup_gui(k1, 0, 0), Some(0));
        assert_eq!(cache.lookup_gui(k1, 0, 0x1234), None);
        // fresh != 0 ALWAYS misses.
        assert_eq!(cache.lookup_gui(k1, 1, 0), None);
        // Any key field change misses.
        assert_eq!(cache.lookup_gui(GuiHitKey { x: 321, ..k1 }, 0, 0), None);
        assert_eq!(cache.lookup_gui(GuiHitKey { y: 241, ..k1 }, 0, 0), None);
        assert_eq!(cache.lookup_gui(GuiHitKey { filter_mask: 8, ..k1 }, 0, 0), None);
        assert_eq!(cache.lookup_gui(GuiHitKey { modal_count: 1, ..k1 }, 0, 0), None);
        assert_eq!(cache.lookup_gui(GuiHitKey { gui_epoch: 11, ..k1 }, 0, 0), None);
        assert_eq!(cache.lookup_gui(GuiHitKey { mouse_capture: 0x99, ..k1 }, 0, 0), None);

        // Non-null cached pointer must match live CGuiMan::hit_object().
        cache.store_gui(k1, 0xBEEF);
        assert_eq!(cache.lookup_gui(k1, 0, 0xBEEF), Some(0xBEEF));
        assert_eq!(cache.lookup_gui(k1, 0, 0), None);
        assert_eq!(cache.lookup_gui(k1, 0, 0xDEAD), None);
        assert_eq!(cache.lookup_gui(k1, 1, 0xBEEF), None);

        cache.invalidate_gui();
        assert_eq!(cache.lookup_gui(k1, 0, 0xBEEF), None);
    }

    #[test]
    fn feedback_hit_memo_enforces_ttl_frame_age_epoch_and_mode_isolation() {
        let mut cache = HitMemoCache::new();
        let kh = FeedbackHitKey {
            mouse_x: 500,
            mouse_y: 400,
            camera_pose_bits: hash_camera_pose_bits(
                [1.0f32.to_bits(), 2.0f32.to_bits(), 3.0f32.to_bits()],
                [1.0f32.to_bits(), 0.0f32.to_bits(), 0.0f32.to_bits(), 0.0f32.to_bits()],
                45.0f32.to_bits(),
            ),
            area_epoch: 7,
            extra_arg: 0,
            mode: FEEDBACK_MODE_HOSTILE,
            _pad0: [0; 3],
        };
        let kn = FeedbackHitKey {
            mode: FEEDBACK_MODE_NON_HOSTILE,
            ..kh
        };
        let res_h = FeedbackHitResult {
            verdict: 1,
            hit_obj_ptr: 0x1000,
            hit_obj_id: 42,
            hit_point_bits: [1.5f32.to_bits(), 2.5f32.to_bits(), 0.0f32.to_bits()],
            out_flag: 3,
            has_obj: 1,
            has_out_flag: 1,
            has_point: 1,
            _pad0: 0,
        };
        let res_n = FeedbackHitResult {
            verdict: 0,
            hit_obj_ptr: 0,
            hit_obj_id: 0,
            ..res_h
        };

        cache.store_feedback(kh, res_h, 1_000, 10);
        cache.store_feedback(kn, res_n, 1_000, 10);

        // Both modes remain isolated and hit within TTL & frame age.
        assert_eq!(cache.lookup_feedback(kh, 1_033, 33, 14, 4), Some(res_h));
        assert_eq!(cache.lookup_feedback(kn, 1_020, 33, 12, 4), Some(res_n));

        // TTL expired misses.
        assert_eq!(cache.lookup_feedback(kh, 1_034, 33, 10, 4), None);
        // Zero TTL always misses.
        assert_eq!(cache.lookup_feedback(kh, 1_000, 0, 10, 4), None);
        // Hard MAX_FEEDBACK_TTL_MS cap enforced even if caller requests 10_000 ms.
        assert_eq!(cache.lookup_feedback(kh, 1_250, 10_000, 10, 4), Some(res_h));
        assert_eq!(cache.lookup_feedback(kh, 1_251, 10_000, 10, 4), None);
        // Clock rollback misses.
        assert_eq!(cache.lookup_feedback(kh, 999, 33, 10, 4), None);
        // Frame age exceeded or rollback misses.
        assert_eq!(cache.lookup_feedback(kh, 1_010, 33, 15, 4), None);
        assert_eq!(cache.lookup_feedback(kh, 1_010, 33, 9, 4), None);
        // Pose / area / cursor / extra_arg mismatch misses.
        assert_eq!(
            cache.lookup_feedback(FeedbackHitKey { area_epoch: 8, ..kh }, 1_010, 33, 10, 4),
            None
        );
        assert_eq!(
            cache.lookup_feedback(FeedbackHitKey { mouse_x: 501, ..kh }, 1_010, 33, 10, 4),
            None
        );
        assert_eq!(
            cache.lookup_feedback(FeedbackHitKey { extra_arg: 1, ..kh }, 1_010, 33, 10, 4),
            None
        );

        // Negative zero canonicalizes identically to positive zero in camera pose hash.
        assert_eq!(
            hash_camera_pose_bits(
                [(-0.0f32).to_bits(), 0.0f32.to_bits(), 1.0f32.to_bits()],
                [0; 4],
                0
            ),
            hash_camera_pose_bits(
                [0.0f32.to_bits(), (-0.0f32).to_bits(), 1.0f32.to_bits()],
                [0; 4],
                0
            ),
        );

        cache.invalidate_all();
        assert_eq!(cache.lookup_feedback(kh, 1_000, 33, 10, 4), None);
        assert_eq!(cache.lookup_feedback(kn, 1_000, 33, 10, 4), None);
    }

    #[test]
    fn bubble_from_f32_sanitizes_non_finite_and_extreme_values() {
        let nan_b = bubble_from_f32(f32::NAN, 10.0, 100.0, 20.0, true);
        assert_eq!(nan_b.active, 0);

        let inf_b = bubble_from_f32(10.0, f32::INFINITY, 100.0, 20.0, true);
        assert_eq!(inf_b.active, 0);

        let big_b = bubble_from_f32(1e20, -1e20, 1e10, -50.0, true);
        assert_eq!(big_b.active, 1);
        assert_eq!(big_b.x, COORD_LIMIT);
        assert_eq!(big_b.y, -COORD_LIMIT);
        assert_eq!(big_b.w, DIM_LIMIT);
        assert_eq!(big_b.h, 0);
    }

    #[test]
    fn bump_bubbles_sweep_resolves_overlaps_and_leaves_disjoint_untouched() {
        // Empty & single bubble.
        let mut empty: Vec<BubbleRect> = Vec::new();
        assert_eq!(bump_bubbles_sweep(&mut empty, 0), 0);

        let mut single = vec![bubble_from_f32(100.0, 100.0, 80.0, 24.0, true)];
        assert_eq!(bump_bubbles_sweep(&mut single, 40), 0);
        assert_eq!(single[0].moved, 0);

        // Two completely overlapping identical bubbles: second is bumped cleanly without overlap.
        let mut pair = vec![
            bubble_from_f32(200.0, 200.0, 100.0, 30.0, true),
            bubble_from_f32(200.0, 200.0, 100.0, 30.0, true),
        ];
        let moved = bump_bubbles_sweep(&mut pair, 0);
        assert_eq!(moved, 1);
        assert_eq!(pair[0].x, 200);
        assert_eq!(pair[0].y, 200);
        assert_eq!(pair[1].moved, 1);
        // Smaller axis is Y (30 < 100), so bubble 1 moves vertically by 30.
        assert_eq!(pair[1].x, 200);
        assert_eq!(pair[1].y, 230);

        // Two horizontally far-apart bubbles: early sweep prune skips them and moves 0.
        let mut disjoint = vec![
            bubble_from_f32(0.0, 100.0, 80.0, 24.0, true),
            bubble_from_f32(500.0, 100.0, 80.0, 24.0, true),
        ];
        assert_eq!(bump_bubbles_sweep(&mut disjoint, 40), 0);
        assert_eq!(disjoint[0].moved, 0);
        assert_eq!(disjoint[1].moved, 0);
    }

    #[test]
    fn bump_bubbles_sweep_handles_stress_and_extreme_coords_without_overflow() {
        let mut scratch = BubbleSweepScratch::default();

        // Extreme opposite coordinates + max dimensions (would overflow i32 in naive subtraction).
        let mut extreme = vec![
            bubble_from_f32(COORD_LIMIT as f32, COORD_LIMIT as f32, DIM_LIMIT as f32, DIM_LIMIT as f32, true),
            bubble_from_f32(-COORD_LIMIT as f32, -COORD_LIMIT as f32, DIM_LIMIT as f32, DIM_LIMIT as f32, true),
            bubble_from_f32(COORD_LIMIT as f32, COORD_LIMIT as f32, DIM_LIMIT as f32, DIM_LIMIT as f32, true),
        ];
        let moved_ext = bump_bubbles_sweep_with_scratch(&mut extreme, PAD_LIMIT, &mut scratch);
        assert_eq!(moved_ext, 1);

        // Dense cluster of 200 bubbles + inactive entries + reverse-sorted input order.
        let mut cluster = Vec::with_capacity(220);
        for i in 0..200 {
            let x = ((200 - i) * 7 % 90) as f32;
            let y = ((i * 13) % 45) as f32;
            cluster.push(bubble_from_f32(x, y, 64.0, 18.0, true));
            if i % 10 == 0 {
                cluster.push(bubble_from_f32(0.0, 0.0, 64.0, 18.0, false));
            }
        }
        let moved_cluster = bump_bubbles_sweep_with_scratch(&mut cluster, BUBBLE_MODE2_PAD_X, &mut scratch);
        assert!(moved_cluster > 0);
        for b in &cluster {
            if b.active == 0 {
                assert_eq!(b.moved, 0);
            } else {
                assert!(b.x.abs() as i64 <= BUMP_COORD_BOUND);
                assert!(b.y.abs() as i64 <= BUMP_COORD_BOUND);
            }
        }
    }

    #[test]
    fn sort_bubble_indices_produces_nondecreasing_keys_across_sizes() {
        for n in [0usize, 1, 2, 3, 4, 5, 7, 8, 9, 15, 16, 17, 63, 64, 100] {
            let mut keys = Vec::with_capacity(n);
            let mut order = Vec::with_capacity(n);
            let mut tmp = Vec::with_capacity(n);
            let mut x: u64 = 0x1234_5678_9ABC_DEF0 ^ (n as u64);
            for i in 0..n {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                keys.push(((x >> 32) as i32) as i64);
                order.push(i);
                tmp.push(i);
            }
            sort_bubble_indices(&keys, &mut order, &mut tmp);
            for w in order.windows(2) {
                assert!(keys[w[0]] <= keys[w[1]], "unsorted at n={n}");
            }
            let mut seen = vec![false; n];
            for &idx in &order {
                assert!(!seen[idx], "duplicate index {idx} at n={n}");
                seen[idx] = true;
            }
        }
    }

    /// Independent unpruned O(m^2) pairwise oracle over a given placement order,
    /// directly matching `CGuiInGamePopUpBubble::BumpAllBubbles` geometry & cap rules.
    fn unpruned_order_oracle(bubbles: &mut [BubbleRect], order: &[usize], pad_x: i32) -> usize {
        let mut moved_total = 0usize;
        let mut placed: Vec<(i64, i64, i64, i64)> = Vec::new();
        for &orig_idx in order {
            let b = bubbles[orig_idx];
            if b.active == 0 {
                continue;
            }
            let mut x = b.x as i64;
            let mut y = b.y as i64;
            let w = b.w as i64;
            let h = b.h as i64;
            let mut moved_x = 0i64;
            let mut moved_y = 0i64;
            let mut cap_neg_x = CAP_INF;
            let mut cap_pos_x = CAP_INF;
            let mut cap_neg_y = CAP_INF;
            let mut cap_pos_y = CAP_INF;
            let mut moved = false;

            for &(ox0, oy0, ow, oh) in placed.iter().rev() {
                let dx = x - ox0;
                let ox = (ow + w + pad_x as i64) / 2 - dx.abs();
                let dy = (h - oh) / 2 + (y - oy0);
                let oy = (oh + h) / 2 - dy.abs();
                if ox > 0 || oy > 0 {
                    if dx < 0 {
                        cap_pos_x = cap_pos_x.min(-ox);
                    } else {
                        cap_neg_x = cap_neg_x.min(-ox);
                    }
                    if dy < 0 {
                        cap_pos_y = cap_pos_y.min(-oy);
                    } else {
                        cap_neg_y = cap_neg_y.min(-oy);
                    }
                }
                if ox > 0 && oy > 0 {
                    let mut rx = ox;
                    let mut ry = oy;
                    for _ in 0..2 {
                        if rx + moved_x < ry + moved_y {
                            if dx < 0 {
                                if rx <= cap_neg_x {
                                    x -= rx;
                                    moved_x += rx;
                                    moved = true;
                                    break;
                                }
                            } else if rx <= cap_pos_x {
                                x += rx;
                                moved_x += rx;
                                moved = true;
                                break;
                            }
                            rx = CAP_INF;
                        } else {
                            if dy < 0 {
                                if ry <= cap_neg_y {
                                    y -= ry;
                                    moved_y += ry;
                                    moved = true;
                                    break;
                                }
                            } else if ry <= cap_pos_y {
                                y += ry;
                                moved_y += ry;
                                moved = true;
                                break;
                            }
                            ry = CAP_INF;
                        }
                    }
                }
            }
            placed.push((x, y, w, h));
            if moved {
                bubbles[orig_idx].x = x as i32;
                bubbles[orig_idx].y = y as i32;
                bubbles[orig_idx].moved = 1;
                moved_total += 1;
            }
        }
        moved_total
    }

    #[test]
    fn bubble_bottom_alignment_cap_fallback_and_sweep_oracle_parity() {
        // Different heights at same bottom anchor (0, 0):
        // h0 = 20 -> vertical center at +10; h1 = 80 -> vertical center at +40.
        // dy = (80 - 20)/2 + (0 - 0) = +30, half_h = (20 + 80)/2 = 50 -> oy = 50 - 30 = 20!
        // Widths = 200 -> ox = 200 > oy = 20 -> bubble 1 moves +20 in Y (not +50!).
        let mut diff_h = vec![
            bubble_from_f32(100.0, 100.0, 200.0, 20.0, true),
            bubble_from_f32(100.0, 100.0, 200.0, 80.0, true),
        ];
        let moved = bump_bubbles_sweep(&mut diff_h, 0);
        assert_eq!(moved, 1);
        assert_eq!(diff_h[1].x, 100);
        assert_eq!(diff_h[1].y, 120);

        // Cap-blocked axis fallback: a blocker immediately to the left tightens cap_neg_x so
        // an overlap that prefers -X falls back to moving in Y instead of colliding into the blocker.
        let cur = BubbleCursor {
            x: 100,
            y: 100,
            w: 40,
            h: 100,
            moved_x: 0,
            moved_y: 0,
            cap_neg_x: 5, // tighter than ox = 30
            cap_pos_x: CAP_INF,
            cap_neg_y: CAP_INF,
            cap_pos_y: CAP_INF,
            moved: false,
        };
        // other at x=110 (dx = -10 < 0, ox = 40 - 10 = 30, oy = 100): prefers -X (30 < 100),
        // blocked by cap_neg_x = 5 -> falls back to +Y by 100!
        let next = resolve_bubble_pair_i64(cur, 110, 100, 40, 100, 0);
        assert!(next.moved);
        assert_eq!(next.x, 100);
        assert_eq!(next.y, 200);

        // Sweep-and-prune parity against unpruned oracle across close clusters and wide-separated
        // groups (> PRUNE_MARGIN / 2 apart so early pruning activates).
        let mut input = Vec::new();
        let mut rng: u64 = 0xCAFE_BABE_1234_5678;
        for i in 0..80 {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let group = match i % 4 {
                0 => 0i32,
                1 => 500,
                2 => 100_000,
                _ => 250_000,
            };
            let x = (group + ((rng >> 32) as i32).rem_euclid(120)) as f32;
            let y = (((rng >> 16) as i32).rem_euclid(90)) as f32;
            let w = (40 + ((rng >> 8) as i32).rem_euclid(80)) as f32;
            let h = (16 + ((rng >> 4) as i32).rem_euclid(48)) as f32;
            input.push(bubble_from_f32(x, y, w, h, true));
        }
        let mut sweep_out = input.clone();
        let mut scratch = BubbleSweepScratch::default();
        let m_sweep = bump_bubbles_sweep_with_scratch(&mut sweep_out, BUBBLE_MODE2_PAD_X, &mut scratch);

        let sorted_orig: Vec<usize> = scratch.order.iter().map(|&slot| scratch.active_orig[slot]).collect();
        let mut oracle_out = input;
        let m_oracle = unpruned_order_oracle(&mut oracle_out, &sorted_orig, BUBBLE_MODE2_PAD_X);
        assert_eq!(m_sweep, m_oracle);
        assert_eq!(sweep_out, oracle_out);
    }

    #[test]
    fn sort_stability_and_memo_u64_boundaries() {
        // Equal keys preserve ascending original order (merge sort stability).
        let keys = vec![5i64, 1, 5, 1, 5, 1, 5];
        let mut order: Vec<usize> = (0..keys.len()).collect();
        let mut tmp = order.clone();
        sort_bubble_indices(&keys, &mut order, &mut tmp);
        assert_eq!(order, vec![1, 3, 5, 0, 2, 4, 6]);

        // HitMemoCache u64::MAX timestamp and frame_gen boundaries + zero max_frame_age.
        let mut cache = HitMemoCache::new();
        let k = FeedbackHitKey {
            mouse_x: i32::MIN,
            mouse_y: i32::MAX,
            camera_pose_bits: u64::MAX,
            area_epoch: 1,
            extra_arg: -1,
            mode: FEEDBACK_MODE_DISPATCH,
            _pad0: [0; 3],
        };
        let res = FeedbackHitResult {
            verdict: 2,
            has_obj: 1,
            ..FeedbackHitResult::zeroed()
        };
        cache.store_feedback(k, res, u64::MAX - 10, u64::MAX);
        assert_eq!(cache.lookup_feedback(k, u64::MAX, u64::MAX, u64::MAX, 0), Some(res));
        // Wraparound to 0 misses cleanly without underflow.
        assert_eq!(cache.lookup_feedback(k, 0, u64::MAX, u64::MAX, 0), None);
        assert_eq!(cache.lookup_feedback(k, u64::MAX, u64::MAX, 0, 4), None);

        // Mode padding boundaries.
        assert_eq!(bubble_pad_for_mode(BUBBLE_CHAT_MODE_ALL), BUBBLE_MODE2_PAD_X);
        assert_eq!(bubble_pad_for_mode(0), 0);
        assert_eq!(bubble_pad_for_mode(1), 0);
        assert_eq!(bubble_pad_for_mode(i32::MIN), 0);
        assert_eq!(bubble_pad_for_mode(i32::MAX), 0);
    }

    #[test]
    fn stale_moved_flag_reset_on_buffer_reuse() {
        let mut scratch = BubbleSweepScratch::default();

        // 1. Single bubble with pre-set stale `moved: 1` (n == 1 path).
        let mut single = vec![BubbleRect {
            x: 100,
            y: 200,
            w: 80,
            h: 24,
            active: 1,
            moved: 1,
            _pad0: [0; 2],
        }];
        assert_eq!(bump_bubbles_sweep_with_scratch(&mut single, 0, &mut scratch), 0);
        assert_eq!(single[0].moved, 0);
        assert_eq!((single[0].x, single[0].y), (100, 200));

        // 2. Multiple bubbles where only 1 is active (`m == 1` early exit), all pre-set `moved: 1`.
        let mut one_active = vec![
            BubbleRect { x: 10, y: 20, w: 40, h: 16, active: 0, moved: 1, _pad0: [0; 2] },
            BubbleRect { x: 50, y: 60, w: 80, h: 24, active: 1, moved: 1, _pad0: [0; 2] },
            BubbleRect { x: 90, y: 100, w: 40, h: 16, active: 0, moved: 1, _pad0: [0; 2] },
        ];
        assert_eq!(bump_bubbles_sweep_with_scratch(&mut one_active, 40, &mut scratch), 0);
        for b in &one_active {
            assert_eq!(b.moved, 0);
        }
        assert_eq!((one_active[0].x, one_active[0].y), (10, 20));
        assert_eq!((one_active[1].x, one_active[1].y), (50, 60));
        assert_eq!((one_active[2].x, one_active[2].y), (90, 100));

        // 3. Multi-bubble buffer reused across two frames: 2 overlapping + 1 disjoint + 1 inactive,
        //    all pre-set with stale `moved: 1`.
        let mut multi = vec![
            BubbleRect { x: 200, y: 200, w: 100, h: 30, active: 1, moved: 1, _pad0: [0; 2] },
            BubbleRect { x: 200, y: 200, w: 100, h: 30, active: 1, moved: 1, _pad0: [0; 2] },
            BubbleRect { x: 900, y: 200, w: 60, h: 20, active: 1, moved: 1, _pad0: [0; 2] },
            BubbleRect { x: 200, y: 200, w: 100, h: 30, active: 0, moved: 1, _pad0: [0; 2] },
        ];
        let moved = bump_bubbles_sweep_with_scratch(&mut multi, 0, &mut scratch);
        assert_eq!(moved, 1);
        assert_eq!(multi[0].moved, 0);
        assert_eq!(multi[1].moved, 1);
        assert_eq!(multi[2].moved, 0);
        assert_eq!(multi[3].moved, 0);
        assert_eq!((multi[3].x, multi[3].y), (200, 200));

        // Re-running on already-separated buffer must clear `multi[1].moved` back to 0!
        assert_eq!(bump_bubbles_sweep_with_scratch(&mut multi, 0, &mut scratch), 0);
        for b in &multi {
            assert_eq!(b.moved, 0);
        }
    }

    #[test]
    fn dense_200_bubble_oracle_parity_negative_odd_zero_and_all_cap_directions() {
        let mut scratch = BubbleSweepScratch::default();

        // 1. All 4 cap-blocked directions (-X, +X, -Y, +Y) plus double-blocked (both axes capped).
        // (a) -X blocked -> falls back to +Y:
        let c_neg_x = resolve_bubble_pair_i64(
            BubbleCursor {
                x: 100, y: 100, w: 40, h: 100, moved_x: 0, moved_y: 0,
                cap_neg_x: 5, cap_pos_x: CAP_INF, cap_neg_y: CAP_INF, cap_pos_y: CAP_INF,
                moved: false,
            },
            110, 100, 40, 100, 0,
        );
        assert!(c_neg_x.moved);
        assert_eq!((c_neg_x.x, c_neg_x.y), (100, 200));

        // (b) +X blocked (dx > 0, prefers +X since ox=30 < oy=100) -> falls back to +Y:
        let c_pos_x = resolve_bubble_pair_i64(
            BubbleCursor {
                x: 110, y: 100, w: 40, h: 100, moved_x: 0, moved_y: 0,
                cap_neg_x: CAP_INF, cap_pos_x: 5, cap_neg_y: CAP_INF, cap_pos_y: CAP_INF,
                moved: false,
            },
            100, 100, 40, 100, 0,
        );
        assert!(c_pos_x.moved);
        assert_eq!((c_pos_x.x, c_pos_x.y), (110, 200));

        // (c) -Y blocked (dy < 0, prefers -Y since oy=30 < ox=100) -> falls back to +X:
        let c_neg_y = resolve_bubble_pair_i64(
            BubbleCursor {
                x: 100, y: 90, w: 100, h: 40, moved_x: 0, moved_y: 0,
                cap_neg_x: CAP_INF, cap_pos_x: CAP_INF, cap_neg_y: 5, cap_pos_y: CAP_INF,
                moved: false,
            },
            100, 100, 100, 40, 0,
        );
        assert!(c_neg_y.moved);
        assert_eq!((c_neg_y.x, c_neg_y.y), (200, 90));

        // (d) +Y blocked (dy > 0, prefers +Y since oy=30 < ox=100) -> falls back to +X:
        let c_pos_y = resolve_bubble_pair_i64(
            BubbleCursor {
                x: 100, y: 110, w: 100, h: 40, moved_x: 0, moved_y: 0,
                cap_neg_x: CAP_INF, cap_pos_x: CAP_INF, cap_neg_y: CAP_INF, cap_pos_y: 5,
                moved: false,
            },
            100, 100, 100, 40, 0,
        );
        assert!(c_pos_y.moved);
        assert_eq!((c_pos_y.x, c_pos_y.y), (200, 110));

        // (e) Double-blocked (both preferred -X and fallback +Y capped below overlap) -> stays put!
        let c_double = resolve_bubble_pair_i64(
            BubbleCursor {
                x: 100, y: 100, w: 40, h: 100, moved_x: 0, moved_y: 0,
                cap_neg_x: 5, cap_pos_x: 5, cap_neg_y: 5, cap_pos_y: 5,
                moved: false,
            },
            110, 100, 40, 100, 0,
        );
        assert!(!c_double.moved);
        assert_eq!((c_double.x, c_double.y), (100, 100));

        // 2. Differential parity on 200-bubble dense clusters across pad_x in {0, 40, PAD_LIMIT}
        //    with negative coordinates, odd widths/heights, zero-size (w=0/h=0), and inactive entries.
        let count = if cfg!(miri) { 60usize } else { 200usize };
        for &pad_x in &[0i32, BUBBLE_MODE2_PAD_X, PAD_LIMIT] {
            let mut rng: u64 = 0x5EED_CAFE_1122_3344 ^ (pad_x as u64);
            let mut input = Vec::with_capacity(count + 16);
            for i in 0..count {
                rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let cluster_base = match i % 5 {
                    0 => -200_000i32,
                    1 => -120,
                    2 => 0,
                    3 => 150,
                    _ => 200_000,
                };
                let x = cluster_base + ((rng >> 32) as i32).rem_euclid(140) - 70;
                let y = ((rng >> 20) as i32).rem_euclid(100) - 50;
                let (w, h) = match i % 11 {
                    0 => (0, 21),     // zero width, odd height
                    1 => (37, 0),     // odd width, zero height
                    2 => (0, 0),      // zero-size bubble
                    _ => (
                        17 + ((rng >> 8) as i32).rem_euclid(95),
                        11 + ((rng >> 2) as i32).rem_euclid(55),
                    ),
                };
                let active = if i % 13 == 0 { 0u8 } else { 1u8 };
                input.push(BubbleRect {
                    x,
                    y,
                    w,
                    h,
                    active,
                    moved: 1, // pre-polluted to verify reset on every bubble
                    _pad0: [0; 2],
                });
            }

            let mut sweep_out = input.clone();
            let m_sweep = bump_bubbles_sweep_with_scratch(&mut sweep_out, pad_x, &mut scratch);

            let sorted_orig: Vec<usize> = scratch
                .order
                .iter()
                .map(|&slot| scratch.active_orig[slot])
                .collect();
            let mut oracle_out = input;
            for b in &mut oracle_out {
                b.moved = 0;
            }
            let m_oracle = unpruned_order_oracle(&mut oracle_out, &sorted_orig, pad_x);

            assert_eq!(m_sweep, m_oracle, "moved count mismatch for pad_x={pad_x}");
            assert_eq!(sweep_out, oracle_out, "layout mismatch for pad_x={pad_x}");
        }
    }

    #[test]
    fn simultaneous_three_mode_feedback_isolation_and_cross_invalidation() {
        let mut cache = HitMemoCache::new();
        let gui_key = GuiHitKey {
            x: 120,
            y: 340,
            filter_mask: 3,
            modal_count: 0,
            gui_epoch: 5,
            mouse_capture: 0,
        };
        let pose = hash_camera_pose_bits([1, 2, 3], [4, 5, 6, 7], 8);
        let mk_fb_key = |mode: u8| FeedbackHitKey {
            mouse_x: 120,
            mouse_y: 340,
            camera_pose_bits: pose,
            area_epoch: 9,
            extra_arg: 0,
            mode,
            _pad0: [0; 3],
        };
        let mk_res = |verdict: i32, ptr: usize, id: u32| FeedbackHitResult {
            verdict,
            hit_obj_ptr: ptr,
            hit_obj_id: id,
            has_obj: 1,
            ..FeedbackHitResult::zeroed()
        };

        let k_disp = mk_fb_key(FEEDBACK_MODE_DISPATCH);
        let k_host = mk_fb_key(FEEDBACK_MODE_HOSTILE);
        let k_nonh = mk_fb_key(FEEDBACK_MODE_NON_HOSTILE);

        let r_disp = mk_res(1, 0x1110, 101);
        let r_host = mk_res(2, 0x2220, 202);
        let r_nonh = mk_res(3, 0x3330, 303);

        cache.store_gui(gui_key, 0xABCD);
        cache.store_feedback(k_disp, r_disp, 500, 20);
        cache.store_feedback(k_host, r_host, 505, 21);
        cache.store_feedback(k_nonh, r_nonh, 510, 22);

        // All 4 slots simultaneously hit with independent payloads.
        assert_eq!(cache.lookup_gui(gui_key, 0, 0xABCD), Some(0xABCD));
        assert_eq!(cache.lookup_feedback(k_disp, 515, 33, 22, 4), Some(r_disp));
        assert_eq!(cache.lookup_feedback(k_host, 515, 33, 22, 4), Some(r_host));
        assert_eq!(cache.lookup_feedback(k_nonh, 515, 33, 22, 4), Some(r_nonh));

        // Overwriting one feedback mode leaves the other two modes and GUI untouched.
        let r_host2 = mk_res(9, 0x9990, 909);
        cache.store_feedback(k_host, r_host2, 515, 22);
        assert_eq!(cache.lookup_gui(gui_key, 0, 0xABCD), Some(0xABCD));
        assert_eq!(cache.lookup_feedback(k_disp, 515, 33, 22, 4), Some(r_disp));
        assert_eq!(cache.lookup_feedback(k_host, 515, 33, 22, 4), Some(r_host2));
        assert_eq!(cache.lookup_feedback(k_nonh, 515, 33, 22, 4), Some(r_nonh));

        // invalidate_feedback clears all 3 feedback slots while preserving GUI.
        cache.invalidate_feedback();
        assert_eq!(cache.lookup_gui(gui_key, 0, 0xABCD), Some(0xABCD));
        assert_eq!(cache.lookup_feedback(k_disp, 515, 33, 22, 4), None);
        assert_eq!(cache.lookup_feedback(k_host, 515, 33, 22, 4), None);
        assert_eq!(cache.lookup_feedback(k_nonh, 515, 33, 22, 4), None);

        // Re-populate all 3 feedback modes, then invalidate_gui: GUI misses while all 3 feedback modes hit.
        cache.store_feedback(k_disp, r_disp, 600, 30);
        cache.store_feedback(k_host, r_host, 600, 30);
        cache.store_feedback(k_nonh, r_nonh, 600, 30);
        cache.invalidate_gui();
        assert_eq!(cache.lookup_gui(gui_key, 0, 0xABCD), None);
        assert_eq!(cache.lookup_feedback(k_disp, 610, 33, 31, 4), Some(r_disp));
        assert_eq!(cache.lookup_feedback(k_host, 610, 33, 31, 4), Some(r_host));
        assert_eq!(cache.lookup_feedback(k_nonh, 610, 33, 31, 4), Some(r_nonh));
    }
}
