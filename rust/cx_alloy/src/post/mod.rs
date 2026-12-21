//! What every post program samples, by the role its declaration names (C# `PostChainVk.Images`): the shared
//! half of the post passes ported to Rust. A pass loads its reflected programs with [`role_of`] and draws them with
//! the frame's [`PostImages::roles`]; a declaration no role names takes the stand-in.

use bytemuck::{Pod, Zeroable};
use cx_vk::types::{ImageId, SamplerId};

use crate::reflect::NO_ROLE;

/// The roles, each an index into [`PostImages::image`].
pub mod role {
    /// `uSrc`, `uHdr`, `uCur`, `texFBColor`: the colour the stage reads.
    pub const SRC: u8 = 0;
    pub const BLOOM: u8 = 1;
    /// `uDepth`, `uTrigDepth`, `texFBDepth`: read unfiltered.
    pub const DEPTH: u8 = 2;
    /// `texUnitNoise`: the engine's noise, repeating.
    pub const NOISE: u8 = 3;
    /// `uHist`: unfiltered unless [`super::PostImages::hist_linear`].
    pub const HIST: u8 = 4;
    pub const VEL: u8 = 5;
    pub const REACT: u8 = 6;
    pub const WX: u8 = 7;
    pub const GLOW: u8 = 8;
    pub const LUT: u8 = 9;
    pub const LUT_PREV: u8 = 10;
    pub const MASK: u8 = 11;
    pub const EDGES: u8 = 12;
    pub const AREA: u8 = 13;
    /// `uSearch`: read unfiltered.
    pub const SEARCH: u8 = 14;
    /// `uBlend`: SMAA's blend weights.
    pub const WEIGHTS: u8 = 15;
    pub const VFOG_VOL: u8 = 16;
    pub const OVERLAY: u8 = 17;
    /// How many there are.
    pub const COUNT: usize = 18;
}

/// A post program's role for sampler `name`, as C# `PostChainVk.Images` names them; [`NO_ROLE`] for any other.
pub fn role_of(name: &str) -> u8 {
    match name {
        "uSrc" | "uHdr" | "uCur" | "texFBColor" => role::SRC,
        "uBloom" => role::BLOOM,
        "uDepth" | "uTrigDepth" | "texFBDepth" => role::DEPTH,
        "texUnitNoise" => role::NOISE,
        "uHist" => role::HIST,
        "uVel" => role::VEL,
        "uReact" => role::REACT,
        "uWx" => role::WX,
        "uGlow" => role::GLOW,
        "uLut" => role::LUT,
        "uLutPrev" => role::LUT_PREV,
        "uMask" => role::MASK,
        "uEdges" => role::EDGES,
        "uArea" => role::AREA,
        "uSearch" => role::SEARCH,
        "uBlend" => role::WEIGHTS,
        "uVFogVol" => role::VFOG_VOL,
        "uOverlay" => role::OVERLAY,
        _ => NO_ROLE,
    }
}

/// One post draw's images by role, and the samplers they are read through (C# mirror `RustAlloyPostImages`, 96
/// bytes). A null image binds the stand-in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct PostImages {
    pub image: [ImageId; role::COUNT],
    pub linear: SamplerId,
    pub nearest: SamplerId,
    /// Linear, mipmapped and repeating: the noise's.
    pub repeat: SamplerId,
    /// What a declaration with nothing to read binds: 2D and 3D.
    pub stand_in: [ImageId; 2],
    /// 1: `uHist` is read filtered.
    pub hist_linear: u32,
}

impl PostImages {
    /// Each role's image and the sampler it is read through, for [`crate::reflect::Inputs::roles`].
    pub fn roles(&self) -> [(ImageId, SamplerId); role::COUNT] {
        let mut r = [(ImageId::NULL, self.linear); role::COUNT];
        for (i, slot) in r.iter_mut().enumerate() {
            let sampler = match i as u8 {
                role::DEPTH | role::SEARCH => self.nearest,
                role::NOISE => self.repeat,
                role::HIST if self.hist_linear == 0 => self.nearest,
                _ => self.linear,
            };
            *slot = (self.image[i], sampler);
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_role_reads_through_its_sampler() {
        let mut p = PostImages { linear: SamplerId(1), nearest: SamplerId(2), repeat: SamplerId(3), ..PostImages::default() };
        for (i, img) in p.image.iter_mut().enumerate() {
            *img = ImageId(100 + i as u32);
        }
        let r = p.roles();
        assert_eq!(r[role::SRC as usize], (ImageId(100), SamplerId(1)));
        assert_eq!(r[role::DEPTH as usize].1, SamplerId(2));
        assert_eq!(r[role::SEARCH as usize].1, SamplerId(2));
        assert_eq!(r[role::NOISE as usize].1, SamplerId(3));
        assert_eq!(r[role::HIST as usize].1, SamplerId(2), "history unfiltered by default");
        p.hist_linear = 1;
        assert_eq!(p.roles()[role::HIST as usize].1, SamplerId(1));
        assert_eq!(size_of::<PostImages>(), 96);
    }

    #[test]
    fn every_name_the_shim_binds_has_its_role() {
        for (n, r) in [("uHdr", role::SRC), ("texFBDepth", role::DEPTH), ("uTrigDepth", role::DEPTH), ("uBlend", role::WEIGHTS), ("uOverlay", role::OVERLAY)] {
            assert_eq!(role_of(n), r, "{n}");
        }
        assert_eq!(role_of("texUnit7"), NO_ROLE);
    }
}
