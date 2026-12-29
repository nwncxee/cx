//! The fluid effects against a fake device: what each step records, which frames sit out, the two pipeline states,
//! the prewarm and the LIVE bits.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::{BufferId, CompareOp, ShaderId};

use super::*;
use crate::TEST_SERIAL;
use crate::colour::{PlanEntry, Waits};
use crate::colour::plan::{class, ubo};
use crate::fake::FakeDevice;

const ARENA: BufferId = BufferId(900);

#[derive(Debug, PartialEq, Clone)]
enum Seen {
    Upload(i64, usize),
    Pipe,
    Bind(usize, Vec<u32>),
    Pass(u32, u8, u32, u32),
    Draw(i32, i32),
    Indirect(u32, i32),
    EndPass,
}

fn seen(bytes: i32) -> Vec<Seen> {
    if bytes <= 0 {
        return Vec::new();
    }
    let mut w = vec![0u64; bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
    let mut v = Vec::new();
    while let Some(c) = r.next().unwrap() {
        match c {
            Cmd::UpdateBuffer { head, bytes } => v.push(Seen::Upload(head.offset, bytes.len())),
            Cmd::SetPipeline(_) => v.push(Seen::Pipe),
            Cmd::BindSet { uniforms, storage, .. } => {
                v.push(Seen::Bind(uniforms.len(), storage.iter().map(|b| b.buffer.0).collect()));
            }
            Cmd::BeginRenderPass { pass, colors } => {
                v.push(Seen::Pass(colors[0].image.0, colors[0].load, colors.get(1).map_or(0, |c| c.image.0), pass.depth.image.0));
            }
            Cmd::Draw(d) => v.push(Seen::Draw(d.verts, d.insts)),
            Cmd::DrawIndirect(d) => v.push(Seen::Indirect(d.commands.0, d.max_draws)),
            Cmd::EndRenderPass => v.push(Seen::EndPass),
            Cmd::SetViewport(_) | Cmd::SetDepthRange(_) => {}
            Cmd::End => break,
            other => panic!("unexpected {other:?}"),
        }
    }
    v
}

fn plan(storage: bool) -> Vec<PlanEntry> {
    let mut p = vec![
        PlanEntry { binding: 5, class: class::UBO, kind: ubo::LOOSE, ..PlanEntry::default() },
        PlanEntry { binding: 6, class: class::UBO, kind: ubo::PASS, ..PlanEntry::default() },
    ];
    if storage {
        p.push(PlanEntry { binding: 12, class: class::SSBO, kind: 0, ..PlanEntry::default() });
        p.push(PlanEntry { binding: 13, class: class::SSBO, kind: 0, ..PlanEntry::default() });
    }
    p
}

fn binds(pass: bool) -> FrameBinds {
    let mut t = FrameBinds::default();
    t.ubo[ubo::ZERO as usize].buffer = BufferId(800);
    t.ssbo[0].buffer = BufferId(801);
    if pass {
        t.ubo[ubo::PASS as usize] = BufferBinding { slot: 0, buffer: ARENA, offset: 0, bytes: 64 };
    }
    t
}

fn frame(step: u8, prog: ProgHandle) -> FluidFxFrame {
    FluidFxFrame {
        color: ImageId(1),
        react: ImageId(2),
        depth: if step == STEP_SPLASH || step == STEP_MOVES { ImageId(3) } else { ImageId::default() },
        w: 640,
        h: 360,
        prog,
        storage: [
            BufferBinding { slot: 12, buffer: BufferId(30), offset: 0, bytes: 0 },
            BufferBinding { slot: 13, buffer: BufferId(31), offset: 0, bytes: 0 },
        ],
        commands: BufferId(31),
        loose_at: 64,
        loose_len: 32,
        step,
        compare: CompareOp::GreaterEqual as u8,
        writes_react: 1,
        ..FluidFxFrame::default()
    }
}

fn run(s: &mut FluidFxState, c: &mut ColourState, dev: &FakeDevice, f: &FluidFxFrame, pass: bool) -> FluidFxOut {
    run_used(s, c, dev, f, pass).0
}

/// [`run`], and the arena's end after it.
fn run_used(s: &mut FluidFxState, c: &mut ColourState, dev: &FakeDevice, f: &FluidFxFrame, pass: bool) -> (FluidFxOut, usize) {
    let mut bytes = vec![0u8; 4096];
    let mut arena = Arena::new(&mut bytes, 64, 96, 64, ARENA).unwrap();
    let mut out = FluidFxOut::default();
    s.record(c, dev, f, &binds(pass), &mut arena, &mut out);
    (out, arena.used())
}

#[test]
fn the_splash_draws_its_strips_indirect_over_colour_mask_and_depth() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (FluidFxState::fresh(0), ColourState::fresh(0));
    let p = c.add(&dev, ShaderId(1), ShaderId(2), &plan(true), "fluid splash");
    let (out, used) = run_used(&mut s, &mut c, &dev, &frame(STEP_SPLASH, p), true);
    assert_eq!((out.status, out.drawn, used), (status::RECORDED, 1, 96));
    assert_eq!(
        seen(out.bytes),
        vec![
            Seen::Upload(64, 32),
            Seen::Pass(1, LoadOp::Load as u8, 2, 3),
            Seen::Pipe,
            Seen::Bind(2, vec![30, 31]),
            Seen::Indirect(31, 1),
            Seen::EndPass,
        ]
    );
    assert_eq!(s.live, STEP_SPLASH);
}

