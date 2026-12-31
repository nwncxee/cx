//! Grass Field & Atlas (`GrassField`, `GrassField.Bins`, `GrassField.Border`, `GrassField.Db`,
//! `GrassField.Programs`, `GrassField.Push`, `GrassField.Samplers`, `GrassAtlas`):
//! Verus-verified face blade & scatter record budgets, push-field & grass-mask bounds, 2x2 atlas
//! rect partitioning, Murmur3 avalanche hash, and NaN-safe LOD/cull/horizon/border/push/atlas kernels.

use alloc::vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::{abs_f32, max_f32, min_f32, round_ties_even_f32, sqrt_f32};

use super::types::*;

// ===========================================================================
// Verus-Verified Integer, Bin/Mask Indexing, Budget & Atlas Rect Core
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
fn mul32_wrap(a: u32, b: u32) -> u32 {
    let a64 = a as u64;
    let b64 = b as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(a64 * b64 <= u64::MAX) by(nonlinear_arith)
            requires a64 <= u32::MAX as u64, b64 <= u32::MAX as u64;
    }
    ((a64 * b64) & 0xFFFF_FFFFu64) as u32
}

/// Deterministic Murmur3-style 32-bit avalanche finalizer (`GrassField.Hash`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn grass_hash(mut x: u32) -> u32 {
    x = x ^ (x >> 16u32);
    x = mul32_wrap(x, 0x7feb_352du32);
    x = x ^ (x >> 15u32);
    x = mul32_wrap(x, 0x846c_a68bu32);
    x = x ^ (x >> 16u32);
    x
}

/// Clamp a per-face blade count into `0..=GRASS_MAX_BLADES_PER_FACE (4096)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    ensures
        0 <= c && c <= GRASS_MAX_BLADES_PER_FACE,
        raw <= 0 ==> c == 0,
        raw >= GRASS_MAX_BLADES_PER_FACE as i64 ==> c == GRASS_MAX_BLADES_PER_FACE,
))]
pub const fn grass_blades_for_face_clamped(raw: i64) -> i32 {
    if raw <= 0 {
        0
    } else if raw >= GRASS_MAX_BLADES_PER_FACE as i64 {
        GRASS_MAX_BLADES_PER_FACE
    } else {
        raw as i32
    }
}

/// Workgroup split count for the largest visible patch (`1..=GRASS_MAX_SPLIT (64)`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        1 <= s && s <= GRASS_MAX_SPLIT,
))]
pub const fn grass_split_groups(max_blades: i64) -> i32 {
    if max_blades <= GRASS_SPLIT_BLADES as i64 {
        return 1;
    }
    let max_total = (GRASS_MAX_SPLIT as i64) * (GRASS_SPLIT_BLADES as i64);
    if max_blades >= max_total {
        return GRASS_MAX_SPLIT;
    }
    let groups = (max_blades + (GRASS_SPLIT_BLADES as i64) - 1) / (GRASS_SPLIT_BLADES as i64);
    if groups < 1 {
        1
    } else if groups > GRASS_MAX_SPLIT as i64 {
        GRASS_MAX_SPLIT
    } else {
        groups as i32
    }
}

/// Allocate up to `want` records from the `GRASS_RECORD_CAP (2^21)` per-frame stream budget.
/// Returns `(taken, clipped)` and conserves `0 <= *used <= GRASS_RECORD_CAP`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= *old(used) && *old(used) <= GRASS_RECORD_CAP,
        want >= 0,
    ensures
        0 <= *final(used) && *final(used) <= GRASS_RECORD_CAP,
        *final(used) == *old(used) + r.0,
        0 <= r.0 && r.0 <= want,
        r.1 <==> (r.0 < want),
))]
pub fn grass_take_record_budget(used: &mut i64, want: i64) -> (i64, bool) {
    let rem = GRASS_RECORD_CAP - *used;
    let take = if want <= rem { want } else { rem };
    *used = *used + take;
    (take, take < want)
}

/// Clamp raw `i64` push-field texel bounds into `[0, GRASS_PUSH_RES (256))`.
/// Eliminates all signed 32-bit overflow bugs in `GrassField.SplatBounds` / `CullBounds`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(b =>
    ensures
        spec_push_bounds_valid(b, GRASS_PUSH_RES as int),
))]
pub const fn grass_push_bounds_clamp(x0: i64, y0: i64, x1: i64, y1: i64) -> PushBounds {
    let hi_lim = (GRASS_PUSH_RES as i64) - 1;
    let cx0 = if x0 < 0 { 0 } else if x0 > hi_lim { hi_lim + 1 } else { x0 };
    let cy0 = if y0 < 0 { 0 } else if y0 > hi_lim { hi_lim + 1 } else { y0 };
    let cx1 = if x1 < 0 { -1 } else if x1 > hi_lim { hi_lim } else { x1 };
    let cy1 = if y1 < 0 { -1 } else if y1 > hi_lim { hi_lim } else { y1 };
    if cx0 <= cx1 && cy0 <= cy1 {
        PushBounds {
            valid: 1,
            _pad: [0; 3],
            x0: cx0 as i32,
            y0: cy0 as i32,
            x1: cx1 as i32,
            y1: cy1 as i32,
        }
    } else {
        PushBounds {
            valid: 0,
            _pad: [0; 3],
            x0: 0,
            y0: 0,
            x1: -1,
            y1: -1,
        }
    }
}

