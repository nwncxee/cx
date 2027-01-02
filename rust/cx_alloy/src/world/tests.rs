//! The world pass against a fake device: which batches draw, the state each sets, and the recorded pass.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::{CompareOp, ImageId, LoadOp, SamplerId, ShaderId, StoreOp};

use super::*;
use crate::colour::plan::{class, sampled, ssbo, ubo};
use crate::colour::{FrameBinds, PlanEntry, Stages, Waits};
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

const ARENA: BufferId = BufferId(900);
const ZERO: BufferId = BufferId(800);
const STAND_IN: ImageId = ImageId(500);

fn frame() -> WorldFrame {
    let mut f = WorldFrame {
        n_colors: 0,
        viewport_w: 640,
        viewport_h: 360,
        index: BufferId(3),
        commands: BufferId(30),
        counts: BufferId(31),
        cmd_stride: 20,
        pass_bytes: 256,
        engine_bytes: 128,
        light_rec: ImageBinding { slot: 0, image: ImageId(70), sampler: SamplerId::default(), mip: 0 },
        samples: 1,
        ssr_rec_w: Format::Rg16F as u8,
        compare: CompareOp::GreaterEqual as u8,
        ..WorldFrame::default()
    };
    f.depth = DepthAttachment { image: ImageId(2), load: LoadOp::Clear as u8, store: StoreOp::Store as u8, ..DepthAttachment::default() };
    f
}

/// A lit program's plan: its loose block, the pass and engine blocks, the surface record and a diffuse.
fn plan() -> Vec<PlanEntry> {
    vec![
        PlanEntry { binding: 5, class: class::UBO, kind: ubo::LOOSE, ..PlanEntry::default() },
        PlanEntry { binding: 6, class: class::UBO, kind: ubo::PASS, ..PlanEntry::default() },
        PlanEntry { binding: 7, class: class::UBO, kind: ubo::ENGINE, ..PlanEntry::default() },
        PlanEntry { binding: 1, class: class::SAMPLED, kind: sampled::LIGHT_REC, ..PlanEntry::default() },
        PlanEntry { binding: 0, class: class::SAMPLED, kind: sampled::DIFFUSE, ..PlanEntry::default() },
    ]
}

fn frame_binds() -> FrameBinds {
    let mut t = FrameBinds::default();
    t.ubo[ubo::ZERO as usize].buffer = ZERO;
    t.ssbo[ssbo::ZERO as usize].buffer = BufferId(41);
    t.ssbo[ssbo::DRAW_IDX as usize].buffer = BufferId(40);
    t.stand_in[0] = ImageBinding { slot: 0, image: STAND_IN, sampler: SamplerId(1), mip: 0 };
    t
}

fn bind(prog: ProgHandle) -> WorldBind {
    WorldBind { prog, loose_at: 0, loose_len: 64, pass_at: 64, engine_at: 320, ..WorldBind::default() }
}

fn batch(bind: i32, start: i32, len: i32, targets: u8) -> WorldBatch {
    WorldBatch {
        push: WorldPush { alpha_cut: -1.0, ..WorldPush::default() },
        bind,
        layout: VertexLayoutId(4),
        vertices: BufferId(5),
        start,
        len,
        group: start,
        depth: DepthState { test: 1, write: 1, compare: CompareOp::Greater as u8 },
        raster: RasterState { cull: CullMode::Back as u8, ..RasterState::default() },
        targets,
        ..WorldBatch::default()
    }
}

struct Run {
    out: WorldOut,
    words: Vec<u64>,
    /// The arena's end after the record.
    used: usize,
}

/// The draw table: slot k has count 3 + k, byte offset 2 * (10 + k), base vertex 100 + k.
fn run(s: &mut WorldState, c: &mut ColourState, dev: &FakeDevice, f: &WorldFrame, batches: &mut [WorldBatch], binds: &[WorldBind]) -> Run {
    run_with(s, c, dev, f, batches, binds, &[])
}

/// [`run`], the binds' own storage buffers in `storage`.
fn run_with(
    s: &mut WorldState,
    c: &mut ColourState,
    dev: &FakeDevice,
    f: &WorldFrame,
    batches: &mut [WorldBatch],
    binds: &[WorldBind],
    storage: &[BufferBinding],
) -> Run {
    let mut bytes = vec![0u8; 4096];
    let arena = Arena::new(&mut bytes, 0, 448, 64, ARENA).unwrap();
    let counts: Vec<i32> = (0..16).map(|k| 3 + k).collect();
    let offsets: Vec<isize> = (0..16).map(|k| 2 * (10 + k)).collect();
    let bases: Vec<i32> = (0..16).map(|k| 100 + k).collect();
    let own = [ImageBinding { slot: 0, image: ImageId(77), sampler: SamplerId(2), mip: 0 }];
    let mut input = WorldInputs {
        batches,
        binds,
        sampled: &own,
        images: &[],
        storage,
        counts: &counts,
        offsets: &offsets,
        bases: &bases,
        sources: &[],
        frame_binds: &frame_binds(),
    };
    let mut out = WorldOut::default();
    s.record(c, dev, f, &mut input, &arena, &mut out);
    let mut words = vec![0u64; out.bytes as usize / 8];
    if out.bytes > 0 {
        assert!(encoded::take(bytemuck::cast_slice_mut(&mut words)));
    }
    Run { out, words, used: arena.used() }
}

fn cmds(words: &[u64]) -> Vec<Cmd<'_>> {
    let mut r = Reader::new(bytemuck::cast_slice(words)).unwrap();
    let mut v = Vec::new();
    while let Some(c) = r.next().unwrap() {
        v.push(c);
    }
    v
}

#[test]
fn a_prepass_records_its_batches_in_one_pass_after_the_arena_upload() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "depth");
    let mut batches = [batch(0, 0, 2, targets::PREPASS), batch(0, 4, 3, targets::PREPASS)];
    let r = run(&mut s, &mut c, &dev, &frame(), &mut batches, &[bind(h)]);
    assert_eq!((r.out.status, r.out.drawn, r.out.draws, r.out.sat_out, r.used), (status::RECORDED, 2, 5, 0, 448));
    assert!(batches.iter().all(|b| b.drawn == 1));
    assert_eq!(dev.live("pipeline"), 1, "one pipeline for both batches");
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.targets.color_count, p.targets.colors[1], p.targets.depth), (2, Format::R32Ui as u8, Format::D32F as u8));
    assert_eq!((p.depth.compare, p.prewarmed), (CompareOp::GreaterEqual as u8, 1));
    let v = cmds(&r.words);
    match &v[0] {
        Cmd::UpdateBuffer { head, bytes } => assert_eq!((head.buffer, head.offset, bytes.len()), (ARENA, 0, 448)),
        other => panic!("the arena goes first, got {other:?}"),
    }
    match &v[1] {
        Cmd::BeginRenderPass { pass, colors } => {
            assert!(colors.is_empty());
            assert_eq!((pass.depth.image, pass.depth.load), (ImageId(2), LoadOp::Clear as u8));
        }
        other => panic!("{other:?}"),
    }
    let (mut sets, mut depth, mut raster, mut pipes, mut pushes, mut multi) = (Vec::new(), 0, 0, 0, Vec::new(), Vec::new());
    for c in &v[2..] {
        match c {
            Cmd::SetPipeline(_) => pipes += 1,
            Cmd::SetDepthState(_) => depth += 1,
            Cmd::SetRasterState(_) => raster += 1,
            Cmd::BindSet { uniforms, sampled, .. } => {
                sets.push((uniforms.iter().map(|u| (u.slot, u.buffer, u.offset, u.bytes)).collect::<Vec<_>>(), sampled[0].image, sampled[1].image))
            }
            Cmd::PushConstants { bytes, .. } => pushes.push(bytemuck::pod_read_unaligned::<WorldPush>(bytes).draw_base),
            Cmd::DrawIndexedMulti { counts, first_indices, base_vertices, .. } => {
                multi.push((counts.to_vec(), first_indices.to_vec(), base_vertices.to_vec()))
            }
            Cmd::BindIndexBuffer(i) => assert_eq!((i.buffer, i.index_type), (BufferId(3), IndexType::U16 as u8)),
            Cmd::DrawIndexedIndirect(_) => panic!("a direct frame"),
            _ => {}
        }
    }
    assert_eq!((pipes, depth, raster), (1, 1, 1), "the state the two batches share is set once");
    assert_eq!(
        sets,
        vec![(vec![(5, ARENA, 0, 64), (6, ARENA, 64, 256), (7, ARENA, 320, 128)], STAND_IN, STAND_IN)],
        "one bind: no surface record, no own diffuse"
    );
    assert_eq!(pushes, vec![0, 4], "each batch's own draw base");
    assert_eq!(multi, vec![(vec![3, 4], vec![10, 11], vec![100, 101]), (vec![7, 8, 9], vec![14, 15, 16], vec![104, 105, 106])]);
    assert!(matches!(v.last(), Some(Cmd::EndRenderPass)));
}

