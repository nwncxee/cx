//! Which faces of a large mesh may lie in a box, without a look at each of them.
//!
//! A search for walls asks that of every mesh around a cloth, and asks the same meshes again for the next cloth and the next search. So the box of
//! each face is kept in six bytes, rounded outwards to one of 256 steps along each side of the mesh, and many of them are compared at once. What comes
//! through is few, in the order the mesh has its faces in, and the caller looks at the face itself: a sieve lets through too much and never too little.
//!
//! C# numbers what a mesh says of itself ([`super::walls::Shape::stamp`]) and never gives a number twice. A sieve is found by that number alone, so
//! the one of a mesh that is gone or has other faces now is not found again, and is thrown out in its turn.

use alloc::vec::Vec;

use super::near::touch;
use super::walls::Face;
use crate::alloy::db::skins::{least, most};
use crate::alloy::db::transforms::V3;

/// A mesh of fewer faces is looked through as fast as its sieve.
pub const WORTH: usize = 128;
/// How many sieves are kept, and of how many faces together (six bytes each).
const KEPT: usize = 64;
const ALL_FACES: usize = 1 << 20;
const LOT: usize = 64;

/// The boxes of so many faces side by side, by axis.
#[derive(Clone, Copy, Debug)]
struct Lot {
    lo: [[u8; LOT]; 3],
    hi: [[u8; LOT]; 3],
}

/// The steps that a mesh is measured in.
#[derive(Clone, Copy, Debug, Default)]
struct Steps {
    from: V3,
    each: V3,
}

impl Steps {
    /// Along a side that has no length, or none that is a number, all is in one step.
    fn of(lo: V3, hi: V3) -> Self {
        let each = core::array::from_fn(|k| {
            let s = 256.0 / (hi[k] - lo[k]);
            if s.is_finite() && s > 0.0 && lo[k].is_finite() { s } else { 0.0 }
        });
        Self { from: lo, each }
    }

    /// The step that `v` is in along side `k`, the first or the last for what is outside. What is larger is never in an earlier step.
    #[inline(always)]
    fn at(&self, v: f32, k: usize) -> u8 {
        let s = (v - self.from[k]) * self.each[k];
        // (what is no number is in the first)
        let s = if s > 0.0 { s } else { 0.0 };
        let s = if s < 255.0 { s } else { 255.0 };
        // (so large a number has its whole part in its lowest bits, and many go at once this way)
        (s + 8_388_608.0).to_bits() as u8
    }

    fn all(&self, v: V3) -> [u8; 3] {
        [0, 1, 2].map(|k| self.at(v[k], k))
    }
}

#[derive(Debug, Default)]
struct Sieve {
    stamp: u64,
    steps: Steps,
    lots: Vec<Lot>,
}

/// The corners of a face, none when it names a vertex that there is not.
#[inline(always)]
pub fn corners(f: &Face, places: &[V3]) -> Option<[V3; 3]> {
    let [a, b, c] = f.v.map(|v| usize::try_from(v).ok().and_then(|v| places.get(v)).copied());
    Some([a?, b?, c?])
}

#[inline(always)]
pub fn box_of([a, b, c]: [V3; 3]) -> (V3, V3) {
    (least(a, least(b, c)), most(a, most(b, c)))
}

impl Sieve {
    /// Made in the first walk over the faces, in which those that touch the box from `lo` to `hi` go to `each`.
    fn new(stamp: u64, faces: &[Face], places: &[V3], mesh: (V3, V3), (lo, hi): (V3, V3), each: &mut impl FnMut(usize) -> bool) -> Self {
        let steps = Steps::of(mesh.0, mesh.1);
        let mut more = true;
        let lots = faces.chunks(LOT).enumerate().map(|(n, some)| {
            // (a face that is none is nowhere)
            let (mut least, mut most) = ([[f32::INFINITY; LOT]; 3], [[f32::NEG_INFINITY; LOT]; 3]);
            for (i, f) in some.iter().enumerate() {
                let Some(at) = corners(f, places) else { continue };
                let (from, to) = box_of(at);
                if more && touch(from, to, lo, hi) {
                    more = each(n * LOT + i);
                }
                for k in 0..3 {
                    (least[k][i], most[k][i]) = (from[k], to[k]);
                }
            }
            let side = |of: &[[f32; LOT]; 3]| [0, 1, 2].map(|k| of[k].map(|v| steps.at(v, k)));
            Lot { lo: side(&least), hi: side(&most) }
        });
        Self { stamp, steps, lots: lots.collect() }
    }

    /// Goes through the faces whose boxes may touch the box from `lo` to `hi`, for as long as `each` says so. Some may be past the last there is.
    fn through(&self, lo: V3, hi: V3, each: &mut impl FnMut(usize) -> bool) {
        let (lo, hi) = (self.steps.all(lo), self.steps.all(hi));
        for (n, lot) in self.lots.iter().enumerate() {
            let mut met = [1u8; LOT];
            for k in 0..3 {
                for ((met, &from), &to) in met.iter_mut().zip(&lot.lo[k]).zip(&lot.hi[k]) {
                    *met &= u8::from(from <= hi[k]) & u8::from(to >= lo[k]);
                }
            }
            let mut left = bits(&met);
            while left != 0 {
                if !each(n * LOT + left.trailing_zeros() as usize) {
                    return;
                }
                left &= left - 1;
            }
        }
    }
}

