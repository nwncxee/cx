extern crate std;

use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;

use super::*;
use crate::alloy::db::arena::shared::Shared as Arena;
use crate::alloy::db::cut::word;
use crate::alloy::db::recipes::Recipes;
use crate::alloy::db::seats::{Gate, Seats, Sizes};

pub(super) const N: usize = 4;

/// The terms of a material with 5 for the word that says how wet it is.
const WET: [[f32; 4]; 3] = [[0.0; 4], [0.0; 4], [0.0, 5.0, 0.0, 0.0]];

/// Four slots of a pass, all of them settled: slot `i` has part `i + 1` of object `i + 1`.
pub(super) struct World {
    pub(super) seats: Seats,
    pub(super) parts: RecordTable,
    pub(super) objects: RecordTable,
    pub(super) part_obj: Vec<u32>,
    pub(super) unseen: Vec<Unseen>,
    pub(super) root: Vec<u32>,
    pub(super) attach: Vec<u32>,
    pub(super) flags: Vec<u16>,
    pub(super) seam: Vec<u32>,
    pub(super) slot: Vec<i32>,
    pub(super) cls: Vec<u8>,
    pub(super) dissolves: Vec<u8>,
    pub(super) verdict: Vec<u8>,
    pub(super) drawn: Vec<u8>,
    pub(super) row: Vec<Row>,
    pub(super) word: Vec<u64>,
    pub(super) left: Vec<i32>,
    pub(super) bone: Vec<i32>,
    pub(super) lit: Vec<u8>,
    pub(super) textures: Vec<i32>,
    pub(super) record: Vec<Record>,
    pub(super) params: Vec<Params>,
    pub(super) sphere: Vec<[f32; 4]>,
    pub(super) entered: Vec<i64>,
    pub(super) composed: Vec<i32>,
    pub(super) wet: Vec<u32>,
    pub(super) bobs: Vec<u8>,
    pub(super) authored: Vec<AtomicUsize>,
    pub(super) ground: Vec<u8>,
    /// What slot 2 has otherwise than the others, with its gate.
    pub(super) odd: fn(&mut Settled, &Gate),
    pub(super) rest: Rest,
    pub(super) full: Full,
}

/// What the full stage alone reads and writes.
pub(super) struct Full {
    /// One of each for all the worlds of a thread, which Miri takes seconds to make: a world that reads them writes its one row first.
    pub(super) recipes: Rc<Recipes>,
    pub(super) arena: Rc<Arena>,
    pub(super) scenes: RecordTable,
    /// By object, by part, by scene.
    pub(super) tint: Vec<[f32; 4]>,
    pub(super) emissive: Vec<[f32; 3]>,
    pub(super) scene: Vec<u32>,
    pub(super) visible: Vec<u8>,
    pub(super) reach: Vec<[f32; 4]>,
    pub(super) lod_shown: Vec<u8>,
    pub(super) world: Vec<[f32; 16]>,
    pub(super) alpha: Vec<f32>,
    pub(super) fade: Vec<f32>,
    pub(super) self_illum: Vec<[f32; 3]>,
    pub(super) reveal: Vec<f32>,
    pub(super) enabled: Vec<u8>,
    pub(super) merged: Vec<u8>,
    pub(super) lod_tree: Vec<u8>,
    pub(super) is_world: Vec<u8>,
    /// By object.
    pub(super) bob_up: Vec<f32>,
    pub(super) bob_by: Vec<[f32; 16]>,
    /// By slot.
    pub(super) cls: Vec<u8>,
    pub(super) src: Vec<u8>,
    pub(super) dst: Vec<u8>,
    pub(super) wash: Vec<u8>,
    pub(super) decal: Vec<u8>,
    pub(super) no_cull: Vec<u8>,
    pub(super) moves: Vec<u8>,
    pub(super) entry: Vec<i32>,
    pub(super) feat: Vec<[f32; 4]>,
    pub(super) cos: Vec<f32>,
    pub(super) sin: Vec<f32>,
    pub(super) tid: Vec<i32>,
    pub(super) slots: Vec<i32>,
    pub(super) index_at: Vec<isize>,
    pub(super) index_count: Vec<i32>,
    pub(super) base_vertex: Vec<i32>,
    pub(super) centre: [Vec<f32>; 3],
    pub(super) radius: Vec<f32>,
    pub(super) middle: [Vec<f32>; 3],
    pub(super) box_radius: Vec<f32>,
    pub(super) world_box: Vec<SceneBox>,
    pub(super) cull_box: Vec<[f32; 8]>,
    pub(super) cast_sphere: Vec<[f32; 4]>,
    pub(super) cast_slack: Vec<f32>,
    pub(super) cast_model: Vec<[f32; 16]>,
    pub(super) cast_moved_at: Vec<i32>,
    pub(super) cast_ok: Vec<u8>,
    pub(super) cast_faded: Vec<u8>,
    pub(super) fading: Vec<u8>,
    pub(super) cast_key: Vec<u32>,
    pub(super) moved_at: Vec<i32>,
    pub(super) dangly_at: Vec<i32>,
    pub(super) columns: Option<Columns>,
    /// By rank.
    pub(super) todo: Vec<Todo>,
    pub(super) dirty: Vec<i32>,
    pub(super) touched: Vec<i32>,
    pub(super) bounds: Vec<i32>,
    pub(super) poses: [Vec<Pose>; 2],
    pub(super) dangly_frame: i32,
    pub(super) unseen: (f32, u8),
    pub(super) outline_only: u8,
    pub(super) leaves: u8,
    pub(super) track: u8,
}

