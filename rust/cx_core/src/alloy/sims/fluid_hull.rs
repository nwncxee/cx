//! Dry interiors of boats and ships standing in fluid water (`managed/Alloy/AlloyRenderer.VkFluidHull.cs`).
//!
//! The obstacle map is top-down, so a boat floor below the waterline reads as a shallow bed and the sea is
//! simulated and drawn over it. This module finds the space a placeable's walls enclose at the waterline and
//! composes it into two maps: the interior cells of the wall-slice mask, so the simulation takes them as solid,
//! and a hull map the water surface tests per pixel.
//!
//! A placeable is a hull only when its walls close a contour at the waterline, it has a floor of its own under
//! that water or a deck just over it, and the same water lies outside it. The last rule keeps the water in a
//! fountain, whose basin passes the first two.

use alloc::vec::Vec;

use super::fluid_water::{WaterSliceBand, stamp_supercover_segment, wall_slice_stride_valid};
use crate::math::{abs_f32, ceil_f32, clamp_f32, floor_f32, sqrt_f32};

/// Texels per side of the hull map (0.125 m each over the 128 m obstacle window).
pub const HULL_MAP_RES: u32 = 1024;
/// Bytes per hull map texel: signed distance, then cap height and the riding flag.
pub const HULL_MAP_TEXEL_BYTES: usize = 2;
/// Metres per step of the cap height kept in the upper seven bits of a texel's second byte.
pub const HULL_CAP_STEP_M: f32 = 0.05;
/// Low bit of a texel's second byte: the hull rides the waves, so its cap moves with the water beside it.
pub const HULL_RIDING_BIT: u8 = 1;

/// Cell of a cached patch, aligned to the world grid.
const PATCH_CELL_M: f32 = 0.125;
/// Reach of the stored signed distance either side of the hull's edge.
const SDF_REACH_M: f32 = 0.5;
const FINE_CELL_MIN_M: f32 = 0.031_25;
const FINE_RES_MAX: usize = 512;
const HULL_MAX_EXTENT_M: f32 = 96.0;
const HULL_MIN_AREA_M2: f32 = 0.25;
const HULL_MAX_TRIS: usize = 65_536;
/// A bed this close under the surface already counts as dry in `cx_flobs_cs`.
const FLOOR_CLEARANCE_M: f32 = 0.04;
const FLOOR_MIN_SHARE: f32 = 0.6;
/// A deck up to this far above the water closes a hull as well as a floor does: many ship models have no bottom.
const DECK_REACH_M: f32 = 2.5;
const RING_REACH_M: f32 = 1.0;
const RING_MIN_SHARE: f32 = 0.5;
const CAP_MIN_SHARE: f32 = 0.9;
const LEVEL_MERGE_M: f32 = 0.15;
const PATCHES_KEEP: usize = 256;

/// Heights above the water, highest first, at which a hull's opening is looked for.
const CAP_LIFTS_M: [f32; 15] = [
    6.0, 5.0, 4.0, 3.0, 2.5, 2.0, 1.6, 1.2, 0.9, 0.6, 0.45, 0.3, 0.2, 0.1, 0.05,
];
const WATERLINE_LIFT_M: f32 = 0.02;

/// One placeable's cached answer. `w == 0` records that it is not a hull.
struct HullPatch {
    key: u64,
    sig: u64,
    pass: u32,
    x0: i32,
    y0: i32,
    w: usize,
    h: usize,
    cap: u8,
    sd: Vec<u8>,
    dry: Vec<u8>,
}

/// Square working grid over one object's bounds.
#[derive(Clone, Copy)]
struct FineGrid {
    ox: f32,
    oy: f32,
    cell: f32,
    n: usize,
}

/// Hull patches of the placeables seen so far, and the scratch that builds one.
#[derive(Default)]
pub struct HullStore {
    patches: Vec<HullPatch>,
    pass: u32,
    water: Vec<WaterSliceBand>,
    tris: Vec<[[f32; 3]; 3]>,
    overflow: bool,
    walls: Vec<u8>,
    outside: Vec<u8>,
    floor: Vec<u8>,
    base: Vec<u8>,
    to_in: Vec<u16>,
    to_out: Vec<u16>,
    stack: Vec<u32>,
}

