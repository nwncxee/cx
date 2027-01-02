use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;

use super::*;
use crate::alloy::db::posing::tests::{Stage as PoseStage, Std, node, track};
use crate::alloy::db::anim::CTL_POSITION;
use crate::alloy::db::cloths;
use crate::alloy::db::posing;
use crate::alloy::db::transforms::tests::Stage as MoveStage;
use crate::alloy::db::transforms::{CREATURE, WIND};
use super::world::index;
use crate::alloy::db::poses::Poses;
use crate::alloy::db::skins::Skins;
use crate::alloy::db::skins::tests::Worn;

mod audit;
pub(in crate::alloy::db) mod cloaks;
mod gate;
mod look;
mod runs;
mod walk;

/// The skins of an object were laid over their bones: [`Heard::Told`], though nobody is told.
pub(in crate::alloy::db) const LAID: i32 = -1;

/// `ObjAnim.Animating`.
pub(in crate::alloy::db) const ANIMATES: u32 = 1;
pub(in crate::alloy::db) const FRAME: f32 = 1.0 / 32.0;

/// Something C# heard of or did, in the order in which it did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::alloy::db) enum Heard {
    /// Object, animation, what of it.
    Event(u32, usize, i32),
    Behaviour(u32, f32),
    Before(u32),
    After(u32),
    Cloth(u32),
    Aim(u32),
    /// The same of one whose part is gone.
    Finds(u32),
    Stitch(u32),
    Lines(u32),
    Told(i32, usize),
}

/// What the game does while it hears of an event.
#[derive(Clone, Debug)]
pub(in crate::alloy::db) enum Act {
    Play(u32, usize, i32),
    Stop(u32),
    Drop(u32),
    Step(u32, f32),
    Look(u32),
    Winds(u32, f32),
    /// Something that throws; nothing after it is done.
    Throws,
}

/// How long an animation is, how long it fades in, and when its marks are.
#[derive(Clone, Debug)]
pub(in crate::alloy::db) struct Said {
    pub(in crate::alloy::db) length: f32,
    pub(in crate::alloy::db) fade: f32,
    pub(in crate::alloy::db) marks: Vec<f32>,
}

/// A scene of its own, with the step in it, and C# and the game behind it.
pub(in crate::alloy::db) struct Town {
    pub(in crate::alloy::db) s: Steps,
    pub(in crate::alloy::db) skins: Box<Skins>,
    /// The cloth, and the scene as it needs it.
    pub(in crate::alloy::db) air: cloths::tests::Air,
    pub(in crate::alloy::db) poses: Box<Poses>,
    /// By part whether it is there to be seen, and where its palette is.
    pub(in crate::alloy::db) seen: Vec<u8>,
    pub(in crate::alloy::db) base: Vec<i32>,
    /// What a model says of its bones.
    pub(in crate::alloy::db) bones: BTreeMap<u32, Rc<Worn>>,
    /// By part what its vertices hang on since it was sewn, empty when that is as before.
    pub(in crate::alloy::db) sewn: BTreeMap<usize, (Vec<u16>, Vec<[f32; 4]>)>,
    pub(in crate::alloy::db) x: MoveStage,
    pub(in crate::alloy::db) p: PoseStage,
    /// What `p` made for itself, before it was given the objects of `x`.
    own: posing::World,
    scene_on: Box<[u8; 4]>,
    pub(in crate::alloy::db) said: Vec<Said>,
    /// By animation the row it was stated in; by row, the animation.
    row_of: BTreeMap<usize, i32>,
    clip_at: BTreeMap<i32, usize>,
    pub(in crate::alloy::db) heard: Vec<Heard>,
    pub(in crate::alloy::db) acts: Vec<(Heard, Act)>,
    /// What is done about each event, by who heard of it and how many there were.
    pub(in crate::alloy::db) game: Option<fn(&mut Self, Heard)>,
    pub(in crate::alloy::db) events: usize,
    /// What the layer answers before and after, where a head is to turn, whether a behaviour kept its object, whether skins were sewn.
    pub(in crate::alloy::db) corrects: (bool, bool),
    pub(in crate::alloy::db) aim: Option<(f32, f32)>,
    /// There is no room for what is sewn.
    pub(in crate::alloy::db) full: bool,
    threw: bool,
    /// Whose cloth went on, and how often that had been composed then.
    pub(in crate::alloy::db) hung: Vec<(usize, i32)>,
    /// How often it came back for nothing but what it told.
    pub(in crate::alloy::db) stops: usize,
    // the game of long sessions
    pub(in crate::alloy::db) seed: u32,
    pub(in crate::alloy::db) who: Vec<u32>,
    pub(in crate::alloy::db) deep: usize,
}

