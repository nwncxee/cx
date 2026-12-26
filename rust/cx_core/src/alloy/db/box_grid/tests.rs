use super::*;
use crate::math::floor_f32;
use alloc::collections::BTreeMap;

const ALL: Plane = Plane { normal: [0.0, 0.0, 1.0], offset: f32::INFINITY };

fn frustum(first: &[([f32; 3], f32)]) -> [Plane; 6] {
    let mut all = [ALL; 6];
    for (to, (normal, offset)) in all.iter_mut().zip(first) {
        *to = Plane { normal: *normal, offset: *offset };
    }
    all
}

/// The grid as lists: a cell is the ids filed in it, the last one first, and the box of all since it was empty.
#[derive(Default)]
struct Model {
    cells: BTreeMap<(i64, i64), (Vec<i32>, Bounds)>,
    at: BTreeMap<i32, (i64, i64)>,
    unboxed: Vec<i32>,
    movers: Vec<i32>,
    refused: i32,
}

const CAP: i32 = 40;

impl Model {
    fn remove(&mut self, id: i32) {
        if let Some(c) = self.at.remove(&id) {
            let ids = &mut self.cells.get_mut(&c).unwrap().0;
            ids.retain(|i| *i != id);
            if ids.is_empty() {
                self.cells.remove(&c);
            }
        }
        for list in [&mut self.unboxed, &mut self.movers] {
            if let Some(k) = list.iter().position(|i| *i == id) {
                list.swap_remove(k);
            }
        }
    }

    fn always(&mut self, id: i32, mover: bool) {
        if !(0..CAP).contains(&id) {
            self.refused += 1;
            return;
        }
        let list = if mover { &self.movers } else { &self.unboxed };
        if !list.contains(&id) {
            self.remove(id);
            (if mover { &mut self.movers } else { &mut self.unboxed }).push(id);
        }
    }

    fn file(&mut self, id: i32, place: (f32, f32), b: Bounds) {
        if !(0..CAP).contains(&id) {
            self.refused += 1;
            return;
        }
        let of = |v: f32| (f64::from(v) / 10.0).floor().rem_euclid(64.0) as i64;
        let c = (of(place.1), of(place.0));
        if self.at.get(&id) != Some(&c) {
            self.remove(id);
            self.at.insert(id, c);
            self.cells.entry(c).or_insert((Vec::new(), b)).0.insert(0, id);
        }
        let u = &mut self.cells.get_mut(&c).unwrap().1;
        for k in 0..3 {
            u.min[k] = u.min[k].min(b.min[k]);
            u.max[k] = u.max[k].max(b.max[k]);
        }
    }

    /// Some corner of the grown box lies inside every plane by itself, which is what the grid is to answer on.
    fn sees(planes: &[Plane; 6], b: &Bounds, slack: f32) -> bool {
        planes.iter().all(|p| {
            (0..8).any(|c| {
                let at = |k: usize| if c >> k & 1 == 1 { b.max[k] + slack } else { b.min[k] - slack };
                p.normal[0] * at(0) + p.normal[1] * at(1) + p.normal[2] * at(2) + p.offset >= 0.0
            })
        })
    }

    fn query(&self, planes: &[Plane; 6], slack: f32, room: usize) -> Vec<i32> {
        let mut all: Vec<i32> = self.unboxed.iter().chain(&self.movers).copied().collect();
        for (ids, b) in self.cells.values() {
            if Self::sees(planes, b, slack) {
                all.extend(ids);
            }
        }
        all.truncate(room);
        all
    }
}

#[test]
fn a_long_session_answers_as_lists_do() {
    const STEPS: usize = if cfg!(miri) { 150 } else { 1_000_000 };
    let every = if cfg!(miri) { 30 } else { 97 };
    let mut seed = 9u32;
    let mut dice = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) % n
    };
    let (mut g, mut m) = (BoxGrid::new(CAP as usize, true), Model::default());
    let mut into = [0; CAP as usize + 2];
    for step in 0..STEPS {
        let id = dice(CAP as u32 + 2) as i32 - 1;
        // whole eighths, so that no sum here is rounded
        let at = [dice(8000) as f32 / 8.0 - 400.0, dice(300) as f32 / 8.0 - 20.0, dice(40) as f32 / 8.0];
        let r = dice(24) as f32 / 8.0;
        let ball = Bounds { min: at.map(|v| v - r), max: at.map(|v| v + r) };
        match dice(64) {
            0..24 => {
                let _ = g.file(id, at, r, true);
                if r > 0.0 { m.file(id, (at[0], at[1]), ball) } else { m.always(id, false) }
            }
            24..36 => {
                let _ = g.add(id, &ball);
                m.file(id, (ball.min[0], ball.min[1]), ball);
            }
            36..44 => {
                let _ = g.file(id, at, r, false);
                m.always(id, true);
            }
            44..48 => {
                let _ = g.add_unboxed(id);
                m.always(id, false);
            }
            48..63 => {
                g.remove(id);
                m.remove(id);
            }
            _ if dice(200) == 0 => {
                g.begin();
                m = Model { refused: m.refused, ..Model::default() };
            }
            _ => {}
        }
        if step % every == 0 {
            let planes = frustum(&[
                ([1.0, 0.0, 0.0], 400.0 - dice(800) as f32),
                ([-1.0, 0.5, 0.0], dice(800) as f32 - 300.0),
                ([0.0, -0.5, 1.0], dice(16) as f32 - 4.0),
            ]);
            let (slack, room) = (dice(4) as f32, 1 + dice(CAP as u32 + 1) as usize);
            let n = g.query(&planes, slack, &mut into[..=room], 1);
            assert_eq!(&into[1..n], m.query(&planes, slack, room), "step {step}");
            let c = g.counts();
            let want = [m.at.len(), m.unboxed.len(), m.movers.len(), m.cells.len(), m.refused as usize].map(|n| n as i32);
            assert_eq!([c.filed, c.unboxed, c.movers, c.occupied, c.refused], want, "step {step}");
        }
    }
    for id in 0..CAP {
        g.remove(id);
    }
    assert_eq!(g.counts(), Counts { refused: m.refused, ..Counts::default() }, "nothing is left");
}

