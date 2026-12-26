//! Quadric-error-metric (QEM) greedy multi-pass edge-collapse mesh simplifier.
//!
//! Mirrors `managed/Alloy/MeshSimplify.cs` with bounds-checked inputs, NaN-propagating
//! error budgets, and a decoupled structural collapse core for tractable Kani proofs.

use alloc::vec;
use alloc::vec::Vec;

pub const MAX_VERTS: usize = 1 << 16;
pub const MAX_CORNERS: usize = 1 << 18;
pub const MAX_PASSES: usize = 24;
pub const MAX_SHIFT: f64 = 0.02;

const MIX_X: i64 = 0x9E37_79B1;
const MIX_Y: i64 = 0x85EB_CA77;
const MIX_Z: i64 = 0xC2B2_AE3D;
const MIX: u64 = 0x9E37_79B9_7F4A_7C15;

/// Squared-distance weight (per side) for perpendicular penalty planes on 2-sided seam edges.
const W_SEAM: f64 = 1.0;
/// Cosine threshold between a seam vertex's two incident seam edges: smoother than ~32° bend
/// (`cos <= -0.85`) is collapsible; sharper bends stay `Locked` corners.
const BORDER_CORNER_COS: f64 = -0.85;
/// Normal dot-product threshold below which two triangles sharing a `pc == 2` seam edge are treated as a
/// back-to-back double-sided sheet (or razor-sharp fold >= 120°) and locked instead of collapsed as a UV seam.
const FOLDED_SEAM_DOT: f64 = -0.5;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Copy, Clone, Debug, Default)]
struct TriPlane {
    nx: f64,
    ny: f64,
    nz: f64,
    d: f64,
}

impl TriPlane {
    #[inline]
    fn is_zero(&self) -> bool {
        self.nx == 0.0 && self.ny == 0.0 && self.nz == 0.0 && self.d == 0.0
    }

    #[inline]
    fn normal_dot(&self, other: TriPlane) -> f64 {
        self.nx * other.nx + self.ny * other.ny + self.nz * other.nz
    }
}

#[derive(Copy, Clone, Debug, Default)]
struct Quadric {
    xx: f64,
    xy: f64,
    xz: f64,
    xw: f64,
    yy: f64,
    yz: f64,
    yw: f64,
    zz: f64,
    zw: f64,
    ww: f64,
}

impl Quadric {
    #[inline]
    fn add_plane(&mut self, p: TriPlane) {
        self.add_weighted_plane(p, 1.0);
    }

    #[inline]
    fn add_weighted_plane(&mut self, p: TriPlane, w: f64) {
        self.xx += w * p.nx * p.nx;
        self.xy += w * p.nx * p.ny;
        self.xz += w * p.nx * p.nz;
        self.xw += w * p.nx * p.d;
        self.yy += w * p.ny * p.ny;
        self.yz += w * p.ny * p.nz;
        self.yw += w * p.ny * p.d;
        self.zz += w * p.nz * p.nz;
        self.zw += w * p.nz * p.d;
        self.ww += w * p.d * p.d;
    }

    #[inline]
    fn add_quadric(&mut self, o: &Quadric) {
        self.xx += o.xx;
        self.xy += o.xy;
        self.xz += o.xz;
        self.xw += o.xw;
        self.yy += o.yy;
        self.yz += o.yz;
        self.yw += o.yw;
        self.zz += o.zz;
        self.zw += o.zw;
        self.ww += o.ww;
    }

    #[inline]
    fn sum(a: &Quadric, b: &Quadric) -> Quadric {
        Quadric {
            xx: a.xx + b.xx,
            xy: a.xy + b.xy,
            xz: a.xz + b.xz,
            xw: a.xw + b.xw,
            yy: a.yy + b.yy,
            yz: a.yz + b.yz,
            yw: a.yw + b.yw,
            zz: a.zz + b.zz,
            zw: a.zw + b.zw,
            ww: a.ww + b.ww,
        }
    }

    #[inline]
    fn at(&self, x: f64, y: f64, z: f64) -> f64 {
        let r = self.xx * x * x
            + 2.0 * self.xy * x * y
            + 2.0 * self.xz * x * z
            + 2.0 * self.xw * x
            + self.yy * y * y
            + 2.0 * self.yz * y * z
            + 2.0 * self.yw * y
            + self.zz * z * z
            + 2.0 * self.zw * z
            + self.ww;
        if r > 0.0 { r } else { 0.0 }
    }
}

#[cfg(any(test, kani))]
#[inline]
fn sqrt_f64(x: f64) -> f64 {
    x.sqrt()
}

#[cfg(not(any(test, kani)))]
#[inline]
fn sqrt_f64(x: f64) -> f64 {
    #[cfg_attr(target_os = "linux", link(name = "m"))]
    unsafe extern "C" {
        fn sqrt(x: f64) -> f64;
    }
    unsafe { sqrt(x) }
}

/// NaN-propagating min matching C#'s `Math.Min(double, double)`.
#[inline]
fn min_nan_prop(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b {
        a
    } else {
        b
    }
}

#[inline]
fn plane_local(pos: &[Vec3], ox: f64, oy: f64, oz: f64, a: usize, b: usize, c: usize) -> TriPlane {
    let pa = pos[a];
    let pb = pos[b];
    let pc = pos[c];
    let ax = (pb.x - pa.x) as f64;
    let ay = (pb.y - pa.y) as f64;
    let az = (pb.z - pa.z) as f64;
    let bx = (pc.x - pa.x) as f64;
    let by = (pc.y - pa.y) as f64;
    let bz = (pc.z - pa.z) as f64;
    let nx = ay * bz - az * by;
    let ny = az * bx - ax * bz;
    let nz = ax * by - ay * bx;
    let len = sqrt_f64(nx * nx + ny * ny + nz * nz);
    if !(len >= 1e-20) {
        return TriPlane::default();
    }
    let nx = nx / len;
    let ny = ny / len;
    let nz = nz / len;
    let px = (pa.x as f64) - ox;
    let py = (pa.y as f64) - oy;
    let pz = (pa.z as f64) - oz;
    let d = -(nx * px + ny * py + nz * pz);
    TriPlane { nx, ny, nz, d }
}

/// Perpendicular penalty plane passing through edge `(u, v)` and orthogonal to triangle normal `tri`.
#[inline]
fn edge_plane(pos: &[Vec3], ox: f64, oy: f64, oz: f64, u: usize, v: usize, tri: TriPlane) -> TriPlane {
    let pu = pos[u];
    let pv = pos[v];
    let ex = (pv.x - pu.x) as f64;
    let ey = (pv.y - pu.y) as f64;
    let ez = (pv.z - pu.z) as f64;
    let nx = ey * tri.nz - ez * tri.ny;
    let ny = ez * tri.nx - ex * tri.nz;
    let nz = ex * tri.ny - ey * tri.nx;
    let len = sqrt_f64(nx * nx + ny * ny + nz * nz);
    if !(len >= 1e-20) {
        return TriPlane::default();
    }
    let nx = nx / len;
    let ny = ny / len;
    let nz = nz / len;
    let px = (pu.x as f64) - ox;
    let py = (pu.y as f64) - oy;
    let pz = (pu.z as f64) - oz;
    let d = -(nx * px + ny * py + nz * pz);
    TriPlane { nx, ny, nz, d }
}

#[inline]
fn link(head: &mut [i32], tail: &mut [i32], next: &mut [i32], v: usize, corner: i32) {
    next[corner as usize] = -1;
    if head[v] < 0 {
        head[v] = corner;
    } else {
        next[tail[v] as usize] = corner;
    }
    tail[v] = corner;
}

#[inline]
fn rep_find(rep: &mut [usize], mut v: usize) -> usize {
    let mut r = v;
    while rep[r] != r {
        r = rep[r];
    }
    while rep[v] != r {
        let nx = rep[v];
        rep[v] = r;
        v = nx;
    }
    r
}

#[inline]
fn splice(head: &mut [i32], tail: &mut [i32], next: &mut [i32], from: usize, to: usize) {
    if head[from] < 0 {
        return;
    }
    if head[to] < 0 {
        head[to] = head[from];
        tail[to] = tail[from];
    } else {
        next[tail[to] as usize] = head[from];
        tail[to] = tail[from];
    }
    head[from] = -1;
    tail[from] = -1;
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum VertKind {
    Interior,
    Seam,
    Locked,
}

#[inline]
fn pos_bits(p: Vec3) -> (u32, u32, u32) {
    let x = if p.x == 0.0 { 0 } else { p.x.to_bits() };
    let y = if p.y == 0.0 { 0 } else { p.y.to_bits() };
    let z = if p.z == 0.0 { 0 } else { p.z.to_bits() };
    (x, y, z)
}

struct EdgeTable {
    keys: Vec<u64>,
    counts: Vec<u32>,
    mask: usize,
    occupied: usize,
    live_keys: usize,
}

impl EdgeTable {
    fn new(expected_edges: usize) -> Self {
        let min_slots = expected_edges.saturating_mul(2).max(4);
        let mut slots: usize = 4;
        while slots < min_slots {
            slots <<= 1;
        }
        Self {
            keys: vec![u64::MAX; slots],
            counts: vec![0u32; slots],
            mask: slots - 1,
            occupied: 0,
            live_keys: 0,
        }
    }

    #[inline]
    fn key(a: usize, b: usize) -> u64 {
        let (lo, hi) = if a < b { (a as u64, b as u64) } else { (b as u64, a as u64) };
        (lo << 32) | hi
    }

    #[inline]
    fn slot_for(mask: usize, k: u64) -> usize {
        let h = (k ^ (k >> 32)).wrapping_mul(MIX);
        ((h ^ (h >> 29)) as usize) & mask
    }

    #[inline]
    fn slot(&self, k: u64) -> usize {
        Self::slot_for(self.mask, k)
    }

    fn compact(&mut self) {
        let min_slots = self.live_keys.saturating_mul(4).max(4);
        let mut slots: usize = self.keys.len().max(4);
        while slots < min_slots {
            slots <<= 1;
        }
        let mask = slots - 1;
        let mut keys = vec![u64::MAX; slots];
        let mut counts = vec![0u32; slots];
        let mut live = 0usize;
        for (&k, &c) in self.keys.iter().zip(self.counts.iter()) {
            if k == u64::MAX || c == 0 {
                continue;
            }
            let mut s = Self::slot_for(mask, k);
            while keys[s] != u64::MAX {
                s = (s + 1) & mask;
            }
            keys[s] = k;
            counts[s] = c;
            live += 1;
        }
        self.keys = keys;
        self.counts = counts;
        self.mask = mask;
        self.occupied = live;
        self.live_keys = live;
    }

    fn inc(&mut self, a: usize, b: usize) {
        if self.occupied.saturating_mul(2) >= self.keys.len() {
            self.compact();
        }
        let k = Self::key(a, b);
        let mut s = self.slot(k);
        while self.keys[s] != u64::MAX && self.keys[s] != k {
            s = (s + 1) & self.mask;
        }
        if self.keys[s] == u64::MAX {
            self.keys[s] = k;
            self.occupied += 1;
            self.live_keys += 1;
            self.counts[s] = 1;
        } else {
            if self.counts[s] == 0 {
                self.live_keys += 1;
            }
            self.counts[s] = self.counts[s].saturating_add(1);
        }
    }

    fn dec(&mut self, a: usize, b: usize) {
        let k = Self::key(a, b);
        let mut s = self.slot(k);
        while self.keys[s] != u64::MAX && self.keys[s] != k {
            s = (s + 1) & self.mask;
        }
        if self.keys[s] == k && self.counts[s] > 0 {
            self.counts[s] -= 1;
            if self.counts[s] == 0 {
                self.live_keys -= 1;
            }
        }
    }

    #[inline]
    fn get(&self, a: usize, b: usize) -> u32 {
        let k = Self::key(a, b);
        let mut s = self.slot(k);
        while self.keys[s] != u64::MAX && self.keys[s] != k {
            s = (s + 1) & self.mask;
        }
        if self.keys[s] == k { self.counts[s] } else { 0 }
    }

    #[inline]
    fn find_slot(&self, a: usize, b: usize) -> Option<usize> {
        let k = Self::key(a, b);
        let mut s = self.slot(k);
        while self.keys[s] != u64::MAX && self.keys[s] != k {
            s = (s + 1) & self.mask;
        }
        if self.keys[s] == k { Some(s) } else { None }
    }

    #[inline]
    fn capacity(&self) -> usize {
        self.keys.len()
    }
}

#[inline]
fn record_nbr(n0: &mut [usize], n1: &mut [usize], deg: &mut [u8], u: usize, v: usize) {
    if n0[u] == v || n1[u] == v {
        return;
    }
    if n0[u] == usize::MAX {
        n0[u] = v;
        deg[u] = 1;
    } else if n1[u] == usize::MAX {
        n1[u] = v;
        deg[u] = 2;
    } else {
        deg[u] = deg[u].saturating_add(1);
    }
}

#[inline]
fn is_smooth_corner(pos: &[Vec3], v: usize, n0: usize, n1: usize, max_cos: f64) -> bool {
    let pv = pos[v];
    let p0 = pos[n0];
    let p1 = pos[n1];
    let ax = (p0.x - pv.x) as f64;
    let ay = (p0.y - pv.y) as f64;
    let az = (p0.z - pv.z) as f64;
    let bx = (p1.x - pv.x) as f64;
    let by = (p1.y - pv.y) as f64;
    let bz = (p1.z - pv.z) as f64;
    let la = sqrt_f64(ax * ax + ay * ay + az * az);
    let lb = sqrt_f64(bx * bx + by * by + bz * bz);
    if !(la >= 1e-20 && lb >= 1e-20) {
        return false;
    }
    let cos = (ax * bx + ay * by + az * bz) / (la * lb);
    cos <= max_cos
}

struct Topo<'a> {
    idx: &'a [u16],
    pos: &'a [Vec3],
    uv: Option<&'a [Vec2]>,
    max_uv_err2: f64,
    max_slide: f64,
    /// How far the texture has slid on the triangles at each vertex, at most.
    slid: Vec<f64>,
    ox: f64,
    oy: f64,
    oz: f64,
    pos_id: Vec<usize>,
    pos_count: Vec<u32>,
    twin: Vec<usize>,
    kind: Vec<VertKind>,
}

