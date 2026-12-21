//! The velocity pass against a fake device, and the camera history's literal sequences (moved from the C#
//! `MotionVectors.SelfCheck`).

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

fn mat(k: f32) -> [f32; 16] {
    let mut m = IDENTITY;
    m[12] = k;
    m
}

fn frame(seq: i32, w: i32, h: i32) -> MotionFrame {
    MotionFrame { seq, depth: ImageId(900), w, h, vp: IDENTITY, vp_clean: IDENTITY, ..MotionFrame::default() }
}

fn run(s: &mut MotionState, dev: &FakeDevice, f: &MotionFrame) -> MotionOut {
    let mut out = MotionOut::default();
    s.record(dev, f, &mut out);
    if out.status == status::NEED_PROGRAMS {
        assert_eq!(out.need, 1 << SLOT_CAMERA);
        assert_eq!(s.load_program(dev, SLOT_CAMERA, &[1; 8], &[2; 8], true), 0);
        s.record(dev, f, &mut out);
    }
    out
}

fn take(out: &MotionOut) -> Vec<u64> {
    let mut w = vec![0u64; out.bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    w
}

#[derive(Debug, PartialEq)]
enum Seen {
    Update(BufferId, Vec<u8>),
    Pass(ImageId, u8),
    Pipe(PipelineId),
    View(Rect),
    Bind(u32, ImageId, u32),
    Draw,
    End,
}

fn seen(words: &[u64]) -> Vec<Seen> {
    let mut r = Reader::new(bytemuck::cast_slice(words)).unwrap();
    let mut out = Vec::new();
    while let Some(c) = r.next().unwrap() {
        out.push(match c {
            Cmd::UpdateBuffer { head, bytes } => Seen::Update(head.buffer, bytes.to_vec()),
            Cmd::BeginRenderPass { colors, .. } => Seen::Pass(colors[0].image, colors[0].load),
            Cmd::SetPipeline(p) => Seen::Pipe(p),
            Cmd::SetViewport(r) => Seen::View(r),
            Cmd::BindSet { uniforms, sampled, .. } => {
                assert_eq!(uniforms.len(), 1);
                assert_eq!(sampled.len(), 1);
                Seen::Bind(uniforms[0].slot, sampled[0].image, sampled[0].slot)
            }
            Cmd::Draw(_) => Seen::Draw,
            Cmd::EndRenderPass => Seen::End,
            other => panic!("unexpected {other:?}"),
        });
    }
    out
}

#[test]
fn asks_for_its_program_then_draws_the_camera_stage() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = MotionState::fresh(0);
    let mut out = MotionOut::default();
    s.record(&dev, &frame(1, 64, 32), &mut out);
    assert_eq!((out.status, out.need), (status::NEED_PROGRAMS, 1));
    assert_eq!(dev.live("image"), 0, "nothing made before the program");
    let out = run(&mut s, &dev, &frame(1, 64, 32));
    assert_eq!(out.status, status::RECORDED);
    assert_eq!((out.binds, out.cleared), (1, 0));
    assert!(!out.vel.is_null() && dev.has("vk velocity") && dev.has("vk velocity block"));
    let (_, d, alias) = dev.s.borrow().images.iter().find(|i| i.0 == "vk velocity").cloned().unwrap();
    assert_eq!((d.fmt, d.w, d.h, alias.as_str()), (Format::Rg16F as u8, 64, 32, "lane record"));
    assert_eq!(d.usage, (ImageUse::SAMPLED | ImageUse::COLOR_TARGET).bits());
    let pipe = s.prog.id().unwrap();
    let block = MotionBlock { reproj: IDENTITY, size: [64.0, 32.0], jitter: [0.0; 2] };
    assert_eq!(
        seen(&take(&out)),
        vec![
            Seen::Update(s.ubo, bytemuck::bytes_of(&block).to_vec()),
            Seen::Pass(out.vel, LoadOp::DontCare as u8),
            Seen::Pipe(pipe),
            Seen::View(Rect { x: 0, y: 0, w: 64, h: 32 }),
            Seen::Bind(UBO_SLOT, ImageId(900), TEX_DEPTH),
            Seen::Draw,
            Seen::End,
        ]
    );
}

