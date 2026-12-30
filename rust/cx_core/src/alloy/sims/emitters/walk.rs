//! **The walk over a scene's emitters**: who is stepped in a frame, who sleeps and what wakes him, who is out of view, and what each is
//! stepped by ([`Ask`]).
//!
//! One call a frame ([`Sim::walk`]) does all of it, steps whom it decided on and says what follows ([`super::follow`]). It comes back in the
//! middle only where C# has to go on: see [`halt`].
//!
//! Most emitters of a scene do nothing for long: they are behind the camera, have no rate, or wait to burst. Such a one sleeps
//! ([`Sleep`]): a few numbers are compared with those it fell asleep with, and the first that differs wakes it, which is to be walked in
//! that same frame as if it had never slept.

use alloc::vec;
use alloc::vec::Vec;

use super::follow::{Deed, Picture};
use super::say::{Held, Line, Say, verdict};
use super::vec3::{V3, ZERO, add, len, len2, sub};
use super::world::{Pre, World, beyond, carried, depth, grown, index, now};
use super::{Ask, Frame, Kept, Maths, Sim, flag, halt, mode};
use crate::alloy::core::world_impulses::WorldImpulsesCore;
use crate::alloy::db::emitter_models::ch;
use crate::alloy::db::kept;
use crate::alloy::scene::types::EMIT_MOVE_STANDARD;
use crate::alloy::tails::shadow_receiver_planes;

/// A frame of the walk.
#[derive(Clone, Copy, Debug)]
pub struct Look<'a> {
    /// Its terms for those that are stepped; [`Frame::first`] and [`Frame::last`] are the walk's own to set, and [`Frame::again`] says that
    /// this call goes on where the last one came back.
    pub frame: Frame<'a>,
    pub scene: u32,
    /// The camera, of which [`Frame::eye`] is the place, and whether there is one to cull by.
    pub culls: bool,
    pub fwd: V3,
    pub fovy: f32,
    pub aspect: f32,
    pub near: f32,
    pub far: f32,
    /// The air is on, and the ground mist takes emitters that are mist; the dust of steps is drawn by somebody else.
    pub air: bool,
    pub mist: bool,
    pub dust: bool,
    /// The wind that blows everywhere, whoever owns it.
    pub blows: V3,
    /// For checks: the one part that is stepped, whatever the view; 0 for the walk.
    pub only: u32,
}

/// What a sleeper waits for.
pub mod sleep {
    pub const IDLE: u8 = 1;
    /// A fountain without a rate.
    pub const RATE0: u8 = 2;
    pub const NO_TARGET: u8 = 3;
    /// Out of view, whatever it does there.
    pub const CULLED: u8 = 4;
    /// A trail that does not move far enough for a particle.
    pub const TRAIL: u8 = 5;
    /// A fountain whose next particle is not due.
    pub const WAIT: u8 = 6;
}

/// An emitter that is passed over, and what it was when it fell asleep.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Sleep {
    pub kind: u8,
    mode: u8,
    /// The view plane that last put it out of view, which is asked first.
    pub out_plane: u8,
    pub had_block: bool,
    pub was_in_view: bool,
    effect: bool,
    windy: bool,
    aims: bool,
    refers: bool,
    chunk: bool,
    /// It has to have been seen once before it bursts, for the way it goes tells whether it flies; it is one that always flies.
    seeds: bool,
    flies: bool,
    not_mist: bool,
    /// It is born along the way it goes, or takes something of how its owner moves.
    moves: bool,
    local: bool,
    of_part: bool,
    with_speed: bool,
    /// Its slot and 1, 0 for none.
    slot: u32,
    /// For a free entry the next one and 1.
    next_free: u32,
    part_id: u32,
    obj: u32,
    model: u32,
    obj_model: u32,
    node: i32,
    part_first: i32,
    part_count: i32,
    composed: i32,
    part_mark: i64,
    posed: i64,
    pub radius: f32,
    growth: f32,
    wind: f32,
    rate: f32,
    spacing: f32,
    pub pos: V3,
    owner_pos: V3,
}

/// What there is to see of one that sleeps.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Sleeper {
    pub kind: u8,
    pub out_plane: u8,
    pub driven: u8,
    pub in_view: u8,
    pub radius: f32,
    pub at: V3,
}

/// What the walk of a view met.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Seen {
    pub in_scene: i32,
    pub in_view: i32,
    pub out_of_view: i32,
    /// Emitters whose part is gone, whose object is hidden, in no scene or in another one, and whose model has no such emitter.
    pub dead: i32,
    pub hidden: i32,
    pub nowhere: i32,
    pub elsewhere: i32,
    pub no_def: i32,
    /// The smallest and the largest reach there was; the first is above the second when there was none.
    pub least: f32,
    pub most: f32,
}

