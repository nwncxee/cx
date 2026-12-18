//! The bloom chain's targets and its compute form on Vulkan: the level images every bloom path writes (the
//! resolve adds level 0), and, where both bloom stages are the embedded ones, the chain as one `cx_bloom_cs`
//! dispatch per level -- the 13-tap downsample through every level (the Karis average and the soft-knee threshold
//! on the first), then the tent upsample back, adding. The C# side (`managed/Alloy/Pass/PostChainVk.cs`) compiles
//! the stage with the tile and packed-format defines this pass answers, and draws the chain as fragments into the
//! same levels when a content override reached a bloom stage or the compute stage was refused.
//!
//! The sizes are `cx_core::alloy::pass::post` (Verus).

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::post::{MAX_LEVELS, bloom_base_size, bloom_group_for, bloom_groups, bloom_levels, level};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::execute::encode::{Bindings, Encoder};
use cx_vk::types::{
    Filter, ImageBinding, ImageDescFfi, ImageId, ImageKind, ImageUse, MipMode, PipelineId, SAMPLER_UNSET, SamplerDescFfi,
    SamplerId, Wrap,
};

use crate::device::{Made, PassDevice, Program, ProgramKind};
use crate::{encoded, status};

/// The one program slot (the compute chain), the bit it sets in [`BloomOut::need`].
pub const SLOT_CHAIN: u8 = 0;

const LEVELS: usize = MAX_LEVELS as usize;

/// The alias lane level 0 shares (C# `AliasLanes.Weight`); the smaller levels hold no lane.
const LANE_WEIGHT: &str = "lane weight";

/// The levels' labels, so a remake formats nothing.
const LABELS: [&str; LEVELS] = ["vk bloom 0", "vk bloom 1", "vk bloom 2", "vk bloom 3", "vk bloom 4", "vk bloom 5"];

/// The `layout(binding)` of the level a dispatch reads (`uSrc`) and the one it writes (`uDst`).
const TEX_SRC: u32 = 0;
const IMG_DST: u32 = 0;

/// Every way a level is reached: a draw blends into it or a dispatch stores into it, the next level samples it
/// filtered, and level 0 is copied out (the shim settled the format against the same union).
const LEVEL_USE: ImageUse = ImageUse::SAMPLED.union(ImageUse::COLOR_TARGET).union(ImageUse::STORAGE);

/// One frame's bloom inputs (C# mirror `RustAlloyBloomFrame`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct BloomFrame {
    /// The HDR scene the chain reads; null for none.
    pub src: ImageId,
    pub src_w: i32,
    pub src_h: i32,
    pub dst_w: i32,
    pub dst_h: i32,
    /// The device's `maxComputeWorkGroupInvocations`, which picks the tile.
    pub max_invocations: u32,
    /// The levels' [`cx_vk::types::Format`], settled by the shim once per device; `Unknown` for none.
    pub fmt: u8,
    /// `post.halfres`.
    pub half: u8,
    /// The frame is upscaled into the display.
    pub upscaled: u8,
    /// Run the chain as compute (both bloom stages are the embedded ones); 0 makes the levels alone.
    pub compute: u8,
    pub last_try: u8,
    pub _pad: [u8; 3],
    /// `post.threshold` and the knee (already floored by the shim).
    pub thresh: [f32; 2],
    pub exposure: f32,
}

/// What [`BloomState::record`] answers (C# mirror `RustAlloyBloomOut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct BloomOut {
    /// A [`crate::status`] code. [`status::RECORDED`]: the levels are ready; `computed` says whether the chain
    /// was recorded into them.
    pub status: u8,
    /// [`status::NEED_PROGRAMS`]: a bit per slot the shim should load, built with `group`.
    pub need: u8,
    /// The chain ran as compute: splice `bytes`. 0: the shim draws the chain as fragments.
    pub computed: u8,
    /// How many levels there are.
    pub levels: u8,
    pub bytes: i32,
    pub binds: i32,
    /// The tile the compute stage is (to be) built with (`CX_BLOOM_GROUP`).
    pub group: i32,
    /// The chain's base, which level 0 halves: the first downsample's texel is one of it.
    pub base: [i32; 2],
    pub level: [ImageId; LEVELS],
    /// Each level's width and height.
    pub size: [[i32; 2]; LEVELS],
}

