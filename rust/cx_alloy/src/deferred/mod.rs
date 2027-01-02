//! The deferred path on Vulkan (ADR 0029): the dedicated sun pass, then -- when a point light, a mover's debt, the
//! film or the baked tile-light volume asks for the surface records -- the per-pixel visibility record
//! (`cx_defshadow_cs`), the mover debt into the half-size occlusion target, the walk that adds every point light's
//! diffuse, specular and film terms into the scene colour, and the film's highlights on top. Every pixel of the walk
//! writes its light record for the decals and the blended stage that read it.
//!
//! The C# side (`managed/Alloy/AlloyRenderer.VkDeferred.cs`) compiles the eight stages and hands their SPIR-V to
//! [`DeferredState::load_program`], keeps their reflection, has [`crate::frame::dispatch`] fill and bind them by
//! [`plan`], and runs the baked tile-light volume's fill between [`DeferredState::head`] and [`DeferredState::tail`]. This
//! file owns the pipelines, the light record buffer and its upload, the counters and their readback, the block, the
//! light record, visibility record and mover occlusion targets, and the frame order; the decisions are
//! `cx_core::alloy::pass::deferred`'s.

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::db::kind;
use cx_core::alloy::pass::deferred::{
    BASE, MAX_CUBES, SLOT_DEBT, SLOT_INLOOP, SLOT_KIND, SLOT_KIND_WAVE, SLOT_SHADOW, SLOT_SUN, SLOT_WAVE, SLOT_WAVE_FILM,
    SLOTS, STATS_WORDS, WALK_WORD, WAVE_NOTE, debt_owed, frame_wants, full_light_record, groups, half_side,
    lights_want, needs_surface_records, pick, record_side, sampled, sh_groups, shadow_on, slot_lights, tiles,
    upload_due, wave_note_due,
};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::{global_always, global_info};
use cx_vk::error::Refusal;
use cx_vk::execute::encode::{Bindings, Encoder};
use cx_vk::types::{
    BufferDescFfi, BufferId, BufferUse, CopyBufferCmd, Format, ImageDescFfi, ImageId, ImageKind, ImageUse, MemoryKind,
    PipelineId,
};

use crate::device::{Made, PassDevice, Program, ProgramKind};
use crate::{LANE_SMALL, encoded, status};

pub mod plan;
#[cfg(test)]
mod tests;

/// The counters' bytes: [`STATS_WORDS`] words.
pub const STATS_BYTES: i64 = (STATS_WORDS * 4) as i64;

/// The labels each slot's pipeline is made under, as the C# stages were built.
const LABELS: [&str; SLOTS] = [
    "vk deferred shadow record",
    "vk deferred walk",
    "vk deferred film",
    "vk mover debt",
    "vk deferred sun",
    "vk deferred in-loop taps",
    "vk deferred walk with wave lockstep",
    "vk deferred film with wave lockstep",
    "vk deferred walk for skin and strands",
    "vk deferred walk for skin and strands with wave lockstep",
];

/// The failure lines said once until a shader reload: the base set, the sun, the in-loop taps, the wave pair, the walk for skin and
/// strands.
const SAID_SUN: u8 = 1;
const SAID_INLOOP: u8 = 2;
const SAID_WAVE: u8 = 4;
const SAID_KIND: u8 = 8;

/// `DeferredBlock` (`cx_defblk.glsl`'s `CxDeferred`) as std140 lays it out: matrices row-major in
/// `System.Numerics` order, as the C# struct wrote them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DeferredBlock {
    pub inv_vp: [f32; 16],
    pub proj: [f32; 16],
    pub view: [f32; 16],
    pub eye: [f32; 3],
    pub tiles: i32,
    pub rect: [i32; 4],
    pub sh_size: [i32; 2],
    pub light_count: i32,
    pub sh_res: i32,
    /// x: 1 when a pixel of this frame may have a layer of its own ([`DeferredView::kinds`]), y: when one may be skin, z: a strand.
    /// w is unused.
    pub layers: [i32; 4],
}

/// The ids the shim's bind plan and the other passes read, refreshed with every answer (C# mirror
/// `RustAlloyDeferredIds`): the light records, the counters, the block, the light record (or its 1x1 stand-in when
/// no reader needs it), the mover occlusion and the visibility record's two lanes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct DeferredIds {
    pub lights: BufferId,
    pub stats: BufferId,
    pub block: BufferId,
    pub light_rec: ImageId,
    pub unused: ImageId,
    pub mover_occ: ImageId,
    pub sh_vis: ImageId,
    pub sh_key: ImageId,
}

/// One answer without a frame (C# mirror `RustAlloyDeferredOut`): the status, the slots to load, the ready slots, the
/// bytes recorded for `cxrs_alloy_take` and the bind sets they hold, and the ids.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DeferredOut {
    pub status: u8,
    /// The walk wrote the light record this frame (the tail's answer).
    pub wrote: u8,
    pub need: u16,
    pub ready: u16,
    pub _pad: u16,
    pub bytes: i32,
    pub binds: i32,
    /// The sample whose counters the tail's copy carries, 0 for none: the shim's completion hands it back to
    /// [`DeferredState::stats_landed`].
    pub stats_gen: u32,
    pub ids: DeferredIds,
}