/// Where the ground mist gets something, and from how far around.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Source {
    pub at: V3,
    pub reach: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    /// Nothing is left to be done.
    Over,
    Walk,
    /// Textures were asked for, for those that are to be stepped.
    Pictured,
    Step,
    /// It came back in the middle of the step.
    StepOn,
    /// Textures were asked for, for those that were stepped.
    Follow,
}

pub(super) struct Walk {
    pub stage: Stage,
    /// Which of the scene's emitters is next, and whether there is none any more.
    at: usize,
    pub done: bool,
    /// No step was made in this walk yet.
    pub first: bool,
    wind: f32,
    planes: [[f32; 4]; 6],
    /// The emitters of the scene that was walked last, and by what it is known that they still are.
    parts: Vec<i32>,
    same: Option<(u32, u32, i64)>,
    strays: Seen,
    /// By part its entry in `sleepers` and 1.
    asleep: Vec<u32>,
    sleepers: Vec<Sleep>,
    free: u32,
    /// Everybody that is stepped in this frame, and from where on those are that were not stepped yet; how many of these throw objects.
    pub asks: Vec<Ask>,
    pub from: usize,
    pub throwers: usize,
    pub held: Vec<Held>,
    pub say: Say,
    pub seen: Seen,
    pub pictures: Vec<Picture>,
    pub sources: Vec<Source>,
    pub lines: Vec<Line>,
    pub deeds: Vec<Deed>,
    /// By object the id of the one that a chunk emitter threw. C# writes it when it makes one.
    pub thrown: kept::Kept<[u32]>,
}

impl Walk {
    pub fn new(parts: usize, objects: usize) -> Self {
        Self {
            stage: Stage::Over, at: 0, done: true, first: true, wind: 0.0, planes: [[0.0; 4]; 6], parts: Vec::new(), same: None, strays: Seen::default(),
            asleep: vec![0; parts], sleepers: Vec::new(), free: 0, asks: Vec::new(), from: 0, throwers: 0, held: Vec::new(), say: Say::new(parts), seen: Seen::default(),
            pictures: Vec::new(), sources: Vec::new(), lines: Vec::new(), deeds: Vec::new(),
            // SAFETY: zeros are numbers.
            thrown: unsafe { kept::Kept::zeroed(objects) },
        }
    }

    /// C# has done what the last call asked for.
    pub fn heard(&mut self) {
        self.sources.clear();
        self.lines.clear();
        self.deeds.clear();
    }

    /// Everybody is awake, and nobody is known to be in a scene.
    pub fn reset(&mut self) {
        self.asleep.fill(0);
        self.sleepers.clear();
        self.free = 0;
        self.same = None;
        self.parts.clear();
        self.drop_asks();
    }

    pub fn drop_asks(&mut self) {
        self.stage = Stage::Over;
        self.asks.clear();
        self.held.clear();
        self.pictures.clear();
        (self.from, self.throwers, self.done) = (0, 0, true);
    }

    pub fn wake(&mut self, part: usize) {
        let Some(at) = self.asleep.get_mut(part) else { return };
        let k = core::mem::take(at);
        if k != 0 {
            self.sleepers[k as usize - 1] = Sleep { next_free: self.free, ..Sleep::default() };
            self.free = k;
        }
    }

    pub fn forget(&mut self, part: usize) {
        self.wake(part);
        self.same = None;
        self.say.forget(part);
    }

    fn reaches(&mut self, r: f32) {
        if r < self.seen.least {
            self.seen.least = r;
        }
        if r > self.seen.most {
            self.seen.most = r;
        }
    }

    /// Who is met on the way through `parts` of a scene again, unless something came or went since the last time.
    fn gather(&mut self, w: &World, scene: u32) {
        let now = Some((scene, w.emitters().rev(), w.scenes().head().mark));
        if self.same == now {
            return;
        }
        self.parts.clear();
        self.strays = Seen::default();
        for &part in w.emitters().parts() {
            let p = part as usize;
            if !w.parts().live_at(p) {
                self.strays.dead += 1;
                continue;
            }
            let obj = w.part_obj(p);
            let of = if w.lives(obj) { Some(w.obj_scene(index(obj))) } else { None };
            if of == Some(scene) {
                self.parts.push(part);
                continue;
            }
            *(if of == Some(0) { &mut self.strays.nowhere } else { &mut self.strays.elsewhere }) += 1;
            if self.say.strays < Say::STRAYS && self.census(w, p, if of == Some(0) { verdict::NOWHERE } else { verdict::ELSEWHERE }, None, false) {
                self.say.strays += 1;
            }
            self.say_skipped(w, p, obj, scene);
        }
        self.same = now;
    }

