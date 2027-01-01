//! The body that a worn strand keeps out of: a capsule for each limb of whoever wears it, and of what is grafted onto him.

use super::{Hung, Place};
use crate::alloy::db::anim::dangly_body_hash_mix;
use crate::alloy::db::steps::{World, index};
use crate::alloy::db::transforms::Mat;
use crate::alloy::sims::{DANGLY_MAX_CAPSULES, Mat4F, Vec3F, dangly_body_add_box};

/// How deep the pieces of a body lie in one another: its limbs, and what is grafted onto those.
const DEEP: usize = 3;
/// `PartKind.Mesh` and `PartKind.Dangly`.
const MESH: u8 = 1;
const DANGLY: u8 = 3;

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
}

impl Body {
    pub const NONE: Self = Self { key: Key { wearer: 0, own: 0, made: 0, tree: 0 }, a: [NONE; DANGLY_MAX_CAPSULES], b: [NONE; DANGLY_MAX_CAPSULES], r: [0.0; DANGLY_MAX_CAPSULES], n: 0, dropped: 0 };

    /// The capsules are another's from now on, or are made anew.
    pub fn forget(&mut self) {
        self.key = Key::default();
    }

    fn add(&mut self, lo: [f32; 3], hi: [f32; 3], world: &Mat) {
        let of = |v: [f32; 3]| Vec3F { x: v[0], y: v[1], z: v[2] };
        let c = dangly_body_add_box(of(lo), of(hi), &Mat4F { m: *world }, self.n);
        if c.accepted == 0 || self.n >= DANGLY_MAX_CAPSULES {
            self.dropped += i32::from(c.dropped);
            return;
        }
        (self.a[self.n], self.b[self.n], self.r[self.n]) = (c.a, c.b, c.radius);
        self.n += 1;
    }
}

/// A limb: a mesh that is rigid or swings.
fn is_limb(w: &World, p: usize) -> bool {
    matches!(w.p.part_kind(p), MESH | DANGLY)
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

fn limbs(w: &World, at: &Place, body: &mut Body, obj: u32, own: u32, deep: usize) {
    if deep > DEEP || !w.x.lives(obj) {
        return;
    }
    let o = index(obj);
    if obj != own && at.visible(w, o) {
        for p in w.x.parts_of(o).filter(|&p| is_limb(w, p) && is_drawn(w, at, p)) {
            let (lo, hi) = at.part_box(w, p);
            body.add(lo, hi, &w.x.part_world(p));
        }
    }
    let mut pieces = w.p.links().pieces(o as u32);
    while let Some(c) = pieces.step(&mut w.p.links()) {
        limbs(w, at, body, c, own, deep + 1);
    }
}

impl super::Work {
    /// The body of `wearer` around the strand that part `p` is. Made anew when he was composed since, or something of him is another.
    pub(super) fn body(&mut self, w: &World, p: usize, h: &mut Hung, wearer: u32) {
        let own = w.x.part_obj(p);
        let made = w.xf().row(index(wearer)).map_or(0, |r| r.tree_gen);
        let key = Key { wearer, own, made, tree: tree_of(w, &self.at, wearer, own, 0) };
        let view = &mut *self.view;
        view.strands += 1;
        let body = h.body.get_or_insert_with(|| alloc::boxed::Box::new(Body::NONE));
        if body.key == key {
            view.bodies_kept += 1;
        } else {
            (body.n, body.dropped) = (0, 0);
            limbs(w, &self.at, body, wearer, own, 0);
            body.key = key;
            view.capsules_dropped += body.dropped;
        }
        view.capsules += body.n as i32;
    }
}
