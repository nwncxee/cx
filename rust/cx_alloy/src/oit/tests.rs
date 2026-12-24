//! The OIT composite and the foliage's light walk against a fake device.

use alloc::vec;
use alloc::vec::Vec;

use cx_core::alloy::pass::oit::{DISPLAY_FIRST_AND_HOSTED, DISPLAY_HOSTED, DISPLAY_NONE};
use cx_core::graphics::vk::glsl::types::BIND_SAMPLED;
use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::BufferBinding;

use super::*;
use crate::deferred::DEFERRED;
use crate::fake::FakeDevice;
use crate::reflect::tests::{Decl, LOOSE_AT, T_INT, bare, module};
use crate::{TEST_SERIAL, status};

const ACCUM: ImageId = ImageId(900);
const REVEAL: ImageId = ImageId(901);
const HDR: ImageId = ImageId(902);
const REACT: ImageId = ImageId(903);
const RAW: SamplerId = SamplerId(6);

fn frame() -> OitFrame {
    OitFrame {
        accum: ACCUM,
        reveal: REVEAL,
        hdr: HDR,
        react: REACT,
        raw: RAW,
        stand_in: [ImageId(70), ImageId(71)],
        w: 100,
        h: 50,
        seq: 1,
        group: 16,
        drew: 1,
        blend_depth: 1,
        oit_disp: 1,
        react_wanted: 1,
        last_try: 1,
        ..OitFrame::default()
    }
}

/// `cx_oitresolve_f`'s shape: `uViz` and `uBlendDepth` in its block, the pair sampled.
fn load(s: &mut OitState, dev: &FakeDevice, slot: u8) -> u8 {
    let mut d = Decl::empty();
    d.loose("int", "uViz", 1);
    d.loose("int", "uBlendDepth", 1);
    d.opaque("sampler2D", "uAccum", 1, BIND_SAMPLED);
    d.opaque("sampler2D", "uReveal", 2, BIND_SAMPLED);
    let fs = module(LOOSE_AT, &[T_INT, T_INT], &[0, 4]);
    s.load_reflected(dev, slot, &d.source(&bare(), &fs), true)
}

fn armed(dev: &FakeDevice) -> OitState {
    let mut s = OitState::fresh(0);
    let mut o = OitOut::default();
    s.arm(dev, &mut o);
    assert_eq!((o.status, o.need), (status::NEED_PROGRAMS, 1 << SLOT_RESOLVE));
    assert_eq!(load(&mut s, dev, SLOT_RESOLVE), 0);
    s.arm(dev, &mut o);
    assert_eq!(o.status, status::READY);
    s
}

fn rec(s: &mut OitState, dev: &FakeDevice, f: &OitFrame) -> OitOut {
    let mut o = OitOut::default();
    s.resolve(dev, f, &mut o);
    o
}

#[derive(Debug, PartialEq)]
enum Seen {
    Read(Vec<ImageId>),
    Pipe,
    Bind(Vec<ImageBinding>, Vec<ImageBinding>),
    Push(Vec<u8>),
    Dispatch(i32, i32),
    Pass(Vec<(ImageId, u8)>),
    Block(Vec<u8>),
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
            Cmd::SetPipeline(_) => Seen::Pipe,
            Cmd::BindSet { sampled, storage_images, .. } => Seen::Bind(sampled.to_vec(), storage_images.to_vec()),
            Cmd::PushConstants { bytes, .. } => Seen::Push(bytes.to_vec()),
            Cmd::Dispatch(d) => Seen::Dispatch(d.x, d.y),
            Cmd::BeginRenderPass { colors, .. } => Seen::Pass(colors.iter().map(|c| (c.image, c.load)).collect()),
            Cmd::UpdateBuffer { bytes, .. } => Seen::Block(bytes.to_vec()),
            Cmd::Draw(_) => Seen::Draw,
            Cmd::EndRenderPass => Seen::End,
            Cmd::End => break,
            _ => continue,
        });
    }
    v
}

#[test]
fn arming_makes_the_composite_and_both_its_pipelines() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let _ = armed(&dev);
    assert_eq!(dev.live("pipeline"), 2, "the reveal blend and the visualisers' plain one, each with the mask beside");
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!(p.targets.color_count, 2);
    assert_eq!((p.targets.colors[0], p.targets.colors[1]), (Format::Rgba16F as u8, Format::R8 as u8));
    assert_eq!((p.blend[0].enable, p.blend[1].src_rgb, p.blend[1].dst_rgb), (0, 1, 5));
}

#[test]
fn a_refused_composite_stands_the_pair_down_until_a_reload() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = OitState::fresh(0);
    assert_eq!(load(&mut s, &dev, SLOT_RESOLVE), 0);
    dev.refuse("post test", Refusal::BadArg);
    let mut o = OitOut::default();
    s.arm(&dev, &mut o);
    assert_eq!(o.status, status::FAILED, "its pipeline refused");
    s.arm(&dev, &mut o);
    assert_eq!(o.status, status::FAILED, "not asked again");
    assert_eq!(rec(&mut s, &dev, &OitFrame { oit_out: 1, ..frame() }).status, status::FAILED);
    s.drop_programs(&dev);
    s.arm(&dev, &mut o);
    assert_eq!(o.status, status::NEED_PROGRAMS);
}

