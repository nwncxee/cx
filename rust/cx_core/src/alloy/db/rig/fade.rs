//! A light that is gone fades out over a few frames.

use alloc::vec::Vec;

use super::Rows;
use crate::alloy::scene::{SCENE_MAX_GHOSTS, scene_ghost_scale_k};

/// A row as the last frame had it.
#[derive(Clone, Copy, Default)]
struct Past {
    id: i64,
    pos_range: [f32; 4],
    colour: [f32; 3],
    ambient: u8,
}

/// One that is fading.
#[derive(Clone, Copy, Default)]
struct Ghost {
    was: Past,
    left: i32,
}

/// What of a ghost is to be seen this frame.
pub(super) struct Shown {
    pub id: i64,
    pub pos: [f32; 3],
    pub reach: f32,
    pub colour: [f32; 3],
    pub ambient: bool,
}

#[derive(Default)]
pub(super) struct Fades {
    past: Vec<Past>,
    ghosts: [Ghost; SCENE_MAX_GHOSTS],
    count: usize,
}

/// Whether `id` is among `now`, looked for first where the last one was found and one: two frames mostly have their lights in one order.
fn among(id: i64, now: &[i64], next: &mut usize) -> bool {
    for k in [*next, *next + 1] {
        if now.get(k) == Some(&id) {
            *next = k + 1;
            return true;
        }
    }
    let Some(k) = now.iter().position(|o| *o == id) else { return false };
    *next = k + 1;
    true
}

impl Fades {
    pub fn clear(&mut self) {
        self.past.clear();
        self.count = 0;
    }

    /// The rows `flames` flickered since the last [`step`](Self::step): who of them goes now fades from what it was last.
    pub fn flickered(&mut self, rows: &Rows, flames: impl Iterator<Item = usize>) {
        for k in flames {
            if let Some(was) = self.past.get_mut(k).filter(|was| was.id == rows.id[k]) {
                (was.pos_range, was.colour) = (rows.pos_range[k], rows.colour[k]);
            }
        }
    }

    /// Ages those that fade and takes those that went, `rows` having `n` lights now; how many fade. When more would than there is room
    /// for, an area went and none does.
    pub fn step(&mut self, rows: &Rows, n: usize, frames: i32) -> usize {
        let now = &rows.id[..n];
        let same = self.count == 0 && self.past.len() == n && self.past.iter().zip(now).all(|(a, b)| a.id == *b);
        if frames <= 0 {
            self.count = 0;
        } else if !same {
            let mut kept = 0;
            for k in 0..self.count {
                let mut g = self.ghosts[k];
                g.left -= 1;
                if g.left > 0 && !among(g.was.id, now, &mut 0) {
                    g.left = g.left.min(frames);
                    self.ghosts[kept] = g;
                    kept += 1;
                }
            }
            let mut next = 0;
            for was in &self.past {
                if among(was.id, now, &mut next) {
                    continue;
                }
                if kept == SCENE_MAX_GHOSTS {
                    kept = 0;
                    break;
                }
                self.ghosts[kept] = Ghost { was: *was, left: frames };
                kept += 1;
            }
            self.count = kept;
        }
        self.past.clear();
        self.past.extend((0..n).map(|k| Past { id: now[k], pos_range: rows.pos_range[k], colour: rows.colour[k], ambient: rows.ambient[k] }));
        self.count
    }

    pub fn shown(&self, k: usize, frames: i32) -> Shown {
        let Ghost { was, left } = self.ghosts[k];
        let k = scene_ghost_scale_k(left, frames);
        let [x, y, z, w] = was.pos_range;
        Shown { id: was.id, pos: [x, y, z], reach: w * k, colour: was.colour.map(|c| c * k), ambient: was.ambient != 0 }
    }
}