impl Town {
    pub(in crate::alloy::db) fn new(objects: usize, parts: usize) -> Self {
        let (mut x, mut p) = (MoveStage::new(objects, parts), PoseStage::new(objects, parts));
        let (own, w) = (p.w, x.w);
        p.w = posing::World {
            objects: w.objects, parts: w.parts, rows: x.x.view().rows, obj_part_first: w.obj_part_first, obj_part_count: w.obj_part_count, obj_attach_part: w.obj_attach_part,
            obj_flags: w.obj_flags, part_obj: w.part_obj, part_pos: w.part_pos.cast_mut(), part_rot: w.part_rot.cast_mut(), part_scale: w.part_scale.cast_mut(), ..own
        };
        Self {
            s: Steps::new(objects, w.scene_count, || 0), skins: Box::new(Skins::new(objects, parts)), air: cloths::tests::Air::new(objects, parts), poses: Box::default(), seen: vec![1; parts], base: vec![-1; parts], bones: BTreeMap::new(), sewn: BTreeMap::new(), x, p, own, scene_on: Box::new([1; 4]), said: vec![], row_of: BTreeMap::new(), clip_at: BTreeMap::new(), heard: vec![], acts: vec![],
            game: None, events: 0, corrects: (false, false), aim: None, full: false, threw: false, hung: vec![], stops: 0,
            seed: 0, who: vec![], deep: 0,
        }
    }

    /// Made anew for each call: the two steps are reached by it alone until that comes back.
    pub(in crate::alloy::db) fn w(&mut self) -> World {
        let x = self.x.w;
        World {
            x, p: self.p.w, scene_anim_on: self.scene_on.as_ptr(), seam_prev: x.obj_seam_prev.cast_mut(), mist_prev: x.obj_mist_prev.cast_mut(), xforms: &raw mut self.x.x,
            posing: &raw mut self.p.p, part_enabled: self.seen.as_ptr(), part_bone_base: self.base.as_mut_ptr(), skins: &raw mut *self.skins, cloths: &raw mut *self.air.cloths, poses: &raw mut *self.poses,
        }
    }

    /// An animation that lifts the first part by 4 in each second.
    pub(in crate::alloy::db) fn anim(&mut self, length: f32, fade: f32, marks: &[f32]) -> usize {
        self.anim_by(4.0, length, fade, marks)
    }

    pub(in crate::alloy::db) fn anim_by(&mut self, by: f32, length: f32, fade: f32, marks: &[f32]) -> usize {
        self.p.anims.push(vec![node(1, -1, vec![track(CTL_POSITION, 3, &[0.0, 64.0], &[0.0, 0.0, 0.0, 0.0, 0.0, 64.0 * by])])]);
        self.said.push(Said { length, fade, marks: marks.to_vec() });
        self.said.len() - 1
    }

