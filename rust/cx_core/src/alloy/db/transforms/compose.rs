//! One object after the other: what is to be composed, in which order, and the matrices themselves.

use alloc::vec::Vec;

use super::attach::{INTERFACE, MAX_SCALED, Seat};
use super::math::{V3, build, near, place_of, scale_of, times};
use super::world::{WIND, World, index, list_mark};
use super::{Ask, MAX_CHAIN, Xforms, ask, cause, event, flag, how, mark};

/// `Dirty`: what a record was marked for.
pub(super) const XFORM: u32 = 1;
const ANIM: u32 = 1 << 3;
const TREE: u32 = 1 << 4;
const TEXT: u32 = 1 << 6;
const CREATED: u32 = 1 << 7;

/// `HitTest.ClassEffect`.
const HIT_EFFECT: u8 = 1;

/// A tree of a scale up to this is not seen.
const VANISHED: f32 = 1e-3;

/// C# was asked something and the work waits for the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Halt;

/// What one object still needs, from where its composition stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// Nothing more, if it is as it was composed.
    Unless,
    /// It is put on its part, for which whoever owns that is composed first.
    Seat,
    /// Its carrier is composed.
    Carried,
    Put,
    Matrices,
    /// What it carries is placed, one after the other from [`Frame::kid`] on.
    Kids,
    Done,
}

#[derive(Clone, Copy, Debug)]
struct Frame {
    i: usize,
    /// Who took it along, if that is why.
    carrier: Option<usize>,
    step: Step,
    cause: u8,
    /// What it carries is placed too.
    kids: bool,
    kid: usize,
    part: Option<usize>,
    beside: V3,
    moved: bool,
    composed: bool,
}

/// What a call was made for.
#[derive(Clone, Copy, Debug, Default)]
enum Job {
    #[default]
    Nothing,
    /// Everybody on the interface, from this object on: its scale is another.
    Interface { at: usize, end: usize },
    /// The marked objects, then the marked parts, from place `at` of the list on.
    Objects { from: usize, at: usize, end: usize },
    Parts { from: usize, at: usize, end: usize, objects: (usize, usize) },
}

/// Which state of the scene everything was composed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Seen {
    objects: i64,
    parts: i64,
    object_clock: i64,
    pose_clock: i64,
    pose_gen: i32,
}

#[derive(Default)]
pub(super) struct Work {
    job: Job,
    stack: Vec<Frame>,
    /// Who waits for its carrier; how deep what is carried goes.
    waiting: u32,
    deep: u32,
    /// What was answered since the last step was done.
    answers: Vec<(i32, u32, Ask)>,
    interface: Option<f32>,
    /// An object that is composed after everything marked is, and whether any was named.
    then: Option<u32>,
    /// The call is a frame's end.
    ends: bool,
    /// How often the lists had been taken when they were last gone through.
    object_takes: Option<i32>,
    part_takes: Option<i32>,
    /// The state after the last time, and after the last time the whole of a list was gone through.
    seen: Seen,
    whole: Seen,
}

impl Work {
    #[inline]
    pub(super) fn answer(&self, what: i32, id: u32) -> Option<Ask> {
        self.answers.iter().find(|a| (a.0, a.1) == (what, id)).map(|a| a.2)
    }
}

impl Xforms {
    // ---- what C# calls for; each comes back with a question or with ask::NOTHING ----

    /// Composes object `i` for `why`, if anything of it changed.
    pub fn one(&mut self, w: &World, i: usize, why: u8, way: u8) -> i32 {
        self.begin(None);
        if i >= self.rows.n {
            return ask::NOTHING;
        }
        self.push(i, why, way != how::ALONE);
        let Some(f) = self.work.stack.last_mut() else { return ask::NOTHING };
        if way == how::IF_STALE {
            f.step = Step::Unless;
        } else if way == how::CARRIED {
            f.step = Step::Kids;
            self.rows[i].flags &= !flag::CHILDREN_DUE;
            self.first_kid(i);
        }
        self.run(w)
    }

    /// Composes whatever was marked since the last time, then object `then` in any case.
    pub fn pending(&mut self, w: &World, interface: f32, then: Option<u32>) -> i32 {
        self.begin(Some(interface));
        self.work.then = then;
        self.start(w, interface);
        self.run(w)
    }

