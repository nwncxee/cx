//! The precipitation cull against a fake device: what it asks for, makes, resets, dispatches and copies back, and how
//! it answers a refusal, a sample and a new device.

use alloc::vec;
use alloc::vec::Vec;

use cx_core::alloy::pass::weather::DRIP_BASE;
use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::TEST_SERIAL;
use crate::fake::FakeDevice;

#[derive(Debug, PartialEq, Clone)]
enum Seen {
    Update(u32, Vec<u32>),
    Pipe(u32),
    Bind,
    Dispatch(i32, i32, i32),
    Copy(u32, u32, i64),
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
        v.push(match c {
            Cmd::UpdateBuffer { head, bytes } => Seen::Update(head.buffer.0, bytes.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()),
            Cmd::SetPipeline(p) => Seen::Pipe(p.0),
            Cmd::BindSet { .. } => Seen::Bind,
            Cmd::Dispatch(d) => Seen::Dispatch(d.x, d.y, d.z),
            Cmd::CopyBuffer(c) => Seen::Copy(c.src.0, c.dst.0, c.bytes),
            Cmd::End => break,
            other => panic!("unexpected {other:?}"),
        });
    }
    v
}

const NO_BINDS: Bindings<'static> = Bindings { uniforms: &[], storage: &[], sampled: &[], storage_images: &[] };

/// Begins, loading the stage when asked.
fn ready(s: &mut WeatherState, dev: &FakeDevice) -> WeatherBegin {
    let mut b = WeatherBegin::default();
    s.begin(dev, true, &mut b);
    if b.status == status::NEED_PROGRAMS {
        assert_eq!(b.need, 1 << SLOT_CULL);
        assert_eq!(s.load_program(dev, SLOT_CULL, &[1; 8], &[], true), 0);
        s.begin(dev, true, &mut b);
    }
    b
}

fn record(s: &mut WeatherState, count: i32, drips: i32) -> (WeatherOut, Vec<Seen>) {
    let mut o = WeatherOut::default();
    s.record(&NO_BINDS, &NO_BINDS, count, drips, &mut o);
    let c = seen(o.bytes);
    (o, c)
}

#[test]
fn a_cull_resets_both_commands_then_walks_the_fall_and_the_drips() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = WeatherState::fresh(0);
    let b = ready(&mut s, &dev);
    assert_eq!(b.status, status::READY);
    assert!(!b.drops.is_null() && !b.cmd.is_null() && !b.cmd_read.is_null());
    assert_eq!(dev.live("buffer"), 3);
    let pipe = s.cull.id().unwrap().0;
    let (o, c) = record(&mut s, 150_000, 65);
    assert_eq!(o.status, status::RECORDED);
    assert_eq!((o.binds, o.sample), (2, 0));
    assert_eq!(
        c,
        [
            Seen::Update(b.cmd.0, vec![4, 0, 0, 0, 4, 0, 0, DRIP_BASE, 0, 0]),
            Seen::Pipe(pipe),
            Seen::Bind,
            Seen::Dispatch(2344, 1, 1),
            Seen::Bind,
            Seen::Dispatch(2, 1, 1),
        ]
    );
    // the drips alone: the fall's command is still reset, its dispatch skipped
    let (o, c) = record(&mut s, 0, 64);
    assert_eq!(o.binds, 1);
    assert_eq!(&c[2..], [Seen::Bind, Seen::Dispatch(1, 1, 1)]);
    let (o, _) = record(&mut s, 0, 0);
    assert_eq!(o.status, status::IDLE, "nothing to walk records nothing");
}

#[test]
fn every_thirtieth_cull_copies_its_commands_back_and_one_sample_flies_at_a_time() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = WeatherState::fresh(0);
    let b = ready(&mut s, &dev);
    for _ in 0..29 {
        assert_eq!(record(&mut s, 10, 0).0.sample, 0);
    }
    let (o, c) = record(&mut s, 10, 0);
    assert_eq!(o.sample, 30);
    assert_eq!(c.last(), Some(&Seen::Copy(b.cmd.0, b.cmd_read.0, 40)));
    for _ in 0..30 {
        assert_eq!(record(&mut s, 10, 0).0.sample, 0, "the copy at 30 has not landed");
    }
    assert_eq!(s.kept(), (0, 0));
    let mut w = [0u32; 10];
    w[1] = 7;
    s.sampled(30, Some(&w));
    assert_eq!(s.kept(), (7, 10));
    s.sampled(30, Some(&[9; 10]));
    assert_eq!(s.kept(), (7, 10), "a landed generation is not taken twice");
    for _ in 0..29 {
        record(&mut s, 10, 0);
    }
    assert_eq!(record(&mut s, 12, 0).0.sample, 90);
    s.sampled(90, None);
    assert_eq!(s.kept(), (7, 10), "a list that did not run leaves the last figure");
    s.quiet();
    assert_eq!(s.kept().1, 0, "nothing falling says no figure");
}