/// A place `x` along the first axis, unturned.
pub(super) fn at(x: f32) -> [f32; 16] {
    let mut m = [0.0; 16];
    (m[0], m[5], m[10], m[15], m[12]) = (1.0, 1.0, 1.0, 1.0, x);
    m
}

std::thread_local! {
    static TABLES: (Rc<Recipes>, Rc<Arena>) = (Rc::new(Recipes::new()), Rc::new(Arena::default()));
}

impl Full {
    fn new() -> Self {
        let mut scenes = RecordTable::new(4, false, false);
        let scene = scenes.alloc();
        Self {
            recipes: TABLES.with(|t| t.0.clone()),
            arena: TABLES.with(|t| t.1.clone()),
            scenes,
            tint: vec![[1.0; 4]; 8],
            emissive: vec![[0.0; 3]; 8],
            scene: vec![scene; 8],
            visible: vec![1; 8],
            reach: vec![[0.0; 4]; 8],
            lod_shown: vec![0; 8],
            world: (0..8).map(|k| at(k as f32)).collect(),
            alpha: vec![1.0; 8],
            fade: vec![1.0; 8],
            self_illum: vec![[0.0; 3]; 8],
            reveal: vec![1.0; 8],
            enabled: vec![1; 8],
            merged: vec![0; 8],
            lod_tree: vec![0; 8],
            is_world: vec![1; 4],
            bob_up: vec![0.0; 8],
            bob_by: vec![at(0.0); 8],
            cls: vec![1; N],
            src: vec![4; N],
            dst: vec![5; N],
            wash: vec![0; N],
            decal: vec![0; N],
            no_cull: vec![0; N],
            moves: vec![1; N],
            entry: vec![40, 41, 42, 43],
            feat: vec![[0.0, -1.0, 3.0, 0.0]; N],
            cos: vec![0.5; N],
            sin: vec![0.25; N],
            tid: vec![70, 71, 72, 73],
            slots: vec![6; N],
            index_at: vec![24; N],
            index_count: vec![36; N],
            base_vertex: vec![100; N],
            centre: [vec![0.0; N], vec![1.0; N], vec![0.0; N]],
            radius: vec![2.0; N],
            middle: [vec![0.0; N], vec![0.0; N], vec![1.0; N]],
            box_radius: vec![3.0; N],
            world_box: vec![SceneBox::default(); N],
            cull_box: vec![[1.0, 0.0, 0.0, 9.0, -1.0, 0.0, 0.0, 0.0]; N],
            cast_sphere: vec![[0.0; 4]; N],
            cast_slack: vec![0.0; N],
            cast_model: vec![[0.0; 16]; N],
            cast_moved_at: vec![0; N],
            cast_ok: vec![0; N],
            cast_faded: vec![0; N],
            fading: vec![0; N],
            cast_key: vec![7; N],
            moved_at: vec![0; N],
            dangly_at: vec![0; N],
            columns: None,
            todo: vec![Todo::default(); N],
            dirty: vec![-1; 2 * N],
            touched: vec![-1; 2 * N],
            bounds: vec![-1; 2 * N],
            poses: [vec![[0; 1024]; 2], vec![[0; 1024]; 2]],
            dangly_frame: 0,
            unseen: (0.5, 0),
            outline_only: 0,
            leaves: 0,
            track: 0,
        }
    }

