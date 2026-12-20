//! The fog pass against a fake device: what it asks for, what it makes, keeps and lets go, what it records, and
//! how its history and clocks move.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

/// Looking down -z from the origin, the identity for both matrices.
fn frame() -> FogFrame {
    FogFrame {
        view: IDENTITY,
        vp_clean: IDENTITY,
        far: 200.0,
        fog_color: [0.5, 0.5, 0.5],
        fog_start: 10.0,
        fog_end: 60.0,
        intensity: 1.0,
        storm_tint: [1.0; 3],
        sun_scale: 1.0,
        sun_dim: 1.0,
        vw: 640,
        vh: 360,
        w: 160,
        h: 90,
        d: 64,
        tick_freq: 1000,
        runs: 1,
        enabled: 1,
        main: 1,
        lighting_on: 1,
        fog_on: 1,
        ..FogFrame::default()
    }
}

fn load(s: &mut FogState, dev: &FakeDevice, need: u8) {
    for slot in 0..SLOTS as u8 {
        if need & (1 << slot) != 0 {
            assert_eq!(s.load_program(dev, slot, &[1; 8], &[], true), 0);
        }
    }
}

/// One frame through begin (loading what it asks for) and record; the encoded words when it recorded.
fn run(s: &mut FogState, dev: &FakeDevice, f: &FogFrame, k: &Knobs) -> (FogBegin, Option<Vec<u64>>) {
    let mut b = FogBegin::default();
    s.begin(dev, f, k, &mut b);
    if b.status == status::NEED_PROGRAMS {
        load(s, dev, b.need);
        s.begin(dev, f, k, &mut b);
    }
    if b.status != status::READY {
        return (b, None);
    }
    let mut o = FogOut::default();
    s.record(&Bindings::default(), &Bindings::default(), &mut o);
    assert_eq!((o.status, o.binds), (status::RECORDED, 2));
    let mut w = vec![0u64; o.bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    (b, Some(w))
}

#[derive(Debug, PartialEq)]
enum Seen {
    Pipe(PipelineId),
    Bind,
    Dispatch(i32, i32, i32),
    Read(ImageId),
}

use cx_vk::types::PipelineId;

fn seen(words: &[u64]) -> Vec<Seen> {
    let mut r = Reader::new(bytemuck::cast_slice(words)).unwrap();
    let mut out = Vec::new();
    while let Some(c) = r.next().unwrap() {
        out.push(match c {
            Cmd::SetPipeline(p) => Seen::Pipe(p),
            Cmd::BindSet { .. } => Seen::Bind,
            Cmd::Dispatch(d) => Seen::Dispatch(d.x, d.y, d.z),
            Cmd::ReadImages { images, .. } => Seen::Read(images[0]),
            other => panic!("unexpected {other:?}"),
        });
    }
    out
}

#[test]
fn the_ffi_structs_keep_their_sizes() {
    assert_eq!(
        (size_of::<FogFrame>(), size_of::<FogTerms>(), size_of::<FogBegin>(), size_of::<FogView>()),
        (312, 360, 376, 160)
    );
}

#[test]
fn asks_for_both_stages_before_making_anything() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    let mut b = FogBegin::default();
    s.begin(&dev, &frame(), &Knobs::DEFAULT, &mut b);
    assert_eq!((b.status, b.need), (status::NEED_PROGRAMS, 0b11));
    assert_eq!(dev.live("image"), 0);
}

#[test]
fn records_the_light_stage_then_the_integral_over_the_grid() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    let (b, w) = run(&mut s, &dev, &frame(), &Knobs::DEFAULT);
    let lp = s.progs[SLOT_LIGHT as usize].id().unwrap();
    let sp = s.progs[SLOT_SUM as usize].id().unwrap();
    assert_eq!(
        seen(&w.unwrap()),
        vec![
            Seen::Read(b.prev),
            Seen::Pipe(lp),
            Seen::Bind,
            Seen::Dispatch(20, 12, 64),
            Seen::Pipe(sp),
            Seen::Bind,
            Seen::Dispatch(20, 12, 1),
            Seen::Read(b.total),
        ]
    );
    assert_eq!(dev.live("image"), 4);
    let v = s.view();
    assert_eq!((v.built, v.total, v.d, v.history), (1, b.total, 64, 1));
    assert_eq!(v.vp, IDENTITY);
    assert_eq!(v.inv_log, 1.0 / b.terms.log_z);
}