    /// Out of view at `at`, by the plane that says so.
    #[inline]
    fn out_by(&self, at: V3, r: f32) -> Option<u8> {
        self.planes.iter().position(|p| beyond(p, at, r)).map(|k| k as u8)
    }

    /// How many entries there are for those that sleep, the free ones among them.
    #[cfg(test)]
    pub fn sleepers(&self) -> usize {
        self.sleepers.len()
    }

    fn enroll(&mut self, part: usize, s: Sleep) {
        let k = match (self.asleep[part], self.free) {
            (0, 0) => {
                self.sleepers.push(Sleep::default());
                self.sleepers.len() as u32
            }
            (0, k) => {
                self.free = self.sleepers[k as usize - 1].next_free;
                k
            }
            (k, _) => k,
        };
        self.asleep[part] = k;
        self.sleepers[k as usize - 1] = s;
    }
}

impl Sim {
    /// A frame of the emitters of [`Look::scene`]. See [`halt`] for what it answers and what C# does then.
    pub fn walk<M: Maths>(&mut self, f: &Look, w: &World, air: Option<&mut WorldImpulsesCore>) -> i32 {
        let why = self.on::<M>(f, w, air);
        self.tell.aimed += core::mem::take(&mut self.walk.say.aimed);
        w.pin_models(&mut self.walk.say.named);
        why
    }

    fn on<M: Maths>(&mut self, f: &Look, w: &World, mut air: Option<&mut WorldImpulsesCore>) -> i32 {
        if !f.frame.again {
            self.set_out::<M>(f, w);
        }
        loop {
            match self.walk.stage {
                Stage::Over => return halt::DONE,
                Stage::Walk => {
                    self.walk.done = self.go::<M>(f, w);
                    self.walk.stage = Stage::Pictured;
                    if !self.walk.pictures.is_empty() {
                        return halt::PICTURES;
                    }
                }
                Stage::Pictured => {
                    self.hang(w);
                    self.walk.stage = Stage::Step;
                }
                Stage::Step | Stage::StepOn => {
                    let asks = core::mem::take(&mut self.walk.asks);
                    let frame = Frame { first: self.walk.first, last: self.walk.done, again: self.walk.stage == Stage::StepOn, ..f.frame };
                    let why = self.run::<M>(&frame, air.as_deref_mut(), &asks[self.walk.from..]);
                    self.walk.asks = asks;
                    if why != halt::DONE {
                        self.walk.stage = Stage::StepOn;
                        return why;
                    }
                    self.walk.first = false;
                    self.walk.stage = Stage::Follow;
                    self.want_pictures(w);
                    if !self.walk.pictures.is_empty() {
                        return halt::PICTURES;
                    }
                }
                Stage::Follow => {
                    self.follow::<M>(f, w);
                    if self.walk.done {
                        self.walk.stage = Stage::Over;
                        if f.frame.steps && f.only == 0 {
                            self.audit(w);
                        }
                        return halt::DONE;
                    }
                    self.walk.stage = Stage::Walk;
                    if !self.walk.deeds.is_empty() {
                        return halt::DEEDS;
                    }
                }
            }
        }
    }

    fn set_out<M: Maths>(&mut self, f: &Look, w: &World) {
        let g = &mut self.walk;
        // whatever C# left unfinished, for it threw between two calls, is not gone on with
        g.drop_asks();
        (g.stage, g.at, g.done, g.first) = (Stage::Walk, 0, false, true);
        g.wind = len::<M>(f.blows);
        if f.culls {
            let p = shadow_receiver_planes(f.frame.eye, f.fwd, f.fovy, f.aspect, f.near, f.far, 0.0);
            g.planes = p.map(|p| [p.nx, p.ny, p.nz, p.offset]);
        }
        if f.only != 0 {
            (g.done, g.stage, g.seen) = (true, Stage::Pictured, Seen::default());
            let part = f.only as usize;
            if let Some(p) = self.look::<M>(w, part, w.part_obj(part), w.part_place(part), self.walk.wind) {
                self.ask::<M>(f, w, &p, self.slot_at(w, part), false);
            }
            return;
        }
        g.gather(w, f.scene);
        g.seen = Seen { in_scene: g.parts.len() as i32, least: f32::MAX, ..g.strays };
    }

