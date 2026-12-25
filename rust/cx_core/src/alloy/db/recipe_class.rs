//! What a recipe's diffuse and its material's terms make of the part it draws: its class, its blend pair and the flags that
//! follow from both. Asked when a recipe is filled, and again when its diffuse or its material lands.

use crate::graphics::tex_coverage::{COV_BLENDED, COV_OPAQUE};

pub const OPAQUE: u8 = 0;
pub const CUTOUT: u8 = 1;
pub const BLENDED: u8 = 2;
pub const WATER: u8 = 3;
pub const ADDITIVE: u8 = 4;

/// `Aurora::AuroraBlendModes` values: indices into the engine's `blendTranslationTable`.
pub const BLEND_INV_SRC_ALPHA: u8 = 1;
pub const BLEND_ONE: u8 = 2;

/// `RecipeFlag`, the bits these rules move.
pub const LIT: u16 = 1 << 0;
pub const SOFT_ALPHA: u16 = 1 << 1;
pub const TWO_SIDED: u16 = 1 << 2;
pub const ROTATE_TEXTURE: u16 = 1 << 10;
pub const COVERAGE: u16 = 1 << 11;
pub const HINT_BLENDED: u16 = 1 << 14;

/// The `blending` word of a `.txi`.
const TXI_ADDITIVE: u8 = 1;
const TXI_PUNCHTHROUGH: u8 = 2;

/// The face terms of a `.mtr`: `twosided`, `volumetric`, and any `sample_framebuffer`.
pub const FACE_TWO_SIDED: u8 = 1;
pub const FACE_VOLUMETRIC: u8 = 2;
pub const FACE_SAMPLES: u8 = 4;

/// What the registry knows of a diffuse; all zero for none, and until it lands.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Diffuse {
    pub coverage: u8,
    pub blend: u8,
    pub decal: bool,
    pub bumpy: bool,
    pub env_map: bool,
}

/// What a recipe's material and mesh say, apart from the diffuse.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Stated {
    /// `renderhint additive`.
    pub additive: bool,
    /// `transparencyhint` past 0.
    pub hinted: bool,
    pub water: bool,
    /// `NWN_ALPHA_MODE 2`.
    pub coverage: bool,
    /// The material's own stage writes the alpha it blends by.
    pub stage_blends: bool,
    pub faces: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub class: u8,
    pub dst: u8,
    pub flags: u16,
}

/// The one rule from material content to class. Declared coverage beats both opacity terms because such a stage may read its
/// coverage from a map other than the diffuse; water is first, the engine's own precedence.
fn class_of(s: &Stated, d: &Diffuse, additive: bool, declared: bool, bumpy_water: bool) -> u8 {
    let punchthrough = d.blend == TXI_PUNCHTHROUGH;
    // ADR-0065: a soft-alpha diffuse blends, as Material::GetIsOpaque @0x4c6190 has it. An env map's alpha is reflectivity, and
    // GetIsOpaque answers opaque for an env-mapped material without asking the texture. A punchthrough one draws unblended.
    let soft = d.coverage == COV_BLENDED && !punchthrough && !d.env_map;
    if s.water || bumpy_water && d.bumpy {
        WATER
    } else if additive {
        ADDITIVE
    } else if s.coverage {
        CUTOUT
    } else if s.stage_blends {
        // `blending punchthrough` sets the pair to (ONE, ZERO), and no .mtr keyword moves it (Material::SetBlendingMode @0x5c5c50)
        if punchthrough { CUTOUT } else { BLENDED }
    } else if d.coverage == COV_OPAQUE {
        OPAQUE
    } else if declared || soft {
        BLENDED
    } else {
        CUTOUT
    }
}

/// Does the engine draw the part's back faces (`Scene::AddPartsToDrawBuckets` @0x4751d0)? A `twosided` material's, unless it is
/// also volumetric; a volumetric one is drawn back faces then front, but only off the blended route.
fn back_faces(faces: u8, additive: bool, class: u8) -> bool {
    if faces & FACE_VOLUMETRIC == 0 {
        faces & FACE_TWO_SIDED != 0
    } else {
        faces & FACE_SAMPLES == 0 && !additive && class != WATER
    }
}

/// Does a part of this class draw through the coverage layer?
pub fn covers(class: u8, coverage: bool) -> bool {
    coverage && class == CUTOUT
}