    /// The frame's end: the whole of both lists again, for who was marked twice stands in them once. Nothing when all is as it was composed.
    pub fn settle(&mut self, w: &World, interface: f32) -> i32 {
        if self.settled(w, interface) {
            self.head.events_n = 0;
            self.audit(w);
            return ask::NOTHING;
        }
        (self.head.objects_to, self.head.parts_to, self.head.unsettled) = (0, 0, 1);
        self.begin(Some(interface));
        self.work.ends = true;
        self.start(w, interface);
        self.run(w)
    }

    pub fn settled(&self, w: &World, interface: f32) -> bool {
        let (now, whole) = (self.state(w), &self.work.whole);
        self.head.unsettled == 0
            && interface == self.head.interface
            && now.pose_gen == self.work.seen.pose_gen
            && now.objects == whole.objects
            && now.object_clock == whole.object_clock
            && now.parts >> 32 == whole.parts >> 32
            && now.pose_clock == whole.pose_clock
    }

    /// C# wrote the answer to the last question.
    pub fn answered(&mut self, w: &World) -> i32 {
        let a = self.head.ask;
        match self.work.answers.last_mut() {
            Some((ask::INTERFACE, ..)) => {
                self.work.answers.pop();
                self.work.interface = Some(a.scale);
            }
            Some(last) => last.2 = a,
            None => return ask::NOTHING,
        }
        self.run(w)
    }

    // ---- the work ----

    fn begin(&mut self, interface: Option<f32>) {
        self.events.clear();
        self.head.events_n = 0;
        let work = &mut self.work;
        work.answers.clear();
        // Nothing of an earlier call is left, or it was given up between a question and its answer.
        for f in work.stack.drain(..) {
            self.rows[f.i].marks &= !mark::WAITS;
        }
        (work.waiting, work.deep, work.interface, work.then, work.ends, work.job) = (0, 0, interface, None, false, Job::Nothing);
    }

    /// Keeps a question, to be answered in its place.
    #[cold]
    pub(super) fn question(&mut self, what: i32, obj: usize, id: u32) -> Halt {
        (self.head.ask.obj, self.head.ask.id) = (obj as i32, id);
        self.work.answers.push((what, id, Ask::default()));
        Halt
    }

    pub(super) fn interface(&mut self, i: usize) -> Result<f32, Halt> {
        match self.work.interface {
            Some(s) => Ok(s),
            None => Err(self.question(ask::INTERFACE, i, 0)),
        }
    }

    fn push(&mut self, i: usize, cause: u8, kids: bool) {
        self.work.stack.push(Frame { i, carrier: None, step: Step::Seat, cause, kids, kid: 0, part: None, beside: [0.0; 3], moved: false, composed: false });
    }

    fn run(&mut self, w: &World) -> i32 {
        loop {
            while let Some(&f) = self.work.stack.last() {
                if self.step(w, f).is_err() {
                    return self.work.answers.last().map_or(ask::NOTHING, |a| a.0);
                }
                if !self.work.answers.is_empty() {
                    self.work.answers.clear();
                }
            }
            if !self.next(w) {
                (self.head.events, self.head.events_n) = (self.events.as_ptr(), self.events.len() as i32);
                if self.work.ends {
                    self.audit(w);
                }
                return ask::NOTHING;
            }
        }
    }

    /// Goes back to the object that `f` is about.
    fn goes_on(&mut self, f: Frame) {
        if let Some(last) = self.work.stack.last_mut() {
            *last = f;
        }
    }

