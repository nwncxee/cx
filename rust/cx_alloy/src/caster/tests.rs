//! The caster loop against a fake device: which batches draw, with which program, set and push, and the draws.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::{ImageId, LoadOp, SamplerId, ShaderId, StoreOp};

use super::*;
use crate::colour::plan::{class, sampled, ssbo, ubo};
use crate::colour::{FrameBinds, PlanEntry};
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

const ZERO: BufferId = BufferId(800);
const ZERO_SSBO: BufferId = BufferId(801);
const RECORDS: BufferId = BufferId(810);
const ARENA: BufferId = BufferId(900);
const CUTS: BufferId = BufferId(40);
const VIEWS: BufferId = BufferId(41);
const STAND_IN: ImageId = ImageId(500);
const SET_STATIC: i32 = 2;
const SET_DYNAMIC: i32 = 4;

fn frame(plain: ProgHandle, mask: ProgHandle) -> CasterFrame {
    CasterFrame {
        depth: DepthAttachment { image: ImageId(2), layer: -1, load: LoadOp::Load as u8, store: StoreOp::Store as u8, depth: 1.0, ..DepthAttachment::default() },
        size: 512,
        views: 2,
        sets: SET_STATIC | SET_DYNAMIC,
        index: BufferId(3),
        commands: BufferId(30),
        counts: BufferId(31),
        view_tbl: VIEWS,
        view_slot: 3,
        cuts: CUTS,
        cut_stride: 256,
        cut_push_at: 4,
        plain,
        mask,
        plain_bytes: 0,
        mask_bytes: 32,
        arena: ARENA,
        engine_bytes: 128,
        layouts: [VertexLayoutId(4), VertexLayoutId(5), VertexLayoutId::NULL, VertexLayoutId(7)],
        vertices: [BufferId(50), BufferId(51), BufferId(52), BufferId::NULL],
        clamp: 1,
        ..CasterFrame::default()
    }
}

/// A depth program's plan: its loose block, the records and the view table (a storage block of no frame kind).
fn depth_plan() -> Vec<PlanEntry> {
    vec![
        PlanEntry { binding: 5, class: class::UBO, kind: ubo::LOOSE, ..PlanEntry::default() },
        PlanEntry { binding: 0, class: class::SSBO, kind: ssbo::DRAW, ..PlanEntry::default() },
        PlanEntry { binding: 3, class: class::SSBO, kind: ssbo::ZERO, ..PlanEntry::default() },
    ]
}

/// A content twin's plan: loose, pass and engine blocks, the records, the view table and a diffuse.
fn twin_plan() -> Vec<PlanEntry> {
    vec![
        PlanEntry { binding: 5, class: class::UBO, kind: ubo::LOOSE, ..PlanEntry::default() },
        PlanEntry { binding: 6, class: class::UBO, kind: ubo::PASS, ..PlanEntry::default() },
        PlanEntry { binding: 7, class: class::UBO, kind: ubo::ENGINE, ..PlanEntry::default() },
        PlanEntry { binding: 0, class: class::SSBO, kind: ssbo::DRAW, ..PlanEntry::default() },
        PlanEntry { binding: 3, class: class::SSBO, kind: ssbo::ZERO, ..PlanEntry::default() },
        PlanEntry { binding: 0, class: class::SAMPLED, kind: sampled::DIFFUSE, ..PlanEntry::default() },
    ]
}

fn frame_binds() -> FrameBinds {
    let mut t = FrameBinds::default();
    t.ubo[ubo::ZERO as usize].buffer = ZERO;
    t.ssbo[ssbo::ZERO as usize].buffer = ZERO_SSBO;
    t.ssbo[ssbo::DRAW as usize].buffer = RECORDS;
    t.stand_in[0] = ImageBinding { slot: 0, image: STAND_IN, sampler: SamplerId(1), mip: 0 };
    t
}

fn batch(stage: u8, start: i32, len: i32) -> CasterBatch {
    CasterBatch { start, len, stage, alpha_cut: 0.2, ..CasterBatch::default() }
}

struct Run {
    out: CasterOut,
    words: Vec<u64>,
}

fn run(s: &mut CasterState, c: &mut ColourState, dev: &FakeDevice, f: &CasterFrame, batches: &[CasterBatch], binds: &[CasterBind]) -> Run {
    let own = [ImageBinding { slot: 0, image: ImageId(77), sampler: SamplerId(2), mip: 0 }];
    let input = CasterInputs { batches, binds, sampled: &own, images: &[], frame_binds: &frame_binds() };
    let mut out = CasterOut::default();
    s.record(c, dev, f, &input, &mut out);
    let mut words = vec![0u64; out.bytes as usize / 8];
    if out.bytes > 0 {
        assert!(encoded::take(bytemuck::cast_slice_mut(&mut words)));
    }
    Run { out, words }
}

