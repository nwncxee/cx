//! The hosted chain's terms (C# `FbPostStage`): the content's `fsfbpostpr` run whole as one stage of the stack reads
//! the engine's feature terms under the engine's own names, the camera the chain projects through, and -- built from
//! a native stage -- that stage's frame terms and images. The values come from the shim's one producer
//! (`AlloyRenderer.FeatureTerms`, which the unported passes still upload from); this writes them by name into the
//! stage's block, each with the lane count the shim's own upload used.

use bytemuck::{Pod, Zeroable};
use cx_vk::types::{BufferBinding, BufferId, ImageBinding};

use crate::frame::feat::{FeatLocs, FeatTerms, NativeLocs, NativeTerms};
use crate::reflect::{Block, Loc, Reflected};

/// One hosted draw's terms past the stage's own (C# mirror `RustAlloyHostTerms`, 1112 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct HostTerms {
    pub feat: FeatTerms,
    /// `m_view` and `m_view_inv`.
    pub view: [f32; 16],
    pub view_inv: [f32; 16],
    /// `cxInvVp`, `cxPrevVp`: the main view's, read under [`HostTerms::native`].
    pub inv_vp: [f32; 16],
    pub prev_vp: [f32; 16],
    /// `pixelParams`: 1/w, 1/h, w/h of the target.
    pub pixel_params: [f32; 3],
    /// `clipParams`: near, far, 1 - near/far.
    pub clip: [f32; 3],
    /// `cxEye`.
    pub frame_eye: [f32; 3],
    /// `uNdcToView`: tan of half the vertical field of view.
    pub ndc_to_view: f32,
    /// `cxFrame`, `cxMain`, `cxFresh`, `cxView`, `cxOverlay`.
    pub frame: i32,
    pub main: i32,
    pub fresh: i32,
    pub view_size: [i32; 2],
    pub overlay: i32,
    /// 1: the program was built from the chain's native stage, whose frame terms these are; 0 leaves them unwritten.
    pub native: u32,
    /// The frame's `CxImpulses` block; null for none.
    pub impulses: BufferId,
    /// The engine block staged this frame; a null buffer for none (a program that reads it then sits out).
    pub engine: BufferBinding,
}

impl Default for HostTerms {
    fn default() -> Self {
        Zeroable::zeroed()
    }
}

/// What the hosted draw binds beyond the stack's images: the terms, and the native stage's own sampled and storage
/// images by binding.
#[derive(Clone, Copy)]
pub struct Hosted<'a> {
    pub terms: &'a HostTerms,
    pub own: &'a [ImageBinding],
    pub storage_images: &'a [ImageBinding],
}

/// Where the hosted terms sit in one program's block, resolved by name once after its load.
#[derive(Clone, Copy)]
pub(super) struct HostLocs {
    feat: FeatLocs,
    view: [Loc; 2],
    pixel_params: Loc,
    clip: Loc,
    ndc_to_view: Loc,
    native: NativeLocs,
}

impl HostLocs {
    pub(super) const NONE: Self = Self {
        feat: FeatLocs::NONE,
        view: [Loc::NONE; 2],
        pixel_params: Loc::NONE,
        clip: Loc::NONE,
        ndc_to_view: Loc::NONE,
        native: NativeLocs::NONE,
    };

    /// Every name in `p`. Cold: once per load of the hosted slot (the scriptable names are formatted there).
    pub(super) fn of(p: &Reflected) -> Self {
        Self {
            feat: FeatLocs::of(&|n: &str| p.loc(n)),
            view: ["m_view", "m_view_inv"].map(|n| p.loc(n)),
            pixel_params: p.loc("pixelParams"),
            clip: p.loc("clipParams"),
            ndc_to_view: p.loc("uNdcToView"),
            native: NativeLocs::of(&|n: &str| p.loc(n)),
        }
    }

    /// `h` into the block, in the order and with the lanes of the shim's own upload. Hot: allocates nothing.
    pub(super) fn write(&self, b: &mut Block<'_>, h: &HostTerms) {
        self.feat.write(b, &h.feat);
        b.mat4(self.view[0], &h.view);
        b.mat4(self.view[1], &h.view_inv);
        b.vec3(self.pixel_params, h.pixel_params);
        b.vec3(self.clip, h.clip);
        b.f32(self.ndc_to_view, h.ndc_to_view);
        if h.native != 0 {
            self.native.write(b, &NativeTerms {
                inv_vp: h.inv_vp,
                prev_vp: h.prev_vp,
                eye: h.frame_eye,
                frame: h.frame,
                main: h.main,
                fresh: h.fresh,
                view: h.view_size,
                overlay: h.overlay,
            });
        }
    }
}