    /// One step of the topmost object. A question leaves everything as it was, and the step is done again.
    fn step(&mut self, w: &World, mut f: Frame) -> Result<(), Halt> {
        let i = f.i;
        match f.step {
            Step::Unless => {
                if self.rows[i].composed_at == self.head.pose_gen && !self.stale(w, i)? {
                    self.work.stack.pop();
                    return Ok(());
                }
                f.step = Step::Seat;
                self.goes_on(f);
            }
            Step::Seat => {
                f.step = Step::Matrices;
                if self.sits_still(w, i, f.carrier) {
                    let grown = f.carrier.is_some() && self.grown(w, i, 0)?;
                    self.head.unchanged += 1;
                    if f.carrier.is_none() {
                        self.goes_on(f);
                    } else if grown {
                        f.step = Step::Kids;
                        self.goes_on(f);
                        self.first_kid(i);
                    } else {
                        self.work.stack.pop();
                    }
                    return Ok(());
                }
                if self.rows[i].marks & mark::PLACING == 0
                    && let Seat::On { part, beside } = self.seat_of(w, i)?
                {
                    (f.part, f.beside, f.step) = (Some(part), beside, Step::Put);
                    let owner = w.part_obj(part);
                    if w.lives(owner) && f.carrier != Some(index(owner)) {
                        return self.carrier_first(w, f, index(owner));
                    }
                }
                self.goes_on(f);
            }
            Step::Carried => {
                self.rows[i].marks &= !mark::WAITS;
                self.work.waiting -= 1;
                f.step = Step::Put;
                self.goes_on(f);
            }
            Step::Put => {
                let Some(part) = f.part else { return Ok(()) };
                let (p, q) = self.pose_on(w, i, part, f.beside)?;
                f.step = Step::Matrices;
                if !Self::same_pose(w, i, p, q) {
                    // through the shell too: the game reads there where the object is
                    w.put_pos(i, p);
                    w.put_rot(i, q);
                    w.tell(i, p, q);
                    if f.carrier.is_none() {
                        if w.objects().live_at(i) {
                            w.mark_object(i, XFORM);
                        }
                        self.tell_pose(i, p, q);
                    } else {
                        f.moved = true;
                        if w.obj_flags(i) & super::world::STATIC != 0 || self.drifted(i, p, q) {
                            self.tell_pose(i, p, q);
                            w.mark_object(i, XFORM);
                        }
                    }
                    if f.carrier.is_none() {
                        self.put_on(w, i, part);
                        self.moved(w, i);
                    }
                } else if f.carrier.is_none() {
                    self.put_on(w, i, part);
                }
                self.goes_on(f);
            }
            Step::Matrices => {
                let (composed, kids) = self.matrices(w, i, f.cause, f.kids, f.moved)?;
                f.composed = composed;
                f.step = if kids { Step::Kids } else { Step::Done };
                self.goes_on(f);
                if kids {
                    self.first_kid(i);
                }
            }
            Step::Kids => {
                let c = f.kid;
                if c == 0 {
                    self.work.deep -= 1;
                    f.step = Step::Done;
                    self.goes_on(f);
                    return Ok(());
                }
                // the next one is read first: what follows may link this one elsewhere
                f.kid = self.rows[c].kid_next as usize;
                self.goes_on(f);
                if !w.objects().live_at(c) {
                    self.unlink(c);
                } else if self.rows[c].kid_of as usize == i && self.rows[c].marks & mark::WAITS == 0 {
                    // (whoever waits for this very object is put on it when it is its turn again)
                    self.head.placed += 1;
                    self.push(c, cause::CHILD, true);
                    if let Some(k) = self.work.stack.last_mut() {
                        k.carrier = Some(i);
                    }
                }
            }
            Step::Done => {
                self.work.stack.pop();
                if f.carrier.is_some() {
                    if let Some(part) = f.part {
                        self.put_on(w, i, part);
                    }
                    if f.composed
                        && w.objects().dirty_at(i) & (XFORM | CREATED | TREE | TEXT) == 0
                        && w.hit_class(i) & HIT_EFFECT == 0
                        && w.hit_radius(i) > 0.0
                    {
                        self.say(event::CARRIED, i, 0, 0.0);
                    }
                }
            }
        }
        Ok(())
    }

    /// Has `owner` composed before `f` is put on a part of it, unless that is done, or the chain closes on itself or is too long.
    fn carrier_first(&mut self, w: &World, mut f: Frame, owner: usize) -> Result<(), Halt> {
        let i = f.i;
        if owner != i && self.stands(w, owner) {
            self.goes_on(f);
            return Ok(());
        }
        let ring = self.rows[i].marks & mark::WAITS != 0;
        if ring || self.work.waiting >= MAX_CHAIN {
            *(if ring { &mut self.head.rings } else { &mut self.head.too_deep }) += 1;
            self.say(if ring { event::RING } else { event::DEEP }, i, 0, 0.0);
            if f.carrier.is_some() {
                self.work.stack.pop();
            } else {
                (f.part, f.step) = (None, Step::Matrices);
                self.goes_on(f);
            }
            return Ok(());
        }
        self.rows[i].marks |= mark::WAITS;
        self.work.waiting += 1;
        f.step = Step::Carried;
        self.goes_on(f);
        self.push(owner, cause::PARENT, true);
        Ok(())
    }

