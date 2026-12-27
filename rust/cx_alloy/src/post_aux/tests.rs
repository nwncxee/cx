//! The post chain's own programs against a fake device.

use alloc::vec;
use alloc::vec::Vec;

use cx_core::graphics::vk::glsl::types::BIND_SAMPLED;
use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::{Format, ImageBinding, SamplerId};

use super::*;
use crate::fake::FakeDevice;
use crate::post::role;
use crate::reflect::tests::{Decl, LOOSE_AT, T_FLOAT, T_INT, T_MAT4, T_VEC4, bare, module};
use crate::{TEST_SERIAL, status};

const CUR: ImageId = ImageId(900);
const DEPTH: ImageId = ImageId(902);
const HIST: ImageId = ImageId(903);
const INTO: ImageId = ImageId(950);

fn frame(slot: u8) -> AuxFrame {
    let mut images = PostImages { linear: SamplerId(5), nearest: SamplerId(6), repeat: SamplerId(7), stand_in: [ImageId(70), ImageId(71)], hist_linear: 1, ..PostImages::default() };
    images.image[role::SRC as usize] = CUR;
    images.image[role::DEPTH as usize] = DEPTH;
    images.image[role::HIST as usize] = HIST;
    AuxFrame {
        blend: 0.1,
        upsample: 1,
        jitter: [0.25, -0.5],
        size: [640.0, 360.0],
        seq: 1,
        rect: [0, 0, 640, 360],
        images,
        into: INTO,
        slot,
        fmt: Format::Rgba16F as u8,
        load: LoadOp::DontCare as u8,
        ..AuxFrame::default()
    }
}

/// TAA's shape, cut down: `uBlend`, `uUpsample` and `uVFogVp` in its block (the last to show it is written only
/// with the fog on), and the current frame, depth and history.
fn load(s: &mut AuxState, dev: &FakeDevice, slot: u8) -> u8 {
    let mut d = Decl::empty();
    d.loose("float", "uBlend", 1);
    d.loose("int", "uUpsample", 1);
    d.loose("vec4", "uVFog", 1);
    d.loose("mat4", "uVFogVp", 1);
    d.opaque("sampler2D", "uSrc", 1, BIND_SAMPLED);
    d.opaque("sampler2D", "uDepth", 2, BIND_SAMPLED);
    d.opaque("sampler2D", "uHist", 3, BIND_SAMPLED);
    let fs = module(LOOSE_AT, &[T_FLOAT, T_INT, T_VEC4, T_MAT4], &[0, 4, 16, 32]);
    s.load_reflected(dev, slot, &d.source(&bare(), &fs), true)
}

fn rec(s: &mut AuxState, dev: &FakeDevice, f: &AuxFrame) -> ResolveOut {
    let mut out = ResolveOut::default();
    s.record(dev, f, &mut out);
    out
}

#[derive(Default)]
struct Seen {
    block: Vec<u8>,
    colors: Vec<(ImageId, u8)>,
    sampled: Vec<ImageBinding>,
    draws: usize,
    plate: [i32; 4],
}

fn seen(out: &ResolveOut) -> Seen {
    let mut w = vec![0u64; out.bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
    let mut v = Seen::default();
    while let Some(c) = r.next().unwrap() {
        match c {
            Cmd::UpdateBuffer { bytes, .. } => v.block = bytes.to_vec(),
            Cmd::BeginRenderPass { colors, .. } => v.colors = colors.iter().map(|c| (c.image, c.load)).collect(),
            Cmd::BindSet { sampled, .. } => v.sampled = sampled.to_vec(),
            Cmd::SetViewport(r) => v.plate = [r.x, r.y, r.w, r.h],
            Cmd::Draw(_) => v.draws += 1,
            _ => {}
        }
    }
    v
}

fn at(b: &[u8], i: usize) -> [u8; 4] {
    b[i..i + 4].try_into().unwrap()
}

#[test]
fn each_program_is_asked_for_alone_then_draws_its_terms() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = AuxState::fresh(0);
    let out = rec(&mut s, &dev, &frame(SLOT_TAA));
    assert_eq!((out.status, out.need), (status::NEED_PROGRAMS, 1 << SLOT_TAA));
    assert_eq!(rec(&mut s, &dev, &frame(SLOT_DOF_SKY)).need, 1 << SLOT_DOF_SKY);
    assert_eq!(load(&mut s, &dev, SLOT_TAA), 0);
    let out = rec(&mut s, &dev, &frame(SLOT_TAA));
    assert_eq!((out.status, out.skipped, out.binds), (status::RECORDED, 0, 1));
    let v = seen(&out);
    assert_eq!(v.draws, 1);
    assert_eq!(v.colors, [(INTO, LoadOp::DontCare as u8)]);
    assert_eq!(at(&v.block, 0), 0.1f32.to_le_bytes(), "uBlend");
    assert_eq!(at(&v.block, 4), 1i32.to_le_bytes(), "uUpsample");
    assert!(v.block[32..96].iter().all(|&b| b == 0), "no fog: uVFogVp is left alone");
    let by = |b: u32| v.sampled.iter().find(|i| i.slot == b).map(|i| (i.image, i.sampler));
    assert_eq!(by(1), Some((CUR, SamplerId(5))));
    assert_eq!(by(2), Some((DEPTH, SamplerId(6))), "depth unfiltered");
    assert_eq!(by(3), Some((HIST, SamplerId(5))), "the history filtered where asked");
    assert_eq!(dev.s.borrow().last_pipe.unwrap().blend[0].enable, 0, "the accumulator replaces");
}

