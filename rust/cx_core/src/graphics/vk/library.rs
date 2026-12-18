//! Verus-verified refcount model for graphics pipeline library parts, the part of the pipeline slice whose
//! mistakes free a pipeline the GPU or a worker still reads.
//!
//! A part (vertex input, pre-rasterization, fragment shader or fragment output library) is held three ways:
//! - by each linked pipeline built from it (`holds`): taken at the link, given back when that pipeline retires;
//! - by each optimised-link job queued on a worker (`pins`): taken when the job is queued, so a worker never
//!   reads a part the game thread destroyed meanwhile (#754), and either handed over to the optimised
//!   pipeline as a hold ([`part_pass_pin`]) or given back when the job's result is thrown away;
//! - by the library cache that files it under its key (`filed`): until a shader it was built from is
//!   destroyed or the specialization changes, when the cache orphans it.
//!
//! Invariant 4: a part is destroyed (the step returns [`PART_DESTROY`] and the part is no longer `alive`)
//! only by the step that leaves it with no hold, no pin and no filing; nothing counts below zero (a release
//! with nothing held is refused and changes nothing); a dead part takes no step.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The step changed counts and the part lives on.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_KEEP: u8 = 0;

/// The step dropped the part's last holder: destroy its Vulkan pipeline now (behind the GPU's last use of it).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_DESTROY: u8 = 1;

/// The step was refused and changed nothing: a release with nothing held, a count at its ceiling, or a part
/// already destroyed.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_REFUSED: u8 = 2;

/// One library part's holders.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartCount {
    /// Linked pipelines built from the part and not yet retired.
    pub holds: u32,
    /// Optimised-link jobs queued or running that read the part.
    pub pins: u32,
    /// Filed in the library cache under its key (not orphaned).
    pub filed: bool,
    /// Not yet destroyed.
    pub alive: bool,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExPartCount(PartCount);

    /// Nothing holds the part any more.
    pub open spec fn spec_unheld(p: PartCount) -> bool {
        p.holds == 0 && p.pins == 0 && !p.filed
    }

    /// Invariant 4 for one step from `a` to `z` answering `r`: only a step that leaves the part unheld destroys
    /// it, a destroying step kills it, any other step keeps it as alive as it was, and a refused step changes
    /// nothing.
    pub open spec fn spec_step_ok(a: PartCount, z: PartCount, r: u8) -> bool {
        (r == PART_KEEP || r == PART_DESTROY || r == PART_REFUSED)
            && (r == PART_DESTROY ==> (a.alive && !z.alive && spec_unheld(z)))
            && (r == PART_KEEP ==> (z.alive == a.alive && z.alive && !spec_unheld(z)))
            && (r == PART_REFUSED ==> z == a)
    }
}

/// A part just built and filed in the library cache, held by nothing else yet.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.holds == 0 && r.pins == 0 && r.filed && r.alive,
))]
pub fn part_new() -> PartCount {
    PartCount { holds: 0, pins: 0, filed: true, alive: true }
}

/// Destroys the part when nothing holds it any more.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        old(p).alive,
    ensures
        final(p).holds == old(p).holds && final(p).pins == old(p).pins && final(p).filed == old(p).filed,
        r == PART_DESTROY <==> spec_unheld(*old(p)),
        r == PART_DESTROY ==> !final(p).alive,
        r == PART_KEEP ==> final(p).alive,
        r == PART_KEEP || r == PART_DESTROY,
))]
fn settle(p: &mut PartCount) -> u8 {
    if p.holds == 0 && p.pins == 0 && !p.filed {
        p.alive = false;
        PART_DESTROY
    } else {
        PART_KEEP
    }
}

