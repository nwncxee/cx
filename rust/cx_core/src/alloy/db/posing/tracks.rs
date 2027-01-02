//! The animations that play, with their keys copied, and which node of a model each node of one drives.
//!
//! C# states an animation when it is first posed by, and how it fits a model when that model first plays it. A fit is found again by what it
//! hangs on: the model, the animation, and the node of the animation that the model hangs under. Nothing says when any of them is gone, so what
//! was not used for longest goes, a little in each pass, once there is more than [`Limits`] keeps, and is stated again should it come back.
//!
//! What is played now is never let go for that, however much it is: the store grows past what it keeps. Only when it has all it may ever have does
//! the newest make room, so that what does not fit is stated each time it is posed, and the rest stays. Nobody goes without a pose.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::mem::size_of;

use super::sample::{Keys, UNASKED};
use crate::alloy::db::anim::anim_build_inverse_binding;
use crate::alloy::db::emitters::Block;
use crate::alloy::db::transforms::V3;

/// How much the store holds of animations and fits. A pass is one walk over the objects of a scene, of which a frame has some eight.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Bytes, and rows of each kind, above which goes what was not used in the last [`Self::in_use`] passes.
    pub kept: usize,
    pub kept_rows: usize,
    /// What there is never more of, whoever plays it.
    pub most: usize,
    pub most_rows: usize,
    pub in_use: u32,
    /// How many rows and bytes one pass lets go, and twice what it states besides.
    pub pass_rows: usize,
    pub pass_bytes: usize,
}

/// A large battle plays a tenth of what is kept. Who is far off is posed in every eighth pass of their scene.
pub const LIMITS: Limits = Limits { kept: 128 << 20, kept_rows: if cfg!(miri) { 1 << 6 } else { 1 << 16 }, most: 512 << 20, most_rows: 1 << INDEX_BITS, in_use: 256, pass_rows: 64, pass_bytes: 4 << 20 };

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
    pub straight: u32,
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

/// A node of an animation: so many tracks, and so many shapes of a mesh, first those of where its vertices are and then those of where on their picture;
/// both lie behind those of the node before it.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct NodeIn {
    pub tracks: i32,
    /// It gives a mesh its shape, even if it has none to give: then that is a part which counts by nothing while the animation does.
    pub morphs: i32,
    pub places: i32,
    pub uv: i32,
    /// The time from one shape to the next.
    pub period: f32,
}

/// One shape: three numbers to a vertex, or two.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct ShapeIn {
    pub at: *const f32,
    pub n: i32,
    pub pad: i32,
}

/// The shapes that a node gives a mesh, one after the other.
#[derive(Debug, Default)]
pub struct Shapes {
    pub node: u32,
    pub places: Box<[Box<[V3]>]>,
    pub uv: Box<[Box<[[f32; 2]]>]>,
    pub period: f32,
}