    /// The row that animation `a` is stated in, as C# finds it.
    pub(in crate::alloy::db) fn clip(&mut self, a: usize) -> i32 {
        if let Some(&row) = self.row_of.get(&a)
            && self.clip_at.get(&row) == Some(&a)
        {
            return row;
        }
        let said = self.said[a].clone();
        let row = self.s.clip(-1, said.length, said.fade, &said.marks);
        assert!(row >= 0);
        self.row_of.insert(a, row);
        self.clip_at.insert(row, a);
        row
    }

    /// An object at `at` whose parts are called 1, 2 and so on, each above the one before.
    pub(in crate::alloy::db) fn make(&mut self, at: V3, parts: usize) -> u32 {
        let names: Vec<u32> = (1..=parts as u32).collect();
        let model = self.p.models.iter().position(|m| m.iter().map(|n| n.0.name).eq(names.iter().copied())).map_or_else(|| self.p.chain(&names), |m| m as u32 + 1);
        let id = self.x.make(at, parts, false);
        let (i, w) = (index(id), self.p.w);
        self.p.set(w.obj_model, i, model);
        self.p.set(w.piece_head, i, 0);
        self.p.set(w.piece_next, i, 0);
        for k in 0..parts {
            let p = self.x.part(id, k);
            self.p.set(w.part_model, p, model);
            self.p.set(w.part_node, p, k as i32);
            self.p.set(w.part_merged, p, 0);
            self.p.set(w.part_kind, p, crate::alloy::db::anim::PART_KIND_MESH);
            self.p.set(w.part_lit_anim, p, 0);
            self.p.set(w.part_alpha, p, 1.0);
        }
        self.row(id).flags = ANIMATES;
        self.s.seat(i);
        let w = self.w();
        self.s.scanned(&w, i, false, false, 0);
        self.s.moved(&w, i);
        id
    }

    /// Whether `id` has skins, as C# finds when it goes through the parts.
    pub(in crate::alloy::db) fn skinned(&mut self, id: u32, is: bool) {
        self.s.rows[index(id)].skin = is.into();
    }

    /// Whether what `id` wears is to be sewn, whatever was said of it before.
    pub(in crate::alloy::db) fn sews(&mut self, id: u32, is: bool) {
        self.s.rows[index(id)].stitch = is.into();
        self.s.active_add(index(id));
    }

    pub(in crate::alloy::db) fn part_id(&self, id: u32, k: usize) -> u32 {
        self.x.w.parts().id_at(self.x.part(id, k))
    }

    /// Object `id` has another tree, as when somebody changes clothes, and what it had is free for the next.
    pub(in crate::alloy::db) fn dresses(&mut self, id: u32) {
        let (i, w) = (index(id), self.x.w);
        let n = w.obj_part_count(i) as usize;
        // SAFETY: nobody else has the tables.
        let first = unsafe {
            let first = (*w.parts).alloc_run(n).expect("room for its parts");
            (*w.parts).free_run(w.obj_part_first(i) as usize, |_| false);
            first
        };
        self.x.set(w.obj_part_first, i, first as i32);
        self.s.look_clear(i);
    }

    /// As C# does when an object is destroyed.
    pub(in crate::alloy::db) fn drop(&mut self, id: u32) {
        let i = index(id);
        self.s.seat(i);
        self.s.active_remove(i);
        self.x.drop(id);
        self.s.active_remove(i);
    }

    pub(in crate::alloy::db) fn lives(&self, id: u32) -> bool {
        self.x.w.lives(id)
    }

    pub(in crate::alloy::db) fn row(&mut self, id: u32) -> &mut crate::alloy::db::transforms::Row {
        self.x.x.row(index(id)).expect("a row")
    }

    /// `piece` is worn on part `k` of `on`.
    pub(in crate::alloy::db) fn wear(&mut self, piece: u32, on: u32, k: usize) {
        self.x.rides(piece, on, k, 0);
        self.x.set(self.x.w.obj_seam_flags, index(piece), crate::alloy::db::transforms::tests::PIECE);
        self.p.set(self.p.w.piece_next, index(piece), self.p.w.piece_head(index(on)));
        self.p.set(self.p.w.piece_head, index(on), piece);
    }

