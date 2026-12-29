//! The alpha-to-coverage layer against a fake device.

use alloc::vec;
use alloc::vec::Vec;

use cx_core::graphics::vk::glsl::types::BIND_SAMPLED;
use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::ImageBinding;

use super::*;
use crate::fake::FakeDevice;
use crate::reflect::tests::{Decl, LOOSE_AT, T_INT, bare, module};
use crate::{TEST_SERIAL, status};

const DEPTH: ImageId = ImageId(900);
const HDR: ImageId = ImageId(902);
const REACT: ImageId = ImageId(903);
const RAW: SamplerId = SamplerId(6);
const RECT: Rect = Rect { x: 3, y: 4, w: 20, h: 10 };

fn arm_frame() -> CoverArm {
    CoverArm { w: 64, h: 32, requested: 4, limit: 8, has_tail: 1, knob: 1, last_try: 1, ..CoverArm::default() }
}

fn frame() -> CoverFrame {
    CoverFrame {
        depth: DEPTH,
        hdr: HDR,
        react: REACT,
        raw: RAW,
        stand_in: [ImageId(70), ImageId(71)],
        w: 64,
        h: 32,
        rect: RECT,
        seq: 1,
        ..CoverFrame::default()
    }
}

/// `cx_a2cseed_f` and `cx_a2cres_f`'s shapes: no block, their samplers; `block` gives the program an int.
fn load(s: &mut CoverState, dev: &FakeDevice, slot: u8, block: bool) -> u8 {
    let mut d = Decl::empty();
    if slot == SLOT_SEED {
        d.opaque("sampler2D", "uDepth", 0, BIND_SAMPLED);
    } else {
        d.opaque("sampler2DMS", "uColMs", 0, BIND_SAMPLED);
        d.opaque("sampler2DMS", "uDepthMs", 1, BIND_SAMPLED);
    }
    d.opaque("sampler2D", "uExtra", 2, BIND_SAMPLED);
    let fs = if block {
        d.loose("int", "uX", 1);
        module(LOOSE_AT, &[T_INT], &[0])
    } else {
        bare()
    };
    s.load_reflected(dev, slot, &d.source(&bare(), &fs), true)
}

fn arm(s: &mut CoverState, dev: &FakeDevice, f: &CoverArm) -> CoverOut {
    let mut o = CoverOut::default();
    s.arm(dev, f, &mut o);
    o
}

fn armed(dev: &FakeDevice, block: bool) -> CoverState {
    let mut s = CoverState::fresh(0);
    let o = arm(&mut s, dev, &arm_frame());
    assert_eq!((o.status, o.need), (status::NEED_PROGRAMS, 1 << SLOT_SEED | 1 << SLOT_RESOLVE));
    assert_eq!(load(&mut s, dev, SLOT_SEED, block), 0);
    assert_eq!(load(&mut s, dev, SLOT_RESOLVE, block), 0);
    let o = arm(&mut s, dev, &arm_frame());
    assert_eq!((o.status, o.samples), (status::READY, 4));
    assert!(!o.col.is_null() && !o.dep.is_null());
    s
}

fn call(s: &mut CoverState, dev: &FakeDevice, f: &CoverFrame, which: fn(&mut CoverState, &FakeDevice, &CoverFrame, &mut CoverOut)) -> CoverOut {
    let mut o = CoverOut::default();
    which(s, dev, f, &mut o);
    o
}

#[derive(Debug, PartialEq)]
enum Seen {
    Read(Vec<ImageId>),
    Viewport(Rect),
    Scissor(Rect),
    Pipe,
    Bind(usize, Vec<ImageBinding>),
    Pass(Vec<(ImageId, u8)>, Option<ImageId>),
    Block,
    Draw,
    End,
}

