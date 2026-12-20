//! The highlight's full-screen draws against a fake device.

use alloc::vec;
use alloc::vec::Vec;

use cx_core::graphics::vk::glsl::types::BIND_SAMPLED;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::{BufferBinding, ImageBinding, SamplerId};

use super::*;
use crate::fake::FakeDevice;
use crate::reflect::tests::{Decl, LOOSE_AT, T_FLOAT, T_INT, T_MAT4, T_VEC4, bare, module};
use crate::{TEST_SERIAL, status};

const DEPTH: ImageId = ImageId(902);
const VEL: ImageId = ImageId(904);
const SCREEN: ImageId = ImageId(950);
const GLOW: ImageId = ImageId(960);

fn frame(op: u8) -> HlFrame {
    let mut images = PostImages { linear: SamplerId(5), nearest: SamplerId(6), repeat: SamplerId(7), stand_in: [ImageId(70), ImageId(71)], ..PostImages::default() };
    images.image[role::DEPTH as usize] = DEPTH;
    let mut vp = [0.0; 16];
    for i in 0..4 {
        vp[i * 5] = 1.0;
    }
    HlFrame {
        inv_vp: vp,
        vp_clean: vp,
        fill: 0.25,
        frame: 10,
        display: [0, 0, 1280, 720],
        w: 640,
        h: 360,
        images,
        screen: SCREEN,
        seq: 1,
        op,
        screen_fmt: Format::Rgba8 as u8,
        inv_ok: 1,
        drawn: 1,
        ..HlFrame::default()
    }
}

fn load(s: &mut HighlightState, dev: &FakeDevice, slot: u8) -> u8 {
    let mut d = Decl::empty();
    let fs = match slot {
        SLOT_COMP => {
            d.loose("float", "uFill", 1);
            d.loose("float", "uRadius", 1);
            d.opaque("sampler2D", "uMask", 1, BIND_SAMPLED);
            module(LOOSE_AT, &[T_FLOAT, T_FLOAT], &[0, 4])
        }
        SLOT_RESOLVE => {
            d.loose("vec4", "uUnjitter", 1);
            d.loose("mat4", "uInvVP", 1);
            d.loose("mat4", "uPrevVP", 1);
            d.loose("float", "uKeep", 1);
            d.loose("int", "uVelOn", 1);
            d.opaque("sampler2D", "uMask", 1, BIND_SAMPLED);
            d.opaque("sampler2D", "uHist", 2, BIND_SAMPLED);
            d.opaque("sampler2D", "uDepth", 3, BIND_SAMPLED);
            d.opaque("sampler2D", "uVel", 4, BIND_SAMPLED);
            module(LOOSE_AT, &[T_VEC4, T_MAT4, T_MAT4, T_FLOAT, T_INT], &[0, 16, 80, 144, 148])
        }
        _ => {
            d.loose("int", "uTrigCount", 1);
            d.loose("mat4", "uInvVP", 1);
            d.loose("vec4", "uUnjitter", 1);
            d.opaque("sampler2D", "uTrigDepth", 1, BIND_SAMPLED);
            module(LOOSE_AT, &[T_INT, T_MAT4, T_VEC4], &[0, 16, 80])
        }
    };
    s.load_reflected(dev, slot, &d.source(&bare(), &fs), true)
}

fn loaded(dev: &FakeDevice) -> HighlightState {
    let mut s = HighlightState::fresh(0);
    for slot in [SLOT_COMP, SLOT_RESOLVE, SLOT_TRIG] {
        assert_eq!(load(&mut s, dev, slot), 0);
    }
    s
}

#[derive(Default)]
struct Seen {
    blocks: Vec<Vec<u8>>,
    updates: Vec<(BufferId, Vec<u8>)>,
    colors: Vec<(ImageId, u8)>,
    sampled: Vec<Vec<ImageBinding>>,
    storage: Vec<BufferBinding>,
    draws: usize,
}

