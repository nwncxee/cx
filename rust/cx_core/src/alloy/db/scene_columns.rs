//! The columns of the scene database: one declared list of every plain column its six tables have. A column is one
//! allocation for all the rows its table can hold (`cx_host::services::alloy::scene` makes them), lent to C# by name.

/// Rows a table holds, by [`SceneTable`].
pub const SCENE_ROWS: [usize; 6] = [256, 1 << 16, 1 << 19, 512, 1 << 14, 1 << 14];

/// The six tables, in the order C# numbers them (`SceneTable` in `managed/Framework/RustHost.Scene.cs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SceneTable {
    Scenes = 0,
    Objects = 1,
    Parts = 2,
    Cameras = 3,
    Tiles = 4,
    Lights = 5,
}

impl SceneTable {
    /// Rows the table holds, dead ones and row 0 included.
    pub const fn rows(self) -> usize {
        SCENE_ROWS[self as usize]
    }
}

/// The place of the column `name` in [`COLUMNS`]. Used in constants, where a name nobody declared, or one of another
/// element size, does not compile.
pub const fn column_named(name: &str, bytes: usize) -> usize {
    let mut k = 0;
    while k < COLUMNS.len() {
        let (a, b) = (COLUMNS[k].name.as_bytes(), name.as_bytes());
        let mut n = 0;
        while n < a.len() && n < b.len() && a[n] == b[n] {
            n += 1;
        }
        if n == a.len() && n == b.len() {
            assert!(COLUMNS[k].bytes == bytes, "a column of another element size");
            return k;
        }
        k += 1;
    }
    panic!("no column of that name")
}

/// One plain column. `name` is the C# field's, `bytes` one element's size, `per_row` the elements a row has.
#[derive(Clone, Copy, Debug)]
pub struct Column {
    pub name: &'static str,
    pub table: SceneTable,
    pub bytes: usize,
    pub per_row: usize,
    /// The 32-bit word every element is made with; 0 leaves the pages untouched.
    pub made: u32,
}

impl Column {
    /// Elements the whole column has.
    pub const fn len(&self) -> usize {
        self.table.rows() * self.per_row
    }

    /// Whether the column has no element; none is declared so.
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    const fn wide(self, per_row: usize) -> Self {
        Self { per_row, ..self }
    }

    const fn made(self, made: u32) -> Self {
        Self { made, ..self }
    }
}

const fn col(name: &'static str, table: SceneTable, bytes: usize) -> Column {
    Column { name, table, bytes, per_row: 1, made: 0 }
}

/// "No slot", "no recipe", "no bone palette": row 0 of each of those is a real one.
const NONE: u32 = u32::MAX;
const ONE: u32 = 1.0f32.to_bits();

use SceneTable::{Cameras, Lights, Objects, Parts, Scenes, Tiles};

