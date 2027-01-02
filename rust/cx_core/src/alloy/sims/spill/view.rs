//! A page of film on the screen: the pixels it can cover, and how a pixel there finds its place in the world.

use super::field::{CELL, PAGE};
use super::walls::Frame;
use crate::math::scalar::clamp_f32;

/// What one page's dispatch is told (`CxSpillPush`, `cx_spill_cs.glsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PagePush {
    /// The ray of pixel (0, 0) one metre of view depth long, from the eye; w is the projection's M33.
    pub ray: [f32; 4],
    /// What a pixel to the right adds; w is the projection's M43.
    pub ray_x: [f32; 4],
    /// What a pixel down adds; w is the eye's height, or how far out of the wall it is.
    pub ray_y: [f32; 4],
    /// The page's least corner from the eye; its slot.
    pub page: [f32; 4],
    /// The pixels, from and past.
    pub rect: [i32; 4],
    /// The way out of the wall it lies on, and 1; 0 for the ground. w is how high snow may stand over the ground with the film
    /// on top of it.
    pub over: [f32; 4],
}

/// The frame's view, as the pages are laid out under it.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// clip x, y and w of a direction from the eye.
    clip: [[f32; 3]; 3],
    eye: [f32; 3],
    size: [f32; 2],
    ray: [[f32; 3]; 3],
    depth: [f32; 2],
    snow: f32,
}

/// Nearer than this a corner has no place on the screen, m.
const NEAR: f32 = 0.05;
/// Farther than this a film a cell wide is less than a pixel, m.
const FAR: f32 = 80.0;

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

impl View {
    /// `vp` moves row vectors of the world into the clip space of a perspective whose third row is `depth` (M33, M43).
    /// None for a view that is no such thing.
    pub fn new(vp: &[f32; 16], eye: [f32; 3], depth: [f32; 2], size: [f32; 2]) -> Option<Self> {
        let clip = [0, 1, 3].map(|c| [vp[c], vp[4 + c], vp[8 + c]]);
        let det = dot(clip[0], cross(clip[1], clip[2]));
        if !det.is_finite() || det.abs() < 1e-12 || !(size[0] >= 1.0 && size[1] >= 1.0) {
            return None;
        }
        // the inverse's columns: what one unit of clip x, y and w is in the world
        let inv = [cross(clip[1], clip[2]), cross(clip[2], clip[0]), cross(clip[0], clip[1])].map(|c| c.map(|v| v / det));
        let (sx, sy) = (2.0 / size[0], 2.0 / size[1]);
        let at = |k: usize| (0.5 * sx - 1.0) * inv[0][k] + (0.5 * sy - 1.0) * inv[1][k] + inv[2][k];
        let ray = [[at(0), at(1), at(2)], inv[0].map(|v| v * sx), inv[1].map(|v| v * sy)];
        Some(Self { clip, eye, size, ray, depth, snow: 0.0 })
    }

    /// The same view with snow standing up to `high` metres over the ground.
    pub fn snowed(self, high: f32) -> Self {
        Self { snow: if high.is_finite() { high.max(0.0) } else { 0.0 }, ..self }
    }

    /// The dispatch of the page at `corner` of `frame` whose surfaces lie in `span`. None for one that is not on the screen.
    pub fn page(&self, slot: u32, corner: [f32; 2], span: [f32; 2], frame: &Frame) -> Option<PagePush> {
        let eye = frame.local(self.eye);
        let low = [corner[0] - eye[0], corner[1] - eye[1], span[0] - eye[2] - 0.02];
        let side = PAGE as f32 * CELL;
        let wall = frame.over != [0.0; 2];
        let snow = if wall { 0.0 } else { self.snow };
        let high = [low[0] + side, low[1] + side, span[1] - eye[2] + 0.02 + snow];
        // from its back it is not to be seen
        if wall && low[2] >= 0.0 {
            return None;
        }
        if !(span[0] <= span[1]) {
            return None;
        }
        let (mut from, mut past) = ([f32::MAX; 2], [f32::MIN; 2]);
        let (mut behind, mut nearest) = (0, f32::MAX);
        for k in 0..8 {
            let p = frame.turned(core::array::from_fn(|a| if k >> a & 1 == 0 { low[a] } else { high[a] }));
            let w = dot(self.clip[2], p);
            nearest = nearest.min(w);
            if w < NEAR {
                behind += 1;
                continue;
            }
            for a in 0..2 {
                let at = (dot(self.clip[a], p) / w * 0.5 + 0.5) * self.size[a];
                (from[a], past[a]) = (from[a].min(at), past[a].max(at));
            }
        }
        if behind == 8 || nearest > FAR {
            return None;
        }
        if behind > 0 {
            (from, past) = ([0.0; 2], self.size);
        }
        if (0..2).any(|a| from[a] >= self.size[a] || past[a] <= 0.0) {
            return None;
        }
        let edge = |v: f32, a: usize| clamp_f32(v, 0.0, self.size[a]) as i32;
        let rect = [edge(from[0], 0), edge(from[1], 1), edge(past[0] + 1.0, 0), edge(past[1] + 1.0, 1)];
        let four = |v: [f32; 3], w: f32| [v[0], v[1], v[2], w];
        Some(PagePush {
            ray: four(self.ray[0], self.depth[0]),
            ray_x: four(self.ray[1], self.depth[1]),
            ray_y: four(self.ray[2], eye[2]),
            page: [low[0], low[1], slot as f32, 0.0],
            rect,
            over: [frame.over[0], frame.over[1], f32::from(u8::from(wall)), snow],
        })
    }
}
