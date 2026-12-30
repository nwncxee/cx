//! The lightmap pass against a fake device: what it makes and keeps, and what it records.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::ShaderId;

use super::*;
use crate::colour::plan::{class, sampled, ubo};
use crate::colour::{FrameBinds, PlanEntry, Stages};
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

const ARENA: BufferId = BufferId(900);

fn take(out: &LightmapOut) -> Vec<u64> {
    let mut words = vec![0u64; out.bytes as usize / 8];
    if out.bytes > 0 {
        assert!(encoded::take(bytemuck::cast_slice_mut(&mut words)));
    }
    words
}

fn cmds(words: &[u64]) -> Vec<Cmd<'_>> {
    let mut r = Reader::new(bytemuck::cast_slice(words)).unwrap();
    let mut v = Vec::new();
    while let Some(c) = r.next().unwrap() {
        v.push(c);
    }
    v
}

/// A pass with its scratch at `cols` and `layers` pages, made on `dev`.
fn armed(dev: &FakeDevice, cols: i32, layers: i32) -> LightmapState {
    let mut s = LightmapState::fresh(0);
    let mut o = LightmapOut::default();
    s.ensure(dev, 1024, false, &mut o);
    assert_eq!(o.status, status::READY);
    s.scratch(dev, cols, false, &mut o);
    assert_eq!(o.status, status::READY);
    s.grow(dev, layers, false, false, false, &mut o);
    assert_eq!(o.status, status::READY);
    s
}

#[test]
fn the_scratch_is_made_whole_or_not_at_all() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = LightmapState::fresh(0);
    let mut o = LightmapOut::default();
    dev.refuse("vk lightmap scratch depth", Refusal::NoRoom);
    s.scratch(&dev, HALF, false, &mut o);
    assert_eq!((o.status, o.room), (status::NEED_ROOM, 1));
    assert_eq!(dev.live("image"), 0, "the planes made before the refusal went back");
    s.scratch(&dev, HALF, true, &mut o);
    assert_eq!((o.status, o.room), (status::FAILED, 1), "the last try's refusal is the room's");
    dev.s.borrow_mut().refuse.clear();
    s.scratch(&dev, HALF, false, &mut o);
    assert_eq!(o.status, status::READY);
    assert_eq!(dev.live("image"), 6);
    let v = s.view();
    assert_eq!(v.cols, HALF);
    let blocks = dev.s.borrow().images.iter().find(|i| i.0 == "vk lightmap blocks A").unwrap().1;
    assert_eq!((blocks.w, blocks.h, blocks.fmt), (HALF / 4, 1024, Format::Rgba32Ui as u8));
    s.scratch(&dev, HALF, false, &mut o);
    assert_eq!(dev.live("image"), 6, "the same size is kept");
    s.scratch(&dev, PAGE, false, &mut o);
    assert_eq!((dev.live("image"), s.view().cols), (6, PAGE), "another size is remade");
    s.free_scratch(&dev);
    assert_eq!((dev.live("image"), s.view().cols), (0, 0));
}

const HALF: i32 = cx_core::alloy::pass::lightmap_gpu::HALF_COLS;

