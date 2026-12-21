//! The SSAO pass against a fake device: what it asks for, what it makes and drops, and what it records.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

const ALL: u8 = 0b1111;

fn frame(seq: i32, w: i32, h: i32) -> SsaoFrame {
    SsaoFrame {
        seq,
        depth: ImageId(900),
        depth_filled: 1,
        active: 1,
        strength: 1.0,
        vw: w,
        vh: h,
        proj: IDENTITY,
        vp: IDENTITY,
        vp_clean: IDENTITY,
        ..SsaoFrame::default()
    }
}

/// Loads every slot the answer asks for with stand-in SPIR-V, as the last text; a slot the fake refuses
/// stays refused.
fn load(s: &mut SsaoState, dev: &FakeDevice, need: u8) {
    for slot in 0..4u8 {
        if need & (1 << slot) != 0 {
            let b: &[u8] = if slot == SLOT_HALF_DEPTH { &[] } else { &[4; 8] };
            let code = s.load_program(dev, slot, &[1; 8], b, true);
            assert_eq!(code == 0, s.progs[slot as usize].id().is_some());
        }
    }
}

fn run(s: &mut SsaoState, dev: &FakeDevice, f: &SsaoFrame, k: &Knobs) -> SsaoOut {
    let mut out = SsaoOut::default();
    s.record(dev, f, k, &mut out);
    if out.status == status::NEED_PROGRAMS {
        load(s, dev, out.need);
        s.record(dev, f, k, &mut out);
    }
    out
}

