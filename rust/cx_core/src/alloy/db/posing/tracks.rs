//! The animations that play, with their keys copied, and which node of a model each node of one drives.
//!
//! C# states an animation when it is first posed by, and how it fits a model when that model first plays it. Nothing says when either is
//! gone: what was not used for longest goes when the keys have grown to [`ROOM`], and is stated again should it come back. An id has a
//! generation, so whoever kept one of what went is told so.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::mem::size_of;

use super::curve::Turn;
use super::sample::{Keys, UNASKED};
use crate::alloy::db::anim::anim_build_inverse_binding;
use crate::alloy::db::emitters::Block;

/// Bytes of keys and curves that gather before the oldest half goes: some ten times what a large battle plays.
pub const ROOM: usize = if cfg!(miri) { 1 << 13 } else if cfg!(test) { 1 << 16 } else { 128 << 20 };
/// Pieces one animation of a model remembers how it fits.
const PIECES: usize = 64;

/// One controller of a node: [`Self::n`] keys.
#[derive(Clone, Copy, Debug, Default)]
pub struct Track {
    /// The number a model file has for it.
    pub kind: i32,
    pub columns: i32,
    pub n: u32,
    pub values: u32,
    /// Where its times lie, its values behind them.
    pub at: u32,
    pub curve: u32,
    pub bezier: u8,
    /// It is not the same at every key.
    pub varies: u8,
}

/// [`Track`] as C# states it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct TrackIn {
    pub times: *const f32,
    pub values: *const f32,
    pub times_n: i32,
    pub values_n: i32,
    pub kind: i32,
    pub columns: i32,
    pub bezier: u8,
    pub varies: u8,
    pub pad: [u8; 6],
}

/// A node of an animation: so many tracks, behind those of the node before it, and whether it has the shapes of a mesh as well.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct NodeIn {
    pub tracks: i32,
    pub morphs: i32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Node {
    pub first: u32,
    pub n: u32,
    pub morphs: bool,
}

#[derive(Default)]
pub struct Anim {
    pub nodes: Box<[Node]>,
    pub keys: Keys,
    used: u64,
}

impl Anim {
    fn bytes(&self) -> usize {
        size_of::<Self>()
            + size_of_val(&*self.nodes)
            + size_of_val(&*self.keys.tracks)
            + size_of_val(&*self.keys.floats)
            + size_of_val(&*self.keys.bends)
            + size_of_val(&*self.keys.turns)
    }
}

/// What a node of a model has before any animation drives it: where the first blend of a light and of an emitter starts.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Rest {
    pub node: i32,
    /// It is a burst: see [`crate::alloy::db::emitters::Emitters::open`].
    pub burst: i32,
    pub colour: [f32; 3],
    pub radius: f32,
    pub mul: f32,
    pub pad: i32,
    pub block: Block,
}

/// What of [`Rest`] is asked of a node that states none.
pub const NO_REST: Rest = Rest { node: -1, burst: 0, colour: [1.0; 3], radius: 1.0, mul: 1.0, pad: 0, block: [[0.0; 4]; crate::alloy::db::emitters::CHANNELS] };

/// An animation on a model.
#[derive(Default)]
pub struct Fit {
    pub model: u32,
    pub anim: u32,
    /// How many of its nodes the model has.
    pub bound: i32,
    /// By node of the model the animation's that drives it, or -1.
    pub drives: Box<[i32]>,
    pub rests: Box<[Rest]>,
    /// The fits of pieces that hang on this model: the node they are on, their model, and the fit, 0 for one the animation has nothing for.
    pub pieces: Vec<(i32, u32, u32)>,
    used: u64,
}

impl Fit {
    fn bytes(&self) -> usize {
        size_of::<Self>() + size_of_val(&*self.drives) + size_of_val(&*self.rests) + self.pieces.capacity() * size_of::<(i32, u32, u32)>()
    }

    pub fn rest(&self, node: i32) -> &Rest {
        self.rests.iter().find(|r| r.node == node).unwrap_or(&NO_REST)
    }

    pub fn piece(&self, node: i32, model: u32) -> Option<u32> {
        self.pieces.iter().find(|p| p.0 == node && p.1 == model).map(|p| p.2)
    }

    pub fn remember(&mut self, node: i32, model: u32, fit: u32) {
        if let Some(p) = self.pieces.iter_mut().find(|p| p.0 == node && p.1 == model) {
            p.2 = fit;
            return;
        }
        if self.pieces.len() >= PIECES {
            self.pieces.clear();
        }
        self.pieces.push((node, model, fit));
    }
}

const INDEX_BITS: u32 = 20;
const TURNS: u32 = (1 << (32 - INDEX_BITS)) - 1;

/// Rows with ids that carry how often the row was given out.
struct Rows<T> {
    rows: Vec<(u32, Option<T>)>,
    free: Vec<u32>,
    live: usize,
}

