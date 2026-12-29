//! Alloy's GUI pass on Vulkan (pass 70; C# `GuiPassVk`): the engine's captured GUI layers, CX's windows and the
//! theme reveal, recorded into the flush's command list. The shim keeps what faces C# objects -- the capture, the
//! texture names' images, the content programs' texts and compiles, the model views' targets, the window vertex
//! upload -- and hands each flush over once: [`GuiFrame`] and the views at [`GuiState::begin`], then one call per
//! step ([`GuiState::record`] for a run of layers, [`GuiState::windows`], [`GuiState::theme`], [`GuiState::clear`]),
//! each over compact arrays it filled ([`GuiLayer`], [`GuiDraw`], [`GuiBind`], the window commands).
//!
//! A step opens one render pass per run of layers that share a target, as the C# did: the draws are recorded aside
//! and go in when the pass closes, after the loose arena's bytes they read are uploaded. A model view on model
//! materials draws in phases (base, the coverage layer, the order-free front and accumulation passes and their
//! resolve, then the sorted alpha it hosts); a view whose translucent draws need it is solved over black and white
//! and composited. Each draw's admission, blend key and topology are [`cx_core::alloy::pass::gui_draw`]'s.
//!
//! Programs are reflected ([`crate::reflect`]) and held by an id the shim gives: the fixed ones below, and one per
//! content program or weighted variant from [`PROG_DYNAMIC`]. Pipelines are made on first ask per key, a refusal
//! remembered.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::gui_draw::{
    ADMIT_FRINGE, ADMIT_SKIP, ADMIT_SOLID, NO_BLEND, NO_TOPOLOGY, OVER, PHASE_ACCUMULATE,
    PHASE_BASE, PHASE_COVERAGE, PHASE_FRONT, PHASE_HOSTED, admit, blend_key, key_factors, model_samples, needs_solve,
    sorted_alpha, topology, window_scissor,
};
use cx_core::alloy::shader::slots;
use cx_core::ui::area_swap::waited;
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::device::interlude::Look;
use cx_vk::error::Refusal;
use cx_vk::execute::encode::{Bindings, Encoder};
use cx_vk::types::{
    Access, AttachmentBlend, BlendFactor, BufferBinding, BufferId, ColorAttachment, ColorMask, CompareOp, CullMode,
    DepthAttachment, DepthState, DrawIndexedCmd, Format, ImageBinding, ImageDescFfi, ImageId, ImageKind, ImageUse,
    IndexBufferCmd, IndexType, LoadOp, PipelineDescFfi, PipelineId, RasterState, Rect, SamplerId, StoreOp, Topology,
    VertexLayoutId,
};

use crate::device::PassDevice;
use crate::frame::engine::{self, EngineTerms, STD140_BYTES};
use crate::reflect::{Block, ENGINE_SLOT, LOOSE_SLOT, Loc, NO_ROLE, Reflected, Source};
use crate::{encoded, status};

/// Alloy's GUI program (`cx_gui_v` + `cx_gui_f`).
pub const PROG_GUI: u32 = 0;
/// The model-view solve's composite (`cx_mvsolve_f`).
pub const PROG_SOLVE: u32 = 1;
/// The theme reveal (`cx_theme_f`).
pub const PROG_THEME: u32 = 2;
/// The model view's order-free resolve (`cx_mvoit_f`).
pub const PROG_MODEL_RESOLVE: u32 = 3;
/// The model view's coverage seed and resolve (`cx_a2cseed_f`, `cx_mvcover_f`).
pub const PROG_COVER_SEED: u32 = 4;
pub const PROG_COVER_RESOLVE: u32 = 5;
/// CX's window programs, one per `UiDrawKind` from here.
pub const PROG_WINDOW: u32 = 6;
pub const WINDOW_KINDS: u32 = 5;
/// The area-change effect (`cx_areaswap_f`).
pub const PROG_SWAP: u32 = PROG_WINDOW + WINDOW_KINDS;
/// The first id the shim gives a content program or a weighted variant.
pub const PROG_DYNAMIC: u32 = 16;
/// No program: a draw through Alloy's GUI program, or a variant not built.
pub const NO_PROG: u32 = u32::MAX;

/// The model views a flush draws into: the live ones and the dolls the stills are drawn with (C# `NuiModelDoll.Dolls`).
/// At most 16, a bit each in [`GuiOut::late`].
pub const MAX_VIEWS: usize = 14;
/// The material units past the diffuse a content stage names (`texUnit1`..`texUnit10`), a [`GuiBind`] each.
pub const MAPS: usize = 10;
/// A layer's [`GuiLayer::view`]: the screen, or a view that is not drawn into (released, or refused its target).
pub const VIEW_SCREEN: i32 = -1;
pub const VIEW_RELEASED: i32 = -2;

/// [`GuiDraw::flags`].
pub const D_INDEXED: u32 = 1;
pub const D_BLEND: u32 = 1 << 1;
pub const D_DEPTH_TEST: u32 = 1 << 2;
pub const D_DEPTH_WRITE: u32 = 1 << 3;
pub const D_CULL: u32 = 1 << 4;
/// The mesh arena's geometry (else the flush's own stream).
pub const D_ARENA: u32 = 1 << 5;
/// The capture names a content program (C# `Content != 0`), whether or not one was made.
pub const D_CONTENT: u32 = 1 << 6;
/// [`GuiDraw::prog`] is a twin: the GUI program's body with the content table's terms.
pub const D_TWIN: u32 = 1 << 7;
/// The part's model class is blended, cutout.
pub const D_BLENDED: u32 = 1 << 8;
pub const D_CUTOUT: u32 = 1 << 9;
/// The part asks for the coverage layer (C# `ModelCoverage`).
pub const D_MODEL_COVERAGE: u32 = 1 << 10;
/// A hosted alpha draw whose content splits into a solid half and a fringe.
pub const D_SPLIT: u32 = 1 << 11;
/// The shim found the draw may accumulate order-free and built [`GuiDraw::front`] and [`GuiDraw::accum`].
pub const D_ACCUM_OK: u32 = 1 << 12;
/// The record's misc word says the texture, the environment map, comes bindless.
pub const D_BINDLESS_TEX: u32 = 1 << 13;
pub const D_BINDLESS_ENV: u32 = 1 << 14;
/// Written by the pass: the draw accumulates order-free this flush.
pub const D_WEIGHTED: u32 = 1 << 15;

/// [`GuiDraw::route`] bits, set by the pass for the shim's model trace: a bit per route the draw took this flush
/// (C# `ModelRoute`'s order; none: not traced).
pub const ROUTE_FALLBACK: u8 = 1;
pub const ROUTE_CAPTURED: u8 = 1 << 1;
pub const ROUTE_SOLID: u8 = 1 << 2;
pub const ROUTE_FRINGE: u8 = 1 << 3;
pub const ROUTE_SORTED: u8 = 1 << 4;
pub const ROUTE_WEIGHTED: u8 = 1 << 5;
pub const ROUTE_COVERAGE: u8 = 1 << 6;

/// A model view's colour (C# `ViewOf` makes it so).
const VIEW_FMT: u8 = Format::Rgba8 as u8;

/// [`UiCmd::kind`] of a text run and of a palette icon.
pub const KIND_TEXT: u8 = 0;
pub const KIND_ICON_PLT: u8 = 4;
/// The storage blocks a GUI program may declare: the draw records, the content table.
const SSBO_GUI: u32 = 8;
const SSBO_CONTENT: u32 = 15;

/// The PLT rows a palette icon reads (C# `TextRig.PltRows`).
pub const PLT_ROWS: usize = 10;

/// The cut a split draw's solid half takes, negated for its fringe (C# `AlloyClasses.SolidCut`).
pub const SOLID_CUT: f32 = 0.99;

/// The once-said lines.
const SAID_BLEND: u16 = 1;
const SAID_PRIM: u16 = 1 << 1;
const SAID_SOLVE: u16 = 1 << 2;

/// The sampled roles a program's declarations take, by name (and binding, for the material units).
const R_FRONT: u8 = 0;
const R_TEX: u8 = 1;
const R_ENV: u8 = 2;
const R_PLT: u8 = 3;
const R_PROBE: u8 = 4;
const R_PAL: u8 = 5;
const R_DEPTH: u8 = 6;
const R_MAP: u8 = 16;

fn role_of(name: &str, binding: u32) -> u8 {
    match name {
        "uModelFront" => R_FRONT,
        "uTex" | "texUnit0" => R_TEX,
        "uEnvMap" => R_ENV,
        "uPltPal" => R_PLT,
        "uProbe" => R_PROBE,
        "uPal" => R_PAL,
        "uDepth" => R_DEPTH,
        _ if (1..=MAPS as u32).contains(&binding) => R_MAP + binding as u8,
        _ => NO_ROLE,
    }
}

/// The material unit a role names, when a name took no role of its own: C#'s switch fell to the binding.
fn map_unit(role: u8, binding: u32) -> Option<usize> {
    if role >= R_MAP && role != NO_ROLE {
        return Some((role - R_MAP) as usize);
    }
    if matches!(role, R_PAL | R_DEPTH | R_PLT | NO_ROLE) && (1..=MAPS as u32).contains(&binding) {
        return Some(binding as usize);
    }
    None
}

/// An image and the sampler it is read through (C# mirror `RustAlloyGuiBind`, 8 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct GuiBind {
    pub image: ImageId,
    pub sampler: SamplerId,
}

/// A window command's two binds, its texture and its palette (C# mirror `RustAlloyGuiWinBind`, 16 bytes); a null
/// image reads the stand-in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct GuiWinBind {
    pub tex: GuiBind,
    pub pal: GuiBind,
}

/// One captured layer (C# mirror `RustAlloyGuiLayer`, 60 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct GuiLayer {
    /// The viewport and the scissor.
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub sx: i32,
    pub sy: i32,
    pub sw: i32,
    pub sh: i32,
    /// The layer's draws in the draw array.
    pub first: i32,
    pub count: i32,
    pub near: f32,
    pub far: f32,
    /// The GL texture drawn into; 0 = the screen.
    pub target: u32,
    /// The model view it draws into (0..[`MAX_VIEWS`]), [`VIEW_SCREEN`] or [`VIEW_RELEASED`].
    pub view: i32,
    /// The layer clears the depth.
    pub clear: u8,
    pub _pad: [u8; 3],
}

/// One captured draw, resolved by the shim (C# mirror `RustAlloyGuiDraw`, 120 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct GuiDraw {
    /// The vertex layout and buffers; a null one is a draw with no layout (not drawn, counted).
    pub layout: VertexLayoutId,
    pub vtx: BufferId,
    pub idx: BufferId,
    /// The content program the capture names, made ([`NO_PROG`]: Alloy's GUI program).
    pub prog: u32,
    /// The weighted variants of the program the draw runs (with [`D_ACCUM_OK`]).
    pub front: u32,
    pub accum: u32,
    /// The draw: indexed, `first` is the first index; else the first vertex.
    pub count: i32,
    pub first: i32,
    pub base_vertex: i32,
    /// The content table entry (C# `ConAt`), -1 for none; its row and slot mask.
    pub con_at: i32,
    pub row: i32,
    pub slots: i32,
    /// The GL texture and environment map names: what a rebind compares.
    pub tex_name: i32,
    pub env_name: i32,
    /// The first of [`MAPS`] material binds in the maps array, -1 for none.
    pub maps_at: i32,
    /// GL primitive mode and blend factors.
    pub prim: u32,
    pub src: u32,
    pub dst: u32,
    /// `D_*` bits.
    pub flags: u32,
    /// The view depth the hosted alpha sorts by, and the model class's discard cut (-1: none).
    pub model_z: f32,
    pub discard: f32,
    /// The texture and environment map, resolved.
    pub tex: GuiBind,
    pub env: GuiBind,
    /// The uniform colour a content program reads, already in linear space when gamma is on.
    pub colour: [f32; 4],
    /// Set by the pass: `ROUTE_*` bits.
    pub route: u8,
    pub _pad: [u8; 3],
}