/// Convert any texel rect `(x0..=x1, y0..=y1)` into a strictly in-bounds grass-mask cell rect
/// inside `[0, GRASS_MASK_RES (64))^2` (`GrassField.OnGrass`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(b =>
    ensures
        spec_push_bounds_valid(b, GRASS_MASK_RES as int),
))]
pub const fn grass_mask_cell_range(x0: i32, y0: i32, x1: i32, y1: i32) -> PushBounds {
    let tb = grass_push_bounds_clamp(x0 as i64, y0 as i64, x1 as i64, y1 as i64);
    if tb.valid == 0 {
        return PushBounds {
            valid: 0,
            _pad: [0; 3],
            x0: 0,
            y0: 0,
            x1: -1,
            y1: -1,
        };
    }
    PushBounds {
        valid: 1,
        _pad: [0; 3],
        x0: tb.x0 / GRASS_MASK_CELL,
        y0: tb.y0 / GRASS_MASK_CELL,
        x1: tb.x1 / GRASS_MASK_CELL,
        y1: tb.y1 / GRASS_MASK_CELL,
    }
}

/// Checked grass-mask query (`GrassField.OnGrass`): true iff any cell overlapping `[x0..=x1, y0..=y1]`
/// is non-zero in `mask` (`GRASS_MASK_CELLS = 4096`). Safe even on unclamped/negative coords.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(hit =>
    requires
        mask.len() >= GRASS_MASK_CELLS,
    ensures
        true,
))]
pub fn grass_on_grass(mask: &[u8], x0: i32, y0: i32, x1: i32, y1: i32) -> bool {
    let mb = grass_mask_cell_range(x0, y0, x1, y1);
    if mb.valid == 0 {
        return false;
    }
    let mut y = mb.y0;
    while y <= mb.y1 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                mb.valid == 1u8,
                spec_push_bounds_valid(mb, GRASS_MASK_RES as int),
                mb.y0 <= y,
                y <= mb.y1 + 1,
                mask.len() >= GRASS_MASK_CELLS,
            ]);
            verus_builtin::decreases(mb.y1 + 1 - y);
        });
        let mut x = mb.x0;
        while x <= mb.x1 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    mb.valid == 1u8,
                    spec_push_bounds_valid(mb, GRASS_MASK_RES as int),
                    mb.y0 <= y && y <= mb.y1,
                    mb.x0 <= x,
                    x <= mb.x1 + 1,
                    mask.len() >= GRASS_MASK_CELLS,
                ]);
                verus_builtin::decreases(mb.x1 + 1 - x);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(0 <= y * 64i32 + x && (y * 64i32 + x) < 4096i32) by(nonlinear_arith)
                    requires 0 <= x < 64i32, 0 <= y < 64i32;
            }
            let idx = (y * GRASS_MASK_RES + x) as usize;
            if mask[idx] != 0 {
                return true;
            }
            x += 1;
        }
        y += 1;
    }
    false
}

/// Compute inclusive sub-rect `[x0..=x1, y0..=y1]` of cell `cell_idx` (`0..4`) in a 2x2 grass atlas
/// of size `w x h`. Rejects empty/undersized sheets (`cw < 4 || ch < 4`) so div-by-zero is impossible.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0u8 || r.valid == 1u8,
        (r.valid == 1u8) <==> (w >= 8 && h >= 8 && cell_idx < 4),
        r.valid == 1u8 ==> (
            w >= 8 && h >= 8 && cell_idx < 4
            && 0 <= r.x0 && r.x0 <= r.x1 && r.x1 < w
            && 0 <= r.y0 && r.y0 <= r.y1 && r.y1 < h
            && (r.x1 - r.x0 + 1) == w / 2
            && (r.y1 - r.y0 + 1) == h / 2
            && (r.x1 - r.x0 + 1) >= 4
            && (r.y1 - r.y0 + 1) >= 4
            && ((cell_idx == 0 || cell_idx == 2) ==> r.x0 == 0)
            && ((cell_idx == 1 || cell_idx == 3) ==> r.x0 == w / 2)
            && ((cell_idx == 0 || cell_idx == 1) ==> r.y0 == 0)
            && ((cell_idx == 2 || cell_idx == 3) ==> r.y0 == h / 2)
        ),
))]
pub const fn grass_atlas_cell_rect(w: i32, h: i32, cell_idx: usize) -> PushBounds {
    if w < 8 || h < 8 || cell_idx >= 4 {
        return PushBounds {
            valid: 0,
            _pad: [0; 3],
            x0: 0,
            y0: 0,
            x1: -1,
            y1: -1,
        };
    }
    let cw = w / 2;
    let ch = h / 2;
    let x0 = if cell_idx == 1 || cell_idx == 3 { cw } else { 0 };
    let y0 = if cell_idx >= 2 { ch } else { 0 };
    PushBounds {
        valid: 1,
        _pad: [0; 3],
        x0,
        y0,
        x1: x0 + cw - 1,
        y1: y0 + ch - 1,
    }
}

