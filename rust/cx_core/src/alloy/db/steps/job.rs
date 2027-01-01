//! What is under way, one job below the other, and how each goes on when C# did what it was asked.

use super::runs::{Play, Playing};
use super::step::{Advancing, Stepping};
use super::world::index;
use super::{Sewing, Steps, Told, Wait, World, ask, part};
use crate::alloy::db::skins::Need;
use crate::alloy::db::posing::{Maths, ask as pose_ask};
use crate::alloy::db::transforms::{Looks, V3, ask as xform_ask, cause, event, flag, how};

/// What a walk goes by, besides [`super::Head`].
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Input {
    pub scene: u32,
    pub dt: f32,
    /// `alloy.animdist`, 0 for off.
    pub dist: f32,
    /// The world's eye, if it is known.
    pub eye: V3,
    pub eye_known: u8,
    /// [`Self::looks`] and the lamps say what is in view.
    pub looks_known: u8,
    /// Models have levels of detail.
    pub levels: u8,
    pub pad: u8,
    pub player: i32,
    /// The interface's scale.
    pub interface: f32,
    pub level_reach: f32,
    pub level_band: f32,
    pub looks: Looks,
    /// The lamps that may light the view: so many places and reaches, and how far from where one may be.
    pub lit_n: i32,
    pub lit_pos: *const V3,
    pub lit_reach: *const f32,
    pub lit_focus: V3,
    pub lit_far: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Job {
    /// A call of C# begins, while the one below it waits for this.
    Call(Wait),
    Walk(Walking),
    Step(Stepping),
    Advance(Advancing),
    Play(Playing),
    Alone(Alone),
    /// One object is composed, or all that is marked, as a call of its own.
    Composed,
    Skins(Skinning),
}

/// How a job goes on.
pub(super) enum Flow {
    /// It is done, and says so.
    Done(i32),
    /// C# is asked.
    Asks(i32),
    /// It waits for another.
    Calls(Job),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Walking {
    scene: u32,
    dt: f32,
    interface: f32,
    world: bool,
    /// How many of the list are left, and who is stepped now.
    k: usize,
    i: usize,
    at: WalkAt,
    /// Where the levels are chosen from, if they are.
    eye: V3,
    levels: Option<(bool, f32, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum WalkAt {
    Next,
    Stepped,
    Over,
    Composed,
    Skinned,
}

/// One object is stepped outside any walk, by nothing held back.
#[derive(Clone, Copy, Debug)]
pub(super) struct Alone {
    id: u32,
    dt: f32,
    interface: f32,
    gate: i32,
    on: u8,
    world_active: u8,
    at: WalkAt,
}

/// The skins of who was composed.
#[derive(Clone, Copy, Debug)]
pub(super) struct Skinning {
    k: usize,
    /// Where the list ended when this turn began, and how many turns there were.
    end: usize,
    turns: u32,
    i: usize,
    at: SkinAt,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum SkinAt {
    Next,
    Carried,
    Tree,
}

impl Skinning {
    const NEW: Self = Self { k: 0, end: 0, turns: 0, i: 0, at: SkinAt::Next };
    /// What moves by its own skins being laid would come again and again: after so many turns the rest waits for the next frame.
    const TURNS: u32 = if cfg!(miri) { 4 } else { 16 };
}

impl Steps {
    // ---- what C# calls for; each comes back with what C# is asked or with ask::NOTHING ----

    /// Steps everybody of a scene who has something to do, and composes what moved.
    ///
    /// # Safety
    /// The lamps of `by` are as many as it says.
    pub unsafe fn animate<M: Maths>(&mut self, w: &World, by: &Input) -> i32 {
        self.airs(w);
        self.begin();
        if !w.x.scenes().valid(by.scene) {
            return self.over(0);
        }
        let s = index(by.scene);
        let world = w.x.scene_is_world(s) != 0;
        self.begin_pass(Some(s));
        if world {
            // the others go on from where the list was gone through to: there are some seven of them in a frame
            let head = &mut w.xf().head;
            (head.objects_to, head.unsettled) = (0, 1);
        }
        *(if world { &mut self.head.world_walks } else { &mut self.head.panel_walks }) += 1;
        self.poll_marked(w);
        let eye = (by.eye_known != 0).then_some(by.eye);
        self.rate_begin(w, by.scene, world, eye, by.dist, by.player);
        if self.rate.on != 0 && by.looks_known != 0 {
            let gate = &mut w.xf().gate;
            gate.look(&by.looks);
            let n = if by.lit_pos.is_null() || by.lit_reach.is_null() { 0 } else { usize::try_from(by.lit_n).unwrap_or(0) };
            // SAFETY: the caller's.
            gate.light(by.lit_focus, by.lit_far, (0..n).map(|k| unsafe { (by.lit_pos.add(k).read(), by.lit_reach.add(k).read()) }));
        }
        self.sewing = Sewing { counts: world, ..Sewing::default() };
        let levels = (world && by.eye_known != 0).then_some((by.levels != 0, by.level_reach, by.level_band));
        let walk = Walking { scene: by.scene, dt: by.dt, interface: by.interface, world, k: self.active.len(), i: 0, at: WalkAt::Next, eye: by.eye, levels };
        self.jobs.push(Job::Walk(walk));
        self.run::<M>(w)
    }

    /// Steps object `id`, which is `depth` deep in the behaviours of others. Whether it is there still.
    pub fn step<M: Maths>(&mut self, w: &World, id: u32, dt: f32, depth: i32) -> i32 {
        self.airs(w);
        self.begin();
        self.jobs.push(Job::Step(Stepping::new(id, dt, depth)));
        self.run::<M>(w)
    }

    /// A share of a step of object `id`, for checks: see [`part`].
    pub fn part<M: Maths>(&mut self, w: &World, id: u32, dt: f32, which: i32) -> i32 {
        self.airs(w);
        self.begin();
        if !w.x.lives(id) {
            return self.over(0);
        }
        self.jobs.push(match which {
            part::ADVANCE => Job::Advance(Advancing::new(id, dt, usize::from(self.rows[index(id)].run_n))),
            part::LOOK => Job::Step(Stepping::looking(id, dt)),
            part::POSE => Job::Advance(Advancing::posing(id, dt)),
            part::MARKS => Job::Advance(Advancing::marking(id)),
            _ => Job::Step(Stepping::finishing(id)),
        });
        self.run::<M>(w)
    }

    /// Steps object `id` whether it was stepped or not, and composes what moved.
    pub fn alone<M: Maths>(&mut self, w: &World, id: u32, dt: f32, interface: f32) -> i32 {
        self.airs(w);
        self.begin();
        if !w.x.lives(id) {
            return self.over(0);
        }
        self.rows[index(id)].anim_at = 0;
        let gate = &mut w.xf().gate;
        let job = Alone { id, dt, interface, gate: core::mem::take(&mut gate.on), on: core::mem::take(&mut self.rate.on), world_active: core::mem::take(&mut self.rate.world_active), at: WalkAt::Next };
        self.jobs.push(Job::Alone(job));
        self.run::<M>(w)
    }

    /// Has object `id` play something: see [`Play`]. What the game is answered.
    pub fn play<M: Maths>(&mut self, w: &World, id: u32, of: Play) -> i32 {
        self.airs(w);
        self.begin();
        if !w.x.lives(id) {
            return self.over(0);
        }
        self.jobs.push(Job::Play(Playing::new(id, of)));
        self.run::<M>(w)
    }

    /// Composes object `i`: see [`crate::alloy::db::transforms::Xforms::one`].
    pub fn compose<M: Maths>(&mut self, w: &World, i: usize, why: u8, way: u8) -> i32 {
        self.begin();
        self.jobs.push(Job::Composed);
        match self.one(w, i, why, way) {
            Ok(()) => self.run::<M>(w),
            Err(what) => self.comes_back(what),
        }
    }

    /// Composes what was marked, then `then`: see [`crate::alloy::db::transforms::Xforms::pending`].
    pub fn pending<M: Maths>(&mut self, w: &World, interface: f32, then: Option<u32>) -> i32 {
        self.begin();
        self.jobs.push(Job::Composed);
        let asks = w.xf().pending(&w.x, interface, then);
        match self.composed(w, asks) {
            Ok(()) => self.run::<M>(w),
            Err(what) => self.comes_back(what),
        }
    }

    /// The frame's end: see [`crate::alloy::db::transforms::Xforms::settle`].
    pub fn settle<M: Maths>(&mut self, w: &World, interface: f32) -> i32 {
        self.audit(w);
        self.begin();
        self.jobs.push(Job::Skins(Skinning::NEW));
        let asks = w.xf().settle(&w.x, interface);
        match self.composed(w, asks) {
            Ok(()) => self.run::<M>(w),
            Err(what) => self.comes_back(what),
        }
    }

    /// C# did what it was asked.
    pub fn answered<M: Maths>(&mut self, w: &World) -> i32 {
        self.airs(w);
        self.told.clear();
        if self.jobs.is_empty() {
            return self.comes_back(ask::NOTHING);
        }
        let done = match core::mem::take(&mut self.wait) {
            Wait::Own => Ok(()),
            Wait::Pose => {
                let asks = w.pose().answered::<M>(&w.p);
                self.posed::<M>(w, asks)
            }
            Wait::Shape => self.posed::<M>(w, pose_ask::MORPH),
            Wait::Xforms => {
                let asks = w.xf().answered(&w.x);
                self.composed(w, asks)
            }
        };
        match done {
            Ok(()) => self.run::<M>(w),
            Err(what) => self.comes_back(what),
        }
    }

    /// A call of C# is given up, which something threw out of: whatever began since there were `depth` jobs.
    pub fn drop_to(&mut self, w: &World, depth: i32) {
        self.laying = None;
        w.skin().asks_anew();
        w.cloth().asks_anew();
        while self.jobs.len() > usize::try_from(depth).unwrap_or(0) {
            match self.jobs.pop() {
                Some(Job::Call(wait)) => self.wait = wait,
                Some(job) => self.ends(w, &job),
                None => break,
            }
        }
        self.told.clear();
        self.pieces.clear();
        self.piece = None;
        self.head.told_n = 0;
        self.head.depth = self.jobs.len() as i32;
    }

    // ---- the work ----

    fn begin(&mut self) {
        self.told.clear();
        self.jobs.push(Job::Call(core::mem::take(&mut self.wait)));
    }

    /// The call that C# made last is done.
    fn over(&mut self, out: i32) -> i32 {
        if let Some(Job::Call(wait)) = self.jobs.pop() {
            self.wait = wait;
        }
        self.head.out = out;
        self.comes_back(ask::NOTHING)
    }

    fn comes_back(&mut self, what: i32) -> i32 {
        self.urgent = false;
        (self.head.told, self.head.told_n) = (self.told.as_ptr(), self.told.len() as i32);
        self.head.depth = self.jobs.len() as i32;
        what
    }

    fn run<M: Maths>(&mut self, w: &World) -> i32 {
        let mut said = 0;
        loop {
            let Some(mut job) = self.jobs.pop() else { return self.comes_back(ask::NOTHING) };
            let flow = match &mut job {
                Job::Call(wait) => {
                    self.wait = *wait;
                    self.head.out = said;
                    return self.comes_back(ask::NOTHING);
                }
                Job::Walk(j) => self.walking(w, j, said),
                Job::Step(j) => self.stepping(w, j, said),
                Job::Advance(j) => self.advancing::<M>(w, j),
                Job::Play(j) => match self.playing(w, j) {
                    Ok(out) => Flow::Done(out),
                    Err(what) => Flow::Asks(what),
                },
                Job::Alone(j) => self.stepping_alone(w, j),
                Job::Composed => Flow::Done(0),
                Job::Skins(j) => match self.skinning(w, j) {
                    Ok(()) => Flow::Done(0),
                    Err(what) => Flow::Asks(what),
                },
            };
            match flow {
                Flow::Done(out) => {
                    self.ends(w, &job);
                    said = out;
                }
                Flow::Asks(what) => {
                    self.jobs.push(job);
                    return self.comes_back(what);
                }
                Flow::Calls(other) => {
                    self.jobs.push(job);
                    self.jobs.push(other);
                }
            }
        }
    }

    /// What `job` holds is let go, whether it came to its end or not.
    fn ends(&mut self, w: &World, job: &Job) {
        match job {
            Job::Walk(_) => {
                self.rate_end(w);
                self.sewing.counts = false;
            }
            Job::Alone(j) if j.at == WalkAt::Stepped => self.alone_ends(w, j),
            Job::Advance(j) => {
                self.clips.let_go(j.clip);
                self.hits.truncate(j.hits);
            }
            Job::Play(j) => {
                self.clips.let_go(j.clip);
                self.clips.let_go(j.old);
            }
            _ => {}
        }
    }

    fn next_pass(&mut self) -> i32 {
        self.head.frame = crate::alloy::db::anim::anim_next_pass(self.head.frame);
        self.head.frame
    }

    /// Another walk begins, over scene `s` when that is one.
    pub fn begin_pass(&mut self, s: Option<usize>) {
        let pass = self.next_pass();
        if let Some(s) = s.filter(|&s| s < self.passes.len()) {
            self.passes[s] = pass;
        }
    }

    /// The walk that object `i` is stepped in, 0 when it is in no scene.
    pub(super) fn pass_of(&mut self, w: &World, i: usize) -> i32 {
        let Some(s) = w.scene_of(i).filter(|&s| s < self.passes.len()) else { return 0 };
        if self.passes[s] == 0 {
            self.passes[s] = self.next_pass();
        }
        self.passes[s]
    }

    // ---- the two other steps ----

    /// The pose step is done, or asks something.
    pub(super) fn posed<M: Maths>(&mut self, w: &World, mut asks: i32) -> Result<(), i32> {
        while asks == pose_ask::MORPH {
            // (as many as the object and its pieces have parts)
            if let Err(need) = w.pose().shape(&w.p, |p, shapes, t, much| w.cloth().morph(w, p, shapes, t, much)) {
                self.wait = Wait::Shape;
                return Err(self.wants_cloth(w, need));
            }
            self.airs(w);
            asks = w.pose().answered::<M>(&w.p);
        }
        if asks == pose_ask::NOTHING {
            return Ok(());
        }
        self.wait = Wait::Pose;
        Err(ask::POSE + asks)
    }

    /// The same of the transform step, whose events are heard.
    pub(super) fn composed(&mut self, w: &World, asks: i32) -> Result<(), i32> {
        if asks != xform_ask::NOTHING {
            self.wait = Wait::Xforms;
            return Err(ask::XFORM + asks);
        }
        let mut k = 0;
        while let Some(e) = w.xf().said(k) {
            k += 1;
            let i = usize::try_from(e.obj).unwrap_or(0);
            match e.what {
                event::MOVED => {
                    if e.value != 0.0 || self.has_work(i) || self.rows[i].skin != 0 {
                        self.active_add(i);
                    }
                }
                event::ACTIVE => self.active_add(i),
                event::SKIN => self.skin_moved(w, i),
                _ => {
                    // (a box of numbers beyond measure has no size, and who has none is not told of again: that hangs on when it is heard)
                    self.urgent |= e.what == event::CARRIED && w.beyond_measure(i);
                    self.told.push(Told { what: e.what, obj: e.obj, on: e.told, value: e.value, ..Told::default() });
                }
            }
        }
        Ok(())
    }

    #[inline]
    pub(super) fn one(&mut self, w: &World, i: usize, why: u8, way: u8) -> Result<(), i32> {
        let asks = w.xf().one(&w.x, i, why, way);
        self.composed(w, asks)
    }

    // ---- the walk ----

    fn walking(&mut self, w: &World, j: &mut Walking, said: i32) -> Flow {
        loop {
            match j.at {
                WalkAt::Next => {
                    let Some(k) = j.k.checked_sub(1) else {
                        self.rate_end(w);
                        j.at = WalkAt::Over;
                        if !j.world {
                            self.head.ask.id = j.scene;
                            return Flow::Asks(ask::LINES);
                        }
                        continue;
                    };
                    j.k = k;
                    let Some(&i) = self.active.get(k) else { continue };
                    j.i = i as usize;
                    if !w.x.objects().live_at(j.i) {
                        self.active_remove_at(k);
                    } else if w.x.obj_scene(j.i) == j.scene {
                        j.at = WalkAt::Stepped;
                        return Flow::Calls(Job::Step(Stepping::new(w.x.objects().id_at(j.i), j.dt, 0)));
                    }
                }
                WalkAt::Stepped => {
                    j.at = WalkAt::Next;
                    if said == 0 || !self.needs_active(w, j.i) {
                        if self.active.get(j.k) == Some(&(j.i as u32)) {
                            self.active_remove_at(j.k);
                        } else {
                            self.active_remove(j.i);
                        }
                    }
                }
                WalkAt::Over => {
                    if let Some((on, reach, band)) = j.levels.filter(|_| w.xf().head.lod_n > 0) {
                        w.xf().choose_levels(&w.x, index(j.scene), j.eye, on, reach, band);
                    }
                    j.at = WalkAt::Composed;
                    let asks = w.xf().pending(&w.x, j.interface, None);
                    if let Err(what) = self.composed(w, asks) {
                        return Flow::Asks(what);
                    }
                }
                WalkAt::Composed if self.urgent => return Flow::Asks(ask::TOLD),
                WalkAt::Composed => {
                    j.at = WalkAt::Skinned;
                    if !self.skins.is_empty() {
                        return Flow::Calls(Job::Skins(Skinning::NEW));
                    }
                }
                WalkAt::Skinned => return Flow::Done(0),
            }
        }
    }

    fn alone_ends(&mut self, w: &World, j: &Alone) {
        w.xf().gate.on = j.gate;
        (self.rate.on, self.rate.world_active) = (j.on, j.world_active);
    }

    fn stepping_alone(&mut self, w: &World, j: &mut Alone) -> Flow {
        match j.at {
            WalkAt::Next => {
                j.at = WalkAt::Stepped;
                Flow::Calls(Job::Step(Stepping::new(j.id, j.dt, 0)))
            }
            WalkAt::Stepped => {
                self.alone_ends(w, j);
                j.at = WalkAt::Composed;
                let asks = w.xf().pending(&w.x, j.interface, None);
                match self.composed(w, asks) {
                    Ok(()) => Flow::Calls(Job::Skins(Skinning::NEW)),
                    Err(what) => {
                        j.at = WalkAt::Over;
                        Flow::Asks(what)
                    }
                }
            }
            WalkAt::Over => {
                j.at = WalkAt::Composed;
                Flow::Calls(Job::Skins(Skinning::NEW))
            }
            _ => Flow::Done(0),
        }
    }

    // ---- skins ----

    /// The skins of whoever was composed outside a step, or carried along in one.
    fn skinning(&mut self, w: &World, j: &mut Skinning) -> Result<(), i32> {
        loop {
            match j.at {
                SkinAt::Next => {
                    // (what is composed meanwhile comes behind, in the next turn)
                    if j.k >= j.end {
                        if j.turns == Skinning::TURNS || j.k >= self.skins.len() {
                            self.skins.drain(..j.k.min(self.skins.len()));
                            return Ok(());
                        }
                        (j.end, j.turns) = (self.skins.len(), j.turns + 1);
                    }
                    let Some(&i) = self.skins.get(j.k) else {
                        self.skins.clear();
                        return Ok(());
                    };
                    j.k += 1;
                    j.i = i as usize;
                    self.rows[j.i].queued = 0;
                    let f = w.p.flags(j.i);
                    if !w.x.objects().live_at(j.i) || f & flag::SKIN_DUE == 0 {
                        continue;
                    }
                    w.unflag(j.i, flag::SKIN_DUE);
                    j.at = SkinAt::Carried;
                    if f & flag::CHILDREN_DUE != 0 {
                        self.one(w, j.i, cause::OTHER, how::CARRIED)?;
                    }
                }
                SkinAt::Carried => {
                    self.skin_tree(j.i, w);
                    j.at = SkinAt::Tree;
                }
                SkinAt::Tree => {
                    self.skin_pieces(w)?;
                    j.at = SkinAt::Next;
                }
            }
        }
    }

    /// The skins of object `i`, then those of the pieces of its tree, whose bones are its parts: all of them in [`Self::skin_pieces`].
    pub(super) fn skin_tree(&mut self, i: usize, w: &World) {
        self.laying = Some((i, 0));
        self.piece = None;
        self.pieces.clear();
        self.pieces.push(w.p.links().pieces(i as u32));
    }

    /// Lays the skins over their bones that are under way, from where that was left.
    #[inline]
    fn lay(&mut self, w: &World) -> Result<(), i32> {
        if let Some((i, k)) = &mut self.laying
            && self.rows[*i].skin != 0
            && let Err(need) = w.skin().lay(w, *i, k)
        {
            return Err(self.wants(w, need));
        }
        self.laying = None;
        Ok(())
    }

    /// C# is asked what a model says of its bones.
    pub(super) fn wants(&mut self, w: &World, need: Need) -> i32 {
        w.skin().wants(need);
        (self.head.ask.id, self.head.ask.clip, self.head.ask.which) = (need.model, need.part, need.obj);
        ask::BONES
    }

    /// The same of its cloth.
    pub(super) fn wants_cloth(&mut self, w: &World, need: Need) -> i32 {
        w.cloth().wants(need);
        (self.head.ask.id, self.head.ask.clip, self.head.ask.which) = (need.model, need.part, need.obj);
        ask::BONES
    }

    /// Those that are left. A piece that hangs on another that far down has none of its own.
    pub(super) fn skin_pieces(&mut self, w: &World) -> Result<(), i32> {
        const DEEP: usize = 4;
        self.lay(w)?;
        if let Some(c) = self.piece.take() {
            self.piece_composed(w, c)?;
        }
        while let Some(walk) = self.pieces.last_mut() {
            let Some(c) = walk.step(&mut w.p.links()) else {
                self.pieces.pop();
                continue;
            };
            let c = index(c);
            if self.pieces.len() < DEEP {
                self.pieces.push(w.p.links().pieces(c as u32));
            }
            if self.rows[c].skin != 0 {
                self.piece = Some(c);
                self.one(w, c, cause::OTHER, how::IF_STALE)?;
                self.piece = None;
            }
            self.piece_composed(w, c)?;
        }
        Ok(())
    }

    fn piece_composed(&mut self, w: &World, c: usize) -> Result<(), i32> {
        w.unflag(c, flag::SKIN_DUE);
        self.laying = Some((c, 0));
        self.lay(w)
    }

    // ---- seams ----

    /// Sews what object `id` wears together, if that is due and there is time for it. Whether it did; or what C# is asked, [`ask::SEWN`] when there are
    /// pieces to draw and [`Self::sewn`] is the next.
    pub(super) fn sew(&mut self, w: &World, id: u32) -> Result<bool, i32> {
        let i = index(id);
        if self.rows[i].stitch == 0 {
            return Ok(false);
        }
        // (the look up a tree ends after so many steps, and who was found there may be worn himself: sewn alone he would take his own seam apart)
        let root = w.tree_root(i);
        if root != i {
            self.rows[i].stitch = 0;
            self.sew_due(w, w.x.objects().id_at(root));
            return Ok(false);
        }
        let s = &mut self.sewing;
        let skins = w.skin();
        if s.counts && s.n > 0 && s.took >= skins.budget_ns() {
            skins.defers();
            self.active_add(i);
            return Ok(false);
        }
        s.since = if s.counts { (self.clock)() } else { 0 };
        match skins.sew(w, id) {
            Err(need) => Err(self.wants(w, need)),
            Ok(pieces) => {
                self.rows[i].stitch = 0;
                if pieces {
                    self.head.ask.id = id;
                    return Err(ask::SEWN);
                }
                self.sewed(w, id);
                Ok(true)
            }
        }
    }

    /// C# has the pieces that came of it.
    pub(super) fn sewn(&mut self, w: &World, id: u32) {
        w.skin().sewn(w, id);
        self.sewed(w, id);
    }

    fn sewed(&mut self, _w: &World, _id: u32) {
        #[cfg(test)]
        _w.skin().done.push((index(_id), true));
        let s = &mut self.sewing;
        if s.counts {
            (s.took, s.n) = (s.took + (self.clock)() - s.since, s.n + 1);
        }
    }
}