impl HullStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forget every cached patch.
    pub fn clear(&mut self) {
        self.patches.clear();
        self.tris.clear();
        self.water.clear();
    }

    /// Start one capture over the water surfaces in `water`; only objects seen after this are composed.
    pub fn begin_pass(&mut self, water: &[WaterSliceBand]) {
        self.pass = self.pass.wrapping_add(1);
        if self.patches.len() > PATCHES_KEEP {
            let last = self.pass.wrapping_sub(1);
            self.patches.retain(|p| p.pass == last);
        }
        self.water.clear();
        self.water.extend(water.iter().copied().filter(|b| {
            b.min_x.is_finite()
                && b.max_x.is_finite()
                && b.min_y.is_finite()
                && b.max_y.is_finite()
                && b.water_z.is_finite()
        }));
    }

    /// Open object `key`. True when its patch for `sig` is cached, which needs no meshes and no commit.
    pub fn begin_object(&mut self, key: u64, sig: u64) -> bool {
        self.tris.clear();
        self.overflow = false;
        let pass = self.pass;
        for p in self.patches.iter_mut() {
            if p.key == key && p.sig == sig {
                p.pass = pass;
                return true;
            }
        }
        false
    }

    /// Add one of the open object's meshes. False when the mesh is malformed.
    pub fn add_mesh(
        &mut self,
        verts: &[f32],
        stride_floats: usize,
        vert_count: usize,
        indices: &[u16],
        model: &[f32; 16],
    ) -> bool {
        let Some(need) = vert_count.checked_mul(stride_floats) else {
            return false;
        };
        if !wall_slice_stride_valid(stride_floats as u32)
            || verts.len() < need
            || model.iter().any(|c| !c.is_finite())
        {
            return false;
        }
        for t in indices.chunks_exact(3) {
            let mut tri = [[0.0f32; 3]; 3];
            let mut ok = true;
            for (out, &i) in tri.iter_mut().zip(t) {
                let i = i as usize;
                if i >= vert_count {
                    ok = false;
                    break;
                }
                let v = &verts[i * stride_floats..i * stride_floats + 3];
                for (k, c) in out.iter_mut().enumerate() {
                    *c = v[0] * model[k] + v[1] * model[4 + k] + v[2] * model[8 + k] + model[12 + k];
                    ok &= c.is_finite();
                }
            }
            if !ok {
                continue;
            }
            if self.tris.len() >= HULL_MAX_TRIS {
                self.overflow = true;
                break;
            }
            self.tris.push(tri);
        }
        true
    }

    /// Close the open object and cache what it is. True when it is a hull.
    pub fn commit(&mut self, key: u64, sig: u64, riding: bool) -> bool {
        self.patches.retain(|p| p.key != key);
        let mut patch = self.build(riding).unwrap_or(HullPatch {
            key,
            sig,
            pass: self.pass,
            x0: 0,
            y0: 0,
            w: 0,
            h: 0,
            cap: 0,
            sd: Vec::new(),
            dry: Vec::new(),
        });
        patch.key = key;
        patch.sig = sig;
        let hull = patch.w > 0;
        self.patches.push(patch);
        self.tris.clear();
        hull
    }

    /// Write this pass's hulls into the hull map (cleared first) and mark their interiors as solid in the
    /// wall-slice mask. Returns how many hulls touch the window.
    #[allow(clippy::too_many_arguments)]
    pub fn compose(
        &self,
        ox: f32,
        oy: f32,
        span: f32,
        map_res: usize,
        map: &mut [u8],
        wall_res: usize,
        walls: &mut [u8],
    ) -> u32 {
        if map_res == 0
            || map_res > HULL_MAP_RES as usize
            || wall_res == 0
            || wall_res > FINE_RES_MAX
            || map.len() < map_res * map_res * HULL_MAP_TEXEL_BYTES
            || walls.len() < wall_res * wall_res
            || !(ox.is_finite() && oy.is_finite() && span.is_finite())
            || span <= 0.1
        {
            return 0;
        }
        map[..map_res * map_res * HULL_MAP_TEXEL_BYTES].fill(0);
        let mut hulls = 0;
        for p in self.patches.iter().filter(|p| p.w > 0 && p.pass == self.pass) {
            let cell = span / map_res as f32;
            let Some((x0, x1)) = p.window(p.x0, p.w, ox, cell, map_res) else {
                continue;
            };
            let Some((y0, y1)) = p.window(p.y0, p.h, oy, cell, map_res) else {
                continue;
            };
            hulls += 1;
            for y in y0..y1 {
                for x in x0..x1 {
                    let sd = p.distance_at(
                        ox + (x as f32 + 0.5) * cell,
                        oy + (y as f32 + 0.5) * cell,
                    );
                    let at = (y * map_res + x) * HULL_MAP_TEXEL_BYTES;
                    if sd > map[at] {
                        map[at] = sd;
                        map[at + 1] = p.cap;
                    }
                }
            }

            let wcell = span / wall_res as f32;
            let (Some((wx0, wx1)), Some((wy0, wy1))) = (
                p.window(p.x0, p.w, ox, wcell, wall_res),
                p.window(p.y0, p.h, oy, wcell, wall_res),
            ) else {
                continue;
            };
            for y in wy0..wy1 {
                for x in wx0..wx1 {
                    let mut dry = 0;
                    for (fx, fy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                        dry += u32::from(p.dry_at(
                            ox + (x as f32 + fx) * wcell,
                            oy + (y as f32 + fy) * wcell,
                        ));
                    }
                    let at = y * wall_res + x;
                    if dry >= 2 && walls[at] == 0 {
                        walls[at] = 1;
                    }
                }
            }
        }
        hulls
    }

    fn build(&mut self, riding: bool) -> Option<HullPatch> {
        if self.overflow || self.tris.len() < 4 || self.water.is_empty() {
            return None;
        }
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for v in self.tris.iter().flatten() {
            for k in 0..3 {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
        }
        let extent = (hi[0] - lo[0]).max(hi[1] - lo[1]);
        if extent > HULL_MAX_EXTENT_M || (hi[0] - lo[0]) * (hi[1] - lo[1]) < HULL_MIN_AREA_M2 {
            return None;
        }

        let mut below = f32::INFINITY;
        loop {
            // the next surface down that cuts through the object
            let mut water_z = f32::NEG_INFINITY;
            for b in &self.water {
                if b.water_z < below - LEVEL_MERGE_M
                    && b.water_z > water_z
                    && b.water_z > lo[2] + FLOOR_CLEARANCE_M
                    && b.water_z + WATERLINE_LIFT_M < hi[2]
                    && b.min_x <= hi[0]
                    && b.max_x >= lo[0]
                    && b.min_y <= hi[1]
                    && b.max_y >= lo[1]
                {
                    water_z = b.water_z;
                }
            }
            if water_z == f32::NEG_INFINITY {
                return None;
            }
            if let Some(p) = self.build_at(lo, hi, extent, water_z, riding) {
                return Some(p);
            }
            below = water_z;
        }
    }

    fn build_at(
        &mut self,
        lo: [f32; 3],
        hi: [f32; 3],
        extent: f32,
        water_z: f32,
        riding: bool,
    ) -> Option<HullPatch> {
        let mut cell = FINE_CELL_MIN_M;
        let (margin, n) = loop {
            let margin = ceil_f32(SDF_REACH_M / cell) as usize + 3;
            let n = ceil_f32(extent / cell) as usize + 2 * margin + 1;
            if n <= FINE_RES_MAX {
                break (margin, n);
            }
            cell *= 2.0;
        };
        let g = FineGrid {
            ox: (floor_f32(lo[0] / cell) - margin as f32) * cell,
            oy: (floor_f32(lo[1] / cell) - margin as f32) * cell,
            cell,
            n,
        };

        self.flood(g, water_z + WATERLINE_LIFT_M);
        self.base.clear();
        self.base.extend(
            self.outside.iter().zip(&self.walls).map(|(&out, &wall)| u8::from(out == 0 && wall == 0)),
        );
        let inside = self.base.iter().filter(|&&b| b != 0).count();
        if (inside as f32) * cell * cell < HULL_MIN_AREA_M2
            || !self.floored(g, water_z, inside)
            || !self.afloat(g, water_z)
        {
            return None;
        }

        let mut lift = WATERLINE_LIFT_M;
        for l in CAP_LIFTS_M {
            if water_z + l >= hi[2] {
                continue;
            }
            self.flood(g, water_z + l);
            let kept =
                self.base.iter().zip(&self.outside).filter(|&(&b, &out)| b != 0 && out == 0).count();
            if kept as f32 >= CAP_MIN_SHARE * inside as f32 {
                lift = l;
                break;
            }
        }
        if lift == WATERLINE_LIFT_M {
            self.flood(g, water_z + WATERLINE_LIFT_M);
        }

        let steps = clamp_f32(floor_f32(lift / HULL_CAP_STEP_M + 0.5), 1.0, 127.0) as u8;
        Some(self.bake(g, lo, hi, (steps << 1) | if riding { HULL_RIDING_BIT } else { 0 }))
    }

    /// Slice the object at `z` into `walls` and mark every cell reachable from the grid's corner in `outside`.
    fn flood(&mut self, g: FineGrid, z: f32) {
        let cells = g.n * g.n;
        self.walls.clear();
        self.walls.resize(cells, 0);
        self.outside.clear();
        self.outside.resize(cells, 0);
        for t in &self.tris {
            let up = [t[0][2] > z, t[1][2] > z, t[2][2] > z];
            if up[0] == up[1] && up[1] == up[2] {
                continue;
            }
            let mut ends = [[0.0f32; 2]; 2];
            let mut found = 0;
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                if up[a] == up[b] || found == 2 {
                    continue;
                }
                let k = clamp_f32((z - t[a][2]) / (t[b][2] - t[a][2]), 0.0, 1.0);
                ends[found] =
                    [t[a][0] + (t[b][0] - t[a][0]) * k, t[a][1] + (t[b][1] - t[a][1]) * k];
                found += 1;
            }
            if found == 2 {
                stamp_supercover_segment(
                    &mut self.walls, g.n as u32, g.ox, g.oy, 1.0 / g.cell, ends[0][0], ends[0][1],
                    ends[1][0], ends[1][1], 1,
                );
            }
        }

        // four-connected, which a supercover wall stops
        self.stack.clear();
        self.stack.push(0);
        self.outside[0] = 1;
        while let Some(at) = self.stack.pop() {
            let at = at as usize;
            let (x, y) = (at % g.n, at / g.n);
            for (go, next) in [
                (x > 0, at.wrapping_sub(1)),
                (x + 1 < g.n, at + 1),
                (y > 0, at.wrapping_sub(g.n)),
                (y + 1 < g.n, at + g.n),
            ] {
                if go && self.outside[next] == 0 && self.walls[next] == 0 {
                    self.outside[next] = 1;
                    self.stack.push(next as u32);
                }
            }
        }
    }

    /// Does the object itself close the enclosed space, with a floor under the water or a deck a little over it?
    fn floored(&mut self, g: FineGrid, water_z: f32, inside: usize) -> bool {
        let closes = |z: f32| z < water_z - FLOOR_CLEARANCE_M || (z > water_z && z < water_z + DECK_REACH_M);
        let top = water_z + DECK_REACH_M;
        self.floor.clear();
        self.floor.resize(g.n * g.n, 0);
        let last = (g.n - 1) as f32;
        for t in &self.tris {
            if t[0][2] >= top && t[1][2] >= top && t[2][2] >= top {
                continue;
            }
            let [a, b, c] = *t;
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
            if abs_f32(area) < 1e-7 {
                continue;
            }
            let col = |v: f32| clamp_f32(floor_f32((v - g.ox) / g.cell), 0.0, last) as usize;
            let row = |v: f32| clamp_f32(floor_f32((v - g.oy) / g.cell), 0.0, last) as usize;
            let (x0, x1) = (col(a[0].min(b[0]).min(c[0])), col(a[0].max(b[0]).max(c[0])));
            let (y0, y1) = (row(a[1].min(b[1]).min(c[1])), row(a[1].max(b[1]).max(c[1])));
            for y in y0..=y1 {
                let py = g.oy + (y as f32 + 0.5) * g.cell;
                for x in x0..=x1 {
                    let px = g.ox + (x as f32 + 0.5) * g.cell;
                    let v = ((px - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (py - a[1])) / area;
                    let w = ((b[0] - a[0]) * (py - a[1]) - (px - a[0]) * (b[1] - a[1])) / area;
                    if v >= 0.0
                        && w >= 0.0
                        && v + w <= 1.0
                        && closes(a[2] + v * (b[2] - a[2]) + w * (c[2] - a[2]))
                    {
                        self.floor[y * g.n + x] = 1;
                    }
                }
            }
        }
        let held = self.base.iter().zip(&self.floor).filter(|&(&b, &f)| b != 0 && f != 0).count();
        held as f32 >= FLOOR_MIN_SHARE * inside as f32
    }

    /// Is the same water found a step outside most of the contour just flooded?
    fn afloat(&self, g: FineGrid, water_z: f32) -> bool {
        let (mut edge, mut wet) = (0u32, 0u32);
        for y in 1..g.n - 1 {
            for x in 1..g.n - 1 {
                let at = y * g.n + x;
                if self.outside[at] != 0 {
                    continue;
                }
                for (next, dx, dy) in
                    [(at - 1, -1.0, 0.0), (at + 1, 1.0, 0.0), (at - g.n, 0.0, -1.0), (at + g.n, 0.0, 1.0)]
                {
                    if self.outside[next] == 0 {
                        continue;
                    }
                    let px = g.ox + (x as f32 + 0.5) * g.cell + dx * RING_REACH_M;
                    let py = g.oy + (y as f32 + 0.5) * g.cell + dy * RING_REACH_M;
                    edge += 1;
                    wet += u32::from(self.water.iter().any(|b| {
                        abs_f32(b.water_z - water_z) <= LEVEL_MERGE_M
                            && px >= b.min_x
                            && px <= b.max_x
                            && py >= b.min_y
                            && py <= b.max_y
                    }));
                }
            }
        }
        edge > 0 && wet as f32 >= RING_MIN_SHARE * edge as f32
    }

    /// Sample the flooded cap contour as a signed distance on the world-aligned patch grid.
    fn bake(&mut self, g: FineGrid, lo: [f32; 3], hi: [f32; 3], cap: u8) -> HullPatch {
        let reach = ceil_f32(SDF_REACH_M / g.cell) as usize + 1;
        Self::row_distance(&self.outside, 0, g.n, reach, &mut self.to_in);
        Self::row_distance(&self.outside, 1, g.n, reach, &mut self.to_out);

        let x0 = floor_f32((lo[0] - SDF_REACH_M) / PATCH_CELL_M) as i32;
        let y0 = floor_f32((lo[1] - SDF_REACH_M) / PATCH_CELL_M) as i32;
        let w = (ceil_f32((hi[0] + SDF_REACH_M) / PATCH_CELL_M) as i32 - x0).max(1) as usize;
        let h = (ceil_f32((hi[1] + SDF_REACH_M) / PATCH_CELL_M) as i32 - y0).max(1) as usize;
        let mut sd = alloc::vec![0u8; w * h];
        let mut dry = alloc::vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                let qx = ((x0 + x as i32) as f32 + 0.5) * PATCH_CELL_M - g.ox;
                let qy = ((y0 + y as i32) as f32 + 0.5) * PATCH_CELL_M - g.oy;
                let (fx, fy) = (floor_f32(qx / g.cell), floor_f32(qy / g.cell));
                if fx < 0.0 || fy < 0.0 || fx >= g.n as f32 || fy >= g.n as f32 {
                    continue;
                }
                let (cx, cy) = (fx as usize, fy as usize);
                let within = self.outside[cy * g.n + cx] == 0;
                let other = if within { &self.to_out } else { &self.to_in };
                let mut best = f32::INFINITY;
                for ry in cy.saturating_sub(reach)..(cy + reach + 1).min(g.n) {
                    let d = other[ry * g.n + cx];
                    if d == u16::MAX {
                        continue;
                    }
                    let dy = qy / g.cell - (ry as f32 + 0.5);
                    best = best.min(d as f32 * d as f32 + dy * dy);
                }
                // the contour runs through the middle of the wall cells, which count as inside
                let edge = if best.is_finite() {
                    (sqrt_f32(best) - 0.5) * g.cell
                } else {
                    2.0 * SDF_REACH_M
                };
                let signed = if within { edge - 0.5 * g.cell } else { -edge - 0.5 * g.cell };
                sd[y * w + x] =
                    floor_f32(clamp_f32(0.5 + signed / (2.0 * SDF_REACH_M), 0.0, 1.0) * 255.0 + 0.5) as u8;
                dry[y * w + x] = self.base[cy * g.n + cx];
            }
        }
        HullPatch { key: 0, sig: 0, pass: self.pass, x0, y0, w, h, cap, sd, dry }
    }

    /// Cells along the row from each cell to the nearest one holding `want`, `u16::MAX` past `reach`.
    fn row_distance(cells: &[u8], want: u8, n: usize, reach: usize, out: &mut Vec<u16>) {
        out.clear();
        out.resize(cells.len(), u16::MAX);
        for y in 0..n {
            let row = y * n;
            let mut since = usize::MAX;
            for x in 0..n {
                since = if cells[row + x] == want { 0 } else { since.saturating_add(1) };
                if since <= reach {
                    out[row + x] = since as u16;
                }
            }
            since = usize::MAX;
            for x in (0..n).rev() {
                since = if cells[row + x] == want { 0 } else { since.saturating_add(1) };
                if since <= reach && (since as u16) < out[row + x] {
                    out[row + x] = since as u16;
                }
            }
        }
    }
}

