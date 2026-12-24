//! Screen-space reflections against a fake device: what arming makes, the dry ring's cadence and skip, the record's
//! order (pyramid, chains, trace, resolve, history) and what each stage binds, and the history's turns.

use alloc::vec;
use alloc::vec::Vec;

use cx_core::graphics::vk::glsl::types::{BIND_SAMPLED, BIND_UNIFORM_BLOCK};
use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::fake::FakeDevice;
use crate::reflect::tests::{Decl, LOOSE_AT, T_INT, bare, module};
use crate::{TEST_SERIAL, status};

const DEPTH: ImageId = ImageId(900);
const HDR: ImageId = ImageId(901);
const PROBE: ImageId = ImageId(902);
const LINEAR: SamplerId = SamplerId(600);
const PROBE_SMP: SamplerId = SamplerId(601);
const ZERO: BufferId = BufferId(700);
const SH: BufferId = BufferId(701);
const SH_SLOT: u32 = 7;
const STAND_IN: [ImageId; 2] = [ImageId(800), ImageId(801)];

fn arm_frame() -> SsrArm {
    SsrArm { w: 64, h: 32, shift: 1, max_inv: 1024, rec_w_fmt: Format::Rgba16F as u8, gbuf: 1, knob: 1, last_try: 1, ..SsrArm::default() }
}

fn ident() -> [f32; 16] {
    let mut m = [0.0; 16];
    for i in 0..4 {
        m[i * 5] = 1.0;
    }
    m
}

fn frame(n: i32) -> SsrFrame {
    SsrFrame {
        view: ident(),
        proj: ident(),
        vp: ident(),
        near: 0.1,
        far: 100.0,
        cap: 0.5,
        depth: DEPTH,
        hdr: HDR,
        linear: LINEAR,
        stand_in: STAND_IN,
        probe: PROBE,
        probe_smp: PROBE_SMP,
        zero_ubo: ZERO,
        probe_sh: BufferBinding { slot: SH_SLOT, buffer: SH, offset: 0, bytes: 160 },
        frame: n,
        seq: n as u32,
        ..SsrFrame::default()
    }
}

/// The three stages' shapes: an int in the loose block, the samplers each reads, and the probe's block on the resolve.
fn load_stage(s: &mut SsrState, dev: &FakeDevice, slot: u8) -> u8 {
    let mut d = Decl::empty();
    let names: &[&str] = match slot {
        SLOT_TRACE => &["uDepth", "uHiZ", "uRecN", "uRecW"],
        SLOT_RESOLVE => &["uDepth", "uColor", "uTrace", "uProbe", "uPlanar", "uOther"],
        _ => &["uRes", "uHist"],
    };
    for (i, n) in names.iter().enumerate() {
        d.opaque(if *n == "uProbe" { "samplerCube" } else { "sampler2D" }, n, i as u32, BIND_SAMPLED);
    }
    if slot == SLOT_RESOLVE {
        d.opaque("CxProbeSh", "uSh", SH_SLOT, BIND_UNIFORM_BLOCK);
        d.opaque("CxEngine", "uEngine", ENGINE_SLOT, BIND_UNIFORM_BLOCK);
    }
    d.loose("int", "uFrame", 1);
    let fs = module(LOOSE_AT, &[T_INT], &[0]);
    s.load_reflected(dev, slot, &d.source(&bare(), &fs), true)
}

fn arm(s: &mut SsrState, dev: &FakeDevice, f: &SsrArm) -> SsrOut {
    let mut o = SsrOut::default();
    s.arm(dev, f, &mut o);
    o
}

fn armed(dev: &FakeDevice) -> SsrState {
    let mut s = SsrState::fresh(0);
    let o = arm(&mut s, dev, &arm_frame());
    assert_eq!((o.status, o.need, o.dry_group), (status::NEED_PROGRAMS, 0x7F, 16));
    for slot in SLOT_HIZ..=SLOT_DRY {
        assert_eq!(s.load_program(dev, slot, &[1, 2, 3, 4], &[], true), 0);
    }
    for slot in SLOT_TRACE..=SLOT_HIST {
        assert_eq!(load_stage(&mut s, dev, slot), 0);
    }
    let o = arm(&mut s, dev, &arm_frame());
    assert_eq!(o.status, status::READY);
    assert!(!o.rec_n.is_null() && !o.rec_w.is_null());
    s
}

