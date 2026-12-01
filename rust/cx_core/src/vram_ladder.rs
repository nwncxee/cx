//! Verus-verified VRAM pressure ladder state machine (`managed/Alloy/VramLadder.cs`).
//!
//! Proves rung escalation order (`None -> Textures -> Scratch -> Pool -> Shadows`),
//! 90%/80% hysteresis without integer overflow, shadow-halving floor (`> 256`),
//! monotonic pool-page cap tightening (`1..=32`), and full reset on `take_back`.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUNG_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUNG_TEXTURES: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUNG_SCRATCH: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUNG_POOL: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUNG_SHADOWS: u8 = 4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SMALLEST_LOWERED: i32 = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAGE_MIB: i64 = 96;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PAGES: i32 = 32;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PeriodOutcome {
    pub rung: u8,
    pub evict_idle: u8,
    pub log_textures: u8,
    pub free_idle_scratch: u8,
    pub lower_shadows: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub draw_cube: i32,
    pub draw_dyn: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct AreaOutcome {
    pub took_back: u8,
    pub restore_shadows: u8,
    pub log_taken_back: u8,
    pub log_pool: u8,
    pub restore_cube: i32,
    pub restore_dyn: i32,
    pub pages: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ResetOutcome {
    pub restore_shadows: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub restore_cube: i32,
    pub restore_dyn: i32,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VramLadderState {
    pub cube_size: i32,
    pub dyn_size: i32,
    pub given: u8,
    pub lowered: bool,
    pub half: bool,
    pub textures_said: bool,
    pub pages: i32,
    pub eased: i32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExPeriodOutcome(PeriodOutcome);

    #[verifier::external_type_specification]
    pub struct ExAreaOutcome(AreaOutcome);

    #[verifier::external_type_specification]
    pub struct ExResetOutcome(ResetOutcome);

    #[verifier::external_type_specification]
    pub struct ExVramLadderState(VramLadderState);

    pub open spec fn ladder_wf(s: &VramLadderState) -> bool {
        s.given <= RUNG_SHADOWS
            && (s.lowered <==> s.given == RUNG_SHADOWS)
            && (s.lowered ==> s.cube_size > SMALLEST_LOWERED)
            && (s.pages == -1 || (1 <= s.pages && s.pages <= MAX_PAGES))
            && (s.given < RUNG_POOL ==> s.pages == -1)
            && (s.given >= RUNG_POOL ==> 1 <= s.pages && s.pages <= MAX_PAGES)
    }

    pub open spec fn spec_past_give(use_mib: i64, budget_mib: i64) -> bool {
        budget_mib > 0 && (use_mib as int) * 10 > (budget_mib as int) * 9
    }

    pub open spec fn spec_under_take(use_mib: i64, budget_mib: i64) -> bool {
        budget_mib > 0 && (use_mib as int) * 10 < (budget_mib as int) * 8
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_past_give(use_mib, budget_mib),
))]
fn past_give(use_mib: i64, budget_mib: i64) -> bool {
    budget_mib > 0 && (use_mib as i128) * 10i128 > (budget_mib as i128) * 9i128
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_under_take(use_mib, budget_mib),
))]
fn under_take(use_mib: i64, budget_mib: i64) -> bool {
    budget_mib > 0 && (use_mib as i128) * 10i128 < (budget_mib as i128) * 8i128
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        ladder_wf(&s),
        s.given == RUNG_NONE && !s.lowered && !s.half && s.pages == -1 && s.eased == 0,
))]
pub fn new_vram_ladder(cube_size: i32, dyn_size: i32) -> VramLadderState {
    VramLadderState {
        cube_size,
        dyn_size,
        given: RUNG_NONE,
        lowered: false,
        half: false,
        textures_said: false,
        pages: -1,
        eased: 0,
    }
}

