//! **What an animated object does in a frame**: who is stepped, how often and by how much, which animations run on them and how far those are, and
//! what each of them says to the game when.
//!
//! One walk over the objects of a scene that have anything to do ([`Steps::animate`]) steps each: it ramps its speed and size, moves its animations
//! on, has them posed one over the other ([`super::posing`]), turns its head to what it looks at, and composes it ([`super::transforms`]). Whoever is
//! far off is stepped in every second to eighth walk, with the time between in one piece ([`rate`]); whoever is out of view is not stepped at all.
//!
//! The game hears of an animation that begins, starts over or ends, and of the marks in it, in the middle of all this, and may play or stop another,
//! on this object or any, or make and destroy some. So a call comes back whenever C# has to do something before the step goes on ([`ask`]), and goes
//! on when it did ([`Steps::answered`]). What C# is only to be told lies in a list ([`told`]), which it works off before it answers. While it answers
//! it may make any call of these again: what was under way waits below, on a stack of its own ([`job`]).

use alloc::vec::Vec;

use super::kept::Kept;
use super::piece_links::Walk as Pieces;
use super::transforms::{Nought, One, Rows, V3, flag, mark};

mod audit;
mod cloaks;
mod clips;
mod job;
mod look;
mod rate;
mod runs;
mod step;
mod world;

pub use clips::Clip;
pub use job::Input;
pub use look::{Look, looks};
pub use rate::Rate;
pub use runs::{BLOCK, MAX_RUNS, Play, Run, run_flag};
pub use world::World;
pub(super) use world::index;

/// What the step reads of an object before anything else, in one cache line.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C, align(64))]
pub struct Row {
    /// How many animations run on it.
    pub run_n: u8,
    /// Its tree has cloth, a skin, a light (see [`light`]).
    pub dangly: u8,
    pub skin: u8,
    pub light: u8,
    /// How often it is stepped: in every walk, every second, fourth or eighth.
    pub band: u8,
    /// Its skins are to be sewn together.
    pub stitch: u8,
    /// See [`look`].
    pub look: u8,
    /// The game gave it a behaviour.
    pub behaves: u8,
    /// Its place in the list of who is stepped, and one; 0 when it is not in it. The same of its block of runs.
    pub active_at: u32,
    pub block_at: u32,
    /// The walk it was last stepped in.
    pub anim_at: i32,
    /// By how much faster its animations go, what that is on its way to, and how fast.
    pub speed: f32,
    pub speed_to: f32,
    pub speed_rate: f32,
    /// The same of its visual scale, which the transform step has.
    pub vis_to: f32,
    pub vis_rate: f32,
    /// 0 when it is to be stepped at once; the walk in which one that hangs on it was stepped out of its turn; the time it still has to be stepped by.
    pub due: i32,
    pub overdue: i32,
    pub held: f32,
    /// The models it shows from afar.
    pub far: [u32; 2],
    pub queued: u8,
    pub pad: u8,
    /// See [`cloaks`].
    pub cloak: u16,
}

const _: () = assert!(size_of::<Row>() == 64);

// SAFETY: numbers.
unsafe impl Nought for Row {}
// SAFETY: numbers.
unsafe impl Nought for Look {}

/// [`Row::light`].
pub mod light {
    pub const HAS: u8 = 1;
    /// Its model says that one of them changes.
    pub const MOVES: u8 = 1 << 1;
}

/// What C# has to do before the step goes on, in [`Head::ask`]. From [`POSE`] and [`XFORM`] on it is asked what the pose step and the transform step
/// ask.
pub mod ask {
    pub const NOTHING: i32 = 0;
    /// The game hears that animation `clip` did `which` on `id`: see [`super::EVENT_START`].
    pub const EVENT: i32 = 1;
    /// The behaviour of `id` acts, `dt` seconds, `which` deep. Whether the object is there still.
    pub const BEHAVIOUR: i32 = 2;
    /// The corrections of the pose of `id` are taken back before its animations go on; they are made anew after. Whether that wrote anything.
    pub const BEFORE: i32 = 3;
    pub const AFTER: i32 = 4;
    /// The cloth of `id` swings.
    pub const CLOTH: i32 = 5;
    /// Where the head of `id` is to be turned to so that it looks at `which`. Whether anywhere; `yaw` and `pitch`.
    pub const AIM: i32 = 6;
    /// The pieces that `id` wears were sewn together: each is drawn as it is now ([`super::super::skins::View::sewn`]).
    pub const SEWN: i32 = 7;
    /// The walk is over: what stands in no scene and is drawn with this one is stepped.
    pub const LINES: i32 = 8;
    /// Nothing but what it is told: a box beyond all measure.
    pub const TOLD: i32 = 9;
    /// What model `id` says of its bones: that of part `clip`, or of object `which` when `clip` is below 0.
    pub const BONES: i32 = 10;
    pub const POSE: i32 = 16;
    pub const XFORM: i32 = 32;
}