#[test]
fn whole_cells_come_first_and_nothing_is_lost() {
    if cfg!(miri) {
        return; // two thousand entries are the least that are packed
    }
    let mut g = BoxGrid::new(4096, false);
    for id in 0..PACKED_FROM as i32 + 500 {
        let (x, y) = ((id * 7 % 400) as f32 * 0.25, (id * 13 % 300) as f32 * 0.25);
        g.add(id, &Bounds { min: [x, y, 0.0], max: [x + 1.0, y + 1.0, 1.0] }).unwrap();
    }
    g.add_unboxed(4000).unwrap();
    let planes = frustum(&[([1.0, 0.0, 0.0], -21.0), ([-1.0, 0.0, 0.0], 72.0)]);
    let (mut plain, mut packed) = (vec![0; 4096], vec![0; 4096]);
    for round in 0..4 {
        let n = g.query(&planes, 2.0, &mut plain, 0);
        let (whole, m) = g.query_packed(&planes, 2.0, &mut packed, 0);
        assert!(whole > 0 && m > whole && n == m, "round {round}: {whole} of {m}, {n} plain");
        let mut both = [plain[..n].to_vec(), packed[..m].to_vec()];
        both.iter_mut().for_each(|l| l.sort_unstable());
        assert_eq!(both[0], both[1], "round {round}");
        assert_eq!(packed[whole], 4000, "one without a box is after the whole cells");
        // an entry of a whole cell needs no test: each of its boxes is inside
        for id in packed[..whole].iter().filter(|id| **id != 400) {
            let x = (id * 7 % 400) as f32 * 0.25;
            assert!(x >= 21.0 && x + 1.0 <= 72.0, "{id} at {x}");
        }
        // what was seen goes, or what was not comes to where it is: the next round is to know of either by itself
        if round % 2 == 0 {
            g.remove(packed[0]);
        } else {
            g.add(400, &Bounds { min: [40.0, 40.0, 0.0], max: [41.0, 41.0, 1.0] }).unwrap();
        }
    }
    // where there is no room for all, the chains' order says who fits
    let (whole, n) = g.query_packed(&planes, 2.0, &mut packed[..2000], 0);
    let m = g.query(&planes, 2.0, &mut plain[..2000], 0);
    assert_eq!((whole, &packed[..n]), (0, &plain[..m]));
}

#[test]
fn numbers_that_are_none() {
    assert_eq!(cell(f32::NAN, 15.0), 1 << 6);
    assert_eq!(cell(1e30, -1e30), 63);
    assert_eq!(cell(f32::INFINITY, f32::NEG_INFINITY), 63);
    // against the floor by itself, over every size a number has
    for k in 0..if cfg!(miri) { 500 } else { 400_000u32 } {
        let v = f32::from_bits(k.wrapping_mul(0x9e37_79b9));
        let floor = |v: f32| i64::from(floor_f32(v / CELL_SIZE) as i32) & 63;
        assert_eq!(i64::from(cell(v, -v)), floor(-v) << 6 | floor(v), "{v}");
    }
    let odd = Bounds { min: [f32::NAN; 3], max: [1.0; 3] };
    let planes = frustum(&[([-1.0, 0.0, 0.0], -100.0)]);
    assert!(reaches(&planes, &odd, 0.0) && !encloses(&planes, &odd, 0.0));
    assert!(!encloses(&frustum(&[]), &Bounds::default(), -1.0) && encloses(&frustum(&[]), &Bounds::default(), 0.0));

    let mut g = BoxGrid::new(2, false);
    assert_eq!(g.file(0, [0.0; 3], f32::NAN, true), Ok(()));
    assert_eq!(g.file(1, [0.0; 3], 1.0, false), Err(Refused::NoMovers));
    assert_eq!(g.file(-1, [0.0; 3], 1.0, true), Err(Refused::PastEnd));
    assert_eq!(g.add(2, &odd), Err(Refused::PastEnd));
    assert_eq!(g.counts(), Counts { unboxed: 1, refused: 3, ..Counts::default() });
    let mut into = [7; 2];
    assert_eq!(g.query(&planes, 0.0, &mut into, 2), 2);
    assert_eq!(g.query(&planes, 0.0, &mut into, 9), 9);
    assert_eq!(into, [7; 2]);
    assert_eq!(g.filing(0, &odd), Filing { filed: -2, now: 0, covered: 0 });
    assert_eq!(g.filing(i32::MIN, &odd).filed, -1);
}
