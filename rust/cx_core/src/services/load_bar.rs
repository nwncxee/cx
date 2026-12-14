//! Verified load-screen progress bar combiner and monotonic latch (`managed/Ui/LoadScreen.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENGINE_SHARE: f32 = 0.65;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadBarState {
    pub bar: usize,
    pub remap: bool,
    pub bake: bool,
    pub skip_open: bool,
    pub engine01: f32,
    pub bake01: f32,
    pub shown: f32,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExLoadBarState(LoadBarState);

pub open spec fn state_reset(s: LoadBarState) -> bool {
    s.bar == 0 && !s.remap && !s.bake && !s.skip_open
}

} // verus!

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn clamp01(v: f32) -> f32 {
    if v <= 0.0 {
        0.0
    } else if v >= 1.0 {
        1.0
    } else {
        v
    }
}

/// Share `[0, ENGINE_SHARE]` for the engine phase and the rest for the lightmap bake hold.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn combine(engine01: f32, bake01: f32, engine_ran: bool, bake_phase: bool) -> f32 {
    let e = clamp01(engine01);
    let b = clamp01(bake01);
    if !bake_phase {
        e * ENGINE_SHARE
    } else if engine_ran {
        ENGINE_SHARE + b * (1.0 - ENGINE_SHARE)
    } else {
        b
    }
}

/// The bar never steps backwards within one load.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn advance(shown: f32, target: f32) -> f32 {
    if target > shown { target } else { shown }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn scale_percent_to_01(percent: f32) -> f32 {
    clamp01(percent * 0.01)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn fraction_to_percent(frac: f32) -> f32 {
    frac * 100.0
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn in_rect(x: f32, y: f32, x0: f32, x1: f32, y0: f32, y1: f32) -> bool {
    x >= x0 && x < x1 && y >= y0 && y < y1
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> skip_open,
))]
pub fn hit_skip(x: f32, y: f32, skip_open: bool, x0: f32, x1: f32, y0: f32, y1: f32) -> bool {
    skip_open && in_rect(x, y, x0, x1, y0, y1)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        state_reset(r),
))]
pub fn load_bar_state_new() -> LoadBarState {
    LoadBarState {
        bar: 0,
        remap: false,
        bake: false,
        skip_open: false,
        engine01: 0.0,
        bake01: 0.0,
        shown: 0.0,
    }
}

impl LoadBarState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            bar: 0,
            remap: false,
            bake: false,
            skip_open: false,
            engine01: 0.0,
            bake01: 0.0,
            shown: 0.0,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            state_reset(*final(self)),
    ))]
    pub fn reset(&mut self) {
        self.bar = 0;
        self.remap = false;
        self.bake = false;
        self.skip_open = false;
        self.engine01 = 0.0;
        self.bake01 = 0.0;
        self.shown = 0.0;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            (bar == 0 || bar != live_bar) ==> *final(self) == *old(self),
            (bar != 0 && bar == live_bar && bar != old(self).bar) ==>
                (final(self).bar == bar && final(self).remap == hold_can_follow && !final(self).bake && !final(self).skip_open),
            (bar != 0 && bar == live_bar && bar == old(self).bar) ==>
                (final(self).bar == old(self).bar
                    && final(self).remap == old(self).remap
                    && final(self).bake == old(self).bake
                    && final(self).skip_open == old(self).skip_open),
    ))]
    pub fn engine_status(
        &mut self,
        bar: usize,
        live_bar: usize,
        percent: f32,
        hold_can_follow: bool,
    ) -> f32 {
        if bar == 0 || bar != live_bar {
            return percent;
        }
        if bar != self.bar {
            self.reset();
            self.bar = bar;
            self.remap = hold_can_follow;
        }
        if !self.remap || self.bake {
            return percent;
        }
        self.engine01 = scale_percent_to_01(percent);
        self.shown = advance(self.shown, combine(self.engine01, 0.0, true, false));
        fraction_to_percent(self.shown)
    }

    /// Returns `(percent_0_100, should_push_orig)`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            final(self).bake,
            final(self).skip_open == skip_open,
            (!old(self).bake && live_bar != old(self).bar) ==> final(self).bar == live_bar,
            (old(self).bake || live_bar == old(self).bar) ==> final(self).bar == old(self).bar,
            r.1 <==> (live_bar != 0),
    ))]
    pub fn bake_step(&mut self, live_bar: usize, fraction: f32, skip_open: bool) -> (f32, bool) {
        if !self.bake && live_bar != self.bar {
            self.reset();
            self.bar = live_bar;
        }
        self.bake = true;
        self.bake01 = clamp01(fraction);
        self.skip_open = skip_open;
        let engine_ran = self.bar != 0;
        let target = combine(self.engine01, self.bake01, engine_ran, true);
        self.shown = advance(self.shown, target);
        (fraction_to_percent(self.shown), live_bar != 0)
    }

    /// Returns `true` if the bar should be filled to 100 before forgetting the load.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            state_reset(*final(self)),
            r <==> (live_bar != 0 && live_bar == old(self).bar && old(self).remap),
    ))]
    pub fn end(&mut self, live_bar: usize) -> bool {
        let should_fill = live_bar != 0 && live_bar == self.bar && self.remap;
        self.reset();
        should_fill
    }
}

impl Default for LoadBarState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_screen_combine_advance_and_state_match_selfcheck() {
        assert!(ENGINE_SHARE > 0.0 && ENGINE_SHARE < 1.0);
        assert_eq!(combine(0.0, 0.0, false, false), 0.0);
        assert_eq!(combine(1.0, 0.0, true, false), ENGINE_SHARE);
        assert_eq!(combine(1.0, 0.0, true, true), ENGINE_SHARE);
        assert_eq!(combine(0.5, 1.0, true, true), 1.0);
        assert_eq!(combine(0.0, 0.5, false, true), 0.5);
        assert_eq!(combine(2.0, -1.0, true, true), ENGINE_SHARE);
        assert_eq!(advance(0.4, 0.2), 0.4);
        assert_eq!(advance(0.4, 0.6), 0.6);

        let mut prev = 0.0;
        for i in 0..=10 {
            prev = advance(prev, combine(i as f32 / 10.0, 0.0, true, false));
        }
        for i in 0..=10 {
            let next = advance(prev, combine(1.0, i as f32 / 10.0, true, true));
            assert!(next >= prev);
            prev = next;
        }
        assert_eq!(prev, 1.0);

        let mut st = LoadBarState::new();
        assert_eq!(st.engine_status(0, 0, 42.0, true), 42.0);
        assert_eq!(st.engine_status(100, 200, 42.0, true), 42.0);
        let p = st.engine_status(200, 200, 50.0, true);
        assert!((p - 32.5).abs() < 1e-4);
        let (bp, push) = st.bake_step(200, 1.0, true);
        assert!(push && (bp - 100.0).abs() < 1e-4);
        assert!(st.bake && st.skip_open);
        assert!(st.end(200));
        assert!(!st.bake && st.bar == 0);
    }
}