impl VramLadderState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(cube_size: i32, dyn_size: i32) -> Self {
        new_vram_ladder(cube_size, dyn_size)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ladder_wf(old(self)),
        ensures
            ladder_wf(final(self)),
            final(self).given == RUNG_NONE,
            !final(self).lowered,
            !final(self).half,
            !final(self).textures_said,
            final(self).pages == -1,
            final(self).eased == 0,
            r.restore_shadows == if old(self).lowered { 1u8 } else { 0u8 },
    ))]
    pub fn reset(&mut self, cube_size: i32, dyn_size: i32) -> ResetOutcome {
        let out = ResetOutcome {
            restore_shadows: if self.lowered { 1 } else { 0 },
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            restore_cube: self.cube_size,
            restore_dyn: self.dyn_size,
        };
        self.cube_size = cube_size;
        self.dyn_size = dyn_size;
        self.given = RUNG_NONE;
        self.lowered = false;
        self.half = false;
        self.textures_said = false;
        self.pages = -1;
        self.eased = 0;
        out
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ladder_wf(old(self)),
        ensures
            ladder_wf(final(self)),
            !spec_past_give(use_mib, budget_mib) ==> (
                r.rung == RUNG_NONE
                && r.evict_idle == 0u8
                && final(self).given == old(self).given
            ),
            spec_under_take(use_mib, budget_mib) ==> !final(self).half,
            r.lower_shadows == 1u8 ==> (
                old(self).given == RUNG_POOL
                && old(self).cube_size > SMALLEST_LOWERED
                && final(self).given == RUNG_SHADOWS
                && final(self).lowered
            ),
    ))]
    pub fn period(&mut self, use_mib: i64, budget_mib: i64) -> PeriodOutcome {
        let mut out = PeriodOutcome {
            rung: RUNG_NONE,
            evict_idle: 0,
            log_textures: 0,
            free_idle_scratch: 0,
            lower_shadows: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            draw_cube: 0,
            draw_dyn: 0,
        };
        let pg = past_give(use_mib, budget_mib);
        if !pg {
            self.eased = self.eased.wrapping_add(1);
        }
        if under_take(use_mib, budget_mib) {
            self.half = false;
            return out;
        }
        if !pg {
            return out;
        }
        out.evict_idle = 1;
        if !self.textures_said {
            self.textures_said = true;
            out.log_textures = 1;
        }
        if self.given >= RUNG_SCRATCH {
            self.half = true;
        }
        if self.given == RUNG_NONE {
            self.given = RUNG_TEXTURES;
            out.rung = RUNG_TEXTURES;
        } else if self.given == RUNG_TEXTURES {
            self.given = RUNG_SCRATCH;
            self.half = true;
            out.free_idle_scratch = 1;
            out.rung = RUNG_SCRATCH;
        } else if self.given == RUNG_POOL && self.cube_size > SMALLEST_LOWERED {
            self.given = RUNG_SHADOWS;
            self.lowered = true;
            out.lower_shadows = 1;
            out.draw_cube = self.cube_size / 2;
            out.draw_dyn = self.dyn_size / 2;
            out.rung = RUNG_SHADOWS;
        }
        out
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ladder_wf(old(self)),
        ensures
            ladder_wf(final(self)),
            !final(self).textures_said,
            spec_under_take(use_mib, budget_mib) ==> (
                r.took_back == 1u8
                && final(self).given == RUNG_NONE
                && !final(self).lowered
                && !final(self).half
                && final(self).pages == -1
            ),
            (spec_past_give(use_mib, budget_mib) && old(self).given >= RUNG_SCRATCH) ==> (
                r.log_pool == 1u8
                && 1 <= final(self).pages && final(self).pages <= MAX_PAGES
                && (old(self).pages >= 1 ==> final(self).pages <= old(self).pages)
            ),
    ))]
    pub fn area_changed(&mut self, use_mib: i64, budget_mib: i64, pool_mib: i64) -> AreaOutcome {
        let mut out = AreaOutcome {
            took_back: 0,
            restore_shadows: 0,
            log_taken_back: 0,
            log_pool: 0,
            restore_cube: self.cube_size,
            restore_dyn: self.dyn_size,
            pages: self.pages,
        };
        self.textures_said = false;
        if under_take(use_mib, budget_mib) {
            out.took_back = 1;
            out.restore_shadows = if self.lowered { 1 } else { 0 };
            out.log_taken_back = if self.given != RUNG_NONE { 1 } else { 0 };
            self.lowered = false;
            self.half = false;
            self.pages = -1;
            self.given = RUNG_NONE;
            out.pages = -1;
            return out;
        }
        if !past_give(use_mib, budget_mib) || self.given < RUNG_SCRATCH {
            return out;
        }
        let budget_90 = ((budget_mib as i128) * 9i128) / 10i128;
        let non_pool = (use_mib as i128) - (pool_mib as i128);
        let room = budget_90 - non_pool;
        let raw_fit = room / (PAGE_MIB as i128);
        let fit: i32 = if raw_fit < 1i128 {
            1
        } else if raw_fit > (MAX_PAGES as i128) {
            MAX_PAGES
        } else {
            raw_fit as i32
        };
        self.pages = if self.pages < 0 {
            fit
        } else if fit < self.pages {
            fit
        } else {
            self.pages
        };
        if self.given == RUNG_SCRATCH {
            self.given = RUNG_POOL;
        }
        out.log_pool = 1;
        out.pages = self.pages;
        out
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ladder_wf(self),
        ensures
            (self.lowered && named >= 0) ==> r == named / 2,
            !self.lowered ==> r == named,
    ))]
    pub fn draws(&self, named: i32) -> i32 {
        if self.lowered { named / 2 } else { named }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            ladder_wf(self),
        ensures
            self.pages < 0 ==> r == full_pages,
            self.pages >= 0 ==> (r <= full_pages && r <= self.pages),
    ))]
    pub fn cap_pool_pages(&self, full_pages: i32) -> i32 {
        if self.pages < 0 {
            full_pages
        } else if full_pages < self.pages {
            full_pages
        } else {
            self.pages
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn climb_and_take_back() {
        let mut s = VramLadderState::new(1024, 512);
        let p1 = s.period(7360, 8000);
        assert_eq!(p1.rung, RUNG_TEXTURES);
        assert_eq!(p1.log_textures, 1);

        let p2 = s.period(7360, 8000);
        assert_eq!(p2.rung, RUNG_SCRATCH);
        assert_eq!(p2.log_textures, 0);
        assert!(s.half);

        // 7500 of 8000 with 960 pool -> 660 MiB room -> 6 pages
        let a1 = s.area_changed(7500, 8000, 960);
        assert_eq!(a1.log_pool, 1);
        assert_eq!(a1.pages, 6);
        assert_eq!(s.given, RUNG_POOL);

        let p3 = s.period(7360, 8000);
        assert_eq!(p3.rung, RUNG_SHADOWS);
        assert_eq!(p3.lower_shadows, 1);
        assert_eq!(p3.draw_cube, 512);
        assert_eq!(p3.draw_dyn, 256);
        assert!(s.lowered);

        let a2 = s.area_changed(5600, 8000, 960);
        assert_eq!(a2.took_back, 1);
        assert_eq!(a2.restore_shadows, 1);
        assert_eq!(s.given, RUNG_NONE);
        assert!(!s.lowered);
        assert_eq!(s.pages, -1);
    }

    #[test]
    fn small_cube_never_halved() {
        let mut s = VramLadderState::new(256, 256);
        s.period(7360, 8000);
        s.period(7360, 8000);
        s.area_changed(7360, 8000, 960);
        let p = s.period(7360, 8000);
        assert_eq!(p.rung, RUNG_NONE);
        assert!(!s.lowered);
    }
}
