//! Which ambient-class lights (tile lights) are baked into the light volume, and the grid that volume is laid on.
//!
//! An ambient-class light adds `colour * attenuation` with no normal, shadow or view term, so the sum of the ones that
//! hold still is a function of world position alone: the host fills a 3D texture with it once and every deferred pixel
//! takes one sample instead of walking each light. A light that changes is walked live until it has held still again.

use alloc::vec::Vec;

/// Frames a light must hold still before it is baked, and the least time between two fills that only add lights.
pub const VOLUME_MIN_STABLE: u32 = 30;
/// Ceiling on the wait of a light that keeps leaving the bake.
pub const VOLUME_MAX_STABLE: u32 = 3600;
/// What each departure multiplies a light's wait by, up to the ceiling.
pub const VOLUME_BACKOFF: u32 = 4;
/// Finest cell edge in metres.
pub const VOLUME_MIN_CELL: f32 = 0.4;
/// Coarsest cell edge that still resolves a light's rim; an area that needs a larger one keeps its lights live.
pub const VOLUME_MAX_CELL: f32 = 1.0;
/// Texels the volume may hold (64 MiB of RGBA16F).
pub const VOLUME_MAX_TEXELS: u64 = 8 * 1024 * 1024;
/// Texels one axis may hold: the 3D image limit every desktop device reports.
pub const VOLUME_MAX_DIM: u32 = 2048;
/// Unlit cells kept round the lights' reach on each side, so a clamped sample reads zero.
const VOLUME_PAD_CELLS: f32 = 1.0;

/// One frame's verdict for the host.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightVolumeOut {
    /// World corner of texel (0, 0, 0).
    pub origin: [f32; 3],
    /// Cell edge in metres.
    pub cell: f32,
    pub dims: [i32; 3],
    /// Lights left at the front of the order: the ones still walked.
    pub live: i32,
    /// Lights moved to the back of the order: the ones the volume holds.
    pub baked: i32,
    /// Changes whenever the baked set or its grid does.
    pub generation: u32,
}

/// The grid for lights reaching from `lo` to `hi`, or `None` when no allowed cell size fits the budget.
pub fn light_volume_layout(lo: [f32; 3], hi: [f32; 3]) -> Option<([f32; 3], f32, [i32; 3])> {
    if !(0..3).all(|a| lo[a].is_finite() && hi[a].is_finite() && hi[a] > lo[a]) {
        return None;
    }
    let mut cell = VOLUME_MIN_CELL;
    loop {
        let mut dims = [0i32; 3];
        let mut texels = 1u64;
        let mut fits = true;
        for a in 0..3 {
            let n = (hi[a] - lo[a]) / cell + 2.0 * VOLUME_PAD_CELLS;
            if n >= VOLUME_MAX_DIM as f32 {
                fits = false;
                break;
            }
            let d = n as u32 + 1;
            dims[a] = d as i32;
            texels *= u64::from(d);
        }
        if fits && texels <= VOLUME_MAX_TEXELS {
            let pad = VOLUME_PAD_CELLS * cell;
            return Some(([lo[0] - pad, lo[1] - pad, lo[2] - pad], cell, dims));
        }
        if cell >= VOLUME_MAX_CELL {
            return None;
        }
        cell = (cell * 1.1).min(VOLUME_MAX_CELL);
    }
}

/// [`Track::gone`] of an entry this frame's snapshot has taken over.
const SEEN: u32 = u32::MAX;

#[derive(Clone, Copy, Debug)]
struct Track {
    id: u64,
    pos_range: [f32; 4],
    color: [f32; 3],
    /// Frames this light has held still.
    stable: u32,
    /// Frames it must hold still before it is baked.
    need: u32,
    /// Frames since the light was last in the snapshot.
    gone: u32,
    baked: bool,
}

/// One frame's lights, one entry per light in every slice.
#[derive(Clone, Copy, Debug)]
pub struct LightSnapshot<'a> {
    pub ids: &'a [u64],
    pub pos_ranges: &'a [[f32; 4]],
    pub colors: &'a [[f32; 3]],
    pub ambients: &'a [u8],
}

/// The lights seen last frame in snapshot order, then the ones that left within [`VOLUME_MAX_STABLE`] frames: one that
/// comes and goes keeps the wait it has earned.
#[derive(Debug, Default)]
pub struct LightVolumeSet {
    tracks: Vec<Track>,
    next: Vec<Track>,
    tail: Vec<i32>,
    out: LightVolumeOut,
    reach: f32,
    since_fill: u32,
}

