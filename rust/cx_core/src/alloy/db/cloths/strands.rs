//! What the boxes of a wearer's rigid parts do not say of what is in a strand's way (docs/spec/dangly-motions.md, section 5c): where a skin is drawn
//! instead of one, the limb of the skeleton that is under it, and the box of what each bone of that skin moves, which a robe's skirt is wider by. And of
//! a strand that is a sheet, which way is away from its wearer.

use super::body::Body;
use super::facts::{Rig, vecs};
use crate::alloy::db::skins::{Need, bone, placed};
use crate::alloy::db::steps::limbs::{MESHES, Skeleton, leg};
use crate::alloy::db::steps::{World, index};
use crate::alloy::db::transforms::V3;
use crate::alloy::sims::sheet::Sheet;
use crate::alloy::sims::types::DANGLY_BODY_MIN_RADIUS;
use crate::math::{v3_add, v3_dot, v3_len, v3_norm, v3_scale, v3_sub};

/// A part of the wearer that is drawn.
#[derive(Clone, Copy, Debug)]
pub(super) struct Offer {
    pub part: usize,
    pub made: Made,
}

/// What was made of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Made {
    Capsule(usize),
    /// Nothing, for it is no limb or there was no room.
    Nothing,
    /// Nothing yet, for it is a skin.
    Skin,
}

/// Whose way it is.
#[derive(Clone, Copy, Debug)]
pub(super) struct Strand {
    pub wearer: u32,
    /// The strand, and its middle as it was made.
    pub part: usize,
    pub mid: V3,
    /// It is as wide as a cloak.
    pub wide: bool,
}

impl Strand {
    pub(super) fn new(wearer: u32, part: usize, rig: &Rig) -> Self {
        let ends = rig.rest.first().zip(rig.rest.last());
        Self { wearer, part, mid: ends.map_or([0.0; 3], |(&a, &b)| v3_scale(v3_add(a, b), 0.5)), wide: rig.sheet.is_some() }
    }
}

impl Body {
    /// Adds to the capsules of the rigid parts among `offers`, which are all that the wearer is made of, what else is in the strand's way. Somebody of
    /// rigid parts alone gets none.
    pub(super) fn in_the_way(&mut self, w: &World, of: &Strand, offers: &[Offer]) -> Result<(), Need> {
        let (mut rigid, mut skinned) = (0u32, false);
        for o in offers {
            if o.made == Made::Skin {
                skinned |= w.skin().boxes(w, o.part, |_, _, _, _| ())?;
                continue;
            }
            let on = w.skin().bone_over(w, o.part)?;
            rigid |= 1 << on;
            if let Made::Capsule(k) = o.made {
                self.firm |= u32::from(leg(on)) << k;
            }
        }
        let sheet = of.wide && matches!(w.skin().bone_over(w, of.part)?, bone::NECK | bone::TORSO | bone::CLOAK);
        if !(skinned || sheet) {
            return Ok(());
        }
        let skeleton = Skeleton::of(w, of.wearer)?;
        if skinned {
            for (k, mesh) in MESHES.into_iter().enumerate() {
                if rigid & 1 << mesh == 0
                    && let Some(l) = skeleton.limb(w, k).filter(|l| l.r >= DANGLY_BODY_MIN_RADIUS)
                {
                    self.put(vecs(&[l.a])[0], vecs(&[l.b])[0], l.r, l.firm);
                }
            }
            for o in offers.iter().filter(|o| o.made == Made::Skin) {
                w.skin().boxes(w, o.part, |on, lo, hi, world| _ = self.add(lo, hi, world, leg(on)))?;
            }
        }
        if let (true, Some(pelvis)) = (sheet, skeleton.pelvis(w)) {
            let stands = w.x.obj_world(index(of.wearer));
            let up = v3_norm([stands[8], stands[9], stands[10]]);
            let to = v3_sub(placed(of.mid, &w.x.part_world(of.part)), pelvis);
            let aside = v3_sub(to, v3_scale(up, v3_dot(to, up)));
            self.back = Some(if v3_len(aside) > 0.01 { v3_norm(aside) } else { v3_scale(v3_norm([stands[4], stands[5], stands[6]]), -1.0) });
        }
        Ok(())
    }

    /// What the strand is kept out of between its joints, when it is a sheet.
    pub(super) fn sheet<'a>(&'a self, rig: &'a Rig) -> Option<Sheet<'a>> {
        Some(Sheet { shape: rig.sheet.as_deref()?, firm: self.firm, back: self.back?, was: self.moved.then(|| (&self.was_a[..self.n], &self.was_b[..self.n])) })
    }
}
