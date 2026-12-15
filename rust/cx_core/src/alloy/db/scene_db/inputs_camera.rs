//! Verus-verified `DbCamera`, `DbKeyhole`, `DbInputs` / `DbInputs.Flicker`, `DbGui`,
//! `RenderSnapshot`, and `FrameHoist` pure state, clamping, and NaN/Inf-safe projection math
//! (`managed/Alloy/Db/DbCamera.cs`, `DbKeyhole.cs`, `DbInputs.cs`, `DbInputs.Flicker.cs`,
//! `DbGui.cs`, `RenderSnapshot.cs`, `FrameHoist.cs`).

use crate::math::{
    abs_f32, atan2_f32, clamp_f32, max_f32, min_f32, q_conj, quat_transform, round_ties_even_f32,
    sin_f32, sqrt_f32, tan_f32, v3_len, v3_norm, v3_sub,
};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::{
    CamClipRect, CamDepthRangeF32, CamPickSegOut, CamRectF32, FlickerEvalOut, FlickerPulseOut,
    GuiServerLanesOut, HoistFogSelect, KeyholeCorridorOut, SnapPingPong, Vec3F32,
    CAM_DEPTH_GUI_BACK, CAM_DEPTH_GUI_FRONT, CAM_DEPTH_WORLD, CAM_GUI_BACK_FAR, CAM_GUI_BACK_NEAR,
    CAM_GUI_FRONT_FAR, CAM_GUI_FRONT_NEAR, CAM_ORTHO_UNITS_PER_PIXEL, CAM_UPSCALE_EPS,
    FLICKER_PULSE_SLACK, FOG_PATH_AREA, FOG_PATH_COLUMNS, FOG_PATH_NONE, FOG_PATH_SHELL,
    LIT_ANIM_MUL, LIT_ANIM_RADIUS, SCENE_MAX_PARTS,
};

// ===========================================================================
// 1. DbCamera / DbGui / RenderSnapshot / FrameHoist / DbInputs (Verus-verified)
// ===========================================================================

/// Overflow-safe viewport clipping (`DbCamera.ClipToScreen`).
/// Fixes C# signed `i32` overflow in `v.X + v.W > screenW` / `v.Y + v.H > screenH`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.x == x && r.y == y,
        (screen_w > 0 && screen_h > 0 && y < screen_h && (y as int) + (h as int) > screen_h as int
            && (screen_h as int) - (y as int) <= i32::MAX as int)
            ==> r.h as int == (screen_h as int) - (y as int),
        (screen_w > 0 && screen_h > 0 && (y >= screen_h || (y as int) + (h as int) <= screen_h as int))
            ==> r.h == h,
        (screen_w > 0 && screen_h > 0 && x < screen_w && (x as int) + (w as int) > screen_w as int
            && (screen_w as int) - (x as int) <= i32::MAX as int)
            ==> r.w as int == (screen_w as int) - (x as int),
        (screen_w > 0 && screen_h > 0 && (x >= screen_w || (x as int) + (w as int) <= screen_w as int))
            ==> r.w == w,
        (screen_w <= 0 || screen_h <= 0) ==> (r.w == w && r.h == h),
))]
pub const fn cam_clip_to_screen(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    screen_w: i32,
    screen_h: i32,
) -> CamClipRect {
    if screen_w <= 0 || screen_h <= 0 {
        return CamClipRect { x, y, w, h };
    }
    let mut out_w = w;
    let mut out_h = h;
    let yh = (y as i64) + (h as i64);
    let sy = (screen_h as i64) - (y as i64);
    if yh > (screen_h as i64) && sy > 0 && sy <= (i32::MAX as i64) {
        out_h = sy as i32;
    }
    let xw = (x as i64) + (w as i64);
    let sx = (screen_w as i64) - (x as i64);
    if xw > (screen_w as i64) && sx > 0 && sx <= (i32::MAX as i64) {
        out_w = sx as i32;
    }
    CamClipRect {
        x,
        y,
        w: out_w,
        h: out_h,
    }
}

/// Whether a `ViewUpscale` mode integer enables `Camera::ModifyGUIMatrix` (modes `1..=7`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (valid && 1 <= mode && mode <= 7),
))]
pub const fn cam_has_gui_model_mode(valid: bool, mode: i32) -> bool {
    valid && mode >= 1 && mode <= 7
}

