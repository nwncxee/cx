//! The animations of each object, the newest first, in a block of its own: of eight, and of sixty-four from the ninth on.

use alloc::vec::Vec;
use core::ops::{Deref, DerefMut};

use super::{Lent, Steps, World, ask, flag};
use crate::alloy::db::anim::anim_rebind_time;
use crate::alloy::db::kept::Kept;
use crate::alloy::db::posing::dirty;
use crate::anim::runs::RunBlockPool;

/// The runs of a short block. The game stacks two as a rule: a pose, and the one that fades out of it.
pub const BLOCK: usize = 8;

/// The runs of a long block, which is as many as an object can have. The game's own list has no end, but it takes one that plays already out
/// before it puts it in again, and one that is played once goes by itself: only so many different ones over each other, or in line, fill this.
pub const MAX_RUNS: usize = if cfg!(miri) { 16 } else { 64 };

/// The short blocks that lie where a long one would: room is made for so many at once.
const GROUP: usize = MAX_RUNS / BLOCK;

/// Groups there is room for at first.
const FIRST: usize = if cfg!(miri) { 1 } else { 64 };

/// `RunFlags`, the bits the game plays an animation with.
pub mod run_flag {
    pub const FADE_OUT: i32 = 1;
    pub const NO_FADE_IN: i32 = 1 << 1;
    pub const LOOP: i32 = 1 << 2;
    /// It lies over the others and ends none of them.
    pub const ADD_IN: i32 = 1 << 3;
    pub const INHERIT_TIME: i32 = 1 << 4;
    /// It waits for the one below to end.
    pub const QUEUED: i32 = 1 << 5;
    pub const NO_REUSE: i32 = 1 << 6;
    /// It ends one that runs and begins none.
    pub const END_ONLY: i32 = 1 << 7;
    pub const TRACE: i32 = 1 << 8;
    pub const FADE_NOW: i32 = 1 << 9;
}

/// An animation that runs on an object.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Run {
    /// Its row, or -1.
    pub clip: i32,
    pub flags: i32,
    pub rate: f32,
    /// How far it was before the step, and how far it is.
    pub prev: f32,
    pub time: f32,
    /// How much of it counts, and how long until all of it does.
    pub blend: f32,
    pub fade: f32,
    pub pos_scale: f32,
    /// It faded out and ends with the next step.
    pub done: u8,
    pub pad: [u8; 3],
}

impl Run {
    const NONE: Self = Self { clip: -1, flags: 0, rate: 0.0, prev: 0.0, time: 0.0, blend: 0.0, fade: 0.0, pos_scale: 0.0, done: 0, pad: [0; 3] };
}

/// What an object is to play: see [`Steps::play`].
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Play {
    pub speed: f32,
    pub fade: f32,
    pub flags: i32,
    /// Which run plays it already and is taken again, or -1.
    pub reuse: i32,
    /// Its row, or -1 when the object has no animation of that name, which one that it plays may have all the same.
    pub clip: i32,
    /// By how much its places are scaled.
    pub scale: f32,
}

/// The runs of all blocks, and who has which.
pub(super) struct Runs {
    now: Lent<Run>,
    /// What it was before it grew: a run that C# holds on to is still there.
    was: Vec<Lent<Run>>,
    /// Most objects have a short block. The long ones have no rows before somebody needs one.
    pub(super) short: RunBlockPool,
    pub(super) long: RunBlockPool,
    /// Which group the short blocks lie in, eight by eight, and which one each long block is.
    short_in: Vec<u32>,
    long_in: Vec<u32>,
}

impl Runs {
    pub(super) fn new(objects: usize) -> Self {
        let most = objects.max(1);
        Self {
            now: Kept::all(Run::NONE, FIRST.min(most.div_ceil(GROUP)) * MAX_RUNS), was: Vec::new(), short: RunBlockPool::new(objects, most, BLOCK as u8), long: RunBlockPool::new(0, most, MAX_RUNS as u8),
            short_in: Vec::new(), long_in: Vec::new(),
        }
    }

    /// Who has the block of object `i`, or would give it one.
    fn pool(&mut self, i: usize) -> &mut RunBlockPool {
        if self.long.block_of(i) >= 0 { &mut self.long } else { &mut self.short }
    }

    /// Which place the block of object `i` has, in short blocks and from 1, and how many runs are in it; 0 when it has none.
    pub(super) fn has(&self, i: usize) -> (u32, u8) {
        if let Ok(b) = usize::try_from(self.long.block_of(i)) {
            return (self.long_in[b] * GROUP as u32 + 1, self.long.run_count(i));
        }
        let at = usize::try_from(self.short.block_of(i)).map_or(0, |b| self.short_in[b / GROUP] * GROUP as u32 + (b % GROUP) as u32 + 1);
        (at, self.short.run_count(i))
    }

