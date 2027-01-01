//! Where the bones of a part are, and the matrices that come of it.

use alloc::boxed::Box;
use alloc::vec::Vec;

use super::facts::{By, Model, Name, Skin};
use super::math::{ONE, inverse};
use super::{BONES, Need, SAID, Said, Skins, said};
use crate::alloy::db::anim::skin_palette_tail_plan;
use crate::alloy::db::steps::{World, index};
use crate::alloy::db::transforms::{Mat, times};

pub type View64 = [Mat; BONES];

/// How deep a part lies under the topmost one, over all that is worn on each other.
const DEEP: usize = 256;

/// The skin a table was made for: that of a node of a model, or a sewn piece.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Of {
    pub model: u32,
    pub node: i32,
    pub piece: u64,
}

/// What a table was made of. While all of it is the same, the table is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Key {
    pub of: Of,
    /// The tree its bones were looked for in, and how often that had been made.
    pub root: u32,
    pub made: i32,
    /// The model whose nodes the numbers are, 0 when its bones are told by name.
    pub numbers: u32,
    /// Where those parts begin and how many there are; told by name, the part it hangs on.
    pub first: i32,
    pub n: i32,
}

pub(super) struct Table {
    pub key: Key,
    pub slots: usize,
    /// The slot it was last written to, and how many matrices: what lies behind them there is as it should be.
    tail: (i32, u32),
    /// By slot, the part, below 0 for none; and what takes a vertex to where that bone holds it.
    pub bones: [i32; BONES],
    pub binds: [Mat; BONES],
    /// What its skin speaks of and no palette has.
    pub more: Vec<(i32, Mat)>,
}

impl Table {
    fn new() -> Self {
        Self { key: Key::default(), slots: 0, tail: (-1, 0), bones: [-1; BONES], binds: [ONE; BONES], more: Vec::new() }
    }

    fn push(&mut self, bone: i32, bind: Mat) {
        if self.slots < BONES {
            (self.bones[self.slots], self.binds[self.slots]) = (bone, bind);
        } else {
            self.more.push((bone, bind));
        }
        self.slots += 1;
    }

    pub fn bone(&self, slot: usize) -> Option<(i32, Mat)> {
        if slot >= self.slots {
            None
        } else if slot < BONES {
            Some((self.bones[slot], self.binds[slot]))
        } else {
            self.more.get(slot - BONES).copied()
        }
    }
}

impl Skins {
    /// What model `id` says of its bones, `None` when it is no model; `part` or else object `obj` is of it.
    pub(super) fn model(&self, id: u32, part: i32, obj: i32) -> Result<Option<&Model>, Need> {
        match self.models.get(index(id)) {
            Some(Some(m)) if m.id == id => Ok(Some(m)),
            // (what C# was asked for and did not state is none)
            _ if id == 0 || self.asked.contains(&id) => Ok(None),
            _ => Err(Need { model: id, part, obj }),
        }
    }

    pub(super) fn part_model(&self, w: &World, p: usize) -> Result<Option<&Model>, Need> {
        self.model(w.p.part_model(p), p as i32, -1)
    }

    /// The skin of the node that part `p` is, not what it was sewn into.
    pub(super) fn own_skin(&self, w: &World, p: usize) -> Result<Option<&Skin>, Need> {
        Ok(self.part_model(w, p)?.and_then(|m| m.skin(w.p.part_node(p))))
    }

    #[inline]
    pub(super) fn has_skin(&self, w: &World, p: usize) -> Result<bool, Need> {
        Ok(self.own_skin(w, p)?.is_some())
    }

    /// The part of the `n` from `first` on that is node `node` of model `model`.
    pub(super) fn part_of(w: &World, first: i32, n: i32, model: u32, node: i32) -> i32 {
        (0..n.max(0)).map(|k| first.wrapping_add(k)).find(|&p| {
            let p = usize::try_from(p).unwrap_or(usize::MAX);
            p < w.p.part_count && w.p.part_node(p) == node && w.p.part_model(p) == model
        }).unwrap_or(-1)
    }

    /// The parts of object `id` by those names, below 0 for one that it has not.
    pub(in crate::alloy::db) fn parts_named(&self, w: &World, id: u32, names: &[u32], to: &mut [i32]) -> Result<(), Need> {
        for (to, &same) in to.iter_mut().zip(names) {
            *to = self.part_named(w, id, Name { spelt: 0, same })?;
        }
        Ok(())
    }