    fn columns(&mut self) -> *const Columns {
        self.columns.insert(Columns {
            cls: self.cls.as_ptr(),
            src: self.src.as_ptr(),
            dst: self.dst.as_ptr(),
            wash: self.wash.as_ptr(),
            decal: self.decal.as_ptr(),
            no_cull: self.no_cull.as_ptr(),
            moves: self.moves.as_ptr(),
            entry: self.entry.as_ptr(),
            feat: self.feat.as_ptr(),
            cos: self.cos.as_ptr(),
            sin: self.sin.as_ptr(),
            tid: self.tid.as_ptr(),
            slots: self.slots.as_ptr(),
            index_at: self.index_at.as_ptr(),
            index_count: self.index_count.as_ptr(),
            base_vertex: self.base_vertex.as_ptr(),
            centre_x: self.centre[0].as_ptr(),
            centre_y: self.centre[1].as_ptr(),
            centre_z: self.centre[2].as_ptr(),
            radius: self.radius.as_ptr(),
            box_x: self.middle[0].as_ptr(),
            box_y: self.middle[1].as_ptr(),
            box_z: self.middle[2].as_ptr(),
            box_radius: self.box_radius.as_ptr(),
            world_box: self.world_box.as_mut_ptr(),
            cull_box: self.cull_box.as_mut_ptr(),
            cast_sphere: self.cast_sphere.as_mut_ptr(),
            cast_slack: self.cast_slack.as_mut_ptr(),
            cast_model: self.cast_model.as_mut_ptr(),
            cast_moved_at: self.cast_moved_at.as_mut_ptr(),
            cast_ok: self.cast_ok.as_mut_ptr(),
            cast_faded: self.cast_faded.as_mut_ptr(),
            fading: self.fading.as_mut_ptr(),
            cast_key: self.cast_key.as_mut_ptr(),
            moved_at: self.moved_at.as_mut_ptr(),
            dangly_at: self.dangly_at.as_ptr(),
        })
    }
}

/// The pass's own numbers.
#[derive(Clone, Copy)]
pub(super) struct Rest {
    pub(super) epoch: i32,
    pub(super) frame: i32,
    pub(super) serial: i32,
    pub(super) level_epoch: i32,
    pub(super) any_wet: u8,
    pub(super) any_bobs: u8,
    pub(super) lighting: u8,
    pub(super) levels: Levels,
}

impl World {
    pub(super) fn new() -> Self {
        let mut objects = RecordTable::new(8, false, false);
        let mut parts = RecordTable::new(8, false, false);
        let ids: Vec<u32> = (0..N).map(|_| objects.alloc()).collect();
        (0..N).for_each(|_| {
            let _ = parts.alloc();
        });
        let of = |v: u32| core::iter::once(0).chain(ids.iter().map(move |_| v)).chain([0; 3]).collect::<Vec<u32>>();
        let own: Vec<u32> = core::iter::once(0).chain(ids.iter().copied()).chain([0; 3]).collect();
        let seats = Seats::new(Sizes { slots: N, recipes: 2, parts: 8, objects: 8 });
        for i in 0..N {
            seats.name(i, i as i32 + 1, 1);
        }
        let record = vec![Record { ext: WET, ..Record::default() }; N];
        let params = vec![Params { ext: WET, ..Params::default() }; N];
        Self {
            seats,
            parts,
            objects,
            part_obj: own.clone(),
            unseen: vec![Unseen::default(); 8],
            root: own,
            attach: of(0),
            flags: vec![0; 8],
            seam: vec![0; 8],
            slot: (0..N as i32).collect(),
            cls: vec![1; N],
            dissolves: vec![0; N],
            verdict: vec![9; N],
            drawn: vec![9; N],
            row: vec![Row::default(); N],
            word: vec![0; N],
            left: vec![-1; N],
            bone: vec![-1; N],
            lit: vec![1; N],
            textures: vec![3; N],
            record,
            params,
            sphere: vec![[0.0, 0.0, 10.0, 1.0]; N],
            entered: vec![0; N],
            composed: vec![6; 8],
            wet: vec![0; 8],
            bobs: vec![0; 8],
            authored: (0..8).map(|_| AtomicUsize::new(0)).collect(),
            ground: vec![0; N],
            odd: |_, _| (),
            rest: Rest {
                epoch: 11,
                frame: 1,
                serial: 3,
                level_epoch: 4,
                any_wet: 0,
                any_bobs: 0,
                lighting: 1,
                levels: Levels {
                    eye: [0.0; 3],
                    scale: 1000.0,
                    px1: 500.0,
                    px2: 150.0,
                    char_px1: 100.0,
                    char_px2: 50.0,
                    bias: 1.0,
                    player: 0,
                    on: 1,
                    chars: 1,
                    player_full: 1,
                },
            },
            full: Full::new(),
        }
    }

