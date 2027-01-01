//! The surface stages against a fake device: what they ask for, how a frame's copy and dispatches record, how the
//! ripple tile is paced, and how a refusal, a reload and a new device are answered.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::ImageRegion;

use super::*;
use crate::TEST_SERIAL;
use crate::fake::FakeDevice;

#[derive(Debug, PartialEq, Clone)]
enum Seen {
    Copy(u32, u32, i32, i32),
    Pipe(u32),
    Bind,
    Dispatch(i32, i32, i32),
    Read(Vec<u32>),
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
            Cmd::CopyImage(c) => Seen::Copy(c.src.0, c.dst.0, c.from.z, c.w),
            Cmd::SetPipeline(p) => Seen::Pipe(p.0),
            Cmd::BindSet { .. } => Seen::Bind,
            Cmd::Dispatch(d) => Seen::Dispatch(d.x, d.y, d.z),
            Cmd::ReadImages { images, .. } => Seen::Read(images.iter().map(|i| i.0).collect()),
            Cmd::End => break,
            other => panic!("unexpected {other:?}"),
        });
    }
    v
}

fn ready(s: &mut SurfaceState, dev: &FakeDevice) {
    let mut b = SurfaceBegin::default();
    s.begin(dev, &mut b);
    assert_eq!((b.status, b.need), (status::NEED_PROGRAMS, 0xFF));
    for slot in 0..SLOTS {
        assert_eq!(s.load_program(dev, slot, &[1; 8], &[], true), 0);
    }
    s.begin(dev, &mut b);
    assert_eq!((b.status, b.need), (status::READY, 0));
}

fn step(slot: u8, w: i32, target: u32) -> Step<'static> {
    Step { slot, w, h: w, target: ImageId(target), ..Step::EMPTY }
}

fn record(s: &mut SurfaceState, copy: Option<&CopyImageCmd>, steps: &[Step<'_>]) -> (SurfaceOut, Vec<Seen>) {
    let mut o = SurfaceOut::default();
    s.record(copy, steps, &mut o);
    let c = seen(o.bytes);
    (o, c)
}

#[test]
fn the_snow_field_copies_its_layer_then_runs_three_dispatches_on_two_stages() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = SurfaceState::fresh(0);
    ready(&mut s, &dev);
    assert_eq!(dev.live("pipeline"), 8);
    let (dn, bl) = (s.pipe(SLOT_SNOW_DOWN).unwrap().0, s.pipe(SLOT_SNOW_BLUR).unwrap().0);
    let copy = CopyImageCmd {
        src: ImageId(9),
        from: ImageRegion { z: 1, ..ImageRegion::default() },
        dst: ImageId(10),
        w: 64,
        h: 64,
        d: 1,
        ..CopyImageCmd::default()
    };
    let steps = [step(SLOT_SNOW_DOWN, 64, 12), step(SLOT_SNOW_BLUR, 64, 11), step(SLOT_SNOW_BLUR, 64, 12)];
    let (o, c) = record(&mut s, Some(&copy), &steps);
    assert_eq!((o.status, o.binds), (status::RECORDED, 3));
    assert_eq!(
        c,
        [
            Seen::Copy(9, 10, 1, 64),
            Seen::Read(vec![9, 10]),
            Seen::Pipe(dn),
            Seen::Bind,
            Seen::Dispatch(8, 8, 1),
            Seen::Read(vec![12]),
            Seen::Pipe(bl),
            Seen::Bind,
            Seen::Dispatch(8, 8, 1),
            Seen::Read(vec![11]),
            Seen::Bind,
            Seen::Dispatch(8, 8, 1),
            Seen::Read(vec![12]),
        ],
        "the blur's second pass keeps its pipeline bound"
    );
}

