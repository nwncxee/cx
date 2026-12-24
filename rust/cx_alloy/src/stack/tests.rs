//! The stack's stages against a fake device.

use alloc::vec;
use alloc::vec::Vec;

use cx_core::graphics::vk::glsl::types::{BIND_SAMPLED, BIND_UNIFORM_BLOCK};
use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::{BufferBinding, BufferId, Format, ImageBinding, SamplerId};

use super::*;
use crate::fake::FakeDevice;
use crate::frame::feat::{FeatTerms, has};
use crate::post::role;
use crate::reflect::SKIP_WAITS;
use crate::reflect::tests::{Decl, LOOSE_AT, T_FLOAT, T_INT, T_MAT4, T_VEC4, bare, module};
use crate::{TEST_SERIAL, status};

const SRC: ImageId = ImageId(900);
const INTO: ImageId = ImageId(950);

fn frame(slot: u8) -> StageFrame {
    let mut images = PostImages { linear: SamplerId(5), nearest: SamplerId(6), repeat: SamplerId(7), stand_in: [ImageId(70), ImageId(71)], ..PostImages::default() };
    images.image[role::SRC as usize] = SRC;
    StageFrame {
        dither: 1.0 / 255.0,
        param: 2.2,
        param_at: 1,
        wx_on: 1,
        mode: 3,
        rt: [0.5, 0.25, 2.0, 4.0],
        seq: 1,
        rect: [0, 0, 320, 200],
        images,
        into: INTO,
        slot,
        fmt: Format::Rgba8 as u8,
        load: LoadOp::DontCare as u8,
        ..StageFrame::default()
    }
}

/// A stage declaring `uDither`, `uGamma`, `uWxOn` and `uRt`, sampling `uSrc`.
fn load(s: &mut StackState, dev: &FakeDevice, slot: u8) -> u8 {
    let mut d = Decl::empty();
    d.loose("float", "uDither", 1);
    d.loose("float", "uGamma", 1);
    d.loose("int", "uWxOn", 1);
    d.loose("vec4", "uRt", 1);
    d.opaque("sampler2D", "uSrc", 1, BIND_SAMPLED);
    let fs = module(LOOSE_AT, &[T_FLOAT, T_FLOAT, T_INT, T_VEC4], &[0, 4, 8, 16]);
    s.load_reflected(dev, slot, &d.source(&bare(), &fs), true)
}

fn rec(s: &mut StackState, dev: &FakeDevice, f: &StageFrame) -> ResolveOut {
    let mut out = ResolveOut::default();
    s.record(dev, f, &mut out);
    out
}

#[derive(Default)]
struct Seen {
    block: Vec<u8>,
    colors: Vec<(ImageId, u8)>,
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
            Cmd::BeginRenderPass { colors, .. } => v.colors = colors.iter().map(|c| (c.image, c.load)).collect(),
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

fn at(b: &[u8], i: usize) -> [u8; 4] {
    b[i..i + 4].try_into().unwrap()
}

#[test]
fn a_stage_is_asked_for_then_draws_its_dither_and_param() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = StackState::fresh(0);
    assert_eq!((rec(&mut s, &dev, &frame(0)).status, rec(&mut s, &dev, &frame(0)).need), (status::NEED_PROGRAMS, 1));
    assert_eq!(load(&mut s, &dev, 0), 0);
    let out = rec(&mut s, &dev, &frame(0));
    assert_eq!((out.status, out.skipped, out.binds), (status::RECORDED, 0, 1));
    let v = seen(&out);
    assert_eq!(v.draws, 1);
    assert_eq!(v.colors, [(INTO, LoadOp::DontCare as u8)]);
    assert_eq!(at(&v.block, 0), (1.0f32 / 255.0).to_le_bytes(), "uDither");
    assert_eq!(at(&v.block, 4), 2.2f32.to_le_bytes(), "uGamma");
    assert_eq!(v.sampled.iter().find(|i| i.slot == 1).map(|i| (i.image, i.sampler)), Some((SRC, SamplerId(5))));
    assert_eq!(dev.s.borrow().last_pipe.unwrap().blend[0].enable, 0);
    assert!(s.declares(dev.key(), 0, "uWxOn") && !s.declares(dev.key(), 0, "uSharp") && !s.declares(dev.key(), 1, "uWxOn"));
}

#[test]
fn the_stage_terms_are_written_only_where_the_draw_asks() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = StackState::fresh(0);
    assert_eq!(load(&mut s, &dev, 9), 0);
    let mut f = frame(9);
    f.param_at = 2;
    let v = seen(&rec(&mut s, &dev, &f));
    assert!(v.block[4..32].iter().all(|&b| b == 0), "no uVibrance declared, no terms asked: uGamma, uWxOn and uRt stay 0");
    f.terms = terms::WX | terms::RT;
    let v = seen(&rec(&mut s, &dev, &f));
    assert_eq!(at(&v.block, 8), 1i32.to_le_bytes(), "uWxOn");
    assert_eq!((at(&v.block, 16), at(&v.block, 28)), (0.5f32.to_le_bytes(), 4.0f32.to_le_bytes()), "uRt");
}

