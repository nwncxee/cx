//! Verified warp-aware relative pointer delta tracker (`PointerTrack.cs`) and `SDL_ShowCursor` hold (`PointerCapture.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Events far from a warp target before that warp is judged lost and counting resumes from them.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STALE_LIMIT: i32 = 8;

/// Lost warps in one look before warping stops and the look ends at the window edge.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOST_LIMIT: i32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointerTrackState {
    pub last_x: i32,
    pub last_y: i32,
    pub w: i32,
    pub h: i32,
    pub target_x: i32,
    pub target_y: i32,
    pub stale: i32,
    pub lost: i32,
    pub warps: i32,
    pub dropped: i32,
    pub lost_total: i32,
    pub awaiting: u8,
    pub late: u8,
    pub warping: u8,
    pub reported: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointerFeedResult {
    pub moved: u8,
    pub warp: u8,
    pub dx: i32,
    pub dy: i32,
    pub wx: i32,
    pub wy: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorHoldState {
    pub want: i32,
    pub held: u8,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExPointerTrackState(PointerTrackState);

#[verifier::external_type_specification]
pub struct ExPointerFeedResult(PointerFeedResult);

#[verifier::external_type_specification]
pub struct ExCursorHoldState(CursorHoldState);

} // verus!

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.w == 1 && r.h == 1 && r.warps == 0 && r.dropped == 0 && r.lost_total == 0,
        r.awaiting == 0 && r.late == 0 && r.warping == 0 && r.reported == 0,
))]
pub fn pointer_track_new() -> PointerTrackState {
    PointerTrackState {
        last_x: 0,
        last_y: 0,
        w: 1,
        h: 1,
        target_x: 0,
        target_y: 0,
        stale: 0,
        lost: 0,
        warps: 0,
        dropped: 0,
        lost_total: 0,
        awaiting: 0,
        late: 0,
        warping: 0,
        reported: 0,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.want == 0 && r.held == 0,
))]
pub fn cursor_hold_new() -> CursorHoldState {
    CursorHoldState { want: 0, held: 0 }
}