// ===========================================================================
// Verus End-to-End Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves every clamped push-field rect and grass-mask cell range stay strictly within
    /// `256 x 256` and `64 x 64` respectively.
    pub fn prove_grass_push_and_mask_bounds(
        x0: i64,
        y0: i64,
        x1: i64,
        y1: i64,
    ) -> (out: (PushBounds, PushBounds))
        ensures
            spec_push_bounds_valid(out.0, GRASS_PUSH_RES as int),
            spec_push_bounds_valid(out.1, GRASS_MASK_RES as int),
    {
        let pb = grass_push_bounds_clamp(x0, y0, x1, y1);
        let mb = if pb.valid == 1 {
            grass_mask_cell_range(pb.x0, pb.y0, pb.x1, pb.y1)
        } else {
            grass_mask_cell_range(0, 0, -1, -1)
        };
        (pb, mb)
    }

    /// Proves sequential `grass_take_record_budget` allocations never exceed `GRASS_RECORD_CAP`
    /// and conserve total allocated records.
    pub fn prove_grass_budget_conservation(near_want: i64, far_want: i64) -> (out: (i64, i64, i64))
        requires
            near_want >= 0,
            far_want >= 0,
        ensures
            0 <= out.0 && out.0 <= near_want,
            0 <= out.1 && out.1 <= far_want,
            out.2 == out.0 + out.1,
            out.2 <= GRASS_RECORD_CAP,
    {
        let mut used: i64 = 0;
        let (n, _) = grass_take_record_budget(&mut used, near_want);
        let (f, _) = grass_take_record_budget(&mut used, far_want);
        (n, f, used)
    }

    /// Proves all four 2x2 grass atlas rects for any `w >= 8, h >= 8` are strictly in-bounds
    /// and pairwise disjoint.
    pub fn prove_grass_atlas_rects_disjoint_and_in_bounds(w: i32, h: i32) -> (out: (PushBounds, PushBounds, PushBounds, PushBounds))
        requires
            w >= 8,
            h >= 8,
        ensures
            out.0.valid == 1u8 && out.1.valid == 1u8 && out.2.valid == 1u8 && out.3.valid == 1u8,
            out.0.x1 < out.1.x0,
            out.2.x1 < out.3.x0,
            out.0.y1 < out.2.y0,
            out.1.y1 < out.3.y0,
            out.3.x1 < w && out.3.y1 < h,
    {
        let c0 = grass_atlas_cell_rect(w, h, 0);
        let c1 = grass_atlas_cell_rect(w, h, 1);
        let c2 = grass_atlas_cell_rect(w, h, 2);
        let c3 = grass_atlas_cell_rect(w, h, 3);
        (c0, c1, c2, c3)
    }
}

// ===========================================================================
// NaN-Safe Floating-Point Kernels (External to Verus)
// ===========================================================================

/// Per-face blade count (`GrassField.BladesForFace`), fixing negative/NaN/overflow bugs.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn grass_blades_for_face(authored: i32, per: f32) -> i32 {
    if authored <= 0 || !per.is_finite() || per <= 0.0 {
        return 0;
    }
    let prod = (authored as f64) * (per as f64);
    if !prod.is_finite() || prod <= 0.0 {
        return 0;
    }
    let raw = if prod >= (GRASS_MAX_BLADES_PER_FACE as f64) {
        GRASS_MAX_BLADES_PER_FACE as i64
    } else {
        prod as i64
    };
    grass_blades_for_face_clamped(raw)
}

/// Deterministic PRNG step in `[0, 1)` (`GrassField.Rnd`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn grass_rnd(state: &mut u32) -> f32 {
    *state = grass_hash(state.wrapping_add(0x9e37_79b9u32));
    ((*state >> 8) as f32) * (1.0 / 16_777_216.0)
}

/// Share of grass blades thinned by snow cover or snowfall (`GrassField.SnowThinShare`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn grass_snow_thin_share(cover: f32, falling: f32, snow_thin_knob: f32, snow_fall_knob: f32) -> f32 {
    let c = if cover.is_finite() { cover } else { 0.0 };
    let f = if falling.is_finite() { falling } else { 0.0 };
    let tk = if snow_thin_knob.is_finite() { snow_thin_knob } else { 0.0 };
    let fk = if snow_fall_knob.is_finite() { snow_fall_knob } else { 1.0 };
    max_f32(c * tk, f * (1.0 - fk))
}

/// Distance-ladder fraction of blades drawn (`GrassField.Keep`), NaN-safe and monotone non-increasing.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn grass_keep(d: f32, lod: f32, lod_min: f32) -> f32 {
    let lmin = clamp01_finite(lod_min);
    if !d.is_finite() || !lod.is_finite() {
        return lmin;
    }
    if d <= lod || d <= 0.0 {
        return 1.0;
    }
    let r = lod / d;
    if !r.is_finite() {
        return lmin;
    }
    max_f32(lmin, r * r)
}

/// Effective grass far distance under the soft horizon patch budget (`GrassField.HorizonFarDist`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grass_horizon_far_dist(
    far_dist: f32,
    lod: f32,
    budget: i32,
    total_visible: i32,
    near_count: i32,
    hist: &[i32],
) -> f32 {
    if !far_dist.is_finite() || far_dist <= 0.0 {
        return 0.0;
    }
    if budget <= 0 || total_visible <= budget {
        return far_dist;
    }
    let safe_lod = if lod.is_finite() && lod > 0.0 { lod } else { 0.0 };
    let floor_far = min_f32(max_f32(safe_lod, GRASS_HORIZON_MIN_FAR), far_dist);
    let span = far_dist - floor_far;
    if span <= 0.0 || hist.is_empty() {
        return far_dist;
    }
    if near_count >= budget {
        return floor_far;
    }
    let mut acc = near_count.max(0);
    let step = span / (hist.len() as f32);
    for (b, &raw_c) in hist.iter().enumerate() {
        let c = raw_c.max(0);
        if c == 0 || acc.saturating_add(c) <= budget {
            acc = acc.saturating_add(c);
            continue;
        }
        let frac = ((budget - acc) as f32) / (c as f32);
        return floor_far + ((b as f32) + frac) * step;
    }
    far_dist
}

