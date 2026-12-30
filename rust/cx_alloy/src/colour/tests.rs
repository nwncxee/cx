//! The colour machinery against a fake device: programs and their pipelines, the bind plan, the arena and the
//! recorder.

use alloc::vec;
use alloc::vec::Vec;

use cx_host::services::alloy::{load_builds, owned_textures};
use cx_vk::error::Refusal;
use cx_vk::execute::encode::Encoder;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::{
    BufferBinding, BufferId, DepthAttachment, DrawIndexedCmd, ImageBinding, ImageId, IndirectCmd, PipelineId, Rect,
    SamplerId, ShaderId, VertexLayoutId,
};

use super::plan::{self, FLAG_SHADOW, class, decal, sampled, ssbo, ubo};
use super::*;
use crate::fake::FakeDevice;

fn e(binding: u32, class: u8, kind: u8) -> PlanEntry {
    PlanEntry { binding, class, kind, ..PlanEntry::default() }
}

fn table() -> FrameBinds {
    let mut t = FrameBinds::default();
    t.ubo[ubo::ZERO as usize].buffer = BufferId(1);
    t.ubo[ubo::PASS as usize] = BufferBinding { slot: 0, buffer: BufferId(9), offset: 256, bytes: 6000 };
    t.ssbo[ssbo::ZERO as usize].buffer = BufferId(2);
    t.ssbo[ssbo::DRAW as usize].buffer = BufferId(20);
    t.sampled[sampled::SUN_SHADOW as usize] = ImageBinding { slot: 0, image: ImageId(30), sampler: SamplerId(3), mip: 0 };
    for (k, s) in t.stand_in.iter_mut().enumerate() {
        *s = ImageBinding { slot: 0, image: ImageId(100 + k as u32), sampler: SamplerId(4), mip: 0 };
    }
    t.decal = [ImageId(40), ImageId(41), ImageId(42), ImageId(43)];
    t.shadow = SamplerId(5);
    t
}

#[test]
fn the_plan_resolves_own_then_frame_then_stand_in() {
    let plan = [
        e(5, class::UBO, ubo::LOOSE),
        e(6, class::UBO, ubo::PASS),
        e(7, class::UBO, ubo::FLUID),
        e(64, class::SSBO, ssbo::DRAW),
        e(65, class::SSBO, ssbo::LIGHTS),
        e(66, class::SSBO, ssbo::BONES),
        e(1, class::STORAGE_IMAGE, decal::DEPTHS),
        e(2, class::STORAGE_IMAGE, decal::ALBEDO),
        e(6, class::STORAGE_IMAGE, decal::MATERIAL),
        e(7, class::STORAGE_IMAGE, decal::NORMAL),
        PlanEntry { binding: 3, class: class::SAMPLED, kind: sampled::SUN_SHADOW, stand_in: 3, flags: FLAG_SHADOW, ..PlanEntry::default() },
        PlanEntry { binding: 4, class: class::SAMPLED, kind: sampled::SUN_DYN_SHADOW, stand_in: 3, flags: FLAG_SHADOW, ..PlanEntry::default() },
        PlanEntry { binding: 8, class: class::SAMPLED, kind: sampled::DIFFUSE, stand_in: 0, ..PlanEntry::default() },
        PlanEntry { binding: 9, class: class::SAMPLED, kind: sampled::DIFFUSE, stand_in: 1, ..PlanEntry::default() },
    ];
    assert!(plan::usable(&plan));
    let t = table();
    let loose = BufferBinding { slot: 0, buffer: BufferId(9), offset: 512, bytes: 96 };
    let own_img = [ImageBinding { slot: 8, image: ImageId(77), sampler: SamplerId(7), mip: 0 }];
    let own_ssbo = [BufferBinding { slot: 66, buffer: BufferId(88), offset: 0, bytes: 0 }];
    let own = Own { sampled: &own_img, storage: &own_ssbo, ..Own::default() };
    let mut s = SetScratch::default();
    plan::resolve(&plan, &t, Some(loose), &own, &mut s).unwrap();
    let b = s.bindings();
    assert_eq!(b.uniforms, &[
        BufferBinding { slot: 5, ..loose },
        BufferBinding { slot: 6, buffer: BufferId(9), offset: 256, bytes: 6000 },
        BufferBinding { slot: 7, buffer: BufferId(1), offset: 0, bytes: 0 },
    ]);
    assert_eq!(b.storage.iter().map(|x| (x.slot, x.buffer.0)).collect::<Vec<_>>(), vec![(64, 20), (65, 2), (66, 88)]);
    let images: Vec<_> = b.storage_images.iter().map(|x| (x.slot, x.image.0)).collect();
    assert_eq!(images, vec![(1, 41), (2, 40), (6, 43), (7, 42)], "each decal image by its kind");
    let smp: Vec<_> = b.sampled.iter().map(|x| (x.slot, x.image.0, x.sampler.0)).collect();
    assert_eq!(smp, vec![(3, 30, 5), (4, 103, 4), (8, 77, 7), (9, 101, 4)], "shadow sampler, stand-ins by type, own wins");
}