#[test]
fn a_grown_pool_carries_its_layers_and_clears_the_new_ones() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev, HALF, 2);
    let old = s.view().pages;
    let mut o = LightmapOut::default();
    s.grow(&dev, 4, true, false, false, &mut o);
    assert_eq!((o.status, o.kept, o.cleared), (status::RECORDED, 2, 1));
    let w = take(&o);
    let v = cmds(&w);
    let copies: Vec<_> = v.iter().filter_map(|c| if let Cmd::CopyImage(c) = c { Some((c.src, c.to.z, c.w)) } else { None }).collect();
    assert_eq!(copies.len(), 6);
    assert_eq!(copies[2], (old[2], 0, 2048), "plane C at half size");
    let clears: Vec<_> = v.iter().filter_map(|c| if let Cmd::BeginRenderPass { colors, .. } = c { Some(colors[0].layer) } else { None }).collect();
    assert_eq!(clears, vec![2, 3], "only the new layers clear");
    assert_eq!(dev.live("image"), 3 + 3 + 6, "the old arrays live through the frame");
    s.frame(&dev);
    assert_eq!(dev.live("image"), 3 + 6);
    // a re-pack from zero: nothing carried, every layer cleared
    s.grow(&dev, 5, true, true, false, &mut o);
    assert_eq!((o.kept, o.cleared), (0, 1));
    let w = take(&o);
    let n = cmds(&w).iter().filter(|c| matches!(c, Cmd::BeginRenderPass { .. })).count();
    assert_eq!(n, 5);
    // not recording: the old ones go now, and nothing is recorded
    s.grow(&dev, 6, false, false, false, &mut o);
    assert_eq!((o.status, o.kept, o.cleared, o.bytes), (status::READY, 0, 0, 0));
    s.frame(&dev);
    assert_eq!(dev.live("image"), 3 + 6);
}

#[test]
fn a_refused_pool_keeps_the_old_one() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev, HALF, 1);
    let held = s.view().pages;
    dev.refuse("vk lightmap mover shares", Refusal::Driver);
    let mut o = LightmapOut::default();
    s.grow(&dev, 3, true, false, true, &mut o);
    assert_eq!((o.status, o.room), (status::FAILED, 0));
    assert_eq!((s.view().pages, s.view().layers), (held, 1));
    assert_eq!(dev.live("image"), 3 + 6);
}

#[test]
fn freed_pages_wait_out_the_frame_that_reads_them() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev, HALF, 2);
    s.free_pages(&dev, true);
    assert_eq!((s.view().layers, dev.live("image")), (0, 9));
    s.frame(&dev);
    assert_eq!(dev.live("image"), 6);
    let mut o = LightmapOut::default();
    s.grow(&dev, 1, false, false, false, &mut o);
    s.free_pages(&dev, false);
    assert_eq!(dev.live("image"), 6);
}

#[test]
fn cells_copy_block_for_texel_block_from_inside_the_band() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev, HALF, 2);
    let v = s.view();
    let cells = [
        LightmapCell { page: 1, x: 2048, y: 64, w: 32, h: 16 },
        LightmapCell { page: 1, x: 2000, y: 0, w: 16, h: 16 },
        LightmapCell { page: 2, x: 2048, y: 0, w: 16, h: 16 },
    ];
    let mut o = LightmapOut::default();
    s.cells(&dev, &cells, 2032, &mut o);
    assert_eq!((o.status, o.skipped), (status::RECORDED, 2), "left of the band, and a page not held");
    let w = take(&o);
    let c: Vec<_> = cmds(&w).iter().filter_map(|c| if let Cmd::CopyImage(c) = c { Some(*c) } else { None }).collect();
    assert_eq!(c.len(), 2);
    assert_eq!((c[0].src, c[0].dst, c[1].src, c[1].dst), (v.scratch[BLK_A], v.pages[0], v.scratch[BLK_B], v.pages[1]));
    assert_eq!((c[0].from.x, c[0].from.y, c[0].to.x, c[0].to.y, c[0].to.z), (4, 16, 2048, 64, 1));
    assert_eq!((c[0].w, c[0].h, c[0].d), (8, 4, 1));
}