#[test]
fn a_refused_stage_fails_its_draws_and_a_reload_asks_again() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = StackState::fresh(0);
    let d = Decl::empty();
    assert_ne!(s.load_reflected(&dev, 3, &d.source(&[], &[]), true), 0);
    assert_eq!(rec(&mut s, &dev, &frame(3)).status, status::FAILED);
    assert_eq!(load(&mut s, &dev, 0), 0);
    s.drop_programs(&dev);
    assert_eq!(dev.live("shader") + dev.live("pipeline"), 0, "the reload destroyed what was loaded");
    assert_eq!(rec(&mut s, &dev, &frame(3)).status, status::NEED_PROGRAMS);
    assert_eq!(s.load_reflected(&dev, SLOTS as u8, &d.source(&[], &[]), true), status::BAD_SLOT);
}

#[test]
fn a_malformed_frame_records_nothing() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = StackState::fresh(0);
    assert_eq!(load(&mut s, &dev, 0), 0);
    for f in [StageFrame { into: ImageId::NULL, ..frame(0) }, StageFrame { load: 9, ..frame(0) }, StageFrame { param_at: 4, ..frame(0) }, frame(SLOTS as u8)] {
        assert_eq!(rec(&mut s, &dev, &f).status, status::FAILED);
    }
    assert_eq!(size_of::<StageFrame>(), 304);
}

/// The hosted chain's stage: `uDither`, `scriptableFloat1`, `cxFrame`, `uFogParams` and `m_view` in its block, `uSrc`
/// and its native stage's own `texOwn`, and the engine block.
fn load_hosted(s: &mut StackState, dev: &FakeDevice, slot: u8, shift: u32) -> u8 {
    let mut d = Decl::empty();
    d.loose("float", "uDither", 1);
    d.loose("float", "scriptableFloat1", 1);
    d.loose("int", "cxFrame", 1);
    d.loose("vec4", "uFogParams", 1);
    d.loose("mat4", "m_view", 1);
    d.opaque("sampler2D", "uSrc", 1, BIND_SAMPLED);
    d.opaque("sampler2D", "texOwn", 3, BIND_SAMPLED);
    d.opaque("", "CxEngine", crate::reflect::ENGINE_SLOT, BIND_UNIFORM_BLOCK);
    let fs = module(LOOSE_AT, &[T_FLOAT, T_FLOAT, T_INT, T_VEC4, T_MAT4], &[0, 4 + shift, 8 + shift, 16 + shift, 32 + shift]);
    s.load_reflected(dev, slot, &d.source(&bare(), &fs), true)
}

fn host_terms() -> HostTerms {
    let mut h = HostTerms::default();
    h.feat.fog = [1.0, 2.0, 3.0, 4.0];
    h.feat.script_float[0] = 0.75;
    h.feat.has = has::SCRIPT;
    h.view[0] = 9.0;
    h.view[15] = 1.0;
    h.frame = 42;
    h.native = 1;
    h
}

fn rec_hosted(s: &mut StackState, dev: &FakeDevice, f: &StageFrame, h: &HostTerms, own: &[ImageBinding]) -> ResolveOut {
    let mut out = ResolveOut::default();
    s.record_with(dev, f, Some(Hosted { terms: h, own, storage_images: &[] }), &mut out);
    out
}

#[test]
fn the_hosted_stage_writes_its_terms_and_binds_the_engine_and_its_own_images() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = StackState::fresh(0);
    assert_eq!(load_hosted(&mut s, &dev, 2, 0), 0);
    let own = [ImageBinding { slot: 3, image: ImageId(77), sampler: SamplerId(8), mip: 0 }];
    let mut f = frame(2);
    f.param_at = 0;
    f.engine = BufferBinding { slot: 0, buffer: BufferId(4), offset: 256, bytes: 64 };
    let out = rec_hosted(&mut s, &dev, &f, &host_terms(), &own);
    assert_eq!((out.status, out.skipped), (status::RECORDED, 0));
    let v = seen(&out);
    assert_eq!(v.draws, 1);
    assert_eq!(at(&v.block, 0), (1.0f32 / 255.0).to_le_bytes(), "uDither");
    assert_eq!(at(&v.block, 4), 0.75f32.to_le_bytes(), "scriptableFloat1, under SCRIPT");
    assert_eq!(at(&v.block, 8), 42i32.to_le_bytes(), "cxFrame, the native stage's");
    assert_eq!((at(&v.block, 16), at(&v.block, 28)), (1.0f32.to_le_bytes(), 4.0f32.to_le_bytes()), "uFogParams");
    assert_eq!((at(&v.block, 32), at(&v.block, 92)), (9.0f32.to_le_bytes(), 1.0f32.to_le_bytes()), "m_view");
    assert_eq!(v.sampled.iter().find(|i| i.slot == 3).map(|i| i.image), Some(ImageId(77)), "the native stage's own image");
    assert_eq!(v.uniforms.iter().find(|u| u.slot == crate::reflect::ENGINE_SLOT).map(|u| (u.buffer, u.offset)), Some((BufferId(4), 256)));

    let mut h = host_terms();
    h.feat.has = 0;
    h.native = 0;
    let v = seen(&rec_hosted(&mut s, &dev, &f, &h, &own));
    assert_eq!((at(&v.block, 4), at(&v.block, 8)), ([0; 4], [0; 4]), "terms the shim could not read stay unwritten");

    f.engine = BufferBinding::default();
    let out = rec_hosted(&mut s, &dev, &f, &h, &own);
    assert_eq!((out.status, out.skipped), (status::RECORDED, 1), "no engine block staged: the stage sits out");
    let _ = seen(&out);
}