fn rec(s: &mut HighlightState, dev: &FakeDevice, f: &HlFrame, stage: &[u8]) -> (HlOut, Seen) {
    let mut out = HlOut::default();
    s.record(dev, f, stage, &mut out);
    let mut v = Seen::default();
    if out.status != status::RECORDED {
        return (out, v);
    }
    let mut w = vec![0u64; out.bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
    while let Some(c) = r.next().unwrap() {
        match c {
            Cmd::UpdateBuffer { head, bytes } => {
                v.updates.push((head.buffer, bytes.to_vec()));
                v.blocks.push(bytes.to_vec());
            }
            Cmd::BeginRenderPass { colors, .. } => v.colors.extend(colors.iter().map(|c| (c.image, c.load))),
            Cmd::BindSet { sampled, storage, .. } => {
                v.sampled.push(sampled.to_vec());
                v.storage.extend_from_slice(storage);
            }
            Cmd::Draw(_) => v.draws += 1,
            _ => {}
        }
    }
    (out, v)
}

fn f32_at(b: &[u8], i: usize) -> f32 {
    f32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}

fn by(set: &[ImageBinding], slot: u32) -> Option<(ImageId, SamplerId)> {
    set.iter().find(|i| i.slot == slot).map(|i| (i.image, i.sampler))
}

/// Arms at the frame's size: the mask.
fn arm(s: &mut HighlightState, dev: &FakeDevice) -> ImageId {
    let (out, _) = rec(s, dev, &frame(OP_ARM), &[]);
    assert_eq!(out.status, status::READY);
    out.image
}

#[test]
fn arming_asks_for_its_programs_then_makes_the_mask_and_its_history() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = HighlightState::fresh(0);
    let (out, _) = rec(&mut s, &dev, &frame(OP_ARM), &[]);
    assert_eq!((out.status, out.need), (status::NEED_PROGRAMS, bit(SLOT_COMP) | bit(SLOT_RESOLVE)));
    let mut s = loaded(&dev);
    let mask = arm(&mut s, &dev);
    assert!(!mask.is_null());
    for l in ["vk highlight mask", "vk highlight history a", "vk highlight history b"] {
        assert!(dev.has(l), "{l}");
    }
    let made = dev.s.borrow().images.iter().find(|i| i.0 == "vk highlight mask").unwrap().1;
    assert_eq!((made.w, made.h, made.fmt), (640, 360, Format::Rgba8 as u8));
    assert_ne!(made.usage & ImageUse::COPY_DST.bits(), 0, "the still-frame golden uploads into it");
    assert_eq!(arm(&mut s, &dev), mask, "the same size keeps them");
    assert_eq!(dev.live("image"), 3);
    let mut f = frame(OP_ARM);
    f.w = 320;
    assert_eq!(rec(&mut s, &dev, &f, &[]).0.status, status::READY);
    assert_eq!(dev.live("image"), 3, "a resize replaces all three");
}

#[test]
fn the_mask_resolves_into_its_history_then_lays_its_outline_over_the_screen() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = loaded(&dev);
    let mask = arm(&mut s, &dev);
    let (a, b) = (s.hl.img[0], s.hl.img[1]);
    let mut f = frame(OP_HIGHLIGHT);
    f.images.image[role::VEL as usize] = VEL;
    let (out, v) = rec(&mut s, &dev, &f, &[]);
    assert_eq!((out.status, out.skipped, out.image, out.binds), (status::RECORDED, 0, a, 2));
    assert_eq!(v.draws, 2);
    assert_eq!(v.colors, [(a, LoadOp::DontCare as u8), (SCREEN, LoadOp::Load as u8)]);
    assert_eq!(f32_at(&v.blocks[0], 144), 0.0, "no history yet: uKeep 0");
    assert_eq!(v.blocks[0][148..152], 1i32.to_le_bytes(), "uVelOn");
    assert_eq!(f32_at(&v.blocks[1], 0), 0.25, "uFill");
    assert_eq!(f32_at(&v.blocks[1], 4), 2.5, "uRadius: five display pixels in mask texels");
    let res = &v.sampled[0];
    assert_eq!(by(res, 1), Some((mask, SamplerId(5))), "uMask");
    assert_eq!(by(res, 2), Some((b, SamplerId(5))), "uHist, filtered");
    assert_eq!(by(res, 3), Some((DEPTH, SamplerId(6))), "uDepth, unfiltered");
    assert_eq!(by(res, 4), Some((VEL, SamplerId(5))), "uVel");
    assert_eq!(by(&v.sampled[1], 1), Some((a, SamplerId(5))), "the composite reads the resolved mask");
    let over = dev.s.borrow().last_pipe.unwrap().blend[0];
    assert_eq!(over.enable, 1, "the composite blends over the screen");

    // the next frame reads this one's history under last frame's camera
    let mut g = frame(OP_HIGHLIGHT);
    g.vp_clean[12] = 3.0;
    let (out, v) = rec(&mut s, &dev, &g, &[]);
    assert_eq!(out.image, b);
    assert_eq!(f32_at(&v.blocks[0], 144), 0.9, "uKeep");
    assert_eq!(f32_at(&v.blocks[0], 80 + 48), 0.0, "uPrevVP: last frame's");
    assert_eq!(by(&v.sampled[0], 2).unwrap().0, a);
    assert_eq!(v.blocks[0][148..152], 0i32.to_le_bytes(), "no velocity painted");

    // a frame whose mask did not draw drops the history
    let mut n = frame(OP_HIGHLIGHT);
    n.drawn = 0;
    assert_eq!(rec(&mut s, &dev, &n, &[]).0.status, status::IDLE);
    let (_, v) = rec(&mut s, &dev, &frame(OP_HIGHLIGHT), &[]);
    assert_eq!(f32_at(&v.blocks[0], 144), 0.0);
    assert_eq!(f32_at(&v.blocks[0], 80 + 48), 0.0, "uPrevVP: this frame's own");
}

