//! The sky against a fake device: which domes draw, what is made, and the recorded pass.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::{BlendFactor, CompareOp, SamplerId, ShaderId};

use super::*;
use crate::colour::plan::{class, sampled, ubo};
use crate::colour::{FrameBinds, PlanEntry, Waits};
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

const ARENA: BufferId = BufferId(900);

fn frame() -> SkyFrame {
    SkyFrame {
        color: ImageId(1),
        depth: ImageId(2),
        viewport_w: 640,
        viewport_h: 360,
        index: BufferId(3),
        depth_clear: 1.0,
        compare: CompareOp::LessEqual as u8,
        ..SkyFrame::default()
    }
}

fn plan() -> Vec<PlanEntry> {
    vec![
        PlanEntry { binding: 5, class: class::UBO, kind: ubo::LOOSE, ..PlanEntry::default() },
        PlanEntry { binding: 6, class: class::UBO, kind: ubo::PASS, ..PlanEntry::default() },
        PlanEntry { binding: 0, class: class::SAMPLED, kind: sampled::DIFFUSE, ..PlanEntry::default() },
    ]
}

fn binds() -> FrameBinds {
    let mut t = FrameBinds::default();
    t.ubo[ubo::ZERO as usize].buffer = BufferId(800);
    t.ubo[ubo::PASS as usize] = BufferBinding { slot: 0, buffer: ARENA, offset: 0, bytes: 64 };
    t.stand_in[0] = ImageBinding { slot: 0, image: ImageId(500), sampler: SamplerId(1), mip: 0 };
    t
}

fn dome(prog: ProgHandle, slot: i32) -> SkyDome {
    SkyDome {
        prog,
        layout: VertexLayoutId(4),
        vertices: BufferId(5),
        src: 2,
        dst: 3,
        draw_base: slot,
        count: 36,
        first_index: 12,
        base_vertex: 100,
        block_at: 0,
        block_len: 16,
        ..SkyDome::default()
    }
}

struct Run {
    out: SkyOut,
    words: Vec<u64>,
    /// The arena's end after the record.
    used: usize,
}

fn run(s: &mut SkyState, c: &mut ColourState, dev: &FakeDevice, f: &SkyFrame, domes: &[SkyDome], sampled: &[ImageBinding]) -> Run {
    let mut bytes = vec![0u8; 4096];
    bytes[..64].fill(7);
    let mut arena = Arena::new(&mut bytes, 0, 64, 64, ARENA).unwrap();
    let blocks = [9u8; 16];
    let input = SkyInputs { domes, blocks: &blocks, sampled, images: &[], binds: &binds() };
    let mut out = SkyOut::default();
    s.record(c, dev, f, &input, &mut arena, &mut out);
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
fn draws_each_dome_in_one_pass_after_the_arena_upload() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (SkyState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "sky dome");
    let own = [ImageBinding { slot: 0, image: ImageId(77), sampler: SamplerId(2), mip: 0 }];
    let mut d1 = dome(h, 40);
    d1.own_n = 1;
    let run = run(&mut s, &mut c, &dev, &frame(), &[d1, dome(h, 41)], &own);
    assert_eq!((run.out.status, run.out.drawn, run.out.sat_out), (status::RECORDED, 2, 0));
    assert_eq!(run.used, 80, "one block, staged once and reused");
    assert_eq!(dev.live("pipeline"), 1);
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.raster.cull, p.raster.depth_clamp), (CullMode::Back as u8, 1));
    assert_eq!((p.depth.test, p.depth.write, p.depth.compare), (1, 0, CompareOp::LessEqual as u8));
    assert_eq!((p.blend[0].src_rgb, p.blend[0].dst_rgb), (BlendFactor::One as u8, BlendFactor::Zero as u8));
    assert_eq!((p.blend[0].src_a, p.blend[0].dst_a), (BlendFactor::One as u8, BlendFactor::Zero as u8));
    assert_eq!((p.targets.colors[0], p.targets.depth), (Format::Rgba16F as u8, Format::D32F as u8));
    let v = cmds(&run.words);
    match &v[0] {
        Cmd::UpdateBuffer { head, bytes } => {
            assert_eq!((head.buffer, head.offset, bytes.len()), (ARENA, 0, 80));
            assert_eq!((bytes[0], bytes[64], bytes[79]), (7, 9, 9));
        }
        other => panic!("the arena goes first, got {other:?}"),
    }
    match &v[1] {
        Cmd::BeginRenderPass { pass, colors } => {
            assert_eq!((colors[0].image, colors[0].load), (ImageId(1), LoadOp::Load as u8));
            assert_eq!((pass.depth.image, pass.depth.store, pass.depth.depth), (ImageId(2), StoreOp::Store as u8, 1.0));
        }
        other => panic!("{other:?}"),
    }
    let mut sets = Vec::new();
    let mut draws = Vec::new();
    let mut pipes = 0;
    for c in &v[2..] {
        match c {
            Cmd::SetPipeline(_) => pipes += 1,
            Cmd::BindSet { uniforms, sampled, .. } => sets.push((uniforms[0].offset, uniforms[1].offset, sampled[0].image)),
            Cmd::DrawIndexed(d) => draws.push((d.indices, d.first_index, d.base_vertex)),
            Cmd::PushConstants { bytes, .. } => assert_eq!(bytes.len(), 32),
            Cmd::DrawIndexedMulti { .. } | Cmd::SetDepthState(_) | Cmd::SetRasterState(_) => panic!("{c:?}"),
            _ => {}
        }
    }
    assert_eq!(pipes, 1, "set once");
    assert_eq!(sets, vec![(64, 0, ImageId(77)), (64, 0, ImageId(500))], "own diffuse, then the stand-in");
    assert_eq!(draws, vec![(36, 12, 100); 2]);
    assert!(matches!(v.last(), Some(Cmd::EndRenderPass)));
}

