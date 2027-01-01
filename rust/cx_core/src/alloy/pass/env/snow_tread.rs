//! What walking does to lying weather snow (`Weather.Tracks`). A foot presses a steep-walled print, treads a wider and
//! shallower trough round it that deepens with every pass, and pushes loose snow up in broken lumps beside both. Prints in
//! snow fill only as fresh snow falls on them, on a clock of their own.

use crate::math::{abs_f32, ceil_f32, clamp_f32, floor_f32, max_f32, min_f32, sqrt_f32};

use super::types::*;
use super::weather_surface::{
    track_pack_tag_f32, track_print_radius, track_shape_reach, track_texel_addr, track_texel_at, track_texel_left,
    track_texel_may_take, track_unpack_tag_f32,
};

/// Steps a rim's height is kept in above a texel's depth; CX_TRACK_RIM_STEPS in `cx_wx_track.glsl`.
pub const TRACK_RIM_STEPS: f32 = 63.0;
/// Metres of ground a print's wall takes, half of them to either side of its outline: three texels, or the light would go by the
/// steps between them and not by the wall.
const WALL_M: f32 = 0.04;
/// Fills past the last print after which every print is full: a little over one, so rounding leaves none a trace.
pub const SNOW_FILL_DONE: f64 = 1.01;

/// Texels a metre of ground takes.
const TPM: f32 = (TRACK_SIZE as f32) / TRACK_PERIOD_M;
/// Metres a human sole reaches from its centre: the foot the sizes below are given for.
const SOLE_REACH_M: f32 = 0.135;
/// The widest rim any foot throws up, in metres.
const RIM_MAX_M: f32 = 0.06;
/// The largest foot box walked, in texels either way of its centre.
const SPAN_MAX: f32 = 256.0;
/// Metres to a print's edge where there is none near.
const FAR_M: f32 = 1e3;
/// Depth under which a pass leaves no mark worth a texel, and the same for a rim.
const MARK_MIN: f32 = 0.004;
const RIM_MIN: f32 = 0.01;
/// How much loose snow one pass pushes up along the trough's sides, and how much ever stands there.
const BANK_PER_PASS: f32 = 0.30;
const BANK_MOST: f32 = 0.60;

/// Splits `TrackTexelPod::depth` into the print's depth and the rim standing there, both 0..1.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn track_depth_rim(packed: f32) -> (f32, f32) {
    if !(packed > 0.0) {
        return (0.0, 0.0);
    }
    let step = floor_f32(packed * 0.5);
    (packed - 2.0 * step, step / TRACK_RIM_STEPS)
}

/// A print's depth and rim as one `TrackTexelPod::depth`; a print with no rim is its own depth.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn track_pack_depth_rim(depth: f32, rim: f32) -> f32 {
    clamp01_finite(depth) + 2.0 * floor_f32(clamp01_finite(rim) * TRACK_RIM_STEPS + 0.5)
}

/// The snow's fill clock `dt` seconds on from `fill`, in fills: 1 is the fresh snow that levels a print. It moves with
/// the snow `falling` (density 0..1, a fill every `fill_sec` seconds at the heaviest) while a print stamped at `last`
/// still shows, stands still while none falls, and passes every print once the `cover` has melted away. It counts fills
/// rather than seconds, so a day of heavy snow in one area stays well inside what a float tells apart.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn track_snow_fill(fill: f64, last: f32, cover: f32, falling: f32, dt: f32, fill_sec: f32) -> f64 {
    let fill = if fill.is_finite() { fill } else { 0.0 };
    if !last.is_finite() {
        return fill;
    }
    let done = last as f64 + SNOW_FILL_DONE;
    if fill >= done {
        return fill;
    }
    if !(cover > 0.0) {
        return done;
    }
    if !dt.is_finite() || dt <= 0.0 {
        return fill;
    }
    let sec = if fill_sec.is_finite() && fill_sec > 1e-3 { fill_sec } else { 1e-3 };
    let next = fill + dt as f64 * clamp01_finite(falling) as f64 / sec as f64;
    if next < done { next } else { done }
}

/// How one foot treads snow, by its size: the trough's half-sizes along and across its heading, the depth a pass adds and
/// the depth it stops at, and how far from the print's edge its rim spreads.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Copy, Clone, Debug)]
struct Tread {
    half_len: f32,
    half_wide: f32,
    press: f32,
    most: f32,
    rim_m: f32,
}

