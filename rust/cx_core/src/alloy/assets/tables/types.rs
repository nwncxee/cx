//! Constants, `#[repr(C)]` POD structs, and Verus specifications for `alloy::assets::tables`.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// 1. TexRegistry / TexScan / TexStream / ResLocate / ModelFeed / MtrFeed
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_REG_MAX_SLOTS: usize = 16_384;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_REG_MAX_CELLS: usize = 65_536;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_REG_MAX_GRID_SIDE: i32 = 16_384;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TXI_BLEND_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TXI_BLEND_ADDITIVE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TXI_BLEND_PUNCHTHROUGH: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ARTURO_DEFAULT_GRID: i32 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ARTURO_MAX_GRID: i32 = 512;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ARTURO_BYTES: usize = 256;
pub const ARTURO_TICK_SEC: f32 = 0.03;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_STREAM_LOADING_MS: i32 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_STREAM_PLACED_MS: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_STREAM_HOLD_CAP: usize = 16_384;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RES_TYPE_TGA: u16 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RES_TYPE_PLT: u16 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RES_TYPE_MDL: u16 = 2002;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RES_TYPE_WOK: u16 = 2016;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RES_TYPE_TXI: u16 = 2022;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RES_TYPE_MTR: u16 = 2072;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RES_TYPE_TTF: u16 = 2074;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RES_LOC_MAX_PATH: usize = 512;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RES_LOC_RESREF_CHARS: usize = 16;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_FEED_BUDGET: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_FEED_MAX_QUEUED: usize = 4096;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_QUEUE_ALREADY_KNOWN: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_QUEUE_ENQUEUE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_QUEUE_ALREADY_QUEUED: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_QUEUE_DROPPED_FULL: u8 = 3;

// ===========================================================================
// 2. PltColors / PltImage / PltPalettes / PltVerify / MtrDef / MtrParams
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_SLOTS: usize = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_ROWS_PER_SLOT: usize = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_WIDTH: usize = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_BPP: usize = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_HEIGHT: usize = 1792; // PLT_SLOTS * PLT_ROWS_PER_SLOT
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_ROW_BYTES: usize = 1024; // PLT_WIDTH * PLT_BPP
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_SLOT_BYTES: usize = 262_144; // PLT_ROWS_PER_SLOT * PLT_ROW_BYTES
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_MASTER_BYTES: usize = 1_835_008; // PLT_HEIGHT * PLT_ROW_BYTES
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_LAYERS: usize = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_ROW_WORDS: usize = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_WORDS_PER_RECORD: usize = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_FLAG_PLT: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_FLAG_CLAMP: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_FLAG_ROWS: u32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_CUT_ALPHA: u8 = 51;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_SOLID_ALPHA: u8 = 253;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_DEF_MAX_TEXTURES: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_DEF_LINE_MAX: usize = 512;
pub const MTR_DEF_MAX_EMISSIVE: f32 = 100.0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_LINE_SKIP: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_LINE_TEXTURE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_LINE_RENDERHINT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_LINE_SHADER_VS: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_LINE_SHADER_FS: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_LINE_SHADER_GS: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_LINE_TRANSPARENCY: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_LINE_TWOSIDED: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_LINE_VOLUMETRIC: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_LINE_SAMPLE_FB: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_LINE_PARAMETER: u8 = 10;

// ===========================================================================
// 3. TextFontBake / TextFontLoad / TextFonts / TextMarkup / TextQuads
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_ATLAS_PADDING: i32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_OVERSAMPLE: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_TTF_GLYPHS: i32 = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_TTF_CARET_SOURCE: i32 = 124; // '|'
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_MAX_ATLAS_WIDTH: i32 = 8192;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_MAX_POW2_I32: i32 = 1_073_741_824; // 1 << 30
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_FONT_RESREF_MAX: usize = 31;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_MARKUP_DEPTH: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_VERT_FLOATS: usize = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_VERTS_PER_GLYPH: usize = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_FLOATS_PER_GLYPH: usize = TEXT_VERT_FLOATS * TEXT_VERTS_PER_GLYPH; // 30
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_QUADS_MAX_BUDGET: i32 = 16_777_216;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FONT_REMAP_KEEP_TTF: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FONT_REMAP_DEFAULT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FONT_REMAP_GALAHAD: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FONT_REMAP_DIALOG_LARGE: u8 = 3;

