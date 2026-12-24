//! The bloom levels and the compute chain against a fake device.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::Format;

use super::*;
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

fn frame(w: i32, h: i32, compute: bool) -> BloomFrame {
    BloomFrame {
        src: ImageId(900),
        src_w: w,
        src_h: h,
        dst_w: w,
        dst_h: h,
        max_invocations: 1024,
        fmt: Format::Rgba16F as u8,
        compute: u8::from(compute),
        thresh: [1.0, 0.5],
        exposure: 1.0,
        ..BloomFrame::default()
    }
}

fn rec(s: &mut BloomState, dev: &FakeDevice, f: &BloomFrame) -> BloomOut {
    let mut out = BloomOut::default();
    s.record(dev, f, &mut out);
    out
}

fn run(s: &mut BloomState, dev: &FakeDevice, f: &BloomFrame) -> BloomOut {
    let out = rec(s, dev, f);
    if out.status != status::NEED_PROGRAMS {
        return out;
    }
    assert_eq!(out.need, 1 << SLOT_CHAIN);
    assert_eq!(s.load_program(dev, SLOT_CHAIN, &[1; 8], &[], true), 0);
    rec(s, dev, f)
}

#[derive(Debug, PartialEq)]
enum Seen {
    Pipe(PipelineId),
    Bind(ImageId, ImageId),
    Push(Push),
    Dispatch(i32, i32),
}

fn seen(out: &BloomOut) -> Vec<Seen> {
    let mut w = vec![0u64; out.bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
    let mut v = Vec::new();
    while let Some(c) = r.next().unwrap() {
        v.push(match c {
            Cmd::SetPipeline(p) => Seen::Pipe(p),
            Cmd::BindSet { sampled, storage_images, .. } => Seen::Bind(sampled[0].image, storage_images[0].image),
            Cmd::PushConstants { bytes, .. } => Seen::Push(bytemuck::pod_read_unaligned(bytes)),
            Cmd::Dispatch(d) => Seen::Dispatch(d.x, d.y),
            other => panic!("unexpected {other:?}"),
        });
    }
    v
}

#[test]
fn idle_without_a_format_or_a_scene() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = BloomState::fresh(0);
    assert_eq!(rec(&mut s, &dev, &BloomFrame { fmt: 0, ..frame(64, 64, true) }).status, status::IDLE);
    assert_eq!(rec(&mut s, &dev, &BloomFrame { src: ImageId::NULL, ..frame(64, 64, true) }).status, status::IDLE);
    assert_eq!(dev.live("image"), 0);
}

/// A fragment bloom stage as the shim hands it over: `int uLod; vec2 uTexel; int uFirst; vec2 uThresh; float
/// uExposure;` (the vec2s laid out as vec4s, which the writes fit) and `uSrc` at binding 0.
fn load_stage(s: &mut BloomState, dev: &FakeDevice, slot: u8) -> u8 {
    use crate::reflect::tests::{Decl, LOOSE_AT, T_FLOAT, T_INT, T_VEC4, bare, module};
    let mut d = Decl::empty();
    for (ty, name) in [("int", "uLod"), ("vec2", "uTexel"), ("int", "uFirst"), ("vec2", "uThresh"), ("float", "uExposure")] {
        d.loose(ty, name, 1);
    }
    d.opaque("sampler2D", "uSrc", 0, cx_core::graphics::vk::glsl::types::BIND_SAMPLED);
    let fs = module(LOOSE_AT, &[T_INT, T_VEC4, T_INT, T_VEC4, T_FLOAT], &[0, 16, 32, 48, 64]);
    s.load_reflected(dev, slot, &d.source(&bare(), &fs), true)
}