/// [`Ask::which`] of an [`ask::EVENT`]: it begins, it starts over, it is done. From [`EVENT_KEY`] on, which of its marks it passed.
pub const EVENT_START: i32 = 0;
pub const EVENT_LOOP: i32 = 1;
pub const EVENT_DONE: i32 = 2;
pub const EVENT_KEY: i32 = 3;

/// Which share of a step [`Steps::part`] does: its animations go on; its head turns; what comes after both; its newest animation is posed as far as it
/// is, with `dt` for how much of it counts; it says which marks it passed between where it was and where it is.
pub mod part {
    pub const ADVANCE: i32 = 0;
    pub const LOOK: i32 = 1;
    pub const FINISH: i32 = 2;
    pub const POSE: i32 = 3;
    pub const MARKS: i32 = 4;
}

/// What is asked, and the answer.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Ask {
    pub id: u32,
    pub clip: i32,
    pub which: i32,
    pub dt: f32,
    pub yes: i32,
    pub yaw: f32,
    pub pitch: f32,
}

/// What C# does when a call comes back, in this order, before it answers. It calls for nothing meanwhile.
pub mod told {
    /// The object went from `was` to `now` in the wind; through the mist.
    pub const GUST: i32 = 101;
    pub const MIST: i32 = 102;
    // and `transforms::event`, but for those that end here
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Told {
    pub what: i32,
    pub obj: i32,
    pub on: u32,
    pub value: f32,
    pub was: V3,
    pub now: V3,
}

/// [`Head::layer`]: there is nobody who corrects poses, somebody who has nothing to correct, somebody who is asked.
pub mod layer {
    pub const NONE: u8 = 0;
    pub const RESTS: u8 = 1;
    pub const ASKS: u8 = 2;
}

/// What C# reads and writes of the whole.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Head {
    pub told: *const Told,
    pub runs: *mut Run,
    pub told_n: i32,
    /// How many runs there is room for.
    pub runs_n: i32,
    /// What a call that is done answers.
    pub out: i32,
    /// How many jobs lie on the stack: what [`Steps::drop_to`] takes is this before a call.
    pub depth: i32,
    /// The walk that goes on. Every scene's is another.
    pub frame: i32,
    // what C# says of the moment, and says again when it answers
    /// Lamps are being lit for good and must be as they end up.
    pub settling: u8,
    pub layer: u8,
    /// Places and turns go along the curve through the keys; fades are eased; emitters are there to be driven.
    pub curved: u8,
    pub eased: u8,
    pub driven: u8,
    /// Cloaks swing by themselves, in the air of the world at [`Self::air`].
    pub cloaks: u8,
    pub pad: [u8; 2],
    pub ask: Ask,
    // counted until C# has said them
    pub objects: i32,
    pub skipped: i32,
    pub idle: i32,
    pub runs_done: i32,
    pub crossfades: i32,
    pub dropped: i32,
    pub look_ats: i32,
    pub queue_full: i32,
    pub no_block: i32,
    pub traced: i32,
    pub skin_only: i32,
    pub world_walks: i32,
    pub panel_walks: i32,
    pub world_steps: i32,
    pub world_held: i32,
    pub clips_n: i32,
    pub cloaks_swung: i32,
    /// The wind of the area in metres a second, and the time its gusts go by.
    pub air: V3,
    pub air_clock: f32,
}

/// Where C# finds all of it. None of it ever moves but the runs, whose place [`Head::runs`] is.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct View {
    pub head: *mut Head,
    pub rows: *mut Row,
    pub looks: *mut Look,
    pub rate: *mut Rate,
    /// By scene, the walk it had last.
    pub passes: *mut i32,
}

/// Whose answer is waited for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Wait {
    #[default]
    Own,
    Pose,
    Xforms,
}

