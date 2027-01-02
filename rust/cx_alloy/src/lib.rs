//! Alloy's render passes written in Rust, above the Vulkan backend (`cx_vk`) and below the C ABI (`cx_ffi`).
//! The frame is still ordered by C# (`AlloyRenderer`); a Rust pass is one call at its place in that frame.
//!
//! # Writing a pass (the how-to)
//!
//! **Where.** Pure decisions (sizes, grids, frame-order predicates, anything integer or boolean) go in
//! `cx_core::alloy::pass::<pass>`, Verus-specified, with unit tests. Device objects and recording go here, in
//! `src/<pass>/mod.rs`, tests in `src/<pass>/tests.rs`. Exports go in `cx_ffi/src/alloy/pass_<pass>.rs`, the C#
//! bridge in `managed/Framework/RustHost.AlloyPass.cs` (or a sibling `RustHost.AlloyPass<Pass>.cs` once it grows).
//!
//! **State.** One lifetime owner per pass: `pub static <PASS>: SpinMutex<<Pass>State>`, made by a `const fn
//! fresh(key)` (`tools/gates/rust-statics.sh` counts anything else). The state is keyed by
//! [`PassDevice::key`]. Its three resets, matching the C# `...State` classes:
//! - *device replaced*: the first call with another key starts over from `fresh` without destroying (the ids
//!   belong to the old device), and `cxrs_vk_dev_destroy` calls [`forget_device`] so a later device at the same
//!   address is not taken for the old one;
//! - *programs dropped* (a shader reload): `drop_programs` destroys the pipelines and wants them again, keeping
//!   targets and history;
//! - *resize*: the pass compares the extent it holds with the frame's and remakes its targets, destroying every
//!   one it made when any create fails (a half set is never kept).
//!
//! **Device.** Write the pass generic over [`PassDevice`] (implemented for `cx_vk::Device` as direct `api`
//! calls, and by [`fake::FakeDevice`] in tests). A create refused for room before the shim's last try is
//! [`Made::Room`]: answer [`status::NEED_ROOM`] and the shim evicts and records the pass again (its last try
//! may spill to system RAM); any other refusal is final.
//!
//! **Programs.** [`programs`] turns a slot number into SPIR-V (`.shd` overrides, translation, the toolchain, the
//! embedded fallback) and offers it to the pass, which makes the pipeline ([`device::load_program`]) and destroys the
//! modules. A record that finds a slot it needs still [`Program::Wanted`] answers [`status::NEED_PROGRAMS`] with the
//! slots' bits; the shim loads them by number (`cxrs_prog_load`), wakes the pipeline linker
//! (`VkBackend.WakeLinkerIfQueued`: a linked pipeline queues its optimised link) and records again. Add the pass to
//! [`load_program`] and [`drop_programs`] below.
//!
//! **Recording.** A pass records into the shared encoder ([`encoded::record`]) and answers the byte count;
//! the shim reserves that many bytes in its `CommandList` (`AppendRust`) and `cxrs_alloy_take` copies them in.
//! The bytes are the shim's own stream format, so they go through `cx_vk`'s verified decode, the barrier
//! tracker and the alias rules exactly as a C# pass's commands do, in list order: a mixed C# and Rust frame
//! records in the order the C# frame calls its passes. Never call the executor directly.
//!
//! **Inputs.** Knobs through `static K_X: KnobRef` (lock-free; read once per record into a `Knobs` value the
//! record takes, so tests pass their own). Frame inputs (frame number, matrices, the viewport, engine state C#
//! reads) through one `#[repr(C)]` frame struct the C# side mirrors. Another pass's output through its
//! exported view (`SsaoView`: an image id and whether it is this frame's); the C# frame passes ids between C#
//! passes and Rust ones.
//!
//! **Colour programs.** A pass that draws world geometry with the shim's colour programs (reflected loose
//! blocks, the shared bind plan, the frame's uniform arena) uses [`colour`]; its docs hold that how-to, and the
//! sky ([`sky`]) is the worked example.
//!
//! **Hot path.** A record allocates nothing once warm: the encoder's buffer is reused, the bindings are arrays on
//! the stack, and logging (which formats) happens only on a change.
//!
//! **Tests.** Drive the state with [`fake::FakeDevice`] and read the encoded stream back through
//! `cx_vk::execute::stream::Reader`: assert the command order, the bindings, what is created and destroyed on
//! resize, room and device change. Tests touching the shared encoder hold `TEST_SERIAL`. The GPU goldens in
//! `managed/Alloy/Golden/` drive the pass's encode helpers on the device.
//!
//! **Fix, don't copy.** Port what the C# means, not what it does: a bug or inefficiency found in the C# is fixed in
//! the port, also when the fix changes what the player sees (then update the golden deliberately and say why the
//! new image is right). Only when it cannot be told whether something is a bug or intended (builder intent,
//! vanilla parity, an ADR) keep the C# behaviour and raise it as an open question. List every deviation.

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod air;
pub mod arena;
pub mod bloom;
pub mod caster;
pub mod caster_gather;
pub mod colour;
pub mod cover;
pub mod cull;
pub mod deferred;
pub mod device;
pub mod dof;
pub mod encoded;
pub mod fluid_fx;
pub mod fog;
pub mod frame;
pub mod frame_gen;
pub mod fsr;
pub mod glass;
pub mod gui;
pub mod hdr_space;
pub mod highlight;
pub mod light_grid;
pub mod lightmap;
pub mod lut;
pub mod motion;
pub mod oit;
pub mod post;
pub mod probe;
pub mod programs;
pub mod reflect;
pub mod resolve;
pub mod post_aux;
pub mod stack;
pub mod tex_device;
pub mod sky;
pub mod sky_view;
pub mod snow_sheet;
pub mod ssao;
pub mod ssr;
pub mod water;
pub mod weather;
pub mod world;
pub mod wx_surface;

