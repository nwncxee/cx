//! The sky-visibility bake on Vulkan (`PassId.SkyMap`): the overhead depth view the caster flush rendered becomes,
//! in one compute dispatch, the 1024^2 Rg16F map the lit stage reads as `uSkyMap` -- the column's top surface and
//! the share of the sky it sees. Once per area, and again when the static set changes. The C# side
//! (`managed/Alloy/AlloyRenderer.VkSkyView.cs`) translates and compiles `cx_skybake` (its `.shd` override, then
//! the embedded stage), reflects its loose block into a [`SkyLayout`], hands both to [`SkyViewState::load_program`],
//! and splices what [`SkyViewState::record`] encodes after the shadow flush.
//!
//! Decisions that are integers live in `cx_core::alloy::pass::sky_view` (Verus); this file owns the map, the
//! block buffer, the pipeline and the recording.

use cx_core::alloy::pass::sky_view::{BLOCK_CAP, MAP_SIZE, block_fits, groups, member_fits};
use cx_core::graphics::vk::glsl::types::{
    BIND_SAMPLED, BIND_STORAGE_IMAGE, BIND_UNIFORM_BLOCK, GLSL_LOOSE_BINDING as LOOSE,
};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::error::Refusal;
use cx_vk::execute::encode::Bindings;
use cx_vk::types::{
    Access, BufferBinding, BufferDescFfi, BufferId, BufferUse, Format, ImageBinding, ImageDescFfi, ImageId, ImageKind,
    ImageUse, MemoryKind,
};

use bytemuck::{Pod, Zeroable};

use crate::device::{Made, PassDevice, Program, ProgramKind};
use crate::programs::dispatch::{Offer, note};
use crate::{encoded, status};

/// The one program slot, and the bit it sets in [`SkyOut::need`].
pub const SLOT_BAKE: u8 = 0;
const LABEL: &str = "vk sky bake";
const BLOCK: usize = BLOCK_CAP as usize;

/// Where the stage the shim compiled declares what the bake binds and fills (C# mirror `RustAlloySkyLayout`):
/// the loose block's size and its three members' byte offsets (-1 = not declared), and the set-0 bindings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct SkyLayout {
    /// The loose block's bytes, rounded to 16; 0 = none.
    pub block_bytes: i32,
    /// `uSize` (ivec2), `uSkyZ` (vec2), `uSkyFit` (vec2).
    pub at_size: i32,
    pub at_z: i32,
    pub at_fit: i32,
    /// The loose block's binding (C# `UboSlots.Loose`), -1 when the stage declares none.
    pub loose_slot: i32,
    /// Every other uniform block of set 0: bound to the frame's zero buffer, as the C# bake did.
    pub zero_n: i32,
    pub zero_slots: [u32; 4],
    /// The sampled images of set 0: each takes the overhead depth.
    pub sampled_n: i32,
    pub sampled_slots: [u32; 2],
    /// The storage image of set 0, the map.
    pub storage_n: i32,
    pub storage_slot: u32,
}

impl SkyLayout {
    /// What `o`'s stage declares. The counts run past what the arrays hold, so a stage it cannot bind whole is refused.
    pub fn of(o: &Offer) -> Self {
        let at = |name| o.layout.offset(o.declares, name);
        let mut l = Self {
            block_bytes: o.layout.bytes,
            at_size: at("uSize"),
            at_z: at("uSkyZ"),
            at_fit: at("uSkyFit"),
            loose_slot: -1,
            ..Self::default()
        };
        for d in o.declares.opaques.iter().filter(|d| d.set == 0) {
            match d.kind {
                BIND_UNIFORM_BLOCK if d.binding == LOOSE => l.loose_slot = LOOSE as i32,
                BIND_UNIFORM_BLOCK => note(&mut l.zero_slots, &mut l.zero_n, d.binding),
                BIND_SAMPLED => note(&mut l.sampled_slots, &mut l.sampled_n, d.binding),
                BIND_STORAGE_IMAGE => {
                    l.storage_slot = d.binding;
                    l.storage_n += 1;
                }
                _ => {}
            }
        }
        l
    }

    /// Can the pass fill and bind it: the counts within the arrays, a block it can upload, and each declared
    /// member whole inside it.
    pub fn usable(&self) -> bool {
        let b = self.block_bytes;
        let member = |at: i32| at < 0 || member_fits(at, 8, b);
        (0..=4).contains(&self.zero_n)
            && (0..=2).contains(&self.sampled_n)
            && (0..=1).contains(&self.storage_n)
            && block_fits(b)
            && (self.loose_slot < 0 || b > 0)
            && member(self.at_size)
            && member(self.at_z)
            && member(self.at_fit)
    }
}

