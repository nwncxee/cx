//! **The emitters' particles**: the slot each emitter that runs has, its block of records, and what a frame does to them.
//!
//! C# walks the scene, decides who is stepped and says of each what it read of the model, the channels and the parts ([`Ask`]); one call
//! ([`Sim::run`]) then does all of them in that order. It stops where only C# can go on ([`halt`]): a blast stirs the air and the mist, whose
//! state is C#'s, before the next emitter flies through them, and the ground is asked there about every particle at once.
//!
//! A block is a run of [`Sim::index`], whose first [`Slot::live`] entries are the living, oldest first, for fades by number and linked
//! sprites read their neighbours; the rest is the free list. The entry says which record: dying and being born move entries, not records.
//! C# reads slots, entries and records where they lie ([`View`]), which moves when they grow: it looks again after every call.

use alloc::vec::Vec;

use super::emitter_pool::{DrawKey, EmitterPool, FIND_FULL, FIND_HIT, FIND_RECLAIMED, RESERVE_FAIL, RESERVE_GREW, RESERVE_OK, new_emitter_pool};
use crate::alloy::scene::emitter_sim::{emit_rng_mix, emit_select_mover, emit_want_f32};
use crate::alloy::scene::types::WindSourceRec;

mod detonate;
mod follow;
mod motion;
mod say;
mod step;
#[cfg(test)]
mod tests;
pub(crate) mod vec3;
mod walk;
mod world;

pub use detonate::request_bursts;
pub use follow::{CHUNK_IN_SCENE, Deed, Picture, deed};
pub use say::{Line, Say, line, verdict};
pub use walk::{Look, Seen, Sleeper, Source, sleep};
pub use world::World;

use vec3::{V3, add, len, sub};

/// A quaternion, `w` first.
pub type Quat = [f32; 4];

/// The C library's sine, cosine and power, by which a particle is where C# had it, and the processor's square root.
pub trait Maths {
    fn sin(x: f32) -> f32;
    fn cos(x: f32) -> f32;
    fn pow(x: f32, y: f32) -> f32;
    fn sqrt(x: f32) -> f32;
}

pub mod mode {
    pub const FOUNTAIN: i32 = 0;
    pub const SINGLE: i32 = 1;
    pub const EXPLOSION: i32 = 2;
    pub const LIGHTNING: i32 = 3;
}

/// What an emitter's node says it does with its particles.
pub mod flag {
    pub const P2P: i32 = 1;
    pub const P2P_BEZIER: i32 = 1 << 1;
    pub const WIND: i32 = 1 << 2;
    pub const BOUNCE: i32 = 1 << 4;
    pub const RANDOM: i32 = 1 << 5;
    pub const INHERIT: i32 = 1 << 6;
    pub const INHERIT_VEL: i32 = 1 << 7;
    pub const INHERIT_LOCAL: i32 = 1 << 8;
    pub const INHERIT_PART: i32 = 1 << 10;
}

/// Why [`Sim::run`] came back.
pub mod halt {
    pub const DONE: i32 = 0;
    /// The blast of [`super::View::blast`] goes off: C# stirs the air and calls again.
    pub const BLAST: i32 = 1;
    /// [`super::View::casts`] wait for what they hit, which C# writes into them and calls again.
    pub const CASTS: i32 = 2;
    /// [`super::View::pictures`] wait for their textures, which C# takes, writes into them and calls again.
    pub const PICTURES: i32 = 3;
    /// [`super::View::deeds`] are to be done before the walk goes on: who comes next is on an object that one of them is about.
    pub const DEEDS: i32 = 4;
}

/// The most particles there may ever be.
pub const MAX_SLOTS: i32 = 1 << 30;
const MIN_SLOTS: u32 = 4096;

/// A particle, laid out as the engine lays its own out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Particle {
    /// A number it keeps while it lives, wherever its record lies: the engine has its list here, and ours has none.
    pub own: u32,
    pub head: [u32; 3],
    pub pos: V3,
    pub roll: f32,
    pub inh_decay: f32,
    pub inh_vel: V3,
    pub gap: u32,
    pub quat: Quat,
    pub frame: i32,
    pub frame_time: f32,
    pub splat_normal: V3,
    pub vel: V3,
    pub prev_pos: V3,
    pub splat: u8,
    pub pad: [u8; 3],
    pub age: f32,
}