impl Topo<'_> {
    #[inline]
    fn local_pos(&self, v: usize) -> (f64, f64, f64) {
        let p = self.pos[v];
        ((p.x as f64) - self.ox, (p.y as f64) - self.oy, (p.z as f64) - self.oz)
    }
}

struct OfferBuf {
    key: Vec<f64>,
    from: Vec<usize>,
    to: Vec<usize>,
    from2: Vec<usize>,
    to2: Vec<usize>,
}

fn build_position_groups(idx: &[u16], pos: &[Vec3]) -> (Vec<usize>, Vec<u32>, Vec<usize>) {
    let vert_count = pos.len();
    let mut used_vert = vec![false; vert_count];
    for &vi in idx {
        used_vert[vi as usize] = true;
    }

    let min_slots = vert_count.saturating_mul(2).max(4);
    let mut slots: usize = 4;
    while slots < min_slots {
        slots <<= 1;
    }
    let mask = slots - 1;
    let mut ht_pid = vec![usize::MAX; slots];
    let mut pos_keys: Vec<(u32, u32, u32)> = Vec::new();
    let mut pos_count: Vec<u32> = Vec::new();
    let mut pos_first: Vec<usize> = Vec::new();
    let mut pos_id = vec![usize::MAX; vert_count];
    let mut twin = vec![usize::MAX; vert_count];

    for (v, &used) in used_vert.iter().enumerate() {
        if !used {
            continue;
        }
        let bits = pos_bits(pos[v]);
        let h = (bits.0 as i64).wrapping_mul(MIX_X)
            ^ (bits.1 as i64).wrapping_mul(MIX_Y)
            ^ (bits.2 as i64).wrapping_mul(MIX_Z);
        let mut s = ((h ^ (h >> 29)) as usize) & mask;
        while ht_pid[s] != usize::MAX && pos_keys[ht_pid[s]] != bits {
            s = (s + 1) & mask;
        }
        let pid = if ht_pid[s] == usize::MAX {
            let id = pos_keys.len();
            ht_pid[s] = id;
            pos_keys.push(bits);
            pos_count.push(1);
            pos_first.push(v);
            id
        } else {
            let id = ht_pid[s];
            pos_count[id] = pos_count[id].saturating_add(1);
            if pos_count[id] == 2 {
                let first = pos_first[id];
                twin[first] = v;
                twin[v] = first;
            } else if pos_count[id] == 3 {
                let first = pos_first[id];
                let second = twin[first];
                twin[first] = usize::MAX;
                if second < vert_count {
                    twin[second] = usize::MAX;
                }
            }
            id
        };
        pos_id[v] = pid;
    }

    (pos_id, pos_count, twin)
}

#[allow(clippy::too_many_arguments)]
fn classify_and_penalize(
    idx: &[u16],
    pos: &[Vec3],
    ox: f64,
    oy: f64,
    oz: f64,
    pos_id: &[usize],
    pos_count: &[u32],
    twin: &[usize],
    idx_edges: &EdgeTable,
    pos_edges: &EdgeTable,
    q: &mut [Quadric],
) -> Vec<VertKind> {
    let vert_count = pos.len();
    let num_pos = pos_count.len();
    let mut has_non_manifold = vec![false; vert_count];
    let mut has_border = vec![false; vert_count];
    let mut has_seam = vec![false; vert_count];

    let mut pos_non_manifold = vec![false; num_pos];
    let mut pos_border = vec![false; num_pos];
    let mut pos_twin_edge = vec![false; num_pos];
    let mut pos_folded = vec![false; num_pos];
    let mut pos_seam_n0 = vec![usize::MAX; num_pos];
    let mut pos_seam_n1 = vec![usize::MAX; num_pos];
    let mut pos_seam_deg = vec![0u8; num_pos];
    let mut pos_vert = vec![usize::MAX; num_pos];
    for (v, &pid) in pos_id.iter().enumerate() {
        if pid != usize::MAX && pos_vert[pid] == usize::MAX {
            pos_vert[pid] = v;
        }
    }
    let mut seam_first_n = vec![[f32::NAN; 3]; pos_edges.capacity()];
    // where the first triangle at an edge starts along it: its neighbour on a surface comes the other way
    let mut edge_first_from = vec![usize::MAX; pos_edges.capacity()];

    for tri in idx.chunks_exact(3) {
        let a = tri[0] as usize;
        let b = tri[1] as usize;
        let c = tri[2] as usize;
        if a == b || b == c || a == c {
            continue;
        }
        let pl = plane_local(pos, ox, oy, oz, a, b, c);
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let pu = pos_id[u];
            let pv = pos_id[v];
            if pu == pv {
                pos_twin_edge[pu] = true;
                has_non_manifold[u] = true;
                has_non_manifold[v] = true;
                continue;
            }
            let ic = idx_edges.get(u, v);
            let pc = pos_edges.get(pu, pv);
            if ic > 2 || pc > 2 {
                has_non_manifold[u] = true;
                has_non_manifold[v] = true;
                pos_non_manifold[pu] = true;
                pos_non_manifold[pv] = true;
            } else if pc == 1 {
                has_border[u] = true;
                has_border[v] = true;
                pos_border[pu] = true;
                pos_border[pv] = true;
            } else if pc == 2 {
                if !pl.is_zero() {
                    if let Some(slot) = pos_edges.find_slot(pu, pv) {
                        // a triangle that is there twice has no open edge, and would be cut away whole
                        if edge_first_from[slot] == pu {
                            pos_folded[pu] = true;
                            pos_folded[pv] = true;
                        }
                        edge_first_from[slot] = pu;
                        let prev = seam_first_n[slot];
                        if prev[0].is_nan() {
                            seam_first_n[slot] = [pl.nx as f32, pl.ny as f32, pl.nz as f32];
                        } else {
                            let dot = (prev[0] as f64) * pl.nx
                                + (prev[1] as f64) * pl.ny
                                + (prev[2] as f64) * pl.nz;
                            if dot <= FOLDED_SEAM_DOT {
                                pos_folded[pu] = true;
                                pos_folded[pv] = true;
                            }
                        }
                    }
                }
                if ic == 1 {
                    has_seam[u] = true;
                    has_seam[v] = true;
                    record_nbr(&mut pos_seam_n0, &mut pos_seam_n1, &mut pos_seam_deg, pu, pv);
                    record_nbr(&mut pos_seam_n0, &mut pos_seam_n1, &mut pos_seam_deg, pv, pu);
                    if !pl.is_zero() {
                        let sp = edge_plane(pos, ox, oy, oz, u, v, pl);
                        if !sp.is_zero() {
                            q[u].add_weighted_plane(sp, W_SEAM);
                            q[v].add_weighted_plane(sp, W_SEAM);
                        }
                    }
                }
            }
        }
    }

    let mut kind = vec![VertKind::Locked; vert_count];
    for v in 0..vert_count {
        let pid = pos_id[v];
        if pid == usize::MAX {
            continue;
        }
        if pos_count[pid] == 1 {
            // Open borders stay locked so adjacent tiles and multi-part meshes never pull apart or
            // form T-junction slits across LOD transitions. Interior vertices may still collapse onto them.
            if has_non_manifold[v] || has_border[v] || has_seam[v] || pos_folded[pid] {
                kind[v] = VertKind::Locked;
            } else {
                kind[v] = VertKind::Interior;
            }
        } else if pos_count[pid] == 2
            && !pos_non_manifold[pid]
            && !pos_border[pid]
            && !pos_twin_edge[pid]
            && !pos_folded[pid]
            && pos_seam_deg[pid] == 2
            && twin[v] < vert_count
            && is_smooth_corner(
                pos,
                v,
                pos_vert[pos_seam_n0[pid]],
                pos_vert[pos_seam_n1[pid]],
                BORDER_CORNER_COS,
            )
        {
            kind[v] = VertKind::Seam;
        } else {
            kind[v] = VertKind::Locked;
        }
    }
    kind
}

/// For a seam collapse `(a0 -> b0)` with twin `a1 = twin[a0]`, verify `(a0, b0)` is a live
/// 1-triangle chart boundary edge and locate the unique live neighbor `b1` of `a1` at `pos_id[b0]`
/// whose edge `(a1, b1)` is also a 1-triangle chart boundary edge.
#[allow(clippy::too_many_arguments)]
fn find_matched_twin_target(
    topo: &Topo<'_>,
    rep: &mut [usize],
    head: &[i32],
    next: &[i32],
    live_edges: &EdgeTable,
    a0: usize,
    b0: usize,
    a1: usize,
) -> Option<usize> {
    if a1 >= topo.pos.len() || rep_find(rep, a1) != a1 {
        return None;
    }
    if live_edges.get(a0, b0) != 1 {
        return None;
    }
    let pb_id = topo.pos_id[b0];
    let pcount = topo.pos_count[pb_id];
    if pcount == 1 {
        return if live_edges.get(a1, b0) == 1 { Some(b0) } else { None };
    }
    if pcount == 2 {
        if live_edges.get(a1, b0) != 0 {
            return None;
        }
        let b1 = topo.twin[b0];
        if b1 < topo.pos.len() && rep_find(rep, b1) == b1 && live_edges.get(a1, b1) == 1 {
            return Some(b1);
        }
        return None;
    }

    let mut found = usize::MAX;
    let mut hits = 0usize;

    let mut c = head[a1];
    while c >= 0 {
        let t = (c as usize) / 3;
        let x = rep_find(rep, topo.idx[t * 3] as usize);
        let y = rep_find(rep, topo.idx[t * 3 + 1] as usize);
        let z = rep_find(rep, topo.idx[t * 3 + 2] as usize);
        c = next[c as usize];
        if x == y || y == z || x == z {
            continue;
        }
        for nb in [x, y, z] {
            if nb == a1 || topo.pos_id[nb] != pb_id {
                continue;
            }
            if nb == b0 {
                return None;
            }
            if found == usize::MAX {
                found = nb;
                hits = 1;
            } else if found == nb {
                hits += 1;
            } else {
                return None;
            }
        }
    }
    if found == usize::MAX || hits != 1 {
        return None;
    }
    Some(found)
}