impl Tread {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn of(reach: f32) -> Self {
        let k = clamp_f32(reach / SOLE_REACH_M, 0.6, 3.5);
        let root = sqrt_f32(k);
        Tread {
            // past half a walking step, so the troughs of one foot and the next run together
            half_len: min_f32(0.50 * k, 0.90),
            half_wide: min_f32(0.20 * k, 0.75),
            press: clamp_f32(0.20 * root, 0.14, 0.38),
            most: min_f32(0.57 + 0.06 * k, 0.78),
            rim_m: clamp_f32(0.034 * root, 0.028, RIM_MAX_M),
        }
    }

    /// Metres from the foot's centre the trough and its banks reach.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn span(&self) -> f32 {
        max_f32(self.half_len, self.half_wide * 1.2)
    }

    /// The trough's share of its full press and the share of a bank standing at `along`, `across` metres of the centre. The
    /// banks run along the sides alone: one across the ends would bar the path the next step treads.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn at(&self, along: f32, across: f32) -> (f32, f32) {
        let a = along / self.half_len;
        let c = across / self.half_wide;
        let r2 = a * a + c * c;
        if r2 >= 1.44 {
            return (0.0, 0.0);
        }
        let r = sqrt_f32(r2);
        let beside = smoothstep_f32(0.35, 0.85, c * c / max_f32(r2, 1e-4));
        let ring = max_f32(1.0 - abs_f32(r - 0.98) / 0.20, 0.0);
        (1.0 - smoothstep_f32(0.35, 1.0, r), ring * beside)
    }
}

/// A number 0..1 that is the same wherever the same cell is asked for.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn cell_hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// How much snow lies loose in the lump at texel `(gx, gy)`, 0..1, by position: lumps are some six centimetres across.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn looseness(gx: i32, gy: i32) -> f32 {
    const CELL: i32 = 5;
    let (ix, iy) = (gx.div_euclid(CELL), gy.div_euclid(CELL));
    let ease = |v: i32| -> f32 { smoothstep_f32(0.0, 1.0, ((v.rem_euclid(CELL)) as f32 + 0.5) / CELL as f32) };
    let (fx, fy) = (ease(gx), ease(gy));
    let low = lerp_f32(cell_hash(ix, iy), cell_hash(ix + 1, iy), fx);
    let high = lerp_f32(cell_hash(ix, iy + 1), cell_hash(ix + 1, iy + 1), fx);
    lerp_f32(low, high, fy)
}

/// Marks the eight neighbours of `(gx, gy)` that hold nothing as beside a print, so the stage's one early fetch never
/// cuts a print's edge off.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn mark_halo(texels: &mut [TrackTexelPod], gx: i32, gy: i32, lo: &mut i32, hi: &mut i32) {
    for dy in -1..=1 {
        for dx in -1..=1 {
            let n = &mut texels[track_texel_addr(gx + dx, gy + dy).index as usize];
            if n.depth == 0.0 {
                n.depth = -1.0;
                *lo = (*lo).min(gy + dy);
                *hi = (*hi).max(gy + dy);
            }
        }
    }
}