/// The least full-density radius the record budget pulls the ladder in to, in metres.
const GRASS_FIT_MIN_LOD: f32 = 10.0;
/// How far past a blade's keep its rank may lie before it is gone: the scatter's fade ramp.
const GRASS_KEEP_RAMP: f32 = 1.2;
/// Halvings of the radius search: a 200 m ladder settles to about a centimetre.
const GRASS_FIT_STEPS: u32 = 14;

/// The shares of a material's blades that its procedural-blade cells and its card cells take, as the scatter picks
/// a cell: the first whose running sum passes the draw, cell 0 when none does.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grass_cell_shares(cells: &GrassCells) -> (f32, f32) {
    let mut share = [0.0f32; 4];
    let mut acc = 0.0f32;
    for (s, &p) in share.iter_mut().zip(&cells.prob) {
        let next = min_f32(acc + if p.is_finite() { max_f32(p, 0.0) } else { 0.0 }, 1.0);
        *s = next - acc;
        acc = next;
    }
    share[0] += 1.0 - acc;
    let mut out = (0.0, 0.0);
    for (k, &s) in share.iter().enumerate() {
        if (cells.blade_bits >> k) & 1 != 0 { out.0 += s } else { out.1 += s }
    }
    out
}

/// Records one draw may take: how many the ladder is expected to leave it, and the most there are.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Copy, Clone, Default)]
struct RegionWant {
    expect: f64,
    most: i64,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl RegionWant {
    fn add(&mut self, blades: i32, share: f32) {
        if share > 0.0 {
            self.expect += f64::from(blades) * f64::from(share);
            self.most += i64::from(blades);
        }
    }

    /// The region's size: six deviations over what is expected, since each blade survives by its own hash.
    fn records(self) -> i64 {
        if self.expect <= 0.0 {
            return 0;
        }
        let slack = 6.0 * f64::from(sqrt_f32(self.expect as f32)) + 16.0;
        ((self.expect + slack) as i64).min(self.most)
    }
}

/// Every draw's want at one full-density radius.
#[cfg_attr(verus_keep_ghost, verifier::external)]
struct RegionWants {
    near: RegionWant,
    far: RegionWant,
    cards: [RegionWant; GRASS_MAX_MATERIALS],
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl RegionWants {
    fn at(lod: f32, patches: &[GrassPatchSpan], shares: &[(f32, f32)], t: &GrassPlanTerms) -> Self {
        let zero = RegionWant::default();
        let mut w = Self { near: zero, far: zero, cards: [zero; GRASS_MAX_MATERIALS] };
        let standing = 1.0 - clamp01_finite(t.snow_thin);
        let tuft = if t.tuft_keep.is_finite() { max_f32(t.tuft_keep, 1.0) } else { 1.0 };
        for p in patches {
            let Some(&(blade, card)) = usize::try_from(p.mat).ok().and_then(|m| shares.get(m)) else {
                continue;
            };
            let blades = p.blades.max(0);
            let keep = grass_keep(p.near, lod, t.lod_min);
            let kept = min_f32(min_f32(keep * tuft, 1.0) * GRASS_KEEP_RAMP, standing);
            // a patch across the detail radius may give either draw all it keeps
            if p.near < t.blade_lod {
                w.near.add(blades, kept * blade);
            }
            if p.far >= t.blade_lod {
                w.far.add(blades, kept * blade);
            }
            w.cards[p.mat as usize].add(blades, min_f32(keep * GRASS_KEEP_RAMP, standing) * card);
        }
        w
    }

    fn records(&self) -> i64 {
        self.near.records() + self.far.records() + self.cards.iter().map(|c| c.records()).sum::<i64>()
    }
}

/// Size the frame's record regions to what the scatter leaves standing (`GrassField.Plan`). Past
/// `GRASS_RECORD_CAP` the full-density radius comes in until they fit, so distant grass thins by rank; a view
/// that still does not fit scales every region alike. No draw with blades to show is ever left without a region.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grass_plan_regions(
    patches: &[GrassPatchSpan],
    cells: &[GrassCells],
    t: &GrassPlanTerms,
    cards: &mut [i32],
) -> GrassRegions {
    cards.fill(0);
    let mats = cells.len().min(cards.len()).min(GRASS_MAX_MATERIALS);
    let mut shares = [(0.0f32, 0.0f32); GRASS_MAX_MATERIALS];
    for (s, c) in shares.iter_mut().zip(&cells[..mats]) {
        *s = grass_cell_shares(c);
    }
    let shares = &shares[..mats];
    let mut lod = if t.lod.is_finite() { max_f32(t.lod, 0.0) } else { 0.0 };
    let mut wants = RegionWants::at(lod, patches, shares, t);
    let fitted = wants.records() > GRASS_RECORD_CAP;
    if fitted {
        let mut hi = lod;
        lod = min_f32(lod, GRASS_FIT_MIN_LOD);
        wants = RegionWants::at(lod, patches, shares, t);
        if wants.records() <= GRASS_RECORD_CAP {
            for _ in 0..GRASS_FIT_STEPS {
                let mid = 0.5 * (lod + hi);
                let w = RegionWants::at(mid, patches, shares, t);
                if w.records() <= GRASS_RECORD_CAP {
                    lod = mid;
                    wants = w;
                } else {
                    hi = mid;
                }
            }
        }
    }
    let total = wants.records();
    // room for the one record each scaled region is owed
    let room = GRASS_RECORD_CAP - (GRASS_MAX_MATERIALS as i64 + 2);
    let mut used = 0i64;
    let mut take = |w: RegionWant| {
        let n = w.records();
        let n = if total <= GRASS_RECORD_CAP || n == 0 { n } else { (n * room / total).max(1) };
        grass_take_record_budget(&mut used, n).0 as i32
    };
    let (near, far) = (take(wants.near), take(wants.far));
    for (out, &w) in cards.iter_mut().zip(&wants.cards[..mats]) {
        *out = take(w);
    }
    GrassRegions { lod, near, far, cards: used as i32 - near - far, fitted: u32::from(fitted) }
}

/// The side of the map of the ground's colour and how far up it reaches, in metres.
const GRASS_TERRAIN_SIDE: f32 = 224.0;
const GRASS_TERRAIN_DEEP: f32 = 96.0;
/// How far the eye goes from the map's middle before it is drawn anew.
const GRASS_TERRAIN_SLACK: f32 = 16.0;
/// Frames until the map is drawn again where it lies: a tile's texture comes up after the tile does, so soon at first,
/// and then seldom.
const GRASS_TERRAIN_AGAIN: (i32, i32) = (30, 960);

/// Where the map of the ground's colour, `texels` a side, goes for an eye at `eye` in frame `frame`, when `was` does not do:
/// none was drawn, the eye left its middle, or it is due again. Its corner lies on the texel grid of the world, so a map that
/// moves gives the ground the colours it had.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grass_terrain_next(was: &GrassTerrain, eye: EnvVec3, frame: i32, texels: i32) -> Option<GrassTerrain> {
    if !(eye.x.is_finite() && eye.y.is_finite() && eye.z.is_finite()) || texels <= 0 {
        return None;
    }
    let half = GRASS_TERRAIN_SIDE * 0.5;
    let away = |a: f32, b: f32| abs_f32(a - b) > GRASS_TERRAIN_SLACK;
    let moved = away(eye.x, was.x + half) || away(eye.y, was.y + half) || away(eye.z, was.z + GRASS_TERRAIN_DEEP * 0.5);
    let every = (i64::from(GRASS_TERRAIN_AGAIN.0) << was.draws.clamp(1, 16).saturating_sub(1)).min(GRASS_TERRAIN_AGAIN.1.into());
    let due = i64::from(frame) - i64::from(was.frame);
    if was.draws > 0 && !moved && (0..every).contains(&due) {
        return None;
    }
    let texel = GRASS_TERRAIN_SIDE / texels as f32;
    let snap = |v: f32| round_ties_even_f32((v - half) / texel) * texel;
    // where it lies already it stays: only a move needs another place
    let (x, y, z) = if was.draws > 0 && !moved {
        (was.x, was.y, was.z)
    } else {
        (snap(eye.x), snap(eye.y), round_ties_even_f32(eye.z) - GRASS_TERRAIN_DEEP * 0.5)
    };
    let draws = was.draws.max(0).saturating_add(1);
    Some(GrassTerrain { x, y, z, side: GRASS_TERRAIN_SIDE, deep: GRASS_TERRAIN_DEEP, frame, draws })
}