    pub(super) fn pass(&mut self) -> Pass {
        let r = self.rest;
        Pass {
            slot: self.slot.as_ptr(),
            cls: self.cls.as_ptr(),
            dissolves: self.dissolves.as_ptr(),
            verdict: self.verdict.as_mut_ptr(),
            drawn_dissolving: self.drawn.as_mut_ptr(),
            row: self.row.as_mut_ptr(),
            word: self.word.as_mut_ptr(),
            left: self.left.as_mut_ptr(),
            bone: self.bone.as_ptr(),
            lit: self.lit.as_ptr(),
            textures: self.textures.as_ptr(),
            record: self.record.as_mut_ptr(),
            params: self.params.as_ptr(),
            sphere: self.sphere.as_mut_ptr(),
            entered: self.entered.as_mut_ptr(),
            composed: self.composed.as_ptr(),
            wet: self.wet.as_ptr(),
            bobs: self.bobs.as_ptr(),
            bob_up: self.full.bob_up.as_ptr(),
            bob_by: self.full.bob_by.as_ptr(),
            authored: self.authored.as_ptr(),
            columns: self.full.columns(),
            todo: self.full.todo.as_mut_ptr(),
            dirty: self.full.dirty.as_mut_ptr(),
            touched: self.full.touched.as_mut_ptr(),
            bounds: self.full.bounds.as_mut_ptr(),
            pose_now: self.full.poses[0].as_ptr(),
            pose_before: self.full.poses[1].as_ptr(),
            part_clock: 50,
            object_clock: 60,
            poses: 2,
            dangly_frame: self.full.dangly_frame,
            unseen_opacity: self.full.unseen.0,
            unseen_glow: self.full.unseen.1,
            outline_only: self.full.outline_only,
            leaves: self.full.leaves,
            track: self.full.track,
            routed: self.slot.len() as i32,
            slots: N as i32,
            objects: 8,
            epoch: r.epoch,
            frame: r.frame,
            texture_serial: r.serial,
            level_epoch: r.level_epoch,
            any_wet: r.any_wet,
            any_bobs: r.any_bobs,
            lighting: r.lighting,
            levels: r.levels,
        }
    }

    /// A stage in which nobody settled.
    pub(super) fn over(&self) -> Stage {
        let scene = Scene {
            parts: &self.parts,
            objects: &self.objects,
            part_count: 8,
            object_count: 8,
            part_obj: self.part_obj.as_ptr(),
            obj_unseen: self.unseen.as_ptr(),
            obj_root: self.root.as_ptr(),
            obj_attach: self.attach.as_ptr(),
            obj_flags: self.flags.as_ptr(),
            obj_seam: self.seam.as_ptr(),
            obj_tint: self.full.tint.as_ptr(),
            obj_emissive: self.full.emissive.as_ptr(),
            obj_scene: self.full.scene.as_ptr(),
            obj_visible: self.full.visible.as_ptr(),
            obj_sphere: self.full.reach.as_ptr(),
            obj_lod_shown: self.full.lod_shown.as_ptr(),
            part_world: self.full.world.as_ptr(),
            part_alpha: self.full.alpha.as_ptr(),
            part_fade: self.full.fade.as_ptr(),
            part_self_illum: self.full.self_illum.as_ptr(),
            part_reveal: self.full.reveal.as_ptr(),
            part_enabled: self.full.enabled.as_ptr(),
            part_merged: self.full.merged.as_ptr(),
            part_lod_tree: self.full.lod_tree.as_ptr(),
            scenes: &self.full.scenes,
            scene_is_world: self.full.is_world.as_ptr(),
        };
        // SAFETY: the world outlives the stage of one test's step.
        unsafe { Stage::over(self.seats.view(), scene, self.full.recipes.lent().view(), &raw const **self.full.arena) }
    }

