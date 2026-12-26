//! The arena read back on the host, from its mirrors: for who wants triangles and not a draw. And its sums.

use super::layout::{Bound, FORMATS};
use super::store::Space;
use super::{Arena, REFUSALS, Range, Run};
use crate::alloy::db::arena::Live;

/// What was counted since the session began, or since the counts of moving ranges were taken.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    /// Bytes a copy for every holder would take.
    pub unshared: i64,
    pub dyn_uploads: i64,
    pub dyn_bytes: i64,
    /// Moving ranges found under a part's number that held another mesh.
    pub rebuilt: i64,
    pub acquired: i32,
    pub freed: i32,
    pub held_past_eviction: i32,
    /// Meshes with the normals their parse made, and without.
    pub welded: i32,
    pub no_normals: i32,
    pub refused: [i32; REFUSALS],
    /// Calls refused because their id had outlived its range.
    pub stale: i32,
}

impl Counts {
    /// Those of moving ranges alone.
    pub(super) fn of_moving(&self) -> Self {
        Self { dyn_uploads: self.dyn_uploads, dyn_bytes: self.dyn_bytes, rebuilt: self.rebuilt, ..Self::default() }
    }
}

/// The arena's sums.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sums {
    pub counts: Counts,
    pub holders: i64,
    /// Bytes placed, those waiting on a submit too.
    pub placed: i64,
    /// Bytes the device's buffers take, or will once they have grown.
    pub held: i64,
    /// Bytes of the host's copies.
    pub host: i64,
    pub live_indices: i64,
    pub live_verts: [i64; FORMATS],
    pub meshes: i32,
    /// One past the highest seat ever handed out.
    pub high: i32,
    pub parked: i32,
    pub over_released: i32,
    pub collisions: i32,
    /// Moves past those a frame lists, which went with their store's spans.
    pub dyn_dropped: i32,
    /// Seats given up, each past its last generation, of [`super::MAX_RANGES`].
    pub retired: i32,
    _pad: i32,
}

/// The size of a read.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    pub verts: i32,
    /// Floats a vertex.
    pub stride: i32,
    pub indices: i32,
    pub fmt: i32,
}

/// All there is to know of one range.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Words {
    pub sig: u64,
    pub content: u64,
    pub refs: i32,
    pub generation: u32,
    pub base: i32,
    pub verts: i32,
    pub first: [i32; 3],
    pub count: [i32; 3],
    pub keys: i32,
    pub bound: Bound,
    pub gain: [u8; 2],
    pub fmt: u8,
    pub charted: u8,
    pub offered: u8,
    pub bake: u8,
    pub fixed: u8,
    _pad: u8,
}

/// Where the parts of a mesh go, each as long as the mesh needs or longer.
pub struct Parts<'a> {
    pub positions: &'a mut [[f32; 3]],
    pub normals: &'a mut [[f32; 3]],
    pub uv: &'a mut [[f32; 2]],
    pub tangents: &'a mut [u32],
    pub paint: &'a mut [u32],
    /// UV sets 1 to 3, for a format that has them.
    pub sets: &'a mut [[f32; 6]],
    /// How far each vertex may move ([`super::layout::Mesh::room`]), infinite for a mesh on its own; empty for who does
    /// not ask.
    pub room: &'a mut [f32],
    pub indices: &'a mut [u16],
}

impl<S: Space> Arena<S> {
    fn range(&self, range: i32) -> Option<&Range> {
        Some(&self.ranges[self.seat(range)?])
    }

    pub fn sums(&self) -> Sums {
        let Live { indices, verts } = self.live;
        let elements = |f: fn(&Self, usize) -> usize| (0..FORMATS).map(|n| f(self, n) as i64 * 4).sum::<i64>();
        Sums {
            counts: self.counts,
            holders: self.book.total_refs() as i64,
            placed: self.indices.used_bytes() + self.verts.iter().map(|s| s.used_bytes()).sum::<i64>(),
            held: self.indices.mirror.reserved() as i64 * 2 + elements(|a, n| a.verts[n].mirror.reserved()),
            host: self.indices.mirror.len() as i64 * 2 + elements(|a, n| a.verts[n].mirror.len()),
            live_indices: indices,
            live_verts: verts,
            meshes: self.book.live_count() as i32,
            high: self.book.high() as i32,
            parked: self.parked() as i32,
            over_released: self.book.over_released() as i32,
            collisions: self.book.collisions() as i32,
            dyn_dropped: self.book.dyn_overflow() as i32,
            retired: self.book.retired() as i32,
            _pad: 0,
        }
    }
    /// The counts of moving ranges start again: they are said by the period.
    pub fn clear_moving_counts(&mut self) {
        (self.counts.dyn_uploads, self.counts.dyn_bytes, self.counts.rebuilt) = (0, 0, 0);
        self.book.reset_dyn_overflow();
    }

    pub fn words(&self, range: i32) -> Option<Words> {
        let seat = self.seat(range)?;
        let r = &self.ranges[seat];
        Some(Words {
            sig: self.sig(seat),
            content: self.book.content_of(seat),
            refs: self.book.refs_of(seat) as i32,
            generation: self.book.gen_of(seat),
            base: r.base as i32,
            verts: r.verts as i32,
            first: r.runs.map(|r| r.first as i32),
            count: r.runs.map(|r| r.count as i32),
            keys: r.keys.len() as i32,
            bound: r.bound,
            gain: [r.runs[1].gain, r.runs[2].gain],
            fmt: r.fmt as u8,
            charted: r.charted.into(),
            offered: r.offered.into(),
            bake: r.bake.into(),
            fixed: r.fixed.into(),
            _pad: 0,
        })
    }
    /// The range in seat `seat`.
    pub fn at_seat(&self, seat: i32) -> Option<i32> {
        let seat = usize::try_from(seat).ok()?;
        self.book.is_live(seat).then(|| self.id(seat))
    }