/// ASCII lowercase helper (`'A'..='Z' -> 'a'..='z'`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (b'A' <= b && b <= b'Z') ==> r == (b + 32u8),
        !(b'A' <= b && b <= b'Z') ==> r == b,
))]
pub const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

/// Case-insensitive ASCII prefix match stopping at NUL (`DbGui.Prefix`), strictly bounded by slice lengths.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(matched =>
    ensures
        prefix.len() > haystack.len() ==> !matched,
        prefix.len() == 0 ==> matched,
))]
pub fn gui_prefix_eq_ascii_ci(haystack: &[u8], prefix: &[u8]) -> bool {
    let plen = prefix.len();
    if plen > haystack.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < plen {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= plen,
                plen == prefix.len(),
                plen <= haystack.len(),
            ]);
            verus_builtin::decreases(plen - i);
        });
        let h = haystack[i];
        if h == 0 {
            return false;
        }
        if ascii_lower(h) != ascii_lower(prefix[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// Case-sensitive prefix match stopping at NUL (`DbCamera.DepthRange` `StringComparison.Ordinal`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(matched =>
    ensures
        prefix.len() > haystack.len() ==> !matched,
        prefix.len() == 0 ==> matched,
))]
pub fn ascii_starts_with_cs(haystack: &[u8], prefix: &[u8]) -> bool {
    let plen = prefix.len();
    if plen > haystack.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < plen {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= plen,
                plen == prefix.len(),
                plen <= haystack.len(),
            ]);
            verus_builtin::decreases(plen - i);
        });
        let h = haystack[i];
        if h == 0 || h != prefix[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Classify a scene name and FOV into `DbCamera.DepthRange` slice:
/// `0 = World (0..1)`, `1 = GUI back (0.021..0.1)`, `2 = GUI front overlay (0..0.02)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cls =>
    ensures
        cls == CAM_DEPTH_WORLD || cls == CAM_DEPTH_GUI_BACK || cls == CAM_DEPTH_GUI_FRONT,
))]
pub fn cam_depth_class(fovy_is_zero: bool, scene_name: &[u8]) -> u8 {
    let p_gui: [u8; 8] = [b's', b'c', b'e', b'n', b'e', b'G', b'U', b'I'];
    let is_gui = fovy_is_zero || ascii_starts_with_cs(scene_name, &p_gui);
    if !is_gui {
        return CAM_DEPTH_WORLD;
    }
    let p_mouse: [u8; 21] = [
        b's', b'c', b'e', b'n', b'e', b'G', b'U', b'I', b'_', b'M', b'o', b'u', b's', b'e', b'O',
        b'v', b'e', b'r', b'l', b'a', b'y',
    ];
    let p_over: [u8; 16] = [
        b's', b'c', b'e', b'n', b'e', b'G', b'U', b'I', b'_', b'O', b'v', b'e', b'r', b'l', b'a',
        b'y',
    ];
    let p_vid: [u8; 20] = [
        b's', b'c', b'e', b'n', b'e', b'G', b'U', b'I', b'_', b'p', b'n', b'l', b'_', b'v', b'i',
        b'd', b'o', b'p', b't', b's',
    ];
    let p_conn: [u8; 24] = [
        b's', b'c', b'e', b'n', b'e', b'G', b'U', b'I', b'_', b'P', b'N', b'L', b'_', b'C', b'O',
        b'N', b'N', b'E', b'C', b'T', b'S', b'T', b'A', b'T',
    ];
    let p_ok: [u8; 20] = [
        b's', b'c', b'e', b'n', b'e', b'G', b'U', b'I', b'_', b'P', b'N', b'L', b'_', b'U', b'T',
        b'I', b'L', b'_', b'O', b'K',
    ];
    if ascii_starts_with_cs(scene_name, &p_mouse)
        || ascii_starts_with_cs(scene_name, &p_over)
        || ascii_starts_with_cs(scene_name, &p_vid)
        || ascii_starts_with_cs(scene_name, &p_conn)
        || ascii_starts_with_cs(scene_name, &p_ok)
    {
        CAM_DEPTH_GUI_FRONT
    } else {
        CAM_DEPTH_GUI_BACK
    }
}

/// Whether GUI textures load synchronously (`DbGui.ShouldSyncTextures`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(sync =>
    ensures
        sync == (load_screen || load_panel || !in_module),
))]
pub const fn gui_should_sync_textures(
    load_screen: bool,
    in_module: bool,
    load_panel: bool,
) -> bool {
    load_screen || load_panel || !in_module
}