fn call(s: &mut SsrState, dev: &FakeDevice, f: &SsrFrame, which: fn(&mut SsrState, &FakeDevice, &SsrFrame, &mut SsrOut)) -> SsrOut {
    let mut o = SsrOut::default();
    which(s, dev, f, &mut o);
    o
}

#[derive(Debug, PartialEq)]
enum Seen {
    Read(Vec<ImageId>),
    Viewport(Rect),
    Pipe(PipelineId),
    Bind { uniforms: Vec<BufferBinding>, sampled: Vec<ImageBinding>, store: Vec<ImageBinding>, storage: usize },
    Pass(Vec<(ImageId, u8)>),
    Push(Vec<u8>),
    Dispatch(i32, i32),
    Zero,
    Copy(i64),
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
            Cmd::SetPipeline(p) => Seen::Pipe(p),
            Cmd::BindSet { uniforms, storage, sampled, storage_images, .. } => Seen::Bind {
                uniforms: uniforms.to_vec(),
                sampled: sampled.to_vec(),
                store: storage_images.to_vec(),
                storage: storage.len(),
            },
            Cmd::BeginRenderPass { colors, .. } => Seen::Pass(colors.iter().map(|c| (c.image, c.load)).collect()),
            Cmd::PushConstants { bytes, .. } => Seen::Push(bytes.to_vec()),
            Cmd::Dispatch(d) => Seen::Dispatch(d.x, d.y),
            Cmd::ZeroBuffer(_) => Seen::Zero,
            Cmd::CopyBuffer(c) => Seen::Copy(c.dst_offset),
            Cmd::UpdateBuffer { .. } => Seen::Block,
            Cmd::Draw(_) => Seen::Draw,
            Cmd::EndRenderPass => Seen::End,
            Cmd::End => break,
            _ => continue,
        });
    }
    v
}

fn label_of(dev: &FakeDevice, id: ImageId) -> alloc::string::String {
    dev.s.borrow().live.iter().find(|o| o.0 == "image" && o.1 == id.0).map(|o| o.2.clone()).unwrap_or_default()
}

#[test]
fn arming_makes_the_targets_on_their_lanes_at_the_csharp_sizes() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let s = armed(&dev);
    let images = dev.s.borrow().images.clone();
    let got: Vec<(&str, &str, u8, i32, i32, i32)> =
        images.iter().map(|(l, d, a)| (l.as_str(), a.as_str(), d.fmt, d.w, d.h, d.mips)).collect();
    let (r16, r32, r1) = (Format::Rgba16F as u8, Format::Rgba32F as u8, Format::R32F as u8);
    assert_eq!(
        got,
        [
            ("vk ssr record n", "lane record", r16, 64, 32, 1),
            ("vk ssr record w", "lane weight", r16, 64, 32, 1),
            ("vk ssr hi-Z", "lane second", r1, 32, 16, 6),
            ("vk ssr colour", crate::LANE_SMALL, r16, 32, 16, 6),
            ("vk ssr trace", "lane narrow", r32, 32, 16, 1),
            ("vk ssr resolve", "lane wide", r16, 64, 32, 1),
            ("vk ssr history 0", "", r16, 64, 32, 1),
            ("vk ssr history 1", "", r16, 64, 32, 1),
        ]
    );
    assert_eq!((s.levels, s.col_levels, s.ow, s.oh), (6, 6, 32, 16));
    // three pipelines for the stages, four compute programs, two samplers, the dry ring
    assert_eq!((dev.live("pipeline"), dev.live("sampler"), dev.live("buffer")), (7, 2, 2));
    assert!(dev.has("vk ssr dry count") && dev.has("vk ssr dry readback"));
    let p = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((p.targets.color_count, p.targets.colors[0], p.targets.colors[1]), (2, r16, r16));
    assert_eq!((p.blend[1].enable, p.blend[1].src_rgb, p.blend[1].dst_rgb), (1, 1, 1), "the history adds onto the scene");
}