/// `cx_bloom_cs`'s push block, member for member.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
struct Push {
    texel: [f32; 2],
    thresh: [f32; 2],
    exposure: f32,
    first: i32,
    up: i32,
}

/// The pass's device objects, replaced whole with the device.
pub struct BloomState {
    /// [`PassDevice::key`] of the device the ids below live on; 0 = none.
    key: usize,
    prog: Program,
    /// The tile and format the program was asked for: a frame wanting another rebuilds it.
    asked: (i32, u8),
    levels: [ImageId; LEVELS],
    n: usize,
    w: i32,
    h: i32,
    fmt: u8,
    linear: SamplerId,
    linear_refused: bool,
    /// The base and format a create was refused at for good: not asked again until they or the programs change.
    refused_at: (i32, i32, u8),
}

impl BloomState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            prog: Program::Wanted,
            asked: (0, 0),
            levels: [ImageId(0); LEVELS],
            n: 0,
            w: 0,
            h: 0,
            fmt: 0,
            linear: SamplerId(0),
            linear_refused: false,
            refused_at: (0, 0, 0),
        }
    }

    /// A different device: the ids held belong to the old one, so start over without destroying them.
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

    /// Loads the slot from the shim's SPIR-V. A refusal leaves the chain to the fragment draws, said once.
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8], last: bool) -> u8 {
        self.adopt(dev.key());
        if slot != SLOT_CHAIN {
            return status::BAD_SLOT;
        }
        let code = crate::device::load_program(dev, &mut self.prog, ProgramKind::Compute, a, b, "bloom compute");
        if code == 0 {
            return 0;
        }
        if !last {
            self.prog = Program::Wanted;
            return code;
        }
        global_always("PostChainVk: the compute bloom was REFUSED (logged above) -- the bloom draws as fragments");
        code
    }

    /// Drops the pipeline (a shader reload) and lifts a refusal, keeping the levels.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        self.prog.drop_on(dev);
        self.refused_at = (0, 0, 0);
    }

    fn drop_levels(&mut self, dev: &impl PassDevice) {
        for l in &mut self.levels {
            dev.drop_image(*l);
            *l = ImageId::NULL;
        }
        self.n = 0;
    }

    /// The sampler the chain reads a level through, and the levels for a `w` x `h` base in `fmt`.
    fn ensure(&mut self, dev: &impl PassDevice, w: i32, h: i32, fmt: u8, last_try: bool) -> Result<(), Made> {
        if self.linear.is_null() && !self.linear_refused {
            let d = SamplerDescFfi {
                min: Filter::Linear as u8,
                mag: Filter::Linear as u8,
                mip: MipMode::Nearest as u8,
                wrap: Wrap::Clamp as u8,
                compare: SAMPLER_UNSET,
                wrap_t: SAMPLER_UNSET,
                aniso: 1.0,
                ..SamplerDescFfi::default()
            };
            match dev.sampler(&d) {
                Ok(s) => self.linear = s,
                Err(_) => {
                    self.linear_refused = true;
                    global_always("PostChainVk: the compute bloom's sampler was REFUSED -- the bloom draws as fragments");
                }
            }
        }
        if self.n > 0 && (self.w, self.h, self.fmt) == (w, h, fmt) {
            return Ok(());
        }
        self.drop_levels(dev);
        let n = bloom_levels(w, h) as usize;
        for i in 0..n {
            let usage = if i == 0 { LEVEL_USE.union(ImageUse::COPY_SRC) } else { LEVEL_USE };
            let d = ImageDescFfi {
                kind: ImageKind::Tex2D as u8,
                fmt,
                usage: usage.bits(),
                w: level(w, i as i32),
                h: level(h, i as i32),
                d: 1,
                mips: 1,
                layers: 1,
                samples: 1,
            };
            match dev.image(&d, LABELS[i], if i == 0 { LANE_WEIGHT } else { "" }, last_try) {
                Ok(id) => self.levels[i] = id,
                Err(r) => {
                    // A half chain is never kept.
                    self.drop_levels(dev);
                    return Err(Made::of(r, last_try));
                }
            }
        }
        (self.n, self.w, self.h, self.fmt) = (n, w, h, fmt);
        Ok(())
    }

    /// The levels for this frame, and the chain recorded into them as compute when the shim asks for it and the
    /// stage built. A level refused for good answers [`status::FAILED`]: the frame resolves without bloom.
    pub fn record(&mut self, dev: &impl PassDevice, f: &BloomFrame, out: &mut BloomOut) {
        *out = BloomOut::default();
        self.adopt(dev.key());
        let (w, h) = bloom_base_size(f.src_w, f.src_h, f.dst_w, f.dst_h, f.half != 0, f.upscaled != 0);
        if f.fmt == 0 || f.src.is_null() || w <= 0 || h <= 0 {
            out.status = status::IDLE;
            return;
        }
        if self.refused_at == (w, h, f.fmt) {
            out.status = status::FAILED;
            return;
        }
        match self.ensure(dev, w, h, f.fmt, f.last_try != 0) {
            Ok(()) => {}
            Err(Made::Room) => {
                out.status = status::NEED_ROOM;
                return;
            }
            Err(Made::Refused) => {
                self.refused_at = (w, h, f.fmt);
                global_always(&format!(
                    "PostChainVk: a {w}x{h} bloom level was REFUSED (logged above) -- the frame resolves without bloom \
                     at this size"
                ));
                out.status = status::FAILED;
                return;
            }
        }
        out.levels = self.n as u8;
        out.base = [w, h];
        for i in 0..self.n {
            out.level[i] = self.levels[i];
            out.size[i] = [level(w, i as i32), level(h, i as i32)];
        }
        let group = bloom_group_for(f.max_invocations);
        out.group = group;
        out.status = status::RECORDED;
        if f.compute == 0 || self.linear.is_null() {
            return;
        }
        if self.asked != (group, f.fmt) && self.prog != Program::Wanted {
            self.prog.drop_on(dev);
        }
        if self.prog == Program::Wanted {
            self.asked = (group, f.fmt);
            out.status = status::NEED_PROGRAMS;
            out.need = 1 << SLOT_CHAIN;
            return;
        }
        let Some(pipe) = self.prog.id() else { return };
        let mut binds = 0;
        let Some(bytes) = encoded::record(|e| binds = encode(e, pipe, self.linear, f, &self.levels[..self.n], w, h, group))
        else {
            out.status = status::FAILED;
            return;
        };
        (out.computed, out.bytes, out.binds) = (1, bytes as i32, binds);
    }
}

