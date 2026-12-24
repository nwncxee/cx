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
    /// The two levels; empty where a level would save too little.
    pub levels: [Vec<u16>; 2],
    pub gains: [u8; 2],
}

impl LodJob {
    pub(super) fn new(at: At, mesh: &Mesh<'_>, indices: &[u16]) -> Self {
        let uv = if mesh.uv[0].len() == mesh.positions.len() { mesh.uv[0].to_vec() } else { Vec::new() };
        Self { at, indices: indices.to_vec(), positions: mesh.positions.to_vec(), uv, levels: Default::default(), gains: [0; 2] }
    }
}

#[derive(Default)]
pub(super) struct Levels {
    pub waiting: VecDeque<LodJob>,
    done: VecDeque<LodJob>,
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

    pub(super) fn drain_levels(&mut self) {
        while let Some(LodJob { at, levels, gains, .. }) = self.levels.done.pop_front() {
            let Some(seat) = self.still(at) else { continue };
            if self.ranges[seat].runs[1..].iter().any(|r| r.count > 0) {
                continue;
            }
            for k in 0..2 {
                self.ranges[seat].runs[k + 1] = self.place_level(RunIn { indices: &levels[k], gain: gains[k] });
            }
            let added: usize = self.ranges[seat].runs[1..].iter().map(|r| r.count).sum();
            if added == 0 {
                continue;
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
    }
}