    /// The vertices and indices of `range`: with `coarsest` those of its last plain level, with `bare` the positions alone.
    /// Nothing is written where `vertices` or `indices` is shorter than the answer says.
    pub fn read(&self, range: i32, coarsest: bool, bare: bool, vertices: &mut [f32], indices: &mut [u16]) -> Option<Shape> {
        let r = self.range(range)?;
        let plain = |r: &&Run| r.count > 0 && r.gain == 0;
        let run = r.runs[1..].iter().rev().find(plain).filter(|_| coarsest).unwrap_or(&r.runs[0]);
        let stride = if bare { 3 } else { r.fmt.stride() };
        let shape = Shape { verts: r.verts as i32, stride: stride as i32, indices: run.count as i32, fmt: r.fmt as i32 };
        if let (Some(vertices), Some(indices)) = (vertices.get_mut(..r.verts * stride), indices.get_mut(..run.count)) {
            let mirror = &self.verts[r.fmt as usize].mirror;
            if bare {
                for (to, v) in vertices.chunks_exact_mut(3).zip(mirror.records(r.base, r.verts)) {
                    to.copy_from_slice(&v[..3]);
                }
            } else {
                mirror.read(r.base, vertices);
            }
            self.indices.mirror.read(run.first, indices);
        }
        Some(shape)
    }
    /// Vertex `v` of `range` into `out`, and the format it is in.
    pub fn vertex(&self, range: i32, v: usize, out: &mut [f32]) -> Option<i32> {
        let r = self.range(range).filter(|r| v < r.verts)?;
        self.verts[r.fmt as usize].mirror.read(r.base + v, &mut out[..r.fmt.stride()]);
        Some(r.fmt as i32)
    }

    /// The size of `range`, for the charter: `None` for its own output, what it was offered, and a skinned mesh.
    pub fn chartable(&self, range: i32) -> Option<Shape> {
        let r = self.range(range).filter(|r| !r.charted && !r.offered && !r.fmt.skinned() && r.runs[0].count >= 3)?;
        Some(Shape { verts: r.verts as i32, stride: r.fmt.stride() as i32, indices: r.runs[0].count as i32, fmt: r.fmt as i32 })
    }
    /// `range` taken apart into `to`. False when a part is too short, or an index names no vertex.
    pub fn take_apart(&self, range: i32, to: Parts<'_>) -> bool {
        let Some(r) = self.range(range).filter(|r| !r.charted && !r.fmt.skinned() && r.runs[0].count >= 3) else { return false };
        let n = r.verts;
        let set = r.fmt.uv_set();
        let short = [to.positions.len(), to.normals.len(), to.uv.len(), to.tangents.len(), to.paint.len()].iter().any(|l| *l < n);
        if short || (1..n).contains(&to.room.len()) || to.indices.len() < r.runs[0].count || (set.is_some() && to.sets.len() < n) {
            return false;
        }
        to.room.fill(f32::INFINITY);
        if to.room.len() >= r.room.len() {
            to.room[..r.room.len()].copy_from_slice(&r.room);
        }
        let t = r.fmt.tangent();
        for (i, v) in self.verts[r.fmt as usize].mirror.records(r.base, n).enumerate() {
            to.positions[i].copy_from_slice(&v[..3]);
            to.normals[i].copy_from_slice(&v[3..6]);
            to.uv[i].copy_from_slice(&v[6..8]);
            // a chart splits vertices and adds a UV set: each keeps the tangent and the paint of the one it came from
            to.tangents[i] = v[t].to_bits();
            to.paint[i] = v[t + 1].to_bits();
            if let Some(set) = set {
                to.sets[i].copy_from_slice(&v[set..set + 6]);
            }
        }
        let indices = &mut to.indices[..r.runs[0].count];
        self.indices.mirror.read(r.runs[0].first, indices);
        indices.iter().all(|i| usize::from(*i) < n)
    }

    /// How many spans the next pump sends of store `n`, the index store last, and the first of them in bytes.
    pub fn unsent(&self, n: usize) -> (i32, i64, i64) {
        let (spans, size) = match self.verts.get(n) {
            Some(s) => (&s.dirty, s.record_bytes()),
            None => (&self.indices.dirty, self.indices.record_bytes()),
        };
        if spans.n == 0 { (0, 0, 0) } else { (spans.n as i32, i64::from(spans.from[0]) * size, i64::from(spans.to[0]) * size) }
    }
    /// For a check: as if a pump had sent it all.
    pub fn all_sent(&mut self) {
        self.verts.iter_mut().for_each(|s| s.dirty.clear());
        self.indices.dirty.clear();
    }
    /// For a check: the device's clock is this one from here on, and `done` has passed.
    pub fn flight_by_hand(&mut self, now: i64, done: i64) {
        self.book.flight.set_by_hand(now, done);
        self.give_back_up_to(done);
    }
}
