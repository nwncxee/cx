//! Pure `#![no_std]` waterfall detection, plunge-line extraction, and spray-zone sampling
//! for Alloy's GPU fluid water simulation (`managed/Alloy/Pass/FluidWater.cs`,
//! `managed/Alloy/AlloyRenderer.VkFluidWater.cs`).
//!
//! Operates strictly on world-space AABBs, face normals, and horizontal `WaterBoxInput`
//! elevation planes — no mesh/render-state globals or heap allocations.

use crate::math::{abs_f32, clamp_f32, sqrt_f32};

pub const MAX_WATERFALLS: usize = crate::alloy::sims::fluid_water::MAX_WATERFALLS;

pub const WF_CAND_EXPLICIT_WATERFALL: u32 = 1 << 0;
pub const WF_CAND_EXPLICIT_OPTOUT: u32 = 1 << 1;
pub const WF_CAND_HAS_WATER_CLASS: u32 = 1 << 2;
pub const WF_CAND_ANIM_UV: u32 = 1 << 3;
pub const WF_CAND_SOFT_ALPHA: u32 = 1 << 4;
pub const WF_CAND_NAME_HINT: u32 = 1 << 5;
pub const WF_CAND_REJECT_EMISSIVE: u32 = 1 << 6;
pub const WF_CAND_IS_TILE: u32 = 1 << 7;
pub const WF_CAND_MIXED_WATER_MESH: u32 = 1 << 8;

pub const WF_MATCH_HAS_UPPER: u32 = 1 << 0;
pub const WF_MATCH_HAS_LOWER: u32 = 1 << 1;
pub const WF_MATCH_SOFT_ALPHA: u32 = 1 << 2;
pub const WF_MATCH_IS_LIP: u32 = 1 << 3;
pub const WF_MATCH_CAPTURED_NON_WATER: u32 = 1 << 4;
pub const WF_MATCH_MIXED_WATER_MESH: u32 = 1 << 5;

/// Horizontal water surface box used as topological ground truth for waterfall detection.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WaterBoxInput {
    pub min_x: f32,
    pub max_x: f32,
    pub min_y: f32,
    pub max_y: f32,
    pub water_z: f32,
    pub tex_id: i32,
}

/// Candidate static/tile/placeable mesh summary passed into [`detect_waterfalls`].
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WaterfallCandInput {
    pub slot: i32,
    pub flags: u32,
    pub min_x: f32,
    pub max_x: f32,
    pub min_y: f32,
    pub max_y: f32,
    pub min_z: f32,
    pub max_z: f32,
    pub avg_nx: f32,
    pub avg_ny: f32,
    pub avg_nz: f32,
    pub non_horiz_frac: f32,
    pub span_p0_x: f32,
    pub span_p0_y: f32,
    pub span_p1_x: f32,
    pub span_p1_y: f32,
}

/// Matched waterfall slot routing output emitted by [`detect_waterfalls`].
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WaterfallCandMatch {
    pub slot: i32,
    pub waterfall_idx: i32,
    pub pool_tex: i32,
    pub flags: u32,
    pub top_z: f32,
    pub bot_z: f32,
    pub out_x: f32,
    pub out_y: f32,
}

/// Packed GPU waterfall plunge-line descriptor matching `uFlFallSeg` + `uFlFallMeta` in `CxFluid`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WaterfallLineRaw {
    /// `(p0x, p0y, p1x, p1y)` plunge-line endpoints in world XY (meters).
    pub seg: [f32; 4],
    /// `(top_z, bot_z, out_dir_x, out_dir_y)` elevations (m) and unit horizontal outflow vector.
    pub meta: [f32; 4],
}