/// One bake's inputs (C# mirror `RustAlloySkyFrame`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct SkyFrame {
    /// The overhead view's depth array, which the flush before this bake rendered.
    pub depth: ImageId,
    /// The colour frame's zero uniform buffer, for a stage's other blocks.
    pub zero_ubo: BufferId,
    /// The fit (C# `SkyFit`): world z at device depth 0, metres of z per unit of depth, texture units a metre.
    pub z_at0: f32,
    pub z_per_depth: f32,
    pub uv_per_metre: f32,
    /// The sweep's reach in metres (C# `SkyMath.RangeM`).
    pub range_m: f32,
    /// The shim's last try after evicting.
    pub last_try: u8,
    pub _pad: [u8; 3],
}

/// What a record answers (C# mirror `RustAlloySkyOut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct SkyOut {
    /// A [`crate::status`] code.
    pub status: u8,
    /// [`status::NEED_PROGRAMS`]: `1 << SLOT_BAKE`.
    pub need: u8,
    pub _pad: [u8; 2],
    /// [`status::RECORDED`]: the bytes pending for `cxrs_alloy_take`.
    pub bytes: i32,
    pub binds: i32,
}

/// A map's validity and the move-backs it last saw: a map moved back to device memory holds nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MapTrack {
    pub seen: i32,
    pub valid: bool,
}

impl MapTrack {
    /// True (and the map no longer valid) when `map` moved back since the last follow: the overhead view is owed
    /// again, which the shim tells the caster pass.
    pub fn follow(&mut self, dev: &impl PassDevice, map: ImageId) -> bool {
        if map.is_null() || !dev.moved_back(&mut self.seen, &[map]) {
            return false;
        }
        self.valid = false;
        true
    }
}

/// Everything the bake holds on one device; replaced whole when the device is.
pub struct SkyViewState {
    key: usize,
    prog: Program,
    layout: SkyLayout,
    ubo: BufferId,
    map: ImageId,
    track: MapTrack,
    failed: bool,
    live: bool,
}