pub struct Steps {
    head: One<Head>,
    rows: Rows<Row>,
    looks: Rows<Look>,
    rate: One<Rate>,
    passes: Rows<i32>,
    runs: runs::Runs,
    clips: clips::Clips,
    /// How many animations run on all objects together.
    playing: usize,
    /// Who has something to do, in no order that means anything but that it is the same each time.
    active: Vec<u32>,
    /// How far the list of marked objects was gone through, and how often it had been taken then.
    dirty_to: usize,
    dirty_takes: i32,
    /// Who was composed and not skinned since.
    skins: Vec<u32>,
    /// The pieces whose skins are due, one walk below the other.
    pieces: Vec<Pieces>,
    /// The one of them that is being composed.
    piece: Option<usize>,
    /// Whose skins are being laid over their bones, and from which of its parts on.
    laying: Option<(usize, usize)>,
    sewing: Sewing,
    told: Vec<Told>,
    jobs: Vec<job::Job>,
    /// The time in nanoseconds.
    clock: fn() -> i64,
    wait: Wait,
    /// The marks that the animations passed whose jobs are under way, one behind the other.
    hits: Vec<u32>,
    /// Something was told that has to be heard before anybody is composed again.
    urgent: bool,
    audit: audit::Audit,
    cloaks: cloaks::Cloaks,
}

/// How long a walk over the world has sewn. Whoever's turn comes after the time is up waits for the next one, but the first never does.
#[derive(Clone, Copy, Debug, Default)]
struct Sewing {
    counts: bool,
    n: i32,
    took: i64,
    since: i64,
}

// SAFETY: the pointers in its head are to its own memory, and nothing in it is shared.
unsafe impl Send for Steps {}

impl Steps {
    /// For `objects` objects in `scenes` scenes.
    pub fn new(objects: usize, scenes: usize, clock: fn() -> i64) -> Self {
        let runs = runs::Runs::new(objects);
        let head = Head {
            told: core::ptr::null(), runs: runs.lent(), told_n: 0, runs_n: runs.len() as i32, out: 0, depth: 0, frame: 1, settling: 0, layer: 0, curved: 0, eased: 0, driven: 0, cloaks: 0, pad: [0; 2],
            ask: Ask::default(), objects: 0, skipped: 0, idle: 0, runs_done: 0, crossfades: 0, dropped: 0, look_ats: 0, queue_full: 0, no_block: 0, traced: 0, skin_only: 0, world_walks: 0,
            panel_walks: 0, world_steps: 0, world_held: 0, clips_n: 0, cloaks_swung: 0, air: [0.0; 3], air_clock: 0.0,
        };
        Self {
            head: One::new(head),
            rows: Rows::new(objects),
            looks: Rows::new(objects),
            rate: One::new(Rate::NEW),
            passes: Rows::new(scenes),
            runs,
            clips: clips::Clips::default(),
            playing: 0,
            active: Vec::with_capacity(256),
            dirty_to: 0,
            dirty_takes: -1,
            skins: Vec::with_capacity(256),
            pieces: Vec::with_capacity(4),
            piece: None,
            laying: None,
            sewing: Sewing::default(),
            told: Vec::with_capacity(256),
            jobs: Vec::with_capacity(32),
            clock,
            wait: Wait::Own,
            hits: Vec::with_capacity(64),
            urgent: false,
            audit: audit::Audit::default(),
            cloaks: cloaks::Cloaks::default(),
        }
    }

    /// Where it lies; `self` stays where it is from now on.
    pub fn view(&mut self) -> View {
        View { head: self.head.lent(), rows: self.rows.lent(), looks: self.looks.lent(), rate: self.rate.lent(), passes: self.passes.lent() }
    }

    fn tell(&mut self, what: i32, i: usize, was: V3, now: V3) {
        self.told.push(Told { what, obj: i as i32, was, now, ..Told::default() });
    }

    // ---- who is stepped ----

    /// Object `i` is stepped from now on, for as long as there is anything to do on it.
    pub fn active_add(&mut self, i: usize) {
        let r = &mut self.rows[i];
        if r.active_at == 0 {
            self.active.push(i as u32);
            r.active_at = self.active.len() as u32;
        }
    }

    pub fn active_remove(&mut self, i: usize) {
        if let Some(at) = (self.rows[i].active_at as usize).checked_sub(1) {
            self.active_remove_at(at);
        }
    }

    fn active_remove_at(&mut self, at: usize) {
        if at >= self.active.len() {
            return;
        }
        let i = self.active.swap_remove(at) as usize;
        if let Some(&moved) = self.active.get(at) {
            self.rows[moved as usize].active_at = at as u32 + 1;
        }
        self.rows[i].active_at = 0;
    }

    /// Who was marked since the last walk and has something to do.
    fn poll_marked(&mut self, w: &World) {
        let (takes, n) = (w.x.objects().head().takes, w.x.objects().head().dirty_n as usize);
        if takes != self.dirty_takes {
            (self.dirty_takes, self.dirty_to) = (takes, 0);
        }
        for k in self.dirty_to..n {
            if let Some((i, _)) = w.x.objects().dirty(k)
                && w.x.objects().live_at(i)
                && self.needs_active(w, i)
            {
                self.active_add(i);
            }
        }
        self.dirty_to = n;
    }