#[test]
fn a_dome_that_cannot_draw_sits_out_and_the_rest_draw() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (SkyState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "sky dome");
    let mut no_vbo = dome(h, 1);
    no_vbo.vertices = BufferId::NULL;
    let mut refused = dome(h, 2);
    refused.src = 4;
    dev.refuse("vk sky dome sky", Refusal::Driver);
    let r = run(&mut s, &mut c, &dev, &frame(), &[dome(0, 0), no_vbo, refused], &[]);
    assert_eq!((r.out.status, r.out.drawn, r.out.sat_out), (status::RECORDED, 0, 3));
    assert!(matches!(cmds(&r.words)[..], [Cmd::UpdateBuffer { .. }]), "the staged pass block is uploaded all the same");
    dev.s.borrow_mut().refuse.clear();
    let r = run(&mut s, &mut c, &dev, &frame(), &[dome(h, 3)], &[]);
    assert_eq!((r.out.drawn, r.out.sat_out), (1, 0));
}

#[test]
fn nothing_staged_and_nothing_drawn_is_idle() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (SkyState::fresh(0), ColourState::fresh(0));
    let mut bytes = vec![0u8; 256];
    let mut arena = Arena::new(&mut bytes, 0, 0, 16, ARENA).unwrap();
    let input = SkyInputs { domes: &[dome(0, 0)], blocks: &[], sampled: &[], images: &[], binds: &binds() };
    let mut out = SkyOut::default();
    s.record(&mut c, &dev, &frame(), &input, &mut arena, &mut out);
    assert_eq!((out.status, out.bytes, out.sat_out), (status::IDLE, 0, 1));
}

#[test]
fn a_probe_face_keeps_its_alpha() {
    let f = SkyFrame { probe: 1, ..frame() };
    let st = pipe_state(&f, &dome(1, 0));
    assert_eq!((st.blend[0].src_a, st.blend[0].dst_a), (BlendFactor::Zero as u8, BlendFactor::One as u8));
    assert_ne!(st, pipe_state(&frame(), &dome(1, 0)), "a variant of its own");
}

