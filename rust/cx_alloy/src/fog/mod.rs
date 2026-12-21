//! The volumetric fog on Vulkan: the froxel medium (in-scatter, `cx_vfog_cs`) into one of a ping-pong pair that
//! blends the other as its history, then the integral along each froxel column (`cx_vfogsum_cs`) into the sum every
//! fogged pass samples as `uVFogVol`. Also the far rain veil: with the fog mode off and rain falling, the same grid
//! carries the veil alone over the area's ramp.
//!
//! The C# side (`managed/Alloy/AlloyRenderer.VkFog.cs`) gathers the engine's terms into a [`FogFrame`], compiles the
//! two stages and hands their SPIR-V to [`FogState::load_program`], writes the loose blocks from the [`FogTerms`]
//! [`FogState::begin`] answers, and splices what [`FogState::record`] encodes. This file owns the four volumes, the
//! pipelines, the history, the drift and dawn clocks, the flash flush and the frame order; the integer decisions are
//! `cx_core::alloy::pass::fog`'s and the medium's floats `cx_core::alloy::pass::lighting`'s.

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::fog::{epoch, groups, history_mode, says_live, same_grid};
use cx_core::alloy::pass::lighting::{
    FOG_NEAR, fog_ambient, fog_bank_for, fog_grid_z, fog_jitter, fog_medium_for, fog_sun_share,
};
use cx_core::alloy::tails::core_math::mat4_invert;
use cx_core::math::{sqrt_f32, v3_dist};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::knobs::KnobRef;
use cx_host::runtime::log::global_always;
use cx_vk::error::TextOut;
use cx_vk::execute::encode::Bindings;
use cx_vk::types::{Access, Format, ImageDescFfi, ImageId, ImageKind, ImageUse};

use crate::device::{Made, PassDevice, Program, ProgramKind};
use crate::{encoded, status};

/// Program slots, the bit each sets in [`FogBegin::need`] and the `slot` of `cxrs_alloy_program_load`.
pub const SLOT_LIGHT: u8 = 0;
pub const SLOT_SUM: u8 = 1;
const SLOTS: usize = 2;

/// The four volumes: the medium pair and the sum pair, each pair taking turns as this frame's and last frame's.
const MED_A: usize = 0;
const MED_B: usize = 1;
const SUM_A: usize = 2;
const SUM_B: usize = 3;
const VOLUME_LABELS: [&str; 4] = ["vk vfog medium a", "vk vfog medium b", "vk vfog sum a", "vk vfog sum b"];

/// Seconds the day share takes to ease across dawn or dusk (C# `FogVolume.DayEase`).
pub const DAY_EASE: f32 = 2.0;
/// The drift's climb per metre it moves sideways (C# `FogVolume.Rise`).
pub const RISE: f64 = 0.1;
/// The longest step the clocks take: a hitch does not throw the drift or the dawn ahead.
pub const MAX_STEP: f32 = 0.1;
/// The drift's heading with no area wind.
const CALM: [f32; 2] = [0.8, 0.6];

/// One frame's inputs, from the shim (C# mirror `RustAlloyFogFrame`). Matrices are row-major
/// `System.Numerics` order; colours LINEAR unless named display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct FogFrame {
    pub view: [f32; 16],
    /// The unjittered view-projection: the grid's frame, and next frame's history's.
    pub vp_clean: [f32; 16],
    /// `SceneFog.Origin`: where the fog is measured from (the player, under `radial`).
    pub origin: [f32; 3],
    /// The view's far plane.
    pub far: f32,
    /// The area's fog colour, display.
    pub fog_color: [f32; 3],
    /// `SceneFog.EffectiveStart` of the area's fog start.
    pub fog_start: f32,
    /// The area's sun diffuse, when `has_diffuse`.
    pub diffuse: [f32; 3],
    pub fog_end: f32,
    /// The area's ambient (zero where unread) times `light.ambient`.
    pub area_ambient: [f32; 3],
    /// `SceneFog.Intensity` for the area's type.
    pub intensity: f32,
    /// The sky's average, when `have_sky`.
    pub sky: [f32; 3],
    /// `Weather.VeilShare`: the share of one whole rain the veil carries.
    pub rain: f32,
    /// `Weather.StormFogTint`.
    pub storm_tint: [f32; 3],
    /// `light.sun`.
    pub sun_scale: f32,
    /// `Weather.StormFlashFog`.
    pub flash_fog: [f32; 3],
    /// `Weather.StormSunDim`.
    pub sun_dim: f32,
    /// `AlloyRenderer.AreaWind`.
    pub wind: [f32; 2],
    /// `Weather.StormFlashNow`.
    pub flash_now: f32,
    /// The viewport's extent.
    pub vw: i32,
    pub vh: i32,
    /// `VolumetricFog.Grid`.
    pub w: i32,
    pub h: i32,
    pub d: i32,
    /// The area's dark tile grid as `FogVolume.DarkTiles` filled it (the whole grid where the air past its edge is
    /// dark too); zero when no tile is dark.
    pub tiles_w: i32,
    pub tiles_h: i32,
    /// `Stopwatch.GetTimestamp` and its frequency: the clocks' step.
    pub now_ticks: i64,
    pub tick_freq: i64,
    /// `FogVolume.Runs`: the mode is on, or the rain asks for the veil.
    pub runs: u8,
    /// `vfog`'s master: off draws the veil alone.
    pub enabled: u8,
    /// The main view and not a capture: only it builds a volume.
    pub main: u8,
    pub lighting_on: u8,
    pub fog_on: u8,
    pub interior: u8,
    pub blind: u8,
    pub night: u8,
    pub has_diffuse: u8,
    /// `SceneFog.TrySky` read a dome.
    pub have_sky: u8,
    /// The fog is measured from the player.
    pub radial: u8,
    pub outside_dark: u8,
    /// The shim's last try after evicting: a create may spill to system RAM instead of refusing for room.
    pub last_try: u8,
    pub _pad: [u8; 3],
}