#[test]
fn a_map_not_a_multiple_of_the_group_takes_a_partial_group_and_nothing_records_nothing() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = SurfaceState::fresh(0);
    ready(&mut s, &dev);
    let (_, c) = record(&mut s, None, &[Step { h: 3, ..step(SLOT_SCATTER, 17, 5) }]);
    assert_eq!(c[2], Seen::Dispatch(3, 1, 1));
    assert_eq!(record(&mut s, None, &[]).0.status, status::IDLE);
}

#[test]
fn a_bad_slot_too_many_steps_or_a_missing_stage_records_nothing() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = SurfaceState::fresh(0);
    assert_eq!(record(&mut s, None, &[step(SLOT_NOISE, 1024, 3)]).0.status, status::FAILED, "not loaded");
    ready(&mut s, &dev);
    assert_eq!(record(&mut s, None, &[step(SLOTS, 8, 3)]).0.status, status::FAILED);
    let many = [step(SLOT_NOISE, 8, 3); MAX_STEPS as usize + 1];
    assert_eq!(record(&mut s, None, &many).0.status, status::FAILED);
    assert_eq!(record(&mut s, None, &many[1..]).0.status, status::RECORDED);
}

#[test]
fn the_ripple_tile_is_due_at_once_then_paced_until_a_reset() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = SurfaceState::fresh(0);
    ready(&mut s, &dev);
    assert!(s.ripple_due(1000, 1000), "no tile stands");
    assert!(s.ripple_due(1010, 1000), "still none recorded");
    record(&mut s, None, &[step(SLOT_RIPPLE, 512, 4)]);
    assert!(!s.ripple_due(1020, 1000), "10 ms gathered");
    assert!(!s.ripple_due(1030, 1000), "20 ms");
    assert!(s.ripple_due(1045, 1000), "35 ms");
    assert!(!s.ripple_due(1050, 1000));
    s.ripple_reset();
    assert!(s.ripple_due(1055, 1000), "a reset tile is owed at once");
}

#[test]
fn a_refused_last_text_stands_every_stage_down_until_a_reload() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = SurfaceState::fresh(0);
    assert_eq!(s.load_program(&dev, SLOT_SCATTER, &[1; 8], &[], true), 0);
    assert_ne!(s.load_program(&dev, SLOT_NOISE, &[], &[], false), 0);
    let mut b = SurfaceBegin::default();
    s.begin(&dev, &mut b);
    assert_eq!((b.status, b.need), (status::NEED_PROGRAMS, 0xFE), "the embedded stage is still to try");
    dev.refuse("vk weather ripple tile", Refusal::BadArg);
    assert_ne!(s.load_program(&dev, SLOT_RIPPLE, &[1; 8], &[], true), 0);
    s.begin(&dev, &mut b);
    assert_eq!(b.status, status::FAILED);
    assert_eq!(dev.live("pipeline"), 0, "the stages that stood are let go");
    assert_eq!(record(&mut s, None, &[step(SLOT_SCATTER, 8, 1)]).0.status, status::FAILED);
    s.drop_programs(&dev);
    s.begin(&dev, &mut b);
    assert_eq!((b.status, b.need), (status::NEED_PROGRAMS, 0xFF), "a reload lifts the stand-down");
    assert_eq!(s.load_program(&dev, SLOTS, &[1; 8], &[], true), status::BAD_SLOT);
}

#[test]
fn a_new_device_starts_over_and_a_forgotten_one_is_let_go() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (a, b) = (FakeDevice::new(1), FakeDevice::new(2));
    let mut s = SurfaceState::fresh(0);
    ready(&mut s, &a);
    let mut o = SurfaceBegin::default();
    s.begin(&b, &mut o);
    assert_eq!((o.status, o.need), (status::NEED_PROGRAMS, 0xFF), "the stages are the old device's");
    assert_eq!(a.live("pipeline"), 8, "nothing of the old device is destroyed through the new one");
    s.drop_programs(&a);
    assert_eq!(a.live("pipeline"), 8, "another device's reload leaves this one");
    s.forget(1);
    assert_eq!(s.key, 2);
    s.forget(2);
    assert_eq!(s.key, 0);
}
