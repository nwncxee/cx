//! The highlight's full-screen draws on Vulkan (C# `AlloyRenderer.VkHighlight.cs`, `VkGlowResolve.cs` and
//! `TriggerHighlight`), after the post stack: the outline mask resolved over frames, then its fill and dilated outline over
//! the screen; the glow layer resolved over frames on an FSR frame, before it joins the upscaled frame; and the
//! area-transition highlight. The C# side hands each program's text over once per device and shader reload as a
//! reflected program (`crate::reflect`), then one call per draw with its terms ([`HlFrame`]), and splices what this
//! records. The mask itself is drawn by the world pass, into the target [`OP_ARM`] answers.

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::highlight::{
    BIND_TRIG, MAX_POINTS, MAX_TRIGGERS, SLOT_COMP, SLOT_RESOLVE, SLOT_TRIG, VEC4S, glow_had, hist_pair, keep, outline_texels,
    trig_bytes,
};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::types::{
    BufferBinding, BufferDescFfi, BufferId, BufferUse, Format, ImageDescFfi, ImageId, ImageKind, ImageUse, LoadOp, MemoryKind, Rect,
};

use crate::device::{Made, PassDevice};
use crate::post::{PostImages, role, role_of};
use crate::reflect::{Blend, Inputs, Loc, Reflected, Skip, Slot, Source, UniformArena};
use crate::{encoded, status};

const SLOTS: usize = cx_core::alloy::pass::highlight::SLOTS as usize;

/// Makes the mask and its history pair at `w` x `h` (a resize drops the history) and follows the pair's move-backs:
/// [`status::READY`] with the mask in `image`, for the world pass to draw into.
pub const OP_ARM: u8 = 0;
/// The mask resolved into its history, then the fill and outline over `screen`; a frame whose mask did not draw
/// (`drawn` 0) drops the history instead.
pub const OP_HIGHLIGHT: u8 = 1;
/// The glow layer `glow` resolved into its own history: the resolved image in `image`, or none (read the layer raw).
pub const OP_GLOW: u8 = 2;
/// The area-transition highlight over `screen`, from the staged outlines handed beside the frame.
pub const OP_TRIGGER: u8 = 3;

/// One call's terms (C# mirror `RustAlloyHlFrame`, 296 bytes). Each op reads the ones it names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct HlFrame {
    /// `uInvVP`: the inverse of `vp_clean`; read only where `inv_ok`.
    pub inv_vp: [f32; 16],
    /// The unjittered view-projection: a resolve's `uPrevVP` on the frame after.
    pub vp_clean: [f32; 16],
    /// `uUnjitter`: this frame's jitter in uv.
    pub unjitter: [f32; 2],
    /// `uFill`: the fill's opacity.
    pub fill: f32,
    /// The frame's number: the glow's history carries over from the frame before.
    pub frame: i32,
    /// Where on `screen` the composite and the trigger highlight draw: x, y, w, h.
    pub display: [i32; 4],
    /// The mask's size ([`OP_ARM`]) or the glow layer's ([`OP_GLOW`]).
    pub w: i32,
    pub h: i32,
    /// The staged triggers and their outline points ([`OP_TRIGGER`]).
    pub trig_count: i32,
    pub trig_points: i32,
    /// The depth (`role::DEPTH`), the velocity (`role::VEL`), the samplers and stand-ins; the pass sets the rest.
    pub images: PostImages,
    pub screen: ImageId,
    pub glow: ImageId,
    /// The uniform arena's generation: it starts over on a new one.
    pub seq: u32,
    pub op: u8,
    /// `screen`'s and `glow`'s [`Format`].
    pub screen_fmt: u8,
    pub glow_fmt: u8,
    /// 1: `inv_vp` holds the inverse (`vp_clean` inverted).
    pub inv_ok: u8,
    /// 1: this frame's mask drew ([`OP_HIGHLIGHT`]).
    pub drawn: u8,
    /// 1: the glow's history starts over, as FSR's or TAA's own does.
    pub reset: u8,
    pub last_try: u8,
    pub _pad: [u8; 5],
}