/// Every plain column. What a column means is said at the C# field of its name (`managed/Alloy/Db/SceneDb.cs`).
pub const COLUMNS: &[Column] = &[
    // ---- scenes ----
    col("SceneIsWorld", Scenes, 1),
    col("SceneFacade", Scenes, 8),
    col("SceneAmbient", Scenes, 12),
    col("SceneFogNear", Scenes, 4),
    col("SceneFogFar", Scenes, 4),
    col("SceneFogColor", Scenes, 12),
    col("SceneFogOn", Scenes, 1),
    col("SceneFocus", Scenes, 12),
    col("SceneAnimOn", Scenes, 1),
    col("SceneAnimating", Scenes, 1),
    col("SceneSkyFade", Scenes, 4),
    col("SceneSkyOff", Scenes, 1),
    col("SceneShadowGob", Scenes, 4),
    col("SceneRenderAabb", Scenes, 1),
    col("SceneSky0", Scenes, 4),
    col("SceneSky1", Scenes, 4),
    col("SceneSky2", Scenes, 4),
    col("SceneSky3", Scenes, 4),
    col("SceneSkyT", Scenes, 4),
    col("SceneSkyCur", Scenes, 4),
    col("SceneSkyDesired", Scenes, 4),
    // ---- objects ----
    col("ObjKindOf", Objects, 1),
    col("ObjScene", Objects, 4),
    col("ObjCrossScene", Objects, 4),
    col("ObjSceneKinds", Objects, 1),
    col("ObjPartFirst", Objects, 4),
    col("ObjPartCount", Objects, 4),
    col("ObjAttachTo", Objects, 4),
    col("ObjAttachPart", Objects, 4),
    col("_kidHead", Objects, 4),
    col("_kidTail", Objects, 4),
    col("_kidNext", Objects, 4),
    col("_kidPrev", Objects, 4),
    col("_kidOf", Objects, 4),
    col("_kidParent", Objects, 4),
    col("ObjAttachMode", Objects, 1),
    col("ObjPos", Objects, 12),
    col("ObjRot", Objects, 16),
    col("ObjScale", Objects, 4),
    col("ObjWorld", Objects, 64),
    col("ObjTint", Objects, 16),
    col("ObjEmissive", Objects, 12),
    col("ObjUnseen", Objects, 8),
    col("ObjVisible", Objects, 1),
    col("ObjFacade", Objects, 8),
    col("ObjSeamFlags", Objects, 4),
    col("ObjSeamWind", Objects, 4),
    col("ObjSeamLightPri", Objects, 4),
    col("ObjSeamScaleMode", Objects, 1),
    col("ObjSeamLod", Objects, 4),
    col("ObjSeamLodDist1", Objects, 4),
    col("ObjSeamLodDist2", Objects, 4),
    col("ObjSeamPrevPos", Objects, 12),
    col("ObjMistPrev", Objects, 12),
    col("ObjSeamPartShells", Objects, 8),
    col("TextPosOffset", Objects, 12),
    col("TextOffsetBehavior", Objects, 8),
    col("HitObjBMin", Objects, 12),
    col("HitObjBMax", Objects, 12),
    col("HitObjSphereC", Objects, 12),
    col("HitObjSphereR", Objects, 4),
    col("HitObjAlpha", Objects, 4),
    col("HitObjFadeAlpha", Objects, 4),
    col("HitObjClass", Objects, 1),
    col("HitObjStatic", Objects, 1),
    col("ObjPltRow", Objects, 2).wide(10),
    col("ObjFlags", Objects, 2),
    col("ObjTexRotate", Objects, 1),
    col("ObjRunRoot", Objects, 4),
    col("ObjLodShown", Objects, 1),
    col("ObjSphere", Objects, 16),
    col("ObjSeamAppendHead", Objects, 4),
    col("ObjSeamAppendNext", Objects, 4),
    col("ObjSeamAppendOwner", Objects, 4),
    // ---- parts ----
    col("PartObj", Parts, 4),
    col("PartNode", Parts, 4),
    col("PartParent", Parts, 4),
    col("PartLit", Parts, 4),
    col("PartPos", Parts, 12),
    col("PartRot", Parts, 16),
    col("PartScale", Parts, 4),
    col("PartWorld", Parts, 64),
    col("PartEnabled", Parts, 1),
    col("PartMerged", Parts, 1),
    col("PartAlpha", Parts, 4),
    col("PartSelfIllum", Parts, 12),
    col("PartMesh", Parts, 4),
    col("PartRefObj", Parts, 4),
    col("PartDetonate", Parts, 1),
    col("PartKindOf", Parts, 1),
    col("PartMtl", Parts, 60),
    col("PartMtrOverride", Parts, 1),
    col("PartTexId", Parts, 4).wide(4),
    col("PartBMin", Parts, 12),
    col("PartBMax", Parts, 12),
    col("PartCenter", Parts, 12),
    col("PartRadius", Parts, 4),
    col("HitPartBMin", Parts, 12),
    col("HitPartBMax", Parts, 12),
    col("HitPartTrigger", Parts, 8),
    col("PartPltRow", Parts, 2).wide(10),
    col("PartPltOwn", Parts, 1),
    col("PartRecipe", Parts, 4).made(NONE),
    col("PartLodTree", Parts, 1),
    col("PartFade", Parts, 4).made(ONE),
    col("PartReveal", Parts, 4).made(ONE),
    col("PartDissolve", Parts, 4).made(ONE),
    col("PartBoneBase", Parts, 4).made(NONE),
    col("PartSlot", Parts, 4).made(NONE),
    col("PartLitColour", Parts, 12),
    col("PartLitRadius", Parts, 4),
    col("PartLitMul", Parts, 4),
    col("PartLitAnim", Parts, 1),
    // ---- cameras ----
    col("CamScene", Cameras, 4),
    col("CamFacade", Cameras, 8),
    col("CamPos", Cameras, 12),
    col("CamPrevPos", Cameras, 12),
    col("CamRot", Cameras, 16),
    col("CamViewX", Cameras, 4),
    col("CamViewY", Cameras, 4),
    col("CamViewW", Cameras, 4),
    col("CamViewH", Cameras, 4),
    col("CamNear", Cameras, 4),
    col("CamFar", Cameras, 4),
    col("CamViewAngle", Cameras, 4),
    col("CamRenderFar", Cameras, 4),
    col("CamFollow", Cameras, 4),
    col("CamAttachTo", Cameras, 4),
    col("CamAttachPart", Cameras, 4),
    col("CamBehavior", Cameras, 8),
    col("CamVolume", Cameras, 16).wide(6),
    col("CamVolumeSet", Cameras, 1),
    col("CamFadeA", Cameras, 16),
    col("CamFadeB", Cameras, 16),
    col("CamObj", Cameras, 4),
    // ---- tiles ----
    col("TileScene", Tiles, 4),
    col("TileObj", Tiles, 4),
    col("TileGridX", Tiles, 4),
    col("TileGridY", Tiles, 4),
    col("TileHeight", Tiles, 4),
    col("TileOrient", Tiles, 4),
    col("TilePos", Tiles, 12),
    col("TileBmin", Tiles, 12),
    col("TileBmax", Tiles, 12),
    col("TileIsBorder", Tiles, 1),
    col("TileFogged", Tiles, 1),
    col("TileBlank", Tiles, 1),
    col("TileFade", Tiles, 4),
    col("TileFadeAcc", Tiles, 4),
    col("TileReveal", Tiles, 4),
    col("TileLightIds", Tiles, 4).wide(8).made(NONE),
    col("TileLightCount", Tiles, 4),
    col("TileFadeBmin", Tiles, 12),
    col("TileFadeBmax", Tiles, 12),
    col("TileFadeBoxLo", Tiles, 12).wide(32),
    col("TileFadeBoxHi", Tiles, 12).wide(32),
    col("TileFadeBoxN", Tiles, 1),
    col("TileFlame1", Tiles, 4),
    col("TileFlame2", Tiles, 4),
    // ---- lights ----
    col("LitObj", Lights, 4),
    col("LitPart", Lights, 4),
    col("LitTile", Lights, 4),
    col("LitPos", Lights, 12),
    col("LitColour", Lights, 12),
    col("LitRange", Lights, 4),
    col("LitRangeAlt", Lights, 4),
    col("LitMultiplier", Lights, 4),
    col("LitPriority", Lights, 4),
    col("LitShadow", Lights, 1),
    col("LitAmbientOnly", Lights, 1),
    col("LitDynamic", Lights, 1),
    col("LitMainSlot", Lights, 4),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_column_is_declared_once_and_its_words_fit() {
        for (k, c) in COLUMNS.iter().enumerate() {
            assert!(!c.is_empty() && matches!(c.bytes, 1 | 2 | 4 | 8 | 12 | 16 | 60 | 64), "{}", c.name);
            assert!(c.made == 0 || c.bytes == 4, "{}: a made word fills 4-byte elements", c.name);
            assert!(COLUMNS[k + 1..].iter().all(|d| d.name != c.name), "{} twice", c.name);
        }
    }

    #[test]
    fn a_name_fits_the_descriptor() {
        assert!(COLUMNS.iter().all(|c| c.name.len() < 32 && c.name.is_ascii()));
    }
}