/// A linked pipeline built from the part takes a hold.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_step_ok(*old(p), *final(p), r),
        r != PART_DESTROY,
        r == PART_KEEP ==> (final(p).holds == old(p).holds + 1 && final(p).pins == old(p).pins
            && final(p).filed == old(p).filed),
        (old(p).alive && old(p).holds < u32::MAX) ==> r == PART_KEEP,
))]
pub fn part_hold(p: &mut PartCount) -> u8 {
    if !p.alive || p.holds == u32::MAX {
        return PART_REFUSED;
    }
    p.holds += 1;
    PART_KEEP
}

/// A linked pipeline built from the part retired: destroys the part when it was the
/// last holder of an orphaned part. Refused with nothing held.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_step_ok(*old(p), *final(p), r),
        r != PART_REFUSED ==> (final(p).holds == old(p).holds - 1 && final(p).pins == old(p).pins
            && final(p).filed == old(p).filed),
        (old(p).alive && old(p).holds > 0) ==> r != PART_REFUSED,
))]
pub fn part_release(p: &mut PartCount) -> u8 {
    if !p.alive || p.holds == 0 {
        return PART_REFUSED;
    }
    p.holds -= 1;
    settle(p)
}

/// An optimised-link job that reads the part was queued.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_step_ok(*old(p), *final(p), r),
        r != PART_DESTROY,
        r == PART_KEEP ==> (final(p).pins == old(p).pins + 1 && final(p).holds == old(p).holds
            && final(p).filed == old(p).filed),
        (old(p).alive && old(p).pins < u32::MAX) ==> r == PART_KEEP,
))]
pub fn part_pin(p: &mut PartCount) -> u8 {
    if !p.alive || p.pins == u32::MAX {
        return PART_REFUSED;
    }
    p.pins += 1;
    PART_KEEP
}

/// A job's result was thrown away (failed, stale or superseded), so its pin goes: destroys the part when the
/// pin was the last holder of an orphaned part. Refused with nothing pinned.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_step_ok(*old(p), *final(p), r),
        r != PART_REFUSED ==> (final(p).pins == old(p).pins - 1 && final(p).holds == old(p).holds
            && final(p).filed == old(p).filed),
        (old(p).alive && old(p).pins > 0) ==> r != PART_REFUSED,
))]
pub fn part_unpin(p: &mut PartCount) -> u8 {
    if !p.alive || p.pins == 0 {
        return PART_REFUSED;
    }
    p.pins -= 1;
    settle(p)
}

/// A job's optimised pipeline was swapped in: the job's pin becomes that pipeline's hold, with no moment in
/// between where the part is unheld. Never destroys.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_step_ok(*old(p), *final(p), r),
        r != PART_DESTROY,
        r == PART_KEEP ==> (final(p).pins == old(p).pins - 1 && final(p).holds == old(p).holds + 1
            && final(p).filed == old(p).filed),
        (old(p).alive && old(p).pins > 0 && old(p).holds < u32::MAX) ==> r == PART_KEEP,
))]
pub fn part_pass_pin(p: &mut PartCount) -> u8 {
    if !p.alive || p.pins == 0 || p.holds == u32::MAX {
        return PART_REFUSED;
    }
    p.pins -= 1;
    p.holds += 1;
    PART_KEEP
}

/// The library cache drops the part: a shader it was built from was destroyed, or the
/// specialization every part bakes changed. Destroys it now when nothing else holds it; otherwise the last
/// release or unpin does. Orphaning an orphan changes nothing.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_step_ok(*old(p), *final(p), r),
        r != PART_REFUSED ==> (!final(p).filed && final(p).holds == old(p).holds
            && final(p).pins == old(p).pins),
        old(p).alive ==> r != PART_REFUSED,
))]
pub fn part_orphan(p: &mut PartCount) -> u8 {
    if !p.alive {
        return PART_REFUSED;
    }
    p.filed = false;
    settle(p)
}

