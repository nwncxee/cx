//! The binding every sampler a stage declares without a `layout(binding)` takes: a declaration its table does not name is
//! a translation error, not a silent unit 0. The numbers are the shim's `TextureSlots`, which its own check holds to these.

use alloc::collections::BTreeMap;
use alloc::string::String;

/// The world's stages, and every dispatch's.
const WORLD: &[(&str, u32)] = &[
    ("uTex", 0),
    ("uSunShadow", 1),
    ("uSunDynShadow", 10),
    ("uLocalShadow", 2),
    ("uLocalDynShadow", 11),
    ("uProbe", 12),
    ("uOitDepth", 14),
    ("uCoverEsm", 14),
    // the raw cover layer of the sun array, on the same unit: the precipitation and froxel stages bind no filtered map,
    // and neither binds both names
    ("uCover", 14),
    ("uCoverDepth", 3),
    ("uSsao", 13),
    ("uGlowMask", 13),
    ("uSceneDepth", 15),
    ("uVfHist", 32),
    ("uSkyDepth", 0),
    ("uFbColor", 13),
    ("uFbDepth", 14),
    ("uNoise", 15),
    ("uEnvMap", 12),
    ("uFlSim", 3),
    ("uFlOceanC0", 4),
    ("uFlOceanC0N", 5),
    ("uFlOceanC1", 6),
    ("uFlEnvMap", 7),
    ("uFlObstacle", 8),
    ("uFlHull", 24),
    ("uFlSolidDep", 9),
    ("uFlFlowMap", 9),
    ("uFlFlowField", 20),
    ("uFlVel", 23),
    ("uFlNsPres", 24),
    ("uFlNsDiv", 25),
    ("uFlGroundWet", 28),
    ("uFlWaterDep", 3),
    ("uFlWallSlice", 4),
    ("uNrmTex", 3),
    ("uSpecTex", 4),
    ("uRoughTex", 5),
    ("uHeightTex", 6),
    ("uIllumTex", 7),
    ("uFlowTex", 8),
    ("uAoTex", 9),
];

/// Over [`WORLD`]: the grass pass's push field, ground copy and moving sun layer.
const GRASS: &[(&str, u32)] = &[("uPushTex", 10), ("uGround", 9), ("uSunDynShadow", 13)];

/// Over [`WORLD`]: the material units a hosted sky declares, `texUnit1` on the map block's first, where a content stage's
/// sits too, and the engine's noise.
const SKY: &[(&str, u32)] = &[
    ("texUnit1", 3),
    ("texUnit2", 4),
    ("texUnit3", 5),
    ("texUnit4", 6),
    ("texUnit5", 7),
    ("texUnit6", 8),
    ("texUnit7", 9),
    ("texUnit8", 20),
    ("texUnit9", 21),
    ("texUnit10", 22),
    ("texUnitNoise", 15),
];

/// Which table a program's samplers are named by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Units {
    World,
    Grass,
    Sky,
    /// The world's with the flare where the diffuse texture would be.
    Halo,
}

impl Units {
    pub const fn of(n: u32) -> Option<Self> {
        match n {
            0 => Some(Self::World),
            1 => Some(Self::Grass),
            2 => Some(Self::Sky),
            3 => Some(Self::Halo),
            _ => None,
        }
    }

    pub fn table(self) -> BTreeMap<String, u32> {
        let over = match self {
            Self::World => &[][..],
            Self::Grass => GRASS,
            Self::Sky => SKY,
            Self::Halo => &[("uFlare", 0)],
        };
        let mut t: BTreeMap<String, u32> = WORLD.iter().chain(over).map(|&(n, b)| (n.into(), b)).collect();
        if self == Self::Halo {
            t.remove("uTex");
        }
        t
    }
}