    /// The topmost object goes on with the first it carries, if it may.
    fn first_kid(&mut self, i: usize) {
        let c = self.rows[i].kid_head as usize;
        let fits = c == 0 || self.work.deep < MAX_CHAIN;
        self.head.deep_kids += i64::from(!fits);
        if let Some(f) = self.work.stack.last_mut() {
            if c == 0 || !fits {
                f.step = Step::Done;
            } else {
                f.kid = c;
                self.work.deep += 1;
            }
        }
    }

    /// Something wrote the pose or the place of object `i`.
    fn moved(&mut self, w: &World, i: usize) {
        self.rows[i].flags |= flag::MOVED;
        w.mark_object(i, XFORM);
        // whoever stirs the air or the mist as it goes is stepped until it has been told where to
        let at = place_of(&w.obj_world(i));
        let stirs = w.obj_seam_flags(i) & WIND != 0 && w.obj_seam_prev(i) != at || w.walks(i) && w.obj_mist_prev(i) != at;
        let travels = self.rows[i].marks & mark::TRAVELS != 0;
        self.say(event::MOVED, i, 0, f32::from(u8::from(stirs || travels)));
    }

    // ---- the matrices ----

    /// The scale object `i` gets from whoever carries it: of the part it is a piece on, or of everybody up the chain.
    pub(super) fn scale_above(&mut self, w: &World, i: usize) -> Result<f32, Halt> {
        if w.is_piece(i) {
            return Ok(self.of_part(w, i));
        }
        let mut up = w.obj_attach_to(i);
        let mut s = 1.0;
        for _ in 0..MAX_SCALED {
            if !w.lives(up) {
                break;
            }
            let k = index(up);
            let r = &self.rows[k];
            let own = if r.marks & mark::ADJUSTED == 0 {
                1.0
            } else if let Some(a) = self.work.answer(ask::VISUAL_SCALE, up) {
                a.scale
            } else {
                return Err(self.question(ask::VISUAL_SCALE, k, up));
            };
            s *= r.vis_scale * own;
            up = w.obj_attach_to(k);
        }
        Ok(s)
    }

    /// The scale of the part a piece is on; once its carrier is gone the row of that part may be another's.
    pub(super) fn of_part(&self, w: &World, i: usize) -> f32 {
        w.live_part(w.obj_attach_part(i)).filter(|_| w.lives(w.obj_attach_to(i))).map_or(1.0, |a| scale_of(&w.part_world(a)))
    }

    /// Whether somebody on piece `i` is to be of another size than he was composed with, though the piece itself is as it was: that has the scale
    /// of the part it is on, and they have that of everybody above.
    fn grown(&mut self, w: &World, i: usize, deep: usize) -> Result<bool, Halt> {
        let mut c = self.rows[i].kid_head as usize;
        if c == 0 || deep == MAX_SCALED || !w.is_piece(i) {
            return Ok(false);
        }
        while c != 0 {
            let r = &self.rows[c];
            let (next, from) = (r.kid_next as usize, r.from_attach);
            if if w.is_piece(c) { self.grown(w, c, deep + 1)? } else { self.scale_above(w, c)? != from } {
                return Ok(true);
            }
            c = next;
        }
        Ok(false)
    }

    /// Whether object `i` is not any more what it was composed from.
    pub(super) fn stale(&mut self, w: &World, i: usize) -> Result<bool, Halt> {
        let r = &self.rows[i];
        if r.flags & flag::MOVED != 0 || w.obj_pos(i) != r.from_pos || w.obj_rot(i) != r.from_rot || w.obj_scale(i) != r.from_scale {
            return Ok(true);
        }
        let from = r.from_attach;
        Ok(self.scale_above(w, i)? != from)
    }