#[test]
fn a_block_the_frame_could_not_stage_sits_the_draw_out() {
    let plan = [e(6, class::UBO, ubo::ENGINE)];
    let mut s = SetScratch::default();
    assert_eq!(plan::check(&plan, &table()), Err(Missing::Engine));
    assert_eq!(plan::resolve(&plan, &table(), None, &Own::default(), &mut s), Err(Missing::Engine));
    let mut t = table();
    t.ubo[ubo::PASS as usize].buffer = BufferId::NULL;
    assert_eq!(plan::check(&[e(6, class::UBO, ubo::PASS)], &t), Err(Missing::Pass));
    plan::resolve(&[e(5, class::UBO, ubo::LOOSE)], &t, None, &Own::default(), &mut s).unwrap();
    assert_eq!(s.bindings().uniforms[0].buffer, BufferId(1), "an unstaged loose block reads zero, as the C# bind");
}

#[test]
fn a_plan_the_set_cannot_hold_is_refused() {
    assert!(!plan::usable(&[e(0, 9, 0)]));
    assert!(!plan::usable(&[e(0, class::UBO, ubo::KINDS as u8)]));
    assert!(!plan::usable(&[e(0, class::STORAGE_IMAGE, decal::KINDS as u8)]));
    assert!(!plan::usable(&[PlanEntry { class: class::SAMPLED, stand_in: 8, ..PlanEntry::default() }]));
    let many: Vec<_> = (0..13).map(|i| e(i, class::UBO, ubo::ZERO)).collect();
    assert!(!plan::usable(&many));
    assert!(plan::usable(&many[..12]));
}

#[test]
fn a_program_makes_each_pipeline_once_and_takes_them_with_it() {
    let dev = FakeDevice::new(1);
    let mut c = ColourState::fresh(0);
    let plan = [e(5, class::UBO, ubo::LOOSE)];
    assert_eq!(c.add(&dev, ShaderId::NULL, ShaderId(2), &plan, "x"), 0);
    assert_eq!(c.add(&dev, ShaderId(1), ShaderId(2), &[e(0, 7, 0)], "x"), 0);
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &plan, "dome");
    assert_ne!(h, 0);
    let st = PipeState { layout: VertexLayoutId(3), ..PipeState::default() };
    let p = c.pipeline(&dev, h, &st, "sky").unwrap();
    assert_eq!(c.pipeline(&dev, h, &st, "sky"), Some(p), "made once");
    assert!(dev.has("vk dome sky"));
    let d = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((d.vs, d.fs, d.layout), (ShaderId(1), ShaderId(2), VertexLayoutId(3)));
    let st2 = PipeState { alpha_to_coverage: 1, ..st };
    assert_ne!(c.pipeline(&dev, h, &st2, "sky").unwrap(), p);
    assert_eq!(dev.live("pipeline"), 2);
    assert!(c.remove(&dev, h));
    assert_eq!(dev.live("pipeline"), 0);
    assert!(!c.remove(&dev, h), "once");
    assert_eq!(c.pipeline(&dev, h, &st, "sky"), None);
    let h2 = c.add(&dev, ShaderId(1), ShaderId(2), &plan, "dome");
    assert_eq!(h2 & 0xFFFF_FFFF, h & 0xFFFF_FFFF, "the slot is reused");
    assert_ne!(h2, h, "under a new serial");
}