#[test]
fn a_cover_draws_one_triangle_over_the_view_with_no_mesh() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (SkyState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "sky engine");
    let cover = SkyDome { prog: h, src: 2, dst: 0, cover: 1, block_len: 16, ..SkyDome::default() };
    // the main view and a probe's face, whether or not the arena holds a mesh yet
    for (probe, index) in [(0, BufferId(3)), (1, BufferId::NULL)] {
        let f = SkyFrame { probe, index, ..frame() };
        let r = run(&mut s, &mut c, &dev, &f, &[cover], &[]);
        assert_eq!((r.out.status, r.out.drawn, r.out.sat_out), (status::RECORDED, 1, 0));
        let p = dev.s.borrow().last_pipe.unwrap();
        assert!(p.layout.is_null() && p.raster.cull == CullMode::None as u8);
        assert_eq!((p.raster.depth_clamp, p.depth.test, p.depth.write, p.depth.compare), (1, 1, 0, CompareOp::LessEqual as u8));
        let v = cmds(&r.words);
        assert!(!v.iter().any(|c| matches!(c, Cmd::BindVertexBuffer { .. } | Cmd::DrawIndexed(_))), "{v:?}");
        let draws: Vec<_> = v.iter().filter(|c| matches!(c, Cmd::Draw { .. })).collect();
        assert_eq!(draws.len(), 1, "{v:?}");
    }
    // the fog band's mesh draws over it in the same pass
    let r = run(&mut s, &mut c, &dev, &frame(), &[cover, dome(h, 41)], &[]);
    let kinds: Vec<_> = cmds(&r.words).iter().filter_map(|c| match c {
        Cmd::Draw { .. } => Some("plain"),
        Cmd::BindVertexBuffer { .. } => Some("mesh"),
        Cmd::DrawIndexed(_) => Some("indexed"),
        _ => None,
    }).collect();
    assert_eq!(kinds, ["plain", "mesh", "indexed"]);
}

#[test]
fn a_covers_pipelines_are_made_before_it_draws() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (SkyState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "sky engine");
    let cover = SkyDome { prog: h, src: 2, dst: 0, cover: 1, block_len: 16, ..SkyDome::default() };
    let compare = frame().compare;
    let waits = |c: &mut ColourState| {
        [Refusal::NotYet, Refusal::Later].map(|why| {
            dev.refuse("vk sky engine sky", why);
            let at = ahead(c, &dev, &cover, compare);
            dev.s.borrow_mut().refuse.clear();
            at
        })
    };
    assert_eq!(waits(&mut c), [Ahead::Building, Ahead::Later]);
    assert_eq!(run(&mut s, &mut c, &dev, &frame(), &[cover], &[]).out.drawn, 1);
    assert_eq!((waits(&mut c), dev.live("pipeline")), ([Ahead::Building, Ahead::Later], 1), "a probe's face has none yet");
    assert_eq!((ahead(&mut c, &dev, &cover, compare), dev.live("pipeline")), (Ahead::Made, 2));
    // the view and a probe's face draw with those two
    for probe in [0, 1] {
        let r = run(&mut s, &mut c, &dev, &SkyFrame { probe, ..frame() }, &[cover], &[]);
        assert_eq!((r.out.drawn, dev.live("pipeline")), (1, 2));
    }
    dev.refuse("vk sky engine sky", Refusal::BadArg);
    for none in [SkyDome { src: 3, ..cover }, SkyDome { prog: 0, ..cover }] {
        assert_eq!(ahead(&mut c, &dev, &none, compare), Ahead::Refused);
    }
}