/// Whether the volume can hold this light: ambient class, lit, and adding light rather than taking it.
fn eligible(pos_range: [f32; 4], color: [f32; 3], ambient: bool) -> bool {
    ambient
        && pos_range.iter().all(|v| v.is_finite())
        && pos_range[3] > 0.0
        && color.iter().all(|v| v.is_finite() && *v >= 0.0)
}

impl LightVolumeSet {
    pub const fn new() -> Self {
        Self {
            tracks: Vec::new(),
            next: Vec::new(),
            tail: Vec::new(),
            out: LightVolumeOut {
                origin: [0.0; 3],
                cell: 0.0,
                dims: [0; 3],
                live: 0,
                baked: 0,
                generation: 0,
            },
            reach: 0.0,
            since_fill: 0,
        }
    }

    /// Where `id` sits in last frame's lights; `hint` follows an unchanged order in one step.
    fn find(&self, id: u64, hint: &mut usize) -> Option<usize> {
        let n = self.tracks.len();
        let at = (0..n)
            .map(|k| (*hint + k) % n)
            .find(|&k| self.tracks[k].id == id && self.tracks[k].gone != SEEN)?;
        *hint = at + 1;
        Some(at)
    }

    /// Take this frame's lights, decide which are baked, and move those to the back of `order` (indices into the
    /// snapshot). `reach` is the share of a light's radius that lights; `enabled` false bakes none.
    pub fn step(
        &mut self,
        lights: LightSnapshot<'_>,
        reach: f32,
        enabled: bool,
        order: &mut [i32],
    ) -> LightVolumeOut {
        let n = lights
            .ids
            .len()
            .min(lights.pos_ranges.len())
            .min(lights.colors.len())
            .min(lights.ambients.len());
        let reach = if reach > 0.0 { reach.min(1.0) } else { 1.0 };
        let had = self.tracks.iter().filter(|t| t.baked).count();
        self.since_fill = self.since_fill.saturating_add(1);
        self.next.clear();
        let mut hint = 0usize;
        let mut kept = 0usize;
        let mut waiting = false;
        for i in 0..n {
            let (id, pos_range, color) = (lights.ids[i], lights.pos_ranges[i], lights.colors[i]);
            let mut t = Track {
                id,
                pos_range,
                color,
                stable: 0,
                need: VOLUME_MIN_STABLE,
                gone: 0,
                baked: false,
            };
            if let Some(k) = self.find(id, &mut hint) {
                let was = self.tracks[k];
                t.need = was.need;
                self.tracks[k].gone = SEEN;
                if was.gone == 0 && was.pos_range == pos_range && was.color == color {
                    t.stable = was.stable.saturating_add(1);
                    t.baked = was.baked;
                } else if was.baked {
                    t.need = was
                        .need
                        .saturating_mul(VOLUME_BACKOFF)
                        .min(VOLUME_MAX_STABLE);
                }
            }
            if !enabled || !eligible(pos_range, color, lights.ambients[i] != 0) {
                t.baked = false;
            } else if !t.baked && t.stable >= t.need {
                waiting = true;
            }
            kept += usize::from(t.baked);
            self.next.push(t);
        }
        for was in &self.tracks {
            if was.gone >= VOLUME_MAX_STABLE {
                continue;
            }
            let mut t = *was;
            if t.baked {
                t.need = t.need.saturating_mul(VOLUME_BACKOFF).min(VOLUME_MAX_STABLE);
            }
            t.stable = 0;
            t.baked = false;
            t.gone += 1;
            self.next.push(t);
        }
        core::mem::swap(&mut self.tracks, &mut self.next);

        let lost = kept != had;
        let joins = waiting && (lost || self.since_fill >= VOLUME_MIN_STABLE);
        if lost || joins || (kept > 0 && reach != self.reach) {
            self.rebuild(reach, joins, &lights);
        }
        self.partition(order);
        self.out
    }