/// Extract 6 inward-facing frustum planes from row-major `VP` (`GrassField.Frustum`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grass_frustum_planes(vp: &EnvMat4, out_planes: &mut [EnvVec4; 6]) {
    let m = &vp.m;
    let w = EnvVec4 { x: m[3], y: m[7], z: m[11], w: m[15] };
    for i in 0..6usize {
        let col = match i >> 1 {
            0 => EnvVec4 { x: m[0], y: m[4], z: m[8], w: m[12] },
            1 => EnvVec4 { x: m[1], y: m[5], z: m[9], w: m[13] },
            _ => EnvVec4 { x: m[2], y: m[6], z: m[10], w: m[14] },
        };
        out_planes[i] = if (i & 1) == 0 {
            EnvVec4 { x: w.x + col.x, y: w.y + col.y, z: w.z + col.z, w: w.w + col.w }
        } else {
            EnvVec4 { x: w.x - col.x, y: w.y - col.y, z: w.z - col.z, w: w.w - col.w }
        };
    }
}

/// Positive-vertex AABB frustum visibility test (`GrassField.Visible`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grass_box_visible(min: EnvVec3, max: EnvVec3, planes: &[EnvVec4; 6]) -> bool {
    if !v3_finite(min) || !v3_finite(max) {
        return false;
    }
    for pl in planes {
        let px = if pl.x >= 0.0 { max.x } else { min.x };
        let py = if pl.y >= 0.0 { max.y } else { min.y };
        let pz = if pl.z >= 0.0 { max.z } else { min.z };
        if pl.x * px + pl.y * py + pl.z * pz + pl.w < 0.0 {
            return false;
        }
    }
    true
}

/// Nearest distance from `p` to AABB `[min, max]` (`GrassField.BoxDistance`), 0 inside.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn grass_box_distance(min: EnvVec3, max: EnvVec3, p: EnvVec3) -> f32 {
    if !v3_finite(min) || !v3_finite(max) || !v3_finite(p) {
        return f32::INFINITY;
    }
    let dx = max_f32(max_f32(min.x - p.x, 0.0), p.x - max.x);
    let dy = max_f32(max_f32(min.y - p.y, 0.0), p.y - max.y);
    let dz = max_f32(max_f32(min.z - p.z, 0.0), p.z - max.z);
    sqrt_f32(dx * dx + dy * dy + dz * dz)
}

