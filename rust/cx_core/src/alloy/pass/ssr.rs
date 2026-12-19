//! Screen-space reflections' decisions on Vulkan (`cx_alloy::ssr` records the pass; this is what it decides with):
//! the program slots, the target sizes each detail step gives, the single-pass downsampler's dispatch plan, the dry
//! scan's ring and when it is due, and the planar mirror's size. Verus-specified.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The program slots (`cx_alloy::ssr::SLOT_*`, the shim's `RustHost.SsrSlot*`): the downsampler's hi-Z, its
/// half-resolution hi-Z and its colour variant, and the dry scan, all compute; then the trace, the resolve and the
/// temporal stage, reflected full-screen programs. A slot's bit in a `NEED_PROGRAMS` answer is `1 << slot`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_HIZ: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_HIZ_HALF: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_MIP: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_DRY: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_TRACE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_RESOLVE: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_HIST: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOTS: usize = 7;

/// The coarsest detail step (`light.ssrdetail`: 0 full, 1 half, 2 quarter); a ray traces per `1 << shift` block.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SHIFT: i32 = 2;

/// The trace's march steps per detail step: a coarser block marches fewer, longer steps.
pub const STEPS: [f32; 3] = [160.0, 96.0, 48.0];

/// Slots in the dry scan's readback ring: a scan waits for its slot's last answer to land.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRY_SLOTS: i32 = 4;

/// The dry scan's epoch wraps inside 28 bits, so an epoch and a slot share one non-negative `int` callback word.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EPOCH_MASK: i32 = 0x0FFF_FFFF;

/// Levels one downsampler dispatch writes, counting its base: a 32x32 tile folded five times.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPD_LEVELS: i32 = 6;

/// Base-level texels one downsampler group covers per axis.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPD_TILE: i32 = 32;

/// Does the frame want reflections: the colour pass writes the G-buffer the record pair rides, no debug view is
/// up, and `light.ssr` is on.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (gbuf && viz == 0 && knob),
))]
pub fn wanted(gbuf: bool, viz: i32, knob: bool) -> bool {
    gbuf && viz == 0 && knob
}

/// The detail step held to the ones [`STEPS`] has.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r <= MAX_SHIFT,
        (0 <= shift && shift <= MAX_SHIFT) ==> r == shift,
        shift < 0 ==> r == 0,
        shift > MAX_SHIFT ==> r == MAX_SHIFT,
))]
pub fn clamp_shift(shift: i32) -> i32 {
    if shift < 0 {
        0
    } else if shift > MAX_SHIFT {
        MAX_SHIFT
    } else {
        shift
    }
}

/// The side of a trace block at `shift`: `1 << shift` for a held step.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        shift <= 0 ==> r == 1,
        shift == 1 ==> r == 2,
        shift >= 2 ==> r == 4,
))]
pub fn block(shift: i32) -> i32 {
    let s = clamp_shift(shift);
    if s == 0 {
        1
    } else if s == 1 {
        2
    } else {
        4
    }
}

/// The march steps at `shift`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn steps(shift: i32) -> f32 {
    STEPS[clamp_shift(shift) as usize]
}

/// The level the hi-Z and the colour copy start from: the frame's own at full detail, half of it at any coarser.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 0 || r == 1,
        r == 0 <==> shift <= 0,
))]
pub fn base_shift(shift: i32) -> i32 {
    if shift > 0 { 1 } else { 0 }
}

/// A side `at` levels down a chain, floored at 1: `max(side >> at, 1)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 1,
        side >= 1 ==> r <= side,
        (at <= 0 && side >= 1) ==> r == side,
        side <= 1 ==> r == 1,
))]
pub fn side_at(side: i32, at: i32) -> i32 {
    if side <= 1 {
        return 1;
    }
    let mut s = side;
    let mut i = 0;
    while i < at && s > 1 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([1 <= s, s <= side, 0 <= i, i <= at || at <= 0, at <= 0 ==> s == side]);
            verus_builtin::decreases(s);
        });
        s /= 2;
        i += 1;
    }
    s
}

/// Levels down to 1x1 from `w` x `h`, as GL's pyramid counts them: the bit length of the longer side, 1 for none.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r && r <= 32,
        (w <= 1 && h <= 1) ==> r == 1,
))]
pub fn levels(w: i32, h: i32) -> i32 {
    let mut m = if w > h { w } else { h };
    let mut l = 1;
    // an i32 side halves to 1 in at most 30 steps: the bound on l only spares the proof that count
    while m > 1 && l < 32 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([1 <= l, l <= 32, m <= w || m <= h, (w <= 1 && h <= 1) ==> l == 1]);
            verus_builtin::decreases(m);
        });
        m /= 2;
        l += 1;
    }
    l
}

