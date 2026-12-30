//! What a part draws in place of a diffuse that is not there.

use super::recipe_class::{ADDITIVE, BLENDED, GLASS, HINT_BLENDED, WATER};

/// The one-texel pictures that stand for a texture. `managed/Alloy/OwnedTextures.StandIn.cs` makes them and has the same numbers.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandIn {
    /// The bare colour of the material, as stock draws a part without a texture.
    White = 0,
    /// A plain surface, for what may well be a wall.
    Grey = 1,
    /// The same grey with an alpha of 0: it covers nothing, and a part that reflects by its alpha is all reflection.
    Clear = 2,
    /// For a map that is not there.
    Black = 3,
}

/// How many there are.
pub const STAND_INS: usize = 4;

/// What stands for the diffuse of a part of `class` whose recipe has `flags`: one that `comes` is still loading, any other is no
/// texture at all or one that failed. `env` is a part whose diffuse alpha says how much it reflects.
///
/// Stock draws a diffuse that is not there alike whether the material names none or its file is missing: `CAurTexture::BindInUnit`
/// @0x58e1e0 binds nothing for either, and `inc_standard` then takes white, or for an environment-mapped part a grey that is all
/// reflection. Stock never draws one that loads. That one shows no shape before its picture says which: what blends, and what a
/// `transparencyhint` says will, draws nothing, and water is clear water. The rest may be a wall, so it covers.
pub fn stand_in(comes: bool, class: u8, flags: u16, env: bool) -> StandIn {
    // neither spends the alpha on an environment map
    let env = env && class != WATER && class != GLASS;
    match (comes, env) {
        (false, true) => StandIn::Clear,
        (false, false) => StandIn::White,
        (true, true) => StandIn::Grey,
        (true, false) if matches!(class, BLENDED | WATER | ADDITIVE | GLASS) || flags & HINT_BLENDED != 0 => StandIn::Clear,
        (true, false) => StandIn::Grey,
    }
}

#[cfg(test)]
mod tests {
    use super::super::recipe_class::{CUTOUT, OPAQUE};
    use super::StandIn::{Clear, Grey, White};
    use super::*;

    /// A diffuse that loads, and one that is not to come; then both on a part that reflects by its alpha.
    #[test]
    fn what_loads_is_no_white_and_what_is_missing_is_stocks() {
        for (what, class, flags, want) in [
            ("a wall, once it is known to be one", OPAQUE, 0, [Grey, White, Grey, Clear]),
            ("nobody knows yet what", CUTOUT, 0, [Grey, White, Grey, Clear]),
            ("a card that says it is seen through", CUTOUT, HINT_BLENDED, [Clear, White, Grey, Clear]),
            ("a ground decal", BLENDED, HINT_BLENDED, [Clear, White, Grey, Clear]),
            ("a stage that writes its alpha", BLENDED, 0, [Clear, White, Grey, Clear]),
            ("a glow", ADDITIVE, 0, [Clear, White, Grey, Clear]),
            ("water", WATER, 0, [Clear, White, Clear, White]),
            ("glass", GLASS, 0, [Clear, White, Clear, White]),
        ] {
            let got = [(true, false), (false, false), (true, true), (false, true)].map(|(comes, env)| stand_in(comes, class, flags, env));
            assert_eq!(got, want, "{what}");
        }
    }
}