#[allow(clippy::too_many_arguments)]
fn link_ok(
    idx: &[u16],
    rep: &mut [usize],
    head: &[i32],
    next: &[i32],
    corner_count: &[usize],
    live_edges: &EdgeTable,
    nbr_mark: &mut [u32],
    nbr_gen: &mut u32,
    from: usize,
    to: usize,
    require_boundary_edge: bool,
) -> bool {
    let shared_tris = live_edges.get(from, to);
    if require_boundary_edge {
        if shared_tris != 1 {
            return false;
        }
    } else if shared_tris == 0 {
        return false;
    }

    let (small, big) = if corner_count[from] <= corner_count[to] {
        (from, to)
    } else {
        (to, from)
    };

    if *nbr_gen >= u32::MAX - 2 {
        nbr_mark.fill(0);
        *nbr_gen = 1;
    }
    let m_ok = *nbr_gen;
    *nbr_gen = m_ok + 1;

    let mut c = head[small];
    while c >= 0 {
        let t = (c as usize) / 3;
        let a = rep_find(rep, idx[t * 3] as usize);
        let b = rep_find(rep, idx[t * 3 + 1] as usize);
        let d = rep_find(rep, idx[t * 3 + 2] as usize);
        c = next[c as usize];
        if a == b || b == d || a == d {
            continue;
        }
        if a == big || b == big || d == big {
            let w = if a != small && a != big {
                a
            } else if b != small && b != big {
                b
            } else {
                d
            };
            nbr_mark[w] = m_ok;
        }
    }

    c = head[small];
    while c >= 0 {
        let t = (c as usize) / 3;
        let a = rep_find(rep, idx[t * 3] as usize);
        let b = rep_find(rep, idx[t * 3 + 1] as usize);
        let d = rep_find(rep, idx[t * 3 + 2] as usize);
        c = next[c as usize];
        if a == b || b == d || a == d || a == big || b == big || d == big {
            continue;
        }
        for v in [a, b, d] {
            if v != small && nbr_mark[v] != m_ok {
                if live_edges.get(v, big) > 0 {
                    return false;
                }
                nbr_mark[v] = m_ok;
            }
        }
    }
    true
}

/// Ensures collapsing `a0 -> b0` cannot mutate any triangle or link neighborhood inspected by `a1 -> b1`.
#[allow(clippy::too_many_arguments)]
fn twins_disjoint(
    idx: &[u16],
    rep: &mut [usize],
    head: &[i32],
    next: &[i32],
    nbr_mark: &mut [u32],
    nbr_gen: &mut u32,
    a0: usize,
    b0: usize,
    a1: usize,
    b1: usize,
) -> bool {
    if *nbr_gen >= u32::MAX - 2 {
        nbr_mark.fill(0);
        *nbr_gen = 1;
    }
    let m = *nbr_gen;
    *nbr_gen = m + 1;

    let mut c = head[a0];
    while c >= 0 {
        let t = (c as usize) / 3;
        let x = rep_find(rep, idx[t * 3] as usize);
        let y = rep_find(rep, idx[t * 3 + 1] as usize);
        let z = rep_find(rep, idx[t * 3 + 2] as usize);
        c = next[c as usize];
        if x == y || y == z || x == z {
            continue;
        }
        if x == a1 || y == a1 || z == a1 {
            return false;
        }
        if b0 != b1 && (x == b1 || y == b1 || z == b1) {
            return false;
        }
        nbr_mark[x] = m;
        nbr_mark[y] = m;
        nbr_mark[z] = m;
    }

    if b0 == b1 {
        let mut c2 = head[a1];
        while c2 >= 0 {
            let t = (c2 as usize) / 3;
            let x = rep_find(rep, idx[t * 3] as usize);
            let y = rep_find(rep, idx[t * 3 + 1] as usize);
            let z = rep_find(rep, idx[t * 3 + 2] as usize);
            c2 = next[c2 as usize];
            if x == y || y == z || x == z {
                continue;
            }
            for v in [x, y, z] {
                if v != a1 && v != b0 && nbr_mark[v] == m {
                    return false;
                }
            }
        }
    }
    true
}

fn flips(
    topo: &Topo<'_>,
    rep: &mut [usize],
    head: &[i32],
    next: &[i32],
    from: usize,
    to: usize,
) -> bool {
    let mut c = head[from];
    while c >= 0 {
        let t = (c as usize) / 3;
        let a = rep_find(rep, topo.idx[t * 3] as usize);
        let b = rep_find(rep, topo.idx[t * 3 + 1] as usize);
        let d = rep_find(rep, topo.idx[t * 3 + 2] as usize);
        c = next[c as usize];
        if a == b || b == d || a == d {
            continue;
        }
        let na = if a == from { to } else { a };
        let nb = if b == from { to } else { b };
        let nd = if d == from { to } else { d };
        if na == nb || nb == nd || na == nd {
            continue;
        }
        let before = plane_local(topo.pos, topo.ox, topo.oy, topo.oz, a, b, d);
        let after = plane_local(topo.pos, topo.ox, topo.oy, topo.oz, na, nb, nd);
        if !(before.normal_dot(after) > 0.0) {
            return true;
        }
    }
    false
}

/// How far, in world units, replacing `from` with `to` on surviving triangle `(from, u, v)` slides the texture over
/// it. `None` where it flips or collapses a non-degenerate UV triangle, or shifts the affine UV mapping at `from` by
/// more than `sqrt(max_uv_err2)`.
#[inline]
fn uv_slide_tri(
    pos: &[Vec3],
    uv: &[Vec2],
    from: usize,
    to: usize,
    u: usize,
    v: usize,
    max_uv_err2: f64,
) -> Option<f64> {
    let uf = uv[from];
    let ut = uv[to];
    let uu = uv[u];
    let uv_v = uv[v];
    if !uf.x.is_finite()
        || !uf.y.is_finite()
        || !ut.x.is_finite()
        || !ut.y.is_finite()
        || !uu.x.is_finite()
        || !uu.y.is_finite()
        || !uv_v.x.is_finite()
        || !uv_v.y.is_finite()
    {
        return None;
    }

    let ufx = uf.x as f64;
    let ufy = uf.y as f64;
    let utx = ut.x as f64;
    let uty = ut.y as f64;
    let uux = uu.x as f64;
    let uuy = uu.y as f64;
    let uvx = uv_v.x as f64;
    let uvy = uv_v.y as f64;

    // 1. Reject UV winding inversion or collapse to zero UV area on non-degenerate UV triangles.
    let area_b = (uux - ufx) * (uvy - ufy) - (uuy - ufy) * (uvx - ufx);
    let area_a = (uux - utx) * (uvy - uty) - (uuy - uty) * (uvx - utx);
    if area_b.abs() > 1e-8 && !(area_b * area_a > 1e-12 * area_b * area_b) {
        return None;
    }

    // 2. Project P_from onto post-collapse triangle T_after = (P_to, P_u, P_v). Because T_before
    //    and T_after are affine and agree at u and v, |U_from - U_after(P_from)| is the exact
    //    L-infinity UV shift across the surviving triangle.
    let pf = pos[from];
    let pt = pos[to];
    let pu = pos[u];
    let pv = pos[v];
    let e1x = (pu.x - pt.x) as f64;
    let e1y = (pu.y - pt.y) as f64;
    let e1z = (pu.z - pt.z) as f64;
    let e2x = (pv.x - pt.x) as f64;
    let e2y = (pv.y - pt.y) as f64;
    let e2z = (pv.z - pt.z) as f64;
    let nx = e1y * e2z - e1z * e2y;
    let ny = e1z * e2x - e1x * e2z;
    let nz = e1x * e2y - e1y * e2x;
    let n2 = nx * nx + ny * ny + nz * nz;
    if !(n2 >= 1e-24) {
        return None;
    }

    let dx = (pf.x - pt.x) as f64;
    let dy = (pf.y - pt.y) as f64;
    let dz = (pf.z - pt.z) as f64;

    let c1x = dy * e2z - dz * e2y;
    let c1y = dz * e2x - dx * e2z;
    let c1z = dx * e2y - dy * e2x;
    let beta = (c1x * nx + c1y * ny + c1z * nz) / n2;

    let c2x = e1y * dz - e1z * dy;
    let c2y = e1z * dx - e1x * dz;
    let c2z = e1x * dy - e1y * dx;
    let gamma = (c2x * nx + c2y * ny + c2z * nz) / n2;

    let pred_u = utx + beta * (uux - utx) + gamma * (uvx - utx);
    let pred_v = uty + beta * (uuy - uty) + gamma * (uvy - uty);
    let eu = ufx - pred_u;
    let ev = ufy - pred_v;
    if !(eu * eu + ev * ev <= max_uv_err2) {
        return None;
    }
    // 3. The step on the triangle that takes the texture by as much; a texture that does not vary there has none.
    if !(area_a.abs() > 1e-12) {
        return Some(0.0);
    }
    let along = (eu * (uvy - uty) - ev * (uvx - utx)) / area_a;
    let across = (ev * (uux - utx) - eu * (uuy - uty)) / area_a;
    let step = [along * e1x + across * e2x, along * e1y + across * e2y, along * e1z + across * e2z];
    Some(sqrt_f64(step[0] * step[0] + step[1] * step[1] + step[2] * step[2]))
}

/// How far the texture has slid in all once `from -> to` is collapsed, at the triangle around `from` where it is most;
/// `None` if that is too far or the collapse distorts or flips UVs on one of them. 0 when no UV buffer was supplied.
fn uv_slide(
    topo: &Topo<'_>,
    rep: &mut [usize],
    head: &[i32],
    next: &[i32],
    from: usize,
    to: usize,
) -> Option<f64> {
    let Some(uv) = topo.uv else {
        return Some(0.0);
    };
    let mut most = 0.0;
    let mut c = head[from];
    while c >= 0 {
        let t = (c as usize) / 3;
        let a = rep_find(rep, topo.idx[t * 3] as usize);
        let b = rep_find(rep, topo.idx[t * 3 + 1] as usize);
        let d = rep_find(rep, topo.idx[t * 3 + 2] as usize);
        c = next[c as usize];
        if a == b || b == d || a == d {
            continue;
        }
        let (u, v) = if a == from {
            (b, d)
        } else if b == from {
            (d, a)
        } else if d == from {
            (a, b)
        } else {
            continue;
        };
        if u == to || v == to {
            continue;
        }
        // what earlier collapses did to this triangle is with the corner they left
        let before = most_of(topo.slid[from], most_of(topo.slid[u], topo.slid[v]));
        let slid = before + uv_slide_tri(topo.pos, uv, from, to, u, v, topo.max_uv_err2)?;
        if !(slid <= topo.max_slide) {
            return None;
        }
        most = most_of(most, slid);
    }
    Some(most)
}

fn uv_distorts(topo: &Topo<'_>, rep: &mut [usize], head: &[i32], next: &[i32], from: usize, to: usize) -> bool {
    uv_slide(topo, rep, head, next, from, to).is_none()
}

fn most_of(a: f64, b: f64) -> f64 {
    if a > b { a } else { b }
}

fn retired(
    idx: &[u16],
    rep: &mut [usize],
    head: &[i32],
    next: &[i32],
    from: usize,
    to: usize,
) -> usize {
    let mut died = 0usize;
    let mut c = head[from];
    while c >= 0 {
        let t = (c as usize) / 3;
        let a = rep_find(rep, idx[t * 3] as usize);
        let b = rep_find(rep, idx[t * 3 + 1] as usize);
        let d = rep_find(rep, idx[t * 3 + 2] as usize);
        c = next[c as usize];
        if a == b || b == d || a == d {
            continue;
        }
        let na = if a == from { to } else { a };
        let nb = if b == from { to } else { b };
        let nd = if d == from { to } else { d };
        if na == nb || nb == nd || na == nd {
            died += 1;
        }
    }
    died
}

/// Emit surviving non-degenerate triangles from `idx` via union-find `rep` into `out_idx`.
pub fn emit_survivors(idx: &[u16], rep: &mut [usize], out_idx: &mut [u16]) -> usize {
    let mut out_n = 0usize;
    for tri in idx.chunks_exact(3) {
        let a = rep_find(rep, tri[0] as usize);
        let b = rep_find(rep, tri[1] as usize);
        let c = rep_find(rep, tri[2] as usize);
        if a == b || b == c || a == c {
            continue;
        }
        if out_n + 3 > out_idx.len() {
            return out_n;
        }
        out_idx[out_n] = a as u16;
        out_idx[out_n + 1] = b as u16;
        out_idx[out_n + 2] = c as u16;
        out_n += 3;
    }
    out_n
}

/// Apply one structural collapse `(from -> to)` on the union-find + corner adjacency lists.
/// Returns retired triangle count, or `None` if endpoints are invalid/already merged.
pub fn apply_structural_collapse(
    idx: &[u16],
    rep: &mut [usize],
    head: &mut [i32],
    tail: &mut [i32],
    next: &mut [i32],
    from: usize,
    to: usize,
) -> Option<usize> {
    if from >= rep.len() || to >= rep.len() || from == to {
        return None;
    }
    if rep_find(rep, from) != from || rep_find(rep, to) != to {
        return None;
    }
    let died = retired(idx, rep, head, next, from, to);
    rep[from] = to;
    splice(head, tail, next, from, to);
    Some(died)
}