/// Farthest distance from `p` to AABB `[min, max]` (`GrassField.BoxFar`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn grass_box_far(min: EnvVec3, max: EnvVec3, p: EnvVec3) -> f32 {
    if !v3_finite(min) || !v3_finite(max) || !v3_finite(p) {
        return 0.0;
    }
    let dx = max_f32(p.x - min.x, max.x - p.x);
    let dy = max_f32(p.y - min.y, max.y - p.y);
    let dz = max_f32(p.z - min.z, max.z - p.z);
    sqrt_f32(dx * dx + dy * dy + dz * dz)
}

/// Sphere against six inward-facing `CullPlane`s `(nx, ny, nz, d)` (`GrassField.SphereVisible`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grass_sphere_visible(centre: EnvVec3, radius: f32, planes: &[EnvVec4; 6]) -> bool {
    if !v3_finite(centre) || !radius.is_finite() || radius < 0.0 {
        return false;
    }
    for pl in planes {
        let sd = pl.x * centre.x + pl.y * centre.y + pl.z * centre.z + pl.w;
        if sd < -radius {
            return false;
        }
    }
    true
}

/// 2D barycentric containment test in XY with edge slack (`GrassField.Border.PointInTri2D`).
/// Fixes NaN false-positive hit bug when `denom` or inputs are non-finite.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grass_border_point_in_tri_2d(
    px: f32,
    py: f32,
    a: EnvVec3,
    b: EnvVec3,
    c: EnvVec3,
) -> TriHitOut {
    let miss = TriHitOut { hit: 0, _pad: [0; 3], z: 0.0 };
    if !px.is_finite() || !py.is_finite() || !v3_finite(a) || !v3_finite(b) || !v3_finite(c) {
        return miss;
    }
    let v0x = c.x - a.x;
    let v0y = c.y - a.y;
    let v1x = b.x - a.x;
    let v1y = b.y - a.y;
    let v2x = px - a.x;
    let v2y = py - a.y;
    let d00 = v0x * v0x + v0y * v0y;
    let d01 = v0x * v1x + v0y * v1y;
    let d11 = v1x * v1x + v1y * v1y;
    let denom = d00 * d11 - d01 * d01;
    if !denom.is_finite() || abs_f32(denom) < 1e-8 {
        return miss;
    }
    let inv = 1.0 / denom;
    let d20 = v2x * v0x + v2y * v0y;
    let d21 = v2x * v1x + v2y * v1y;
    let u = (d11 * d20 - d01 * d21) * inv;
    let v = (d00 * d21 - d01 * d20) * inv;
    if !u.is_finite() || !v.is_finite() || u < -0.02 || v < -0.02 || u + v > 1.02 {
        return miss;
    }
    let z = a.z + u * (c.z - a.z) + v * (b.z - a.z);
    if !z.is_finite() {
        return miss;
    }
    TriHitOut { hit: 1, _pad: [0; 3], z }
}

/// Clamped texel rect for radial grass displacement splat (`GrassField.SplatBounds`).
/// Fixes NaN/Inf/i32-overflow bugs while preserving exact parity with `GrassField.SelfCheck`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grass_splat_bounds(gx: f32, gy: f32, r_tex: f32) -> PushBounds {
    let empty = PushBounds { valid: 0, _pad: [0; 3], x0: 0, y0: 0, x1: -1, y1: -1 };
    if !gx.is_finite() || !gy.is_finite() || !r_tex.is_finite() || r_tex <= 0.0 {
        return empty;
    }
    let clamp_coord = |v: f32| -> i64 {
        if v < -1e9 {
            -1_000_000_000
        } else if v > 1e9 {
            1_000_000_000
        } else {
            v as i64
        }
    };
    let lo = clamp_coord(r_tex + 1.0);
    let ix = clamp_coord(gx);
    let iy = clamp_coord(gy);
    grass_push_bounds_clamp(ix - lo, iy - lo, ix + lo, iy + lo)
}

/// Clamped texel rect for rectangular grass cull stamp (`GrassField.CullBounds`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grass_cull_bounds(gx: f32, gy: f32, hx: f32, hy: f32) -> PushBounds {
    let empty = PushBounds { valid: 0, _pad: [0; 3], x0: 0, y0: 0, x1: -1, y1: -1 };
    if !gx.is_finite() || !gy.is_finite() || !hx.is_finite() || !hy.is_finite() || hx <= 0.0 || hy <= 0.0 {
        return empty;
    }
    let clamp_coord = |v: f32| -> i64 {
        if v < -1e9 {
            -1_000_000_000
        } else if v > 1e9 {
            1_000_000_000
        } else {
            v as i64
        }
    };
    let x0 = clamp_coord(gx - hx);
    let x1 = clamp_coord(gx + hx) + 1;
    let y0 = clamp_coord(gy - hy);
    let y1 = clamp_coord(gy + hy) + 1;
    grass_push_bounds_clamp(x0, y0, x1, y1)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn sat_u8(v: f32) -> u8 {
    if !v.is_finite() || v <= 0.0 {
        0
    } else if v >= 255.0 {
        255
    } else {
        round_ties_even_f32(v) as u8
    }
}