#[test]
fn each_bind_carries_its_own_blocks_and_record() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "lit");
    let unlit = WorldBind { pass_at: -1, engine_at: -1, own_n: 1, ..bind(h) };
    let inherits = WorldBind { light_rec: 1, ..bind(h) };
    let mut batches = [batch(0, 0, 1, targets::FORWARD), batch(1, 1, 1, targets::FORWARD), batch(0, 2, 1, targets::FORWARD)];
    let r = run(&mut s, &mut c, &dev, &frame(), &mut batches, &[unlit, inherits]);
    assert_eq!(r.out.drawn, 3);
    let sets: Vec<_> = cmds(&r.words)
        .iter()
        .filter_map(|c| match c {
            Cmd::BindSet { uniforms, sampled, .. } => Some((uniforms[1].buffer, uniforms[2].buffer, sampled[0].image, sampled[1].image)),
            _ => None,
        })
        .collect();
    assert_eq!(
        sets,
        vec![(ZERO, ZERO, STAND_IN, ImageId(77)), (ARENA, ARENA, ImageId(70), STAND_IN), (ZERO, ZERO, STAND_IN, ImageId(77))],
        "an unpassed bind takes the zero buffer, only the inheriting one the record, and a bind returns as it was"
    );
}

#[test]
fn a_bind_carries_its_own_storage_and_the_rest_take_the_frames() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    // the mover sweep's program: the previous palette and dangly positions are its own, the draw order the frame's
    let mut p = plan();
    p.push(PlanEntry { binding: 2, class: class::SSBO, kind: ssbo::DRAW_IDX, ..PlanEntry::default() });
    p.push(PlanEntry { binding: 9, class: class::SSBO, kind: ssbo::ZERO, ..PlanEntry::default() });
    p.push(PlanEntry { binding: 10, class: class::SSBO, kind: ssbo::ZERO, ..PlanEntry::default() });
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &p, "motion");
    let own = [
        BufferBinding { slot: 9, buffer: BufferId(61), offset: 0, bytes: 0 },
        BufferBinding { slot: 10, buffer: BufferId(62), offset: 0, bytes: 0 },
    ];
    let movers = WorldBind { storage_at: 0, storage_n: 2, ..bind(h) };
    let only_dangly = WorldBind { storage_at: 1, storage_n: 1, ..bind(h) };
    let mut batches = [batch(0, 0, 1, targets::VELOCITY), batch(1, 1, 1, targets::VELOCITY), batch(2, 2, 1, targets::VELOCITY)];
    let r = run_with(&mut s, &mut c, &dev, &frame(), &mut batches, &[movers, only_dangly, bind(h)], &own);
    assert_eq!(r.out.drawn, 3);
    let sets: Vec<Vec<_>> = cmds(&r.words)
        .iter()
        .filter_map(|c| match c {
            Cmd::BindSet { storage, .. } => Some(storage.iter().map(|b| (b.slot, b.buffer)).collect()),
            _ => None,
        })
        .collect();
    let (draw_idx, zero) = (BufferId(40), BufferId(41));
    assert_eq!(
        sets,
        vec![
            vec![(2, draw_idx), (9, BufferId(61)), (10, BufferId(62))],
            vec![(2, draw_idx), (9, zero), (10, BufferId(62))],
            vec![(2, draw_idx), (9, zero), (10, zero)],
        ],
        "each bind's own storage by slot, the frame's draw order for all, the zero buffer where a bind has none"
    );
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.targets.color_count, p.targets.colors[0]), (1, Format::Rg16F as u8), "the velocity target");
}

#[test]
fn indirect_batches_read_the_cull_and_a_sorted_one_has_no_count() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "lit");
    let f = WorldFrame { indirect: 1, ..frame() };
    let mut sorted = batch(0, 6, 4, targets::FORWARD);
    sorted.sorted = 1;
    let mut batches = [batch(0, 2, 3, targets::FORWARD), sorted];
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &[bind(h)]);
    let draws: Vec<_> = cmds(&r.words)
        .iter()
        .filter_map(|c| match c {
            Cmd::DrawIndexedIndirect(d) => Some((d.commands, d.offset, d.max_draws, d.count, d.count_offset)),
            Cmd::DrawIndexedMulti { .. } => panic!("an indirect frame"),
            _ => None,
        })
        .collect();
    assert_eq!(draws, vec![(BufferId(30), 40, 3, BufferId(31), 8), (BufferId(30), 120, 4, BufferId::NULL, 24)]);
}

#[test]
fn a_batch_that_cannot_draw_sits_out_and_the_pass_still_clears() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "lit");
    let mut refused = batch(0, 0, 1, targets::GLOW);
    refused.blend = 1 + 2 * 8 + 2;
    dev.refuse("vk lit world", Refusal::Driver);
    let mut batches = [
        batch(1, 0, 1, targets::FORWARD),  // a program Rust does not hold
        batch(0, 0, 1, 99),                // a target no world pass draws
        batch(0, 14, 4, targets::FORWARD), // past the draw table
        batch(9, 0, 1, targets::FORWARD),  // no such bind
        refused,
    ];
    let r = run(&mut s, &mut c, &dev, &frame(), &mut batches, &[bind(h), bind(0)]);
    assert_eq!((r.out.status, r.out.drawn, r.out.sat_out), (status::RECORDED, 0, 5));
    assert!(batches.iter().all(|b| b.drawn == 0));
    let v = cmds(&r.words);
    assert!(matches!(v[1], Cmd::BeginRenderPass { .. }) && matches!(v.last(), Some(Cmd::EndRenderPass)), "the clear is the pass's own");
    assert!(!v.iter().any(|c| matches!(c, Cmd::SetPipeline(_) | Cmd::BindSet { .. } | Cmd::DrawIndexedMulti { .. })));
    dev.s.borrow_mut().refuse.clear();
    let f = WorldFrame { index: BufferId::NULL, ..frame() };
    let mut batches = [batch(0, 0, 1, targets::FORWARD)];
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &[bind(h)]);
    assert_eq!((r.out.drawn, r.out.sat_out), (0, 1), "no index buffer, no draw");
}

#[test]
fn a_batch_whose_pipeline_is_tried_again_draws_once_it_is_made() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "lit");
    dev.refuse("vk lit world", Refusal::Later);
    assert_eq!(prewarm(&mut c, &dev, h, &frame(), &batch(0, 0, 1, targets::FORWARD), 0, true), Ahead::Later);
    let mut batches = [batch(0, 0, 1, targets::FORWARD)];
    let r = run(&mut s, &mut c, &dev, &frame(), &mut batches, &[bind(h)]);
    assert_eq!((r.out.status, r.out.drawn, r.out.sat_out), (status::RECORDED, 0, 1));
    dev.s.borrow_mut().refuse.clear();
    let r = run(&mut s, &mut c, &dev, &frame(), &mut batches, &[bind(h)]);
    assert_eq!((r.out.drawn, r.out.sat_out, batches[0].drawn), (1, 0, 1));
}