#[cfg(test)]
pub mod fake;

pub use device::{Made, PassDevice, Program, ProgramKind};

/// The alias lane short-lived screen targets share (C# `AliasLanes.Small`).
pub const LANE_SMALL: &str = "lane small";

/// What a pass's record answers.
pub mod status {
    /// Commands are pending for `cxrs_alloy_take`.
    pub const RECORDED: u8 = 0;
    /// Nothing to do this frame (off, no depth, an empty viewport).
    pub const IDLE: u8 = 1;
    /// Load the programs in the answer's mask, then record again.
    pub const NEED_PROGRAMS: u8 = 2;
    /// A create was refused for room: evict and record again, the last time with `last_try`.
    pub const NEED_ROOM: u8 = 3;
    /// The pass stood down on this device (said in the log).
    pub const FAILED: u8 = 4;
    /// A two-call pass's begin: the terms are ready; write the blocks and call its record.
    pub const READY: u8 = 5;
    /// `cxrs_prog_load`: no such pass or slot.
    pub const BAD_SLOT: u8 = 0xFE;
}

/// The passes `cxrs_prog_load` and `cxrs_alloy_programs_drop` name.
pub const PASS_SSAO: u8 = 1;
pub const PASS_MOTION: u8 = 2;
pub const PASS_BLOOM: u8 = 3;
pub const PASS_FOG: u8 = 4;
/// The sky bake ([`sky_view`]): one compute slot.
pub const PASS_SKY_VIEW: u8 = 10;
/// The caster cull's two embedded stages (slots `caster_gather::SLOT_VIEW`, `SLOT_LAYER`).
pub const PASS_CASTER_GATHER: u8 = 11;
/// The post chain's resolve (one reflected slot, `resolve::SLOT_RESOLVE`).
pub const PASS_RESOLVE: u8 = 30;
/// The post chain's own programs: TAA's accumulator and the sky's coverage and fog (`post_aux::SLOT_*`).
pub const PASS_POST_AUX: u8 = 31;
/// The post stack's stages and SMAA's passes, in slots the shim picks (`stack::SLOTS`).
pub const PASS_STACK: u8 = 32;
/// The sky dome: its programs are the shim's colour programs ([`colour::program`]); it only drops here.
pub const PASS_SKY: u8 = 20;
/// The opaque world (the depth prepass and the colour pass's opaque ranges): colour programs too; it only drops
/// here.
pub const PASS_WORLD: u8 = 40;
/// The colour cull's four embedded stages (`cull::SLOT_*`).
pub const PASS_CULL: u8 = 50;
/// The layered shadow caster bake's draw loop: colour programs too; it only drops here.
pub const PASS_CASTER: u8 = 41;
/// The deferred path: sun, visibility record, mover debt, walk and film.
pub const PASS_DEFERRED: u8 = 51;
/// The lightmap bake ([`lightmap`]): its encoder.
pub const PASS_LIGHTMAP: u8 = 52;
/// The light grid ([`light_grid`]): the froxel build and the baked tile-light volume's fill.
pub const PASS_LIGHT_GRID: u8 = 53;
/// The precipitation cull ([`weather`]): its compute stage.
pub const PASS_WEATHER: u8 = 54;
/// The weather surface maps ([`wx_surface`]): seven compute stages.
pub const PASS_WX_SURFACE: u8 = 55;
/// The air pass ([`air`]): the dust march (its lift and draws are colour programs).
pub const PASS_AIR: u8 = 56;
/// The water snapshot ([`water`]): the framebuffer copy the water stages read; no programs.
pub const PASS_WATER: u8 = 57;
/// The fluid effects ([`fluid_fx`]): the splash particles and the underwater lens (colour programs; it only drops
/// here).
pub const PASS_FLUID_FX: u8 = 58;
/// The near snow surface ([`snow_sheet`]): one compute stage.
pub const PASS_SNOW_SHEET: u8 = 59;
/// Order-independent transparency's composite ([`oit`]): two reflected slots, three compute ones.
pub const PASS_OIT: u8 = 60;
/// The alpha-to-coverage layer ([`cover`]): its seed and resolve, two reflected slots.
pub const PASS_COVER: u8 = 61;
/// Screen-space reflections ([`ssr`]): four compute slots, three reflected ones.
pub const PASS_SSR: u8 = 62;
/// The HDR colour-space bracket ([`hdr_space`]): one compute slot.
pub const PASS_HDR_SPACE: u8 = 63;
/// The environment probe ([`probe`]): three compute slots.
pub const PASS_PROBE: u8 = 64;
/// The highlight's full-screen draws ([`highlight`]): three reflected slots.
pub const PASS_HIGHLIGHT: u8 = 65;
/// The GUI pass ([`gui`]).
pub const PASS_GUI: u8 = 70;
/// No pass: the dispatches the shim still records, each a pipeline of its own ([`programs::slots::Form::Owned`]).
pub const PASS_OWNED: u8 = 71;
/// No pass: the table's programs, in the slots their ids number ([`programs::graphics`]).
pub const PASS_PROGRAMS: u8 = 72;