    /// Goes on through the scene's emitters. False when one is met that hangs on the step of those before it.
    fn go<M: Maths>(&mut self, f: &Look, w: &World) -> bool {
        while let Some(&part) = self.walk.parts.get(self.walk.at) {
            let part = part as usize;
            if !w.parts().live_at(part) {
                self.walk.seen.dead += 1;
                self.walk.same = None;
                self.walk.at += 1;
                continue;
            }
            let obj = w.part_obj(part);
            // an object that an emitter before it throws: whether it is in the scene, and where, is not known before that one's step
            if self.walk.throwers != 0 && obj != 0 && self.walk.thrown.get(index(obj)) == Some(&obj) {
                return false;
            }
            self.walk.at += 1;
            let of = if w.lives(obj) { Some(w.obj_scene(index(obj))) } else { None };
            if of != Some(f.scene) {
                *(if of == Some(0) { &mut self.walk.seen.nowhere } else { &mut self.walk.seen.elsewhere }) += 1;
                self.walk.same = None;
                continue;
            }
            if w.obj_visible(index(obj)) == 0 {
                self.walk.seen.hidden += 1;
                self.walk.census(w, part, verdict::HIDDEN, None, false);
                continue;
            }
            if self.walk.asleep[part] == 0 || !self.sleeps::<M>(f, w, part, obj) {
                self.meet::<M>(f, w, part, obj);
            }
        }
        true
    }

    /// An emitter that is awake.
    fn meet<M: Maths>(&mut self, f: &Look, w: &World, part: usize, obj: u32) {
        let Some(p) = self.look::<M>(w, part, obj, w.part_place(part), self.walk.wind) else {
            self.walk.seen.no_def += 1;
            self.walk.census(w, part, verdict::NO_DEF, None, false);
            return;
        };
        self.walk.reaches(p.radius);
        let dump = self.walk.say.dumps(p.node.mode);
        let had = self.slot_at(w, part);
        if f.culls && self.walk.out_by(p.pos, p.radius).is_some() {
            self.walk.seen.out_of_view += 1;
            if dump {
                self.walk.say_whole::<M>(w, &p, false, f.frame.eye);
                self.tell.aimed += i32::from(p.target != 0);
            }
            self.walk.census(w, part, verdict::CULLED, Some(&p), !dump);
            if f.frame.steps && f.frame.animates && !dump && p.target == 0 && !(p.node.chunk != 0 && self.throws(had)) {
                self.fall_asleep::<M>(f, w, &p, sleep::CULLED, had);
            }
            return;
        }
        let empty = had.is_none_or(|s| {
            let s = &self.slots[s];
            s.live <= 0 && s.chunk_active == 0 && s.opened != 0 && s.chunk == p.node.chunk
        });
        if !dump
            && empty
            && let Some(kind) = self.idles::<M>(f, w, &p, had)
        {
            if kind != 0 {
                self.fall_asleep::<M>(f, w, &p, kind, had);
            }
            return;
        }
        if dump {
            self.walk.say_whole::<M>(w, &p, true, f.frame.eye);
        }
        self.walk.seen.in_view += 1;
        self.tell.aimed += i32::from(p.target != 0);
        self.ask::<M>(f, w, &p, had, dump);
    }

    /// Whether an object of slot `had` is in the air.
    fn throws(&self, had: Option<usize>) -> bool {
        had.is_some_and(|s| self.slots[s].live > 0 || self.slots[s].chunk_active != 0)
    }

    /// Emitter `p` is to be stepped, in slot `had` if it has one.
    pub(super) fn ask<M: Maths>(&mut self, f: &Look, w: &World, p: &Pre, had: Option<usize>, whole: bool) {
        let mut a = self.fill::<M>(w, p, whole);
        let steps = f.frame.steps && f.frame.animates;
        let bursts = steps && a.mode == mode::EXPLOSION;
        if a.chunk != 0 {
            self.walk.throwers += 1;
        } else {
            // the mist draws it, or whoever draws the dust of steps
            let taken = steps && (f.air && self.mist(f, w, p) || f.dust && w.models().facts(p.model).is_some_and(|f| f.foot_dust != 0));
            a.taken = u8::from(taken);
            let (opens, tex, clock) = had.map_or((true, 0, 0.0), |s| {
                let s = &self.slots[s];
                (s.opened == 0, s.tex, s.kept.mode_clock)
            });
            let goes_off = bursts && !taken && a.detonate != 0 && a.birth_rate as i32 > 0 && (opens || clock < 1.0);
            if tex != 0 {
                a.tex_pending = u8::from(goes_off && w.tex_loading(tex) && w.drawable(tex) == 0);
            } else if (opens || goes_off) && p.node.pictured != 0 {
                // the picture is on its way as soon as there is a slot, and not after the first birth
                self.walk.pictures.push(Picture { part: a.part, tex: 0, of: (self.walk.asks.len() as i32) << 1 | i32::from(goes_off) });
            }
        }
        if bursts && a.wind_strength != 0.0 {
            self.stirring(w, p, &mut a);
        }
        self.walk.asks.push(a);
    }

