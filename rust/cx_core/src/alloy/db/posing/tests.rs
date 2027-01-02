use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use super::curve::{bends, segment, turn_at, turns};
use super::sample::{Keys, UNASKED};
use super::tracks::{NO_REST, Track};
use super::world::{STATIC, index};
use super::*;
use crate::alloy::db::anim::CTL_ALPHA;
use crate::alloy::db::emitters::{CHANNELS, Emitters};
use crate::alloy::db::piece_links::PieceCounts;
use crate::alloy::db::record_table::RecordTable;
use crate::alloy::db::transforms::Row;
use crate::anim::curves::{eval_position, eval_turn};

mod curves;
mod limits;
mod step;

/// A store that is soon full.
pub(crate) const SMALL: Limits = Limits { kept: ROOM, kept_rows: 48, most: 4 * ROOM, most_rows: 96, in_use: 4, pass_rows: 8, pass_bytes: ROOM / 8 };
pub(crate) const ROOM: usize = if cfg!(miri) { 1 << 14 } else { 1 << 16 };

pub(crate) struct Std;
impl Maths for Std {
    fn sin(x: f32) -> f32 {
        x.sin()
    }
    fn cos(x: f32) -> f32 {
        x.cos()
    }
    fn acos(x: f32) -> f32 {
        x.acos()
    }
    fn atan2(y: f32, x: f32) -> f32 {
        y.atan2(x)
    }
}

/// A track of `columns` numbers a key.
#[derive(Clone, Debug)]
pub(crate) struct Said {
    pub(crate) kind: i32,
    pub(crate) columns: i32,
    pub(crate) bezier: bool,
    pub(crate) times: Vec<f32>,
    pub(crate) values: Vec<f32>,
}

pub(crate) fn track(kind: i32, columns: i32, times: &[f32], values: &[f32]) -> Said {
    Said { kind, columns, bezier: false, times: times.to_vec(), values: values.to_vec() }
}

impl Said {
    fn varies(&self) -> bool {
        self.values.chunks(self.columns.max(1) as usize).any(|v| *v != self.values[..v.len()])
    }
}

/// A node, of a model or of an animation: what it is called, and which node is above it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Named {
    pub(crate) name: u32,
    pub(crate) up: i32,
    pub(crate) morphs: bool,
    pub(crate) tracks: Vec<Said>,
}

pub(crate) fn node(name: u32, up: i32, tracks: Vec<Said>) -> Named {
    Named { name, up, morphs: false, tracks }
}

/// A scene of its own, and C# behind it, which knows the models and the animations by their names.
pub(crate) struct Stage {
    pub(crate) w: World,
    pub(crate) p: Posing,
    mem: Vec<(*mut u8, Layout)>,
    /// Models by id, from 1 on; of each node the kind of its part and what it rests at.
    pub(crate) models: Vec<Vec<(Named, u8, Rest)>>,
    pub(crate) anims: Vec<Vec<Named>>,
    /// The ids the animations have as C# knows them, which may be of ones that went.
    pub(crate) stated: BTreeMap<usize, u64>,
    pub(crate) asked: Vec<i32>,
    pub(crate) morphed: bool,
    /// Each pose is in a pass of its own, except when this is not 0.
    pub(crate) pass: u32,
}

use core::alloc::Layout;

impl Stage {
    pub(crate) fn new(objects: usize, parts: usize) -> Self {
        Self::within(SMALL, objects, parts)
    }

    pub(crate) fn within(limits: Limits, objects: usize, parts: usize) -> Self {
        let mut mem = Vec::new();
        fn col<T>(mem: &mut Vec<(*mut u8, Layout)>, n: usize) -> *mut T {
            let l = Layout::array::<T>(n).expect("small").align_to(64).expect("small");
            // SAFETY: it has a size.
            let at = unsafe { alloc::alloc::alloc_zeroed(l) };
            mem.push((at, l));
            at.cast()
        }
        let m = &mut mem;
        let tables: *mut RecordTable = col(m, 2);
        let (emitters, counts): (*mut Emitters, *mut PieceCounts) = (col(m, 1), col(m, 1));
        // SAFETY: room for each, written once and dropped with the stage.
        unsafe {
            tables.write(RecordTable::new(objects, false, true));
            tables.add(1).write(RecordTable::new(parts, true, false));
            emitters.write(Emitters::new(parts));
            counts.write(PieceCounts::default());
        }
        let w = World {
            // SAFETY: as above.
            objects: tables, parts: unsafe { tables.add(1) }, emitters, object_count: objects, part_count: parts, rows: col::<Row>(m, objects),
            obj_model: col::<u32>(m, objects), obj_part_first: col::<i32>(m, objects), obj_part_count: col::<i32>(m, objects), obj_attach_part: col::<i32>(m, objects),
            obj_flags: col::<u16>(m, objects), piece_head: col::<u32>(m, objects), piece_next: col::<u32>(m, objects), piece_counts: counts, part_obj: col::<u32>(m, parts),
            part_model: col::<u32>(m, parts), part_node: col::<i32>(m, parts), part_merged: col::<u8>(m, parts), part_kind: col::<u8>(m, parts), part_pos: col(m, parts),
            part_rot: col(m, parts), part_scale: col(m, parts), part_alpha: col(m, parts), part_self_illum: col(m, parts), part_lit_colour: col(m, parts), part_lit_radius: col(m, parts),
            part_lit_mul: col(m, parts), part_lit_anim: col(m, parts),
        };
        Self { w, p: Posing::within(limits), mem, models: vec![], anims: vec![], stated: BTreeMap::new(), asked: vec![], morphed: false, pass: 0 }
    }

