//! The seams between what somebody wears, sewn together where the pieces lie at rest.
//!
//! Every vertex of every skinned piece is put where it is at rest. Those of different pieces that lie in one place are one from then on: they hang on
//! the bones of the one that hangs on the most and whose bones the others have as well, and shine with the middle of their normals, unless the two meet at an edge. What was changed is
//! handed to C# as a piece of its own ([`Sewn`]); the model keeps what its file says, so that sewing again begins anew.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use super::facts::{By, Mesh, Name};
use super::math::{inverse, led, least, most, placed, unit};
use super::palette::Of;
use super::{BONES, Many, Need, SAID, Said, Skins, said};
use crate::alloy::db::anim::{ANIM_MAX_STITCH_PARTS, stitch_cell_key_f32, stitch_pair_bit, weave_matrix_near, weave_normal_changed, weave_reortho_tangent};
use crate::alloy::db::posing::dirty;
use crate::alloy::db::steps::{World, index};
use crate::alloy::db::transforms::{Mat, V3, abs, add, dot, sub, times};
use crate::alloy::sims::{Mat4F, Vec3F, Vec4F};

/// How far apart two vertices may lie at rest and be the same one: a tenth of a millimetre.
const NEAR: f32 = 1e-4;
/// The cosine of the widest angle over which normals are made one; what meets more sharply is an edge.
const SMOOTH: f32 = 0.5;
/// Pieces and vertices of one creature that are looked at. Whoever has more is not sewn at all, and not in part.
pub(super) const PARTS: usize = if cfg!(miri) { 6 } else { 32 };
const VERTICES: usize = 1 << 16;
/// How deep pieces hang on pieces that are still sewn to the others.
const DEEP: usize = 3;
/// How much of its room the work keeps for the next one.
const KEPT: usize = 1 << 13;

/// What a part was sewn into, as far as its bones go; C# has the rest.
pub(super) struct Cloth {
    pub piece: u64,
    pub names: Box<[Name]>,
    pub binds: Box<[Option<Mat>]>,
}

/// A piece that came of it, for C# to draw part `part` with. What is none of is as the model has it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Sewn {
    pub part: i32,
    /// C# says here that it draws with it.
    pub held: i32,
    pub normals: Many<V3>,
    pub tangents: Many<[f32; 4]>,
    pub weights: Many<[f32; 4]>,
    pub bones: Many<u16>,
    /// By slot.
    pub names: Many<Name>,
    pub binds: Many<super::Stated>,
}

/// Up to four bones a vertex hangs on, with the share of each and the bind its file states.
#[derive(Clone, Copy, Default)]
struct Hold {
    n: usize,
    name: [Name; 4],
    share: [f32; 4],
    bind: [Option<Mat>; 4],
    /// One of them is nobody's but the piece's own, and no other piece finds it by its name.
    own: bool,
}

pub(super) struct Piece {
    part: usize,
    obj: u32,
    rest: Mat,
    undone: Mat,
    pub(super) mesh: Mesh,
    /// By slot: whether that is a bone at all, which, and the bind that was stated.
    there: Vec<bool>,
    /// By slot, whether that bone is of this piece and not of who wears it.
    own: Vec<bool>,
    names: Vec<Name>,
    binds: Vec<Option<Mat>>,
    changed: bool,
    normals: Vec<V3>,
    tangents: Vec<[f32; 4]>,
    weights: Vec<[f32; 4]>,
    bones: Vec<u16>,
    /// The box its vertices lie in, with a little to spare, if it has any.
    around: Option<[V3; 2]>,
    stated: Vec<super::Stated>,
}

/// The work on one creature.
#[derive(Default)]
pub(super) struct Weave {
    pub(super) pieces: Vec<Piece>,
    /// Of each vertex the piece, the number in it, where it lies and how it shines; and the lowest of those it is one with, step by step.
    of: Vec<(u32, u32)>,
    at: Vec<V3>,
    shine: Vec<V3>,
    low: Vec<u32>,
    joined: bool,
    healed: i32,
    pub(super) gaps: i32,
    pub(super) lines: i32,
    pub(super) edges: i32,
    angle: f32,
    /// By piece, with which others it was joined.
    pairs: [u32; PARTS],
}