/// A bit for each byte, which are 0 or 1, from the lowest on.
#[inline(always)]
fn bits(of: &[u8; LOT]) -> u64 {
    // (the factor takes the lowest bit of each of eight bytes to its place in the highest byte)
    of.as_chunks::<8>().0.iter().enumerate().fold(0, |all, (k, &eight)| all | (u64::from_le_bytes(eight).wrapping_mul(0x0102_0408_1020_4080) >> 56) << (8 * k))
}

#[derive(Debug, Default)]
pub struct Sieves {
    all: Vec<Sieve>,
    /// Whose turn it is to go.
    next: usize,
    /// Lots in all of them.
    lots: usize,
}

impl Sieves {
    /// Goes through the faces of a mesh that may touch the box from `lo` to `hi`, in their order, for as long as `each` says so. `stamp` is the mesh's, 0
    /// when it has none; `mesh` is the box it says it lies in.
    pub fn through(&mut self, stamp: u64, faces: &[Face], places: &[V3], mesh: (V3, V3), (lo, hi): (V3, V3), mut each: impl FnMut(usize) -> bool) {
        if stamp == 0 || faces.len() < WORTH || faces.len() > ALL_FACES {
            let _ = (0..faces.len()).all(each);
            return;
        }
        match self.all.iter().find(|s| s.stamp == stamp) {
            Some(known) => known.through(lo, hi, &mut each),
            None => self.keep(Sieve::new(stamp, faces, places, mesh, (lo, hi), &mut each)),
        }
    }

    /// The oldest make room for the new one.
    fn keep(&mut self, new: Sieve) {
        self.lots += new.lots.len();
        if self.all.len() < KEPT && self.lots * LOT <= ALL_FACES {
            self.all.push(new);
            return;
        }
        let at = self.next % self.all.len();
        self.lots -= self.all[at].lots.len();
        self.all[at] = new;
        // (the others in their turn, until there is room)
        let mut next = at;
        loop {
            next = (next + 1) % self.all.len();
            if self.lots * LOT <= ALL_FACES || next == at {
                break;
            }
            self.lots -= self.all[next].lots.len();
            self.all[next] = Sieve::default();
        }
        self.next = (at + 1) % self.all.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dice(u32);

    impl Dice {
        fn roll(&mut self, n: u32) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0 % n
        }

        fn place(&mut self, wide: f32) -> V3 {
            [0; 3].map(|_| (self.roll(4001) as f32 / 2000.0 - 1.0) * wide)
        }
    }

    fn face(v: [i32; 3]) -> Face {
        Face { v, rest: [0; 9] }
    }