fn update_live_edges_for_collapse(
    idx: &[u16],
    rep: &mut [usize],
    head: &[i32],
    next: &[i32],
    live_edges: &mut EdgeTable,
    from: usize,
    to: usize,
) {
    let mut c = head[from];
    while c >= 0 {
        let t = (c as usize) / 3;
        let a = rep_find(rep, idx[t * 3] as usize);
        let b = rep_find(rep, idx[t * 3 + 1] as usize);
        let d = rep_find(rep, idx[t * 3 + 2] as usize);
        c = next[c as usize];
        if a == b || b == d || a == d {
            continue;
        }
        let (u, v) = if a == from {
            (b, d)
        } else if b == from {
            (a, d)
        } else {
            (a, b)
        };
        if u == to || v == to {
            let w = if u == to { v } else { u };
            live_edges.dec(from, to);
            live_edges.dec(from, w);
            live_edges.dec(to, w);
        } else {
            live_edges.dec(from, u);
            live_edges.dec(from, v);
            live_edges.inc(to, u);
            live_edges.inc(to, v);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn collapse_and_update(
    idx: &[u16],
    rep: &mut [usize],
    head: &mut [i32],
    tail: &mut [i32],
    next: &mut [i32],
    corner_count: &mut [usize],
    live_edges: &mut EdgeTable,
    from: usize,
    to: usize,
) -> Option<usize> {
    if from >= rep.len() || to >= rep.len() || from == to {
        return None;
    }
    if rep_find(rep, from) != from || rep_find(rep, to) != to {
        return None;
    }
    update_live_edges_for_collapse(idx, rep, head, next, live_edges, from, to);
    let died = apply_structural_collapse(idx, rep, head, tail, next, from, to)?;
    corner_count[to] += corner_count[from];
    corner_count[from] = 0;
    Some(died)
}

/// Choose the valid lower-cost direction between `(ca, b -> a)` and `(cb, a -> b)` for a
/// symmetric edge offer, falling back to the reverse direction when the cheaper one distorts UVs.
#[allow(clippy::too_many_arguments)]
fn pick_symmetric_offer(
    topo: &Topo<'_>,
    rep: &mut [usize],
    head: &[i32],
    next: &[i32],
    limit: f64,
    ca: f64,
    cb: f64,
    a: usize,
    b: usize,
    a1: usize,
    b1: usize,
) -> Option<(f64, usize, usize, usize, usize)> {
    let first_b_to_a = ca < cb;
    let tries = if first_b_to_a {
        [(ca, b, a, b1, a1), (cb, a, b, a1, b1)]
    } else {
        [(cb, a, b, a1, b1), (ca, b, a, b1, a1)]
    };
    for (cost, from, to, from2, to2) in tries {
        if !(cost <= limit) {
            continue;
        }
        if flips(topo, rep, head, next, from, to) || uv_distorts(topo, rep, head, next, from, to) {
            continue;
        }
        if from2 != usize::MAX
            && (flips(topo, rep, head, next, from2, to2)
                || uv_distorts(topo, rep, head, next, from2, to2))
        {
            continue;
        }
        return Some((cost, from, to, from2, to2));
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn offer(
    topo: &Topo<'_>,
    q: &[Quadric],
    rep: &mut [usize],
    head: &[i32],
    next: &[i32],
    live_edges: &EdgeTable,
    a: usize,
    b: usize,
    offers: &mut OfferBuf,
    n: usize,
    limits: &[f64],
) -> usize {
    if a == b || topo.pos_id[a] == topo.pos_id[b] || n >= offers.key.len() {
        return n;
    }
    let limit = least(limits[a], limits[b]);
    let ka = topo.kind[a];
    let kb = topo.kind[b];
    let (pax, pay, paz) = topo.local_pos(a);
    let (pbx, pby, pbz) = topo.local_pos(b);

    let (cost, from, to, from2, to2) = match (ka, kb) {
        (VertKind::Interior, VertKind::Interior) => {
            let sum = Quadric::sum(&q[a], &q[b]);
            let ca = sum.at(pax, pay, paz);
            let cb = sum.at(pbx, pby, pbz);
            let Some(picked) = pick_symmetric_offer(
                topo, rep, head, next, limit, ca, cb, a, b, usize::MAX, usize::MAX,
            ) else {
                return n;
            };
            picked
        }
        (VertKind::Interior, _) => {
            let sum = Quadric::sum(&q[a], &q[b]);
            let cost = sum.at(pbx, pby, pbz);
            if !(cost <= limit) || uv_distorts(topo, rep, head, next, a, b) {
                return n;
            }
            (cost, a, b, usize::MAX, usize::MAX)
        }
        (_, VertKind::Interior) => {
            let sum = Quadric::sum(&q[a], &q[b]);
            let cost = sum.at(pax, pay, paz);
            if !(cost <= limit) || uv_distorts(topo, rep, head, next, b, a) {
                return n;
            }
            (cost, b, a, usize::MAX, usize::MAX)
        }
        (VertKind::Seam, VertKind::Seam) => {
            let a1 = topo.twin[a];
            let Some(b1) = find_matched_twin_target(topo, rep, head, next, live_edges, a, b, a1) else {
                return n;
            };
            let sum_a = Quadric::sum(&q[a], &q[a1]);
            let sum_b = Quadric::sum(&q[b], &q[b1]);
            let sum = Quadric::sum(&sum_a, &sum_b);
            let ca = sum.at(pax, pay, paz);
            let cb = sum.at(pbx, pby, pbz);
            let Some(picked) = pick_symmetric_offer(topo, rep, head, next, limit, ca, cb, a, b, a1, b1) else {
                return n;
            };
            picked
        }
        (VertKind::Seam, VertKind::Locked) => {
            let a1 = topo.twin[a];
            let Some(b1) = find_matched_twin_target(topo, rep, head, next, live_edges, a, b, a1) else {
                return n;
            };
            let sum_a = Quadric::sum(&q[a], &q[a1]);
            let sum_b = if b1 == b { q[b] } else { Quadric::sum(&q[b], &q[b1]) };
            let sum = Quadric::sum(&sum_a, &sum_b);
            let cost = sum.at(pbx, pby, pbz);
            if !(cost <= limit)
                || uv_distorts(topo, rep, head, next, a, b)
                || uv_distorts(topo, rep, head, next, a1, b1)
            {
                return n;
            }
            (cost, a, b, a1, b1)
        }
        (VertKind::Locked, VertKind::Seam) => {
            let b1 = topo.twin[b];
            let Some(a1) = find_matched_twin_target(topo, rep, head, next, live_edges, b, a, b1) else {
                return n;
            };
            let sum_b = Quadric::sum(&q[b], &q[b1]);
            let sum_a = if a1 == a { q[a] } else { Quadric::sum(&q[a], &q[a1]) };
            let sum = Quadric::sum(&sum_a, &sum_b);
            let cost = sum.at(pax, pay, paz);
            if !(cost <= limit)
                || uv_distorts(topo, rep, head, next, b, a)
                || uv_distorts(topo, rep, head, next, b1, a1)
            {
                return n;
            }
            (cost, b, a, b1, a1)
        }
        _ => return n,
    };

    offers.key[n] = cost;
    offers.from[n] = from;
    offers.to[n] = to;
    offers.from2[n] = from2;
    offers.to2[n] = to2;
    n + 1
}

fn swap_if_greater(keys: &mut [f64], vals: &mut [usize], a: usize, b: usize) {
    if a != b && keys[a].total_cmp(&keys[b]).is_gt() {
        keys.swap(a, b);
        vals.swap(a, b);
    }
}

fn insertion_sort_pairs(keys: &mut [f64], vals: &mut [usize]) {
    for i in 1..keys.len() {
        let k = keys[i];
        let v = vals[i];
        let mut j = i;
        while j > 0 && k.total_cmp(&keys[j - 1]).is_lt() {
            keys[j] = keys[j - 1];
            vals[j] = vals[j - 1];
            j -= 1;
        }
        keys[j] = k;
        vals[j] = v;
    }
}

fn down_heap(keys: &mut [f64], vals: &mut [usize], mut i: usize, n: usize) {
    let k = keys[i - 1];
    let v = vals[i - 1];
    while i <= n / 2 {
        let mut child = 2 * i;
        if child < n && keys[child - 1].total_cmp(&keys[child]).is_lt() {
            child += 1;
        }
        if !k.total_cmp(&keys[child - 1]).is_lt() {
            break;
        }
        keys[i - 1] = keys[child - 1];
        vals[i - 1] = vals[child - 1];
        i = child;
    }
    keys[i - 1] = k;
    vals[i - 1] = v;
}

fn heap_sort_pairs(keys: &mut [f64], vals: &mut [usize]) {
    let n = keys.len();
    for i in (1..=n / 2).rev() {
        down_heap(keys, vals, i, n);
    }
    for i in (2..=n).rev() {
        keys.swap(0, i - 1);
        vals.swap(0, i - 1);
        down_heap(keys, vals, 1, i - 1);
    }
}

/// IntroSort matching .NET's `Array.Sort(double[], int[], 0, n)` so tied-cost edges
/// collapse in the same deterministic order as the C# implementation.
fn intro_sort_pairs(keys: &mut [f64], vals: &mut [usize]) {
    let len = keys.len();
    if len <= 1 || vals.len() != len {
        return;
    }
    let depth = 2 * (usize::BITS - len.leading_zeros()) as usize;
    intro_sort_inner(keys, vals, depth);
}

const INTRO_SMALL_THRESHOLD: usize = if cfg!(kani) { 4 } else { 16 };

fn intro_sort_inner(mut keys: &mut [f64], mut vals: &mut [usize], mut depth: usize) {
    while keys.len() > 1 {
        let n = keys.len();
        if n <= INTRO_SMALL_THRESHOLD {
            if n == 2 {
                swap_if_greater(keys, vals, 0, 1);
            } else if n == 3 {
                swap_if_greater(keys, vals, 0, 1);
                swap_if_greater(keys, vals, 0, 2);
                swap_if_greater(keys, vals, 1, 2);
            } else {
                insertion_sort_pairs(keys, vals);
            }
            return;
        }
        if depth == 0 {
            heap_sort_pairs(keys, vals);
            return;
        }
        depth -= 1;

        let mid = (n - 1) / 2;
        swap_if_greater(keys, vals, 0, mid);
        swap_if_greater(keys, vals, 0, n - 1);
        swap_if_greater(keys, vals, mid, n - 1);
        let pivot = keys[mid];
        keys.swap(mid, n - 2);
        vals.swap(mid, n - 2);

        let mut left = 0usize;
        let mut right = n - 2;
        while left < right {
            loop {
                left += 1;
                if !keys[left].total_cmp(&pivot).is_lt() {
                    break;
                }
            }
            loop {
                right -= 1;
                if !pivot.total_cmp(&keys[right]).is_lt() {
                    break;
                }
            }
            if left >= right {
                break;
            }
            keys.swap(left, right);
            vals.swap(left, right);
        }
        if left != n - 2 {
            keys.swap(left, n - 2);
            vals.swap(left, n - 2);
        }

        let (kl, kr_all) = keys.split_at_mut(left);
        let (vl, vr_all) = vals.split_at_mut(left);
        let kr = &mut kr_all[1..];
        let vr = &mut vr_all[1..];
        if kl.len() < kr.len() {
            intro_sort_inner(kl, vl, depth);
            keys = kr;
            vals = vr;
        } else {
            intro_sort_inner(kr, vr, depth);
            keys = kl;
            vals = vl;
        }
    }
}

/// Simplify triangle index buffer `idx` over vertex positions `pos` towards `target_tris`,
/// writing surviving indices into caller-owned `out_idx`. Returns index count written, or `0`.
pub fn simplify(
    idx: &[u16],
    pos: &[Vec3],
    target_tris: usize,
    error_limit: f32,
    out_idx: &mut [u16],
    max_shift: f64,
) -> usize {
    simplify_with_uv(idx, pos, None, target_tris, error_limit, out_idx, max_shift, f64::INFINITY)
}

fn least(a: f64, b: f64) -> f64 {
    if a < b { a } else { b }
}

/// Simplify triangle index buffer `idx` over vertex positions `pos` and optional diffuse `uv`s
/// towards `target_tris`, rejecting collapses that flip UV winding or exceed `max_uv_err`
/// (in UV units) on any surviving triangle. Returns index count written, or `0`.
#[allow(clippy::too_many_arguments)]
pub fn simplify_with_uv(
    idx: &[u16],
    pos: &[Vec3],
    uv: Option<&[Vec2]>,
    target_tris: usize,
    error_limit: f32,
    out_idx: &mut [u16],
    max_shift: f64,
    max_uv_err: f64,
) -> usize {
    simplify_within(idx, pos, uv, &[], target_tris, error_limit, out_idx, max_shift, max_uv_err, f64::INFINITY)
}

/// [`simplify_with_uv`] of a mesh that lies close to others. `room` is how far the surface may move at each vertex,
/// in world units, where that is less than `max_shift`; as many as `pos`, or none for a mesh on its own. `max_slide` is
/// how far the texture may slide over the surface, in world units and all collapses together.
#[allow(clippy::too_many_arguments)]
pub fn simplify_within(
    idx: &[u16],
    pos: &[Vec3],
    uv: Option<&[Vec2]>,
    room: &[f32],
    target_tris: usize,
    error_limit: f32,
    out_idx: &mut [u16],
    max_shift: f64,
    max_uv_err: f64,
    max_slide: f64,
) -> usize {
    let idx_count = idx.len();
    let vert_count = pos.len();
    if idx_count < 6
        || !idx_count.is_multiple_of(3)
        || idx_count > MAX_CORNERS
        || vert_count == 0
        || vert_count > MAX_VERTS
        || target_tris < 1
        || out_idx.len() < idx_count
        || !(room.is_empty() || room.len() == vert_count)
    {
        return 0;
    }
    let max_uv_err2 = if let Some(uv_slice) = uv {
        if uv_slice.len() != vert_count || !(max_uv_err >= 0.0) {
            return 0;
        }
        max_uv_err * max_uv_err
    } else {
        f64::INFINITY
    };
    let tris = idx_count / 3;
    if target_tris >= tris {
        return 0;
    }

    let mut lox = f32::MAX;
    let mut loy = f32::MAX;
    let mut loz = f32::MAX;
    let mut hix = f32::MIN;
    let mut hiy = f32::MIN;
    let mut hiz = f32::MIN;
    for &vi in idx {
        let v = vi as usize;
        if v >= vert_count {
            return 0;
        }
        let p = pos[v];
        if !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite() {
            return 0;
        }
        if p.x < lox { lox = p.x; }
        if p.x > hix { hix = p.x; }
        if p.y < loy { loy = p.y; }
        if p.y > hiy { hiy = p.y; }
        if p.z < loz { loz = p.z; }
        if p.z > hiz { hiz = p.z; }
    }

    let dx = (hix - lox) as f64;
    let dy = (hiy - loy) as f64;
    let dz = (hiz - loz) as f64;
    let diag2 = dx * dx + dy * dy + dz * dz;
    if !(diag2 > 0.0) {
        return 0;
    }
    if !(max_shift >= 0.0) {
        return 0;
    }
    let cost_limit = min_nan_prop((error_limit as f64) * diag2, max_shift * max_shift);
    if !(cost_limit >= 0.0) {
        return 0;
    }
    let mut limits = vec![cost_limit; vert_count];
    for (limit, room) in limits.iter_mut().zip(room) {
        *limit = least(f64::from(*room) * f64::from(*room), cost_limit);
    }

    let ox = lox as f64;
    let oy = loy as f64;
    let oz = loz as f64;

    let (pos_id, pos_count, twin) = build_position_groups(idx, pos);

    let mut q = vec![Quadric::default(); vert_count];
    let mut rep: Vec<usize> = (0..vert_count).collect();
    let mut head = vec![-1i32; vert_count];
    let mut tail = vec![-1i32; vert_count];
    let mut next = vec![-1i32; idx_count];
    let mut corner_count = vec![0usize; vert_count];
    let mut idx_edges = EdgeTable::new(tris.saturating_mul(3));
    let mut pos_edges = EdgeTable::new(tris.saturating_mul(3));

    for (t, tri) in idx.chunks_exact(3).enumerate() {
        let a = tri[0] as usize;
        let b = tri[1] as usize;
        let c = tri[2] as usize;
        let pl = plane_local(pos, ox, oy, oz, a, b, c);
        if !pl.is_zero() {
            q[a].add_plane(pl);
            q[b].add_plane(pl);
            q[c].add_plane(pl);
        }
        let first = (t * 3) as i32;
        link(&mut head, &mut tail, &mut next, a, first);
        link(&mut head, &mut tail, &mut next, b, first + 1);
        link(&mut head, &mut tail, &mut next, c, first + 2);
        corner_count[a] += 1;
        corner_count[b] += 1;
        corner_count[c] += 1;
        if a != b && b != c && a != c {
            idx_edges.inc(a, b);
            idx_edges.inc(b, c);
            idx_edges.inc(c, a);
            let pa = pos_id[a];
            let pb = pos_id[b];
            let pc = pos_id[c];
            if pa != pb { pos_edges.inc(pa, pb); }
            if pb != pc { pos_edges.inc(pb, pc); }
            if pc != pa { pos_edges.inc(pc, pa); }
        }
    }

    let kind = classify_and_penalize(
        idx,
        pos,
        ox,
        oy,
        oz,
        &pos_id,
        &pos_count,
        &twin,
        &idx_edges,
        &pos_edges,
        &mut q,
    );
    let mut live_edges = idx_edges;
    let mut topo = Topo { idx, pos, uv, max_uv_err2, max_slide, slid: vec![0.0; vert_count], ox, oy, oz, pos_id, pos_count, twin, kind };

    let mut offers = OfferBuf {
        key: vec![0.0f64; idx_count],
        from: vec![0usize; idx_count],
        to: vec![0usize; idx_count],
        from2: vec![usize::MAX; idx_count],
        to2: vec![usize::MAX; idx_count],
    };
    let mut order = vec![0usize; idx_count];
    let mut stamp = vec![0i32; vert_count];
    let mut nbr_mark = vec![0u32; vert_count];
    let mut nbr_gen = 1u32;
    let mut pass_gen = 0i32;
    let mut live = tris;

    for _ in 0..MAX_PASSES {
        if live <= target_tris {
            break;
        }
        let mut n = 0usize;
        for tri in idx.chunks_exact(3) {
            let a = rep_find(&mut rep, tri[0] as usize);
            let b = rep_find(&mut rep, tri[1] as usize);
            let c = rep_find(&mut rep, tri[2] as usize);
            if a == b || b == c || a == c {
                continue;
            }
            n = offer(&topo, &q, &mut rep, &head, &next, &live_edges, a, b, &mut offers, n, &limits);
            n = offer(&topo, &q, &mut rep, &head, &next, &live_edges, b, c, &mut offers, n, &limits);
            n = offer(&topo, &q, &mut rep, &head, &next, &live_edges, c, a, &mut offers, n, &limits);
        }
        if n == 0 {
            break;
        }
        for (i, slot) in order[..n].iter_mut().enumerate() {
            *slot = i;
        }
        intro_sort_pairs(&mut offers.key[..n], &mut order[..n]);

        pass_gen += 1;
        let mut applied = 0usize;
        for &oi in &order[..n] {
            if live <= target_tris {
                break;
            }
            let from = offers.from[oi];
            let to = offers.to[oi];
            let from2 = offers.from2[oi];
            let to2 = offers.to2[oi];
            if from2 == usize::MAX {
                if stamp[from] == pass_gen || stamp[to] == pass_gen {
                    continue;
                }
                if rep_find(&mut rep, from) != from || rep_find(&mut rep, to) != to {
                    continue;
                }
                if !link_ok(
                    idx,
                    &mut rep,
                    &head,
                    &next,
                    &corner_count,
                    &live_edges,
                    &mut nbr_mark,
                    &mut nbr_gen,
                    from,
                    to,
                    false,
                ) {
                    continue;
                }
                if flips(&topo, &mut rep, &head, &next, from, to) {
                    continue;
                }
                let Some(slid) = uv_slide(&topo, &mut rep, &head, &next, from, to) else { continue };
                let Some(died) = collapse_and_update(
                    idx,
                    &mut rep,
                    &mut head,
                    &mut tail,
                    &mut next,
                    &mut corner_count,
                    &mut live_edges,
                    from,
                    to,
                ) else {
                    continue;
                };
                let q_from = q[from];
                q[to].add_quadric(&q_from);
                limits[to] = least(limits[to], limits[from]);
                topo.slid[to] = most_of(topo.slid[to], slid);
                stamp[from] = pass_gen;
                stamp[to] = pass_gen;
                applied += 1;
                live = live.saturating_sub(died);
            } else {
                if stamp[from] == pass_gen
                    || stamp[to] == pass_gen
                    || stamp[from2] == pass_gen
                    || stamp[to2] == pass_gen
                {
                    continue;
                }
                if rep_find(&mut rep, from) != from
                    || rep_find(&mut rep, to) != to
                    || rep_find(&mut rep, from2) != from2
                    || rep_find(&mut rep, to2) != to2
                {
                    continue;
                }
                if !twins_disjoint(idx, &mut rep, &head, &next, &mut nbr_mark, &mut nbr_gen, from, to, from2, to2) {
                    continue;
                }
                if !link_ok(
                    idx,
                    &mut rep,
                    &head,
                    &next,
                    &corner_count,
                    &live_edges,
                    &mut nbr_mark,
                    &mut nbr_gen,
                    from,
                    to,
                    true,
                ) || !link_ok(
                    idx,
                    &mut rep,
                    &head,
                    &next,
                    &corner_count,
                    &live_edges,
                    &mut nbr_mark,
                    &mut nbr_gen,
                    from2,
                    to2,
                    true,
                ) {
                    continue;
                }
                if flips(&topo, &mut rep, &head, &next, from, to) || flips(&topo, &mut rep, &head, &next, from2, to2) {
                    continue;
                }
                let Some(slid) = uv_slide(&topo, &mut rep, &head, &next, from, to) else { continue };
                let Some(slid2) = uv_slide(&topo, &mut rep, &head, &next, from2, to2) else { continue };
                let Some(died1) = collapse_and_update(
                    idx,
                    &mut rep,
                    &mut head,
                    &mut tail,
                    &mut next,
                    &mut corner_count,
                    &mut live_edges,
                    from,
                    to,
                ) else {
                    continue;
                };
                let died2 = collapse_and_update(
                    idx,
                    &mut rep,
                    &mut head,
                    &mut tail,
                    &mut next,
                    &mut corner_count,
                    &mut live_edges,
                    from2,
                    to2,
                )
                .unwrap_or(0);
                let q_from = q[from];
                q[to].add_quadric(&q_from);
                let q_from2 = q[from2];
                q[to2].add_quadric(&q_from2);
                let limit = least(least(limits[to], limits[from]), least(limits[to2], limits[from2]));
                limits[to] = limit;
                limits[to2] = limit;
                topo.slid[to] = most_of(topo.slid[to], slid);
                topo.slid[to2] = most_of(topo.slid[to2], slid2);
                stamp[from] = pass_gen;
                stamp[to] = pass_gen;
                stamp[from2] = pass_gen;
                stamp[to2] = pass_gen;
                applied += 1;
                live = live.saturating_sub(died1 + died2);
            }
        }
        if applied == 0 {
            break;
        }
    }

    if live >= tris {
        return 0;
    }
    emit_survivors(idx, &mut rep, out_idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dome_grid(n: usize) -> (Vec<Vec3>, Vec<u16>) {
        let mut pos = Vec::with_capacity(n * n);
        for y in 0..n {
            for x in 0..n {
                pos.push(Vec3 {
                    x: x as f32,
                    y: y as f32,
                    z: 0.35 * ((x as f32) * 0.5).sin() * ((y as f32) * 0.5).cos(),
                });
            }
        }
        let mut idx = Vec::with_capacity((n - 1) * (n - 1) * 6);
        for y in 0..n - 1 {
            for x in 0..n - 1 {
                let v = (y * n + x) as u16;
                idx.extend_from_slice(&[v, v + 1, v + n as u16, v + 1, v + n as u16 + 1, v + n as u16]);
            }
        }
        (pos, idx)
    }

    #[test]
    #[cfg_attr(miri, ignore = "half a minute of safe code around a square root, which the others take too")]
    fn dome_and_border_and_edges() {
        let (pos, idx) = dome_grid(12);
        let tris = idx.len() / 3;
        let mut out = vec![0u16; idx.len()];
        let got = simplify(&idx, &pos, tris / 2, 1.0, &mut out, f64::MAX);
        assert!(got > 0 && got % 3 == 0 && got < idx.len());
        for tri in out[..got].chunks_exact(3) {
            assert!((tri[0] as usize) < pos.len() && (tri[1] as usize) < pos.len() && (tri[2] as usize) < pos.len());
            assert!(tri[0] != tri[1] && tri[1] != tri[2] && tri[0] != tri[2]);
        }

        // All-border 2x2 grid cannot collapse.
        let sq = [
            Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: 1.0, z: 0.0 },
            Vec3 { x: 1.0, y: 1.0, z: 0.0 },
        ];
        let sq_idx = [0u16, 1, 2, 1, 3, 2];
        assert_eq!(simplify(&sq_idx, &sq, 1, 1.0, &mut out, MAX_SHIFT), 0);

        // Zero budget refuses curved mesh; NaN budget and NaN vertex refused cleanly.
        assert_eq!(simplify(&idx, &pos, 1, 0.0, &mut out, MAX_SHIFT), 0);
        assert_eq!(simplify(&idx, &pos, 1, f32::NAN, &mut out, MAX_SHIFT), 0);
        let mut bad_pos = pos.clone();
        bad_pos[0].x = f32::NAN;
        assert_eq!(simplify(&idx, &bad_pos, tris / 2, 1.0, &mut out, f64::MAX), 0);
        // Out-of-range index & short/non-multiple-of-3 index lists refused cleanly.
        assert_eq!(simplify(&[0, 1, 999, 0, 1, 2], &sq, 1, 1.0, &mut out, MAX_SHIFT), 0);
        assert_eq!(simplify(&[0, 1, 2], &sq, 1, 1.0, &mut out, MAX_SHIFT), 0);
        assert_eq!(simplify(&[0, 1, 2, 1, 3], &sq, 1, 1.0, &mut out, MAX_SHIFT), 0);
    }

    #[test]
    #[cfg_attr(miri, ignore = "half a minute of safe code around a square root, which the others take too")]
    fn wall_recess_respects_max_shift() {
        let n = 12usize;
        let (_, idx) = dome_grid(n);
        let mut wall = Vec::with_capacity(n * n);
        for v in 0..n * n {
            let x = v % n;
            let y = v / n;
            wall.push(Vec3 {
                x: (x * 10) as f32,
                y: (y * 10) as f32,
                z: if (5..=6).contains(&x) && (5..=6).contains(&y) { -0.3 } else { 0.0 },
            });
        }
        let mut out = vec![0u16; idx.len()];
        // Target 4 tris (well below the locked-border floor) so the uncapped run flattens the
        // 0.3-unit recess while MAX_SHIFT keeps it.
        let wn = simplify(&idx, &wall, 4, 0.004, &mut out, MAX_SHIFT);
        assert!(wn > 0 && wn < idx.len());
        assert!(out[..wn].iter().any(|&i| wall[i as usize].z < -0.29));
        let un = simplify(&idx, &wall, 4, 0.004, &mut out, f64::MAX);
        let kept: Vec<[u16; 3]> = out[..un].chunks_exact(3)
            .filter(|t| t.iter().any(|&i| wall[i as usize].z < -0.29))
            .map(|t| [t[0], t[1], t[2]])
            .collect();
        assert!(un > 0 && kept.is_empty(), "wn={wn} un={un} kept_tris={kept:?}");
    }

    fn four_chart_dome(half: usize) -> (Vec<Vec3>, Vec<u16>, Vec<u8>) {
        let side = half + 1;
        let full = half * 2;
        let mut pos = Vec::with_capacity(4 * side * side);
        let mut chart = Vec::with_capacity(4 * side * side);
        let mut idx = Vec::with_capacity(4 * half * half * 6);
        let step = 10.0f32 / (full as f32);
        for qy in 0..2usize {
            for qx in 0..2usize {
                let cid = (qy * 2 + qx) as u8;
                let base = pos.len() as u16;
                for ly in 0..side {
                    for lx in 0..side {
                        let gx = qx * half + lx;
                        let gy = qy * half + ly;
                        let x = -5.0 + step * (gx as f32);
                        let y = -5.0 + step * (gy as f32);
                        let z = 1.2 * (1.0 - (x * x + y * y) / 50.0);
                        pos.push(Vec3 { x, y, z });
                        chart.push(cid);
                    }
                }
                for ly in 0..half {
                    for lx in 0..half {
                        let v = base + (ly * side + lx) as u16;
                        idx.extend_from_slice(&[
                            v,
                            v + 1,
                            v + side as u16,
                            v + 1,
                            v + side as u16 + 1,
                            v + side as u16,
                        ]);
                    }
                }
            }
        }
        (pos, idx, chart)
    }

    fn verify_chart_invariants(pos: &[Vec3], chart: &[u8], out: &[u16]) -> usize {
        assert!(!out.is_empty() && out.len().is_multiple_of(3));
        let (pos_id, _, _) = build_position_groups(out, pos);
        let tris = out.len() / 3;
        let mut ie = EdgeTable::new(tris * 3);
        let mut pe = EdgeTable::new(tris * 3);
        for tri in out.chunks_exact(3) {
            let a = tri[0] as usize;
            let b = tri[1] as usize;
            let c = tri[2] as usize;
            assert!(a < pos.len() && b < pos.len() && c < pos.len());
            assert!(a != b && b != c && a != c);
            assert_eq!(chart[a], chart[b], "triangle crossed chart boundary");
            assert_eq!(chart[b], chart[c], "triangle crossed chart boundary");
            ie.inc(a, b);
            ie.inc(b, c);
            ie.inc(c, a);
            pe.inc(pos_id[a], pos_id[b]);
            pe.inc(pos_id[b], pos_id[c]);
            pe.inc(pos_id[c], pos_id[a]);
        }
        let mut seam_edges = 0usize;
        let is_outer = |u: usize, v: usize| {
            let pu = pos[u];
            let pv = pos[v];
            (pu.x == -5.0 && pv.x == -5.0)
                || (pu.x == 5.0 && pv.x == 5.0)
                || (pu.y == -5.0 && pv.y == -5.0)
                || (pu.y == 5.0 && pv.y == 5.0)
        };
        for tri in out.chunks_exact(3) {
            for (u, v) in [(tri[0] as usize, tri[1] as usize), (tri[1] as usize, tri[2] as usize), (tri[2] as usize, tri[0] as usize)] {
                if ie.get(u, v) == 1 && !is_outer(u, v) {
                    assert_eq!(
                        pe.get(pos_id[u], pos_id[v]),
                        2,
                        "seam crack or T-junction on internal chart seam ({u},{v})"
                    );
                    seam_edges += 1;
                }
            }
        }
        seam_edges / 2
    }

    #[test]
    #[cfg_attr(miri, ignore = "minutes of safe code around a square root, which the others take too")]
    fn multi_chart_dome_simplifies_crack_free() {
        let (pos, idx, chart) = four_chart_dome(10);
        let tris = idx.len() / 3;
        assert_eq!(tris, 800);
        let orig_seam_edges = verify_chart_invariants(&pos, &chart, &idx);
        assert_eq!(orig_seam_edges, 40);

        let mut out1 = vec![0u16; idx.len()];
        let n1 = simplify(&idx, &pos, tris / 2, 0.0004, &mut out1, 0.08);
        assert!(n1 > 0 && n1 / 3 <= (tris * 55) / 100, "LOD1 tris={} of {tris}", n1 / 3);
        let _ = verify_chart_invariants(&pos, &chart, &out1[..n1]);

        let mut out2 = vec![0u16; idx.len()];
        let n2 = simplify(&idx, &pos, tris / 5, 0.004, &mut out2, 0.35);
        assert!(n2 > 0 && n2 / 3 <= (tris * 25) / 100, "LOD2 tris={} of {tris}", n2 / 3);
        let _ = verify_chart_invariants(&pos, &chart, &out2[..n2]);

        // Deep simplification must collapse matched seam twins too (locked seams floor is 152 tris).
        let mut out3 = vec![0u16; idx.len()];
        let n3 = simplify(&idx, &pos, tris / 10, 0.004, &mut out3, 0.35);
        assert!(n3 > 0 && n3 / 3 < 140, "deep LOD tris={} (seams did not simplify)", n3 / 3);
        let seam_after = verify_chart_invariants(&pos, &chart, &out3[..n3]);
        assert!(seam_after < orig_seam_edges, "seam edges did not shrink: {seam_after} vs {orig_seam_edges}");
    }

    #[test]
    #[cfg_attr(miri, ignore = "half a minute of safe code around a square root, which the others take too")]
    fn open_grid_locks_borders_and_simplifies_interior() {
        let n = 10usize;
        let mut pos = Vec::with_capacity(n * n);
        for y in 0..n {
            for x in 0..n {
                pos.push(Vec3 { x: x as f32, y: y as f32, z: 0.0 });
            }
        }
        let mut idx = Vec::with_capacity((n - 1) * (n - 1) * 6);
        for y in 0..n - 1 {
            for x in 0..n - 1 {
                let v = (y * n + x) as u16;
                idx.extend_from_slice(&[v, v + 1, v + n as u16, v + 1, v + n as u16 + 1, v + n as u16]);
            }
        }
        let mut out = vec![0u16; idx.len()];
        let got = simplify(&idx, &pos, 2, 0.0004, &mut out, 0.08);
        assert!(got > 0 && got.is_multiple_of(3));
        // Every interior vertex collapses onto the locked perimeter: a 10x10 grid has 36 border
        // edges and reduces to exactly 34 triangles with zero border vertices dropped.
        assert_eq!(got / 3, 34, "flat open grid did not reach locked-border floor: {} tris", got / 3);
        for y in 0..n {
            for x in 0..n {
                if x == 0 || x == n - 1 || y == 0 || y == n - 1 {
                    let v = (y * n + x) as u16;
                    assert!(
                        out[..got].contains(&v),
                        "open border vertex ({x},{y}) was dropped"
                    );
                }
            }
        }
        let mut area = 0.0f64;
        for tri in out[..got].chunks_exact(3) {
            let a = pos[tri[0] as usize];
            let b = pos[tri[1] as usize];
            let c = pos[tri[2] as usize];
            let abx = (b.x - a.x) as f64;
            let aby = (b.y - a.y) as f64;
            let acx = (c.x - a.x) as f64;
            let acy = (c.y - a.y) as f64;
            area += 0.5 * (abx * acy - aby * acx).abs();
        }
        assert!((area - 81.0).abs() < 1e-3, "open grid area drifted: {area}");
    }

    #[test]
    #[cfg_attr(miri, ignore = "half a minute of safe code around a square root, which the others take too")]
    fn curved_tile_border_stays_locked_and_crack_free() {
        // Mirrors a 10m x 10m terrain tile (like trm02_a32_05 / trm02_j02_01) whose outer
        // boundary undulates in Z along y = +/-5.0. Adjacent tiles at LOD 0 rely on every open
        // border edge staying untouched; dropping a Z-curved border vertex opens a tapered slit.
        const N: usize = 9;
        let mut pos = Vec::with_capacity(N * N);
        let mut uv = Vec::with_capacity(N * N);
        for y in 0..N {
            for x in 0..N {
                let fx = -5.0 + 10.0 * (x as f32) / ((N - 1) as f32);
                let fy = -5.0 + 10.0 * (y as f32) / ((N - 1) as f32);
                // Gentle hill crest along y = +5 (0.20m arch) and dip along y = -5 (-0.17m)
                let z = 0.20 * (1.0 - (fx / 5.0) * (fx / 5.0)) * ((fy + 5.0) / 10.0)
                    - 0.17 * (1.0 - (fx / 5.0) * (fx / 5.0)) * ((5.0 - fy) / 10.0);
                pos.push(Vec3 { x: fx, y: fy, z });
                uv.push(Vec2 { x: (fx + 5.0) * 0.2, y: (fy + 5.0) * 0.2 });
            }
        }
        let mut idx = Vec::with_capacity((N - 1) * (N - 1) * 6);
        for y in 0..N - 1 {
            for x in 0..N - 1 {
                let v = (y * N + x) as u16;
                idx.extend_from_slice(&[v, v + 1, v + (N as u16) + 1, v, v + (N as u16) + 1, v + (N as u16)]);
            }
        }
        let orig_tris = idx.len() / 3;
        let collect_borders = |indices: &[u16]| -> std::collections::BTreeSet<(u16, u16)> {
            let mut counts: std::collections::BTreeMap<(u16, u16), u32> = std::collections::BTreeMap::new();
            for tri in indices.chunks_exact(3) {
                for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
                    let k = if a < b { (a, b) } else { (b, a) };
                    *counts.entry(k).or_insert(0) += 1;
                }
            }
            counts.into_iter().filter(|&(_, c)| c == 1).map(|(k, _)| k).collect()
        };
        let b0 = collect_borders(&idx);

        for (target, err, shift, uverr) in [
            (orig_tris / 2, 0.0004f32, 0.08f64, 0.02f64),
            (orig_tris / 5, 0.004f32, 0.35f64, 0.05f64),
        ] {
            let mut out = vec![0u16; idx.len()];
            let got = simplify_with_uv(&idx, &pos, Some(&uv), target, err, &mut out, shift, uverr);
            assert!(got > 0 && got < idx.len(), "interior of terrain tile should still simplify");
            let b_after = collect_borders(&out[..got]);
            assert_eq!(b_after, b0, "open tile border changed during LOD simplification");
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "minutes of safe code around a square root, which the others take too")]
    fn high_valence_collinear_star_fan_completes_linearly() {
        // Mirrors DbSelfCheck.Big(40000): hub vertex 0 shared by 39,998 collinear fan triangles.
        // Previously O(D^2) per pass (~77B loop iterations across 2 LODs).
        let n = 40_000usize;
        let tris = n - 2;
        let mut pos = Vec::with_capacity(n);
        for i in 0..n {
            pos.push(Vec3 { x: i as f32, y: 0.0, z: 0.0 });
        }
        let mut idx = Vec::with_capacity(tris * 3);
        for i in 0..tris {
            idx.push(0);
            idx.push((i + 1) as u16);
            idx.push((i + 2) as u16);
        }
        let mut out = vec![0u16; idx.len()];
        let got = simplify(&idx, &pos, tris / 2, 0.0004, &mut out, MAX_SHIFT);
        assert!(got.is_multiple_of(3) && got <= idx.len());
        for tri in out[..got].chunks_exact(3) {
            assert!((tri[0] as usize) < n && (tri[1] as usize) < n && (tri[2] as usize) < n);
            assert!(tri[0] != tri[1] && tri[1] != tri[2] && tri[0] != tri[2]);
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "minutes of safe code around a square root, which the others take too")]
    fn high_valence_planar_fan_keeps_open_rim_and_completes_linearly() {
        // Non-degenerate triangle fan with hub vertex 0 (degree 8,000) and an open rim y=1.
        // Every vertex sits on the open boundary, so simplification must stay O(N) and leave the rim intact.
        let rim = 8_001usize;
        let tris = rim - 1;
        let mut pos = Vec::with_capacity(rim + 1);
        pos.push(Vec3 { x: 0.0, y: 0.0, z: 0.0 });
        for i in 0..rim {
            pos.push(Vec3 { x: (i as f32) / (tris as f32), y: 1.0, z: 0.0 });
        }
        let mut idx = Vec::with_capacity(tris * 3);
        for i in 0..tris {
            idx.push(0);
            idx.push((i + 1) as u16);
            idx.push((i + 2) as u16);
        }
        let mut out = vec![0u16; idx.len()];
        assert_eq!(simplify(&idx, &pos, 4, 0.0004, &mut out, MAX_SHIFT), 0);
    }

    #[test]
    fn edge_table_churn_compacts_cleanly() {
        let mut et = EdgeTable::new(4);
        for i in 0..200usize {
            et.inc(i, i + 1);
            assert_eq!(et.get(i, i + 1), 1);
            assert_eq!(et.get(i + 1, i), 1);
            et.dec(i, i + 1);
            assert_eq!(et.get(i, i + 1), 0);
        }
        // Surviving entries remain exact across repeated compactions.
        et.inc(10, 20);
        et.inc(20, 10);
        for i in 300..500usize {
            et.inc(i, i + 1);
            et.dec(i, i + 1);
        }
        assert_eq!(et.get(10, 20), 2);
        et.dec(10, 20);
        assert_eq!(et.get(20, 10), 1);
        et.dec(20, 10);
        assert_eq!(et.get(10, 20), 0);
    }

    /// How far the texture is off at most, along x, where `u` is `warp` of x on a flat sheet.
    fn drift(pos: &[Vec3], uv: &[Vec2], idx: &[u16], warp: impl Fn(f64) -> f64) -> f64 {
        let mut most: f64 = 0.0;
        for t in idx.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| (pos[i as usize], f64::from(uv[i as usize].x)));
            for p in pos {
                let cross = |a: Vec3, b: Vec3| f64::from((b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x));
                let part = [cross(b.0, c.0), cross(c.0, a.0), cross(a.0, b.0)];
                if part.iter().all(|w| *w >= 0.0) {
                    let u = (part[0] * a.1 + part[1] * b.1 + part[2] * c.1) / (part[0] + part[1] + part[2]);
                    most = most.max((u - warp(f64::from(p.x))).abs());
                }
            }
        }
        most
    }

    #[test]
    #[cfg_attr(miri, ignore = "half a minute of safe code around a square root, which the others take too")]
    fn a_texture_slides_no_farther_than_it_may_in_all() {
        let (mut pos, idx) = dome_grid(16);
        pos.iter_mut().for_each(|p| p.z = 0.0);
        let warp = |x: f64| x + 0.3 * crate::math::scalar::sin_f64(x);
        let uv: Vec<Vec2> = pos.iter().map(|p| Vec2 { x: warp(f64::from(p.x)) as f32, y: p.y }).collect();
        let mut out = vec![0u16; idx.len()];
        let mut cut = |slide: f64| {
            let n = simplify_within(&idx, &pos, Some(&uv), &[], 8, 1.0, &mut out, f64::MAX, f64::INFINITY, slide);
            (n, drift(&pos, &uv, &out[..n], warp))
        };
        let (free, held) = (cut(f64::INFINITY), cut(0.1));
        assert!(free.1 > 0.2, "else the bound below says nothing: {free:?}");
        assert!(held.0 > free.0 && held.0 < idx.len(), "{held:?} {free:?}");
        // the texture is stretched by up to 1.3 along x
        assert!(held.1 <= 0.13 + 1e-6, "{held:?}");
    }

    #[test]
    fn a_strip_that_is_there_twice_keeps_its_outline() {
        let pos: Vec<Vec3> = (0..18).map(|i| Vec3 { x: (i / 2) as f32, y: (i % 2) as f32, z: 0.0 }).collect();
        let once: Vec<u16> = (0..8u16).flat_map(|i| [2 * i, 2 * i + 2, 2 * i + 1, 2 * i + 1, 2 * i + 2, 2 * i + 3]).collect();
        let twice = [once.clone(), once].concat();
        let mut out = vec![0u16; twice.len()];
        let n = simplify(&twice, &pos, 1, 1.0, &mut out, f64::MAX);
        let area = |idx: &[u16]| idx.chunks_exact(3).fold(0.0, |sum, t| {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| pos[i as usize]);
            sum + ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs()
        });
        assert!(n == 0 || (area(&out[..n]) - area(&twice)).abs() < 1e-3, "{} of {}", area(&out[..n]), area(&twice));
    }

    #[test]
    fn double_sided_leaf_cards_do_not_collapse() {
        // 30 disconnected double-sided leaf cards (15 single-tri + 15 quad cards, front+back with
        // identical 3D positions and opposite winding), matching NWN foliage geometry.
        let mut pos = Vec::new();
        let mut idx = Vec::new();
        for i in 0..15usize {
            let x = (i as f32) * 2.0;
            let b = pos.len() as u16;
            // Front tri + back tri at same 3 positions (opposite winding).
            let tri_p = [
                Vec3 { x, y: 0.0, z: 0.0 },
                Vec3 { x: x + 1.0, y: 0.0, z: 0.0 },
                Vec3 { x: x + 0.5, y: 1.0, z: 0.0 },
            ];
            pos.extend_from_slice(&tri_p);
            pos.extend_from_slice(&tri_p);
            idx.extend_from_slice(&[b, b + 1, b + 2, b + 3, b + 5, b + 4]);
        }
        for i in 0..15usize {
            let x = (i as f32) * 2.0;
            let b = pos.len() as u16;
            // Front quad + back quad (split along opposite diagonals too).
            let quad_p = [
                Vec3 { x, y: 3.0, z: 0.0 },
                Vec3 { x: x + 1.0, y: 3.0, z: 0.0 },
                Vec3 { x: x + 1.0, y: 4.0, z: 0.0 },
                Vec3 { x, y: 4.0, z: 0.0 },
            ];
            pos.extend_from_slice(&quad_p);
            pos.extend_from_slice(&quad_p);
            idx.extend_from_slice(&[
                b, b + 1, b + 2, b, b + 2, b + 3,
                b + 4, b + 7, b + 5, b + 5, b + 7, b + 6,
            ]);
        }
        for i in 0..15usize {
            let x = (i as f32) * 2.0;
            let b = pos.len() as u16;
            // Shared-vertex back-to-back tri (e.g. e2_oak3: (a,b,c) + (b,a,c) on identical indices).
            pos.extend_from_slice(&[
                Vec3 { x, y: 6.0, z: 0.0 },
                Vec3 { x: x + 1.0, y: 6.0, z: 0.0 },
                Vec3 { x: x + 0.5, y: 7.0, z: 0.0 },
            ]);
            idx.extend_from_slice(&[b, b + 1, b + 2, b + 1, b, b + 2]);
        }
        let mut out = vec![0u16; idx.len()];
        assert_eq!(simplify(&idx, &pos, 10, 0.004, &mut out, 0.35), 0);
    }

    #[test]
    fn sharp_uv_seam_corner_stays_locked() {
        // Two coplanar charts meeting along an L-shaped UV seam:
        // inner 4x4 chart [0..4]x[0..4] embedded inside an 8x8 sheet [0..8]x[0..8], sharing
        // seam edges along x=4 (y in 0..4) and y=4 (x in 0..4) meeting at a 90° corner at (4,4).
        let mut pos = Vec::new();
        let mut idx = Vec::new();
        let mut chart = Vec::new();
        let mut add_quad = |x: usize, y: usize, cid: u8, grid: &mut std::collections::HashMap<(usize, usize, u8), u16>| {
            let mut get = |gx: usize, gy: usize| -> u16 {
                *grid.entry((gx, gy, cid)).or_insert_with(|| {
                    let id = pos.len() as u16;
                    pos.push(Vec3 { x: gx as f32, y: gy as f32, z: 0.0 });
                    chart.push(cid);
                    id
                })
            };
            let v00 = get(x, y);
            let v10 = get(x + 1, y);
            let v01 = get(x, y + 1);
            let v11 = get(x + 1, y + 1);
            idx.extend_from_slice(&[v00, v10, v11, v00, v11, v01]);
        };
        let mut grid = std::collections::HashMap::new();
        for y in 0..8usize {
            for x in 0..8usize {
                let cid = if x < 4 && y < 4 { 0 } else { 1 };
                add_quad(x, y, cid, &mut grid);
            }
        }
        let mut out = vec![0u16; idx.len()];
        let got = simplify(&idx, &pos, 12, 0.004, &mut out, 0.35);
        assert!(got > 0 && got < idx.len(), "flat L-seam sheet should still simplify straight spans");
        let corner = Vec3 { x: 4.0, y: 4.0, z: 0.0 };
        assert!(
            out[..got].iter().any(|&vi| pos[vi as usize] == corner),
            "90° UV seam corner (4,4) was collapsed"
        );
    }

    #[test]
    fn mirrored_uv_bench_does_not_collapse_symmetry_seam() {
        // Quadrant-mirrored flat bench top + sloped front bevel meeting along a straight 180°
        // seam at y=0 (mirroring nw2bench3 / PLC_MC_BENCH03):
        //   x in {-1, 0, +1}, with u mirrored (0.9 -> 0.0 -> 0.9) across x=0
        //   y in {0, 0.25, 0.5}, with v mirrored (0.25 -> 0.5 -> 0.25) across y=0.25
        // Without UV awareness, x=0 / y=0.25 collapse with zero geometric QEM cost into 1D stripes.
        let mut pos = Vec::new();
        let mut uv = Vec::new();
        let mut idx = Vec::new();
        let mut add = |x: f32, y: f32, z: f32, u: f32, v: f32| -> u16 {
            let id = pos.len() as u16;
            pos.push(Vec3 { x, y, z });
            uv.push(Vec2 { x: u, y: v });
            id
        };
        // Top 2x2 grid (z = 0.58)
        let t00 = add(-1.0, 0.0, 0.58, 0.9, 0.25);
        let t10 = add(0.0, 0.0, 0.58, 0.0, 0.25);
        let t20 = add(1.0, 0.0, 0.58, 0.9, 0.25);
        let t01 = add(-1.0, 0.25, 0.58, 0.9, 0.5);
        let t11 = add(0.0, 0.25, 0.58, 0.0, 0.5);
        let t21 = add(1.0, 0.25, 0.58, 0.9, 0.5);
        let t02 = add(-1.0, 0.5, 0.58, 0.9, 0.25);
        let t12 = add(0.0, 0.5, 0.58, 0.0, 0.25);
        let t22 = add(1.0, 0.5, 0.58, 0.9, 0.25);
        for (a, b, c, d) in [
            (t00, t10, t11, t01),
            (t10, t20, t21, t11),
            (t01, t11, t12, t02),
            (t11, t21, t22, t12),
        ] {
            idx.extend_from_slice(&[a, b, c, a, c, d]);
        }
        // Front bevel (split UV seam along y=0, z=0.58 -> y=-0.02, z=0.56), also mirrored in u
        let f00 = add(-1.0, 0.0, 0.58, 0.95, 0.25);
        let f10 = add(0.0, 0.0, 0.58, 0.02, 0.25);
        let f20 = add(1.0, 0.0, 0.58, 0.95, 0.25);
        let f01 = add(-1.0, -0.02, 0.56, 0.95, 0.20);
        let f11 = add(0.0, -0.02, 0.56, 0.02, 0.20);
        let f21 = add(1.0, -0.02, 0.56, 0.95, 0.20);
        idx.extend_from_slice(&[
            f01, f11, f10, f01, f10, f00,
            f11, f21, f20, f11, f20, f10,
        ]);

        let mut out_no_uv = vec![0u16; idx.len()];
        let got_no_uv = simplify(&idx, &pos, 2, 0.004, &mut out_no_uv, 0.35);
        assert!(got_no_uv > 0 && got_no_uv < idx.len(), "UV-blind baseline collapses mirrored seams");

        let mut out_uv = vec![0u16; idx.len()];
        let got_uv = simplify_with_uv(&idx, &pos, Some(&uv), 2, 0.004, &mut out_uv, 0.35, 0.05);
        assert_eq!(got_uv, 0, "UV-aware simplifier must not collapse any mirrored seam vertex");
    }

    #[test]
    fn mirrored_uv_subdivided_panel_collapses_onto_mirror_crease() {
        // 4x2 flat grid: x in {-2, -1, 0, 1, 2} with u = |x| / 2.0 (mirrored at x=0, linear on each half).
        // The redundant x = +/-1 vertices should collapse onto x=0 or x=+/-2 while keeping the x=0 crease intact.
        let mut pos = Vec::new();
        let mut uv = Vec::new();
        for y in 0..=2usize {
            for x in 0..=4usize {
                let fx = (x as f32) - 2.0;
                let fy = y as f32;
                pos.push(Vec3 { x: fx, y: fy, z: 0.0 });
                uv.push(Vec2 { x: fx.abs() * 0.5, y: fy * 0.5 });
            }
        }
        let mut idx = Vec::new();
        for y in 0..2usize {
            for x in 0..4usize {
                let v = (y * 5 + x) as u16;
                idx.extend_from_slice(&[v, v + 1, v + 6, v, v + 6, v + 5]);
            }
        }
        let mut out = vec![0u16; idx.len()];
        let got = simplify_with_uv(&idx, &pos, Some(&uv), 4, 0.004, &mut out, 0.35, 0.02);
        assert!(got > 0 && got < idx.len(), "subdivided mirrored halves should simplify");
        assert!(
            out[..got].iter().any(|&vi| pos[vi as usize].x == 0.0 && uv[vi as usize].x == 0.0),
            "mirror crease at x=0 must survive"
        );
        // Every surviving triangle must keep non-zero UV area (no smeared stripes).
        for tri in out[..got].chunks_exact(3) {
            let a = uv[tri[0] as usize];
            let b = uv[tri[1] as usize];
            let c = uv[tri[2] as usize];
            let area = ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs();
            assert!(area > 1e-4, "surviving triangle collapsed in UV space");
        }
    }

    #[test]
    fn trim_sheet_uv_jump_is_preserved() {
        // Flat 3x3 grid x,y in [0, 0.1, 1.0] with non-uniform trim UV u,v in [0.0, 0.4, 0.9]
        // (same UV winding on every cell, so flip-only would miss it). Interior vertex (0.1, 0.1)
        // sits on the UV density corner: UV-blind collapses it, UV-aware refuses every direction.
        let coords = [0.0f32, 0.1, 1.0];
        let uvs = [0.0f32, 0.4, 0.9];
        let mut pos = Vec::new();
        let mut uv = Vec::new();
        for j in 0..3usize {
            for i in 0..3usize {
                pos.push(Vec3 { x: coords[i], y: coords[j], z: 0.0 });
                uv.push(Vec2 { x: uvs[i], y: uvs[j] });
            }
        }
        let mut idx = Vec::new();
        for y in 0..2usize {
            for x in 0..2usize {
                let v = (y * 3 + x) as u16;
                idx.extend_from_slice(&[v, v + 1, v + 4, v, v + 4, v + 3]);
            }
        }
        let mut out = vec![0u16; idx.len()];
        assert!(simplify(&idx, &pos, 2, 0.004, &mut out, 0.35) > 0);
        assert_eq!(
            simplify_with_uv(&idx, &pos, Some(&uv), 2, 0.004, &mut out, 0.35, 0.05),
            0,
            "trim-sheet UV density jump must not collapse"
        );
    }

    #[test]
    fn linear_and_tiled_uvs_simplify_normally() {
        // 8x8 flat grid with tiled UVs u in [0..4], v in [0..2]: zero affine UV error everywhere.
        // All 36 interior vertices collapse onto the locked 28-edge perimeter -> 26 triangles (78 indices).
        const N: usize = 8;
        let mut pos = Vec::with_capacity(N * N);
        let mut uv = Vec::with_capacity(N * N);
        for y in 0..N {
            for x in 0..N {
                let fx = x as f32;
                let fy = y as f32;
                pos.push(Vec3 { x: fx, y: fy, z: 0.0 });
                uv.push(Vec2 { x: fx * 4.0 / (N - 1) as f32, y: fy * 2.0 / (N - 1) as f32 });
            }
        }
        let mut idx = Vec::new();
        for y in 0..N - 1 {
            for x in 0..N - 1 {
                let v = (y * N + x) as u16;
                idx.extend_from_slice(&[v, v + 1, v + (N as u16) + 1, v, v + (N as u16) + 1, v + (N as u16)]);
            }
        }
        let mut out = vec![0u16; idx.len()];
        let got = simplify_with_uv(&idx, &pos, Some(&uv), 2, 0.0004, &mut out, 0.08, 0.02);
        assert_eq!(got, 78, "uniformly tiled flat sheet should reduce to the locked-border floor (26 tris)");
    }

    #[test]
    fn invalid_uv_inputs_are_rejected_safely() {
        let pos = [
            Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            Vec3 { x: 2.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: 1.0, z: 0.0 },
            Vec3 { x: 1.0, y: 1.0, z: 0.0 },
            Vec3 { x: 2.0, y: 1.0, z: 0.0 },
        ];
        let uv = [
            Vec2 { x: 0.0, y: 0.0 },
            Vec2 { x: 0.5, y: 0.0 },
            Vec2 { x: 1.0, y: 0.0 },
            Vec2 { x: 0.0, y: 1.0 },
            Vec2 { x: 0.5, y: 1.0 },
            Vec2 { x: 1.0, y: 1.0 },
        ];
        let idx: [u16; 12] = [0, 1, 4, 0, 4, 3, 1, 2, 5, 1, 5, 4];
        let mut out = [0u16; 12];
        assert_eq!(simplify_with_uv(&idx, &pos, Some(&uv[..4]), 2, 0.004, &mut out, 0.35, 0.02), 0);
        assert_eq!(simplify_with_uv(&idx, &pos, Some(&uv), 2, 0.004, &mut out, 0.35, -0.01), 0);
        assert_eq!(simplify_with_uv(&idx, &pos, Some(&uv), 2, 0.004, &mut out, 0.35, f64::NAN), 0);
        let mut nan_uv = uv;
        nan_uv[1].x = f32::NAN;
        assert_eq!(simplify_with_uv(&idx, &pos, Some(&nan_uv), 2, 0.004, &mut out, 0.35, 0.02), 0);
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    /// Representative IEEE-754 float classes covering every `total_cmp` ordering bucket
    /// (-NaN, -inf, -1.0, -0.0, +0.0, +1.0, +inf, +NaN) in 3 symbolic bits per element.
    fn symbolic_f64_class() -> f64 {
        const TABLE: [f64; 8] = [
            -f64::NAN,
            f64::NEG_INFINITY,
            -1.0,
            -0.0,
            0.0,
            1.0,
            f64::INFINITY,
            f64::NAN,
        ];
        let idx: usize = kani::any();
        kani::assume(idx < 8);
        TABLE[idx]
    }

    /// Verifies insertion sort and median-of-3 quicksort partition/recursion (threshold 4 under Kani).
    #[kani::proof]
    #[kani::unwind(8)]
    fn proof_intro_sort_pairs_safe() {
        let mut keys = [
            symbolic_f64_class(),
            symbolic_f64_class(),
            symbolic_f64_class(),
            symbolic_f64_class(),
            symbolic_f64_class(),
            symbolic_f64_class(),
        ];
        let mut vals = [0, 1, 2, 3, 4, 5];
        let n: usize = kani::any();
        kani::assume(n <= keys.len());
        intro_sort_pairs(&mut keys[..n], &mut vals[..n]);
        for i in 1..n {
            assert!(!keys[i - 1].total_cmp(&keys[i]).is_gt());
        }
    }

    /// Verifies the heapsort depth-limit fallback independently.
    #[kani::proof]
    #[kani::unwind(7)]
    fn proof_heap_sort_pairs_safe() {
        let mut keys = [
            symbolic_f64_class(),
            symbolic_f64_class(),
            symbolic_f64_class(),
            symbolic_f64_class(),
            symbolic_f64_class(),
        ];
        let mut vals = [0, 1, 2, 3, 4];
        let n: usize = kani::any();
        kani::assume(n <= keys.len());
        heap_sort_pairs(&mut keys[..n], &mut vals[..n]);
        for i in 1..n {
            assert!(!keys[i - 1].total_cmp(&keys[i]).is_gt());
        }
    }

    /// Structural proof decoupled from IEEE-754 floats: any sequence of collapses on <=2 triangles
    /// never panics, never loops infinitely, and emits only in-range, non-degenerate triangles.
    #[kani::proof]
    #[kani::unwind(8)]
    fn proof_structural_collapse_and_emit_valid() {
        const V: usize = 4;
        const T: usize = 2;
        let idx: [u16; T * 3] = kani::any();
        for &v in &idx {
            kani::assume((v as usize) < V);
        }
        let mut rep = [0, 1, 2, 3];
        let mut head = [-1i32; V];
        let mut tail = [-1i32; V];
        let mut next = [-1i32; T * 3];
        for (c, &vi) in idx.iter().enumerate() {
            link(&mut head, &mut tail, &mut next, vi as usize, c as i32);
        }

        // Apply up to 2 arbitrary symbolic collapses (covers path compression of depth 2).
        for _ in 0..2 {
            let from: usize = kani::any();
            let to: usize = kani::any();
            kani::assume(from < V && to < V);
            let _ = apply_structural_collapse(&idx, &mut rep, &mut head, &mut tail, &mut next, from, to);
        }

        let mut out = [0u16; T * 3];
        let n = emit_survivors(&idx, &mut rep, &mut out);
        assert!(n <= idx.len() && n % 3 == 0);
        for tri in out[..n].chunks_exact(3) {
            assert!((tri[0] as usize) < V && (tri[1] as usize) < V && (tri[2] as usize) < V);
            assert!(tri[0] != tri[1] && tri[1] != tri[2] && tri[0] != tri[2]);
        }
    }
}