#[test]
fn the_reprojection_folds_last_frames_camera_into_this_ones_inverse() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = MotionState::fresh(0);
    let mut f = frame(1, 8, 8);
    f.vp_clean = mat(0.25);
    f.jitter = [0.5, -0.5];
    let out = run(&mut s, &dev, &f);
    let _ = take(&out);
    assert_eq!(out.prev, mat(0.25), "the first frame seeds the history with itself");
    s.roll(0);
    let mut f = frame(2, 8, 8);
    f.vp = mat(1.0);
    f.vp_clean = mat(1.0);
    let out = run(&mut s, &dev, &f);
    assert_eq!(out.prev, mat(0.25));
    let w = take(&out);
    let Seen::Update(_, b) = &seen(&w)[0] else { panic!() };
    let block: MotionBlock = bytemuck::pod_read_unaligned(b);
    // inverse of a +1 translation, then the +0.25 one: a -0.75 translation, row-major
    assert_eq!(block.reproj, mat(-0.75));
}

#[test]
fn a_singular_camera_clears_to_zero_motion_and_does_not_stand_down() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = MotionState::fresh(0);
    let mut f = frame(1, 8, 8);
    f.vp = [0.0; 16];
    let out = run(&mut s, &dev, &f);
    assert_eq!((out.status, out.cleared), (status::RECORDED, 1));
    assert_eq!(seen(&take(&out)), vec![Seen::Pass(out.vel, LoadOp::Clear as u8), Seen::End]);
    assert!(!s.failed());
    assert!(!s.hist.has_prev && !s.hist.has_pending, "a frame that did not reproject queues no camera");
    let out = run(&mut s, &dev, &frame(2, 8, 8));
    assert_eq!((out.status, out.cleared), (status::RECORDED, 0), "the next good frame draws");
    let _ = take(&out);
}

#[test]
fn a_resize_remakes_the_target_and_room_is_asked_for() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = MotionState::fresh(0);
    let a = run(&mut s, &dev, &frame(1, 8, 8));
    let _ = take(&a);
    let b = run(&mut s, &dev, &frame(2, 8, 8));
    let _ = take(&b);
    assert_eq!(a.vel, b.vel, "same size keeps the target");
    dev.refuse("vk velocity", Refusal::NoRoom);
    let c = run(&mut s, &dev, &frame(3, 16, 8));
    assert_eq!(c.status, status::NEED_ROOM);
    assert_eq!(dev.live("image"), 0, "the old size was dropped");
    let mut f = frame(3, 16, 8);
    f.last_try = 1;
    let d = run(&mut s, &dev, &f);
    assert_eq!(d.status, status::FAILED, "refused on the last try");
    assert_eq!(run(&mut s, &dev, &f).status, status::FAILED, "and not asked again at that size");
    dev.s.borrow_mut().refuse.clear();
    let e = run(&mut s, &dev, &frame(4, 8, 8));
    assert_eq!(e.status, status::RECORDED, "another size is asked again");
    let _ = take(&e);
}

#[test]
fn a_refused_program_stands_the_pass_down_until_a_reload() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = MotionState::fresh(0);
    dev.refuse("vk camera velocity", Refusal::Driver);
    assert_eq!(s.load_program(&dev, SLOT_CAMERA, &[1; 8], &[2; 8], false), Refusal::Driver.code());
    assert!(!s.failed(), "an override that failed falls back first");
    assert_eq!(s.load_program(&dev, SLOT_CAMERA, &[1; 8], &[2; 8], true), Refusal::Driver.code());
    assert!(s.failed());
    let mut out = MotionOut::default();
    s.record(&dev, &frame(1, 8, 8), &mut out);
    assert_eq!(out.status, status::FAILED);
    assert_eq!(s.load_program(&dev, 7, &[], &[], true), status::BAD_SLOT);
    dev.s.borrow_mut().refuse.clear();
    s.drop_programs(&dev);
    assert!(!s.failed());
    let out = run(&mut s, &dev, &frame(2, 8, 8));
    assert_eq!(out.status, status::RECORDED);
    let _ = take(&out);
}

#[test]
fn a_new_device_starts_the_objects_over_but_keeps_the_history() {
    let _serial = TEST_SERIAL.lock();
    let a = FakeDevice::new(1);
    let mut s = MotionState::fresh(0);
    let mut f = frame(1, 8, 8);
    f.vp_clean = mat(0.5);
    let _ = take(&run(&mut s, &a, &f));
    s.roll(0);
    s.forget(1);
    let b = FakeDevice::new(2);
    let mut out = MotionOut::default();
    s.record(&b, &frame(2, 8, 8), &mut out);
    assert_eq!(out.status, status::NEED_PROGRAMS, "the old device's pipeline is gone");
    let out = run(&mut s, &b, &frame(2, 8, 8));
    assert_eq!(out.prev, mat(0.5), "the area's camera survived the device");
    let _ = take(&out);
}

#[test]
fn idle_without_depth_or_extent() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = MotionState::fresh(0);
    let mut out = MotionOut::default();
    let mut f = frame(1, 8, 8);
    f.depth = ImageId::NULL;
    s.record(&dev, &f, &mut out);
    assert_eq!(out.status, status::IDLE);
    s.record(&dev, &frame(1, 0, 8), &mut out);
    assert_eq!(out.status, status::IDLE);
}