// ===========================================================================
// 4. Misc Services (`DebugStringService`, `DrawFunnelService`, `MovieService`)
// ===========================================================================

pub const DEBUG_CELL_W: f32 = 10.0;
pub const DEBUG_CELL_H: f32 = 14.0;
pub const DEBUG_MIN_W: f32 = 300.0;
pub const DEBUG_MIN_H: f32 = 100.0;
pub const DEBUG_FACE_MIN_PX: f32 = 8.0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEBUG_MAX_STRINGS: usize = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEBUG_MAX_BYTES: usize = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEBUG_POSTED_TEXT_CAP: usize = 0x3FF; // 1023

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEBUG_CAP_EMPTY: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEBUG_CAP_ACCEPTED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEBUG_CAP_OVERFLOW: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_MODE_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_MODE_BATCH: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_MODE_STATS: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_VERDICT_ARMED: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_VERDICT_ALLOY_DISABLED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_VERDICT_MODE_NOT_BATCH: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_VERDICT_SYMBOLS_MISSING: u8 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVIE_STALE_PRESENTS: u32 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVIE_DECISION_SKIP: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVIE_DECISION_DRAW_ALLOY: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVIE_DECISION_FALLBACK_ENGINE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVIE_DECISION_STAND_BAD_DIMS: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVIE_DECISION_STAND_NO_SYMS: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVIE_DECISION_NOT_YET_NO_SCREEN: u8 = 5;

// ===========================================================================
// `#[repr(C)]` FFI-Safe Structs
// ===========================================================================

/// Parsed `.txi` cycle/material words (`TexRegistry.Cycle.cs` `ParseTxi`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct TxiCycleParse {
    pub num_x: i32,
    pub num_y: i32,
    pub fps: f32,
    pub blend: u8,
    pub decal: u8,
    pub cycle: u8,
    pub data: u8,
}

/// Result of advancing a flipbook cycle clock (`TexRegistry.Cycle.cs` `StepCycles`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CycleStepResult {
    pub next_acc: f32,
    pub next_frame: i32,
    pub stepped: u8,
    pub _pad: [u8; 3],
}

/// Parsed `.txi` Arturo ripple controller words (`TexRegistry.Arturo.cs` `ParseArturo`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ArturoTxiParse {
    pub grid_w: i32,
    pub grid_h: i32,
    pub distort: i32,
    pub angle: i32,
    pub amplitude: f32,
    pub speed: f32,
    pub on: u8,
    pub _pad: [u8; 3],
}

/// Result of advancing an Arturo ripple sub-step clock (`TexRegistry.Arturo.cs` `StepRipples`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ArturoStepResult {
    pub next_acc: f32,
    pub next_phase: f32,
    pub next_sub: i32,
    pub do_wave: u8,
    pub do_warp: u8,
    pub _pad: [u8; 2],
}

/// Overflow-free cell geometry & byte-span check (`TexScan.Scan`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TexScanCellBounds {
    pub cw: i32,
    pub ch: i32,
    pub x0: i32,
    pub y0: i32,
    pub stride: usize,
    pub image_bytes: usize,
    pub valid: u8,
    pub _pad: [u8; 7],
}

/// Bounds check for `ResLocate.LoosePath` assembly (`ResLocate.cs:258-272`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ResLoosePathResult {
    pub dir_copy_len: usize,
    pub resref_copy_len: usize,
    pub total_len: usize,
    pub need_sep: u8,
    pub ok: u8,
    pub _pad: [u8; 6],
}

/// Result of splitting a `ModelFeed` cache key (`<resref>.wok` vs `<resref>`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ModelKeySplit {
    pub name_len: usize,
    pub res_type: u16,
    pub is_wok: u8,
    pub _pad: [u8; 5],
}