/// What [`HighlightState::record`] answers (C# mirror `RustAlloyHlOut`, 16 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct HlOut {
    /// A [`crate::status`] code: [`status::RECORDED`] (splice `bytes`), [`status::READY`] (armed),
    /// [`status::IDLE`] (nothing to draw), [`status::NEED_PROGRAMS`], [`status::NEED_ROOM`] or [`status::FAILED`].
    pub status: u8,
    /// [`status::NEED_PROGRAMS`]: the slots to load, a bit each.
    pub need: u8,
    /// 1: a draw sat out (its pipeline or its block refused).
    pub skipped: u8,
    pub _pad: u8,
    pub bytes: i32,
    pub binds: i32,
    /// The mask ([`OP_ARM`]), or the resolved image ([`OP_HIGHLIGHT`], [`OP_GLOW`]); null when none.
    pub image: ImageId,
}

/// Where the programs' loose terms sit, resolved once per load.
#[derive(Clone, Copy)]
struct Locs {
    fill: Loc,
    radius: Loc,
    unjitter: Loc,
    inv_vp: Loc,
    prev_vp: Loc,
    keep: Loc,
    vel_on: Loc,
    trig_count: Loc,
}

impl Locs {
    const NONE: Self = Self {
        fill: Loc::NONE,
        radius: Loc::NONE,
        unjitter: Loc::NONE,
        inv_vp: Loc::NONE,
        prev_vp: Loc::NONE,
        keep: Loc::NONE,
        vel_on: Loc::NONE,
        trig_count: Loc::NONE,
    };

    fn of(p: &Reflected) -> Self {
        Self {
            fill: p.loc("uFill"),
            radius: p.loc("uRadius"),
            unjitter: p.loc("uUnjitter"),
            inv_vp: p.loc("uInvVP"),
            prev_vp: p.loc("uPrevVP"),
            keep: p.loc("uKeep"),
            vel_on: p.loc("uVelOn"),
            trig_count: p.loc("uTrigCount"),
        }
    }
}

/// A resolve's two frames of history: `cur`'s is the one this frame writes.
#[derive(Clone, Copy)]
struct History {
    img: [ImageId; 2],
    cur: u8,
    w: i32,
    h: i32,
    fmt: u8,
    /// The pair's move-backs as last seen.
    moves: i32,
    /// The view-projection the history was resolved under.
    prev_vp: [f32; 16],
}

impl History {
    const NONE: Self = Self { img: [ImageId::NULL; 2], cur: 0, w: 0, h: 0, fmt: 0, moves: 0, prev_vp: [0.0; 16] };

    fn ready(&self, w: i32, h: i32, fmt: u8) -> bool {
        !self.img[0].is_null() && !self.img[1].is_null() && self.w == w && self.h == h && self.fmt == fmt
    }

    fn drop_on(&mut self, dev: &impl PassDevice) {
        for i in &mut self.img {
            dev.drop_image(*i);
            *i = ImageId::NULL;
        }
        self.w = 0;
        self.h = 0;
    }

    /// Both images at `w` x `h` in `fmt`, or neither.
    fn make(&mut self, dev: &impl PassDevice, w: i32, h: i32, fmt: u8, labels: [&str; 2], last_try: bool) -> Result<(), Made> {
        self.drop_on(dev);
        for (k, label) in labels.iter().enumerate() {
            match target(dev, fmt, ImageUse::empty(), w, h, label, last_try) {
                Ok(id) => self.img[k] = id,
                Err(m) => {
                    self.drop_on(dev);
                    return Err(m);
                }
            }
        }
        (self.w, self.h, self.fmt) = (w, h, fmt);
        Ok(())
    }

    /// (written this frame, read from last frame)
    fn sides(&self) -> (ImageId, ImageId) {
        let (i, l) = hist_pair(self.cur);
        (self.img[i], self.img[l])
    }
}