/// Whether a GUI part's texel alpha represents coverage (`DbGui.TexelAlphaIsCoverage`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cov =>
    ensures
        cov == !(lit_scene && (plt || env_mapped)),
))]
pub const fn gui_texel_alpha_is_coverage(lit_scene: bool, plt: bool, env_mapped: bool) -> bool {
    !(lit_scene && (plt || env_mapped))
}

#[cfg(verus_keep_ghost)]
verus! {
    pub open spec fn snap_ping_pong_wf(st: &SnapPingPong) -> bool {
        (st.building == 0u8 || st.building == 1u8)
            && (st.published == 0u8 || st.published == 1u8)
            && (st.has_published == 0u8 || st.has_published == 1u8)
            && (st.stopping == 0u8 || st.stopping == 1u8)
            && (st.has_published == 1u8 ==> st.building != st.published)
    }
}

/// Initialize the double-buffered snapshot ping-pong state (`RenderSnapshot`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(st =>
    ensures
        snap_ping_pong_wf(&st),
        st.building == 0u8,
        st.has_published == 0u8,
        st.stopping == 0u8,
))]
pub const fn snap_ping_pong_init() -> SnapPingPong {
    SnapPingPong {
        building: 0,
        published: 1,
        has_published: 0,
        stopping: 0,
    }
}

/// Publish the current `building` frame and flip `building` to the other slot atomically.
/// Proves the ADR 0028 non-aliasing invariant: whenever `has_published == 1`, `building != published`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(published_slot =>
    requires
        snap_ping_pong_wf(old(st)),
        old(st).has_published == 0u8 || old(st).stopping == 1u8,
    ensures
        snap_ping_pong_wf(final(st)),
        published_slot == old(st).building,
        final(st).published == old(st).building,
        final(st).building != final(st).published,
        final(st).has_published == 1u8,
))]
pub fn snap_ping_pong_publish(st: &mut SnapPingPong) -> u8 {
    let pub_slot = st.building;
    st.building = if pub_slot == 0 { 1 } else { 0 };
    st.published = pub_slot;
    st.has_published = 1;
    pub_slot
}

/// Release the published frame back to the ping-pong pool (`RenderSnapshot.Release`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        snap_ping_pong_wf(old(st)),
    ensures
        snap_ping_pong_wf(final(st)),
        final(st).has_published == 0u8,
        final(st).building == old(st).building,
))]
pub fn snap_ping_pong_release(st: &mut SnapPingPong) {
    st.has_published = 0;
}

/// Fog-source resolution priority (`FrameHoist.FoldFog`):
/// 1 = Area scene (`HaveArea && HaveAreaScene`), 2 = Scene DB columns (`!has_shell`),
/// 3 = Scene engine shell (`has_shell`), 0 = None.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.on == 0u8 || r.on == 1u8,
        0 <= r.path && r.path <= 3,
        (have_area && have_area_scene) ==> (r.path == FOG_PATH_AREA && r.on == 1u8),
        (!(have_area && have_area_scene) && !scene_valid) ==> (r.path == FOG_PATH_NONE && r.on == 0u8),
        (!(have_area && have_area_scene) && scene_valid && !has_shell) ==> (
            r.path == FOG_PATH_COLUMNS && r.on == (if col_fog_on { 1u8 } else { 0u8 })
        ),
        (!(have_area && have_area_scene) && scene_valid && has_shell) ==> (
            r.path == FOG_PATH_SHELL && r.on == (if shell_fog_on { 1u8 } else { 0u8 })
        ),
))]
pub const fn hoist_select_fog_path(
    have_area: bool,
    have_area_scene: bool,
    scene_valid: bool,
    has_shell: bool,
    col_fog_on: bool,
    shell_fog_on: bool,
) -> HoistFogSelect {
    if have_area && have_area_scene {
        return HoistFogSelect {
            path: FOG_PATH_AREA,
            on: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    if !scene_valid {
        return HoistFogSelect {
            path: FOG_PATH_NONE,
            on: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    if !has_shell {
        return HoistFogSelect {
            path: FOG_PATH_COLUMNS,
            on: if col_fog_on { 1 } else { 0 },
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    HoistFogSelect {
        path: FOG_PATH_SHELL,
        on: if shell_fog_on { 1 } else { 0 },
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Stable light-record identity (`DbInputs.LitId`), strictly past `[1..=SCENE_MAX_PARTS]` so
/// tile lights and object light parts never collide.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(id =>
    requires
        lit >= 0,
    ensures
        id > SCENE_MAX_PARTS as i64,
        id == (SCENE_MAX_PARTS as i64) + 1 + (lit as i64),
))]
pub const fn db_inputs_lit_id(lit: i32) -> i64 {
    (SCENE_MAX_PARTS as i64) + 1 + (lit as i64)
}

/// Overflow-safe side-table doubling (`DbInputs.PartCreated`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    requires
        max_cap > 0,
        cur <= max_cap,
    ensures
        next <= max_cap,
        cur < max_cap ==> next > cur,
        cur == max_cap ==> next == max_cap,
))]
pub const fn db_inputs_next_table_cap(cur: usize, max_cap: usize) -> usize {
    if cur == 0 {
        if max_cap < 256 { max_cap } else { 256 }
    } else if cur >= max_cap / 2 {
        max_cap
    } else {
        cur * 2
    }
}

/// Overflow-safe controller track stride (`DbInputs.Flicker.IsPulse`).
/// Fixes C# signed `int` overflow when `columns` is large and `bezier == true`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(stride =>
    ensures
        stride >= 1u64,
        !bezier ==> stride == (if columns < 1 { 1u64 } else { columns as u64 }),
        bezier ==> stride == (if columns < 1 { 1u64 } else { columns as u64 }) * 3u64,
))]
pub const fn flicker_pulse_stride(columns: i32, bezier: bool) -> u64 {
    let cols: u64 = if columns < 1 { 1 } else { columns as u64 };
    if bezier { cols * 3 } else { cols }
}

