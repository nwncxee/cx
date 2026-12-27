//! What a hit that drew blood leaves on the weapon that struck. It lies there wet, dries dark, and is gone when a stain of
//! that fluid would be; water washes it off.

use alloc::vec::Vec;

use super::table::FluidRow;

/// Weapons that carry something at once; past it the first is clean.
const CARRY_MAX: usize = 256;
/// How long it stays wet, s, and how much faster water takes it off than the air dries it.
const WET: f32 = 45.0;
const WASHES: f32 = 60.0;
/// The share of its life after which it starts to go.
const HOLDS: f32 = 0.5;
/// The most of itself a weapon is ever covered.
const MOST: f32 = 0.8;
/// A word with this bit speaks of what lies on a weapon and not of the water on a creature.
pub const BLOOD: u32 = 1 << 31;

struct Blade {
    object: u32,
    colour: [f32; 3],
    /// 0..1, and how long such a stain lasts, s.
    much: f32,
    lasts: f32,
    age: f32,
    /// Since the last hit, s: a fresh one makes all of it wet.
    since: f32,
}

/// The weapons that carry something.
#[derive(Default)]
pub struct Blades(Vec<Blade>);

impl Blades {
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// `object` struck something that bled `liters` of `row`.
    pub fn smear(&mut self, object: u32, row: &FluidRow, liters: f32) {
        if object == 0 || !(liters > 0.0) {
            return;
        }
        let more = (0.16 + liters * 1.2).min(0.4);
        let lasts = if row.dry > 0.0 { row.dry.clamp(60.0, 900.0) } else { 900.0 };
        let had = self.0.iter().position(|b| b.object == object).map(|i| self.0.remove(i));
        // it covers what is still bare, and some of that never is
        let much = had.map_or(0.0, |b| b.left());
        let much = much + more * (1.0 - much / MOST).max(0.0);
        if self.0.len() >= CARRY_MAX {
            self.0.remove(0);
        }
        self.0.push(Blade { object, colour: row.colour, much, lasts, age: 0.0, since: 0.0 });
    }

    /// The weapon is gone.
    pub fn gone(&mut self, object: u32) {
        self.0.retain(|b| b.object != object);
    }

    /// `dt` seconds passed.
    pub fn pass(&mut self, dt: f32) {
        for b in &mut self.0 {
            (b.age, b.since) = (b.age + dt, b.since + dt);
        }
        self.0.retain(|b| b.left() > 0.0);
    }

    /// The `i`th weapon was under water for `dt` seconds.
    pub fn wash(&mut self, i: usize, dt: f32) {
        if let Some(b) = self.0.get_mut(i) {
            b.age += dt * WASHES;
        }
    }

    /// The `i`th weapon and its word: [`BLOOD`], and in bits 4..24 how much (5), how wet (5) and the colour (4, 3, 3).
    pub fn word(&self, i: usize) -> Option<(u32, u32)> {
        let b = self.0.get(i)?;
        let bits = |v: f32, most: u32| (v.clamp(0.0, 1.0) * most as f32 + 0.5) as u32;
        let c = b.colour;
        let word = bits(b.left(), 31).max(1) | bits(1.0 - b.since / WET, 31) << 5 | bits(c[0], 15) << 10 | bits(c[1], 7) << 14 | bits(c[2], 7) << 17;
        Some((b.object, BLOOD | word << 4))
    }
}

impl Blade {
    fn left(&self) -> f32 {
        let gone = (self.age / self.lasts - HOLDS) / (1.0 - HOLDS);
        self.much * (1.0 - gone.clamp(0.0, 1.0))
    }
}