#[test]
fn off_debug_views_and_captures_arm_nothing_and_the_device_group_follows_the_limit() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev);
    s.track.valid = true;
    assert_eq!(arm(&mut s, &dev, &SsrArm { capturing: 1, ..arm_frame() }).status, status::IDLE);
    assert!(s.track.valid, "a capture leaves the screen's history alone");
    let epoch = s.epoch;
    assert_eq!(arm(&mut s, &dev, &SsrArm { viz: 2, ..arm_frame() }).status, status::IDLE);
    assert!(!s.track.valid && s.epoch != epoch);
    assert_eq!(arm(&mut s, &dev, &SsrArm { knob: 0, ..arm_frame() }).status, status::IDLE);
    assert_eq!(arm(&mut s, &dev, &SsrArm { gbuf: 0, ..arm_frame() }).status, status::IDLE);
    assert_eq!(arm(&mut s, &dev, &SsrArm { max_inv: 128, ..arm_frame() }).dry_group, 8);
}

#[test]
fn a_refused_stage_pipeline_stands_down_until_a_reload() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    dev.refuse("post test", Refusal::Unsupported);
    let mut s = SsrState::fresh(0);
    for slot in SLOT_HIZ..=SLOT_DRY {
        s.load_program(&dev, slot, &[1, 2, 3, 4], &[], true);
    }
    for slot in SLOT_TRACE..=SLOT_HIST {
        load_stage(&mut s, &dev, slot);
    }
    assert_eq!(arm(&mut s, &dev, &arm_frame()).status, status::FAILED);
    assert_eq!(dev.live("pipeline"), 1, "the dry scan's program stays; the downsamplers went with the stages");
    assert_eq!(arm(&mut s, &dev, &arm_frame()).status, status::FAILED);
    s.drop_programs(&dev);
    assert_eq!(arm(&mut s, &dev, &arm_frame()).need, 0x77, "a reload wants all but the dry scan again");
}

#[test]
fn a_stage_pipeline_the_device_builds_again_is_asked_for_again() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = SsrState::fresh(0);
    for slot in SLOT_HIZ..=SLOT_DRY {
        s.load_program(&dev, slot, &[1, 2, 3, 4], &[], true);
    }
    for slot in SLOT_TRACE..=SLOT_HIST {
        load_stage(&mut s, &dev, slot);
    }
    dev.refuse("post test", Refusal::NotYet);
    s.track.valid = true;
    assert_eq!(arm(&mut s, &dev, &arm_frame()).status, status::IDLE);
    assert!(!s.track.valid, "a frame that waits leaves the history behind");
    dev.s.borrow_mut().refuse.clear();
    let o = arm(&mut s, &dev, &arm_frame());
    assert_eq!((o.status, o.need), (status::READY, 0), "with no reload");
}

#[test]
fn a_refused_dry_ring_only_turns_the_scan_off() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    dev.refuse("vk ssr dry readback", Refusal::Unsupported);
    let mut s = armed(&dev);
    assert!(s.dry_off);
    let f = frame(1);
    let o = call(&mut s, &dev, &f, SsrState::begin);
    assert_eq!((o.status, o.bytes, o.dry_arg), (status::READY, 0, -1));
    let o = call(&mut s, &dev, &f, SsrState::record);
    assert_eq!(o.status, status::RECORDED, "no scan, so every frame traces");
    let _ = seen(o.bytes);
}