#[test]
fn a_refused_pipeline_stays_refused() {
    let dev = FakeDevice::new(1);
    let mut c = ColourState::fresh(0);
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &[], "dome");
    dev.refuse("vk dome sky", Refusal::Driver);
    assert_eq!(c.pipeline(&dev, h, &PipeState::default(), "sky"), None);
    dev.s.borrow_mut().refuse.clear();
    assert_eq!(c.pipeline(&dev, h, &PipeState::default(), "sky"), None, "not asked again");
    assert_eq!(dev.live("pipeline"), 0);
}

#[test]
fn a_pipeline_the_device_tries_again_is_asked_for_until_it_is_made() {
    let _serial = crate::TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut c = ColourState::fresh(0);
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &[], "dome");
    let (st, late) = (PipeState::default(), PipeState { alpha_to_coverage: 1, ..PipeState::default() });
    // between two tries, and then as a worker is at the next
    for (why, at, count) in [(Refusal::Later, Ahead::Later, 0), (Refusal::NotYet, Ahead::Building, 6)] {
        dev.refuse("vk dome sky", why);
        let before = load_builds::so_far();
        for _ in 0..3 {
            assert_eq!(c.try_pipeline(&dev, h, &st, "sky"), Err(at));
            assert_eq!(c.pipeline(&dev, h, &st, "sky"), None);
            assert_eq!(c.pipeline_ahead(&dev, h, &late, "sky"), at);
        }
        assert_eq!(load_builds::so_far() - before, count, "{why:?}: a draw waits for what is being built, not for a try to come");
        dev.s.borrow_mut().refuse.clear();
    }
    // the device gives one up
    dev.refuse("vk dome sky", Refusal::Driver);
    assert_eq!(c.pipeline_ahead(&dev, h, &late, "sky"), Ahead::Refused);
    dev.s.borrow_mut().refuse.clear();
    let p = c.pipeline(&dev, h, &st, "sky");
    assert!(p.is_some(), "drawn once the device has it");
    assert_eq!(c.pipeline(&dev, h, &st, "sky"), p);
    assert_eq!(c.try_pipeline(&dev, h, &late, "sky"), Err(Ahead::Refused), "what was given up stays so");
    assert_eq!(dev.live("pipeline"), 1);
    // a reload hands over the program anew
    assert!(c.remove(&dev, h));
    let h = c.add(&dev, ShaderId(3), ShaderId(4), &[], "dome");
    assert!(c.pipeline(&dev, h, &late, "sky").is_some());
}

#[test]
fn a_seen_frame_waits_for_a_bare_draw_alone_and_never_for_a_programs_first() {
    let _serial = crate::TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    // what each way to ask finds while the worker is busy, of a program with no pipeline or, `begun`, with another one made
    let asks = |waits, begun: bool| {
        let (mut c, st) = (ColourState::fresh(0), PipeState::default());
        let other = PipeState { alpha_to_coverage: 1, ..st };
        let mut h = || {
            let h = c.add(&dev, ShaderId(1), ShaderId(2), &[], "dome");
            dev.s.borrow_mut().busy = !begun;
            assert_eq!(c.pipeline_ahead(&dev, h, &other, "sky") == Ahead::Made, begun);
            h
        };
        let (bare, sits, warm, ahead) = (h(), h(), h(), h());
        dev.s.borrow_mut().busy = true;
        c.set_waits(waits);
        (
            c.pipeline(&dev, bare, &st, "sky").is_some(),
            c.try_pipeline(&dev, sits, &st, "sky").is_ok(),
            c.prewarm(&dev, warm, &st, "sky"),
            c.pipeline_ahead(&dev, ahead, &st, "sky"),
        )
    };
    let before = load_builds::so_far();
    for begun in [false, true] {
        assert_eq!(asks(Waits::All, begun), (true, true, Ahead::Made, Ahead::Building));
        assert_eq!(asks(Waits::Bare, begun), (begun, false, Ahead::Building, Ahead::Building));
        assert_eq!(asks(Waits::None, begun), (false, false, Ahead::Building, Ahead::Building));
    }
    assert_eq!(load_builds::so_far() - before, 7, "each draw left out counts, and no other ask");
    // where pipelines are linked, one that is not there at once has a stage to compile, whatever its program had before
    dev.s.borrow_mut().links = true;
    assert_eq!(asks(Waits::Bare, true), (false, false, Ahead::Building, Ahead::Building));
    assert_eq!(asks(Waits::All, true), (true, true, Ahead::Made, Ahead::Building));
}