fn seen(bytes: i32) -> Vec<Seen> {
    let mut w = vec![0u64; bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
    let mut v = Vec::new();
    while let Some(c) = r.next().unwrap() {
        v.push(match c {
            Cmd::ReadImages { images, .. } => Seen::Read(images.to_vec()),
            Cmd::SetViewport(r) => Seen::Viewport(r),
            Cmd::SetScissor(r) => Seen::Scissor(r),
            Cmd::SetPipeline(_) => Seen::Pipe,
            Cmd::BindSet { uniforms, sampled, .. } => Seen::Bind(uniforms.len(), sampled.to_vec()),
            Cmd::BeginRenderPass { pass, colors } => Seen::Pass(
                colors.iter().map(|c| (c.image, c.load)).collect(),
                (pass.has_depth != 0).then_some(pass.depth.image),
            ),
            Cmd::UpdateBuffer { .. } => Seen::Block,
            Cmd::Draw(_) => Seen::Draw,
            Cmd::EndRenderPass => Seen::End,
            Cmd::End => break,
            _ => continue,
        });
    }
    v
}

#[test]
fn arming_makes_the_pair_and_both_pipelines_as_the_csharp_did() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let _ = armed(&dev, false);
    assert_eq!(dev.live("pipeline"), 2);
    let images = dev.s.borrow().images.clone();
    let (col, dep) = (&images[0], &images[1]);
    assert_eq!((col.0.as_str(), col.2.as_str(), dep.0.as_str(), dep.2.as_str()), ("vk a2c colour", "lane wide", "vk a2c depth", "lane second"));
    assert_eq!((col.1.fmt, col.1.samples, col.1.w, col.1.h), (Format::Rgba16F as u8, 4, 64, 32));
    assert_eq!(col.1.usage, (ImageUse::SAMPLED | ImageUse::COLOR_TARGET).bits());
    assert_eq!((dep.1.fmt, dep.1.usage), (Format::D32F as u8, (ImageUse::SAMPLED | ImageUse::DEPTH_TARGET).bits()));
    // the seed's pipeline is made last: the count baked in, depth always written, colour masked
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.targets.samples, p.targets.color_count, p.targets.depth), (4, 1, Format::D32F as u8));
    assert_eq!((p.depth.test, p.depth.write, p.depth.compare), (1, 1, CompareOp::Always as u8));
    assert_eq!(p.blend[0].masked, 15);
    assert!(!p.vs.is_null() && !p.fs.is_null());
}

#[test]
fn the_resolve_pipeline_composites_marks_the_mask_and_writes_nearer_depth() {
    let d = resolve_desc();
    assert_eq!((d.targets.color_count, d.targets.colors[0], d.targets.colors[1]), (2, Format::Rgba16F as u8, Format::R8 as u8));
    assert_eq!((d.targets.samples, d.targets.depth), (1, Format::D32F as u8));
    assert_eq!((d.depth.test, d.depth.write, d.depth.compare), (1, 1, CompareOp::GreaterEqual as u8));
    let b = d.blend[0];
    assert_eq!((b.enable, b.src_rgb, b.dst_rgb, b.src_a, b.dst_a, b.masked), (1, 1, 3, 0, 1, 0));
    let m = d.blend[1];
    assert_eq!((m.enable, m.src_rgb, m.dst_rgb, m.src_a, m.dst_a), (1, 1, 5, 1, 5));
    assert_eq!(d.raster.cull, CullMode::None as u8);
}

#[test]
fn the_count_halves_to_the_device_and_a_new_count_remakes_the_seed_and_the_pair() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev, false);
    let o = arm(&mut s, &dev, &CoverArm { requested: 8, limit: 2, ..arm_frame() });
    assert_eq!((o.status, o.samples), (status::READY, 2));
    assert_eq!((dev.live("pipeline"), dev.live("image")), (2, 2), "the old seed and pair went");
    assert_eq!(dev.s.borrow().last_pipe.unwrap().targets.samples, 2);
    let made = dev.s.borrow().images.len();
    let o = arm(&mut s, &dev, &CoverArm { requested: 8, limit: 2, w: 80, ..arm_frame() });
    assert_eq!(o.status, status::READY);
    assert_eq!((dev.s.borrow().images.len(), dev.live("image"), dev.live("pipeline")), (made + 2, 2, 2), "a resize remakes the pair only");
    let o = arm(&mut s, &dev, &CoverArm { requested: 8, limit: 2, w: 80, ..arm_frame() });
    assert_eq!((o.status, dev.s.borrow().images.len()), (status::READY, made + 2), "a fitting pair is kept");
}

#[test]
fn a_reload_keeps_the_pair_but_one_at_another_count_is_remade() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev, false);
    s.drop_programs(&dev);
    assert_eq!((dev.live("pipeline"), dev.live("image")), (0, 2));
    let o = arm(&mut s, &dev, &CoverArm { requested: 2, ..arm_frame() });
    assert_eq!(o.status, status::NEED_PROGRAMS);
    assert_eq!(o.samples, 0, "no pipelines at a count until they are made again");
    load(&mut s, &dev, SLOT_SEED, false);
    load(&mut s, &dev, SLOT_RESOLVE, false);
    let made = dev.s.borrow().images.len();
    let o = arm(&mut s, &dev, &CoverArm { requested: 2, ..arm_frame() });
    assert_eq!((o.status, o.samples), (status::READY, 2));
    assert_eq!(dev.s.borrow().images.len(), made + 2, "the 4x pair kept across the reload is not taken at 2x");
}

