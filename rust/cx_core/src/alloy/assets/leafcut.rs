//! Distance levels for leaf-card foliage.
//!
//! A tree crown is authored as many small separate cards, which the edge-collapse simplifier
//! (`simplify`) cannot thin: a card has no interior edge to collapse. This module cuts such a mesh by
//! keeping a share of its WHOLE cards, evenly spread through the crown and nested level in level,
//! and reports how much opacity each kept card owes for the ones it stands for.

use alloc::vec;
use alloc::vec::Vec;

use super::simplify::Vec3;

/// Triangles under which a mesh is drawn whole at every distance (`MeshLod.MinTris`).
pub const MIN_TRIS: usize = 48;
/// A connected piece of at most this many triangles is a leaf card -- a quad, a two-sided quad, a crossed
/// pair -- and a larger one is kept whole: a hedge's segments or a trunk are no cards, and a gap in them shows.
pub const CARD_TRIS: usize = 8;
/// A mesh is leaf-card soup when it holds at least this many cards...
pub const MIN_CARDS: usize = 12;
/// ...and they carry at least this share of its triangles, in quarters.
pub const CARD_SHARE_QUARTERS: usize = 3;
/// The share of the cards each level keeps.
pub const KEEP1: f64 = 0.5;
pub const KEEP2: f64 = 0.3;
/// A level has to retire this share of the triangles to be kept (`MeshLod.MinSaving`).
pub const MIN_SAVING: f64 = 0.10;
/// The opacity gain is stored in eighths; the high bit marks a leaf-card level.
pub const GAIN_STEPS: f64 = 8.0;
pub const GAIN_FLAG: u8 = 0x80;
pub const GAIN_MAX_CODE: u8 = 0x7f;
const MAX_VERTS: usize = 1 << 16;
const MAX_CORNERS: usize = 1 << 18;

/// The mesh's connected pieces, joined through shared vertices and through vertices at one position.
struct Pieces {
    /// Piece of each triangle.
    of_tri: Vec<u32>,
    /// Triangle count of each piece.
    tris: Vec<u32>,
}

fn root(parent: &mut [u32], mut v: u32) -> u32 {
    while parent[v as usize] != v {
        let up = parent[parent[v as usize] as usize];
        parent[v as usize] = up;
        v = up;
    }
    v
}

fn join(parent: &mut [u32], a: u32, b: u32) {
    let ra = root(parent, a);
    let rb = root(parent, b);
    if ra != rb {
        parent[rb as usize] = ra;
    }
}

fn pos_key(p: &Vec3) -> (u32, u32, u32) {
    // the two zeros weld; a NaN keeps its own bits and welds with nothing useful, which is harmless. No sum makes a 0
    // of -0 here: one with a NaN may come out with other bits each time, and the sort must not see that
    let bits = |x: f32| if x == 0.0 { 0 } else { x.to_bits() };
    (bits(p.x), bits(p.y), bits(p.z))
}

fn pieces(idx: &[u16], pos: &[Vec3]) -> Option<Pieces> {
    let n = idx.len();
    if n < 3 || !n.is_multiple_of(3) || n > MAX_CORNERS || pos.is_empty() || pos.len() > MAX_VERTS {
        return None;
    }
    if idx.iter().any(|&i| (i as usize) >= pos.len()) {
        return None;
    }
    let mut parent: Vec<u32> = (0..pos.len() as u32).collect();
    let mut order: Vec<u32> = (0..pos.len() as u32).collect();
    order.sort_unstable_by_key(|&v| pos_key(&pos[v as usize]));
    for w in order.windows(2) {
        if pos_key(&pos[w[0] as usize]) == pos_key(&pos[w[1] as usize]) {
            join(&mut parent, w[0], w[1]);
        }
    }
    for t in idx.chunks_exact(3) {
        join(&mut parent, t[0] as u32, t[1] as u32);
        join(&mut parent, t[0] as u32, t[2] as u32);
    }
    let mut piece_of_root = vec![u32::MAX; pos.len()];
    let mut of_tri = Vec::with_capacity(n / 3);
    let mut tris: Vec<u32> = Vec::new();
    for t in idx.chunks_exact(3) {
        let r = root(&mut parent, t[0] as u32) as usize;
        if piece_of_root[r] == u32::MAX {
            piece_of_root[r] = tris.len() as u32;
            tris.push(0);
        }
        let p = piece_of_root[r];
        tris[p as usize] += 1;
        of_tri.push(p);
    }
    Some(Pieces { of_tri, tris })
}