#[test]
fn a_draw_left_out_finds_its_pipeline_once_the_worker_is_done() {
    let _serial = crate::TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut c = ColourState::fresh(0);
    let h = c.add(&dev, ShaderId(1), ShaderId(2), &[], "dome");
    let st = PipeState::default();
    c.set_waits(Waits::None);
    dev.s.borrow_mut().busy = true;
    assert_eq!((c.pipeline(&dev, h, &st, "sky"), dev.live("pipeline")), (None, 0));
    dev.s.borrow_mut().busy = false;
    assert!(c.pipeline(&dev, h, &st, "sky").is_some());
    // the switch is the frame's, not the device's
    let b = FakeDevice::new(2);
    b.s.borrow_mut().busy = true;
    let h = c.add(&b, ShaderId(1), ShaderId(2), &[], "dome");
    assert_eq!(c.pipeline(&b, h, &st, "sky"), None);
}

/// A server's content changes a program in play: were the old one gone before the new one could draw, its surfaces would be
/// missing for as long as the driver takes, seconds.
#[test]
fn a_program_takes_over_once_it_has_its_old_ones_pipelines() {
    let dev = FakeDevice::new(1);
    let mut c = ColourState::fresh(0);
    let add = |c: &mut ColourState| c.add(&dev, ShaderId(1), ShaderId(2), &[], "water");
    let (old, new) = (add(&mut c), add(&mut c));
    let st = |k| PipeState { layout: VertexLayoutId(k), ..PipeState::default() };
    // is it still to wait, and how many pipelines were asked for
    let follow = |c: &mut ColourState, new| {
        let before = dev.s.borrow().builds;
        (c.follow(&dev, old, new), dev.s.borrow().builds - before)
    };
    let busy = |on| dev.s.borrow_mut().busy = on;
    dev.refuse("vk water reef", Refusal::Driver);
    assert_eq!(c.pipeline(&dev, old, &st(9), "reef"), None);
    assert_eq!(follow(&mut c, new), (false, 0), "the old one draws nothing");
    for k in 1..=3 {
        assert!(c.pipeline(&dev, old, &st(k), "sea").is_some());
    }

    busy(true);
    assert_eq!(follow(&mut c, new), (true, 3), "but the one refused to the old");
    busy(false);
    assert_eq!(c.pipeline_ahead(&dev, new, &st(2), "sea"), Ahead::Made);
    busy(true);
    assert_eq!(follow(&mut c, new), (true, 2));
    busy(false);
    assert_eq!((follow(&mut c, new), follow(&mut c, new)), ((false, 2), (false, 0)));
    busy(true);
    for k in 1..=3 {
        assert!(c.try_pipeline(&dev, new, &st(k), "sea").is_ok(), "drawn with at once");
    }

    busy(false);
    dev.refuse("vk water after a content change", Refusal::Driver);
    let refused = add(&mut c);
    assert!(!follow(&mut c, refused).0, "what is refused never comes");
    assert_eq!(follow(&mut c, 0), (false, 0));
}

#[test]
fn a_program_tells_once_that_a_draw_asked_for_it() {
    let dev = FakeDevice::new(1);
    let mut c = ColourState::fresh(0);
    let (h, st) = (c.add(&dev, ShaderId(1), ShaderId(2), &[], "water"), PipeState::default());
    c.prewarm(&dev, h, &st, "sea");
    assert!(!c.take_drawn(&dev, h), "nobody sees a prewarm");
    c.try_pipeline(&dev, h, &st, "sea").unwrap();
    assert!(!c.take_drawn(&FakeDevice::new(2), h));
    assert_eq!((c.take_drawn(&dev, h), c.take_drawn(&dev, h), c.take_drawn(&dev, 0)), (true, false, false));
}

#[test]
fn another_device_finds_none_of_the_old_programs() {
    let (a, b) = (FakeDevice::new(1), FakeDevice::new(2));
    let mut c = ColourState::fresh(0);
    let h = c.add(&a, ShaderId(1), ShaderId(2), &[], "dome");
    assert!(c.prog(&b, h).is_none());
    let h2 = c.add(&b, ShaderId(1), ShaderId(2), &[], "dome");
    assert_eq!(c.count(), 1, "the old device's programs went with it");
    assert_ne!(h, h2);
    assert!(c.prog(&b, h).is_none());
    c.forget(2);
    assert!(c.prog(&b, h2).is_none());
}