const NONE: u32 = u32::MAX;

fn vec3([x, y, z]: V3) -> Vec3F {
    Vec3F { x, y, z }
}

fn near(a: &Mat, b: &Mat) -> bool {
    weave_matrix_near(&Mat4F { m: *a }, &Mat4F { m: *b })
}

/// The binds of two slots are the same, or neither is stated.
fn bound_alike(a: &Option<Mat>, b: &Option<Mat>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => near(a, b),
        (None, None) => true,
        _ => false,
    }
}

impl Skins {
    /// The skinned parts of object `obj` and of all it wears, its own first. Those that are not drawn by themselves have no seam.
    fn skinned(&self, w: &World, obj: u32, deep: usize, into: &mut Vec<usize>) -> Result<(), Need> {
        if deep > DEEP || !w.x.lives(obj) {
            return Ok(());
        }
        let i = index(obj);
        for p in w.p.parts_of(i) {
            if w.p.part_lives(p) && w.part_enabled(p) && w.p.part_merged(p) == 0 && self.own_skin(w, p)?.is_some_and(|s| s.mesh.is_some()) {
                into.push(p);
            }
        }
        let mut walk = w.p.links().pieces(i as u32);
        while let Some(c) = walk.step(&mut w.p.links()) {
            self.skinned(w, c, deep + 1, into)?;
        }
        Ok(())
    }

    /// Sews the pieces of the tree of object `root` together. Whether anything came of it: then C# is to have a look at [`super::View::sewn`]
    /// before [`Self::sewn`]. What they were sewn into before is given back.
    pub fn sew(&mut self, w: &World, root: u32) -> Result<bool, Need> {
        let done = self.sews(w, root)?;
        self.asks_anew();
        Ok(done)
    }

    fn sews(&mut self, w: &World, root: u32) -> Result<bool, Need> {
        self.out.clear();
        self.show();
        let mut parts = Vec::new();
        self.skinned(w, root, 0, &mut parts)?;
        for &p in &parts {
            if self.unsew(p) {
                self.say(Said { what: said::UNSEWN, part: p as i32, ..Said::default() });
            }
        }
        let Some((&first, others)) = parts.split_first() else { return Ok(false) };
        if others.iter().all(|&p| w.p.part_obj(p) == w.p.part_obj(first)) {
            return Ok(false);
        }
        if parts.len() > PARTS {
            self.refuse(said::MANY_PARTS, root, 0);
            return Ok(false);
        }
        let mut work = core::mem::take(&mut self.weave);
        work.clear();
        let done = self.weaves(w, root, &parts, &mut work);
        self.weave = work;
        done
    }

    fn weaves(&mut self, w: &World, root: u32, parts: &[usize], work: &mut Weave) -> Result<bool, Need> {
        // (all that may be asked for is asked for before anything is counted)
        let mut read = Vec::with_capacity(parts.len());
        for &p in parts {
            read.push(self.read(w, p)?);
        }
        for (piece, &p) in read.into_iter().zip(parts) {
            match piece {
                Some(piece) => work.add(piece),
                // its own seams stay as its file has them, and the others are sewn
                None => self.refuse(said::UNREAD, root, p),
            }
            if work.at.len() > VERTICES {
                self.refuse(said::MANY_VERTICES, root, 0);
                return Ok(false);
            }
        }
        work.join();
        work.heal();
        if work.healed == 0 {
            return Ok(false);
        }
        for piece in &mut work.pieces {
            if piece.changed {
                piece.stated = piece.binds.iter().map(|b| super::Stated { there: i32::from(b.is_some()), bind: b.unwrap_or([0.0; 16]) }).collect();
                self.out.push(piece.sewn());
            }
        }
        self.show();
        Ok(true)
    }

