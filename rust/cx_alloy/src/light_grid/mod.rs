//! The light grid on Vulkan: the froxel build (`cx_cluster_cs`), which bins the frame's light records into
//! the per-froxel lists every lit stage walks and the deferred record writer picks its shadow candidates from, and the
//! baked tile-light volume (`light.tilevolume`, `cx_lightvol_c`): a world-space 3D texture of the
//! ambient-class lights' summed light, filled when the baked set changes and sampled by the deferred walk, whose
//! light count then stops before those lights' records.
//!
//! The C# side (`managed/Alloy/AlloyRenderer.VkClusters.cs`, `AlloyRenderer.VkLightVolume.cs`) compiles the two
//! stages and hands their SPIR-V to [`LightGridState::load_program`], keeps their reflection, uploads the light
//! records (the deferred pass's buffer), writes the loose blocks and fills the bindings off its bind plan. This file
//! owns the pipelines, the froxel heads, index pool, mover spheres and counters, the volume image, when the table is
//! this frame's, when the volume is made, kept, refused or written again, and the dispatches; the decisions are
//! `cx_core::alloy::pass::light_grid`'s. Every answer carries the [`LightGridView`] the shim mirrors, so the
//! lit passes read the table's ids without a call.

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::light_grid::{
    VOLUME_KEEP, VOLUME_MAKE, VOLUME_REFUSED, VOLUME_RELEASE, VOLUME_SIDE, groups, table_bytes, volume_fill_due, volume_step,
};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::error::Refusal;
use cx_vk::execute::encode::Bindings;
use cx_vk::types::{
    Access, BufferDescFfi, BufferId, BufferUse, Format, ImageDescFfi, ImageId, ImageKind, ImageUse, MemoryKind,
};

use crate::device::{Made, PassDevice, Program, ProgramKind};
use crate::{encoded, status};

/// Program slots, the bit each sets in [`LightGridOut::need`] and the `slot` of `cxrs_alloy_program_load`.
pub const SLOT_CLUSTER: u8 = 0;
pub const SLOT_VOLUME: u8 = 1;
const SLOTS: usize = 2;
const LABELS: [&str; SLOTS] = ["vk froxel build", "vk light volume fill"];

/// The stats buffer the build's overflow counters go into.
const STATS_BYTES: i64 = 16;

const SAID_CLUSTER_LIVE: u8 = 1;
const SAID_CLUSTER_FAILED: u8 = 2;
const SAID_VOLUME_LIVE: u8 = 4;
const SAID_VOLUME_FAILED: u8 = 8;

/// What the lit passes bind (C# mirror `RustAlloyLightGridView`, 32 bytes): the froxel table and the mover
/// spheres, whether the table is this frame's, and the volume, whether its texels are written, and its fills.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct LightGridView {
    pub counts: BufferId,
    pub idx: BufferId,
    pub movers: BufferId,
    pub stats: BufferId,
    pub volume: ImageId,
    pub fills: i32,
    /// The froxel build ran this frame: a frame whose build did not leaves the readers on the zero stand-in rather
    /// than on another camera's binning.
    pub fresh: u8,
    /// The volume holds the texels of the terms it was last filled for.
    pub filled: u8,
    pub _pad: [u8; 6],
}

/// What a light-grid call answers (C# mirror `RustAlloyLightGridOut`, 40 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct LightGridOut {
    pub status: u8,
    /// With [`status::NEED_PROGRAMS`]: the slots to load.
    pub need: u8,
    /// With a volume's [`status::READY`]: the texels are written this frame (call [`LightGridState::fill`]).
    pub fill: u8,
    pub _pad: u8,
    /// With [`status::RECORDED`]: the bytes for `cxrs_alloy_take`.
    pub bytes: i32,
    pub view: LightGridView,
}