/// Loads one dispatch slot of `pass`. 0 or a refusal code; [`status::BAD_SLOT`] for an unknown pass or slot.
pub fn load_program(dev: &impl PassDevice, pass: u8, slot: u8, o: &programs::dispatch::Offer) -> u8 {
    let (a, b, last) = (o.a, o.b, o.last);
    match pass {
        PASS_SSAO => ssao::SSAO.lock().load_program(dev, slot, a, b, last),
        PASS_MOTION => motion::MOTION.lock().load_program(dev, slot, a, b, last),
        PASS_BLOOM => bloom::BLOOM.lock().load_program(dev, slot, a, b, last),
        PASS_FOG => fog::FOG.lock().load_program(dev, slot, a, b, last),
        PASS_SKY_VIEW => sky_view::SKY_VIEW.lock().load_program(dev, a, &sky_view::SkyLayout::of(o), last),
        PASS_PROBE => probe::PROBE.lock().load_program(dev, slot, a, &probe::ProbeLayout::of(o), last),
        PASS_CASTER_GATHER => caster_gather::CASTER_GATHER.lock().load_program(dev, slot, a),
        PASS_CULL => cull::CULL.lock().load_program(dev, slot, a),
        PASS_DEFERRED => deferred::DEFERRED.lock().load_program(dev, slot, a, b, last),
        PASS_LIGHTMAP => lightmap::LIGHTMAP.lock().load_program(dev, slot, a, b, last),
        PASS_LIGHT_GRID => light_grid::LIGHT_GRID.lock().load_program(dev, slot, a, b, last),
        PASS_WEATHER => weather::WEATHER.lock().load_program(dev, slot, a, b, last),
        PASS_WX_SURFACE => wx_surface::WX_SURFACE.lock().load_program(dev, slot, a, b, last),
        PASS_SNOW_SHEET => snow_sheet::SNOW_SHEET.lock().load_program(dev, slot, a, b, last),
        PASS_AIR => air::AIR.lock().load_program(dev, slot, a, b, last),
        PASS_OIT => oit::OIT.lock().load_program(dev, slot, a, b, last),
        PASS_SSR => ssr::SSR.lock().load_program(dev, slot, a, b, last),
        PASS_HDR_SPACE => hdr_space::HDR_SPACE.lock().load_program(dev, slot, a, b, last),
        _ => status::BAD_SLOT,
    }
}