#[test]
fn a_readback_copies_three_planes_into_one_buffer_kept_while_it_holds_them() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev, HALF, 1);
    let mut o = LightmapOut::default();
    let region = LightmapCell { page: 0, x: 256, y: 128, w: 512, h: 256 };
    s.readback(&dev, &region, false, &mut o);
    assert_eq!(o.status, status::RECORDED);
    assert_eq!(s.view().read_bytes, 16 << 20);
    let w = take(&o);
    let c: Vec<_> = cmds(&w).iter().filter_map(|c| if let Cmd::CopyImageToBuffer(c) = c { Some(*c) } else { None }).collect();
    assert_eq!(c.iter().map(|c| c.offset).collect::<Vec<_>>(), vec![0, 512 * 256, 2 * 512 * 256]);
    assert_eq!((c[2].from.x, c[2].from.y, c[2].w, c[2].h), (128, 64, 256, 128));
    let read = s.view().read;
    s.readback(&dev, &region, false, &mut o);
    assert_eq!(s.view().read, read, "kept");
    let _ = take(&o);
    s.readback(&dev, &LightmapCell { page: 0, x: 0, y: 0, w: 6, h: 4 }, false, &mut o);
    assert_eq!(o.status, status::FAILED, "not whole blocks");
    s.free_scratch(&dev);
    assert!(s.view().read.is_null());
}

fn bake_stages() -> Stages {
    Stages { vs: ShaderId(1), gs: ShaderId(9), fs: ShaderId(2), ..Stages::default() }
}

fn bake_plan() -> Vec<PlanEntry> {
    vec![
        PlanEntry { binding: 5, class: class::UBO, kind: ubo::LOOSE, ..PlanEntry::default() },
        PlanEntry { binding: 6, class: class::UBO, kind: ubo::PASS, ..PlanEntry::default() },
        PlanEntry { binding: 3, class: class::SAMPLED, kind: sampled::TEX_UNIT, ..PlanEntry::default() },
    ]
}

fn binds() -> FrameBinds {
    let mut t = FrameBinds::default();
    t.ubo[ubo::ZERO as usize].buffer = BufferId(800);
    t.ubo[ubo::PASS as usize] = BufferBinding { slot: 0, buffer: ARENA, offset: 0, bytes: 64 };
    t.stand_in[0] = ImageBinding { slot: 0, image: ImageId(500), sampler: SamplerId(1), mip: 0 };
    t
}

fn frame(prog: ProgHandle, step: i32) -> LightmapBakeFrame {
    LightmapBakeFrame {
        prog,
        layouts: [VertexLayoutId(40), VertexLayoutId(41), VertexLayoutId::NULL, VertexLayoutId::NULL],
        vertices: [BufferId(50), BufferId(51), BufferId::NULL, BufferId::NULL],
        index: BufferId(60),
        step,
        band_x: 2032,
        _pad: 0,
    }
}

fn draw(fmt: i32, x: i32) -> LightmapDraw {
    LightmapDraw { slot: 7, x, y: 32, w: 64, h: 16, s: 2.0, soft_world: 0.5, chan: 3, fmt, base_vertex: 10, first_index: 20, count: 30 }
}