/// One model view's targets (C# mirror `RustAlloyGuiView`, 48 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct GuiView {
    pub colour: ImageId,
    pub depth: ImageId,
    /// The solve's two scratches.
    pub black: ImageId,
    pub white: ImageId,
    pub w: i32,
    pub h: i32,
    /// The GL texture it stands for.
    pub tex: u32,
    /// Its slot has closed (or none holds it): the order-free and coverage targets go.
    pub closed: u8,
    pub _pad: [u8; 3],
    /// The server's background (opaque black for none).
    pub bg: [f32; 4],
}

/// A flush's terms (C# mirror `RustAlloyGuiFrame`, 96 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct GuiFrame {
    /// The screen (or the flush's own target) and the GUI depth, at the GUI's size.
    pub screen: ImageId,
    pub depth: ImageId,
    pub w: i32,
    pub h: i32,
    /// The loose arena's buffer and its size; the device's uniform alignment.
    pub loose: BufferId,
    pub loose_cap: i32,
    pub uniform_align: i32,
    /// The draw records (SSBO 8) and the content table (SSBO 15) with its bytes sent.
    pub recs: BufferId,
    pub con_rows: BufferId,
    pub con_bytes: i32,
    /// The stand-ins: blank 2D, a material unit's (0, 0, 0, 1), a cube; the master palette (null: none).
    pub stand_in: ImageId,
    pub map_stand_in: ImageId,
    pub stand_in_cube: ImageId,
    pub palette: ImageId,
    pub linear: SamplerId,
    pub nearest: SamplerId,
    /// The bytes of the engine block a twin binds (`AlloyRenderer.EngineBytes`).
    pub engine_bytes: i32,
    /// The records' bone base (C# `DrawN * RecFloats / 4`).
    pub bone_start: i32,
    /// The engine's `worldtimerTimeOfDay`, an int as the twin's `uTimeOfDay` declares it.
    pub time_of_day: i32,
    /// The coverage layer's cut (`CoverageLayer.Cut`), and the `alloy.a2c` samples and the device's limit.
    pub cover_cut: f32,
    pub a2c: i32,
    pub max_samples: i32,
    /// Gamma correction is on; model materials are on (`ModelMaterials.Boot`); the coverage layer is armed; the
    /// order-free mode is on.
    pub gamma: u8,
    pub boot: u8,
    pub armed: u8,
    pub order_free: u8,
    /// The screen's format (the passes onto `screen` are made for it).
    pub screen_fmt: u8,
    /// `screen`'s alpha holds how much of the world still shows, for frame generation: it entered at 1, and every draw
    /// onto it scales it as it scales the colour under it.
    pub world_alpha: u8,
    pub _pad: [u8; 2],
}

/// One CX window command (C# `UiCmd`, read in place: 104 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct UiCmd {
    pub kind: u8,
    pub sampler: u8,
    pub clip: u8,
    pub _pad0: u8,
    pub tex: u32,
    pub pal: u32,
    pub first: i32,
    pub count: i32,
    pub rows_at: i32,
    pub alpha: f32,
    pub off_x: f32,
    pub off_y: f32,
    pub u1: f32,
    pub v0: f32,
    pub cx: i32,
    pub cy: i32,
    pub cw: i32,
    pub ch: i32,
    pub occl: u8,
    pub _pad1: [u8; 3],
    pub hidden: f32,
    pub wx: f32,
    pub wy: f32,
    pub wz: f32,
    pub ax: f32,
    pub ay: f32,
    pub circle_clip: u8,
    pub _pad2: [u8; 3],
    pub circle_x: f32,
    pub circle_y: f32,
    pub circle_r: f32,
}

/// A window list's terms (C# mirror `RustAlloyGuiWin`, 180 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct GuiWin {
    pub screen: ImageId,
    pub depth: ImageId,
    /// The presented size the pass opens at, and the list's view.
    pub present_w: i32,
    pub present_h: i32,
    pub view_w: i32,
    pub view_h: i32,
    pub vtx: BufferId,
    pub layout: VertexLayoutId,
    /// The scene's depth the occlusion test reads (with `scene`).
    pub scene_depth: ImageId,
    pub scene: u8,
    /// The screen's format.
    pub fmt: u8,
    pub _pad: [u8; 2],
    /// What a command without a scene test fades to (`TextRig.NoSceneTest`).
    pub no_scene_test: f32,
    pub ortho: [f32; 16],
    pub vp: [f32; 16],
    pub depth_k: [f32; 2],
}

/// The theme reveal's terms (C# mirror `RustAlloyGuiTheme`, 56 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct GuiTheme {
    pub target: ImageId,
    pub depth: ImageId,
    pub snap: ImageId,
    pub w: i32,
    pub h: i32,
    pub wave: [f32; 4],
    pub glow: [f32; 4],
    /// The target's format.
    pub fmt: u8,
    pub _pad: [u8; 3],
}

/// The area-change effect's terms (C# mirror `RustAlloyGuiSwap`, 220 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct GuiSwap {
    pub target: ImageId,
    pub depth: ImageId,
    /// The kept pictures of the area left and the one entered, each with its scene's depth.
    pub old: ImageId,
    pub old_depth: ImageId,
    pub new: ImageId,
    pub new_depth: ImageId,
    pub w: i32,
    pub h: i32,
    pub old_inv_vp: [f32; 16],
    pub new_inv_vp: [f32; 16],
    /// The player in each.
    pub old_at: [f32; 4],
    pub new_at: [f32; 4],
    /// The look's terms: seconds, leave, arrive, progress; its number for this change, and the picture's opacity.
    pub when: [f32; 4],
    pub seed: f32,
    pub alpha: f32,
    /// The target's format.
    pub fmt: u8,
    /// Which stock look, or none of them (`cx_core::ui::area_swap`'s styles).
    pub style: u8,
    /// Words stand over it.
    pub words: u8,
    pub _pad: u8,
}

impl GuiSwap {
    /// The whole screen is the look's and the area entered is not in it yet: what a load leaves standing. With words over it, it
    /// is the frame that stands: a picture drawn between two frames is without them.
    pub fn waiting(&self) -> bool {
        self.alpha >= 1.0 && self.when[2] <= 0.0 && self.words == 0
    }
}

/// What a step answers (C# mirror `RustAlloyGuiOut`, 24 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct GuiOut {
    /// `RECORDED` (splice `bytes`), `FAILED` (the flush refuses: the arena is full), `BAD_SLOT` (no frame begun).
    pub status: u8,
    pub _pad: u8,
    /// The model views, a bit each, that drew this step without something of theirs: a pipeline not made yet, geometry not
    /// on the device. What they show is not final.
    pub late: u16,
    pub bytes: i32,
    /// Counted this step: drawn, skipped (no pipeline, blend or topology), with no vertex layout.
    pub drawn: i32,
    pub skipped: i32,
    pub no_layout: i32,
    /// The loose arena the next flush wants (0: as it is).
    pub arena_need: i32,
}


/// A program's terms, found by name at load ([`Loc::NONE`] where it reads none).
#[derive(Clone, Copy)]
struct Terms {
    bone_start: Loc,
    gamma: Loc,
    row: Loc,
    slots: Loc,
    screen: Loc,
    time: Loc,
    coverage: Loc,
    mvp: Loc,
    mv: Loc,
    texture: Loc,
    colour: Loc,
    screen_params: Loc,
    unit0: Loc,
    bg: Loc,
    wave: Loc,
    glow: Loc,
    old_inv_vp: Loc,
    new_inv_vp: Loc,
    old_at: Loc,
    new_at: Loc,
    when: Loc,
    how: Loc,
    view: Loc,
    proj: Loc,
    offset: Loc,
    occl: Loc,
    anchor: Loc,
    crop: Loc,
    rows: Loc,
    vp: Loc,
    depth_k: Loc,
    scene: Loc,
    circle_clip: Loc,
}

impl Terms {
    fn of(r: &Reflected) -> Self {
        Self {
            bone_start: r.loc("uBoneStart"),
            gamma: r.loc("uGamma"),
            row: r.loc("uGuiRow"),
            slots: r.loc("uGuiSlots"),
            screen: r.loc("uGuiScreen"),
            time: r.loc("uTimeOfDay"),
            coverage: r.loc("uModelCoverage"),
            mvp: r.loc("m_mvp"),
            mv: r.loc("m_mv"),
            texture: r.loc("m_texture"),
            colour: r.loc("globalColor"),
            screen_params: r.loc("screenParams"),
            unit0: r.loc("texUnit0"),
            bg: r.loc("uBg"),
            wave: r.loc("uWave"),
            glow: r.loc("uGlow"),
            old_inv_vp: r.loc("uOldInvVp"),
            new_inv_vp: r.loc("uNewInvVp"),
            old_at: r.loc("uOldAt"),
            new_at: r.loc("uNewAt"),
            when: r.loc("uWhen"),
            how: r.loc("uHow"),
            view: r.loc("uView"),
            proj: r.loc("uProj"),
            offset: r.loc("uOffset"),
            occl: r.loc("uOccl"),
            anchor: r.loc("uAnchor"),
            crop: r.loc("uCrop"),
            rows: r.loc("uRows"),
            vp: r.loc("uVp"),
            depth_k: r.loc("uDepthK"),
            scene: r.loc("uScene"),
            circle_clip: r.loc("uCircleClip"),
        }
    }
}

/// One loaded program: its reflection, terms and the pipelines made from it so far (a refusal kept as the null id).
struct Prog {
    r: Reflected,
    t: Terms,
    pipes: Vec<(u64, PipelineId)>,
    /// An order-free accumulation variant: two targets (colour and revealage) under their own blends.
    accum: bool,
    /// The two stages as the translator took them, kept for a model view's weighted variants; `None` for a program that has
    /// none.
    model: Option<(String, String)>,
}

enum Entry {
    Empty,
    Refused,
    Ready(Prog),
}

fn prog_mut(progs: &mut [Entry], id: u32) -> Option<&mut Prog> {
    match progs.get_mut(id as usize) {
        Some(Entry::Ready(p)) => Some(p),
        _ => None,
    }
}

fn ready(progs: &[Entry], id: u32) -> bool {
    matches!(progs.get(id as usize), Some(Entry::Ready(_)))
}

/// [`prog_mut`]'s pipeline for `layout` under blend key `blend` and `topo` into `fmt`, made on first ask (C#
/// `GuiPassVk.Pipeline`): depth, culling, winding, the viewport and the depth range are dynamic, so one covers a
/// layer's per-draw state. The null id when refused: said once and not asked again, or asked at the next call for one
/// the device tries again. `world_alpha`: the target's alpha is [`GuiFrame::world_alpha`]'s.
#[allow(clippy::too_many_arguments)]
fn pipeline(
    dev: &impl PassDevice,
    p: &mut Prog,
    layout: VertexLayoutId,
    blend: u8,
    topo: u8,
    fmt: u8,
    samples: i32,
    coverage: bool,
    world_alpha: bool,
) -> PipelineId {
    let key = layout.0 as u64
        | (blend as u64) << 32
        | (topo as u64) << 40
        | (fmt as u64) << 48
        | ((samples as u64) & 0x1F) << 56
        | if coverage { 1 << 61 } else { 0 }
        | if world_alpha { 1 << 62 } else { 0 };
    if let Some(&(_, id)) = p.pipes.iter().find(|(k, _)| *k == key) {
        return id;
    }
    let mut d = PipelineDescFfi {
        layout,
        topo,
        raster: RasterState { cull: CullMode::None as u8, ..RasterState::default() },
        depth: DepthState { test: 1, write: 1, compare: CompareOp::LessEqual as u8, ..DepthState::default() },
        alpha_to_coverage: coverage as u8,
        ..PipelineDescFfi::default()
    };
    d.targets.color_count = 1;
    d.targets.colors[0] = fmt;
    d.targets.depth = Format::D32F as u8;
    d.targets.samples = samples;
    if p.accum {
        d.targets.color_count = 2;
        d.targets.colors[0] = Format::Rgba16F as u8;
        d.targets.colors[1] = Format::R16F as u8;
        d.blend[0] = factors(BlendFactor::One, BlendFactor::One, BlendFactor::One, BlendFactor::One);
        d.blend[1] = factors(BlendFactor::Zero, BlendFactor::OneMinusSrcColor, BlendFactor::Zero, BlendFactor::OneMinusSrcColor);
    } else if world_alpha {
        d.blend[0] = world_alpha_blend(blend);
    } else if blend != 0 {
        let (s, t) = key_factors(blend);
        d.blend[0] = AttachmentBlend { enable: 1, src_rgb: s, dst_rgb: t, src_a: s, dst_a: t, ..AttachmentBlend::default() };
    }
    let label = format!(
        "vk {} layout {} blend {} {:?} {:?}",
        p.r.label(),
        layout.0,
        blend,
        Topology::from_u8(topo).unwrap_or(Topology::Triangles),
        Format::from_u8(fmt).unwrap_or(Format::Unknown)
    );
    let id = match p.r.pipeline(dev, &d, &label) {
        Err(Refusal::NotYet) => return PipelineId::NULL,
        got => got.unwrap_or(PipelineId::NULL),
    };
    if id.is_null() {
        global_always(&format!("GuiPassVk: the device REFUSED pipeline {label} (logged above) -- attempting an available fallback"));
    }
    p.pipes.push((key, id));
    id
}

