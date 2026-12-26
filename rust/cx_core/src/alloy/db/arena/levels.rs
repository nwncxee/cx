//! The two coarser levels of a mesh, cut on threads of their own while it already draws: the jobs that wait and the
//! levels that came back. A job holds its mesh as it was loaded, and names a range and its generation: the levels of a
//! range that went meanwhile are dropped, and so is a job nobody has begun by then.

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::sync::atomic::Ordering::Release;

use super::layout::Mesh;
use super::shortcuts::At;
use super::store::Space;
use super::{Arena, RunIn};

/// A mesh whose levels are to be cut, and then its levels.
pub struct LodJob {
    at: At,
    pub indices: Vec<u16>,
    pub positions: Vec<[f32; 3]>,
    /// Empty for a mesh without UVs.
    pub uv: Vec<[f32; 2]>,
    /// How far each vertex may move ([`Mesh::room`]); empty for a mesh on its own.
    pub room: Vec<f32>,
    /// The two levels; empty where a level would save too little.
    pub levels: [Vec<u16>; 2],
    pub gains: [u8; 2],
}

impl LodJob {
    pub(super) fn new(at: At, mesh: &Mesh<'_>, indices: &[u16]) -> Self {
        let uv = if mesh.uv[0].len() == mesh.positions.len() { mesh.uv[0].to_vec() } else { Vec::new() };
        let (positions, room) = (mesh.positions.to_vec(), mesh.whole_room().to_vec());
        Self { at, indices: indices.to_vec(), positions, uv, room, levels: Default::default(), gains: [0; 2] }
    }
}

#[derive(Default)]
pub(super) struct Levels {
    pub waiting: VecDeque<LodJob>,
    done: VecDeque<LodJob>,
    /// Those with a level the full arena took no more, at most one a range. The first `untried` have not been tried since
    /// places came back at `tried_at`.
    no_room: VecDeque<LodJob>,
    untried: usize,
    tried_at: i32,
}

/// How many of those one pump tries.
const TRIES: usize = 8;

#[cfg(test)]
impl Levels {
    pub fn refused(&self) -> usize {
        self.no_room.len()
    }
}

impl<S: Space> Arena<S> {
    /// The job `n` places from the front, for its thread.
    pub fn next_job(&mut self, n: usize) -> Option<LodJob> {
        self.levels.waiting.remove(n)
    }
    /// Whether the range of `job` is still there.
    pub fn wants(&self, job: &LodJob) -> bool {
        self.still(job.at).is_some()
    }
    /// The levels of `job` are cut: the next pump places them.
    pub fn cut_done(&mut self, job: LodJob) {
        if job.levels.iter().any(|l| !l.is_empty()) {
            self.levels.done.push_back(job);
        }
    }
    pub fn cuts_waiting(&self) -> usize {
        self.levels.waiting.len()
    }
    /// Drops the jobs nobody has begun.
    pub fn clear_cuts(&mut self) {
        self.levels.waiting.clear();
    }

    /// Places the levels that came, and once places are free again those that found no room before, some with each pump
    /// until all were tried.
    pub(super) fn drain_levels(&mut self) {
        let now = self.reclaim_epoch();
        if self.levels.tried_at != now {
            let mut left = core::mem::take(&mut self.levels.no_room);
            left.retain(|job| self.wants(job));
            self.levels.untried = left.len();
            self.levels.no_room = left;
            self.levels.tried_at = now;
        }
        let l = &mut self.levels;
        let n = l.untried.min(TRIES);
        l.untried -= n;
        l.done.extend(l.no_room.drain(..n));
        while let Some(mut job) = self.levels.done.pop_front() {
            if let Some(seat) = self.still(job.at) {
                self.install(seat, &mut job);
                self.keep_unplaced(job);
            }
        }
    }
    fn install(&mut self, seat: usize, job: &mut LodJob) {
        let mut added = 0;
        for k in 0..2 {
            if self.ranges[seat].runs[k + 1].count == 0 {
                let run = self.place_level(RunIn { indices: &job.levels[k], gain: job.gains[k] });
                added += run.count;
                self.ranges[seat].runs[k + 1] = run;
            }
            if self.ranges[seat].runs[k + 1].count > 0 {
                job.levels[k].clear();
            }
        }
        if added == 0 {
            return;
        }
        if self.book.refs_of(seat) > 0 {
            self.live.indices += added as i64;
        }
        self.publish(seat);
        self.shared.lod_epoch.fetch_add(1, Release);
        if self.ranges[seat].fixed {
            self.shared.static_lod_epoch.fetch_add(1, Release);
        }
    }
    /// A level that found no room is tried again when there is some; its range draws the one before it until then.
    fn keep_unplaced(&mut self, job: LodJob) {
        if job.levels.iter().any(|l| !l.is_empty()) {
            // the mesh itself is not needed for that
            self.levels.no_room.push_back(LodJob { indices: Vec::new(), positions: Vec::new(), uv: Vec::new(), room: Vec::new(), ..job });
        }
    }
    /// The same of levels that came with their mesh.
    pub(super) fn keep_refused(&mut self, seat: usize, runs: [RunIn<'_>; 2]) {
        let mut job = LodJob::new(self.where_is(seat), &Mesh::default(), &[]);
        for (k, run) in runs.into_iter().enumerate().filter(|(k, _)| self.ranges[seat].runs[k + 1].count == 0) {
            (job.levels[k], job.gains[k]) = (run.indices.to_vec(), run.gain);
        }
        self.keep_unplaced(job);
    }
}