/// One build's terms, as both stages' loose blocks take them (C# mirror `RustAlloyFogTerms`, copied into
/// `FogVolume.Terms`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct FogTerms {
    pub w: i32,
    pub h: i32,
    pub d: i32,
    pub log_z: f32,
    pub near: f32,
    pub far: f32,
    pub phase: f32,
    pub rain: f32,
    pub inv_vp: [f32; 16],
    pub prev_vp: [f32; 16],
    pub eye: [f32; 3],
    pub fwd: [f32; 3],
    pub origin: [f32; 3],
    pub ambient: [f32; 3],
    pub jit: [f32; 3],
    pub drift: [f32; 3],
    /// Lamp glow, lamp shadows (0/1), large-lamp boost.
    pub local: [f32; 3],
    /// Haze, wall, start, end.
    pub medium: [f32; 4],
    pub sky_color: [f32; 4],
    pub sun: [f32; 4],
    /// Last frame's near, its 1 / log_z, the history's weight, and `history_mode`.
    pub prev_z: [f32; 4],
    pub height: [f32; 2],
    pub noise: [f32; 2],
    pub veil: u32,
    pub tiles_w: i32,
    pub tiles_h: i32,
    pub outside_dark: u32,
    /// The bank's floor, scale, height and top (`uVfBank`): `fog_bank_for` of `vfog.top` under the area's fog.
    pub bank: [f32; 4],
    /// `vfog.aerial` (`uVfAerial`): the distance haze's share.
    pub aerial: f32,
}

/// What [`FogState::begin`] answers (C# mirror `RustAlloyFogBegin`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct FogBegin {
    /// A [`crate::status`] code; [`status::READY`]: write the blocks from `terms` and call [`FogState::record`].
    pub status: u8,
    /// [`status::NEED_PROGRAMS`]: a bit per slot (`1 << SLOT_*`) the shim should load.
    pub need: u8,
    pub _pad: [u8; 2],
    /// The medium this build writes (the light stage's store, the sum's source), last frame's (the light stage's
    /// history), and the sum this build writes.
    pub cur: ImageId,
    pub prev: ImageId,
    pub total: ImageId,
    pub terms: FogTerms,
}

/// What [`FogState::record`] answers (C# mirror `RustAlloyFogOut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct FogOut {
    pub status: u8,
    pub _pad: [u8; 3],
    /// [`status::RECORDED`]: the bytes pending for `cxrs_alloy_take`.
    pub bytes: i32,
    /// Descriptor sets bound, for the shim's per-frame bind tally.
    pub binds: i32,
}