impl HullPatch {
    /// Texels of a map axis whose centres can fall on the patch's `len` cells from `from`.
    fn window(&self, from: i32, len: usize, origin: f32, cell: f32, res: usize) -> Option<(usize, usize)> {
        let a = (from as f32 * PATCH_CELL_M - origin) / cell;
        let b = ((from + len as i32) as f32 * PATCH_CELL_M - origin) / cell;
        if b <= 0.0 || a >= res as f32 {
            return None;
        }
        let a = clamp_f32(floor_f32(a), 0.0, res as f32) as usize;
        let b = clamp_f32(ceil_f32(b), 0.0, res as f32) as usize;
        (a < b).then_some((a, b))
    }

    fn cell(&self, v: &[u8], x: i32, y: i32) -> f32 {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return 0.0;
        }
        v[y as usize * self.w + x as usize] as f32
    }

    fn distance_at(&self, wx: f32, wy: f32) -> u8 {
        let px = wx / PATCH_CELL_M - self.x0 as f32 - 0.5;
        let py = wy / PATCH_CELL_M - self.y0 as f32 - 0.5;
        let (ix, iy) = (floor_f32(px), floor_f32(py));
        let (fx, fy) = (px - ix, py - iy);
        let (ix, iy) = (ix as i32, iy as i32);
        let near = self.cell(&self.sd, ix, iy) * (1.0 - fx) + self.cell(&self.sd, ix + 1, iy) * fx;
        let far = self.cell(&self.sd, ix, iy + 1) * (1.0 - fx) + self.cell(&self.sd, ix + 1, iy + 1) * fx;
        floor_f32(near * (1.0 - fy) + far * fy + 0.5) as u8
    }

    fn dry_at(&self, wx: f32, wy: f32) -> bool {
        let x = floor_f32(wx / PATCH_CELL_M) as i32 - self.x0;
        let y = floor_f32(wy / PATCH_CELL_M) as i32 - self.y0;
        self.cell(&self.dry, x, y) != 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    const IDENT: [f32; 16] =
        [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    const SPAN: f32 = 16.0;
    const MAP: usize = 128;
    const WALL: usize = 64;

    fn sea(z: f32) -> WaterSliceBand {
        WaterSliceBand { min_x: -50.0, max_x: 50.0, min_y: -50.0, max_y: 50.0, water_z: z }
    }

    fn quad(m: &mut (Vec<f32>, Vec<u16>), q: [[f32; 3]; 4]) {
        let at = (m.0.len() / 3) as u16;
        m.0.extend(q.iter().flatten());
        m.1.extend([at, at + 1, at + 2, at, at + 2, at + 3]);
    }

    /// An open tub: a floor at `z0` of half size `a`, sides rising to half size `b` at `z1`, one side cut to `low`.
    fn tub(a: [f32; 2], b: [f32; 2], z0: f32, z1: f32, low: f32, floor: bool) -> (Vec<f32>, Vec<u16>) {
        let mut m = (vec![], vec![]);
        let f = [[-a[0], -a[1], z0], [a[0], -a[1], z0], [a[0], a[1], z0], [-a[0], a[1], z0]];
        let r = [[-b[0], -b[1], z1], [b[0], -b[1], z1], [b[0], b[1], z1], [-b[0], b[1], z1]];
        if floor {
            quad(&mut m, f);
        }
        for i in 0..4 {
            let j = (i + 1) % 4;
            let k = if i == 0 { (low - z0) / (z1 - z0) } else { 1.0 };
            let top = |i: usize| core::array::from_fn(|c| f[i][c] + (r[i][c] - f[i][c]) * k);
            quad(&mut m, [f[i], f[j], top(j), top(i)]);
        }
        m
    }

    fn at(x: f32, y: f32) -> [f32; 16] {
        let mut m = IDENT;
        m[12] = x;
        m[13] = y;
        m
    }

    fn run(mesh: &(Vec<f32>, Vec<u16>), model: &[f32; 16], water: &[WaterSliceBand]) -> (bool, Vec<u8>, Vec<u8>) {
        let mut s = HullStore::new();
        s.begin_pass(water);
        assert!(!s.begin_object(1, 1));
        assert!(s.add_mesh(&mesh.0, 3, mesh.0.len() / 3, &mesh.1, model));
        let hull = s.commit(1, 1, false);
        let mut map = vec![7u8; MAP * MAP * 2];
        let mut walls = vec![0u8; WALL * WALL];
        assert_eq!(s.compose(0.0, 0.0, SPAN, MAP, &mut map, WALL, &mut walls), u32::from(hull));
        (hull, map, walls)
    }

    fn texel(map: &[u8], x: f32, y: f32) -> (u8, u8) {
        let c = SPAN / MAP as f32;
        let i = ((y / c) as usize * MAP + (x / c) as usize) * 2;
        (map[i], map[i + 1])
    }

    #[test]
    fn boat_in_the_sea_is_dry_inside_and_only_there() {
        let boat = tub([0.6, 1.5], [0.8, 1.8], -0.3, 0.5, 0.5, true);
        let (hull, map, walls) = run(&boat, &at(8.0, 8.0), &[sea(0.0)]);
        assert!(hull);
        let (sd, cap) = texel(&map, 8.0, 8.0);
        assert!(sd > 200, "middle of the boat is well inside ({sd})");
        assert_eq!(cap, 9 << 1, "the opening is the highest level the walls still close, 0.45 m");
        assert_eq!(texel(&map, 5.0, 8.0), (0, 0), "open sea is untouched");
        // the cap contour at 0.45 m sits 0.7875 m from the centre line
        assert!(texel(&map, 8.0 + 0.70, 8.0).0 > 127 && texel(&map, 8.0 + 0.90, 8.0).0 < 128);
        assert_eq!(walls[32 * WALL + 32], 1, "the simulation takes the interior as solid");
        assert_eq!(walls[32 * WALL + 20], 0);
    }

    #[test]
    fn turned_boat_keeps_its_outline() {
        let boat = tub([0.6, 1.5], [0.6, 1.5], -0.3, 0.5, 0.5, true);
        let (s, c) = (0.5f32, 0.866_025_4f32);
        let mut m = at(8.0, 8.0);
        (m[0], m[1], m[4], m[5]) = (c, s, -s, c);
        let (hull, map, _) = run(&boat, &m, &[sea(0.0)]);
        assert!(hull);
        // along the turned beam: inside at 0.45 m, outside at 0.75 m
        assert!(texel(&map, 8.0 + 0.45 * c, 8.0 + 0.45 * s).0 > 127);
        assert!(texel(&map, 8.0 + 0.75 * c, 8.0 + 0.75 * s).0 < 128);
    }

    #[test]
    fn a_low_side_lowers_the_opening() {
        let boat = tub([0.8, 1.8], [0.8, 1.8], -0.3, 1.0, 0.25, true);
        let (hull, map, _) = run(&boat, &at(8.0, 8.0), &[sea(0.0)]);
        assert!(hull);
        assert_eq!(texel(&map, 8.0, 8.0).1, 4 << 1, "0.2 m is the last level the low side closes");
    }

    #[test]
    fn a_deck_closes_a_ship_that_has_no_bottom() {
        let mut ship = tub([0.8, 1.8], [0.8, 1.8], -1.0, 1.0, 1.0, false);
        quad(&mut ship, [[-0.8, -1.8, 0.4], [0.8, -1.8, 0.4], [0.8, 1.8, 0.4], [-0.8, 1.8, 0.4]]);
        assert!(run(&ship, &at(8.0, 8.0), &[sea(0.0)]).0);
    }

    #[test]
    fn things_that_hold_or_pass_water_stay_wet() {
        let ring = tub([1.5, 1.5], [1.5, 1.5], -1.0, 0.5, 0.5, false);
        assert!(!run(&ring, &at(8.0, 8.0), &[sea(0.0)]).0, "no floor: a pier frame");
        let basin = tub([1.5, 1.5], [1.5, 1.5], -0.4, 0.3, 0.3, true);
        let pool = WaterSliceBand { min_x: 6.5, max_x: 9.5, min_y: 6.5, max_y: 9.5, water_z: 0.0 };
        assert!(!run(&basin, &at(8.0, 8.0), &[pool]).0, "no water outside: a fountain");
        let sunk = tub([0.8, 1.8], [0.8, 1.8], -0.9, -0.1, -0.1, true);
        assert!(!run(&sunk, &at(8.0, 8.0), &[sea(0.0)]).0, "wholly under water: a wreck");
        let stove = tub([0.8, 1.8], [0.8, 1.8], -0.3, 0.6, -0.2, true);
        assert!(!run(&stove, &at(8.0, 8.0), &[sea(0.0)]).0, "a side below the water lets it in");
        assert!(!run(&basin, &at(8.0, 8.0), &[]).0, "no water at all");
    }

    #[test]
    fn a_cached_boat_is_reused_until_it_changes_and_left_out_once_gone() {
        let boat = tub([0.6, 1.5], [0.8, 1.8], -0.3, 0.5, 0.5, true);
        let mut s = HullStore::new();
        let (mut map, mut walls) = (vec![0u8; MAP * MAP * 2], vec![0u8; WALL * WALL]);
        s.begin_pass(&[sea(0.0)]);
        assert!(!s.begin_object(9, 1));
        assert!(s.add_mesh(&boat.0, 3, boat.0.len() / 3, &boat.1, &at(8.0, 8.0)));
        assert!(s.commit(9, 1, true));
        assert_eq!(s.compose(0.0, 0.0, SPAN, MAP, &mut map, WALL, &mut walls), 1);
        assert_eq!(texel(&map, 8.0, 8.0).1 & HULL_RIDING_BIT, HULL_RIDING_BIT);

        s.begin_pass(&[sea(0.0)]);
        assert!(s.begin_object(9, 1) && !s.begin_object(9, 2));
        assert_eq!(s.compose(4.0, 0.0, SPAN, MAP, &mut map, WALL, &mut walls), 1);
        assert!(texel(&map, 4.0, 8.0).0 > 200, "a moved window moves the hull with it");

        s.begin_pass(&[sea(0.0)]);
        assert_eq!(s.compose(0.0, 0.0, SPAN, MAP, &mut map, WALL, &mut walls), 0);
        assert!(map.iter().all(|&b| b == 0));
    }

    #[test]
    fn malformed_meshes_and_windows_are_refused() {
        let mut s = HullStore::new();
        s.begin_pass(&[sea(0.0)]);
        s.begin_object(1, 1);
        assert!(!s.add_mesh(&[0.0; 6], 3, 3, &[0, 1, 2], &IDENT));
        assert!(!s.add_mesh(&[0.0; 9], 2, 3, &[0, 1, 2], &IDENT));
        let mut nan = IDENT;
        nan[0] = f32::NAN;
        assert!(!s.add_mesh(&[0.0; 9], 3, 3, &[0, 1, 2], &nan));
        assert!(s.add_mesh(&[0.0; 9], 3, 3, &[0, 1, 9], &IDENT));
        assert!(!s.commit(1, 1, false));
        assert_eq!(s.compose(0.0, 0.0, SPAN, MAP, &mut [0; 8], WALL, &mut [0; 8]), 0);
    }
}
