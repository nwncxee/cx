//! What a track has at a time.

use alloc::vec::Vec;

use super::Maths;
use super::curve::{Bend, Turn, bends, segment, turn_at, turns};
use super::tracks::Track;
use crate::alloy::db::anim::{anim_bezier_f32, anim_controller_holds};
use crate::alloy::db::transforms::{Quat, V3};
use crate::alloy::db::anim::CTL_ORIENTATION;
use crate::alloy::sims::anim_behavior::{SlerpWay, anim_key_sample};
use crate::alloy::sims::types::QuatWxyz;

/// The tracks of an animation with their keys: `floats` has the times of each and its values behind them.
#[derive(Default)]
pub struct Keys {
    pub tracks: Vec<Track>,
    pub floats: Vec<f32>,
    /// The curves of the tracks that were asked for one, by [`Track::curve`].
    pub bends: Vec<Bend>,
    pub turns: Vec<Turn>,
    /// Between which two keys of a turn it goes how, by [`Track::straight`], for those that go straight.
    pub ways: Vec<SlerpWay>,
}

/// Where a time falls among the keys.
enum At {
    /// On the first or before it, or after the last: that key's values begin there.
    Key(usize),
    /// So far on the way from the key whose values begin there to the next.
    Between(usize, f32),
}

/// [`Track::curve`] and [`Track::straight`] of a track that has none yet.
pub const UNASKED: u32 = u32::MAX;

impl Keys {
    /// What they take with every curve that may be asked for.
    pub fn bytes(&self) -> usize {
        size_of_val(&*self.tracks) + size_of_val(&*self.floats) + self.on_curves(3) * size_of::<Bend>() + self.on_curves(4) * size_of::<Turn>() + self.on_ways() * size_of::<SlerpWay>()
    }

    /// What they take now.
    #[cfg(test)]
    pub fn takes(&self) -> usize {
        size_of_val(&*self.tracks) + size_of_val(&*self.floats) + self.bends.capacity() * size_of::<Bend>() + self.turns.capacity() * size_of::<Turn>() + self.ways.capacity() * size_of::<SlerpWay>()
    }

    fn times(&self, c: &Track) -> &[f32] {
        &self.floats[c.at as usize..][..c.n as usize]
    }

    fn values(&self, c: &Track) -> &[f32] {
        &self.floats[c.at as usize + c.n as usize..][..c.values as usize]
    }

    #[inline(always)]
    fn find(times: &[f32], stride: usize, t: f32) -> At {
        let key = anim_key_sample(times, t);
        match key.idx as usize {
            0 => At::Key(0),
            k if k >= times.len() => At::Key((times.len() - 1) * stride),
            k => At::Between((k - 1) * stride, key.alpha),
        }
    }

    /// Whether a track of more than one key is `wide` enough and has all the values it says.
    #[inline(always)]
    fn holds(c: &Track, wide: usize) -> bool {
        anim_controller_holds(c.n as usize, c.columns as usize, c.bezier != 0, c.values as usize, wide)
    }

    /// The number of track `k` at `t`.
    pub fn number(&self, k: usize, t: f32, beziers: &mut i32) -> f32 {
        let c = &self.tracks[k];
        let (times, v) = (self.times(c), self.values(c));
        if times.is_empty() || v.is_empty() {
            return 0.0;
        }
        if times.len() == 1 {
            return v[0];
        }
        if !Self::holds(c, 1) {
            return 0.0;
        }
        let (st, cols) = (c.stride(), c.columns as usize);
        match Self::find(times, st, t) {
            At::Key(k) => v[k],
            At::Between(k, a) if c.bezier != 0 => {
                *beziers += 1;
                anim_bezier_f32(v[k], v[k + 2 * cols], v[k + st], v[k + st + cols], a)
            }
            // two equal keys are that key: the blend can miss it by a rounding step, and a light that is never quite the same from one frame
            // to the next looks as if it changed
            At::Between(k, a) => if v[k] == v[k + st] { v[k] } else { (1.0 - a) * v[k] + a * v[k + st] },
        }
    }

    /// The three numbers of track `k` at `t`, on the curve through its keys when `curved`.
    pub fn vector(&mut self, k: usize, t: f32, curved: bool, beziers: &mut i32) -> V3 {
        let c = self.tracks[k];
        let v3 = |v: &[f32], k: usize| [v[k], v[k + 1], v[k + 2]];
        if c.n == 0 || c.values < 3 {
            return [0.0; 3];
        }
        if c.n == 1 {
            return v3(self.values(&c), 0);
        }
        if !Self::holds(&c, 3) {
            return [0.0; 3];
        }
        let st = c.stride();
        if curved && c.curves(3) {
            let first = self.bent(k);
            let (times, last) = (self.times(&c), c.n as usize - 1);
            if !(t > times[0]) {
                return v3(self.values(&c), 0);
            }
            if t > times[last] {
                return v3(self.values(&c), last * 3);
            }
            let a = segment(times, t);
            let h = times[a + 1] - times[a];
            if h > 0.0 {
                return self.bends[first + a].at((t - times[a]) / h, h);
            }
        }
        let v = self.values(&c);
        match Self::find(self.times(&c), st, t) {
            At::Key(k) => v3(v, k),
            At::Between(k, a) if c.bezier != 0 => {
                *beziers += 3;
                // a key is its values, how it is entered and how it is left
                let (o, j, m) = (k + 2 * c.columns as usize, k + st, k + st + c.columns as usize);
                core::array::from_fn(|i| anim_bezier_f32(v[k + i], v[o + i], v[j + i], v[m + i], a))
            }
            At::Between(k, a) => {
                let (from, to) = (v3(v, k), v3(v, k + st));
                if from == to { from } else { core::array::from_fn(|i| from[i] * (1.0 - a) + to[i] * a) }
            }
        }
    }