#[test]
fn the_pairs_take_turns_and_the_history_is_last_frames_medium() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    let (b1, _) = run(&mut s, &dev, &frame(), &Knobs::DEFAULT);
    let (b2, _) = run(&mut s, &dev, &frame(), &Knobs::DEFAULT);
    assert_eq!(b2.prev, b1.cur);
    assert_ne!(b2.total, b1.total);
    // the first build has nothing to blend; the second blends the first
    assert_eq!(b1.terms.prev_z[3], 0.0);
    assert_ne!(b2.terms.prev_z[3], 0.0);
    assert_eq!(b2.terms.prev_vp, IDENTITY);
}

#[test]
fn a_new_grid_starts_over_and_retires_the_bound_sum_a_frame_later() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    let (b1, _) = run(&mut s, &dev, &frame(), &Knobs::DEFAULT);
    let mut f = frame();
    f.d = 32;
    let (b2, _) = run(&mut s, &dev, &f, &Knobs::DEFAULT);
    assert_eq!(b2.terms.prev_z[3], 0.0, "a new grid has no history");
    assert_eq!(dev.live("image"), 5, "the old sum lives until the next begin");
    assert!(dev.s.borrow().live.iter().any(|o| o.1 == b1.total.0));
    run(&mut s, &dev, &f, &Knobs::DEFAULT);
    assert_eq!(dev.live("image"), 4);
}

#[test]
fn going_idle_lets_the_volumes_go() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    run(&mut s, &dev, &frame(), &Knobs::DEFAULT);
    let f = FogFrame { runs: 0, ..frame() };
    let (b, _) = run(&mut s, &dev, &f, &Knobs::DEFAULT);
    assert_eq!(b.status, status::IDLE);
    assert_eq!(dev.live("image"), 1, "the sum last bound waits a frame");
    assert_eq!(s.view().built, 0);
    run(&mut s, &dev, &f, &Knobs::DEFAULT);
    assert_eq!(dev.live("image"), 0);
}

#[test]
fn a_refused_grid_is_asked_once_and_the_room_short_one_again() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    dev.refuse("vk vfog sum a", Refusal::NoRoom);
    let (b, _) = run(&mut s, &dev, &frame(), &Knobs::DEFAULT);
    assert_eq!(b.status, status::NEED_ROOM);
    assert_eq!(dev.live("image"), 0, "a half set is never kept");
    let f = FogFrame { last_try: 1, ..frame() };
    let (b, _) = run(&mut s, &dev, &f, &Knobs::DEFAULT);
    assert_eq!(b.status, status::FAILED);
    dev.s.borrow_mut().refuse.clear();
    let (b, _) = run(&mut s, &dev, &frame(), &Knobs::DEFAULT);
    assert_eq!((b.status, dev.live("image")), (status::FAILED, 0), "the same grid is not asked again");
    let f = FogFrame { d: 32, ..frame() };
    let (b, _) = run(&mut s, &dev, &f, &Knobs::DEFAULT);
    assert_eq!(b.status, status::READY);
}

#[test]
fn a_stage_refused_as_the_last_text_stands_the_fog_down_until_a_reload() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    assert_ne!(s.load_program(&dev, SLOT_LIGHT, &[], &[], false), 0);
    assert_eq!(s.progs[0], Program::Wanted, "an override that fails leaves the embedded stage to try");
    assert_ne!(s.load_program(&dev, SLOT_LIGHT, &[], &[], true), 0);
    let mut b = FogBegin::default();
    s.begin(&dev, &frame(), &Knobs::DEFAULT, &mut b);
    assert_eq!(b.status, status::FAILED);
    s.drop_programs(&dev);
    s.begin(&dev, &frame(), &Knobs::DEFAULT, &mut b);
    assert_eq!((b.status, b.need), (status::NEED_PROGRAMS, 0b11));
    assert_eq!(s.load_program(&dev, 7, &[1; 8], &[], true), status::BAD_SLOT);
}