/// What an emitter keeps from one step to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Kept {
    /// The transform the particles are expressed in, and the one they last were.
    pub pos: V3,
    pub orient: Quat,
    pub prev_pos: V3,
    pub prev_rot: Quat,
    /// The owner's as the step before left it.
    pub prev_world_pos: V3,
    pub prev_world_rot: Quat,
    pub bx: V3,
    pub by: V3,
    pub bz: V3,
    /// The part of a trail's way no particle was born on yet.
    pub leftover: V3,
    pub spawn_acc: f32,
    /// A burst's latch, or a bolt's seconds since it was last broken.
    pub mode_clock: f32,
    pub seeded: u8,
    pub birthing: u8,
    pub fast_steps: u8,
    pub bolt_last_delta: V3,
    pub bolt_last_pos: V3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Slot {
    pub index: i32,
    /// The part whose emitter this is, below 0 for a free slot, and the generation of that part.
    pub part: i32,
    pub part_gen: u32,
    pub kept: Kept,
    /// The texture it holds, and how long a burst has waited for it.
    pub tex: u32,
    pub tex_wait: f32,
    pub base: i32,
    pub cap: i32,
    pub live: i32,
    pub mode: i32,
    pub mover: i32,
    /// The frame it was last stepped or looked at.
    pub seen: i32,
    /// Squared distance to the camera, then the object and the order its model gives: what the drawing is sorted by.
    pub dist: f32,
    pub rng: u32,
    pub gob: u64,
    pub order: i16,
    pub opened: u8,
    pub chunk: u8,
    /// Whether an object of it is in the scene: C#'s.
    pub chunk_active: u8,
}

/// An emitter to step: what C# read for it this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Ask {
    pub part: i32,
    pub obj: u32,
    pub scene: u32,
    /// The generation of the part, by which its slot is found, and that of the object, by which its chance begins.
    pub part_gen: u32,
    pub owner_gen: u32,
    /// The texture C# took for it, for a slot that has none.
    pub tex: u32,
    /// The hash of its model's name, by which a blast spares its own smoke.
    pub model: u32,
    pub flags: i32,
    pub mode: i32,
    pub kind: i32,
    pub order: i16,
    pub chunk: u8,
    pub looped: u8,
    pub trail: u8,
    pub has_owner: u8,
    pub has_target: u8,
    pub faded: u8,
    pub detonate: u8,
    pub tex_pending: u8,
    /// The mist draws it, or the dust of a step does: its own particles are not.
    pub taken: u8,
    pub on_creature: u8,
    pub projectile: u8,
    pub cone_cap: f32,
    pub wind_strength: f32,
    pub wind_length: f32,
    pub birth_rate: f32,
    pub life: f32,
    pub velocity: f32,
    pub rand_vel: f32,
    pub spread: f32,
    pub spin: f32,
    pub gravity: f32,
    pub bounce: f32,
    pub combine_time: f32,
    pub drag: f32,
    pub pull: f32,
    pub bezier2: f32,
    pub bezier3: f32,
    pub dead_space: f32,
    pub spawn_x: f32,
    pub spawn_y: f32,
    pub blur_length: f32,
    pub bolt_delay: f32,
    pub bolt_radius: f32,
    pub zig_zag: f32,
    pub frame_start: f32,
    pub frame_end: f32,
    pub size_start: f32,
    pub scale: f32,
    pub part_scale: f32,
    pub world_pos: V3,
    pub world_rot: Quat,
    pub owner_pos: V3,
    pub owner_rot: Quat,
    pub target_pos: V3,
    pub target_rot: Quat,
    /// The colour of the wake a projectile leaves and of what a blast stirs up, and how much that glows.
    pub tint: V3,
    pub glow: f32,
}