#[test]
fn a_history_moved_back_or_a_singular_camera_starts_the_outline_over() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = loaded(&dev);
    arm(&mut s, &dev);
    rec(&mut s, &dev, &frame(OP_HIGHLIGHT), &[]);
    dev.s.borrow_mut().moved = true;
    arm(&mut s, &dev);
    let (_, v) = rec(&mut s, &dev, &frame(OP_HIGHLIGHT), &[]);
    assert_eq!(f32_at(&v.blocks[0], 144), 0.0, "moved back: no history");
    let mut f = frame(OP_HIGHLIGHT);
    f.inv_ok = 0;
    assert_eq!(rec(&mut s, &dev, &f, &[]).0.status, status::IDLE);
    let (_, v) = rec(&mut s, &dev, &frame(OP_HIGHLIGHT), &[]);
    assert_eq!(f32_at(&v.blocks[0], 144), 0.0, "a camera with no inverse drops it");
}

#[test]
fn the_glow_resolves_in_its_own_format_and_carries_only_from_the_frame_before() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = HighlightState::fresh(0);
    let mut f = frame(OP_GLOW);
    f.glow = GLOW;
    f.glow_fmt = Format::Rgba16F as u8;
    let (out, _) = rec(&mut s, &dev, &f, &[]);
    assert_eq!((out.status, out.need), (status::NEED_PROGRAMS, bit(SLOT_RESOLVE)), "the glow needs the resolve alone");
    assert_eq!(load(&mut s, &dev, SLOT_RESOLVE), 0);
    let (out, v) = rec(&mut s, &dev, &f, &[]);
    assert_eq!(out.status, status::RECORDED);
    let a = s.glow.img[0];
    assert_eq!(out.image, a);
    assert_eq!(v.colors, [(a, LoadOp::DontCare as u8)]);
    assert_eq!(by(&v.sampled[0], 1).unwrap().0, GLOW, "uMask reads the layer");
    let made = dev.s.borrow().images.iter().find(|i| i.0 == "vk glow history a").unwrap().1;
    assert_eq!((made.w, made.h, made.fmt), (640, 360, Format::Rgba16F as u8));
    f.frame = 11;
    let (_, v) = rec(&mut s, &dev, &f, &[]);
    assert_eq!(f32_at(&v.blocks[0], 144), 0.9, "the frame after carries it");
    f.frame = 13;
    let (_, v) = rec(&mut s, &dev, &f, &[]);
    assert_eq!(f32_at(&v.blocks[0], 144), 0.0, "a frame between without glow drops it");
    f.frame = 14;
    f.reset = 1;
    let (_, v) = rec(&mut s, &dev, &f, &[]);
    assert_eq!(f32_at(&v.blocks[0], 144), 0.0, "a reset drops it");
    f.reset = 0;
    f.frame = 15;
    f.glow_fmt = Format::Rgba8 as u8;
    let (_, v) = rec(&mut s, &dev, &f, &[]);
    assert_eq!(f32_at(&v.blocks[0], 144), 0.0, "an 8-bit layer remakes the pair, and drops it");
    assert_eq!(dev.live("image"), 2);
    f.glow = ImageId::NULL;
    assert_eq!(rec(&mut s, &dev, &f, &[]).0, HlOut { status: status::IDLE, ..HlOut::default() });
}

