//! **What follows of a step**: the textures of those that have something to draw, the objects that others throw, and what is said of each.
//!
//! An object that is thrown is an object of the scene, which C# makes, moves and takes away: it is told of it as a list of [`Deed`]s.

use super::say::{Held, Line, line, verdict};
use super::vec3::{V3, ZERO};
use super::walk::{Look, Walk};
use super::world::World;
use super::{Ask, CHUNK_BORN, Maths, Sim, Slot, mode};

/// An emitter that needs the texture its node names, which C# takes and writes here.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Picture {
    pub part: i32,
    pub tex: u32,
    /// Rust's: whose it is.
    pub of: i32,
}

pub mod deed {
    /// Object `obj` is in no scene any more.
    pub const TAKE_OUT: u8 = 0;
    /// Record `rec` of slot `slot` has no object: one is made.
    pub const MAKE: u8 = 1;
    /// Object `obj` begins anew in the scene, or is only put into it.
    pub const BEGIN: u8 = 2;
    pub const PUT_IN: u8 = 3;
    pub const MOVE: u8 = 4;
}

/// Something to do about an object that is thrown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Deed {
    pub what: u8,
    /// Whether it turns with its particle, by `roll` about `axis`.
    pub turns: u8,
    /// Whether one that is made begins as others do.
    pub begins: u8,
    pub pad: u8,
    pub slot: i32,
    pub part: i32,
    pub rec: i32,
    pub obj: u32,
    pub scene: u32,
    pub scale: f32,
    pub roll: f32,
    pub at: V3,
    pub axis: V3,
}

/// The object of a record is in the scene.
pub const CHUNK_IN_SCENE: u8 = 1;

impl Sim {
    /// Those that wait for a texture before their step have what C# took for them.
    pub(super) fn hang(&mut self, w: &World) {
        for p in core::mem::take(&mut self.walk.pictures) {
            let Some(a) = self.walk.asks.get_mut(p.of as usize >> 1) else { continue };
            a.tex = p.tex;
            a.tex_pending = u8::from(p.of & 1 != 0 && w.tex_loading(p.tex) && w.drawable(p.tex) == 0);
        }
    }

    /// Those that have something to draw and no texture yet want theirs.
    pub(super) fn want_pictures(&mut self, w: &World) {
        for (a, r) in self.walk.asks[self.walk.from..].iter().zip(&self.answers) {
            let Some(s) = usize::try_from(r.slot).ok().map(|s| &self.slots[s]) else { continue };
            if s.chunk == 0 && s.live > 0 && s.tex == 0 && w.glance(a.part as usize, a.obj).is_some_and(|p| p.node.pictured != 0) {
                self.walk.pictures.push(Picture { part: a.part, tex: 0, of: r.slot });
            }
        }
    }

    /// Everybody who was stepped, in the order of the walk, and between them the lines that waited.
    pub(super) fn follow<M: Maths>(&mut self, f: &Look, w: &World) {
        for p in core::mem::take(&mut self.walk.pictures) {
            if let Some(s) = self.slots.get_mut(p.of as usize) {
                s.tex = p.tex;
            }
        }
        let held = core::mem::take(&mut self.walk.held);
        let mut waits = held.iter().peekable();
        // each was thought of when the one before it had been said, and nobody after that one was stepped
        let mut room = self.walk.say.room();
        let mut before = |g: &mut Walk, k: usize| {
            while let Some(h) = waits.next_if(|h: &&Held| h.at <= k) {
                g.speak(h, room);
                room = g.say.room();
            }
        };
        let from = self.walk.from;
        for k in from..self.walk.asks.len() {
            before(&mut self.walk, k);
            self.after(f, w, k, k - from);
        }
        before(&mut self.walk, usize::MAX);
        // nobody waits any more, and the memory is used again
        let mut held = held;
        held.clear();
        self.walk.held = held;
        (self.walk.from, self.walk.throwers) = (self.walk.asks.len(), 0);
    }

    fn after(&mut self, f: &Look, w: &World, k: usize, answer: usize) {
        let (Ask { part: row, obj, scene, spin, scale, world_pos, .. }, r) = (self.walk.asks[k], self.answers[answer]);
        let part = row as usize;
        // a wish that waits for the texture is kept, which also keeps the emitter awake
        if r.asked != 0 {
            w.ask_again(part, r.asked == 1);
        }
        let Ok(s) = usize::try_from(r.slot) else { return };
        let Slot { chunk, live, tex, .. } = self.slots[s];
        if chunk != 0 {
            self.throw(w, s, scene, spin != 0.0, scale);
            self.tell.chunks += 1;
            return;
        }
        let numbers = || Walk::numbers(w, part, obj, world_pos);
        if live <= 0 {
            let v = if r.faded != 0 { verdict::FADED } else if r.rate0 != 0 { verdict::RATE0 } else { verdict::EMPTY };
            self.walk.census_after(w, part, v, numbers);
            self.tell.idle += i32::from(f.frame.steps && f.frame.animates && r.faded == 0 && r.rate0 == 0);
            return;
        }
        // one whose texture is not there is not drawn, so it lives only once that is
        let drawn = w.drawable(tex) != 0;
        self.walk.census_after(w, part, if drawn { verdict::LIVE } else { verdict::NO_TEXTURE }, numbers);
        if !drawn && (tex == 0 || w.tex_failed(tex)) {
            self.walk.lines.push(Line { what: line::PLAIN, part: row, obj, tex, ..Line::default() });
        }
    }

    /// Every particle of slot `s` that lives has an object in `scene`, where it is; those of the dead are taken out of it.
    pub fn throw(&mut self, w: &World, s: usize, scene: u32, spins: bool, scale: f32) {
        let Some(&slot) = self.slots.get(s) else { return };
        if slot.cap <= 0 || slot.live == 0 && slot.chunk_active == 0 {
            return;
        }
        let begins = u8::from(slot.mode != mode::SINGLE);
        let mut any = false;
        for i in 0..slot.cap {
            let Some(r) = (self.index[(slot.base + i) as usize] as usize).checked_sub(1).filter(|&r| r < self.chunk_obj.len()) else { continue };
            let (obj, had) = (self.chunk_obj[r], self.chunk_flags[r]);
            let lives = w.lives(obj);
            let p = &self.records[r];
            let about = Deed { slot: s as i32, part: slot.part, rec: r as i32, obj, scene, scale, begins, ..Deed::default() };
            if i >= slot.live {
                if lives && had & CHUNK_IN_SCENE != 0 {
                    self.walk.deeds.push(Deed { what: deed::TAKE_OUT, ..about });
                }
                if !lives {
                    self.chunk_obj[r] = 0;
                }
                self.chunk_flags[r] = 0;
                continue;
            }
            let turns = spins && p.splat == 0;
            let there = Deed { turns: u8::from(turns), at: p.pos, roll: p.roll, axis: if turns { p.splat_normal } else { ZERO }, ..about };
            if !lives {
                self.walk.deeds.push(Deed { what: deed::MAKE, ..there });
                continue;
            }
            let in_scene = had & CHUNK_IN_SCENE != 0;
            if !in_scene || had & CHUNK_BORN != 0 {
                if begins != 0 {
                    self.walk.deeds.push(Deed { what: deed::BEGIN, ..about });
                } else if !in_scene {
                    self.walk.deeds.push(Deed { what: deed::PUT_IN, ..about });
                }
                self.chunk_flags[r] = CHUNK_IN_SCENE;
            }
            any = true;
            self.walk.deeds.push(Deed { what: deed::MOVE, ..there });
        }
        self.slots[s].chunk_active = u8::from(any);
    }
}