/// One froxel build's inputs (C# mirror `RustAlloyClusterFrame`, 48 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct ClusterFrame {
    /// `AlloyLights.Clusters`, `ClusterHeadWords`, `ClusterCap` and `GroupSize`.
    pub clusters: i32,
    pub head_words: i32,
    pub cap: i32,
    pub group: i32,
    /// `CasterPass.CubeDynSphere`'s length, which sizes the movers' buffer.
    pub mover_floats: i32,
    /// The grid and the light count the build bins, for the LIVE line.
    pub grid: [i32; 3],
    pub lights: i32,
    /// The GL rig built this frame (`AlloyLights.Terms.Ran`) and stands (`AlloyLights.Ready`): a probe
    /// capture or a stood-down rig builds nothing.
    pub ran: u8,
    /// The shim's last try after evicting: a create may spill to system RAM instead of refusing for room.
    pub last_try: u8,
    pub _pad: [u8; 10],
}

/// One frame's volume (C# mirror `RustAlloyVolumeFrame`, 72 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct VolumeFrame {
    /// The words of everything the texels depend on (C# `AlloyLights.VolumeKey`: the baked set's generation and
    /// the light curve's terms), compared as bits.
    pub key: [u32; 10],
    /// `AlloyLights.Volume`'s grid, its walked and baked counts, and its cell edge's bits (for the LIVE line).
    pub dims: [i32; 3],
    pub live: i32,
    pub baked: i32,
    pub cell_bits: u32,
    pub last_try: u8,
    pub _pad: [u8; 7],
}

#[derive(Clone, Copy)]
struct ClusterPending {
    groups: i32,
    grid: [i32; 3],
    lights: i32,
    mover_bytes: usize,
}

#[derive(Clone, Copy)]
struct FillPending {
    groups: [i32; 3],
    key: [u32; 10],
    dims: [i32; 3],
    live: i32,
    baked: i32,
    cell: f32,
}

/// Everything the pass holds, replaced whole with the device.
pub struct LightGridState {
    /// [`PassDevice::key`] of the device the ids below live on; 0 = none.
    key: usize,
    progs: [Program; SLOTS],
    said: u8,
    counts: BufferId,
    idx: BufferId,
    movers: BufferId,
    stats: BufferId,
    /// The table was made and not yet zeroed: a reader that runs before the first build would otherwise take stale
    /// memory as a light count in the millions.
    zero_due: bool,
    /// The mover spheres' generation the buffer holds.
    movers_gen: i32,
    /// The build stood down on this device (a refused stage or buffer) until a shader reload.
    failed: bool,
    fresh: bool,
    cluster: Option<ClusterPending>,
    volume: ImageId,
    dims: [i32; 3],
    /// The size the device refused, not asked for again until the size changes.
    refused: [i32; 3],
    filled: bool,
    vol_key: [u32; 10],
    moves: i32,
    fills: i32,
    fill: Option<FillPending>,
}

pub static LIGHT_GRID: SpinMutex<LightGridState> = SpinMutex::new(LightGridState::fresh(0));

fn made(r: Refusal, last_try: bool) -> u8 {
    if Made::of(r, last_try) == Made::Room { status::NEED_ROOM } else { status::FAILED }
}