#[test]
fn a_composite_the_device_builds_again_sits_out_only_until_it_has() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = OitState::fresh(0);
    assert_eq!(load(&mut s, &dev, SLOT_RESOLVE), 0);
    dev.refuse("post test", Refusal::NotYet);
    let mut o = OitOut::default();
    s.arm(&dev, &mut o);
    assert_eq!((o.status, s.resolve_failed), (status::IDLE, false));
    dev.s.borrow_mut().refuse.clear();
    s.arm(&dev, &mut o);
    assert_eq!(o.status, status::READY, "with no reload");
}

#[test]
fn a_fused_mask_the_device_builds_again_leaves_the_graphics_composite_one_frame() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev);
    assert_eq!(s.load_program(&dev, SLOT_COMPOSITE, &[1; 8], &[], true), 0);
    assert_eq!(load(&mut s, &dev, SLOT_REACT), 0);
    dev.refuse("post test", Refusal::NotYet);
    let o = rec(&mut s, &dev, &frame());
    assert_eq!((o.status, o.path), (status::RECORDED, PATH_GRAPHICS));
    let _ = seen(o.bytes);
    dev.s.borrow_mut().refuse.clear();
    let o = rec(&mut s, &dev, &frame());
    assert_eq!((o.status, s.fused_failed), (status::RECORDED, false));
    assert_ne!(o.path, PATH_GRAPHICS);
    let _ = seen(o.bytes);
}

#[test]
fn nothing_drawn_composites_nothing_and_brackets_only_the_batches_that_sat_out() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev);
    let o = rec(&mut s, &dev, &OitFrame { drew: 0, ..frame() });
    assert_eq!((o.status, o.path, o.display, o.bytes), (status::IDLE, PATH_NONE, DISPLAY_NONE, 0));
    let o = rec(&mut s, &dev, &OitFrame { drew: 0, oit_out: 2, ..frame() });
    assert_eq!((o.status, o.display), (status::IDLE, DISPLAY_HOSTED));
}

#[test]
fn an_unbroken_pair_composites_in_compute_with_the_mask_drawn_beside() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev);
    let o = rec(&mut s, &dev, &frame());
    assert_eq!((o.status, o.need), (status::NEED_PROGRAMS, 1 << SLOT_COMPOSITE | 1 << SLOT_REACT));
    assert_eq!(s.load_program(&dev, SLOT_COMPOSITE, &[1; 8], &[], true), 0);
    assert_eq!(load(&mut s, &dev, SLOT_REACT), 0);
    let o = rec(&mut s, &dev, &OitFrame { w: 33, ..frame() });
    assert_eq!((o.status, o.path, o.display, o.binds), (status::RECORDED, PATH_FUSED, DISPLAY_NONE, 2));
    let v = seen(o.bytes);
    let fused = [
        Seen::Read(vec![ACCUM, REVEAL]),
        Seen::Pipe,
        Seen::Bind(
            vec![
                ImageBinding { slot: 0, image: ACCUM, sampler: RAW, mip: 0 },
                ImageBinding { slot: 1, image: REVEAL, sampler: RAW, mip: 0 },
            ],
            vec![ImageBinding { slot: 0, image: HDR, ..ImageBinding::default() }],
        ),
        Seen::Push(1i32.to_le_bytes().to_vec()),
        Seen::Dispatch(3, 4),
    ];
    assert_eq!(v[..5], fused);
    assert!(matches!(&v[5], Seen::Block(b) if b[4..8] == 1i32.to_le_bytes()), "uBlendDepth: {:?}", v[5]);
    assert_eq!(v[6], Seen::Pass(vec![(REACT, LoadOp::Load as u8)]));
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.targets.color_count, p.targets.colors[0], p.blend[0].src_rgb, p.blend[0].dst_rgb), (1, Format::R8 as u8, 1, 5));

    let o = rec(&mut s, &dev, &OitFrame { react_wanted: 0, oit_disp: 0, ..frame() });
    let v = seen(o.bytes);
    assert_eq!((o.binds, v.len()), (1, 5), "no mask without FSR or TAA");
    assert_eq!(v[3], Seen::Push(0i32.to_le_bytes().to_vec()));
}