// ===========================================================================
// Verus End-to-End Formal Contract Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves `RenderSnapshot` ping-pong publish/release never aliases `building` and `published`.
    pub fn prove_snap_ping_pong_never_aliases() {
        let mut st = snap_ping_pong_init();
        let p0 = snap_ping_pong_publish(&mut st);
        assert(p0 == 0u8 && st.published == 0u8 && st.building == 1u8 && st.has_published == 1u8);
        snap_ping_pong_release(&mut st);
        assert(st.has_published == 0u8 && st.building == 1u8);
        let p1 = snap_ping_pong_publish(&mut st);
        assert(p1 == 1u8 && st.published == 1u8 && st.building == 0u8 && st.has_published == 1u8);
    }

    /// Proves `cam_clip_to_screen` overflow safety and `hoist_select_fog_path` strict priority.
    pub fn prove_cam_clip_and_hoist_fog_invariants() {
        let clipped = cam_clip_to_screen(0, 100, 8192, 600, 1920, 1080);
        assert(clipped.w == 1920 && clipped.h == 600);

        let ov = cam_clip_to_screen(100, 100, i32::MAX, i32::MAX, 1920, 1080);
        assert(ov.w == 1820 && ov.h == 980);

        let f_area = hoist_select_fog_path(true, true, true, true, false, false);
        assert(f_area.path == FOG_PATH_AREA && f_area.on == 1u8);
        let f_none = hoist_select_fog_path(true, false, false, false, true, true);
        assert(f_none.path == FOG_PATH_NONE && f_none.on == 0u8);
    }
}

// ===========================================================================
// 2. NaN/Inf-Safe Camera, Keyhole, Flicker, GUI & Snapshot Math (`verifier::external`)
// ===========================================================================

/// Sanitize viewport width/height (`DbCamera.SetViewPort`), fixing NaN bypassing `<= 0f`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cam_sanitize_extent(v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 { 1.0 } else { v }
}

/// Compute `DbCamera.Rect`, fixing div-by-zero when `gui_scale <= 0` or NaN.
#[inline]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cam_rect(
    has_own: bool,
    cx: f32,
    cy: f32,
    cw: f32,
    ch: f32,
    vp_x: f32,
    vp_y: f32,
    vp_w: f32,
    vp_h: f32,
    gui_scale: f32,
) -> CamRectF32 {
    let (mut x, mut y, mut w, mut h) = if has_own {
        (cx, cy, cw, ch)
    } else {
        (vp_x, vp_y, vp_w, vp_h)
    };
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() {
        return CamRectF32 {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
    }
    if !gui_scale.is_finite() || gui_scale <= 0.0 || abs_f32(gui_scale - 1.0) < CAM_UPSCALE_EPS {
        return CamRectF32 { x, y, w, h };
    }
    let nw = w / gui_scale;
    let nh = h / gui_scale;
    x += (w - nw) * 0.5;
    y += (h - nh) * 0.5;
    w = nw;
    h = nh;
    CamRectF32 { x, y, w, h }
}

/// Map `cam_depth_class` output (`0/1/2`) to `(near, far)` depth slice (`DbCamera.DepthRange`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cam_depth_range(class: u8) -> CamDepthRangeF32 {
    if class == CAM_DEPTH_GUI_FRONT {
        CamDepthRangeF32 {
            near: CAM_GUI_FRONT_NEAR,
            far: CAM_GUI_FRONT_FAR,
        }
    } else if class == CAM_DEPTH_GUI_BACK {
        CamDepthRangeF32 {
            near: CAM_GUI_BACK_NEAR,
            far: CAM_GUI_BACK_FAR,
        }
    } else {
        CamDepthRangeF32 {
            near: 0.0,
            far: 1.0,
        }
    }
}