/// A post image a draw renders and a later one samples, with `extra` uses.
fn target(dev: &impl PassDevice, fmt: u8, extra: ImageUse, w: i32, h: i32, label: &str, last_try: bool) -> Result<ImageId, Made> {
    let usage = (ImageUse::SAMPLED | ImageUse::COLOR_TARGET | extra).bits();
    let d = ImageDescFfi { kind: ImageKind::Tex2D as u8, fmt, usage, w, h, d: 1, mips: 1, layers: 1, samples: 1 };
    dev.image(&d, label, "", last_try).map_err(|r| Made::of(r, last_try))
}

/// What has been said once, a bit each.
mod said {
    pub const HL_REFUSED: u16 = 1;
    pub const GLOW_REFUSED: u16 = 1 << 1;
    pub const TRIG_REFUSED: u16 = 1 << 2;
    pub const HL_IMAGES: u16 = 1 << 3;
    pub const GLOW_IMAGES: u16 = 1 << 4;
    pub const ARENA: u16 = 1 << 5;
    pub const HL_LIVE: u16 = 1 << 6;
    pub const GLOW_LIVE: u16 = 1 << 7;
    pub const TRIG_LIVE: u16 = 1 << 8;
    pub const HL_SKIP: u16 = 1 << 9;
    pub const GLOW_SKIP: u16 = 1 << 10;
    pub const TRIG_SKIP: u16 = 1 << 11;
}

const HL_REFUSED: &str = "AlloyRenderer: the Vulkan highlight resolve or composite was REFUSED (logged above) -- every highlight \
                          takes the vanilla glow on Vulkan this session";
const HL_IMAGES: &str = "AlloyRenderer: the Vulkan highlight mask or its history was REFUSED (logged above) -- highlights take \
                         the vanilla glow until they fit";
const GLOW_REFUSED: &str = "AlloyRenderer: the Vulkan glow resolve was REFUSED (logged above) -- on FSR frames the additive layer \
                            joins the upscaled frame raw, a jitter ahead, this session";
const GLOW_IMAGES: &str = "AlloyRenderer: the Vulkan glow history was REFUSED (logged above) -- on FSR frames the additive layer \
                           joins the upscaled frame raw until it fits";
const TRIG_REFUSED: &str = "TriggerHighlight: the Vulkan program or outline buffer was REFUSED (logged above) -- area transitions \
                            will not highlight on hover this session";
const ARENA: &str = "AlloyRenderer: the highlight's uniform block was REFUSED (logged above) -- the outline, the glow resolve and \
                     the area-transition highlight sit out";

fn bit(slot: u8) -> u8 {
    1 << slot
}

/// The three programs, the mask and both histories, and the staged trigger outlines on one device.
pub struct HighlightState {
    /// [`PassDevice::key`] of the device the ids below live on; 0 = none.
    key: usize,
    progs: [Slot; SLOTS],
    at: [Locs; SLOTS],
    arena: UniformArena,
    /// The outline mask the world pass draws, at the history's size.
    mask: ImageId,
    hl: History,
    /// Last frame's resolve ran, so its history and `prev_vp` are this frame's to reproject.
    hl_had: bool,
    glow: History,
    /// The frame the glow history was last written on; below 0 when it holds nothing.
    glow_seq: i64,
    trig_buf: BufferId,
    said: u16,
}