    /// The part of object `id` by that name.
    fn part_named(&self, w: &World, id: u32, name: Name) -> Result<i32, Need> {
        if !w.x.lives(id) {
            return Ok(-1);
        }
        let i = index(id);
        let of = w.p.obj_model(i);
        let Some(node) = self.model(of, -1, i as i32)?.and_then(|m| m.find(name.same)) else { return Ok(-1) };
        Ok(Self::part_of(w, w.x.obj_part_first(i), w.x.obj_part_count(i), of, node))
    }

    /// The part a bone's name speaks of: in the tree of whoever wears it first, then in its own. Below 0 for none.
    pub(super) fn bone_named(&self, w: &World, root: u32, own: u32, name: Name) -> Result<i32, Need> {
        if name.is_none() {
            return Ok(-1);
        }
        if name.is_root() {
            let i = index(root);
            let first = w.x.obj_part_first(i);
            return Ok(if w.x.obj_part_count(i) > 0 && w.x.live_part(first).is_some() { first } else { -1 });
        }
        match self.part_named(w, root, name)? {
            p if p < 0 && root != own => self.part_named(w, own, name),
            p => Ok(p),
        }
    }

    /// Where part `p` lies at rest in the tree of whoever wears it: as the files have it and not as it is posed.
    pub(super) fn rest_of(&self, w: &World, p: usize) -> Result<Option<Mat>, Need> {
        let (mut m, mut p) = (ONE, p);
        for _ in 0..DEEP {
            if p >= w.p.part_count || !w.p.part_lives(p) {
                return Ok(None);
            }
            let Some(node) = self.part_model(w, p)?.and_then(|m| m.node(w.p.part_node(p))) else { return Ok(None) };
            m = times(&m, &node.local);
            if let Ok(up) = usize::try_from(w.x.part_parent(p)) {
                p = up;
                continue;
            }
            let obj = w.p.part_obj(p);
            if !w.x.lives(obj) || w.x.obj_seam_flags(index(obj)) & w.x.shell.piece == 0 || !w.x.lives(w.x.obj_attach_to(index(obj))) {
                return Ok(Some(m));
            }
            match usize::try_from(w.x.obj_attach_part(index(obj))) {
                Ok(on) => p = on,
                Err(_) => return Ok(Some(m)),
            }
        }
        Ok(None)
    }

    /// Makes the table of part `p` what it is now, if it is not. What undoes where the part is, or `None` when it has no palette.
    pub(super) fn seek(&mut self, w: &World, p: usize) -> Result<Option<Mat>, Need> {
        let of = Of { model: w.p.part_model(p), node: w.p.part_node(p), piece: 0 };
        let sewn = self.sewn[p].as_ref().map(|c| (c.piece, c.names.len()));
        let (by, slots, by_node) = match sewn {
            Some((_, n)) => (By::Name, n, false),
            None => match self.own_skin(w, p)? {
                Some(s) => (s.by, s.slots, s.by_node),
                None => return Ok(None),
            },
        };
        if by == By::Nothing || slots == 0 {
            return Ok(None);
        }
        let under = || inverse(&w.x.part_world(p));
        if by == By::Name {
            let Some(under) = under() else { return Ok(None) };
            return Ok(self.named_table(w, p, Of { piece: sewn.map_or(0, |s| s.0), ..of }, slots)?.then_some(under));
        }
        let obj = w.p.part_obj(p);
        if !w.x.lives(obj) {
            return Ok(None);
        }
        let root = if by_node { w.tree_root(index(obj)) } else { index(obj) };
        let (first, n) = (w.x.obj_part_first(root), w.x.obj_part_count(root));
        let numbers = if !by_node { of.model } else { usize::try_from(first).ok().filter(|_| n > 0).map_or(0, |p| w.p.part_model(p)) };
        if numbers == 0 {
            return Ok(None);
        }
        let Some(under) = under() else { return Ok(None) };
        let key = Key { of, root: w.x.objects().id_at(root), made: self.trees[root], numbers, first, n };
        if self.tables[p].as_ref().is_some_and(|t| t.key == key) {
            return Ok(Some(under));
        }
        let mut t = self.table(p);
        if let Ok(Some(skin)) = self.own_skin(w, p) {
            for b in &skin.bones {
                let bone = if b.node < 0 || b.dead { -1 } else { Self::part_of(w, first, n, numbers, b.node) };
                t.push(bone, if bone < 0 { ONE } else { b.bind });
            }
        }
        t.key = key;
        self.tables[p] = Some(t);
        Ok(Some(under))
    }

    /// The table of part `p`, to be filled anew; what was written last by it stays known.
    fn table(&mut self, p: usize) -> Box<Table> {
        let mut t = self.tables[p].take().unwrap_or_else(|| {
            let mut t = self.spare.pop().unwrap_or_else(|| Box::new(Table::new()));
            t.tail = (-1, 0);
            t
        });
        t.slots = 0;
        t.more.clear();
        t
    }