    /// Lends `stage` the world's tables again. A test writes them in between, and in the end takes them for [`Self::pass`]; the game's
    /// are at places nobody borrows.
    pub(super) fn lend(&self, stage: &mut Stage) {
        let Stage { seats, scene, recipes, arena, .. } = self.over();
        (stage.seats, stage.scene, stage.recipes, stage.arena) = (seats, scene, recipes, arena);
    }

    pub(super) fn stage(&self) -> Stage {
        let stage = self.over();
        for i in 0..N {
            let row = Row { slot: i as i32, item: i as i32 + 1, cls: 1, tid: 70 + i as i32, level: 9, ..Row::default() };
            let mut s = Settled {
                part_clock: 50,
                object_clock: 60,
                epoch: 11,
                enroll: 0,
                part: i as i32 + 1,
                composed: 6,
                level_epoch: 4,
                valid: 1,
                cls: 1,
                dissolves: 0,
                ground: self.ground[i],
                word: word::of(&row),
                row: RowCell(row),
            };
            // SAFETY: a slot of the stage, and nobody else is in it.
            unsafe {
                let gate = &*self.seats.view().gate.add(i);
                gate.rec_gen.store(11, Relaxed);
                if i == 2 {
                    (self.odd)(&mut s, gate);
                }
                stage.settled().add(i).write(s);
            }
        }
        stage
    }

    /// Who is left to the full stage, one share after the other.
    fn walk(&mut self, shares: i32) -> Vec<(i32, bool)> {
        // the pass first: it takes the world for itself, and what the stage was lent of it before would be gone
        let p = self.pass();
        let stage = self.stage();
        let mut all = Vec::new();
        for w in 0..shares {
            // SAFETY: a pass of this world, and one share at a time.
            let did = unsafe { stage.share(&p, w, shares) };
            let cut = stage_chunk_bounds(p.routed, w, shares);
            assert_eq!((did.from, did.settled + did.left), (cut.from, cut.to - cut.from));
            all.extend(self.left[did.from as usize..][..did.left as usize].iter().map(|&l| (l >> 1, l & 1 != 0)));
        }
        all
    }
}

#[test]
fn who_changed_nothing_is_given_its_row_again() {
    for shares in 1..=5 {
        let mut w = World::new();
        assert_eq!(w.walk(shares), []);
        for i in 0..N {
            let want = Row { slot: i as i32, item: i as i32 + 1, cls: 1, tid: 70 + i as i32, level: 1, ..Row::default() };
            assert_eq!((w.row[i], w.verdict[i], w.drawn[i], w.entered[i]), (want, STAGED, 0, 1));
            // SAFETY: the seats of this world.
            assert_eq!(unsafe { &*w.seats.view().gate.add(i) }.rec_frame.load(Relaxed), 1);
        }
    }
}

/// Every so many cases of a list are enough for Miri, to which a world of its own for each costs half a second.
pub(super) const EVERY: usize = if cfg!(miri) { 3 } else { 1 };