/// What the fragment chain draws: each draw's target, what it samples, its blend (by pipeline) and its block's
/// `uTexel` and `uFirst`.
fn draws(out: &BloomOut) -> Vec<(ImageId, ImageId, PipelineId, [f32; 2], i32)> {
    let mut w = vec![0u64; out.bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
    let (mut v, mut block, mut into, mut pipe) = (Vec::new(), Vec::new(), ImageId::NULL, PipelineId::NULL);
    while let Some(c) = r.next().unwrap() {
        match c {
            Cmd::UpdateBuffer { bytes, .. } => block = bytes.to_vec(),
            Cmd::BeginRenderPass { colors, .. } => into = colors[0].image,
            Cmd::SetPipeline(p) => pipe = p,
            Cmd::BindSet { sampled, .. } => {
                let f = |at: usize| f32::from_le_bytes(block[at..at + 4].try_into().unwrap());
                let first = i32::from_le_bytes(block[32..36].try_into().unwrap());
                v.push((into, sampled[0].image, pipe, [f(16), f(20)], first));
            }
            _ => {}
        }
    }
    v
}

#[test]
fn the_fragment_chain_asks_for_both_stages_then_draws_down_and_up() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = BloomState::fresh(0);
    let f = frame(64, 80, false);
    let out = rec(&mut s, &dev, &f);
    assert_eq!((out.status, out.need, out.levels), (status::NEED_PROGRAMS, 1 << SLOT_DOWN | 1 << SLOT_UP, 3));
    assert_eq!(load_stage(&mut s, &dev, SLOT_DOWN), 0);
    assert_eq!(rec(&mut s, &dev, &f).need, 1 << SLOT_UP, "only the stage still missing is asked for");
    assert_eq!(load_stage(&mut s, &dev, SLOT_UP), 0);
    let out = rec(&mut s, &dev, &f);
    assert_eq!((out.status, out.computed, out.binds), (status::RECORDED, 0, 5));
    let [l0, l1, l2] = [out.level[0], out.level[1], out.level[2]];
    let d = draws(&out);
    let (down, up) = (d[0].2, d[3].2);
    assert_ne!(down, up, "the upsample adds: a pipeline of its own");
    assert_eq!(d, vec![
        (l0, ImageId(900), down, [1.0 / 64.0, 1.0 / 80.0], 1),
        (l1, l0, down, [1.0 / 32.0, 1.0 / 40.0], 0),
        (l2, l1, down, [1.0 / 16.0, 1.0 / 20.0], 0),
        (l1, l2, up, [1.0 / 8.0, 1.0 / 10.0], 0),
        (l0, l1, up, [1.0 / 16.0, 1.0 / 20.0], 0),
    ]);
    assert_eq!(dev.live("buffer"), 1, "one arena for every block");
}

#[test]
fn a_refused_fragment_stage_resolves_the_frame_without_bloom() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = BloomState::fresh(0);
    let f = frame(64, 64, false);
    assert_eq!(rec(&mut s, &dev, &f).status, status::NEED_PROGRAMS);
    assert_eq!(load_stage(&mut s, &dev, SLOT_DOWN), 0);
    assert_ne!(s.load_reflected(&dev, SLOT_UP, &crate::reflect::Source { vs: &[], fs: &[], loose: &[], opaques: &[], names: &[], label: "up" }, true), 0);
    assert_eq!(rec(&mut s, &dev, &f).status, status::FAILED, "not the black frame C# gave a refused stage");
    s.drop_programs(&dev);
    assert_eq!(rec(&mut s, &dev, &f).need, 1 << SLOT_DOWN | 1 << SLOT_UP, "a reload asks again");
    assert_eq!(dev.live("shader"), 0);
}

#[test]
fn a_fragment_draw_that_waits_resolves_the_frame_without_bloom() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = BloomState::fresh(0);
    let f = frame(64, 64, false);
    assert_eq!(rec(&mut s, &dev, &f).status, status::NEED_PROGRAMS);
    for slot in [SLOT_DOWN, SLOT_UP] {
        assert_eq!(load_stage(&mut s, &dev, slot), 0);
    }
    dev.refuse("post test", Refusal::NotYet);
    let out = rec(&mut s, &dev, &f);
    assert_eq!((out.status, out.bytes), (status::FAILED, 0), "the resolve would add levels nothing wrote");
    dev.s.borrow_mut().refuse.clear();
    let out = rec(&mut s, &dev, &f);
    assert_eq!((out.status, out.binds), (status::RECORDED, 5), "with no reload");
}