/// What a fogged pass reads this frame (C# mirror `RustAlloyFogView`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct FogView {
    /// `FogVolume.Epoch`: the build count and the built bit, for a reader that caches its bind.
    pub epoch: i64,
    /// This frame's volume is built: a reader that binds it fogs.
    pub built: u8,
    /// ...as the rain veil alone over the area's ramp.
    pub veil: u8,
    /// The next build blends this one as its history.
    pub history: u8,
    /// The next build writes the A volumes.
    pub cur_a: u8,
    /// The grid's slices, its near distance and 1 / log(far / near): the readers' slice mapping.
    pub d: i32,
    pub near_z: f32,
    pub inv_log: f32,
    /// The sum to bind, null where none was built.
    pub total: ImageId,
    pub _pad: u32,
    /// The camera the volume was built through.
    pub vp: [f32; 16],
    /// The light the medium scatters (LINEAR) and the day share, as the last build took them.
    pub ambient: [f32; 3],
    pub day: f32,
    pub medium: [f32; 4],
    pub sun: [f32; 4],
    /// The bank the last build took: floor, scale, height, top.
    pub bank: [f32; 4],
}

const _: () = assert!(
    size_of::<FogFrame>() == 312
        && size_of::<FogTerms>() == 360
        && size_of::<FogBegin>() == 376
        && size_of::<FogOut>() == 12
        && size_of::<FogView>() == 160
);

/// The knobs a begin reads, taken once per begin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knobs {
    pub haze: f32,
    pub sun: f32,
    pub lights: f32,
    pub reach: f32,
    pub sky: f32,
    pub aniso: f32,
    pub height: f32,
    pub floor: f32,
    pub noise: f32,
    pub noise_size: f32,
    pub wind: f32,
    pub temporal: f32,
    /// The bank's ceiling, metres, and the distance haze's share.
    pub top: f32,
    pub aerial: f32,
    pub light_shadows: bool,
}

static K_HAZE: KnobRef = KnobRef::new(b"vfog.haze");
static K_SUN: KnobRef = KnobRef::new(b"vfog.sun");
static K_LIGHTS: KnobRef = KnobRef::new(b"vfog.lights");
static K_REACH: KnobRef = KnobRef::new(b"vfog.reach");
static K_SKY: KnobRef = KnobRef::new(b"vfog.sky");
static K_ANISO: KnobRef = KnobRef::new(b"vfog.aniso");
static K_HEIGHT: KnobRef = KnobRef::new(b"vfog.height");
static K_FLOOR: KnobRef = KnobRef::new(b"vfog.floor");
static K_NOISE: KnobRef = KnobRef::new(b"vfog.noise");
static K_NOISE_SIZE: KnobRef = KnobRef::new(b"vfog.noisesize");
static K_WIND: KnobRef = KnobRef::new(b"vfog.wind");
static K_TEMPORAL: KnobRef = KnobRef::new(b"vfog.temporal");
static K_TOP: KnobRef = KnobRef::new(b"vfog.top");
static K_AERIAL: KnobRef = KnobRef::new(b"vfog.aerial");
static K_LIGHT_SHADOWS: KnobRef = KnobRef::new(b"vfog.lightshadows");

impl Knobs {
    /// The shipped defaults (C# `VolumetricFog`): what an unbound knob reads as.
    pub const DEFAULT: Knobs = Knobs {
        haze: 0.0,
        sun: 0.5,
        lights: 0.15,
        reach: 0.1,
        sky: 0.5,
        aniso: 0.4,
        height: 0.08,
        floor: 0.0,
        noise: 0.6,
        noise_size: 16.0,
        wind: 1.5,
        temporal: 0.9,
        top: 15.0,
        aerial: 0.5,
        light_shadows: true,
    };

    /// The live values: lock-free atomic reads, no call into C#.
    pub fn live() -> Self {
        let d = Self::DEFAULT;
        Knobs {
            haze: K_HAZE.f32_or(d.haze),
            sun: K_SUN.f32_or(d.sun),
            lights: K_LIGHTS.f32_or(d.lights),
            reach: K_REACH.f32_or(d.reach),
            sky: K_SKY.f32_or(d.sky),
            aniso: K_ANISO.f32_or(d.aniso),
            height: K_HEIGHT.f32_or(d.height),
            floor: K_FLOOR.f32_or(d.floor),
            noise: K_NOISE.f32_or(d.noise),
            noise_size: K_NOISE_SIZE.f32_or(d.noise_size),
            wind: K_WIND.f32_or(d.wind),
            temporal: K_TEMPORAL.f32_or(d.temporal),
            top: K_TOP.f32_or(d.top),
            aerial: K_AERIAL.f32_or(d.aerial),
            light_shadows: K_LIGHT_SHADOWS.bool_or(d.light_shadows),
        }
    }
}

/// The volume's state over one area (C# `FogVolumeArea`): reset at an area edge, a new grid, a volume that moved
/// back to device memory, and a device edge.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    d: i32,
    /// The next build blends the last one as its history.
    history: bool,
    veil: bool,
    built: bool,
    /// The camera and slice mapping the readers sample through, and the next build's history's.
    vp: [f32; 16],
    inv_log: f32,
    near_z: f32,
    prev_vp: [f32; 16],
    prev_inv_log: f32,
    /// The storm flash as the last build saw it, and the flush window it keeps open.
    prev_flash: f32,
    flash_flush: f32,
}