    pub(crate) fn set<T>(&self, col: *const T, i: usize, v: T) {
        // SAFETY: only ever given a column of the world and a row of it.
        unsafe { col.cast_mut().add(i).write(v) };
    }

    pub(crate) fn model(&mut self, nodes: Vec<(Named, u8, Rest)>) -> u32 {
        self.models.push(nodes);
        self.models.len() as u32
    }

    /// A model of meshes that rest at nothing, a chain of `names`.
    pub(crate) fn chain(&mut self, names: &[u32]) -> u32 {
        self.model(names.iter().enumerate().map(|(k, &n)| (node(n, k as i32 - 1, vec![]), PART_KIND_MESH, NO_REST)).collect())
    }

    pub(crate) fn make(&mut self, model: u32) -> u32 {
        let nodes = &self.models[model as usize - 1];
        // SAFETY: nobody else has the tables.
        let (id, first) = unsafe { ((*self.w.objects).alloc(), (*self.w.parts).alloc_run(nodes.len()).expect("room")) };
        let (i, w) = (index(id), self.w);
        self.set(w.obj_model, i, model);
        self.set(w.obj_part_first, i, first as i32);
        self.set(w.obj_part_count, i, nodes.len() as i32);
        self.set(w.obj_attach_part, i, -1);
        self.set(w.obj_flags, i, 0);
        self.set(w.piece_head, i, 0);
        self.set(w.piece_next, i, 0);
        self.set(w.rows, i, Row::default());
        for (k, (_, kind, _)) in nodes.iter().enumerate() {
            let p = first + k;
            self.set(w.part_obj, p, id);
            self.set(w.part_model, p, model);
            self.set(w.part_node, p, k as i32);
            self.set(w.part_merged, p, 0);
            self.set(w.part_kind, p, *kind);
            self.set(w.part_pos, p, [0.0; 3]);
            self.set(w.part_rot, p, [0.0, 0.0, 0.0, 1.0]);
            self.set(w.part_scale, p, 1.0);
            self.set(w.part_alpha, p, 1.0);
            self.set(w.part_self_illum, p, [0.0; 3]);
            self.set(w.part_lit_anim, p, 0);
        }
        self.settle();
        id
    }

    pub(crate) fn drop(&mut self, id: u32) {
        let i = index(id);
        for p in self.w.parts_of(i) {
            // SAFETY: nobody else has the tables.
            unsafe { (*self.w.emitters).forget(p as i32) };
        }
        // SAFETY: as above.
        unsafe {
            (*self.w.parts).free_run(self.w.obj_part_first(i) as usize, |_| false);
            (*self.w.objects).free(id, |_| false);
        }
    }

    /// `piece` hangs on part `k` of `on`, before what already does.
    pub(crate) fn wear(&mut self, on: u32, k: usize, piece: u32) {
        let (i, c) = (index(on), index(piece));
        self.set(self.w.obj_attach_part, c, self.part(on, k) as i32);
        self.set(self.w.piece_next, c, self.w.piece_head(i));
        self.set(self.w.piece_head, i, piece);
    }

    pub(crate) fn part(&self, id: u32, k: usize) -> usize {
        self.w.parts_of(index(id)).start + k
    }

    /// Everything marked was looked at.
    pub(crate) fn settle(&mut self) {
        // SAFETY: nobody else has the tables.
        unsafe {
            (*self.w.objects).take_dirty();
            (*self.w.parts).take_dirty();
        }
    }

    pub(crate) fn marks(&self, p: usize) -> u32 {
        // SAFETY: as above.
        unsafe { (*self.w.parts).dirty_at(p) }
    }

    pub(crate) fn object_marks(&self, id: u32) -> u32 {
        // SAFETY: as above.
        unsafe { (*self.w.objects).dirty_at(index(id)) }
    }

