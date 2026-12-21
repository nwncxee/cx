//! The resolve against a fake device.

use alloc::vec;
use alloc::vec::Vec;

use cx_core::graphics::vk::glsl::types::{BIND_SAMPLED, BIND_UNIFORM_BLOCK, GLSL_PUSH_TAIL_AT};
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::{Format, ImageBinding, SamplerId};

use super::*;
use crate::fake::FakeDevice;
use crate::post::role;
use crate::reflect::tests::{Decl, LOOSE_AT, T_FLOAT, T_MAT4, T_VEC4, bare, module};
use crate::{TEST_SERIAL, status};

const HDR: ImageId = ImageId(900);
const BLOOM: ImageId = ImageId(901);
const DEPTH: ImageId = ImageId(902);
const INTO: ImageId = ImageId(950);
const STAND_IN_3D: ImageId = ImageId(71);

fn frame() -> ResolveFrame {
    let mut images = PostImages { linear: SamplerId(5), nearest: SamplerId(6), repeat: SamplerId(7), stand_in: [ImageId(70), STAND_IN_3D], ..PostImages::default() };
    images.image[role::SRC as usize] = HDR;
    images.image[role::BLOOM as usize] = BLOOM;
    images.image[role::DEPTH as usize] = DEPTH;
    let mut inv_vp = [0.0; 16];
    inv_vp[0] = 2.0;
    inv_vp[15] = 3.0;
    ResolveFrame {
        inv_vp,
        sky_band: 0.25,
        lut: [[1.0, 2.0, 3.0, 0.5], [0.0; 4], [0.0; 4], [0.0; 4]],
        push: ResolvePush { strength: 0.04, mode: 2, gamma: 2.2, ..ResolvePush::default() },
        seq: 1,
        rect: [8, 4, 320, 200],
        images,
        into: INTO,
        fmt: Format::Bgra8 as u8,
        load: LoadOp::Clear as u8,
        ..ResolveFrame::default()
    }
}

/// The stock stage's shape, cut down: `uSkyBand`, `uInvVP`, `uLutScale` in its block, and four samplers.
fn load(s: &mut ResolveState, dev: &FakeDevice, engine: bool) -> u8 {
    let mut d = Decl::empty();
    d.loose("float", "uSkyBand", 1);
    d.loose("mat4", "uInvVP", 1);
    d.loose("vec4", "uLutScale", 1);
    d.opaque("sampler2D", "uHdr", 1, BIND_SAMPLED);
    d.opaque("sampler2D", "uBloom", 2, BIND_SAMPLED);
    d.opaque("sampler2D", "uDepth", 3, BIND_SAMPLED);
    d.opaque("sampler3D", "uLut", 4, BIND_SAMPLED);
    if engine {
        d.opaque("CxEngine", "CxEngine", crate::reflect::ENGINE_SLOT, BIND_UNIFORM_BLOCK);
    }
    let fs = module(LOOSE_AT, &[T_FLOAT, T_MAT4, T_VEC4], &[0, 16, 80]);
    s.load_reflected(dev, SLOT_RESOLVE, &d.source(&bare(), &fs), true)
}

fn rec(s: &mut ResolveState, dev: &FakeDevice, f: &ResolveFrame) -> ResolveOut {
    let mut out = ResolveOut::default();
    s.record(dev, f, &mut out);
    out
}

/// What one record put in the stream.
#[derive(Default)]
struct Seen {
    block: Vec<u8>,
    push: Option<(i32, Vec<u8>)>,
    colors: Vec<(ImageId, u8)>,
    viewport: Option<Rect>,
    sampled: Vec<ImageBinding>,
    uniforms: Vec<BufferBinding>,
    draws: usize,
}