/// Stamp one gob's radial push into the `256x256x4` RGBA8 push field (`GrassField.Splat`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grass_splat_field(field: &mut [u8], gx: f32, gy: f32, r_tex: f32) {
    if field.len() < GRASS_PUSH_BYTES {
        return;
    }
    let b = grass_splat_bounds(gx, gy, r_tex);
    if b.valid == 0 {
        return;
    }
    for y in (b.y0 as usize)..=(b.y1 as usize) {
        let row = y * GRASS_PUSH_RES_USIZE;
        for x in (b.x0 as usize)..=(b.x1 as usize) {
            let dx = (x as f32) + 0.5 - gx;
            let dy = (y as f32) + 0.5 - gy;
            let d = sqrt_f32(dx * dx + dy * dy);
            if d >= r_tex {
                continue;
            }
            let t = 1.0 - d / r_tex;
            let m = t * t * (3.0 - 2.0 * t);
            let inv = if d > 1e-3 { m / d } else { 0.0 };
            let o = (row + x) * GRASS_PUSH_CHANNELS;
            field[o] = sat_u8((field[o] as f32) + dx * inv * 127.0);
            field[o + 1] = sat_u8((field[o + 1] as f32) + dy * inv * 127.0);
            let f = sat_u8(m * 255.0);
            if f > field[o + 2] {
                field[o + 2] = f;
            }
        }
    }
}

/// Stamp one solid object's soft-edged cull footprint into channel A (`GrassField.CullRect`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grass_cull_rect_field(field: &mut [u8], gx: f32, gy: f32, hx: f32, hy: f32) {
    if field.len() < GRASS_PUSH_BYTES {
        return;
    }
    let b = grass_cull_bounds(gx, gy, hx, hy);
    if b.valid == 0 {
        return;
    }
    for y in (b.y0 as usize)..=(b.y1 as usize) {
        let row = y * GRASS_PUSH_RES_USIZE;
        for x in (b.x0 as usize)..=(b.x1 as usize) {
            let ex = abs_f32((x as f32) + 0.5 - gx) / hx;
            let ey = abs_f32((y as f32) + 0.5 - gy) / hy;
            let e = max_f32(ex, ey);
            if e >= 1.0 {
                continue;
            }
            let t = 1.0 - e;
            let v = sat_u8(min_f32(t * 3.0, 1.0) * 255.0);
            let o = (row + x) * GRASS_PUSH_CHANNELS;
            if v > field[o + 3] {
                field[o + 3] = v;
            }
        }
    }
}