/// The area-change program drawn alone on a window image, over whatever it held: no depth target, no blend. Null when
/// refused, or until the device made it.
fn alone_pipeline(dev: &impl PassDevice, p: &mut Prog, fmt: u8) -> PipelineId {
    let key = 1 << 63 | (fmt as u64) << 48;
    if let Some(&(_, id)) = p.pipes.iter().find(|(k, _)| *k == key) {
        return id;
    }
    let mut d = fullscreen_desc(fmt, 1, DepthState::default(), AttachmentBlend::default());
    d.targets.depth = Format::Unknown as u8;
    let id = match p.r.pipeline(dev, &d, "vk gui area change alone") {
        Err(Refusal::NotYet) => return PipelineId::NULL,
        got => got.unwrap_or(PipelineId::NULL),
    };
    p.pipes.push((key, id));
    id
}

/// Set 0 of the program is its loose block and the first `images` sampled bindings, nothing else.
fn reads_only(r: &Reflected, images: u32) -> bool {
    !r.reads_engine() && !r.declares_storage(SSBO_GUI) && !r.declares_storage(SSBO_CONTENT) && r.sampled().all(|(b, ..)| b < images)
}

/// The colour blend of key `blend` (0: none, the source alone), with the alpha scaled by what the colour under it is
/// scaled by. Two factors have no such share in the alpha and leave it.
fn world_alpha_blend(blend: u8) -> AttachmentBlend {
    let (s, t) = if blend != 0 { key_factors(blend) } else { (BlendFactor::One as u8, BlendFactor::Zero as u8) };
    let kept = if t == BlendFactor::DstColor as u8 || t == BlendFactor::OneMinusDstAlpha as u8 { BlendFactor::One as u8 } else { t };
    AttachmentBlend { enable: 1, src_rgb: s, dst_rgb: t, src_a: BlendFactor::Zero as u8, dst_a: kept, ..AttachmentBlend::default() }
}

fn factors(src_rgb: BlendFactor, dst_rgb: BlendFactor, src_a: BlendFactor, dst_a: BlendFactor) -> AttachmentBlend {
    AttachmentBlend {
        enable: 1,
        src_rgb: src_rgb as u8,
        dst_rgb: dst_rgb as u8,
        src_a: src_a as u8,
        dst_a: dst_a as u8,
        ..AttachmentBlend::default()
    }
}

/// A fullscreen triangle's pipeline (the resolves): no depth test unless `depth`, no culling, one target.
fn fullscreen_desc(fmt: u8, samples: i32, depth: DepthState, blend: AttachmentBlend) -> PipelineDescFfi {
    let mut d = PipelineDescFfi {
        raster: RasterState { cull: CullMode::None as u8, ..RasterState::default() },
        depth,
        ..PipelineDescFfi::default()
    };
    d.targets.color_count = 1;
    d.targets.colors[0] = fmt;
    d.targets.depth = Format::D32F as u8;
    d.targets.samples = samples;
    d.blend[0] = blend;
    d
}

/// The flush's loose uniform arena: blocks appended at the device's uniform alignment, uploaded ahead of the pass
/// that reads them.
struct Arena {
    bytes: Vec<u8>,
    used: usize,
    align: usize,
    /// What the next flush should size the buffer to (0: as it is).
    need: i32,
}

/// The arena's ceiling (C# `LooseMax`).
pub const LOOSE_MAX: i32 = 16 << 20;

impl Arena {
    /// Appends `b`: its offset, or -1 (said) if the flush outgrew the buffer, asking for more next flush.
    fn put(&mut self, b: &[u8]) -> i32 {
        let at = (self.used + self.align - 1) & !(self.align - 1);
        if at + b.len() > self.bytes.len() {
            let len = self.bytes.len() as i32;
            self.need = self.need.max(len.saturating_mul(2)).min(LOOSE_MAX);
            global_always(&format!(
                "GuiPassVk: the GUI's loose arena is full at {len} bytes -- growing next flush (up to {LOOSE_MAX} bytes); this frame's GUI is NOT DRAWN"
            ));
            return -1;
        }
        self.bytes[at..at + b.len()].copy_from_slice(b);
        self.used = at + b.len();
        at as i32
    }

    /// The `len` bytes [`Self::put`] placed at `at`.
    fn at(&self, at: i32, len: usize) -> &[u8] {
        usize::try_from(at).ok().and_then(|a| self.bytes.get(a..a + len)).unwrap_or(&[])
    }
}