/// One trace side: a texel per `block(shift)` texels of `side`, rounded up; 0 for an empty side.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        side <= 0 ==> r == 0,
        (side > 0 && shift <= 0) ==> r == side,
        (side > 0 && shift == 1) ==> (r > 0 && r * 2 >= side && (r - 1) * 2 < side),
        (side > 0 && shift >= 2) ==> (r > 0 && r * 4 >= side && (r - 1) * 4 < side),
))]
pub fn trace_side(side: i32, shift: i32) -> i32 {
    if side <= 0 {
        return 0;
    }
    let s = clamp_shift(shift);
    if s == 0 {
        side
    } else if s == 1 {
        side / 2 + side % 2
    } else {
        side / 4 + if side % 4 == 0 { 0 } else { 1 }
    }
}

/// The dry scan's workgroups covering `n` texels at a [`dry_group`] side (16, else 8), rounded up; 0 for an empty
/// side.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        n <= 0 ==> r == 0,
        (n > 0 && group == 16) ==> (r > 0 && r * 16 >= n && (r - 1) * 16 < n),
        (n > 0 && group != 16) ==> (r > 0 && r * 8 >= n && (r - 1) * 8 < n),
))]
pub fn dry_groups(n: i32, group: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    if group == 16 {
        n / 16 + if n % 16 == 0 { 0 } else { 1 }
    } else {
        n / 8 + if n % 8 == 0 { 0 } else { 1 }
    }
}

/// The downsampler's workgroups covering `n` base texels, a [`SPD_TILE`] to a group; 0 for an empty side.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        n <= 0 ==> r == 0,
        n > 0 ==> (r > 0 && r * SPD_TILE >= n && (r - 1) * SPD_TILE < n),
))]
pub fn tile_groups(n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    n / SPD_TILE + if n % SPD_TILE == 0 { 0 } else { 1 }
}

/// The dry scan's group side: 16x16 where the device runs 256 invocations a group, else 8x8.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        max_invocations >= 256 ==> r == 16,
        max_invocations < 256 ==> r == 8,
))]
pub fn dry_group(max_invocations: u32) -> i32 {
    if max_invocations >= 256 { 16 } else { 8 }
}

/// Does this frame scan the record pair: while the view shows something to reflect it samples one frame in
/// eight to notice it going dry; once dry (or with no answer yet) every frame, so a newly wet surface shows at once.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (!valid || count == 0 || (if seq < 0 { -(seq as int) } else { seq as int }) % 8 == 0),
))]
pub fn dry_due(valid: bool, count: u32, seq: i32) -> bool {
    // the sequence's magnitude, so a negative one divides as C#'s `seq & 7` saw it
    let m: i64 = if seq < 0 { 0i64 - seq as i64 } else { seq as i64 };
    !valid || count == 0 || m % 8 == 0
}

/// Does the frame skip the trace, resolve and history: the last scan landed and found nothing, and no mirror drew.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (valid && count == 0 && !mirror),
))]
pub fn dry_skip(valid: bool, count: u32, mirror: bool) -> bool {
    valid && count == 0 && !mirror
}

/// Has `light.ssrrough` moved off the cap the last scans counted under: their answers no longer hold.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cap_moved(scanned: f32, cap: f32) -> bool {
    (scanned - cap).abs() > 1e-4
}

/// The next dry epoch, wrapping inside [`EPOCH_MASK`]: an answer from an older one is dropped.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r <= EPOCH_MASK,
        (0 <= epoch && epoch < EPOCH_MASK) ==> r == epoch + 1,
))]
pub fn epoch_next(epoch: i32) -> i32 {
    if epoch < 0 || epoch >= EPOCH_MASK { 0 } else { epoch + 1 }
}

/// The ring slot after `slot`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r < DRY_SLOTS,
        (0 <= slot && slot < DRY_SLOTS - 1) ==> r == slot + 1,
        slot == DRY_SLOTS - 1 ==> r == 0,
))]
pub fn next_slot(slot: i32) -> i32 {
    if slot < 0 || slot >= DRY_SLOTS - 1 { 0 } else { slot + 1 }
}