impl SkyViewState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            prog: Program::Wanted,
            layout: SkyLayout {
                block_bytes: 0,
                at_size: -1,
                at_z: -1,
                at_fit: -1,
                loose_slot: -1,
                zero_n: 0,
                zero_slots: [0; 4],
                sampled_n: 0,
                sampled_slots: [0; 2],
                storage_n: 0,
                storage_slot: 0,
            },
            ubo: BufferId(0),
            map: ImageId(0),
            track: MapTrack { seen: 0, valid: false },
            failed: false,
            live: false,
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
            *self = Self::fresh(0);
        }
    }

    /// Loads the bake from the shim's SPIR-V and the layout it reflected. `last`: the shim has no other text to try
    /// (an override that failed falls back to the embedded stage first), so a refusal stands the bake down, said.
    pub fn load_program(&mut self, dev: &impl PassDevice, spirv: &[u8], layout: &SkyLayout, last: bool) -> u8 {
        self.adopt(dev.key());
        let code = if layout.usable() {
            crate::device::load_program(dev, &mut self.prog, ProgramKind::Compute, spirv, &[], LABEL)
        } else {
            self.prog.drop_on(dev);
            self.prog = Program::Refused;
            global_always(&alloc::format!(
                "AlloyRenderer: {LABEL} declares a loose block of {} bytes or bindings the bake cannot fill",
                layout.block_bytes
            ));
            Refusal::BadArg.code()
        };
        if code == 0 {
            self.layout = *layout;
            return 0;
        }
        if !last {
            self.prog = Program::Wanted;
            return code;
        }
        self.failed = true;
        global_always(
            "AlloyRenderer: the Vulkan sky-visibility bake was REFUSED (logged above) -- the area ambient reaches \
             everywhere on Vulkan until a shader reload",
        );
        code
    }

    /// Drops the pipeline (a shader reload) and lifts a stand-down, keeping the map and its bake.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        self.prog.drop_on(dev);
        self.failed = false;
    }

    /// The block buffer and the map, made once per device.
    fn ensure(&mut self, dev: &impl PassDevice, last_try: bool) -> Result<(), Made> {
        if self.ubo.is_null() {
            let d = BufferDescFfi {
                bytes: BLOCK as i64,
                usage: BufferUse::UNIFORM.bits(),
                memory: MemoryKind::Upload as u8,
                ..BufferDescFfi::default()
            };
            self.ubo = dev.buffer(&d, "vk sky bake block", last_try).map_err(|r| Made::of(r, last_try))?;
        }
        if self.map.is_null() {
            let d = ImageDescFfi {
                kind: ImageKind::Tex2D as u8,
                fmt: Format::Rg16F as u8,
                usage: (ImageUse::SAMPLED | ImageUse::STORAGE).bits(),
                w: MAP_SIZE,
                h: MAP_SIZE,
                d: 1,
                mips: 1,
                layers: 1,
                samples: 1,
            };
            self.map = dev.image(&d, "vk sky map", "", last_try).map_err(|r| Made::of(r, last_try))?;
            self.track = MapTrack::default();
        }
        Ok(())
    }

    /// The bake off `f.depth`, recorded into the shared encoder for the shim to splice in after the flush that
    /// rendered it. The map stops being valid as the record starts: a bake that does not land leaves none.
    pub fn record(&mut self, dev: &impl PassDevice, f: &SkyFrame, out: &mut SkyOut) {
        *out = SkyOut::default();
        self.adopt(dev.key());
        self.track.valid = false;
        if self.failed {
            out.status = status::FAILED;
            return;
        }
        if f.depth.is_null() {
            out.status = status::IDLE;
            return;
        }
        let prog = match self.prog {
            Program::Wanted => {
                out.status = status::NEED_PROGRAMS;
                out.need = 1 << SLOT_BAKE;
                return;
            }
            Program::Refused => {
                out.status = status::FAILED;
                return;
            }
            Program::Ready(p) => p,
        };
        let last_try = f.last_try != 0;
        match self.ensure(dev, last_try) {
            Ok(()) => {}
            Err(Made::Room) => {
                out.status = status::NEED_ROOM;
                return;
            }
            Err(Made::Refused) => {
                self.failed = true;
                global_always(
                    "AlloyRenderer: the Vulkan sky-visibility map or its block was REFUSED (logged above) -- the area \
                     ambient reaches everywhere on Vulkan until a shader reload",
                );
                out.status = status::FAILED;
                return;
            }
        }
        let l = self.layout;
        let mut block = [0u8; BLOCK];
        put(&mut block, l.at_size, [MAP_SIZE.to_ne_bytes(), MAP_SIZE.to_ne_bytes()]);
        put(&mut block, l.at_z, [f.z_at0.to_ne_bytes(), f.z_per_depth.to_ne_bytes()]);
        put(&mut block, l.at_fit, [f.uv_per_metre.to_ne_bytes(), f.range_m.to_ne_bytes()]);
        let n = l.block_bytes as usize;
        let mut uniforms = [BufferBinding::default(); 5];
        let mut nu = 0;
        if l.loose_slot >= 0 {
            uniforms[0] = BufferBinding { slot: l.loose_slot as u32, buffer: self.ubo, offset: 0, bytes: n as i64 };
            nu = 1;
        }
        for &slot in &l.zero_slots[..l.zero_n as usize] {
            uniforms[nu] = BufferBinding { slot, buffer: f.zero_ubo, offset: 0, bytes: 0 };
            nu += 1;
        }
        let mut sampled = [ImageBinding::default(); 2];
        for (b, &slot) in sampled.iter_mut().zip(&l.sampled_slots[..l.sampled_n as usize]) {
            // a null sampler is the executor's nearest: the stage texelFetches a stored height
            *b = ImageBinding { slot, image: f.depth, ..ImageBinding::default() };
        }
        let storage = [ImageBinding { slot: l.storage_slot, image: self.map, ..ImageBinding::default() }];
        let g = groups(MAP_SIZE);
        let (ubo, map) = (self.ubo, self.map);
        let bytes = encoded::record(|e| {
            if n > 0 {
                e.update_buffer(ubo, 0, &block[..n]);
            }
            e.set_pipeline(prog);
            e.bind_set(
                0,
                &Bindings {
                    uniforms: &uniforms[..nu],
                    sampled: &sampled[..l.sampled_n as usize],
                    storage_images: &storage[..l.storage_n as usize],
                    ..Bindings::default()
                },
            );
            e.dispatch(g, g, 1);
            e.read_images(&[map], Access::SampledRead);
        });
        let Some(bytes) = bytes else {
            out.status = status::FAILED;
            return;
        };
        self.track.valid = true;
        if !self.live {
            self.live = true;
            global_always(
                "AlloyRenderer: the Vulkan sky-visibility bake is LIVE -- 1024^2 off the overhead view, read by the lit \
                 stage as the area ambient's scale",
            );
        }
        out.status = status::RECORDED;
        out.bytes = bytes as i32;
        out.binds = 1;
    }

    /// The baked map, or null until a bake landed for the area being drawn.
    pub fn map(&self) -> ImageId {
        if self.track.valid { self.map } else { ImageId::NULL }
    }

    /// The map describes an area that has gone; the next exterior frame bakes again.
    pub fn revoke(&mut self) {
        self.track.valid = false;
    }

    /// The map's move-back follow on `dev`: true when it lost its contents, which the shim answers by owing the
    /// overhead view again.
    pub fn follow(&mut self, dev: &impl PassDevice) -> bool {
        self.key == dev.key() && self.track.follow(dev, self.map)
    }

    pub fn failed(&self) -> bool {
        self.failed
    }
}

/// Two words at `at` in the block, when the stage declares the member (`SkyLayout::usable` held it inside).
fn put(block: &mut [u8; BLOCK], at: i32, words: [[u8; 4]; 2]) {
    if at < 0 {
        return;
    }
    let at = at as usize;
    block[at..at + 4].copy_from_slice(&words[0]);
    block[at + 4..at + 8].copy_from_slice(&words[1]);
}

/// The lifetime owner: one sky bake per process, keyed by device.
pub static SKY_VIEW: SpinMutex<SkyViewState> = SpinMutex::new(SkyViewState::fresh(0));

#[cfg(test)]
mod tests;
