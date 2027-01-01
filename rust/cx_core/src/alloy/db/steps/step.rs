//! One object's step, in the order of the engine's own: its behaviour, its animations from the oldest to the newest, what it looks at, its cloth,
//! its matrices and its skins.

use super::job::{Flow, Job};
use super::runs::run_flag;
use super::world::index;
use super::{EVENT_DONE, EVENT_KEY, EVENT_LOOP, EVENT_START, Steps, World, ask, layer, light, told};
use crate::alloy::db::anim::{
    AnimAdvancePhase, PART_KIND_LIGHT, anim_advance_fade_decrement, anim_advance_phase1, anim_gates_allow, anim_ramp_step, anim_weight_ramp, event_collect_window,
};
use crate::alloy::db::cloths::Far;
use crate::alloy::db::posing::{Maths, Request, dirty};
use crate::alloy::db::transforms::{cause, flag, how, mark};
use crate::anim::curves::crossfade_ease;

/// `SceneDb.NoPrevPos`: nobody heard of it yet.
const NO_PREV: f32 = -1e7;
/// `ObjAnim.Sync`: it goes as fast as whoever it is attached to.
const SYNC: u32 = 1 << 3;
/// The band from which on cloth hangs still, and the share of the nearest band's reach within which walls hold it.
const RESTS: u8 = 2;
const WALLS: f32 = 0.5;
/// `SceneDb.PartLitAnim`: an animation changes the light for good.
const LIT_KEYED: u8 = 1 << 3;

#[derive(Clone, Copy, Debug)]
pub(super) struct Stepping {
    id: u32,
    dt: f32,
    depth: i32,
    at: At,
    /// It is out of view: its clock stands.
    held: bool,
    layered: bool,
    sewn: bool,
    /// Its marks before it was composed.
    flags: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    Begins,
    Deferred,
    Behaved,
    Before,
    Queued,
    Runs,
    Advanced,
    Looks,
    Aimed,
    Looked,
    Layered,
    After,
    Cloaked,
    Draped,
    Cloth,
    Tail,
    Composed,
    Sews,
    Sewn,
    Laid,
    Skins,
    Heard,
    Skinned,
}

impl Stepping {
    pub(super) fn new(id: u32, dt: f32, depth: i32) -> Self {
        Self { id, dt, depth, at: At::Begins, held: false, layered: false, sewn: false, flags: 0 }
    }

    /// The look alone, and all that comes after the pose alone.
    pub(super) fn looking(id: u32, dt: f32) -> Self {
        Self { at: At::Looks, depth: -1, ..Self::new(id, dt, 0) }
    }