    /// Whether the mist takes emitter `p` in this frame, which is then handed over.
    fn mist(&mut self, f: &Look, w: &World, p: &Pre) -> bool {
        w.models().know_mist(p.model, p.node_no);
        let takes = p.node.mist != 0 && f.mist;
        if takes {
            self.walk.sources.push(Source { at: p.pos, reach: p.radius });
        }
        takes
    }

    // ---- sleep ----

    /// Emitter `p` sleeps from now on, unless something could come of it that a sleeper does not hear.
    fn fall_asleep<M: Maths>(&mut self, f: &Look, w: &World, p: &Pre, kind: u8, had: Option<usize>) {
        let (part, n, culled) = (p.part, p.node, kind == sleep::CULLED);
        if !culled && (w.asked(part) || w.faded(part)) {
            return;
        }
        if !self.walk.say.stamped(w, part, if culled { verdict::CULLED } else { empty_verdict(kind) }) {
            return;
        }
        let mut not_mist = n.chunk != 0;
        if !not_mist && !culled {
            if w.models().knows_mist(p.model, p.node_no) {
                if n.mist != 0 {
                    return;
                }
                not_mist = true;
            } else if f.air {
                return;
            }
        }
        let o = index(p.obj);
        let seeds = n.mode == mode::EXPLOSION && n.blast_radius > 0.0;
        let s = Sleep {
            kind,
            mode: n.mode as u8,
            out_plane: 0,
            had_block: p.block.is_some(),
            was_in_view: !culled,
            effect: p.effect,
            windy: p.has(flag::WIND),
            aims: p.aims(),
            refers: p.refers,
            chunk: n.chunk != 0,
            seeds,
            flies: seeds && w.models().facts(p.model).is_some_and(|f| f.flies != 0),
            not_mist,
            moves: n.trail != 0 || p.has(flag::INHERIT_VEL | flag::INHERIT_LOCAL | flag::INHERIT_PART),
            local: p.has(flag::INHERIT_LOCAL),
            of_part: p.has(flag::INHERIT_PART),
            with_speed: p.has(flag::INHERIT_VEL),
            slot: had.map_or(0, |s| s as u32 + 1),
            next_free: 0,
            part_id: w.parts().id_at(part),
            obj: p.obj,
            model: p.model,
            obj_model: w.obj_model(o),
            node: p.node_no,
            part_first: w.obj_part_first(o),
            part_count: w.obj_part_count(o),
            composed: w.composed(o),
            part_mark: w.parts().marked_at(part),
            posed: w.parts().posed_at(part),
            radius: p.radius,
            growth: grown(p.scale),
            wind: self.walk.wind,
            rate: p.rate,
            spacing: if p.rate > 0.0 { 1.0 / p.rate } else { 0.0 },
            pos: p.pos,
            owner_pos: w.obj_place(o),
        };
        self.walk.enroll(part, s);
    }

    /// Whether the emitter of `part`, who fell asleep, still does. If not it is awake from now on.
    #[inline]
    fn sleeps<M: Maths>(&mut self, f: &Look, w: &World, part: usize, obj: u32) -> bool {
        let k = self.walk.asleep[part] as usize - 1;
        let s = &self.walk.sleepers[k];
        let same = f.frame.steps
            && f.frame.animates
            && s.obj == obj
            && s.part_id == w.parts().id_at(part)
            && !self.walk.say.wants(s.mode)
            && s.model == w.part_model(part)
            && s.node == w.part_node(part)
            && s.obj_model == w.obj_model(index(obj));
        let stays = same && if s.kind == sleep::CULLED { self.stays_away::<M>(f, w, part, index(obj), k) } else { self.stays_idle::<M>(f, w, part, index(obj), k) };
        if !stays {
            self.walk.wake(part);
        }
        stays
    }