    fn show(&mut self) {
        (self.view.sewn, self.view.sewn_n) = (self.out.as_mut_ptr(), self.out.len() as i32);
    }

    /// C# draws with what came of [`Self::sew`], or says of a piece that it does not.
    pub fn sewn(&mut self, w: &World, root: u32) {
        let out = core::mem::take(&mut self.out);
        let mut work = core::mem::take(&mut self.weave);
        for (s, piece) in out.iter().zip(work.pieces.iter_mut().filter(|p| p.changed)) {
            if s.held == 0 || !w.p.part_lives(piece.part) {
                continue;
            }
            self.pieces += 1;
            self.sewn[piece.part] = Some(Box::new(Cloth { piece: self.pieces, names: core::mem::take(&mut piece.names).into(), binds: core::mem::take(&mut piece.binds).into() }));
            self.drop_table(piece.part);
            w.p.mark_part(piece.part, dirty::ANIM);
        }
        self.view.creatures += 1;
        self.view.vertices += i64::from(work.healed);
        if self.view.sewn_said < SAID {
            self.view.sewn_said += 1;
            let pairs = work.pairs.iter().map(|p| p.count_ones()).sum::<u32>() as i32;
            self.say(Said { what: said::SEWN, obj: index(root) as i32, healed: work.healed, pairs, gaps: work.gaps, lines: work.lines, edges: work.edges, angle: work.angle, ..Said::default() });
        }
        work.clear();
        self.weave = work;
        self.show();
    }

    fn refuse(&mut self, why: i32, root: u32, part: usize) {
        self.view.refused += 1;
        if self.view.sewn_said < SAID {
            self.view.sewn_said += 1;
            self.say(Said { what: why, obj: index(root) as i32, part: part as i32, ..Said::default() });
        }
    }

    /// Part `p` as it is sewn: where it lies at rest and which bones its slots are. `None` when it cannot be.
    fn read(&mut self, w: &World, p: usize) -> Result<Option<Piece>, Need> {
        let Some(rest) = self.rest_of(w, p)? else { return Ok(None) };
        let Some(undone) = inverse(&rest) else { return Ok(None) };
        let Some(mut piece) = self.bones_of(w, p, rest, undone)? else { return Ok(None) };
        // SAFETY: they lie there as long as anything in the scene is of the model, and this part is.
        let (n, normals, weights, bones) = unsafe { (piece.mesh.places.all().len(), piece.mesh.normals.all().len(), piece.mesh.weights.all().len(), piece.mesh.bones.all().len()) };
        if weights < n || bones < n * 4 {
            return Ok(None);
        }
        if normals < n {
            piece.mesh.normals = Many::NONE;
        }
        Ok(Some(piece))
    }