/// The chain as dispatches: down from `f.src` through every level, then up, adding. Returns the sets bound.
#[allow(clippy::too_many_arguments)]
pub fn encode(e: &mut Encoder, pipe: PipelineId, linear: SamplerId, f: &BloomFrame, levels: &[ImageId], w: i32, h: i32, group: i32) -> i32 {
    e.set_pipeline(pipe);
    let mut p = Push { thresh: f.thresh, exposure: f.exposure, ..Push::default() };
    let n = levels.len();
    for i in 0..n {
        let (sw, sh) = if i == 0 { (w, h) } else { (level(w, i as i32 - 1), level(h, i as i32 - 1)) };
        p.texel = [1.0 / sw as f32, 1.0 / sh as f32];
        p.first = i32::from(i == 0);
        let src = if i == 0 { f.src } else { levels[i - 1] };
        dispatch(e, &p, linear, src, levels[i], level(w, i as i32), level(h, i as i32), group);
    }
    p.first = 0;
    p.up = 1;
    for i in (1..n).rev() {
        p.texel = [1.0 / level(w, i as i32) as f32, 1.0 / level(h, i as i32) as f32];
        dispatch(e, &p, linear, levels[i], levels[i - 1], level(w, i as i32 - 1), level(h, i as i32 - 1), group);
    }
    (2 * n - 1) as i32
}

#[allow(clippy::too_many_arguments)]
fn dispatch(e: &mut Encoder, p: &Push, linear: SamplerId, src: ImageId, dst: ImageId, w: i32, h: i32, group: i32) {
    let sampled = [ImageBinding { slot: TEX_SRC, image: src, sampler: linear, mip: 0 }];
    let storage = [ImageBinding { slot: IMG_DST, image: dst, ..ImageBinding::default() }];
    e.bind_set(0, &Bindings { sampled: &sampled, storage_images: &storage, ..Bindings::default() });
    e.push_constants(0, bytemuck::bytes_of(p));
    e.dispatch(bloom_groups(w, group), bloom_groups(h, group), 1);
}

pub static BLOOM: SpinMutex<BloomState> = SpinMutex::new(BloomState::fresh(0));

#[cfg(test)]
mod tests;