#[test]
fn the_arena_aligns_reuses_and_uploads_the_call_s_range() {
    let mut bytes = vec![0u8; 1024];
    let mut a = Arena::new(&mut bytes, 100, 120, 64, BufferId(9)).unwrap();
    let x = a.stage(&[1u8; 20]).unwrap();
    assert_eq!((x.buffer, x.offset, x.bytes), (BufferId(9), 128, 20));
    assert_eq!(a.stage(&[1u8; 20]).unwrap().offset, 128, "the same block again is the same offset");
    assert_eq!(a.stage(&[2u8; 8]).unwrap().offset, 192);
    assert!(a.stage(&[0u8; 900]).is_none(), "full");
    assert_eq!(a.used(), 200);
    let mut enc = Encoder::new();
    a.upload(&mut enc);
    let mut r = Reader::new(enc.bytes().unwrap()).unwrap();
    match r.next().unwrap() {
        Some(Cmd::UpdateBuffer { head, bytes }) => {
            assert_eq!((head.buffer, head.offset, bytes.len()), (BufferId(9), 100, 100));
            assert_eq!(bytes[28..48], [1u8; 20]);
        }
        other => panic!("{other:?}"),
    }
    assert!(Arena::new(&mut [0u8; 8], 4, 2, 16, BufferId(1)).is_none());
    assert!(Arena::new(&mut [0u8; 8], 0, 0, 12, BufferId(1)).is_none());
}

#[test]
fn the_recorder_elides_repeats_and_draws_layered_indirect_counts() {
    let mut enc = Encoder::new();
    let depth = DepthAttachment { image: ImageId(7), layer: -1, ..DepthAttachment::default() };
    let mut r = Recorder::open(&mut enc, &[], Some(depth), Rect { x: 0, y: 0, w: 512, h: 512 }, (0.0, 1.0));
    let set = SetScratch::default();
    for i in 0..2 {
        r.pipeline(PipelineId(5));
        r.vertex_buffer(BufferId(3), 0);
        r.bind(&set);
        r.push(64, &[1u8; 16]);
        r.draw(Draw::Indirect(IndirectCmd {
            commands: BufferId(10),
            offset: i * 200,
            max_draws: 12,
            count: BufferId(11),
            count_offset: i * 4,
            ..IndirectCmd::default()
        }));
    }
    r.pipeline(PipelineId(6));
    r.push(64, &[1u8; 16]);
    r.draw(Draw::Indexed(DrawIndexedCmd { indices: 3, insts: 1, ..DrawIndexedCmd::default() }));
    r.close();
    let mut r = Reader::new(enc.bytes().unwrap()).unwrap();
    let mut seen = Vec::new();
    while let Some(c) = r.next().unwrap() {
        seen.push(match c {
            Cmd::BeginRenderPass { pass, colors } => {
                assert!(colors.is_empty());
                assert_eq!(pass.depth.layer, -1);
                "begin"
            }
            Cmd::SetViewport(_) => "viewport",
            Cmd::SetDepthRange(_) => "range",
            Cmd::SetPipeline(_) => "pipe",
            Cmd::BindVertexBuffer(_) => "vbo",
            Cmd::BindSet { .. } => "set",
            Cmd::PushConstants { .. } => "push",
            Cmd::DrawIndexedIndirect(c) => {
                assert_eq!(c.count, BufferId(11));
                "indirect"
            }
            Cmd::DrawIndexed(_) => "draw",
            Cmd::EndRenderPass => "end",
            other => panic!("{other:?}"),
        });
    }
    assert_eq!(seen, [
        "begin", "viewport", "range", "pipe", "vbo", "set", "push", "indirect", "set", "indirect", "pipe", "push",
        "draw", "end",
    ]);
}

#[test]
fn engine_blend_indices_map_as_the_shim_s() {
    use cx_vk::types::BlendFactor as F;
    let want = [F::SrcAlpha, F::OneMinusSrcAlpha, F::One, F::Zero, F::DstColor, F::SrcColor, F::OneMinusDstAlpha, F::SrcAlpha];
    for (i, f) in want.iter().enumerate() {
        assert_eq!(engine_factor(i as u8), *f as u8);
    }
}

