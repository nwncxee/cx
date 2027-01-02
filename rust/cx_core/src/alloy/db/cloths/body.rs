//! The body that a worn strand keeps out of: a capsule for each limb of whoever wears it, and of what is grafted onto him. What a skin adds to it is in
//! [`super::strands`].

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ops::Range;

use super::facts::{Rig, vecs};
use super::strands::{Made, Offer, Strand};
use super::swing::wearer;
use super::{Hung, Models, Place, Work};
use crate::alloy::db::anim::{DANGLY_PATH_RIGGED, PART_KIND_DANGLY, PART_KIND_MESH, PART_KIND_SKIN, dangly_body_hash_mix};
use crate::alloy::db::skins::Need;
use crate::alloy::db::steps::{World, index};
use crate::alloy::db::transforms::{Mat, V3};
use crate::alloy::sims::{DANGLY_MAX_CAPSULES, Mat4F, Vec3F, dangly_body_add_box};

/// How deep the pieces of a body lie in one another: its limbs, and what is grafted onto those.
const DEEP: usize = 3;

const NONE: Vec3F = Vec3F { x: 0.0, y: 0.0, z: 0.0 };

/// What the capsules were made of. While all of it is the same, they are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Key {
    wearer: u32,
    own: u32,
    made: u32,
    tree: u32,
}

pub struct Body {
    key: Key,
    pub a: [Vec3F; DANGLY_MAX_CAPSULES],
    pub b: [Vec3F; DANGLY_MAX_CAPSULES],
    pub r: [f32; DANGLY_MAX_CAPSULES],
    pub n: usize,
    /// Limbs there was no room for.
    pub dropped: i32,
    /// By capsule, whether it is a leg, which a sheet is kept out of wherever it hangs.
    pub firm: u32,
    /// Which way the strand is from the wearer, when it is a sheet on their shoulders and not hair.
    pub back: Option<V3>,
    /// The same capsules were elsewhere in the last walk, and where.
    pub moved: bool,
    pub was_a: [Vec3F; DANGLY_MAX_CAPSULES],
    pub was_b: [Vec3F; DANGLY_MAX_CAPSULES],
    /// The walk it was looked at for, until the strand goes on in that, and whether all of it was as before.
    looked: Option<i32>,
    kept: bool,
}

const _: () = assert!(DANGLY_MAX_CAPSULES <= u32::BITS as usize);

impl Body {
    pub const NONE: Self = Self {
        key: Key { wearer: 0, own: 0, made: 0, tree: 0 }, a: [NONE; DANGLY_MAX_CAPSULES], b: [NONE; DANGLY_MAX_CAPSULES], r: [0.0; DANGLY_MAX_CAPSULES], n: 0, dropped: 0, firm: 0, back: None, moved: false,
        was_a: [NONE; DANGLY_MAX_CAPSULES], was_b: [NONE; DANGLY_MAX_CAPSULES], looked: None, kept: false,
    };

    /// The capsules are another's from now on, or are made anew.
    pub fn forget(&mut self) {
        self.key = Key::default();
    }

    /// The box from `lo` to `hi` is in the way when it is as thick as a limb. Which capsule was made of it.
    pub(super) fn add(&mut self, lo: V3, hi: V3, world: &Mat, firm: bool) -> Option<usize> {
        let c = dangly_body_add_box(vecs(&[lo])[0], vecs(&[hi])[0], &Mat4F { m: *world }, self.n);
        self.dropped += i32::from(c.dropped);
        if c.accepted == 0 { None } else { self.put(c.a, c.b, c.radius, firm) }
    }

    pub(super) fn put(&mut self, a: Vec3F, b: Vec3F, r: f32, firm: bool) -> Option<usize> {
        let k = self.n;
        if k >= DANGLY_MAX_CAPSULES {
            self.dropped += 1;
            return None;
        }
        (self.a[k], self.b[k], self.r[k]) = (a, b, r);
        self.firm |= u32::from(firm) << k;
        self.n += 1;
        Some(k)
    }
}

/// A limb: a mesh that is rigid or swings, or a skin, which is several.
fn is_limb(w: &World, p: usize) -> bool {
    matches!(w.p.part_kind(p), PART_KIND_MESH | PART_KIND_DANGLY | PART_KIND_SKIN)
}

fn is_drawn(w: &World, at: &Place, p: usize) -> bool {
    w.part_enabled(p) && at.shape(w, p).is_some()
}