/// What came of an [`Ask`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Answer {
    /// Its slot, below 0 when it got none.
    pub slot: i32,
    /// It stands still because its tile fades; it is a fountain without a rate.
    pub faded: u8,
    pub rate0: u8,
    /// What becomes of the wish to go off: 0 it stays as it is, 1 it is kept, 2 it is done.
    pub asked: u8,
    pub pad: u8,
}

impl Answer {
    const NONE: Self = Self { slot: -1, faded: 0, rate0: 0, asked: 0, pad: 0 };
}

/// A particle's way that the ground may cut. C# writes where it does.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Cast {
    pub ask: i32,
    pub rec: i32,
    pub scene: u32,
    pub was: V3,
    pub end: V3,
    pub point: V3,
    pub normal: V3,
    /// It is an object that flies.
    pub chunk: u8,
    pub hit: u8,
}

/// The way a projectile went, which leaves a wake.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Wake {
    pub was: V3,
    pub now: V3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Blast {
    pub ask: i32,
    pub obj: u32,
    pub model: u32,
    pub at: V3,
    pub strength: f32,
    pub length: f32,
    pub tint: V3,
    pub glow: f32,
    /// It flies, so it stirs no more than a gust.
    pub projectile: u8,
}

/// Counts, to which C# adds what it skips and which it sets to nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Tell {
    pub emitters: i32,
    pub particles: i32,
    pub born: i32,
    pub died: i32,
    pub no_target: i32,
    pub capped: i32,
    pub cap_peak: i32,
    pub cap_lost: i32,
    pub reclaimed: i32,
    pub full: i32,
    pub faded: i32,
    pub rate0: i32,
    pub held: i32,
    pub no_wind: i32,
    pub casts: i32,
    pub hits: i32,
    pub landed: i32,
    /// Slots that were found to say what cannot be, by [`Sim::sound`] or by C#.
    pub astray: i32,
    /// Emitters in view that were left empty for no reason of the above, those that throw objects, and those looked at whole that aim at
    /// something.
    pub idle: i32,
    pub chunks: i32,
    pub aimed: i32,
}

/// Where everything lies until the next call.
#[repr(C)]
pub struct View {
    pub slots: *mut Slot,
    pub index: *mut u32,
    pub records: *mut Particle,
    pub slot_of: *mut u32,
    pub chunk_obj: *mut u32,
    pub chunk_flags: *mut u8,
    pub drawn: *const DrawKey,
    pub casts: *mut Cast,
    pub wakes: *const Wake,
    /// Textures that were given back, objects of records that are gone, and the sizes the arena grew to.
    pub released: *const u32,
    pub freed: *const u32,
    pub grew: *const u32,
    pub answers: *const Answer,
    pub tell: *mut Tell,
    /// What the walk met, and what it wants done; and by object the id of the one that was thrown, which C# writes when it made one.
    pub seen: *mut Seen,
    pub pictures: *mut Picture,
    pub sources: *const Source,
    pub lines: *const Line,
    pub deeds: *const Deed,
    pub thrown: *mut u32,
    /// Everybody who was stepped since the frame began.
    pub asks: *const Ask,
    pub slots_n: i32,
    pub arena: i32,
    pub chunk_n: i32,
    pub drawn_n: i32,
    pub casts_n: i32,
    pub wakes_n: i32,
    pub released_n: i32,
    pub freed_n: i32,
    pub grew_n: i32,
    pub answers_n: i32,
    pub pictures_n: i32,
    pub sources_n: i32,
    pub lines_n: i32,
    pub deeds_n: i32,
    pub asks_n: i32,
    /// Of the arena how much was ever given out, and in how many pieces what came back lies.
    pub top: i32,
    pub free_n: i32,
    /// Slots that somebody has. While there is none, and nobody is filed as an emitter either, a walk would find nothing to do.
    pub held_n: i32,
    pub blast: Blast,
}