/// Textures of the table a test seats and takes out again.
struct Seated(&'static [u32]);

impl Drop for Seated {
    fn drop(&mut self) {
        self.0.iter().for_each(|&gl| owned_textures::vk_unpark_synthetic(gl));
    }
}

const SEATED: u32 = 0x7A00_0001;
const PARKED: u32 = 0x7A00_0002;
const BLACK: u32 = 0x7A00_0003;
const FRAME: i64 = 4321;

fn textures() -> Seated {
    owned_textures::vk_seat_synthetic(SEATED, 601);
    owned_textures::vk_seat_synthetic(BLACK, 603);
    owned_textures::vk_park_synthetic(PARKED);
    Seated(&[SEATED, PARKED, BLACK])
}

fn drawn(gl: u32) -> i64 {
    owned_textures::vk_get_meta(gl).unwrap().drawn
}

/// The image each entry of `plan` binds for a draw of textures `units`.
fn named(plan: &[PlanEntry], units: &[i32]) -> Vec<u32> {
    let mut s = SetScratch::default();
    let own = Own { names: Some(Names { units, frame: FRAME }), ..Own::default() };
    plan::resolve(plan, &table(), None, &own, &mut s).unwrap();
    s.bindings().sampled.iter().map(|b| b.image.0).collect()
}

fn unit(n: u16) -> PlanEntry {
    PlanEntry { binding: u32::from(n), class: class::SAMPLED, kind: sampled::TEX_UNIT, unit: n, ..PlanEntry::default() }
}

const DIFFUSE: PlanEntry =
    PlanEntry { binding: 0, class: class::SAMPLED, kind: sampled::DIFFUSE, stand_in: 0, flags: 0, unit: 0, decl: 0 };

#[test]
fn a_draws_textures_are_found_by_their_names() {
    let _serial = crate::TEST_SERIAL.lock();
    let _t = textures();
    let was = owned_textures::owned_stand_in_get().1;
    owned_textures::owned_stand_in_set_black(0);
    let (a, parked, nobody) = (SEATED as i32, PARKED as i32, 0x7A00_0009);
    assert_eq!(named(&[DIFFUSE], &[a]), [601]);
    for none in [&[parked][..], &[nobody], &[0], &[]] {
        assert_eq!(named(&[DIFFUSE], none), [100], "{none:?} leaves the stand-in");
    }
    assert_eq!(named(&[unit(1), unit(2), unit(9)], &[0, parked, a]), [100, 601, 100], "no black map yet");
    owned_textures::owned_stand_in_set_black(BLACK);
    assert_eq!(named(&[unit(1), unit(2), unit(9), DIFFUSE], &[0, parked, a]), [603, 601, 603, 100], "a unit alone falls to it");

    // what the caller lists for a slot wins, and a pass that gives no names leaves both kinds their stand-ins
    let mut s = SetScratch::default();
    let listed = [ImageBinding { slot: 0, image: ImageId(77), ..ImageBinding::default() }];
    let names = Some(Names { units: &[a], frame: FRAME });
    plan::resolve(&[DIFFUSE], &table(), None, &Own { sampled: &listed, names, ..Own::default() }, &mut s).unwrap();
    assert_eq!(s.bindings().sampled[0].image, ImageId(77));
    plan::resolve(&[DIFFUSE, unit(1)], &table(), None, &Own::default(), &mut s).unwrap();
    assert_eq!(s.bindings().sampled.iter().map(|b| b.image.0).collect::<Vec<_>>(), [100, 100]);
    owned_textures::owned_stand_in_set_black(was);
}

/// A texture is kept, and brought back, by being asked for: a lookup that did not say so would lose it for good.
#[test]
fn a_texture_a_bind_names_is_marked_drawn_and_wanted_when_it_is_away() {
    let _serial = crate::TEST_SERIAL.lock();
    let _t = textures();
    assert!(drawn(SEATED) != FRAME && !owned_textures::vk_is_wanted(PARKED));
    named(&[DIFFUSE], &[SEATED as i32]);
    assert_eq!((drawn(SEATED), owned_textures::vk_is_wanted(SEATED)), (FRAME, false));
    named(&[DIFFUSE], &[PARKED as i32]);
    assert_eq!((drawn(PARKED), owned_textures::vk_is_wanted(PARKED)), (FRAME, true));
}