impl PointerTrackState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            last_x: 0,
            last_y: 0,
            w: 1,
            h: 1,
            target_x: 0,
            target_y: 0,
            stale: 0,
            lost: 0,
            warps: 0,
            dropped: 0,
            lost_total: 0,
            awaiting: 0,
            late: 0,
            warping: 0,
            reported: 0,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).w == if w >= 1 { w } else { 1 },
            final(self).h == if h >= 1 { h } else { 1 },
            final(self).w >= 1 && final(self).h >= 1,
            final(self).last_x == old(self).last_x,
            final(self).last_y == old(self).last_y,
            final(self).target_x == old(self).target_x,
            final(self).target_y == old(self).target_y,
            final(self).stale == old(self).stale,
            final(self).lost == old(self).lost,
            final(self).late == old(self).late,
            final(self).awaiting == old(self).awaiting,
            final(self).warping == old(self).warping,
            final(self).warps == old(self).warps,
            final(self).dropped == old(self).dropped,
            final(self).lost_total == old(self).lost_total,
            final(self).reported == old(self).reported,
    ))]
    pub fn size(&mut self, w: i32, h: i32) {
        self.w = if w >= 1 { w } else { 1 };
        self.h = if h >= 1 { h } else { 1 };
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).last_x == x && final(self).last_y == y,
            final(self).w >= 1 && final(self).h >= 1,
            final(self).lost == 0 && final(self).late == 0 && final(self).warping == 1,
            warped ==> (final(self).awaiting == 1 && final(self).target_x == x && final(self).target_y == y && final(self).stale == 0),
            !warped ==> final(self).awaiting == 0,
            final(self).warps == old(self).warps,
            final(self).dropped == old(self).dropped,
            final(self).lost_total == old(self).lost_total,
            final(self).reported == old(self).reported,
    ))]
    pub fn begin(&mut self, x: i32, y: i32, w: i32, h: i32, warped: bool) {
        self.size(w, h);
        self.last_x = x;
        self.last_y = y;
        self.lost = 0;
        self.late = 0;
        self.warping = 1;
        if warped {
            self.target_x = x;
            self.target_y = y;
            self.awaiting = 1;
            self.stale = 0;
        } else {
            self.awaiting = 0;
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            final(self).w >= 1 && final(self).h >= 1,
            (r.moved == 0) <==> (r.dx == 0 && r.dy == 0),
            (old(self).warping == 0) ==> (r.warp == 0),
            r.warp == 1 ==> (final(self).awaiting == 1 && final(self).target_x == r.wx && final(self).target_y == r.wy),
    ))]
    pub fn feed(&mut self, x: i32, y: i32) -> PointerFeedResult {
        if self.w < 1 {
            self.w = 1;
        }
        if self.h < 1 {
            self.h = 1;
        }
        let min_dim = if self.w < self.h { self.w } else { self.h };
        let far: i64 = (min_dim as i64) / 4;
        let dx_t = (x as i64) - (self.target_x as i64);
        let dy_t = (y as i64) - (self.target_y as i64);
        let abs_dx_t = if dx_t < 0 { -dx_t } else { dx_t };
        let abs_dy_t = if dy_t < 0 { -dy_t } else { dy_t };
        let at_target = abs_dx_t <= far && abs_dy_t <= far;

        if self.awaiting != 0 {
            if !at_target {
                if self.stale < i32::MAX {
                    self.stale += 1;
                }
                if self.stale < STALE_LIMIT {
                    if self.dropped < i32::MAX {
                        self.dropped += 1;
                    }
                    return PointerFeedResult {
                        moved: 0,
                        warp: 0,
                        dx: 0,
                        dy: 0,
                        wx: 0,
                        wy: 0,
                    };
                }
                self.awaiting = 0;
                self.late = 1;
                if self.lost_total < i32::MAX {
                    self.lost_total += 1;
                }
                if self.lost < i32::MAX {
                    self.lost += 1;
                }
                if self.lost >= LOST_LIMIT {
                    self.warping = 0;
                }
                self.last_x = x;
                self.last_y = y;
                return PointerFeedResult {
                    moved: 0,
                    warp: 0,
                    dx: 0,
                    dy: 0,
                    wx: 0,
                    wy: 0,
                };
            }
            self.awaiting = 0;
            self.lost = 0;
        } else if self.late != 0 && at_target {
            let dx_l = (x as i64) - (self.last_x as i64);
            let dy_l = (y as i64) - (self.last_y as i64);
            let abs_dx_l = if dx_l < 0 { -dx_l } else { dx_l };
            let abs_dy_l = if dy_l < 0 { -dy_l } else { dy_l };
            if abs_dx_l > far || abs_dy_l > far {
                self.late = 0;
                self.lost = 0;
                self.warping = 1;
                self.last_x = x;
                self.last_y = y;
                return PointerFeedResult {
                    moved: 0,
                    warp: 0,
                    dx: 0,
                    dy: 0,
                    wx: 0,
                    wy: 0,
                };
            }
        }

        let dx64 = (x as i64) - (self.last_x as i64);
        let dy64 = (y as i64) - (self.last_y as i64);
        let dx = if dx64 < (i32::MIN as i64) {
            i32::MIN
        } else if dx64 > (i32::MAX as i64) {
            i32::MAX
        } else {
            dx64 as i32
        };
        let dy = if dy64 < (i32::MIN as i64) {
            i32::MIN
        } else if dy64 > (i32::MAX as i64) {
            i32::MAX
        } else {
            dy64 as i32
        };
        self.last_x = x;
        self.last_y = y;

        let mut warp = 0u8;
        let mut wx = 0i32;
        let mut wy = 0i32;
        let w64 = self.w as i64;
        let h64 = self.h as i64;
        let mx = if w64 / 8 > 16 { w64 / 8 } else { 16 };
        let my = if h64 / 8 > 16 { h64 / 8 } else { 16 };
        let near = (x as i64) < mx || (y as i64) < my || (x as i64) >= w64 - mx || (y as i64) >= h64 - my;
        if self.warping != 0 && near {
            warp = 1;
            wx = (w64 / 2) as i32;
            wy = (h64 / 2) as i32;
            self.last_x = wx;
            self.last_y = wy;
            self.target_x = wx;
            self.target_y = wy;
            self.awaiting = 1;
            self.late = 0;
            self.stale = 0;
            if self.warps < i32::MAX {
                self.warps += 1;
            }
        }
        let moved = if dx != 0 || dy != 0 { 1 } else { 0 };
        PointerFeedResult {
            moved,
            warp,
            dx,
            dy,
            wx,
            wy,
        }
    }
}