#[test]
fn a_volume_that_moved_back_drops_the_history() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    run(&mut s, &dev, &frame(), &Knobs::DEFAULT);
    dev.s.borrow_mut().moved = true;
    let (b, _) = run(&mut s, &dev, &frame(), &Knobs::DEFAULT);
    assert_eq!(b.terms.prev_z[3], 0.0);
    let mut seen = 0;
    s.set_history(true);
    dev.s.borrow_mut().moved = true;
    assert!(s.follow_ids(&dev, &mut seen, &[ImageId(1); 4]));
    assert_eq!((seen, s.view().history), (1, 0));
}

#[test]
fn a_capture_or_a_flat_viewport_builds_nothing_and_drops_the_history() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    run(&mut s, &dev, &frame(), &Knobs::DEFAULT);
    for f in [FogFrame { main: 0, ..frame() }, FogFrame { vw: 0, ..frame() }] {
        let (b, _) = run(&mut s, &dev, &f, &Knobs::DEFAULT);
        assert_eq!(b.status, status::IDLE);
        assert_eq!((s.view().built, s.view().history), (0, 0));
    }
}

#[test]
fn a_capture_before_any_main_frame_makes_no_volume() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    load(&mut s, &dev, 3);
    let (b, _) = run(&mut s, &dev, &FogFrame { main: 0, ..frame() }, &Knobs::DEFAULT);
    assert_eq!((b.status, dev.live("image")), (status::IDLE, 0));
}

#[test]
fn prepare_alone_gives_a_frames_terms_without_a_device() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut s = FogState::fresh(0);
    let (mut a, mut b) = (FogTerms::default(), FogTerms::default());
    assert!(s.prepare(&frame(), &Knobs::DEFAULT, &mut a));
    assert!(s.prepare(&frame(), &Knobs::DEFAULT, &mut b));
    assert_eq!((a.w, a.h, a.d, a.height, a.noise, a.phase), (b.w, b.h, b.d, b.height, b.noise, b.phase));
    assert!(!s.prepare(&FogFrame { main: 0, ..frame() }, &Knobs::DEFAULT, &mut a));
}

#[test]
fn the_bank_follows_the_ceiling_under_the_areas_fog_and_the_aerial_passes_through() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    let k = Knobs { top: 20.0, aerial: 0.25, ..Knobs::DEFAULT };
    let bank = |on: bool, end: f32| {
        let b = fog_bank_for(20.0, on, end);
        [b.floor, b.scale, b.height, b.top]
    };
    let (b, _) = run(&mut s, &dev, &FogFrame { fog_end: 400.0, ..frame() }, &k);
    assert_eq!((b.terms.bank, b.terms.aerial), (bank(true, 400.0), 0.25));
    assert_eq!(b.terms.bank[3], 20.0);
    assert_eq!(s.view().bank, b.terms.bank, "the status line reads the last build's bank");
    // the veil and an area without fog leave the bank unstretched
    let (b, _) = run(&mut s, &dev, &FogFrame { enabled: 0, fog_end: 400.0, ..frame() }, &k);
    assert_eq!(b.terms.bank, bank(false, 400.0));
    let (b, _) = run(&mut s, &dev, &FogFrame { fog_on: 0, fog_end: 400.0, ..frame() }, &k);
    assert_eq!(b.terms.bank, bank(false, 400.0));
}

#[test]
fn the_veil_carries_rain_alone_and_crossing_forms_drops_the_history() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    run(&mut s, &dev, &frame(), &Knobs::DEFAULT);
    let f = FogFrame { enabled: 0, rain: 3.0, ..frame() };
    let (b, _) = run(&mut s, &dev, &f, &Knobs::DEFAULT);
    let t = b.terms;
    assert_eq!((t.veil, t.rain, t.medium[0], t.medium[1], t.local[0]), (1, 1.0, 0.0, 0.0, 0.0));
    assert_eq!(t.prev_z[3], 0.0);
    assert_eq!(s.view().veil, 1);
}

