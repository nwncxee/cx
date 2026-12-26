//! How coarse the two generated levels of a mesh may be: what a level aims at, and how far it may be off.
//!
//! A level takes over where the mesh is a certain size on screen, so the error that may be seen there is given in pixels
//! and is the same for a mug and for a tower. Two things show long before a silhouette does, and each has a bound of its
//! own: the texture that slides over the surface, and a surface that sinks behind one it lies on (`room`, which the
//! model parser finds: `formats::mdl`).

use super::simplify::{simplify_within, Vec2, Vec3};

pub struct Level {
    /// Share of the triangles it aims at.
    share: f32,
    /// The most a collapse may cost, as a fraction of the squared diagonal of the mesh's box.
    error: f32,
    /// The farthest a surface may move whatever the size of the mesh, in world units.
    most: f64,
    /// How wide the mesh is on screen where the level takes over: the defaults of `lod.px1` and `lod.px2`. The levels
    /// are cut once, so other values of the two scale what is seen by as much.
    px: f64,
}

pub const LEVELS: [Level; 2] = [
    Level { share: 0.5, error: 0.0004, most: 0.08, px: 550.0 },
    Level { share: 0.2, error: 0.004, most: 0.35, px: 240.0 },
];

/// Pixels a surface may move, and a texture slide over it, where the level takes over.
const SHIFT_PX: f64 = 2.0;
const SLIDE_PX: f64 = 4.0;

impl Level {
    /// The triangles it aims at, of `tris`.
    pub fn target(&self, tris: usize) -> usize {
        (tris as f32 * self.share) as usize
    }

    /// How far a surface may move on a mesh `width` across, in world units.
    pub fn shift(&self, width: f64) -> f64 {
        let seen = SHIFT_PX * width / self.px;
        if seen < self.most { seen } else { self.most }
    }

    /// The same where the mesh is to be moved as a whole, by one that knows no room of its own.
    pub fn shift_of(&self, pos: &[Vec3], room: &[f32]) -> f32 {
        room.iter().fold(self.shift(width(pos)) as f32, |least, r| if *r < least { *r } else { least })
    }

    /// Cuts the level into `out`, which is as long as `idx`. The indices written, or 0 where it would save nothing.
    pub fn cut(&self, idx: &[u16], pos: &[Vec3], uv: Option<&[Vec2]>, room: &[f32], out: &mut [u16]) -> usize {
        let (target, width) = (self.target(idx.len() / 3), width(pos));
        let slide = SLIDE_PX * width / self.px;
        simplify_within(idx, pos, uv, room, target, self.error, out, self.shift(width), f64::INFINITY, slide)
    }
}

/// Across the sphere about the middle of the box, which is what a draw is measured by.
fn width(pos: &[Vec3]) -> f64 {
    let all = || pos.iter().map(|p| [p.x, p.y, p.z]);
    let (min, max) = all().fold(([f32::MAX; 3], [f32::MIN; 3]), |(min, max), p| {
        (core::array::from_fn(|k| min[k].min(p[k])), core::array::from_fn(|k| max[k].max(p[k])))
    });
    let middle: [f64; 3] = core::array::from_fn(|k| (f64::from(min[k]) + f64::from(max[k])) * 0.5);
    let far = all().fold(0.0, |far: f64, p| {
        let d: [f64; 3] = core::array::from_fn(|k| f64::from(p[k]) - middle[k]);
        far.max(d[0] * d[0] + d[1] * d[1] + d[2] * d[2])
    });
    2.0 * crate::math::scalar::sqrt_f64(far)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use alloc::vec::Vec;

    const SIDES: usize = 24;
    const RINGS: usize = 12;

    /// A tube along x of `SIDES` by `RINGS` quads: open at both ends, its texture once around.
    fn tube(radius: impl Fn(usize) -> f32) -> (Vec<Vec3>, Vec<Vec2>, Vec<u16>) {
        let (mut pos, mut uv, mut idx) = (vec![], vec![], vec![]);
        for ring in 0..=RINGS {
            for side in 0..=SIDES {
                let turn = (side % SIDES) as f64 / SIDES as f64 * core::f64::consts::TAU;
                let (sin, cos) = (crate::math::scalar::sin_f64(turn), crate::math::scalar::sin_f64(turn + core::f64::consts::FRAC_PI_2));
                let r = radius(side % SIDES);
                pos.push(Vec3 { x: ring as f32 * 0.25, y: r * cos as f32, z: r * sin as f32 });
                uv.push(Vec2 { x: ring as f32 * 0.25, y: side as f32 / SIDES as f32 * 2.0 });
            }
        }
        for ring in 0..RINGS {
            for side in 0..SIDES {
                let a = (ring * (SIDES + 1) + side) as u16;
                let b = a + SIDES as u16 + 1;
                idx.extend([a, a + 1, b, b, a + 1, b + 1]);
            }
        }
        (pos, uv, idx)
    }

    /// The least distance from the axis of any point of the surface.
    fn thinnest(pos: &[Vec3], idx: &[u16]) -> f32 {
        let mut least = f32::MAX;
        for t in idx.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| pos[i as usize]);
            for (u, v, w) in [(0.5, 0.5, 0.0), (0.0, 0.5, 0.5), (0.5, 0.0, 0.5), (0.34, 0.33, 0.33)] {
                let (y, z) = (a.y * u + b.y * v + c.y * w, a.z * u + b.z * v + c.z * w);
                least = least.min(crate::math::scalar::sqrt_f32(y * y + z * z));
            }
        }
        least
    }

    #[test]
    fn a_surface_moves_two_pixels_where_the_level_takes_over() {
        let [near, far] = LEVELS;
        assert!((near.shift(5.5) - 0.02).abs() < 1e-9);
        assert!((far.shift(2.4) - 0.02).abs() < 1e-9);
        assert_eq!((near.shift(1000.0), far.shift(1000.0)), (0.08, 0.35), "a tower's too, up to the most");
    }

    /// Bark a few millimetres off the wood under it, as the fallen timber has it.
    #[test]
    fn a_shell_stays_outside_its_core() {
        let knots = |side: usize| if side % 3 == 0 { 0.3 } else { 0.29 };
        let (pos, uv, idx) = tube(knots);
        let mut out = vec![0; idx.len()];
        let far = &LEVELS[1];
        let free = far.cut(&idx, &pos, Some(&uv), &[], &mut out);
        assert!(free > 0 && free < idx.len());
        let sunk = thinnest(&pos, &out[..free]);
        let room = vec![0.001; pos.len()];
        let held = far.cut(&idx, &pos, Some(&uv), &room, &mut out);
        assert!(held > 0 && held < idx.len(), "the tube is straight along its axis, which costs no room");
        let whole = thinnest(&pos, &idx);
        assert!(sunk < whole - 0.002, "else the check below says nothing: {sunk} of {whole}");
        assert!(thinnest(&pos, &out[..held]) >= whole - 0.0011);
    }

    #[test]
    fn a_mesh_moved_as_a_whole_has_the_least_room_of_all() {
        let pos = [Vec3::default(), Vec3 { x: 2.4, y: 0.0, z: 0.0 }];
        assert!((LEVELS[1].shift_of(&pos, &[]) - 0.02).abs() < 1e-6);
        assert_eq!(LEVELS[1].shift_of(&pos, &[f32::INFINITY, 0.004]), 0.004);
    }
}