#[test]
fn a_kept_picture_is_to_be_drawn_anew_once_what_it_lacks_is_made() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let [grass, water] = ["grass", "water"].map(|label| c.add(&dev, ShaderId(1), ShaderId(2), &plan(), label));
    let draws = |s: &mut WorldState, c: &mut ColourState, kind| {
        let mut batches = [0, 1, 0].map(|b| batch(b, 0, 1, targets::FORWARD));
        run(s, c, &dev, &WorldFrame { kind, ..frame() }, &mut batches, &[bind(grass), bind(water)]).out.drawn
    };
    let label = "vk grass world";
    dev.refuse(label, Refusal::Later);
    assert_eq!([kind::GRASS_CAST, kind::GRASS].map(|k| draws(&mut s, &mut c, k)), [1, 1]);
    let asks = |s: &mut WorldState, c: &mut ColourState| {
        let builds = dev.s.borrow().builds;
        let made = [kind::GRASS_CAST, kind::WATER_COVER, kind::GRASS].map(|k| s.made_since(c, &dev, k));
        (made, dev.s.borrow().builds - builds)
    };
    assert_eq!(asks(&mut s, &mut c), ([false; 3], 1), "asked for once, by the pass that keeps its picture");
    // a worker is at it, and then it is there
    dev.s.borrow_mut().refuse[0].1 = Refusal::NotYet;
    assert_eq!(asks(&mut s, &mut c), ([false; 3], 1));
    dev.s.borrow_mut().refuse.clear();
    assert_eq!(asks(&mut s, &mut c), ([true, false, false], 1));
    assert_eq!(asks(&mut s, &mut c), ([false; 3], 0), "once");
    assert_eq!(draws(&mut s, &mut c, kind::GRASS_CAST), 3);
    // one given up is not asked for again
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "grass");
    dev.refuse(label, Refusal::Later);
    run(&mut s, &mut c, &dev, &WorldFrame { kind: kind::GRASS_CAST, ..frame() }, &mut [batch(0, 0, 1, targets::FORWARD)], &[bind(h)]);
    dev.s.borrow_mut().refuse[0].1 = Refusal::Driver;
    assert_eq!([asks(&mut s, &mut c), asks(&mut s, &mut c)], [([false; 3], 1), ([false; 3], 0)]);
}

#[test]
fn a_seen_frame_waits_for_the_opaque_world_and_not_for_its_water_or_a_programs_first() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    c.set_waits(Waits::Bare);
    let mut drawn = |kind, begun: bool| {
        let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "lit");
        dev.s.borrow_mut().busy = !begun;
        let _ = c.pipeline_ahead(&dev, h, &PipeState::default(), "another");
        dev.s.borrow_mut().busy = true;
        let r = run(&mut s, &mut c, &dev, &WorldFrame { kind, ..frame() }, &mut [batch(0, 0, 1, targets::FORWARD)], &[bind(h)]);
        r.out.drawn
    };
    let opaque = [kind::GBUF, kind::PREPASS, kind::COVER];
    assert_eq!(opaque.map(|k| drawn(k, true)), [1; 3]);
    assert_eq!(opaque.map(|k| drawn(k, false)), [0; 3], "the driver takes seconds over it");
    assert_eq!([kind::WATER, kind::GLASS, kind::PARTICLES, kind::PROBE].map(|k| drawn(k, true)), [0; 4]);
}

#[test]
fn a_bind_missing_its_pass_block_sits_its_batches_out() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "lit");
    let mut t = frame_binds();
    t.ubo[ubo::ZERO as usize].buffer = BufferId::NULL;
    let mut bytes = vec![0u8; 1024];
    let arena = Arena::new(&mut bytes, 0, 448, 64, ARENA).unwrap();
    let mut batches = [batch(0, 0, 1, targets::FORWARD), batch(1, 1, 1, targets::FORWARD)];
    let binds = [WorldBind { pass_at: -1, ..bind(h) }, bind(h)];
    let mut input = WorldInputs {
        batches: &mut batches,
        binds: &binds,
        sampled: &[],
        images: &[],
        storage: &[],
        counts: &[1, 1],
        offsets: &[0, 0],
        bases: &[0, 0],
        sources: &[],
        frame_binds: &t,
    };
    let mut out = WorldOut::default();
    s.record(&mut c, &dev, &frame(), &mut input, &arena, &mut out);
    let mut words = vec![0u64; out.bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut words)));
    assert_eq!((out.drawn, out.sat_out), (1, 1));
    assert_eq!((batches[0].drawn, batches[1].drawn), (0, 1));
}

#[test]
fn a_new_pipeline_restates_the_batch_state() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "lit");
    let mut blended = batch(0, 1, 1, targets::FORWARD);
    blended.blend = 1 + 2 * 8 + 3;
    let mut batches = [batch(0, 0, 1, targets::FORWARD), blended, batch(0, 2, 1, targets::FORWARD)];
    let r = run(&mut s, &mut c, &dev, &frame(), &mut batches, &[bind(h)]);
    let order: Vec<u8> = cmds(&r.words)
        .iter()
        .filter_map(|c| match c {
            Cmd::SetPipeline(_) => Some(b'p'),
            Cmd::SetDepthState(_) => Some(b'd'),
            Cmd::SetRasterState(_) => Some(b'r'),
            Cmd::DrawIndexedMulti { .. } => Some(b'x'),
            _ => None,
        })
        .collect();
    assert_eq!(order, b"pdrxpdrxpdrx".to_vec());
    assert_eq!(dev.live("pipeline"), 2, "the third batch's pipeline is the first's");
}

#[test]
fn the_colour_targets_write_the_lanes_their_program_does() {
    let f = frame();
    let b = batch(0, 0, 1, targets::COLOUR_REFL);
    let deferred = pipe_state(&f, &b, flags::DEFERRED).unwrap();
    assert_eq!(deferred.targets.color_count, 8);
    assert_eq!(
        deferred.targets.colors,
        [
            Format::Rgba16F as u8,
            0,
            Format::Rgba16F as u8,
            Format::Rg16F as u8,
            Format::Rgba32Ui as u8,
            Format::Rgba32Ui as u8,
            Format::Rg32Ui as u8,
            Format::R32Ui as u8
        ]
    );
    assert_eq!(deferred.blend[4].masked, 0);
    assert_eq!(deferred.blend[2].masked, ColorMask::all().bits(), "no reflection record from this one");
    let both = pipe_state(&f, &b, flags::DEFERRED | flags::REFL).unwrap();
    assert_eq!(both.blend[2].masked, 0);
    let dry = pipe_state(&f, &batch(0, 0, 1, targets::COLOUR_DRY), 0).unwrap();
    assert_eq!((dry.targets.color_count, dry.blend[6].masked, dry.blend[2].masked), (7, ColorMask::all().bits(), 0));
    let mut a = batch(0, 0, 1, targets::PREPASS);
    a.blend = 9;
    assert_eq!(pipe_state(&f, &a, 0).unwrap().blend[0], AttachmentBlend::default(), "the prepass takes no blend");
    let cover = pipe_state(&WorldFrame { samples: 4, ..f }, &batch(0, 0, 1, targets::COVER), 0).unwrap();
    assert_eq!((cover.targets.samples, cover.alpha_to_coverage), (4, 1));
    assert!(pipe_state(&f, &batch(0, 0, 1, 99), 0).is_none());
}

