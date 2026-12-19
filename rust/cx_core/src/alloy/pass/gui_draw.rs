//! The GUI pass's per-draw decisions (`cx_alloy::gui` records the pass with them): a captured draw's GL blend and
//! primitive as the device's, which draws sit in which phase of a model view, which want the two-pass solve, the
//! multisample count a model view's coverage draws take, and the scissor a CX window's command clips to.
//! Verus-specified.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The GL tokens a captured GUI draw carries.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_ZERO: u32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_ONE: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_SRC_COLOR: u32 = 0x300;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_ONE_MINUS_SRC_COLOR: u32 = 0x301;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_SRC_ALPHA: u32 = 0x302;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_ONE_MINUS_SRC_ALPHA: u32 = 0x303;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_ONE_MINUS_DST_ALPHA: u32 = 0x305;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_DST_COLOR: u32 = 0x306;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_TRIANGLES: u32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_TRIANGLE_STRIP: u32 = 5;

/// `cx_vk::types::BlendFactor`: the factors a GUI draw's blend resolves to.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const F_ZERO: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const F_ONE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const F_SRC_ALPHA: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const F_ONE_MINUS_SRC_ALPHA: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const F_SRC_COLOR: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const F_ONE_MINUS_SRC_COLOR: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const F_DST_COLOR: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const F_ONE_MINUS_DST_ALPHA: u8 = 7;

/// A blend key no draw has: the GL factor pair has no device twin, and the draw is not drawn.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NO_BLEND: u8 = 0xFF;
/// A topology no draw has: the primitive has no device twin, and the draw is not drawn.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NO_TOPOLOGY: u8 = 0xFF;

/// The phases a model view's draws are recorded in: the base pass, the multisampled coverage pass, the weighted
/// pair's front depth and accumulation, and the late pass that hosts the sorted blended draws.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_BASE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_COVERAGE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_FRONT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_ACCUMULATE: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_HOSTED: u8 = 4;

/// What a phase does with a draw: leave it out, draw it, or draw it with the solid half of a split blended draw
/// (`SOLID`, its alpha cut by the solid cut) or the fringe (`FRINGE`, under the negated cut).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ADMIT_SKIP: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ADMIT_DRAW: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ADMIT_SOLID: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ADMIT_FRINGE: u8 = 3;

/// A GL blend factor as the device's, or `NO_BLEND` for one the seam has no twin for.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        gl == GL_ZERO ==> r == F_ZERO,
        gl == GL_ONE ==> r == F_ONE,
        gl == GL_SRC_ALPHA ==> r == F_SRC_ALPHA,
        gl == GL_ONE_MINUS_SRC_ALPHA ==> r == F_ONE_MINUS_SRC_ALPHA,
        r == NO_BLEND || r <= F_ONE_MINUS_DST_ALPHA,
))]
pub fn factor(gl: u32) -> u8 {
    if gl == GL_ZERO {
        F_ZERO
    } else if gl == GL_ONE {
        F_ONE
    } else if gl == GL_SRC_COLOR {
        F_SRC_COLOR
    } else if gl == GL_ONE_MINUS_SRC_COLOR {
        F_ONE_MINUS_SRC_COLOR
    } else if gl == GL_SRC_ALPHA {
        F_SRC_ALPHA
    } else if gl == GL_ONE_MINUS_SRC_ALPHA {
        F_ONE_MINUS_SRC_ALPHA
    } else if gl == GL_DST_COLOR {
        F_DST_COLOR
    } else if gl == GL_ONE_MINUS_DST_ALPHA {
        F_ONE_MINUS_DST_ALPHA
    } else {
        NO_BLEND
    }
}

/// A draw's blend as a pipeline key: 0 for blending off, else `1 + src * 16 + dst` over the device's factors;
/// `NO_BLEND` when either GL factor has no twin.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !blend ==> r == 0,
        blend ==> r >= 1,
        blend && src == GL_SRC_ALPHA && dst == GL_ONE_MINUS_SRC_ALPHA ==> r == OVER,
        r == NO_BLEND || r < 128,
))]
pub fn blend_key(blend: bool, src: u32, dst: u32) -> u8 {
    if !blend {
        return 0;
    }
    let (s, d) = (factor(src), factor(dst));
    if s == NO_BLEND || d == NO_BLEND {
        return NO_BLEND;
    }
    1 + s * 16 + d
}

/// The source and destination factors of a non-zero blend key.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        key >= 1,
    ensures
        key < NO_BLEND && (key - 1) % 16 <= F_ONE_MINUS_DST_ALPHA ==> 1 + r.0 * 16 + r.1 == key,
))]
pub fn key_factors(key: u8) -> (u8, u8) {
    ((key - 1) / 16, (key - 1) % 16)
}

/// The replay's blend, GL's `BlendFunc(SRC_ALPHA, ONE_MINUS_SRC_ALPHA)`, as a key: CX's windows and the theme reveal.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OVER: u8 = 1 + F_SRC_ALPHA * 16 + F_ONE_MINUS_SRC_ALPHA;