    /// Composes object `i` and its parts, if it is stale or `forced`. Whether it was, and whether what it carries is to be placed.
    fn matrices(&mut self, w: &World, i: usize, why: u8, kids: bool, forced: bool) -> Result<(bool, bool), Halt> {
        if !forced && self.rows[i].composed_at == self.head.pose_gen && !self.stale(w, i)? {
            let owed = kids && (self.rows[i].flags & flag::CHILDREN_DUE != 0 || self.grown(w, i, 0)?);
            if owed {
                self.rows[i].flags &= !flag::CHILDREN_DUE;
            }
            return Ok((false, owed));
        }
        let above = self.scale_above(w, i)?;
        let (from_pos, from_rot, from_scale) = (w.obj_pos(i), w.obj_rot(i), w.obj_scale(i));
        let (mut pos, mut rot, mut scale, mut travels) = (from_pos, from_rot, from_scale, false);
        if self.rows[i].marks & mark::ADJUSTED != 0 {
            let id = w.objects().id_at(i);
            let Some(a) = self.work.answer(ask::VISUAL, id) else {
                (self.head.ask.pos, self.head.ask.rot, self.head.ask.scale) = (pos, rot, scale);
                return Err(self.question(ask::VISUAL, i, id));
            };
            (pos, rot, scale, travels) = (a.pos, a.rot, a.scale, a.travels != 0);
        }

        self.note_carrier(w, w.obj_attach_to(i));
        let head = &mut self.head;
        head.composed += 1;
        head.total += 1;
        head.by_cause[usize::from(why).min(cause::COUNT - 1)] += 1;
        self.counts[i] = self.counts[i].wrapping_add(1);
        let root = w.obj_run_root(i);
        let root = if w.lives(root) { index(root) } else { i };
        self.rows[root].tree_gen = self.rows[root].tree_gen.wrapping_add(1);
        let r = &mut self.rows[i];
        r.composed_at = head.pose_gen;
        (r.from_pos, r.from_rot, r.from_scale, r.from_attach) = (from_pos, from_rot, from_scale, above);
        r.marks = r.marks & !mark::TRAVELS | if travels { mark::TRAVELS } else { 0 };
        let was_moved = r.flags & flag::MOVED != 0;
        r.flags &= !flag::MOVED;
        let (bound, carries) = (r.bound, r.kid_head != 0);
        if was_moved {
            self.say(event::SKIN, i, 0, 0.0);
        }

        let world = build(scale * above, rot, pos);
        w.put_world(i, world);
        if travels || w.obj_seam_flags(i) & WIND != 0 || w.walks(i) {
            self.say(event::ACTIVE, i, 0, 0.0);
        }
        // (what is no number is not above it either)
        let seen = above > VANISHED;
        if !seen && w.is_piece(i) {
            self.say(event::VANISHED, i, 0, above);
        }
        let [x, y, z] = place_of(&world);
        w.put_sphere(i, [x, y, z, bound * scale_of(&world)]);

        // of a thing of the area only the parts that moved are drawn anew, and whoever carries somebody says which did
        let still = w.obj_flags(i) & super::world::STATIC != 0;
        let parts = w.parts_of(i);
        self.head.parts += parts.len() as i32;
        for p in parts {
            let up = usize::try_from(w.part_parent(p)).ok().filter(|&up| up < w.part_count).map_or(world, |up| w.part_world(up));
            let m = times(&build(w.part_scale(p), w.part_rot(p), w.part_pos(p)), &up);
            if still || carries {
                if near(&m, &w.part_world(p)) {
                    continue;
                }
                if still {
                    w.mark_part(p, ANIM);
                }
                if carries {
                    self.part_seq = self.part_seq.wrapping_add(1);
                    self.part_gen[p] = self.part_seq;
                }
            }
            w.put_part_world(p, m);
        }
        // after the marks made just now, which are no reason to compose it again
        let r = &mut self.rows[i];
        r.parts_at = w.parts().head().pose_seq;
        if kids {
            r.flags &= !flag::CHILDREN_DUE;
        } else if r.kid_head != 0 {
            r.flags |= flag::CHILDREN_DUE;
        }
        Ok((true, kids))
    }

    // ---- what is marked ----

    fn state(&self, w: &World) -> Seen {
        let (o, p) = (w.objects(), w.parts());
        Seen { objects: list_mark(o), parts: list_mark(p), object_clock: o.head().mark, pose_clock: p.head().pose_seq, pose_gen: self.head.pose_gen }
    }