/// A frame's own terms.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    pub frame: i32,
    pub dt: f32,
    /// Whether time goes on, and whether the scene lets its emitters move.
    pub steps: bool,
    pub animates: bool,
    /// The first call of a view, and the last one, which sorts and lets one forgotten slot go.
    pub first: bool,
    pub last: bool,
    /// The call goes on with the asks of the last one, which came back before it was done.
    pub again: bool,
    pub has_eye: bool,
    pub eye: V3,
    pub wind: Option<Wind<'a>>,
    /// Whether blasts push particles, how strongly they do anything, and how strongly they do that.
    pub stirs: bool,
    pub strength: f32,
    pub gain: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Wind<'a> {
    pub field_a: &'a [f32],
    pub field_b: &'a [f32],
    pub t: f32,
    pub base: V3,
    pub max_yaw: f32,
    pub max_pitch: f32,
    pub sources: &'a [WindSourceRec],
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    /// The ask that comes next.
    Ask(usize),
    /// The air has been stirred for this one: it bursts now.
    Burst(usize),
    /// The casts have been answered.
    Landing,
}

pub struct Sim {
    pool: EmitterPool,
    slots: Vec<Slot>,
    held: i32,
    index: Vec<u32>,
    records: Vec<Particle>,
    /// By record the object of a chunk and what C# knows of it; as long as the arena once a chunk was born.
    chunk_obj: Vec<u32>,
    chunk_flags: Vec<u8>,
    drawn: Vec<DrawKey>,
    casts: Vec<Cast>,
    wakes: Vec<Wake>,
    released: Vec<u32>,
    freed: Vec<u32>,
    grew: Vec<u32>,
    answers: Vec<Answer>,
    tell: Tell,
    blast: Blast,
    at: At,
    walk: walk::Walk,
}

/// A record whose particle was born since C# last looked.
pub const CHUNK_BORN: u8 = 2;

/// Whether `v` has memory for `to` of them.
fn roomy<T>(v: &mut Vec<T>, to: usize) -> bool {
    v.try_reserve_exact(to.saturating_sub(v.len())).is_ok()
}

/// The entries of a block that [`Sim::sound`] looks at.
const LOOKED_AT: usize = 256;
/// The most particles an emitter is given room for before it has them. One that comes to have more is given twice the room each time.
const AT_REST: i32 = 4096;
/// The most links a bolt has. They are all there from its first frame, so that a bolt has its room at once, however absurd its rate.
const MOST_LINKS: i32 = 65_536;

impl Sim {
    pub fn new(max_emitters: usize, max_parts: usize, max_objects: usize) -> Self {
        Self {
            pool: new_emitter_pool(max_emitters, max_parts, MIN_SLOTS, MAX_SLOTS as u32),
            slots: Vec::new(), held: 0, index: Vec::new(), records: Vec::new(), chunk_obj: Vec::new(), chunk_flags: Vec::new(), drawn: Vec::new(),
            casts: Vec::new(), wakes: Vec::new(), released: Vec::new(), freed: Vec::new(), grew: Vec::new(), answers: Vec::new(),
            tell: Tell::default(), blast: Blast::default(), at: At::Ask(0), walk: walk::Walk::new(max_parts, max_objects),
        }
    }

    pub fn view(&mut self) -> View {
        View {
            slots: self.slots.as_mut_ptr(), index: self.index.as_mut_ptr(), records: self.records.as_mut_ptr(), slot_of: self.pool.slot_of_part.as_mut_ptr(),
            chunk_obj: self.chunk_obj.as_mut_ptr(), chunk_flags: self.chunk_flags.as_mut_ptr(), drawn: self.drawn.as_ptr(), casts: self.casts.as_mut_ptr(),
            wakes: self.wakes.as_ptr(), released: self.released.as_ptr(), freed: self.freed.as_ptr(), grew: self.grew.as_ptr(),
            answers: self.answers.as_ptr(), tell: &raw mut self.tell,
            seen: &raw mut self.walk.seen, pictures: self.walk.pictures.as_mut_ptr(), sources: self.walk.sources.as_ptr(), lines: self.walk.lines.as_ptr(),
            deeds: self.walk.deeds.as_ptr(), thrown: self.walk.thrown.lent(), asks: self.walk.asks.as_ptr(),
            slots_n: self.pool.tab_n as i32, arena: self.index.len() as i32, chunk_n: self.chunk_obj.len() as i32, drawn_n: self.drawn.len() as i32,
            casts_n: self.casts.len() as i32, wakes_n: self.wakes.len() as i32, released_n: self.released.len() as i32, freed_n: self.freed.len() as i32,
            grew_n: self.grew.len() as i32, answers_n: self.answers.len() as i32,
            pictures_n: self.walk.pictures.len() as i32, sources_n: self.walk.sources.len() as i32, lines_n: self.walk.lines.len() as i32,
            deeds_n: self.walk.deeds.len() as i32, asks_n: self.walk.asks.len() as i32, top: self.pool.slot_top as i32, free_n: self.pool.free_count() as i32, held_n: self.held, blast: self.blast,
        }
    }

