pub(super) use alloc::collections::BTreeMap;
pub(super) use alloc::vec;
pub(super) use alloc::vec::Vec;

pub(super) use super::math::{abs, add, apart, build, place_of, scale_of, sub, times, turn_of};
pub(super) use super::world::{CREATURE, STATIC, index};
pub(super) use super::{Event, FOREIGN, Looks, Mat, NO_PART, Quat, Shell, V3, World, Xforms, ask, cause, event, flag, how, mark, model};
pub(super) use crate::alloy::db::record_table::RecordTable;

pub(crate) const XFORM: u32 = 1;
pub(crate) const ANIM: u32 = 1 << 3;
pub(crate) const TREE: u32 = 1 << 4;
pub(crate) const CREATED: u32 = 1 << 7;

pub(crate) const UNTURNED: Quat = [0.0, 0.0, 0.0, 1.0];
/// A quarter about z, exact enough.
pub(crate) const QUARTER: Quat = [0.0, 0.0, core::f32::consts::FRAC_1_SQRT_2, core::f32::consts::FRAC_1_SQRT_2];
/// `SeamFlag.Composed`, as [`Stage`] says it.
pub(crate) const PIECE: u32 = 1;

pub(crate) fn near(a: V3, b: V3) -> bool {
    sub(a, b).iter().all(|&d| abs(d) < 1e-3)
}

/// A scene of its own, and the engine behind it. Everything is reached by the pointers the world has, for the step does so too.
pub(crate) struct Stage {
    pub(crate) w: World,
    pub(crate) x: Xforms,
    pub(crate) mem: Vec<(*mut u8, Layout)>,
    /// What the engine says of the visual transforms and the behaviours; how often it was asked.
    pub(crate) visual: BTreeMap<u32, (V3, f32, bool)>,
    pub(crate) behaviours: BTreeMap<usize, (i32, V3)>,
    pub(crate) interface: f32,
    pub(crate) asked: Vec<i32>,
}

pub(super) use core::alloc::Layout;

/// What an object's shell has in it: the behaviour, the place, the turn.
pub(crate) const SHELL: usize = 64;

impl Stage {
    pub(crate) fn new(objects: usize, parts: usize) -> Self {
        const SCENES: usize = 4;
        let mut mem = Vec::new();
        fn col<T>(mem: &mut Vec<(*mut u8, Layout)>, n: usize) -> *mut T {
            let l = Layout::array::<T>(n).expect("small").align_to(16).expect("small");
            // SAFETY: it has a size.
            let at = unsafe { alloc::alloc::alloc_zeroed(l) };
            mem.push((at, l));
            at.cast()
        }
        let m = &mut mem;
        let tables: *mut RecordTable = col(m, 3);
        // SAFETY: room for three, written once and dropped with the stage.
        let [o, p, s] = unsafe {
            tables.write(RecordTable::new(objects, false, true));
            tables.add(1).write(RecordTable::new(parts, true, false));
            tables.add(2).write(RecordTable::new(SCENES, false, false));
            [tables, tables.add(1), tables.add(2)]
        };
        let w = World {
            objects: o, parts: p, scenes: s, object_count: objects, part_count: parts, scene_count: SCENES,
            shell: Shell { behaviour: 0, pos: 8, rot: 20, piece: PIECE },
            obj_pos: col(m, objects), obj_rot: col(m, objects), obj_scale: col::<f32>(m, objects), obj_world: col(m, objects), obj_sphere: col(m, objects),
            obj_attach_to: col::<u32>(m, objects), obj_attach_part: col::<i32>(m, objects), obj_attach_mode: col::<u8>(m, objects), obj_part_first: col::<i32>(m, objects),
            obj_part_count: col::<i32>(m, objects), obj_flags: col::<u16>(m, objects), obj_seam_flags: col::<u32>(m, objects), obj_run_root: col::<u32>(m, objects),
            obj_scene: col::<u32>(m, objects), obj_kind: col::<u8>(m, objects), obj_facade: col::<usize>(m, objects), obj_lod_shown: col(m, objects),
            obj_seam_prev: col::<V3>(m, objects), obj_mist_prev: col::<V3>(m, objects), kid_parent: col::<u32>(m, objects), text_offset: col::<V3>(m, objects),
            text_behaviour: col(m, objects), hit_class: col::<u8>(m, objects), hit_radius: col::<f32>(m, objects),
            part_obj: col::<u32>(m, parts), part_parent: col::<i32>(m, parts), part_ref_obj: col::<u32>(m, parts), part_pos: col::<V3>(m, parts), part_rot: col::<Quat>(m, parts),
            part_scale: col::<f32>(m, parts), part_world: col(m, parts), scene_is_world: col::<u8>(m, SCENES),
        };
        // SAFETY: each has a row for every object.
        unsafe {
            let shells: *mut u8 = col::<[u8; SHELL]>(m, objects).cast();
            for i in 0..objects {
                w.obj_facade.cast_mut().add(i).write(shells.add(i * SHELL) as usize);
                w.obj_attach_part.cast_mut().add(i).write(-1);
            }
            (*s).alloc();
            w.scene_is_world.cast_mut().add(1).write(1);
        }
        Self { w, x: Xforms::new(objects, parts), mem, visual: BTreeMap::new(), behaviours: BTreeMap::new(), interface: 1.0, asked: Vec::new() }
    }