    pub(in crate::alloy::db) fn creature(&mut self, id: u32) {
        self.x.set(self.x.w.obj_flags, index(id), CREATURE);
    }

    // ---- what runs ----

    pub(in crate::alloy::db) fn run(&mut self, id: u32, k: usize) -> &mut Run {
        let i = index(id);
        assert!(k < usize::from(self.s.rows[i].run_n), "it runs");
        let s = self.s.slot(i, k);
        &mut self.s.runs[s]
    }

    /// The animations that run on `id`, the newest first.
    pub(in crate::alloy::db) fn runs(&mut self, id: u32) -> Vec<usize> {
        let clips: Vec<i32> = (0..usize::from(self.s.rows[index(id)].run_n)).map(|k| self.run(id, k).clip).collect();
        clips.iter().map(|c| self.clip_at[c]).collect()
    }

    pub(in crate::alloy::db) fn time(&mut self, id: u32, k: usize) -> f32 {
        self.run(id, k).time
    }

    pub(in crate::alloy::db) fn play(&mut self, id: u32, a: usize, flags: i32) -> i32 {
        self.play_as(id, a, flags, 1.0, 0.0)
    }

    /// As C# finds which one is played again.
    pub(in crate::alloy::db) fn play_as(&mut self, id: u32, a: usize, flags: i32, speed: f32, fade: f32) -> i32 {
        if !self.lives(id) {
            return 0;
        }
        let clip = self.clip(a);
        let mut reuse = -1;
        if flags & run_flag::NO_REUSE == 0
            && let Some(k) = self.runs(id).iter().rposition(|&r| r == a)
        {
            if flags & run_flag::FADE_NOW != 0 {
                self.run(id, k).flags |= run_flag::FADE_NOW | run_flag::FADE_OUT;
                return 1;
            }
            reuse = k as i32;
        }
        let clip = if flags & run_flag::END_ONLY != 0 { -1 } else { clip };
        self.calls(|s, w| s.play::<Std>(w, id, Play { speed, fade, flags, reuse, clip, scale: 1.0 }))
    }

    pub(in crate::alloy::db) fn stop(&mut self, id: u32) {
        self.s.stop(index(id));
        let w = self.w();
        self.s.moved(&w, index(id));
    }

    // ---- a frame ----

    pub(in crate::alloy::db) fn input(&self) -> Input {
        Input {
            scene: self.world(), dt: FRAME, dist: 0.0, eye: [0.0; 3], eye_known: 0, looks_known: 0, levels: 0, pad: 0, player: 0, interface: 1.0, level_reach: 0.0, level_band: 0.0,
            looks: crate::alloy::db::transforms::Looks::default(), lit_n: 0, lit_pos: core::ptr::null(), lit_reach: core::ptr::null(), lit_focus: [0.0; 3], lit_far: 0.0,
        }
    }

    /// The scene that everybody is in.
    pub(in crate::alloy::db) fn world(&self) -> u32 {
        // SAFETY: the stage's table, that nobody else has.
        unsafe { (*self.x.w.scenes).id_at(1) }
    }

    /// Another scene.
    pub(in crate::alloy::db) fn panel(&mut self) -> u32 {
        // SAFETY: as above.
        unsafe { (*self.x.w.scenes.cast_mut()).alloc() }
    }

    pub(in crate::alloy::db) fn walk_as(&mut self, by: Input) -> i32 {
        // SAFETY: who has lamps in it says how many.
        self.calls(|s, w| unsafe { s.animate::<Std>(w, &by) })
    }

    /// A walk over the world, and the frame's end.
    pub(in crate::alloy::db) fn frame(&mut self, dt: f32) {
        let by = Input { dt, ..self.input() };
        self.walk_as(by);
        self.calls(|s, w| s.settle::<Std>(w, 1.0));
        self.x.taken();
    }