/// A server's dome is missing from a frame that is seen for as long as a worker is at its pipeline, so the shim draws the area's
/// plain one instead until `ahead` says it is made.
#[test]
fn a_servers_dome_takes_over_from_the_plain_one_once_its_pipelines_are_made() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (SkyState::fresh(0), ColourState::fresh(0));
    c.set_waits(Waits::Bare);
    let [plain, server] = ["sky dome", "sky sc_area"].map(|label| dome(c.add(&dev, ShaderId(1), ShaderId(2), &plan(), label), 0));
    let compare = frame().compare;
    assert_eq!(ahead(&mut c, &dev, &plain, compare), Ahead::Made, "with the world's, under the loading picture");
    let mut draws = |c: &mut ColourState, d: SkyDome, probe: u8| {
        let r = run(&mut s, c, &dev, &SkyFrame { probe, ..frame() }, &[d], &[]);
        (r.out.drawn, r.out.sat_out)
    };
    dev.refuse("vk sky sc_area sky", Refusal::NotYet);
    assert_eq!(draws(&mut c, server, 0), (0, 1));
    assert_eq!((ahead(&mut c, &dev, &server, compare), draws(&mut c, plain, 0)), (Ahead::Building, (1, 0)));
    dev.s.borrow_mut().refuse.clear();
    assert_eq!((ahead(&mut c, &dev, &server, compare), dev.live("pipeline")), (Ahead::Made, 4));
    // the view and a probe's face, with nothing left to build
    for probe in [0, 1] {
        assert_eq!((draws(&mut c, server, probe), dev.live("pipeline")), ((1, 0), 4));
    }
}

#[test]
fn a_dome_nobody_sees_waits_for_its_pipeline() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (SkyState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "sky dome");
    let f = SkyFrame { ahead: 1, ..frame() };
    let mut draws = |c: &mut ColourState| {
        load_builds::frame_ends();
        let r = run(&mut s, c, &dev, &f, &[dome(h, 0)], &[]);
        load_builds::frame_ends();
        (r.out.drawn, r.out.sat_out, load_builds::count() > 0)
    };
    // a frame that nobody sees builds a pipeline itself, unless told that this one can wait
    dev.s.borrow_mut().busy = true;
    assert_eq!(draws(&mut c), (0, 1, true), "the picture stays up for it");
    dev.s.borrow_mut().busy = false;
    assert_eq!(draws(&mut c), (1, 0, false));
}

#[test]
fn a_frame_without_the_pass_block_sits_its_readers_out() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (SkyState::fresh(0), ColourState::fresh(0));
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan(), "sky dome");
    let mut t = binds();
    t.ubo[ubo::PASS as usize].buffer = BufferId::NULL;
    let mut bytes = vec![0u8; 256];
    let mut arena = Arena::new(&mut bytes, 0, 0, 16, ARENA).unwrap();
    let input = SkyInputs { domes: &[dome(h, 0)], blocks: &[1; 16], sampled: &[], images: &[], binds: &t };
    let mut out = SkyOut::default();
    s.record(&mut c, &dev, &frame(), &input, &mut arena, &mut out);
    assert_eq!((out.status, out.sat_out, arena.used()), (status::IDLE, 1, 0), "nothing staged for a dome that sits out");
}

#[test]
fn a_dome_names_its_diffuse_and_its_units() {
    use cx_host::services::alloy::owned_textures::{vk_seat_synthetic, vk_unpark_synthetic};
    let _serial = TEST_SERIAL.lock();
    const GL: u32 = 0x7C00_0001;
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (SkyState::fresh(0), ColourState::fresh(0));
    let mut p = plan();
    p.push(PlanEntry { binding: 9, class: class::SAMPLED, kind: sampled::TEX_UNIT, unit: 10, ..PlanEntry::default() });
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &p, "sky dome");
    let mut d = dome(h, 40);
    (d.tex[0], d.tex[10]) = (GL as i32, GL as i32 + 1);
    vk_seat_synthetic(GL, 620);
    vk_seat_synthetic(GL + 1, 621);
    let r = run(&mut s, &mut c, &dev, &frame(), &[d], &[]);
    vk_unpark_synthetic(GL);
    vk_unpark_synthetic(GL + 1);
    let set = cmds(&r.words).iter().find_map(|c| match c {
        Cmd::BindSet { sampled, .. } => Some((sampled[0].image, sampled[1].image)),
        _ => None,
    });
    assert_eq!(set, Some((ImageId(620), ImageId(621))));
}