    pub(super) fn finishing(id: u32) -> Self {
        Self { at: At::Cloth, ..Self::new(id, 0.0, 0) }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Advancing {
    id: u32,
    dt: f32,
    /// Which run it is at, and how many are left with it.
    k: usize,
    at: RunAt,
    /// What that plays, held while it is told of.
    pub clip: i32,
    was: AnimAdvancePhase,
    weight: f32,
    from: f32,
    to: f32,
    back: bool,
    marks: bool,
    /// Its share of [`Steps::hits`], and how many of those it told of.
    pub hits: usize,
    told: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum RunAt {
    Next,
    Done,
    Looped,
    Started,
    Ramps,
    Weighed,
    Posed,
    Marks,
    Keys,
}

impl Advancing {
    pub(super) fn new(id: u32, dt: f32, n: usize) -> Self {
        Self { id, dt, k: n, at: RunAt::Next, clip: -1, was: AnimAdvancePhase::default(), weight: 0.0, from: 0.0, to: 0.0, back: false, marks: false, hits: usize::MAX, told: 0 }
    }

    pub(super) fn posing(id: u32, weight: f32) -> Self {
        Self { weight, at: RunAt::Weighed, ..Self::new(id, 0.0, 0) }
    }

    pub(super) fn marking(id: u32) -> Self {
        Self { at: RunAt::Marks, ..Self::new(id, 0.0, 0) }
    }
}

/// Goes on when C# has nothing to do, and else comes back to where [`At`] points now.
macro_rules! on {
    ($may:expr) => {
        if let Err(what) = $may {
            return Flow::Asks(what);
        }
    };
}

impl Steps {
    pub(super) fn stepping(&mut self, w: &World, j: &mut Stepping, said: i32) -> Flow {
        let i = index(j.id);
        loop {
            match j.at {
                At::Begins => {
                    if !w.x.lives(j.id) {
                        return Flow::Done(0);
                    }
                    let pass = self.pass_of(w, i);
                    if pass != 0 && self.rows[i].anim_at == pass {
                        self.head.skipped += 1;
                        return Flow::Done(1);
                    }
                    self.stirs(w, i);
                    if self.is_idle(w, i) {
                        self.head.idle += 1;
                        return Flow::Done(1);
                    }
                    if pass != 0 {
                        self.rows[i].anim_at = pass;
                    }
                    self.head.objects += 1;
                    self.head.world_steps += i32::from(w.scene_of(i).is_some_and(|s| w.x.scene_is_world(s) != 0));

                    j.held = self.out_of_view(w, i);
                    if !j.held && self.rate.world_active != 0 && w.x.obj_flags(i) & super::world::CREATURE != 0 && w.x.obj_attach_to(i) == 0 {
                        self.rate_seen(w, i);
                    }
                    let settles = self.head.settling != 0 && self.rows[i].light != 0 && !self.is_settled(i);
                    let was = self.rows[i].band;
                    let dt = if j.held || settles { j.dt } else { self.rate_step(w, i, j.dt) };
                    if dt < 0.0 {
                        // cloth goes on in every second walk, and settles in the one in which it stops
                        if (self.rows[i].band <= 1 || was <= 1) && self.rows[i].dangly != 0 {
                            j.at = At::Deferred;
                            continue;
                        }
                        return Flow::Done(1);
                    }
                    j.dt = dt;
                    self.ramps(w, i, dt);
                    j.at = At::Behaved;
                    self.head.ask.yes = 1;
                    if self.rows[i].behaves != 0 {
                        (self.head.ask.dt, self.head.ask.which) = (dt, j.depth);
                        return self.asks(j.id, ask::BEHAVIOUR);
                    }
                }
                At::Deferred => {
                    on!(self.cloth(w, i));
                    return Flow::Done(1);
                }
                At::Behaved => {
                    if self.head.ask.yes == 0 || !w.x.lives(j.id) {
                        return Flow::Done(0);
                    }
                    let scene = w.scene_of(i);
                    if !anim_gates_allow(scene.is_some(), scene.is_some_and(|s| w.scene_plays(s)), w.p.flags(i)) {
                        j.at = At::Cloth;
                        continue;
                    }
                    if j.held {
                        // it does not swing out of view either
                        self.head.world_held += 1;
                        self.rate_forget(i);
                        self.cloak_rests(w, i);
                        j.at = At::Tail;
                        continue;
                    }
                    j.layered = self.head.layer != layer::NONE && w.x.obj_flags(i) & super::world::CREATURE != 0;
                    j.at = At::Before;
                    self.head.ask.yes = 0;
                    if j.layered && self.head.layer == layer::ASKS {
                        self.head.ask.dt = j.dt;
                        return self.asks(j.id, ask::BEFORE);
                    }
                }
                At::Before => {
                    // a fade begins from what the parts have, so the corrections went before it
                    let bared = self.cloak_bare(w, i);
                    if bared || self.head.ask.yes != 0 {
                        self.moved(w, i);
                    }
                    j.at = At::Runs;
                    if let Some(k) = usize::from(self.rows[i].run_n).checked_sub(1)
                        && let Some(clip) = self.unqueue(i, k)
                    {
                        j.at = At::Queued;
                        on!(self.event(w, j.id, clip, EVENT_START));
                    }
                }
                At::Queued => {
                    if !w.x.lives(j.id) {
                        return Flow::Done(0);
                    }
                    j.at = At::Runs;
                }
                At::Runs => {
                    let up = w.x.obj_attach_to(i);
                    let dt = if w.p.flags(i) & SYNC != 0 && w.x.lives(up) { j.dt * self.rows[index(up)].speed } else { j.dt };
                    let n = usize::from(self.rows[i].run_n);
                    j.at = At::Advanced;
                    if n != 0 {
                        return Flow::Calls(Job::Advance(Advancing::new(j.id, dt, n)));
                    }
                    w.unflag(i, flag::POSE_OWED);
                    j.at = At::Looks;
                }
                At::Advanced => {
                    if said == 0 {
                        return Flow::Done(0);
                    }
                    w.unflag(i, flag::POSE_OWED);
                    j.at = At::Looks;
                }
                At::Looks => {
                    j.at = At::Aimed;
                    on!(self.look(w, i, j.dt));
                    j.at = At::Looked;
                }
                At::Aimed => {
                    self.aimed(w, i, j.dt);
                    j.at = At::Looked;
                }
                At::Looked => {
                    if j.depth < 0 {
                        return Flow::Done(1);
                    }
                    j.at = At::Cloaked;
                    // who corrects nothing reads no matrices either, and then only the cloth wants them before the end
                    let wants = self.head.layer == layer::ASKS || self.rows[i].dangly != 0;
                    if j.layered && wants && w.x.lives(j.id) {
                        // what it carries is owed by this one, and placed once by the last. What is attached reads no matrices but the carrier's
                        j.at = At::Layered;
                        if w.x.obj_attach_to(i) == 0 || w.xf().row(i).is_some_and(|r| r.composed_at == 0) {
                            on!(self.one(w, i, cause::STEPPED, how::ALONE));
                        }
                    }
                }
                At::Layered => {
                    j.at = At::After;
                    self.head.ask.yes = 0;
                    if self.head.layer == layer::ASKS {
                        self.head.ask.dt = j.dt;
                        return self.asks(j.id, ask::AFTER);
                    }
                }
                At::After => {
                    if self.head.ask.yes != 0 {
                        self.moved(w, i);
                    }
                    j.at = At::Cloaked;
                }
                At::Cloaked => {
                    if self.head.cloaks == 0 {
                        self.cloak_rests(w, i);
                        j.at = At::Cloth;
                        continue;
                    }
                    match self.cloak_known(w, i) {
                        Err(need) => return Flow::Asks(self.wants(w, need)),
                        Ok(false) => j.at = At::Cloth,
                        Ok(true) => {
                            // as the animation has it, where its wearer is now
                            j.at = At::Draped;
                            on!(self.one(w, i, cause::STEPPED, how::ALONE));
                        }
                    }
                }
                At::Draped => {
                    self.cloak_swings(w, i, j.dt);
                    j.at = At::Cloth;
                }
                At::Cloth => {
                    if self.rows[i].dangly != 0 {
                        on!(self.cloth(w, i));
                    }
                    j.at = At::Tail;
                }
                At::Tail => {
                    let f = w.p.flags(i);
                    (j.flags, j.sewn) = (f, self.rows[i].stitch != 0);
                    if f & (flag::MOVED | flag::SKIN_DUE | flag::CHILDREN_DUE) == 0 && !j.sewn {
                        return Flow::Done(1);
                    }
                    j.at = At::Composed;
                    if f & flag::MOVED != 0 {
                        on!(self.one(w, i, cause::STEPPED, 0));
                    } else {
                        self.head.skin_only += i32::from(f & flag::SKIN_DUE != 0);
                        if f & flag::CHILDREN_DUE != 0 {
                            on!(self.one(w, i, cause::STEPPED, how::CARRIED));
                        }
                    }
                }
                At::Composed => {
                    if j.flags & (flag::MOVED | flag::SKIN_DUE) == 0 && !j.sewn {
                        j.at = At::Heard;
                        continue;
                    }
                    w.unflag(i, flag::SKIN_DUE);
                    j.at = if j.sewn { At::Sews } else { At::Laid };
                    j.sewn = false;
                }
                At::Sews => match self.sew(w, j.id) {
                    Ok(done) => (j.sewn, j.at) = (done, At::Laid),
                    Err(what) => {
                        if what == ask::SEWN {
                            j.at = At::Sewn;
                        }
                        return Flow::Asks(what);
                    }
                },
                At::Sewn => {
                    self.sewn(w, j.id);
                    (j.sewn, j.at) = (true, At::Laid);
                }
                At::Laid => {
                    if j.flags & (flag::MOVED | flag::SKIN_DUE) == 0 && !j.sewn {
                        j.at = At::Heard;
                        continue;
                    }
                    self.skin_tree(i, w);
                    j.at = At::Skins;
                }
                At::Skins => {
                    on!(self.skin_pieces(w));
                    j.at = At::Heard;
                }
                At::Heard => {
                    j.at = At::Skinned;
                    if self.urgent {
                        return self.asks(j.id, ask::TOLD);
                    }
                }
                At::Skinned => return Flow::Done(1),
            }
        }
    }

    fn asks(&mut self, id: u32, what: i32) -> Flow {
        self.head.ask.id = id;
        Flow::Asks(what)
    }

    /// Object `i` moved since its last step: the wind it makes, and the mist it parts.
    fn stirs(&mut self, w: &World, i: usize) {
        if w.in_wind(i) {
            let (now, was) = (w.place(i), w.seam_prev(i));
            w.put_seam_prev(i, now);
            if was[0] != NO_PREV && was != now {
                w.cloth().stirs(w, i, was, now);
            }
        }
        if w.x.walks(i) {
            let (now, was) = (w.place(i), w.mist_prev(i));
            w.put_mist_prev(i, now);
            if was != now {
                w.cloth().wakes(was, now);
                self.tell(told::MIST, i, was, now);
            }
        }
    }

    /// The cloth of object `i` goes on. Beyond so many times the distance within which everybody is stepped in every walk it hangs still, and nearer than
    /// that no wall holds it any more: a whole swing is a pixel there.
    fn cloth(&mut self, w: &World, i: usize) -> Result<(), i32> {
        let r = &*self.rate;
        let far = Far { rests: r.on != 0 && self.rows[i].band >= RESTS, no_walls: r.on != 0 && !self.is_near(w, i, r.dist * r.crowd_scale * WALLS) };
        match w.cloth().walk(w, i, self.head.frame, far) {
            Ok(did) => {
                let r = &mut *self.rate;
                (r.rigid, r.walls) = (r.rigid + did.rigid, r.walls + did.walls);
                self.airs(w);
                Ok(())
            }
            Err(need) => Err(self.wants_cloth(w, need)),
        }
    }

    /// Whether object `i` sits this step out: neither it nor a shadow of it is in view, and it has no light that changes.
    fn out_of_view(&self, w: &World, i: usize) -> bool {
        let x = w.xf();
        if x.gate.on == 0 {
            return false;
        }
        let r = &self.rows[i];
        if r.light != 0 {
            let moves = r.light & light::MOVES != 0 || w.p.parts_of(i).any(|p| w.p.part_kind(p) == PART_KIND_LIGHT && w.p.part_lit_anim(p) & LIT_KEYED != 0);
            if moves || self.head.settling != 0 && !self.is_settled(i) {
                return false;
            }
        }
        x.out_of_view(&w.x, i)
    }

    fn ramps(&mut self, w: &World, i: usize, dt: f32) {
        let r = &mut self.rows[i];
        if r.speed_rate > 0.0 {
            let to = anim_ramp_step(r.speed, r.speed_to, r.speed_rate, dt);
            (r.speed, r.speed_rate) = (to.value, to.rate);
        }
        if r.vis_rate > 0.0 {
            let to = anim_ramp_step(w.vis_scale(i), r.vis_to, r.vis_rate, dt);
            r.vis_rate = to.rate;
            w.put_vis_scale(i, to.value);
            if to.changed != 0 {
                let scales = &mut w.xf().head.scales;
                *scales = scales.wrapping_add(1);
                self.moved(w, i);
            }
        }
        if w.marked(i, mark::TRAVELS) {
            self.moved(w, i);
        }
    }

    /// Run `k` waits no more, if it did: what it plays.
    pub(super) fn unqueue(&mut self, i: usize, k: usize) -> Option<i32> {
        let s = self.slot(i, k);
        let r = self.runs.get_mut(s).filter(|r| k < MAX && r.flags & run_flag::QUEUED != 0)?;
        r.flags &= !run_flag::QUEUED;
        Some(r.clip)
    }

    /// The runs of an object, from the oldest to the newest: each moves on, is posed over what the ones before it made, and says which of its marks
    /// it passed. 0 when the object is gone, for the game may destroy it while it hears of one.
    pub(super) fn advancing<M: Maths>(&mut self, w: &World, j: &mut Advancing) -> Flow {
        let i = index(j.id);
        if j.hits == usize::MAX {
            j.hits = self.hits.len();
        }
        loop {
            match j.at {
                RunAt::Next => {
                    if j.clip >= 0 {
                        self.clips.let_go(core::mem::replace(&mut j.clip, -1));
                    }
                    let Some(k) = j.k.checked_sub(1) else { return Flow::Done(1) };
                    j.k = k;
                    if k >= usize::from(self.rows[i].run_n) {
                        continue;
                    }
                    let s = self.slot(i, k);
                    let r = self.runs[s];
                    let Some(length) = self.clips.get(r.clip).map(|c| c.length) else { continue };
                    if r.flags & run_flag::QUEUED != 0 {
                        continue;
                    }
                    j.clip = r.clip;
                    self.clips.hold(j.clip);
                    let was = anim_advance_phase1(r.time, r.rate, r.blend, r.flags, r.done, j.dt, length);
                    j.was = was;
                    j.weight = was.weight;
                    self.runs[s].prev = was.prev;
                    if was.remove_and_done != 0 {
                        // it is out before anybody hears of it: who looks what runs does not find it
                        self.drop_run(i, k);
                        j.at = RunAt::Done;
                        on!(self.event(w, j.id, j.clip, EVENT_DONE));
                        continue;
                    }
                    if was.wrap_event != 0 {
                        j.to = was.prev + safe(j.dt, true) * safe(r.rate, false);
                        self.runs[s].time = j.to;
                        j.at = RunAt::Looped;
                        on!(self.event(w, j.id, j.clip, EVENT_LOOP));
                        continue;
                    }
                    self.runs[s].time = was.time;
                    j.at = RunAt::Ramps;
                    if was.need_start_queued != 0 {
                        j.at = RunAt::Started;
                        if let Some(below) = k.checked_sub(1)
                            && let Some(clip) = self.unqueue(i, below)
                        {
                            on!(self.event(w, j.id, clip, EVENT_START));
                        }
                    }
                }
                RunAt::Done => {
                    if !w.x.lives(j.id) {
                        return Flow::Done(0);
                    }
                    j.at = RunAt::Next;
                }
                RunAt::Looped => {
                    if !w.x.lives(j.id) {
                        return Flow::Done(0);
                    }
                    if !self.still(w, j.id, i, j.k, j.clip) {
                        j.at = RunAt::Next;
                        continue;
                    }
                    let length = self.clips.get(j.clip).map_or(0.0, |c| c.length);
                    let s = self.slot(i, j.k);
                    let r = &mut self.runs[s];
                    // unless somebody moved it meanwhile it is where the wrap put it
                    r.time = if r.time == j.to {
                        j.was.time
                    } else if j.was.wrap_event == 1 {
                        let t = r.time + length;
                        if t < 0.0 { 0.0 } else { t }
                    } else {
                        let t = r.time - length;
                        if t > length { length } else { t }
                    };
                    j.weight = r.blend;
                    j.at = RunAt::Ramps;
                }
                RunAt::Started => {
                    if !w.x.lives(j.id) {
                        return Flow::Done(0);
                    }
                    if !self.still(w, j.id, i, j.k, j.clip) {
                        j.at = RunAt::Next;
                        continue;
                    }
                    let s = self.slot(i, j.k);
                    let r = &mut self.runs[s];
                    let less = anim_advance_fade_decrement(r.blend, r.fade, j.dt);
                    (r.blend, r.done) = (less.blend, less.done);
                    j.weight = less.weight;
                    j.at = RunAt::Ramps;
                }
                RunAt::Ramps => {
                    let s = self.slot(i, j.k);
                    let r = &mut self.runs[s];
                    let to = anim_weight_ramp(j.weight, r.blend, r.fade, j.dt, r.done, r.flags);
                    r.blend = to.blend;
                    self.head.crossfades += i32::from(to.crossfaded != 0);
                    j.weight = to.weight;
                    if to.evict_older != 0 {
                        j.weight = to.blend;
                        while usize::from(self.rows[i].run_n) > j.k + 1 {
                            self.drop_run(i, j.k + 1);
                        }
                    }
                    let r = &self.runs[s];
                    // (the game may have changed it while it heard of something)
                    (j.back, j.from) = (r.rate < 0.0, r.prev);
                    j.at = RunAt::Weighed;
                }
                RunAt::Weighed => {
                    let s = self.slot(i, j.k);
                    let Some(&r) = self.runs.get(s) else { return Flow::Done(1) };
                    if j.clip < 0 {
                        j.clip = r.clip;
                        self.clips.hold(j.clip);
                        j.from = r.time;
                    }
                    let weight = j.weight;
                    j.to = r.time;
                    // a panel plays the animation of its state again in each update and settles over many small weights, which easing makes nought
                    let eased = self.head.eased != 0 && w.scene_of(i).is_none_or(|s| w.x.scene_is_world(s) != 0);
                    let far = match w.x.obj_lod_shown(i) {
                        n @ 1..=2 => self.rows[i].far[usize::from(n) - 1],
                        _ => 0,
                    };
                    let anim = self.clips.get(j.clip).map_or(0, |c| c.pose);
                    let request = Request {
                        anim, obj: i as i32, far, t: r.time, scale: r.pos_scale, w: if eased { crossfade_ease(weight) } else { weight }, pass: self.head.frame as u32,
                        curved: self.head.curved, driven: self.head.driven, pad: [0; 6],
                    };
                    j.at = RunAt::Posed;
                    self.head.ask.clip = j.clip;
                    let asks = w.pose().pose_by::<M>(&w.p, request);
                    on!(self.posed::<M>(w, asks));
                }
                RunAt::Posed => {
                    let done = w.pose().done();
                    j.marks = done.wrote != 0 && done.placed != 0;
                    if let Some(c) = self.clips.get_mut(j.clip) {
                        c.pose = done.request.anim;
                    }
                    // what a piece moved is composed and skinned with whoever wears it
                    let mut k = 0;
                    while let Some(m) = w.pose().moved_at(k) {
                        k += 1;
                        if (m == i || !w.x.is_piece(m)) && self.needs_active(w, m) {
                            self.active_add(m);
                        }
                    }
                    j.at = RunAt::Marks;
                }
                RunAt::Marks => {
                    if j.clip < 0 {
                        let s = self.slot(i, j.k);
                        let Some(&r) = self.runs.get(s) else { return Flow::Done(1) };
                        (j.clip, j.from, j.to, j.back) = (r.clip, r.prev, r.time, r.rate < 0.0);
                        self.clips.hold(j.clip);
                    }
                    let times = self.clips.get(j.clip).map_or(&[][..], |c| &c.times);
                    j.told = 0;
                    if !times.is_empty() {
                        self.hits.resize(j.hits + times.len(), 0);
                        let n = event_collect_window(times, j.from, j.to, j.back, &mut self.hits[j.hits..]);
                        self.hits.truncate(j.hits + n);
                    }
                    j.at = RunAt::Keys;
                }
                RunAt::Keys => {
                    if j.told > 0 && !w.x.lives(j.id) {
                        return Flow::Done(0);
                    }
                    if let Some(&hit) = self.hits.get(j.hits + j.told) {
                        j.told += 1;
                        on!(self.event(w, j.id, j.clip, EVENT_KEY + hit as i32));
                        continue;
                    }
                    self.hits.truncate(j.hits);
                    self.head.runs_done += 1;
                    if j.marks {
                        w.p.mark_object(i, dirty::ANIM);
                    }
                    j.at = RunAt::Next;
                }
            }
        }
    }
}

const MAX: usize = super::MAX_RUNS;

fn safe(x: f32, above: bool) -> f32 {
    if x.is_finite() && (!above || x > 0.0) { x } else { 0.0 }
}