#[test]
fn a_step_draws_each_rect_scissored_to_its_texels() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut c = ColourState::fresh(0);
    let h = c.add_with(&dev, bake_stages(), &bake_plan(), "lightmap bake");
    let mut s = armed(&dev, HALF, 1);
    let mut o = LightmapOut::default();
    s.ready(&mut c, &dev, h, VertexLayoutId(40), &mut o);
    assert_eq!(o.status, status::READY);
    assert!(dev.has("vk lightmap bake Static light") && dev.has("vk lightmap bake Static coverage"));
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.gs, p.targets.color_count, p.targets.depth), (ShaderId(9), 3, Format::D16 as u8));
    let mut bytes = vec![0u8; 4096];
    let mut arena = Arena::new(&mut bytes, 0, 64, 64, ARENA).unwrap();
    let cube = [ImageBinding { slot: 3, image: ImageId(77), sampler: SamplerId(2), mip: 0 }];
    let t = binds();
    let draws = [draw(0, 2048), draw(1, 2112), draw(2, 2200), draw(1, 2300)];
    let input = LightmapBakeInputs { draws: &draws, loose: arena.stage(&[9; 16]), own: &cube, binds: &t };
    s.bake(&mut c, &dev, &frame(h, 2), &input, &mut arena, &mut o);
    assert_eq!((o.status, o.kept, o.skipped), (status::RECORDED, 3, 1), "a format not on Vulkan sits out");
    assert!(dev.has("vk lightmap bake Skinned light"));
    let w = take(&o);
    let v = cmds(&w);
    assert!(matches!(v[0], Cmd::UpdateBuffer { .. }), "the arena before the pass");
    match &v[1] {
        Cmd::BeginRenderPass { pass, colors } => {
            assert_eq!(colors.len(), 3);
            assert!(colors.iter().all(|a| a.load == LoadOp::Load as u8));
            assert_eq!(pass.depth.image, s.view().scratch[SCR_Z]);
        }
        other => panic!("{other:?}"),
    }
    assert!(v.iter().any(|c| matches!(c, Cmd::SetViewport(r) if *r == Rect { x: -2032, y: 0, w: PAGE, h: PAGE })));
    let sc: Vec<_> = v.iter().filter_map(|c| if let Cmd::SetScissor(r) = c { Some(r.x) } else { None }).collect();
    assert_eq!(sc, vec![16, 80, 268]);
    let sets: Vec<_> = v.iter().filter_map(|c| if let Cmd::BindSet { sampled, .. } = c { Some(sampled[0].image) } else { None }).collect();
    assert_eq!(sets, vec![ImageId(77)], "one set for the step");
    let push = v.iter().find_map(|c| if let Cmd::PushConstants { bytes, .. } = c { Some(*bytes) } else { None }).unwrap();
    let push: BatchPush = bytemuck::pod_read_unaligned(push);
    assert_eq!((push.draw_base, push.ssao_on, push.decal, push.solid, push.oit_gob), (7, 2, 2048, 32, 3));
    assert_eq!((push.alpha_cut, push.ao_direct), (2.0, 0.5));
    let n = v.iter().filter(|c| matches!(c, Cmd::DrawIndexed(_))).count();
    assert_eq!(n, 3);
    assert!(matches!(v.last(), Some(Cmd::EndRenderPass)));
}

#[test]
fn coverage_clears_and_tests_nothing() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut c = ColourState::fresh(0);
    let h = c.add_with(&dev, bake_stages(), &bake_plan(), "lightmap bake");
    let mut s = armed(&dev, HALF, 1);
    let mut bytes = vec![0u8; 4096];
    let mut arena = Arena::new(&mut bytes, 0, 0, 64, ARENA).unwrap();
    let t = binds();
    let input = LightmapBakeInputs { draws: &[draw(0, 2048)], loose: arena.stage(&[1; 16]), own: &[], binds: &t };
    let mut o = LightmapOut::default();
    s.bake(&mut c, &dev, &frame(h, 0), &input, &mut arena, &mut o);
    assert_eq!(o.status, status::RECORDED);
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.depth.test, p.depth.write), (0, 0));
    let w = take(&o);
    let v = cmds(&w);
    let Cmd::BeginRenderPass { pass, colors } = &v[1] else { panic!() };
    assert!(colors.iter().all(|a| a.load == LoadOp::Clear as u8));
    assert_eq!((pass.depth.load, pass.depth.depth), (LoadOp::Clear as u8, 0.0));
    let push = v.iter().find_map(|c| if let Cmd::PushConstants { bytes, .. } = c { Some(*bytes) } else { None }).unwrap();
    assert_eq!(bytemuck::pod_read_unaligned::<BatchPush>(push).ssao_on, 0);
}

#[test]
fn a_bake_without_its_static_pipeline_or_scratch_fails() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut c = ColourState::fresh(0);
    let h = c.add_with(&dev, bake_stages(), &bake_plan(), "lightmap bake");
    let mut s = armed(&dev, HALF, 1);
    let mut o = LightmapOut::default();
    dev.refuse("vk lightmap bake Static coverage", Refusal::Driver);
    s.ready(&mut c, &dev, h, VertexLayoutId(40), &mut o);
    assert_eq!(o.status, status::FAILED);
    let mut bytes = vec![0u8; 256];
    let mut arena = Arena::new(&mut bytes, 0, 0, 16, ARENA).unwrap();
    let t = binds();
    let input = LightmapBakeInputs { draws: &[draw(0, 2048)], loose: None, own: &[], binds: &t };
    s.bake(&mut c, &dev, &frame(h, 0), &input, &mut arena, &mut o);
    assert_eq!(o.status, status::FAILED);
    s.free_scratch(&dev);
    s.bake(&mut c, &dev, &frame(h, 1), &input, &mut arena, &mut o);
    assert_eq!(o.status, status::FAILED);
}