    /// Out of view it does not matter what an emitter does, but where it is and how far it reaches there.
    #[inline]
    fn stays_away<M: Maths>(&mut self, f: &Look, w: &World, part: usize, o: usize, k: usize) -> bool {
        let mut s = self.walk.sleepers[k];
        if !s.effect {
            if s.windy && self.walk.wind != s.wind
                || s.aims && (w.obj_part_first(o) != s.part_first || w.obj_part_count(o) != s.part_count || s.refers && w.target(part, o).0 != 0)
                || s.chunk && self.throws(self.slot_at(w, part))
            {
                return false;
            }
            match w.emitters().block_of(part) {
                Some(b) => {
                    let mark = w.parts().marked_at(part);
                    if !s.had_block || mark != s.part_mark {
                        let Some(n) = w.models().emitter(s.model, s.node) else { return false };
                        s.growth = w.growth::<M>(o);
                        s.radius = s.growth * n.reaches(|c| now(n, Some(b), c), if s.windy { self.walk.wind } else { 0.0 });
                        (s.part_mark, s.had_block) = (mark, true);
                    }
                }
                None if s.had_block => return false,
                None => {}
            }
        }
        let (composed, posed) = (w.composed(o), w.parts().posed_at(part));
        if composed != s.composed || posed != s.posed {
            // it grew: the reach is too short for it. The slack keeps the rounding of an object that turns from waking it
            if !s.effect && w.growth::<M>(o) > s.growth * 1.01 {
                return false;
            }
            (s.pos, s.composed, s.posed) = (w.part_place(part), composed, posed);
        }
        if !f.culls {
            return false;
        }
        // one that is nowhere, by no number, is behind every plane it was behind
        if depth(&self.walk.planes[s.out_plane as usize], s.pos) >= -s.radius {
            let Some(by) = self.walk.out_by(s.pos, s.radius) else { return false };
            s.out_plane = by;
        }
        self.walk.reaches(s.radius);
        self.walk.seen.out_of_view += 1;
        self.walk.sleepers[k] = s;
        true
    }

    /// In view an emitter that has nothing to show still moves, is stamped as seen, and gathers what its next particle waits for.
    fn stays_idle<M: Maths>(&mut self, f: &Look, w: &World, part: usize, o: usize, k: usize) -> bool {
        let s = self.walk.sleepers[k];
        if w.faded(part) || w.asked(part) || s.windy && !s.effect && self.walk.wind != s.wind {
            return false;
        }
        match w.emitters().block_of(part) {
            Some(b) => {
                let rate = b[ch::BIRTH_RATE][0];
                let begins = match (s.kind, i32::from(s.mode)) {
                    (sleep::RATE0, _) | (sleep::IDLE, mode::LIGHTNING) => rate as i32 > 0,
                    (sleep::IDLE, mode::EXPLOSION) => b[ch::DETONATE][0] != 0.0,
                    (sleep::IDLE, mode::SINGLE) => rate as i32 != 0,
                    (sleep::NO_TARGET, _) => rate as i32 <= 0,
                    (sleep::TRAIL | sleep::WAIT, _) => rate != s.rate,
                    _ => false,
                };
                if begins {
                    return false;
                }
            }
            None if s.had_block => return false,
            None => {}
        }
        if (i32::from(s.mode) == mode::LIGHTNING || s.refers)
            && (w.obj_part_first(o) != s.part_first || w.obj_part_count(o) != s.part_count || s.refers && w.target(part, o).0 != 0)
        {
            return false;
        }
        let had = self.slot_at(w, part);
        if had.map_or(0, |s| s as u32 + 1) != s.slot
            || had.is_some_and(|h| {
                let h = &self.slots[h];
                h.opened == 0 || (h.chunk != 0) != s.chunk || h.live > 0 || h.chunk_active != 0
            })
        {
            return false;
        }
        let (composed, posed) = (w.composed(o), w.parts().posed_at(part));
        let moved = composed != s.composed || posed != s.posed;
        let pos = if moved { w.part_place(part) } else { s.pos };
        let way = if moved { len2(sub(pos, s.pos)) } else { 0.0 };
        if f.culls && self.walk.out_by(pos, s.radius).is_some() {
            // it is walked once, and sleeps again as one that is out of view
            return false;
        }
        if f.air && !s.not_mist || !s.was_in_view && !self.walk.say.stamped(w, part, empty_verdict(s.kind)) {
            return false;
        }

        let owner = if s.local { w.obj_place(o) } else { s.owner_pos };
        let owner_moved = s.local && len2(sub(owner, s.owner_pos)) > 1e-12;
        let frame = self.pool.frame;
        let mut to = Sleep { pos, composed, posed, was_in_view: true, ..s };
        match (s.kind, had) {
            (sleep::TRAIL, Some(h)) => {
                let slot = &mut self.slots[h];
                let m = &mut slot.kept;
                if moved || owner_moved {
                    if s.with_speed {
                        return false;
                    }
                    if way > 1e-12 || owner_moved {
                        let from = if s.local { carried(m.pos, owner, m.prev_world_pos) } else { m.pos };
                        let lead = add(sub(pos, from), m.leftover);
                        if (s.rate * len::<M>(lead)) as i32 > 0 {
                            return false;
                        }
                        m.leftover = lead;
                        moves_on(m, from, pos, owner, &s);
                    }
                    to.owner_pos = owner;
                }
                m.birthing = 1;
                if frame.wrapping_sub(slot.seen) >= 32 {
                    slot.seen = frame;
                }
            }
            (sleep::WAIT, Some(h)) => {
                let slot = &mut self.slots[h];
                let m = &mut slot.kept;
                let acc = m.spawn_acc + f.frame.dt;
                if acc >= s.spacing {
                    return false;
                }
                (m.spawn_acc, m.birthing) = (acc, 1);
                if moved || owner_moved {
                    let from = if s.local { carried(m.pos, owner, m.prev_world_pos) } else { m.pos };
                    moves_on(m, from, pos, owner, &s);
                    to.owner_pos = owner;
                }
                if frame.wrapping_sub(slot.seen) >= 32 {
                    slot.seen = frame;
                }
            }
            (sleep::TRAIL | sleep::WAIT, None) => return false,
            _ => {
                if s.seeds && s.flies {
                    let still = |h: usize| self.slots[h].kept.seeded != 0 && !(len2(sub(pos, self.slots[h].kept.pos)) > 1e-4);
                    if way > 1e-4 || !had.is_some_and(still) {
                        return false;
                    }
                    // it is measured against where it fell asleep
                    (to.pos, to.composed, to.posed) = (s.pos, s.composed, s.posed);
                } else if moved && s.seeds {
                    if runs(way, f.frame.dt) {
                        return false;
                    }
                    if let Some(h) = had {
                        (self.slots[h].kept.prev_pos, self.slots[h].kept.pos) = (pos, pos);
                    }
                } else if moved
                    && let Some(h) = had
                    && s.moves
                    && way > 1e-6
                {
                    self.slots[h].kept.seeded = 0;
                }
                if let Some(h) = had {
                    let slot = &mut self.slots[h];
                    if i32::from(s.mode) == mode::EXPLOSION {
                        (slot.kept.mode_clock, slot.kept.fast_steps) = (0.0, 0);
                    }
                    if s.seeds && frame.wrapping_sub(slot.seen) >= 32 {
                        slot.seen = frame;
                    }
                }
            }
        }
        self.walk.reaches(s.radius);
        self.walk.sleepers[k] = to;
        self.walk.seen.in_view += 1;
        if s.kind == sleep::RATE0 {
            self.tell.rate0 += 1;
        } else {
            self.tell.idle += 1;
            self.tell.no_target += i32::from(s.kind == sleep::NO_TARGET);
        }
        true
    }