/// NaN-safe `DbCamera.PickFar`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cam_pick_far(cam_far: f32, render_far: f32) -> f32 {
    let a = if cam_far.is_finite() && cam_far > 0.0 {
        cam_far
    } else {
        0.0
    };
    let b = if render_far.is_finite() && render_far > 0.0 {
        render_far
    } else {
        0.0
    };
    max_f32(a, b)
}

/// NaN/div-by-zero-safe `DbCamera.MapToScreen`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn cam_map_to_screen(
    world: [f32; 3],
    cam_pos: [f32; 3],
    cam_rot_xyzw: [f32; 4],
    fov_deg: f32,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
    normalized: bool,
) -> Vec3F32 {
    let zero = Vec3F32 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    if !world[0].is_finite()
        || !world[1].is_finite()
        || !world[2].is_finite()
        || !cam_pos[0].is_finite()
        || !cam_pos[1].is_finite()
        || !cam_pos[2].is_finite()
        || !cam_rot_xyzw[0].is_finite()
        || !cam_rot_xyzw[1].is_finite()
        || !cam_rot_xyzw[2].is_finite()
        || !cam_rot_xyzw[3].is_finite()
        || !fov_deg.is_finite()
        || fov_deg <= 0.0
        || fov_deg >= 180.0
        || !rx.is_finite()
        || !ry.is_finite()
        || !rw.is_finite()
        || !rh.is_finite()
    {
        return zero;
    }
    if normalized && (rw == 0.0 || rh == 0.0) {
        return zero;
    }
    let rel = v3_sub(world, cam_pos);
    let p = quat_transform(q_conj(cam_rot_xyzw), rel);
    if !p[2].is_finite() || p[2] == 0.0 {
        return zero;
    }
    let tan_half = tan_f32(fov_deg * (core::f32::consts::PI / 360.0));
    if !tan_half.is_finite() || abs_f32(tan_half) < 1e-12 {
        return zero;
    }
    let t = -1.0 / p[2];
    let half = rh * 0.5;
    let scale = half / tan_half;
    let mut sx = p[0] * t * scale + rw * 0.5 + rx;
    let mut sy = p[1] * t * scale + half + ry;
    if normalized {
        sx /= rw;
        sy = 1.0 - sy / rh;
    }
    if !sx.is_finite() || !sy.is_finite() {
        return zero;
    }
    Vec3F32 {
        x: sx,
        y: sy,
        z: p[2],
    }
}

/// NaN/div-by-zero-safe `DbCamera.MouseDir`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn cam_mouse_dir(
    px: i32,
    py: i32,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
    fov_deg: f32,
    cam_rot_xyzw: [f32; 4],
) -> Vec3F32 {
    let zero = Vec3F32 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    if !rx.is_finite()
        || !ry.is_finite()
        || !rw.is_finite()
        || !rh.is_finite()
        || rh <= 0.0
        || !fov_deg.is_finite()
        || fov_deg <= 0.0
        || fov_deg >= 180.0
        || !cam_rot_xyzw[0].is_finite()
        || !cam_rot_xyzw[1].is_finite()
        || !cam_rot_xyzw[2].is_finite()
        || !cam_rot_xyzw[3].is_finite()
    {
        return zero;
    }
    let t = tan_f32(fov_deg * (core::f32::consts::PI / 360.0));
    if !t.is_finite() {
        return zero;
    }
    let half = rh * 0.5;
    let d_local = [
        ((px as f32) - rx - rw * 0.5) * t / half,
        ((py as f32) - ry - half) * t / half,
        -1.0,
    ];
    let d = v3_norm(quat_transform(cam_rot_xyzw, d_local));
    if !d[0].is_finite() || !d[1].is_finite() || !d[2].is_finite() {
        return zero;
    }
    Vec3F32 {
        x: d[0],
        y: d[1],
        z: d[2],
    }
}

