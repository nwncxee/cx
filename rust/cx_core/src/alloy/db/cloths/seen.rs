//! What is known of a part and of all of them together, as numbers that C# reads: its checks, and whoever asks for the vertices a mesh has now.

use super::Cloths;
use super::cells::{Cell, KINDS};
use super::facts::places;
use super::forms::Got;
use crate::alloy::db::skins::Many;
use crate::alloy::db::transforms::{Quat, V3};
use crate::alloy::sims::{QuatXyzw, Vec3F, Vec4F};

/// What is known of a part. All of it is good until the next call that changes anything; what it has nothing of is nought.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Seen {
    pub cell: Cell,
    pub reach: f32,
    /// An animation has it, and for how long that has held it at rest.
    pub held: i32,
    pub rest_for: f32,
    /// Of its joints, when it has any: whether they hung anywhere yet, where and how, by how much they moved in the last step, where they are, how fast,
    /// and where they were drawn.
    pub joints: i32,
    pub joints_seeded: i32,
    pub joints_moved: f32,
    pub joints_pos: V3,
    pub joints_turn: Quat,
    pub joints_scale: f32,
    pub joints_x: Many<V3>,
    pub joints_v: Many<V3>,
    pub joints_drawn: Many<V3>,
    /// The same of its vertices, when they swing one by one.
    pub stock: i32,
    pub stock_seeded: i32,
    pub stock_acc: f32,
    pub stock_pos: V3,
    pub stock_turn: Quat,
    pub stock_now: Many<V3>,
    pub stock_was: Many<V3>,
    pub stock_v: Many<V3>,
    pub fade_left: f32,
    pub fade_past: Many<V3>,
    pub wall: i32,
    pub wall_ready: i32,
    pub wall_due: i64,
    pub plane: Many<Vec4F>,
    pub edges: [Many<Vec4F>; 3],
    pub first: Many<i32>,
    pub count: Many<i32>,
    pub pair_face: Many<i32>,
    pub pair_clear: Many<f32>,
    pub body: i32,
    pub body_dropped: i32,
    pub body_a: Many<V3>,
    pub body_b: Many<V3>,
    pub body_r: Many<f32>,
    pub form: i32,
    pub got: Got,
    pub form_now: Many<V3>,
    pub form_uv: Many<[f32; 2]>,
}

/// The slots that were cut into cells, how many of these lie free by their size, and the parts that have vertices of their own.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Store {
    pub pages: Many<i32>,
    pub free: [i32; KINDS],
    pub forms: Many<u32>,
}

fn many<T>(v: &[T]) -> Many<T> {
    Many { at: v.as_ptr(), n: v.len() as i32 }
}

fn vecs(v: &[Vec3F]) -> Many<V3> {
    many(places(v))
}

fn turn(q: QuatXyzw) -> Quat {
    [q.x, q.y, q.z, q.w]
}

impl Cloths {
    /// What is known of part `p`.
    pub fn seen(&self, p: usize) -> Seen {
        // SAFETY: numbers, and pointers to nothing.
        let mut s: Seen = unsafe { core::mem::zeroed() };
        s.reach = self.work.cells.reach.get(p).copied().unwrap_or(0.0);
        let Some(h) = self.part(p) else { return s };
        (s.cell, s.held, s.rest_for) = (h.cell, h.held.into(), h.rest_for);
        if let Some(j) = &h.joints {
            let t = &j.head;
            (s.joints, s.joints_seeded, s.joints_moved, s.joints_scale) = (1, t.seeded.into(), t.moved, t.prev_scale);
            (s.joints_pos, s.joints_turn) = ([t.prev_pos.x, t.prev_pos.y, t.prev_pos.z], turn(t.prev_rot));
            (s.joints_x, s.joints_v, s.joints_drawn) = (vecs(&j.x), vecs(&j.v), vecs(&j.published));
        }
        if let Some(j) = &h.stock {
            let t = &j.head;
            (s.stock, s.stock_seeded, s.stock_acc) = (1, t.seeded.into(), t.acc);
            (s.stock_pos, s.stock_turn) = ([t.prev_pos.x, t.prev_pos.y, t.prev_pos.z], turn(t.prev_rot));
            (s.stock_now, s.stock_was, s.stock_v) = (vecs(&j.now), vecs(&j.was), vecs(&j.v));
        }
        if let Some(f) = &h.fade {
            (s.fade_left, s.fade_past) = (f.left, vecs(&f.past));
        }
        if let Some(w) = &h.walls {
            let f = &w.faces;
            let (n, pairs) = (f.faces as usize, f.pairs as usize);
            (s.wall, s.wall_ready, s.wall_due) = (1, w.ready.into(), w.due);
            (s.plane, s.edges) = (many(&f.plane[..n]), [0, 1, 2].map(|k| many(&f.edges[k][..n])));
            (s.first, s.count, s.pair_face, s.pair_clear) = (many(&f.first), many(&f.count), many(&f.pair_face[..pairs]), many(&f.pair_clear[..pairs]));
        }
        if let Some(b) = &h.body {
            (s.body, s.body_dropped) = (1, b.dropped);
            (s.body_a, s.body_b, s.body_r) = (vecs(&b.a[..b.n]), vecs(&b.b[..b.n]), many(&b.r[..b.n]));
        }
        if let Some(f) = &h.form {
            (s.form, s.got, s.form_now, s.form_uv) = (1, f.got, vecs(&f.now), many(&f.uv));
        }
        s
    }

    pub fn store(&self) -> Store {
        let work = &self.work;
        Store { pages: many(&work.cells.pages), free: work.cells.spare(), forms: many(&work.forms) }
    }

    /// The vertices of part `p` as they are now, when they are its own.
    pub fn form_of(&self, p: usize) -> &[V3] {
        self.part(p).and_then(|h| h.form.as_ref()).map_or(&[], |f| places(&f.now))
    }
}