    pub(crate) fn state(&mut self, a: usize) -> u64 {
        if let Some(&id) = self.stated.get(&a)
            && self.p.tracks.anim(id).is_some()
        {
            return id;
        }
        let nodes: Vec<NodeIn> = self.anims[a].iter().map(|n| NodeIn { tracks: n.tracks.len() as i32, morphs: n.morphs.into(), places: n.morphs.into(), uv: 0, period: 1.0 }).collect();
        let shapes: Vec<ShapeIn> = self.anims[a].iter().filter(|n| n.morphs).map(|_| ShapeIn { at: [1.0f32, 2.0, 3.0].as_ptr(), n: 1, pad: 0 }).collect();
        let tracks: Vec<TrackIn> = self.anims[a].iter().flat_map(|n| &n.tracks).map(stated).collect();
        // SAFETY: each says how much it has.
        let id = unsafe { self.p.tracks.state(&nodes, &tracks, &shapes) };
        self.stated.insert(a, id);
        id
    }

    /// By node of the animation the model's of that name, from `root` on, as far down as the animation goes.
    pub(crate) fn binds(&self, a: usize, root: usize, model: u32) -> Vec<i32> {
        let nodes = &self.anims[a];
        (0..nodes.len())
            .map(|k| {
                let (mut up, mut below) = (k as i32, false);
                while up >= 0 && !below {
                    below = up as usize == root;
                    up = nodes[up as usize].up;
                }
                let found = self.models[model as usize - 1].iter().position(|m| m.0.name == nodes[k].name);
                if below { found.map_or(-1, |m| m as i32) } else { -1 }
            })
            .collect()
    }

    /// The child of node `under` of animation `a` that is called like the root of `model`.
    pub(crate) fn child(&self, a: usize, under: i32, model: u32) -> Option<usize> {
        let name = self.models[model as usize - 1][0].0.name;
        self.anims[a].iter().position(|n| n.up == under && n.name == name)
    }

    fn fit(&mut self, a: usize, root: usize, model: u32) -> u64 {
        let node = self.binds(a, root, model);
        let bound = node.iter().filter(|&&n| n >= 0).count() as i32;
        let rests: Vec<Rest> = self.models[model as usize - 1].iter().enumerate().map(|(k, m)| Rest { node: k as i32, ..m.2 }).collect();
        let anim = self.state(a);
        self.p.head.request.anim = anim;
        self.p.fit(model, anim, &node, bound, self.models[model as usize - 1].len(), &rests)
    }

    /// Poses `id` by animation `a`, and answers what it is asked.
    pub(crate) fn pose(&mut self, id: u32, a: usize, t: f32, weight: f32) -> Vec<i32> {
        self.pose_as(a, Request { obj: index(id) as i32, t, scale: 1.0, w: weight, driven: 1, ..Request::default() })
    }

    /// Does what the pose of animation `a` asks.
    pub(crate) fn answer(&mut self, a: usize, what: i32) {
        self.asked.push(what);
        assert!(self.asked.len() < 10_000, "it asks without end");
        let q = self.p.head.question;
        let fit = match what {
            ask::FIT => self.fit(a, 0, q.model),
            ask::PIECE if q.node < 0 => self.fit(a, 0, q.model),
            ask::PIECE => self.child(a, q.node, q.model).map_or(0, |root| self.fit(a, root, q.model)),
            ask::MORPH => u64::from(self.morphed),
            _ => unreachable!("it asks what C# knows"),
        };
        self.p.head.question.fit = fit;
    }

    pub(crate) fn pose_as(&mut self, a: usize, r: Request) -> Vec<i32> {
        let pass = if self.pass == 0 { self.p.tracks.now.0 + 1 } else { self.pass };
        self.p.head.request = Request { anim: self.stated.get(&a).copied().unwrap_or(0), pass, ..r };
        let w = self.w;
        let mut what = self.p.pose::<Std>(&w);
        while what != ask::NOTHING {
            self.answer(a, what);
            what = self.p.answered::<Std>(&w);
        }
        self.p.moved()
    }
}

pub(crate) fn stated(t: &Said) -> TrackIn {
    TrackIn {
        times: t.times.as_ptr(), values: t.values.as_ptr(), times_n: t.times.len() as i32, values_n: t.values.len() as i32, kind: t.kind, columns: t.columns, bezier: t.bezier.into(),
        varies: t.varies().into(), pad: [0; 6],
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        // SAFETY: each was made in `new` and nobody has it any more.
        unsafe {
            self.w.objects.drop_in_place();
            self.w.parts.drop_in_place();
            self.w.emitters.drop_in_place();
            for &(at, l) in &self.mem {
                alloc::alloc::dealloc(at, l);
            }
        }
    }
}
