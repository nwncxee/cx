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
const MIX: i64 = 0x9E37_79B9_7F4A_7C15u64 as i64;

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
        self.xx += p.nx * p.nx;
        self.xy += p.nx * p.ny;
        self.xz += p.nx * p.nz;
        self.xw += p.nx * p.d;
        self.yy += p.ny * p.ny;
        self.yz += p.ny * p.nz;
        self.yw += p.ny * p.d;
        self.zz += p.nz * p.nz;
        self.zw += p.nz * p.d;
        self.ww += p.d * p.d;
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
fn plane(pos: &[Vec3], a: usize, b: usize, c: usize) -> TriPlane {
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
    let d = -(nx * (pa.x as f64) + ny * (pa.y as f64) + nz * (pa.z as f64));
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

fn lock_seams(idx: &[u16], pos: &[Vec3], locked: &mut [bool]) {
    let mut slots: usize = 1;
    while slots < idx.len().saturating_mul(2) {
        slots <<= 1;
    }
    let mask = slots - 1;
    let mut key = vec![0i64; slots];
    let mut owner = vec![0usize; slots];
    let mut used = vec![false; slots];

    for &vi in idx {
        let v = vi as usize;
        let p = pos[v];
        let bx = p.x.to_bits() as i32 as i64;
        let by = p.y.to_bits() as i32 as i64;
        let bz = p.z.to_bits() as i32 as i64;
        let k = bx.wrapping_mul(MIX_X) ^ by.wrapping_mul(MIX_Y) ^ bz.wrapping_mul(MIX_Z);
        let mut s = ((k ^ (k >> 29)) as usize) & mask;
        while used[s] && key[s] != k {
            s = (s + 1) & mask;
        }
        if !used[s] {
            used[s] = true;
            key[s] = k;
            owner[s] = v;
            continue;
        }
        if owner[s] == v {
            continue;
        }
        locked[v] = true;
        locked[owner[s]] = true;
    }
}

#[inline]
fn edge_key(a: u16, b: u16) -> i64 {
    if a < b {
        ((a as i64) << 20) | (b as i64)
    } else {
        ((b as i64) << 20) | (a as i64)
    }
}

#[inline]
fn edge_slot(k: i64, mask: usize) -> usize {
    ((k.wrapping_mul(MIX) >> 40) as usize) & mask
}

fn lock_borders(idx: &[u16], locked: &mut [bool]) {
    let tris = idx.len() / 3;
    let mut slots: usize = 1;
    while slots < tris.saturating_mul(12) {
        slots <<= 1;
    }
    let mask = slots - 1;
    let mut key = vec![0i64; slots];
    let mut count = vec![0i32; slots];
    let mut used = vec![false; slots];

    let mut tally = |a: u16, b: u16| {
        let k = edge_key(a, b);
        let mut s = edge_slot(k, mask);
        while used[s] && key[s] != k {
            s = (s + 1) & mask;
        }
        if !used[s] {
            used[s] = true;
            key[s] = k;
        }
        count[s] = count[s].saturating_add(1);
    };
    for tri in idx.chunks_exact(3) {
        tally(tri[0], tri[1]);
        tally(tri[1], tri[2]);
        tally(tri[2], tri[0]);
    }

    let mut check = |a: u16, b: u16| {
        let k = edge_key(a, b);
        let mut s = edge_slot(k, mask);
        while used[s] && key[s] != k {
            s = (s + 1) & mask;
        }
        if used[s] && count[s] == 1 {
            locked[a as usize] = true;
            locked[b as usize] = true;
        }
    };
    for tri in idx.chunks_exact(3) {
        check(tri[0], tri[1]);
        check(tri[1], tri[2]);
        check(tri[2], tri[0]);
    }
}

fn flips(
    idx: &[u16],
    pos: &[Vec3],
    rep: &mut [usize],
    head: &[i32],
    next: &[i32],
    from: usize,
    to: usize,
) -> bool {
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
            continue;
        }
        if !(plane(pos, a, b, d).normal_dot(plane(pos, na, nb, nd)) > 0.0) {
            return true;
        }
    }
    false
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