    /// C# has done what the lists of the last call asked for.
    pub fn heard(&mut self) {
        self.released.clear();
        self.freed.clear();
        self.grew.clear();
        self.wakes.clear();
        self.walk.heard();
    }

    /// What was said of the emitters so far.
    pub fn say(&mut self) -> &mut Say {
        &mut self.walk.say
    }

    pub fn tell(&self) -> &Tell {
        &self.tell
    }

    /// The frame that is stepped now, by which slots are stamped.
    pub fn begin(&mut self, frame: i32) {
        self.pool.frame = frame;
    }

    // ---- slots ----

    /// What the tenant of a slot held outside of it goes back.
    fn vacate(&mut self, s: usize) {
        let slot = self.slots[s];
        if slot.cap > 0 {
            let (from, to) = (slot.base as usize, (slot.base + slot.cap) as usize);
            if slot.chunk != 0 {
                self.free_chunks(from, to);
            }
            self.index[from..to].fill(0);
        }
        if slot.tex != 0 {
            self.released.push(slot.tex);
        }
        self.held -= i32::from(slot.part >= 0);
        self.slots[s] = Slot { index: s as i32, part: -1, seen: self.pool.frame, ..Slot::default() };
    }

    /// The objects of the records at `[from, to)` of the index go.
    fn free_chunks(&mut self, from: usize, to: usize) {
        for k in from..to.min(self.index.len()) {
            let Some(r) = (self.index[k] as usize).checked_sub(1) else { continue };
            if r < self.chunk_obj.len() && self.chunk_obj[r] != 0 {
                self.freed.push(self.chunk_obj[r]);
                self.chunk_obj[r] = 0;
                self.chunk_flags[r] = 0;
            }
        }
    }

    /// The slot of `part`, a fresh one when it has none or a former tenant's of the part has it. None when there is no room.
    pub fn find(&mut self, part: i32, part_gen: u32, owner_gen: u32) -> Option<usize> {
        if part < 0 {
            return None;
        }
        if self.pool.tab_n == self.pool.max_emitters {
            // whoever was not seen for longest goes, and C# may have seen them
            for s in 0..self.pool.tab_n {
                self.pool.slots[s].seen = self.slots[s].seen;
            }
        }
        let found = self.pool.find_db(part, part_gen);
        let s = usize::try_from(found.slot).ok().filter(|_| found.action != FIND_FULL)?;
        if self.slots.len() <= s {
            self.slots.resize(self.pool.slots.len().max(s + 1), Slot { part: -1, ..Slot::default() });
        }
        if found.action == FIND_HIT {
            return Some(s);
        }
        self.tell.reclaimed += i32::from(found.action == FIND_RECLAIMED);
        self.vacate(s);
        self.held += 1;
        let slot = &mut self.slots[s];
        slot.part = part;
        slot.part_gen = part_gen;
        slot.rng = emit_rng_mix((part as u32).wrapping_mul(0x9e37_79b9).wrapping_add(owner_gen).wrapping_add(1));
        Some(s)
    }

    /// Slot `s` is nobody's.
    pub fn reset_slot(&mut self, s: usize) {
        self.vacate(s);
        self.pool.reset_slot(s);
    }