/// NaN/div-by-zero-safe orthographic `DbCamera.PickSegment` arm.
/// Fixes div-by-zero when `has_gui_model && up_scale <= 0`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn cam_pick_segment_ortho(
    px: i32,
    py: i32,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
    grow: f32,
    has_gui_model: bool,
    up_scale: f32,
    pick_x: f32,
    pick_y: f32,
    cam_pos: [f32; 3],
    near: f32,
    far_ortho: f32,
) -> CamPickSegOut {
    let invalid = CamPickSegOut {
        valid: 0,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        fx: 0.0,
        fy: 0.0,
        fz: 0.0,
        tx: 0.0,
        ty: 0.0,
        tz: 0.0,
    };
    if !rx.is_finite()
        || !ry.is_finite()
        || !rw.is_finite()
        || !rh.is_finite()
        || rw <= 0.0
        || rh <= 0.0
        || !grow.is_finite()
        || grow <= 0.0
        || !cam_pos[0].is_finite()
        || !cam_pos[1].is_finite()
        || !cam_pos[2].is_finite()
        || !near.is_finite()
        || !far_ortho.is_finite()
    {
        return invalid;
    }
    let mut sx = px as f32;
    let mut sy = py as f32;
    if has_gui_model {
        if !up_scale.is_finite() || up_scale <= 0.0 || !pick_x.is_finite() || !pick_y.is_finite() {
            return invalid;
        }
        sx = sx / up_scale + pick_x;
        sy = sy / up_scale + pick_y;
    }
    let cx = sx - rx;
    let cy = sy - ry;
    if !cx.is_finite() || !cy.is_finite() || cx < 0.0 || cy < 0.0 || cx >= rw * grow || cy >= rh * grow {
        return invalid;
    }
    let wx = (cx + 0.5) * CAM_ORTHO_UNITS_PER_PIXEL + cam_pos[0];
    let wy = (cy + 0.5) * CAM_ORTHO_UNITS_PER_PIXEL + cam_pos[1];
    let fz = cam_pos[2] - near;
    let tz = cam_pos[2] - near - far_ortho;
    if !wx.is_finite() || !wy.is_finite() || !fz.is_finite() || !tz.is_finite() {
        return invalid;
    }
    CamPickSegOut {
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        fx: wx,
        fy: wy,
        fz,
        tx: wx,
        ty: wy,
        tz,
    }
}

/// NaN/Inf-safe `DbKeyhole.PitchOf` in degrees (`0` straight down, `90` level).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn keyhole_pitch_deg(eye: [f32; 3], player: [f32; 3]) -> f32 {
    if !eye[0].is_finite()
        || !eye[1].is_finite()
        || !eye[2].is_finite()
        || !player[0].is_finite()
        || !player[1].is_finite()
        || !player[2].is_finite()
    {
        return 0.0;
    }
    let dx = eye[0] - player[0];
    let dy = eye[1] - player[1];
    let dz = eye[2] - player[2];
    let hsq = (dx as f64) * (dx as f64) + (dy as f64) * (dy as f64);
    let horiz = if hsq.is_finite() && hsq > 0.0 {
        sqrt_f32(hsq as f32)
    } else {
        0.0
    };
    let rad = atan2_f32(horiz, dz);
    if !rad.is_finite() {
        return 0.0;
    }
    rad * (180.0 / core::f32::consts::PI)
}