    /// Small faces in no order, and the box they are in.
    fn mesh(d: &mut Dice, n: usize) -> (Vec<Face>, Vec<V3>, (V3, V3)) {
        let mut places = Vec::new();
        for _ in 0..n {
            let at = d.place(10.0);
            places.extend((0..3).map(|_| {
                let by = d.place(0.5);
                [0, 1, 2].map(|k| at[k] + by[k])
            }));
        }
        let all = places.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), &p| (least(lo, p), most(hi, p)));
        ((0..n as i32).map(|k| face([3 * k, 3 * k + 1, 3 * k + 2])).collect(), places, all)
    }

    /// The faces that touch the box, by a look at each of them, and by those that came through.
    fn both(s: &mut Sieves, stamp: u64, faces: &[Face], places: &[V3], all: (V3, V3), at: (V3, V3)) -> (Vec<usize>, Vec<usize>, usize) {
        let touches = |f: usize| faces.get(f).and_then(|f| corners(f, places)).is_some_and(|c| touch(box_of(c).0, box_of(c).1, at.0, at.1));
        let mut through = Vec::new();
        s.through(stamp, faces, places, all, at, |f| {
            through.push(f);
            true
        });
        let n = through.len();
        through.retain(|&f| touches(f));
        ((0..faces.len()).filter(|&f| touches(f)).collect(), through, n)
    }

    const ROUNDS: usize = if cfg!(miri) { 3 } else { 400 };
    const MANY: usize = if cfg!(miri) { 140 } else { 1000 };

    #[test]
    fn nothing_that_touches_is_held_back() {
        let mut d = Dice(0x2545_f491);
        let mut s = Sieves::default();
        let (faces, places, all) = mesh(&mut d, MANY);
        let (mut met, mut seen) = (0, 0);
        for _ in 0..ROUNDS {
            let (at, r) = (d.place(12.0), d.roll(300) as f32 * 0.01);
            let (want, got, n) = both(&mut s, 7, &faces, &places, all, (at.map(|v| v - r), at.map(|v| v + r)));
            assert_eq!(want, got, "the same, in the order of the mesh");
            (met, seen) = (met + want.len(), seen + n);
        }
        assert!(met > 0 && (cfg!(miri) || seen < met * 2), "{seen} came through for {met}");
        assert_eq!(s.all.len(), 1, "it is made once");
    }

    /// Edges on the very steps, boxes that lie about their mesh, and numbers that are none.
    #[test]
    fn what_is_odd_about_a_mesh_hides_no_face() {
        let mut d = Dice(0x9e37_79b9);
        let odd = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -f32::NAN, f32::MAX, f32::MIN, -0.0];
        let (faces, mut places, all) = mesh(&mut d, MANY);
        for (k, &v) in odd.iter().enumerate() {
            places[k * 7 + 1][k % 3] = v;
        }
        let mut faces = faces;
        (faces[50].v[1], faces[51].v[2]) = (-1, i32::MAX);
        let flat = ([-10.0, -10.0, 1.0], [10.0, 10.0, 1.0]);
        let boxes = [all, flat, ([0.0; 3], [0.0; 3]), ([1.0; 3], [-1.0; 3]), ([f32::NAN; 3], [f32::NAN; 3]), ([f32::MIN; 3], [f32::MAX; 3]), ([f32::NEG_INFINITY; 3], [1.0; 3]), ([-0.1; 3], [0.1; 3])];
        let mut s = Sieves::default();
        for (k, &of) in boxes.iter().enumerate() {
            for round in 0..ROUNDS / 8 + 1 {
                let (mut lo, mut hi) = (d.place(12.0), d.place(12.0));
                (lo, hi) = (least(lo, hi), most(lo, hi));
                if round % 5 == 1 {
                    hi[round % 3] = odd[round % 7];
                }
                let (want, got, _) = both(&mut s, 1 + k as u64, &faces, &places, of, (lo, hi));
                assert_eq!(want, got, "a mesh that says it lies in {of:?}");
            }
        }
    }

    #[test]
    fn a_number_is_one_mesh_and_none_is_looked_through() {
        let mut d = Dice(77);
        let (mut s, here) = (Sieves::default(), ([-3.0; 3], [3.0; 3]));
        let (one, other) = (mesh(&mut d, WORTH), mesh(&mut d, WORTH));
        for (stamp, m) in [(1, &one), (2, &other), (1, &one), (0, &one), (0, &other)] {
            let (want, got, n) = both(&mut s, stamp, &m.0, &m.1, m.2, here);
            assert_eq!(want, got);
            assert!(stamp != 0 || n == WORTH);
        }
        assert_eq!(s.all.len(), 2);
        assert_eq!(both(&mut s, 3, &one.0[1..], &one.1, one.2, here).2, WORTH - 1);
        assert_eq!(s.all.len(), 2, "a small one is looked through");
        let mut n = 0;
        s.through(1, &one.0, &one.1, one.2, ([-99.0; 3], [99.0; 3]), |_| {
            n += 1;
            n < 5
        });
        assert_eq!(n, 5, "it ends when it is told to");
        let (mut s, mut n) = (Sieves::default(), 0);
        s.through(1, &one.0, &one.1, one.2, ([-99.0; 3], [99.0; 3]), |_| {
            n += 1;
            n < 5
        });
        assert_eq!(n, 5, "the first time as well");
        let (want, got, _) = both(&mut s, 1, &one.0, &one.1, one.2, here);
        assert_eq!(want, got, "and it knows all of it all the same");
    }

    #[test]
    fn what_is_kept_does_not_grow() {
        let (mut d, mut s) = (Dice(5), Sieves::default());
        let (faces, places, all) = mesh(&mut d, WORTH);
        for stamp in 1..=if cfg!(miri) { 70 } else { 300 } {
            s.through(stamp, &faces, &places, all, ([0.0; 3], [1.0; 3]), |_| true);
            assert!(s.all.len() <= KEPT && s.all.iter().any(|a| a.stamp == stamp));
            assert_eq!(s.lots, s.all.iter().map(|a| a.lots.len()).sum());
        }
        if cfg!(miri) {
            return;
        }
        // one that is as large as all may be together, and one that is larger
        let large: Vec<Face> = (0..ALL_FACES).map(|k| faces[k % WORTH]).collect();
        s.through(1000, &large, &places, all, ([0.0; 3], [1.0; 3]), |_| true);
        assert_eq!((s.lots * LOT, s.all.iter().filter(|a| !a.lots.is_empty()).count()), (ALL_FACES, 1), "the others made room");
        s.through(1001, &faces, &places, all, ([0.0; 3], [1.0; 3]), |_| true);
        assert!(s.lots * LOT <= ALL_FACES);
        let larger: Vec<Face> = large.iter().copied().chain([faces[0]]).collect();
        let mut n = 0;
        s.through(1002, &larger, &places, all, ([0.0; 3], [1.0; 3]), |_| {
            n += 1;
            true
        });
        assert!(n == larger.len() && s.all.iter().all(|a| a.stamp != 1002));
    }
}