    /// The turn of track `k` at `t`, on the curve through its keys when `curved`. There is no Bezier form of one.
    pub fn turn<M: Maths>(&mut self, k: usize, t: f32, curved: bool) -> Quat {
        const STILL: Quat = [0.0, 0.0, 0.0, 1.0];
        let c = self.tracks[k];
        let v4 = |v: &[f32], k: usize| [v[k], v[k + 1], v[k + 2], v[k + 3]];
        if c.n == 0 || c.values < 4 {
            return STILL;
        }
        if c.n == 1 {
            return v4(self.values(&c), 0);
        }
        if !Self::holds(&c, 4) {
            return STILL;
        }
        let st = c.stride();
        if curved && c.curves(4) {
            let first = self.turned(k);
            let (times, keys) = self.floats[c.at as usize..].split_at(c.n as usize);
            let last = times.len() - 1;
            if !(t > times[0]) {
                return v4(keys, 0);
            }
            if t > times[last] {
                return v4(keys, last * 4);
            }
            let a = segment(times, t);
            if times[a + 1] - times[a] > 0.0 {
                return turn_at::<M>(times, keys, a, &mut self.turns[first..], t);
            }
        }
        let at = Self::find(self.times(&c), st, t);
        let first = if matches!(at, At::Between(..)) { self.straight(k) } else { 0 };
        let v = &self.floats[c.at as usize + c.n as usize..][..c.values as usize];
        match at {
            At::Key(k) => v4(v, k),
            At::Between(k, a) => {
                let q = |k: usize| QuatWxyz { w: v[k + 3], x: v[k], y: v[k + 1], z: v[k + 2] };
                let (from, to) = (q(k), q(k + st));
                let way = &mut self.ways[first + k / st];
                if *way == SlerpWay::UNMADE {
                    *way = SlerpWay::of(from, to);
                }
                let r = way.at(from, to, a);
                [r.x, r.y, r.z, r.w]
            }
        }
    }

    /// The keys of all tracks of `wide` numbers that a curve goes through.
    fn on_curves(&self, wide: i32) -> usize {
        self.tracks.iter().filter(|t| t.curves(wide)).map(|t| t.n as usize).sum()
    }

    fn on_ways(&self) -> usize {
        self.tracks.iter().filter(|t| t.goes_straight()).map(|t| t.n as usize).sum()
    }

    /// Where the ways of track `k` begin, which are made one by one.
    #[inline(always)]
    fn straight(&mut self, k: usize) -> usize {
        match self.tracks[k].straight {
            UNASKED => self.makes_room(k),
            first => first as usize,
        }
    }

    #[inline(never)]
    fn makes_room(&mut self, k: usize) -> usize {
        if self.ways.capacity() == 0 {
            self.ways.reserve_exact(self.on_ways());
        }
        let first = self.ways.len();
        self.ways.resize(first + self.tracks[k].n as usize, SlerpWay::UNMADE);
        self.tracks[k].straight = first as u32;
        first
    }

    /// Where the curve of track `k` begins, which is made when it is first asked for.
    fn bent(&mut self, k: usize) -> usize {
        let c = self.tracks[k];
        if c.curve != UNASKED {
            return c.curve as usize;
        }
        if self.bends.capacity() == 0 {
            self.bends.reserve_exact(self.on_curves(3));
        }
        let first = self.bends.len();
        let (at, n) = (c.at as usize, c.n as usize);
        bends(&self.floats[at..at + n], &self.floats[at + n..], &mut self.bends);
        self.tracks[k].curve = first as u32;
        first
    }

    /// As [`Self::bent`], of a turn, whose ways are made one by one.
    fn turned(&mut self, k: usize) -> usize {
        let c = self.tracks[k];
        if c.curve != UNASKED {
            return c.curve as usize;
        }
        if self.turns.capacity() == 0 {
            self.turns.reserve_exact(self.on_curves(4));
        }
        let first = self.turns.len();
        let at = c.at as usize + c.n as usize;
        turns(&self.floats[at..at + 4 * c.n as usize], &mut self.turns);
        self.tracks[k].curve = first as u32;
        first
    }
}

impl Track {
    /// How far it is from one key's values to the next: a Bezier key has three rows.
    #[inline(always)]
    pub fn stride(&self) -> usize {
        self.columns as usize * if self.bezier != 0 { 3 } else { 1 }
    }

    /// Whether a curve goes through its keys, of `wide` numbers each.
    #[inline(always)]
    fn curves(&self, wide: i32) -> bool {
        self.bezier == 0 && self.n >= 3 && self.columns == wide
    }

    /// Whether it may be a turn that is blended from key to key.
    #[inline(always)]
    fn goes_straight(&self) -> bool {
        self.kind == CTL_ORIENTATION && self.n >= 2 && self.columns >= 4
    }
}
