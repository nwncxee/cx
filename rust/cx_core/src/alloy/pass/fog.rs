//! The volumetric fog pass's integer and frame-order decisions (`cx_alloy::fog` records the pass; this is what it
//! decides with): the froxel grid's workgroups, when last frame's volume is this one's history and through which
//! parity, the mode a reader binds the volume in, the readers' state version, and when the pass says it is live.
//! Verus-specified; the medium's float terms live in `super::lighting::fog_lut` and with the recorder.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Invocations per workgroup along x and y (`local_size_x/y` of `cx_vfog_cs` and `cx_vfogsum_cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP_SIDE: i32 = 8;

/// `uVFog.x` where no volume is bound: every reader keeps the area's ramp.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODE_OFF: i32 = 0;
/// `uVFog.x` where the volume IS the fog: the area's ramp is replaced by it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODE_WHOLE: i32 = 1;
/// `uVFog.x` where the volume carries the far rain veil alone, over the ramp the area draws.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODE_VEIL: i32 = 2;

/// Workgroups covering `n` froxels along one side, [`GROUP_SIDE`] to a group; 0 for an empty side. Written without
/// `n + 7`, so a side near `i32::MAX` cannot overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        n <= 0 ==> r == 0,
        n > 0 ==> (r > 0 && r * 8 >= n && (r - 1) * 8 < n),
))]
pub fn groups(n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    n / GROUP_SIDE + if n % GROUP_SIDE == 0 { 0 } else { 1 }
}

/// The light stage's history mode (`uVfPrevZ.w`): 0 starts the medium over; otherwise last frame's medium blends in,
/// through the jitter parity of this build's frame (1 on even builds, 2 on odd), which the stage reads to pick its
/// reprojection taps. Only with temporal blending on and a history that is last frame's.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !(history && temporal) ==> r == 0,
        (history && temporal && frame % 2 == 0) ==> r == 1,
        (history && temporal && frame % 2 != 0) ==> r == 2,
))]
pub fn history_mode(history: bool, temporal: bool, frame: i64) -> i32 {
    if !(history && temporal) {
        return 0;
    }
    if frame % 2 == 0 { 1 } else { 2 }
}

/// The mode a reader binds this frame's volume in (`uVFog.x`): off where none was built or the pass is another
/// camera's (a capture), the veil alone where the build carried only the rain veil, otherwise the whole fog.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (!built || capture) ==> r == MODE_OFF,
        (built && !capture && veil) ==> r == MODE_VEIL,
        (built && !capture && !veil) ==> r == MODE_WHOLE,
))]
pub fn reader_mode(built: bool, capture: bool, veil: bool) -> i32 {
    if !built || capture {
        MODE_OFF
    } else if veil {
        MODE_VEIL
    } else {
        MODE_WHOLE
    }
}

/// The readers' state version: the build count and whether this frame's volume is built, so a reader that cached a
/// bind sees both a new build and a frame that went without one. Monotonic over builds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= frame && frame < 0x4000_0000_0000_0000,
    ensures
        r == frame * 2 + (if built { 1int } else { 0int }),
))]
pub fn epoch(frame: i64, built: bool) -> i64 {
    frame * 2 + if built { 1 } else { 0 }
}

/// Does the pass say it is live: the first build on a device, and again whenever the form it draws in (the whole
/// fog or the rain veil alone) changed, so the log names the one that draws now.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (!said || said_veil != veil),
))]
pub fn says_live(said: bool, said_veil: bool, veil: bool) -> bool {
    !said || said_veil != veil
}

/// Is the grid the pass holds volumes for this frame's: the four exist and the extent matches.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (made && hw == w && hh == h && hd == d),
))]
pub fn same_grid(made: bool, hw: i32, hh: i32, hd: i32, w: i32, h: i32, d: i32) -> bool {
    made && hw == w && hh == h && hd == d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_cover_every_froxel_once() {
        assert_eq!(groups(0), 0);
        assert_eq!(groups(-3), 0);
        assert_eq!(groups(1), 1);
        assert_eq!(groups(8), 1);
        assert_eq!(groups(9), 2);
        assert_eq!(groups(135), 17);
        assert_eq!(groups(i32::MAX), i32::MAX / 8 + 1);
    }

    #[test]
    fn history_blends_only_when_temporal_and_kept() {
        assert_eq!(history_mode(false, true, 4), 0);
        assert_eq!(history_mode(true, false, 4), 0);
        assert_eq!(history_mode(true, true, 4), 1);
        assert_eq!(history_mode(true, true, 5), 2);
        assert_eq!(history_mode(true, true, -1), 2, "a negative parity is still odd");
    }

    #[test]
    fn reader_mode_follows_build_capture_and_veil() {
        assert_eq!(reader_mode(false, false, false), MODE_OFF);
        assert_eq!(reader_mode(true, true, false), MODE_OFF);
        assert_eq!(reader_mode(true, false, true), MODE_VEIL);
        assert_eq!(reader_mode(true, false, false), MODE_WHOLE);
    }

    #[test]
    fn epoch_moves_with_builds_and_the_built_bit() {
        assert_eq!(epoch(0, false), 0);
        assert_eq!(epoch(0, true), 1);
        assert_eq!(epoch(3, false), 6);
        assert!(epoch(4, false) > epoch(3, true));
    }

    #[test]
    fn live_line_on_first_build_and_on_a_form_change() {
        assert!(says_live(false, false, false));
        assert!(!says_live(true, false, false));
        assert!(says_live(true, false, true));
        assert!(!same_grid(false, 1, 2, 3, 1, 2, 3));
        assert!(same_grid(true, 1, 2, 3, 1, 2, 3));
        assert!(!same_grid(true, 1, 2, 3, 1, 2, 4));
    }
}