/// A frame's inputs to [`DeferredState::begin`] (C# mirror `RustAlloyDeferredFrame`); the staged light records and the
/// cubes' dynamic pages come beside it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct DeferredFrame {
    /// `AlloyLights.UploadGen`: the staged records' generation, 0 for none yet.
    pub upload_gen: i32,
    /// `CasterPass.CubeCount`.
    pub cube_count: i32,
    /// `LightmapBake.MoverMode`.
    pub mover_mode: i32,
    /// The device's subgroups offer ballot.
    pub wave_ops: u8,
    /// `light.deferredwave`.
    pub wave_knob: u8,
    /// An "every light" escape: `shadow.cap 0` or `shadow.perpixel 0`.
    pub escape: u8,
    /// `CasterPass.CubesFresh`.
    pub cubes_fresh: u8,
    pub last_try: u8,
    /// The kinds of surface the G-buffer may hold this frame, a [bit](kind::bit) for each.
    pub kinds: u8,
    pub _pad: [u8; 2],
}

/// [`DeferredState::begin`]'s answer (C# mirror `RustAlloyDeferredBegin`): the walk and film slots whose reflection
/// the shim writes blocks for, the debt, the sampled frame, and the slot table the walk's blocks carry.
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DeferredBegin {
    pub out: DeferredOut,
    pub walk: u8,
    pub film: u8,
    pub debt: u8,
    pub sample: u8,
    /// The light record index of the static light in each cube slot, -1 for none: the debt's `uSlotLight`.
    pub slot_light: [f32; MAX_CUBES],
}

impl Default for DeferredBegin {
    fn default() -> Self {
        Self { out: DeferredOut::default(), walk: 0, film: 0, debt: 0, sample: 0, slot_light: [-1.0; MAX_CUBES] }
    }
}

/// The begun frame's sizes and what its stages told the shim (C# mirror `RustAlloyDeferredTargets`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct DeferredTargets {
    pub w: i32,
    pub h: i32,
    /// `shadow.deferredres`: the visibility record's divisor (below 1 reads as 1).
    pub div: i32,
    /// The lights the walk walks: the volume's live count when the volume is on, else `UploadedLights`.
    pub lights: i32,
    /// `UploadedCubeLights`.
    pub shadow_lights: i32,
    /// `light.deferredtiles`.
    pub tiles_knob: u8,
    /// This frame's froxel table exists.
    pub table: u8,
    /// The baked tile-light volume is on for the walk.
    pub vol: u8,
    /// `Weather.Film`.
    pub film: u8,
    /// The sun pass runs this frame (the G-buffer stripped its sun).
    pub sun: u8,
    /// A decal reads the light record.
    pub reader: u8,
    /// The walk or the film is an override, which may write every pixel whoever reads it.
    pub ext_walk: u8,
    pub ext_film: u8,
    /// `shadow.cap` and `shadow.perpixel` both above 0.
    pub budget: u8,
    pub last_try: u8,
    pub _pad: [u8; 2],
}

/// [`DeferredState::targets`]'s answer (C# mirror `RustAlloyDeferredPlan`): what the frame dispatches, and the terms
/// the shim's loose blocks carry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DeferredPlan {
    pub out: DeferredOut,
    pub any_point: u8,
    pub shadow_on: u8,
    pub record: u8,
    pub film: u8,
    pub sun: u8,
    pub _pad: [u8; 3],
    pub tiles: i32,
    pub shadow_tiles: i32,
    /// The visibility record's divisor while the record is on, else 0.
    pub sh_res: i32,
    pub rw: i32,
    pub rh: i32,
    /// The image the walk and film write their record into: the light record, or its stand-in.
    pub light_record: ImageId,
}

/// The view [`DeferredState::head`] writes into the block (C# mirror `RustAlloyDeferredView`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct DeferredView {
    pub inv_vp: [f32; 16],
    pub proj: [f32; 16],
    pub view: [f32; 16],
    pub eye: [f32; 3],
    /// The kinds of layer of their own that the pixels of this frame's G-buffer may hold, a [bit](kind::bit) for each, 0 on a frame
    /// that wrote none.
    pub kinds: i32,
    /// The viewport: x, y, w, h.
    pub rect: [i32; 4],
}

/// What a begun frame does, from [`DeferredState::begin`] to [`DeferredState::tail`].
#[derive(Clone, Copy, Debug, Default)]
struct Frame {
    /// 0 none, 1 begun, 2 its targets made.
    step: u8,
    walk: u8,
    film_slot: u8,
    debt: bool,
    sample: bool,
    cubes: i32,
    cubes_fresh: bool,
    cube_count: i32,
    any_point: bool,
    shadow_on: bool,
    record: bool,
    film: bool,
    sun: bool,
    w: i32,
    h: i32,
    rw: i32,
    rh: i32,
    lights: i32,
    tiles: i32,
    sh_res: i32,
}