    /// Whether the emitter of `part` sleeps, and as what.
    pub fn sleeper(&self, part: usize) -> Option<Sleeper> {
        let s = self.walk.sleepers.get((*self.walk.asleep.get(part)? as usize).wrapping_sub(1))?;
        Some(Sleeper { kind: s.kind, out_plane: s.out_plane, driven: u8::from(s.had_block), in_view: u8::from(s.was_in_view), radius: s.radius, at: s.pos })
    }

    /// What emitter `part` would be asked for now, whether it is in view or not, and how far it reaches in a wind of `wind`.
    pub fn ask_of<M: Maths>(&self, w: &World, part: usize, whole: bool, wind: f32) -> Option<(Ask, f32)> {
        let p = self.look::<M>(w, part, w.part_obj(part), w.part_place(part), wind)?;
        let mut a = self.fill::<M>(w, &p, whole);
        self.stirring(w, &p, &mut a);
        Some((a, p.radius))
    }

    // ---- nothing to show ----

    /// An emitter in view that has nothing and will have nothing after this frame's step is not stepped. What it may sleep as, 0 for one
    /// that has to be looked at again; none for one that has to be stepped after all.
    fn idles<M: Maths>(&mut self, f: &Look, w: &World, p: &Pre, had: Option<usize>) -> Option<u8> {
        let (frame, dt) = (self.pool.frame, f.frame.dt);
        if !(f.frame.steps && f.frame.animates) {
            self.tell.held += i32::from(f.frame.steps);
            if let Some(h) = had {
                self.slots[h].seen = frame;
            }
            return self.rests(w, p, verdict::EMPTY, 0);
        }
        if p.node.chunk == 0 && f.air && self.mist(f, w, p) {
            if let Some(h) = had {
                self.slots[h].seen = frame;
            }
            self.tell.idle += 1;
            return self.rests(w, p, verdict::EMPTY, 0);
        }
        if w.faded(p.part) {
            self.tell.faded += 1;
            return self.rests(w, p, verdict::FADED, 0);
        }
        let whole = p.rate as i32;
        let kind = match p.node.mode {
            mode::EXPLOSION => {
                if p.detonate {
                    return None;
                }
                if p.node.blast_radius > 0.0 {
                    let m = &mut self.slots[had?].kept;
                    if m.seeded == 0 {
                        return None;
                    }
                    let way = len2(sub(p.pos, m.pos));
                    if w.models().facts(p.model).is_some_and(|f| f.flies != 0) {
                        if way > 1e-4 {
                            return None;
                        }
                    } else {
                        if runs(way, dt) {
                            return None;
                        }
                        (m.prev_pos, m.pos) = (p.pos, p.pos);
                    }
                }
                if let Some(h) = had {
                    (self.slots[h].kept.mode_clock, self.slots[h].kept.fast_steps) = (0.0, 0);
                }
                sleep::IDLE
            }
            mode::SINGLE if whole == 0 => sleep::IDLE,
            mode::FOUNTAIN if whole <= 0 => sleep::RATE0,
            mode::FOUNTAIN => self.trickles::<M>(w, p, had?, dt)?,
            mode::LIGHTNING if whole > 0 && p.target != 0 => return None,
            mode::LIGHTNING if whole > 0 => {
                self.tell.no_target += 1;
                sleep::NO_TARGET
            }
            mode::LIGHTNING => sleep::IDLE,
            _ => return None,
        };
        *(if kind == sleep::RATE0 { &mut self.tell.rate0 } else { &mut self.tell.idle }) += 1;
        self.rests(w, p, empty_verdict(kind), kind)
    }