    pub(in crate::alloy::db) fn step(&mut self, id: u32, dt: f32) -> i32 {
        self.calls(|s, w| s.step::<Std>(w, id, dt, 0))
    }

    /// Makes a call, and does what it asks until it is done.
    pub(in crate::alloy::db) fn calls(&mut self, call: impl FnOnce(&mut Steps, &World) -> i32) -> i32 {
        let depth = self.s.head.depth;
        let w = self.w();
        let mut what = call(&mut self.s, &w);
        loop {
            for t in self.s.told.clone() {
                self.heard.push(Heard::Told(t.what, t.obj as usize));
            }
            self.hung.extend_from_slice(&self.air.cloths.done);
            self.heard.extend(self.air.cloths.done.drain(..).map(|(i, _)| Heard::Cloth(self.x.w.objects().id_at(i))));
            self.air.hears();
            self.heard.extend(self.skins.done.drain(..).map(|(i, sewn)| if sewn { Heard::Stitch(self.x.w.objects().id_at(i)) } else { Heard::Told(LAID, i) }));
            self.skins.heard();
            let out = self.s.head.out;
            if what == ask::NOTHING {
                assert_eq!(self.s.head.depth, depth, "it leaves the stack as it was");
                return out;
            }
            assert!(self.heard.len() < 1_000_000, "it asks without end");
            self.answers(what);
            if self.threw {
                let w = self.w();
                self.s.drop_to(&w, depth);
                self.threw = depth != 0;
                return 0;
            }
            let w = self.w();
            what = self.s.answered::<Std>(&w);
        }
    }

    /// C# states what model `id` says of its cloth and of its bones.
    pub(in crate::alloy::db) fn states(&mut self, id: u32) {
        self.air.state(id);
        match self.bones.get(&id) {
            Some(m) => m.state(&mut self.skins, id),
            None => Worn::default().state(&mut self.skins, id),
        }
    }

    fn answers(&mut self, what: i32) {
        let a = self.s.head.ask;
        let is = match what {
            ask::EVENT => {
                self.events += 1;
                Heard::Event(a.id, self.clip_at[&a.clip], a.which)
            }
            ask::BEHAVIOUR => Heard::Behaviour(a.id, a.dt),
            ask::BEFORE => Heard::Before(a.id),
            ask::AFTER => Heard::After(a.id),
            ask::AIM if a.which < 0 => Heard::Finds(a.id),
            ask::AIM => Heard::Aim(a.id),
            ask::LINES => Heard::Lines(a.id),
            ask::TOLD => {
                self.stops += 1;
                return;
            }
            // nobody here has any, but for those a check gave some
            ask::BONES => {
                self.states(a.id);
                return;
            }
            ask::SEWN if self.full => return,
            ask::SEWN => return self.sewn.extend(self.skins.holds_all().into_iter().map(|(p, bones, shares)| (p, (bones, shares)))),
            ask::XFORM.. => return self.x.answer(what - ask::XFORM),
            _ => return self.p.answer(self.clip_at[&a.clip], what - ask::POSE),
        };
        self.heard.push(is);
        let mut k = 0;
        while k < self.acts.len() && !self.threw {
            if self.acts[k].0 == is {
                let act = self.acts.remove(k).1;
                self.acts(act);
            } else {
                k += 1;
            }
        }
        if let Some(game) = self.game {
            game(self, is);
        }
        if what == ask::AIM && a.which < 0 && self.aim.is_some() {
            self.s.looks[index(a.id)].at = self.part_id(self.s.looks[index(a.id)].target, 0);
        }
        let to = &mut self.s.head.ask;
        to.yes = i32::from(match what {
            ask::BEHAVIOUR => self.x.w.lives(a.id),
            ask::BEFORE => self.corrects.0,
            ask::AFTER => self.corrects.1,
            ask::AIM => self.aim.is_some(),
            _ => false,
        });
        (to.yaw, to.pitch) = self.aim.unwrap_or_default();
    }