    /// Who is which bone of part `p`, by the names that a sewn piece tells them by.
    fn bones_of(&mut self, w: &World, p: usize, rest: Mat, undone: Mat) -> Result<Option<Piece>, Need> {
        let obj = w.p.part_obj(p);
        if !w.x.lives(obj) {
            return Ok(None);
        }
        let of = Of { model: w.p.part_model(p), node: w.p.part_node(p), piece: 0 };
        let Some((by, slots, mesh)) = self.own_skin(w, p)?.and_then(|s| Some((s.by, s.slots, s.mesh?))) else { return Ok(None) };
        if slots == 0 || slots > BONES {
            return Ok(None);
        }
        let mut piece = Piece {
            part: p, obj, rest, undone, mesh, there: Vec::with_capacity(slots), own: Vec::with_capacity(slots), names: Vec::with_capacity(slots), binds: Vec::with_capacity(slots), changed: false, normals: Vec::new(),
            tangents: Vec::new(), weights: Vec::new(), bones: Vec::new(), around: None, stated: Vec::new(),
        };
        let root = w.tree_root(index(obj));
        let worn = w.x.objects().id_at(root);
        let own = |bone: i32| usize::try_from(bone).is_ok_and(|b| w.p.part_obj(b) != worn);
        if by == By::Name {
            if !self.named_table(w, p, of, slots)? {
                return Ok(None);
            }
            let (Some(t), Some(skin)) = (&self.tables[p], self.own_skin(w, p)?) else { return Ok(None) };
            for b in 0..slots {
                piece.there.push(t.bones[b] >= 0);
                piece.own.push(own(t.bones[b]));
                piece.names.push(skin.names.get(b).copied().unwrap_or_default());
                piece.binds.push(skin.binds.get(b).copied().flatten());
            }
            return Ok(Some(piece));
        }
        let Some(skin) = self.own_skin(w, p)? else { return Ok(None) };
        let tree = if skin.by_node { root } else { index(obj) };
        let (first, n) = (w.x.obj_part_first(tree), w.x.obj_part_count(tree));
        let numbers = if !skin.by_node { of.model } else { usize::try_from(first).ok().filter(|_| n > 0).map_or(0, |p| w.p.part_model(p)) };
        if numbers == 0 {
            return Ok(None);
        }
        for b in &skin.bones {
            let bone = if b.node < 0 || skin.stated && b.dead { -1 } else { Self::part_of(w, first, n, numbers, b.node) };
            let mut name = Name::default();
            if let Ok(at) = usize::try_from(bone) {
                name = self.part_model(w, at)?.and_then(|m| m.node(w.p.part_node(at))).map_or(name, |n| n.name);
                // of two bones with one name only one can be told by it, and what hangs on the other would stay behind: worse than the seam
                if name.is_none() || self.bone_named(w, worn, obj, name)? != bone {
                    return Ok(None);
                }
            }
            piece.there.push(bone >= 0);
            piece.own.push(own(bone));
            piece.names.push(name);
            piece.binds.push((skin.stated && bone >= 0).then_some(b.bind));
        }
        Ok(Some(piece))
    }
}

impl Piece {
    fn sewn(&self) -> Sewn {
        Sewn {
            part: self.part as i32,
            held: 0,
            normals: Many::of(&self.normals),
            tangents: Many::of(&self.tangents),
            weights: Many::of(&self.weights),
            bones: Many::of(&self.bones),
            names: Many::of(&self.names),
            binds: Many::of(&self.stated),
        }
    }

    // SAFETY of these: a piece is made and dropped while the part it is of lives, and its mesh with that.
    fn places(&self) -> &[V3] {
        unsafe { self.mesh.places.all() }
    }
    fn own_normals(&self) -> &[V3] {
        unsafe { self.mesh.normals.all() }
    }
    fn own_tangents(&self) -> &[[f32; 4]] {
        unsafe { self.mesh.tangents.all() }
    }
    fn own_weights(&self) -> &[[f32; 4]] {
        unsafe { self.mesh.weights.all() }
    }
    fn own_bones(&self) -> &[u16] {
        unsafe { self.mesh.bones.all() }
    }

    /// The slot for that bone with that bind, a new one when there is none yet; `None` when there are as many as a palette has.
    fn slot(&mut self, name: Name, bind: Option<Mat>) -> Option<u16> {
        if let Some(b) = self.names.iter().zip(&self.binds).position(|(n, b)| n.same == name.same && bound_alike(b, &bind)) {
            return Some(b as u16);
        }
        if self.names.len() >= BONES {
            return None;
        }
        self.names.push(name);
        self.binds.push(bind);
        Some(self.names.len() as u16 - 1)
    }

    /// What vertex `i` hangs on, as it was before anything was sewn. A bone that is not there holds nothing, and the others share it.
    fn holds(&self, i: usize) -> Hold {
        let (mut h, mut sum) = (Hold::default(), 0.0);
        let (shares, slots) = (self.own_weights()[i], &self.own_bones()[i * 4..i * 4 + 4]);
        for c in 0..4 {
            let slot = usize::from(slots[c]);
            if shares[c] <= 0.0 || !self.there.get(slot).is_some_and(|&t| t) || self.names[slot].is_none() {
                continue;
            }
            (h.name[h.n], h.share[h.n], h.bind[h.n]) = (self.names[slot], shares[c], self.binds[slot]);
            h.own |= self.own[slot];
            sum += shares[c];
            h.n += 1;
        }
        if sum > 0.0 {
            h.share[..h.n].iter_mut().for_each(|s| *s /= sum);
        }
        h
    }
}