    /// Room for all blocks that are handed out.
    fn fits(&mut self) {
        let mut groups = (self.short_in.len() + self.long_in.len()) as u32;
        for (of, blocks) in [(&mut self.short_in, self.short.block_high.div_ceil(GROUP)), (&mut self.long_in, self.long.block_high)] {
            while of.len() < blocks {
                of.push(groups);
                groups += 1;
            }
        }
        let mut cap = self.now.len();
        while cap < groups as usize * MAX_RUNS {
            cap *= 2;
        }
        if cap > self.now.len() {
            let mut more = Kept::all(Run::NONE, cap);
            more[..self.now.len()].copy_from_slice(&self.now);
            self.was.push(core::mem::replace(&mut self.now, more));
        }
    }

    pub(super) fn lent(&self) -> *mut Run {
        self.now.lent()
    }
}

impl Deref for Runs {
    type Target = [Run];
    fn deref(&self) -> &[Run] {
        &self.now
    }
}

impl DerefMut for Runs {
    fn deref_mut(&mut self) -> &mut [Run] {
        &mut self.now
    }
}

impl Steps {
    /// Where run `k` of object `i` lies. Whoever asks knows that the object has it.
    #[inline(always)]
    pub(super) fn slot(&self, i: usize, k: usize) -> usize {
        (self.rows[i].block_at as usize).wrapping_sub(1).wrapping_mul(BLOCK).wrapping_add(k)
    }

    /// States an animation: see [`super::clips::Clips::state`].
    pub fn clip(&mut self, row: i32, length: f32, trans: f32, times: &[f32]) -> i32 {
        let row = self.clips.state(row, length, trans, times);
        self.head.clips_n = self.clips.len() as i32;
        row
    }

    /// Whether all that runs on object `i` counts in full, so that what it drives is the animation's own and no point on the way there.
    pub fn is_settled(&self, i: usize) -> bool {
        let n = usize::from(self.rows[i].run_n);
        (0..n).all(|k| {
            let r = &self.runs[self.slot(i, k)];
            r.clip < 0 || r.flags & run_flag::QUEUED != 0 || r.flags & run_flag::FADE_OUT == 0 && !(r.blend < 1.0)
        })
    }

    /// Nothing runs on object `i` any more, and nobody is told.
    pub fn stop(&mut self, i: usize) {
        for k in 0..usize::from(self.rows[i].run_n) {
            let s = self.slot(i, k);
            self.clips.let_go(self.runs[s].clip);
            self.runs[s] = Run::NONE;
        }
        self.playing -= usize::from(self.rows[i].run_n);
        self.runs.pool(i).give_block(i);
        let r = &mut self.rows[i];
        (r.run_n, r.block_at) = (0, 0);
    }

    /// Takes run `k` of object `i` out. The newest is still the first.
    pub(super) fn take_out(&mut self, i: usize, k: usize) {
        let from = self.slot(i, 0);
        let out = self.runs.pool(i).remove(i, k);
        if out.ok == 0 {
            return;
        }
        let n = usize::from(out.old_n);
        self.clips.let_go(self.runs[from + k].clip);
        self.runs.copy_within(from + k + 1..from + n, from + k);
        self.runs[from + n - 1] = Run::NONE;
        let r = &mut self.rows[i];
        r.run_n = out.new_n;
        self.playing -= 1;
        if out.freed_block >= 0 {
            r.block_at = 0;
        }
    }

    /// As [`Self::take_out`], of one that is over.
    pub(super) fn drop_run(&mut self, i: usize, k: usize) {
        self.take_out(i, k);
        self.head.dropped += 1;
    }

    /// Puts `run` on object `i` as its `k`th. Where it is, or nothing when it is refused. The block of the object has room, or there is a longer one.
    fn put_in(&mut self, w: &World, i: usize, k: usize, run: Run) -> Option<usize> {
        let full = usize::from(self.rows[i].run_n) == BLOCK && self.runs.long.block_of(i) < 0;
        let out = (!full || self.lengthen(i)).then(|| self.runs.pool(i).insert(i, k)).filter(|out| out.ok != 0);
        let Some(out) = out else {
            self.head.no_block += 1;
            return None;
        };
        self.placed(i);
        let (from, at) = (self.slot(i, 0), usize::from(out.insert_at));
        self.runs.copy_within(from + at..from + usize::from(out.old_n), from + at + 1);
        self.runs[from + at] = run;
        self.clips.hold(run.clip);
        self.playing += 1;
        w.p.flag(i, flag::POSE_OWED);
        self.active_add(i);
        Some(at)
    }