#[test]
fn the_decal_and_oit_targets_take_their_layers_blends() {
    let f = frame();
    let add = AttachmentBlend {
        enable: 1,
        src_rgb: BlendFactor::One as u8,
        dst_rgb: BlendFactor::One as u8,
        src_a: BlendFactor::One as u8,
        dst_a: BlendFactor::One as u8,
        op: BlendOp::Add as u8,
        masked: 0,
    };
    let reveal = AttachmentBlend {
        src_rgb: BlendFactor::Zero as u8,
        dst_rgb: BlendFactor::OneMinusSrcColor as u8,
        src_a: BlendFactor::Zero as u8,
        dst_a: BlendFactor::OneMinusSrcColor as u8,
        ..add
    };
    let decal = pipe_state(&f, &batch(0, 0, 1, targets::DECAL), 0).unwrap();
    assert_eq!(decal.targets.depth, Format::Unknown as u8, "the layer draws without a depth attachment");
    assert_eq!(decal.targets.color_count, 4);
    assert_eq!(
        &decal.targets.colors[..4],
        &[Format::Rgba16F as u8, Format::Rg32F as u8, Format::Rgba16F as u8, Format::Rgba8 as u8]
    );
    let over = AttachmentBlend {
        dst_rgb: BlendFactor::OneMinusSrcAlpha as u8,
        src_a: BlendFactor::Zero as u8,
        dst_a: BlendFactor::OneMinusSrcAlpha as u8,
        ..add
    };
    assert_eq!((decal.blend[0], decal.blend[2], decal.blend[3]), (over, over, over));
    assert_eq!(decal.blend[1], AttachmentBlend { op: BlendOp::Min as u8, ..add });
    let oit = pipe_state(&f, &batch(0, 0, 1, targets::OIT), 0).unwrap();
    assert_eq!((oit.targets.color_count, oit.targets.colors[1]), (2, Format::R16F as u8));
    assert_eq!((oit.blend[0], oit.blend[1]), (add, reveal));
    let off = AttachmentBlend { enable: 0, src_rgb: 1, dst_rgb: 0, src_a: 1, dst_a: 0, masked: ColorMask::all().bits(), ..add };
    let other = pipe_state(&f, &batch(0, 0, 1, targets::OIT_FOLIAGE), 0).unwrap();
    assert_eq!(other.targets.color_count, 4);
    assert_eq!(&other.blend[..4], &[add, reveal, off, off], "every other writer keeps out of the foliage pair");
    let foliage = pipe_state(&f, &batch(0, 0, 1, targets::OIT_FOLIAGE), flags::OIT_FOLIAGE).unwrap();
    assert_eq!(&foliage.blend[..4], &[off, reveal, add, add], "the foliage writer keeps out of the accumulation");
}

#[test]
fn a_pass_without_depth_opens_none_and_an_inside_one_opens_nothing() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "lit");
    let mut f = WorldFrame { kind: kind::DECAL, n_colors: 4, ..frame() };
    f.depth.image = ImageId::NULL;
    let mut batches = [batch(0, 0, 1, targets::DECAL)];
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &[bind(h)]);
    assert_eq!((r.out.status, r.out.drawn), (status::RECORDED, 1));
    let v = cmds(&r.words);
    assert!(v.iter().any(|c| matches!(c, Cmd::BeginRenderPass { pass, colors } if pass.has_depth == 0 && colors.len() == 4)));
    let inside = WorldFrame { inside: 1, kind: kind::COVER, ..frame() };
    let mut batches = [batch(0, 0, 1, targets::FORWARD)];
    let r = run(&mut s, &mut c, &dev, &inside, &mut batches, &[bind(h)]);
    assert_eq!(r.out.drawn, 1);
    let v = cmds(&r.words);
    assert!(!v.iter().any(|c| matches!(c, Cmd::BeginRenderPass { .. } | Cmd::EndRenderPass | Cmd::UpdateBuffer { .. })),
        "the shim opened the pass and uploaded the arena");
    assert!(v.iter().any(|c| matches!(c, Cmd::DrawIndexedMulti { .. })));
}

/// A plain batch (the grass's): no vertex input, no index buffer, its own commands.
fn plain(bind: i32, cmd: i32, targets: u8, strip: bool) -> WorldBatch {
    WorldBatch {
        layout: VertexLayoutId::default(),
        vertices: BufferId::NULL,
        sorted: 1,
        plain: 1,
        strip: u8::from(strip),
        raster: RasterState { cull: CullMode::None as u8, ..RasterState::default() },
        ..batch(bind, cmd, 1, targets)
    }
}

#[test]
fn plain_batches_draw_their_own_commands_with_no_vertices_or_index() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "grass");
    let f = WorldFrame { index: BufferId::NULL, counts: BufferId::NULL, kind: kind::GRASS, ..frame() };
    let mut batches = [plain(0, 1, targets::FORWARD, true), plain(0, 3, targets::FORWARD, false)];
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &[bind(h)]);
    assert_eq!((r.out.status, r.out.drawn, r.out.draws, r.out.sat_out), (status::RECORDED, 2, 2, 0));
    assert_eq!(dev.live("pipeline"), 2, "a strip and a list");
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.topo, p.layout), (Topology::Triangles as u8, VertexLayoutId::default()));
    let (mut draws, mut pushes) = (Vec::new(), 0);
    for c in cmds(&r.words) {
        match c {
            Cmd::DrawIndirect(d) => draws.push((d.commands, d.offset, d.max_draws)),
            Cmd::PushConstants { .. } => pushes += 1,
            Cmd::BindIndexBuffer(_) | Cmd::BindVertexBuffer(_) => panic!("a plain batch binds none: {c:?}"),
            Cmd::DrawIndexedIndirect(_) | Cmd::DrawIndexedMulti { .. } => panic!("a plain batch draws no index"),
            _ => {}
        }
    }
    assert_eq!(draws, vec![(BufferId(30), 16, 1), (BufferId(30), 48, 1)]);
    assert_eq!(pushes, 2, "each pushes its own block, as it is");
}

/// A direct plain batch (a particle group's): `len` vertices from vertex `start`.
fn direct(bind: i32, first: i32, verts: i32, targets: u8, blend: u8, cut: f32) -> WorldBatch {
    WorldBatch {
        push: WorldPush { alpha_cut: cut, ..WorldPush::default() },
        plain: plain::DIRECT,
        blend,
        ..plain(bind, first, targets, false)
    }
    .with_len(verts)
}

impl WorldBatch {
    fn with_len(self, len: i32) -> Self {
        Self { len, ..self }
    }
}

#[test]
fn direct_batches_draw_their_vertices_with_their_cut_and_the_particles_layers_blend() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "particles");
    // no commands and no index: a direct batch needs neither
    let f = WorldFrame { index: BufferId::NULL, commands: BufferId::NULL, counts: BufferId::NULL, kind: kind::PARTICLES, ..frame() };
    let react = WorldBind { flags: flags::REACT, ..bind(h) };
    let mut batches = [direct(0, 12, 18, targets::PARTICLES, 2, 0.2), direct(0, 30, 6, targets::PARTICLES_GLOW, 3, -1.0)];
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &[react]);
    assert_eq!((r.out.status, r.out.drawn, r.out.draws, r.out.sat_out), (status::RECORDED, 2, 2, 0), "a group is one draw");
    let (mut draws, mut cuts) = (Vec::new(), Vec::new());
    for c in cmds(&r.words) {
        match c {
            Cmd::Draw(d) => draws.push((d.verts, d.insts, d.first_vert, d.first_inst)),
            Cmd::PushConstants { bytes, .. } => cuts.push(bytemuck::pod_read_unaligned::<WorldPush>(bytes).alpha_cut),
            _ => {}
        }
    }
    assert_eq!(draws, vec![(18, 1, 12, 0), (6, 1, 30, 0)]);
    assert_eq!(cuts, vec![0.2, -1.0], "each group's own cut");
    let glow = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((glow.targets.color_count, glow.targets.colors[0], glow.targets.colors[1]), (2, Format::Rgba8 as u8, Format::R8 as u8));
    assert_eq!((glow.blend[0].enable, glow.blend[0].src_rgb, glow.blend[0].dst_rgb), (1, BlendFactor::SrcAlpha as u8, BlendFactor::One as u8));
    assert_eq!((glow.blend[1].enable, glow.blend[1].dst_rgb), (1, BlendFactor::OneMinusSrcColor as u8), "the mask takes coverage");
    // a program with no mask output leaves the mask alone, and the scene layer is the HDR target
    assert_eq!(prewarm(&mut c, &dev, h, &f, &direct(0, 0, 6, targets::PARTICLES, 0, 0.2), 0, true), Ahead::Made);
    let punch = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((punch.targets.colors[0], punch.blend[0].enable), (Format::Rgba16F as u8, 0));
    assert_eq!((punch.blend[1].enable, punch.blend[1].masked), (0, ColorMask::all().bits()));
}