/// A number that is another when a limb of `obj`'s tree appears or goes, or something is grafted onto it.
fn tree_of(w: &World, at: &Place, obj: u32, own: u32, deep: usize) -> u32 {
    if deep > DEEP || !w.x.lives(obj) {
        return 0;
    }
    let (o, mix) = (index(obj), dangly_body_hash_mix);
    let visible = at.visible(w, o);
    let mut h = mix(2_166_136_261 ^ obj, u32::from(visible));
    if obj != own && visible {
        h = mix(h, w.x.obj_part_first(o) as u32);
        h = mix(h, w.x.obj_part_count(o) as u32);
        for p in w.x.parts_of(o).filter(|&p| is_limb(w, p)) {
            h = mix(h, (p as u32) << 1 | u32::from(is_drawn(w, at, p)));
        }
    }
    let mut pieces = w.p.links().pieces(o as u32);
    while let Some(c) = pieces.step(&mut w.p.links()) {
        h = mix(h, tree_of(w, at, c, own, deep + 1));
    }
    h
}

/// Makes the capsules of the rigid parts, and says by `offers` what there is. Whether any of it is a skin.
fn limbs(w: &World, at: &Place, body: &mut Body, offers: &mut Vec<Offer>, obj: u32, own: u32, deep: usize) -> bool {
    if deep > DEEP || !w.x.lives(obj) {
        return false;
    }
    let (o, mut skinned) = (index(obj), false);
    if obj != own && at.visible(w, o) {
        for p in w.x.parts_of(o).filter(|&p| is_limb(w, p) && is_drawn(w, at, p)) {
            let made = if w.p.part_kind(p) == PART_KIND_SKIN {
                skinned = true;
                Made::Skin
            } else {
                let (lo, hi) = at.part_box(w, p);
                body.add(lo, hi, &w.x.part_world(p), false).map_or(Made::Nothing, Made::Capsule)
            };
            offers.push(Offer { part: p, made });
        }
    }
    let mut pieces = w.p.links().pieces(o as u32);
    while let Some(c) = pieces.step(&mut w.p.links()) {
        skinned |= limbs(w, at, body, offers, c, own, deep + 1);
    }
    skinned
}

impl Work {
    /// Looks at whoever wears the strands among `parts`. That is done before anything of those goes on, for a model may have to be stated first.
    pub(super) fn bodies(&mut self, w: &World, models: &Models, parts: Range<usize>) -> Result<(), Need> {
        let on = self.view.strand > 0.0;
        for p in parts.filter(|_| on) {
            let node = w.p.part_node(p);
            let hang = models.of(w.p.part_model(p)).filter(|m| m.node(node).is_some_and(|n| n.swings)).and_then(|m| m.hang(node));
            let Some(rig) = hang.and_then(|h| h.rig.as_ref()).filter(|r| r.strand && self.path(r.class, true, false) == DANGLY_PATH_RIGGED) else { continue };
            if w.part_enabled(p)
                && w.p.part_merged(p) == 0
                && let Some(who) = wearer(w, p)
            {
                self.with(p, |work, h| work.look_at_wearer(w, p, h, rig, who))?;
            }
        }
        Ok(())
    }

    /// The body of `wearer` around the strand that part `p` is. Made anew when they were composed since, or something of them is another.
    fn look_at_wearer(&mut self, w: &World, p: usize, h: &mut Hung, rig: &Rig, wearer: u32) -> Result<(), Need> {
        let body = h.body.get_or_insert_with(|| Box::new(Body::NONE));
        if body.looked == Some(self.pass) {
            return Ok(());
        }
        let own = w.x.part_obj(p);
        let made = w.xf().row(index(wearer)).map_or(0, |r| r.tree_gen);
        let key = Key { wearer, own, made, tree: tree_of(w, &self.at, wearer, own, 0) };
        if body.key == key {
            (body.looked, body.kept, body.moved) = (Some(self.pass), true, false);
            return Ok(());
        }
        // (what there was stays as it is until nothing has to be stated any more)
        let (next, offers) = (&mut self.next, &mut self.offers);
        (next.n, next.dropped, next.firm, next.back) = (0, 0, 0, None);
        offers.clear();
        if limbs(w, &self.at, next, offers, wearer, own, 0) || rig.sheet.is_some() {
            next.in_the_way(w, &Strand::new(wearer, p, rig), offers)?;
        }
        next.moved = (body.key.wearer, body.key.tree, body.n) == (key.wearer, key.tree, next.n);
        (next.was_a, next.was_b) = (body.a, body.b);
        (next.key, next.looked, next.kept) = (key, Some(self.pass), false);
        core::mem::swap(body, next);
        Ok(())
    }

    /// The strand of `h` goes on among what was found in its way.
    pub(super) fn meets(&mut self, h: &mut Hung) {
        let Some(body) = &mut h.body else { return };
        body.looked = None;
        let view = &mut *self.view;
        view.strands += 1;
        view.capsules += body.n as i32;
        if body.kept {
            view.bodies_kept += 1;
        } else {
            view.capsules_dropped += body.dropped;
        }
    }
}