    fn rebuild(&mut self, reach: f32, joins: bool, lights: &LightSnapshot<'_>) {
        self.reach = reach;
        self.since_fill = 0;
        self.out.generation = self.out.generation.wrapping_add(1);
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        let mut baked = 0i32;
        for (i, t) in self.tracks.iter_mut().enumerate().take(lights.ids.len()) {
            if joins
                && !t.baked
                && t.stable >= t.need
                && eligible(t.pos_range, t.color, lights.ambients[i] != 0)
            {
                t.baked = true;
            }
            if !t.baked {
                continue;
            }
            baked += 1;
            let r = t.pos_range[3] * reach;
            for a in 0..3 {
                lo[a] = lo[a].min(t.pos_range[a] - r);
                hi[a] = hi[a].max(t.pos_range[a] + r);
            }
        }
        match light_volume_layout(lo, hi) {
            Some((origin, cell, dims)) => {
                self.out.origin = origin;
                self.out.cell = cell;
                self.out.dims = dims;
                self.out.baked = baked;
            }
            None => {
                self.out.baked = 0;
                for t in &mut self.tracks {
                    // an area too large for the grid is not asked again every few frames
                    if t.baked {
                        t.need = t.need.saturating_mul(VOLUME_BACKOFF).min(VOLUME_MAX_STABLE);
                        t.stable = 0;
                    }
                    t.baked = false;
                }
            }
        }
    }