#[test]
fn the_trigger_highlight_stages_its_outlines_then_draws_over_the_screen() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = loaded(&dev);
    let stage = vec![7u8; (VEC4S * 16) as usize];
    let mut f = frame(OP_TRIGGER);
    assert_eq!(rec(&mut s, &dev, &f, &stage).0.status, status::IDLE, "no trigger enrolled");
    f.trig_count = 1;
    f.trig_points = 4;
    let (out, v) = rec(&mut s, &dev, &f, &stage);
    assert_eq!((out.status, out.skipped), (status::RECORDED, 0));
    let buf = s.trig_buf;
    assert!(dev.has("vk trigger outlines"));
    assert_eq!(v.updates[0], (buf, vec![7u8; 20 * 16]), "the headers, colours and four points");
    assert_eq!(v.blocks[1][0..4], 1i32.to_le_bytes(), "uTrigCount");
    assert_eq!(v.storage, [BufferBinding { slot: BIND_TRIG, buffer: buf, offset: 0, bytes: 20 * 16 }]);
    assert_eq!(v.colors, [(SCREEN, LoadOp::Load as u8)]);
    assert_eq!(by(&v.sampled[0], 1), Some((DEPTH, SamplerId(6))), "uTrigDepth, unfiltered");
    assert_eq!(rec(&mut s, &dev, &f, &stage[..100]).0.status, status::FAILED, "a stage shorter than its points");
    f.images.image[role::DEPTH as usize] = ImageId::NULL;
    assert_eq!(rec(&mut s, &dev, &f, &stage).0.status, status::IDLE, "no depth to place the pixel");
}

#[test]
fn a_refused_program_fails_its_own_draws_only() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = HighlightState::fresh(0);
    let d = Decl::empty();
    assert_ne!(s.load_reflected(&dev, SLOT_COMP, &d.source(&[], &[]), true), 0);
    assert_eq!(load(&mut s, &dev, SLOT_RESOLVE), 0);
    assert_eq!(rec(&mut s, &dev, &frame(OP_ARM), &[]).0.status, status::FAILED, "the outline is refused");
    let mut f = frame(OP_GLOW);
    f.glow = GLOW;
    assert_eq!(rec(&mut s, &dev, &f, &[]).0.status, status::RECORDED, "the glow resolve still draws");
    s.drop_programs(&dev);
    assert_eq!(rec(&mut s, &dev, &f, &[]).0.need, bit(SLOT_RESOLVE));
    assert_eq!(s.load_reflected(&dev, 3, &d.source(&[], &[]), true), status::BAD_SLOT);
    assert_eq!(rec(&mut s, &dev, &frame(9), &[]).0.status, status::FAILED);
}

#[test]
fn a_mask_refused_for_room_asks_for_room_and_holds_nothing() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = loaded(&dev);
    dev.refuse("vk highlight history b", cx_vk::error::Refusal::NoRoom);
    assert_eq!(rec(&mut s, &dev, &frame(OP_ARM), &[]).0.status, status::NEED_ROOM);
    assert_eq!(dev.live("image"), 0, "the mask and the first history went with it");
    let mut f = frame(OP_ARM);
    f.last_try = 1;
    assert_eq!(rec(&mut s, &dev, &f, &[]).0.status, status::FAILED);
    dev.s.borrow_mut().refuse.clear();
    assert_eq!(rec(&mut s, &dev, &frame(OP_ARM), &[]).0.status, status::READY, "a later frame tries again");
}

#[test]
fn the_frame_and_the_answer_keep_their_c_layout() {
    assert_eq!(size_of::<HlFrame>(), 296);
    assert_eq!(size_of::<HlOut>(), 16);
}