/// `flags` with the bits these rules own put as `s` and the diffuse's words have them (`Material::ParseField` @0x5c5850:
/// `blending additive` is the (SRC_ALPHA, ONE) pair and so the additive class, `decal 1` the fullbright flag). A bumpy-shiny
/// diffuse turns the texture for good (`SetPartTextureRotate` @0x561670), so that bit is only ever set.
pub fn look(s: &Stated, d: &Diffuse, flags: u16, bumpy_water: bool) -> Look {
    let additive = s.additive || d.blend == TXI_ADDITIVE;
    let class = class_of(s, d, additive, false, bumpy_water);
    let mut to = flags & !(LIT | SOFT_ALPHA | HINT_BLENDED | COVERAGE | TWO_SIDED);
    for (bit, on) in [
        (ROTATE_TEXTURE, d.bumpy),
        (LIT, !(s.additive || d.decal)),
        (SOFT_ALPHA, class == BLENDED && !s.stage_blends),
        (HINT_BLENDED, s.hinted && class_of(s, d, additive, true, bumpy_water) == BLENDED),
        (COVERAGE, covers(class, s.coverage)),
        // volumetric's back-then-front is drawn as cull-off, exact under weighted OIT
        (TWO_SIDED, back_faces(s.faces, additive, class)),
    ] {
        if on {
            to |= bit;
        }
    }
    Look { class, dst: if additive { BLEND_ONE } else { BLEND_INV_SRC_ALPHA }, flags: to }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The class of every material on every diffuse, a row a material: opaque, cutout, blended, blended under `punchthrough`,
    /// `blending additive`, bumpy-shiny, a soft alpha with an env map. `-` is a diffuse that is not known yet.
    #[test]
    fn the_class_is_the_materials_word_then_the_diffuses() {
        let on = |f: fn(&mut Diffuse)| {
            let mut d = Diffuse::default();
            f(&mut d);
            d
        };
        let diffuses = [
            on(|_| {}),
            on(|d| d.coverage = 1),
            on(|d| d.coverage = 2),
            on(|d| d.coverage = 3),
            on(|d| (d.coverage, d.blend) = (3, 2)),
            on(|d| (d.coverage, d.blend) = (1, 1)),
            on(|d| (d.coverage, d.bumpy) = (1, true)),
            on(|d| (d.coverage, d.env_map) = (3, true)),
        ];
        let said = |f: fn(&mut Stated)| {
            let mut s = Stated::default();
            f(&mut s);
            diffuses.map(|d| look(&s, &d, 0, true).class)
        };
        let (o, c, b, w, a) = (OPAQUE, CUTOUT, BLENDED, WATER, ADDITIVE);
        assert_eq!(said(|_| {}), [c, o, c, b, c, a, w, c]);
        assert_eq!(said(|s| s.hinted = true), [c, o, c, b, c, a, w, c], "a hint is no blend");
        assert_eq!(said(|s| s.additive = true), [a, a, a, a, a, a, w, a]);
        assert_eq!(said(|s| s.coverage = true), [c, c, c, c, c, a, w, c]);
        assert_eq!(said(|s| s.stage_blends = true), [b, b, b, b, c, a, w, b]);
        assert_eq!(said(|s| s.water = true), [w; 8]);
        assert_eq!(look(&Stated::default(), &diffuses[6], 0, false).class, OPAQUE, "the engine draws no bumpy water");
    }

    #[test]
    fn the_flags_follow_the_class() {
        let s = Stated::default();
        let soft = Diffuse { coverage: 3, ..Diffuse::default() };
        let keep = 1 << 7;
        assert_eq!(look(&s, &soft, keep | COVERAGE | TWO_SIDED, true).flags, keep | LIT | SOFT_ALPHA);
        assert_eq!(look(&Stated { stage_blends: true, ..s }, &soft, 0, true).flags, LIT);
        assert_eq!(look(&Stated { hinted: true, ..s }, &Diffuse::default(), 0, true).flags, LIT | HINT_BLENDED);
        assert_eq!(look(&Stated { hinted: true, ..s }, &Diffuse { coverage: 1, ..soft }, HINT_BLENDED, true).flags, LIT);
        assert_eq!(look(&Stated { coverage: true, ..s }, &soft, 0, true).flags, LIT | COVERAGE);
        let decal = Diffuse { blend: 1, decal: true, ..Diffuse::default() };
        assert_eq!(look(&s, &decal, LIT, true), Look { class: ADDITIVE, dst: BLEND_ONE, flags: 0 });
        // a .txi's additive keeps the light the renderhint's loses
        assert_eq!(look(&s, &Diffuse { decal: false, ..decal }, 0, true).flags, LIT);
        assert_eq!(look(&Stated { additive: true, ..s }, &soft, LIT, true).flags, 0);
        assert_eq!(look(&s, &Diffuse { bumpy: true, ..soft }, 0, true).flags, LIT | ROTATE_TEXTURE);
        assert_eq!(look(&s, &soft, ROTATE_TEXTURE, true).flags & ROTATE_TEXTURE, ROTATE_TEXTURE, "it latches");
    }

    #[test]
    fn a_volumetric_material_shows_its_back_faces_off_the_blended_route_alone() {
        let two = |faces, additive, water| {
            let s = Stated { faces, additive, water, ..Stated::default() };
            look(&s, &Diffuse::default(), 0, true).flags & TWO_SIDED != 0
        };
        assert!(!two(0, false, false) && two(FACE_TWO_SIDED, true, true));
        assert!(two(FACE_VOLUMETRIC, false, false) && two(FACE_VOLUMETRIC | FACE_TWO_SIDED, false, false));
        assert!(!two(FACE_VOLUMETRIC | FACE_SAMPLES, false, false));
        assert!(!two(FACE_VOLUMETRIC, true, false) && !two(FACE_VOLUMETRIC, false, true));
    }
}