/// A GL primitive mode as the device's topology (`cx_vk::types::Topology`), or `NO_TOPOLOGY`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        prim == GL_TRIANGLES ==> r == 0,
        prim == GL_TRIANGLE_STRIP ==> r == 1,
        prim != GL_TRIANGLES && prim != GL_TRIANGLE_STRIP ==> r == NO_TOPOLOGY,
))]
pub fn topology(prim: u32) -> u8 {
    if prim == GL_TRIANGLES {
        0
    } else if prim == GL_TRIANGLE_STRIP {
        1
    } else {
        NO_TOPOLOGY
    }
}

/// Is the draw's blend GL's usual over blend (source alpha, one minus source alpha)?
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (blend && src == GL_SRC_ALPHA && dst == GL_ONE_MINUS_SRC_ALPHA),
))]
pub fn over(blend: bool, src: u32, dst: u32) -> bool {
    blend && src == GL_SRC_ALPHA && dst == GL_ONE_MINUS_SRC_ALPHA
}

/// A mesh-arena draw of the blended class under the over blend, which a model view orders back to front: a plain
/// one, or a content one whose terms the capture kept (`has_con`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (arena && (!content || has_con) && blended && blend && src == GL_SRC_ALPHA && dst == GL_ONE_MINUS_SRC_ALPHA),
))]
pub fn sorted_alpha(arena: bool, content: bool, has_con: bool, blended: bool, blend: bool, src: u32, dst: u32) -> bool {
    arena && (!content || has_con) && blended && over(blend, src, dst)
}

/// Does the draw add its light to what is under it, the way an effect's fire ring does?
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (blend && dst == GL_ONE),
))]
pub fn additive(blend: bool, dst: u32) -> bool {
    blend && dst == GL_ONE
}

/// Does the draw want a model view's two-pass solve: an additive draw, a coverage draw while the coverage layer is
/// armed, or (with model materials on) a content or blended-class draw under the over blend?
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (blend && dst == GL_ONE) ==> r,
        !(blend && dst == GL_ONE) && !materials ==> !r,
))]
pub fn needs_solve(
    materials: bool,
    arena: bool,
    covers: bool,
    armed: bool,
    content: bool,
    blended: bool,
    blend: bool,
    src: u32,
    dst: u32,
) -> bool {
    additive(blend, dst) || (materials && arena && covers && armed) || (materials && (content || (arena && blended)) && over(blend, src, dst))
}

/// The sample count a model view's coverage draws take: 2 when the coverage knob selects at least 2 and the device
/// takes 2, else 1 (no coverage pass).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 1 || r == 2,
        r == 2 <==> (selected >= 2 && limit >= 2),
))]
pub fn model_samples(selected: i32, limit: i32) -> i32 {
    if selected >= 2 && limit >= 2 { 2 } else { 1 }
}

/// What phase `phase` of a layer does with one draw. `model` is a model view on model materials; `weighted` the draw
/// accumulates order-free; `samples` the layer's coverage samples and `covers` the draw is a coverage one; `sorted` and
/// `content` as [`sorted_alpha`] and a content draw; `split` the draw's content splits into a solid half and a fringe.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        model && weighted != (phase == PHASE_FRONT || phase == PHASE_ACCUMULATE) ==> r == ADMIT_SKIP,
        samples > 1 && covers != (phase == PHASE_COVERAGE) ==> r == ADMIT_SKIP,
        !model && samples <= 1 ==> r == ADMIT_DRAW,
        r <= ADMIT_FRINGE,
))]
pub fn admit(phase: u8, model: bool, weighted: bool, samples: i32, covers: bool, sorted: bool, content: bool, split: bool) -> u8 {
    let weighted_phase = phase == PHASE_FRONT || phase == PHASE_ACCUMULATE;
    let late = phase == PHASE_HOSTED;
    if model && weighted != weighted_phase {
        return ADMIT_SKIP;
    }
    if samples > 1 && covers != (phase == PHASE_COVERAGE) {
        return ADMIT_SKIP;
    }
    if model && !weighted_phase && !late && !content && sorted {
        return ADMIT_SKIP;
    }
    if model && !weighted_phase && content && sorted {
        if !late && !split {
            return ADMIT_SKIP;
        }
        if split {
            return if late { ADMIT_FRINGE } else { ADMIT_SOLID };
        }
    }
    ADMIT_DRAW
}