fn is_card(p: &Pieces, piece: u32) -> bool {
    p.tris[piece as usize] as usize <= CARD_TRIS
}

fn soup(p: &Pieces) -> bool {
    let total = p.of_tri.len();
    if total < MIN_TRIS {
        return false;
    }
    let mut cards = 0usize;
    let mut card_tris = 0usize;
    for &t in &p.tris {
        if t as usize <= CARD_TRIS {
            cards += 1;
            card_tris += t as usize;
        }
    }
    cards >= MIN_CARDS && card_tris * 4 >= total * CARD_SHARE_QUARTERS
}

/// Is this mesh leaf-card soup: many small separate pieces carrying most of its triangles?
pub fn is_card_soup(idx: &[u16], pos: &[Vec3]) -> bool {
    match pieces(idx, pos) {
        Some(p) => soup(&p),
        None => false,
    }
}

fn spread(v: u32) -> u64 {
    let mut x = (v & 0x3ff) as u64;
    x = (x | (x << 16)) & 0x0300_00ff;
    x = (x | (x << 8)) & 0x0300_f00f;
    x = (x | (x << 4)) & 0x030c_30c3;
    x = (x | (x << 2)) & 0x0924_9249;
    x
}

fn cell(v: f64, lo: f64, span: f64) -> u32 {
    if !(span > 0.0) || !v.is_finite() {
        return 0;
    }
    let q = (v - lo) / span * 1023.0;
    if q <= 0.0 {
        0
    } else if q >= 1023.0 {
        1023
    } else {
        q as u32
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

fn tri_area(pos: &[Vec3], t: &[u16]) -> f64 {
    let a = &pos[t[0] as usize];
    let b = &pos[t[1] as usize];
    let c = &pos[t[2] as usize];
    let (ux, uy, uz) = ((b.x - a.x) as f64, (b.y - a.y) as f64, (b.z - a.z) as f64);
    let (vx, vy, vz) = ((c.x - a.x) as f64, (c.y - a.y) as f64, (c.z - a.z) as f64);
    let (nx, ny, nz) = (uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx);
    let s = nx * nx + ny * ny + nz * nz;
    if s.is_finite() && s > 0.0 {
        0.5 * sqrt_f64(s)
    } else {
        0.0
    }
}

/// Each card's place in the keep order, in [0, 1): a level keeps the cards under its share, so a
/// smaller share keeps a subset of a larger one's, and neighbours in space land far apart in the order.
fn card_ranks(idx: &[u16], pos: &[Vec3], p: &Pieces) -> Vec<f64> {
    let np = p.tris.len();
    let mut sum = vec![(0.0f64, 0.0f64, 0.0f64); np];
    let (mut lo, mut hi) = ((f64::MAX, f64::MAX, f64::MAX), (f64::MIN, f64::MIN, f64::MIN));
    for (ti, t) in idx.chunks_exact(3).enumerate() {
        let s = &mut sum[p.of_tri[ti] as usize];
        for &i in t {
            let v = &pos[i as usize];
            let (x, y, z) = (v.x as f64, v.y as f64, v.z as f64);
            if !(x.is_finite() && y.is_finite() && z.is_finite()) {
                continue;
            }
            s.0 += x;
            s.1 += y;
            s.2 += z;
            lo = (lo.0.min(x), lo.1.min(y), lo.2.min(z));
            hi = (hi.0.max(x), hi.1.max(y), hi.2.max(z));
        }
    }
    let mut cards: Vec<(u64, u32)> = Vec::new();
    for piece in 0..np as u32 {
        if !is_card(p, piece) {
            continue;
        }
        let n = (p.tris[piece as usize] * 3) as f64;
        let c = sum[piece as usize];
        let key = spread(cell(c.0 / n, lo.0, hi.0 - lo.0))
            | spread(cell(c.1 / n, lo.1, hi.1 - lo.1)) << 1
            | spread(cell(c.2 / n, lo.2, hi.2 - lo.2)) << 2;
        cards.push((key, piece));
    }
    cards.sort_unstable();
    let mut rank = vec![0.0f64; np];
    for (j, &(_, piece)) in cards.iter().enumerate() {
        let r = (j as f64 + 0.5) * 0.618_033_988_749_894_9;
        rank[piece as usize] = r - (r as u64) as f64;
    }
    rank
}

fn write_level(idx: &[u16], p: &Pieces, rank: &[f64], keep: f64, out: &mut [u16]) -> usize {
    let mut n = 0usize;
    for (ti, t) in idx.chunks_exact(3).enumerate() {
        let piece = p.of_tri[ti];
        if is_card(p, piece) && rank[piece as usize] >= keep {
            continue;
        }
        out[n..n + 3].copy_from_slice(t);
        n += 3;
    }
    n
}

/// Cut a leaf-card mesh's two distance levels into `out1` and `out2` (each at least `idx.len()` long):
/// whole cards of the base run, in the base run's order. Returns the two index counts; `(0, 0)` for a
/// mesh that is not leaf-card soup, and 0 for a level that would not save enough.
pub fn cut(idx: &[u16], pos: &[Vec3], out1: &mut [u16], out2: &mut [u16]) -> (usize, usize) {
    if out1.len() < idx.len() || out2.len() < idx.len() {
        return (0, 0);
    }
    let Some(p) = pieces(idx, pos) else {
        return (0, 0);
    };
    if !soup(&p) {
        return (0, 0);
    }
    let rank = card_ranks(idx, pos, &p);
    let max_keep = (idx.len() as f64 * (1.0 - MIN_SAVING)) as usize;
    let mut n1 = write_level(idx, &p, &rank, KEEP1, out1);
    if n1 == 0 || n1 > max_keep {
        n1 = 0;
    }
    let mut n2 = write_level(idx, &p, &rank, KEEP2, out2);
    if n2 == 0 || n2 > max_keep || (n1 > 0 && n2 >= n1) {
        n2 = 0;
    }
    (n1, n2)
}

fn tri_key(t: &[u16]) -> u64 {
    // the triangle whichever corner a later reorder starts it at; a flipped one is a different triangle
    let (a, b, c) = (t[0] as u64, t[1] as u64, t[2] as u64);
    let (a, b, c) = if a <= b && a <= c {
        (a, b, c)
    } else if b <= a && b <= c {
        (b, c, a)
    } else {
        (c, a, b)
    };
    a << 32 | b << 16 | c
}

/// What a level owes in opacity: 0 when `run` is not a leaf-card level of `idx` (the mesh is not soup,
/// or the run holds a triangle the base run does not, or it kept every card), else `GAIN_FLAG` over the
/// cards' area divided by the kept cards' area, in eighths.
pub fn gain(idx: &[u16], run: &[u16], pos: &[Vec3]) -> u8 {
    if run.len() < 3 || !run.len().is_multiple_of(3) || run.len() >= idx.len() {
        return 0;
    }
    let Some(p) = pieces(idx, pos) else {
        return 0;
    };
    if !soup(&p) || run.iter().any(|&i| (i as usize) >= pos.len()) {
        return 0;
    }
    let mut base: Vec<(u64, u32)> = idx.chunks_exact(3).enumerate().map(|(ti, t)| (tri_key(t), ti as u32)).collect();
    base.sort_unstable();
    let mut all = 0.0f64;
    for (ti, t) in idx.chunks_exact(3).enumerate() {
        if is_card(&p, p.of_tri[ti]) {
            all += tri_area(pos, t);
        }
    }
    let mut kept = 0.0f64;
    for t in run.chunks_exact(3) {
        let k = tri_key(t);
        let at = base.partition_point(|e| e.0 < k);
        if at >= base.len() || base[at].0 != k {
            return 0;
        }
        if is_card(&p, p.of_tri[base[at].1 as usize]) {
            kept += tri_area(pos, t);
        }
    }
    if !(kept > 0.0) || !(all > kept * 1.05) {
        return 0;
    }
    let code = all / kept * GAIN_STEPS + 0.5;
    let code = if code >= GAIN_MAX_CODE as f64 { GAIN_MAX_CODE } else { code as u8 };
    GAIN_FLAG | code
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crown(cards: usize) -> (Vec<u16>, Vec<Vec3>) {
        let mut idx = Vec::new();
        let mut pos = Vec::new();
        for c in 0..cards {
            let at = Vec3 { x: (c % 6) as f32 * 0.7, y: (c / 6 % 5) as f32 * 0.8, z: (c / 30) as f32 * 0.9 + (c % 7) as f32 * 0.04 };
            let v = pos.len() as u16;
            pos.push(at);
            pos.push(Vec3 { x: at.x + 0.5, y: at.y, z: at.z + 0.1 });
            pos.push(Vec3 { x: at.x, y: at.y + 0.5, z: at.z + 0.1 });
            pos.push(Vec3 { x: at.x + 0.5, y: at.y + 0.5, z: at.z + 0.2 });
            idx.extend_from_slice(&[v, v + 1, v + 2, v + 1, v + 3, v + 2]);
        }
        (idx, pos)
    }

    fn grid(side: usize) -> (Vec<u16>, Vec<Vec3>) {
        let mut idx = Vec::new();
        let mut pos = Vec::new();
        for y in 0..=side {
            for x in 0..=side {
                pos.push(Vec3 { x: x as f32, y: y as f32, z: 0.0 });
            }
        }
        let w = (side + 1) as u16;
        for y in 0..side as u16 {
            for x in 0..side as u16 {
                let v = y * w + x;
                idx.extend_from_slice(&[v, v + 1, v + w, v + 1, v + w + 1, v + w]);
            }
        }
        (idx, pos)
    }

    #[test]
    fn a_crown_is_soup_and_a_sheet_is_not() {
        let (ci, cp) = crown(150);
        let (gi, gp) = grid(10);
        assert!(is_card_soup(&ci, &cp));
        assert!(!is_card_soup(&gi, &gp));
        let (si, sp) = crown(10);
        assert!(!is_card_soup(&si, &sp), "ten cards are under the triangle floor");
    }

    #[test]
    fn levels_keep_whole_cards_nested() {
        let (idx, pos) = crown(150);
        let mut o1 = vec![0u16; idx.len()];
        let mut o2 = vec![0u16; idx.len()];
        let (n1, n2) = cut(&idx, &pos, &mut o1, &mut o2);
        assert!(n1 > 0 && n2 > 0 && n2 < n1 && n1 < idx.len());
        assert!((n1 as f64 / idx.len() as f64 - KEEP1).abs() < 0.04, "{n1}");
        assert!((n2 as f64 / idx.len() as f64 - KEEP2).abs() < 0.04, "{n2}");
        let cards = |run: &[u16]| -> Vec<u16> { run.chunks_exact(6).map(|q| q[0] / 4).collect() };
        // whole cards: both triangles of a quad, in the base order
        for q in o1[..n1].chunks_exact(6).chain(o2[..n2].chunks_exact(6)) {
            let v = q[0];
            assert_eq!(q, &[v, v + 1, v + 2, v + 1, v + 3, v + 2]);
        }
        let c1 = cards(&o1[..n1]);
        for c in cards(&o2[..n2]) {
            assert!(c1.contains(&c), "card {c} is in the far level and not in the near one");
        }
    }

    #[test]
    fn cards_split_at_a_seam_still_drop_whole() {
        // a charted mesh: each triangle of a quad on vertices of its own, welded only by position
        let (idx, pos) = crown(150);
        let mut si = Vec::new();
        let mut sp = Vec::new();
        for t in idx.chunks_exact(3) {
            for &i in t {
                si.push(sp.len() as u16);
                sp.push(pos[i as usize]);
            }
        }
        let mut o1 = vec![0u16; si.len()];
        let mut o2 = vec![0u16; si.len()];
        let (n1, n2) = cut(&si, &sp, &mut o1, &mut o2);
        assert!(n1 > 0 && n2 > 0);
        assert_eq!(n1 % 6, 0);
        for q in o1[..n1].chunks_exact(6) {
            assert_eq!(q[3], q[0] + 3, "half a card was kept");
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "half a minute of safe code around a square root, which the others take too")]
    fn the_gain_is_the_area_the_kept_cards_stand_for() {
        let (idx, pos) = crown(150);
        let mut o1 = vec![0u16; idx.len()];
        let mut o2 = vec![0u16; idx.len()];
        let (n1, n2) = cut(&idx, &pos, &mut o1, &mut o2);
        let g1 = gain(&idx, &o1[..n1], &pos);
        let g2 = gain(&idx, &o2[..n2], &pos);
        assert_eq!(g1 & GAIN_FLAG, GAIN_FLAG);
        assert_eq!((g1 & GAIN_MAX_CODE) as usize, (idx.len() as f64 / n1 as f64 * GAIN_STEPS).round() as usize);
        assert_eq!((g2 & GAIN_MAX_CODE) as usize, (idx.len() as f64 / n2 as f64 * GAIN_STEPS).round() as usize);
        // a reordered, rotated run is the same level
        let mut turned: Vec<u16> = o2[..n2].chunks_exact(3).rev().flat_map(|t| [t[1], t[2], t[0]]).collect();
        assert_eq!(gain(&idx, &turned, &pos), g2);
        // a triangle the base run does not hold makes it some other kind of level
        turned[0] = turned[0].wrapping_add(4);
        assert_eq!(gain(&idx, &turned, &pos), 0);
        assert_eq!(gain(&idx, &idx, &pos), 0);
        let (gi, gp) = grid(10);
        assert_eq!(gain(&gi, &gi[..60], &gp), 0);
    }

    #[test]
    fn a_trunk_in_the_mesh_is_kept_whole() {
        let (mut idx, mut pos) = crown(150);
        let (gi, gp) = grid(4);
        let base = pos.len() as u16;
        pos.extend(gp.iter().map(|p| Vec3 { x: p.x + 50.0, y: p.y, z: p.z }));
        idx.extend(gi.iter().map(|i| i + base));
        let mut o1 = vec![0u16; idx.len()];
        let mut o2 = vec![0u16; idx.len()];
        let (_, n2) = cut(&idx, &pos, &mut o1, &mut o2);
        assert!(n2 > 0);
        assert_eq!(o2[..n2].iter().filter(|&&i| i >= base).count(), gi.len());
    }

    #[test]
    fn bad_input_cuts_nothing() {
        let (idx, pos) = crown(150);
        let mut o1 = vec![0u16; idx.len()];
        let mut o2 = vec![0u16; idx.len()];
        assert_eq!(cut(&idx[..idx.len() - 1], &pos, &mut o1, &mut o2), (0, 0));
        assert_eq!(cut(&idx, &pos[..8], &mut o1, &mut o2), (0, 0));
        assert_eq!(cut(&idx, &pos, &mut o1[..6], &mut o2), (0, 0));
        assert_eq!(gain(&idx, &[0, 1, 60000], &pos), 0);
        let nan: Vec<Vec3> = pos.iter().map(|_| Vec3 { x: f32::NAN, y: 0.0, z: 0.0 }).collect();
        let _ = cut(&idx, &nan, &mut o1, &mut o2);
        let _ = gain(&idx, &idx[..60], &nan);
    }
}