/// Clamped PLT palette row index (`PltColors.Clamp`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PltClampResult {
    pub row: u16,
    pub clamped: u8,
    pub _pad: u8,
}

/// Packed 6-word PLT SSBO record (`PltColors.Stage`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PltRecordPack {
    pub words: [u32; PLT_WORDS_PER_RECORD],
}

/// Bounds-checked flat index into `PltColors._words` (`PltColors.WordAt`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PltWordIndexCheck {
    pub flat_idx: usize,
    pub valid: u8,
    pub _pad: [u8; 7],
}

/// Overflow-free blit plan for `PltPalettes.Compose`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PltComposePlan {
    pub base_off: usize,
    pub rows_to_copy: usize,
    pub row_src_bytes: usize,
    pub ok: u8,
    pub _pad: [u8; 7],
}

/// Classification of one `.mtr` line (`MtrDef.Line`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MtrLineClassification {
    pub kind: u8,
    pub tex_slot: u8,
    pub _pad: [u8; 6],
    pub rest_start: usize,
    pub rest_len: usize,
}

/// Parsed font name (`TextFontLoad.ParseName`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FontNameParse {
    pub resref_start: usize,
    pub resref_len: usize,
    pub point_size: i32,
    pub is_ttf: u8,
    pub _pad: [u8; 3],
}

/// Fitted power-of-two TTF atlas dimensions (`TextFontLoad.FitAtlasSize`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct AtlasSizeResult {
    pub width: i32,
    pub height: i32,
    pub ok: u8,
    pub _pad: [u8; 3],
}

/// Per-glyph UV + bearing coordinates (`TextFontLoad.GlyphCoords`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GlyphCoordsResult {
    pub ul_u: f32,
    pub ul_v: f32,
    pub ul_z: f32,
    pub lr_u: f32,
    pub lr_v: f32,
    pub lr_z: f32,
    pub ok: u8,
    pub _pad: [u8; 3],
}

/// Top/bottom halo trim texels (`TextFontLoad.GlyphTrim`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GlyphTrimResult {
    pub top_texels: f32,
    pub bot_texels: f32,
}

/// Output pixel of `TextFontLoad.Enhance`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct EnhancePixelResult {
    pub lum: u8,
    pub alpha: u8,
    pub ok: u8,
    pub _pad: u8,
}

/// 16-entry global colour ring (`TextMarkup.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct TextMarkupRing {
    pub stack: [[f32; 4]; TEXT_MARKUP_DEPTH],
    pub index: usize,
}

impl Default for TextMarkupRing {
    fn default() -> Self {
        Self {
            stack: [[1.0; 4]; TEXT_MARKUP_DEPTH],
            index: 0,
        }
    }
}

/// Result of parsing one text markup token (`TextMarkup.Process`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct MarkupStepResult {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
    pub consumed: u32,
}

/// Overflow-free allocation plan for `TextQuads.Build`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TextQuadAllocPlan {
    pub quad_floats: usize,
    pub run_cap: usize,
    pub ok: u8,
    pub _pad: [u8; 7],
}

/// Output of `TextQuads.SnapOrtho`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SnapOrthoResult {
    pub m41: f32,
    pub m42: f32,
    pub snapped: u8,
    pub _pad: [u8; 3],
}

/// Result of `DebugStringService.Place` (`AurPrintString` 10x14 grid placement).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DebugPlaceResult {
    pub x: f32,
    pub y_top: f32,
    pub cell_h: f32,
    pub clamped_col: i32,
    pub clamped_row: i32,
    pub ok: u8,
    pub _pad: [u8; 3],
}

/// One captured `AurPrintString` post (`DebugStringService.Post`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DebugPostRecord {
    pub col: i32,
    pub row: i32,
    pub len: u32,
    pub full: u32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// Result of attempting to capture one string into the debug ring (`DebugStringService.Capture`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct DebugCaptureOutcome {
    pub slot_idx: u32,
    pub stored_len: u32,
    pub full_len: u32,
    pub status: u8,
    pub first_overflow: u8,
    pub _pad: [u8; 2],
}