    /// The row of object `i` says where its block is, and there is room for it.
    fn placed(&mut self, i: usize) {
        self.runs.fits();
        (self.head.runs, self.head.runs_n) = (self.runs.lent(), self.runs.len() as i32);
        (self.rows[i].block_at, self.rows[i].run_n) = self.runs.has(i);
    }

    /// Object `i`, whose short block is full, has a long one from now on, until nothing runs on it. Whether there was one.
    #[cold]
    fn lengthen(&mut self, i: usize) -> bool {
        if self.runs.long.block_of.is_empty() {
            self.runs.long = RunBlockPool::new(self.rows.len(), self.rows.len(), MAX_RUNS as u8);
        }
        let from = self.slot(i, 0);
        if self.runs.long.take_block(i) < 0 {
            return false;
        }
        self.runs.long.run_n[i] = BLOCK as u8;
        self.placed(i);
        let to = self.slot(i, 0);
        self.runs.copy_within(from..from + BLOCK, to);
        self.runs[from..from + BLOCK].fill(Run::NONE);
        self.runs.short.give_block(i);
        true
    }

    /// Makes room on object `i`, which has as many as it can have: the oldest that only adds to the others goes, or the oldest of all when each
    /// stands for itself. Which one it was, as it was; what it plays is held; and what waited for it and begins now, or -1: that would wait forever.
    #[cold]
    fn make_room(&mut self, i: usize) -> (usize, Run, i32) {
        let n = usize::from(self.rows[i].run_n);
        let k = (0..n).rev().find(|&k| self.runs[self.slot(i, k)].flags & run_flag::ADD_IN != 0).unwrap_or(n - 1);
        let gone = self.runs[self.slot(i, k)];
        self.clips.hold(gone.clip);
        // who waits for one that waits itself waits for the one below that from now on
        let next = k.checked_sub(1).filter(|_| gone.flags & run_flag::QUEUED == 0).and_then(|k| self.unqueue(i, k));
        self.drop_run(i, k);
        self.head.queue_full += 1;
        (k, gone, next.unwrap_or(-1))
    }

    /// Whether the `k`th of object `id` is still the one that was `clip`: the game may have played, stopped or destroyed something meanwhile, and a
    /// run is known by its place.
    #[inline]
    pub(super) fn still(&self, w: &World, id: u32, i: usize, k: usize, clip: i32) -> bool {
        w.x.lives(id) && k < usize::from(self.rows[i].run_n) && self.runs[self.slot(i, k)].clip == clip
    }

    /// Run `k` of object `i` plays `clip` instead, from as far as it is; it goes when that is none.
    pub fn rebind(&mut self, w: &World, i: usize, k: usize, clip: i32, scale: f32) {
        if k >= usize::from(self.rows[i].run_n) {
            return;
        }
        w.p.flag(i, flag::POSE_OWED);
        let Some(length) = self.clips.get(clip).map(|c| c.length) else {
            self.take_out(i, k);
            return;
        };
        let s = self.slot(i, k);
        self.clips.hold(clip);
        self.clips.let_go(self.runs[s].clip);
        let r = &mut self.runs[s];
        let to = anim_rebind_time(r.time, r.prev, length, r.flags & run_flag::LOOP != 0);
        (r.clip, r.pos_scale, r.time, r.prev) = (clip, scale, to.time, to.prev);
    }
}

// ---- something is played ----

