//! The columns of the scene database: one declared list of every plain column its six tables have. A column is one
//! allocation for all the rows its table can hold (`cx_host::services::alloy::scene` makes them), lent to C# by name.

/// Rows a table holds, by [`SceneTable`]. A row serves 4,096 tenants, one fewer in a run, so a table this many times as large is what a
/// session can make of its record: 16 million scenes or cameras, 67 million tiles or lights, 268 million objects.
pub const SCENE_ROWS: [usize; 6] = [1 << 12, 1 << 16, 1 << 19, 1 << 12, 1 << 14, 1 << 14];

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

/// What a value of a column is made of: 32-bit words repeated to the element's end, or one byte.
#[derive(Clone, Copy, Debug)]
pub enum Fill {
    Zero,
    Byte(u8),
    Words(&'static [u32]),
}

/// What a row's column becomes when the row changes tenant. A column cannot be declared without saying, because what
/// nobody resets the next tenant inherits.
#[derive(Clone, Copy, Debug)]
pub enum Fresh {
    /// Written each time a record is seeded.
    Seed(Fill),
    /// Written when a part's place in a tree is cleared; whoever builds a part writes it itself.
    Empty(Fill),
    /// Seeded with the row's own id.
    OwnId,
    /// Written in C# by whoever makes or releases the record.
    Maker,
    /// Written by nobody: the next tenant starts with the last one's. Known, and kept as the C# had it.
    Inherited,
}

/// Whose generation says that an id is dead.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Names {
    Records(SceneTable),
    /// Slots of the texture registry.
    Textures,
    /// Ranges of the mesh arena; all ones is none.
    Ranges,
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
    pub fresh: Fresh,
    /// What the column's ids name; `None` for a column of anything else.
    pub names: Option<Names>,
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

    const fn names(self, table: SceneTable) -> Self {
        Self { names: Some(Names::Records(table)), ..self }
    }

    const fn names_textures(self) -> Self {
        Self { names: Some(Names::Textures), ..self }
    }

    const fn names_ranges(self) -> Self {
        Self { names: Some(Names::Ranges), ..self }
    }
}

const fn col(name: &'static str, table: SceneTable, bytes: usize, fresh: Fresh) -> Column {
    Column { name, table, bytes, per_row: 1, made: 0, fresh, names: None }
}

/// "No slot", "no recipe", "no bone palette": row 0 of each of those is a real one.
const NONE: u32 = u32::MAX;
const ONE: u32 = 1.0f32.to_bits();

const ZERO: Fresh = Fresh::Seed(Fill::Zero);
const NO_ROW: Fresh = Fresh::Seed(Fill::Words(&[NONE]));
const ONES: Fresh = Fresh::Seed(Fill::Words(&[ONE]));
const EMPTY: Fresh = Fresh::Empty(Fill::Zero);
/// `SceneDb.NoPrevPos`: stood nowhere yet.
const NOWHERE: Fresh = Fresh::Seed(Fill::Words(&[(-1e7f32).to_bits()]));

use Fresh::{Empty, Inherited, Maker, OwnId, Seed};
use SceneTable::{Cameras, Lights, Objects, Parts, Scenes, Tiles};