#[test]
fn a_reload_of_the_hosted_slot_resolves_its_names_again() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = StackState::fresh(0);
    assert_eq!(load_hosted(&mut s, &dev, 2, 0), 0);
    let f = StageFrame { param_at: 0, engine: BufferBinding { slot: 0, buffer: BufferId(4), offset: 256, bytes: 64 }, ..frame(2) };
    let _ = seen(&rec_hosted(&mut s, &dev, &f, &host_terms(), &[]));
    assert_eq!(load_hosted(&mut s, &dev, 2, 96), 0);
    let v = seen(&rec_hosted(&mut s, &dev, &f, &host_terms(), &[]));
    assert_eq!(at(&v.block, 100), 0.75f32.to_le_bytes(), "scriptableFloat1 where the new program keeps it");
    assert_eq!(at(&v.block, 4), [0; 4]);
    assert_eq!((size_of::<FeatTerms>(), size_of::<HostTerms>()), (760, 1084));
}

/// An override of a stage other than the hosted one, reading the engine and the impulses blocks.
#[test]
fn any_stage_that_reads_the_frames_blocks_gets_them() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = StackState::fresh(0);
    let mut d = Decl::empty();
    d.loose("float", "uDither", 1);
    d.opaque("sampler2D", "uSrc", 1, BIND_SAMPLED);
    d.opaque("", "CxEngine", ENGINE_SLOT, BIND_UNIFORM_BLOCK);
    d.opaque("", "CxImpulses", IMPULSES_SLOT, BIND_UNIFORM_BLOCK);
    let fs = module(LOOSE_AT, &[T_FLOAT], &[0]);
    assert_eq!(s.load_reflected(&dev, 0, &d.source(&bare(), &fs), true), 0);
    assert_eq!(s.ready(&dev, 0, Format::Rgba8 as u8), READS_ENGINE);
    let f = StageFrame { engine: BufferBinding { slot: 0, buffer: BufferId(4), offset: 256, bytes: 64 }, impulses: BufferId(5), ..frame(0) };
    let out = rec(&mut s, &dev, &f);
    assert_eq!((out.status, out.skipped), (status::RECORDED, 0));
    let v = seen(&out);
    let at = |slot| v.uniforms.iter().find(|u| u.slot == slot).map(|u| (u.buffer, u.offset));
    assert_eq!((at(ENGINE_SLOT), at(IMPULSES_SLOT)), (Some((BufferId(4), 256)), Some((BufferId(5), 0))));
}

#[test]
fn a_stage_says_whether_it_can_draw_before_it_does() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let fmt = Format::Rgba8 as u8;
    let mut s = StackState::fresh(0);
    assert_eq!(s.ready(&dev, 0, fmt), 0, "never loaded: its draw asks for it");
    assert_eq!(load(&mut s, &dev, 0), 0);
    assert_eq!((s.ready(&dev, 0, 0), dev.live("pipeline")), (0, 0), "no target yet: nothing is asked of the device");
    dev.refuse("post test", Refusal::NotYet);
    assert_eq!(s.ready(&dev, 0, fmt), SKIP_WAITS);
    let out = rec(&mut s, &dev, &frame(0));
    assert_eq!((out.status, out.skipped), (status::RECORDED, SKIP_WAITS));
    let _ = seen(&out);
    dev.s.borrow_mut().refuse.clear();
    assert_eq!(s.ready(&dev, 0, fmt), 0, "the device made it: the stage is back with no reload");
    let out = rec(&mut s, &dev, &frame(0));
    assert_eq!((out.status, out.skipped), (status::RECORDED, 0));
    let _ = seen(&out);
    dev.refuse("post test", Refusal::BadArg);
    assert_eq!(s.ready(&dev, 0, Format::Bgra8 as u8), SKIP_STANDS);
    dev.s.borrow_mut().refuse.clear();
    assert_eq!(s.ready(&dev, 0, Format::Bgra8 as u8), SKIP_STANDS, "a refusal that stands is not asked again");
    let d = Decl::empty();
    assert_ne!(s.load_reflected(&dev, 3, &d.source(&[], &[]), true), 0);
    assert_eq!((s.ready(&dev, 3, fmt), s.ready(&dev, SLOTS as u8, fmt)), (SKIP_STANDS, SKIP_STANDS));
}