#[test]
fn a_beam_draws_its_own_table_entry_with_its_format_added_into_the_scene_layer() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "beams");
    let f = WorldFrame { indirect: 0, commands: BufferId::NULL, counts: BufferId::NULL, kind: kind::BEAMS, ..frame() };
    let shaft = |draw| WorldBatch {
        depth: DepthState { test: 1, write: 0, compare: CompareOp::GreaterEqual as u8 },
        raster: RasterState::default(),
        blend: 3,
        sorted: 1,
        ..batch(0, draw, 1, targets::PARTICLES)
    };
    let mut batches = [shaft(2), shaft(5)];
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &[WorldBind { flags: flags::REACT, ..bind(h) }]);
    assert_eq!((r.out.status, r.out.drawn, r.out.draws), (status::RECORDED, 2, 2));
    let draws: Vec<_> = cmds(&r.words)
        .into_iter()
        .filter_map(|c| match c {
            Cmd::DrawIndexedMulti { counts, first_indices, base_vertices, .. } => {
                Some((counts.to_vec(), first_indices.to_vec(), base_vertices.to_vec()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(draws, vec![(vec![5], vec![12], vec![102]), (vec![8], vec![15], vec![105])], "each beam its own entry");
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!(p.layout, VertexLayoutId(4), "the beam's arena format");
    assert_eq!(
        (p.targets.colors[0], p.blend[0].src_rgb, p.blend[0].dst_rgb),
        (Format::Rgba16F as u8, BlendFactor::SrcAlpha as u8, BlendFactor::One as u8)
    );
    assert_eq!((p.blend[1].enable, p.blend[1].dst_rgb), (1, BlendFactor::OneMinusSrcColor as u8), "the mask takes coverage");
}

#[test]
fn a_halo_run_draws_its_instances_from_its_first_added_into_the_scene_layer_with_no_depth() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "halos");
    let f = WorldFrame {
        index: BufferId::NULL,
        commands: BufferId::NULL,
        counts: BufferId::NULL,
        depth: DepthAttachment::default(),
        kind: kind::HALOS,
        ..frame()
    };
    let run_of = |first, n| WorldBatch {
        plain: plain::INSTANCED,
        group: 4,
        blend: 19,
        depth: DepthState { test: 0, write: 0, compare: CompareOp::Always as u8 },
        ..plain(0, first, targets::HALOS, true)
    }
    .with_len(n);
    let mut batches = [run_of(0, 3), run_of(3, 2)];
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &[WorldBind { flags: flags::REACT, ..bind(h) }]);
    assert_eq!((r.out.status, r.out.drawn, r.out.draws), (status::RECORDED, 2, 2), "a run is one draw");
    let draws: Vec<_> = cmds(&r.words)
        .into_iter()
        .filter_map(|c| match c {
            Cmd::Draw(d) => Some((d.verts, d.insts, d.first_vert, d.first_inst)),
            _ => None,
        })
        .collect();
    assert_eq!(draws, vec![(4, 3, 0, 0), (4, 2, 0, 3)], "a run's first element rides the base instance");
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.targets.depth, p.targets.colors[0], p.topo), (Format::Unknown as u8, Format::Rgba16F as u8, Topology::TriangleStrip as u8));
    assert_eq!((p.blend[0].src_rgb, p.blend[0].dst_rgb), (BlendFactor::One as u8, BlendFactor::One as u8), "added");
    assert_eq!((p.blend[1].enable, p.blend[1].dst_rgb), (1, BlendFactor::OneMinusSrcColor as u8), "the mask takes coverage");
}

#[test]
fn the_highlight_glow_draws_at_the_display_into_the_screen_in_its_format() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "highlight glow");
    let f = WorldFrame {
        index: BufferId::NULL,
        commands: BufferId::NULL,
        counts: BufferId::NULL,
        depth: DepthAttachment::default(),
        n_colors: 1,
        kind: kind::HIGHLIGHT_GLOW,
        viewport_x: 7,
        viewport_y: 9,
        screen: Format::Rgba8 as u8,
        ..frame()
    };
    let quads = WorldBatch {
        plain: plain::INSTANCED,
        group: 4,
        blend: 19,
        depth: DepthState { test: 0, write: 0, compare: CompareOp::Always as u8 },
        ..plain(0, 0, targets::SCREEN, true)
    }
    .with_len(6);
    let r = run(&mut s, &mut c, &dev, &f, &mut [quads], &[bind(h)]);
    assert_eq!((r.out.status, r.out.drawn, r.out.draws), (status::RECORDED, 1, 1));
    let seen: Vec<_> = cmds(&r.words)
        .into_iter()
        .filter_map(|c| match c {
            Cmd::SetViewport(v) => Some((v.x, v.y, v.w, v.h, 0)),
            Cmd::Draw(d) => Some((d.verts as i32, d.insts as i32, d.first_vert as i32, d.first_inst as i32, 1)),
            _ => None,
        })
        .collect();
    assert_eq!(seen, vec![(7, 9, f.viewport_w, f.viewport_h, 0), (4, 6, 0, 0, 1)], "one instanced strip at the display");
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.targets.depth, p.targets.color_count, p.targets.colors[0]), (Format::Unknown as u8, 1, Format::Rgba8 as u8));
    assert_eq!((p.blend[0].src_rgb, p.blend[0].dst_rgb), (BlendFactor::One as u8, BlendFactor::One as u8), "added");
}

#[test]
fn the_highlight_mask_sets_its_bias_once_and_draws_each_entry_biased_under_its_own_test() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "highlight mask");
    let f = WorldFrame { indirect: 0, commands: BufferId::NULL, counts: BufferId::NULL, kind: kind::HIGHLIGHT_MASK, bias: [-1.5, -4.0], ..frame() };
    let entry = |draw, cutout: bool| WorldBatch {
        depth: DepthState { test: 1, write: 0, compare: if cutout { CompareOp::Equal } else { CompareOp::GreaterEqual } as u8 },
        raster: RasterState { depth_bias: u8::from(!cutout), ..RasterState::default() },
        sorted: 1,
        ..batch(0, draw, 1, targets::MASK)
    };
    let mut batches = [entry(2, false), entry(5, true)];
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &[bind(h)]);
    assert_eq!((r.out.status, r.out.drawn, r.out.draws), (status::RECORDED, 2, 2));
    let seen: Vec<_> = cmds(&r.words)
        .into_iter()
        .filter_map(|c| match c {
            Cmd::SetDepthBias(b) => Some((b.factor, b.units, 0, 0)),
            Cmd::SetDepthState(d) => Some((0.0, 0.0, 1, i32::from(d.compare))),
            Cmd::SetRasterState(r) => Some((0.0, 0.0, 2, i32::from(r.depth_bias))),
            Cmd::DrawIndexedMulti { counts, .. } => Some((0.0, 0.0, 3, counts[0])),
            _ => None,
        })
        .collect();
    assert_eq!(
        seen,
        vec![
            (-1.5, -4.0, 0, 0),
            (0.0, 0.0, 1, CompareOp::GreaterEqual as i32),
            (0.0, 0.0, 2, 1),
            (0.0, 0.0, 3, 5),
            (0.0, 0.0, 1, CompareOp::Equal as i32),
            (0.0, 0.0, 2, 0),
            (0.0, 0.0, 3, 8),
        ],
        "the bias once as the pass opens; a solid entry biased and nearer-or-equal, a cutout one unbiased and equal"
    );
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.targets.color_count, p.targets.colors[0], p.targets.depth), (1, Format::Rgba8 as u8, Format::D32F as u8));
    let f = WorldFrame { bias: [0.0; 2], ..f };
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &[bind(h)]);
    assert!(!cmds(&r.words).iter().any(|c| matches!(c, Cmd::SetDepthBias(_))), "no bias, none set");
}

