//! The limbs of whoever wears something that swings, from bone to bone of the skeleton: what is in the way of a cloak (docs/spec/dangly-motions.md,
//! section 5d), and of a strand on somebody whose own meshes do not say where a limb is (section 5c).

use super::World;
use crate::alloy::db::skins::{Need, bone};
use crate::alloy::db::transforms::{V3, math};
use crate::alloy::sims::cloak::{CAPSULES, Capsule};
use crate::math::{v3_add, v3_len, v3_scale, v3_sub};

/// How far the cloth is out of a limb where the animation has it in there.
#[derive(Clone, Copy, PartialEq)]
enum Out {
    /// Not at all: an arm, the shoulders.
    Gives,
    /// Of all of it: hips.
    Solid,
    /// And of the room around it: legs.
    Firm,
}
use Out::{Firm, Gives, Solid};

/// The limbs of a body from bone to bone, how thick each is by how long it is, how much longer it goes on, and how far the cloth is out of it
/// whatever the animation does. (Measured on the game's own bodies of both sexes, all six races and both builds. A man's thigh of 0.46 m is 0.2 m
/// thick. Hips go back 0.66 to 0.96 of what their bones are apart, the most on women of the large build, whose bones are those of the small one.)
const LIMBS: [(usize, usize, f32, f32, Out); 10] = [
    (LTHIGH, LSHIN, 0.22, 0.0, Firm), (LSHIN, LFOOT, 0.16, 0.0, Firm), (RTHIGH, RSHIN, 0.22, 0.0, Firm), (RSHIN, RFOOT, 0.16, 0.0, Firm),
    (PELVIS, NECK, 0.28, 0.0, Gives), (LARM, LFOREARM, 0.16, 0.0, Gives), (RARM, RFOREARM, 0.16, 0.0, Gives),
    (LFOREARM, LHAND, 0.16, 0.45, Gives), (RFOREARM, RHAND, 0.16, 0.45, Gives),
    (LTHIGH, RTHIGH, 0.95, 0.0, Solid),
];
const _: () = assert!(LIMBS.len() <= CAPSULES);

/// By limb, the bone that the mesh of a body of rigid parts hangs on there: whoever has that one needs no limb of the skeleton in its place.
pub(in crate::alloy::db) const MESHES: [u32; LIMBS.len()] = [
    bone::LTHIGH, bone::LSHIN, bone::RTHIGH, bone::RSHIN, bone::TORSO, bone::LBICEP, bone::RBICEP, bone::LFOREARM, bone::RFOREARM, bone::PELVIS,
];

/// What hangs on that bone is a leg, or what a leg wears.
pub(in crate::alloy::db) fn leg(name: u32) -> bool {
    (bone::LTHIGH..=bone::RFOOT).contains(&name)
}

const NAMES: [u32; 14] = [
    bone::LTHIGH, bone::LSHIN, bone::LFOOT, bone::RTHIGH, bone::RSHIN, bone::RFOOT, bone::PELVIS, bone::NECK, bone::LBICEP, bone::LFOREARM, bone::RBICEP, bone::RFOREARM,
    bone::LHAND, bone::RHAND,
];
const LTHIGH: usize = 0;
const LSHIN: usize = 1;
const LFOOT: usize = 2;
const RTHIGH: usize = 3;
const RSHIN: usize = 4;
const RFOOT: usize = 5;
const PELVIS: usize = 6;
const NECK: usize = 7;
const LARM: usize = 8;
const LFOREARM: usize = 9;
const RARM: usize = 10;
const RFOREARM: usize = 11;
/// (From here on they may be missing.)
const LHAND: usize = 12;
const RHAND: usize = 13;

/// The parts that are somebody's bones, below 0 for one they have not.
#[derive(Clone, Copy, Debug)]
pub(in crate::alloy::db) struct Skeleton([i32; NAMES.len()]);

impl Default for Skeleton {
    fn default() -> Self {
        Self([-1; NAMES.len()])
    }
}

impl Skeleton {
    pub(in crate::alloy::db) fn of(w: &World, id: u32) -> Result<Self, Need> {
        let mut found = Self::default();
        w.skin().parts_named(w, id, &NAMES, &mut found.0)?;
        Ok(found)
    }

    /// It is one that the game's own cloaks are made for: nothing but the hands is missing.
    pub(super) fn whole(&self) -> bool {
        self.0[..LHAND].iter().all(|&p| p >= 0)
    }

    /// Limb `k` as it is posed now, if both its bones are there.
    pub(in crate::alloy::db) fn limb(&self, w: &World, k: usize) -> Option<Capsule> {
        let (a, b, thick, past, out) = LIMBS[k];
        let (a, b) = (self.place(w, a)?, self.place(w, b)?);
        let goes = v3_sub(b, a);
        Some(Capsule { a, b: v3_add(b, v3_scale(goes, past)), r: thick * v3_len(goes), firm: out == Firm, solid: out != Gives })
    }

    /// All of them, and how many there are.
    pub(super) fn limbs(&self, w: &World) -> ([Capsule; CAPSULES], usize) {
        let (mut limbs, mut n) = ([Capsule::default(); CAPSULES], 0);
        for l in (0..LIMBS.len()).filter_map(|k| self.limb(w, k)) {
            limbs[n] = l;
            n += 1;
        }
        (limbs, n)
    }

    pub(in crate::alloy::db) fn pelvis(&self, w: &World) -> Option<V3> {
        self.place(w, PELVIS)
    }

    fn place(&self, w: &World, k: usize) -> Option<V3> {
        usize::try_from(self.0[k]).ok().map(|p| math::place_of(&w.x.part_world(p)))
    }
}