fn cmds(words: &[u64]) -> Vec<Cmd<'_>> {
    let mut r = Reader::new(bytemuck::cast_slice(words)).unwrap();
    let mut v = Vec::new();
    while let Some(c) = r.next().unwrap() {
        v.push(c);
    }
    v
}

/// What one record did, in order: a pipeline set, a set bound (its uniforms and storage), a push, a draw.
#[derive(Debug, PartialEq)]
enum Step {
    Pipe(PipelineId),
    Set(Vec<(u32, BufferId, i64, i64)>, Vec<(u32, BufferId)>, Vec<ImageId>),
    Push(i32, Vec<u8>),
    Vbo(BufferId),
    Draw(i64, i32, i64),
}

fn steps(v: &[Cmd<'_>]) -> Vec<Step> {
    v.iter()
        .filter_map(|c| match c {
            Cmd::SetPipeline(p) => Some(Step::Pipe(*p)),
            Cmd::BindSet { uniforms, storage, sampled, .. } => Some(Step::Set(
                uniforms.iter().map(|u| (u.slot, u.buffer, u.offset, u.bytes)).collect(),
                storage.iter().map(|b| (b.slot, b.buffer)).collect(),
                sampled.iter().map(|i| i.image).collect(),
            )),
            Cmd::PushConstants { head, bytes } => Some(Step::Push(head.offset, bytes.to_vec())),
            Cmd::BindVertexBuffer(b) => Some(Step::Vbo(b.buffer)),
            Cmd::DrawIndexedIndirect(d) => {
                assert_eq!((d.commands, d.count), (BufferId(30), BufferId(31)));
                Some(Step::Draw(d.offset, d.max_draws, d.count_offset))
            }
            Cmd::DrawIndexed(_) | Cmd::DrawIndexedMulti { .. } => panic!("every caster draw is indirect"),
            _ => None,
        })
        .collect()
}

fn cut(v: f32) -> Step {
    Step::Push(4, v.to_ne_bytes().to_vec())
}

#[test]
fn a_chunk_draws_its_solid_and_masked_batches_in_one_layered_pass() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (CasterState::fresh(0), ColourState::fresh(0));
    let plain = c.add(&dev, ShaderId(1), ShaderId(2), &depth_plan(), "caster layered depth");
    let mask = c.add(&dev, ShaderId(3), ShaderId(4), &depth_plan(), "caster layered masked depth");
    let f = frame(plain, mask);
    let batches = [
        batch(stage::SOLID, 0, 3),
        CasterBatch { cut: 1, alpha_cut: 0.02, ..batch(stage::MASK, 3, 2) },
        CasterBatch { fmt: 1, ..batch(stage::SOLID, 5, 1) },
        batch(stage::MASK, 6, 4),
    ];
    let r = run(&mut s, &mut c, &dev, &f, &batches, &[]);
    assert_eq!((r.out.status, r.out.drawn, r.out.skipped, r.out.binds), (status::RECORDED, 4, 0, 4));
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.targets.color_count, p.targets.depth, p.targets.samples), (0, Format::D32F as u8, 1));
    assert_eq!((p.raster.cull, p.raster.depth_clamp, p.depth.compare), (CullMode::None as u8, 1, CompareOp::LessEqual as u8));
    assert_eq!(dev.live("pipeline"), 3, "solid and masked on format 0, solid on format 1");
    assert!(dev.has("vk caster layered masked depth Static clamped"));
    let v = cmds(&r.words);
    match &v[0] {
        Cmd::BeginRenderPass { pass, colors } => {
            assert!(colors.is_empty());
            assert_eq!((pass.depth.image, pass.depth.layer, pass.depth.load), (ImageId(2), -1, LoadOp::Load as u8));
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(v[1], Cmd::SetViewport(Rect { x: 0, y: 0, w: 512, h: 512 })));
    assert!(v.iter().any(|c| matches!(c, Cmd::BindIndexBuffer(i) if i.buffer == BufferId(3))));
    let solid_set = Step::Set(vec![(5, ZERO, 0, 0)], vec![(0, RECORDS), (3, VIEWS)], vec![]);
    let st = steps(&v);
    let pipe = |k: usize| st.iter().filter_map(|s| if let Step::Pipe(p) = s { Some(*p) } else { None }).nth(k).unwrap();
    assert_eq!(
        st,
        vec![
            solid_set,
            Step::Pipe(pipe(0)),
            Step::Vbo(BufferId(50)),
            cut(-1.0),
            Step::Draw(0, 6, 0),
            Step::Set(vec![(5, CUTS, 256, 32)], vec![(0, RECORDS), (3, VIEWS)], vec![]),
            Step::Pipe(pipe(1)),
            cut(0.02),
            Step::Draw(3 * 2 * 20, 4, 4),
            Step::Set(vec![(5, ZERO, 0, 0)], vec![(0, RECORDS), (3, VIEWS)], vec![]),
            Step::Pipe(pipe(2)),
            Step::Vbo(BufferId(51)),
            cut(-1.0),
            Step::Draw(5 * 2 * 20, 2, 8),
            Step::Set(vec![(5, CUTS, 0, 32)], vec![(0, RECORDS), (3, VIEWS)], vec![]),
            Step::Pipe(pipe(1)),
            Step::Vbo(BufferId(50)),
            cut(0.2),
            Step::Draw(6 * 2 * 20, 8, 12),
        ],
        "a solid block is the zero buffer, a mask's its cut's; each batch draws its run for both views"
    );
    assert!(matches!(v.last(), Some(Cmd::EndRenderPass)));
}