#[test]
fn a_plain_batch_with_no_commands_sits_out_and_a_cast_clamps() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "grass depth");
    let f = WorldFrame { commands: BufferId::NULL, ..frame() };
    let mut batches = [plain(0, 0, targets::CAST, false)];
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &[bind(h)]);
    assert_eq!((r.out.drawn, r.out.sat_out), (0, 1));
    let f = WorldFrame { depth_clamp: 1, ..frame() };
    assert_eq!(prewarm(&mut c, &dev, h, &f, &plain(0, 0, targets::CAST, true), 0, true), Ahead::Made);
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!(
        (p.targets.color_count, p.raster.depth_clamp, p.raster.cull, p.topo),
        (0, 1, CullMode::None as u8, Topology::TriangleStrip as u8)
    );
    let pipes = dev.live("pipeline");
    let mut batches = [plain(0, 0, targets::CAST, true)];
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &[bind(h)]);
    assert_eq!((r.out.drawn, dev.live("pipeline")), (1, pipes), "the record takes the prewarmed pipeline");
}

#[test]
fn the_precipitation_draws_its_commands_and_crowns_over_the_scene_and_after_the_resolve_alone() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "rain");
    let tested = DepthState { test: 1, write: 0, compare: CompareOp::GreaterEqual as u8 };
    let f = WorldFrame { index: BufferId::NULL, counts: BufferId::NULL, kind: kind::WEATHER, ..frame() };
    let crowns = WorldBatch { plain: plain::INSTANCED, group: 4, depth: tested, blend: 18, ..plain(0, 0, targets::PARTICLES, true) };
    let mut batches = [
        WorldBatch { depth: tested, blend: 18, ..plain(0, 0, targets::PARTICLES, true) },
        WorldBatch { depth: tested, blend: 18, ..plain(0, 1, targets::PARTICLES, true) },
        crowns.with_len(7),
    ];
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &[WorldBind { flags: flags::REACT, ..bind(h) }]);
    assert_eq!((r.out.status, r.out.drawn, r.out.draws), (status::RECORDED, 3, 3));
    let (mut fall, mut drawn) = (Vec::new(), Vec::new());
    for c in cmds(&r.words) {
        match c {
            Cmd::DrawIndirect(d) => fall.push((d.commands, d.offset, d.max_draws)),
            Cmd::Draw(d) => drawn.push((d.verts, d.insts, d.first_vert, d.first_inst)),
            _ => {}
        }
    }
    assert_eq!(fall, vec![(BufferId(30), 0, 1), (BufferId(30), 16, 1)], "the fall's command, then the drips'");
    assert_eq!(drawn, vec![(4, 7, 0, 0)], "a crown is an instance of a four-vertex strip");
    assert_eq!(dev.live("pipeline"), 1, "the three draw with one pipeline");
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!(p.topo, Topology::TriangleStrip as u8);
    assert_eq!((p.targets.color_count, p.targets.colors[0], p.targets.colors[1]), (2, Format::Rgba16F as u8, Format::R8 as u8));
    assert_eq!(p.targets.depth, Format::D32F as u8);
    assert_eq!(
        (p.blend[0].src_rgb, p.blend[0].dst_rgb, p.blend[0].src_a, p.blend[0].dst_a),
        (BlendFactor::One as u8, BlendFactor::OneMinusSrcAlpha as u8, BlendFactor::One as u8, BlendFactor::OneMinusSrcAlpha as u8),
        "premultiplied"
    );
    assert_eq!((p.blend[1].enable, p.blend[1].dst_rgb), (1, BlendFactor::OneMinusSrcColor as u8), "the mask takes coverage");
    // after the resolve: one colour target, no depth and no mask
    let late = WorldBatch { depth: DepthState::default(), blend: 18, ..plain(0, 0, targets::WEATHER_LATE, true) };
    assert_eq!(prewarm(&mut c, &dev, h, &f, &late, flags::REACT, true), Ahead::Made);
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.targets.color_count, p.targets.colors[0], p.targets.depth), (1, Format::Rgba16F as u8, Format::Unknown as u8));
    assert_eq!((p.blend[0].src_rgb, p.blend[0].dst_rgb), (BlendFactor::One as u8, BlendFactor::OneMinusSrcAlpha as u8));
    assert_eq!(kind::name(kind::WEATHER_LATE), "the precipitation after the resolve");
}

/// The task and mesh stages draw in the same pass as the crowns, by a pipeline a worker built ahead.
#[test]
fn a_mesh_program_draws_its_workgroups_by_the_pipeline_built_ahead() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let mesh = Stages { ts: ShaderId(5), ms: ShaderId(6), fs: ShaderId(2), ..Stages::default() };
    let h = c.add_with(&dev, mesh, &plan(), "rain mesh");
    let f = WorldFrame { index: BufferId::NULL, commands: BufferId::NULL, kind: kind::WEATHER, ..frame() };
    let mut batches = [WorldBatch { plain: plain::MESH, blend: 18, ..plain(0, 0, targets::PARTICLES, true) }.with_len(25)];
    dev.refuse("vk rain mesh world", Refusal::NotYet);
    assert_eq!(prewarm(&mut c, &dev, h, &f, &batches[0], 0, false), Ahead::Building);
    assert_eq!(dev.live("pipeline"), 0);
    dev.s.borrow_mut().refuse.clear();
    assert_eq!(prewarm(&mut c, &dev, h, &f, &batches[0], 0, false), Ahead::Made, "asked again once it is built");
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.vs, p.ts, p.ms, p.fs), (ShaderId(0), ShaderId(5), ShaderId(6), ShaderId(2)));
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &[bind(h)]);
    assert_eq!((r.out.status, r.out.drawn, r.out.draws, dev.live("pipeline")), (status::RECORDED, 1, 1, 1));
    let tasks: Vec<_> = cmds(&r.words).iter().filter_map(|c| if let Cmd::DrawMeshTasks(d) = c { Some((d.x, d.y, d.z)) } else { None }).collect();
    assert_eq!(tasks, vec![(25, 1, 1)]);
    // a refusal is kept, and an unknown program is one
    let late = WorldBatch { targets: targets::WEATHER_LATE, ..batches[0] };
    dev.refuse("vk rain mesh world", Refusal::Driver);
    assert_eq!(prewarm(&mut c, &dev, h, &f, &late, 0, false), Ahead::Refused);
    dev.s.borrow_mut().refuse.clear();
    assert_eq!(prewarm(&mut c, &dev, h, &f, &late, 0, false), Ahead::Refused);
    assert_eq!(prewarm(&mut c, &dev, 0xDEAD, &f, &late, 0, false), Ahead::Refused);
    assert!(c.remove(&dev, h));
    assert_eq!(dev.live("pipeline"), 0, "the pipelines go with their program");
    let no_mesh = Stages { ts: ShaderId(5), fs: ShaderId(2), ..Stages::default() };
    assert_eq!(c.add_with(&dev, no_mesh, &plan(), "no mesh"), 0);
}