#[test]
fn the_dry_scan_counts_into_its_ring_slot_and_its_answer_skips_a_dry_view() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev);
    let f = frame(3);
    let o = call(&mut s, &dev, &f, SsrState::begin);
    assert_eq!((o.status, o.compute_binds, o.dry_read), (status::READY, 1, s.dry_read));
    assert_eq!((arg_slot(o.dry_arg), arg_epoch(o.dry_arg)), (0, s.epoch));
    let v = seen(o.bytes);
    let rec = [s.rec_n, s.rec_w];
    assert_eq!(v[0], Seen::Zero);
    assert_eq!(v[1], Seen::Read(rec.to_vec()));
    assert_eq!(v[3], Seen::Bind {
        uniforms: vec![],
        sampled: vec![
            ImageBinding { slot: 0, image: rec[0], sampler: s.point, mip: 0 },
            ImageBinding { slot: 1, image: rec[1], sampler: s.point, mip: 0 }
        ],
        store: vec![],
        storage: 1,
    });
    assert_eq!(v[4], Seen::Push(0.5f32.to_le_bytes().to_vec()));
    assert_eq!(v[5], Seen::Dispatch(4, 2), "64x32 in 16x16 groups");
    assert_eq!(v[6], Seen::Copy(0));
    // the frame still traces: no scan has landed
    assert_eq!(call(&mut s, &dev, &f, SsrState::record).status, status::RECORDED);
    let _ = encoded::take(&mut [0u8; 0]);
    s.landed(o.dry_arg, true, 0);
    assert!(s.dry_valid && s.count == 0);
    // dry: every frame scans (slot 1 now), and the frame skips
    arm(&mut s, &dev, &arm_frame());
    let o = call(&mut s, &dev, &frame(4), SsrState::begin);
    assert_eq!(arg_slot(o.dry_arg), 1);
    let _ = seen(o.bytes);
    s.track.valid = true;
    assert_eq!(call(&mut s, &dev, &frame(4), SsrState::record).status, status::IDLE);
    assert!(!s.track.valid, "a skipped frame leaves the history behind");
    // a wet answer: a frame in eight scans
    s.landed(o.dry_arg, true, 9);
    arm(&mut s, &dev, &arm_frame());
    let o = call(&mut s, &dev, &frame(5), SsrState::begin);
    assert_eq!((o.dry_arg, o.bytes), (-1, 0));
    assert_eq!(call(&mut s, &dev, &frame(5), SsrState::record).status, status::RECORDED);
    let _ = encoded::take(&mut [0u8; 0]);
}

#[test]
fn a_stale_scan_frees_its_slot_without_answering_and_a_pending_slot_is_not_reused() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev);
    let mut args = Vec::new();
    for n in 0..DRY_SLOTS {
        if n > 0 {
            arm(&mut s, &dev, &arm_frame());
        }
        let o = call(&mut s, &dev, &frame(8 * n), SsrState::begin);
        let _ = seen(o.bytes);
        args.push(o.dry_arg);
    }
    arm(&mut s, &dev, &arm_frame());
    let o = call(&mut s, &dev, &frame(64), SsrState::begin);
    assert_eq!((o.dry_arg, o.bytes), (-1, 0), "every slot is in flight");
    // the cap moved: the scans in flight counted under the old one
    let moved = SsrFrame { cap: 0.9, ..frame(65) };
    arm(&mut s, &dev, &arm_frame());
    let _ = call(&mut s, &dev, &moved, SsrState::begin);
    s.landed(args[0], true, 0);
    assert!(!s.dry_valid && !s.pending[0]);
    s.landed(args[1], false, 0);
    assert!(!s.dry_valid);
}