#[inline]
fn sanitize(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

#[inline]
fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

#[inline]
fn contains_ascii_ci(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    let last = haystack.len() - needle.len();
    let mut i = 0usize;
    while i <= last {
        let mut j = 0usize;
        while j < needle.len() && ascii_lower(haystack[i + j]) == needle[j] {
            j += 1;
        }
        if j == needle.len() {
            return true;
        }
        i += 1;
    }
    false
}

/// Classify a texture/material/node name for waterfall detection:
/// `-1` = explicitly non-water hazard (lava, fire, portal, banner, etc.),
/// `+1` = waterfall/water/foam naming hint,
/// `0` = neutral.
pub fn classify_waterfall_name(name: &[u8]) -> i32 {
    if name.is_empty() {
        return 0;
    }
    const EXCLUDE: &[&[u8]] = &[
        b"lava", b"magma", b"fire", b"flame", b"portal", b"blood", b"acid", b"slime",
        b"ooze", b"beam", b"banner", b"flag", b"cloth", b"tapestry",
        b"smoke", b"steam", b"cloud", b"shadow", b"glow", b"light", b"ray",
        b"grass", b"leaf", b"leaves", b"foliage", b"vine", b"moss", b"fern",
        b"bush", b"shrub", b"tree", b"bark", b"wood", b"plank", b"branch",
        b"root", b"ivy", b"reed", b"weed", b"flower", b"dirt", b"mud",
        b"sand", b"rock", b"cliff", b"stone", b"brick", b"wall", b"roof",
        b"floor", b"road", b"path", b"cobweb", b"grime", b"stain", b"decal",
    ];
    let mut i = 0usize;
    while i < EXCLUDE.len() {
        if contains_ascii_ci(name, EXCLUDE[i]) {
            return -1;
        }
        i += 1;
    }
    const HINTS: &[&[u8]] = &[
        b"wfall", b"waterfall", b"watfall", b"cascade", b"rapids", b"fountain",
        b"water", b"fall", b"foam", b"splash", b"stream", b"river", b"spill",
    ];
    let mut k = 0usize;
    while k < HINTS.len() {
        if contains_ascii_ci(name, HINTS[k]) {
            return 1;
        }
        k += 1;
    }
    0
}

/// Compute normalized gravity-driven flow speed scale for a waterfall dropping from `top_z` to `bot_z`.
pub fn waterfall_drop_speed(top_z: f32, bot_z: f32) -> f32 {
    let drop = clamp_f32(sanitize(top_z) - sanitize(bot_z), 0.35, 30.0);
    // sqrt(2 * 9.81 * drop) * 0.26 -> ~1.15 for 1 m drop, ~2.0 for 3 m drop, capped at 2.8.
    clamp_f32(sqrt_f32(2.0 * 9.81 * drop) * 0.26, 0.85, 2.8)
}

#[inline]
fn box_dist_sq_xy(
    ax0: f32,
    ax1: f32,
    ay0: f32,
    ay1: f32,
    bx0: f32,
    bx1: f32,
    by0: f32,
    by1: f32,
) -> f32 {
    let dx = if ax1 < bx0 {
        bx0 - ax1
    } else if bx1 < ax0 {
        ax0 - bx1
    } else {
        0.0
    };
    let dy = if ay1 < by0 {
        by0 - ay1
    } else if by1 < ay0 {
        ay0 - by1
    } else {
        0.0
    };
    dx * dx + dy * dy
}

#[inline]
fn normalize_xy(x: f32, y: f32) -> (f32, f32, bool) {
    let len = sqrt_f32(x * x + y * y);
    if len > 1e-4 {
        (x / len, y / len, true)
    } else {
        (0.0, 1.0, false)
    }
}

#[derive(Copy, Clone, Default)]
struct ClusterAccum {
    min_x: f32,
    max_x: f32,
    min_y: f32,
    max_y: f32,
    top_z: f32,
    bot_z: f32,
    out_x: f32,
    out_y: f32,
    pool_tex: i32,
    has_upper: bool,
    has_lower: bool,
    p0_x: f32,
    p0_y: f32,
    p1_x: f32,
    p1_y: f32,
    has_span: bool,
    score: f32,
}

#[inline]
fn cluster_build_line(c: &ClusterAccum) -> WaterfallLineRaw {
    let (ox, oy, ok) = normalize_xy(c.out_x, c.out_y);
    let (ox, oy) = if ok { (ox, oy) } else { (0.0, 1.0) };
    let tx = -oy;
    let ty = ox;

    let (mut p0x, mut p0y, mut p1x, mut p1y) = if c.has_span {
        (c.p0_x, c.p0_y, c.p1_x, c.p1_y)
    } else {
        let cx = 0.5 * (c.min_x + c.max_x);
        let cy = 0.5 * (c.min_y + c.max_y);
        let hx = 0.5 * (c.max_x - c.min_x);
        let hy = 0.5 * (c.max_y - c.min_y);
        let half_w = clamp_f32(abs_f32(tx) * hx + abs_f32(ty) * hy, 0.35, 16.0);
        (cx - tx * half_w, cy - ty * half_w, cx + tx * half_w, cy + ty * half_w)
    };

    // Ensure non-degenerate segment of at least 0.5 m width.
    let seg_dx = p1x - p0x;
    let seg_dy = p1y - p0y;
    let seg_len = sqrt_f32(seg_dx * seg_dx + seg_dy * seg_dy);
    if seg_len < 0.5 {
        let mx = 0.5 * (p0x + p1x);
        let my = 0.5 * (p0y + p1y);
        p0x = mx - tx * 0.35;
        p0y = my - ty * 0.35;
        p1x = mx + tx * 0.35;
        p1y = my + ty * 0.35;
    }

    // Shift plunge line slightly forward along outflow so ripples/mist sit on the wet plunge side.
    let shift = 0.25;
    p0x += ox * shift;
    p0y += oy * shift;
    p1x += ox * shift;
    p1y += oy * shift;

    let top_z = sanitize(c.top_z);
    let bot_z = sanitize(c.bot_z);
    let (top_z, bot_z) = if top_z > bot_z + 0.15 {
        (top_z, bot_z)
    } else {
        (bot_z + 0.5, bot_z)
    };

    WaterfallLineRaw {
        seg: [p0x, p0y, p1x, p1y],
        meta: [top_z, bot_z, ox, oy],
    }
}

/// Detect waterfalls among candidate scene meshes against horizontal `WaterBoxInput` planes,
/// cluster sibling curtain/lip pieces into up to `MAX_WATERFALLS` plunge-line descriptors, and
/// emit per-slot routing metadata.
///
/// Returns `(match_count, line_count)`.
pub fn detect_waterfalls(
    boxes: &[WaterBoxInput],
    cands: &[WaterfallCandInput],
    out_matches: &mut [WaterfallCandMatch],
    out_lines: &mut [WaterfallLineRaw],
) -> (usize, usize) {
    if cands.is_empty() || out_matches.is_empty() || out_lines.is_empty() {
        return (0, 0);
    }

    const MAX_INTERNAL_CLUSTERS: usize = 24;
    let mut clusters = [ClusterAccum::default(); MAX_INTERNAL_CLUSTERS];
    let mut cluster_count = 0usize;

    // Track per-candidate Pass-A assignment without heap allocation (stack cap 256).
    const MAX_TRACKED_CANDS: usize = 256;
    let cand_n = cands.len().min(MAX_TRACKED_CANDS);
    let mut cand_cluster = [-1i32; MAX_TRACKED_CANDS];
    let mut cand_flags = [0u32; MAX_TRACKED_CANDS];
    let mut cand_pool_tex = [0i32; MAX_TRACKED_CANDS];

    const WATER_ADJ_XY_M: f32 = 1.65;
    const WATER_ADJ_XY_SQ: f32 = WATER_ADJ_XY_M * WATER_ADJ_XY_M;
    const WATER_Z_PAD_M: f32 = 0.85;
    const MIN_PRIMARY_DZ_M: f32 = 0.45;
    const MIN_TIER_DROP_M: f32 = 0.35;

    // ---- Pass A: Primary vertical/sloped waterfall sheets ----
    for ci in 0..cand_n {
        let c = &cands[ci];
        if (c.flags & WF_CAND_EXPLICIT_OPTOUT) != 0 {
            continue;
        }
        let explicit = (c.flags & WF_CAND_EXPLICIT_WATERFALL) != 0;
        if !explicit && (c.flags & WF_CAND_REJECT_EMISSIVE) != 0 {
            continue;
        }

        let min_x = sanitize(c.min_x);
        let max_x = sanitize(c.max_x);
        let min_y = sanitize(c.min_y);
        let max_y = sanitize(c.max_y);
        let min_z = sanitize(c.min_z);
        let max_z = sanitize(c.max_z);
        let dz = max_z - min_z;
        let non_horiz = clamp_f32(sanitize(c.non_horiz_frac), 0.0, 1.0);

        if !explicit && (dz < MIN_PRIMARY_DZ_M || non_horiz < 0.30) {
            continue;
        }

        let mid_z = 0.5 * (min_z + max_z);
        let mut has_upper = false;
        let mut upper_z = max_z;
        let mut upper_dist_sq = f32::MAX;
        let mut upper_cx = 0.5 * (min_x + max_x);
        let mut upper_cy = 0.5 * (min_y + max_y);
        let mut upper_tex = 0i32;

        let mut has_lower = false;
        let mut lower_z = min_z;
        let mut lower_dist_sq = f32::MAX;
        let mut lower_cx = 0.5 * (min_x + max_x);
        let mut lower_cy = 0.5 * (min_y + max_y);
        let mut lower_tex = 0i32;

        for b in boxes {
            let d2 = box_dist_sq_xy(min_x, max_x, min_y, max_y, b.min_x, b.max_x, b.min_y, b.max_y);
            if d2 > WATER_ADJ_XY_SQ {
                continue;
            }
            let wz = sanitize(b.water_z);
            if wz >= mid_z - 0.15 * dz && wz <= max_z + WATER_Z_PAD_M {
                if !has_upper || d2 < upper_dist_sq || (abs_f32(d2 - upper_dist_sq) < 0.05 && wz > upper_z) {
                    has_upper = true;
                    upper_z = wz;
                    upper_dist_sq = d2;
                    upper_cx = 0.5 * (b.min_x + b.max_x);
                    upper_cy = 0.5 * (b.min_y + b.max_y);
                    upper_tex = b.tex_id;
                }
            }
            if wz <= mid_z + 0.15 * dz && wz >= min_z - WATER_Z_PAD_M {
                if !has_lower || d2 < lower_dist_sq || (abs_f32(d2 - lower_dist_sq) < 0.05 && wz < lower_z) {
                    has_lower = true;
                    lower_z = wz;
                    lower_dist_sq = d2;
                    lower_cx = 0.5 * (b.min_x + b.max_x);
                    lower_cy = 0.5 * (b.min_y + b.max_y);
                    lower_tex = b.tex_id;
                }
            }
        }

        let bridges = has_upper && has_lower && (upper_z - lower_z >= MIN_TIER_DROP_M);
        let is_water_cls = (c.flags & WF_CAND_HAS_WATER_CLASS) != 0;
        let is_mixed_water = (c.flags & WF_CAND_MIXED_WATER_MESH) != 0;
        let anim_uv = (c.flags & WF_CAND_ANIM_UV) != 0;
        let soft_alpha = (c.flags & WF_CAND_SOFT_ALPHA) != 0;
        let name_hint = (c.flags & WF_CAND_NAME_HINT) != 0;

        // Never capture non-water static Blended meshes (e.g. tno01_grassrim02 cliff fringes,
        // vines, foliage) on soft_alpha alone -- require anim_uv or a positive water/fall name hint.
        // A steep water-class sheet is no waterfall on steepness alone either: bumpy-shiny panes
        // (portal doors, magic screens) borrow the water look standing upright in dry rooms. It
        // needs a pool plane to fall from or into, or a name that says it falls.
        let touches_pool = has_upper || has_lower;
        let accepted = explicit
            || (is_water_cls && dz >= MIN_PRIMARY_DZ_M && non_horiz >= 0.35 && (touches_pool || name_hint))
            || ((bridges || touches_pool) && (anim_uv || (soft_alpha && name_hint)));

        if !accepted {
            continue;
        }

        // Snap crest/plunge Z to actual adjacent pool planes when present so plunge mist & froth
        // sit right on the visible pool surface even when a curtain mesh extends below the riverbed.
        let (top_z, bot_z) = {
            let t = if has_upper { upper_z } else { max_z };
            let b = if has_lower { lower_z } else { min_z };
            if t > b + 0.25 { (t, b) } else { (max_z, min_z) }
        };
        let pool_tex = if lower_tex > 0 { lower_tex } else { upper_tex };

        // Derive outflow direction: prefer curtain horizontal normal, oriented from upper -> lower pool.
        let (mut ox, mut oy, has_nrm_xy) = normalize_xy(sanitize(c.avg_nx), sanitize(c.avg_ny));
        let (tx_dir, ty_dir, has_tier_dir) = if bridges {
            normalize_xy(lower_cx - upper_cx, lower_cy - upper_cy)
        } else if has_lower {
            let cx = 0.5 * (min_x + max_x);
            let cy = 0.5 * (min_y + max_y);
            normalize_xy(lower_cx - cx, lower_cy - cy)
        } else if has_upper {
            let cx = 0.5 * (min_x + max_x);
            let cy = 0.5 * (min_y + max_y);
            normalize_xy(cx - upper_cx, cy - upper_cy)
        } else {
            (0.0, 1.0, false)
        };

        if !has_nrm_xy && has_tier_dir {
            ox = tx_dir;
            oy = ty_dir;
        } else if has_nrm_xy && has_tier_dir && (ox * tx_dir + oy * ty_dir) < -0.15 {
            ox = -ox;
            oy = -oy;
        }

        let sp0x = sanitize(c.span_p0_x);
        let sp0y = sanitize(c.span_p0_y);
        let sp1x = sanitize(c.span_p1_x);
        let sp1y = sanitize(c.span_p1_y);
        let sdx = sp1x - sp0x;
        let sdy = sp1y - sp0y;
        let has_span = (sdx * sdx + sdy * sdy) > 0.09;

        // Merge with an existing nearby co-oriented cluster, or create a new cluster.
        let mut merged_idx = -1i32;
        for k in 0..cluster_count {
            let cl = &clusters[k];
            let d2 = box_dist_sq_xy(min_x, max_x, min_y, max_y, cl.min_x, cl.max_x, cl.min_y, cl.max_y);
            if d2 > 1.8 * 1.8 {
                continue;
            }
            if abs_f32(top_z - cl.top_z) > 1.5 && abs_f32(bot_z - cl.bot_z) > 1.5 {
                continue;
            }
            let (cox, coy, _) = normalize_xy(cl.out_x, cl.out_y);
            if (ox * cox + oy * coy) < 0.35 {
                continue;
            }
            merged_idx = k as i32;
            break;
        }

        let k = if merged_idx >= 0 {
            merged_idx as usize
        } else if cluster_count < MAX_INTERNAL_CLUSTERS {
            let idx = cluster_count;
            cluster_count += 1;
            clusters[idx] = ClusterAccum {
                min_x,
                max_x,
                min_y,
                max_y,
                top_z,
                bot_z,
                out_x: ox,
                out_y: oy,
                pool_tex,
                has_upper,
                has_lower,
                p0_x: sp0x,
                p0_y: sp0y,
                p1_x: sp1x,
                p1_y: sp1y,
                has_span,
                score: 0.0,
            };
            idx
        } else {
            continue;
        };

        if merged_idx >= 0 {
            let cl = &mut clusters[k];
            if min_x < cl.min_x { cl.min_x = min_x; }
            if max_x > cl.max_x { cl.max_x = max_x; }
            if min_y < cl.min_y { cl.min_y = min_y; }
            if max_y > cl.max_y { cl.max_y = max_y; }
            if top_z > cl.top_z { cl.top_z = top_z; }
            if bot_z < cl.bot_z { cl.bot_z = bot_z; }
            cl.out_x += ox;
            cl.out_y += oy;
            if cl.pool_tex <= 0 && pool_tex > 0 { cl.pool_tex = pool_tex; }
            cl.has_upper |= has_upper;
            cl.has_lower |= has_lower;
            if has_span {
                if !cl.has_span {
                    cl.p0_x = sp0x;
                    cl.p0_y = sp0y;
                    cl.p1_x = sp1x;
                    cl.p1_y = sp1y;
                    cl.has_span = true;
                } else {
                    // Expand principal span along cluster tangent.
                    let (cox, coy, _) = normalize_xy(cl.out_x, cl.out_y);
                    let tx = -coy;
                    let ty = cox;
                    let pts = [(cl.p0_x, cl.p0_y), (cl.p1_x, cl.p1_y), (sp0x, sp0y), (sp1x, sp1y)];
                    let mut min_t = f32::MAX;
                    let mut max_t = f32::MIN;
                    let mut best_lo = pts[0];
                    let mut best_hi = pts[1];
                    for &(px, py) in &pts {
                        let proj = px * tx + py * ty;
                        if proj < min_t {
                            min_t = proj;
                            best_lo = (px, py);
                        }
                        if proj > max_t {
                            max_t = proj;
                            best_hi = (px, py);
                        }
                    }
                    cl.p0_x = best_lo.0;
                    cl.p0_y = best_lo.1;
                    cl.p1_x = best_hi.0;
                    cl.p1_y = best_hi.1;
                }
            }
        }

        let mut mf = 0u32;
        if has_upper { mf |= WF_MATCH_HAS_UPPER; }
        if has_lower { mf |= WF_MATCH_HAS_LOWER; }
        if soft_alpha { mf |= WF_MATCH_SOFT_ALPHA; }
        if !is_water_cls { mf |= WF_MATCH_CAPTURED_NON_WATER; }
        if is_mixed_water { mf |= WF_MATCH_MIXED_WATER_MESH; }
        cand_cluster[ci] = k as i32;
        cand_flags[ci] = mf;
        cand_pool_tex[ci] = pool_tex;
    }

    if cluster_count == 0 {
        return (0, 0);
    }

    // ---- Pass B: Attach sibling crest/lip & plunge-apron pieces to Pass-A clusters ----
    for ci in 0..cand_n {
        if cand_cluster[ci] >= 0 {
            continue;
        }
        let c = &cands[ci];
        if (c.flags & (WF_CAND_EXPLICIT_OPTOUT | WF_CAND_REJECT_EMISSIVE)) != 0 {
            continue;
        }
        // Never hijack static non-water Blended cliff fringes / foliage into Pass-B waterfall lips.
        let has_cue = (c.flags & (WF_CAND_HAS_WATER_CLASS | WF_CAND_ANIM_UV | WF_CAND_NAME_HINT)) != 0;
        if !has_cue {
            continue;
        }
        let min_x = sanitize(c.min_x);
        let max_x = sanitize(c.max_x);
        let min_y = sanitize(c.min_y);
        let max_y = sanitize(c.max_y);
        let min_z = sanitize(c.min_z);
        let max_z = sanitize(c.max_z);
        let dz = max_z - min_z;
        if dz > 2.2 {
            continue;
        }
        let mut best_k = -1i32;
        let mut best_d2 = 0.95 * 0.95;
        for k in 0..cluster_count {
            let cl = &clusters[k];
            let d2 = box_dist_sq_xy(min_x, max_x, min_y, max_y, cl.min_x, cl.max_x, cl.min_y, cl.max_y);
            if d2 > best_d2 {
                continue;
            }
            let near_top = max_z >= cl.top_z - 0.75 && min_z <= cl.top_z + 0.75;
            let near_bot = max_z >= cl.bot_z - 0.75 && min_z <= cl.bot_z + 0.75;
            if near_top || near_bot {
                best_d2 = d2;
                best_k = k as i32;
            }
        }
        if best_k >= 0 {
            let cl = &clusters[best_k as usize];
            let is_water_cls = (c.flags & WF_CAND_HAS_WATER_CLASS) != 0;
            let mut mf = WF_MATCH_IS_LIP;
            if cl.has_upper { mf |= WF_MATCH_HAS_UPPER; }
            if cl.has_lower { mf |= WF_MATCH_HAS_LOWER; }
            if (c.flags & WF_CAND_SOFT_ALPHA) != 0 { mf |= WF_MATCH_SOFT_ALPHA; }
            if !is_water_cls { mf |= WF_MATCH_CAPTURED_NON_WATER; }
            cand_cluster[ci] = best_k;
            cand_flags[ci] = mf;
            cand_pool_tex[ci] = cl.pool_tex;
        }
    }

    // Score clusters by (width * drop) and keep top `min(MAX_WATERFALLS, out_lines.len())`.
    let max_out_lines = out_lines.len().min(MAX_WATERFALLS);
    let mut order = [0usize; MAX_INTERNAL_CLUSTERS];
    for k in 0..cluster_count {
        let cl = &mut clusters[k];
        let w = sqrt_f32(
            (cl.max_x - cl.min_x) * (cl.max_x - cl.min_x)
                + (cl.max_y - cl.min_y) * (cl.max_y - cl.min_y),
        );
        let drop = (cl.top_z - cl.bot_z).max(0.35);
        cl.score = w.max(0.5) * drop;
        order[k] = k;
    }
    // Insertion sort descending by score.
    for i in 1..cluster_count {
        let key = order[i];
        let key_score = clusters[key].score;
        let mut j = i;
        while j > 0 && clusters[order[j - 1]].score < key_score {
            order[j] = order[j - 1];
            j -= 1;
        }
        order[j] = key;
    }

    let line_count = cluster_count.min(max_out_lines);
    let mut cluster_to_line = [-1i32; MAX_INTERNAL_CLUSTERS];
    for li in 0..line_count {
        let k = order[li];
        cluster_to_line[k] = li as i32;
        out_lines[li] = cluster_build_line(&clusters[k]);
    }

    let mut match_count = 0usize;
    for ci in 0..cand_n {
        if match_count >= out_matches.len() {
            break;
        }
        let ck = cand_cluster[ci];
        if ck < 0 {
            continue;
        }
        let li = cluster_to_line[ck as usize];
        if li < 0 {
            continue;
        }
        let line = &out_lines[li as usize];
        let cl = &clusters[ck as usize];
        let pool_tex = if cand_pool_tex[ci] > 0 { cand_pool_tex[ci] } else { cl.pool_tex };
        out_matches[match_count] = WaterfallCandMatch {
            slot: cands[ci].slot,
            waterfall_idx: li,
            pool_tex,
            flags: cand_flags[ci],
            top_z: line.meta[0],
            bot_z: line.meta[1],
            out_x: line.meta[2],
            out_y: line.meta[3],
        };
        match_count += 1;
    }

    (match_count, line_count)
}

/// Evaluate waterfall spray-zone intensity in `[0.0, 1.0]` at world position `(x, y, z)`
/// for creature/object soaking and camera wet-lens mist droplets.
pub fn sample_waterfall_spray(
    x: f32,
    y: f32,
    z: f32,
    lines: &[WaterfallLineRaw],
    wind_x: f32,
    wind_y: f32,
    wind_speed: f32,
) -> f32 {
    if lines.is_empty() || !x.is_finite() || !y.is_finite() || !z.is_finite() {
        return 0.0;
    }
    let wx = sanitize(wind_x);
    let wy = sanitize(wind_y);
    let wspd = clamp_f32(sanitize(wind_speed), 0.0, 4.0);
    let drift_x = wx * (wspd * 0.45);
    let drift_y = wy * (wspd * 0.45);

    let mut best = 0.0f32;
    let n = lines.len().min(MAX_WATERFALLS);
    for i in 0..n {
        let l = &lines[i];
        let top_z = sanitize(l.meta[0]);
        let bot_z = sanitize(l.meta[1]);
        let drop = (top_z - bot_z).max(0.35);
        if z < bot_z - 0.65 || z > top_z + 0.65 {
            continue;
        }
        let ox = sanitize(l.meta[2]);
        let oy = sanitize(l.meta[3]);
        // Center the mist cloud slightly forward along outflow + downwind.
        let shift_x = ox * 0.75 + drift_x;
        let shift_y = oy * 0.75 + drift_y;
        let ax = sanitize(l.seg[0]) + shift_x;
        let ay = sanitize(l.seg[1]) + shift_y;
        let bx = sanitize(l.seg[2]) + shift_x;
        let by = sanitize(l.seg[3]) + shift_y;

        let abx = bx - ax;
        let aby = by - ay;
        let ab2 = abx * abx + aby * aby;
        let t = if ab2 > 1e-6 {
            clamp_f32(((x - ax) * abx + (y - ay) * aby) / ab2, 0.0, 1.0)
        } else {
            0.0
        };
        let cx = ax + abx * t;
        let cy = ay + aby * t;
        let dx = x - cx;
        let dy = y - cy;
        let dist = sqrt_f32(dx * dx + dy * dy);

        let radius = clamp_f32(2.0 + drop * 0.28, 2.0, 4.5);
        if dist >= radius {
            continue;
        }
        let radial = 1.0 - dist / radius;
        let z_norm = clamp_f32((z - bot_z) / (drop + 0.5), 0.0, 1.0);
        // Strongest mist right near the plunge base, tapering smoothly toward the crest.
        let z_weight = 1.0 - 0.55 * z_norm;
        let intensity = clamp_f32(radial * radial * z_weight, 0.0, 1.0);
        if intensity > best {
            best = intensity;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_classification_distinguishes_waterfalls_and_hazards() {
        assert_eq!(classify_waterfall_name(b"ttr01_wfall01"), 1);
        assert_eq!(classify_waterfall_name(b"Waterfall_Curtain"), 1);
        assert_eq!(classify_waterfall_name(b"tde01_foam_lip"), 1);
        assert_eq!(classify_waterfall_name(b"tdu01_lavafall01"), -1);
        assert_eq!(classify_waterfall_name(b"plc_banner_red"), -1);
        assert_eq!(classify_waterfall_name(b"vfx_portal_blue"), -1);
        assert_eq!(classify_waterfall_name(b"tno01_grassrim02"), -1);
        assert_eq!(classify_waterfall_name(b"tno01_cliff03"), -1);
        assert_eq!(classify_waterfall_name(b"tno01_leaf01"), -1);
        assert_eq!(classify_waterfall_name(b"plc_misc_01"), 0);
    }

    #[test]
    fn detects_two_tier_bridge_and_attaches_lip() {
        let boxes = [
            WaterBoxInput { min_x: 0.0, max_x: 10.0, min_y: 5.0, max_y: 15.0, water_z: 4.0, tex_id: 11 },
            WaterBoxInput { min_x: 0.0, max_x: 10.0, min_y: -10.0, max_y: 4.2, water_z: 0.0, tex_id: 22 },
        ];
        let cands = [
            // Main vertical curtain (Blended / AnimMesh, NOT AlloyClass.Water!)
            WaterfallCandInput {
                slot: 100,
                flags: WF_CAND_ANIM_UV | WF_CAND_SOFT_ALPHA | WF_CAND_IS_TILE,
                min_x: 2.0, max_x: 8.0, min_y: 4.3, max_y: 4.9, min_z: -0.1, max_z: 4.0,
                avg_nx: 0.0, avg_ny: -1.0, avg_nz: 0.05,
                non_horiz_frac: 0.95,
                span_p0_x: 2.0, span_p0_y: 4.6, span_p1_x: 8.0, span_p1_y: 4.6,
            },
            // Separate curled top lip mesh right at top_z = 4.0 (foam/lip name hint)
            WaterfallCandInput {
                slot: 101,
                flags: WF_CAND_SOFT_ALPHA | WF_CAND_NAME_HINT | WF_CAND_IS_TILE,
                min_x: 2.0, max_x: 8.0, min_y: 4.5, max_y: 5.2, min_z: 3.7, max_z: 4.1,
                avg_nx: 0.0, avg_ny: -0.3, avg_nz: 0.92,
                non_horiz_frac: 0.20,
                span_p0_x: 2.0, span_p0_y: 4.8, span_p1_x: 8.0, span_p1_y: 4.8,
            },
            // Static Blended cliff-edge grass overhang bridging upper & lower banks (must NEVER be captured!)
            WaterfallCandInput {
                slot: 104,
                flags: WF_CAND_SOFT_ALPHA | WF_CAND_IS_TILE,
                min_x: 1.5, max_x: 8.5, min_y: 4.2, max_y: 5.2, min_z: 0.0, max_z: 4.0,
                avg_nx: 0.0, avg_ny: -0.9, avg_nz: 0.3,
                non_horiz_frac: 0.85,
                span_p0_x: 1.5, span_p0_y: 4.6, span_p1_x: 8.5, span_p1_y: 4.6,
            },
            // Unrelated rock cliff wall (opaque, no cue)
            WaterfallCandInput {
                slot: 102,
                flags: WF_CAND_IS_TILE,
                min_x: 0.0, max_x: 2.0, min_y: 4.0, max_y: 6.0, min_z: 0.0, max_z: 5.0,
                avg_nx: 0.0, avg_ny: -1.0, avg_nz: 0.0,
                non_horiz_frac: 0.95,
                span_p0_x: 0.0, span_p0_y: 4.5, span_p1_x: 2.0, span_p1_y: 4.5,
            },
            // Lava fall (rejected by emissive flag even if touching water!)
            WaterfallCandInput {
                slot: 103,
                flags: WF_CAND_ANIM_UV | WF_CAND_REJECT_EMISSIVE,
                min_x: 2.0, max_x: 4.0, min_y: 4.3, max_y: 4.9, min_z: 0.0, max_z: 4.0,
                avg_nx: 0.0, avg_ny: -1.0, avg_nz: 0.0,
                non_horiz_frac: 0.95,
                span_p0_x: 2.0, span_p0_y: 4.6, span_p1_x: 4.0, span_p1_y: 4.6,
            },
        ];

        let mut matches = [WaterfallCandMatch::default(); 8];
        let mut lines = [WaterfallLineRaw::default(); MAX_WATERFALLS];
        let (mc, lc) = detect_waterfalls(&boxes, &cands, &mut matches, &mut lines);
        assert_eq!(lc, 1);
        assert_eq!(mc, 2);
        assert_eq!(matches[0].slot, 100);
        assert_eq!(matches[0].waterfall_idx, 0);
        assert_eq!(matches[0].pool_tex, 22);
        assert_ne!(matches[0].flags & WF_MATCH_HAS_UPPER, 0);
        assert_ne!(matches[0].flags & WF_MATCH_HAS_LOWER, 0);
        assert_ne!(matches[0].flags & WF_MATCH_CAPTURED_NON_WATER, 0);

        assert_eq!(matches[1].slot, 101);
        assert_eq!(matches[1].waterfall_idx, 0);
        assert_ne!(matches[1].flags & WF_MATCH_IS_LIP, 0);

        // Outflow points from upper (y=10) toward lower (y=-3) -> -Y.
        assert!(lines[0].meta[3] < -0.9);
        assert!((lines[0].meta[0] - 4.0).abs() < 0.01);
        assert!((lines[0].meta[1] - 0.0).abs() < 0.01);
    }

    #[test]
    fn explicit_mtr_waterfall_and_optout_work_without_pools() {
        let cands = [
            WaterfallCandInput {
                slot: 50,
                flags: WF_CAND_EXPLICIT_WATERFALL | WF_CAND_HAS_WATER_CLASS,
                min_x: 0.0, max_x: 2.0, min_y: 0.0, max_y: 0.4, min_z: 0.0, max_z: 3.0,
                avg_nx: 0.0, avg_ny: 1.0, avg_nz: 0.0,
                non_horiz_frac: 1.0,
                span_p0_x: 0.0, span_p0_y: 0.2, span_p1_x: 2.0, span_p1_y: 0.2,
            },
            WaterfallCandInput {
                slot: 51,
                flags: WF_CAND_EXPLICIT_WATERFALL | WF_CAND_EXPLICIT_OPTOUT,
                min_x: 0.0, max_x: 2.0, min_y: 0.0, max_y: 0.4, min_z: 0.0, max_z: 3.0,
                avg_nx: 0.0, avg_ny: 1.0, avg_nz: 0.0,
                non_horiz_frac: 1.0,
                span_p0_x: 0.0, span_p0_y: 0.2, span_p1_x: 2.0, span_p1_y: 0.2,
            },
        ];
        let mut matches = [WaterfallCandMatch::default(); 4];
        let mut lines = [WaterfallLineRaw::default(); MAX_WATERFALLS];
        let (mc, lc) = detect_waterfalls(&[], &cands, &mut matches, &mut lines);
        assert_eq!(lc, 1);
        assert_eq!(mc, 1);
        assert_eq!(matches[0].slot, 50);
    }

    #[test]
    fn detects_mixed_water_tile_stitched_pool_and_curtain() {
        // Mirrors NWN tiles like tno01_b82_01 where TileBuild merges flat upper/lower pools and
        // a curved lip + vertical curtain (extending 0.34 m below lower_z) into one Water slot.
        let boxes = [
            WaterBoxInput { min_x: 100.0, max_x: 110.0, min_y: 40.0, max_y: 45.0, water_z: 2.0, tex_id: 7 },
            WaterBoxInput { min_x: 100.0, max_x: 110.0, min_y: 45.2, max_y: 55.0, water_z: 0.0, tex_id: 7 },
        ];
        let cands = [WaterfallCandInput {
            slot: 300,
            flags: WF_CAND_HAS_WATER_CLASS | WF_CAND_MIXED_WATER_MESH | WF_CAND_IS_TILE,
            min_x: 100.5, max_x: 109.5, min_y: 44.6, max_y: 45.1, min_z: -0.34, max_z: 2.0,
            avg_nx: 0.0, avg_ny: 0.96, avg_nz: 0.25,
            non_horiz_frac: 1.0,
            span_p0_x: 100.5, span_p0_y: 45.0, span_p1_x: 109.5, span_p1_y: 45.0,
        }];
        let mut matches = [WaterfallCandMatch::default(); 4];
        let mut lines = [WaterfallLineRaw::default(); MAX_WATERFALLS];
        let (mc, lc) = detect_waterfalls(&boxes, &cands, &mut matches, &mut lines);
        assert_eq!(lc, 1);
        assert_eq!(mc, 1);
        assert_eq!(matches[0].slot, 300);
        assert_ne!(matches[0].flags & WF_MATCH_MIXED_WATER_MESH, 0);
        assert_eq!(matches[0].flags & WF_MATCH_CAPTURED_NON_WATER, 0);
        // Snapped to the actual visible pool planes (top_z = 2.0, bot_z = 0.0, not -0.34 underground).
        assert!((lines[0].meta[0] - 2.0).abs() < 0.01);
        assert!((lines[0].meta[1] - 0.0).abs() < 0.01);
        assert!(lines[0].meta[3] > 0.9);
    }

    #[test]
    fn spray_sampling_peaks_near_plunge_and_decays_away() {
        let lines = [WaterfallLineRaw {
            seg: [0.0, 0.0, 4.0, 0.0],
            meta: [4.0, 0.0, 0.0, -1.0],
        }];
        let near = sample_waterfall_spray(2.0, -0.8, 0.5, &lines, 0.0, 0.0, 0.0);
        let far = sample_waterfall_spray(2.0, -10.0, 0.5, &lines, 0.0, 0.0, 0.0);
        let high = sample_waterfall_spray(2.0, -0.8, 12.0, &lines, 0.0, 0.0, 0.0);
        assert!(near > 0.7);
        assert_eq!(far, 0.0);
        assert_eq!(high, 0.0);
    }

    /// A water-class curtain candidate shaped like the reported portal panes (dag_prtlgrn "Doors":
    /// four 63-degree sloped faces, 2.25 m tall, 3.3 m wide), positioned by the caller.
    fn upright_water_sheet(slot: i32, flags: u32, x0: f32, y0: f32, z0: f32) -> WaterfallCandInput {
        WaterfallCandInput {
            slot,
            flags: WF_CAND_HAS_WATER_CLASS | flags,
            min_x: x0 - 1.64, max_x: x0 + 1.64, min_y: y0 - 1.64, max_y: y0 + 1.64,
            min_z: z0, max_z: z0 + 2.25,
            avg_nx: 0.0, avg_ny: 0.0, avg_nz: 0.447,
            non_horiz_frac: 1.0,
            span_p0_x: x0 - 1.64, span_p0_y: y0, span_p1_x: x0 + 1.64, span_p1_y: y0,
        }
    }

    #[test]
    fn standalone_upright_water_sheet_without_pool_or_hint_is_not_a_waterfall() {
        // A bumpy-shiny water-look pane standing in a dry room: steep and water-class, but nothing
        // says it is falling water. A pool 20 m away is outside the adjacency pad.
        let boxes = [WaterBoxInput { min_x: 30.0, max_x: 40.0, min_y: 30.0, max_y: 40.0, water_z: 0.0, tex_id: 9 }];
        let cands = [upright_water_sheet(400, 0, 0.0, 0.0, 0.0)];
        let mut matches = [WaterfallCandMatch::default(); 4];
        let mut lines = [WaterfallLineRaw::default(); MAX_WATERFALLS];
        assert_eq!(detect_waterfalls(&[], &cands, &mut matches, &mut lines), (0, 0));
        assert_eq!(detect_waterfalls(&boxes, &cands, &mut matches, &mut lines), (0, 0));
        // An animated-UV water sheet with no pool is still no waterfall: anim UVs only count beside a pool.
        let anim = [upright_water_sheet(401, WF_CAND_ANIM_UV | WF_CAND_SOFT_ALPHA, 0.0, 0.0, 0.0)];
        assert_eq!(detect_waterfalls(&boxes, &anim, &mut matches, &mut lines), (0, 0));
    }

    #[test]
    fn upright_water_sheet_is_a_waterfall_beside_a_pool_or_with_a_name_hint() {
        // Plunge pool on a NEIGHBOURING tile: its box starts 1.2 m past the sheet's edge, inside the 1.65 m pad.
        let neighbour_pool = [WaterBoxInput { min_x: -5.0, max_x: 5.0, min_y: 2.84, max_y: 12.0, water_z: 0.1, tex_id: 5 }];
        let cands = [upright_water_sheet(410, 0, 0.0, 0.0, 0.0)];
        let mut matches = [WaterfallCandMatch::default(); 4];
        let mut lines = [WaterfallLineRaw::default(); MAX_WATERFALLS];
        let (mc, lc) = detect_waterfalls(&neighbour_pool, &cands, &mut matches, &mut lines);
        assert_eq!((mc, lc), (1, 1));
        assert_eq!(matches[0].slot, 410);
        assert_ne!(matches[0].flags & WF_MATCH_HAS_LOWER, 0);
        assert_eq!(matches[0].pool_tex, 5);

        // The same pool 1.7 m past the edge is outside the pad: no waterfall.
        let far_pool = [WaterBoxInput { min_x: -5.0, max_x: 5.0, min_y: 3.34, max_y: 12.0, water_z: 0.1, tex_id: 5 }];
        assert_eq!(detect_waterfalls(&far_pool, &cands, &mut matches, &mut lines), (0, 0));

        // A curtain feeding FROM a pool above (upper only) and falling into a dry pit still matches.
        let upper_only = [WaterBoxInput { min_x: -5.0, max_x: 5.0, min_y: -12.0, max_y: -1.0, water_z: 2.25, tex_id: 6 }];
        let (mc, _) = detect_waterfalls(&upper_only, &cands, &mut matches, &mut lines);
        assert_eq!(mc, 1);
        assert_ne!(matches[0].flags & WF_MATCH_HAS_UPPER, 0);

        // A named curtain falling into a pit with no pool anywhere still matches on its name.
        let named = [upright_water_sheet(411, WF_CAND_NAME_HINT, 0.0, 0.0, 0.0)];
        let (mc, lc) = detect_waterfalls(&[], &named, &mut matches, &mut lines);
        assert_eq!((mc, lc), (1, 1));
        assert_eq!(matches[0].slot, 411);
    }
}
