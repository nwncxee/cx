//! The air pass against a fake device: what a frame records and in what order, which lists sit out, and how a
//! missing march, a refused lift, a reload and a new device are answered.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::{BufferId, CompareOp, ImageBinding, SamplerId, ShaderId};

use super::*;
use crate::TEST_SERIAL;
use crate::colour::PlanEntry;
use crate::colour::plan::{class, ubo};
use crate::fake::FakeDevice;

const ARENA: BufferId = BufferId(900);

#[derive(Debug, PartialEq, Clone)]
enum Seen {
    Upload(i64, usize),
    Label(String),
    EndLabel,
    Pipe,
    Bind(usize, usize, usize),
    Dispatch(i32, i32),
    Read(Vec<u32>),
    Pass(u32, u32, u32),
    Draw(i32, i32),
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
            Cmd::BeginLabel(t) => v.push(Seen::Label(String::from(t))),
            Cmd::EndLabel => v.push(Seen::EndLabel),
            Cmd::SetPipeline(_) => v.push(Seen::Pipe),
            Cmd::BindSet { uniforms, storage, sampled, .. } => v.push(Seen::Bind(uniforms.len(), storage.len(), sampled.len())),
            Cmd::Dispatch(d) => v.push(Seen::Dispatch(d.x, d.y)),
            Cmd::ReadImages { images, .. } => v.push(Seen::Read(images.iter().map(|i| i.0).collect())),
            Cmd::BeginRenderPass { pass, colors } => v.push(Seen::Pass(colors[0].image.0, colors[1].image.0, pass.depth.image.0)),
            Cmd::Draw(d) => v.push(Seen::Draw(d.verts, d.insts)),
            Cmd::EndRenderPass => v.push(Seen::EndPass),
            Cmd::SetViewport(_) | Cmd::SetDepthRange(_) => {}
            Cmd::End => break,
            other => panic!("unexpected {other:?}"),
        }
    }
    v
}

fn plan() -> Vec<PlanEntry> {
    vec![
        PlanEntry { binding: 5, class: class::UBO, kind: ubo::LOOSE, ..PlanEntry::default() },
        PlanEntry { binding: 6, class: class::UBO, kind: ubo::PASS, ..PlanEntry::default() },
        PlanEntry { binding: 12, class: class::SSBO, kind: 0, ..PlanEntry::default() },
    ]
}

fn binds() -> FrameBinds {
    let mut t = FrameBinds::default();
    t.ubo[ubo::ZERO as usize].buffer = BufferId(800);
    t.ssbo[0].buffer = BufferId(801);
    t.ubo[ubo::PASS as usize] = BufferBinding { slot: 0, buffer: ARENA, offset: 0, bytes: 64 };
    t
}

fn list(prog: ProgHandle, records: u32, verts: i32, insts: i32) -> AirDraw {
    AirDraw {
        prog,
        storage: BufferBinding { slot: 12, buffer: BufferId(records), offset: 0, bytes: 0 },
        loose_at: 64,
        loose_len: 32,
        verts,
        insts,
        react: 1,
        ..AirDraw::default()
    }
}

fn frame(up: ProgHandle, ribbons: AirDraw, parts: AirDraw, dust: bool) -> AirFrame {
    AirFrame {
        color: ImageId(1),
        react: ImageId(2),
        depth: ImageId(3),
        w: 640,
        h: 360,
        dust_w: if dust { 160 } else { 0 },
        dust_h: if dust { 90 } else { 0 },
        reads: [ImageId(20), ImageId(21), ImageId(3)],
        depth_clear: 0.0,
        up_prog: up,
        ribbons,
        parts,
        compare: CompareOp::GreaterEqual as u8,
        up_react: 1,
        ..AirFrame::default()
    }
}

fn run(s: &mut AirState, c: &mut ColourState, dev: &FakeDevice, f: &AirFrame, dust: bool) -> AirOut {
    run_used(s, c, dev, f, dust).0
}

/// [`run`], and the arena's end after it.
fn run_used(s: &mut AirState, c: &mut ColourState, dev: &FakeDevice, f: &AirFrame, dust: bool) -> (AirOut, usize) {
    let mut bytes = vec![0u8; 4096];
    let mut arena = Arena::new(&mut bytes, 64, 96, 64, ARENA).unwrap();
    let ubos = [BufferBinding { slot: 0, buffer: ARENA, offset: 64, bytes: 32 }];
    let sampled = [ImageBinding { slot: 3, image: ImageId(20), sampler: SamplerId(1), mip: 0 }];
    let march = Bindings { uniforms: &ubos, storage: &[], sampled: &[], storage_images: &[] };
    let lift = Own { sampled: &sampled, ..Own::default() };
    let sets = DustSets { march, lift };
    let mut out = AirOut::default();
    s.record(c, dev, f, dust.then_some(&sets), &binds(), &mut arena, &mut out);
    (out, arena.used())
}

fn loaded(s: &mut AirState, dev: &FakeDevice) {
    assert_eq!(s.load_program(dev, SLOT_DUST, &[1; 8], &[], true), 0);
}