/// Presses a foot into the snow. `print` answers, for a texel and its place off the foot's centre, the depth of the print
/// itself and the metres to its edge (`FAR_M` past any rim); `print_m` is how far from the centre the print reaches.
/// Returns the metres from the centre anything was pressed within, 0 for a foot that changed nothing.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn press(
    texels: &mut [TrackTexelPod],
    foot: &SnowFootPod,
    clock: &TrackClockPod,
    print_m: f32,
    print: impl Fn(i32, i32, EnvVec2) -> (f32, f32),
    lo: &mut i32,
    hi: &mut i32,
) -> f32 {
    if texels.len() < TRACK_CELLS
        || !v2_finite(foot.at)
        || !v2_finite(foot.heading)
        || !v2_finite(foot.focus)
        || !foot.reach.is_finite()
        || foot.reach <= 0.0
        || !foot.foot_z.is_finite()
        || !clock.snow_fill.is_finite()
        || !print_m.is_finite()
    {
        return 0.0;
    }
    let (cx, cy) = (floor_f32(foot.at.x * TPM), floor_f32(foot.at.y * TPM));
    if abs_f32(cx) > 5e5 || abs_f32(cy) > 5e5 {
        return 0.0;
    }
    let (cx, cy) = (cx as i32, cy as i32);
    let tread = Tread::of(foot.reach);
    let span = max_f32(tread.span(), print_m + tread.rim_m);
    let r = min_f32(ceil_f32(span * TPM) + 1.0, SPAN_MAX) as i32;
    let mut pressed = false;
    for gy in cy - r..=cy + r {
        for gx in cx - r..=cx + r {
            let rel = EnvVec2 {
                x: ((gx as f32) + 0.5) / TPM - foot.at.x,
                y: ((gy as f32) + 0.5) / TPM - foot.at.y,
            };
            let along = rel.x * foot.heading.x + rel.y * foot.heading.y;
            let across = foot.heading.y * rel.x - foot.heading.x * rel.y;
            let (trod, bank) = tread.at(along, across);
            let (floor, out_m) = print(gx, gy, rel);
            let edge = (1.0 - smoothstep_f32(0.35, 1.0, out_m / tread.rim_m)) * (1.0 - floor);
            if trod <= 0.0 && bank <= 0.0 && edge <= 0.0 && floor <= 0.0 {
                continue;
            }
            let addr = track_texel_addr(gx, gy);
            if addr.valid == 0 {
                continue;
            }
            let e = texels[addr.index as usize];
            if !track_texel_may_take(&e, &addr, gx, gy, foot.foot_z, clock, foot.focus) {
                continue;
            }
            let lying = track_texel_at(&e, addr.tx, addr.ty, foot.foot_z)
                && track_unpack_tag_f32(e.tag).kind == PRINT_KIND_WEATHER_SNOW;
            let left = if lying { track_texel_left(&e, clock) } else { 0.0 };
            let (was_depth, was_rim) = track_depth_rim(e.depth);
            let (was_depth, was_rim) = (was_depth * left, was_rim * left);

            let loose = looseness(gx, gy);
            let mut depth = was_depth;
            if depth < tread.most {
                depth += tread.press * trod * (0.75 + 0.5 * loose) * (1.0 - depth / tread.most);
            }
            depth = max_f32(depth, floor);

            // a foot flattens the loose snow it lands on, and pushes what it moves up beside it, in lumps with gaps between
            let lumps = smoothstep_f32(0.34, 0.72, loose);
            let mut rim = was_rim * (1.0 - max_f32(trod, floor));
            let untrod = 1.0 - clamp01_finite(was_depth / 0.12);
            rim += BANK_PER_PASS * bank * lumps * untrod * max_f32(1.0 - rim / BANK_MOST, 0.0);
            rim = max_f32(rim, edge * lumps);

            if abs_f32(depth - was_depth) < MARK_MIN && abs_f32(rim - was_rim) < RIM_MIN {
                continue;
            }
            let packed = track_pack_depth_rim(depth, rim);
            if packed <= 0.0 {
                continue;
            }
            texels[addr.index as usize] = TrackTexelPod {
                depth: packed,
                stamp: clock.snow_fill,
                tag: track_pack_tag_f32(addr.tx, addr.ty, PRINT_KIND_WEATHER_SNOW),
                foot_z: foot.foot_z,
            };
            *lo = (*lo).min(gy);
            *hi = (*hi).max(gy);
            mark_halo(texels, gx, gy, lo, hi);
            pressed = true;
        }
    }
    if pressed { (r + 2) as f32 / TPM } else { 0.0 }
}