/// NaN/Inf-safe conservative keyhole corridor AABB (`DbKeyhole.TryCorridorBounds`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn keyhole_corridor_bounds(
    eye: [f32; 3],
    target: [f32; 3],
    fov_deg: f32,
    cut: f32,
) -> KeyholeCorridorOut {
    let invalid = KeyholeCorridorOut {
        valid: 0,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        min_x: 0.0,
        max_x: 0.0,
        min_y: 0.0,
        max_y: 0.0,
        max_z: 0.0,
    };
    if !eye[0].is_finite()
        || !eye[1].is_finite()
        || !eye[2].is_finite()
        || !target[0].is_finite()
        || !target[1].is_finite()
        || !target[2].is_finite()
        || !cut.is_finite()
    {
        return invalid;
    }
    let dist = v3_len(v3_sub(target, eye));
    if !dist.is_finite() {
        return invalid;
    }
    let safe_fov = if fov_deg.is_finite() {
        clamp_f32(fov_deg, 15.0, 120.0)
    } else {
        45.0
    };
    let margin = max_f32(4.0, dist * tan_f32(safe_fov * (core::f32::consts::PI / 360.0)) * 1.25 + 4.0);
    if !margin.is_finite() {
        return invalid;
    }
    let min_x = min_f32(eye[0], target[0]) - margin;
    let max_x = max_f32(eye[0], target[0]) + margin;
    let min_y = min_f32(eye[1], target[1]) - margin;
    let max_y = max_f32(eye[1], target[1]) + margin;
    let max_z = max_f32(eye[2], target[2]) + margin;
    if !min_x.is_finite()
        || !max_x.is_finite()
        || !min_y.is_finite()
        || !max_y.is_finite()
        || !max_z.is_finite()
    {
        return invalid;
    }
    KeyholeCorridorOut {
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        min_x,
        max_x,
        min_y,
        max_y,
        max_z,
    }
}

/// Overflow- and Inf-safe pulse-track classifier (`DbInputs.Flicker.IsPulse`).
/// Fixes `n * stride` signed overflow and `+Inf` key acceptance in C#.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn flicker_is_pulse(
    values: &[f32],
    n_keys: usize,
    columns: i32,
    bezier: bool,
) -> FlickerPulseOut {
    let nope = FlickerPulseOut {
        is_pulse: 0,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        lo: f32::MAX,
        hi: 0.0,
    };
    if n_keys < 3 {
        return nope;
    }
    let stride_u64 = flicker_pulse_stride(columns, bezier);
    let Ok(stride) = usize::try_from(stride_u64) else {
        return nope;
    };
    let Some(need) = n_keys.checked_mul(stride) else {
        return nope;
    };
    if values.len() < need {
        return nope;
    }
    let mut lo = f32::MAX;
    let mut hi = 0.0f32;
    let mut up = false;
    let mut down = false;
    let mut prev = values[0];
    for k in 0..n_keys {
        let v = values[k * stride];
        if !v.is_finite() || !(v > 0.0) {
            return nope;
        }
        lo = min_f32(lo, v);
        hi = max_f32(hi, v);
        if k > 0 {
            if v > prev {
                up = true;
            }
            if v < prev {
                down = true;
            }
        }
        prev = v;
    }
    if up && down && lo <= hi && hi > 0.0 {
        FlickerPulseOut {
            is_pulse: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            lo,
            hi,
        }
    } else {
        nope
    }
}

/// Whether `v` lies inside an authored pulse range `[lo*(1-slack), hi*(1+slack)]` (`DbInputs.In`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn flicker_in_pulse(lo: f32, hi: f32, v: f32) -> bool {
    lo.is_finite()
        && hi.is_finite()
        && v.is_finite()
        && hi > 0.0
        && lo <= hi
        && v >= lo * (1.0 - FLICKER_PULSE_SLACK)
        && v <= hi * (1.0 + FLICKER_PULSE_SLACK)
}

/// NaN/Inf-safe, clamped flicker wave (`DbInputs.Wave`), guaranteed within `[1 - clamp(depth, 0, 1), 1]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn flicker_wave(t: f32, phase: f32, depth: f32) -> f32 {
    if !depth.is_finite() || depth <= 0.0 {
        return 1.0;
    }
    let d = clamp_f32(depth, 0.0, 1.0);
    if !t.is_finite() || !phase.is_finite() {
        return 1.0;
    }
    let n = 0.5 * sin_f32(t * 7.3 + phase)
        + 0.3 * sin_f32(t * 13.7 + phase * 2.1)
        + 0.2 * sin_f32(t * 23.1 + phase * 3.3);
    let nc = clamp_f32(n, -1.0, 1.0);
    let w = 1.0 - d * 0.5 * (1.0 - nc);
    clamp_f32(w, 1.0 - d, 1.0)
}

/// Deterministic Knuth-hashed phase from a light id (`DbInputs.Flicker`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn flicker_phase_from_id(id_raw: i64) -> f32 {
    let h = (id_raw as u32).wrapping_mul(2_654_435_761u32);
    (h as f32) * (core::f32::consts::TAU / 4_294_967_296.0)
}

