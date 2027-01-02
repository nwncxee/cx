//! The cloaks that swing by themselves instead of as their animation has them, when `dangly.cloak` says so (docs/spec/dangly-motions.md, section 5d).
//!
//! A cloak is an object of its own that hangs on its wearer and plays his animations. Once they have posed it, and whoever corrects poses has been
//! asked, it is composed, and [`Cloak`] says from there how its twelve bones hang. Their turns are written over those of the animation, which are kept,
//! and put back before the next animation runs: a fade begins from what the parts have.

use alloc::vec::Vec;

use super::world::index;
use super::{Steps, World};
use crate::alloy::db::skins::{Need, bone};
use crate::alloy::db::transforms::{Mat, Quat, V3, math};
use crate::alloy::sims::cloak::{Air, BONES, CAPSULES, CHAINS, Capsule, Cloak, Hung, JOINTS, swings};
use crate::math::{v3_add, v3_dot, v3_len, v3_norm, v3_scale, v3_sub};

/// [`super::Row::cloak`]: nobody looked yet; it is none, or one of a kind that is not known; from [`FIRST`] on, which of them it is.
pub const UNKNOWN: u16 = 0;
pub const NONE: u16 = 1;
const FIRST: usize = 2;

/// From this band on it is too far away for anybody to see.
const FAR: u8 = 2;
/// How long the hem is under the last bone, which has no end of its own, by how long that one is.
const HEM: f32 = 0.92;

/// The limbs of a body from bone to bone, how thick each is by how long it is, how much longer it goes on, and whether the cloth is out of it
/// whatever the animation does. (From the bones of the game's own man: a thigh of 0.45 m is 0.18 m thick, and so are all of them on whoever is smaller
/// or larger.)
const LIMBS: [(usize, usize, f32, f32, bool); 9] = [
    (LTHIGH, LSHIN, 0.2, 0.0, true), (LSHIN, LFOOT, 0.16, 0.0, true), (RTHIGH, RSHIN, 0.2, 0.0, true), (RSHIN, RFOOT, 0.16, 0.0, true),
    (PELVIS, NECK, 0.2, 0.0, false), (LARM, LFOREARM, 0.16, 0.0, false), (RARM, RFOREARM, 0.16, 0.0, false),
    (LFOREARM, LHAND, 0.16, 0.45, false), (RFOREARM, RHAND, 0.16, 0.45, false),
];
const _: () = assert!(LIMBS.len() <= CAPSULES);

const BODY: [u32; 14] = [
    bone::LTHIGH, bone::LSHIN, bone::LFOOT, bone::RTHIGH, bone::RSHIN, bone::RFOOT, bone::PELVIS, bone::NECK, bone::LBICEP, bone::LFOREARM, bone::RBICEP, bone::RFOREARM,
    bone::LHAND, bone::RHAND,
];
const LTHIGH: usize = 0;
const LSHIN: usize = 1;
const LFOOT: usize = 2;
const RTHIGH: usize = 3;
const RSHIN: usize = 4;
const RFOOT: usize = 5;
const PELVIS: usize = 6;
const NECK: usize = 7;
const LARM: usize = 8;
const LFOREARM: usize = 9;
const RARM: usize = 10;
const RFOREARM: usize = 11;
/// (From here on they may be missing.)
const LHAND: usize = 12;
const RHAND: usize = 13;

/// An object as it was when its parts were looked for: while it is that one, they are where they were.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Tree {
    id: u32,
    model: u32,
    first: i32,
    n: i32,
}