/// Everything a settled slot is asked, one after the other: slot 2, of part 3 and object 3, changes and no other does.
#[test]
fn every_change_calls_for_the_full_stage() {
    type Change = fn(&mut World);
    let one: [(&str, Change); 19] = [
        ("another class", |w| w.cls[2] = 0),
        ("it dissolves", |w| w.dissolves[2] = 1),
        ("another part", |w| w.seats.name(2, 5, 1)),
        ("no part", |w| w.seats.name(2, -1, 1)),
        ("a part past the table", |w| w.seats.name(2, 8, 1)),
        ("no recipe", |w| w.seats.name(2, 3, -1)),
        ("posed", |w| w.bone[2] = 0),
        ("textures not final", |w| w.textures[2] = 0),
        ("textures of before", |w| w.textures[2] = 2),
        ("an object past the table", |w| w.part_obj[3] = 8),
        ("dimmed", |w| w.unseen[3].amount = 0.5),
        ("heard, not seen", |w| w.unseen[3].on = 1),
        ("rides who is heard, not seen", |w| (w.unseen[1].on, w.root[3], w.part_obj[1]) = (1, w.root[1], w.part_obj[2])),
        ("composed anew", |w| w.composed[3] = 7),
        ("still wet when the water is gone", |w| w.record[2].ext[2][1] = 21.0),
        ("in the water", |w| (w.rest.any_wet, w.wet[3]) = (1, 64)),
        ("bobs", |w| (w.rest.any_bobs, w.bobs[3]) = (1, 2)),
        ("rides on what bobs", |w| {
            (w.rest.any_bobs, w.bobs[1]) = (1, 1);
            w.root[3] = w.root[1];
            w.part_obj[1] = w.part_obj[2];
        }),
        ("a slot past the table", |w| w.slot[2] = N as i32),
    ];
    for (what, change) in one.into_iter().step_by(EVERY) {
        let mut w = World::new();
        change(&mut w);
        assert_eq!(w.walk(2), [(2, false)], "{what}");
        assert_eq!((w.verdict[2], w.row[2]), (9, Row::default()), "{what}: nothing is said for it");
    }
    let marked = |parts: bool| {
        let mut w = World::new();
        let t = if parts { &mut w.parts } else { &mut w.objects };
        while t.head().mark <= 60 {
            t.mark(3, 1, |_| false);
        }
        w.walk(1)
    };
    assert_eq!((marked(true), marked(false)), (vec![(2, false)], vec![(2, false)]));
}

#[test]
fn every_change_of_the_pass_or_the_slot_calls_for_it() {
    let all: [(&str, fn(&mut World)); 5] = [
        ("another epoch", |w| w.rest.epoch = 12),
        ("another serial", |w| w.rest.serial = 4),
        ("no serial", |w| (w.rest.serial, w.textures) = (0, vec![0; N])),
        ("other mesh levels", |w| w.rest.level_epoch = 5),
        ("the lights are out", |w| w.rest.lighting = 0),
    ];
    for (what, change) in all.into_iter().step_by(EVERY) {
        let mut w = World::new();
        change(&mut w);
        assert_eq!(w.walk(1).len(), N, "{what}");
    }
    // what the slot settled with, and what its gate says
    let odd: [(&str, fn(&mut Settled, &Gate)); 7] = [
        ("a tenancy newer than its record", |_, gate| gate.enroll.store(2, Relaxed)),
        ("a record of the tenancy before", |_, gate| gate.rec_enroll.store(2, Relaxed)),
        ("settled under the tenancy before", |s, gate| {
            gate.enroll.store(2, Relaxed);
            gate.rec_enroll.store(2, Relaxed);
            s.enroll = 0;
        }),
        ("a record of another epoch", |_, gate| gate.rec_gen.store(10, Relaxed)),
        ("settled in another epoch", |s, _| s.epoch = 10),
        ("never settled", |s, _| s.valid = 0),
        ("settled in another class", |s, _| s.cls = 0),
    ];
    for (what, change) in odd.into_iter().step_by(EVERY) {
        let mut w = World::new();
        w.odd = change;
        assert_eq!(w.walk(1), [(2, false)], "{what}");
    }
    // a class that never settles, whatever is written there; the last that does; a part past the table on both sides
    for (cls, left) in [(3, vec![(2, false)]), (2, vec![])] {
        let mut w = World::new();
        w.cls[2] = cls;
        w.odd = if cls == 3 { |s, _| s.cls = 3 } else { |s, _| s.cls = 2 };
        assert_eq!(w.walk(1), left);
    }
    let mut w = World::new();
    w.seats.name(2, 8, 1);
    w.odd = |s, _| s.part = 8;
    assert_eq!(w.walk(1), [(2, false)]);
}

#[test]
fn what_does_not_call_for_it() {
    let same: [fn(&mut World); 5] = [
        |w| (w.lit, w.rest.lighting) = (vec![0; N], 0),
        |w| (w.lit[2], w.record[2].ext[2][1]) = (0, 21.0),
        |w| (w.rest.any_wet, w.wet[3], w.record[2].ext[2][1]) = (1, 64, 69.0),
        |w| (w.rest.any_wet, w.record[2].ext[2][1], w.params[2].ext[2][1]) = (1, 21.0, 21.0),
        |w| (w.bobs[3], w.wet[3]) = (1, 64),
    ];
    for (k, change) in same.into_iter().enumerate() {
        let mut w = World::new();
        change(&mut w);
        assert_eq!(w.walk(1), [], "case {k}");
    }
}

