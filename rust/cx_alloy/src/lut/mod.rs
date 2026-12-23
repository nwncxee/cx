//! The 3D colour LUT on Vulkan (C# `LutPass`): the decoded cubes, the volumes the device holds for them, and the
//! crossfade between the cube the area wants and the one it is leaving. The shim picks the cube (the policy, the
//! `cx_lut` table, the knobs; `LutPass.Tick`), reads its asset and hands it to [`LutState::load`] once, which decodes
//! it (`cx_core::alloy::pass::lut`) and answers an id; each frame one [`LutState::prepare`] with that id answers the
//! resolve's two volumes and their scale, bias and weight, uploading a cube the device does not hold yet.
//!
//! One cube is not an asset: [`EDIT`], the look the player is building in photo mode, whose texels
//! [`LutState::edit`] replaces in place as a slider moves, written over the volume it already has.
//!
//! Two lanes keep their own volumes and fade: [`LANE_LIVE`], the frame's, and [`LANE_CHECK`], the GPU golden's, so a
//! check never disturbs what the player sees.

use alloc::format;
use alloc::vec::Vec;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::lighting::{LUT_RESREF_MAX_LEN, LutFadeStatePod, lut_step_fade};
use cx_core::alloy::pass::lut::{GPU_CACHE, LutDecodeOut, gpu_pick, lut_decode};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::types::{Format, ImageDescFfi, ImageId, ImageKind, ImageUse};

use crate::device::{Made, PassDevice};
use crate::status;

/// The frame's lane.
pub const LANE_LIVE: u8 = 0;
/// The GPU golden's lane.
pub const LANE_CHECK: u8 = 1;
const LANES: usize = 2;

/// What [`LutFrame::want`] names the cube being edited by; no loaded cube ever has it.
pub const EDIT: u32 = u32::MAX;

/// Decoded cubes kept at most (the shim's own cache, `LutPass.MaxCpuCache`, drops its evictions sooner).
pub const MAX_CUBES: usize = 32;

/// What [`LutState::load`] answers (C# mirror `RustAlloyLutLoadOut`, 52 bytes): the decode, and on success the id
/// [`LutFrame::want`] names the cube by (never 0, never reused).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct LutLoadOut {
    pub decode: LutDecodeOut,
    pub id: u32,
}

/// One frame's (or one check's) terms (C# mirror `RustAlloyLutFrame`, 32 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct LutFrame {
    /// The seconds clock the fade runs on.
    pub now: f64,
    /// The cube wanted, as [`LutState::load`] named it; 0 for none.
    pub want: u32,
    pub strength: f32,
    /// The crossfade's length in seconds; 0 snaps.
    pub fade: f32,
    /// The shim's content generation: a new one drops the volumes and the fade.
    pub content_gen: i32,
    /// [`LANE_LIVE`] or [`LANE_CHECK`].
    pub lane: u8,
    pub last_try: u8,
    pub _pad: [u8; 6],
}

/// What [`LutState::prepare`] answers (C# mirror `RustAlloyLutOut`, 76 bytes): [`status::READY`] with the volumes
/// to bind, [`status::IDLE`] for no LUT this frame, [`status::NEED_ROOM`] (make room and ask again) or
/// [`status::BAD_SLOT`] for an unknown lane. A null volume weighs 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct LutOut {
    pub status: u8,
    pub _pad: [u8; 3],
    pub cur: ImageId,
    pub prev: ImageId,
    /// The cube's sampling scale, and its weight in `w`.
    pub cur_scale_w: [f32; 4],
    pub cur_bias: [f32; 4],
    pub prev_scale_w: [f32; 4],
    pub prev_bias: [f32; 4],
}

/// One decoded cube.
struct Cube {
    id: u32,
    size: i32,
    scale: [f32; 3],
    bias: [f32; 3],
    name: [u8; LUT_RESREF_MAX_LEN],
    name_len: u8,
    texels: Vec<u8>,
    /// The device key that refused its volume for good: not asked again there.
    refused_on: usize,
}

impl Cube {
    fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..usize::from(self.name_len)]).unwrap_or("?")
    }
}