    /// Everything the model says once and for all, and a block for what lives at rest.
    pub fn open<M: Maths>(&mut self, s: usize, ask: &Ask) -> bool {
        let slot = &mut self.slots[s];
        slot.opened = 1;
        slot.gob = u64::from(ask.obj);
        slot.order = ask.order;
        slot.mode = ask.mode;
        slot.mover = emit_select_mover(ask.flags);
        slot.chunk = ask.chunk;
        let kept = Kept { pos: ask.world_pos, prev_pos: ask.world_pos, ..Kept::default() };
        self.grow::<M>(s, ask, &kept, 0.0)
    }

    /// Part `part` died.
    pub fn forget_part(&mut self, part: i32) {
        if let Ok(s) = usize::try_from(self.pool.forget_part(part)) {
            self.vacate(s);
        }
    }

    /// The part of row `part` is gone, and what was known of it by row.
    pub fn part_died(&mut self, part: usize) {
        self.walk.forget(part);
        self.forget_part(part as i32);
    }

    /// Nobody has a slot any more, and nobody sleeps.
    pub fn reset_all(&mut self) {
        self.walk.reset();
        for r in 0..self.chunk_obj.len() {
            if self.chunk_obj[r] != 0 {
                self.freed.push(self.chunk_obj[r]);
                self.chunk_obj[r] = 0;
                self.chunk_flags[r] = 0;
            }
        }
        self.index.fill(0);
        for s in 0..self.pool.tab_n {
            self.slots[s].cap = 0;
            self.vacate(s);
        }
        self.pool.reset_all();
        self.drawn.clear();
        self.casts.clear();
        self.at = At::Ask(0);
    }

    /// Nobody has a slot, and the arena is as small as it was at first.
    pub fn begin_anew(&mut self) {
        self.reset_all();
        self.index.clear();
        self.records.clear();
        self.chunk_obj.clear();
        self.chunk_flags.clear();
        self.pool.sync_arena_cap(0);
    }

    /// Whether what slot `s` says of itself, its block and its part can be.
    pub fn sound(&self, s: usize) -> bool {
        let (a, b) = (&self.slots[s], &self.pool.slots[s]);
        if a.part < 0 {
            return b.part < 0 && (a.cap, a.live, a.tex) == (0, 0, 0);
        }
        let (Ok(from), Ok(n)) = (usize::try_from(a.base), usize::try_from(a.cap)) else { return false };
        // a block's entries are its own records in some order, which their sum says well enough
        let own = |k: &u32| (*k as usize).checked_sub(from + 1).is_some_and(|k| k < n);
        (a.part, a.part_gen, a.base as u32, a.cap as u32) == (b.part, b.slot_gen, b.base, b.cap)
            && self.pool.slot_of_part.get(a.part as usize) == Some(&(s as u32 + 1))
            && (0..=a.cap).contains(&a.live)
            && self.index.get(from..from + n).is_some_and(|block| {
                block[..n.min(LOOKED_AT)].iter().all(own) && (n > LOOKED_AT || block.iter().map(|&k| k as usize - 1 - from).sum::<usize>() == n * n.saturating_sub(1) / 2)
            })
    }

    /// One slot at most that nothing has looked at for a while.
    fn reclaim(&mut self) {
        if self.pool.tab_n > 0 && self.pool.frame >= 0 {
            let s = self.pool.frame as usize % self.pool.tab_n;
            self.tell.astray += i32::from(!self.sound(s));
            // a slot that rests is looked at by C# alone
            self.pool.slots[s].seen = self.slots[s].seen;
        }
        if let Ok(s) = usize::try_from(self.pool.reclaim_one()) {
            self.vacate(s);
        }
    }

    // ---- blocks ----

    /// The arena is as large as the pool now says. False when there is no memory for it.
    fn arena(&mut self, status: u8) -> bool {
        if status != RESERVE_GREW {
            return true;
        }
        let cap = self.pool.arena_cap as usize;
        // both or neither: an entry of the index is a record
        if !roomy(&mut self.records, cap) || !roomy(&mut self.index, cap) {
            self.records.shrink_to_fit();
            return false;
        }
        self.records.resize(cap.max(self.records.len()), Particle::default());
        self.index.resize(cap.max(self.index.len()), 0);
        self.grew.push(cap as u32);
        true
    }