    /// An animation, a behaviour, a look, a ramp, cloth, a cloak or skins to sew: what a step does something about whether the object moved or not.
    #[inline(always)]
    fn has_work(&self, i: usize) -> bool {
        let r = &self.rows[i];
        u32::from(r.run_n) | u32::from(r.look) | u32::from(r.behaves) | u32::from(r.dangly) | u32::from(r.stitch) | u32::from(r.cloak > cloaks::NONE) != 0 || !(r.speed_rate <= 0.0) || !(r.vis_rate <= 0.0)
    }

    /// Whether a step of object `i` would do nothing. That it moved is no reason: it is composed off the list of marks.
    pub fn is_idle(&self, w: &World, i: usize) -> bool {
        !self.has_work(i)
            && !w.marked(i, mark::TRAVELS)
            && (self.rows[i].skin == 0 || w.x.is_piece(i) && w.p.flags(i) & (flag::MOVED | flag::SKIN_DUE | flag::POSE_OWED) == 0)
    }

    fn needs_active(&self, w: &World, i: usize) -> bool {
        !self.is_idle(w, i) || w.in_wind(i) && w.seam_prev(i) != w.place(i) || w.x.walks(i) && w.mist_prev(i) != w.place(i)
    }

    /// Something wrote the pose or the place of object `i`.
    pub fn moved(&mut self, w: &World, i: usize) {
        w.p.flag(i, flag::MOVED);
        w.p.mark_object(i, super::posing::dirty::XFORM);
        if self.needs_active(w, i) {
            self.active_add(i);
        }
    }

    // ---- an object that comes and goes ----

    /// Row `i` is as if nobody had ever had it: before an object takes it, and after one that gave it up, for not everybody who takes one says so.
    pub fn seat(&mut self, i: usize) {
        self.stop(i);
        self.look_clear(i);
        self.cloak_forget(i);
        let r = &mut self.rows[i];
        // (the two lists it may be on still have it)
        *r = Row { speed: 1.0, speed_to: 1.0, vis_to: 1.0, active_at: r.active_at, queued: r.queued, ..Row::default() };
    }

    /// The tree of object `i` is another one.
    pub fn scanned(&mut self, w: &World, i: usize, dangly: bool, skin: bool, light: u8) {
        self.cloak_forget(i);
        let r = &mut self.rows[i];
        (r.dangly, r.skin, r.light) = (dangly.into(), skin.into(), light);
        w.p.flag(i, flag::POSE_OWED);
        if dangly || skin {
            self.active_add(i);
        }
        self.rate_forget(i);
    }

    // ---- for checks ----

    /// The `k`th of those who are stepped.
    pub fn active_at(&self, k: usize) -> Option<usize> {
        self.active.get(k).map(|&i| i as usize)
    }

    pub fn skins_owed(&self) -> usize {
        self.skins.len()
    }

    /// The next walk goes through all that is marked.
    pub fn look_again(&mut self) {
        (self.dirty_to, self.dirty_takes) = (0, -1);
    }

    // ---- skins ----

    /// Object `id` or a piece of its tree is another: whoever it belongs to has its seams sewn anew.
    pub fn sew_due(&mut self, w: &World, id: u32) {
        if w.x.lives(id) {
            let root = w.tree_root(index(id));
            self.rows[root].stitch = 1;
            self.active_add(root);
        }
    }

    fn has_skin_work(&self, w: &World, i: usize) -> bool {
        let r = &self.rows[i];
        r.skin | r.stitch != 0 || w.p.piece_head(i) != 0
    }

    fn skin_due(&mut self, w: &World, i: usize) {
        w.p.flag(i, flag::SKIN_DUE);
        if core::mem::replace(&mut self.rows[i].queued, 1) == 0 {
            self.skins.push(i as u32);
        }
    }

    /// Object `i` moved and was composed: its skin is due, and that of the body it is a piece of.
    fn skin_moved(&mut self, w: &World, i: usize) {
        if self.has_skin_work(w, i) || w.x.obj_flags(i) & world::CREATURE != 0 {
            self.skin_due(w, i);
        }
        if w.x.is_piece(i) {
            let root = w.tree_root(i);
            if root != i && self.has_skin_work(w, root) {
                self.skin_due(w, root);
            }
        }
    }
}

/// The runs' memory, which moves as it grows: what was lent of it before lies there until all is dropped.
type Lent<T> = Kept<[T]>;

#[cfg(test)]
mod churn_tests;
#[cfg(test)]
pub(super) mod tests;