#[test]
fn the_storm_draws_its_sky_and_bolts_keeping_the_scene_alpha() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let (sky, bolts) = (c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "storm sky"), c.add(&dev, ShaderId(3), ShaderId(4), &plan(), "bolts"));
    let tested = DepthState { test: 1, write: 0, compare: CompareOp::GreaterEqual as u8 };
    let f = WorldFrame { index: BufferId::NULL, counts: BufferId::NULL, kind: kind::STORM, ..frame() };
    let full = WorldBatch { plain: plain::INSTANCED, group: 3, depth: DepthState::default(), blend: 18, ..plain(0, 0, targets::STORM, true) };
    let bolt = WorldBatch { plain: plain::INSTANCED, group: 4, depth: tested, blend: 19, ..plain(1, 0, targets::STORM, true) };
    let mut batches = [full.with_len(1), bolt.with_len(5)];
    let binds = [WorldBind { flags: flags::REACT, ..bind(sky) }, WorldBind { flags: flags::REACT, ..bind(bolts) }];
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &binds);
    assert_eq!((r.out.status, r.out.drawn, r.out.draws), (status::RECORDED, 2, 2));
    let drawn: Vec<_> = cmds(&r.words)
        .into_iter()
        .filter_map(|c| match c {
            Cmd::Draw(d) => Some((d.verts, d.insts, d.first_vert, d.first_inst)),
            _ => None,
        })
        .collect();
    assert_eq!(drawn, vec![(3, 1, 0, 0), (4, 5, 0, 0)], "the full-screen triangle, then a strip per segment");
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.targets.color_count, p.targets.colors[0], p.targets.colors[1]), (2, Format::Rgba16F as u8, Format::R8 as u8));
    assert_eq!(
        (p.blend[0].src_rgb, p.blend[0].dst_rgb, p.blend[0].src_a, p.blend[0].dst_a),
        (BlendFactor::One as u8, BlendFactor::One as u8, BlendFactor::Zero as u8, BlendFactor::One as u8),
        "the bolts add, and keep the scene alpha"
    );
    assert_eq!((p.blend[1].enable, p.blend[1].dst_rgb), (1, BlendFactor::OneMinusSrcColor as u8), "the mask takes coverage");
    // the clouds before the effects: the scene colour alone, premultiplied, its alpha kept
    let clouds = WorldBatch { depth: tested, blend: 18, ..full.with_len(1) };
    assert_eq!(prewarm(&mut c, &dev, sky, &f, &WorldBatch { targets: targets::STORM_SKY, ..clouds }, flags::REACT, true), Ahead::Made);
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.targets.color_count, p.targets.colors[0], p.targets.depth), (1, Format::Rgba16F as u8, Format::D32F as u8));
    assert_eq!(
        (p.blend[0].src_rgb, p.blend[0].dst_rgb, p.blend[0].src_a, p.blend[0].dst_a),
        (BlendFactor::One as u8, BlendFactor::OneMinusSrcAlpha as u8, BlendFactor::Zero as u8, BlendFactor::One as u8)
    );
    assert_eq!(kind::name(kind::STORM_SKY), "the storm clouds");
}

#[test]
fn the_water_cover_draws_its_own_table_by_format_into_a_cover_layer_under_gl_depth() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "depth");
    let mut f = WorldFrame {
        indirect: 0,
        commands: BufferId::NULL,
        counts: BufferId::NULL,
        kind: kind::WATER_COVER,
        depth_clamp: 1,
        samples: 4,
        viewport_w: 512,
        viewport_h: 512,
        ..frame()
    };
    f.depth = DepthAttachment { image: ImageId(9), layer: 2, load: LoadOp::Load as u8, store: StoreOp::Store as u8, depth: 1.0, ..DepthAttachment::default() };
    let gl = DepthState { test: 1, write: 1, compare: CompareOp::LessEqual as u8 };
    let run_of = |layout, start, len| WorldBatch {
        push: WorldPush { draw_base: start, alpha_cut: -1.0, ..WorldPush::default() },
        layout: VertexLayoutId(layout),
        depth: gl,
        raster: RasterState { cull: CullMode::None as u8, depth_clamp: 1, ..RasterState::default() },
        sorted: 1,
        ..batch(0, start, len, targets::COVER_DEPTH)
    };
    let mut batches = [run_of(4, 0, 2), run_of(6, 2, 3)];
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &[bind(h)]);
    assert_eq!((r.out.status, r.out.drawn, r.out.draws), (status::RECORDED, 2, 5));
    let v = cmds(&r.words);
    let (mut pushes, mut multi, mut depths) = (Vec::new(), Vec::new(), Vec::new());
    for c in &v {
        match c {
            Cmd::BeginRenderPass { pass, colors } => {
                assert!(colors.is_empty());
                assert_eq!((pass.depth.image, pass.depth.layer, pass.depth.load), (ImageId(9), 2, LoadOp::Load as u8), "the layer kept");
            }
            Cmd::SetDepthState(d) => depths.push(d.compare),
            Cmd::PushConstants { bytes, .. } => pushes.push(bytemuck::pod_read_unaligned::<WorldPush>(bytes).draw_base),
            Cmd::DrawIndexedMulti { counts, first_indices, base_vertices, .. } => {
                multi.push((counts.to_vec(), first_indices.to_vec(), base_vertices.to_vec()))
            }
            Cmd::DrawIndexedIndirect(_) => panic!("the cover draws direct"),
            _ => {}
        }
    }
    assert_eq!(depths, vec![CompareOp::LessEqual as u8; 2], "the GL cover's depth, with each format's pipeline");
    assert_eq!(pushes, vec![0, 2], "each run's slots from its start");
    assert_eq!(multi, vec![(vec![3, 4], vec![10, 11], vec![100, 101]), (vec![5, 6, 7], vec![12, 13, 14], vec![102, 103, 104])]);
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!(
        (p.layout, p.targets.color_count, p.targets.depth, p.targets.samples, p.raster.depth_clamp, p.raster.cull),
        (VertexLayoutId(6), 0, Format::D32F as u8, 1, 1, CullMode::None as u8),
        "a single-sampled clamped depth-only pipeline whatever the coverage's samples"
    );
    assert_eq!(kind::name(kind::WATER_COVER), "the water cover");
}

#[test]
fn the_fluid_water_draws_its_own_vertices_and_the_waterfalls_blend_over_a_separate_alpha() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "fluid water");
    // no commands and no index: the tiles' own vertices
    let f = WorldFrame { index: BufferId::NULL, commands: BufferId::NULL, counts: BufferId::NULL, kind: kind::FLUID_WATER, ..frame() };
    let tile = |first, verts, targets, blend| WorldBatch {
        push: WorldPush { alpha_cut: 0.1, ..WorldPush::default() },
        plain: plain::VERTICES,
        layout: VertexLayoutId(7),
        vertices: BufferId(44),
        blend,
        ..plain(0, first, targets, false)
    }
    .with_len(verts);
    let bare = WorldBatch { vertices: BufferId::NULL, ..tile(0, 6, targets::PARTICLES, 0) };
    let mut batches = [tile(0, 12, targets::PARTICLES, 2), bare, tile(18, 6, targets::FALLS, 0)];
    let r = run(&mut s, &mut c, &dev, &f, &mut batches, &[WorldBind { flags: flags::REACT, ..bind(h) }]);
    assert_eq!((r.out.status, r.out.drawn, r.out.draws, r.out.sat_out), (status::RECORDED, 2, 2, 1), "one with no vertices sits out");
    let (mut draws, mut vbos) = (Vec::new(), Vec::new());
    for c in cmds(&r.words) {
        match c {
            Cmd::Draw(d) => draws.push((d.verts, d.insts, d.first_vert, d.first_inst)),
            Cmd::BindVertexBuffer(b) => vbos.push(b.buffer),
            Cmd::BindIndexBuffer(_) | Cmd::DrawIndexedIndirect(_) | Cmd::DrawIndexedMulti { .. } => panic!("the tiles draw no index"),
            _ => {}
        }
    }
    assert_eq!(draws, vec![(12, 1, 0, 0), (6, 1, 18, 0)]);
    assert_eq!(vbos, vec![BufferId(44)], "the tiles' vertices, bound once for both");
    let falls = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((falls.layout, falls.targets.color_count, falls.targets.depth), (VertexLayoutId(7), 2, Format::D32F as u8));
    assert_eq!(
        (falls.blend[0].src_rgb, falls.blend[0].dst_rgb, falls.blend[0].src_a, falls.blend[0].dst_a),
        (BlendFactor::SrcAlpha as u8, BlendFactor::OneMinusSrcAlpha as u8, BlendFactor::One as u8, BlendFactor::OneMinusSrcAlpha as u8)
    );
    assert_eq!((falls.blend[1].enable, falls.blend[1].dst_rgb), (1, BlendFactor::OneMinusSrcColor as u8), "the mask takes coverage");
    assert_eq!((kind::name(kind::FLUID_WATER), kind::name(kind::FLUID_FALLS)), ("the fluid water", "the waterfalls"));
}