// The history's literal sequences, as the C# self-check drove them.

#[test]
fn the_history_rolls_once_per_frame() {
    let mut h = History::ZERO;
    let a = mat(1.0);
    let b = mat(2.0);
    assert_eq!(h.note(&a, 0, 1), a, "the first frame seeds with itself");
    h.roll();
    assert_eq!(h.prev_vp, a);
    assert_eq!(h.note(&b, 0, 2), a, "the second reprojects against the first");
    assert_eq!(h.note(&b, 0, 2), a, "a second armed pass in the frame sees the same previous");
    h.roll();
    h.roll();
    assert_eq!(h.prev_vp, b);
    assert_eq!((h.last_seq, h.has_pending), (2, false));
    // a frame whose pending is the one already adopted does not roll again
    h.pending_prev = a;
    h.pending_seq = 2;
    h.has_pending = true;
    h.roll();
    assert_eq!(h.prev_vp, b);
}

/// The record hands the sweeps the field's previous clock, so the grass reads no export of its own.
#[test]
fn the_record_answers_the_field_clock() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = MotionState::fresh(0);
    let clocks = [(1, 1000, 1000), (2, 1040, 1000), (3, 1080, 1040)];
    for (seq, clock, prev) in clocks {
        let mut f = frame(seq, 64, 32);
        f.clock = clock;
        let out = run(&mut s, &dev, &f);
        assert_eq!((out.status, out.field_clock), (status::RECORDED, prev), "frame {seq}");
        s.roll(0);
    }
}

/// CX-48: the field's previous frame, off a hand-written sequence of world clocks. Every expected value is a
/// literal from that sequence, not a second computation of the roll.
#[test]
fn the_field_clock_takes_one_step_per_frame_and_none_across_a_wrap() {
    let mut h = History::ZERO;
    h.note_field(1000, 1);
    assert_eq!(h.field_prev_clock, 1000, "the first frame's previous clock is its own: a zero sway step");
    h.note_field(1040, 2);
    assert_eq!(h.field_prev_clock, 1000, "...then the previous FRAME's clock");
    h.note_field(1080, 2);
    assert_eq!(h.field_prev_clock, 1000, "...and a second armed pass inside one frame does not re-take it");
    h.note_field(1080, 3);
    assert_eq!(h.field_prev_clock, 1040, "...the next frame takes it again");
    h.note_field(3_600_040, 4);
    assert_eq!(h.field_prev_clock, 3_600_040, "the hourly wrap takes a zero step rather than a whole sway period");
    h = History::ZERO;
    h.note_field(5000, 5);
    assert_eq!(h.field_prev_clock, 5000, "an area transition takes a zero step");
}

#[test]
fn an_area_edge_and_a_revoke_start_the_history_over() {
    let _serial = TEST_SERIAL.lock();
    let mut s = MotionState::fresh(0);
    let a = mat(1.0);
    s.history(5).note(&a, 0, 1);
    s.roll(5);
    assert!(s.history(5).has_prev);
    assert!(!s.history(6).has_prev, "a new area starts over");
    s.history(6).note(&a, 0, 2);
    s.revoke();
    assert_eq!(*s.history(6), History::ZERO);
}

#[test]
fn stats_count_the_camera_and_start_over() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = MotionState::fresh(0);
    for (seq, k) in [(1, 0.0), (2, 0.0), (3, 0.125)] {
        let mut f = frame(seq, 8, 8);
        f.vp_clean = mat(k);
        let _ = take(&run(&mut s, &dev, &f));
    }
    let mut buf = [0u8; 160];
    let mut t = TextOut::new(&mut buf);
    assert!(!s.stats(3, &mut t));
    let n = t.total();
    assert_eq!(
        core::str::from_utf8(&buf[..n]).unwrap(),
        "motion 1.00 runs/frame, camera moved 1/2 frames (max element step 0.125)"
    );
    let mut buf = [0u8; 32];
    let mut t = TextOut::new(&mut buf);
    assert!(s.stats(3, &mut t));
    let n = t.total();
    assert_eq!(core::str::from_utf8(&buf[..n]).unwrap(), "motion idle");
}

#[test]
fn g3_matches_dotnet_for_the_steps_the_log_shows() {
    use alloc::string::ToString;
    for (v, want) in [(0.0f32, "0"), (0.125, "0.125"), (1.5, "1.5"), (0.0001234, "0.000123"), (12.0, "12"), (2.0, "2")] {
        assert_eq!(G3(v).to_string(), want, "{v}");
    }
}