    pub(in crate::alloy::db) fn acts(&mut self, act: Act) {
        match act {
            Act::Play(id, a, flags) => _ = self.play(id, a, flags),
            Act::Stop(id) => self.stop(id),
            Act::Drop(id) => self.drop(id),
            Act::Step(id, dt) => {
                self.s.rows[index(id)].anim_at = 0;
                self.step(id, dt);
            }
            Act::Look(id) => self.s.look_clear(index(id)),
            Act::Winds(id, to) => self.run(id, 0).time = to,
            Act::Throws => self.threw = true,
        }
    }

    /// What was heard since the last time, but for what is only told.
    pub(in crate::alloy::db) fn taken(&mut self) -> Vec<Heard> {
        core::mem::take(&mut self.heard).into_iter().filter(|h| !matches!(h, Heard::Told(..) | Heard::Lines(_))).collect()
    }

    pub(in crate::alloy::db) fn told(&mut self, what: i32) -> Vec<usize> {
        core::mem::take(&mut self.heard).into_iter().filter_map(|h| if let Heard::Told(w, i) = h { (w == what).then_some(i) } else { None }).collect()
    }

    /// How often `id` was composed.
    pub(in crate::alloy::db) fn composed(&mut self, id: u32) -> i32 {
        // SAFETY: the step has a row of it for each object.
        unsafe { self.x.x.view().counts.add(index(id)).read() }
    }

    /// Where the first part of `id` was lifted to.
    pub(in crate::alloy::db) fn height(&self, id: u32) -> f32 {
        self.p.w.part_pos(self.x.part(id, 0))[2]
    }

    /// What the audit found, by the place of each kind.
    pub(in crate::alloy::db) fn audited(&self) -> Vec<(usize, i32)> {
        (0..).map_while(|k| Some((k, self.s.audited(k)?.1))).filter(|k| k.1 != 0).collect()
    }

    /// Nothing is held that nobody plays, and nobody is stepped or has a block who has none.
    pub(in crate::alloy::db) fn check(&mut self) {
        let mut plays = BTreeMap::<i32, u32>::new();
        for i in 0..self.x.w.object_count {
            let r = self.s.rows[i];
            assert_eq!(r.run_n == 0, r.block_at == 0, "a block goes with the last run");
            for k in 0..usize::from(r.run_n) {
                *plays.entry(self.s.runs[self.s.slot(i, k)].clip).or_default() += 1;
            }
            assert!(r.active_at == 0 || self.s.active[r.active_at as usize - 1] == i as u32, "who is stepped knows where it stands");
        }
        for k in 0..self.s.clips.len() {
            let users = self.s.clips.get(k as i32).expect("a row").users;
            assert_eq!(users, plays.get(&(k as i32)).copied().unwrap_or(0), "clip {k} is held by who plays it");
        }
        assert_eq!(self.s.clips.users(), plays.values().sum::<u32>() as usize);
        assert_eq!((self.s.clips.held(), self.s.playing), (self.s.clips.users(), self.s.clips.users()));
        let w = self.w();
        self.s.audit_all(&w);
        assert_eq!(self.audited(), []);
        assert_eq!(self.s.clips.unheld(), self.s.clips.len() - plays.len());
        assert!(self.s.jobs.is_empty() && self.s.hits.is_empty() && self.s.head.depth == 0 && self.s.wait == Wait::Own, "nothing is under way");
        assert!(self.s.laying.is_none() && self.s.piece.is_none() && self.s.pieces.is_empty(), "and no skin is half laid");
        assert_eq!(self.s.active.iter().filter(|&&i| self.s.rows[i as usize].active_at == 0).count(), 0);
    }
}

impl Drop for Town {
    fn drop(&mut self) {
        // it frees what it made, and `x` what is its
        self.p.w = self.own;
    }
}