impl HighlightState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            progs: [Slot::Wanted, Slot::Wanted, Slot::Wanted],
            at: [Locs::NONE; SLOTS],
            arena: UniformArena::new(),
            mask: ImageId::NULL,
            hl: History::NONE,
            hl_had: false,
            glow: History::NONE,
            glow_seq: -1,
            trig_buf: BufferId::NULL,
            said: 0,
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

    /// Loads one program from the shim's reflected text: 0 or the refusal code.
    pub fn load_reflected(&mut self, dev: &impl PassDevice, slot: u8, src: &Source<'_>, last: bool) -> u8 {
        self.adopt(dev.key());
        let i = slot as usize;
        if i >= SLOTS {
            return status::BAD_SLOT;
        }
        let code = self.progs[i].load(dev, src, role_of, last);
        self.at[i] = self.progs[i].get().map_or(Locs::NONE, |p| Locs::of(p));
        self.said &= !(said::HL_SKIP << slot);
        code
    }

    /// A shader reload: every program is wanted again. The images, the outlines' buffer and the arena stay.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        for p in &mut self.progs {
            p.drop_on(dev);
        }
        self.at = [Locs::NONE; SLOTS];
        self.said &= !said::TRIG_LIVE;
    }

    /// One call of op `f.op`; `stage` holds the staged trigger outlines for [`OP_TRIGGER`].
    pub fn record(&mut self, dev: &impl PassDevice, f: &HlFrame, stage: &[u8], out: &mut HlOut) {
        *out = HlOut::default();
        self.adopt(dev.key());
        match f.op {
            OP_ARM => self.arm(dev, f, out),
            OP_HIGHLIGHT => self.highlight(dev, f, out),
            OP_GLOW => self.resolve_glow(dev, f, out),
            OP_TRIGGER => self.trigger(dev, f, stage, out),
            _ => out.status = status::FAILED,
        }
    }

    fn say(&mut self, bit: u16, msg: &str) {
        if self.said & bit == 0 {
            self.said |= bit;
            global_always(msg);
        }
    }

    /// Are the programs in `want` ready? Else what the shim does: load the wanted ones, or nothing (refused, said).
    fn programs(&mut self, want: u8, said: u16, msg: &str, out: &mut HlOut) -> bool {
        let need = (0..SLOTS as u8).filter(|&s| want & bit(s) != 0 && self.progs[s as usize].is_wanted()).fold(0, |n, s| n | bit(s));
        if need != 0 {
            out.status = status::NEED_PROGRAMS;
            out.need = need;
            return false;
        }
        if (0..SLOTS).any(|s| want & bit(s as u8) != 0 && self.progs[s].get().is_none()) {
            self.say(said, msg);
            out.status = status::FAILED;
            return false;
        }
        true
    }

    /// A create answered `m`: make room and call again, or refused for good (said once).
    fn refused(&mut self, m: Made, said: u16, msg: &str, out: &mut HlOut) {
        match m {
            Made::Room => out.status = status::NEED_ROOM,
            Made::Refused => {
                self.say(said, msg);
                out.status = status::FAILED;
            }
        }
    }

    fn ensure_arena(&mut self, dev: &impl PassDevice, last_try: bool, out: &mut HlOut) -> bool {
        match self.arena.ensure(dev, "vk highlight blocks", last_try) {
            Ok(()) => true,
            Err(m) => {
                self.refused(m, said::ARENA, ARENA, out);
                false
            }
        }
    }

    fn arm(&mut self, dev: &impl PassDevice, f: &HlFrame, out: &mut HlOut) {
        if f.w <= 0 || f.h <= 0 {
            out.status = status::FAILED;
            return;
        }
        if !self.programs(bit(SLOT_COMP) | bit(SLOT_RESOLVE), said::HL_REFUSED, HL_REFUSED, out) {
            return;
        }
        let last_try = f.last_try != 0;
        let rgba8 = Format::Rgba8 as u8;
        if self.mask.is_null() || !self.hl.ready(f.w, f.h, rgba8) {
            dev.drop_image(self.mask);
            self.mask = ImageId::NULL;
            self.hl_had = false;
            let made = target(dev, rgba8, ImageUse::COPY_DST, f.w, f.h, "vk highlight mask", last_try).and_then(|m| {
                self.mask = m;
                self.hl.make(dev, f.w, f.h, rgba8, ["vk highlight history a", "vk highlight history b"], last_try)
            });
            if let Err(m) = made {
                dev.drop_image(self.mask);
                self.mask = ImageId::NULL;
                return self.refused(m, said::HL_IMAGES, HL_IMAGES, out);
            }
        }
        if dev.moved_back(&mut self.hl.moves, &self.hl.img) {
            self.hl_had = false;
        }
        out.status = status::READY;
        out.image = self.mask;
    }

    /// The draw's rect on the screen, or none when the frame cannot draw there.
    fn onto_screen(f: &HlFrame) -> Option<Rect> {
        (!f.screen.is_null() && f.screen_fmt != 0 && f.display[2] > 0 && f.display[3] > 0)
            .then(|| Rect { x: f.display[0], y: f.display[1], w: f.display[2], h: f.display[3] })
    }

    fn highlight(&mut self, dev: &impl PassDevice, f: &HlFrame, out: &mut HlOut) {
        let Some(onto) = Self::onto_screen(f) else {
            out.status = status::FAILED;
            return;
        };
        if f.drawn == 0 || f.inv_ok == 0 || self.mask.is_null() || !self.hl.ready(self.hl.w, self.hl.h, Format::Rgba8 as u8) {
            self.hl_had = false;
            out.status = status::IDLE;
            return;
        }
        if !self.programs(bit(SLOT_COMP) | bit(SLOT_RESOLVE), said::HL_REFUSED, HL_REFUSED, out)
            || !self.ensure_arena(dev, f.last_try != 0, out)
        {
            if out.status == status::FAILED {
                self.hl_had = false;
            }
            return;
        }
        self.arena.begin(f.seq);
        let had = self.hl_had;
        let (into, last) = self.hl.sides();
        let (w, h) = (self.hl.w, self.hl.h);
        let prev = if had { self.hl.prev_vp } else { f.vp_clean };
        let mut res_in = f.images;
        res_in.image[role::HIST as usize] = last;
        res_in.image[role::MASK as usize] = self.mask;
        res_in.hist_linear = 1;
        let mut comp_in = f.images;
        comp_in.image[role::MASK as usize] = into;
        let (ra, ca) = (self.at[SLOT_RESOLVE as usize], self.at[SLOT_COMP as usize]);
        let [Slot::Ready(cp), Slot::Ready(rp), _] = &mut self.progs else {
            out.status = status::FAILED;
            return;
        };
        let arena = &mut self.arena;
        let (mut resolved, mut composed) = (Err(Skip::NoPipeline), Err(Skip::NoPipeline));
        let recorded = encoded::record(|e| {
            let Ok(block) = rp.fill(e, arena, |b| {
                b.vec2(ra.unjitter, f.unjitter);
                b.mat4(ra.inv_vp, &f.inv_vp);
                b.mat4(ra.prev_vp, &prev);
                b.f32(ra.keep, keep(had));
                b.i32(ra.vel_on, i32::from(!f.images.image[role::VEL as usize].is_null()));
            }) else {
                return;
            };
            let roles = res_in.roles();
            let t = Inputs { roles: &roles, stand_in: res_in.stand_in, fallback: res_in.linear, ..Inputs::default() };
            resolved = rp.draw(dev, e, into, Format::Rgba8 as u8, Blend::None, LoadOp::DontCare, Rect { x: 0, y: 0, w, h }, block, &t);
            if resolved.is_err() {
                return;
            }
            let Ok(block) = cp.fill(e, arena, |b| {
                b.f32(ca.fill, f.fill);
                b.f32(ca.radius, outline_texels(w, f.display[2]));
            }) else {
                return;
            };
            let roles = comp_in.roles();
            let t = Inputs { roles: &roles, stand_in: comp_in.stand_in, fallback: comp_in.linear, ..Inputs::default() };
            composed = cp.draw(dev, e, f.screen, f.screen_fmt, Blend::Over, LoadOp::Load, onto, block, &t);
        });
        let Some(bytes) = recorded else {
            self.hl_had = false;
            out.status = status::FAILED;
            return;
        };
        out.status = status::RECORDED;
        out.bytes = bytes as i32;
        out.binds = resolved.unwrap_or(0) + composed.unwrap_or(0);
        self.hl_had = resolved.is_ok();
        self.hl.prev_vp = f.vp_clean;
        if resolved.is_ok() {
            self.hl.cur ^= 1;
        }
        if composed.is_err() {
            out.skipped = 1;
            self.say(said::HL_SKIP, "AlloyRenderer: the Vulkan outline highlight NOT DRAWN -- its resolve's or composite's pipeline or uniform block was refused");
            return;
        }
        out.image = into;
        self.say(
            said::HL_LIVE,
            "AlloyRenderer: the Vulkan outline highlight is LIVE -- the mask against the frame's depth, then the fill and dilated \
             outline over the screen (a root with no masked draw takes the vanilla glow)",
        );
    }

    fn resolve_glow(&mut self, dev: &impl PassDevice, f: &HlFrame, out: &mut HlOut) {
        if f.glow.is_null() || f.inv_ok == 0 || f.w <= 0 || f.h <= 0 {
            out.status = status::IDLE;
            return;
        }
        if !self.programs(bit(SLOT_RESOLVE), said::GLOW_REFUSED, GLOW_REFUSED, out) {
            return;
        }
        let last_try = f.last_try != 0;
        let fmt = if f.glow_fmt == Format::Rgba8 as u8 { Format::Rgba8 } else { Format::Rgba16F } as u8;
        if !self.glow.ready(f.w, f.h, fmt) {
            self.glow_seq = -1;
            if let Err(m) = self.glow.make(dev, f.w, f.h, fmt, ["vk glow history a", "vk glow history b"], last_try) {
                return self.refused(m, said::GLOW_IMAGES, GLOW_IMAGES, out);
            }
        }
        if dev.moved_back(&mut self.glow.moves, &self.glow.img) {
            self.glow_seq = -1;
        }
        if !self.ensure_arena(dev, last_try, out) {
            return;
        }
        self.arena.begin(f.seq);
        let had = glow_had(f.reset != 0, self.glow_seq, i64::from(f.frame));
        let (into, last) = self.glow.sides();
        let prev = if had { self.glow.prev_vp } else { f.vp_clean };
        let mut res_in = f.images;
        res_in.image[role::HIST as usize] = last;
        res_in.image[role::MASK as usize] = f.glow;
        res_in.hist_linear = 1;
        let ra = self.at[SLOT_RESOLVE as usize];
        let Slot::Ready(rp) = &mut self.progs[SLOT_RESOLVE as usize] else {
            out.status = status::FAILED;
            return;
        };
        let arena = &mut self.arena;
        let mut resolved = Err(Skip::NoPipeline);
        let recorded = encoded::record(|e| {
            let Ok(block) = rp.fill(e, arena, |b| {
                b.vec2(ra.unjitter, f.unjitter);
                b.mat4(ra.inv_vp, &f.inv_vp);
                b.mat4(ra.prev_vp, &prev);
                b.f32(ra.keep, keep(had));
                b.i32(ra.vel_on, i32::from(!f.images.image[role::VEL as usize].is_null()));
            }) else {
                return;
            };
            let roles = res_in.roles();
            let t = Inputs { roles: &roles, stand_in: res_in.stand_in, fallback: res_in.linear, ..Inputs::default() };
            resolved = rp.draw(dev, e, into, fmt, Blend::None, LoadOp::DontCare, Rect { x: 0, y: 0, w: f.w, h: f.h }, block, &t);
        });
        self.glow.prev_vp = f.vp_clean;
        let Some(bytes) = recorded else {
            self.glow_seq = -1;
            out.status = status::FAILED;
            return;
        };
        out.status = status::RECORDED;
        out.bytes = bytes as i32;
        let binds = match resolved {
            Ok(n) => n,
            Err(why) => {
                self.glow_seq = -1;
                out.skipped = why.code();
                if why != Skip::NotYet {
                    self.say(said::GLOW_SKIP, "AlloyRenderer: the Vulkan glow resolve NOT DRAWN -- its pipeline or its uniform block was refused");
                }
                return;
            }
        };
        out.binds = binds;
        out.image = into;
        self.glow_seq = i64::from(f.frame);
        self.glow.cur ^= 1;
        self.say(
            said::GLOW_LIVE,
            "AlloyRenderer: the Vulkan glow resolve is LIVE -- on FSR frames the additive layer is averaged over frames before it \
             joins the upscaled frame",
        );
    }

    fn trigger(&mut self, dev: &impl PassDevice, f: &HlFrame, stage: &[u8], out: &mut HlOut) {
        if f.trig_count <= 0 || f.inv_ok == 0 || f.images.image[role::DEPTH as usize].is_null() {
            out.status = status::IDLE;
            return;
        }
        let bytes = trig_bytes(f.trig_points);
        let Some(onto) = Self::onto_screen(f) else {
            out.status = status::FAILED;
            return;
        };
        if f.trig_count > MAX_TRIGGERS || f.trig_points < 0 || f.trig_points > MAX_POINTS || stage.len() < bytes as usize {
            out.status = status::FAILED;
            return;
        }
        if !self.programs(bit(SLOT_TRIG), said::TRIG_REFUSED, TRIG_REFUSED, out) {
            return;
        }
        let last_try = f.last_try != 0;
        if self.trig_buf.is_null() {
            let d = BufferDescFfi {
                bytes: i64::from(VEC4S) * 16,
                usage: BufferUse::STORAGE.bits(),
                memory: MemoryKind::Upload as u8,
                ..BufferDescFfi::default()
            };
            match dev.buffer(&d, "vk trigger outlines", last_try) {
                Ok(b) => self.trig_buf = b,
                Err(r) => return self.refused(Made::of(r, last_try), said::TRIG_REFUSED, TRIG_REFUSED, out),
            }
        }
        if !self.ensure_arena(dev, last_try, out) {
            return;
        }
        self.arena.begin(f.seq);
        let ta = self.at[SLOT_TRIG as usize];
        let buf = self.trig_buf;
        let Slot::Ready(tp) = &mut self.progs[SLOT_TRIG as usize] else {
            out.status = status::FAILED;
            return;
        };
        let arena = &mut self.arena;
        let mut drew = Err(Skip::NoPipeline);
        let recorded = encoded::record(|e| {
            e.update_buffer(buf, 0, &stage[..bytes as usize]);
            let Ok(block) = tp.fill(e, arena, |b| {
                b.i32(ta.trig_count, f.trig_count);
                b.mat4(ta.inv_vp, &f.inv_vp);
                b.vec2(ta.unjitter, f.unjitter);
            }) else {
                return;
            };
            let roles = f.images.roles();
            let t = Inputs {
                roles: &roles,
                stand_in: f.images.stand_in,
                fallback: f.images.linear,
                storage: Some(BufferBinding { slot: BIND_TRIG, buffer: buf, offset: 0, bytes: i64::from(bytes) }),
                ..Inputs::default()
            };
            drew = tp.draw(dev, e, f.screen, f.screen_fmt, Blend::Over, LoadOp::Load, onto, block, &t);
        });
        let Some(n) = recorded else {
            out.status = status::FAILED;
            return;
        };
        out.status = status::RECORDED;
        out.bytes = n as i32;
        let binds = match drew {
            Ok(n) => n,
            Err(why) => {
                out.skipped = why.code();
                if why != Skip::NotYet {
                    self.say(said::TRIG_SKIP, "TriggerHighlight: the Vulkan area-transition highlight NOT DRAWN -- its pipeline or its uniform block was refused");
                }
                return;
            }
        };
        out.binds = binds;
        if self.said & said::TRIG_LIVE == 0 {
            self.said |= said::TRIG_LIVE;
            global_always(&format!(
                "TriggerHighlight: the Vulkan area-transition highlight is LIVE -- {} trigger(s), {} outline point(s) against the frame's depth over the screen",
                f.trig_count, f.trig_points
            ));
        }
    }
}

pub static HIGHLIGHT: SpinMutex<HighlightState> = SpinMutex::new(HighlightState::fresh(0));

#[cfg(test)]
mod tests;