#[test]
fn a_bake_waits_for_a_pipeline_that_is_tried_again() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut c = ColourState::fresh(0);
    let h = c.add_with(&dev, bake_stages(), &bake_plan(), "lightmap bake");
    let mut s = armed(&dev, HALF, 1);
    let mut o = LightmapOut::default();
    let mut bytes = vec![0u8; 256];
    let mut arena = Arena::new(&mut bytes, 0, 0, 16, ARENA).unwrap();
    let t = binds();
    // a rect of the refused pipeline's own format, and one of another
    let (own, another) = ([draw(0, 2048)], [draw(1, 2048)]);
    let [input, other] = [&own, &another].map(|draws| LightmapBakeInputs { draws, loose: None, own: &[], binds: &t });
    for why in [Refusal::NotYet, Refusal::Later] {
        dev.refuse("vk lightmap bake Static coverage", why);
        s.ready(&mut c, &dev, h, VertexLayoutId(40), &mut o);
        assert_eq!(o.status, status::READY, "{why:?}: the bake does not stand down");
        for input in [&input, &other] {
            s.bake(&mut c, &dev, &frame(h, 0), input, &mut arena, &mut o);
            assert_eq!((o.status, o.bytes), (status::IDLE, 0), "{why:?}: no page is baked without its rects");
        }
        dev.s.borrow_mut().refuse.clear();
    }
    s.bake(&mut c, &dev, &frame(h, 0), &input, &mut arena, &mut o);
    assert_eq!(o.status, status::RECORDED);
    assert!(encoded::take(&mut vec![0u8; o.bytes as usize]));
}

#[test]
fn the_encoder_dispatches_a_group_per_eight_blocks() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev, HALF, 2);
    let f = LightmapEncodeFrame {
        layer: 1,
        bx: 0,
        by: 0,
        bw: 9,
        bh: 32,
        band_x: 2032,
        ubo_mask: 1 << 2 | 1 << 4,
        tex_mask: 0b111,
        img_mask: 0b111,
        loose_slot: 4,
        zero_ubo: BufferId(800),
        ..LightmapEncodeFrame::default()
    };
    let mut bytes = vec![0u8; 256];
    let mut arena = Arena::new(&mut bytes, 0, 0, 16, ARENA).unwrap();
    let loose = arena.stage(&[3; 32]);
    assert!(loose.is_some());
    let mut o = LightmapOut::default();
    s.encode(&dev, &f, loose, &mut arena, &mut o);
    assert_eq!(o.status, status::NEED_PROGRAMS);
    assert_eq!(s.load_program(&dev, SLOT_ENCODER, &[0; 8], &[], false), 0);
    assert!(s.encoder_ready());
    s.encode(&dev, &f, loose, &mut arena, &mut o);
    assert_eq!(o.status, status::RECORDED);
    let w = take(&o);
    let v = cmds(&w);
    let view = s.view();
    assert!(matches!(v[0], Cmd::UpdateBuffer { .. }));
    let Some(Cmd::BindSet { uniforms, sampled, storage_images, .. }) = v.iter().find(|c| matches!(c, Cmd::BindSet { .. })) else { panic!() };
    assert_eq!((uniforms[0].slot, uniforms[0].buffer), (2, BufferId(800)));
    assert_eq!((uniforms[1].slot, uniforms[1].buffer, uniforms[1].bytes), (4, ARENA, 32));
    assert_eq!(sampled.iter().map(|b| b.image).collect::<Vec<_>>(), view.scratch[..3].to_vec());
    assert_eq!(storage_images.iter().map(|b| b.image).collect::<Vec<_>>(), vec![view.scratch[BLK_A], view.scratch[BLK_B], view.pages[2]]);
    assert!(v.iter().any(|c| matches!(c, Cmd::Dispatch(d) if (d.x, d.y, d.z) == (2, 4, 1))));
    s.drop_programs(&dev);
    assert!(!s.encoder_ready());
}