/// Boot decision for `DrawFunnelService.Initialize`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct DrawFunnelVerdict {
    pub armed: u8,
    pub mode: u8,
    pub reason: u8,
    pub _pad: u8,
}

/// Aspect-preserving NDC quad fit (`MoviePlate.Fit`), guarded against `<= 0` dimensions!
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct MoviePlateFit {
    pub sx: f32,
    pub sy: f32,
    pub valid: u8,
    pub _pad: [u8; 3],
}

/// Pending `ShowFrame` capture (`MovieService.PendingState`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MoviePendingFrame {
    pub self_ptr: usize,
    pub frame_w: i32,
    pub frame_h: i32,
    pub tex_w: i32,
    pub tex_h: i32,
    pub due: u8,
    pub _pad: [u8; 7],
}

/// Complete per-frame dispatch verdict for `MovieService.DrawPending`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MovieDrawDecision {
    pub action: u8,
    pub warn_knob_ignored: u8,
    pub _pad: [u8; 2],
}

// ===========================================================================
// Verus Specifications
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExTxiCycleParse(TxiCycleParse);

    #[verifier::external_type_specification]
    pub struct ExCycleStepResult(CycleStepResult);

    #[verifier::external_type_specification]
    pub struct ExArturoTxiParse(ArturoTxiParse);

    #[verifier::external_type_specification]
    pub struct ExArturoStepResult(ArturoStepResult);

    #[verifier::external_type_specification]
    pub struct ExTexScanCellBounds(TexScanCellBounds);

    #[verifier::external_type_specification]
    pub struct ExResLoosePathResult(ResLoosePathResult);

    #[verifier::external_type_specification]
    pub struct ExModelKeySplit(ModelKeySplit);

    #[verifier::external_type_specification]
    pub struct ExPltClampResult(PltClampResult);

    #[verifier::external_type_specification]
    pub struct ExPltRecordPack(PltRecordPack);

    #[verifier::external_type_specification]
    pub struct ExPltWordIndexCheck(PltWordIndexCheck);

    #[verifier::external_type_specification]
    pub struct ExPltComposePlan(PltComposePlan);

    #[verifier::external_type_specification]
    pub struct ExMtrLineClassification(MtrLineClassification);

    #[verifier::external_type_specification]
    pub struct ExFontNameParse(FontNameParse);

    #[verifier::external_type_specification]
    pub struct ExAtlasSizeResult(AtlasSizeResult);

    #[verifier::external_type_specification]
    pub struct ExGlyphCoordsResult(GlyphCoordsResult);

    #[verifier::external_type_specification]
    pub struct ExGlyphTrimResult(GlyphTrimResult);

    #[verifier::external_type_specification]
    pub struct ExEnhancePixelResult(EnhancePixelResult);

    #[verifier::external_type_specification]
    pub struct ExTextMarkupRing(TextMarkupRing);

    #[verifier::external_type_specification]
    pub struct ExMarkupStepResult(MarkupStepResult);

    #[verifier::external_type_specification]
    pub struct ExTextQuadAllocPlan(TextQuadAllocPlan);

    #[verifier::external_type_specification]
    pub struct ExSnapOrthoResult(SnapOrthoResult);

    #[verifier::external_type_specification]
    pub struct ExDebugPlaceResult(DebugPlaceResult);

    #[verifier::external_type_specification]
    pub struct ExDebugPostRecord(DebugPostRecord);

    #[verifier::external_type_specification]
    pub struct ExDebugCaptureOutcome(DebugCaptureOutcome);

    #[verifier::external_type_specification]
    pub struct ExDrawFunnelVerdict(DrawFunnelVerdict);

    #[verifier::external_type_specification]
    pub struct ExMoviePlateFit(MoviePlateFit);

    #[verifier::external_type_specification]
    pub struct ExMoviePendingFrame(MoviePendingFrame);

    #[verifier::external_type_specification]
    pub struct ExMovieDrawDecision(MovieDrawDecision);
}