impl Tree {
    fn of(w: &World, id: u32) -> Self {
        let i = index(id);
        Self { id, model: w.p.obj_model(i), first: w.x.obj_part_first(i), n: w.x.obj_part_count(i) }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Worn {
    /// Whose place it is; nobody's when that has no model.
    tree: Tree,
    /// What its chains hang on, and their bones.
    collar: usize,
    bones: [[usize; BONES]; CHAINS],
    /// Who wears it and where his bones are, below 0 for one he has not.
    body: Tree,
    limbs: [i32; BODY.len()],
    /// The turns that the animation gave its bones, while others are written over them.
    kept: [[Quat; BONES]; CHAINS],
    over: bool,
    sim: Cloak,
}

/// All of them. Places are used again, and there are as many as there ever were cloaks at once.
#[derive(Debug, Default)]
pub(super) struct Cloaks {
    all: Vec<Worn>,
    free: Vec<u16>,
    /// The air they all hang in: see [`Steps::airs`].
    air: Air,
}

#[cfg(test)]
impl Cloaks {
    /// What the animation gave the bones of the one that a row says is its `k`th.
    pub(super) fn kept(&self, k: usize) -> [[Quat; BONES]; CHAINS] {
        self.all[k - FIRST].kept
    }
}

impl Steps {
    /// The air is looked at anew: when C# calls for something or has answered, and after cloth went on or a mesh was given a form. The clock and the
    /// wind are those that all cloth has in the walk there is. A walk that begins is counted after that, so its cloaks have the wind of the one before
    /// until the air is looked at again.
    pub(super) fn airs(&mut self, w: &World) {
        if self.head.cloaks != 0 {
            let (clock, mean) = w.cloth().air(self.head.frame);
            self.cloaks.air = Air { mean, clock };
        }
    }

    /// Object `i` is another one, or has another tree: whatever was known of its bones is not so any more.
    pub(super) fn cloak_forget(&mut self, i: usize) {
        let was = core::mem::replace(&mut self.rows[i].cloak, UNKNOWN);
        if let Some(k) = usize::from(was).checked_sub(FIRST) {
            self.cloaks.all[k] = Worn::default();
            self.cloaks.free.push(was);
        }
    }

    fn cloak(&mut self, i: usize) -> Option<&mut Worn> {
        let k = usize::from(self.rows[i].cloak).checked_sub(FIRST)?;
        self.cloaks.all.get_mut(k)
    }

    /// The turns of the animation are put back, if others lie over them. Whether they were.
    pub(super) fn cloak_bare(&mut self, w: &World, i: usize) -> bool {
        let Some(c) = self.cloak(i) else { return false };
        if !core::mem::take(&mut c.over) || c.tree != Tree::of(w, c.tree.id) {
            return false;
        }
        for (parts, turns) in c.bones.iter().zip(&c.kept) {
            for (&p, &q) in parts.iter().zip(turns) {
                w.p.put_rot(p, q);
            }
        }
        true
    }

    /// The same of one that swings no more, until it is seen again or the setting is on again.
    pub(super) fn cloak_rests(&mut self, w: &World, i: usize) {
        if self.cloak_bare(w, i) {
            self.moved(w, i);
        }
        if let Some(c) = self.cloak(i) {
            c.sim.rests();
        }
    }

    /// Whether object `i` is a cloak that swings; its bones and those of whoever wears it are looked for when that is not known.
    pub(super) fn cloak_known(&mut self, w: &World, i: usize) -> Result<bool, Need> {
        let on = w.x.obj_attach_to(i);
        if self.rows[i].cloak == NONE || self.rows[i].skin == 0 || !w.x.lives(on) {
            return Ok(false);
        }
        let (tree, body) = (Tree::of(w, w.x.objects().id_at(i)), Tree::of(w, on));
        if let Some(c) = self.cloak(i) {
            if c.tree == tree && c.body == body {
                return Ok(true);
            }
            if c.tree != tree {
                self.cloak_forget(i);
            }
        }
        let skins = w.skin();
        if self.rows[i].cloak == UNKNOWN {
            let mut found = [-1; 1 + BONES * CHAINS];
            skins.parts_named(w, tree.id, &core::array::from_fn::<_, { 1 + BONES * CHAINS }, _>(|k| bone::CLOAK + k as u32), &mut found)?;
            // (one that has some of the chains and not all, as some that players made have, goes on as it is)
            if found.iter().any(|&p| p < 0) {
                self.rows[i].cloak = NONE;
                return Ok(false);
            }
            let at = self.cloaks.free.pop().or_else(|| {
                let at = u16::try_from(self.cloaks.all.len() + FIRST).ok()?;
                self.cloaks.all.push(Worn::default());
                Some(at)
            });
            self.rows[i].cloak = at.unwrap_or(NONE);
            let Some(c) = self.cloak(i) else { return Ok(false) };
            *c = Worn { tree, collar: found[0] as usize, bones: core::array::from_fn(|c| core::array::from_fn(|b| found[1 + c * BONES + b] as usize)), ..Worn::default() };
        }
        let mut limbs = [-1; BODY.len()];
        skins.parts_named(w, on, &BODY, &mut limbs)?;
        let Some(c) = self.cloak(i) else { return Ok(false) };
        (c.body, c.limbs) = (body, limbs);
        c.sim.rests();
        Ok(true)
    }

    /// Cloak `i`, which the animation posed and which was composed so, hangs as it does `dt` later.
    pub(super) fn cloak_swings(&mut self, w: &World, i: usize, dt: f32) {
        let near = self.rows[i].band < FAR;
        let air = w.scene_of(i).is_some_and(|s| w.x.scene_is_world(s) != 0).then_some(self.cloaks.air);
        let Some(c) = self.cloak(i) else { return };
        let collar = w.x.part_world(c.collar);
        let on = c.hung(w, &collar);
        // (somebody without legs is nobody that the game's own cloaks are made for)
        let share = if near && c.limbs[..LHAND].iter().all(|&p| p >= 0) { c.share(&on, &collar) } else { 0.0 };
        if c.sim.step(&on, air.as_ref(), share, dt) <= 0.0 {
            return;
        }
        let turns = c.sim.turns(&on.joints, math::turn_of(&collar), &c.bones.map(|b| b.map(|p| math::turn_of(&w.x.part_world(p)))));
        for (b, to) in turns.iter().enumerate() {
            for (k, &q) in to.iter().enumerate() {
                let p = c.bones[b][k];
                c.kept[b][k] = w.p.part_rot(p);
                w.p.put_rot(p, q);
            }
        }
        c.over = true;
        self.head.cloaks_swung += 1;
        self.moved(w, i);
    }
}

impl Worn {
    fn hung(&self, w: &World, collar: &Mat) -> Hung {
        let mut joints = [[[0.0; 3]; JOINTS]; CHAINS];
        for (to, parts) in joints.iter_mut().zip(&self.bones) {
            for (to, &p) in to.iter_mut().zip(parts) {
                *to = math::place_of(&w.x.part_world(p));
            }
            // the last bone goes on as the one above it does, turned as it is itself
            let last = parts[BONES - 1];
            let [x, y, z] = v3_scale(w.p.part_pos(last), HEM);
            let m = w.x.part_world(last);
            to[BONES] = [0, 1, 2].map(|k| x * m[k] + y * m[4 + k] + z * m[8 + k] + m[12 + k]);
        }
        let stands = w.x.obj_world(index(self.body.id));
        let up = v3_norm(row(&stands, 2));
        let place = |k: usize| usize::try_from(self.limbs[k]).ok().map(|p| math::place_of(&w.x.part_world(p)));
        let (mut limbs, mut n) = ([Capsule::default(); CAPSULES], 0);
        for &(a, b, thick, past, firm) in &LIMBS {
            if let (Some(a), Some(b)) = (place(a), place(b)) {
                let goes = v3_sub(b, a);
                limbs[n] = Capsule { a, b: v3_add(b, v3_scale(goes, past)), r: thick * v3_len(goes), firm };
                n += 1;
            }
        }
        Hung { joints, back: v3_scale(v3_norm(row(collar, 1)), -1.0), up, ground: v3_dot(math::place_of(&stands), up), limbs, limbs_n: n }
    }

    /// How much of it swings, by how high its wearer holds it.
    fn share(&self, on: &Hung, collar: &Mat) -> f32 {
        let (from, mid) = (math::place_of(collar), &on.joints[CHAINS / 2]);
        let long = v3_len(v3_sub(mid[0], from)) + (1..JOINTS).map(|j| v3_len(v3_sub(mid[j], mid[j - 1]))).sum::<f32>();
        swings(v3_dot(from, on.up) - on.ground, long)
    }
}

fn row(m: &Mat, r: usize) -> V3 {
    [m[r * 4], m[r * 4 + 1], m[r * 4 + 2]]
}