#[test]
fn the_sky_fog_blends_onto_its_target_and_writes_the_fog_view() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = AuxState::fresh(0);
    assert_eq!(load(&mut s, &dev, SLOT_SKY_FOG), 0);
    let mut f = frame(SLOT_SKY_FOG);
    f.load = LoadOp::Load as u8;
    f.vfog = [2.0, 1.0, 0.5, 0.25];
    f.vfog_vp[15] = 4.0;
    let out = rec(&mut s, &dev, &f);
    assert_eq!(out.status, status::RECORDED);
    let v = seen(&out);
    assert_eq!(v.colors, [(INTO, LoadOp::Load as u8)]);
    assert_eq!(at(&v.block, 16), 2.0f32.to_le_bytes(), "uVFog");
    assert_eq!(at(&v.block, 92), 4.0f32.to_le_bytes(), "uVFogVp");
    let fog = dev.s.borrow().last_pipe.unwrap().blend[0];
    assert_eq!((fog.enable, fog.src_rgb, fog.dst_rgb), (1, 1, 2));
}

#[test]
fn the_world_alpha_takes_the_targets_place_and_leaves_its_colour() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = AuxState::fresh(0);
    assert_eq!(load(&mut s, &dev, SLOT_OPAQUE), 0);
    let mut f = frame(SLOT_OPAQUE);
    f.load = LoadOp::Load as u8;
    assert_eq!(rec(&mut s, &dev, &f).status, status::RECORDED);
    let b = dev.s.borrow().last_pipe.unwrap().blend[0];
    assert_eq!((b.enable, b.src_rgb, b.dst_rgb, b.src_a, b.dst_a), (1, 0, 1, 1, 0));
}

#[test]
fn a_refused_program_fails_its_draws_only_and_a_refused_pipeline_skips_said_once() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = AuxState::fresh(0);
    let d = Decl::empty();
    assert_ne!(s.load_reflected(&dev, SLOT_COVER, &d.source(&[], &[]), true), 0);
    assert_eq!(rec(&mut s, &dev, &frame(SLOT_COVER)).status, status::FAILED);
    assert_eq!(load(&mut s, &dev, SLOT_TAA), 0);
    dev.refuse("post test", cx_vk::error::Refusal::BadArg);
    let mut f = frame(SLOT_TAA);
    f.fmt = Format::R16F as u8;
    let out = rec(&mut s, &dev, &f);
    assert_eq!((out.status, out.skipped), (status::RECORDED, 1));
    assert_eq!(seen(&out).draws, 0);
    s.drop_programs(&dev);
    assert_eq!(rec(&mut s, &dev, &frame(SLOT_COVER)).status, status::NEED_PROGRAMS);
    assert_eq!(s.load_reflected(&dev, SLOTS as u8, &d.source(&[], &[]), true), status::BAD_SLOT);
}

#[test]
fn a_movie_clears_the_screen_and_fills_its_plate() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = AuxState::fresh(0);
    let mut d = Decl::empty();
    d.opaque("sampler2D", "uSrc", 10, BIND_SAMPLED);
    assert_eq!(s.load_reflected(&dev, SLOT_MOVIE, &d.source(&bare(), &bare()), true), 0);
    let mut f = frame(SLOT_MOVIE);
    f.load = LoadOp::Clear as u8;
    f.rect = [40, 60, 560, 240];
    let out = rec(&mut s, &dev, &f);
    assert_eq!((out.status, out.skipped, out.binds), (status::RECORDED, 0, 1));
    let v = seen(&out);
    assert_eq!((v.draws, v.block.len()), (1, 0));
    assert_eq!(v.colors, [(INTO, LoadOp::Clear as u8)]);
    assert_eq!(v.plate, [40, 60, 560, 240]);
    assert_eq!(v.sampled.iter().map(|i| (i.slot, i.image)).collect::<Vec<_>>(), [(10, CUR)]);
}

#[test]
fn a_malformed_frame_records_nothing() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = AuxState::fresh(0);
    for f in [AuxFrame { into: ImageId::NULL, ..frame(0) }, AuxFrame { load: 9, ..frame(0) }, AuxFrame { rect: [0, 0, 4, 0], ..frame(0) }, frame(SLOTS as u8)] {
        assert_eq!(rec(&mut s, &dev, &f).status, status::FAILED);
    }
    assert_eq!(size_of::<AuxFrame>(), 272);
}

#[test]
fn a_program_says_whether_it_can_draw_before_it_does() {
    use crate::reflect::SKIP_WAITS;
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let fmt = Format::Rgba16F as u8;
    let mut s = AuxState::fresh(0);
    assert_eq!(s.ready(&dev, SLOT_TAA, fmt), 0, "never loaded: its draw asks for it");
    assert_eq!(load(&mut s, &dev, SLOT_TAA), 0);
    dev.refuse("post test", Refusal::NotYet);
    assert_eq!(s.ready(&dev, SLOT_TAA, fmt), SKIP_WAITS);
    dev.s.borrow_mut().refuse.clear();
    assert_eq!(s.ready(&dev, SLOT_TAA, fmt), 0);
    let made = dev.live("pipeline");
    assert_eq!(rec(&mut s, &dev, &frame(SLOT_TAA)).status, status::RECORDED);
    assert_eq!(dev.live("pipeline"), made, "the draw takes the pipeline the question made");
    assert_eq!(s.ready(&dev, SLOTS as u8, fmt), SKIP_STANDS);
}