#[test]
fn a_settled_slot_is_audited_in_its_turn() {
    let mut w = World::new();
    w.rest.frame = 62;
    assert_eq!(w.walk(1), [(2, true)]);
    assert_eq!((w.verdict[2], w.entered[2]), (9, 0));
    w.bone[2] = 0;
    assert_eq!(w.walk(1), [(2, false)], "who is not settled is not audited");
}

#[test]
fn the_level_is_the_eyes() {
    let mut w = World::new();
    let level = |w: &mut World| {
        assert_eq!(w.walk(1), []);
        w.row[2].level
    };
    // 1 unit of radius at 10: 200 pixels
    assert_eq!(level(&mut w), 1);
    w.rest.levels.eye[2] = 8.0;
    assert_eq!(level(&mut w), 0);
    w.rest.levels.eye = [100.0, 0.0, 10.0];
    assert_eq!(level(&mut w), 2);
    w.ground[2] = 1;
    assert_eq!(level(&mut w), 0, "ground under a sheet");
    w.part_obj[3] ^= INDEX_MASK + 1;
    assert_eq!(level(&mut w), 2, "ground of an object that is gone");
    w.part_obj[3] ^= INDEX_MASK + 1;
    w.ground[2] = 0;
    w.authored[3] = AtomicUsize::new(77);
    assert_eq!(level(&mut w), 0, "a model with levels of its own");
    w.authored[3] = AtomicUsize::new(0);
    assert_eq!(level(&mut w), 2);
    w.sphere[2][3] = NEVER_CULL;
    assert_eq!(level(&mut w), 0, "never culled");
    w.sphere[2][3] = 1.0;
    w.rest.levels.scale = 0.0;
    assert_eq!(level(&mut w), 0);
    w.rest.levels.scale = 1000.0;
    // 20 pixels: a character draws its last level below 50
    w.rest.levels.char_px2 = 10.0;
    for of in [3usize, 1] {
        // its own flag, that of what it is attached to, or that of its root
        w.flags[of] = 1;
        w.attach[3] = if of == 1 { w.root[1] } else { 0 };
        assert_eq!(level(&mut w), 1, "a creature by object {of}");
        w.flags[of] = 0;
    }
    w.attach[3] = 0;
    w.root[3] = w.part_obj[2];
    w.seam[2] = SEAM_CHARACTER;
    assert_eq!(level(&mut w), 1, "a character by its root");
    w.rest.levels.player = 2;
    assert_eq!(level(&mut w), 0, "the player's own");
    w.rest.levels.player_full = 0;
    assert_eq!(level(&mut w), 1);
    (w.rest.levels.player, w.rest.levels.player_full) = (1, 1);
    (w.seam[2], w.root[3], w.attach[3]) = (0, 0, w.root[1]);
    assert_eq!(level(&mut w), 0, "worn by the player");
    // a ring of attachments ends
    w.rest.levels.player = 0;
    (w.seam[2], w.root[3]) = (0, 0);
    w.attach[3] = w.part_obj[3];
    assert_eq!(level(&mut w), 2);
}

#[test]
fn the_structs_are_as_wide_as_they_should_be() {
    assert_eq!((size_of::<Row>(), size_of::<Settled>(), align_of::<Settled>()), (128, 192, 64));
    assert_eq!(core::mem::offset_of!(Settled, row), 64);
}

/// The full stage writes what a slot settled with: two at once do not meet, and a share on each of two threads is as good as one
/// after the other.
#[test]
fn shares_on_threads() {
    let mut w = World::new();
    w.bone[1] = 4;
    let p = w.pass();
    let stage = w.stage();
    struct Lent(Pass);
    // SAFETY: the shares of a pass write ranks of their own.
    unsafe impl Sync for Lent {}
    let p = &Lent(p);
    let stage = &stage;
    let did: Vec<Shared> = std::thread::scope(|s| {
        let of: Vec<_> = (0..4)
            .map(|w| {
                s.spawn(move || {
                    let p: &Lent = p;
                    // SAFETY: a share each.
                    unsafe { stage.share(&p.0, w, 4) }
                })
            })
            .collect();
        of.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(did.iter().map(|d| d.settled).sum::<i32>(), 3);
    assert_eq!((did[1].left, w.left[1]), (1, 2));
}