/// One lane's volumes and fade on the device.
#[derive(Clone, Copy)]
struct Lane {
    ids: [u32; GPU_CACHE],
    ages: [u32; GPU_CACHE],
    imgs: [ImageId; GPU_CACHE],
    /// Each volume's cube's scale and bias, which serve on after the cube is dropped.
    terms: [([f32; 3], [f32; 3]); GPU_CACHE],
    tick: u32,
    /// Which [`LutState::edit`] the edited cube's volume holds.
    edit_rev: u32,
    moves: i32,
    content_gen: i32,
    fade: LutFadeStatePod,
}

impl Lane {
    const FRESH: Self = Self {
        ids: [0; GPU_CACHE],
        ages: [0; GPU_CACHE],
        imgs: [ImageId::NULL; GPU_CACHE],
        terms: [([0.0; 3], [0.0; 3]); GPU_CACHE],
        tick: 0,
        edit_rev: 0,
        moves: 0,
        content_gen: 0,
        fade: LutFadeStatePod {
            cur_id: 0,
            prev_id: 0,
            last_want_id: 0,
            last_sec: 0.0,
            cur_start_w: 0.0,
            cur_target_w: 0.0,
            prev_start_w: 0.0,
            last_want_strength: 0.0,
            elapsed: 0.0,
            duration: 0.0,
            has_target: 0,
            has_time: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
            _pad4: 0,
            _pad5: 0,
        },
    };

    fn drop_on(&mut self, dev: &impl PassDevice) {
        for img in &self.imgs {
            dev.drop_image(*img);
        }
        *self = Self { content_gen: self.content_gen, ..Self::FRESH };
    }

    fn drop_slot(&mut self, dev: &impl PassDevice, s: usize) {
        dev.drop_image(self.imgs[s]);
        (self.ids[s], self.ages[s], self.imgs[s]) = (0, 0, ImageId::NULL);
        self.terms[s] = ([0.0; 3], [0.0; 3]);
    }
}

/// The cubes, and each lane's volumes on one device.
pub struct LutState {
    key: usize,
    cubes: Vec<Cube>,
    /// The cube being edited, which outlives the content, and how often it was replaced.
    edit: Option<Cube>,
    edit_rev: u32,
    /// A refusal of it was logged: it is asked for again at every change.
    edit_said: bool,
    next_id: u32,
    lanes: [Lane; LANES],
}

pub static LUT: SpinMutex<LutState> = SpinMutex::new(LutState::fresh(0));

impl LutState {
    pub const fn fresh(key: usize) -> Self {
        Self { key, cubes: Vec::new(), edit: None, edit_rev: 0, edit_said: false, next_id: 0, lanes: [Lane::FRESH; LANES] }
    }

    /// A different device: the volumes belong to the old one, so start over without destroying them. The cubes are
    /// the content's and stay.
    fn adopt(&mut self, key: usize) {
        if self.key != key {
            self.key = key;
            self.lanes = [Lane::FRESH; LANES];
        }
    }