/// Loads one reflected program slot of `pass` (a content-overridable stage, `reflect`). 0 or a refusal code;
/// [`status::BAD_SLOT`] for a pass or slot that has none.
pub fn load_reflected(dev: &impl PassDevice, pass: u8, slot: u8, src: &reflect::Source<'_>, last: bool) -> u8 {
    match pass {
        PASS_BLOOM => bloom::BLOOM.lock().load_reflected(dev, slot, src, last),
        PASS_RESOLVE => resolve::RESOLVE.lock().load_reflected(dev, slot, src, last),
        PASS_POST_AUX => post_aux::POST_AUX.lock().load_reflected(dev, slot, src, last),
        PASS_STACK => stack::STACK.lock().load_reflected(dev, slot, src, last),
        PASS_OIT => oit::OIT.lock().load_reflected(dev, slot, src, last),
        PASS_COVER => cover::COVER.lock().load_reflected(dev, slot, src, last),
        PASS_SSR => ssr::SSR.lock().load_reflected(dev, slot, src, last),
        PASS_HIGHLIGHT => highlight::HIGHLIGHT.lock().load_reflected(dev, slot, src, last),
        _ => status::BAD_SLOT,
    }
}

/// Drops `pass`'s pipelines on `dev` (a shader reload); false for an unknown pass.
pub fn drop_programs(dev: &impl PassDevice, pass: u8) -> bool {
    match pass {
        PASS_SSAO => ssao::SSAO.lock().drop_programs(dev),
        PASS_MOTION => motion::MOTION.lock().drop_programs(dev),
        PASS_BLOOM => bloom::BLOOM.lock().drop_programs(dev),
        PASS_FOG => fog::FOG.lock().drop_programs(dev),
        PASS_SKY_VIEW => sky_view::SKY_VIEW.lock().drop_programs(dev),
        PASS_RESOLVE => resolve::RESOLVE.lock().drop_programs(dev),
        PASS_POST_AUX => post_aux::POST_AUX.lock().drop_programs(dev),
        PASS_STACK => stack::STACK.lock().drop_programs(dev),
        PASS_SKY => sky::SKY.lock().drop_programs(dev),
        PASS_WORLD => world::WORLD.lock().drop_programs(dev),
        PASS_CASTER => caster::CASTER.lock().drop_programs(dev),
        PASS_DEFERRED => deferred::DEFERRED.lock().drop_programs(dev),
        PASS_LIGHTMAP => lightmap::LIGHTMAP.lock().drop_programs(dev),
        PASS_LIGHT_GRID => light_grid::LIGHT_GRID.lock().drop_programs(dev),
        PASS_WEATHER => weather::WEATHER.lock().drop_programs(dev),
        PASS_WX_SURFACE => wx_surface::WX_SURFACE.lock().drop_programs(dev),
        PASS_SNOW_SHEET => snow_sheet::SNOW_SHEET.lock().drop_programs(dev),
        PASS_AIR => air::AIR.lock().drop_programs(dev),
        PASS_FLUID_FX => fluid_fx::FLUID_FX.lock().drop_programs(dev),
        PASS_OIT => oit::OIT.lock().drop_programs(dev),
        PASS_COVER => cover::COVER.lock().drop_programs(dev),
        PASS_SSR => ssr::SSR.lock().drop_programs(dev),
        PASS_HDR_SPACE => hdr_space::HDR_SPACE.lock().drop_programs(dev),
        PASS_PROBE => probe::PROBE.lock().drop_programs(dev),
        PASS_HIGHLIGHT => highlight::HIGHLIGHT.lock().drop_programs(dev),
        PASS_GUI => gui::GUI.lock().drop_programs(dev),
        _ => return false,
    }
    true
}