/// The callback word one scan carries: its epoch over its ring slot, never negative.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        (0 <= epoch && epoch <= EPOCH_MASK && 0 <= slot && slot < DRY_SLOTS) ==> (r / DRY_SLOTS == epoch && r % DRY_SLOTS == slot),
))]
pub fn dry_arg(epoch: i32, slot: i32) -> i32 {
    let e = if epoch < 0 { 0 } else if epoch > EPOCH_MASK { EPOCH_MASK } else { epoch };
    let s = if slot < 0 { 0 } else if slot >= DRY_SLOTS { DRY_SLOTS - 1 } else { slot };
    e * DRY_SLOTS + s
}

/// The ring slot a callback word names.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r < DRY_SLOTS,
        arg >= 0 ==> r == arg % DRY_SLOTS,
))]
pub fn arg_slot(arg: i32) -> i32 {
    if arg < 0 { 0 } else { arg % DRY_SLOTS }
}

/// The epoch a callback word names; -1, which no epoch is, for a word no scan made.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        arg < 0 ==> r == -1,
        arg >= 0 ==> r == arg / DRY_SLOTS,
))]
pub fn arg_epoch(arg: i32) -> i32 {
    if arg < 0 { -1 } else { arg / DRY_SLOTS }
}

/// Levels the downsampler's dispatch starting at level `at` writes, counting its base: up to [`SPD_LEVELS`],
/// never past the chain's last.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (at < levels && levels - at <= SPD_LEVELS) ==> r == levels - at,
        (at < levels && levels - at > SPD_LEVELS) ==> r == SPD_LEVELS,
        at >= levels ==> r == 1,
        1 <= r && r <= SPD_LEVELS,
))]
pub fn spd_count(levels: i32, at: i32) -> i32 {
    let left = levels as i64 - at as i64;
    if left <= 0 {
        1
    } else if left > SPD_LEVELS as i64 {
        SPD_LEVELS
    } else {
        left as i32
    }
}

/// Dispatches a `levels`-level chain takes: each starts at the last level the one before it wrote.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        levels < 1 ==> r == 0,
        (levels >= 1 && levels <= SPD_LEVELS) ==> r == 1,
        levels >= 1 ==> (1 <= r && r <= levels),
))]
pub fn spd_passes(levels: i32) -> i32 {
    if levels < 1 {
        return 0;
    }
    let mut at = 0;
    let mut n = 1;
    while at < levels - SPD_LEVELS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([1 <= levels, 0 <= at, at < levels, at == 0 || at < levels - 1, n == at / 5 + 1, at % 5 == 0]);
            verus_builtin::decreases(levels - at);
        });
        at += SPD_LEVELS - 1;
        n += 1;
    }
    n
}

/// One side of the planar mirror's target: the viewport's over `light.ssrplanarres`, at least 1.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 1,
))]
pub fn planar_side(side: i32, div: i32) -> i32 {
    let d = if div < 1 { 1 } else { div };
    let s = side / d;
    if s < 1 { 1 } else { s }
}