/// Full flicker step (`DbInputs.Flicker`): clamps animated radius/multiplier to pulse peaks and computes wave.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn flicker_eval(
    mut radius: f32,
    mut multiplier: f32,
    anim_flags: u8,
    r_lo: f32,
    r_hi: f32,
    m_lo: f32,
    m_hi: f32,
    amp: f32,
    time_s: f32,
    speed: f32,
    id_raw: i64,
    suppress_wave: bool,
) -> FlickerEvalOut {
    let passthrough = FlickerEvalOut {
        flickered: 0,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        radius,
        multiplier,
        keep: 1.0,
        phase: 0.0,
        wave: 1.0,
    };
    if !amp.is_finite() || amp <= 0.0 || (anim_flags & (LIT_ANIM_RADIUS | LIT_ANIM_MUL)) == 0 {
        return passthrough;
    }
    let mut keep = 1.0f32;
    if (anim_flags & LIT_ANIM_RADIUS) != 0 && flicker_in_pulse(r_lo, r_hi, radius) {
        keep *= r_lo / r_hi;
        radius = r_hi;
    }
    if (anim_flags & LIT_ANIM_MUL) != 0 && flicker_in_pulse(m_lo, m_hi, multiplier) {
        keep *= m_lo / m_hi;
        multiplier = m_hi;
    }
    if !keep.is_finite() || keep >= 1.0 {
        return passthrough;
    }
    let phase = flicker_phase_from_id(id_raw);
    let depth = clamp_f32((1.0 - keep) * amp, 0.0, 1.0);
    let wave = if suppress_wave {
        1.0
    } else {
        let wt = if time_s.is_finite() && speed.is_finite() {
            time_s * speed
        } else {
            0.0
        };
        flicker_wave(wt, phase, depth)
    };
    FlickerEvalOut {
        flickered: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        radius,
        multiplier,
        keep,
        phase,
        wave,
    }
}

/// Server-lit GUI ambient/colour lanes (`DbGui.ServerLanes`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn gui_server_lanes(
    amb: [f32; 3],
    col: [f32; 3],
    tint: [f32; 4],
    alpha: f32,
) -> GuiServerLanesOut {
    let f = |v: f32| if v.is_finite() { v } else { 0.0 };
    let tx = f(tint[0]);
    let ty = f(tint[1]);
    let tz = f(tint[2]);
    GuiServerLanesOut {
        amb_x: f(amb[0]) * tx,
        amb_y: f(amb[1]) * ty,
        amb_z: f(amb[2]) * tz,
        amb_w: 1.0,
        col_x: f(col[0]) * tx,
        col_y: f(col[1]) * ty,
        col_z: f(col[2]) * tz,
        col_w: f(alpha),
    }
}

/// Accept a fog-widened far clip only when finite and strictly greater than `cur_far` (`RenderSnapshot.ReachFog`).
/// Fixes `+Inf` far clip corrupting perspective projection matrices.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn snap_reach_far_accept(cur_far: f32, candidate_far: f32) -> f32 {
    if candidate_far.is_finite() && cur_far.is_finite() && candidate_far > cur_far {
        candidate_far
    } else {
        cur_far
    }
}

/// Fog-note delta predicate (`SceneFeed.FogNoteState.Moved`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn hoist_fog_moved(now: f32, said: f32, step: f32) -> bool {
    if now.is_nan() != said.is_nan() {
        return true;
    }
    if now.is_nan() {
        return false;
    }
    let s = if step.is_finite() && step >= 0.0 {
        step
    } else {
        0.0
    };
    abs_f32(now - said) >= s
}

/// NaN/overflow-safe `DbInputs.Quantise` + `Mix` step for `LightmapKey`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn db_inputs_quantise_mix(h: u64, v: f32) -> u64 {
    let q: u64 = if !v.is_finite() {
        0
    } else {
        let scaled = (v as f64) * 10_000.0;
        let clamped = if scaled > 9.0e15 {
            9.0e15
        } else if scaled < -9.0e15 {
            -9.0e15
        } else {
            scaled
        };
        let abs_clamped = if clamped >= 0.0 { clamped } else { -clamped };
        let rounded = if abs_clamped < 8_388_608.0 {
            round_ties_even_f32(clamped as f32) as i64
        } else {
            clamped as i64
        };
        rounded as u64
    };
    h ^ q
        .wrapping_add(0x9E37_79B9_7F4A_7C15u64)
        .wrapping_add(h << 6)
        .wrapping_add(h >> 2)
}