    fn start(&mut self, w: &World, interface: f32) {
        if self.head.unsettled == 0 && interface == self.head.interface && self.state(w) == self.work.seen {
            return;
        }
        self.work.job = if interface == self.head.interface {
            self.objects(w)
        } else {
            self.head.interface = interface;
            Job::Interface { at: 1, end: w.objects().head().high as usize }
        };
    }

    /// From the start of the list when somebody took it since: it may be as long as it was.
    fn objects(&mut self, w: &World) -> Job {
        let h = w.objects().head();
        if self.work.object_takes.replace(h.takes) != Some(h.takes) {
            self.head.objects_to = 0;
        }
        let from = self.head.objects_to.max(0) as usize;
        Job::Objects { from, at: from, end: h.dirty_n as usize }
    }

    /// The next object there is to compose, on the stack; false when the call is done.
    fn next(&mut self, w: &World) -> bool {
        loop {
            match self.work.job {
                Job::Nothing => {
                    let Some(id) = self.work.then.take() else { return false };
                    if !w.lives(id) {
                        return false;
                    }
                    self.push(index(id), cause::OTHER, true);
                    return true;
                }
                Job::Interface { at, end } => {
                    let Some(i) = (at..end).find(|&i| w.obj_attach_mode(i) == INTERFACE && w.objects().live_at(i)) else {
                        self.work.job = self.objects(w);
                        continue;
                    };
                    self.work.job = Job::Interface { at: i + 1, end };
                    self.moved(w, i);
                    self.push(i, cause::DIRTY_LIST, true);
                    return true;
                }
                Job::Objects { from, at, end } => {
                    let marked = |k| w.objects().dirty(k).filter(|&(i, d)| d & (XFORM | TREE | ANIM | CREATED) != 0 && w.objects().live_at(i));
                    let Some((k, (i, _))) = (at..end).find_map(|k| marked(k).map(|m| (k, m))) else {
                        self.head.objects_to = end as i32;
                        self.work.job = self.parts(w, (from, end));
                        continue;
                    };
                    self.work.job = Job::Objects { from, at: k + 1, end };
                    if self.rests(w, i) {
                        continue;
                    }
                    self.push(i, cause::DIRTY_LIST, true);
                    return true;
                }
                Job::Parts { from, at, end, objects } => {
                    let Some((k, i)) = (at..end).find_map(|k| self.owes(w, k).map(|i| (k, i))) else {
                        self.head.parts_to = end as i32;
                        self.work.job = Job::Nothing;
                        self.end(w, objects, (from, end));
                        continue;
                    };
                    self.work.job = Job::Parts { from, at: k + 1, end, objects };
                    self.rows[i].flags |= flag::MOVED;
                    self.push(i, cause::PART_MARK, true);
                    return true;
                }
            }
        }
    }

    fn parts(&mut self, w: &World, objects: (usize, usize)) -> Job {
        let h = w.parts().head();
        if self.work.part_takes.replace(h.takes) != Some(h.takes) {
            self.head.parts_to = 0;
        }
        let from = self.head.parts_to.max(0) as usize;
        Job::Parts { from, at: from, end: h.dirty_n as usize, objects }
    }

    /// The object of the `k`th marked part, if that was posed after the object was composed. Whoever writes a pose from elsewhere marks the part alone.
    fn owes(&self, w: &World, k: usize) -> Option<usize> {
        let t = w.parts();
        let (p, d) = t.dirty(k)?;
        if d & (XFORM | ANIM | TREE) == 0 || !t.live_at(p) {
            return None;
        }
        let o = w.part_obj(p);
        (w.lives(o) && t.posed_at(p) > self.rows[index(o)].parts_at).then(|| index(o))
    }

    /// Both lists were gone through, from and to there. Whatever was marked meanwhile is looked at the next time.
    fn end(&mut self, w: &World, objects: (usize, usize), parts: (usize, usize)) {
        let now = self.state(w);
        if (w.objects().head().dirty_n as usize, w.parts().head().dirty_n as usize) != (objects.1, parts.1) {
            self.head.unsettled = 1;
            return;
        }
        let work = &mut self.work;
        work.seen = now;
        if objects.0 == 0 {
            (work.whole.objects, work.whole.object_clock) = (now.objects, now.object_clock);
        }
        if parts.0 == 0 {
            (work.whole.parts, work.whole.pose_clock) = (now.parts, now.pose_clock);
        }
        self.head.unsettled = 0;
    }
}
