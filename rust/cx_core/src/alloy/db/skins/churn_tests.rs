//! Long sessions in which anybody is dressed, undressed, hidden, seen, moved and destroyed, against a model that is written as one would tell it:
//! it knows who wears what, and works out anew in each frame where every vertex should be.

use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;

use super::math::{ONE, placed};
use super::tests::{Cloths, Skinned, Worn, is_of, make, name, palette, taken, wear};
use super::*;
use crate::alloy::db::steps::index;
use crate::alloy::db::steps::tests::{FRAME, Town};
use crate::alloy::db::transforms::{V3, flag, sub, times};

struct Dice(u32);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 3) as usize % n
    }
}

/// Who there is: what it is made of, on whom and at which of that one's parts it is worn, and which of its own are seen.
struct Who {
    id: u32,
    m: Rc<Worn>,
    on: Option<(u32, usize)>,
    seen: Vec<bool>,
}

/// A mesh of two vertices, on the first two slots: one at a height that others have too, and one where nobody else's is.
fn mesh(up: f32, odd: f32) -> Option<Cloths> {
    Some(Cloths {
        places: vec![[0.0, 0.0, up], [odd, 1.0, 1.0]], normals: vec![[0.0, 0.0, 1.0]; 2], tangents: vec![], weights: vec![[1.0, 0.0, 0.0, 0.0], [0.25, 0.75, 0.0, 0.0]],
        bones: vec![0, 0, 0, 0, 0, 1, 0, 0],
    })
}

fn wardrobe() -> Vec<Rc<Worn>> {
    let named = |node, names: &[u32], up: f32, odd| Skinned { node, nodes: vec![-1; names.len()], names: names.iter().map(|&n| name(n)).collect(), mesh: mesh(up, odd), ..Skinned::default() };
    [
        Worn::chain(&[2, 3, 4]).with(named(0, &[3, 4], 1.0, 21.0)),
        Worn::chain(&[2, 4, 3]).with(named(1, &[103, 101], 0.0, 22.0)),
        Worn::chain(&[2, 3, 3]).with(Skinned { node: 0, nodes: vec![1, 2], mesh: mesh(1.0, 23.0), ..Skinned::default() }),
        Worn::chain(&[5]).with(named(0, &[3, 4], 0.0, 24.0)),
        Worn::chain(&[5, 3]).with(named(0, &[4, 66], 0.0, 25.0)).with(named(1, &[5, 2], 0.0, 26.0)),
        Worn::chain(&[6, 7]),
    ].map(Rc::new).into()
}

struct Session {
    t: Town,
    dice: Dice,
    who: Vec<Who>,
    all: Vec<Rc<Worn>>,
}

impl Session {
    fn at(&self, id: u32) -> Option<&Who> {
        self.who.iter().find(|w| w.id == id)
    }

    fn root<'a>(&'a self, mut w: &'a Who) -> &'a Who {
        while let Some(up) = w.on.and_then(|(on, _)| self.at(on)) {
            w = up;
        }
        w
    }