/// Presses a foot of outline `shape` into lying weather snow (`Weather.PressInto`); what it returns is `press`'s.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn track_press_snow_shape(
    texels: &mut [TrackTexelPod],
    foot: &SnowFootPod,
    shape: &PrintShapePod,
    clock: &TrackClockPod,
    lo: &mut i32,
    hi: &mut i32,
) -> f32 {
    let thin = min_f32(min_f32(shape.toe_len, shape.toe_wide), min_f32(shape.heel_len, shape.heel_wide));
    if !(thin > 1e-6) {
        return 0.0;
    }
    let radius = |x: f32, y: f32| track_print_radius(EnvVec2 { x, y }, foot.heading, shape);
    let print = |_: i32, _: i32, rel: EnvVec2| -> (f32, f32) {
        let r = radius(rel.x, rel.y);
        // the radius grows by at most 1 / thin a metre, so this is the nearest the edge can be
        let near = (r - 1.0) * thin;
        if near >= RIM_MAX_M + 0.5 * WALL_M {
            return (0.0, FAR_M);
        }
        if near <= -0.5 * WALL_M {
            return (1.0, 0.0);
        }
        let step = 0.5 / TPM;
        let gx = radius(rel.x + step, rel.y) - r;
        let gy = radius(rel.x, rel.y + step) - r;
        let out_m = (r - 1.0) * step / max_f32(sqrt_f32(gx * gx + gy * gy), 1e-4);
        (1.0 - smoothstep_f32(-0.5 * WALL_M, 0.5 * WALL_M, out_m), max_f32(out_m, 0.0))
    };
    press(texels, foot, clock, track_shape_reach(shape) + 0.5 * WALL_M, print, lo, hi)
}