/// A CX window command's scissor in a `view_h`-tall view: its clip rectangle (top-left origin, `c*`) flipped to the
/// device's bottom-left origin, a negative size taken as empty; the whole view when it does not clip.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        -0x2000_0000 <= cy <= 0x2000_0000,
        -0x2000_0000 <= ch <= 0x2000_0000,
        -0x2000_0000 <= view_h <= 0x2000_0000,
    ensures
        !clip ==> r == (0i32, 0i32, view_w, view_h),
        clip ==> r.0 == cx && r.1 == view_h - (cy + ch) && r.2 >= 0 && r.3 >= 0,
))]
pub fn window_scissor(clip: bool, cx: i32, cy: i32, cw: i32, ch: i32, view_w: i32, view_h: i32) -> (i32, i32, i32, i32) {
    if !clip {
        return (0, 0, view_w, view_h);
    }
    (cx, view_h - (cy + ch), if cw > 0 { cw } else { 0 }, if ch > 0 { ch } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factors_and_keys() {
        assert_eq!(blend_key(false, 0x1234, 0x5678), 0, "blending off is key 0 whatever its stale factors");
        let k = blend_key(true, GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        assert_eq!(k, OVER);
        assert_eq!(key_factors(k), (F_SRC_ALPHA, F_ONE_MINUS_SRC_ALPHA));
        assert_eq!(blend_key(true, 0x304, GL_ONE), NO_BLEND, "DST_ALPHA has no twin");
        for gl in [GL_ZERO, GL_ONE, GL_SRC_COLOR, GL_ONE_MINUS_SRC_COLOR, GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA, GL_DST_COLOR, GL_ONE_MINUS_DST_ALPHA] {
            for gl2 in [GL_ZERO, GL_ONE, GL_DST_COLOR] {
                let k = blend_key(true, gl, gl2);
                assert_eq!(key_factors(k), (factor(gl), factor(gl2)));
            }
        }
        assert_eq!(topology(GL_TRIANGLES), 0);
        assert_eq!(topology(GL_TRIANGLE_STRIP), 1);
        assert_eq!(topology(6), NO_TOPOLOGY, "a fan is not assembled");
    }

    #[test]
    fn solve_wants_light_and_material_alpha() {
        let (sa, isa) = (GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        assert!(needs_solve(false, false, false, false, false, false, true, sa, GL_ONE), "an additive draw always does");
        assert!(!needs_solve(true, false, false, false, false, false, true, sa, isa), "stock controls keep the original path");
        assert!(needs_solve(true, false, false, false, true, false, true, sa, isa), "model material alpha resolves when on");
        assert!(!needs_solve(false, false, false, false, true, false, true, sa, isa), "...and only then");
        assert!(needs_solve(true, true, true, true, false, false, false, 0, 0), "an armed coverage draw does");
        assert!(!needs_solve(true, true, true, false, false, false, false, 0, 0), "...not when the layer is idle");
        assert!(!additive(false, GL_ONE), "blending off adds nothing");
    }

    #[test]
    fn phases() {
        // a sorted plain draw sits out the base pass and draws late
        assert_eq!(admit(PHASE_BASE, true, false, 1, false, true, false, false), ADMIT_SKIP);
        assert_eq!(admit(PHASE_HOSTED, true, false, 1, false, true, false, false), ADMIT_DRAW);
        // a hosted content draw: split into a solid half in the base pass and the fringe late
        assert_eq!(admit(PHASE_BASE, true, false, 1, false, true, true, true), ADMIT_SOLID);
        assert_eq!(admit(PHASE_HOSTED, true, false, 1, false, true, true, true), ADMIT_FRINGE);
        assert_eq!(admit(PHASE_BASE, true, false, 1, false, true, true, false), ADMIT_SKIP);
        assert_eq!(admit(PHASE_HOSTED, true, false, 1, false, true, true, false), ADMIT_DRAW);
        // weighted draws are only the weighted pair's
        assert_eq!(admit(PHASE_FRONT, true, true, 1, false, true, false, false), ADMIT_DRAW);
        assert_eq!(admit(PHASE_BASE, true, true, 1, false, true, false, false), ADMIT_SKIP);
        assert_eq!(admit(PHASE_ACCUMULATE, true, false, 1, false, false, false, false), ADMIT_SKIP);
        // coverage draws are only the coverage pass's once it runs multisampled
        assert_eq!(admit(PHASE_COVERAGE, true, false, 2, true, false, false, false), ADMIT_DRAW);
        assert_eq!(admit(PHASE_BASE, true, false, 2, true, false, false, false), ADMIT_SKIP);
        assert_eq!(admit(PHASE_BASE, true, false, 1, true, false, false, false), ADMIT_DRAW);
        // outside a model view everything draws
        assert_eq!(admit(PHASE_BASE, false, true, 1, false, true, true, false), ADMIT_DRAW);
        assert_eq!(model_samples(4, 8), 2);
        assert_eq!(model_samples(1, 8), 1);
        assert_eq!(model_samples(4, 1), 1);
    }

    #[test]
    fn window_scissors_flip() {
        assert_eq!(window_scissor(false, 5, 6, 7, 8, 800, 600), (0, 0, 800, 600));
        assert_eq!(window_scissor(true, 10, 20, 100, 50, 800, 600), (10, 530, 100, 50));
        assert_eq!(window_scissor(true, 10, 20, -3, -4, 800, 600), (10, 584, 0, 0));
    }
}