#[test]
fn another_device_starts_over() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev, HALF, 1);
    s.forget(1);
    assert_eq!(s.view(), LightmapView::default());
}

#[test]
fn a_second_device_keeps_the_first_ones_state() {
    let _serial = TEST_SERIAL.lock();
    let (game, capped) = (FakeDevice::new(1), FakeDevice::new(2));
    let mut all = LightmapDevices::new();
    let mut out = LightmapOut::default();
    all.on(1).scratch(&game, HALF, true, &mut out);
    assert_eq!(out.status, status::READY);
    let held = all.on(1).view();
    all.on(2).scratch(&capped, HALF, true, &mut out);
    assert_eq!(all.on(1).view(), held);
    all.forget(2);
    assert_eq!(all.on(2).view(), LightmapView::default());
    assert_eq!(all.on(1).view(), held);
}

/// A third live device takes a slot of its own: the first two keep their objects (only their own device can destroy
/// them, so a state handed to another device would leak them), and a slot freed by a destroyed device is reused
/// before the list grows.
#[test]
fn a_third_device_leaves_the_live_ones_whole_and_reuses_a_freed_slot() {
    let _serial = TEST_SERIAL.lock();
    let devs = [FakeDevice::new(1), FakeDevice::new(2), FakeDevice::new(3)];
    let mut all = LightmapDevices::new();
    let mut out = LightmapOut::default();
    for (k, d) in (1..).zip(&devs) {
        all.on(k).scratch(d, HALF, true, &mut out);
        assert_eq!(out.status, status::READY);
    }
    let held: Vec<LightmapView> = (1..=3).map(|k| all.on(k).view()).collect();
    for (k, v) in (1..).zip(&held) {
        assert_ne!(*v, LightmapView::default());
        assert_eq!(all.on(k).view(), *v);
    }
    for d in &devs {
        assert_eq!(d.live("image"), SCRATCH, "nothing a live device made was dropped undestroyed");
    }
    assert_eq!(all.slots.len(), 3);
    // the first device still owns its scratch: remaking it at another width destroys the old six
    all.on(1).scratch(&devs[0], PAGE, true, &mut out);
    assert_eq!(out.status, status::READY);
    assert_eq!(devs[0].live("image"), SCRATCH);
    all.on(1).scratch(&devs[0], HALF, true, &mut out);
    let first = all.on(1).view();
    all.forget(2);
    let fourth = FakeDevice::new(4);
    all.on(4).scratch(&fourth, HALF, true, &mut out);
    assert_eq!(out.status, status::READY);
    assert_eq!(all.slots.len(), 3, "the freed slot is taken before the list grows");
    assert_eq!(all.on(1).view(), first);
    assert_eq!(all.on(3).view(), held[2]);
}

/// A full heap refuses the baked planes on every device: the pool waits for room and never grows into system RAM, whose
/// move back would lose what is on them, and the whole area its baked light.
#[test]
fn the_page_arrays_never_spill_to_system_ram() {
    use cx_core::graphics::vk::backend::{OVERFLOW_REFUSE, vk_image_overflow_policy};
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    armed(&dev, HALF, 1);
    let made = &dev.s.borrow().images;
    for plane in ["vk lightmap irradiance", "vk lightmap direction", "vk lightmap mover shares"] {
        let (_, desc, _) = made.iter().find(|i| i.0 == plane).unwrap();
        assert_eq!(vk_image_overflow_policy(desc.usage), OVERFLOW_REFUSE, "{plane}");
    }
}