#[test]
fn the_record_runs_the_chains_then_the_three_stages_into_their_targets() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev);
    s.cursor = 0;
    s.pending = [true; DRY_SLOTS as usize];
    let f = frame(1);
    let o = call(&mut s, &dev, &f, SsrState::begin);
    assert_eq!((o.status, o.bytes), (status::READY, 0));
    let o = call(&mut s, &dev, &f, SsrState::record);
    assert_eq!((o.status, o.post_binds, o.compute_binds), (status::RECORDED, 3, 2));
    let v = seen(o.bytes);
    let hiz = s.progs[SLOT_HIZ_HALF as usize].id().unwrap();
    let mip = s.progs[SLOT_MIP as usize].id().unwrap();
    let blocks = v.iter().filter(|c| **c == Seen::Block).count();
    assert_eq!(blocks, 3);
    let rest: Vec<&Seen> = v.iter().filter(|c| **c != Seen::Block).collect();
    // shift 1: the half hi-Z off the depth into the 32x16 pyramid, one dispatch for 6 levels
    assert_eq!(*rest[0], Seen::Pipe(hiz));
    let Seen::Bind { sampled, store, .. } = rest[1] else { panic!("{:?}", rest[1]) };
    assert_eq!(sampled[0], ImageBinding { slot: 0, image: DEPTH, sampler: s.point, mip: 0 });
    assert_eq!(store.iter().map(|b| (b.image, b.mip)).collect::<Vec<_>>(), (0..6).map(|m| (s.pyr, m)).collect::<Vec<_>>());
    let push: [u8; 16] = bytemuck::cast(SpdPush { nf: [0.1, 100.0], levels: 6, gen_base: 1 });
    assert_eq!(*rest[2], Seen::Push(push.to_vec()));
    assert_eq!(*rest[3], Seen::Dispatch(1, 1));
    assert_eq!(*rest[4], Seen::Pipe(mip));
    let Seen::Bind { sampled, .. } = rest[5] else { panic!() };
    assert_eq!((sampled[0].image, sampled[0].sampler), (HDR, LINEAR));
    let mut i = 8;
    assert_eq!(*rest[i], Seen::Read(vec![s.pyr, s.col, s.rec_n, s.rec_w, DEPTH, s.col, s.hist[0]]));
    i += 1;
    let rgba = |img, load: LoadOp| (img, load as u8);
    // the trace
    assert_eq!(*rest[i], Seen::Pass(vec![rgba(s.out, LoadOp::DontCare)]));
    let Seen::Bind { uniforms, sampled, .. } = rest[i + 2] else { panic!("{:?}", rest[i + 2]) };
    assert_eq!(uniforms.len(), 1, "the trace reads its block only");
    let images: Vec<(ImageId, SamplerId)> = sampled.iter().map(|b| (b.image, b.sampler)).collect();
    assert_eq!(images, [(DEPTH, s.point), (s.pyr, s.point), (s.rec_n, s.point), (s.rec_w, s.point)]);
    assert_eq!(*rest[i + 3], Seen::Viewport(Rect { x: 0, y: 0, w: 32, h: 16 }));
    i += 6;
    assert_eq!(*rest[i], Seen::Read(vec![s.out]));
    // the resolve: its block, the engine's as the zero block, the probe's harmonics
    assert_eq!(*rest[i + 1], Seen::Pass(vec![rgba(s.resolved, LoadOp::DontCare)]));
    let Seen::Bind { uniforms, sampled, .. } = rest[i + 3] else { panic!() };
    let slots: Vec<(u32, BufferId)> = uniforms.iter().map(|b| (b.slot, b.buffer)).collect();
    assert_eq!(&slots[1..], [(ENGINE_SLOT, ZERO), (SH_SLOT, SH)]);
    let images: Vec<(ImageId, SamplerId)> = sampled.iter().map(|b| (b.image, b.sampler)).collect();
    assert_eq!(
        images,
        [(DEPTH, s.point), (s.col, s.trilinear), (s.out, s.point), (PROBE, PROBE_SMP), (STAND_IN[0], LINEAR), (STAND_IN[0], LINEAR)],
        "no mirror: the planar sampler and an unknown one read the stand-in"
    );
    i += 7;
    assert_eq!(*rest[i], Seen::Read(vec![s.resolved]));
    // the history: cleared next, loaded scene colour
    assert_eq!(*rest[i + 1], Seen::Pass(vec![rgba(s.hist[1], LoadOp::Clear), rgba(HDR, LoadOp::Load)]));
    let Seen::Bind { sampled, .. } = rest[i + 3] else { panic!() };
    assert_eq!(sampled.iter().map(|b| (b.image, b.sampler)).collect::<Vec<_>>(), [(s.resolved, s.point), (s.hist[0], LINEAR)]);
    assert_eq!((s.hist_at, s.track.valid), (1, true));
}