/// Every plain column. What a column means is said at the C# field of its name (`managed/Alloy/Db/SceneDb.cs`).
pub const COLUMNS: &[Column] = &[
    // ---- scenes ----
    col("SceneIsWorld", Scenes, 1, Maker),
    col("SceneFacade", Scenes, 8, Maker),
    col("SceneAmbient", Scenes, 12, Maker),
    col("SceneFogNear", Scenes, 4, Maker),
    col("SceneFogFar", Scenes, 4, Maker),
    col("SceneFogColor", Scenes, 12, Maker),
    col("SceneFogOn", Scenes, 1, Maker),
    col("SceneFocus", Scenes, 12, Maker),
    col("SceneAnimOn", Scenes, 1, Maker),
    col("SceneAnimating", Scenes, 1, Maker),
    col("SceneSkyFade", Scenes, 4, Maker).names(Objects),
    col("SceneSkyOff", Scenes, 1, Maker),
    col("SceneShadowGob", Scenes, 4, Maker).names(Objects),
    col("SceneRenderAabb", Scenes, 1, Maker),
    col("SceneSky0", Scenes, 4, Maker).names(Objects),
    col("SceneSky1", Scenes, 4, Maker).names(Objects),
    col("SceneSky2", Scenes, 4, Maker).names(Objects),
    col("SceneSky3", Scenes, 4, Maker).names(Objects),
    col("SceneSkyT", Scenes, 4, Maker),
    col("SceneSkyCur", Scenes, 4, Maker),
    col("SceneSkyDesired", Scenes, 4, Maker),
    // ---- objects ----
    col("ObjKindOf", Objects, 1, Maker),
    // the id Rust knows the row's model by, which C# writes beside the model itself
    col("ObjModelRow", Objects, 4, Maker),
    // and what that is classified as
    col("ObjModelClass", Objects, 1, Maker),
    col("ObjScene", Objects, 4, ZERO).names(Scenes),
    col("ObjCrossScene", Objects, 4, ZERO).names(Scenes),
    col("ObjSceneKinds", Objects, 1, ZERO),
    // an object whose model could not be read never gets a tree, and would pose and draw the last tenant's parts
    col("ObjPartFirst", Objects, 4, ZERO),
    col("ObjPartCount", Objects, 4, ZERO),
    col("ObjAttachTo", Objects, 4, Maker).names(Objects),
    col("ObjAttachPart", Objects, 4, Maker),
    col("_kidHead", Objects, 4, Maker),
    col("_kidTail", Objects, 4, Maker),
    col("_kidNext", Objects, 4, Maker),
    col("_kidPrev", Objects, 4, Maker),
    col("_kidOf", Objects, 4, Maker),
    col("_kidParent", Objects, 4, Maker).names(Objects),
    // inherited, a translate attach answers the next tenant's SetPositionOffset with a yes
    col("ObjAttachMode", Objects, 1, ZERO),
    col("ObjPos", Objects, 12, Maker),
    col("ObjRot", Objects, 16, Maker),
    col("ObjScale", Objects, 4, Maker),
    col("ObjWorld", Objects, 64, Inherited),
    col("ObjTint", Objects, 16, ONES),
    col("ObjEmissive", Objects, 12, ZERO),
    col("ObjUnseen", Objects, 8, ZERO),
    col("ObjVisible", Objects, 1, Seed(Fill::Byte(1))),
    // a record freed before its shell was retired never had it cleared, and a tile that inherited one read a dead
    // shell's behaviour word at its first compose
    col("ObjFacade", Objects, 8, ZERO),
    col("ObjSeamFlags", Objects, 4, Maker),
    col("ObjSeamWind", Objects, 4, Inherited),
    col("ObjSeamLightPri", Objects, 4, Inherited),
    col("ObjSeamScaleMode", Objects, 1, Inherited),
    col("ObjSeamLod", Objects, 4, Maker),
    col("ObjSeamLodDist1", Objects, 4, Maker),
    col("ObjSeamLodDist2", Objects, 4, Maker),
    col("ObjSeamPrevPos", Objects, 12, Maker),
    col("ObjMistPrev", Objects, 12, NOWHERE),
    col("ObjSeamPartShells", Objects, 8, Maker),
    col("TextPosOffset", Objects, 12, Inherited),
    col("TextOffsetBehavior", Objects, 8, Maker),
    // an empty box until HitBounds derives the real one: the last tenant's is a hit volume where that one stood
    col("HitObjBMin", Objects, 12, ONES),
    col("HitObjBMax", Objects, 12, Seed(Fill::Words(&[(-1.0f32).to_bits()]))),
    col("HitObjSphereC", Objects, 12, ZERO),
    col("HitObjSphereR", Objects, 4, ZERO),
    // a door that died in mid-fade would leave the next tenant unpickable
    col("HitObjAlpha", Objects, 4, ONES),
    col("HitObjFadeAlpha", Objects, 4, ONES),
    col("HitObjClass", Objects, 1, ZERO),
    col("HitObjStatic", Objects, 1, ZERO),
    col("ObjPltRow", Objects, 2, Maker).wide(10),
    col("ObjFlags", Objects, 2, ZERO),
    // inherited, it turns the next tile's textures through an angle its placement never asked for
    col("ObjTexRotate", Objects, 1, ZERO),
    // the last tenant's may be a creature it rode, whose OIT id the next one would share
    col("ObjRunRoot", Objects, 4, OwnId).names(Objects),
    col("ObjLodShown", Objects, 1, ZERO),
    col("ObjSphere", Objects, 16, ZERO),
    col("ObjSeamAppendHead", Objects, 4, ZERO).names(Objects),
    col("ObjSeamAppendNext", Objects, 4, ZERO).names(Objects),
    col("ObjSeamAppendOwner", Objects, 4, ZERO).names(Objects),
    // ---- parts ----
    col("PartObj", Parts, 4, EMPTY).names(Objects),
    col("PartModelRow", Parts, 4, Maker),
    col("PartNode", Parts, 4, EMPTY),
    col("PartParent", Parts, 4, Empty(Fill::Words(&[NONE]))),
    col("PartLit", Parts, 4, Maker),
    col("PartPos", Parts, 12, EMPTY),
    col("PartRot", Parts, 16, Empty(Fill::Words(&[0, 0, 0, ONE]))),
    col("PartScale", Parts, 4, Empty(Fill::Words(&[ONE]))),
    col("PartWorld", Parts, 64, Empty(Fill::Words(&[ONE, 0, 0, 0, 0]))),
    col("PartEnabled", Parts, 1, EMPTY),
    col("PartMerged", Parts, 1, EMPTY),
    col("PartAlpha", Parts, 4, ONES),
    col("PartSelfIllum", Parts, 12, EMPTY),
    col("PartMesh", Parts, 4, Empty(Fill::Words(&[NONE]))).names_ranges(),
    // where the faces of the mesh it is drawn with are, which C# writes beside the mesh itself
    col("PartShape", Parts, 8, Maker),
    col("PartRefObj", Parts, 4, EMPTY).names(Objects),
    col("PartDetonate", Parts, 1, ZERO),
    col("PartKindOf", Parts, 1, EMPTY),
    col("PartMtl", Parts, 60, EMPTY),
    col("PartMtrOverride", Parts, 1, ZERO),
    col("PartTexId", Parts, 4, EMPTY).wide(4).names_textures(),
    col("PartBMin", Parts, 12, EMPTY),
    col("PartBMax", Parts, 12, EMPTY),
    col("PartCenter", Parts, 12, EMPTY),
    col("PartRadius", Parts, 4, EMPTY),
    col("HitPartBMin", Parts, 12, Maker),
    col("HitPartBMax", Parts, 12, Maker),
    col("HitPartTrigger", Parts, 8, Maker),
    col("PartPltRow", Parts, 2, Maker).wide(10),
    col("PartPltOwn", Parts, 1, EMPTY),
    col("PartRecipe", Parts, 4, Maker).made(NONE),
    col("PartLodTree", Parts, 1, ZERO),
    col("PartFade", Parts, 4, ONES).made(ONE),
    // the fog-of-war reveal is a tile's alone, and only TileBuild lowers it: left out, an unexplored tile's 0 drew the
    // player as a flat silhouette in the fog's colour after an area change
    col("PartReveal", Parts, 4, ONES).made(ONE),
    col("PartDissolve", Parts, 4, ONES).made(ONE),
    col("PartBoneBase", Parts, 4, NO_ROW).made(NONE),
    col("PartSlot", Parts, 4, NO_ROW).made(NONE),
    col("PartLitColour", Parts, 12, Inherited),
    col("PartLitRadius", Parts, 4, Inherited),
    col("PartLitMul", Parts, 4, Inherited),
    // a dead light's latch would hand its multiplier, 0 at the end of a fade, to the next light
    col("PartLitAnim", Parts, 1, ZERO),
    // ---- cameras ----
    col("CamScene", Cameras, 4, Maker).names(Scenes),
    col("CamFacade", Cameras, 8, Maker),
    col("CamPos", Cameras, 12, Maker),
    col("CamPrevPos", Cameras, 12, Maker),
    col("CamRot", Cameras, 16, Maker),
    col("CamViewX", Cameras, 4, Maker),
    col("CamViewY", Cameras, 4, Maker),
    col("CamViewW", Cameras, 4, Maker),
    col("CamViewH", Cameras, 4, Maker),
    col("CamNear", Cameras, 4, Maker),
    col("CamFar", Cameras, 4, Maker),
    col("CamViewAngle", Cameras, 4, Maker),
    col("CamRenderFar", Cameras, 4, Maker),
    col("CamFollow", Cameras, 4, Maker).names(Objects),
    col("CamAttachTo", Cameras, 4, Maker).names(Objects),
    col("CamAttachPart", Cameras, 4, Maker),
    col("CamBehavior", Cameras, 8, Maker),
    col("CamVolume", Cameras, 16, Maker).wide(6),
    col("CamVolumeSet", Cameras, 1, Maker),
    col("CamFadeA", Cameras, 16, Maker),
    col("CamFadeB", Cameras, 16, Maker),
    col("CamObj", Cameras, 4, Maker).names(Objects),
    // ---- tiles ----
    col("TileScene", Tiles, 4, Maker).names(Scenes),
    col("TileObj", Tiles, 4, Maker).names(Objects),
    col("TileGridX", Tiles, 4, Maker),
    col("TileGridY", Tiles, 4, Maker),
    col("TileHeight", Tiles, 4, Maker),
    col("TileOrient", Tiles, 4, Maker),
    col("TilePos", Tiles, 12, Maker),
    col("TileBmin", Tiles, 12, Maker),
    col("TileBmax", Tiles, 12, Maker),
    col("TileIsBorder", Tiles, 1, Maker),
    col("TileFogged", Tiles, 1, Maker),
    col("TileBlank", Tiles, 1, Maker),
    col("TileFade", Tiles, 4, Maker),
    col("TileFadeAcc", Tiles, 4, Maker),
    col("TileReveal", Tiles, 4, Maker),
    col("TileLightIds", Tiles, 4, Maker).wide(8).names(Lights),
    col("TileLightCount", Tiles, 4, Maker),
    col("TileFadeBmin", Tiles, 12, Maker),
    col("TileFadeBmax", Tiles, 12, Maker),
    col("TileFadeBoxLo", Tiles, 12, Inherited).wide(32),
    col("TileFadeBoxHi", Tiles, 12, Inherited).wide(32),
    col("TileFadeBoxN", Tiles, 1, Maker),
    col("TileFlame1", Tiles, 4, Maker).names(Objects),
    col("TileFlame2", Tiles, 4, Maker).names(Objects),
    // ---- lights ----
    col("LitObj", Lights, 4, Maker).names(Objects),
    col("LitPart", Lights, 4, Maker),
    col("LitTile", Lights, 4, Maker).names(Tiles),
    col("LitPos", Lights, 12, Maker),
    col("LitColour", Lights, 12, Maker),
    col("LitRange", Lights, 4, Maker),
    col("LitRangeAlt", Lights, 4, Maker),
    col("LitMultiplier", Lights, 4, Maker),
    col("LitPriority", Lights, 4, Maker),
    col("LitShadow", Lights, 1, Maker),
    col("LitAmbientOnly", Lights, 1, Maker),
    col("LitDynamic", Lights, 1, Maker),
    col("LitMainSlot", Lights, 4, Maker),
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
    fn a_fresh_value_fits_its_column() {
        for c in COLUMNS {
            match c.fresh {
                Seed(Fill::Byte(_)) | Empty(Fill::Byte(_)) => assert_eq!(c.bytes, 1, "{}", c.name),
                Seed(Fill::Words(w)) | Empty(Fill::Words(w)) => assert!(c.bytes % 4 == 0 && !w.is_empty(), "{}", c.name),
                OwnId => assert_eq!(c.bytes * c.per_row, 4, "{}", c.name),
                _ => {}
            }
            assert!(c.names.is_none() || c.bytes == 4, "{}: ids", c.name);
            // no slot, recipe or bone palette is what these are made with, so it is what they are seeded with
            if c.made != 0 && matches!(c.fresh, Seed(_)) {
                assert!(matches!(c.fresh, Seed(Fill::Words(&[w])) if w == c.made), "{}", c.name);
            }
        }
    }

    #[test]
    fn a_name_fits_the_descriptor() {
        assert!(COLUMNS.iter().all(|c| c.name.len() < 32 && c.name.is_ascii()));
    }
}