/// The deferred path's objects on one device, and its counters: replaced whole with the device.
pub struct DeferredState {
    key: usize,
    progs: [Program; SLOTS],
    /// Stood down (said in the log) until a shader reload: the base set, a buffer or a record target was refused.
    failed: bool,
    said: u8,
    lights: BufferId,
    light_cap: i64,
    light_gen: i32,
    light_len: i64,
    /// The light records were made and not yet zeroed.
    zero_lights: bool,
    stats: BufferId,
    stats_read: BufferId,
    block: BufferId,
    /// The counters were made and not yet zeroed.
    zero_stats: bool,
    frames: u32,
    /// The sample in flight, 0 for none.
    stats_gen: u32,
    walked: [u32; 3],
    wave_noted: bool,
    live: bool,
    light_rec: ImageId,
    unused: ImageId,
    mover_occ: ImageId,
    sh_vis: ImageId,
    sh_key: ImageId,
    w: i32,
    h: i32,
    occ_w: i32,
    occ_h: i32,
    sh_w: i32,
    sh_h: i32,
    slot_light: [f32; MAX_CUBES],
    f: Frame,
}

pub static DEFERRED: SpinMutex<DeferredState> = SpinMutex::new(DeferredState::fresh(0));

/// Why a frame step stopped: the status the shim gets.
type Step<T> = Result<T, u8>;

/// A stage the frame runs needs its pipeline and the shim's bindings; one it skips needs neither.
fn staged<'b, 'c>(on: bool, b: Option<&'b Bindings<'c>>, p: Option<PipelineId>) -> Result<Option<(PipelineId, &'b Bindings<'c>)>, ()> {
    match (on, b, p) {
        (false, _, _) => Ok(None),
        (true, Some(b), Some(p)) => Ok(Some((p, b))),
        _ => Err(()),
    }
}

/// Whether a frame with these kinds of surface has one that only a walk of its own lights.
fn marked(kinds: u8) -> bool {
    kinds & (kind::bit(kind::SKIN) | kind::bit(kind::STRAND)) != 0
}

fn made(r: Refusal, last_try: bool) -> u8 {
    match Made::of(r, last_try) {
        Made::Room => status::NEED_ROOM,
        Made::Refused => status::FAILED,
    }
}