#[test]
fn the_history_block_reprojects_through_last_frames_camera() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev);
    s.pending = [true; DRY_SLOTS as usize];
    let mut vp = ident();
    vp[12] = 3.0;
    let f = SsrFrame { vp, ..frame(1) };
    let _ = call(&mut s, &dev, &f, SsrState::begin);
    let o = call(&mut s, &dev, &f, SsrState::record);
    let _ = seen(o.bytes);
    assert_eq!(s.prev_vp, vp);
    arm(&mut s, &dev, &arm_frame());
    let _ = call(&mut s, &dev, &frame(2), SsrState::begin);
    let o = call(&mut s, &dev, &frame(2), SsrState::record);
    let v = seen(o.bytes);
    let passes: Vec<&Seen> = v.iter().filter(|c| matches!(c, Seen::Pass(_))).collect();
    assert_eq!(*passes[2], Seen::Pass(vec![(s.hist[0], LoadOp::Clear as u8), (HDR, LoadOp::Load as u8)]), "the pair turns");
}

#[test]
fn a_mirror_frame_reads_its_chain_and_a_refused_mirror_sits_the_session_out() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev);
    let mut o = SsrOut::default();
    s.planar(&dev, 64, 32, 2, true, &mut o);
    assert_eq!((o.status, o.pl_w, o.pl_h), (status::READY, 32, 16));
    assert_eq!(label_of(&dev, o.pl_col), "vk ssr mirror");
    assert_eq!(label_of(&dev, o.pl_depth), "vk ssr mirror depth");
    assert_eq!(s.pl_levels, 6);
    s.pending = [true; DRY_SLOTS as usize];
    let f = SsrFrame { pl_on: 1, pl_z: 4.0, ..frame(1) };
    let _ = call(&mut s, &dev, &f, SsrState::begin);
    s.planar(&dev, 64, 32, 2, true, &mut o);
    assert_eq!(o.status, status::READY, "between begin and record, where the shim draws the mirror");
    let o = call(&mut s, &dev, &f, SsrState::record);
    assert_eq!((o.status, o.compute_binds), (status::RECORDED, 3));
    let v = seen(o.bytes);
    assert!(v.contains(&Seen::Read(vec![s.pyr, s.col, s.rec_n, s.rec_w, DEPTH, s.pl_mip, s.hist[0]])));
    let binds: Vec<&Seen> = v.iter().filter(|c| matches!(c, Seen::Bind { .. })).collect();
    let Seen::Bind { sampled, .. } = binds[2] else { panic!() };
    assert_eq!((sampled[0].image, sampled[0].sampler), (s.pl_col, LINEAR), "the mirror's chain off its draw");
    let Seen::Bind { sampled, .. } = binds[4] else { panic!() };
    assert_eq!((sampled[4].image, sampled[4].sampler), (s.pl_mip, s.trilinear));

    let dev = FakeDevice::new(2);
    dev.refuse("vk ssr mirror chain", Refusal::Unsupported);
    let mut s = armed(&dev);
    let mut o = SsrOut::default();
    s.planar(&dev, 64, 32, 2, true, &mut o);
    assert_eq!(o.status, status::FAILED);
    assert!(!dev.has("vk ssr mirror"), "a half set is not kept");
    arm(&mut s, &dev, &arm_frame());
    dev.s.borrow_mut().refuse.clear();
    s.planar(&dev, 64, 32, 2, true, &mut o);
    assert_eq!(o.status, status::FAILED);
}