const AREA: Area = Area {
    d: 0,
    history: false,
    veil: false,
    built: false,
    vp: [0.0; 16],
    inv_log: 0.0,
    near_z: 0.0,
    prev_vp: [0.0; 16],
    prev_inv_log: 0.0,
    prev_flash: 0.0,
    flash_flush: 0.0,
};

/// What outlives areas and devices (C# `FogVolumeSessionState`): the clocks and the last build's terms.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Session {
    /// The day share, easing between 0 (night) and 1.
    day: f32,
    last_ticks: i64,
    /// The noise's drift, metres: doubles, so hours of wind keep their precision.
    drift: [f64; 3],
    /// Builds since the last period line.
    runs: i32,
    medium: [f32; 4],
    ambient: [f32; 3],
    sun: [f32; 4],
    bank: [f32; 4],
}

const SESSION: Session = Session {
    day: 1.0,
    last_ticks: 0,
    drift: [0.0; 3],
    runs: 0,
    medium: [0.0; 4],
    ambient: [0.0; 3],
    sun: [0.0; 4],
    bank: [0.0; 4],
};

/// A begin that answered [`status::READY`]: what its record encodes and then publishes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pending {
    cur: ImageId,
    prev: ImageId,
    total: ImageId,
    gx: i32,
    gy: i32,
    d: i32,
    near: f32,
    log_z: f32,
    veil: bool,
    vp_clean: [f32; 16],
    w: i32,
    h: i32,
}

/// Everything the pass holds: the device objects (replaced whole with the device), the build counter, the area's
/// history and the session's clocks.
pub struct FogState {
    /// [`PassDevice::key`] of the device the ids below live on; 0 = none.
    key: usize,
    progs: [Program; SLOTS],
    vols: [ImageId; 4],
    /// The grid the four volumes hold.
    w: i32,
    h: i32,
    d: i32,
    /// The grid whose volumes were refused: not asked again until the grid changes.
    refused: (i32, i32, i32),
    /// The sum this frame's pass wrote, or last frame's until it runs.
    total: ImageId,
    /// The sum a new grid (or the pass going idle) replaced: this frame's earlier stages bound it as last frame's, so
    /// its id must resolve until this frame's lists have run. Destroyed at the next begin.
    retired: ImageId,
    /// The four volumes' move-backs as last seen.
    moves: i32,
    /// This frame's volume is built.
    built: bool,
    /// The LIVE line was said, and in which form.
    said: bool,
    said_veil: bool,
    /// A stage was refused for good: the fog stays the ramp until a shader reload.
    failed: bool,
    /// Which of the pairs this build writes, and the builds on this device.
    cur_a: bool,
    frame: i64,
    area: Area,
    session: Session,
    pending: Option<Pending>,
    /// A golden's own sum, standing in for the frame's until the next begin.
    fixture: ImageId,
}