#[test]
fn the_levels_alone_when_the_shim_draws_fragments() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = BloomState::fresh(0);
    let out = rec(&mut s, &dev, &frame(64, 64, false));
    assert_eq!((out.status, out.computed, out.bytes, out.levels), (status::NEED_PROGRAMS, 0, 0, 3));
    assert_eq!(out.size[..3], [[32, 32], [16, 16], [8, 8]]);
    assert!(out.level[3..].iter().all(|l| l.is_null()));
    assert_eq!(dev.live("pipeline"), 0, "no compute stage is asked for");
    let imgs = dev.s.borrow().images.clone();
    let (_, d0, a0) = imgs.iter().find(|i| i.0 == "vk bloom 0").cloned().unwrap();
    let (_, d1, a1) = imgs.iter().find(|i| i.0 == "vk bloom 1").cloned().unwrap();
    assert_eq!((d0.w, d0.fmt, a0.as_str(), a1.as_str()), (32, Format::Rgba16F as u8, "lane weight", ""));
    assert_eq!(d0.usage, (LEVEL_USE | ImageUse::COPY_SRC).bits(), "level 0 is copied out");
    assert_eq!(d1.usage, LEVEL_USE.bits());
}

#[test]
fn the_compute_chain_goes_down_then_up() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = BloomState::fresh(0);
    let f = frame(64, 80, true);
    let out = run(&mut s, &dev, &f);
    assert_eq!((out.status, out.computed, out.group, out.levels, out.binds), (status::RECORDED, 1, 16, 3, 5));
    let [l0, l1, l2] = [out.level[0], out.level[1], out.level[2]];
    let pipe = s.prog.id().unwrap();
    let push = |texel: [f32; 2], first, up| Seen::Push(Push { texel, thresh: [1.0, 0.5], exposure: 1.0, first, up });
    assert_eq!(seen(&out), vec![
        Seen::Pipe(pipe),
        Seen::Bind(ImageId(900), l0), push([1.0 / 64.0, 1.0 / 80.0], 1, 0), Seen::Dispatch(2, 3),
        Seen::Bind(l0, l1), push([1.0 / 32.0, 1.0 / 40.0], 0, 0), Seen::Dispatch(1, 2),
        Seen::Bind(l1, l2), push([1.0 / 16.0, 1.0 / 20.0], 0, 0), Seen::Dispatch(1, 1),
        Seen::Bind(l2, l1), push([1.0 / 8.0, 1.0 / 10.0], 0, 1), Seen::Dispatch(1, 2),
        Seen::Bind(l1, l0), push([1.0 / 16.0, 1.0 / 20.0], 0, 1), Seen::Dispatch(2, 3),
    ]);
}

#[test]
fn the_tile_follows_the_device_and_rebuilds_the_stage() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = BloomState::fresh(0);
    assert_eq!(run(&mut s, &dev, &frame(64, 64, true)).group, 16);
    let _ = seen(&run(&mut s, &dev, &frame(64, 64, true)));
    let narrow = BloomFrame { max_invocations: 128, ..frame(64, 64, true) };
    let out = rec(&mut s, &dev, &narrow);
    assert_eq!((out.status, out.group), (status::NEED_PROGRAMS, 8), "a stage built for 16 does not count groups by 8");
    assert_eq!(dev.live("pipeline"), 0);
    let out = run(&mut s, &dev, &narrow);
    assert_eq!((out.status, out.computed), (status::RECORDED, 1));
    let _ = seen(&out);
}

#[test]
fn a_resize_remakes_the_levels_and_keeps_none_behind() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = BloomState::fresh(0);
    assert_eq!(rec(&mut s, &dev, &frame(4096, 4096, false)).levels, 6);
    assert_eq!(dev.live("image"), 6);
    assert_eq!(rec(&mut s, &dev, &frame(64, 64, false)).levels, 3);
    assert_eq!(dev.live("image"), 3);
    let half = BloomFrame { half: 1, dst_w: 2560, dst_h: 1440, ..frame(2560, 1440, false) };
    let out = rec(&mut s, &dev, &half);
    assert_eq!((out.base, out.size[0]), ([1280, 720], [640, 360]), "post.halfres past 1080p bases the chain on half the display");
}