/// The mirror chain's levels: its own down to 1x1, never more than the colour copy's downsampler runs.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <= col_levels, r <= 32,
))]
pub fn planar_levels(w: i32, h: i32, col_levels: i32) -> i32 {
    let l = levels(w, h);
    if l < col_levels { l } else { col_levels }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The C# shim's `SsrLevels`, written as it was.
    fn levels_by_shift(w: i32, h: i32) -> i32 {
        let mut l = 1;
        while (w >> l) > 0 || (h >> l) > 0 {
            l += 1;
        }
        l
    }

    /// The C# shim's `SpdPasses`, written as it was.
    fn passes_by_walk(levels: i32) -> i32 {
        if levels < 1 {
            return 0;
        }
        let (mut at, mut n) = (0, 0);
        loop {
            n += 1;
            at += (SPD_LEVELS).min(levels - at) - 1;
            if at >= levels - 1 {
                return n;
            }
        }
    }

    #[test]
    fn levels_count_the_longer_sides_bits() {
        assert_eq!(levels(1, 1), 1);
        assert_eq!(levels(0, 0), 1);
        assert_eq!(levels(2, 1), 2);
        assert_eq!(levels(1920, 1080), 11);
        assert_eq!(levels(960, 540), 10);
        for (w, h) in [(1, 1), (3, 2), (7, 900), (1024, 1), (1023, 1023), (3840, 2160), (-5, 4), (i32::MAX, 1)] {
            assert_eq!(levels(w, h), levels_by_shift(w, h), "{w}x{h}");
        }
    }

    #[test]
    fn spd_passes_match_the_walk() {
        for l in -1..=40 {
            assert_eq!(spd_passes(l), passes_by_walk(l), "{l}");
        }
        assert_eq!(spd_passes(6), 1);
        assert_eq!(spd_passes(7), 2);
        assert_eq!(spd_passes(11), 2);
        assert_eq!(spd_passes(12), 3);
    }

    #[test]
    fn spd_count_stops_at_the_last_level() {
        assert_eq!(spd_count(11, 0), 6);
        assert_eq!(spd_count(11, 5), 6);
        assert_eq!(spd_count(12, 10), 2);
        assert_eq!(spd_count(1, 0), 1);
    }

    #[test]
    fn sides_halve_and_floor_at_one() {
        for (s, at) in [(1920, 0), (1920, 1), (1921, 1), (5, 3), (1, 4), (0, 0), (-7, 1), (i32::MAX, 31), (i32::MAX, 40)] {
            let want = (s >> at.min(31)).max(1);
            assert_eq!(side_at(s, at), want, "{s} >> {at}");
        }
    }

    #[test]
    fn the_trace_rounds_its_blocks_up() {
        for shift in 0..=2 {
            for side in [1, 2, 3, 1919, 1920, 1921] {
                let blk = 1 << shift;
                assert_eq!(trace_side(side, shift), (side + blk - 1) >> shift, "{side} at {shift}");
            }
        }
        assert_eq!(trace_side(0, 1), 0);
        assert_eq!(trace_side(9, 7), 3);
        assert_eq!(block(-1), 1);
    }

    #[test]
    fn steps_follow_the_detail() {
        assert_eq!(steps(0), 160.0);
        assert_eq!(steps(1), 96.0);
        assert_eq!(steps(2), 48.0);
        assert_eq!(steps(9), 48.0);
        assert_eq!(base_shift(0), 0);
        assert_eq!(base_shift(2), 1);
    }

    #[test]
    fn the_scan_is_due_while_dry_and_one_frame_in_eight_while_wet() {
        assert!(dry_due(false, 5, 3));
        assert!(dry_due(true, 0, 3));
        assert!(!dry_due(true, 1, 3));
        assert!(dry_due(true, 1, 16));
        assert!(dry_due(true, 1, -8));
        assert!(!dry_due(true, 1, -3));
        for seq in -20..20 {
            assert_eq!(dry_due(true, 1, seq), (seq & 7) == 0, "{seq}");
        }
        assert!(dry_skip(true, 0, false));
        assert!(!dry_skip(true, 0, true));
        assert!(!dry_skip(false, 0, false));
    }

    #[test]
    fn the_callback_word_round_trips_and_wraps() {
        for (e, s) in [(0, 0), (1, 3), (EPOCH_MASK, 2), (12345, 1)] {
            let a = dry_arg(e, s);
            assert_eq!(a, (e << 2) | s);
            assert_eq!((arg_epoch(a), arg_slot(a)), (e, s));
        }
        assert_eq!(epoch_next(EPOCH_MASK), 0);
        assert_eq!(epoch_next(7), 8);
        assert_eq!(epoch_next(7), (7 + 1) & 0x0FFF_FFFF);
        assert_eq!(arg_epoch(-1), -1);
        assert_eq!(next_slot(3), 0);
        assert_eq!(next_slot(1), 2);
    }

    #[test]
    fn cap_moves_past_a_tenth_of_a_thousandth() {
        assert!(cap_moved(-1.0, 0.5));
        assert!(!cap_moved(0.5, 0.50005));
        assert!(!cap_moved(f32::NAN, 0.5));
    }

    #[test]
    fn the_mirror_divides_the_viewport() {
        assert_eq!(planar_side(1920, 8), 240);
        assert_eq!(planar_side(5, 8), 1);
        assert_eq!(planar_side(1920, 0), 1920);
        assert_eq!(planar_levels(240, 135, 10), 8);
        assert_eq!(planar_levels(240, 135, 4), 4);
        assert_eq!(dry_group(1024), 16);
        assert_eq!(dry_group(128), 8);
        assert_eq!(dry_groups(1920, 16), 120);
        assert_eq!(dry_groups(1921, 16), 121);
        assert_eq!(dry_groups(9, 8), 2);
        assert_eq!(tile_groups(960), 30);
        assert_eq!(tile_groups(961), 31);
        assert_eq!(tile_groups(0), 0);
        assert!(wanted(true, 0, true) && !wanted(true, 1, true));
    }
}