impl Weave {
    fn clear(&mut self) {
        self.pieces.clear();
        self.of.clear();
        self.at.clear();
        self.shine.clear();
        self.low.clear();
        self.of.shrink_to(KEPT);
        self.at.shrink_to(KEPT);
        self.shine.shrink_to(KEPT);
        self.low.shrink_to(KEPT);
        (self.joined, self.healed, self.gaps, self.lines, self.edges, self.angle, self.pairs) = (false, 0, 0, 0, 0, 0.0, [0; PARTS]);
    }

    fn add(&mut self, mut piece: Piece) {
        let k = self.pieces.len() as u32;
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for (i, &v) in piece.places().iter().enumerate() {
            let at = placed(v, &piece.rest);
            (lo, hi) = (least(lo, at), most(hi, at));
            self.low.push(self.of.len() as u32);
            self.of.push((k, i as u32));
            self.at.push(at);
            self.shine.push(piece.own_normals().get(i).map_or([0.0; 3], |&n| unit(led(n, &piece.rest))));
        }
        if !piece.places().is_empty() {
            const SPARE: f32 = NEAR * 1.5;
            piece.around = Some([lo.map(|v| v - SPARE), hi.map(|v| v + SPARE)]);
        }
        self.pieces.push(piece);
    }

    /// Finds the vertices of different objects that lie in one place.
    fn join(&mut self) {
        let n = self.pieces.len();
        let mut beside = [0u32; PARTS];
        for a in 0..n {
            for b in a + 1..n {
                let (Some([alo, ahi]), Some([blo, bhi])) = (self.pieces[a].around, self.pieces[b].around) else { continue };
                if self.pieces[a].obj != self.pieces[b].obj && (0..3).all(|k| alo[k] <= bhi[k] && ahi[k] >= blo[k]) {
                    beside[a] |= 1 << b;
                    beside[b] |= 1 << a;
                }
            }
        }
        let reached = |p: V3, mut of: u32| {
            while of != 0 {
                let other = of.trailing_zeros() as usize;
                of &= of - 1;
                if self.pieces[other].around.is_some_and(|[lo, hi]| (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k])) {
                    return true;
                }
            }
            false
        };
        let near: Vec<u32> = (0..self.at.len()).filter(|&v| reached(self.at[v], beside[self.of[v].0 as usize])).map(|v| v as u32).collect();
        if near.len() < 2 {
            return;
        }
        let mut cells = Cells::new(near.len());
        for (k, &v) in near.iter().enumerate() {
            cells.add(k as u32, stitch_cell_key_f32(vec3(self.at[v as usize]), 0.0, 0.0, 0.0));
        }
        for &v in &near {
            let (at, obj) = (self.at[v as usize], self.pieces[self.of[v as usize].0 as usize].obj);
            let (mut seen, mut n) = ([0i64; 8], 0);
            for c in 0..8 {
                let off = |bit: u32| if c & bit == 0 { -NEAR } else { NEAR };
                let key = stitch_cell_key_f32(vec3(at), off(1), off(2), off(4));
                if seen[..n].contains(&key) {
                    continue;
                }
                seen[n] = key;
                n += 1;
                let mut u = cells.first(key);
                while u != NONE {
                    let other = near[u as usize];
                    if other != v && self.pieces[self.of[other as usize].0 as usize].obj != obj {
                        let d = sub(self.at[other as usize], at);
                        if dot(d, d) <= NEAR * NEAR {
                            self.unite(other, v);
                        }
                    }
                    u = cells.next[u as usize];
                }
            }
        }
    }

    fn lowest(&mut self, v: u32) -> u32 {
        let mut v = v as usize;
        while self.low[v] as usize != v {
            self.low[v] = self.low[self.low[v] as usize];
            v = self.low[v] as usize;
        }
        v as u32
    }

    fn unite(&mut self, a: u32, b: u32) {
        let (a, b) = (self.lowest(a), self.lowest(b));
        if a != b {
            self.low[a.max(b) as usize] = a.min(b);
            self.joined = true;
        }
    }

    /// Makes one of each group that lies in one place.
    fn heal(&mut self) {
        if !self.joined {
            return;
        }
        // each group in the order of its vertices, one behind the other
        let n = self.of.len();
        let mut all: Vec<(u32, u32)> = Vec::new();
        for v in 0..n as u32 {
            let low = self.lowest(v);
            if low != v {
                all.push((low, v));
            }
        }
        all.sort_unstable();
        let (mut group, mut k) = (Vec::new(), 0);
        while k < all.len() {
            let low = all[k].0;
            group.clear();
            group.push(low);
            while k < all.len() && all[k].0 == low {
                group.push(all[k].1);
                k += 1;
            }
            self.heal_one(&group);
        }
    }

    fn piece_of(&self, v: u32) -> &Piece {
        &self.pieces[self.of[v as usize].0 as usize]
    }

    fn heal_one(&mut self, group: &[u32]) {
        let (mut first, mut most_n, mut of, mut held) = (group[0], 0, 0u32, false);
        for &v in group {
            let (k, i) = self.of[v as usize];
            let h = self.pieces[k as usize].holds(i as usize);
            // what hangs on a bone that only its own piece has would hold the others where they rest, however that one is posed
            if h.n > most_n && !h.own {
                (first, most_n) = (v, h.n);
            }
            held |= h.n > 0;
            of |= 1 << k;
        }
        let obj = self.piece_of(group[0]).obj;
        if group.iter().all(|&v| self.piece_of(v).obj == obj) || of.count_ones() < 2 || !held {
            return;
        }
        let (from, i) = self.of[first as usize];
        let hold = self.pieces[from as usize].holds(i as usize);
        for &v in group {
            let (k, i) = (self.of[v as usize].0 as usize, self.of[v as usize].1 as usize);
            let (mine, own) = (self.pieces[k].obj, self.shine[v as usize]);
            let (mut sum, mut edge) = ([0.0; 3], false);
            if own != [0.0; 3] {
                for &u in group {
                    let other = self.shine[u as usize];
                    if other == [0.0; 3] {
                        continue;
                    }
                    if dot(own, other) >= SMOOTH {
                        sum = add(sum, other);
                    } else if self.piece_of(u).obj != mine {
                        edge = true;
                    }
                }
            }
            let middle = if sum != [0.0; 3] { unit(sum) } else { [0.0; 3] };
            let turned = weave_normal_changed(vec3(own), vec3(middle));
            let changes = turned.changed != 0;
            self.edges += i32::from(edge && !changes);
            if changes && turned.over_one_deg != 0 {
                self.lines += 1;
                self.angle = if turned.angle_deg > self.angle { turned.angle_deg } else { self.angle };
            }
            let hold = self.carried(&hold, from as usize, k);
            // (when there is none that all have, each hangs as it did)
            let alike = most_n == 0 || self.hangs_alike(k, i, &hold);
            self.gaps += i32::from(!alike);
            if alike && !changes || !self.write(k, i, &hold, alike, changes.then_some(middle)) {
                continue;
            }
            for &u in group {
                let other = self.of[u as usize].0 as usize;
                if self.pieces[other].obj != mine {
                    let (row, bit) = stitch_pair_bit(k, other);
                    self.pairs[row] |= bit;
                }
            }
            self.healed += 1;
        }
    }

    /// What `hold` is for piece `k`, when it is that of piece `from`: a bind that a file states goes from where the one lies at rest to where the other
    /// does, so that both end up in one place however the bones are posed. One that is not stated is worked out for each.
    fn carried(&self, hold: &Hold, from: usize, k: usize) -> Hold {
        let mut h = *hold;
        if k != from {
            for bind in h.bind[..h.n].iter_mut().flatten() {
                *bind = times(&times(&self.pieces[k].rest, &self.pieces[from].undone), bind);
            }
        }
        h
    }

    /// Vertex `i` of piece `k` hangs as `hold` has it already, in whatever order.
    fn hangs_alike(&self, k: usize, i: usize, hold: &Hold) -> bool {
        let mine = self.pieces[k].holds(i);
        mine.n == hold.n
            && (0..mine.n).all(|a| (0..hold.n).any(|b| mine.name[a].same == hold.name[b].same && abs(mine.share[a] - hold.share[b]) < 1e-4 && bound_alike(&mine.bind[a], &hold.bind[b])))
    }

    /// Vertex `i` of piece `k` hangs as `hold` has it, if it does not yet, and shines along `normal`, if that is another. Whether it was changed: it is
    /// not when there is no slot left for a bone.
    fn write(&mut self, k: usize, i: usize, hold: &Hold, alike: bool, normal: Option<V3>) -> bool {
        let piece = &mut self.pieces[k];
        let n = piece.places().len();
        if !alike {
            let mut slots = [0; 4];
            for c in 0..hold.n {
                let Some(slot) = piece.slot(hold.name[c], hold.bind[c]) else { return false };
                slots[c] = slot;
            }
            if piece.bones.is_empty() {
                piece.bones = piece.own_bones().into();
                piece.weights = piece.own_weights().into();
            }
            piece.bones[i * 4..i * 4 + 4].copy_from_slice(&slots);
            piece.weights[i] = core::array::from_fn(|c| if c < hold.n { hold.share[c] } else { 0.0 });
        }
        let mut shines = false;
        let normal = normal.filter(|_| piece.own_normals().len() >= n).map(|m| unit(led(m, &piece.undone)));
        if let Some(m) = normal.filter(|&m| m != [0.0; 3]) {
            if piece.normals.is_empty() {
                piece.normals = piece.own_normals().into();
            }
            piece.normals[i] = m;
            shines = true;
            // its own tangent is laid into the new plane. Those of two pieces are never made one: each goes by its own picture
            let along = piece.own_tangents().get(i).filter(|t| piece.own_tangents().len() >= n && t[3] != 0.0).copied();
            if let Some([x, y, z, hand]) = along {
                let t = weave_reortho_tangent(vec3(m), Vec4F { x, y, z, w: hand });
                if t.w != 0.0 {
                    if piece.tangents.is_empty() {
                        piece.tangents = piece.own_tangents().into();
                    }
                    piece.tangents[i] = [t.x, t.y, t.z, t.w];
                }
            }
        }
        if alike && !shines {
            return false;
        }
        piece.changed = true;
        true
    }
}

/// Who lies in which cell of a grid, the last one added first.
struct Cells {
    /// The cell and the first in it, [`NONE`] where there is no such cell.
    of: Vec<(i64, u32)>,
    next: Vec<u32>,
}

impl Cells {
    fn new(n: usize) -> Self {
        Self { of: vec![(0, NONE); (n * 2).next_power_of_two()], next: vec![NONE; n] }
    }

    fn at(&self, key: i64) -> usize {
        let mask = self.of.len() - 1;
        let mut k = ((key as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) as usize & mask;
        while self.of[k].1 != NONE && self.of[k].0 != key {
            k = (k + 1) & mask;
        }
        k
    }

    fn add(&mut self, v: u32, key: i64) {
        let k = self.at(key);
        self.next[v as usize] = self.of[k].1;
        self.of[k] = (key, v);
    }

    fn first(&self, key: i64) -> u32 {
        self.of[self.at(key)].1
    }
}

const _: () = assert!(PARTS <= ANIM_MAX_STITCH_PARTS && VERTICES < NONE as usize);