    /// The device was destroyed: nothing held on it is valid, and a later device may reuse its address.
    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            self.adopt(0);
        }
    }

    /// Decodes one asset (cold, the game thread) into a cube [`LutFrame::want`] can name. Decode outside the lock with
    /// [`decode`], then call this with what it made.
    pub fn insert(&mut self, name: &[u8], d: &LutDecodeOut, texels: Vec<u8>) -> u32 {
        if d.err != 0 {
            return 0;
        }
        if self.cubes.len() >= MAX_CUBES {
            self.cubes.remove(0);
        }
        self.next_id = if self.next_id + 1 >= EDIT { 1 } else { self.next_id + 1 };
        let mut c = Cube {
            id: self.next_id,
            size: d.size,
            scale: d.scale,
            bias: d.bias,
            name: [0; LUT_RESREF_MAX_LEN],
            name_len: 0,
            texels,
            refused_on: 0,
        };
        let n = name.len().min(LUT_RESREF_MAX_LEN);
        c.name[..n].copy_from_slice(&name[..n]);
        c.name_len = n as u8;
        self.cubes.push(c);
        self.next_id
    }

    /// Makes `texels` the cube [`EDIT`] names, and leaves the ones it replaces in their place for the next bake to fill.
    /// A frame that has it bound shows the change without a fade.
    pub fn edit(&mut self, d: &LutDecodeOut, texels: &mut Vec<u8>) {
        if d.err != 0 {
            return;
        }
        const NAME: &[u8] = b"photo mode";
        let c = self.edit.get_or_insert_with(|| {
            let mut name = [0; LUT_RESREF_MAX_LEN];
            name[..NAME.len()].copy_from_slice(NAME);
            let texels = Vec::new();
            Cube { id: EDIT, size: 0, scale: [0.0; 3], bias: [0.0; 3], name, name_len: NAME.len() as u8, texels, refused_on: 0 }
        });
        (c.size, c.scale, c.bias, c.refused_on) = (d.size, d.scale, d.bias, 0);
        core::mem::swap(&mut c.texels, texels);
        self.edit_rev = self.edit_rev.wrapping_add(1);
    }

    fn cube(&self, id: u32) -> Option<&Cube> {
        if id == EDIT { self.edit.as_ref() } else { self.cubes.iter().find(|c| c.id == id) }
    }

    /// Forgets cube `id` (the shim's cache dropped it); a volume made of it serves on until evicted.
    pub fn drop_cube(&mut self, id: u32) {
        self.cubes.retain(|c| c.id != id);
    }

    /// Forgets every cube (the content changed).
    pub fn clear(&mut self) {
        self.cubes.clear();
    }

    /// Destroys a lane's volumes on `dev` and starts its fade over.
    pub fn release(&mut self, dev: &impl PassDevice, lane: u8) {
        if self.key != dev.key() {
            return;
        }
        if let Some(l) = self.lanes.get_mut(usize::from(lane)) {
            l.drop_on(dev);
        }
    }

    /// Destroys what every lane made on `dev`, and forgets the device.
    pub fn drop_on(&mut self, dev: &impl PassDevice) {
        if self.key == dev.key() {
            for l in &mut self.lanes {
                l.drop_on(dev);
            }
        }
        self.adopt(0);
    }

    /// This frame's volumes: steps the fade, makes and uploads a volume for a cube the lane does not hold yet (each
    /// at most once per device: a refusal for good is said once and weighs 0 after), and remakes the contents of
    /// volumes that moved back to device memory. Steady frames allocate nothing.
    pub fn prepare(&mut self, dev: &impl PassDevice, f: &LutFrame, out: &mut LutOut) {
        self.adopt(dev.key());
        *out = LutOut { status: status::IDLE, ..LutOut::default() };
        let Some(mut lane) = self.lanes.get(usize::from(f.lane)).copied() else {
            out.status = status::BAD_SLOT;
            return;
        };
        if lane.content_gen != f.content_gen {
            lane.drop_on(dev);
            lane.content_gen = f.content_gen;
        }
        if lane.ids.iter().any(|&id| id != 0) && dev.moved_back(&mut lane.moves, &lane.imgs) {
            self.refill(dev, &mut lane);
        }
        // the fade steps on a copy, kept only once the volumes are there: a round that asks for room steps it again
        let mut fade = lane.fade;
        let step = lut_step_fade(&mut fade, u64::from(f.want), f.strength, f.fade, f.now);
        let last_try = f.last_try != 0;
        let mut ends = [(ImageId::NULL, [0.0f32; 3], [0.0f32; 3]); 2];
        for (end, id) in ends.iter_mut().zip([step.cur_id, step.prev_id]) {
            if id == 0 {
                continue;
            }
            match self.ensure(dev, &mut lane, id as u32, last_try) {
                Ok(v) => *end = v,
                Err(()) => {
                    // keep what this round made, but not the step: the next round finds the volumes and steps it
                    self.lanes[usize::from(f.lane)] = lane;
                    out.status = status::NEED_ROOM;
                    return;
                }
            }
        }
        lane.fade = fade;
        self.lanes[usize::from(f.lane)] = lane;
        let [(cur, cs, cb), (prev, ps, pb)] = ends;
        let cur_w = if cur.is_null() { 0.0 } else { step.cur_w };
        let prev_w = if prev.is_null() { 0.0 } else { step.prev_w };
        if cur_w > 0.0 {
            (out.cur, out.cur_scale_w, out.cur_bias) = (cur, [cs[0], cs[1], cs[2], cur_w], [cb[0], cb[1], cb[2], 0.0]);
        }
        if prev_w > 0.0 {
            (out.prev, out.prev_scale_w, out.prev_bias) = (prev, [ps[0], ps[1], ps[2], prev_w], [pb[0], pb[1], pb[2], 0.0]);
        }
        if cur_w > 0.0 || prev_w > 0.0 {
            out.status = status::READY;
        }
    }

    /// Cube `id`'s volume on the lane and its scale and bias, made and uploaded on a miss; a null volume for a cube
    /// neither held nor known, or refused for good; `Err` asks for room.
    fn ensure(&mut self, dev: &impl PassDevice, lane: &mut Lane, id: u32, last_try: bool) -> Result<(ImageId, [f32; 3], [f32; 3]), ()> {
        const NONE: (ImageId, [f32; 3], [f32; 3]) = (ImageId::NULL, [0.0; 3], [0.0; 3]);
        lane.tick = lane.tick.wrapping_add(1);
        let (slot, mut hit) = gpu_pick(&lane.ids, &lane.ages, id);
        if hit && id == EDIT && lane.edit_rev != self.edit_rev {
            // the cube changed since its volume was written: write it again, or make another where it cannot be
            let same = self.edit.as_ref().filter(|c| (c.scale, c.bias) == lane.terms[slot]);
            hit = same.is_some_and(|c| dev.upload(lane.imgs[slot], &c.texels));
            lane.edit_rev = self.edit_rev;
            if !hit {
                lane.drop_slot(dev, slot);
            }
        }
        if hit {
            lane.ages[slot] = lane.tick;
            let (scale, bias) = lane.terms[slot];
            return Ok((lane.imgs[slot], scale, bias));
        }
        let key = self.key;
        let found = if id == EDIT { self.edit.as_mut() } else { self.cubes.iter_mut().find(|c| c.id == id) };
        let Some(c) = found else {
            return Ok(NONE);
        };
        if c.refused_on == key {
            return Ok(NONE);
        }
        // a drag asks for the edited cube again at every change: one line says it all
        let said = &mut self.edit_said;
        let mut refused = |line: &str| {
            if id != EDIT || !core::mem::replace(said, true) {
                global_always(line);
            }
        };
        let n = c.size;
        let d = ImageDescFfi {
            kind: ImageKind::Tex3D as u8,
            fmt: Format::Rgba16F as u8,
            usage: (ImageUse::SAMPLED | ImageUse::COPY_DST).bits(),
            w: n,
            h: n,
            d: n,
            mips: 1,
            layers: 1,
            samples: 1,
        };
        let img = match dev.image(&d, &format!("vk lut {}", c.name()), "", last_try) {
            Ok(img) => img,
            Err(r) => {
                if Made::of(r, last_try) == Made::Room {
                    return Err(());
                }
                refused(&format!("LutPass: Vulkan refused {n}x{n}x{n} 3D LUT image for '{}'", c.name()));
                c.refused_on = key;
                return Ok(NONE);
            }
        };
        if !dev.upload(img, &c.texels) {
            refused(&format!("LutPass: Vulkan refused upload of {n}x{n}x{n} 3D LUT '{}'", c.name()));
            dev.drop_image(img);
            c.refused_on = key;
            return Ok(NONE);
        }
        dev.drop_image(lane.imgs[slot]);
        (lane.ids[slot], lane.ages[slot], lane.imgs[slot], lane.terms[slot]) = (id, lane.tick, img, (c.scale, c.bias));
        if id == EDIT {
            lane.edit_rev = self.edit_rev;
        }
        Ok((img, c.scale, c.bias))
    }

    /// Volumes that moved back to device memory hold nothing: write their cubes again, or let go of a volume whose
    /// cube is gone.
    fn refill(&self, dev: &impl PassDevice, lane: &mut Lane) {
        for s in 0..GPU_CACHE {
            if lane.ids[s] == 0 {
                continue;
            }
            match self.cube(lane.ids[s]) {
                Some(c) if (c.scale, c.bias) == lane.terms[s] && dev.upload(lane.imgs[s], &c.texels) => {}
                _ => lane.drop_slot(dev, s),
            }
        }
    }
}

/// Decodes one asset outside the lock (see [`LutState::insert`]).
pub fn decode(raw: &[u8], kind: u8) -> (LutDecodeOut, Vec<u8>) {
    let mut texels = Vec::new();
    let d = lut_decode(raw, kind, &mut texels);
    (d, texels)
}

#[cfg(test)]
mod tests;