    /// How many particles a slot may have to hold in this step: those that live at rest, and the most that can be born in it.
    fn want<M: Maths>(slot: &Slot, ask: &Ask, kept: &Kept, dt: f32) -> i32 {
        let rate = ask.birth_rate;
        let want = emit_want_f32(slot.mode, rate, ask.life, dt);
        // rate times life is what there is once the first of them die, which of a life of hours is never seen
        let want = want.min(if slot.mode == mode::LIGHTNING { MOST_LINKS } else { AT_REST });
        let births = if slot.mode == mode::FOUNTAIN && rate > 0.0 {
            if ask.trail != 0 {
                1 + whole(rate * len::<M>(add(sub(kept.pos, kept.prev_pos), kept.leftover)))
            } else {
                whole((kept.spawn_acc + dt) * rate)
            }
        } else if slot.mode == mode::EXPLOSION && ask.detonate != 0 && rate > 0.0 {
            whole(rate)
        } else {
            return want;
        };
        want.max(MAX_SLOTS.min(slot.live.saturating_add(births)))
    }

    /// Slot `s` has a block for what it may have to hold. One that has not keeps what it had, and is not stepped; one whose arena could not
    /// be had is nobody's from then on.
    fn grow<M: Maths>(&mut self, s: usize, ask: &Ask, kept: &Kept, dt: f32) -> bool {
        let had = self.slots[s];
        let want = Self::want::<M>(&had, ask, kept, dt);
        self.tell.cap_peak = self.tell.cap_peak.max(want);
        if had.cap > 0 && want <= had.cap {
            return true;
        }
        self.pool.set_live(s, had.live as u32);
        let got = self.pool.grow_slot(s, want);
        self.tell.capped += i32::from(got.capped != 0);
        if got.status == RESERVE_FAIL {
            return false;
        }
        if got.status == RESERVE_OK && got.new_cap as i32 == had.cap && got.new_base as i32 == had.base {
            return true;
        }
        if !self.arena(got.status) {
            self.reset_slot(s);
            self.pool.sync_arena_cap(self.index.len() as u32);
            return false;
        }
        let (to, cap, from) = (got.new_base as usize, got.new_cap as usize, had.base as usize);
        for k in to..to + cap {
            self.index[k] = k as u32 + 1;
        }
        for i in 0..had.live as usize {
            self.records[to + i] = self.records[self.index[from + i] as usize - 1];
        }
        if had.cap > 0 {
            let end = from + had.cap as usize;
            if had.chunk != 0 {
                self.move_chunks(from, had.live as usize, to);
                self.free_chunks(from + had.live as usize, end);
            }
            self.index[from..end].fill(0);
        }
        let slot = &mut self.slots[s];
        (slot.base, slot.cap) = (got.new_base as i32, got.new_cap as i32);
        true
    }

    /// The objects of the first `n` records of a block go with their particles to the block at `to`.
    fn move_chunks(&mut self, from: usize, n: usize, to: usize) {
        self.chunk_table();
        for i in 0..n {
            let (a, b) = (self.index[from + i] as usize - 1, self.index[to + i] as usize - 1);
            if a.max(b) < self.chunk_obj.len() {
                self.chunk_obj[b] = core::mem::take(&mut self.chunk_obj[a]);
                self.chunk_flags[b] = core::mem::take(&mut self.chunk_flags[a]);
            }
        }
    }

    /// There is a place for the object of every record.
    fn chunk_table(&mut self) {
        let n = self.index.len();
        if self.chunk_obj.len() < n && roomy(&mut self.chunk_flags, n) && roomy(&mut self.chunk_obj, n) {
            self.chunk_flags.resize(n, 0);
            self.chunk_obj.resize(n, 0);
        }
    }
}

/// So many whole ones, as many as there may ever be of what is endless or no number.
fn whole(x: f32) -> i32 {
    if x.is_finite() { (x as i32).clamp(0, MAX_SLOTS) } else { MAX_SLOTS }
}