    /// The live lights to the front of `order` and the baked ones behind them, each run in the order it came.
    fn partition(&mut self, order: &mut [i32]) {
        if self.out.baked == 0 {
            self.out.live = order.len() as i32;
            return;
        }
        self.tail.clear();
        let mut live = 0usize;
        for k in 0..order.len() {
            let i = order[k];
            let baked = usize::try_from(i)
                .ok()
                .and_then(|i| self.tracks.get(i))
                .is_some_and(|t| t.baked);
            if baked {
                self.tail.push(i);
            } else {
                order[live] = i;
                live += 1;
            }
        }
        order[live..].copy_from_slice(&self.tail);
        self.out.live = live as i32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rig {
        ids: Vec<u64>,
        pos: Vec<[f32; 4]>,
        col: Vec<[f32; 3]>,
        amb: Vec<u8>,
        set: LightVolumeSet,
    }

    impl Rig {
        /// Three tile lights in a row and one placed light.
        fn new() -> Self {
            Self {
                ids: alloc::vec![1, 2, 3, 4],
                pos: alloc::vec![
                    [5.0, 5.0, 3.0, 10.0],
                    [15.0, 5.0, 3.0, 10.0],
                    [25.0, 5.0, 3.0, 10.0],
                    [8.0, 8.0, 2.0, 12.0],
                ],
                col: alloc::vec![[0.5, 0.4, 0.3]; 4],
                amb: alloc::vec![1, 1, 1, 0],
                set: LightVolumeSet::new(),
            }
        }

        fn step(&mut self, enabled: bool) -> (LightVolumeOut, Vec<i32>) {
            let mut order: Vec<i32> = (0..self.ids.len() as i32).rev().collect();
            let snap = LightSnapshot {
                ids: &self.ids,
                pos_ranges: &self.pos,
                colors: &self.col,
                ambients: &self.amb,
            };
            let out = self.set.step(snap, 0.65, enabled, &mut order);
            (out, order)
        }

        fn settle(&mut self) -> (LightVolumeOut, Vec<i32>) {
            for _ in 0..=VOLUME_MIN_STABLE {
                self.step(true);
            }
            self.step(true)
        }
    }

    #[test]
    fn steady_tile_lights_bake_and_leave_the_live_run() {
        let mut r = Rig::new();
        let (first, order) = r.step(true);
        assert_eq!((first.baked, first.live), (0, 4));
        assert_eq!(order, [3, 2, 1, 0]);
        let (out, order) = r.settle();
        assert_eq!((out.baked, out.live), (3, 1));
        assert_eq!(
            order,
            [3, 2, 1, 0],
            "the placed light leads, the baked run keeps its order"
        );
        // the grid covers every light's reach with unlit cells round it
        for a in 0..3 {
            let top = out.origin[a] + out.cell * out.dims[a] as f32;
            for p in &r.pos[..3] {
                assert!(out.origin[a] <= p[a] - 6.5 - out.cell * 0.99);
                assert!(top >= p[a] + 6.5 + out.cell * 0.99);
            }
        }
        let gen0 = out.generation;
        for _ in 0..200 {
            assert_eq!(
                r.step(true).0.generation,
                gen0,
                "a still set is filled once"
            );
        }
    }

    #[test]
    fn a_changed_light_leaves_at_once_and_waits_longer_each_time() {
        let mut r = Rig::new();
        let base = r.settle().0;
        r.col[1] = [0.9, 0.1, 0.1];
        let (out, order) = r.step(true);
        assert_eq!((out.baked, out.live), (2, 2));
        assert_ne!(out.generation, base.generation);
        assert_eq!(order, [3, 1, 2, 0]);
        for _ in 0..(VOLUME_BACKOFF * VOLUME_MIN_STABLE - 1) {
            assert_eq!(r.step(true).0.baked, 2);
        }
        for _ in 0..VOLUME_MIN_STABLE {
            r.step(true);
        }
        assert_eq!(r.step(true).0.baked, 3);
    }

    #[test]
    fn a_flickering_light_never_bakes() {
        let mut r = Rig::new();
        for f in 0..500u32 {
            r.col[0][0] = 0.5 + (f % 7) as f32 * 0.01;
            r.step(true);
        }
        assert_eq!(r.step(true).0.baked, 2);
        assert_eq!(r.set.tracks[0].need, VOLUME_MIN_STABLE);
    }

    #[test]
    fn a_light_that_comes_and_goes_keeps_its_wait() {
        let mut r = Rig::new();
        r.settle();
        for round in 1..=3u32 {
            let (id, pos, col) = (r.ids.remove(0), r.pos.remove(0), r.col.remove(0));
            r.amb.remove(0);
            assert_eq!(r.step(true).0.baked, 2);
            r.ids.insert(0, id);
            r.pos.insert(0, pos);
            r.col.insert(0, col);
            r.amb.insert(0, 1);
            let need = VOLUME_MIN_STABLE * VOLUME_BACKOFF.pow(round);
            for _ in 0..need {
                assert_eq!(r.step(true).0.baked, 2, "round {round}");
            }
            for _ in 0..=VOLUME_MIN_STABLE {
                r.step(true);
            }
            assert_eq!(r.step(true).0.baked, 3, "round {round}");
        }
        let kept = r.set.tracks.len();
        assert_eq!(kept, 4, "a light that came back leaves no second entry");
    }

    #[test]
    fn departures_negative_lights_and_the_switch() {
        let mut r = Rig::new();
        r.col[2] = [-0.5, 0.0, 0.0];
        assert_eq!(r.settle().0.baked, 2);
        r.ids.remove(0);
        r.pos.remove(0);
        r.col.remove(0);
        r.amb.remove(0);
        assert_eq!(r.step(true).0.baked, 1);
        let off = r.step(false).0;
        assert_eq!((off.baked, off.live), (0, 3));
        // the lights held still all along, so the switch back on waits only for the fill spacing
        for _ in 0..VOLUME_MIN_STABLE {
            r.step(true);
        }
        assert_eq!(r.step(true).0.baked, 1);
        r.ids.clear();
        assert_eq!(r.step(true).0.baked, 0);
    }

    #[test]
    fn the_grid_stays_inside_its_budget() {
        let (_, cell, dims) = light_volume_layout([0.0; 3], [20.0, 20.0, 10.0]).unwrap();
        assert_eq!(cell, VOLUME_MIN_CELL);
        assert!(dims[0] >= 52 && dims[2] >= 27);
        // the largest area the game allows, 32 x 32 tiles
        let (_, cell, dims) =
            light_volume_layout([-10.0, -10.0, -6.0], [330.0, 330.0, 14.0]).unwrap();
        let texels: u64 = dims.iter().map(|d| *d as u64).product();
        assert!(texels <= VOLUME_MAX_TEXELS && cell < VOLUME_MAX_CELL);
        assert!(light_volume_layout([0.0; 3], [3000.0, 3000.0, 100.0]).is_none());
        assert!(light_volume_layout([0.0; 3], [f32::NAN, 1.0, 1.0]).is_none());
        assert!(light_volume_layout([0.0; 3], [0.0; 3]).is_none());
    }

    #[test]
    fn an_area_too_large_for_the_grid_keeps_its_lights() {
        let mut r = Rig::new();
        r.pos[2] = [5000.0, 5000.0, 500.0, 10.0];
        let (out, _) = r.settle();
        assert_eq!((out.baked, out.live), (0, 4));
        let quiet = out.generation;
        for _ in 0..VOLUME_MIN_STABLE {
            r.step(true);
        }
        assert_eq!(r.step(true).0.generation, quiet, "a refused grid backs off");
    }
}