#[test]
fn the_cap_is_said_once_a_sample_wanted_past_it() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = WeatherState::fresh(0);
    ready(&mut s, &dev);
    for _ in 0..30 {
        record(&mut s, 10, 0);
    }
    let mut w = [0u32; 10];
    w[9] = REC_CAP + 1;
    s.sampled(30, Some(&w));
    assert!(s.cap_logged);
}

#[test]
fn the_fall_steps_only_between_two_culls() {
    let mut s = WeatherState::fresh(0);
    assert_eq!(s.step(3.0, 100.0, true), 0.0, "the first cull has no last");
    assert_eq!(s.step(3.5, 100.0, true), 0.5);
    assert_eq!(s.step(4.0, 100.0, false), 0.0);
    assert_eq!(s.step(4.5, 100.0, true), 0.0, "a frame after none");
    s.quiet();
    assert_eq!(s.step(5.0, 100.0, true), 0.0, "a quiet frame between");
}

#[test]
fn room_keeps_what_was_made_and_a_refusal_stands_down_until_a_reload() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = WeatherState::fresh(0);
    assert_eq!(s.load_program(&dev, SLOT_CULL, &[1; 8], &[], true), 0);
    dev.refuse("vk weather commands", Refusal::NoRoom);
    let mut b = WeatherBegin::default();
    s.begin(&dev, false, &mut b);
    assert_eq!(b.status, status::NEED_ROOM);
    assert_eq!(dev.live("buffer"), 1, "the records are kept for the next try");
    s.begin(&dev, true, &mut b);
    assert_eq!(b.status, status::FAILED, "the last try refused");
    assert_eq!(dev.live("buffer"), 0, "a half set is never kept");
    assert_eq!(record(&mut s, 10, 0).0.status, status::FAILED);
    s.drop_programs(&dev);
    s.begin(&dev, true, &mut b);
    assert_eq!(b.status, status::NEED_PROGRAMS, "a reload lifts the stand-down");
    assert_eq!(s.load_program(&dev, 9, &[1; 8], &[], true), status::BAD_SLOT);
}

#[test]
fn a_refused_stage_stands_down_only_on_its_last_text() {
    let dev = FakeDevice::new(1);
    let mut s = WeatherState::fresh(0);
    assert_ne!(s.load_program(&dev, SLOT_CULL, &[], &[], false), 0);
    let mut b = WeatherBegin::default();
    s.begin(&dev, true, &mut b);
    assert_eq!(b.status, status::NEED_PROGRAMS, "the embedded stage is still to try");
    assert_ne!(s.load_program(&dev, SLOT_CULL, &[], &[], true), 0);
    s.begin(&dev, true, &mut b);
    assert_eq!(b.status, status::FAILED);
}

#[test]
fn a_new_device_starts_over_and_a_forgotten_one_is_let_go() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (a, b) = (FakeDevice::new(1), FakeDevice::new(2));
    let mut s = WeatherState::fresh(0);
    ready(&mut s, &a);
    for _ in 0..30 {
        record(&mut s, 10, 0);
    }
    let mut o = WeatherBegin::default();
    s.begin(&b, true, &mut o);
    assert_eq!(o.status, status::NEED_PROGRAMS, "the stage is the old device's");
    assert_eq!(a.live("buffer"), 3, "nothing of the old device is destroyed through the new one");
    s.sampled(30, Some(&[0; 10]));
    assert_eq!(s.kept(), (0, 0), "the old device's sample is stale");
    s.forget(1);
    assert_eq!(s.key, 2, "another device's forget leaves this one");
    s.forget(2);
    assert_eq!(s.key, 0);
}