    /// As [`Self::seek`], for a part whose bones have names. Whether it has a table.
    pub(super) fn named_table(&mut self, w: &World, p: usize, of: Of, slots: usize) -> Result<bool, Need> {
        let obj = w.p.part_obj(p);
        if !w.x.lives(obj) || slots == 0 {
            return Ok(false);
        }
        let root = w.tree_root(index(obj));
        let id = w.x.objects().id_at(root);
        let key = Key { of, root: id, made: self.trees[root], numbers: 0, first: w.x.obj_attach_part(index(obj)), n: 0 };
        if self.tables[p].as_ref().is_some_and(|t| t.key == key) {
            return Ok(true);
        }
        // (a model that is not stated yet is asked for before anything is changed or counted)
        let Some(mesh) = self.rest_of(w, p)? else { return Ok(false) };
        let mut lost = Vec::new();
        let mut t = self.spare.pop().unwrap_or_else(|| Box::new(Table::new()));
        (t.slots, t.key, t.tail) = (0, key, (-1, 0));
        t.more.clear();
        let found = self.find_named(w, p, [id, obj], slots, &mesh, &mut t, &mut lost);
        if found.is_err() {
            self.spare.push(t);
            return found.map(|()| false);
        }
        if let Some(old) = self.tables[p].replace(t) {
            if let Some(t) = &mut self.tables[p] {
                t.tail = old.tail;
            }
            self.spare.push(old);
        }
        for name in lost {
            self.view.lost += 1;
            if self.view.lost_said < SAID {
                self.view.lost_said += 1;
                self.say(Said { what: said::LOST, part: p as i32, name, ..Said::default() });
            }
        }
        Ok(true)
    }

    fn find_named(&self, w: &World, p: usize, [root, own]: [u32; 2], slots: usize, mesh: &Mat, t: &mut Table, lost: &mut Vec<u32>) -> Result<(), Need> {
        let sewn = self.sewn[p].as_ref().filter(|_| t.key.of.piece != 0);
        let skin = if sewn.is_none() { self.own_skin(w, p)? } else { None };
        let (names, binds) = match (sewn, skin) {
            (Some(c), _) => (&c.names[..], &c.binds[..]),
            (None, Some(s)) => (&s.names[..], &s.binds[..]),
            _ => (&[][..], &[][..]),
        };
        for b in 0..slots {
            let name = names.get(b).copied().unwrap_or_default();
            let (mut bone, mut bind) = (self.bone_named(w, root, own, name)?, ONE);
            if bone >= 0 {
                // what the file states it keeps; what it does not is where the two lie at rest
                if let Some(stated) = binds.get(b).copied().flatten() {
                    bind = stated;
                } else if let Some(undone) = self.rest_of(w, bone as usize)?.and_then(|m| inverse(&m)) {
                    bind = times(mesh, &undone);
                } else {
                    bone = -1;
                }
            }
            t.push(bone, bind);
            if bone < 0 && !name.is_none() {
                lost.push(name.spelt);
            }
        }
        Ok(())
    }

    /// The matrices of part `p` by its table, `under` being what undoes where it is itself. What no bone is for stays where it is.
    pub(super) fn fill(&mut self, w: &World, p: usize, to: &mut View64, under: &Mat, slot: Option<(usize, bool)>) {
        let Some(t) = self.tables[p].as_mut() else { return };
        self.view.named += i64::from(t.key.numbers == 0);
        let n = t.slots.min(BONES);
        let (slot, fresh) = slot.map_or((-1, true), |(s, fresh)| (s as i32, fresh));
        let plan = skin_palette_tail_plan(n as u32, slot, fresh, t.tail.0, t.tail.1);
        if plan.fill_tail != 0 {
            to[n..].fill(ONE);
        }
        t.tail = (plan.next_tail_slot, plan.next_tail_limit);
        for (b, to) in to[..n].iter_mut().enumerate() {
            *to = match usize::try_from(t.bones[b]) {
                Ok(bone) if w.p.part_lives(bone) => flat(&times(&times(&t.binds[b], &w.x.part_world(bone)), under)),
                _ => ONE,
            };
        }
    }
}

/// Its last column is that of a matrix that moves things, whatever came out.
#[inline(always)]
fn flat(m: &Mat) -> Mat {
    let mut m = *m;
    (m[3], m[7], m[11], m[15]) = (0.0, 0.0, 0.0, 1.0);
    m
}