#[test]
fn a_broken_pair_or_a_visualiser_composites_in_one_graphics_pass_into_both_targets() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev);
    let o = rec(&mut s, &dev, &OitFrame { oit_out: 3, ..frame() });
    assert_eq!((o.status, o.path, o.display, o.binds), (status::RECORDED, PATH_GRAPHICS, DISPLAY_FIRST_AND_HOSTED, 1));
    let v = seen(o.bytes);
    assert_eq!(v[0], Seen::Read(vec![ACCUM, REVEAL]));
    assert!(matches!(&v[1], Seen::Block(b) if b[0..4] == 0i32.to_le_bytes() && b[4..8] == 1i32.to_le_bytes()));
    assert_eq!(v[2], Seen::Pass(vec![(HDR, LoadOp::Load as u8), (REACT, LoadOp::Load as u8)]));
    assert!(v.contains(&Seen::Draw));
    assert_eq!(dev.live("pipeline"), 2, "the armed pipeline, no new one");

    let o = rec(&mut s, &dev, &OitFrame { drew: 0, viz: 2, oit_disp: 0, ..frame() });
    assert_eq!((o.status, o.path, o.display), (status::RECORDED, PATH_GRAPHICS, DISPLAY_NONE));
    assert!(matches!(&seen(o.bytes)[1], Seen::Block(b) if b[0..4] == 2i32.to_le_bytes()), "uViz");
    assert_eq!(dev.live("pipeline"), 2);
}

#[test]
fn a_refused_fused_stage_falls_back_to_the_graphics_composite_for_the_session() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev);
    assert_ne!(s.load_program(&dev, SLOT_COMPOSITE, &[], &[], true), 0);
    assert_eq!(load(&mut s, &dev, SLOT_REACT), 0);
    let o = rec(&mut s, &dev, &frame());
    assert_eq!((o.status, o.path, o.display), (status::RECORDED, PATH_GRAPHICS, DISPLAY_FIRST_AND_HOSTED));
    let _ = seen(o.bytes);
    assert!(s.fused_failed);
    s.drop_programs(&dev);
    assert!(!s.fused_failed, "a reload tries again");
}

#[test]
fn a_full_arena_asks_for_room_before_the_last_try() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev);
    dev.refuse("vk oit blocks", Refusal::NoRoom);
    let f = OitFrame { oit_out: 1, last_try: 0, ..frame() };
    assert_eq!(rec(&mut s, &dev, &f).status, status::NEED_ROOM);
    assert_eq!(rec(&mut s, &dev, &OitFrame { last_try: 1, ..f }).status, status::FAILED);
}

#[test]
fn the_foliage_walk_writes_the_deferred_block_then_lights_the_pair() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = OitState::fresh(0);
    let mut d = DEFERRED.lock();
    d.forget(1);
    let f = FoliageFrame {
        view: DeferredView { rect: [0, 0, 40, 17], ..DeferredView::default() },
        albedo: ImageId(910),
        normal: ImageId(911),
        w: 40,
        h: 17,
        lights: 5,
        tiles_knob: 1,
        table: 1,
        ..FoliageFrame::default()
    };
    let ubo = [BufferBinding::default()];
    let set = Bindings { uniforms: &ubo, storage: &[], sampled: &[], storage_images: &[] };
    let mut o = OitOut::default();
    s.foliage(&dev, &d, &f, &set, &mut o);
    assert_eq!((o.status, o.need), (status::NEED_PROGRAMS, 1 << SLOT_FOLIAGE));
    assert_eq!(s.load_program(&dev, SLOT_FOLIAGE, &[1; 8], &[], true), 0);
    s.foliage(&dev, &d, &f, &set, &mut o);
    assert_eq!(o.status, status::FAILED, "no block made");
    assert_eq!(d.block(&dev, true).status, status::READY);
    s.foliage(&dev, &d, &f, &set, &mut o);
    assert_eq!((o.status, o.binds), (status::RECORDED, 1));
    let v = seen(o.bytes);
    let Seen::Block(b) = &v[0] else { panic!("{v:?}") };
    let blk: crate::deferred::DeferredBlock = bytemuck::pod_read_unaligned(b);
    let want = cx_core::alloy::pass::deferred::tiles(true, true, 5);
    assert_eq!((blk.tiles, blk.light_count, blk.sh_size, blk.sh_res, blk.rect), (want, 5, [0, 0], 0, [0, 0, 40, 17]));
    assert_eq!(v[1..], [Seen::Read(vec![ImageId(910), ImageId(911)]), Seen::Pipe, Seen::Bind(vec![], vec![]), Seen::Dispatch(3, 2)]);
    s.foliage(&dev, &d, &FoliageFrame { wave: 1, ..f }, &set, &mut o);
    assert_eq!((o.status, o.need), (status::NEED_PROGRAMS, 1 << SLOT_FOLIAGE_WAVE));
    d.forget(1);
}

#[test]
fn slots_out_of_range_are_refused_and_the_mirrors_keep_their_size() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = OitState::fresh(0);
    assert_eq!(s.load_program(&dev, SLOT_RESOLVE, &[1; 8], &[], true), status::BAD_SLOT);
    assert_eq!(s.load_program(&dev, SLOTS as u8, &[1; 8], &[], true), status::BAD_SLOT);
    assert_eq!(load(&mut s, &dev, SLOT_COMPOSITE), status::BAD_SLOT);
    assert_eq!(size_of::<OitFrame>(), 60);
    assert_eq!(size_of::<FoliageFrame>(), 248);
    assert_eq!(size_of::<OitOut>(), 12);
}