#[test]
fn strips_after_the_upscale_draw_over_the_colour_alone() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (FluidFxState::fresh(0), ColourState::fresh(0));
    let p = c.add(&dev, ShaderId(1), ShaderId(2), &plan(true), "fluid splash");
    let f = frame(STEP_LATE, p);
    let out = run(&mut s, &mut c, &dev, &f, true);
    assert_eq!((out.status, out.drawn), (status::RECORDED, 1));
    let drawn = seen(out.bytes);
    assert!(drawn.contains(&Seen::Pass(1, LoadOp::Load as u8, 0, 0)) && drawn.contains(&Seen::Indirect(31, 1)), "{drawn:?}");
    let st = state(&f);
    assert_eq!((st.topo, st.depth.test, st.targets.color_count, st.targets.depth), (Topology::TriangleStrip as u8, 0, 1, Format::Unknown as u8));
    assert_eq!((st.blend[0].enable, st.blend[1]), (1, AttachmentBlend::default()));
}

#[test]
fn strips_into_the_velocity_write_their_depth_and_blend_nothing() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (FluidFxState::fresh(0), ColourState::fresh(0));
    let p = c.add(&dev, ShaderId(1), ShaderId(2), &plan(false), "spill velocity");
    let f = frame(STEP_MOVES, p);
    let out = run(&mut s, &mut c, &dev, &f, true);
    assert_eq!((out.status, out.drawn), (status::RECORDED, 1));
    let drawn = seen(out.bytes);
    assert!(drawn.contains(&Seen::Pass(1, LoadOp::Load as u8, 0, 3)) && drawn.contains(&Seen::Indirect(31, 1)), "{drawn:?}");
    let st = state(&f);
    assert_eq!((st.depth.test, st.depth.write, st.targets.color_count, st.targets.colors[0]), (1, 1, 1, Format::Rg16F as u8));
    assert_eq!((st.blend[0], state(&frame(STEP_SPLASH, p)).depth.write), (AttachmentBlend::default(), 0));
}

#[test]
fn the_lens_draws_one_triangle_over_colour_and_mask_alone() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (FluidFxState::fresh(0), ColourState::fresh(0));
    let p = c.add(&dev, ShaderId(1), ShaderId(2), &plan(false), "fluid underwater");
    let out = run(&mut s, &mut c, &dev, &frame(STEP_LENS, p), true);
    assert_eq!((out.status, out.drawn), (status::RECORDED, 1));
    assert_eq!(
        seen(out.bytes),
        vec![
            Seen::Upload(64, 32),
            Seen::Pass(1, LoadOp::DontCare as u8, 2, 0),
            Seen::Pipe,
            Seen::Bind(2, vec![]),
            Seen::Draw(3, 1),
            Seen::EndPass,
        ]
    );
}

#[test]
fn the_pipeline_states_match_the_shim_s() {
    let sp = state(&frame(STEP_SPLASH, 1));
    assert_eq!((sp.topo, sp.depth.test, sp.depth.write), (Topology::TriangleStrip as u8, 1, 0));
    assert_eq!(sp.depth.compare, CompareOp::GreaterEqual as u8);
    assert_eq!((sp.blend[0].enable, sp.blend[0].dst_rgb, sp.blend[0].dst_a), (1, BlendFactor::OneMinusSrcAlpha as u8, BlendFactor::OneMinusSrcAlpha as u8));
    assert_eq!((sp.blend[1].enable, sp.blend[1].dst_rgb), (1, BlendFactor::OneMinusSrcColor as u8));
    assert_eq!((sp.targets.color_count, sp.targets.colors[1], sp.targets.depth), (2, Format::R8 as u8, Format::D32F as u8));
    let mut f = frame(STEP_LENS, 1);
    f.writes_react = 0;
    let l = state(&f);
    assert_eq!((l.topo, l.depth.test, l.raster.cull), (Topology::Triangles as u8, 0, CullMode::None as u8));
    assert_eq!(l.blend[0], AttachmentBlend::default(), "the lens writes its colour unblended");
    assert_eq!((l.blend[1].enable, l.blend[1].masked), (0, ColorMask::all().bits()));
    assert_eq!((l.targets.colors[0], l.targets.depth), (Format::Rgba16F as u8, Format::Unknown as u8));
}