/// The pending bytes, taken, as words (the reader wants an 8-aligned base).
fn take(out: &SsaoOut) -> Vec<u64> {
    let mut w = vec![0u64; out.bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    w
}

#[derive(Debug, PartialEq)]
enum Seen {
    Update(BufferId, usize),
    Pipe(PipelineId),
    Pass(ImageId),
    End,
    View(Rect),
    Bind(Vec<(u32, ImageId, SamplerId)>, Vec<(u32, ImageId)>),
    Draw,
    Dispatch(i32, i32),
    Read(ImageId),
}

fn seen(words: &[u64]) -> Vec<Seen> {
    let mut r = Reader::new(bytemuck::cast_slice(words)).unwrap();
    let mut out = Vec::new();
    while let Some(c) = r.next().unwrap() {
        out.push(match c {
            Cmd::UpdateBuffer { head, bytes } => Seen::Update(head.buffer, bytes.len()),
            Cmd::SetPipeline(p) => Seen::Pipe(p),
            Cmd::BeginRenderPass { colors, .. } => Seen::Pass(colors[0].image),
            Cmd::EndRenderPass => Seen::End,
            Cmd::SetViewport(r) => Seen::View(r),
            Cmd::BindSet { uniforms, sampled, storage_images, .. } => {
                assert!(uniforms.is_empty() || (uniforms[0].slot == UBO_SLOT && uniforms.len() == 1));
                Seen::Bind(
                    sampled.iter().map(|b| (b.slot, b.image, b.sampler)).collect(),
                    storage_images.iter().map(|b| (b.slot, b.image)).collect(),
                )
            }
            Cmd::Draw(d) => {
                assert_eq!((d.verts, d.insts), (3, 1));
                Seen::Draw
            }
            Cmd::Dispatch(d) => Seen::Dispatch(d.x, d.y),
            Cmd::ReadImages { images, .. } => Seen::Read(images[0]),
            other => panic!("unexpected {other:?}"),
        });
    }
    out
}

fn block_of(words: &[u64]) -> SsaoBlock {
    let mut r = Reader::new(bytemuck::cast_slice(words)).unwrap();
    match r.next().unwrap() {
        Some(Cmd::UpdateBuffer { bytes, .. }) => {
            assert_eq!(bytes.len(), BLOCK_BYTES);
            bytemuck::pod_read_unaligned(&bytes[..size_of::<SsaoBlock>()])
        }
        other => panic!("the block goes first, got {other:?}"),
    }
}

#[test]
fn the_block_has_the_std140_offsets_the_glsl_reads() {
    let b = SsaoBlock { radius: 1.0, power: 2.0, max_px: 3.0, weight: 4.0, dirs: 5, steps: 6, frame: 7, ..SsaoBlock::default() };
    let bytes = block_bytes(&b);
    let f = |at: usize| f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let i = |at: usize| i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    assert_eq!((f(152), f(156), f(160), f(164)), (1.0, 2.0, 3.0, 4.0));
    assert_eq!((i(168), i(172), i(176)), (5, 6, 7));
    assert!(bytes[180..].iter().all(|&x| x == 0));
}

#[test]
fn asks_for_the_programs_it_draws_with_and_no_more() {
    let dev = FakeDevice::new(1);
    let mut s = SsaoState::fresh(0);
    let mut out = SsaoOut::default();
    s.record(&dev, &frame(0, 64, 32), &Knobs::DEFAULT, &mut out);
    assert_eq!((out.status, out.need), (status::NEED_PROGRAMS, ALL));
    let k = Knobs { blur: false, half: false, ..Knobs::DEFAULT };
    s.record(&dev, &frame(0, 64, 32), &k, &mut out);
    assert_eq!(out.need, 1 << SLOT_VISIBILITY | 1 << SLOT_ACCUMULATE);
    assert_eq!(dev.live("image") + dev.live("buffer"), 0, "nothing is made before the programs are");
}

#[test]
fn idle_without_depth_or_the_option() {
    let dev = FakeDevice::new(1);
    let mut s = SsaoState::fresh(0);
    let mut out = SsaoOut::default();
    let mut f = frame(0, 64, 32);
    f.depth_filled = 0;
    s.record(&dev, &f, &Knobs::DEFAULT, &mut out);
    assert_eq!(out.status, status::IDLE);
    let mut f = frame(0, 64, 32);
    f.active = 0;
    s.record(&dev, &f, &Knobs::DEFAULT, &mut out);
    assert_eq!(out.status, status::IDLE);
    assert_eq!(s.view(0).live, 0);
}

#[test]
fn records_half_depth_stages_and_accumulator_in_order() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = SsaoState::fresh(0);
    let out = run(&mut s, &dev, &frame(5, 101, 50), &Knobs::DEFAULT);
    assert_eq!(out.status, status::RECORDED);
    assert_eq!(out.binds, 4, "half depth, raw, blur, accumulator");
    assert_eq!(dev.live("shader"), 0, "modules go once the pipelines exist");
    assert_eq!(dev.live("image"), 5);
    let (cs, vis, blur, acc) = (
        s.progs[3].id().unwrap(),
        s.progs[0].id().unwrap(),
        s.progs[1].id().unwrap(),
        s.progs[2].id().unwrap(),
    );
    let (hd, raw, o, h0, h1) = (s.half_depth, s.raw, s.out, s.hist[0], s.hist[1]);
    let d = ImageId(900);
    let half = Rect { x: 0, y: 0, w: 51, h: 25 };
    let full = Rect { x: 0, y: 0, w: 101, h: 50 };
    let n = SamplerId::NULL;
    let words = take(&out);
    assert_eq!(
        seen(&words),
        vec![
            Seen::Update(s.ubo, BLOCK_BYTES),
            Seen::Pipe(cs),
            Seen::Bind(vec![(0, d, n)], vec![(0, hd)]),
            Seen::Dispatch(7, 4),
            Seen::Read(hd),
            Seen::Pass(raw),
            Seen::Pipe(vis),
            Seen::View(half),
            Seen::Bind(vec![(0, hd, n)], vec![]),
            Seen::Draw,
            Seen::End,
            Seen::Pass(o),
            Seen::Pipe(blur),
            Seen::View(half),
            Seen::Bind(vec![(0, hd, n), (1, raw, n)], vec![]),
            Seen::Draw,
            Seen::End,
            Seen::Pass(h1),
            Seen::Pipe(acc),
            Seen::View(full),
            Seen::Bind(vec![(0, d, n), (1, o, n), (2, h0, s.linear)], vec![]),
            Seen::Draw,
            Seen::End,
        ]
    );
    let b = block_of(&words);
    assert_eq!(b.rt, [1.0 / 51.0, 1.0 / 25.0, 51.0, 25.0]);
    assert_eq!((b.max_px, b.weight, b.frame), (65.0, 0.0, 5), "a new history starts without blending");
    let v = s.view(5);
    assert_eq!((v.live, v.half, v.visibility), (1, 0, h1), "the lit stage reads the history just written");
    assert_eq!(s.view(6).live, 0);
    assert!(dev.s.borrow().images.iter().any(|(l, d, a)| l == "vk ssao raw" && a == crate::LANE_SMALL && d.fmt == Format::R8 as u8));
    assert!(dev.s.borrow().images.iter().any(|(l, d, a)| l == "vk ssao history 0" && a.is_empty() && d.fmt == Format::Rg16F as u8 && d.w == 101));
}