fn seen(out: &ResolveOut) -> Seen {
    let mut w = vec![0u64; out.bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
    let mut v = Seen::default();
    while let Some(c) = r.next().unwrap() {
        match c {
            Cmd::UpdateBuffer { bytes, .. } => v.block = bytes.to_vec(),
            Cmd::PushConstants { head, bytes } => v.push = Some((head.offset, bytes.to_vec())),
            Cmd::BeginRenderPass { colors, .. } => v.colors = colors.iter().map(|c| (c.image, c.load)).collect(),
            Cmd::SetViewport(r) => v.viewport = Some(r),
            Cmd::BindSet { sampled, uniforms, .. } => {
                v.sampled = sampled.to_vec();
                v.uniforms = uniforms.to_vec();
            }
            Cmd::Draw(_) => v.draws += 1,
            _ => {}
        }
    }
    v
}

fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

#[test]
fn the_resolve_asks_for_its_stage_then_draws_the_frame_into_the_target() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = ResolveState::fresh(0);
    let f = frame();
    let out = rec(&mut s, &dev, &f);
    assert_eq!((out.status, out.need), (status::NEED_PROGRAMS, 1 << SLOT_RESOLVE));
    assert_eq!(load(&mut s, &dev, false), 0);
    let out = rec(&mut s, &dev, &f);
    assert_eq!((out.status, out.skipped, out.binds), (status::RECORDED, 0, 1));
    let v = seen(&out);
    assert_eq!(v.draws, 1);
    assert_eq!(v.colors, [(INTO, LoadOp::Clear as u8)]);
    assert_eq!(v.viewport, Some(Rect { x: 8, y: 4, w: 320, h: 200 }));
    assert_eq!((f32_at(&v.block, 0), f32_at(&v.block, 16), f32_at(&v.block, 76)), (0.25, 2.0, 3.0), "band and inverse view-projection");
    assert_eq!((f32_at(&v.block, 80), f32_at(&v.block, 92)), (1.0, 0.5), "the LUT's scale and weight");
    let (at, push) = v.push.expect("the push tail");
    assert_eq!(at, GLSL_PUSH_TAIL_AT);
    assert_eq!(push, bytemuck::bytes_of(&f.push));
    let by = |b: u32| v.sampled.iter().find(|i| i.slot == b).map(|i| (i.image, i.sampler));
    assert_eq!(by(1), Some((HDR, SamplerId(5))));
    assert_eq!(by(2), Some((BLOOM, SamplerId(5))));
    assert_eq!(by(3), Some((DEPTH, SamplerId(6))), "depth unfiltered");
    assert_eq!(by(4), Some((STAND_IN_3D, SamplerId(5))), "no LUT: the 3D stand-in");
    assert_eq!(v.uniforms.len(), 1, "the block alone: no engine, no impulses");
}

#[test]
fn a_stage_that_reads_the_engine_sits_out_a_frame_that_staged_none() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = ResolveState::fresh(0);
    assert_eq!(load(&mut s, &dev, true), 0);
    let mut f = frame();
    let out = rec(&mut s, &dev, &f);
    assert_eq!((out.status, out.skipped), (status::RECORDED, 1));
    assert_eq!(seen(&out).draws, 0);
    f.engine = BufferBinding { slot: 0, buffer: BufferId(40), offset: 512, bytes: 256 };
    let out = rec(&mut s, &dev, &f);
    assert_eq!(out.skipped, 0);
    let v = seen(&out);
    assert_eq!(v.uniforms[1], BufferBinding { slot: crate::reflect::ENGINE_SLOT, buffer: BufferId(40), offset: 512, bytes: 256 });
}

#[test]
fn a_refused_stage_fails_the_frame_and_a_reload_asks_again() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = ResolveState::fresh(0);
    let d = Decl::empty();
    assert_ne!(s.load_reflected(&dev, SLOT_RESOLVE, &d.source(&[], &[]), true), 0);
    assert_eq!(rec(&mut s, &dev, &frame()).status, status::FAILED);
    s.drop_programs(&dev);
    assert_eq!(rec(&mut s, &dev, &frame()).status, status::NEED_PROGRAMS);
    assert_eq!(s.load_reflected(&dev, 3, &d.source(&[], &[]), true), status::BAD_SLOT);
}

#[test]
fn the_frames_draws_share_one_arena_that_starts_over_each_frame() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = ResolveState::fresh(0);
    assert_eq!(load(&mut s, &dev, false), 0);
    let mut f = frame();
    let offs: Vec<i64> = (0..3)
        .map(|i| {
            f.seq = 7 + u32::from(i == 2);
            seen(&rec(&mut s, &dev, &f)).uniforms[0].offset
        })
        .collect();
    assert_eq!(offs, [0, crate::reflect::ARENA_ALIGN, 0], "a second draw in a frame takes the next block");
    assert_eq!(dev.live("buffer"), 1);
}

#[test]
fn a_malformed_frame_records_nothing() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = ResolveState::fresh(0);
    for f in [ResolveFrame { into: ImageId::NULL, ..frame() }, ResolveFrame { load: 9, ..frame() }, ResolveFrame { rect: [0, 0, 0, 4], ..frame() }] {
        assert_eq!(rec(&mut s, &dev, &f).status, status::FAILED);
    }
    assert_eq!(size_of::<ResolveFrame>(), 448);
    assert_eq!(size_of::<ResolveOut>(), 12);
    assert_eq!(size_of::<ResolvePush>(), 60);
}