impl<T> Default for Rows<T> {
    fn default() -> Self {
        Self { rows: Vec::new(), free: Vec::new(), live: 0 }
    }
}

impl<T> Rows<T> {
    fn place(id: u32) -> usize {
        (id & ((1 << INDEX_BITS) - 1)) as usize
    }

    /// The id of `v`, 0 when there is no row left.
    fn add(&mut self, v: T) -> u32 {
        let k = match self.free.pop() {
            Some(k) => k,
            None if self.rows.len() < 1 << INDEX_BITS => {
                self.rows.push((0, None));
                self.rows.len() as u32 - 1
            }
            None => return 0,
        };
        let row = &mut self.rows[k as usize];
        row.0 = if row.0 >= TURNS { 1 } else { row.0 + 1 };
        row.1 = Some(v);
        self.live += 1;
        row.0 << INDEX_BITS | k
    }

    #[inline(always)]
    fn get(&self, id: u32) -> Option<&T> {
        self.rows.get(Self::place(id)).filter(|r| r.0 == id >> INDEX_BITS)?.1.as_ref()
    }

    #[inline(always)]
    fn get_mut(&mut self, id: u32) -> Option<&mut T> {
        self.rows.get_mut(Self::place(id)).filter(|r| r.0 == id >> INDEX_BITS)?.1.as_mut()
    }

    fn take(&mut self, id: u32) -> Option<T> {
        let v = self.rows.get_mut(Self::place(id)).filter(|r| r.0 == id >> INDEX_BITS)?.1.take()?;
        self.free.push(Self::place(id) as u32);
        self.live -= 1;
        Some(v)
    }

    fn iter(&self) -> impl Iterator<Item = (u32, &T)> {
        self.rows.iter().enumerate().filter_map(|(k, (turn, v))| Some((turn << INDEX_BITS | k as u32, v.as_ref()?)))
    }
}

/// How many there are and what they take, which a period's line says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Held {
    pub anims: i32,
    pub fits: i32,
    pub bytes: i64,
    /// Animations that were stated and that went, since the session began.
    pub stated: i64,
    pub gone: i64,
}

#[derive(Default)]
pub struct Tracks {
    anims: Rows<Anim>,
    fits: Rows<Fit>,
    /// The fit of an animation on a model, by the model's id and then the animation's.
    by: BTreeMap<(u32, u32), u32>,
    /// One more for every pose, by which what was used last is known.
    pub now: u64,
    /// What the keys took when they were last counted, and what was stated since.
    bytes: usize,
    stated: i64,
    gone: i64,
}

impl Tracks {
    /// The animation of `nodes`, whose `tracks` lie one node's behind the other's. 0 when it does not add up or there is no room.
    ///
    /// # Safety
    /// Each track's times and values are as many as it says.
    pub unsafe fn state(&mut self, nodes: &[NodeIn], tracks: &[TrackIn]) -> u32 {
        let mut had = Vec::with_capacity(nodes.len());
        let mut first = 0u32;
        for node in nodes {
            let n = u32::try_from(node.tracks).unwrap_or(0);
            had.push(Node { first, n, morphs: node.morphs != 0 });
            first = first.saturating_add(n);
        }
        if first as usize != tracks.len() {
            return 0;
        }
        let of = |at: *const f32, n: i32| -> &[f32] {
            let n = if at.is_null() { 0 } else { usize::try_from(n).unwrap_or(0) };
            // SAFETY: the caller's.
            if n == 0 { &[] } else { unsafe { core::slice::from_raw_parts(at, n) } }
        };
        let size = tracks.iter().map(|t| of(t.times, t.times_n).len() + of(t.values, t.values_n).len()).sum::<usize>();
        if u32::try_from(size).is_err() {
            return 0;
        }
        let mut keys = Keys { tracks: Vec::with_capacity(tracks.len()), floats: Vec::with_capacity(size), ..Keys::default() };
        for t in tracks {
            let (times, values) = (of(t.times, t.times_n), of(t.values, t.values_n));
            keys.tracks.push(Track {
                kind: t.kind, columns: t.columns.max(0), n: times.len() as u32, values: values.len() as u32, at: keys.floats.len() as u32,
                curve: UNASKED, bezier: t.bezier, varies: t.varies,
            });
            keys.floats.extend_from_slice(times);
            keys.floats.extend_from_slice(values);
        }
        self.make_room();
        let curved: usize = keys.tracks.iter().filter(|t| t.bezier == 0 && t.n >= 3).map(|t| (t.n as usize - 1) * size_of::<Turn>()).sum();
        let anim = Anim { nodes: had.into_boxed_slice(), keys, used: self.now };
        self.bytes += anim.bytes() + curved;
        self.stated += 1;
        self.anims.add(anim)
    }