#[test]
fn a_resize_or_a_new_record_format_remakes_the_set_and_a_moved_history_is_dropped() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev);
    let made = dev.s.borrow().images.len();
    assert_eq!(arm(&mut s, &dev, &arm_frame()).status, status::READY);
    assert_eq!(dev.s.borrow().images.len(), made, "a fitting set is kept");
    s.track.valid = true;
    arm(&mut s, &dev, &SsrArm { rec_w_fmt: Format::R8 as u8, ..arm_frame() });
    assert_eq!((dev.s.borrow().images.len(), dev.live("image")), (2 * made, 8));
    assert!(!s.track.valid);
    s.track.valid = true;
    dev.s.borrow_mut().moved = true;
    arm(&mut s, &dev, &SsrArm { rec_w_fmt: Format::R8 as u8, ..arm_frame() });
    assert!(!s.track.valid, "a pair moved back holds nothing");
}

#[test]
fn a_refused_target_set_is_dropped_whole_and_tried_again() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    dev.refuse("vk ssr history 1", Refusal::Unsupported);
    let mut s = SsrState::fresh(0);
    arm(&mut s, &dev, &arm_frame());
    for slot in SLOT_HIZ..=SLOT_DRY {
        s.load_program(&dev, slot, &[1, 2, 3, 4], &[], true);
    }
    for slot in SLOT_TRACE..=SLOT_HIST {
        load_stage(&mut s, &dev, slot);
    }
    assert_eq!(arm(&mut s, &dev, &arm_frame()).status, status::FAILED);
    assert_eq!(dev.live("image"), 0);
    assert_eq!(call(&mut s, &dev, &frame(1), SsrState::begin).status, status::IDLE);
    dev.s.borrow_mut().refuse.clear();
    assert_eq!(arm(&mut s, &dev, &arm_frame()).status, status::READY);
}

#[test]
fn a_shader_reload_keeps_the_dry_program_and_a_new_device_starts_over() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = armed(&dev);
    s.drop_programs(&dev);
    assert_eq!(dev.live("pipeline"), 1);
    assert_eq!(arm(&mut s, &dev, &arm_frame()).need, 0x77);
    s.forget(1);
    assert_eq!(s.key, 0);
    assert_eq!(s.load_program(&dev, SLOTS as u8, &[], &[], true), status::BAD_SLOT);
    assert_eq!(s.load_reflected(&dev, SLOT_DRY, &Decl::empty().source(&bare(), &bare()), true), status::BAD_SLOT);
}

#[test]
fn the_spd_chain_restarts_at_the_last_level_it_wrote() {
    let _serial = TEST_SERIAL.lock();
    let mut got = 0;
    let bytes = encoded::record(|e| got = spd_chain(e, PipelineId(5), DEPTH, LINEAR, HDR, 2048, 1024, 12, [0.0; 2])).unwrap();
    let v = seen(bytes as i32);
    let dispatches: Vec<&Seen> = v.iter().filter(|c| matches!(c, Seen::Dispatch(..))).collect();
    assert_eq!(got, 3);
    assert_eq!(dispatches, [&Seen::Dispatch(64, 32), &Seen::Dispatch(2, 1), &Seen::Dispatch(1, 1)]);
    let starts: Vec<i32> = v.iter().filter_map(|c| if let Seen::Bind { store, .. } = c { Some(store[0].mip) } else { None }).collect();
    assert_eq!(starts, [0, 5, 10]);
    let Seen::Bind { store, .. } = v.iter().rfind(|c| matches!(c, Seen::Bind { .. })).unwrap() else { panic!() };
    assert_eq!(store.iter().map(|b| b.mip).collect::<Vec<_>>(), [10, 11, 11, 11, 11, 11], "the last pass writes two levels");
}

#[test]
fn the_mirrors_are_the_sizes_the_shim_declares() {
    assert_eq!((size_of::<SsrArm>(), size_of::<SsrFrame>(), size_of::<SsrOut>()), (28, 280, 52));
    assert_eq!(core::mem::offset_of!(SsrFrame, probe_sh), 240);
}