    pub(crate) fn set<T>(&self, col: *const T, i: usize, v: T) {
        // SAFETY: only ever given a column of the world and a row of it.
        unsafe { col.cast_mut().add(i).write(v) };
    }

    /// An object at `at` whose parts are each one above the one before, and turned a quarter when `turned`.
    pub(crate) fn make(&mut self, at: V3, parts: usize, turned: bool) -> u32 {
        // SAFETY: nobody else has the tables.
        let (id, first) = unsafe { ((*self.w.objects).alloc(), if parts == 0 { Some(0) } else { (*self.w.parts).alloc_run(parts) }) };
        let (i, first) = (index(id), first.expect("room for its parts"));
        assert!(i != 0, "room for it");
        let w = self.w;
        self.set(w.obj_pos, i, at);
        self.set(w.obj_rot, i, UNTURNED);
        self.set(w.obj_scale, i, 1.0);
        self.set(w.obj_attach_to, i, 0);
        self.set(w.obj_attach_part, i, -1);
        self.set(w.obj_attach_mode, i, 0);
        self.set(w.obj_flags, i, 0);
        self.set(w.obj_seam_flags, i, 0);
        self.set(w.obj_part_first, i, first as i32);
        self.set(w.obj_part_count, i, parts as i32);
        // SAFETY: the scene table's first row, taken in `new`.
        self.set(w.obj_scene, i, unsafe { (*w.scenes).id_at(1) });
        self.behaves(i, 0);
        for k in 0..parts {
            let p = first + k;
            self.set(w.part_obj, p, id);
            self.set(w.part_parent, p, if k == 0 { -1 } else { p as i32 - 1 });
            self.set(w.part_ref_obj, p, 0);
            self.set(w.part_pos, p, [0.0, 0.0, if k == 0 { 0.0 } else { 1.0 }]);
            self.set(w.part_rot, p, if turned && k == 1 { QUARTER } else { UNTURNED });
            self.set(w.part_scale, p, 1.0);
        }
        self.x.seat(&w, i);
        let r = self.x.row(i).expect("a row");
        (r.bound, r.model) = (1.0, model::SOME);
        self.moved(id, CREATED | XFORM);
        id
    }

    pub(crate) fn drop(&mut self, id: u32) {
        let (i, w) = (index(id), self.w);
        self.x.let_go(&w, i);
        self.x.row(i).expect("a row").flags = 0;
        self.visual.remove(&id);
        // SAFETY: as above.
        unsafe {
            if w.obj_part_count(i) > 0 {
                (*w.parts).free_run(w.obj_part_first(i) as usize, |_| false);
            }
            (*w.objects).free(id, |_| false);
        }
    }

    /// As C# says that an object moved.
    pub(crate) fn moved(&mut self, id: u32, d: u32) {
        self.x.row(index(id)).expect("a row").flags |= flag::MOVED;
        self.w.mark_object(index(id), d);
    }

    pub(crate) fn goes(&mut self, id: u32, at: V3) {
        self.set(self.w.obj_pos, index(id), at);
        self.w.mark_object(index(id), XFORM);
    }

    pub(crate) fn part(&self, id: u32, k: usize) -> usize {
        self.w.parts_of(index(id)).start + k
    }

    pub(crate) fn rides(&mut self, id: u32, on: u32, k: usize, mode: u8) {
        let i = index(id);
        self.set(self.w.obj_attach_to, i, on);
        self.set(self.w.obj_attach_part, i, self.part(on, k) as i32);
        self.set(self.w.obj_attach_mode, i, mode);
        self.w.mark_object(i, XFORM);
    }

    pub(crate) fn leaves(&mut self, id: u32) {
        self.set(self.w.obj_attach_to, index(id), 0);
        self.set(self.w.obj_attach_part, index(id), -1);
        self.w.mark_object(index(id), XFORM);
    }

    pub(crate) fn behaves(&mut self, i: usize, word: usize) {
        // SAFETY: a shell begins with that word.
        unsafe { (self.w.obj_facade(i) as *mut usize).write_unaligned(word) };
    }