/// Grow `foot` over the world XY of every vertex of `pos` at or below world height `z_top`
/// (`GrassField.GroundFoot`): what an object stands on rather than what it overhangs. `world` is a
/// row-vector (`v * M`) matrix; a vertex that lands non-finite is skipped.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grass_ground_foot(pos: &[EnvVec3], world: &EnvMat4, z_top: f32, foot: &mut GroundFoot) {
    let m = &world.m;
    for v in pos {
        let z = v.x * m[2] + v.y * m[6] + v.z * m[10] + m[14];
        if !(z <= z_top) {
            continue;
        }
        let x = v.x * m[0] + v.y * m[4] + v.z * m[8] + m[12];
        let y = v.x * m[1] + v.y * m[5] + v.z * m[9] + m[13];
        if !x.is_finite() || !y.is_finite() {
            continue;
        }
        foot.min_x = min_f32(foot.min_x, x);
        foot.min_y = min_f32(foot.min_y, y);
        foot.max_x = max_f32(foot.max_x, x);
        foot.max_y = max_f32(foot.max_y, y);
        foot.count = foot.count.saturating_add(1);
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn atlas_is_foreign(r: f32, g: f32, b: f32) -> bool {
    let mx = max_f32(r, max_f32(g, b));
    let mn = min_f32(r, min_f32(g, b));
    let sat = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
    if mx > 0.85 && sat < 0.2 {
        return true;
    }
    if sat <= 0.35 {
        return false;
    }
    let d = mx - mn;
    if d <= 1e-7 {
        return false;
    }
    let hue = if mx == r {
        let mut t = (g - b) / d + 6.0;
        while t >= 6.0 {
            t -= 6.0;
        }
        60.0 * t
    } else if mx == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    hue < ATLAS_HUE_LO || hue > ATLAS_HUE_HI
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn atlas_blob(m: &[u8], w: usize, h: usize, r: usize) -> f32 {
    if w == 0 || h == 0 {
        return 0.0;
    }
    let y0 = ((h as f32) * 0.3) as usize;
    if y0 >= h {
        return 0.0;
    }
    let th = h - y0;
    let mut row = vec![0u8; w * th];
    let ri = r as isize;
    let wi = w as isize;
    let thi = th as isize;
    for y in 0..th {
        let mrow = (y0 + y) * w;
        let rrow = y * w;
        for x in 0..w {
            let mut all = true;
            let xi = x as isize;
            let mut d = -ri;
            while d <= ri && all {
                let nx = xi + d;
                all = nx >= 0 && nx < wi && m[mrow + (nx as usize)] != 0;
                d += 1;
            }
            row[rrow + x] = u8::from(all);
        }
    }
    let mut total = 0usize;
    let mut kept = 0usize;
    for y in 0..th {
        let mrow = (y0 + y) * w;
        let yi = y as isize;
        for x in 0..w {
            if m[mrow + x] != 0 {
                total += 1;
            }
            let mut all = true;
            let mut d = -ri;
            while d <= ri && all {
                let ny = yi + d;
                all = ny >= 0 && ny < thi && row[(ny as usize) * w + x] != 0;
                d += 1;
            }
            if all {
                kept += 1;
            }
        }
    }
    if total == 0 {
        0.0
    } else {
        (kept as f32) / (total as f32)
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn atlas_measure_cell(
    rgba: &[u8],
    stride: usize,
    x0: usize,
    y0: usize,
    w: usize,
    h: usize,
) -> GrassAtlasCellPod {
    let edge = (h / 10).max(1);
    let mut lo = 0usize;
    let mut hi = 0usize;
    for y in 0..edge {
        let r_lo = (y0 + y) * stride + x0;
        let r_hi = (y0 + h - 1 - y) * stride + x0;
        for x in 0..w {
            if rgba[(r_lo + x) * 4 + 3] > GRASS_ATLAS_CUT {
                lo += 1;
            }
            if rgba[(r_hi + x) * 4 + 3] > GRASS_ATLAS_CUT {
                hi += 1;
            }
        }
    }
    let flip = hi > lo;
    let mut m = vec![0u8; w * h];
    let mut top = vec![0usize; w];
    let mut band = [EnvVec3::default(); 3];
    let mut band_w = [0.0f32; 3];
    let mut n = 0usize;
    let mut rows = 0usize;
    let mut runs = 0usize;
    let mut run_sum = 0usize;
    let mut foreign = 0usize;

    for y in 0..h {
        let sy = if flip { h - 1 - y } else { y };
        let src_row = (y0 + sy) * stride + x0;
        let dst_row = y * w;
        let mut run = 0usize;
        let mut any = false;
        let k = (y * 3 / h).min(2);
        for x in 0..w {
            let off = (src_row + x) * 4;
            let pr = rgba[off];
            let pg = rgba[off + 1];
            let pb = rgba[off + 2];
            let pa = rgba[off + 3];
            let on = pa > GRASS_ATLAS_CUT;
            m[dst_row + x] = u8::from(on);
            if on {
                n += 1;
                any = true;
                run += 1;
                top[x] = y + 1;
                let r = (pr as f32) / 255.0;
                let g = (pg as f32) / 255.0;
                let b = (pb as f32) / 255.0;
                if atlas_is_foreign(r, g, b) {
                    foreign += 1;
                }
                let a = (pa as f32) / 255.0;
                band[k].x += r * a;
                band[k].y += g * a;
                band[k].z += b * a;
                band_w[k] += a;
            }
            if (!on || x + 1 == w) && run > 0 {
                runs += 1;
                run_sum += run;
                run = 0;
            }
        }
        if any {
            rows += 1;
        }
    }

    if n == 0 || runs == 0 {
        return GrassAtlasCellPod::default();
    }
    let extent = (rows as f32) / (h as f32);
    let run_w = (run_sum as f32) / (runs as f32) / (w as f32);
    let foreign_share = (foreign as f32) / (n as f32);
    let blob = atlas_blob(&m, w, h, (w / 64).max(1));
    let mut top_sum: u64 = 0;
    let mut cols = 0usize;
    for &t in &top {
        if t > 0 {
            top_sum += t as u64;
            cols += 1;
        }
    }
    let height = if cols > 0 {
        (top_sum as f32) / (cols as f32) / (h as f32)
    } else {
        0.0
    };
    let div3 = |v: EnvVec3, wgt: f32| -> EnvVec3 {
        if wgt > 0.0 {
            EnvVec3 { x: v.x / wgt, y: v.y / wgt, z: v.z / wgt }
        } else {
            EnvVec3::default()
        }
    };
    let root = div3(band[0], band_w[0]);
    let mid = if band_w[1] > 0.0 { div3(band[1], band_w[1]) } else { root };
    let tip = if band_w[2] > 0.0 { div3(band[2], band_w[2]) } else { mid };
    let blade = foreign_share <= ATLAS_FOREIGN_MAX
        && blob <= ATLAS_BLOB_MAX
        && run_w <= ATLAS_RUN_MAX
        && extent >= ATLAS_EXTENT_MIN;

    GrassAtlasCellPod {
        blade: u8::from(blade),
        _pad: [0; 3],
        root,
        mid,
        tip,
        height,
    }
}

/// Classify all 4 cells of a tightly packed RGBA8 2x2 grass atlas (`GrassAtlas.Classify`).
/// Safe against empty/undersized sheets, zero dimensions, and truncated buffers.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grass_atlas_classify(
    rgba: &[u8],
    w: i32,
    h: i32,
    out_cells: &mut [GrassAtlasCellPod; 4],
) {
    *out_cells = [GrassAtlasCellPod::default(); 4];
    if w < 8 || h < 8 {
        return;
    }
    let Some(pixels) = (w as usize).checked_mul(h as usize) else {
        return;
    };
    let Some(bytes) = pixels.checked_mul(4) else {
        return;
    };
    if rgba.len() < bytes {
        return;
    }
    let stride = w as usize;
    for i in 0..4usize {
        let rect = grass_atlas_cell_rect(w, h, i);
        if rect.valid == 0 {
            continue;
        }
        let cw = (rect.x1 - rect.x0 + 1) as usize;
        let ch = (rect.y1 - rect.y0 + 1) as usize;
        out_cells[i] = atlas_measure_cell(rgba, stride, rect.x0 as usize, rect.y0 as usize, cw, ch);
    }
}