#[test]
fn an_idle_layer_gives_the_pair_back_and_a_capture_does_not_count() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev, false);
    let idle = CoverArm { has_tail: 0, ..arm_frame() };
    for _ in 1..IDLE_FRAMES {
        assert_eq!(arm(&mut s, &dev, &idle).status, status::IDLE);
        assert_eq!(arm(&mut s, &dev, &CoverArm { capturing: 1, ..idle }).status, status::IDLE);
    }
    assert_eq!(dev.live("image"), 2);
    let o = arm(&mut s, &dev, &CoverArm { knob: 0, ..arm_frame() });
    assert_eq!((o.status, o.samples), (status::IDLE, 4));
    assert_eq!((dev.live("image"), dev.live("pipeline")), (0, 2), "the pair goes, the pipelines stay");
    let o = arm(&mut s, &dev, &arm_frame());
    assert_eq!((o.status, dev.live("image")), (status::READY, 2));
}

#[test]
fn a_refused_pipeline_stands_the_layer_down_until_a_reload() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CoverState::fresh(0);
    load(&mut s, &dev, SLOT_SEED, false);
    load(&mut s, &dev, SLOT_RESOLVE, false);
    dev.refuse("vk a2c seed", Refusal::BadArg);
    let o = arm(&mut s, &dev, &arm_frame());
    assert_eq!((o.status, o.samples), (status::FAILED, 0));
    assert_eq!((dev.live("pipeline"), dev.live("shader"), dev.live("image")), (0, 0, 0));
    assert_eq!(arm(&mut s, &dev, &arm_frame()).status, status::FAILED, "not asked again");
    dev.s.borrow_mut().refuse.clear();
    s.drop_programs(&dev);
    assert_eq!(arm(&mut s, &dev, &arm_frame()).status, status::NEED_PROGRAMS);
}

#[test]
fn a_pipeline_that_is_tried_again_only_sits_its_frames_out() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CoverState::fresh(0);
    arm(&mut s, &dev, &arm_frame());
    for slot in [SLOT_SEED, SLOT_RESOLVE] {
        assert_eq!(load(&mut s, &dev, slot, false), 0);
    }
    for why in [Refusal::Later, Refusal::NotYet] {
        dev.refuse(LABELS[SLOT_SEED as usize], why);
        assert_eq!(arm(&mut s, &dev, &arm_frame()).status, status::FAILED, "{why:?}");
        dev.s.borrow_mut().refuse.clear();
    }
    assert_eq!(arm(&mut s, &dev, &arm_frame()).status, status::READY);
}

#[test]
fn a_refused_program_or_no_count_stands_down_too() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CoverState::fresh(0);
    dev.refuse("post test", Refusal::BadArg);
    assert_ne!(load(&mut s, &dev, SLOT_SEED, false), 0);
    load(&mut s, &dev, SLOT_RESOLVE, false);
    assert_eq!(arm(&mut s, &dev, &arm_frame()).status, status::FAILED);
    let dev = FakeDevice::new(2);
    let mut s = CoverState::fresh(0);
    assert_eq!(arm(&mut s, &dev, &CoverArm { limit: 1, ..arm_frame() }).status, status::FAILED);
    assert_eq!(arm(&mut s, &dev, &arm_frame()).status, status::FAILED, "until a reload");
}

#[test]
fn the_pair_asks_for_room_then_stands_down_when_refused() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CoverState::fresh(0);
    load(&mut s, &dev, SLOT_SEED, false);
    load(&mut s, &dev, SLOT_RESOLVE, false);
    dev.refuse("vk a2c depth", Refusal::NoRoom);
    let o = arm(&mut s, &dev, &CoverArm { last_try: 0, ..arm_frame() });
    assert_eq!(o.status, status::NEED_ROOM);
    assert_eq!(dev.live("image"), 0, "the half made went");
    let o = arm(&mut s, &dev, &arm_frame());
    assert_eq!(o.status, status::FAILED, "refused on the last try");
    assert_eq!((dev.live("image"), dev.live("pipeline")), (0, 0));
}