#[test]
fn every_kind_is_said_live_under_a_bit_of_its_own_the_fluid_pair_included() {
    // the kinds the module names, by value: the run 0..=26 and the five past it
    let named: Vec<u8> = (0..27).chain([30, 31, 32, 33, 34]).collect();
    for (i, &a) in named.iter().enumerate() {
        for &b in &named[i + 1..] {
            assert_ne!(live_bit(a), live_bit(b), "kinds {a} and {b} share a LIVE bit");
        }
    }
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "fluid water");
    let tile = WorldBatch { plain: plain::VERTICES, layout: VertexLayoutId(7), vertices: BufferId(44), ..plain(0, 0, targets::PARTICLES, false) }
        .with_len(6);
    for k in [kind::FLUID_WATER, kind::FLUID_FALLS] {
        let f = WorldFrame { index: BufferId::NULL, commands: BufferId::NULL, counts: BufferId::NULL, kind: k, ..frame() };
        let r = run(&mut s, &mut c, &dev, &f, &mut [tile], &[bind(h)]);
        assert_eq!((r.out.status, r.out.drawn), (status::RECORDED, 1));
    }
    assert_eq!(s.live, live_bit(kind::FLUID_WATER) | live_bit(kind::FLUID_FALLS), "the waterfalls are said after the fluid water");
}

#[test]
fn a_bind_names_its_diffuse() {
    use cx_host::services::alloy::owned_textures::{vk_get_meta, vk_seat_synthetic, vk_unpark_synthetic};
    let _serial = TEST_SERIAL.lock();
    const GL: u32 = 0x7B00_0001;
    let dev = FakeDevice::new(1);
    dev.s.borrow_mut().frame = 88;
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "water");
    let mut batches = [batch(0, 0, 1, targets::FORWARD), batch(1, 1, 1, targets::FORWARD)];
    vk_seat_synthetic(GL, 610);
    let r = run(&mut s, &mut c, &dev, &frame(), &mut batches, &[WorldBind { tex: GL as i32, ..bind(h) }, bind(h)]);
    let drawn = vk_get_meta(GL).unwrap().drawn;
    vk_unpark_synthetic(GL);
    let seen: Vec<_> = cmds(&r.words)
        .iter()
        .filter_map(|c| match c {
            Cmd::BindSet { sampled, .. } => Some(sampled[1].image),
            _ => None,
        })
        .collect();
    assert_eq!((seen, drawn), (vec![ImageId(610), STAND_IN], 88), "its texture, marked drawn in the device's frame");
}

#[test]
fn the_frames_own_draws_are_recorded_as_a_table_of_the_same() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "depth");
    let draw = |k: u32| CullSrcRecPod { index_count: 3 + k, first_index: 10 + k, base_vertex: 100 + k, slot: 7, batch: 1, index_count1: 5, ..CullSrcRecPod::default() };
    let draws: Vec<_> = (0..7).map(draw).collect();
    let mut recorded = |sources: &[CullSrcRecPod], counts: &[i32], offsets: &[isize], bases: &[i32]| {
        // the last one reaches past the end of the table
        let mut batches = [batch(0, 0, 2, targets::PREPASS), batch(0, 4, 3, targets::PREPASS), batch(0, 5, 3, targets::PREPASS)];
        let mut bytes = vec![0u8; 4096];
        let arena = Arena::new(&mut bytes, 0, 448, 64, ARENA).unwrap();
        let own = [ImageBinding { slot: 0, image: ImageId(77), sampler: SamplerId(2), mip: 0 }];
        let mut input =
            WorldInputs { batches: &mut batches, binds: &[bind(h)], sampled: &own, images: &[], storage: &[], counts, offsets, bases, sources, frame_binds: &frame_binds() };
        let mut out = WorldOut::default();
        s.record(&mut c, &dev, &frame(), &mut input, &arena, &mut out);
        let mut words = vec![0u64; out.bytes as usize / 8];
        assert!(encoded::take(bytemuck::cast_slice_mut(&mut words)));
        (words, batches.map(|b| b.drawn), out.draws)
    };
    let table = recorded(&[], &[3, 4, 5, 6, 7, 8, 9], &[20, 22, 24, 26, 28, 30, 32], &[100, 101, 102, 103, 104, 105, 106]);
    assert_eq!((table.1, table.2), ([1, 1, 0], 5));
    assert_eq!(recorded(&draws, &[], &[], &[]), table);
}

#[test]
fn the_jitter_moves_the_viewport_of_the_worlds_surfaces_alone() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (WorldState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "lit");
    let mut shift = |f: WorldFrame| {
        let f = WorldFrame { indirect: 1, ..f };
        let r = run(&mut s, &mut c, &dev, &f, &mut [batch(0, 0, 1, targets::PREPASS)], &[bind(h)]);
        assert_eq!((r.out.status, r.out.drawn), (status::RECORDED, 1));
        let seen = cmds(&r.words);
        let draw = seen.iter().position(|c| matches!(c, Cmd::DrawIndexedIndirect(_))).expect("it draws");
        seen[..draw].iter().find_map(|c| if let Cmd::SetViewportShift(v) = c { Some((v.x, v.y)) } else { None })
    };
    // a quarter of a pixel right and an eighth down, of 640 x 360
    let jitter = [0.5 / 640.0, -0.25 / 360.0];
    for kind in [
        kind::GBUF,
        kind::PREPASS,
        kind::DECAL,
        kind::COVER,
        kind::OIT_FRONT,
        kind::OIT,
        kind::BLENDED,
        kind::WATER,
        kind::GLOW,
        kind::MOVER,
        kind::HIGHLIGHT_MASK,
        kind::GLASS,
        kind::SNOW_SHEET,
    ] {
        let (x, y) = shift(WorldFrame { kind, jitter, ..frame() }).expect("shifted ahead of the first draw");
        assert!((x - 0.25).abs() < 1e-6 && (y + 0.125).abs() < 1e-6, "{}: {x}, {y}", kind::name(kind));
        assert_eq!(shift(WorldFrame { kind, ..frame() }), None, "{} with no jitter", kind::name(kind));
    }
    // another camera's passes, and those whose own camera holds the jitter
    for kind in [kind::PROBE, kind::MIRROR, kind::GRASS, kind::PARTICLES, kind::BEAMS, kind::WEATHER, kind::FLUID_WATER] {
        assert_eq!(shift(WorldFrame { kind, jitter, ..frame() }), None, "{}", kind::name(kind));
    }
}