    /// Does what the call asks.
    pub(crate) fn answer(&mut self, what: i32) {
        self.asked.push(what);
        let a = &mut self.x.head.ask;
        match what {
            ask::BEHAVIOUR => (a.part, a.pos) = self.behaviours.get(&a.word).copied().unwrap_or((FOREIGN, [0.0; 3])),
            ask::VISUAL => {
                let (by, scale, travels) = self.visual.get(&a.id).copied().unwrap_or(([0.0; 3], 1.0, false));
                (a.pos, a.scale, a.travels) = (add(a.pos, by), a.scale * scale, i32::from(travels));
            }
            ask::VISUAL_SCALE => a.scale = self.visual.get(&a.id).map_or(1.0, |v| v.1),
            ask::INTERFACE => a.scale = self.interface,
            _ => unreachable!("it asks what C# knows"),
        }
    }

    /// Answers until the call is done; what it told of.
    pub(crate) fn heard(&mut self, mut what: i32) -> Vec<Event> {
        let w = self.w;
        while what != ask::NOTHING {
            self.answer(what);
            what = self.x.answered(&w);
        }
        let h = &self.x.head;
        // SAFETY: the step's list until it is called again.
        if h.events_n == 0 { Vec::new() } else { unsafe { core::slice::from_raw_parts(h.events, h.events_n as usize) }.to_vec() }
    }

    pub(crate) fn one(&mut self, id: u32, way: u8) -> Vec<Event> {
        let what = self.x.one(&self.w.clone(), index(id), cause::OTHER, way);
        self.heard(what)
    }

    /// As a getter asks; whether it was at rest, and then composing it does nothing indeed.
    pub(crate) fn asked_about(&mut self, id: u32) -> bool {
        let w = self.w;
        let rests = self.x.rests(&w, index(id));
        let state = |s: &mut Self| {
            let (r, h) = (s.row(id), &s.x.head);
            (h.total, h.snaps, h.placed, h.no_part, r.flags, r.marks, r.kid_of, r.kid_head, r.snap_part, s.w.obj_world(index(id)))
        };
        let was = state(self);
        let told = self.one(id, 0);
        assert!(!rests || told.is_empty() && was == state(self), "it was at rest, and something was done");
        rests
    }

    pub(crate) fn pending(&mut self) -> Vec<Event> {
        let what = self.x.pending(&self.w.clone(), self.interface, None);
        self.heard(what)
    }

    pub(crate) fn settle(&mut self) -> Vec<Event> {
        let what = self.x.settle(&self.w.clone(), self.interface);
        self.heard(what)
    }

    /// The renderer took what was marked.
    pub(crate) fn taken(&mut self) {
        // SAFETY: nobody else has the tables.
        unsafe {
            (*self.w.objects).take_dirty();
            (*self.w.parts).take_dirty();
        }
    }

    pub(crate) fn at(&self, id: u32) -> V3 {
        place_of(&self.w.obj_world(index(id)))
    }

    pub(crate) fn row(&mut self, id: u32) -> super::Row {
        *self.x.row(index(id)).expect("a row")
    }

    /// Whom `id` carries, in the order of its list.
    pub(crate) fn carries(&mut self, id: u32) -> Vec<usize> {
        let (mut c, mut all) = (self.row(id).kid_head as usize, vec![]);
        while c != 0 {
            assert!(!all.contains(&c), "a list that bites its tail");
            all.push(c);
            c = self.x.row(c).expect("a row").kid_next as usize;
        }
        all
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        // SAFETY: made in `new`, and nobody has them any more.
        unsafe {
            core::ptr::drop_in_place(self.w.objects);
            core::ptr::drop_in_place(self.w.parts);
            core::ptr::drop_in_place(self.w.scenes.cast_mut());
            for &(at, l) in &self.mem {
                alloc::alloc::dealloc(at, l);
            }
        }
    }
}

#[test]
fn a_turn_of_a_turn_is_the_same_four_at_a_time() {
    let some = [0.0, -0.0, 1.0, -1.0, 0.7071068, -0.3, 1e-20, 3e-42, 1e30, -7.25, f32::MAX, f32::INFINITY, f32::NAN];
    let mut at = 1u32;
    let mut next = || -> Quat {
        core::array::from_fn(|_| {
            at = at.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            some[(at >> 16) as usize % some.len()] * (1.0 + (at >> 24) as f32 / 256.0)
        })
    };
    for _ in 0..if cfg!(miri) { 40 } else { 20_000 } {
        let (l, r) = (next(), next());
        let (four, one) = (super::math::turned(l, r), super::math::turned_by_ones(l, r));
        // (which of two that are no numbers is kept is nobody's promise)
        assert!((0..4).all(|k| four[k].to_bits() == one[k].to_bits() || four[k].is_nan() && one[k].is_nan()), "{four:?} for {one:?} of {l:?} and {r:?}");
    }
}