impl CursorHoldState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self { want: 0, held: 0 }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).held == 1,
            final(self).want == if shown > 0 { 1i32 } else { 0i32 },
    ))]
    pub fn begin(&mut self, shown: i32) {
        self.held = 1;
        self.want = if shown > 0 { 1 } else { 0 };
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == 0,
            final(self).held == old(self).held,
            final(self).want == if toggle >= 0 { if toggle > 0 { 1i32 } else { 0i32 } } else { old(self).want },
    ))]
    pub fn ask(&mut self, toggle: i32) -> i32 {
        if toggle >= 0 {
            self.want = if toggle > 0 { 1 } else { 0 };
        }
        0
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            final(self).held == 0,
            r == old(self).want,
            final(self).want == old(self).want,
    ))]
    pub fn end(&mut self) -> i32 {
        self.held = 0;
        self.want
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_track_and_cursor_hold_match_selfcheck() {
        let mut t = pointer_track_new();
        t.begin(960, 540, 1920, 1080, false);
        let r1 = t.feed(975, 530);
        assert_eq!((r1.moved, r1.dx, r1.dy, r1.warp), (1, 15, -10, 0));

        // Edge triggers warp to window center and subsequent stale events drop up to STALE_LIMIT - 1.
        let r_edge = t.feed(10, 540);
        assert_eq!((r_edge.moved, r_edge.warp, r_edge.wx, r_edge.wy), (1, 1, 960, 540));
        assert_eq!(t.warps, 1);

        let mut any = false;
        for i in 1..STALE_LIMIT {
            any |= t.feed(1700 + i, 502).moved != 0;
        }
        assert!(!any && t.dropped == STALE_LIMIT - 1 && t.lost_total == 0);

        // Hitting STALE_LIMIT marks warp lost; arriving at center late resyncs without delta jump.
        let r_lost = t.feed(1720, 502);
        assert_eq!((r_lost.moved, t.lost_total, t.late), (0, 1, 1));
        let r_resync = t.feed(960, 540);
        assert_eq!((r_resync.moved, t.late), (0, 0));

        // Two lost warps disable warping for the capture.
        let mut t2 = pointer_track_new();
        t2.begin(960, 540, 1920, 1080, true);
        for _ in 0..STALE_LIMIT {
            t2.feed(1500, 500);
        }
        assert_eq!((t2.lost_total, t2.warping), (1, 1));
        t2.feed(10, 540);
        for _ in 0..STALE_LIMIT {
            t2.feed(1500, 500);
        }
        assert_eq!((t2.lost_total, t2.warping), (2, 0));
        let no_warp = t2.feed(10, 540);
        assert_eq!(no_warp.warp, 0);

        let mut h = cursor_hold_new();
        h.begin(1);
        assert_eq!((h.held, h.ask(-1), h.ask(0), h.ask(1)), (1, 0, 0, 0));
        assert_eq!(h.end(), 1);
        assert_eq!(h.held, 0);
    }
}