#[test]
fn a_full_frame_marches_then_draws_the_lift_and_both_lists_in_one_pass() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (AirState::fresh(0), ColourState::fresh(0));
    loaded(&mut s, &dev);
    let dust = [PlanEntry { binding: 3, class: class::SAMPLED, kind: 0, ..PlanEntry::default() }];
    let up = c.add(&dev, ShaderId(1), ShaderId(2), &dust, "air dust up");
    let gfx = c.add(&dev, ShaderId(3), ShaderId(4), &plan(), "air ribbons");
    let f = frame(up, list(gfx, 30, 40, 7), list(gfx, 31, 4, 100), true);
    let (out, used) = run_used(&mut s, &mut c, &dev, &f, true);
    assert_eq!((out.status, out.dust, out.drawn, used), (status::RECORDED, 1, 3, 96));
    assert_eq!(
        seen(out.bytes),
        vec![
            Seen::Upload(64, 32),
            Seen::Label(String::from("air dust")),
            Seen::Pipe,
            Seen::Bind(1, 0, 0),
            Seen::Dispatch(10, 6),
            Seen::EndLabel,
            Seen::Label(String::from("air gfx")),
            Seen::Read(vec![20, 21, 3]),
            Seen::Pass(1, 2, 3),
            Seen::Pipe,
            Seen::Bind(0, 0, 1),
            Seen::Draw(3, 1),
            Seen::Pipe,
            Seen::Bind(2, 1, 0),
            Seen::Draw(40, 7),
            Seen::Bind(2, 1, 0),
            Seen::Draw(4, 100),
            Seen::EndPass,
            Seen::EndLabel,
        ]
    );
    assert_eq!(dev.live("pipeline"), 3, "the march, the lift and one state for both lists");
}

#[test]
fn the_pipeline_states_match_the_shim_s() {
    let f = frame(1, AirDraw::default(), AirDraw::default(), true);
    let l = lift_state(&f);
    assert_eq!((l.topo, l.depth.test, l.raster.cull), (Topology::Triangles as u8, 0, CullMode::None as u8));
    assert_eq!((l.blend[0].src_rgb, l.blend[0].dst_rgb), (BlendFactor::One as u8, BlendFactor::SrcAlpha as u8));
    assert_eq!((l.blend[0].src_a, l.blend[0].dst_a), (BlendFactor::Zero as u8, BlendFactor::One as u8));
    assert_eq!((l.blend[1].enable, l.blend[1].dst_rgb), (1, BlendFactor::OneMinusSrcColor as u8));
    let d = draw_state(&f, false);
    assert_eq!((d.topo, d.depth.test, d.depth.write), (Topology::TriangleStrip as u8, 1, 0));
    assert_eq!(d.depth.compare, CompareOp::GreaterEqual as u8);
    assert_eq!((d.blend[0].dst_rgb, d.blend[0].dst_a), (BlendFactor::OneMinusSrcAlpha as u8, BlendFactor::OneMinusSrcAlpha as u8));
    assert_eq!((d.blend[1].enable, d.blend[1].masked), (0, ColorMask::all().bits()));
    assert_eq!((d.targets.color_count, d.targets.colors[1], d.targets.depth), (2, Format::R8 as u8, Format::D32F as u8));
}

#[test]
fn lists_alone_record_no_march_and_read_nothing() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (AirState::fresh(0), ColourState::fresh(0));
    let gfx = c.add(&dev, ShaderId(3), ShaderId(4), &plan(), "air particles");
    let mut unstaged = list(gfx, 30, 40, 7);
    unstaged.loose_at = -1;
    let f = frame(0, unstaged, list(gfx, 31, 4, 9), false);
    let out = run(&mut s, &mut c, &dev, &f, false);
    assert_eq!((out.status, out.dust, out.drawn), (status::RECORDED, 0, 1));
    let v = seen(out.bytes);
    assert!(!v.iter().any(|x| matches!(x, Seen::Dispatch(..) | Seen::Read(_))), "{v:?}");
    assert_eq!(v.iter().filter(|x| matches!(x, Seen::Draw(..))).count(), 1, "the unstaged list sits out");
}

#[test]
fn nothing_to_draw_is_idle_and_a_missing_march_asks_for_it() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (AirState::fresh(0), ColourState::fresh(0));
    let up = c.add(&dev, ShaderId(1), ShaderId(2), &[], "air dust up");
    let (out, used) = run_used(&mut s, &mut c, &dev, &frame(up, AirDraw::default(), AirDraw::default(), false), false);
    assert_eq!((out.status, out.bytes, used), (status::IDLE, 0, 96));
    let out = run(&mut s, &mut c, &dev, &frame(up, AirDraw::default(), AirDraw::default(), true), true);
    assert_eq!((out.status, out.bytes), (status::NEED_PROGRAMS, 0));
    assert_eq!(s.load_program(&dev, 1, &[1; 8], &[], true), status::BAD_SLOT);
}

#[test]
fn a_refused_lift_takes_the_dust_with_it() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (AirState::fresh(0), ColourState::fresh(0));
    loaded(&mut s, &dev);
    let up = c.add(&dev, ShaderId(1), ShaderId(2), &[], "lift");
    dev.refuse("vk lift air dust up", Refusal::BadArg);
    let gfx = c.add(&dev, ShaderId(3), ShaderId(4), &plan(), "air ribbons");
    let out = run(&mut s, &mut c, &dev, &frame(up, list(gfx, 30, 40, 2), AirDraw::default(), true), true);
    assert_eq!((out.status, out.dust, out.drawn), (status::RECORDED, 0, 1));
}

#[test]
fn a_reload_or_a_new_device_drops_the_march() {
    let _serial = TEST_SERIAL.lock();
    let (a, b) = (FakeDevice::new(1), FakeDevice::new(2));
    let mut s = AirState::fresh(0);
    loaded(&mut s, &a);
    s.drop_programs(&a);
    assert_eq!(a.live("pipeline"), 0);
    loaded(&mut s, &a);
    s.drop_programs(&b);
    assert_eq!(a.live("pipeline"), 1, "another device's reload leaves it");
    s.forget(1);
    assert!(s.prog.id().is_none());
    a.refuse("vk air dust", Refusal::BadArg);
    assert_ne!(s.load_program(&a, SLOT_DUST, &[1; 8], &[], true), 0);
    assert!(matches!(s.prog, Program::Wanted), "a refusal leaves it for the shim's next text");
}
