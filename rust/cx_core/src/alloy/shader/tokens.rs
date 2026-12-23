//! The sizing tokens a stage may carry, so a shipped `.shd` tracks the sizes the extender allocates by instead of a copy
//! of them. Expanded in every stage that compiles, an override's as the embedded one's.

use alloc::string::{String, ToString};

/// The display gamma `$SRGB$` stands for: the engine's own.
const SRGB: &str = "2.2";

/// The sizes the tokens stand for.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sizes {
    /// `$CAP$`: lights a cluster holds.
    pub cluster_cap: i32,
    /// `$SORT$`: the cluster build's sort array.
    pub sort_cap: i32,
    /// `$DYNSPH$`: mover spheres a cube slot carries.
    pub dyn_spheres: i32,
    /// `$CUBES$`: cube shadow slots.
    pub cubes: i32,
    /// `$GROUP$`: the light passes' workgroup size.
    pub group: i32,
    /// `$AA$`: the SMAA preset.
    pub aa: i32,
    /// `$POSTMASK$`: the hosted post chain's option mask; -1 while none is built.
    pub post_mask: i32,
    /// `$SQM$`: the hosted post chain's quality, as `post_mask`.
    pub post_quality: i32,
}

impl Sizes {
    pub const fn new() -> Self {
        Self { cluster_cap: 0, sort_cap: 0, dyn_spheres: 0, cubes: 0, group: 0, aa: 0, post_mask: -1, post_quality: -1 }
    }
}

impl Default for Sizes {
    fn default() -> Self {
        Self::new()
    }
}

/// `src` with its tokens expanded.
pub fn expand(src: &str, sizes: &Sizes) -> String {
    let mut out = String::from(src);
    if !src.contains('$') {
        return out;
    }
    for (token, value) in [
        ("$CAP$", sizes.cluster_cap),
        ("$SORT$", sizes.sort_cap),
        ("$DYNSPH$", sizes.dyn_spheres),
        ("$CUBES$", sizes.cubes),
        ("$GROUP$", sizes.group),
        ("$AA$", sizes.aa),
        ("$POSTMASK$", sizes.post_mask),
        ("$SQM$", sizes.post_quality),
    ] {
        if out.contains(token) {
            out = out.replace(token, &value.to_string());
        }
    }
    if out.contains("$SRGB$") { out.replace("$SRGB$", SRGB) } else { out }
}