impl LightGridState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            progs: [Program::Wanted; SLOTS],
            said: 0,
            counts: BufferId(0),
            idx: BufferId(0),
            movers: BufferId(0),
            stats: BufferId(0),
            zero_due: false,
            movers_gen: -1,
            failed: false,
            fresh: false,
            cluster: None,
            volume: ImageId(0),
            dims: [0; 3],
            refused: [0; 3],
            filled: false,
            vol_key: [0; 10],
            moves: 0,
            fills: 0,
            fill: None,
        }
    }

    /// A different device: the ids held belong to the old one; start over without destroying them.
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

    /// What the lit passes bind now.
    pub fn view(&self) -> LightGridView {
        LightGridView {
            counts: self.counts,
            idx: self.idx,
            movers: self.movers,
            stats: self.stats,
            volume: self.volume,
            fills: self.fills,
            fresh: u8::from(self.fresh),
            filled: u8::from(self.filled && !self.volume.is_null()),
            _pad: [0; 6],
        }
    }

    fn say(&mut self, bit: u8, line: &str) {
        if self.said & bit == 0 {
            self.said |= bit;
            global_always(line);
        }
    }

    /// Loads one stage from the shim's SPIR-V. `last`: the shim has no other text to try for it, so a refusal is
    /// final and said: the build stands down (every deferred light unshadowed), the volume leaves every tile light
    /// walked.
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8], last: bool) -> u8 {
        self.adopt(dev.key());
        if slot as usize >= SLOTS {
            return status::BAD_SLOT;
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
        if slot == SLOT_CLUSTER {
            self.fail_cluster();
        } else {
            self.say(
                SAID_VOLUME_FAILED,
                "AlloyRenderer: the light volume's fill stage did NOT build (logged above) -- every tile light is walked",
            );
        }
        code
    }

    fn fail_cluster(&mut self) {
        self.failed = true;
        self.say(
            SAID_CLUSTER_FAILED,
            "AlloyRenderer: the Vulkan froxel build did NOT build (logged above) -- the deferred record writer has no \
             light list, so every deferred light draws unshadowed",
        );
    }

    /// Drops the pipelines (a shader reload) and lifts a stand-down; the table and the volume with its texels stay.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        for p in &mut self.progs {
            p.drop_on(dev);
        }
        self.failed = false;
        self.said &= !(SAID_CLUSTER_FAILED | SAID_VOLUME_FAILED);
    }

    /// Destroys the table, the volume and the pipelines on `dev` (a golden's own frame done); the next begin makes
    /// them again from nothing.
    pub fn release(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        self.drop_programs(dev);
        self.drop_table(dev);
        self.release_volume(dev);
        self.fresh = false;
        self.cluster = None;
        self.fill = None;
    }

    fn buffer(dev: &impl PassDevice, id: &mut BufferId, bytes: i64, memory: MemoryKind, label: &str, last_try: bool) -> Result<bool, Refusal> {
        if !id.is_null() {
            return Ok(false);
        }
        let desc = BufferDescFfi { bytes, usage: BufferUse::STORAGE.bits(), memory: memory as u8, _pad: [0; 6] };
        *id = dev.buffer(&desc, label, last_try)?;
        Ok(true)
    }

    /// The table's four buffers, made once per device. A refusal for room keeps what was made for the next try.
    fn table(&mut self, dev: &impl PassDevice, f: &ClusterFrame) -> Result<(), Refusal> {
        let last = f.last_try != 0;
        let heads = table_bytes(f.clusters, f.head_words);
        let pool = table_bytes(f.clusters, f.cap);
        let movers = table_bytes(f.mover_floats, 1).max(16);
        // the heads' first make is the table's: zero it before the first build reads it
        if Self::buffer(dev, &mut self.counts, heads, MemoryKind::Device, "vk froxel heads", last)? {
            self.zero_due = true;
        }
        if Self::buffer(dev, &mut self.idx, pool, MemoryKind::Device, "vk froxel indices", last)? {
            self.zero_due = true;
        }
        if Self::buffer(dev, &mut self.movers, movers, MemoryKind::Upload, "vk mover spheres", last)? {
            self.movers_gen = -1;
        }
        if Self::buffer(dev, &mut self.stats, STATS_BYTES, MemoryKind::Device, "vk froxel stats", last)? {
            self.zero_due = true;
        }
        Ok(())
    }

    fn drop_table(&mut self, dev: &impl PassDevice) {
        for b in [&mut self.counts, &mut self.idx, &mut self.movers, &mut self.stats] {
            dev.drop_buffer(*b);
            *b = BufferId::NULL;
        }
    }

    /// The froxel build's first call each frame: the table is nobody's until it records. [`status::READY`] with the
    /// table to bind (write the block, then [`Self::cluster_record`]); [`status::IDLE`] when the rig did not
    /// build this frame; the stage to load; room; or [`status::FAILED`] on a build stood down.
    pub fn cluster_begin(&mut self, dev: &impl PassDevice, f: &ClusterFrame, out: &mut LightGridOut) {
        self.adopt(dev.key());
        self.fresh = false;
        self.cluster = None;
        if f.ran == 0 {
            out.status = status::IDLE;
            return;
        }
        if self.failed {
            out.status = status::FAILED;
            return;
        }
        match self.progs[SLOT_CLUSTER as usize] {
            Program::Wanted => {
                out.status = status::NEED_PROGRAMS;
                out.need = 1 << SLOT_CLUSTER;
                return;
            }
            Program::Refused => {
                self.fail_cluster();
                out.status = status::FAILED;
                return;
            }
            Program::Ready(_) => {}
        }
        if let Err(r) = self.table(dev, f) {
            let code = made(r, f.last_try != 0);
            if code == status::FAILED {
                self.drop_table(dev);
                self.fail_cluster();
            }
            out.status = code;
            return;
        }
        self.cluster = Some(ClusterPending {
            groups: groups(f.clusters, f.group),
            grid: f.grid,
            lights: f.lights,
            mover_bytes: usize::try_from(table_bytes(f.mover_floats, 1)).unwrap_or(0),
        });
        out.status = status::READY;
    }

    /// The build over the bindings the shim filled, into the shared encoder: the new table zeroed, the mover spheres
    /// sent when their generation moved, then the dispatch; the table is this frame's. [`status::IDLE`] without a
    /// ready begin.
    pub fn cluster_record(&mut self, binds: &Bindings<'_>, movers: &[f32], movers_gen: i32, out: &mut LightGridOut) {
        let Some(p) = self.cluster.take() else {
            out.status = status::IDLE;
            return;
        };
        let Some(pipe) = self.progs[SLOT_CLUSTER as usize].id() else {
            out.status = status::FAILED;
            return;
        };
        let send = self.movers_gen != movers_gen;
        let spheres: &[u8] = bytemuck::cast_slice(movers);
        let spheres = &spheres[..spheres.len().min(p.mover_bytes)];
        let zero = self.zero_due;
        let (counts, idx, stats, mover_buf) = (self.counts, self.idx, self.stats, self.movers);
        let bytes = encoded::record(|e| {
            if zero {
                e.zero_buffer(counts, 0, 0);
                e.zero_buffer(idx, 0, 0);
                e.zero_buffer(stats, 0, 0);
            }
            if send && !spheres.is_empty() {
                e.update_buffer(mover_buf, 0, spheres);
            }
            e.set_pipeline(pipe);
            e.bind_set(0, binds);
            e.dispatch(p.groups, 1, 1);
        });
        let Some(bytes) = bytes else {
            out.status = status::FAILED;
            return;
        };
        self.zero_due = false;
        if send {
            self.movers_gen = movers_gen;
        }
        self.fresh = true;
        if self.said & SAID_CLUSTER_LIVE == 0 {
            self.say(
                SAID_CLUSTER_LIVE,
                &format!(
                    "AlloyRenderer: the Vulkan froxel build is LIVE -- {}x{}x{} clusters over {} lights, the list the \
                     deferred record writer picks its shadow candidates from",
                    p.grid[0], p.grid[1], p.grid[2], p.lights
                ),
            );
        }
        out.status = status::RECORDED;
        out.bytes = bytes as i32;
    }

    fn release_volume(&mut self, dev: &impl PassDevice) {
        dev.drop_image(self.volume);
        self.volume = ImageId::NULL;
        self.dims = [0; 3];
        self.filled = false;
    }

    /// Whether this frame's walk may leave the baked lights out: there are some, and the stage and an image of the
    /// grid's size stand. [`status::READY`] with `fill` set when the texels have to be written first (then
    /// [`Self::fill`] between the deferred head and tail); [`status::IDLE`] when every light is walked; the stage to
    /// load; or room.
    pub fn volume(&mut self, dev: &impl PassDevice, f: &VolumeFrame, out: &mut LightGridOut) {
        self.adopt(dev.key());
        self.fill = None;
        out.status = status::IDLE;
        let have = !self.volume.is_null();
        match volume_step(f.baked, have, self.dims == f.dims, self.refused == f.dims) {
            VOLUME_RELEASE => {
                self.release_volume(dev);
                return;
            }
            VOLUME_REFUSED => return,
            _ => {}
        }
        match self.progs[SLOT_VOLUME as usize] {
            Program::Wanted => {
                out.status = status::NEED_PROGRAMS;
                out.need = 1 << SLOT_VOLUME;
                return;
            }
            Program::Refused => return,
            Program::Ready(_) => {}
        }
        if volume_step(f.baked, have, self.dims == f.dims, self.refused == f.dims) == VOLUME_MAKE {
            self.release_volume(dev);
            let [w, h, d] = f.dims;
            let desc = ImageDescFfi {
                kind: ImageKind::Tex3D as u8,
                fmt: Format::Rgba16F as u8,
                usage: (ImageUse::SAMPLED | ImageUse::STORAGE).bits(),
                w,
                h,
                d,
                mips: 1,
                layers: 1,
                samples: 1,
            };
            match dev.image(&desc, "vk light volume", "", f.last_try != 0) {
                Ok(id) => {
                    self.volume = id;
                    self.dims = f.dims;
                    self.refused = [0; 3];
                }
                Err(r) => {
                    if made(r, f.last_try != 0) == status::NEED_ROOM {
                        out.status = status::NEED_ROOM;
                        return;
                    }
                    self.refused = f.dims;
                    global_always(&format!(
                        "AlloyRenderer: a {w}x{h}x{d} light volume was REFUSED (logged above) -- every tile light is walked"
                    ));
                    return;
                }
            }
        }
        debug_assert!(volume_step(f.baked, true, self.dims == f.dims, false) == VOLUME_KEEP);
        if dev.moved_back(&mut self.moves, &[self.volume]) {
            self.filled = false;
        }
        let due = volume_fill_due(self.filled, self.vol_key == f.key);
        if due {
            self.fill = Some(FillPending {
                groups: [groups(f.dims[0], VOLUME_SIDE), groups(f.dims[1], VOLUME_SIDE), groups(f.dims[2], VOLUME_SIDE)],
                key: f.key,
                dims: f.dims,
                live: f.live,
                baked: f.baked,
                cell: f32::from_bits(f.cell_bits),
            });
        }
        out.fill = u8::from(due);
        out.status = status::READY;
    }

    /// Writes every texel over the bindings the shim filled, ahead of the walk that samples them. [`status::IDLE`]
    /// without a volume that asked for it this frame.
    pub fn fill(&mut self, binds: &Bindings<'_>, out: &mut LightGridOut) {
        let Some(p) = self.fill.take() else {
            out.status = status::IDLE;
            return;
        };
        let Some(pipe) = self.progs[SLOT_VOLUME as usize].id() else {
            out.status = status::FAILED;
            return;
        };
        let vol = self.volume;
        let bytes = encoded::record(|e| {
            e.begin_label("light volume");
            e.set_pipeline(pipe);
            e.bind_set(0, binds);
            e.dispatch(p.groups[0], p.groups[1], p.groups[2]);
            e.read_images(&[vol], Access::SampledRead);
            e.end_label();
        });
        let Some(bytes) = bytes else {
            out.status = status::FAILED;
            return;
        };
        self.filled = true;
        self.vol_key = p.key;
        self.fills = self.fills.saturating_add(1);
        if self.said & SAID_VOLUME_LIVE == 0 {
            self.say(
                SAID_VOLUME_LIVE,
                &format!(
                    "AlloyRenderer: the light volume is LIVE -- {} tile light(s) baked into a {}x{}x{} volume at {:.2} m, \
                     {} walked, {} fill(s)",
                    p.baked, p.dims[0], p.dims[1], p.dims[2], p.cell, p.live, self.fills
                ),
            );
        }
        out.status = status::RECORDED;
        out.bytes = bytes as i32;
    }
}

#[cfg(test)]
mod tests;