    fn rests(&mut self, w: &World, p: &Pre, as_what: u8, kind: u8) -> Option<u8> {
        self.walk.seen.in_view += 1;
        self.walk.census(w, p.part, as_what, Some(p), true);
        Some(kind)
    }

    /// A fountain whose next particle is not due in this frame: time goes on for it, and its way is remembered.
    fn trickles<M: Maths>(&mut self, w: &World, p: &Pre, had: usize, dt: f32) -> Option<u8> {
        let frame = self.pool.frame;
        let slot = &mut self.slots[had];
        let m = &mut slot.kept;
        if slot.chunk != 0 || slot.opened == 0 || m.seeded == 0 || slot.mover != EMIT_MOVE_STANDARD {
            return None;
        }
        let (local, with_speed) = (p.has(flag::INHERIT_LOCAL), p.has(flag::INHERIT_VEL));
        let owner = if local { w.obj_place(index(p.obj)) } else { ZERO };
        let as_sleeper = Sleep { local, of_part: p.has(flag::INHERIT_PART), ..Sleep::default() };
        let from = if local { carried(m.pos, owner, m.prev_world_pos) } else { m.pos };
        let kind = if p.node.trail != 0 {
            if len2(sub(p.pos, m.pos)) <= 1e-12 && (!local || len2(sub(owner, m.prev_world_pos)) <= 1e-12) {
                if (p.rate * len::<M>(m.leftover)) as i32 != 0 {
                    return None;
                }
            } else {
                let lead = add(sub(p.pos, from), m.leftover);
                if with_speed || (p.rate * len::<M>(lead)) as i32 != 0 {
                    return None;
                }
                m.leftover = lead;
                moves_on(m, from, p.pos, owner, &as_sleeper);
            }
            sleep::TRAIL
        } else {
            let acc = m.spawn_acc + dt;
            if with_speed || !(acc < 1.0 / p.rate) {
                return None;
            }
            m.spawn_acc = acc;
            moves_on(m, from, p.pos, owner, &as_sleeper);
            sleep::WAIT
        };
        m.birthing = 1;
        if frame.wrapping_sub(slot.seen) >= 32 {
            slot.seen = frame;
        }
        Some(kind)
    }

    /// Looks at one slot a frame, whose part has to be an emitter that is still there. One of a part that ended unheard is let go, with its
    /// texture and the objects it threw, and counted.
    pub fn audit(&mut self, w: &World) {
        if self.pool.tab_n == 0 {
            return;
        }
        let part = self.slots[(self.pool.frame as u32 % self.pool.tab_n as u32) as usize].part;
        let Ok(p) = usize::try_from(part) else { return };
        if !w.emitters().has(p) || self.slot_at(w, p).is_none() {
            self.tell.astray += 1;
            self.forget_part(part);
        }
    }
}

/// What the census says of one that sleeps as `kind`, in view.
fn empty_verdict(kind: u8) -> u8 {
    if kind == sleep::RATE0 { verdict::RATE0 } else { verdict::EMPTY }
}

/// Whether a way of so much, squared, is a flight: faster than anybody runs, and no leap to another place.
fn runs(way: f32, dt: f32) -> bool {
    let most = 7.5 * dt;
    dt > 1e-4 && way > most * most && way <= 36.0
}

/// An emitter that is not stepped went from `from` to `pos`, and its owner is at `owner`.
fn moves_on(m: &mut Kept, from: V3, pos: V3, owner: V3, s: &Sleep) {
    (m.prev_pos, m.pos) = (from, pos);
    if s.local {
        m.prev_world_pos = owner;
    } else if s.of_part {
        m.prev_world_pos = pos;
    }
}