#[test]
fn a_view_set_idles_the_batches_it_holds_none_of() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (CasterState::fresh(0), ColourState::fresh(0));
    let plain = c.add(&dev, ShaderId(1), ShaderId(2), &depth_plan(), "plain");
    let batches = [batch(stage::SOLID, 0, 3), CasterBatch { dyn_n: 3, ..batch(stage::SOLID, 3, 3) }, CasterBatch { dyn_n: 1, ..batch(stage::SOLID, 6, 2) }];
    let draws = |sets: i32, s: &mut CasterState, c: &mut ColourState| {
        let r = run(s, c, &dev, &CasterFrame { sets, ..frame(plain, 0) }, &batches, &[]);
        let d: Vec<_> = steps(&cmds(&r.words)).into_iter().filter_map(|s| if let Step::Draw(_, _, g) = s { Some(g / 4) } else { None }).collect();
        (d, r.out.skipped)
    };
    assert_eq!(draws(SET_STATIC, &mut s, &mut c), (vec![0, 2], 1), "a static chunk skips the all-moving batch");
    assert_eq!(draws(SET_DYNAMIC, &mut s, &mut c), (vec![1, 2], 1), "a moving chunk skips the still one");
    assert_eq!(draws(SET_STATIC | SET_DYNAMIC, &mut s, &mut c), (vec![0, 1, 2], 0));
}

#[test]
fn a_content_twin_draws_with_its_own_set_and_whole_push_else_the_solid_stage() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (CasterState::fresh(0), ColourState::fresh(0));
    let plain = c.add(&dev, ShaderId(1), ShaderId(2), &depth_plan(), "plain");
    let twin = c.add(&dev, ShaderId(5), ShaderId(6), &twin_plan(), "twin");
    let binds = [
        CasterBind { prog: twin, loose_at: 64, loose_len: 48, engine_at: 256, own_at: 0, own_n: 1, ..CasterBind::default() },
        CasterBind { prog: 0xdead, loose_at: -1, engine_at: -1, ..CasterBind::default() },
    ];
    let content = |pipe: u32, bind: i32, twin: u8, stage: u8| CasterBatch { pipe: PipelineId(pipe), bind, twin, cut: 4, alpha_cut: -1.0, ..batch(stage, 0, 1) };
    let batches = [
        content(900, 0, 1, stage::CONTENT),
        content(900, 0, 1, stage::CONTENT_BLEND),
        content(0, 0, 1, stage::CONTENT),
        content(0, 0, 0, stage::CONTENT),
        content(0, 0, 0, stage::CONTENT_BLEND),
        content(901, 1, 1, stage::CONTENT),
    ];
    let r = run(&mut s, &mut c, &dev, &frame(plain, 0), &batches, &binds);
    assert_eq!((r.out.drawn, r.out.skipped, r.out.binds), (4, 2, 2), "a null twin and a twinless blend sit out");
    let st = steps(&cmds(&r.words));
    let whole = |a: f32| Step::Push(0, bytemuck::bytes_of(&WorldPush { alpha_cut: a, ..WorldPush::default() }).to_vec());
    let solid = st.iter().filter_map(|s| if let Step::Pipe(p) = s { Some(*p) } else { None }).find(|p| p.0 < 900).unwrap();
    assert_eq!(
        st,
        vec![
            Step::Set(
                vec![(5, ARENA, 64, 48), (6, ZERO, 0, 0), (7, ARENA, 256, 128)],
                vec![(0, RECORDS), (3, VIEWS)],
                vec![ImageId(77)]
            ),
            Step::Pipe(PipelineId(900)),
            Step::Vbo(BufferId(50)),
            whole(-1.0),
            Step::Draw(0, 2, 0),
            Step::Draw(0, 2, 4),
            Step::Set(vec![(5, ZERO, 0, 0)], vec![(0, RECORDS), (3, VIEWS)], vec![]),
            Step::Pipe(solid),
            cut(-1.0),
            Step::Draw(0, 2, 12),
            Step::Draw(0, 2, 20),
        ],
        "the twin's set holds its staged blocks and its own image, a pass block the zero buffer; a twinless batch and \
         one whose program Rust does not hold take the solid stage"
    );
}