/// Linked pipelines and jobs holding the part, saturating.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (r as int) == if (p.holds as int) + (p.pins as int) > u32::MAX as int { u32::MAX as int }
            else { (p.holds as int) + (p.pins as int) },
))]
pub fn part_users(p: &PartCount) -> u32 {
    if p.holds > u32::MAX - p.pins { u32::MAX } else { p.holds + p.pins }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl PartCount {
    /// [`part_new`].
    pub fn new() -> Self {
        part_new()
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Default for PartCount {
    fn default() -> Self {
        part_new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filed_part_outlives_its_last_release() {
        let mut p = part_new();
        assert_eq!(part_hold(&mut p), PART_KEEP);
        assert_eq!(part_release(&mut p), PART_KEEP);
        assert!(p.alive);
        assert_eq!(part_orphan(&mut p), PART_DESTROY);
        assert!(!p.alive);
    }

    #[test]
    fn an_orphan_dies_with_its_last_holder() {
        let mut p = part_new();
        part_hold(&mut p);
        part_hold(&mut p);
        assert_eq!(part_orphan(&mut p), PART_KEEP);
        assert_eq!(part_release(&mut p), PART_KEEP);
        assert_eq!(part_release(&mut p), PART_DESTROY);
        assert!(!p.alive);
    }

    #[test]
    fn a_pinned_orphan_waits_for_its_job() {
        let mut p = part_new();
        part_hold(&mut p);
        assert_eq!(part_pin(&mut p), PART_KEEP);
        part_orphan(&mut p);
        // the linked pipeline retires while the worker still reads the part
        assert_eq!(part_release(&mut p), PART_KEEP);
        assert!(p.alive);
        assert_eq!(part_unpin(&mut p), PART_DESTROY);
    }

    #[test]
    fn a_passed_pin_keeps_the_part_held() {
        let mut p = part_new();
        part_hold(&mut p);
        part_pin(&mut p);
        part_orphan(&mut p);
        assert_eq!(part_pass_pin(&mut p), PART_KEEP);
        assert_eq!((p.holds, p.pins), (2, 0));
        assert_eq!(part_release(&mut p), PART_KEEP);
        assert_eq!(part_release(&mut p), PART_DESTROY);
    }

    #[test]
    fn nothing_counts_below_zero() {
        let mut p = part_new();
        let before = p;
        assert_eq!(part_release(&mut p), PART_REFUSED);
        assert_eq!(part_unpin(&mut p), PART_REFUSED);
        assert_eq!(part_pass_pin(&mut p), PART_REFUSED);
        assert_eq!(p, before);
    }

    #[test]
    fn a_dead_part_takes_no_step() {
        let mut p = part_new();
        assert_eq!(part_orphan(&mut p), PART_DESTROY);
        let dead = p;
        assert_eq!(part_hold(&mut p), PART_REFUSED);
        assert_eq!(part_pin(&mut p), PART_REFUSED);
        assert_eq!(part_orphan(&mut p), PART_REFUSED);
        assert_eq!(p, dead);
    }

    #[test]
    fn orphaning_twice_destroys_once() {
        let mut p = part_new();
        part_hold(&mut p);
        assert_eq!(part_orphan(&mut p), PART_KEEP);
        assert_eq!(part_orphan(&mut p), PART_KEEP);
        assert_eq!(part_release(&mut p), PART_DESTROY);
    }

    #[test]
    fn counts_stop_at_their_ceiling() {
        let mut p = PartCount { holds: u32::MAX, pins: u32::MAX, filed: true, alive: true };
        assert_eq!(part_hold(&mut p), PART_REFUSED);
        assert_eq!(part_pin(&mut p), PART_REFUSED);
        assert_eq!(part_pass_pin(&mut p), PART_REFUSED);
        assert_eq!(part_users(&p), u32::MAX);
    }

    #[test]
    fn users_counts_holds_and_pins() {
        let mut p = part_new();
        part_hold(&mut p);
        part_pin(&mut p);
        part_pin(&mut p);
        assert_eq!(part_users(&p), 3);
    }
}