#[test]
fn the_history_blends_only_from_the_frame_before_and_the_first_view() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = SsaoState::fresh(0);
    let k = Knobs::DEFAULT;
    take(&run(&mut s, &dev, &frame(5, 64, 64), &k));
    let w = take(&run(&mut s, &dev, &frame(6, 64, 64), &k));
    assert_eq!(block_of(&w).weight, HISTORY_WEIGHT);
    // a second world view of the same present: single-frame, and the history is left alone
    let at = s.hist_at;
    let w = take(&run(&mut s, &dev, &frame(6, 64, 64), &k));
    let b = block_of(&w);
    assert_eq!((b.weight, b.frame, b.reproj), (0.0, 0, IDENTITY));
    assert_eq!(s.hist_at, at);
    assert!(s.track.valid, "a later view does not drop the first view's history");
    assert_eq!(s.view(6).visibility, s.out);
    // a skipped frame starts over
    let w = take(&run(&mut s, &dev, &frame(8, 64, 64), &k));
    assert_eq!(block_of(&w).weight, 0.0);
    // a revoke and a move-back each start over
    s.revoke();
    let w = take(&run(&mut s, &dev, &frame(9, 64, 64), &k));
    assert_eq!(block_of(&w).weight, 0.0);
    dev.s.borrow_mut().moved = true;
    let w = take(&run(&mut s, &dev, &frame(10, 64, 64), &k));
    assert_eq!(block_of(&w).weight, 0.0);
    let w = take(&run(&mut s, &dev, &frame(11, 64, 64), &k));
    assert_eq!(block_of(&w).weight, HISTORY_WEIGHT);
}

#[test]
fn without_blur_or_half_the_raw_stage_writes_out_over_full_depth() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = SsaoState::fresh(0);
    let k = Knobs { blur: false, half: false, ..Knobs::DEFAULT };
    let out = run(&mut s, &dev, &frame(0, 64, 32), &k);
    assert_eq!(out.binds, 2);
    assert_eq!(dev.live("pipeline"), 2, "no blur or half-depth program is made unasked");
    assert_eq!(dev.live("image"), 4, "no half-depth image at full resolution");
    let got = seen(&take(&out));
    assert_eq!(got[1], Seen::Pass(s.out));
    assert_eq!(got[4], Seen::Bind(vec![(0, ImageId(900), SamplerId::NULL)], vec![]));
}