#[test]
fn an_empty_frame_a_missing_block_or_a_refused_pipeline_sits_out() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (FluidFxState::fresh(0), ColourState::fresh(0));
    let p = c.add(&dev, ShaderId(1), ShaderId(2), &plan(true), "fluid splash");
    let mut f = frame(STEP_SPLASH, p);
    f.w = 0;
    assert_eq!(run(&mut s, &mut c, &dev, &f, true).status, status::IDLE);
    f = frame(STEP_SPLASH, p);
    f.loose_at = -1;
    assert_eq!(run(&mut s, &mut c, &dev, &f, true).status, status::IDLE);
    let out = run(&mut s, &mut c, &dev, &frame(STEP_SPLASH, p), false);
    assert_eq!((out.status, out.bytes), (status::IDLE, 0), "the pass block was not staged");
    assert_eq!(run(&mut s, &mut c, &dev, &frame(7, p), true).status, status::FAILED);
    let q = c.add(&dev, ShaderId(3), ShaderId(4), &plan(false), "lens");
    dev.refuse("vk lens fluid underwater", Refusal::BadArg);
    assert_eq!(run(&mut s, &mut c, &dev, &frame(STEP_LENS, q), true).status, status::IDLE);
    assert_eq!(s.live, 0);
}

#[test]
fn a_prewarm_makes_the_pipeline_and_records_nothing() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (FluidFxState::fresh(0), ColourState::fresh(0));
    let p = c.add(&dev, ShaderId(1), ShaderId(2), &plan(false), "fluid underwater");
    let mut f = frame(STEP_LENS, p);
    f.warm = 1;
    let out = run(&mut s, &mut c, &dev, &f, false);
    assert_eq!((out.status, out.bytes), (status::IDLE, 0));
    assert_eq!(dev.live("pipeline"), 1);
    f.warm = 0;
    assert_eq!(run(&mut s, &mut c, &dev, &f, true).status, status::RECORDED);
    assert_eq!(dev.live("pipeline"), 1, "the frame draws with the prewarmed pipeline");
}

#[test]
fn a_step_shows_once_the_worker_that_builds_it_is_done() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (FluidFxState::fresh(0), ColourState::fresh(0));
    c.set_waits(Waits::Bare);
    for step in [STEP_SPLASH, STEP_LATE, STEP_MOVES, STEP_LENS] {
        let p = c.add(&dev, ShaderId(1), ShaderId(2), &plan(false), "fluid splash");
        dev.s.borrow_mut().busy = true;
        let mut f = frame(step, p);
        f.warm = WARM_AHEAD;
        assert_eq!(run(&mut s, &mut c, &dev, &f, false).status, status::IDLE);
        f.warm = 0;
        assert_eq!(run(&mut s, &mut c, &dev, &f, true).status, status::IDLE, "step {step}");
        dev.s.borrow_mut().busy = false;
        let out = run(&mut s, &mut c, &dev, &f, true);
        assert_eq!(out.status, status::RECORDED, "step {step}");
        assert!(!seen(out.bytes).is_empty());
    }
}

#[test]
fn a_reload_or_a_new_device_says_live_again() {
    let _serial = TEST_SERIAL.lock();
    let (a, b) = (FakeDevice::new(1), FakeDevice::new(2));
    let (mut s, mut c) = (FluidFxState::fresh(0), ColourState::fresh(0));
    let p = c.add(&a, ShaderId(1), ShaderId(2), &plan(false), "fluid underwater");
    assert_eq!(run(&mut s, &mut c, &a, &frame(STEP_LENS, p), true).status, status::RECORDED);
    assert_eq!(s.live, STEP_LENS);
    s.drop_programs(&b);
    assert_eq!(s.live, STEP_LENS, "another device's reload leaves it");
    s.drop_programs(&a);
    assert_eq!(s.live, 0);
    s.live = STEP_LENS;
    s.forget(1);
    assert_eq!((s.key, s.live), (0, 0));
}