/// `p`'s block written by `write` and appended: its offset, 0 for a program that reads no block, -1 when full.
fn put_block(arena: &mut Arena, p: &mut Prog, write: impl FnOnce(&mut Block<'_>, &Terms)) -> i32 {
    if p.r.block_bytes() == 0 {
        return 0;
    }
    let t = p.t;
    let bytes = p.r.write_block(|b| write(b, &t));
    arena.put(bytes)
}

/// One model view slot: the shim's targets and the ones the pass makes beside them.
#[derive(Clone, Copy)]
struct View {
    v: GuiView,
    front: ImageId,
    front_depth: ImageId,
    accum: ImageId,
    reveal: ImageId,
    oit_failed: bool,
    ms_colour: ImageId,
    ms_depth: ImageId,
    /// The coverage pair's samples; negative after a refusal at that count.
    ms_samples: i32,
    drawn: bool,
    solved: bool,
}

const NO_VIEW: View = View {
    v: GuiView {
        colour: ImageId::NULL,
        depth: ImageId::NULL,
        black: ImageId::NULL,
        white: ImageId::NULL,
        w: 0,
        h: 0,
        tex: 0,
        closed: 0,
        _pad: [0; 3],
        bg: [0.0; 4],
    },
    front: ImageId::NULL,
    front_depth: ImageId::NULL,
    accum: ImageId::NULL,
    reveal: ImageId::NULL,
    oit_failed: false,
    ms_colour: ImageId::NULL,
    ms_depth: ImageId::NULL,
    ms_samples: 0,
    drawn: false,
    solved: false,
};

/// The render pass open on the main list.
#[derive(Clone, Copy)]
struct Pass {
    open: bool,
    colour: ImageId,
    depth: ImageId,
    reveal: ImageId,
    w: i32,
    h: i32,
    fmt: u8,
    arena0: usize,
    clear_depth: bool,
    clear_colour: bool,
    clear: [f32; 4],
}

const NO_PASS: Pass = Pass {
    open: false,
    colour: ImageId::NULL,
    depth: ImageId::NULL,
    reveal: ImageId::NULL,
    w: 0,
    h: 0,
    fmt: 0,
    arena0: 0,
    clear_depth: false,
    clear_colour: false,
    clear: [0.0; 4],
};

/// What the side list last bound, so a run of like draws binds once.
#[derive(Clone, Copy)]
struct Bound {
    pipe: PipelineId,
    state_set: bool,
    depth: DepthState,
    raster: RasterState,
    vtx: BufferId,
    idx: BufferId,
    prog: u32,
    loose: i32,
    tex: i32,
    env: i32,
    con_at: i32,
}

/// No program yet: the first draw binds its set.
const UNBOUND_PROG: u32 = u32::MAX - 1;

const UNBOUND: Bound = Bound {
    pipe: PipelineId::NULL,
    state_set: false,
    depth: DepthState { test: 0, write: 0, compare: 0 },
    raster: RasterState { cull: 0, front_cw: 0, depth_bias: 0, depth_clamp: 0 },
    vtx: BufferId::NULL,
    idx: BufferId::NULL,
    prog: UNBOUND_PROG,
    loose: 0,
    tex: 0,
    env: 0,
    con_at: 0,
};

const ZERO: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const ONE: [f32; 4] = [1.0; 4];
/// A draw at index `di` of the records reads its uniform terms from `RECORD_FLOATS` floats there (C# `GuiRec`).
pub const RECORD_FLOATS: usize = 64;


/// The GUI pass's state on one device.
pub struct GuiState {
    key: usize,
    progs: Vec<Entry>,
    frame: GuiFrame,
    begun: bool,
    arena: Arena,
    engine: Vec<u8>,
    engine_at: i32,
    gui_block_at: i32,
    views: [View; MAX_VIEWS],
    side: Encoder,
    pass: Pass,
    b: Bound,
    /// The layer's hosted alpha draws, back to front (C# `GuiCapture.ModelOrder`).
    order: Vec<u32>,
    resolve_pipe: PipelineId,
    resolve_failed: bool,
    seed_pipe: PipelineId,
    cover_resolve_pipe: PipelineId,
    cover_failed: bool,
    /// The front-distance image the accumulation pass samples.
    front_sample: ImageId,
    drawn: i32,
    skipped: i32,
    no_layout: i32,
    /// This step's [`GuiOut::late`].
    late: u16,
    said: u16,
    /// Said LIVE (once per device and shader reload).
    live: bool,
}

pub static GUI: SpinMutex<GuiState> = SpinMutex::new(GuiState::fresh(0));

impl GuiState {
    const fn fresh(key: usize) -> Self {
        Self {
            key,
            progs: Vec::new(),
            frame: GuiFrame {
                screen: ImageId::NULL,
                depth: ImageId::NULL,
                w: 0,
                h: 0,
                loose: BufferId::NULL,
                loose_cap: 0,
                uniform_align: 0,
                recs: BufferId::NULL,
                con_rows: BufferId::NULL,
                con_bytes: 0,
                stand_in: ImageId::NULL,
                map_stand_in: ImageId::NULL,
                stand_in_cube: ImageId::NULL,
                palette: ImageId::NULL,
                linear: SamplerId::NULL,
                nearest: SamplerId::NULL,
                engine_bytes: 0,
                bone_start: 0,
                time_of_day: 0,
                cover_cut: 0.0,
                a2c: 0,
                max_samples: 0,
                gamma: 0,
                boot: 0,
                armed: 0,
                order_free: 0,
                screen_fmt: 0,
                world_alpha: 0,
                _pad: [0; 2],
            },
            begun: false,
            arena: Arena { bytes: Vec::new(), used: 0, align: 16, need: 0 },
            engine: Vec::new(),
            engine_at: -1,
            gui_block_at: -1,
            views: [NO_VIEW; MAX_VIEWS],
            side: Encoder::new(),
            pass: NO_PASS,
            b: UNBOUND,
            order: Vec::new(),
            resolve_pipe: PipelineId::NULL,
            resolve_failed: false,
            seed_pipe: PipelineId::NULL,
            cover_resolve_pipe: PipelineId::NULL,
            cover_failed: false,
            front_sample: ImageId::NULL,
            drawn: 0,
            skipped: 0,
            no_layout: 0,
            late: 0,
            said: 0,
            live: false,
        }
    }

    fn adopt(&mut self, key: usize) {
        if self.key != key {
            *self = Self::fresh(key);
        }
    }

    /// The device was destroyed: nothing held on it is valid, and a later device may reuse its address.
    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            self.adopt(0);
        }
    }

    fn say(&mut self, bit: u16, line: impl FnOnce() -> String) {
        if self.said & bit == 0 {
            self.said |= bit;
            global_always(&line());
        }
    }

    /// Loads program `id` from the shim's reflected text (replacing what was there only once it reflected): 0 or the
    /// refusal code. A refusal that is `last` on a slot holding no program is said and remembered; `accum` marks an
    /// order-free accumulation variant.
    pub fn load(&mut self, dev: &impl PassDevice, id: u32, src: &Source<'_>, accum: bool, last: bool) -> u8 {
        self.adopt(dev.key());
        if id == NO_PROG || id as usize >= 1 << 16 {
            return status::BAD_SLOT;
        }
        let i = id as usize;
        if self.progs.len() <= i {
            self.progs.resize_with(i + 1, || Entry::Empty);
        }
        match Reflected::load_with(dev, src, role_of) {
            Ok(r) => {
                self.drop_one(dev, id);
                let t = Terms::of(&r);
                self.progs[i] = Entry::Ready(Prog { r, t, pipes: Vec::new(), accum, model: None });
                0
            }
            Err(r) => {
                // A failed reload keeps the program that drew before it; only a slot with none is refused.
                if last && !matches!(self.progs[i], Entry::Ready(_)) {
                    self.progs[i] = Entry::Refused;
                    global_always(&format!("reflected program {}: REFUSED (logged above) -- its stage sits out", src.label));
                }
                r.code()
            }
        }
    }

    /// Keeps the text program `id` was loaded from, when a model view's weighted variants can be made of it.
    pub fn keep_text(&mut self, id: u32, vs: &str, fs: &str) {
        if let Some(p) = prog_mut(&mut self.progs, id) {
            p.model = slots::is_model(fs).then(|| (vs.into(), fs.into()));
        }
    }

    /// Program `id`'s label and the text kept for its variants.
    pub fn text_of(&mut self, id: u32) -> Option<(String, String, String)> {
        let p = prog_mut(&mut self.progs, id)?;
        let (vs, fs) = p.model.clone()?;
        Some((p.r.label().into(), vs, fs))
    }

    /// Program `id` and its pipelines go (the shim let its program go).
    pub fn drop_one(&mut self, dev: &impl PassDevice, id: u32) {
        self.adopt(dev.key());
        let Some(e) = self.progs.get_mut(id as usize) else { return };
        if let Entry::Ready(p) = e {
            for &(_, pipe) in &p.pipes {
                dev.drop_pipeline(pipe);
            }
            p.r.destroy(dev);
        }
        *e = Entry::Empty;
        match id {
            PROG_MODEL_RESOLVE => {
                dev.drop_pipeline(self.resolve_pipe);
                self.resolve_pipe = PipelineId::NULL;
                self.resolve_failed = false;
            }
            PROG_COVER_SEED | PROG_COVER_RESOLVE => {
                dev.drop_pipeline(self.seed_pipe);
                dev.drop_pipeline(self.cover_resolve_pipe);
                self.seed_pipe = PipelineId::NULL;
                self.cover_resolve_pipe = PipelineId::NULL;
                self.cover_failed = false;
            }
            _ => {}
        }
    }

    /// Every program and pipeline goes (a shader reload); the views' targets stay. The next draw says LIVE again.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        self.adopt(dev.key());
        for id in 0..self.progs.len() as u32 {
            self.drop_one(dev, id);
        }
        self.live = false;
    }

    /// Is program `id` loaded (or refused for good)? The shim's `Ensure` asks before it compiles.
    pub fn has(&self, id: u32) -> u8 {
        match self.progs.get(id as usize) {
            Some(Entry::Ready(_)) => 1,
            Some(Entry::Refused) => 2,
            _ => 0,
        }
    }

    /// The window program `kind`'s pipeline into `fmt`, made now (the loading hold's prewarm).
    pub fn prewarm(&mut self, dev: &impl PassDevice, kind: u32, layout: VertexLayoutId, fmt: u8) {
        self.adopt(dev.key());
        if kind < WINDOW_KINDS
            && let Some(p) = prog_mut(&mut self.progs, PROG_WINDOW + kind)
        {
            pipeline(dev, p, layout, OVER, Topology::Triangles as u8, fmt, 1, false, false);
        }
    }

    /// A flush begins: its terms, the views' targets and the engine block a twin binds. The views whose slot
    /// closed, or whose layer or mode went, give their order-free and coverage targets back.
    pub fn begin(&mut self, dev: &impl PassDevice, f: &GuiFrame, views: &[GuiView], engine: &EngineTerms) -> u8 {
        self.adopt(dev.key());
        if f.loose.is_null() || f.loose_cap <= 0 {
            self.begun = false;
            return status::BAD_SLOT;
        }
        self.frame = *f;
        self.begun = true;
        let cap = f.loose_cap as usize;
        if self.arena.bytes.len() != cap {
            self.arena.bytes.resize(cap, 0);
        }
        self.arena.used = 0;
        self.arena.align = (f.uniform_align.max(16) as usize).next_power_of_two();
        self.arena.need = 0;
        self.engine.clear();
        self.engine.resize(STD140_BYTES, 0);
        let n = engine.write(usize::try_from(f.engine_bytes) == Ok(engine::bytes(true)), &mut self.engine);
        self.engine.truncate(n);
        self.engine_at = -1;
        self.gui_block_at = -1;
        self.pass = NO_PASS;
        self.drawn = 0;
        self.skipped = 0;
        self.no_layout = 0;
        self.late = 0;
        for k in 0..MAX_VIEWS {
            let nv = views.get(k).copied().unwrap_or(NO_VIEW.v);
            let old = self.views[k].v;
            // the colour image alone may change under a view: the shim takes a still's away when it is drawn
            if old.tex != nv.tex || old.depth != nv.depth || old.w != nv.w || old.h != nv.h {
                self.release_weighted(dev, k);
                self.release_coverage(dev, k);
            }
            let closed = nv.closed != 0;
            if self.views[k].ms_samples != 0 && (f.armed == 0 || closed) {
                self.release_coverage(dev, k);
            }
            if !self.views[k].accum.is_null() && (f.order_free == 0 || closed) {
                self.release_weighted(dev, k);
            }
            let v = &mut self.views[k];
            v.v = nv;
            v.drawn = false;
            v.solved = false;
        }
        status::READY
    }

    fn release_weighted(&mut self, dev: &impl PassDevice, k: usize) {
        let v = &mut self.views[k];
        for i in [v.front, v.front_depth, v.accum, v.reveal] {
            dev.drop_image(i);
        }
        v.front = ImageId::NULL;
        v.front_depth = ImageId::NULL;
        v.accum = ImageId::NULL;
        v.reveal = ImageId::NULL;
        v.oit_failed = false;
    }

    fn release_coverage(&mut self, dev: &impl PassDevice, k: usize) {
        let v = &mut self.views[k];
        dev.drop_image(v.ms_colour);
        dev.drop_image(v.ms_depth);
        v.ms_colour = ImageId::NULL;
        v.ms_depth = ImageId::NULL;
        v.ms_samples = 0;
    }

    /// Every target the pass made goes (the GUI's state is let go, or the device is closing). The shim's shader
    /// reload ends here, so the next draw says LIVE again.
    pub fn release(&mut self, dev: &impl PassDevice) {
        self.adopt(dev.key());
        for k in 0..MAX_VIEWS {
            self.release_weighted(dev, k);
            self.release_coverage(dev, k);
            self.views[k] = NO_VIEW;
        }
        self.live = false;
    }

    fn answer(&mut self, out: &mut GuiOut, st: u8, bytes: Option<usize>) {
        *out = GuiOut {
            status: if st == status::RECORDED && bytes.is_none() { status::FAILED } else { st },
            late: self.late,
            bytes: bytes.unwrap_or(0) as i32,
            drawn: self.drawn,
            skipped: self.skipped,
            no_layout: self.no_layout,
            arena_need: self.arena.need,
            ..GuiOut::default()
        };
        self.drawn = 0;
        self.skipped = 0;
        self.no_layout = 0;
        self.late = 0;
    }

    /// Model view `k` drew without something of its own.
    fn is_late(&mut self, k: usize) {
        self.late |= 1 << k;
    }

    /// The frame's clear: the screen's colour to `rgba` and its depth to the far plane (C# `FrameClear`).
    pub fn clear(&mut self, dev: &impl PassDevice, rgba: [f32; 4], out: &mut GuiOut) {
        self.adopt(dev.key());
        if !self.begun || self.frame.screen.is_null() || self.frame.depth.is_null() {
            return self.answer(out, status::BAD_SLOT, None);
        }
        let f = self.frame;
        let n = encoded::record(|e| {
            self.open(e, f.screen, f.depth, f.w, f.h, f.screen_fmt, true, true, rgba);
            self.close(e);
        });
        self.answer(out, status::RECORDED, n)
    }


    /// Close whatever pass is open and begin one over `colour` and `depth` (C# `Open`). The draws recorded aside go in
    /// when it closes, so the loose arena they read is uploaded ahead of them.
    #[allow(clippy::too_many_arguments)]
    fn open(&mut self, e: &mut Encoder, colour: ImageId, depth: ImageId, w: i32, h: i32, fmt: u8, clear_depth: bool, clear_colour: bool, clear: [f32; 4]) {
        self.close(e);
        self.pass = Pass {
            open: true,
            colour,
            depth,
            reveal: ImageId::NULL,
            w,
            h,
            fmt,
            arena0: self.arena.used,
            clear_depth,
            clear_colour,
            clear,
        };
        self.side.clear();
        self.b = UNBOUND;
    }

    /// The open pass's target carries [`GuiFrame::world_alpha`].
    fn world_alpha(&self) -> bool {
        self.frame.world_alpha != 0 && self.pass.colour == self.frame.screen
    }

    /// Upload the blocks the open pass's draws read, then begin it, splice its draws and end it (C# `Close`).
    fn close(&mut self, e: &mut Encoder) {
        let p = self.pass;
        if !p.open {
            return;
        }
        self.pass.open = false;
        let len = ((self.arena.used - p.arena0 + 3) & !3).min(self.arena.bytes.len() - p.arena0);
        if len > 0 {
            e.update_buffer(self.frame.loose, p.arena0 as i64, &self.arena.bytes[p.arena0..p.arena0 + len]);
        }
        let load = |c: bool| if c { LoadOp::Clear as u8 } else { LoadOp::Load as u8 };
        let mut colors = [ColorAttachment {
            image: p.colour,
            load: load(p.clear_colour),
            store: StoreOp::Store as u8,
            clear: if p.clear_colour { p.clear } else { [0.0; 4] },
            ..ColorAttachment::default()
        }; 2];
        let depth = DepthAttachment {
            image: p.depth,
            load: load(p.clear_depth),
            store: StoreOp::Store as u8,
            depth: 1.0,
            ..DepthAttachment::default()
        };
        self.readable(e, p.colour);
        let n = if p.reveal.is_null() {
            1
        } else {
            colors[1] = ColorAttachment { image: p.reveal, load: LoadOp::Clear as u8, store: StoreOp::Store as u8, clear: ONE, ..ColorAttachment::default() };
            2
        };
        e.begin_render_pass(&colors[..n], Some(depth));
        e.append(&self.side);
        e.end_render_pass();
    }

    /// Every image this flush drew into that the pass about to begin may sample -- a model view's own texture and the
    /// solve's two scratches -- handed over before it, where the backend places the barrier (C# `Readable`).
    fn readable(&self, e: &mut Encoder, colour: ImageId) {
        let mut set = [ImageId::NULL; 3 * MAX_VIEWS];
        let mut n = 0;
        for v in &self.views {
            if v.drawn && v.v.colour != colour && !v.v.colour.is_null() {
                set[n] = v.v.colour;
                n += 1;
            }
            if v.solved {
                for i in [v.v.black, v.v.white] {
                    if i != colour && !i.is_null() {
                        set[n] = i;
                        n += 1;
                    }
                }
            }
        }
        if n > 0 {
            e.read_images(&set[..n], Access::SampledRead);
        }
    }

    fn rect(&mut self, l: &GuiLayer) {
        self.side.set_viewport(Rect { x: l.x, y: l.y, w: l.w, h: l.h });
        self.side.set_scissor(Rect { x: l.sx, y: l.sy, w: l.sw, h: l.sh });
        self.side.set_depth_range(l.near, l.far);
    }

    /// A fullscreen triangle into the open pass at `w` x `h`, reading `images` (bound from slot 0).
    fn fullscreen(&mut self, pipe: PipelineId, w: i32, h: i32, depth: DepthState, ubo: Option<BufferBinding>, images: &[(ImageId, SamplerId)]) {
        let side = &mut self.side;
        side.set_pipeline(pipe);
        side.set_viewport(Rect { x: 0, y: 0, w, h });
        side.set_scissor(Rect { x: 0, y: 0, w, h });
        side.set_depth_range(0.0, 1.0);
        side.set_depth_state(depth);
        side.set_raster_state(RasterState::default());
        let mut maps = [ImageBinding::default(); 4];
        let n = images.len().min(4);
        for (i, &(image, sampler)) in images[..n].iter().enumerate() {
            maps[i] = ImageBinding { slot: i as u32, image, sampler, mip: 0 };
        }
        let ubo = ubo.as_slice();
        side.bind_set(0, &Bindings { uniforms: ubo, storage: &[], sampled: &maps[..n], storage_images: &[] });
        side.draw(3, 1, 0, 0);
        self.b = UNBOUND;
    }

    /// The captured layers `from`..`to` (C# `Record`): one pass per run of layers that share a target, a model view's
    /// run solved over black and white when its translucent draws need it. `draws` gains each draw's weighted bit and
    /// trace routes; `recs` are the flush's records (C# `GuiCapture.Records`).
    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &mut self,
        dev: &impl PassDevice,
        layers: &[GuiLayer],
        draws: &mut [GuiDraw],
        maps: &[GuiBind],
        recs: &[f32],
        from: usize,
        to: usize,
        out: &mut GuiOut,
    ) {
        self.adopt(dev.key());
        if !self.begun || self.frame.screen.is_null() || self.frame.depth.is_null() {
            return self.answer(out, status::BAD_SLOT, None);
        }
        let to = to.min(layers.len());
        let mut ok = true;
        let n = encoded::record(|e| ok = self.layers(dev, e, layers, draws, maps, recs, from, to));
        self.answer(out, if ok { status::RECORDED } else { status::FAILED }, n);
        if out.status == status::RECORDED && out.drawn > 0 && !self.live {
            self.live = true;
            global_always(&format!(
                "GuiPassVk: the Vulkan GUI pass is LIVE (Rust) -- its first drawing record drew {} draw(s) over layers \
                 {from}..{to}, {} sat out",
                out.drawn,
                out.skipped + out.no_layout
            ));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn layers(
        &mut self,
        dev: &impl PassDevice,
        e: &mut Encoder,
        layers: &[GuiLayer],
        draws: &mut [GuiDraw],
        maps: &[GuiBind],
        recs: &[f32],
        from: usize,
        to: usize,
    ) -> bool {
        let f = self.frame;
        let gamma = f.gamma != 0;
        // No target yet, which 0 does NOT mean here: 0 is the screen, so the first layer must open its pass.
        let mut cur = u32::MAX;
        let mut cur_view = VIEW_RELEASED;
        let mut released = false;
        let (mut li, mut solve, mut run_start, mut run_end) = (from, 0u8, 0usize, 0usize);
        while li < to || solve != 0 {
            if solve != 0 && li == run_end {
                let last = layers[run_start];
                let k = cur_view as usize;
                let v = self.views[k].v;
                if solve == 1 {
                    solve = 2;
                    li = run_start;
                    self.open(e, v.white, v.depth, last.w, last.h, VIEW_FMT, true, true, ONE);
                    self.views[k].solved = true;
                } else {
                    solve = 0;
                    self.open(e, v.colour, v.depth, last.w, last.h, VIEW_FMT, true, true, v.bg);
                    self.views[k].drawn = true;
                    self.resolve(dev, k, last.w, last.h);
                    cur = u32::MAX;
                    if li >= to {
                        break;
                    }
                }
                continue;
            }
            let l = layers[li];
            li += 1;
            let mut reopen = l.clear != 0;
            if l.target != cur {
                cur = l.target;
                cur_view = l.view;
                // A released view's texture may be a reused GL name: draw nothing into it.
                released = cur != 0 && !(0..MAX_VIEWS as i32).contains(&l.view);
                if released {
                    continue;
                }
                if cur != 0 {
                    let k = l.view as usize;
                    let v = self.views[k].v;
                    if v.colour.is_null() {
                        released = true;
                        continue;
                    }
                    let wanted = ready(&self.progs, PROG_SOLVE) && {
                        run_end = self.run_end(layers, draws, li - 1, to);
                        self.wants_solve(layers, draws, li - 1, run_end) && v.bg[3] < 1.0
                    };
                    if wanted {
                        solve = 1;
                        run_start = li - 1;
                        self.open(e, v.black, v.depth, l.w, l.h, VIEW_FMT, true, true, ZERO);
                    } else {
                        self.open(e, v.colour, v.depth, l.w, l.h, VIEW_FMT, true, true, v.bg);
                        self.views[k].drawn = true;
                    }
                } else {
                    // A screen pass clears the depth only where the layer asks, as GL's loop does; a model view's
                    // own depth is cleared with its colour above.
                    self.open(e, f.screen, f.depth, f.w, f.h, f.screen_fmt, l.clear != 0, false, [0.0; 4]);
                }
                reopen = false;
            } else if released {
                continue;
            }
            // The run's depth clear rides on its FIRST view, drawn or not: skipped with an empty layer, it left last
            // flush's text quads in the buffer, and everything behind them failed there.
            if reopen {
                let p = self.pass;
                self.open(e, p.colour, p.depth, p.w, p.h, p.fmt, true, false, [0.0; 4]);
            }
            if l.count == 0 || l.w <= 0 || l.h <= 0 {
                continue;
            }
            self.rect(&l);
            let cw = cur != 0;
            let drew = if cw && f.boot != 0 {
                self.model_layer(dev, e, &l, draws, maps, recs, gamma)
            } else {
                self.draws(dev, &l, draws, maps, recs, cw, gamma, PHASE_BASE, 0, 1)
            };
            if !drew {
                return false;
            }
        }
        self.close(e);
        true
    }

    /// Where the run of layers from `first` into its target ends (C# `GuiModelSolve.Wanted`'s scan).
    fn run_end(&self, layers: &[GuiLayer], _draws: &[GuiDraw], first: usize, to: usize) -> usize {
        let target = layers[first].target;
        let mut end = first;
        while end < to && layers[end].target == target {
            end += 1;
        }
        end
    }

    /// Does any draw of layers `first`..`end` want the view solved over black and white?
    fn wants_solve(&self, layers: &[GuiLayer], draws: &[GuiDraw], first: usize, end: usize) -> bool {
        let f = self.frame;
        layers[first..end].iter().any(|l| {
            let (a, b) = span(l, draws.len());
            draws[a..b].iter().any(|d| {
                let g = d.flags;
                needs_solve(
                    f.boot != 0,
                    g & D_ARENA != 0,
                    g & D_MODEL_COVERAGE != 0,
                    f.armed != 0,
                    g & D_CONTENT != 0,
                    g & D_BLENDED != 0,
                    g & D_BLEND != 0,
                    d.src,
                    d.dst,
                )
            })
        })
    }

    /// The solve's composite of the black and white halves over the view's background (C# `Resolve`).
    fn resolve(&mut self, dev: &impl PassDevice, k: usize, w: i32, h: i32) {
        let v = self.views[k].v;
        let Some(p) = prog_mut(&mut self.progs, PROG_SOLVE) else { return };
        let loose = put_block(&mut self.arena, p, |b, t| b.vec4(t.bg, v.bg));
        if loose < 0 {
            return;
        }
        let bytes = p.r.block_bytes() as i64;
        let pipe = pipeline(dev, p, VertexLayoutId::NULL, 0, Topology::Triangles as u8, self.pass.fmt, 1, false, false);
        if pipe.is_null() {
            self.is_late(k);
            return;
        }
        self.say(SAID_SOLVE, || format!("GuiPassVk: a model view with translucent draws is solved over black and white ({w}x{h})"));
        let ubo = BufferBinding { slot: LOOSE_SLOT, buffer: self.frame.loose, offset: loose as i64, bytes };
        let lin = self.frame.linear;
        self.fullscreen(pipe, w, h, DepthState::default(), Some(ubo), &[(v.black, lin), (v.white, lin)]);
    }


    /// A model view's layer on model materials (C# `ModelLayer`): the base draws, the coverage layer, the order-free
    /// front and accumulation passes and their resolve, then the sorted alpha it hosts.
    #[allow(clippy::too_many_arguments)]
    fn model_layer(&mut self, dev: &impl PassDevice, e: &mut Encoder, l: &GuiLayer, draws: &mut [GuiDraw], maps: &[GuiBind], recs: &[f32], gamma: bool) -> bool {
        let k = l.view as usize;
        let (count, weighted) = self.alpha_order(dev, k, l, draws);
        let samples = self.prepare_coverage(dev, k, l, draws);
        if !self.draws(dev, l, draws, maps, recs, true, gamma, PHASE_BASE, 0, samples) {
            return false;
        }
        if samples > 1 && !self.draw_coverage(dev, e, k, l, draws, maps, recs, gamma) {
            return false;
        }
        if weighted {
            let (dest, dest_fmt) = (self.pass.colour, self.pass.fmt);
            let v = self.views[k];
            self.open(e, v.front, v.front_depth, l.w, l.h, Format::R32F as u8, true, true, [0.0; 4]);
            self.rect(l);
            if !self.draws(dev, l, draws, maps, recs, true, gamma, PHASE_FRONT, 0, 1) {
                return false;
            }
            self.open(e, v.accum, v.v.depth, l.w, l.h, Format::Rgba16F as u8, false, true, [0.0; 4]);
            self.pass.reveal = v.reveal;
            e.read_images(&[v.front], Access::SampledRead);
            self.front_sample = v.front;
            self.rect(l);
            if !self.draws(dev, l, draws, maps, recs, true, gamma, PHASE_ACCUMULATE, 0, 1) {
                return false;
            }
            self.open(e, dest, v.v.depth, l.w, l.h, dest_fmt, false, false, [0.0; 4]);
            e.read_images(&[v.accum, v.reveal], Access::SampledRead);
            let near = self.frame.nearest;
            self.fullscreen(self.resolve_pipe, l.w, l.h, DepthState::default(), None, &[(v.accum, near), (v.reveal, near)]);
            self.rect(l);
        }
        count == 0 || self.draws(dev, l, draws, maps, recs, true, gamma, PHASE_HOSTED, count, 1)
    }

    /// The layer's sorted alpha draws: the ones that accumulate order-free are marked, the rest ordered back to
    /// front for the hosted phase (C# `AlphaOrder`). Their count, and whether any accumulates.
    fn alpha_order(&mut self, dev: &impl PassDevice, k: usize, l: &GuiLayer, draws: &mut [GuiDraw]) -> (usize, bool) {
        self.order.clear();
        let mut weighted = false;
        let (a, b) = span(l, draws.len());
        for i in a..b {
            draws[i].flags &= !D_WEIGHTED;
            let d = draws[i];
            if !sorted(&d) {
                continue;
            }
            if self.can_accumulate(dev, k, &d) {
                draws[i].flags |= D_WEIGHTED;
                weighted = true;
                continue;
            }
            let z = d.model_z;
            let mut j = self.order.len();
            self.order.push(i as u32);
            while j > 0 && draws[self.order[j - 1] as usize].model_z > z {
                self.order[j] = self.order[j - 1];
                j -= 1;
            }
            self.order[j] = i as u32;
        }
        (self.order.len(), weighted)
    }

    /// May this sorted alpha draw accumulate order-free? The shim found its program's variants and the content's
    /// verdict (`D_ACCUM_OK`); the pass makes the resolve, the variants' pipelines and the view's targets (C#
    /// `CanAccumulate` and `WeightedReady`).
    fn can_accumulate(&mut self, dev: &impl PassDevice, k: usize, d: &GuiDraw) -> bool {
        if self.frame.order_free == 0 || d.flags & D_ACCUM_OK == 0 || d.flags & D_ARENA == 0 {
            return false;
        }
        let topo = topology(d.prim);
        if topo == NO_TOPOLOGY || self.resolve_failed || self.views[k].oit_failed || d.layout.is_null() {
            return false;
        }
        if self.resolve_pipe.is_null() {
            let blend = factors(BlendFactor::OneMinusSrcAlpha, BlendFactor::SrcAlpha, BlendFactor::Zero, BlendFactor::One);
            let desc = fullscreen_desc(VIEW_FMT, 1, DepthState::default(), blend);
            self.resolve_pipe = match prog_mut(&mut self.progs, PROG_MODEL_RESOLVE) {
                Some(p) => match p.r.pipeline(dev, &desc, "vk model OIT resolve") {
                    Err(Refusal::NotYet) => {
                        self.is_late(k);
                        return false;
                    }
                    got => got.unwrap_or(PipelineId::NULL),
                },
                None => PipelineId::NULL,
            };
            if self.resolve_pipe.is_null() {
                self.resolve_failed = true;
                global_always("GuiPassVk: weighted resolve unavailable, keeping sorted previews");
                return false;
            }
        }
        let made = |progs: &mut [Entry], id: u32, fmt: Format| match prog_mut(progs, id) {
            Some(p) => !pipeline(dev, p, d.layout, 0, topo, fmt as u8, 1, false, false).is_null(),
            None => false,
        };
        if !made(&mut self.progs, d.front, Format::R32F) || !made(&mut self.progs, d.accum, Format::Rgba16F) {
            self.is_late(k);
            return false;
        }
        let v = self.views[k];
        if !v.accum.is_null() {
            return true;
        }
        let (w, h) = (v.v.w, v.v.h);
        let colour = ImageUse::COLOR_TARGET | ImageUse::SAMPLED;
        let front = make_image(dev, Format::R32F, colour, w, h, 1, "model front distance");
        let front_depth = make_image(dev, Format::D32F, ImageUse::DEPTH_TARGET, w, h, 1, "model front depth");
        let accum = make_image(dev, Format::Rgba16F, colour, w, h, 1, "model accumulation");
        let reveal = make_image(dev, Format::R16F, colour, w, h, 1, "model revealage");
        let v = &mut self.views[k];
        v.front = front;
        v.front_depth = front_depth;
        v.accum = accum;
        v.reveal = reveal;
        if !front.is_null() && !front_depth.is_null() && !accum.is_null() && !reveal.is_null() {
            return true;
        }
        let tex = v.v.tex;
        self.release_weighted(dev, k);
        self.views[k].oit_failed = true;
        global_always(&format!("GuiPassVk: refused weighted targets for {tex}, using sorted blending"));
        false
    }

    /// The layer's coverage samples (C# `PrepareCoverage`): 2 when the knob and the device take them and every coverage
    /// draw has its pipeline at that count, with the view's multisampled pair made; else 1.
    fn prepare_coverage(&mut self, dev: &impl PassDevice, k: usize, l: &GuiLayer, draws: &[GuiDraw]) -> i32 {
        let f = self.frame;
        let samples = model_samples(f.a2c, f.max_samples);
        let ms = self.views[k].ms_samples;
        if ms != 0 && ms.abs() != samples {
            self.release_coverage(dev, k);
        }
        if samples < 2 || self.cover_failed || self.views[k].ms_samples < 0 {
            return 1;
        }
        let mut any = false;
        let (a, b) = span(l, draws.len());
        for d in &draws[a..b] {
            if !covers(d) {
                continue;
            }
            let topo = topology(d.prim);
            if topo == NO_TOPOLOGY || d.layout.is_null() {
                return 1;
            }
            let twin = d.prog != NO_PROG && d.flags & D_TWIN != 0 && ready(&self.progs, d.prog);
            if twin && (d.con_at < 0 || f.con_rows.is_null()) {
                return 1;
            }
            let id = if d.prog != NO_PROG && ready(&self.progs, d.prog) { d.prog } else { PROG_GUI };
            let Some(p) = prog_mut(&mut self.progs, id) else { return 1 };
            if pipeline(dev, p, d.layout, 0, topo, Format::Rgba16F as u8, samples, true, false).is_null() {
                self.is_late(k);
                return 1;
            }
            any = true;
        }
        if !any {
            return 1;
        }
        if self.views[k].ms_samples == samples {
            return samples;
        }
        if !ready(&self.progs, PROG_COVER_SEED) || !ready(&self.progs, PROG_COVER_RESOLVE) {
            self.cover_failed = true;
            global_always("GuiPassVk: model coverage shaders unavailable, using single-sample cutouts");
            return 1;
        }
        if self.seed_pipe.is_null()
            && let Some(p) = prog_mut(&mut self.progs, PROG_COVER_SEED)
        {
            let desc = fullscreen_desc(
                Format::Rgba16F as u8,
                samples,
                DepthState { test: 1, write: 1, compare: CompareOp::Always as u8, ..DepthState::default() },
                AttachmentBlend { masked: ColorMask::all().bits(), ..AttachmentBlend::default() },
            );
            self.seed_pipe = match p.r.pipeline(dev, &desc, &format!("vk model coverage seed {samples}x")) {
                Err(Refusal::NotYet) => {
                    self.is_late(k);
                    return 1;
                }
                got => got.unwrap_or(PipelineId::NULL),
            };
        }
        if self.cover_resolve_pipe.is_null()
            && let Some(p) = prog_mut(&mut self.progs, PROG_COVER_RESOLVE)
        {
            let blend = factors(BlendFactor::One, BlendFactor::OneMinusSrcAlpha, BlendFactor::One, BlendFactor::OneMinusSrcAlpha);
            let desc = fullscreen_desc(VIEW_FMT, 1, nearer_or_equal(), blend);
            self.cover_resolve_pipe = match p.r.pipeline(dev, &desc, "vk model coverage resolve") {
                Err(Refusal::NotYet) => {
                    self.is_late(k);
                    return 1;
                }
                got => got.unwrap_or(PipelineId::NULL),
            };
        }
        let v = self.views[k].v;
        if !self.seed_pipe.is_null() && !self.cover_resolve_pipe.is_null() {
            let colour = make_image(dev, Format::Rgba16F, ImageUse::COLOR_TARGET | ImageUse::SAMPLED, v.w, v.h, samples, "model coverage colour");
            let depth = make_image(dev, Format::D32F, ImageUse::DEPTH_TARGET | ImageUse::SAMPLED, v.w, v.h, samples, "model coverage depth");
            let view = &mut self.views[k];
            view.ms_colour = colour;
            view.ms_depth = depth;
            if !colour.is_null() && !depth.is_null() {
                global_always(&format!("GuiPassVk: model coverage ready at {samples}x for target {} ({}x{})", v.tex, v.w, v.h));
                view.ms_samples = samples;
                return samples;
            }
        }
        self.release_coverage(dev, k);
        self.views[k].ms_samples = -samples;
        global_always(&format!("GuiPassVk: model coverage unavailable at {samples}x, using single-sample cutouts"));
        1
    }

    /// The coverage layer (C# `DrawCoverage`): the view's depth seeded into the multisampled pair, the coverage draws,
    /// then the pair resolved over the pass they left.
    #[allow(clippy::too_many_arguments)]
    fn draw_coverage(&mut self, dev: &impl PassDevice, e: &mut Encoder, k: usize, l: &GuiLayer, draws: &mut [GuiDraw], maps: &[GuiBind], recs: &[f32], gamma: bool) -> bool {
        let (dest, dest_fmt) = (self.pass.colour, self.pass.fmt);
        let v = self.views[k];
        let near = self.frame.nearest;
        self.open(e, v.ms_colour, v.ms_depth, v.v.w, v.v.h, Format::Rgba16F as u8, true, true, [0.0; 4]);
        e.read_images(&[v.v.depth], Access::SampledRead);
        let always = DepthState { test: 1, write: 1, compare: CompareOp::Always as u8, ..DepthState::default() };
        self.fullscreen(self.seed_pipe, v.v.w, v.v.h, always, None, &[(v.v.depth, near)]);
        self.rect(l);
        if !self.draws(dev, l, draws, maps, recs, true, gamma, PHASE_COVERAGE, 0, v.ms_samples) {
            return false;
        }
        self.open(e, dest, v.v.depth, v.v.w, v.v.h, dest_fmt, false, false, [0.0; 4]);
        e.read_images(&[v.ms_colour, v.ms_depth], Access::SampledRead);
        self.fullscreen(self.cover_resolve_pipe, v.v.w, v.v.h, nearer_or_equal(), None, &[(v.ms_colour, near), (v.ms_depth, near)]);
        self.rect(l);
        true
    }


    /// The GUI program's block for this flush: its two terms are the flush's, so it is appended once and every draw
    /// through the program names the same offset (C# `GuiBlock`).
    fn gui_block(&mut self, gamma: bool) -> i32 {
        if self.gui_block_at < 0 {
            let bones = self.frame.bone_start;
            self.gui_block_at = match prog_mut(&mut self.progs, PROG_GUI) {
                Some(p) => put_block(&mut self.arena, p, |b, t| {
                    b.i32(t.bone_start, bones);
                    b.i32(t.gamma, gamma as i32);
                }),
                None => 0,
            };
        }
        self.gui_block_at
    }

    /// A content draw's block (C# `ContentBlock`): a twin's terms (the GUI program's two, the content row and the
    /// screen), behind the engine block it binds; else the engine's own terms out of draw `di`'s record.
    #[allow(clippy::too_many_arguments)]
    fn content_block(&mut self, prog: u32, twin: bool, d: &GuiDraw, di: usize, cut: f32, solid: f32, w: i32, h: i32, gamma: bool, recs: &[f32]) -> i32 {
        let f = self.frame;
        if twin && self.engine_at < 0 {
            self.engine_at = self.arena.put(&self.engine);
            if self.engine_at < 0 {
                return -1;
            }
        }
        let Some(p) = prog_mut(&mut self.progs, prog) else { return 0 };
        let size = [w as f32, h as f32];
        if twin {
            return put_block(&mut self.arena, p, |b, t| {
                b.i32(t.bone_start, f.bone_start);
                b.i32(t.gamma, gamma as i32);
                b.i32(t.row, d.row);
                b.i32(t.slots, d.slots);
                b.vec2(t.coverage, [cut, solid]);
                b.i32(t.time, f.time_of_day);
                b.vec2(t.screen, size);
            });
        }
        let rec = recs.get(di * RECORD_FLOATS..(di + 1) * RECORD_FLOATS);
        put_block(&mut self.arena, p, |b, t| {
            if let Some(r) = rec {
                let mut m = [0.0f32; 16];
                m.copy_from_slice(&r[0..16]);
                b.mat4(t.mvp, &m);
                m.copy_from_slice(&r[16..32]);
                b.mat4(t.mv, &m);
                // the record's 2x2 (a, b, c, d) as the column-major matrix whose products give u' = a*u + b*v, v' = c*u + d*v
                let tex = [r[32], r[34], 0.0, 0.0, r[33], r[35], 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
                b.mat4(t.texture, &tex);
            }
            b.vec4(t.colour, d.colour);
            b.vec2(t.screen_params, size);
            b.i32(t.unit0, 0);
        })
    }

    /// One layer's draws in one phase (C# `Draws`): capture order, or the hosted alpha's back-to-front `order` in
    /// the late phase. False when the arena is full (the flush refuses).
    #[allow(clippy::too_many_arguments)]
    fn draws(
        &mut self,
        dev: &impl PassDevice,
        l: &GuiLayer,
        draws: &mut [GuiDraw],
        maps: &[GuiBind],
        recs: &[f32],
        cw: bool,
        gamma: bool,
        phase: u8,
        count: usize,
        samples: i32,
    ) -> bool {
        let f = self.frame;
        let view = usize::try_from(l.view).ok().filter(|&k| k < MAX_VIEWS);
        let model = view.is_some() && f.boot != 0;
        let covering = phase == PHASE_COVERAGE;
        let late = phase == PHASE_HOSTED;
        let weighted = phase == PHASE_FRONT || phase == PHASE_ACCUMULATE;
        let n = if late { count } else { l.count.max(0) as usize };
        for i in 0..n {
            let di = if late { self.order[i] as usize } else { l.first as usize + i };
            let Some(&d) = draws.get(di) else { continue };
            let g = d.flags;
            let arena = g & D_ARENA != 0;
            let named = g & D_CONTENT != 0;
            let sorted = sorted(&d);
            let mut solid = match admit(phase, model, g & D_WEIGHTED != 0, samples, covers(&d), sorted, named, g & D_SPLIT != 0) {
                ADMIT_SKIP => continue,
                ADMIT_SOLID => SOLID_CUT,
                ADMIT_FRINGE => -SOLID_CUT,
                _ => 0.0,
            };
            let indexed = g & D_INDEXED != 0;
            if d.layout.is_null() || d.vtx.is_null() || (indexed && d.idx.is_null()) {
                if let Some(k) = view {
                    self.is_late(k);
                }
                self.no_layout += 1;
                continue;
            }
            let topo = topology(d.prim);
            if topo == NO_TOPOLOGY {
                self.say(SAID_PRIM, || {
                    format!(
                        "GuiPassVk: a GUI draw assembles primitive mode 0x{:x}, which the render seam has no topology for -- such draws are NOT DRAWN on Vulkan",
                        d.prim
                    )
                });
                self.skipped += 1;
                continue;
            }
            let mut blend = blend_key(g & D_BLEND != 0, d.src, d.dst);
            if blend == NO_BLEND {
                self.say(SAID_BLEND, || {
                    format!(
                        "GuiPassVk: a GUI draw blends with GL factors 0x{:x}/0x{:x}, which the render seam has no twin for -- such draws are NOT DRAWN on Vulkan",
                        d.src, d.dst
                    )
                });
                self.skipped += 1;
                continue;
            }
            let mut content = if named && d.prog != NO_PROG && ready(&self.progs, d.prog) { d.prog } else { NO_PROG };
            let mut twin = content != NO_PROG && g & D_TWIN != 0;
            // a twin with no terms for this draw or no table to read takes the baked texel
            if twin && (d.con_at < 0 || f.con_rows.is_null()) {
                content = NO_PROG;
                twin = false;
            }
            if solid != 0.0 && !twin {
                if !late {
                    continue;
                }
                solid = 0.0;
            }
            let captured = blend;
            let cut = if covering {
                f.cover_cut
            } else if model && arena {
                d.discard
            } else {
                -1.0
            };
            if covering || solid > 0.0 || (model && arena && twin && g & D_CUTOUT != 0) {
                blend = 0;
            }
            let mut prog = if content != NO_PROG { content } else { PROG_GUI };
            if weighted {
                prog = if phase == PHASE_FRONT { d.front } else { d.accum };
                blend = 0;
            }
            let (fmt, world_alpha) = (self.pass.fmt, self.world_alpha());
            let mut pipe = match prog_mut(&mut self.progs, prog) {
                Some(p) if covering => pipeline(dev, p, d.layout, 0, topo, Format::Rgba16F as u8, samples, true, false),
                Some(p) => pipeline(dev, p, d.layout, blend, topo, fmt, 1, false, world_alpha),
                None => PipelineId::NULL,
            };
            if pipe.is_null()
                && let Some(k) = view
            {
                self.is_late(k);
            }
            if pipe.is_null() && model && content != NO_PROG && !weighted && !covering {
                if solid > 0.0 {
                    continue;
                }
                content = NO_PROG;
                twin = false;
                prog = PROG_GUI;
                if let Some(p) = prog_mut(&mut self.progs, prog) {
                    pipe = pipeline(dev, p, d.layout, captured, topo, fmt, 1, false, world_alpha);
                }
            }
            if pipe.is_null() {
                self.skipped += 1;
                continue;
            }
            let loose = if content != NO_PROG {
                self.content_block(prog, twin, &d, di, cut, solid, l.w, l.h, gamma, recs)
            } else if weighted {
                let bones = f.bone_start;
                match prog_mut(&mut self.progs, prog) {
                    Some(p) => put_block(&mut self.arena, p, |b, t| {
                        b.i32(t.bone_start, bones);
                        b.i32(t.gamma, gamma as i32);
                    }),
                    None => 0,
                }
            } else {
                self.gui_block(gamma)
            };
            if loose < 0 {
                return false;
            }
            let b = &mut self.b;
            let side = &mut self.side;
            if pipe != b.pipe {
                side.set_pipeline(pipe);
                b.pipe = pipe;
                b.state_set = false;
            }
            let write = phase == PHASE_FRONT || (phase != PHASE_ACCUMULATE && g & D_DEPTH_WRITE != 0);
            let depth = DepthState { test: (g & D_DEPTH_TEST != 0) as u8, write: write as u8, ..nearer_or_equal() };
            let raster = RasterState {
                cull: if g & D_CULL != 0 { CullMode::Back as u8 } else { CullMode::None as u8 },
                front_cw: cw as u8,
                ..RasterState::default()
            };
            if !b.state_set || depth != b.depth {
                side.set_depth_state(depth);
                b.depth = depth;
            }
            if !b.state_set || raster != b.raster {
                side.set_raster_state(raster);
                b.raster = raster;
            }
            b.state_set = true;
            if d.vtx != b.vtx {
                side.bind_vertex_buffer(d.vtx, 0);
                b.vtx = d.vtx;
            }
            if indexed && d.idx != b.idx {
                side.bind_index_buffer(IndexBufferCmd { buffer: d.idx, index_type: IndexType::U16 as u8, _pad: [0; 3], offset: 0 });
                b.idx = d.idx;
            }
            let bindless = content == NO_PROG || twin;
            let bt = bindless && g & D_BINDLESS_TEX != 0;
            let be = bindless && g & D_BINDLESS_ENV != 0;
            let tex_key = if bt { b.tex } else { d.tex_name };
            let env_key = if be { b.env } else { d.env_name };
            if b.prog != prog || b.loose != loose || b.tex != tex_key || b.env != env_key || b.con_at != d.con_at {
                if let Some(Entry::Ready(p)) = self.progs.get(prog as usize) {
                    bind_set(side, p, &f, self.engine_at, self.front_sample, loose, &d, maps, bt, be);
                }
                b.prog = prog;
                b.loose = loose;
                b.tex = if bt { -1 } else { d.tex_name };
                b.env = if be { -1 } else { d.env_name };
                b.con_at = d.con_at;
            }
            if indexed {
                side.draw_indexed(DrawIndexedCmd { indices: d.count, insts: 1, first_index: d.first, base_vertex: d.base_vertex, first_inst: di as i32 });
            } else {
                side.draw(d.count, 1, d.first, di as i32);
            }
            if phase != PHASE_FRONT && model && arena && named && d.con_at >= 0 {
                let route = if content == NO_PROG {
                    ROUTE_FALLBACK
                } else if covering {
                    ROUTE_COVERAGE
                } else if g & D_WEIGHTED != 0 {
                    ROUTE_WEIGHTED
                } else if solid > 0.0 {
                    ROUTE_SOLID
                } else if solid < 0.0 {
                    ROUTE_FRINGE
                } else if sorted {
                    ROUTE_SORTED
                } else {
                    ROUTE_CAPTURED
                };
                draws[di].route |= route;
            }
            self.drawn += 1;
        }
        true
    }

    /// CX's windows over the screen in a pass of their own (C# `Windows`): display space, depth off, one draw per
    /// command under its scissor. `binds` holds each command's texture and palette, resolved by the shim, and
    /// `rows` the palette icons' PLT rows. The shim uploads the vertices before.
    pub fn windows(&mut self, dev: &impl PassDevice, w: &GuiWin, cmds: &[UiCmd], binds: &[GuiWinBind], rows: &[i32], out: &mut GuiOut) {
        self.adopt(dev.key());
        if !self.begun || w.screen.is_null() {
            return self.answer(out, status::BAD_SLOT, None);
        }
        let mut ok = true;
        let n = encoded::record(|e| ok = self.window_list(dev, e, w, cmds, binds, rows));
        self.answer(out, if ok { status::RECORDED } else { status::FAILED }, n)
    }

    fn window_list(&mut self, dev: &impl PassDevice, e: &mut Encoder, w: &GuiWin, cmds: &[UiCmd], binds: &[GuiWinBind], rows: &[i32]) -> bool {
        let f = self.frame;
        self.open(e, w.screen, w.depth, w.present_w, w.present_h, w.fmt, false, false, [0.0; 4]);
        self.side.set_viewport(Rect { x: 0, y: 0, w: w.view_w, h: w.view_h });
        self.side.set_depth_range(0.0, 1.0);
        self.side.bind_vertex_buffer(w.vtx, 0);
        let world_alpha = self.world_alpha();
        let scene = w.scene != 0;
        let mut prev: Option<UiCmd> = None;
        let mut prev_loose = -1;
        let mut scissor: Option<(i32, i32, i32, i32)> = None;
        let mut pipe_bound = PipelineId::NULL;
        for (i, c) in cmds.iter().enumerate() {
            let id = PROG_WINDOW + c.kind as u32;
            let Some(p) = (if (c.kind as u32) < WINDOW_KINDS { prog_mut(&mut self.progs, id) } else { None }) else {
                self.skipped += 1;
                continue;
            };
            let pipe = pipeline(dev, p, w.layout, OVER, Topology::Triangles as u8, w.fmt, 1, false, world_alpha);
            if pipe.is_null() {
                self.skipped += 1;
                continue;
            }
            let same_kind = prev.is_some_and(|q| q.kind == c.kind);
            let same_fill = same_kind && prev.is_some_and(|q| same_win_fill(&q, c, rows));
            let loose = if same_fill {
                prev_loose
            } else {
                put_block(&mut self.arena, p, |b, t| win_fill(b, t, w, c, rows, scene))
            };
            if loose < 0 {
                return false;
            }
            let side = &mut self.side;
            // a pipeline bind re-asserts the pipeline's own depth and raster state, so a window's must follow it
            if pipe != pipe_bound {
                side.set_pipeline(pipe);
                side.set_depth_state(DepthState::default());
                side.set_raster_state(RasterState::default());
                pipe_bound = pipe;
            }
            let sc = window_scissor(c.clip != 0, c.cx, c.cy, c.cw, c.ch, w.view_w, w.view_h);
            if scissor != Some(sc) {
                side.set_scissor(Rect { x: sc.0, y: sc.1, w: sc.2, h: sc.3 });
                scissor = Some(sc);
            }
            let same_tex = same_kind
                && prev.is_some_and(|q| (c.kind == KIND_TEXT || (c.tex == q.tex && c.sampler == q.sampler)) && (c.kind != KIND_ICON_PLT || c.pal == q.pal));
            if !same_fill || !same_tex || loose != prev_loose {
                let ubo = [BufferBinding { slot: LOOSE_SLOT, buffer: f.loose, offset: loose as i64, bytes: p.r.block_bytes() as i64 }];
                let mut img = [ImageBinding::default(); 4];
                let mut nt = 0;
                let stand_in = (f.stand_in, f.nearest);
                let bind = |k: usize| match binds.get(i).map(|b| if k == 0 { b.tex } else { b.pal }) {
                    Some(b) if !b.image.is_null() => (b.image, b.sampler),
                    _ => stand_in,
                };
                for (binding, role, _) in p.r.sampled() {
                    if nt == img.len() {
                        break;
                    }
                    let (image, sampler) = match role {
                        R_TEX => bind(0),
                        R_PAL => bind(1),
                        R_DEPTH if scene => (w.scene_depth, f.nearest),
                        _ => stand_in,
                    };
                    img[nt] = ImageBinding { slot: binding, image, sampler, mip: 0 };
                    nt += 1;
                }
                side.bind_set(0, &Bindings { uniforms: &ubo, storage: &[], sampled: &img[..nt], storage_images: &[] });
            }
            prev = Some(*c);
            prev_loose = loose;
            side.draw(c.count, 1, c.first, 0);
            self.drawn += 1;
        }
        self.close(e);
        true
    }

    /// The theme reveal over `t.target` (C# `DrawThemeReveal`): a fullscreen pass sampling the snapshot, blended over.
    /// The shim made the snapshot and its copy.
    pub fn theme(&mut self, dev: &impl PassDevice, t: &GuiTheme, out: &mut GuiOut) {
        self.adopt(dev.key());
        if !self.begun || t.target.is_null() || t.snap.is_null() {
            return self.answer(out, status::BAD_SLOT, None);
        }
        let mut ok = true;
        let n = encoded::record(|e| {
            e.read_images(&[t.snap], Access::SampledRead);
            self.open(e, t.target, t.depth, t.w, t.h, t.fmt, false, false, [0.0; 4]);
            let size = [t.w as f32, t.h as f32];
            let world_alpha = self.world_alpha();
            let Some(p) = prog_mut(&mut self.progs, PROG_THEME) else {
                self.close(e);
                return;
            };
            let loose = put_block(&mut self.arena, p, |b, k| {
                b.vec4(k.wave, t.wave);
                b.vec4(k.glow, t.glow);
                b.vec2(k.view, size);
            });
            if loose < 0 {
                ok = false;
                return;
            }
            let bytes = p.r.block_bytes() as i64;
            let pipe = pipeline(dev, p, VertexLayoutId::NULL, OVER, Topology::Triangles as u8, t.fmt, 1, false, world_alpha);
            if !pipe.is_null() {
                let ubo = BufferBinding { slot: LOOSE_SLOT, buffer: self.frame.loose, offset: loose as i64, bytes };
                let lin = self.frame.linear;
                self.fullscreen(pipe, t.w, t.h, DepthState::default(), Some(ubo), &[(t.snap, lin)]);
                self.drawn += 1;
            }
            self.close(e);
        });
        self.answer(out, if ok { status::RECORDED } else { status::FAILED }, n)
    }

    /// The area-change effect can draw into `fmt` at once: its program and pipeline are made, by this call when they are
    /// not, so that no load waits for them.
    pub fn swap_ready(&mut self, dev: &impl PassDevice, fmt: u8) -> bool {
        self.adopt(dev.key());
        let Some(p) = prog_mut(&mut self.progs, PROG_SWAP) else { return false };
        if dev.shows_on() {
            let _ = alone_pipeline(dev, p, fmt);
        }
        // with frame generation the area entered may be the first drawn into a screen whose alpha counts
        [false, true].map(|a| pipeline(dev, p, VertexLayoutId::NULL, OVER, Topology::Triangles as u8, fmt, 1, false, a)).iter().all(|id| !id.is_null())
    }

    /// The area-change effect over `t.target` (C# `AreaSwapOver`): a fullscreen pass over the two kept pictures. The
    /// shim made the pictures and their copies.
    pub fn swap(&mut self, dev: &impl PassDevice, t: &GuiSwap, out: &mut GuiOut) {
        self.adopt(dev.key());
        let images = [t.old, t.old_depth, t.new, t.new_depth];
        if !self.begun || t.target.is_null() || images.iter().any(|i| i.is_null()) {
            return self.answer(out, status::BAD_SLOT, None);
        }
        let mut ok = true;
        let n = encoded::record(|e| {
            e.read_images(&images, Access::SampledRead);
            self.open(e, t.target, t.depth, t.w, t.h, t.fmt, false, false, [0.0; 4]);
            let world_alpha = self.world_alpha();
            let Some(p) = prog_mut(&mut self.progs, PROG_SWAP) else {
                self.close(e);
                return;
            };
            let loose = put_block(&mut self.arena, p, |b, k| {
                b.mat4(k.old_inv_vp, &t.old_inv_vp);
                b.mat4(k.new_inv_vp, &t.new_inv_vp);
                b.vec4(k.old_at, t.old_at);
                b.vec4(k.new_at, t.new_at);
                b.vec4(k.when, t.when);
                b.vec4(k.how, [t.w as f32 / t.h.max(1) as f32, t.seed, t.alpha, t.style as f32]);
            });
            if loose < 0 {
                ok = false;
                return;
            }
            let bytes = p.r.block_bytes() as i64;
            let (lin, near) = (self.frame.linear, self.frame.nearest);
            if t.waiting() && dev.shows_on() {
                let pipeline = alone_pipeline(dev, p, t.fmt);
                // the area entered is not read yet, and its images are the next frame's to draw into
                let images = [(t.old, lin), (t.old_depth, near), (t.old, lin), (t.old_depth, near)];
                if let Some(at) = p.t.when.at(16).filter(|_| !pipeline.is_null() && reads_only(&p.r, images.len() as u32)) {
                    let block = self.arena.at(loose, p.r.block_bytes());
                    dev.show_on(&Look { pipeline, images: &images, slot: LOOSE_SLOT, block, at, terms: t.when, advance: waited });
                }
            }
            let pipe = pipeline(dev, p, VertexLayoutId::NULL, OVER, Topology::Triangles as u8, t.fmt, 1, false, world_alpha);
            if !pipe.is_null() {
                let ubo = BufferBinding { slot: LOOSE_SLOT, buffer: self.frame.loose, offset: loose as i64, bytes };
                let maps = [(t.old, lin), (t.old_depth, near), (t.new, lin), (t.new_depth, near)];
                self.fullscreen(pipe, t.w, t.h, DepthState::default(), Some(ubo), &maps);
                self.drawn += 1;
            }
            self.close(e);
        });
        self.answer(out, if ok { status::RECORDED } else { status::FAILED }, n)
    }
}

/// Program `p`'s set 0 for one draw (C# `BindSet`): its loose block, the engine block a twin reads, the records and
/// the content table, and each sampler it declares bound to the image its name means, or the stand-in.
#[allow(clippy::too_many_arguments)]
fn bind_set(side: &mut Encoder, p: &Prog, f: &GuiFrame, engine_at: i32, front: ImageId, loose: i32, d: &GuiDraw, maps: &[GuiBind], bt: bool, be: bool) {
    let mut ubo = [BufferBinding::default(); 2];
    let mut nu = 0;
    if loose >= 0 && p.r.block_bytes() > 0 {
        ubo[nu] = BufferBinding { slot: LOOSE_SLOT, buffer: f.loose, offset: loose as i64, bytes: p.r.block_bytes() as i64 };
        nu += 1;
    }
    if engine_at >= 0 && p.r.reads_engine() {
        ubo[nu] = BufferBinding { slot: ENGINE_SLOT, buffer: f.loose, offset: engine_at as i64, bytes: f.engine_bytes as i64 };
        nu += 1;
    }
    let mut ssbo = [BufferBinding::default(); 2];
    let mut ns = 0;
    if p.r.declares_storage(SSBO_GUI) {
        ssbo[ns] = BufferBinding { slot: SSBO_GUI, buffer: f.recs, offset: 0, bytes: 0 };
        ns += 1;
    }
    if p.r.declares_storage(SSBO_CONTENT) {
        ssbo[ns] = BufferBinding { slot: SSBO_CONTENT, buffer: f.con_rows, offset: 0, bytes: f.con_bytes as i64 };
        ns += 1;
    }
    let stand_in = (f.stand_in, f.nearest);
    let given = |b: GuiBind| if b.image.is_null() { stand_in } else { (b.image, b.sampler) };
    let mut img = [ImageBinding::default(); 20];
    let mut nt = 0;
    for (binding, role, _) in p.r.sampled() {
        if nt == img.len() {
            break;
        }
        let (image, sampler) = match role {
            R_FRONT => (front, f.nearest),
            R_TEX if bt => stand_in,
            R_TEX => given(d.tex),
            R_ENV if be => stand_in,
            R_ENV => given(d.env),
            R_PLT if !f.palette.is_null() => (f.palette, f.nearest),
            R_PROBE => (f.stand_in_cube, f.nearest),
            _ => match map_unit(role, binding) {
                // an empty or unresolved unit reads (0, 0, 0, 1)
                Some(u) => match maps.get((d.maps_at.max(0) as usize) + u - 1) {
                    Some(b) if d.maps_at >= 0 && !b.image.is_null() => (b.image, b.sampler),
                    _ => (f.map_stand_in, f.nearest),
                },
                None => stand_in,
            },
        };
        img[nt] = ImageBinding { slot: binding, image, sampler, mip: 0 };
        nt += 1;
    }
    side.bind_set(0, &Bindings { uniforms: &ubo[..nu], storage: &ssbo[..ns], sampled: &img[..nt], storage_images: &[] });
}

/// Do two window commands write the same block (C# `SameWinFill`)?
fn same_win_fill(a: &UiCmd, b: &UiCmd, rows: &[i32]) -> bool {
    let fade = |c: &UiCmd, none: f32| if c.occl != 0 { c.hidden } else { none };
    let plt = |c: &UiCmd| rows.get(c.rows_at.max(0) as usize..c.rows_at.max(0) as usize + PLT_ROWS);
    a.alpha == b.alpha
        && a.off_x == b.off_x
        && a.off_y == b.off_y
        && a.wx == b.wx
        && a.wy == b.wy
        && a.wz == b.wz
        && a.ax == b.ax
        && a.ay == b.ay
        && a.occl == b.occl
        && fade(a, 0.0) == fade(b, 0.0)
        && a.circle_clip == b.circle_clip
        && (a.circle_clip == 0 || (a.circle_x == b.circle_x && a.circle_y == b.circle_y && a.circle_r == b.circle_r))
        && (a.kind != KIND_ICON_PLT || (a.u1 == b.u1 && a.v0 == b.v0 && plt(a) == plt(b)))
}

/// One window command's block (C# `WinFill`), as the GL replay sets it.
fn win_fill(b: &mut Block<'_>, t: &Terms, w: &GuiWin, c: &UiCmd, rows: &[i32], scene: bool) {
    b.mat4(t.proj, &w.ortho);
    b.vec2(t.offset, [c.off_x, c.off_y]);
    b.vec4(t.occl, [c.wx, c.wy, c.wz, if c.occl != 0 { c.hidden } else { w.no_scene_test }]);
    b.vec2(t.anchor, [c.ax, c.ay]);
    b.vec4(t.circle_clip, [c.circle_x, c.circle_y, if c.circle_clip != 0 { c.circle_r } else { 0.0 }, c.alpha]);
    b.i32(t.scene, scene as i32);
    if c.kind == KIND_ICON_PLT {
        b.vec2(t.crop, [c.u1, c.v0]);
        let at = c.rows_at.max(0) as usize;
        if let Some(r) = rows.get(at..at + PLT_ROWS) {
            b.each_i32(t.rows, r);
        }
    }
    if !scene {
        return;
    }
    b.mat4(t.vp, &w.vp);
    b.vec2(t.depth_k, w.depth_k);
    b.vec2(t.view, [w.view_w as f32, w.view_h as f32]);
}

/// A draw on the mesh arena's records that the model view sorts or accumulates (C# `SortedAlpha`).
fn sorted(d: &GuiDraw) -> bool {
    let g = d.flags;
    sorted_alpha(g & D_ARENA != 0, g & D_CONTENT != 0, d.con_at >= 0, g & D_BLENDED != 0, g & D_BLEND != 0, d.src, d.dst)
}

/// A coverage draw (C# `IsCoverage`): a mesh-arena cutout whose part asks for the coverage layer.
fn covers(d: &GuiDraw) -> bool {
    let all = D_ARENA | D_CUTOUT | D_MODEL_COVERAGE;
    d.flags & all == all
}

/// A layer's draws in the draw array, clamped to it.
fn span(l: &GuiLayer, n: usize) -> (usize, usize) {
    let a = (l.first.max(0) as usize).min(n);
    (a, (a + l.count.max(0) as usize).min(n))
}

/// GL's `NearerOrEqual` depth test, writing.
fn nearer_or_equal() -> DepthState {
    DepthState { test: 1, write: 1, compare: CompareOp::LessEqual as u8, ..DepthState::default() }
}

/// An image the pass makes beside a view: `fmt` at `w` x `h` (`samples`), the null id when refused.
fn make_image(dev: &impl PassDevice, fmt: Format, usage: ImageUse, w: i32, h: i32, samples: i32, label: &str) -> ImageId {
    let desc = ImageDescFfi { kind: ImageKind::Tex2D as u8, fmt: fmt as u8, usage: usage.bits(), w, h, d: 1, mips: 1, layers: 1, samples, ..ImageDescFfi::default() };
    dev.image(&desc, label, "", true).ok().unwrap_or(ImageId::NULL)
}

#[cfg(test)]
mod tests;