#[test]
fn the_prewarm_builds_the_pipeline_a_record_then_finds() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (CasterState::fresh(0), ColourState::fresh(0));
    let plain = c.add(&dev, ShaderId(1), ShaderId(2), &depth_plan(), "plain");
    assert_eq!(prewarm(&mut c, &dev, plain, VertexLayoutId(4), 0, 0), Ahead::Made);
    assert_eq!(prewarm(&mut c, &dev, plain, VertexLayoutId(4), FORMATS, 0), Ahead::Refused);
    assert_eq!(prewarm(&mut c, &dev, plain, VertexLayoutId::NULL, 1, 0), Ahead::Refused);
    assert_eq!(prewarm(&mut c, &dev, 0xdead, VertexLayoutId(4), 0, 0), Ahead::Refused);
    assert_eq!(dev.live("pipeline"), 1);
    assert_eq!(dev.s.borrow().last_pipe.unwrap().prewarmed, 0, "the clamped twins are not prewarmed, so no build is a missed one");
    let r = run(&mut s, &mut c, &dev, &CasterFrame { clamp: 0, ..frame(plain, 0) }, &[batch(stage::SOLID, 0, 1)], &[]);
    assert_eq!(r.out.drawn, 1);
    assert_eq!(dev.live("pipeline"), 1, "the record found the prewarmed pipeline");
}

#[test]
fn what_cannot_draw_sits_out_and_the_pass_still_records() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let (mut s, mut c) = (CasterState::fresh(0), ColourState::fresh(0));
    let plain = c.add(&dev, ShaderId(1), ShaderId(2), &depth_plan(), "plain");
    let mask = c.add(&dev, ShaderId(3), ShaderId(4), &depth_plan(), "mask");
    dev.refuse("vk mask Skinned clamped", Refusal::Driver);
    let batches = [
        CasterBatch { fmt: -1, ..batch(stage::SOLID, 0, 1) },
        CasterBatch { fmt: 2, ..batch(stage::SOLID, 0, 1) },
        CasterBatch { fmt: 3, ..batch(stage::SOLID, 0, 1) },
        CasterBatch { fmt: 1, ..batch(stage::MASK, 0, 1) },
        CasterBatch { cut: CUT_KINDS, ..batch(stage::MASK, 0, 1) },
        batch(stage::SOLID, 0, 0),
        batch(stage::SOLID, 0, 1),
    ];
    let r = run(&mut s, &mut c, &dev, &frame(plain, mask), &batches, &[]);
    assert_eq!((r.out.drawn, r.out.skipped), (1, 6), "no format, a null layout or buffer, a refused pipeline, a cut past the block, no run");
    let r = run(&mut s, &mut c, &dev, &CasterFrame { index: BufferId::NULL, ..frame(plain, mask) }, &batches, &[]);
    assert_eq!((r.out.status, r.out.drawn, r.out.skipped), (status::RECORDED, 0, 7));
    let v = cmds(&r.words);
    assert!(matches!(v.first(), Some(Cmd::BeginRenderPass { .. })) && matches!(v.last(), Some(Cmd::EndRenderPass)));
}

#[test]
fn a_layer_says_which_pipelines_are_to_be_asked_for_again() {
    let _serial = TEST_SERIAL.lock();
    for (why, at) in [(Refusal::NotYet, Ahead::Building), (Refusal::Later, Ahead::Later)] {
        let dev = FakeDevice::new(1);
        let (mut s, mut c) = (CasterState::fresh(0), ColourState::fresh(0));
        let plain = c.add(&dev, ShaderId(1), ShaderId(2), &depth_plan(), "plain");
        let mask = c.add(&dev, ShaderId(3), ShaderId(4), &depth_plan(), "mask");
        let batches = [batch(stage::SOLID, 0, 1), CasterBatch { fmt: 1, ..batch(stage::MASK, 0, 1) }];
        dev.refuse("vk mask Skinned clamped", why);
        let r = run(&mut s, &mut c, &dev, &frame(plain, mask), &batches, &[]);
        assert_eq!((r.out.drawn, r.out.skipped, r.out.waits), (1, 1, 1 << (FORMATS + 1)), "{why:?}");
        assert_eq!(prewarm(&mut c, &dev, mask, frame(plain, mask).layouts[1], 1, 1), at);
        dev.s.borrow_mut().refuse.clear();
        assert_eq!(prewarm(&mut c, &dev, mask, frame(plain, mask).layouts[1], 1, 1), Ahead::Made);
        let r = run(&mut s, &mut c, &dev, &frame(plain, mask), &batches, &[]);
        assert_eq!((r.out.drawn, r.out.skipped, r.out.waits), (2, 0, 0), "{why:?}");
    }
}