#[test]
fn a_resize_remakes_the_targets_and_drops_the_history() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = SsaoState::fresh(0);
    take(&run(&mut s, &dev, &frame(0, 64, 64), &Knobs::DEFAULT));
    take(&run(&mut s, &dev, &frame(1, 128, 64), &Knobs::DEFAULT));
    assert_eq!(dev.live("image"), 5, "the old set went back");
    assert!(dev.s.borrow().images.iter().any(|(l, d, _)| l == "vk ssao history 1" && d.w == 128));
    let w = take(&run(&mut s, &dev, &frame(2, 128, 64), &Knobs::DEFAULT));
    assert_eq!(block_of(&w).weight, HISTORY_WEIGHT);
    let k = Knobs { half: false, ..Knobs::DEFAULT };
    take(&run(&mut s, &dev, &frame(3, 128, 64), &k));
    assert_eq!(dev.live("image"), 4, "leaving post.halfres drops the half-depth copy");
    let mut out = SsaoOut::default();
    s.record(&dev, &frame(4, 0, 64), &k, &mut out);
    assert_eq!(out.status, status::IDLE);
}

#[test]
fn no_room_gives_back_the_half_set_and_asks_again() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = SsaoState::fresh(0);
    let mut out = SsaoOut::default();
    s.record(&dev, &frame(0, 64, 64), &Knobs::DEFAULT, &mut out);
    load(&mut s, &dev, out.need);
    dev.refuse("vk ssao history 1", Refusal::NoRoom);
    s.record(&dev, &frame(0, 64, 64), &Knobs::DEFAULT, &mut out);
    assert_eq!(out.status, status::NEED_ROOM);
    assert_eq!(dev.live("image"), 0, "a half set is never kept");
    assert!(!s.failed());
    let mut f = frame(0, 64, 64);
    f.last_try = 1;
    s.record(&dev, &f, &Knobs::DEFAULT, &mut out);
    assert_eq!(out.status, status::FAILED, "no room on the last try is final");
    assert!(s.failed());
    assert_eq!(dev.live("image"), 0);
    s.record(&dev, &frame(1, 64, 64), &Knobs::DEFAULT, &mut out);
    assert_eq!(out.status, status::IDLE, "stood down");
    s.drop_programs(&dev);
    assert!(!s.failed(), "a shader reload lifts the stand-down");
}

#[test]
fn a_refused_half_depth_copy_degrades_to_full_depth_instead_of_standing_down() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = SsaoState::fresh(0);
    let mut out = SsaoOut::default();
    s.record(&dev, &frame(0, 64, 64), &Knobs::DEFAULT, &mut out);
    load(&mut s, &dev, out.need);
    dev.refuse("vk ssao half depth", Refusal::NoRoom);
    s.record(&dev, &frame(0, 64, 64), &Knobs::DEFAULT, &mut out);
    assert_eq!(out.status, status::NEED_ROOM, "room that eviction can make is still asked for");
    assert_eq!(dev.live("image"), 0, "a half set is never kept");
    let mut f = frame(0, 64, 64);
    f.last_try = 1;
    s.record(&dev, &f, &Knobs::DEFAULT, &mut out);
    assert_eq!(out.status, status::RECORDED, "the last try runs without the copy");
    assert!(!s.failed());
    assert_eq!(dev.live("image"), 4, "raw, out and the history pair");
    let got = seen(&take(&out));
    assert!(!got.iter().any(|c| matches!(c, Seen::Dispatch(..))), "no half-depth dispatch");
    assert_eq!(got[4], Seen::Bind(vec![(0, ImageId(900), SamplerId::NULL)], vec![]), "the raw stage reads full depth");
    let v = s.view(0);
    assert_eq!((v.live, v.half), (1, 0), "accumulated to full resolution as with the copy");
    take(&run(&mut s, &dev, &frame(1, 64, 64), &Knobs::DEFAULT));
    assert_eq!(dev.live("image"), 4, "the same extent does not retry the copy every frame");
    dev.s.borrow_mut().refuse.clear();
    take(&run(&mut s, &dev, &frame(2, 96, 64), &Knobs::DEFAULT));
    assert!(!s.half_depth.is_null(), "a resize tries again");
}