#[derive(Clone, Copy, Debug)]
pub(super) struct Playing {
    pub id: u32,
    pub of: Play,
    pub at: At,
    /// Which one it is from now on, and what it plays, which is held until the job is done.
    k: usize,
    pub clip: i32,
    /// One that is done and is being told of.
    pub old: i32,
    /// It ends nobody, and nobody hears that it begins.
    quiet: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum At {
    Begins,
    Ends,
    /// What waited for one that made room has begun.
    Room,
    Evicts,
    Begun,
}

impl Playing {
    pub(super) fn new(id: u32, of: Play) -> Self {
        Self { id, of, at: At::Begins, k: 0, clip: -1, old: -1, quiet: false }
    }
}

impl Steps {
    /// `Gob::PlayAnimation`: C# is asked, or what the call answers.
    pub(super) fn playing(&mut self, w: &World, j: &mut Playing) -> Result<i32, i32> {
        let i = super::world::index(j.id);
        let (flags, of) = (j.of.flags, j.of);
        loop {
            match j.at {
                At::Begins => {
                    let mut was = None;
                    if let Some(k) = usize::try_from(of.reuse).ok().filter(|&k| k < usize::from(self.rows[i].run_n)) {
                        let r = self.runs[self.slot(i, k)];
                        j.old = r.clip;
                        self.clips.hold(j.old);
                        self.take_out(i, k);
                        if flags & run_flag::END_ONLY != 0 {
                            j.at = At::Ends;
                            self.event(w, j.id, j.old, super::EVENT_DONE)?;
                            continue;
                        }
                        was = Some(r);
                    } else if flags & run_flag::END_ONLY != 0 {
                        return Ok(0);
                    }
                    let clip = if of.clip >= 0 { of.clip } else { was.map_or(-1, |r| r.clip) };
                    let Some((length, trans)) = self.clips.get(clip).map(|c| (c.length, c.trans)) else { return Ok(0) };
                    j.clip = clip;
                    self.clips.hold(clip);
                    self.clips.let_go(core::mem::replace(&mut j.old, -1));
                    let fade = crate::alloy::db::anim::anim_clamp_fade(of.fade, length);

                    let mut k = 0;
                    if flags & run_flag::ADD_IN == 0 {
                        while k < usize::from(self.rows[i].run_n) {
                            let theirs = self.runs[self.slot(i, k)].flags;
                            if theirs & run_flag::ADD_IN == 0 && (flags & run_flag::QUEUED != 0 || theirs & run_flag::QUEUED == 0) {
                                break;
                            }
                            k += 1;
                        }
                    }
                    let mut run = Run { clip, flags, rate: self.rows[i].speed * of.speed, blend: 1.0, pos_scale: of.scale, ..Run::NONE };
                    if let Some(r) = was {
                        // the engine takes the very run out and puts it back: how far it is, how much of it counts and how it fades live on
                        (run.time, run.blend, run.fade) = (r.time, r.blend, r.fade);
                    } else {
                        run.time = crate::alloy::db::anim::anim_play_init_time(of.speed, length, fade);
                        if flags & run_flag::NO_FADE_IN == 0 {
                            (run.blend, run.fade) = (0.0, trans);
                        }
                    }
                    run.prev = run.time;
                    let n = usize::from(self.rows[i].run_n);
                    let inherits = flags & run_flag::INHERIT_TIME != 0;
                    if inherits && k < n {
                        run.time = self.runs[self.slot(i, k)].time;
                    }
                    j.quiet = flags & (run_flag::ADD_IN | run_flag::QUEUED) != 0 || inherits && k < n;
                    // the first of those that it ends goes before it comes: room is only made when it is full after that as well
                    let (mut ends, mut next) = (-1, -1);
                    if n == MAX_RUNS && !j.quiet && k < n {
                        ends = self.runs[self.slot(i, k)].clip;
                        self.clips.hold(ends);
                        self.drop_run(i, k);
                    } else if n == MAX_RUNS {
                        let (at, gone);
                        (at, gone, next) = self.make_room(i);
                        ends = gone.clip;
                        if at == k && run.flags & run_flag::QUEUED != 0 && gone.flags & run_flag::QUEUED == 0 {
                            // the one that comes would have waited for it, so it begins as well
                            run.flags &= !run_flag::QUEUED;
                            next = clip;
                        }
                        k -= usize::from(at < k);
                    }
                    j.old = ends;
                    let Some(k) = self.put_in(w, i, k, run) else { return Ok(0) };
                    j.k = k;
                    self.head.traced += i32::from(flags & run_flag::TRACE != 0);
                    self.moved(w, i);
                    w.p.mark_object(i, dirty::ANIM);
                    j.at = if ends >= 0 { At::Room } else { At::Evicts };
                    if next >= 0 {
                        self.event(w, j.id, next, super::EVENT_START)?;
                    }
                }
                At::Room => {
                    j.at = At::Evicts;
                    self.event(w, j.id, j.old, super::EVENT_DONE)?;
                }
                // each that is older ends, and says so before the next does; the game may do anything while it hears of it
                At::Evicts if j.quiet => return Ok(1),
                At::Evicts => {
                    if j.old >= 0 {
                        self.clips.let_go(core::mem::replace(&mut j.old, -1));
                        if !self.still(w, j.id, i, j.k, j.clip) {
                            return Ok(1);
                        }
                    }
                    if usize::from(self.rows[i].run_n) > j.k + 1 {
                        j.old = self.runs[self.slot(i, j.k + 1)].clip;
                        self.clips.hold(j.old);
                        self.drop_run(i, j.k + 1);
                        self.event(w, j.id, j.old, super::EVENT_DONE)?;
                        continue;
                    }
                    j.at = At::Begun;
                    self.event(w, j.id, j.clip, super::EVENT_START)?;
                }
                At::Ends | At::Begun => return Ok(1),
            }
        }
    }

    /// The game is to hear of `clip`, unless the object is gone.
    #[inline]
    pub(super) fn event(&mut self, w: &World, id: u32, clip: i32, which: i32) -> Result<(), i32> {
        if !w.x.lives(id) {
            return Ok(());
        }
        (self.head.ask.id, self.head.ask.clip, self.head.ask.which) = (id, clip, which);
        Err(ask::EVENT)
    }
}