/// Presses a foot drawn as a `w` by `h` grid of depths, its corner at texel `(gx0, gy0)`, into lying weather snow
/// (`Weather.PressRaster`); what it returns is `press`'s.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn track_press_snow_grid(
    texels: &mut [TrackTexelPod],
    foot: &SnowFootPod,
    gx0: i32,
    gy0: i32,
    w: i32,
    h: i32,
    grid: &[f32],
    clock: &TrackClockPod,
    lo: &mut i32,
    hi: &mut i32,
) -> f32 {
    if w <= 0 || h <= 0 || w > TRACK_SIZE || h > TRACK_SIZE || ((w * h) as usize) > grid.len() || !v2_finite(foot.at) {
        return 0.0;
    }
    let at = |x: i32, y: i32| -> f32 {
        if x < 0 || y < 0 || x >= w || y >= h { 0.0 } else { grid[(y * w + x) as usize] }
    };
    let soft = |x: i32, y: i32| -> f32 {
        let row = |dy: i32| (at(x - 2, y + dy) + at(x + 2, y + dy)) + 4.0 * (at(x - 1, y + dy) + at(x + 1, y + dy)) + 6.0 * at(x, y + dy);
        (row(-2) + row(2) + 4.0 * (row(-1) + row(1)) + 6.0 * row(0)) * (1.0 / 256.0)
    };
    let rim = ceil_f32(Tread::of(foot.reach).rim_m * TPM) as i32;
    let print = |gx: i32, gy: i32, _: EnvVec2| -> (f32, f32) {
        let (x, y) = (gx - gx0, gy - gy0);
        if x < -rim || y < -rim || x >= w + rim || y >= h + rim {
            return (0.0, FAR_M);
        }
        // the grid has the sole's outline in whole texels: spread over its neighbours it has the wall of a shape's
        let floor = min_f32(1.2 * soft(x, y), 1.0);
        if at(x, y) >= 0.5 {
            return (floor, 0.0);
        }
        let mut near = i32::MAX;
        for dy in -rim..=rim {
            for dx in -rim..=rim {
                if at(x + dx, y + dy) >= 0.5 {
                    near = near.min(dx * dx + dy * dy);
                }
            }
        }
        (floor, if near == i32::MAX { FAR_M } else { (sqrt_f32(near as f32) - 0.5) / TPM })
    };
    let reach = |lo: i32, n: i32, c: f32| max_f32(abs_f32(lo as f32 / TPM - c), abs_f32((lo + n) as f32 / TPM - c));
    let (ex, ey) = (reach(gx0, w, foot.at.x), reach(gy0, h, foot.at.y));
    press(texels, foot, clock, sqrt_f32(ex * ex + ey * ey) + 2.0 / TPM, print, lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::weather_surface::{track_print_shape, track_texel_shows};
    use alloc::vec;
    use alloc::vec::Vec;

    const SOLE: PrintShapePod =
        PrintShapePod { toe_at: 0.05, toe_len: 0.085, toe_wide: 0.05, heel_at: -0.07, heel_len: 0.05, heel_wide: 0.04 };
    const AT: EnvVec2 = EnvVec2 { x: 6.0, y: 6.0 };
    const ALONG_X: EnvVec2 = EnvVec2 { x: 1.0, y: 0.0 };

    struct Field {
        t: Vec<TrackTexelPod>,
        lo: i32,
        hi: i32,
    }

    impl Field {
        fn new() -> Self {
            Field { t: vec![TrackTexelPod::default(); TRACK_CELLS], lo: i32::MAX, hi: i32::MIN }
        }

        fn step(&mut self, at: EnvVec2, shape: &PrintShapePod, snow_fill: f32) -> f32 {
            let foot = SnowFootPod { at, heading: ALONG_X, focus: at, reach: track_shape_reach(shape), foot_z: 0.0 };
            track_press_snow_shape(&mut self.t, &foot, shape, &clock(snow_fill), &mut self.lo, &mut self.hi)
        }

        fn texel(&self, x: f32, y: f32) -> TrackTexelPod {
            self.t[track_texel_addr(floor_f32(x * TPM) as i32, floor_f32(y * TPM) as i32).index as usize]
        }

        /// The depth and rim a point shows.
        fn shows(&self, x: f32, y: f32, c: &TrackClockPod) -> (f32, f32) {
            let e = self.texel(x, y);
            let left = track_texel_left(&e, c);
            let (depth, rim) = track_depth_rim(e.depth);
            (depth * left, rim * left)
        }
    }

    fn clock(snow_fill: f32) -> TrackClockPod {
        TrackClockPod { now: 50.0, rate: 0.01, snow_fill }
    }

    /// The largest difference in depth between two texels that touch, round `AT`.
    fn steepest(f: &Field) -> f32 {
        let depth = |x: i32, y: i32| track_depth_rim(f.t[track_texel_addr(x, y).index as usize].depth).0;
        let c = floor_f32(AT.x * TPM) as i32;
        let near = (c - 40..c + 40).flat_map(|y| (c - 40..c + 40).map(move |x| (x, y)));
        near.fold(0.0, |most, (x, y)| {
            let d = depth(x, y);
            max_f32(most, max_f32(abs_f32(depth(x + 1, y) - d), abs_f32(depth(x, y + 1) - d)))
        })
    }

    /// One walk along y = 6 from x = 4 to x = 8: feet 0.7 m apart, 0.1 m to either side.
    fn walk(f: &mut Field, offset: f32, snow_fill: f32) {
        for i in 0..6 {
            let side = if i % 2 == 0 { 0.1 } else { -0.1 };
            f.step(EnvVec2 { x: 4.2 + offset + 0.7 * i as f32, y: 6.0 + side }, &SOLE, snow_fill);
        }
    }

    #[test]
    fn depth_and_rim_share_one_float_and_a_print_without_a_rim_is_its_own_depth() {
        for depth in [0.0, 0.013, 0.5, 0.999, 1.0] {
            assert_eq!(track_pack_depth_rim(depth, 0.0), depth);
            for rim in [0.1, 0.5, 1.0] {
                let (d, r) = track_depth_rim(track_pack_depth_rim(depth, rim));
                assert!((d - depth).abs() < 1e-4 && (r - rim).abs() <= 0.5 / TRACK_RIM_STEPS + 1e-4, "{depth} {rim}: {d} {r}");
            }
        }
        assert_eq!(track_depth_rim(-1.0), (0.0, 0.0));
        assert_eq!(track_depth_rim(f32::NAN), (0.0, 0.0));
    }

    #[test]
    #[cfg_attr(miri, ignore)]
    fn a_path_walked_again_is_lower_wider_and_stops_short_of_a_print() {
        let mut once = Field::new();
        walk(&mut once, 0.0, 0.0);
        let c = clock(0.0);
        // between two footfalls, where no sole ever lands
        let between = |f: &Field| f.shows(5.95, 6.0, &c).0;
        let first = between(&once);
        assert!(first > 0.01, "one pass already treads the ground between two steps ({first})");
        let trod = |f: &Field| f.t.iter().filter(|e| track_depth_rim(e.depth).0 > 0.1).count();
        let (mut last, width) = (first, trod(&once));
        for pass in 1..=12 {
            walk(&mut once, 0.13 * pass as f32, 0.0);
            let now = between(&once);
            assert!(now >= last - 1e-4, "pass {pass} never raises the path ({last} -> {now})");
            last = now;
        }
        assert!(last > first + 0.2 && last < 0.95, "a worn path is much lower than a fresh one and no deeper than a print: {first} -> {last}");
        assert!(trod(&once) > width, "and wider");
    }

    #[test]
    #[cfg_attr(miri, ignore)]
    fn a_larger_foot_treads_deeper_and_wider() {
        let paw = PrintShapePod { toe_at: 0.0, toe_len: 0.4, toe_wide: 0.35, heel_at: 0.0, heel_len: 0.4, heel_wide: 0.35 };
        let (mut small, mut large) = (Field::new(), Field::new());
        let (s, l) = (small.step(AT, &SOLE, 0.0), large.step(AT, &paw, 0.0));
        assert!(l > s && s > 0.4, "{s} {l}");
        let c = clock(0.0);
        // beside each print, past its rim
        assert!(large.shows(AT.x, AT.y + 0.45, &c).0 > small.shows(AT.x, AT.y + 0.15, &c).0);
    }

    #[test]
    #[cfg_attr(miri, ignore)]
    fn a_print_in_snow_has_a_broken_rim_and_one_in_mud_has_none() {
        let mut snow = Field::new();
        snow.step(AT, &SOLE, 0.0);
        let mut mud = Field::new();
        track_print_shape(&mut mud.t, AT, ALONG_X, &clock(0.0), AT, &SOLE, 0.0, PRINT_KIND_MUD, &mut mud.lo, &mut mud.hi);
        let c = clock(0.0);
        assert!(snow.shows(AT.x + 0.05, AT.y + 0.02, &c).0 > 0.99, "flat in the middle");
        assert!(steepest(&snow) < 0.5, "no wall within a texel: {}", steepest(&snow));

        let (mut high, mut gaps, mut ring) = (0, 0, 0);
        for i in 0..360 {
            let a = i as f32 * core::f32::consts::PI / 180.0;
            let (x, y) = (AT.x + 0.05 + (0.085 + 0.012) * crate::math::cos_f32(a), AT.y + (0.05 + 0.012) * crate::math::sin_f32(a));
            if x < AT.x + 0.05 {
                continue;
            }
            ring += 1;
            let (_, rim) = snow.shows(x, y, &c);
            high += i32::from(rim > 0.5);
            gaps += i32::from(rim < 0.3);
        }
        assert!(high * 5 > ring && gaps * 20 > ring, "loose snow stands along the edge with gaps in it: {high} high, {gaps} low of {ring}");
        assert!(mud.t.iter().all(|e| track_depth_rim(e.depth).1 == 0.0), "mud keeps no rim");
        // ahead of the toe, past the rim and off the trough's own banks, the snow stands as it lay
        for (x, y) in [(0.24, 0.0), (0.3, 0.05), (-0.3, -0.04), (0.35, 0.3)] {
            assert_eq!(snow.shows(AT.x + x, AT.y + y, &c).1, 0.0, "no loose snow at {x}, {y}");
        }
        assert!(snow.shows(AT.x + 0.05, AT.y, &c).1 == 0.0, "no loose snow stands on a print's floor");
    }

    #[test]
    #[cfg_attr(miri, ignore)]
    fn a_grid_of_contact_presses_the_same_kind_of_print() {
        let (w, h) = (20, 10);
        let (gx0, gy0) = (470, 475);
        let mut grid = vec![0.0f32; (w * h) as usize];
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                grid[(y * w + x) as usize] = 1.0;
            }
        }
        let at = EnvVec2 { x: (gx0 as f32 + 10.0) / TPM, y: (gy0 as f32 + 5.0) / TPM };
        let foot = SnowFootPod { at, heading: ALONG_X, focus: at, reach: 0.12, foot_z: 0.0 };
        let mut f = Field::new();
        let c = clock(0.0);
        assert!(track_press_snow_grid(&mut f.t, &foot, gx0, gy0, w, h, &grid, &c, &mut f.lo, &mut f.hi) > 0.0);
        assert!(f.shows(at.x, at.y, &c).0 > 0.99);
        assert!(steepest(&f) <= 0.5, "no wall within a texel: {}", steepest(&f));
        let rims = (gx0..gx0 + w).filter(|&gx| track_depth_rim(f.t[track_texel_addr(gx, gy0 - 1).index as usize].depth).1 > 0.4).count();
        assert!(rims >= 3, "loose snow stands beside it ({rims} texels)");
        // a grid shorter than it says is refused
        assert_eq!(track_press_snow_grid(&mut f.t, &foot, gx0, gy0, w, h, &grid[1..], &c, &mut f.lo, &mut f.hi), 0.0);
    }

    #[test]
    #[cfg_attr(miri, ignore)]
    fn every_pressed_texel_is_ringed_so_the_stage_never_cuts_its_edge() {
        let mut f = Field::new();
        f.step(EnvVec2 { x: 0.02, y: 0.02 }, &SOLE, 0.0);
        for gy in -60..60 {
            for gx in -60..60 {
                if f.t[track_texel_addr(gx, gy).index as usize].depth <= 0.0 {
                    continue;
                }
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (1, 1), (-1, -1)] {
                    assert_ne!(f.t[track_texel_addr(gx + dx, gy + dy).index as usize].depth, 0.0);
                }
                assert!(f.lo < gy && f.hi > gy, "its rows are marked for upload");
            }
        }
    }

    #[test]
    #[cfg_attr(miri, ignore)]
    fn snow_and_soft_ground_fade_on_their_own_clocks() {
        let mut f = Field::new();
        f.step(AT, &SOLE, 2.0);
        let sand_at = EnvVec2 { x: 9.0, y: 9.0 };
        track_print_shape(&mut f.t, sand_at, ALONG_X, &clock(2.0), sand_at, &SOLE, 0.0, PRINT_KIND_SAND, &mut f.lo, &mut f.hi);
        let snow = |c: &TrackClockPod| f.shows(AT.x + 0.05, AT.y, c).0;
        let sand = |c: &TrackClockPod| f.shows(sand_at.x + 0.05, sand_at.y, c).0;
        let later = TrackClockPod { now: 100.0, rate: 0.01, snow_fill: 2.0 };
        assert!(snow(&later) > 0.99 && (sand(&later) - 0.5).abs() < 0.02, "time alone fills sand, not snow");
        let snowed = TrackClockPod { now: 50.0, rate: 0.01, snow_fill: 2.5 };
        assert!((snow(&snowed) - 0.5).abs() < 0.02 && sand(&snowed) > 0.98, "fresh snow fills snow, not sand");
        let e = f.texel(AT.x + 0.05, AT.y);
        assert_eq!(track_texel_shows(&e, 0, 0, 0.0, &TrackClockPod { snow_fill: 3.01, ..snowed }), 0.0);
    }

    #[test]
    fn the_fill_clock_runs_with_the_snowfall_and_passes_every_print_when_the_snow_is_gone() {
        assert_eq!(track_snow_fill(3.0, f32::NEG_INFINITY, 1.0, 1.0, 5.0, 10.0), 3.0, "nothing pressed: nothing to fill");
        assert_eq!(track_snow_fill(3.0, 3.0, 1.0, 0.0, 5.0, 10.0), 3.0, "no snow falls: prints stay");
        assert!((track_snow_fill(3.0, 3.0, 1.0, 1.0, 5.0, 10.0) - 3.5).abs() < 1e-9);
        assert!((track_snow_fill(3.0, 3.0, 1.0, 0.5, 5.0, 10.0) - 3.25).abs() < 1e-9, "a thin fall fills slower");
        assert!(track_snow_fill(3.0, 3.0, 0.0, 0.0, 0.1, 10.0) - 3.0 > 1.0, "the cover melted: its prints are gone with it");
        assert_eq!(track_snow_fill(3.0, 3.0, 1.0, 1.0, 1e6, 10.0), 3.0 + SNOW_FILL_DONE, "it stops once the last print is full");
        assert_eq!(track_snow_fill(f64::NAN, 3.0, 1.0, 1.0, f32::NAN, f32::NAN), 0.0);
        // a frame's worth still moves the clock the stage reads, a day of heavy snow in
        let day = 8000.0f64;
        let mut fill = day;
        for _ in 0..600 {
            fill = track_snow_fill(fill, day as f32, 1.0, 1.0, 0.016, 10.0);
        }
        assert!(((fill as f32 - day as f32) - 0.96).abs() < 0.002, "{fill}");
    }
}
