//! Which faces of a mesh have an edge in common, for all its edges at once: what is asked is always the first face in the
//! order of the file, and a corner may have all faces of a file at it.

use super::list::List;
use super::{Budget, Stop};

/// Steps to take one edge of one face to the list of the corner it is kept at, and to tell what was found for it. Each
/// is a step to anywhere in memory.
const EDGE: u64 = 16;

/// The most edges of one corner that are held against each other one by one: more are put in order.
const FEW: usize = 16;

/// Tells `tell(face, edge, other)` for each edge that another face has as well, with the first such face: one that has the
/// edge's two ends at two of its corners. Edge `e` lies between the corners `e` and `e + 1`. An edge with neither end
/// among the `verts` vertices is nobody's.
pub(super) fn meet<F>(
    faces: &List<F>,
    corners: impl Fn(&F) -> [i32; 3],
    verts: usize,
    b: &Budget,
    mut tell: impl FnMut(usize, usize, usize),
) -> Result<(), Stop> {
    // the corner an edge is kept at, and its other end: the same from both sides
    let kept = |ends: (i32, i32)| {
        let there = |v: i32| usize::try_from(v).ok().filter(|v| *v < verts);
        let (low, high) = (ends.0.min(ends.1), ends.0.max(ends.1));
        there(low).map(|v| (v, high)).or_else(|| there(high).map(|v| (v, low)))
    };
    let edges = |f: &F| {
        let [a, b, c] = corners(f);
        [(a, b), (b, c), (c, a)].map(kept)
    };
    let all = faces.all(b)?;
    b.steps(all.len() as u64 * 3 * EDGE)?;
    // where the list of each corner starts, one further on while they are filled
    let mut at = List::filled(verts + 2, 0u32, b)?;
    let at = at.all_mut(b)?;
    let mut total = 0;
    for (v, _) in all.iter().flat_map(edges).flatten() {
        if let Some(n) = at.get_mut(v + 2) {
            *n += 1;
            total += 1;
        }
    }
    let mut sum = 0u32;
    for n in at.iter_mut() {
        sum += *n;
        *n = sum;
    }
    // an edge's other end, and below it the face and which of its three edges it is
    let mut list = List::filled(total, 0u64, b)?;
    let list = list.all_mut(b)?;
    for (i, edge) in all.iter().flat_map(edges).enumerate() {
        let Some((v, end)) = edge else { continue };
        if let Some(next) = at.get_mut(v + 1) {
            if let Some(to) = list.get_mut(*next as usize) {
                *to = u64::from(end as u32) << 32 | i as u64;
            }
            *next += 1;
        }
    }
    let face = |edge: &u64| *edge as u32 as usize / 3;
    let which = |edge: &u64| *edge as u32 as usize % 3;
    for ends in at.windows(2) {
        let &[from, to] = ends else { continue };
        let Some(here) = list.get_mut(from as usize..to as usize).filter(|h| h.len() > 1) else { continue };
        let n = here.len() as u64;
        if here.len() <= FEW {
            b.steps(n * n / 2)?;
            for x in here.iter() {
                if let Some(y) = here.iter().find(|y| **y >> 32 == *x >> 32 && face(y) != face(x)) {
                    tell(face(x), which(x), face(y));
                }
            }
            continue;
        }
        b.steps(n * u64::from(n.ilog2()) * 2)?;
        here.sort_unstable();
        for same in here.chunk_by(|x, y| x >> 32 == y >> 32) {
            let Some(first) = same.first().map(face) else { continue };
            let Some(second) = same.iter().map(face).find(|f| *f != first) else { continue };
            for x in same {
                tell(face(x), which(x), if face(x) == first { second } else { first });
            }
        }
    }
    Ok(())
}