impl FogState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            progs: [Program::Wanted; SLOTS],
            vols: [ImageId(0); 4],
            w: 0,
            h: 0,
            d: 0,
            refused: (0, 0, 0),
            total: ImageId(0),
            retired: ImageId(0),
            moves: 0,
            built: false,
            said: false,
            said_veil: false,
            failed: false,
            cur_a: false,
            frame: 0,
            area: AREA,
            session: SESSION,
            pending: None,
            fixture: ImageId(0),
        }
    }

    /// A different device: the ids held belong to the old one (gone, or another's), and the history with them;
    /// start over without destroying them. The session's clocks carry on.
    fn adopt(&mut self, key: usize) {
        if self.key != key {
            let session = self.session;
            *self = Self::fresh(key);
            self.session = session;
        }
    }

    /// The device was destroyed: nothing held is valid, and a later device may reuse its address.
    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            self.adopt(0);
        }
    }

    /// A context edge (C# `FogVolume.Forget`): the build counter and the area's history start over; the device's
    /// objects stay with the device.
    pub fn forget_history(&mut self) {
        self.cur_a = false;
        self.frame = 0;
        self.area = AREA;
    }

    /// An area edge, a new grid or a volume that lost its contents: no history, nothing built, the flash window shut.
    pub fn revoke(&mut self) {
        self.area = AREA;
    }

    fn need(&self) -> u8 {
        let mut need = 0u8;
        for (i, p) in self.progs.iter().enumerate() {
            if *p == Program::Wanted {
                need |= 1 << i;
            }
        }
        need
    }

    /// Loads one stage from the shim's SPIR-V. `last`: the shim has no other text to try for it (an override that
    /// failed falls back to the embedded stage first), so a refusal is final and said.
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8], last: bool) -> u8 {
        self.adopt(dev.key());
        let label = match slot {
            SLOT_LIGHT => "vk vfog light",
            SLOT_SUM => "vk vfog integrate",
            _ => return status::BAD_SLOT,
        };
        let p = &mut self.progs[slot as usize];
        let code = crate::device::load_program(dev, p, ProgramKind::Compute, a, b, label);
        if code == 0 {
            return 0;
        }
        if !last {
            *p = Program::Wanted;
            return code;
        }
        if !self.failed {
            self.failed = true;
            global_always(
                "AlloyRenderer: a Vulkan volumetric fog stage was REFUSED (logged above) -- the fog stays the ramp until \
                 a shader reload",
            );
        }
        code
    }

    /// Drops the pipelines (a shader reload) and lifts a stand-down, keeping the volumes and history.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        for p in &mut self.progs {
            p.drop_on(dev);
        }
        self.failed = false;
    }

    /// The four volumes go; the sum last bound retires a frame later, as a regrid's does.
    fn release(&mut self, dev: &impl PassDevice) {
        if self.vols.iter().all(|v| v.is_null()) {
            return;
        }
        dev.drop_image(self.retired);
        self.retired = self.total;
        for v in self.vols {
            if v != self.retired {
                dev.drop_image(v);
            }
        }
        self.vols = [ImageId::NULL; 4];
        self.total = ImageId::NULL;
        (self.w, self.h, self.d) = (0, 0, 0);
        self.revoke();
    }

    /// The four volumes at this grid; a new grid is new storage and starts without history.
    fn volumes(&mut self, dev: &impl PassDevice, w: i32, h: i32, d: i32, last_try: bool) -> Result<(), Made> {
        if same_grid(!self.vols[SUM_A].is_null(), self.w, self.h, self.d, w, h, d) {
            return Ok(());
        }
        if self.refused == (w, h, d) {
            return Err(Made::Refused);
        }
        self.release(dev);
        let desc = ImageDescFfi {
            kind: ImageKind::Tex3D as u8,
            fmt: Format::Rgba16F as u8,
            usage: (ImageUse::SAMPLED | ImageUse::STORAGE | ImageUse::ASYNC).bits(),
            w,
            h,
            d,
            mips: 1,
            layers: 1,
            samples: 1,
        };
        for (i, label) in VOLUME_LABELS.iter().enumerate() {
            match dev.image(&desc, label, "", last_try) {
                Ok(id) => self.vols[i] = id,
                Err(r) => {
                    // a half set is never kept
                    for v in &mut self.vols {
                        dev.drop_image(*v);
                        *v = ImageId::NULL;
                    }
                    let m = Made::of(r, last_try);
                    if m == Made::Refused {
                        self.refused = (w, h, d);
                        global_always(&format!(
                            "AlloyRenderer: a {w}x{h}x{d} Vulkan fog volume was REFUSED (logged above) -- the fog \
                             stays the ramp until the grid changes"
                        ));
                    }
                    return Err(m);
                }
            }
        }
        (self.w, self.h, self.d) = (w, h, d);
        self.refused = (0, 0, 0);
        self.revoke();
        Ok(())
    }

    /// A volume moved back to device memory and holds nothing: this frame's medium stands without history.
    fn follow(&mut self, dev: &impl PassDevice) {
        if self.vols.iter().any(|v| !v.is_null()) && dev.moved_back(&mut self.moves, &self.vols) {
            self.revoke();
        }
    }

    /// One move-back follow over volumes the caller holds, on its own counter: the move-back golden drives the pass's
    /// check with it. True when it dropped the history.
    pub fn follow_ids(&mut self, dev: &impl PassDevice, seen: &mut i32, ids: &[ImageId; 4]) -> bool {
        if dev.moved_back(seen, ids) {
            self.revoke();
            return true;
        }
        false
    }

    /// This frame's terms for the main view, the clocks stepped (C# `FogVolume.Prepare`); false (history dropped)
    /// when no volume is built this frame: a capture, an empty viewport, a camera that does not invert. [`Self::begin`]
    /// calls it; the Air self-checks call it alone, off the device, to compare two frames' terms.
    pub fn prepare(&mut self, f: &FogFrame, k: &Knobs, t: &mut FogTerms) -> bool {
        *t = FogTerms::default();
        let cams = if f.main != 0 && f.vw > 0 && f.vh > 0 {
            mat4_invert(&f.vp_clean).zip(mat4_invert(&f.view))
        } else {
            None
        };
        // a frame without a volume leaves last frame's medium describing a camera from frames ago
        let Some((inv_vp, cam)) = cams else {
            self.area.history = false;
            return false;
        };
        let a = &mut self.area;
        let veil = f.enabled == 0;
        // the two forms are different air: last frame's volume is not this one's history across the edge
        if veil != a.veil {
            a.history = false;
        }
        t.rain = if f.rain > 0.0 { if f.rain < 1.0 { f.rain } else { 1.0 } } else { 0.0 };
        t.veil = veil as u32;
        (t.w, t.h, t.d) = (f.w, f.h, f.d);
        let dt = {
            let last = core::mem::replace(&mut self.session.last_ticks, f.now_ticks);
            step_seconds(last, f.now_ticks, f.tick_freq)
        };
        let a = &mut self.area;
        let s = &mut self.session;
        t.inv_vp = inv_vp;
        t.eye = [cam[12], cam[13], cam[14]];
        let back = [f.view[2], f.view[6], f.view[10]];
        let len = sqrt_f32(back[0] * back[0] + back[1] * back[1] + back[2] * back[2]);
        t.fwd = if len > 0.0 { [-back[0] / len, -back[1] / len, -back[2] / len] } else { [0.0, 0.0, -1.0] };
        t.origin = f.origin;
        (t.tiles_w, t.tiles_h, t.outside_dark) = (f.tiles_w, f.tiles_h, f.outside_dark as u32);
        let to_player = if veil || f.radial == 0 { -1.0 } else { v3_dist(t.eye, f.origin) };
        [t.near, t.far, t.log_z] = fog_grid_z(f.far, to_player);
        // a veil build holds neither haze nor fog wall: the area's own ramp still draws, under the veil
        let m = if veil {
            fog_medium_for(false, 0.0, 0.0, t.far, 0.0, -1.0, 1.0)
        } else {
            fog_medium_for(f.fog_on != 0, f.fog_start, f.fog_end, t.far, k.haze, to_player, f.intensity)
        };
        t.medium = [m.haze, m.wall, m.start, m.end];
        let b = fog_bank_for(k.top, f.fog_on != 0 && !veil, f.fog_end);
        t.bank = [b.floor, b.scale, b.height, b.top];
        t.aerial = k.aerial;
        let have_sky = f.have_sky != 0 && f.interior == 0 && f.blind == 0;
        let amb = fog_ambient(f.fog_on != 0, f.fog_color, have_sky, f.sky, f.area_ambient, k.sky);
        t.ambient = tint([amb.x, amb.y, amb.z], f.storm_tint, f.flash_fog);
        let sky_pull = if have_sky && k.sky > 0.0 { clamp01(k.sky * 1.5) } else { 0.0 };
        let sky_lit = tint(f.sky, f.storm_tint, f.flash_fog);
        t.sky_color = if sky_pull > 0.0 {
            [sky_lit[0], sky_lit[1], sky_lit[2], sky_pull]
        } else {
            [t.ambient[0], t.ambient[1], t.ambient[2], 0.0]
        };
        let ease = dt / DAY_EASE;
        s.day += ((if f.night != 0 { 0.0 } else { 1.0 }) - s.day) * if ease < 1.0 { ease } else { 1.0 };
        let sun = fog_sun_share(
            f.interior != 0,
            f.blind != 0,
            f.has_diffuse != 0,
            f.diffuse,
            f.sun_scale,
            s.day,
            k.sun * f.sun_dim,
        );
        t.sun = [sun.x, sun.y, sun.z, sun.w];
        (s.medium, s.ambient, s.sun, s.bank) = (t.medium, t.ambient, t.sun, t.bank);
        let wl = f.wind[0] * f.wind[0] + f.wind[1] * f.wind[1];
        let dir = if wl > 1e-6 {
            let l = sqrt_f32(wl);
            [f.wind[0] / l, f.wind[1] / l]
        } else {
            CALM
        };
        let step = (k.wind * dt) as f64;
        s.drift[0] += dir[0] as f64 * step;
        s.drift[1] += dir[1] as f64 * step;
        s.drift[2] += RISE * step;
        t.drift = [s.drift[0] as f32, s.drift[1] as f32, s.drift[2] as f32];
        let temporal = k.temporal > 0.0;
        t.jit = if temporal {
            let j = fog_jitter(self.frame);
            [j.x, j.y, j.z]
        } else {
            [0.0, 0.0, 0.5]
        };
        t.height = [f.origin[2] + k.floor, k.height];
        t.noise = [k.noise, 1.0 / if k.noise_size > 0.5 { k.noise_size } else { 0.5 }];
        t.local = [
            if f.lighting_on != 0 && !veil { k.lights } else { 0.0 },
            if k.light_shadows { 1.0 } else { 0.0 },
            k.reach,
        ];
        t.phase = k.aniso;
        t.prev_vp = a.prev_vp;
        // the history's weight drops on both edges of a lightning flash, and for a short window after, so a flash
        // lights the air crisply and never lingers in the history once the stroke ends
        let delta = abs(f.flash_now - a.prev_flash);
        a.prev_flash = f.flash_now;
        a.flash_flush = max(max(f.flash_now * 1.4, delta * 3.5), max(0.0, a.flash_flush - dt * 5.5));
        let weight = k.temporal * max(0.12, 1.0 - clamp01(a.flash_flush));
        let near_z = if a.near_z > 0.0 { a.near_z } else { FOG_NEAR };
        t.prev_z = [near_z, a.prev_inv_log, weight, history_mode(a.history, temporal, self.frame) as f32];
        true
    }

    /// The frame's first call: last frame's retired sum goes, nothing is built yet, and then the volumes and the
    /// terms. [`status::READY`] with the terms and the volumes to bind; the shim writes the blocks and calls
    /// [`Self::record`].
    pub fn begin(&mut self, dev: &impl PassDevice, f: &FogFrame, k: &Knobs, out: &mut FogBegin) {
        *out = FogBegin::default();
        self.adopt(dev.key());
        dev.drop_image(self.retired);
        self.retired = ImageId::NULL;
        self.built = false;
        self.area.built = false;
        self.fixture = ImageId::NULL;
        self.pending = None;
        if f.runs == 0 {
            // neither the mode nor the rain wants the froxels: their memory goes back
            self.release(dev);
            out.status = status::IDLE;
            return;
        }
        if self.failed {
            out.status = status::FAILED;
            return;
        }
        let need = self.need();
        if need != 0 {
            out.status = status::NEED_PROGRAMS;
            out.need = need;
            return;
        }
        self.follow(dev);
        // a capture or a flat viewport builds nothing, and makes nothing to build into
        if f.main == 0 || f.vw <= 0 || f.vh <= 0 {
            self.area.history = false;
            out.status = status::IDLE;
            return;
        }
        // the volumes before the terms: a new grid starts the history over before this frame's flash is measured
        match self.volumes(dev, f.w, f.h, f.d, f.last_try != 0) {
            Ok(()) => {}
            Err(Made::Room) => {
                out.status = status::NEED_ROOM;
                return;
            }
            Err(Made::Refused) => {
                out.status = status::FAILED;
                return;
            }
        }
        if !self.prepare(f, k, &mut out.terms) {
            out.status = status::IDLE;
            return;
        }
        let a = self.cur_a;
        let (cur, prev) = if a { (self.vols[MED_A], self.vols[MED_B]) } else { (self.vols[MED_B], self.vols[MED_A]) };
        self.total = if a { self.vols[SUM_A] } else { self.vols[SUM_B] };
        let t = &out.terms;
        self.pending = Some(Pending {
            cur,
            prev,
            total: self.total,
            gx: groups(t.w),
            gy: groups(t.h),
            d: t.d,
            near: t.near,
            log_z: t.log_z,
            veil: t.veil != 0,
            vp_clean: f.vp_clean,
            w: t.w,
            h: t.h,
        });
        (out.cur, out.prev, out.total) = (cur, prev, self.total);
        out.status = status::READY;
    }

    /// The two stages over the bindings the shim filled from their reflection, into the shared encoder; then the
    /// volume is this frame's. [`status::IDLE`] without a ready begin.
    pub fn record(&mut self, light: &Bindings<'_>, sum: &Bindings<'_>, out: &mut FogOut) {
        *out = FogOut::default();
        let Some(p) = self.pending.take() else {
            out.status = status::IDLE;
            return;
        };
        let (Some(lp), Some(sp)) = (self.progs[SLOT_LIGHT as usize].id(), self.progs[SLOT_SUM as usize].id()) else {
            out.status = status::FAILED;
            return;
        };
        let bytes = encoded::record(|e| {
            e.read_images(&[p.prev], Access::SampledRead);
            e.set_pipeline(lp);
            e.bind_set(0, light);
            e.dispatch(p.gx, p.gy, p.d);
            e.set_pipeline(sp);
            e.bind_set(0, sum);
            e.dispatch(p.gx, p.gy, 1);
            e.read_images(&[p.total], Access::SampledRead);
        });
        let Some(bytes) = bytes else {
            out.status = status::FAILED;
            return;
        };
        let a = &mut self.area;
        a.vp = p.vp_clean;
        a.inv_log = 1.0 / p.log_z;
        a.near_z = p.near;
        a.d = p.d;
        a.built = true;
        a.veil = p.veil;
        a.prev_vp = p.vp_clean;
        a.prev_inv_log = a.inv_log;
        a.history = true;
        self.cur_a = !self.cur_a;
        self.frame += 1;
        self.session.runs += 1;
        self.built = true;
        if says_live(self.said, self.said_veil, p.veil) {
            self.said = true;
            self.said_veil = p.veil;
            global_always(&format!(
                "AlloyRenderer: the Vulkan volumetric fog is LIVE -- {}x{}x{} froxels, {}",
                p.w,
                p.h,
                p.d,
                if p.veil { "the far rain veil alone over the area's ramp" } else { "in-scatter then the integral" }
            ));
        }
        out.status = status::RECORDED;
        out.bytes = bytes as i32;
        out.binds = 2;
    }

    /// What a fogged pass reads now.
    pub fn view(&self) -> FogView {
        let a = &self.area;
        let total = if !self.fixture.is_null() {
            self.fixture
        } else if self.built {
            self.total
        } else {
            ImageId::NULL
        };
        let s = &self.session;
        FogView {
            epoch: epoch(self.frame, a.built),
            built: a.built as u8,
            veil: a.veil as u8,
            history: a.history as u8,
            cur_a: self.cur_a as u8,
            d: a.d,
            near_z: if a.near_z > 0.0 { a.near_z } else { FOG_NEAR },
            inv_log: a.inv_log,
            total,
            _pad: 0,
            vp: a.vp,
            ambient: s.ambient,
            day: s.day,
            medium: s.medium,
            sun: s.sun,
            bank: s.bank,
        }
    }

    /// Sets the history flag as a built frame would leave it, for a self-check that puts it back after.
    pub fn set_history(&mut self, history: bool) {
        self.area.history = history;
    }

    /// A golden's own sum of `d` slices, built through the identity camera, standing in for the frame's until the
    /// next begin; a null `total` takes it away and leaves nothing built. The pass's own volumes are untouched.
    pub fn fixture(&mut self, total: ImageId, d: i32) {
        self.fixture = total;
        let a = &mut self.area;
        a.built = !total.is_null();
        if a.built {
            a.veil = false;
            a.d = d;
            a.vp = IDENTITY;
            a.inv_log = 1.0;
        }
    }

    /// The period line's clause over `frames`: nothing while the mode is off and no rain asked for the veil. The
    /// count starts over.
    pub fn stats(&mut self, frames: i32, enabled: bool, grid: (i32, i32, i32), out: &mut TextOut<'_>) {
        use core::fmt::Write;
        let n = core::mem::replace(&mut self.session.runs, 0);
        if !enabled && n == 0 {
            return;
        }
        let _ = write!(
            out,
            "vfog {}x{}x{} ({n} builds in {frames} frames{})",
            grid.0,
            grid.1,
            grid.2,
            if enabled { "" } else { ", rain veil only" }
        );
    }
}

const IDENTITY: [f32; 16] = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];

/// Seconds between two timestamps of `freq` ticks a second, in `0..=MAX_STEP`; 0 for the first.
pub fn step_seconds(last: i64, now: i64, freq: i64) -> f32 {
    if last == 0 || freq <= 0 {
        return 0.0;
    }
    let dt = (now.wrapping_sub(last) as f64 / freq as f64) as f32;
    if dt > 0.0 { if dt < MAX_STEP { dt } else { MAX_STEP } } else { 0.0 }
}

fn tint(c: [f32; 3], t: [f32; 3], add: [f32; 3]) -> [f32; 3] {
    [c[0] * t[0] + add[0], c[1] * t[1] + add[1], c[2] * t[2] + add[2]]
}

fn clamp01(v: f32) -> f32 {
    if v > 0.0 { if v < 1.0 { v } else { 1.0 } } else { 0.0 }
}

fn max(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

fn abs(v: f32) -> f32 {
    if v < 0.0 { -v } else { v }
}

/// The lifetime owner: one fog pass per process, keyed by device.
pub static FOG: SpinMutex<FogState> = SpinMutex::new(FogState::fresh(0));

#[cfg(test)]
mod tests;