#[test]
fn a_refused_level_asks_for_room_then_resolves_without_bloom() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = BloomState::fresh(0);
    dev.refuse("vk bloom 2", Refusal::NoRoom);
    assert_eq!(rec(&mut s, &dev, &frame(64, 64, true)).status, status::NEED_ROOM);
    assert_eq!(dev.live("image"), 0, "a half chain is never kept");
    let last = BloomFrame { last_try: 1, ..frame(64, 64, true) };
    assert_eq!(rec(&mut s, &dev, &last).status, status::FAILED);
    dev.s.borrow_mut().refuse.clear();
    assert_eq!(rec(&mut s, &dev, &frame(64, 64, true)).status, status::FAILED, "not asked again at that size");
    assert_eq!(dev.live("image"), 0);
    assert_eq!(rec(&mut s, &dev, &frame(128, 64, false)).status, status::NEED_PROGRAMS, "another size is asked");
}

#[test]
fn a_refused_stage_leaves_the_chain_to_fragments_until_a_reload() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = BloomState::fresh(0);
    assert_eq!(rec(&mut s, &dev, &frame(64, 64, true)).status, status::NEED_PROGRAMS);
    dev.refuse("bloom compute", Refusal::Driver);
    assert_ne!(s.load_program(&dev, SLOT_CHAIN, &[1; 8], &[], true), 0);
    let out = rec(&mut s, &dev, &frame(64, 64, true));
    assert_eq!((out.status, out.need, out.levels), (status::NEED_PROGRAMS, 1 << SLOT_DOWN | 1 << SLOT_UP, 3), "the fragments draw instead");
    dev.s.borrow_mut().refuse.clear();
    s.drop_programs(&dev);
    assert_eq!(rec(&mut s, &dev, &frame(64, 64, true)).status, status::NEED_PROGRAMS);
    assert_eq!(s.load_program(&dev, 7, &[1; 8], &[], true), status::BAD_SLOT);
}

#[test]
fn a_new_device_starts_over() {
    let _serial = TEST_SERIAL.lock();
    let (a, b) = (FakeDevice::new(1), FakeDevice::new(2));
    let mut s = BloomState::fresh(0);
    let _ = seen(&run(&mut s, &a, &frame(64, 64, true)));
    let out = rec(&mut s, &b, &frame(64, 64, true));
    assert_eq!(out.status, status::NEED_PROGRAMS);
    assert_eq!(b.live("image"), 3);
    s.forget(2);
    assert_eq!(s.key, 0);
}

#[test]
fn an_override_of_a_fragment_stage_gets_the_frames_blocks() {
    use crate::reflect::tests::{Decl, LOOSE_AT, T_INT, bare, module};
    use cx_core::graphics::vk::glsl::types::{BIND_SAMPLED, BIND_UNIFORM_BLOCK};
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = BloomState::fresh(0);
    let f = BloomFrame { engine: BufferBinding { slot: 0, buffer: BufferId(4), offset: 256, bytes: 64 }, impulses: BufferId(5), ..frame(64, 80, false) };
    assert_eq!(rec(&mut s, &dev, &f).status, status::NEED_PROGRAMS);
    for slot in [SLOT_DOWN, SLOT_UP] {
        let mut d = Decl::empty();
        d.loose("int", "uLod", 1);
        d.opaque("sampler2D", "uSrc", 0, BIND_SAMPLED);
        d.opaque("", "CxEngine", ENGINE_SLOT, BIND_UNIFORM_BLOCK);
        d.opaque("", "CxImpulses", IMPULSES_SLOT, BIND_UNIFORM_BLOCK);
        let fs = module(LOOSE_AT, &[T_INT], &[0]);
        assert_eq!(s.load_reflected(&dev, slot, &d.source(&bare(), &fs), true), 0);
    }
    let out = rec(&mut s, &dev, &f);
    let mut w = vec![0u64; out.bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
    let mut sets = 0;
    while let Some(c) = r.next().unwrap() {
        if let Cmd::BindSet { uniforms, .. } = c {
            let at = |slot| uniforms.iter().find(|u| u.slot == slot).map(|u| (u.buffer, u.offset));
            assert_eq!((at(ENGINE_SLOT), at(IMPULSES_SLOT)), (Some((BufferId(4), 256)), Some((BufferId(5), 0))));
            sets += 1;
        }
    }
    assert_eq!(sets, 5, "every level's draw, none sat out");
}