#[test]
fn the_run_records_reads_then_the_seed_then_the_resolve() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev, false);
    let a = arm(&mut s, &dev, &arm_frame());
    let f = frame();
    assert_eq!(call(&mut s, &dev, &f, CoverState::seed).status, status::FAILED, "the seed waits for the reads");

    let o = call(&mut s, &dev, &f, CoverState::reads);
    assert_eq!(o.status, status::RECORDED);
    assert_eq!(seen(o.bytes), [Seen::Read(vec![DEPTH])]);
    assert_eq!(dev.live("buffer"), 0, "no block, no arena");

    let o = call(&mut s, &dev, &f, CoverState::seed);
    assert_eq!((o.status, o.binds), (status::RECORDED, 1));
    let stand_in = ImageBinding { slot: 2, image: ImageId(70), sampler: RAW, mip: 0 };
    assert_eq!(
        seen(o.bytes),
        [
            Seen::Viewport(Rect { x: 0, y: 0, w: 64, h: 32 }),
            Seen::Scissor(RECT),
            Seen::Pipe,
            Seen::Bind(0, vec![ImageBinding { slot: 0, image: DEPTH, sampler: RAW, mip: 0 }, stand_in]),
            Seen::Draw,
        ]
    );

    let o = call(&mut s, &dev, &f, CoverState::resolve);
    assert_eq!((o.status, o.binds), (status::RECORDED, 1));
    assert_eq!(
        seen(o.bytes),
        [
            Seen::Read(vec![a.col, a.dep]),
            Seen::Pass(vec![(HDR, LoadOp::Load as u8), (REACT, LoadOp::Load as u8)], Some(DEPTH)),
            Seen::Viewport(Rect { x: 0, y: 0, w: 64, h: 32 }),
            Seen::Scissor(RECT),
            Seen::Pipe,
            Seen::Bind(
                0,
                vec![
                    ImageBinding { slot: 0, image: a.col, sampler: RAW, mip: 0 },
                    ImageBinding { slot: 1, image: a.dep, sampler: RAW, mip: 0 },
                    stand_in,
                ]
            ),
            Seen::Draw,
            Seen::End,
        ]
    );
    assert!(s.live);
    assert_eq!(call(&mut s, &dev, &CoverFrame { seq: 2, ..f }, CoverState::resolve).status, status::FAILED, "a new frame reads first");
}

#[test]
fn an_override_with_a_block_reads_zeros_written_ahead_of_the_pass() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev, true);
    let f = frame();
    let o = call(&mut s, &dev, &f, CoverState::reads);
    assert_eq!(o.status, status::RECORDED);
    assert_eq!(seen(o.bytes), [Seen::Block, Seen::Block, Seen::Read(vec![DEPTH])]);
    let o = call(&mut s, &dev, &f, CoverState::seed);
    assert!(matches!(&seen(o.bytes)[3], Seen::Bind(1, _)));
    let o = call(&mut s, &dev, &f, CoverState::resolve);
    let v = seen(o.bytes);
    assert!(!v.contains(&Seen::Block), "nothing written inside the pass");
    assert!(matches!(&v[5], Seen::Bind(1, _)));
}

#[test]
fn the_prewarm_builds_both_pipelines_and_a_refusal_leaves_the_frame_one_try() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CoverState::fresh(0);
    let mut o = CoverOut::default();
    s.warm(&dev, &CoverArm { knob: 0, ..arm_frame() }, &mut o);
    assert_eq!(o.status, status::IDLE);
    s.warm(&dev, &arm_frame(), &mut o);
    assert_eq!((o.status, o.need), (status::NEED_PROGRAMS, 3));
    load(&mut s, &dev, SLOT_SEED, false);
    load(&mut s, &dev, SLOT_RESOLVE, false);
    s.warm(&dev, &arm_frame(), &mut o);
    assert_eq!((o.status, o.samples, dev.live("pipeline"), dev.live("image")), (status::READY, 4, 2, 0));
    s.warm(&dev, &arm_frame(), &mut o);
    assert_eq!(o.status, status::IDLE, "already warm");
    assert_eq!(arm(&mut s, &dev, &arm_frame()).status, status::READY);
    assert_eq!(dev.live("pipeline"), 2, "the frame took the warmed pipelines");

    let dev = FakeDevice::new(2);
    let mut s = CoverState::fresh(0);
    load(&mut s, &dev, SLOT_SEED, false);
    load(&mut s, &dev, SLOT_RESOLVE, false);
    dev.refuse("vk a2c resolve", Refusal::BadArg);
    s.warm(&dev, &arm_frame(), &mut o);
    assert_eq!((o.status, dev.live("pipeline"), dev.live("shader")), (status::FAILED, 0, 0));
    s.warm(&dev, &arm_frame(), &mut o);
    assert_eq!(o.status, status::IDLE, "not again ahead");
    assert_eq!(arm(&mut s, &dev, &arm_frame()).status, status::NEED_PROGRAMS, "the frame still tries");
}

#[test]
fn another_device_starts_over_and_a_forgotten_one_is_not_taken_for_it() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev, false);
    let other = FakeDevice::new(2);
    let o = arm(&mut s, &other, &arm_frame());
    assert_eq!((o.status, o.samples), (status::NEED_PROGRAMS, 0));
    s.forget(2);
    assert_eq!(s.key, 0);
}