impl DeferredState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            progs: [Program::Wanted; SLOTS],
            failed: false,
            said: 0,
            lights: BufferId(0),
            light_cap: 0,
            light_gen: -1,
            light_len: -1,
            zero_lights: false,
            stats: BufferId(0),
            stats_read: BufferId(0),
            block: BufferId(0),
            zero_stats: false,
            frames: 0,
            stats_gen: 0,
            walked: [0; 3],
            wave_noted: false,
            live: false,
            light_rec: ImageId(0),
            unused: ImageId(0),
            mover_occ: ImageId(0),
            sh_vis: ImageId(0),
            sh_key: ImageId(0),
            w: 0,
            h: 0,
            occ_w: 0,
            occ_h: 0,
            sh_w: 0,
            sh_h: 0,
            slot_light: [-1.0; MAX_CUBES],
            f: Frame {
                step: 0,
                walk: 0,
                film_slot: 0,
                debt: false,
                sample: false,
                cubes: 0,
                cubes_fresh: false,
                cube_count: 0,
                any_point: false,
                shadow_on: false,
                record: false,
                film: false,
                sun: false,
                w: 0,
                h: 0,
                rw: 0,
                rh: 0,
                lights: 0,
                tiles: 0,
                sh_res: 0,
            },
        }
    }

    fn adopt(&mut self, key: usize) {
        if self.key != key {
            *self = Self::fresh(key);
        }
    }

    /// The device was destroyed: nothing held is valid, and a later device may reuse its address.
    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            self.adopt(0);
        }
    }

    pub fn ids(&self) -> DeferredIds {
        DeferredIds {
            lights: self.lights,
            stats: self.stats,
            block: self.block,
            light_rec: self.light_rec,
            unused: self.unused,
            mover_occ: self.mover_occ,
            sh_vis: self.sh_vis,
            sh_key: self.sh_key,
        }
    }

    fn ready(&self) -> u16 {
        let mut r = 0u16;
        for (i, p) in self.progs.iter().enumerate() {
            if p.id().is_some() {
                r |= 1 << i;
            }
        }
        r
    }

    /// The slots of `want` still to load.
    fn need(&self, want: u16) -> u16 {
        let mut need = 0u16;
        for (i, p) in self.progs.iter().enumerate() {
            if want & (1 << i) != 0 && *p == Program::Wanted {
                need |= 1 << i;
            }
        }
        need
    }

    fn out(&self, status: u8) -> DeferredOut {
        DeferredOut { status, ready: self.ready(), ids: self.ids(), ..DeferredOut::default() }
    }

    /// The path stands down until a shader reload: every pipeline goes (the C# `VkDefDropPrograms` before its
    /// stand-down), the buffers and targets stay.
    fn fail(&mut self, dev: &impl PassDevice) {
        for p in &mut self.progs {
            p.drop_on(dev);
        }
        self.failed = true;
        global_always(
            "AlloyRenderer: the Vulkan deferred path did NOT build (logged above) -- the frame's twins keep their \
             ambient and sun terms and no point light reaches them",
        );
    }

    /// Loads one stage from the shim's SPIR-V. `last`: the shim has no other text to try for it, so a refusal is
    /// final and said. A base stage refused stands the path down; the sun, the in-loop taps and the wave pair are
    /// optional and leave the path on its shipped stages. Nothing loads on a path stood down.
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8], last: bool) -> u8 {
        self.adopt(dev.key());
        if slot as usize >= SLOTS {
            return status::BAD_SLOT;
        }
        if self.failed {
            return Refusal::BadArg.code();
        }
        let p = &mut self.progs[slot as usize];
        let code = crate::device::load_program(dev, p, ProgramKind::Compute, a, b, LABELS[slot as usize]);
        if code == 0 {
            return 0;
        }
        if !last {
            *p = Program::Wanted;
            return code;
        }
        match slot {
            SLOT_SUN => self.say(SAID_SUN, "AlloyRenderer: the Vulkan deferred sun pass did not build (logged above) -- keeping sun inline in LitDeferred"),
            SLOT_INLOOP => self.say(
                SAID_INLOOP,
                "AlloyRenderer: the Vulkan deferred in-loop-tap variant did not build (logged above) -- shadow.cap 0 / \
                 shadow.perpixel 0 keep the record's four-light budget instead of tapping every light",
            ),
            SLOT_WAVE | SLOT_WAVE_FILM => {
                // the pair goes together: a walk with lockstep and a film without would split the frame's records
                for s in [SLOT_WAVE, SLOT_WAVE_FILM] {
                    self.progs[s as usize].drop_on(dev);
                    self.progs[s as usize] = Program::Refused;
                }
                self.say(
                    SAID_WAVE,
                    "AlloyRenderer: the Vulkan deferred walk with wave lockstep did not build (logged above) -- \
                     light.deferredwave 1 keeps the shipped walk",
                );
            }
            SLOT_KIND | SLOT_KIND_WAVE => self.say(
                SAID_KIND,
                "AlloyRenderer: the Vulkan deferred walk for skin and strands did not build (logged above) -- materials marked \
                 as either take the plain light of point lights",
            ),
            _ => self.fail(dev),
        }
        code
    }

    fn say(&mut self, bit: u8, line: &str) {
        if self.said & bit == 0 {
            self.said |= bit;
            global_always(line);
        }
    }

    /// Drops the pipelines (a shader reload) and lifts a stand-down, keeping the buffers and targets.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        for p in &mut self.progs {
            p.drop_on(dev);
        }
        self.failed = false;
        self.said = 0;
    }

    fn buffer(
        dev: &impl PassDevice,
        id: &mut BufferId,
        bytes: i64,
        usage: BufferUse,
        memory: MemoryKind,
        label: &str,
        last_try: bool,
    ) -> Step<bool> {
        if !id.is_null() {
            return Ok(false);
        }
        let desc = BufferDescFfi { bytes, usage: usage.bits(), memory: memory as u8, _pad: [0; 6] };
        match dev.buffer(&desc, label, last_try) {
            Ok(b) => {
                *id = b;
                Ok(true)
            }
            Err(r) => Err(made(r, last_try)),
        }
    }

    /// The stages of `want` (base and sun bits, and the frame's optional ones) and the device's counters and block.
    /// `READY` with the ready slots; the slots to load; room; or `FAILED` on a path stood down.
    pub fn ensure(&mut self, dev: &impl PassDevice, want: u16, wave_ops: bool, last_try: bool) -> DeferredOut {
        self.adopt(dev.key());
        if self.failed {
            return self.out(status::FAILED);
        }
        if wave_note_due(wave_ops, self.wave_noted) {
            self.wave_noted = true;
            global_always(WAVE_NOTE);
        }
        let need = self.need(want | BASE);
        if need != 0 {
            return DeferredOut { need, ..self.out(status::NEED_PROGRAMS) };
        }
        let made = Self::buffer(
            dev,
            &mut self.stats,
            STATS_BYTES,
            BufferUse::STORAGE | BufferUse::COPY_SRC,
            MemoryKind::Device,
            "vk deferred stats",
            last_try,
        )
        .and_then(|fresh| {
            self.zero_stats |= fresh;
            Self::buffer(dev, &mut self.stats_read, STATS_BYTES, BufferUse::COPY_DST, MemoryKind::Readback, "vk deferred stats readback", last_try)
        })
        .and_then(|_| self.make_block(dev, last_try));
        match made {
            Ok(_) => self.out(status::READY),
            Err(status::NEED_ROOM) => self.out(status::NEED_ROOM),
            Err(_) => {
                self.fail(dev);
                self.out(status::FAILED)
            }
        }
    }

    fn make_block(&mut self, dev: &impl PassDevice, last_try: bool) -> Step<bool> {
        Self::buffer(
            dev,
            &mut self.block,
            size_of::<DeferredBlock>() as i64,
            BufferUse::UNIFORM,
            MemoryKind::Upload,
            "vk deferred block",
            last_try,
        )
    }

    /// The block alone, for the blended foliage's light walk with `light.deferred 0` (no stage built, no stand-down
    /// read): `READY`, room, or `FAILED` when refused.
    pub fn block(&mut self, dev: &impl PassDevice, last_try: bool) -> DeferredOut {
        self.adopt(dev.key());
        match self.make_block(dev, last_try) {
            Ok(_) => self.out(status::READY),
            Err(s) => self.out(s),
        }
    }

    /// Encodes the block the blended foliage's light walk reads (`crate::oit`): `v`, `lights` lights listed as
    /// [`tiles`] picks from `tiles_knob` and `table`, and no shadow record. False, nothing encoded, when no block was
    /// made on `dev` ([`Self::block`] first).
    pub fn foliage_block(
        &self,
        dev: &impl PassDevice,
        e: &mut Encoder,
        v: &DeferredView,
        lights: i32,
        tiles_knob: bool,
        table: bool,
    ) -> bool {
        if self.key != dev.key() || self.block.is_null() {
            return false;
        }
        let blk = DeferredBlock {
            inv_vp: v.inv_vp,
            proj: v.proj,
            view: v.view,
            eye: v.eye,
            tiles: tiles(tiles_knob, table, lights),
            rect: v.rect,
            sh_size: [0, 0],
            light_count: lights,
            ..DeferredBlock::default()
        };
        e.update_buffer(self.block, 0, bytemuck::bytes_of(&blk));
        true
    }

    /// The light record buffer for `len` staged bytes, grown when a denser area arrives; whether the staged records go
    /// up this time. A refusal stands the path down, said.
    fn light_plan(&mut self, dev: &impl PassDevice, len: i64, generation: i32, last_try: bool) -> Step<bool> {
        let want = lights_want(len);
        if self.lights.is_null() || want > self.light_cap {
            dev.drop_buffer(self.lights);
            self.lights = BufferId::NULL;
            self.light_cap = 0;
            self.light_gen = -1;
            self.light_len = -1;
            let desc = BufferDescFfi {
                bytes: want,
                usage: BufferUse::STORAGE.bits(),
                memory: MemoryKind::Upload as u8,
                _pad: [0; 6],
            };
            match dev.buffer(&desc, "vk light records", last_try) {
                Ok(b) => {
                    self.lights = b;
                    self.light_cap = want;
                    self.zero_lights = true;
                }
                Err(r) => {
                    let s = made(r, last_try);
                    if s == status::FAILED {
                        self.failed = true;
                        global_always(&format!(
                            "AlloyRenderer: the Vulkan light record buffer of {want} bytes was REFUSED (logged above) -- \
                             the deferred path stands down on this device"
                        ));
                    }
                    return Err(s);
                }
            }
        }
        Ok(upload_due(generation, len, self.light_gen, self.light_len))
    }

    /// Records the light records' upload, and the zeroes still owed, into `e`.
    fn record_lights(&self, e: &mut Encoder, rig: &[u8], up: bool) {
        if self.zero_stats {
            e.zero_buffer(self.stats, 0, 0);
        }
        if self.zero_lights {
            e.zero_buffer(self.lights, 0, 0);
        }
        if up && !rig.is_empty() {
            e.update_buffer(self.lights, 0, rig);
        }
    }

    /// The recording landed: what it carried is owed no more.
    fn lights_sent(&mut self, len: i64, generation: i32, up: bool) {
        self.zero_stats = false;
        self.zero_lights = false;
        if up {
            self.light_gen = generation;
            self.light_len = len;
        }
    }

    /// This frame's light records into the device's copy (the froxel build and the blended foliage read the same
    /// buffer): `RECORDED` with the bytes (0 when nothing was owed), room, or `FAILED`.
    pub fn light_rig(&mut self, dev: &impl PassDevice, rig: &[u8], generation: i32, last_try: bool) -> DeferredOut {
        self.adopt(dev.key());
        let len = rig.len() as i64;
        let up = match self.light_plan(dev, len, generation, last_try) {
            Ok(up) => up,
            Err(s) => return self.out(s),
        };
        if !(up && !rig.is_empty()) && !self.zero_lights && !self.zero_stats {
            self.lights_sent(len, generation, up);
            return self.out(status::RECORDED);
        }
        match encoded::record(|e| self.record_lights(e, rig, up)) {
            Some(n) => {
                self.lights_sent(len, generation, up);
                DeferredOut { bytes: n as i32, ..self.out(status::RECORDED) }
            }
            None => self.out(status::FAILED),
        }
    }

    /// Starts the frame: the stages it binds, the counters, block and light records made, the records uploaded,
    /// the slot table filled, the debt and the sampled frame decided, the walk and film picked. `READY` with the
    /// prologue's bytes; the slots to load; room (begin again with `last_try`); or `FAILED`.
    pub fn begin(
        &mut self,
        dev: &impl PassDevice,
        fr: &DeferredFrame,
        rig: &[f32],
        dyn_page: &[f32],
        out: &mut DeferredBegin,
    ) {
        self.f.step = 0;
        let (wave_ops, wave_knob, escape) = (fr.wave_ops != 0, fr.wave_knob != 0, fr.escape != 0);
        let last_try = fr.last_try != 0;
        let kinds = marked(fr.kinds);
        out.out = self.ensure(dev, frame_wants(escape, wave_ops, wave_knob, kinds), wave_ops, last_try);
        if out.out.status != status::READY {
            return;
        }
        let bytes: &[u8] = bytemuck::cast_slice(rig);
        let len = bytes.len() as i64;
        let up = match self.light_plan(dev, len, fr.upload_gen, last_try) {
            Ok(up) => up,
            Err(s) => {
                out.out = self.out(s);
                return;
            }
        };
        let n = if (up && !bytes.is_empty()) || self.zero_lights || self.zero_stats {
            match encoded::record(|e| self.record_lights(e, bytes, up)) {
                Some(n) => n,
                None => {
                    out.out = self.out(status::FAILED);
                    return;
                }
            }
        } else {
            0
        };
        self.lights_sent(len, fr.upload_gen, up);

        slot_lights(rig, &mut self.slot_light);
        let cubes_fresh = fr.cubes_fresh != 0;
        let debt = debt_owed(&self.slot_light, fr.cube_count, dyn_page, fr.mover_mode, cubes_fresh);
        self.frames = self.frames.wrapping_add(1);
        let sample = sampled(self.frames, self.stats_gen);
        let wave_ready = self.progs[SLOT_WAVE as usize].id().is_some() && self.progs[SLOT_WAVE_FILM as usize].id().is_some();
        let inloop_ready = self.progs[SLOT_INLOOP as usize].id().is_some();
        let kind_slot = if wave_ops && wave_knob { SLOT_KIND_WAVE } else { SLOT_KIND };
        let kind_ready = self.progs[kind_slot as usize].id().is_some();
        let (walk, film_slot) = pick(wave_ops, wave_knob, wave_ready, escape, inloop_ready, kinds, kind_ready);
        self.f = Frame {
            step: 1,
            walk,
            film_slot,
            debt,
            sample,
            cubes: if cubes_fresh { fr.cube_count } else { 0 },
            cubes_fresh,
            cube_count: fr.cube_count,
            ..Frame::default()
        };
        out.out = DeferredOut { bytes: n as i32, ..self.out(status::READY) };
        out.walk = walk;
        out.film = film_slot;
        out.debt = u8::from(debt);
        out.sample = u8::from(sample);
        out.slot_light = self.slot_light;
    }

    /// One record target at `w`x`h`: kept while its size holds, else made again (the old one goes first).
    #[allow(clippy::too_many_arguments)]
    fn image(
        dev: &impl PassDevice,
        id: &mut ImageId,
        have: &mut (i32, i32),
        fmt: Format,
        w: i32,
        h: i32,
        label: &str,
        alias: &str,
        last_try: bool,
    ) -> Step<bool> {
        if !id.is_null() && *have == (w, h) {
            return Ok(false);
        }
        dev.drop_image(*id);
        *id = ImageId::NULL;
        *have = (0, 0);
        let desc = ImageDescFfi {
            kind: ImageKind::Tex2D as u8,
            fmt: fmt as u8,
            usage: (ImageUse::STORAGE | ImageUse::SAMPLED).bits(),
            w,
            h,
            d: 1,
            mips: 1,
            layers: 1,
            samples: 1,
            ..ImageDescFfi::default()
        };
        match dev.image(&desc, label, alias, last_try) {
            Ok(i) => {
                *id = i;
                *have = (w, h);
                Ok(true)
            }
            Err(r) => Err(made(r, last_try)),
        }
    }

    /// The record targets the frame writes; the full light record kept on standby across frames that need only the
    /// stand-in.
    fn targets_make(&mut self, dev: &impl PassDevice, record: bool, last_try: bool) -> Step<()> {
        let (w, h, rw, rh) = (self.f.w, self.f.h, self.f.rw, self.f.rh);
        if !record {
            let mut one = if self.unused.is_null() { (0, 0) } else { (1, 1) };
            Self::image(dev, &mut self.unused, &mut one, Format::Rgba32Ui, 1, 1, "vk unused light record", "", last_try)?;
        } else {
            let mut have = (self.w, self.h);
            let r = Self::image(dev, &mut self.light_rec, &mut have, Format::Rgba32Ui, w, h, "vk light record", "", last_try);
            (self.w, self.h) = have;
            r?;
        }
        if self.f.debt {
            let mut have = (self.occ_w, self.occ_h);
            // the target is half the frame; its size is kept as the frame's, as the C# did
            let r = if !self.mover_occ.is_null() && have == (w, h) {
                Ok(false)
            } else {
                let mut half = (0, 0);
                let r = Self::image(
                    dev,
                    &mut self.mover_occ,
                    &mut half,
                    Format::Rg16F,
                    half_side(w),
                    half_side(h),
                    "vk mover occlusion",
                    "",
                    last_try,
                );
                have = if r.is_ok() { (w, h) } else { (0, 0) };
                r
            };
            (self.occ_w, self.occ_h) = have;
            r?;
        }
        if self.f.shadow_on && (self.sh_vis.is_null() || self.sh_key.is_null() || (self.sh_w, self.sh_h) != (rw, rh)) {
            dev.drop_image(self.sh_vis);
            dev.drop_image(self.sh_key);
            self.sh_vis = ImageId::NULL;
            self.sh_key = ImageId::NULL;
            (self.sh_w, self.sh_h) = (0, 0);
            let mut a = (0, 0);
            let mut b = (0, 0);
            Self::image(dev, &mut self.sh_vis, &mut a, Format::Rgba8, rw, rh, "vk shadow record", "", last_try)?;
            Self::image(dev, &mut self.sh_key, &mut b, Format::Rg32Ui, rw, rh, "vk shadow record key", LANE_SMALL, last_try)?;
            (self.sh_w, self.sh_h) = (rw, rh);
            global_info(&format!("AlloyRenderer: the Vulkan visibility record is {rw}x{rh} (shadow.deferredres)"));
        }
        Ok(())
    }

    /// The begun frame's sizes: what it dispatches, its targets made. `READY` with the plan; `IDLE` when nothing
    /// deferred runs this frame; room (call again with `last_try`); or `FAILED` (a target refused: the path stands
    /// down, said).
    pub fn targets(&mut self, dev: &impl PassDevice, t: &DeferredTargets, out: &mut DeferredPlan) {
        *out = DeferredPlan::default();
        if self.key != dev.key() || self.f.step == 0 || self.failed {
            out.out = self.out(status::FAILED);
            return;
        }
        let vol = t.vol != 0;
        let film = t.film != 0;
        let sun = t.sun != 0 && self.progs[SLOT_SUN as usize].id().is_some();
        let any_point = needs_surface_records(t.lights, self.f.debt, film, vol, false);
        if !any_point && !sun {
            if self.f.sample {
                self.walked = [0; 3];
            }
            self.f.step = 0;
            out.out = self.out(status::IDLE);
            return;
        }
        let div = if t.div > 1 { t.div } else { 1 };
        let (w, h) = (t.w, t.h);
        let (rw, rh) = (record_side(w, div), record_side(h, div));
        let shadow =
            shadow_on(any_point, t.shadow_lights, self.f.cubes_fresh, self.f.cube_count, t.budget != 0);
        let record = any_point && full_light_record(t.reader != 0, t.ext_walk != 0, film && t.ext_film != 0, w, h);
        let lights = t.lights;
        let (knob, table) = (t.tiles_knob != 0, t.table != 0);
        self.f.any_point = any_point;
        self.f.shadow_on = shadow;
        self.f.record = record;
        self.f.film = film;
        self.f.sun = sun;
        (self.f.w, self.f.h, self.f.rw, self.f.rh) = (w, h, rw, rh);
        self.f.lights = lights;
        self.f.tiles = tiles(knob, table, lights);
        self.f.sh_res = if shadow { div } else { 0 };
        if any_point {
            match self.targets_make(dev, record, t.last_try != 0) {
                Ok(()) => {}
                Err(status::NEED_ROOM) => {
                    out.out = self.out(status::NEED_ROOM);
                    return;
                }
                Err(_) => {
                    self.failed = true;
                    self.f.step = 0;
                    global_always(&format!(
                        "AlloyRenderer: a Vulkan deferred record image at {w}x{h} was REFUSED (logged above) -- the \
                         deferred path stands down on this device"
                    ));
                    out.out = self.out(status::FAILED);
                    return;
                }
            }
        }
        self.f.step = 2;
        out.out = self.out(status::READY);
        out.any_point = u8::from(any_point);
        out.shadow_on = u8::from(shadow);
        out.record = u8::from(record);
        out.film = u8::from(film);
        out.sun = u8::from(sun);
        out.tiles = self.f.tiles;
        out.shadow_tiles = tiles(knob, table, t.shadow_lights);
        out.sh_res = self.f.sh_res;
        out.rw = rw;
        out.rh = rh;
        out.light_record = if record { self.light_rec } else { self.unused };
    }

    fn pipe(&self, slot: u8) -> Option<PipelineId> {
        self.progs[slot as usize].id()
    }

    /// The block for the targeted frame, the sun pass over `sun` (the shim's bindings; required while the sun runs),
    /// and the counters zeroed on a sampled frame. The shim sends its arena ahead of it and fills the tile-light
    /// volume after it. `RECORDED` with the bytes, or `FAILED` (nothing recorded).
    pub fn head(&mut self, v: &DeferredView, sun: Option<&Bindings<'_>>, out: &mut DeferredOut) {
        let f = self.f;
        let sun_pipe = self.pipe(SLOT_SUN);
        if f.step != 2 || (f.sun && (sun.is_none() || sun_pipe.is_none())) {
            *out = self.out(status::FAILED);
            return;
        }
        let blk = DeferredBlock {
            inv_vp: v.inv_vp,
            proj: v.proj,
            view: v.view,
            eye: v.eye,
            tiles: f.tiles,
            rect: v.rect,
            sh_size: [f.rw, f.rh],
            light_count: f.lights,
            sh_res: f.sh_res,
            layers: {
                let has = |bits: i32| i32::from(v.kinds & bits != 0);
                [has(!0), has(kind::bit(kind::SKIN).into()), has(kind::bit(kind::STRAND).into()), 0]
            },
        };
        let block = self.block;
        let stats = self.stats;
        let mut binds = 0;
        let n = encoded::record(|e| {
            e.update_buffer(block, 0, bytemuck::bytes_of(&blk));
            if let (true, Some(b), Some(p)) = (f.sun, sun, sun_pipe) {
                e.begin_label("deferred sun");
                e.set_pipeline(p);
                e.bind_set(0, b);
                e.dispatch(groups(f.w), groups(f.h), 1);
                e.end_label();
                binds += 1;
            }
            if f.any_point && f.sample {
                e.zero_buffer(stats, 0, 0);
            }
        });
        let Some(n) = n else {
            *out = self.out(status::FAILED);
            return;
        };
        if !f.any_point && f.sample {
            self.walked = [0; 3];
        }
        *out = DeferredOut { bytes: n as i32, binds, ..self.out(status::RECORDED) };
    }

    /// The point lights' dispatches over the shim's bindings (each required while its stage runs): the visibility
    /// record, the debt, the walk, the film, then the counters' copy on a sampled frame. `RECORDED` with the bytes,
    /// whether the walk wrote the light record and the sample to hand back; `IDLE` for a frame with no point light;
    /// `FAILED` (nothing recorded).
    pub fn tail(
        &mut self,
        shadow: Option<&Bindings<'_>>,
        debt: Option<&Bindings<'_>>,
        walk: Option<&Bindings<'_>>,
        film: Option<&Bindings<'_>>,
        out: &mut DeferredOut,
    ) {
        let f = self.f;
        if f.step != 2 {
            *out = self.out(status::FAILED);
            return;
        }
        if !f.any_point {
            self.f.step = 0;
            *out = self.out(status::IDLE);
            return;
        }
        let stage = |on: bool, b, slot: u8| staged(on, b, self.pipe(slot));
        let (Ok(sh), Ok(db), Ok(Some(wk)), Ok(fm)) = (
            stage(f.shadow_on, shadow, SLOT_SHADOW),
            stage(f.debt, debt, SLOT_DEBT),
            stage(true, walk, f.walk),
            stage(f.film, film, f.film_slot),
        ) else {
            *out = self.out(status::FAILED);
            return;
        };
        let (stats, stats_read) = (self.stats, self.stats_read);
        let mut binds = 0;
        let n = encoded::record(|e| {
            let mut run = |label: &str, (p, b): (PipelineId, &Bindings<'_>), x: i32, y: i32| {
                e.begin_label(label);
                e.set_pipeline(p);
                e.bind_set(0, b);
                e.dispatch(x, y, 1);
                e.end_label();
                binds += 1;
            };
            if let Some(s) = sh {
                run("def shadow", s, sh_groups(f.rw), sh_groups(f.rh));
            }
            if let Some(d) = db {
                // ahead of the walk beside the visibility record: the walk folds the half-size occlusion into the
                // colour and the record directly
                run("def debt", d, groups(half_side(f.w)), groups(half_side(f.h)));
            }
            run("def walk", wk, groups(f.w), groups(f.h));
            if let Some(m) = fm {
                // the film's highlights on top: a linear term of the same pixel, so a second read-modify-write is exact
                run("def film", m, groups(f.w), groups(f.h));
            }
            if f.sample {
                e.copy_buffer(CopyBufferCmd {
                    src: stats,
                    _pad: [0; 4],
                    src_offset: 0,
                    dst: stats_read,
                    _pad1: [0; 4],
                    dst_offset: 0,
                    bytes: STATS_BYTES,
                });
            }
        });
        self.f.step = 0;
        let Some(n) = n else {
            *out = self.out(status::FAILED);
            return;
        };
        if f.sample {
            self.stats_gen = self.frames;
        }
        if !self.live {
            self.live = true;
            let list = if f.tiles == 0 { "off each pixel's froxel list" } else { "off each tile's list" };
            let film_on = if f.film { ", film highlights on top" } else { "" };
            let line = if f.cubes > 0 {
                format!(
                    "AlloyRenderer: the Vulkan deferred path is LIVE -- {} point lights walked {list} over the G-buffer, \
                     visibility record {}x{}{film_on}; {} shadow cube(s) on the record's lanes",
                    f.lights, f.rw, f.rh, f.cubes
                )
            } else {
                format!(
                    "AlloyRenderer: the Vulkan deferred path is LIVE -- {} point lights walked {list} over the G-buffer, \
                     visibility record {}x{}{film_on}; no cube map was baked for this frame, so every light here is \
                     unshadowed",
                    f.lights, f.rw, f.rh
                )
            };
            global_always(&line);
        }
        *out = DeferredOut {
            bytes: n as i32,
            binds,
            wrote: u8::from(f.record),
            stats_gen: if f.sample { self.stats_gen } else { 0 },
            ..self.out(status::RECORDED)
        };
    }

    /// Sample `generation`'s counters landed (`ran`: its submit ran): the walk's three become the period line's,
    /// read through `read` from the host copy. A sample not in flight is ignored.
    pub fn stats_landed(&mut self, generation: u32, ran: bool, read: impl FnOnce(BufferId, &mut [u8]) -> bool) {
        if generation == 0 || self.stats_gen != generation {
            return;
        }
        self.stats_gen = 0;
        let mut words = [0u32; STATS_WORDS];
        if !ran || self.stats_read.is_null() || !read(self.stats_read, bytemuck::cast_slice_mut(&mut words)) {
            return;
        }
        self.walked = [words[WALK_WORD], words[WALK_WORD + 1], words[WALK_WORD + 2]];
    }

    /// The last sample's walk: pixels lit, the list entries they walked, the most one pixel walked.
    pub fn walked(&self) -> [u32; 3] {
        self.walked
    }
}