#[allow(clippy::too_many_arguments)]
fn offer(
    q: &[Quadric],
    pos: &[Vec3],
    locked: &[bool],
    a: usize,
    b: usize,
    e_key: &mut [f64],
    e_from: &mut [usize],
    e_to: &mut [usize],
    n: usize,
    limit: f64,
) -> usize {
    if a == b || locked[a] || locked[b] || n >= e_key.len() {
        return n;
    }
    let sum = Quadric::sum(&q[a], &q[b]);
    let pa = pos[a];
    let pb = pos[b];
    let ca = sum.at(pa.x as f64, pa.y as f64, pa.z as f64);
    let cb = sum.at(pb.x as f64, pb.y as f64, pb.z as f64);
    let cost = if ca < cb { ca } else { cb };
    if !(cost <= limit) {
        return n;
    }
    e_key[n] = cost;
    if ca < cb {
        e_from[n] = b;
        e_to[n] = a;
    } else {
        e_from[n] = a;
        e_to[n] = b;
    }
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
    let idx_count = idx.len();
    let vert_count = pos.len();
    if idx_count < 6
        || !idx_count.is_multiple_of(3)
        || idx_count > MAX_CORNERS
        || vert_count == 0
        || vert_count > MAX_VERTS
        || target_tris < 1
        || out_idx.len() < idx_count
    {
        return 0;
    }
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
    let cost_limit = min_nan_prop((error_limit as f64) * diag2, max_shift * max_shift);
    if !(cost_limit >= 0.0) {
        return 0;
    }

    let mut q = vec![Quadric::default(); vert_count];
    let mut locked = vec![false; vert_count];
    let mut rep: Vec<usize> = (0..vert_count).collect();
    let mut head = vec![-1i32; vert_count];
    let mut tail = vec![-1i32; vert_count];
    let mut next = vec![-1i32; idx_count];

    for (t, tri) in idx.chunks_exact(3).enumerate() {
        let a = tri[0] as usize;
        let b = tri[1] as usize;
        let c = tri[2] as usize;
        let pl = plane(pos, a, b, c);
        if !pl.is_zero() {
            q[a].add_plane(pl);
            q[b].add_plane(pl);
            q[c].add_plane(pl);
        }
        let first = (t * 3) as i32;
        link(&mut head, &mut tail, &mut next, a, first);
        link(&mut head, &mut tail, &mut next, b, first + 1);
        link(&mut head, &mut tail, &mut next, c, first + 2);
    }

    lock_seams(idx, pos, &mut locked);
    lock_borders(idx, &mut locked);

    let mut e_key = vec![0.0f64; idx_count];
    let mut e_from = vec![0usize; idx_count];
    let mut e_to = vec![0usize; idx_count];
    let mut order = vec![0usize; idx_count];
    let mut stamp = vec![0i32; vert_count];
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
            n = offer(&q, pos, &locked, a, b, &mut e_key, &mut e_from, &mut e_to, n, cost_limit);
            n = offer(&q, pos, &locked, b, c, &mut e_key, &mut e_from, &mut e_to, n, cost_limit);
            n = offer(&q, pos, &locked, c, a, &mut e_key, &mut e_from, &mut e_to, n, cost_limit);
        }
        if n == 0 {
            break;
        }
        for (i, slot) in order[..n].iter_mut().enumerate() {
            *slot = i;
        }
        intro_sort_pairs(&mut e_key[..n], &mut order[..n]);

        pass_gen += 1;
        let mut applied = 0usize;
        for &oi in &order[..n] {
            if live <= target_tris {
                break;
            }
            let from = e_from[oi];
            let to = e_to[oi];
            if stamp[from] == pass_gen || stamp[to] == pass_gen {
                continue;
            }
            if rep_find(&mut rep, from) != from || rep_find(&mut rep, to) != to {
                continue;
            }
            if flips(idx, pos, &mut rep, &head, &next, from, to) {
                continue;
            }
            let Some(died) = apply_structural_collapse(idx, &mut rep, &mut head, &mut tail, &mut next, from, to) else {
                continue;
            };
            let q_from = q[from];
            q[to].add_quadric(&q_from);
            stamp[from] = pass_gen;
            stamp[to] = pass_gen;
            applied += 1;
            live = live.saturating_sub(died);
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
    fn wall_recess_respects_max_shift() {
        let n = 12usize;
        let (_, idx) = dome_grid(n);
        let tris = idx.len() / 3;
        let mut wall = Vec::with_capacity(n * n);
        for v in 0..n * n {
            let x = v % n;
            let y = v / n;
            wall.push(Vec3 {
                x: (x * 2) as f32,
                y: (y * 2) as f32,
                z: if (5..=6).contains(&x) && (5..=6).contains(&y) { -0.3 } else { 0.0 },
            });
        }
        let mut out = vec![0u16; idx.len()];
        let wn = simplify(&idx, &wall, tris / 5, 0.004, &mut out, MAX_SHIFT);
        assert!(wn > 0 && wn < idx.len());
        assert!(out[..wn].iter().any(|&i| wall[i as usize].z < -0.29));
        let un = simplify(&idx, &wall, tris / 5, 0.004, &mut out, f64::MAX);
        let kept: Vec<[u16; 3]> = out[..un].chunks_exact(3)
            .filter(|t| t.iter().any(|&i| wall[i as usize].z < -0.29))
            .map(|t| [t[0], t[1], t[2]])
            .collect();
        assert!(un > 0 && kept.is_empty(), "wn={wn} un={un} kept_tris={kept:?}");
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