/// The device is about to be destroyed: no thread of ours outlives it. What the workers had yet to do is asked for again.
/// **Thread:** the device's.
pub fn leave_device() {
    programs::worker::stop();
    programs::warm::forget();
    programs::content::clear();
    programs::stage_set::clear();
}

/// The device with this key was destroyed: every pass forgets what it held on it.
pub fn forget_device(key: usize) {
    frame::fill::FILLS.lock().forget(key);
    frame::dispatch::DISPATCHES.lock().forget(key);
    frame::arena::ARENAS.lock().forget(key);
    ssao::SSAO.lock().forget(key);
    motion::MOTION.lock().forget(key);
    bloom::BLOOM.lock().forget(key);
    fog::FOG.lock().forget(key);
    sky_view::SKY_VIEW.lock().forget(key);
    caster_gather::CASTER_GATHER.lock().forget(key);
    cull::CULL.lock().forget(key);
    deferred::DEFERRED.lock().forget(key);
    resolve::RESOLVE.lock().forget(key);
    post_aux::POST_AUX.lock().forget(key);
    stack::STACK.lock().forget(key);
    colour::COLOUR.lock().forget(key);
    sky::SKY.lock().forget(key);
    world::WORLD.lock().forget(key);
    caster::CASTER.lock().forget(key);
    lightmap::LIGHTMAP.lock().forget(key);
    light_grid::LIGHT_GRID.lock().forget(key);
    weather::WEATHER.lock().forget(key);
    wx_surface::WX_SURFACE.lock().forget(key);
    snow_sheet::SNOW_SHEET.lock().forget(key);
    air::AIR.lock().forget(key);
    water::WATER.lock().forget(key);
    glass::GLASS.lock().forget(key);
    fluid_fx::FLUID_FX.lock().forget(key);
    oit::OIT.lock().forget(key);
    cover::COVER.lock().forget(key);
    ssr::SSR.lock().forget(key);
    hdr_space::HDR_SPACE.lock().forget(key);
    probe::PROBE.lock().forget(key);
    highlight::HIGHLIGHT.lock().forget(key);
    dof::DOF.lock().forget(key);
    fsr::FSR.lock().forget(key);
    lut::LUT.lock().forget(key);
    gui::GUI.lock().forget(key);
    programs::graphics::GRAPHICS.lock().forget(key);
}

/// Serialises tests that share the process-wide owners (a test module, so the statics gate does not count it).
#[cfg(test)]
mod serial {
    pub(crate) static TEST_SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// [`TEST_SERIAL`] held on the game's thread, whichever test claimed it last.
    pub(crate) fn as_game() -> std::sync::MutexGuard<'static, ()> {
        let held = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        crate::programs::source::claim_game_thread();
        held
    }
}
#[cfg(test)]
pub(crate) use serial::{TEST_SERIAL, as_game};