impl Shapes {
    fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.places.iter().map(|s| size_of::<Box<[V3]>>() + size_of_val(&**s)).sum::<usize>()
            + self.uv.iter().map(|s| size_of::<Box<[[f32; 2]]>>() + size_of_val(&**s)).sum::<usize>()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Node {
    pub first: u32,
    pub n: u32,
    pub morphs: bool,
}

pub struct Anim {
    pub nodes: Box<[Node]>,
    pub keys: Keys,
    /// Of the nodes that have any, in their order.
    pub shapes: Box<[Shapes]>,
    /// The first of its fits, which are linked by [`Link::mate`].
    fits: u32,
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
    /// The node of the animation that the model hangs under, or -1 when it plays the animation from its beginning.
    pub under: i32,
    pub anim: u64,
    /// How many of its nodes the model has: 0 when the animation has nothing for it.
    pub bound: i32,
    /// By node of the model the animation's that drives it, or -1.
    pub drives: Box<[i32]>,
    pub rests: Box<[Rest]>,
}

impl Anim {
    pub fn shapes(&self, node: i32) -> Option<&Shapes> {
        let node = u32::try_from(node).ok()?;
        self.shapes.binary_search_by_key(&node, |s| s.node).ok().map(|k| &self.shapes[k])
    }
}

impl Fit {
    pub fn rest(&self, node: i32) -> &Rest {
        self.rests.iter().find(|r| r.node == node).unwrap_or(&NO_REST)
    }
}

/// The vertices of a shape.
///
/// # Safety
/// They are as many as it says.
unsafe fn copied<const N: usize>(s: &ShapeIn) -> Box<[[f32; N]]> {
    let n = if s.at.is_null() { 0 } else { usize::try_from(s.n).unwrap_or(0) };
    // SAFETY: the caller's.
    if n == 0 { Box::default() } else { unsafe { core::slice::from_raw_parts(s.at.cast::<[f32; N]>(), n) }.into() }
}

const INDEX_BITS: u32 = 20;
const NONE: u32 = u32::MAX;

const fn place(id: u64) -> usize {
    (id & ((1 << INDEX_BITS) - 1)) as usize
}

/// A row, by id. No two things ever have the same: above the row's number stands how many were given out before.
struct Row<T> {
    id: u64,
    /// The pass and the pose it was last used in.
    pass: u32,
    pose: u32,
    cost: usize,
    v: Option<T>,
}

/// Who was used next before a row and next after it; of a fit the next in its bucket, and the fits of its animation on either side.
#[derive(Clone, Copy)]
struct Link {
    older: u32,
    newer: u32,
    next: u32,
    mate: u32,
    before: u32,
}

const ALONE: Link = Link { older: NONE, newer: NONE, next: NONE, mate: NONE, before: NONE };

struct Rows<T> {
    rows: Vec<Row<T>>,
    links: Vec<Link>,
    free: Vec<u32>,
    oldest: u32,
    newest: u32,
    live: usize,
    given: u64,
}

impl<T> Default for Rows<T> {
    fn default() -> Self {
        Self { rows: Vec::new(), links: Vec::new(), free: Vec::new(), oldest: NONE, newest: NONE, live: 0, given: 0 }
    }
}

impl<T> Rows<T> {
    /// The id of `v`, the newest of all. There is room: see [`Tracks::make_room`].
    fn add(&mut self, v: T, cost: usize, (pass, pose): (u32, u32)) -> u64 {
        let k = self.free.pop().unwrap_or_else(|| {
            self.rows.push(Row { id: 0, pass, pose, cost: 0, v: None });
            self.links.push(ALONE);
            self.rows.len() as u32 - 1
        });
        self.given += 1;
        let id = self.given << INDEX_BITS | u64::from(k);
        self.rows[k as usize] = Row { id, pass, pose, cost, v: Some(v) };
        self.links[k as usize] = ALONE;
        self.put_newest(k);
        self.live += 1;
        id
    }

    #[inline(always)]
    fn get(&self, id: u64) -> Option<&T> {
        self.rows.get(place(id)).filter(|r| r.id == id)?.v.as_ref()
    }

    #[inline(always)]
    fn get_mut(&mut self, id: u64) -> Option<&mut T> {
        self.rows.get_mut(place(id)).filter(|r| r.id == id)?.v.as_mut()
    }

    /// Whether `id` is there; then it is in use.
    #[inline(always)]
    fn touch(&mut self, id: u64, (pass, pose): (u32, u32)) -> bool {
        let k = place(id);
        let Some(row) = self.rows.get_mut(k).filter(|r| r.id == id && r.v.is_some()) else { return false };
        row.pose = pose;
        if row.pass != pass {
            row.pass = pass;
            if self.newest != k as u32 {
                self.unlink(k as u32);
                self.put_newest(k as u32);
            }
        }
        true
    }

    fn unlink(&mut self, k: u32) {
        let Link { older, newer, .. } = self.links[k as usize];
        if older == NONE { self.oldest = newer } else { self.links[older as usize].newer = newer }
        if newer == NONE { self.newest = older } else { self.links[newer as usize].older = older }
    }

    fn put_newest(&mut self, k: u32) {
        (self.links[k as usize].older, self.links[k as usize].newer) = (self.newest, NONE);
        if self.newest == NONE { self.oldest = k } else { self.links[self.newest as usize].newer = k }
        self.newest = k;
    }

