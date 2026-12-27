//! The frame's movers by whom they belong to: the twenty parts of a creature are asked after as one or two spheres, by every light.

use alloc::boxed::Box;
use alloc::vec;

use super::{Casters, Kept, Sphere};
use crate::alloy::db::arena::layout::sqrt;

/// A sphere that would grow past this by taking a part in does not: the part gets one of its own, so that two that lie apart do not
/// claim all that is between them.
pub const WIDEST: f32 = 5.0;

pub(super) struct Clusters {
    /// Of who moves, for the views of the moving ones; and of who moved or came.
    pub moving: Kept<[Sphere]>,
    pub events: Kept<[Sphere]>,
    /// By object: the last gathering it was met in, and its sphere there.
    met: Box<[(i32, i32)]>,
    pub gathering: i32,
}

impl Clusters {
    pub fn new(objects: usize, casters: usize) -> Self {
        // SAFETY: numbers, for which all zeros is a value.
        let (moving, events) = unsafe { (Kept::zeroed(casters), Kept::zeroed(casters)) };
        Self { moving, events, met: vec![(0, 0); objects].into(), gathering: 0 }
    }
}

/// What a part and the sphere it may join come to.
fn join(s: &Sphere, [x, y, z, r]: [f32; 4]) -> Option<Sphere> {
    let (dx, dy, dz) = (x - s.cx, y - s.cy, z - s.cz);
    let far2 = dx * dx + dy * dy + dz * dz;
    let own = s.radius;
    if own >= r {
        let more = own - r;
        if far2 <= more * more {
            return Some(*s);
        }
    } else {
        let more = r - own;
        if far2 <= more * more {
            return Some(Sphere { cx: x, cy: y, cz: z, radius: r });
        }
    }
    let far = sqrt(far2);
    let radius = 0.5 * (far + own + r);
    let padded = radius * 1.0001 + 1e-5;
    (padded <= WIDEST).then(|| {
        let t = if far > 1e-6 { (radius - own) / far } else { 0.0 };
        Sphere { cx: s.cx + dx * t, cy: s.cy + dy * t, cz: s.cz + dz * t, radius: padded }
    })
}

impl Casters {
    /// Gathers this frame's movers. One smaller than `least` that is no creature's bakes nothing by moving: a flame, a lantern.
    pub(super) fn gather_spheres(&mut self, least: f32) {
        self.head.moving_spheres = self.gather(true, least);
        self.head.event_spheres = self.gather(false, least);
    }

    fn gather(&mut self, moving: bool, least: f32) -> i32 {
        let (list, n) = if moving { (&self.moving, self.head.moving) } else { (&self.movers, self.head.movers) };
        if n <= 0 {
            return 0;
        }
        let c = &mut self.clusters;
        c.gathering = c.gathering.wrapping_add(1);
        if c.gathering == 0 {
            c.met.fill((0, 0));
            c.gathering = 1;
        }
        let to = if moving { &mut c.moving } else { &mut c.events };
        let mut out = 0;
        for i in &list[..n as usize] {
            let row = &self.rows[*i as usize];
            let s = row.sphere;
            if !(s[0] + s[1] + s[2] + s[3]).is_finite() {
                self.head.counts.not_finite += i64::from(moving);
                continue;
            }
            if row.creature == 0 && (moving || row.skinned == 0) && s[3] < least {
                continue;
            }
            let own = Sphere { cx: s[0], cy: s[1], cz: s[2], radius: s[3] };
            // Object 0 is nobody.
            let met = usize::try_from(row.object).ok().filter(|o| *o > 0).and_then(|o| c.met.get_mut(o));
            if let Some(met) = met {
                if met.0 != c.gathering {
                    *met = (c.gathering, out);
                } else if let Some(both) = join(&to[met.1 as usize], s) {
                    to[met.1 as usize] = both;
                    continue;
                }
            }
            to[out as usize] = own;
            out += 1;
        }
        out
    }
}