    /// Where part `k` of `w` lies at rest in the whole of what is worn.
    fn rest<'a>(&'a self, mut w: &'a Who, mut k: usize) -> f32 {
        let mut up = 0.0;
        loop {
            up += (1..=k).map(|k| w.m.nodes[k].2).sum::<f32>();
            match w.on.and_then(|(on, k)| Some((self.at(on)?, k))) {
                Some((on, at)) => (w, k) = (on, at),
                None => return up,
            }
        }
    }

    /// The part that a name speaks of, and whose it is.
    fn bone<'a>(&'a self, w: &'a Who, n: u32) -> Option<(&'a Who, usize)> {
        let root = self.root(w);
        if n % 100 == ROOT {
            return Some((root, 0));
        }
        [root, w].into_iter().find_map(|w| Some((w, w.m.nodes.iter().position(|of| of.1 % 100 == n % 100)?)))
    }

    /// Where vertex `v` of a skin of `w` should be, out of its file alone; `None` when a bone it hangs on is nowhere.
    fn should(&self, w: &Who, s: &Skinned, v: usize) -> Option<V3> {
        let m = s.mesh.as_ref()?;
        let mut sum = [0.0f32; 3];
        for c in 0..4 {
            let share = m.weights[v][c];
            if share == 0.0 {
                continue;
            }
            let slot = usize::from(m.bones[v * 4 + c]);
            let (of, k) = if s.names.is_empty() { (w, s.nodes[slot] as usize) } else { self.bone(w, s.names[slot].spelt)? };
            let mut bind = ONE;
            bind[14] = if s.names.is_empty() { (s.node + 1..=k as i32).map(|k| -w.m.nodes[k as usize].2).sum() } else { self.rest(w, s.node as usize) - self.rest(of, k) };
            let world = self.t.x.w.part_world(self.t.x.part(of.id, k));
            let at = placed(m.places[v], &times(&bind, &world));
            (0..3).for_each(|x| sum[x] += share * at[x]);
        }
        Some(sum)
    }

    fn act(&mut self) {
        let n = self.who.len();
        let k = self.dice.roll(n.max(1));
        match self.dice.roll(12) {
            0..=2 if n < 9 => {
                let m = self.all[self.dice.roll(self.all.len())].clone();
                let id = make(&mut self.t, &m);
                self.who.push(Who { id, seen: vec![true; m.nodes.len()], m, on: None });
            }
            3 | 4 if n > 1 => {
                // (nobody wears himself, and nobody wears two things deep more than the seams go)
                let (id, on) = (self.who[k].id, self.dice.roll(n));
                let (at, parts) = (self.who[on].id, self.who[on].m.nodes.len());
                let worn = self.who.iter().any(|w| w.on.is_some_and(|o| o.0 == id));
                if at != id && self.who[k].on.is_none() && self.who[on].on.is_none() && !worn {
                    let part = self.dice.roll(parts);
                    wear(&mut self.t, id, at, part);
                    self.t.not_sewn_alone(id);
                    self.who[k].on = Some((at, part));
                }
            }
            5 if n > 0 => self.off(k),
            6 if n > 0 => self.goes(k),
            7 if n > 0 => self.dresses(k),
            8 | 9 if n > 0 => {
                let (id, part) = (self.who[k].id, self.dice.roll(self.who[k].seen.len()));
                self.who[k].seen[part] = !self.who[k].seen[part];
                let p = self.t.x.part(id, part);
                self.t.seen[p] = self.who[k].seen[part].into();
                let w = self.t.w();
                self.t.s.sew_due(&w, id);
                self.moved(k);
            }
            _ if n > 0 => {
                let (id, part) = (self.who[k].id, self.dice.roll(self.who[k].seen.len()));
                let (at, to) = (self.t.x.part(id, part), self.dice.roll(5) as f32);
                self.t.x.set(self.t.x.w.part_pos, at, [to, 1.0, 0.5]);
                const HALF: f32 = core::f32::consts::FRAC_1_SQRT_2;
                let turns = [[0.0, 0.0, 0.0, 1.0], [HALF, 0.0, 0.0, HALF], [0.0, 0.0, HALF, HALF]];
                self.t.x.set(self.t.x.w.part_rot, at, turns[self.dice.roll(3)]);
                self.moved(k);
            }
            _ => {}
        }
    }

    fn moved(&mut self, k: usize) {
        let w = self.t.w();
        self.t.s.moved(&w, index(self.who[k].id));
    }

    /// C#'s part when a tree goes: nobody has a slot or a seam by it.
    fn bares(&mut self, id: u32) {
        let w = self.t.w();
        for p in self.t.x.w.parts_of(index(id)) {
            self.t.skins.bare(&w, p);
            self.t.skins.unsew(p);
        }
        self.t.s.sew_due(&w, id);
    }

    fn off(&mut self, k: usize) {
        let id = self.who[k].id;
        let Some((on, _)) = self.who[k].on.take() else { return };
        let (w, all) = (self.t.p.w, self.who.iter().filter(|w| w.on.is_some_and(|o| o.0 == on)).map(|w| w.id).collect::<Vec<_>>());
        self.t.p.set(w.piece_head, index(on), 0);
        for other in all {
            self.t.p.set(w.piece_next, index(other), w.piece_head(index(on)));
            self.t.p.set(w.piece_head, index(on), other);
        }
        let w = self.t.w();
        self.t.s.sew_due(&w, on);
        self.t.x.leaves(id);
        self.t.x.set(self.t.x.w.obj_seam_flags, index(id), 0);
        self.t.s.sew_due(&w, id);
        self.moved(k);
        let on = self.who.iter().position(|w| w.id == on).expect("who wears it is there");
        self.moved(on);
    }

    fn goes(&mut self, k: usize) {
        let id = self.who[k].id;
        while let Some(k) = self.who.iter().position(|w| w.on.is_some_and(|o| o.0 == id)) {
            self.off(k);
        }
        self.off(k);
        self.bares(id);
        self.t.drop(id);
        self.who.remove(k);
    }

    /// Somebody is of another model from now on, and whoever is worn by him is told where that is.
    fn dresses(&mut self, k: usize) {
        let (id, m) = (self.who[k].id, self.all[self.dice.roll(self.all.len())].clone());
        if m.nodes.len() != self.who[k].m.nodes.len() {
            return;
        }
        let other = make(&mut self.t, &m);
        let model = self.t.p.w.obj_model(index(other));
        self.t.drop(other);
        self.bares(id);
        if self.dice.roll(2) == 0 {
            self.t.dresses(id);
        }
        is_of(&mut self.t, id, model, &m);
        self.t.skins.tree(index(id));
        (self.who[k].seen, self.who[k].m) = (vec![true; m.nodes.len()], m);
        for j in 0..self.who.len() {
            if let Some((on, part)) = self.who[j].on
                && on == id
            {
                self.t.x.rides(self.who[j].id, id, part, 0);
                self.moved(j);
            }
        }
        self.moved(k);
    }

    /// Who else has its first vertex where that of this skin is at rest, this one among them; none when it has that place for itself.
    fn meets(&self, w: &Who, s: &Skinned) -> Vec<(&Who, usize)> {
        let (root, at) = (self.root(w).id, |w: &Who, s: &Skinned| self.rest(w, s.node as usize) + s.mesh.as_ref().unwrap().places[0][2]);
        // (one whose bones have one name for two is not sewn)
        let sewn = |w: &Who, s: &Skinned| w.seen[s.node as usize] && !s.names.is_empty();
        let all: Vec<_> = self.who.iter().filter(|o| self.root(o).id == root).flat_map(|o| o.m.skins.iter().enumerate().map(move |(k, s)| (o, k, s)))
            .filter(|(o, _, other)| sewn(o, other) && at(o, other) == at(w, s)).map(|(o, k, _)| (o, k)).collect();
        if sewn(w, s) && all.iter().any(|(o, _)| o.id != w.id) { all } else { vec![] }
    }

    /// The first vertex hangs on a bone that is nobody's but the piece's own, by whose name the others do not find it.
    fn own_alone(&self, w: &Who, s: &Skinned) -> bool {
        self.bone(w, s.names[0].spelt).is_some_and(|(of, _)| of.id != self.root(w).id)
    }

    fn check(&mut self) {
        let mut slots = 0;
        for k in 0..self.who.len() {
            let (id, m) = (self.who[k].id, self.who[k].m.clone());
            assert!(self.t.row(id).flags & (flag::MOVED | flag::SKIN_DUE) == 0);
            for part in 0..m.nodes.len() {
                let (p, skin) = (self.t.x.part(id, part), m.skins.iter().find(|s| s.node == part as i32));
                let Some(s) = skin.filter(|_| self.who[k].seen[part]) else {
                    assert_eq!(self.t.base[p], -1, "who is not seen or has no skin has no slot");
                    continue;
                };
                slots += 1;
                let (slot, of) = palette(&mut self.t, id, part).expect("it has one");
                assert_eq!(self.t.poses.owner_of(slot), OWNER);
                let mesh = self.t.x.w.part_world(p);
                let m = s.mesh.as_ref().unwrap();
                let now = self.t.skins.sewn[p].as_ref().and_then(|_| self.t.sewn.get(&p)).filter(|n| !n.0.is_empty());
                let (bones, shares) = now.map_or((&m.bones, &m.weights), |n| (&n.0, &n.1));
                for v in 0..2 {
                    let who = &self.who[k];
                    let meets = if v == 0 { self.meets(who, s) } else { vec![] };
                    // (all of those hang on the bone of the first who has one)
                    if meets.iter().any(|(w, k)| self.own_alone(w, &w.m.skins[*k])) {
                        continue;
                    }
                    let should: Vec<V3> = if meets.is_empty() { self.should(who, s, v).into_iter().collect() } else { meets.iter().filter_map(|(w, k)| self.should(w, &w.m.skins[*k], 0)).collect() };
                    if should.is_empty() {
                        continue;
                    }
                    let mut is = [0.0f32; 3];
                    (0..4).for_each(|c| {
                        let held = placed(placed(m.places[v], &of[usize::from(bones[v * 4 + c])]), &mesh);
                        (0..3).for_each(|x| is[x] += shares[v][c] * held[x]);
                    });
                    let near = |at: &V3| sub(*at, is).iter().all(|d| d.abs() < 1e-3);
                    assert!(should.iter().any(near), "vertex {v} of part {part} of {id:x} is at {is:?} and should be at {should:?}");
                    if let Some(first) = should.first().filter(|_| v == 0) {
                        let order = self.order(self.root(who));
                        let of = meets.iter().filter(|(w, k)| self.should(w, &w.m.skins[*k], 0).is_some()).min_by_key(|(w, k)| (order.iter().position(|&i| i == w.id), *k));
                        let at = of.map_or(*first, |(w, k)| self.should(w, &w.m.skins[*k], 0).unwrap());
                        assert!(near(&at), "the seam of part {part} of {id:x} is open: {is:?}, and the first is at {at:?}");
                    }
                }
            }
        }
        assert_eq!(taken(&self.t), slots, "nobody else has a slot");
    }

    /// Whoever wears it and then what is worn, as they are sewn.
    fn order(&self, root: &Who) -> Vec<u32> {
        let (mut all, mut c) = (vec![root.id], self.t.p.w.piece_head(index(root.id)));
        while c != 0 {
            all.push(c);
            c = self.t.p.w.piece_next(index(c));
        }
        all
    }
}

/// How many were sewn in it.
fn session(seed: u32, frames: usize) -> i64 {
    let mut s = Session { t: Town::new(16, 48), dice: Dice(seed | 1), who: vec![], all: wardrobe() };
    for _ in 0..frames {
        for _ in 0..=s.dice.roll(3) {
            s.act();
        }
        s.t.frame(FRAME);
        s.check();
    }
    while !s.who.is_empty() {
        s.goes(0);
    }
    s.t.frame(FRAME);
    assert_eq!(taken(&s.t), 0);
    assert!(s.t.skins.tables.iter().all(Option::is_none) && s.t.skins.sewn.iter().all(Option::is_none));
    assert!(s.t.skins.spare.len() <= SPARE);
    s.t.check();
    s.t.skins.view.creatures
}

#[test]
fn every_vertex_is_where_it_should_be() {
    let (sessions, frames) = if cfg!(miri) { (1, 12) } else { (600, 60) };
    let sewn: i64 = (0..sessions).map(|seed| session(0x2545_F491 ^ (seed * 7919), frames)).sum();
    assert!(cfg!(miri) || sewn > 500, "only {sewn} were sewn");
}