#[test]
fn a_refused_program_is_final_only_on_the_last_text() {
    let dev = FakeDevice::new(1);
    let mut s = SsaoState::fresh(0);
    dev.refuse("vk SSAO visibility", Refusal::Driver);
    assert_eq!(s.load_program(&dev, SLOT_VISIBILITY, &[1; 8], &[2; 8], false), Refusal::Driver.code());
    assert_eq!(s.progs[0], Program::Wanted, "an override that failed leaves room for the embedded stage");
    assert!(!s.failed());
    s.load_program(&dev, SLOT_VISIBILITY, &[1; 8], &[2; 8], true);
    assert!(s.failed());
    assert_eq!(dev.live("shader"), 0, "a refused pipeline's modules go too");
    assert_eq!(s.load_program(&dev, 9, &[1; 8], &[], true), status::BAD_SLOT);
    assert_eq!(s.load_program(&dev, SLOT_BLUR, &[], &[], true), Refusal::BadArg.code(), "no text is a refusal");
    assert_eq!(s.progs[1], Program::Refused);
    assert_eq!(s.need(true, true), 1 << SLOT_ACCUMULATE | 1 << SLOT_HALF_DEPTH, "a refused slot is not asked for again");
}

#[test]
fn a_refused_blur_or_accumulator_degrades_instead_of_standing_down() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = SsaoState::fresh(0);
    dev.refuse("vk SSAO blur", Refusal::Driver);
    dev.refuse("vk SSAO accumulate", Refusal::Driver);
    let out = run(&mut s, &dev, &frame(0, 64, 64), &Knobs::DEFAULT);
    assert_eq!(out.status, status::RECORDED);
    assert_eq!(out.binds, 2, "half depth and the raw stage");
    take(&out);
    let v = s.view(0);
    assert_eq!((v.live, v.half, v.visibility), (1, 1, s.out), "unaccumulated half-res: the lit stage upsamples");
}

#[test]
fn programs_drop_keeps_the_targets_and_a_new_device_starts_over() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = SsaoState::fresh(0);
    take(&run(&mut s, &dev, &frame(0, 64, 64), &Knobs::DEFAULT));
    s.drop_programs(&FakeDevice::new(2));
    assert_eq!(dev.live("pipeline"), 4, "another device's reload is not this one's");
    s.drop_programs(&dev);
    assert_eq!(dev.live("pipeline"), 0);
    assert_eq!(dev.live("image"), 5);
    let mut out = SsaoOut::default();
    s.record(&dev, &frame(1, 64, 64), &Knobs::DEFAULT, &mut out);
    assert_eq!((out.status, out.need), (status::NEED_PROGRAMS, ALL));

    let other = FakeDevice::new(2);
    s.record(&other, &frame(1, 64, 64), &Knobs::DEFAULT, &mut out);
    assert_eq!((out.status, out.need), (status::NEED_PROGRAMS, ALL), "a new device holds nothing yet");
    assert_eq!(s.key, 2);
    s.forget(1);
    assert_eq!(s.key, 2, "forgetting another device keeps this one");
    s.forget(2);
    assert_eq!(s.key, 0);
}

#[test]
fn stats_read_as_the_csharp_did_and_start_over() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = SsaoState::fresh(0);
    let mut buf = [0u8; 128];
    let mut text = |s: &mut SsaoState| {
        let mut t = TextOut::new(&mut buf);
        s.stats(4, &mut t);
        let n = t.total();
        alloc::string::String::from(core::str::from_utf8(&buf[..n]).unwrap())
    };
    assert_eq!(text(&mut s), "ao idle");
    take(&run(&mut s, &dev, &frame(0, 64, 64), &Knobs::DEFAULT));
    take(&run(&mut s, &dev, &frame(1, 64, 64), &Knobs::DEFAULT));
    assert_eq!(text(&mut s), "ao 0.50 runs/frame at 32x32 (half of 64x64) (0.50 accumulated)");
    assert_eq!(text(&mut s), "ao idle");
}