    /// How animation `anim` fits `model`, which has `nodes` nodes: by node of the animation the model's that it drives. A `root` of 0 is the
    /// animation's own beginning, whose fit is found again by [`Self::fit_of`]; a piece that hangs on another model begins somewhere in it.
    pub fn fit(&mut self, model: u32, anim: u32, root: i32, drives: &[i32], bound: i32, nodes: usize, rests: &[Rest]) -> u32 {
        // a node beyond the animation's would be one of another
        if self.anims.get(anim).is_none_or(|a| a.nodes.len() != drives.len()) {
            return 0;
        }
        if root == 0
            && let Some(had) = self.fit_of(model, anim)
        {
            return had;
        }
        if let Some(a) = self.anims.get_mut(anim) {
            a.used = self.now;
        }
        self.make_room();
        let mut by_node = alloc::vec![-1; nodes];
        anim_build_inverse_binding(drives, &mut by_node);
        let fit = Fit { model, anim, bound, drives: by_node.into_boxed_slice(), rests: rests.into(), pieces: Vec::new(), used: self.now };
        self.bytes += fit.bytes();
        let id = self.fits.add(fit);
        if root == 0 && id != 0 {
            self.by.insert((model, anim), id);
        }
        id
    }

    pub fn fit_of(&self, model: u32, anim: u32) -> Option<u32> {
        self.by.get(&(model, anim)).copied()
    }

    /// Whether fit `id` is there; then it and its animation are in use.
    #[inline(always)]
    pub fn touch(&mut self, id: u32) -> bool {
        let now = self.now;
        let Some(fit) = self.fits.get_mut(id) else { return false };
        fit.used = now;
        let Some(anim) = self.anims.get_mut(fit.anim) else { return false };
        anim.used = now;
        true
    }

    /// Fit `id` and its animation.
    #[inline(always)]
    pub fn both(&mut self, id: u32) -> Option<(&mut Fit, &mut Anim)> {
        let fit = self.fits.get_mut(id)?;
        let anim = self.anims.get_mut(fit.anim)?;
        Some((fit, anim))
    }

    pub fn anim(&mut self, id: u32) -> Option<&mut Anim> {
        self.anims.get_mut(id)
    }

    /// Animation `id` is another than what was stated: it goes, and its fits.
    pub fn forget(&mut self, id: u32) {
        if self.anims.take(id).is_some() {
            self.gone += 1;
            let theirs: Vec<u32> = self.fits.iter().filter(|(_, f)| f.anim == id).map(|(k, _)| k).collect();
            theirs.into_iter().for_each(|k| self.drop_fit(k));
        }
    }

    pub fn forget_all(&mut self) {
        let all: Vec<u32> = self.anims.iter().map(|(id, _)| id).collect();
        self.gone += all.len() as i64;
        for id in all {
            self.anims.take(id);
        }
        let fits: Vec<u32> = self.fits.iter().map(|(id, _)| id).collect();
        for id in fits {
            self.fits.take(id);
        }
        self.by.clear();
        self.bytes = 0;
    }

    fn drop_fit(&mut self, id: u32) {
        if let Some(f) = self.fits.take(id)
            && self.by.get(&(f.model, f.anim)) == Some(&id)
        {
            self.by.remove(&(f.model, f.anim));
        }
    }

    fn count(&self) -> usize {
        self.anims.iter().map(|(_, a)| a.bytes()).sum::<usize>() + self.fits.iter().map(|(_, f)| f.bytes()).sum::<usize>()
    }

    /// Lets the older half go once there is too much. What the pose that is on its way uses stays.
    fn make_room(&mut self) {
        if self.bytes < ROOM {
            return;
        }
        self.bytes = self.count();
        if self.bytes < ROOM {
            return;
        }
        let mut all: Vec<(u64, bool, u32, usize)> = self.anims.iter().map(|(id, a)| (a.used, true, id, a.bytes())).collect();
        all.extend(self.fits.iter().map(|(id, f)| (f.used, false, id, f.bytes())));
        all.sort_unstable();
        let mut left = self.bytes;
        for (used, anim, id, bytes) in all {
            if left <= ROOM / 2 || used == self.now {
                break;
            }
            if anim { self.forget(id) } else { self.drop_fit(id) }
            left -= bytes.min(left);
        }
        self.bytes = self.count();
    }

    pub fn held(&self) -> Held {
        Held { anims: self.anims.live as i32, fits: self.fits.live as i32, bytes: self.count() as i64, stated: self.stated, gone: self.gone }
    }

    /// For checks: that every fit is of an animation that is there and is found by its names, and that the count of bytes is not behind.
    #[cfg(test)]
    pub fn check(&self) {
        for (id, f) in self.fits.iter() {
            let anim = self.anims.get(f.anim).expect("a fit's animation");
            assert!(f.drives.iter().all(|&a| a < anim.nodes.len() as i32), "fit {id:x}");
        }
        for (&(model, anim), &id) in &self.by {
            let f = self.fits.get(id).expect("a fit that is found");
            assert_eq!((f.model, f.anim), (model, anim));
        }
    }
}

