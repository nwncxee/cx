//! The glass pass's decisions (`cx_alloy::glass` records it): how many mips its copy of the scene has, and in which
//! order and in how many layers its panes are drawn.
//!
//! A pane shows a copy of the scene taken before it, bent and tinted, in place of what is behind it. Two panes that
//! overlap on screen therefore need a copy between them, or the nearer one wipes the farther one out. Panes that do
//! not overlap share a copy, so the count follows the longest run of overlapping panes, not the number of panes.

use alloc::vec::Vec;

/// The most layers a frame is drawn in, whatever is asked for.
pub const MAX_LAYERS: usize = 8;
/// Panes sorted into layers; a frame with more draws them all in one.
pub const MAX_PANES: usize = 256;
/// The copy's mips: the blur at roughness 1 is as wide as a texel of the last.
pub const MAX_MIPS: i32 = 7;
/// Closest view depth at which a corner still projects.
const NEAR: f32 = 0.01;

/// One pane: its batch, and its box in the world.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Pane {
    pub lo: [f32; 3],
    pub batch: i32,
    pub hi: [f32; 3],
    pub _pad: i32,
}

/// Where a pane is on screen, in clip units, and how far away.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Seen {
    lo: [f32; 2],
    hi: [f32; 2],
    depth: f32,
    batch: i32,
    layer: u8,
}

/// The planner's owner: its working set, reused so that a frame allocates nothing.
#[derive(Debug, Default)]
pub struct PlanState {
    seen: Vec<Seen>,
}

/// How many mips a copy of a `w` x `h` scene has.
pub fn mips(w: i32, h: i32) -> i32 {
    let side = w.min(h).max(1);
    (31 - side.leading_zeros() as i32).clamp(1, MAX_MIPS)
}

/// `p` through the row-major view-projection `m` (`v * M`).
fn clip(m: &[f32; 16], p: [f32; 3]) -> [f32; 4] {
    core::array::from_fn(|c| p[0] * m[c] + p[1] * m[4 + c] + p[2] * m[8 + c] + m[12 + c])
}

fn see(m: &[f32; 16], p: &Pane) -> Seen {
    let mid = core::array::from_fn(|k| 0.5 * (p.lo[k] + p.hi[k]));
    let depth = clip(m, mid)[3];
    let mut s = Seen { lo: [f32::MAX; 2], hi: [f32::MIN; 2], depth: if depth.is_finite() { depth } else { 0.0 }, batch: p.batch, layer: 0 };
    for corner in 0..8 {
        let at = core::array::from_fn(|k| if corner >> k & 1 == 0 { p.lo[k] } else { p.hi[k] });
        let c = clip(m, at);
        if !(c[3] > NEAR) {
            // past the eye: anywhere on screen
            (s.lo, s.hi) = ([f32::MIN; 2], [f32::MAX; 2]);
            break;
        }
        for k in 0..2 {
            let v = c[k] / c[3];
            (s.lo[k], s.hi[k]) = (s.lo[k].min(v), s.hi[k].max(v));
        }
    }
    s
}

fn overlap(a: &Seen, b: &Seen) -> bool {
    (0..2).all(|k| a.lo[k] < b.hi[k] && b.lo[k] < a.hi[k])
}

impl PlanState {
    pub const fn new() -> Self {
        Self { seen: Vec::new() }
    }

    /// Writes `panes`' batches far to near into `order` and each layer's end in it into `ends`, and answers how many
    /// layers there are. The nearest panes get copies of their own first: the farthest of a run longer than `layers`
    /// share one.
    pub fn plan(&mut self, panes: &[Pane], vp: &[f32; 16], layers: usize, order: &mut [i32], ends: &mut [i32; MAX_LAYERS]) -> usize {
        if panes.is_empty() || order.len() < panes.len() {
            return 0;
        }
        let layers = if panes.len() > MAX_PANES { 1 } else { layers.clamp(1, MAX_LAYERS) };
        self.seen.clear();
        self.seen.extend(panes.iter().map(|p| see(vp, p)));
        self.seen.sort_unstable_by(|a, b| a.depth.total_cmp(&b.depth).then(b.batch.cmp(&a.batch)));
        if layers > 1 {
            for i in 1..self.seen.len() {
                let (near, rest) = self.seen.split_at_mut(i);
                let far = &mut rest[0];
                let behind = near.iter().filter(|n| overlap(n, far)).map(|n| n.layer + 1).max().unwrap_or(0);
                far.layer = behind.min(layers as u8 - 1);
            }
        }
        let deepest = self.seen.iter().map(|s| s.layer).max().unwrap_or(0);
        let (mut n, mut count) = (0, 0);
        for layer in (0..=deepest).rev() {
            for s in self.seen.iter().rev().filter(|s| s.layer == layer) {
                order[n] = s.batch;
                n += 1;
            }
            ends[count] = n as i32;
            count += 1;
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A camera at the origin down +Y: x across, z up, view depth y.
    const VP: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];

    fn pane(batch: i32, x: f32, y: f32) -> Pane {
        Pane { lo: [x - 0.4, y, -0.4], hi: [x + 0.4, y, 0.4], batch, _pad: 0 }
    }

    fn plan(panes: &[Pane], layers: usize) -> Vec<Vec<i32>> {
        let mut s = PlanState::new();
        let mut order = alloc::vec![-1; panes.len()];
        let mut ends = [0; MAX_LAYERS];
        let n = s.plan(panes, &VP, layers, &mut order, &mut ends);
        let mut from = 0;
        ends[..n]
            .iter()
            .map(|&e| {
                let run = order[from..e as usize].to_vec();
                from = e as usize;
                run
            })
            .collect()
    }

    #[test]
    fn panes_apart_on_screen_share_a_copy_far_to_near() {
        assert_eq!(plan(&[pane(3, -2.0, 4.0), pane(4, 2.0, 6.0), pane(5, 0.0, 2.0)], 4), [[4, 3, 5]]);
    }

    #[test]
    fn a_run_of_panes_takes_a_copy_each() {
        assert_eq!(plan(&[pane(0, 0.0, 2.0), pane(1, 0.0, 6.0), pane(2, 0.0, 4.0)], 4), [[1], [2], [0]]);
    }

    #[test]
    fn past_the_budget_the_farthest_share_one() {
        let run: Vec<Pane> = (0..4).map(|k| pane(k, 0.0, 2.0 + k as f32)).collect();
        assert_eq!(plan(&run, 2), [alloc::vec![3, 2, 1], alloc::vec![0]]);
        assert_eq!(plan(&run, 1), [[3, 2, 1, 0]]);
    }

    #[test]
    fn a_pane_round_the_eye_is_over_everything() {
        let near = Pane { lo: [-0.1, -1.0, -0.1], hi: [0.1, 1.0, 0.1], batch: 9, _pad: 0 };
        assert_eq!(plan(&[near, pane(1, 5.0, 6.0)], 4), [[1], [9]]);
    }

    #[test]
    fn too_many_panes_draw_in_one_layer_and_none_in_none() {
        let many: Vec<Pane> = (0..MAX_PANES as i32 + 1).map(|k| pane(k, 0.0, 2.0 + k as f32)).collect();
        let got = plan(&many, 4);
        assert_eq!((got.len(), got[0].len(), got[0][0]), (1, many.len(), MAX_PANES as i32));
        assert!(plan(&[], 4).is_empty());
    }

    #[test]
    fn the_copy_has_mips_for_its_size() {
        assert_eq!([mips(1, 1), mips(64, 8), mips(1920, 1080), mips(7680, 4320)], [1, 3, 7, 7]);
    }
}