#[test]
fn the_clocks_ease_the_day_and_never_leap_a_hitch() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    let f = FogFrame { night: 1, now_ticks: 1000, ..frame() };
    run(&mut s, &dev, &f, &Knobs::DEFAULT);
    assert_eq!(s.view().day, 1.0, "the first frame has no step");
    let f = FogFrame { night: 1, now_ticks: 60_000, ..frame() };
    let (b, _) = run(&mut s, &dev, &f, &Knobs::DEFAULT);
    assert!((s.view().day - (1.0 - MAX_STEP / DAY_EASE)).abs() < 1e-6, "a minute's hitch steps 0.1 s");
    let k = Knobs::DEFAULT;
    assert!((b.terms.drift[0] - 0.8 * k.wind * MAX_STEP).abs() < 1e-6, "calm air drifts the default heading");
    assert_eq!(step_seconds(5, 4, 1000), 0.0, "time does not run backwards");
}

#[test]
fn a_flash_drops_the_histories_weight_and_the_window_closes_after() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    let k = Knobs::DEFAULT;
    let mut ticks = 1000;
    let mut go = |s: &mut FogState, flash: f32| {
        ticks += 100;
        run(s, &dev, &FogFrame { flash_now: flash, now_ticks: ticks, ..frame() }, &k).0.terms.prev_z[2]
    };
    assert_eq!(go(&mut s, 0.0), k.temporal);
    assert!((go(&mut s, 1.0) - k.temporal * 0.12).abs() < 1e-6);
    let mut w = 0.0;
    for _ in 0..10 {
        w = go(&mut s, 0.0);
    }
    assert_eq!(w, k.temporal);
}

#[test]
fn a_new_device_starts_over_but_the_clocks_carry_on() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    run(&mut s, &dev, &FogFrame { now_ticks: 1000, ..frame() }, &Knobs::DEFAULT);
    run(&mut s, &dev, &FogFrame { now_ticks: 1050, ..frame() }, &Knobs::DEFAULT);
    let drift = s.session.drift;
    s.forget(1);
    assert_eq!((s.view().built, s.frame, s.key), (0, 0, 0));
    assert_eq!(s.session.drift, drift);
    let dev2 = FakeDevice::new(2);
    let (b, _) = run(&mut s, &dev2, &frame(), &Knobs::DEFAULT);
    assert_eq!((b.status, dev2.live("image")), (status::READY, 4));
}

#[test]
fn a_fixture_stands_in_until_the_next_begin_and_the_epoch_moves() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FogState::fresh(0);
    let e0 = s.view().epoch;
    s.fixture(ImageId(77), 16);
    let v = s.view();
    assert_eq!((v.total, v.built, v.d, v.inv_log, v.near_z), (ImageId(77), 1, 16, 1.0, FOG_NEAR));
    assert_ne!(v.epoch, e0);
    s.fixture(ImageId::NULL, 0);
    assert_eq!((s.view().built, s.view().total), (0, ImageId::NULL));
    s.fixture(ImageId(77), 16);
    run(&mut s, &dev, &FogFrame { runs: 0, ..frame() }, &Knobs::DEFAULT);
    assert_eq!(s.view().total, ImageId::NULL);
    assert_eq!(dev.live("image"), 0, "a fixture's sum is the golden's to destroy");
}

#[test]
fn the_period_clause_names_the_grid_and_the_veil() {
    let mut s = FogState::fresh(0);
    let mut b = [0u8; 96];
    let mut t = TextOut::new(&mut b);
    s.stats(100, false, (160, 90, 64), &mut t);
    assert_eq!(t.total(), 0);
    s.session.runs = 3;
    let mut t = TextOut::new(&mut b);
    s.stats(100, false, (160, 90, 64), &mut t);
    let n = t.total();
    assert_eq!(&b[..n], b"vfog 160x90x64 (3 builds in 100 frames, rain veil only)");
    assert_eq!(s.session.runs, 0);
}