    fn take(&mut self, k: u32) -> Option<(T, usize)> {
        let row = &mut self.rows[k as usize];
        let v = row.v.take()?;
        let cost = row.cost;
        self.unlink(k);
        self.free.push(k);
        self.live -= 1;
        Some((v, cost))
    }

    /// The row that was not used for longest, and for how many passes.
    fn last(&self, pass: u32) -> Option<(u32, u32)> {
        (self.oldest != NONE).then(|| (self.oldest, pass.wrapping_sub(self.rows[self.oldest as usize].pass)))
    }

    /// The newest that is not of pose `pose`, which uses few.
    fn newest_but(&self, pose: u32) -> Option<u32> {
        let mut k = self.newest;
        while k != NONE && self.rows[k as usize].pose == pose {
            k = self.links[k as usize].older;
        }
        (k != NONE).then_some(k)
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

pub struct Tracks {
    pub limits: Limits,
    anims: Rows<Anim>,
    fits: Rows<Fit>,
    /// By [`Self::bucket`] the first of the fits there.
    buckets: Box<[u32]>,
    /// The pass there is, and one more for every pose: what was used last is known by them.
    pub now: (u32, u32),
    /// What all rows were reckoned at, with the curves that their keys may get.
    bytes: usize,
    /// What may still go in this pass.
    left: (usize, usize),
    /// How often something that is played had to go, for there was all there may be.
    pub crammed: i32,
    stated: i64,
    gone: i64,
}

impl Default for Tracks {
    fn default() -> Self {
        Self::within(LIMITS)
    }
}

impl Tracks {
    pub fn within(limits: Limits) -> Self {
        let buckets = alloc::vec![NONE; limits.kept_rows.next_power_of_two()].into_boxed_slice();
        let left = (limits.pass_rows, limits.pass_bytes);
        Self { limits, anims: Rows::default(), fits: Rows::default(), buckets, now: (0, 0), bytes: 0, left, crammed: 0, stated: 0, gone: 0 }
    }

    /// The next pose begins, in pass `pass`.
    #[inline(always)]
    pub fn begin(&mut self, pass: u32) {
        self.now.1 = self.now.1.wrapping_add(1);
        if self.now.0 != pass {
            self.now.0 = pass;
            self.left = (self.limits.pass_rows, self.limits.pass_bytes);
            self.let_go();
        }
    }

    /// The animation of `nodes`, whose `tracks` and `shapes` lie one node's behind the other's. 0 when it does not add up.
    ///
    /// # Safety
    /// Each track's times and values are as many as it says, and each shape's vertices.
    pub unsafe fn state(&mut self, nodes: &[NodeIn], tracks: &[TrackIn], shapes: &[ShapeIn]) -> u64 {
        let mut had = Vec::with_capacity(nodes.len());
        let (mut first, mut shape) = (0u32, 0usize);
        let many = |n: i32| usize::try_from(n).unwrap_or(0);
        for node in nodes {
            let n = u32::try_from(node.tracks).unwrap_or(0);
            let has = many(node.places).saturating_add(many(node.uv));
            had.push(Node { first, n, morphs: node.morphs != 0 });
            first = first.saturating_add(n);
            shape = shape.saturating_add(has);
        }
        if first as usize != tracks.len() || shape != shapes.len() {
            return 0;
        }
        let mut left = shapes;
        let shapes: Box<[Shapes]> = nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| many(node.places) + many(node.uv) != 0)
            .map(|(k, node)| {
                let (places, rest) = left.split_at(many(node.places));
                let (uv, rest) = rest.split_at(many(node.uv));
                left = rest;
                // SAFETY: the caller's.
                let (places, uv) = unsafe { (places.iter().map(|s| copied(s)).collect(), uv.iter().map(|s| copied(s)).collect()) };
                Shapes { node: k as u32, places, uv, period: node.period }
            })
            .collect();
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
                curve: UNASKED, straight: UNASKED, bezier: t.bezier, varies: t.varies,
            });
            keys.floats.extend_from_slice(times);
            keys.floats.extend_from_slice(values);
        }
        let anim = Anim { nodes: had.into_boxed_slice(), keys, shapes, fits: NONE };
        let cost = size_of::<Row<Anim>>() + size_of::<Link>() + size_of_val(&*anim.nodes) + anim.keys.bytes() + anim.shapes.iter().map(Shapes::bytes).sum::<usize>();
        self.make_room(cost, false);
        self.stated += 1;
        let id = self.anims.add(anim, cost, self.now);
        self.added(cost);
        id
    }

    /// How animation `anim` fits `model`, which has `nodes` nodes and hangs under node `under` of the animation, -1 when it does under none: by
    /// node of the animation the model's that it drives. 0 when there is no such animation.
    #[allow(clippy::too_many_arguments)]
    pub fn fit(&mut self, model: u32, anim: u64, under: i32, drives: &[i32], bound: i32, nodes: usize, rests: &[Rest]) -> u64 {
        // a node beyond the animation's would be one of another
        if self.anims.get(anim).is_none_or(|a| a.nodes.len() != drives.len()) {
            return 0;
        }
        let mut by_node = alloc::vec![-1; nodes];
        anim_build_inverse_binding(drives, &mut by_node);
        self.file(Fit { model, under, anim, bound, drives: by_node.into_boxed_slice(), rests: rests.into() })
    }

    /// Animation `anim` has nothing for `model` under its node `under`, which is as good to know.
    pub fn nothing(&mut self, model: u32, anim: u64, under: i32) {
        self.file(Fit { model, under, anim, ..Fit::default() });
    }

    fn file(&mut self, fit: Fit) -> u64 {
        if let Some(had) = self.find(fit.model, fit.anim, fit.under) {
            return had;
        }
        // the animation is of this pose now, and so does not make room for its fit
        if !self.anims.touch(fit.anim, self.now) {
            return 0;
        }
        let cost = size_of::<Row<Fit>>() + size_of::<Link>() + size_of_val(&*fit.drives) + size_of_val(&*fit.rests);
        self.make_room(cost, true);
        let (at, anim) = (self.bucket(fit.model, fit.anim, fit.under), fit.anim);
        let id = self.fits.add(fit, cost, self.now);
        let k = place(id) as u32;
        let mate = self.anims.get_mut(anim).map_or(NONE, |a| core::mem::replace(&mut a.fits, k));
        if mate != NONE {
            self.fits.links[mate as usize].before = k;
        }
        (self.fits.links[k as usize].next, self.fits.links[k as usize].mate) = (core::mem::replace(&mut self.buckets[at], k), mate);
        self.added(cost);
        id
    }

    #[inline(always)]
    fn bucket(&self, model: u32, anim: u64, under: i32) -> usize {
        let of = (anim ^ u64::from(model) << 32 ^ u64::from(under as u32).wrapping_mul(0x9E37_79B9_7F4A_7C15)).wrapping_mul(0xD6E8_FEB8_6659_FD93);
        (of ^ of >> 32) as usize & (self.buckets.len() - 1)
    }

    /// The fit of `anim` on `model` under node `under`, which is in use then.
    #[inline(always)]
    pub fn find(&mut self, model: u32, anim: u64, under: i32) -> Option<u64> {
        let mut k = self.buckets[self.bucket(model, anim, under)];
        while k != NONE {
            let row = &self.fits.rows[k as usize];
            if row.v.as_ref().is_some_and(|f| (f.model, f.anim, f.under) == (model, anim, under)) {
                let id = row.id;
                return self.touch(id).then_some(id);
            }
            k = self.fits.links[k as usize].next;
        }
        None
    }

    /// Whether fit `id` is there; then it and its animation are in use.
    #[inline(always)]
    pub fn touch(&mut self, id: u64) -> bool {
        let Some(anim) = self.fits.get(id).map(|f| f.anim) else { return false };
        self.fits.touch(id, self.now) && self.anims.touch(anim, self.now)
    }

    /// Fit `id` and its animation.
    #[inline(always)]
    pub fn both(&mut self, id: u64) -> Option<(&Fit, &mut Anim)> {
        let fit = self.fits.get(id)?;
        let anim = self.anims.get_mut(fit.anim)?;
        Some((fit, anim))
    }

    /// Animation `id`, which is in use then.
    pub fn anim(&mut self, id: u64) -> Option<&mut Anim> {
        self.anims.touch(id, self.now);
        self.anims.get_mut(id)
    }

    /// Animation `id` is another than what was stated: it goes, and its fits.
    pub fn forget(&mut self, id: u64) {
        if self.anims.get(id).is_some() {
            self.drop_anim(place(id) as u32);
        }
    }

    pub fn forget_all(&mut self) {
        while self.anims.oldest != NONE {
            self.drop_anim(self.anims.oldest);
        }
    }

    fn drop_anim(&mut self, k: u32) {
        while let Some(f) = self.anims.rows[k as usize].v.as_ref().map(|a| a.fits).filter(|&f| f != NONE) {
            self.drop_fit(f);
        }
        if let Some((_, cost)) = self.anims.take(k) {
            self.bytes -= cost;
            self.gone += 1;
        }
    }

    fn drop_fit(&mut self, k: u32) {
        let Some((fit, cost)) = self.fits.take(k) else { return };
        self.bytes -= cost;
        let Link { next, mate, before, .. } = self.fits.links[k as usize];
        if mate != NONE {
            self.fits.links[mate as usize].before = before;
        }
        if before != NONE {
            self.fits.links[before as usize].mate = mate;
        } else if let Some(a) = self.anims.get_mut(fit.anim) {
            a.fits = mate;
        }
        let at = self.bucket(fit.model, fit.anim, fit.under);
        if self.buckets[at] == k {
            self.buckets[at] = next;
            return;
        }
        let mut b = self.buckets[at];
        while b != NONE {
            let link = &mut self.fits.links[b as usize];
            if link.next == k {
                link.next = next;
                return;
            }
            b = link.next;
        }
    }

    /// One was added that takes `cost`: twice as much may go, so that the store never grows for good.
    fn added(&mut self, cost: usize) {
        self.bytes += cost;
        self.left = (self.left.0 + 2, self.left.1 + 2 * cost);
        self.let_go();
    }

    /// Lets go what nobody used for long while there is more than is kept, as much of it as this pass may.
    #[inline(always)]
    fn let_go(&mut self) {
        if self.bytes > self.limits.kept || self.anims.live > self.limits.kept_rows || self.fits.live > self.limits.kept_rows {
            self.let_go_some();
        }
    }

    #[cold]
    #[inline(never)]
    fn let_go_some(&mut self) {
        while self.left.0 > 0 && self.left.1 > 0 {
            let (anim, fit) = (self.anims.last(self.now.0), self.fits.last(self.now.0));
            // the older of the two, and of the same age the fit: an animation goes when it has none any more
            let older = match (anim, fit) {
                (Some(a), Some(f)) if a.1 > f.1 => (a, false),
                (_, Some(f)) => (f, true),
                (Some(a), None) => (a, false),
                (None, None) => return,
            };
            let ((k, age), is_fit) = if self.bytes > self.limits.kept {
                older
            } else if self.fits.live > self.limits.kept_rows {
                (fit.unwrap_or(older.0), true)
            } else if self.anims.live > self.limits.kept_rows {
                older
            } else {
                return;
            };
            if age < self.limits.in_use {
                return;
            }
            let was = self.bytes;
            if is_fit { self.drop_fit(k) } else { self.drop_anim(k) }
            self.left = (self.left.0 - 1, self.left.1.saturating_sub(was - self.bytes));
        }
    }

    /// Room for one more that takes `cost`, a fit or an animation, below what there may ever be. What is of the pose that is on its way stays.
    #[inline(always)]
    fn make_room(&mut self, cost: usize, is_fit: bool) {
        while self.bytes + cost > self.limits.most || self.no_row(is_fit) {
            if !self.make_some(is_fit) {
                return;
            }
        }
    }

    #[inline(always)]
    fn no_row(&self, is_fit: bool) -> bool {
        (if is_fit { self.fits.live } else { self.anims.live }) >= self.limits.most_rows
    }

    /// Lets one go, though what it frees is little. Whatever is old first, and then the newest: that is the one that did not fit either.
    #[cold]
    #[inline(never)]
    fn make_some(&mut self, is_fit: bool) -> bool {
        let old = |last: Option<(u32, u32)>| last.filter(|&(_, age)| age >= self.limits.in_use).map(|(k, _)| k);
        let rows = self.no_row(is_fit);
        let (anim, fit) = (old(self.anims.last(self.now.0)), old(self.fits.last(self.now.0)));
        self.crammed = self.crammed.saturating_add(i32::from(anim.is_none() && fit.is_none()));
        if let Some(k) = fit.filter(|_| is_fit || !rows) {
            self.drop_fit(k);
        } else if let Some(k) = anim {
            self.drop_anim(k);
        } else if let Some(k) = self.fits.newest_but(self.now.1).filter(|_| is_fit && rows) {
            self.drop_fit(k);
        } else if let Some(k) = self.anims.newest_but(self.now.1) {
            self.drop_anim(k);
        } else if let Some(k) = self.fits.newest_but(self.now.1) {
            self.drop_fit(k);
        } else {
            return false;
        }
        true
    }

    pub fn held(&self) -> Held {
        Held { anims: self.anims.live as i32, fits: self.fits.live as i32, bytes: self.bytes as i64, stated: self.stated, gone: self.gone }
    }

    /// For checks: that every fit is of an animation that is there and is found by what it hangs on, that the lists hold everybody once and in the
    /// order they were used in, and that nothing takes more than it was reckoned at.
    #[cfg(test)]
    pub fn check(&self) {
        fn in_order<T>(of: &Rows<T>, pass: u32) -> usize {
            let (mut n, mut k, mut newer, mut age) = (0, of.newest, NONE, 0);
            while k != NONE {
                let (row, link) = (&of.rows[k as usize], of.links[k as usize]);
                let its = pass.wrapping_sub(row.pass);
                assert!(row.v.is_some() && link.newer == newer && its >= age, "row {k}");
                (n, newer, age, k) = (n + 1, k, its, link.older);
            }
            assert_eq!((n, newer), (of.live, of.oldest));
            assert_eq!(of.live + of.free.len(), of.rows.len());
            n
        }
        in_order(&self.anims, self.now.0);
        in_order(&self.fits, self.now.0);
        let (mut found, mut mates) = (0, 0);
        for (at, &first) in self.buckets.iter().enumerate() {
            let mut k = first;
            while k != NONE {
                let f = self.fits.rows[k as usize].v.as_ref().expect("a fit in a bucket");
                assert_eq!(self.bucket(f.model, f.anim, f.under), at);
                let anim = self.anims.get(f.anim).expect("a fit's animation");
                assert!(f.drives.iter().all(|&a| a < anim.nodes.len() as i32), "fit {k}");
                (found, k) = (found + 1, self.fits.links[k as usize].next);
            }
        }
        let mut bytes = self.fits.rows.iter().filter(|r| r.v.is_some()).map(|r| r.cost).sum::<usize>();
        for (row, anim) in self.anims.rows.iter().filter_map(|r| Some((r, r.v.as_ref()?))) {
            assert!(anim.keys.takes() <= anim.keys.bytes() && anim.keys.bytes() < row.cost);
            bytes += row.cost;
            let (mut k, mut before) = (anim.fits, NONE);
            while k != NONE {
                assert_eq!((self.fits.rows[k as usize].v.as_ref().map(|f| f.anim), self.fits.links[k as usize].before), (Some(row.id), before));
                (mates, before, k) = (mates + 1, k, self.fits.links[k as usize].mate);
            }
        }
        assert_eq!((found, mates, bytes), (self.fits.live, self.fits.live, self.bytes));
        assert!(self.bytes <= self.limits.most.max(self.limits.kept) && self.anims.live.max(self.fits.live) <= self.limits.most_rows);
    }
}
