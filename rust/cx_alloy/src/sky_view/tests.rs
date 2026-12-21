//! The sky bake against a fake device: what it asks for, what it makes and keeps, and what it records.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

/// The shipped `cx_skybake`'s layout: three loose members in std140 order, the depth and the map.
fn shipped() -> SkyLayout {
    SkyLayout {
        block_bytes: 32,
        at_size: 0,
        at_z: 8,
        at_fit: 16,
        loose_slot: 5,
        sampled_n: 1,
        sampled_slots: [3, 0],
        storage_n: 1,
        storage_slot: 0,
        ..SkyLayout::default()
    }
}

fn frame() -> SkyFrame {
    SkyFrame {
        depth: ImageId(900),
        zero_ubo: BufferId(800),
        z_at0: 40.0,
        z_per_depth: -80.0,
        uv_per_metre: 0.003,
        range_m: 16.0,
        ..SkyFrame::default()
    }
}

fn run(s: &mut SkyViewState, dev: &FakeDevice, f: &SkyFrame) -> SkyOut {
    let mut out = SkyOut::default();
    s.record(dev, f, &mut out);
    if out.status == status::NEED_PROGRAMS {
        assert_eq!(out.need, 1 << SLOT_BAKE);
        s.load_program(dev, &[1; 8], &shipped(), true);
        s.record(dev, f, &mut out);
    }
    out
}

fn take(out: &SkyOut) -> Vec<u64> {
    let mut w = vec![0u64; out.bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    w
}

#[test]
fn records_the_block_the_bind_the_dispatch_and_the_hand_over() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = SkyViewState::fresh(0);
    assert!(s.map().is_null());
    let out = run(&mut s, &dev, &frame());
    assert_eq!((out.status, out.binds), (status::RECORDED, 1));
    let (map, ubo) = (s.map, s.ubo);
    assert_eq!(s.map(), map, "valid once the bake recorded");
    let words = take(&out);
    let mut r = Reader::new(bytemuck::cast_slice(&words)).unwrap();
    match r.next().unwrap() {
        Some(Cmd::UpdateBuffer { head, bytes }) => {
            assert_eq!((head.buffer, bytes.len()), (ubo, 32));
            let i = |at: usize| i32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap());
            let f = |at: usize| f32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap());
            assert_eq!((i(0), i(4)), (1024, 1024));
            assert_eq!((f(8), f(12), f(16), f(20)), (40.0, -80.0, 0.003, 16.0));
        }
        other => panic!("the block goes first, got {other:?}"),
    }
    assert!(matches!(r.next().unwrap(), Some(Cmd::SetPipeline(p)) if Some(p) == s.prog.id()));
    match r.next().unwrap() {
        Some(Cmd::BindSet { uniforms, sampled, storage_images, .. }) => {
            assert_eq!(uniforms.len(), 1);
            assert_eq!((uniforms[0].slot, uniforms[0].buffer, uniforms[0].bytes), (5, ubo, 32));
            assert_eq!(sampled.len(), 1);
            assert_eq!((sampled[0].slot, sampled[0].image), (3, ImageId(900)));
            assert_eq!(storage_images.len(), 1);
            assert_eq!((storage_images[0].slot, storage_images[0].image), (0, map));
        }
        other => panic!("then the set, got {other:?}"),
    }
    assert!(matches!(r.next().unwrap(), Some(Cmd::Dispatch(d)) if (d.x, d.y, d.z) == (128, 128, 1)));
    assert!(matches!(r.next().unwrap(), Some(Cmd::ReadImages { images, .. }) if images == [map]));
    assert!(r.next().unwrap().is_none());
    let img = dev.s.borrow().images.iter().find(|i| i.0 == "vk sky map").map(|i| i.1).unwrap();
    assert_eq!((img.w, img.h, img.fmt), (1024, 1024, Format::Rg16F as u8));
}

#[test]
fn other_blocks_take_the_zero_buffer() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = SkyViewState::fresh(0);
    let mut l = shipped();
    l.zero_n = 2;
    l.zero_slots = [7, 9, 0, 0];
    let mut out = SkyOut::default();
    s.record(&dev, &frame(), &mut out);
    assert_eq!(s.load_program(&dev, &[1; 8], &l, true), 0);
    s.record(&dev, &frame(), &mut out);
    let words = take(&out);
    let mut r = Reader::new(bytemuck::cast_slice(&words)).unwrap();
    while let Some(c) = r.next().unwrap() {
        if let Cmd::BindSet { uniforms, .. } = c {
            let got: Vec<_> = uniforms.iter().map(|u| (u.slot, u.buffer)).collect();
            assert_eq!(got, [(5, s.ubo), (7, BufferId(800)), (9, BufferId(800))]);
            return;
        }
    }
    panic!("no set bound");
}

#[test]
fn idle_without_a_depth_view_and_invalid_once_asked_again() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = SkyViewState::fresh(0);
    let out = run(&mut s, &dev, &frame());
    take(&out);
    assert!(!s.map().is_null());
    let mut out = SkyOut::default();
    s.record(&dev, &SkyFrame { depth: ImageId::NULL, ..frame() }, &mut out);
    assert_eq!(out.status, status::IDLE);
    assert!(s.map().is_null(), "a bake that does not land leaves no map, as the C# bake's");
}

#[test]
fn a_layout_it_cannot_fill_is_refused() {
    let dev = FakeDevice::new(1);
    let mut s = SkyViewState::fresh(0);
    for bad in [
        SkyLayout { block_bytes: 300, ..shipped() },
        SkyLayout { at_fit: 28, ..shipped() },
        SkyLayout { zero_n: 5, ..shipped() },
        SkyLayout { block_bytes: 0, ..shipped() },
    ] {
        assert!(!bad.usable());
        assert_eq!(s.load_program(&dev, &[1; 8], &bad, false), Refusal::BadArg.code());
        assert_eq!(s.prog, Program::Wanted, "not the last text: the embedded stage may still load");
    }
    assert!(SkyLayout { at_size: -1, ..shipped() }.usable(), "an undeclared member is skipped");
    assert_eq!(s.load_program(&dev, &[1; 8], &SkyLayout { block_bytes: 300, ..shipped() }, true), Refusal::BadArg.code());
    assert!(s.failed());
    assert_eq!(dev.live("pipeline"), 0);
}

#[test]
fn a_refused_program_stands_down_until_a_reload() {
    let dev = FakeDevice::new(1);
    dev.refuse(LABEL, Refusal::Driver);
    let mut s = SkyViewState::fresh(0);
    let out = run(&mut s, &dev, &frame());
    assert_eq!(out.status, status::FAILED);
    assert!(s.failed());
    let mut out = SkyOut::default();
    s.record(&dev, &frame(), &mut out);
    assert_eq!(out.status, status::FAILED, "said once, not asked again");
    s.drop_programs(&dev);
    s.record(&dev, &frame(), &mut out);
    assert_eq!(out.status, status::NEED_PROGRAMS, "a reload tries again");
}

#[test]
fn a_full_heap_asks_for_room_then_the_last_try_refuses() {
    let dev = FakeDevice::new(1);
    dev.refuse("vk sky map", Refusal::NoRoom);
    let mut s = SkyViewState::fresh(0);
    let out = run(&mut s, &dev, &frame());
    assert_eq!(out.status, status::NEED_ROOM);
    assert!(!s.failed());
    let mut out = SkyOut::default();
    s.record(&dev, &SkyFrame { last_try: 1, ..frame() }, &mut out);
    assert_eq!(out.status, status::FAILED);
    assert!(s.failed());
}

#[test]
fn a_move_back_drops_the_map_and_owes_the_view() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = SkyViewState::fresh(0);
    let out = run(&mut s, &dev, &frame());
    take(&out);
    assert!(!s.follow(&dev), "nothing moved");
    dev.s.borrow_mut().moved = true;
    assert!(s.follow(&dev));
    assert!(s.map().is_null());
    assert!(!s.follow(&FakeDevice::new(2)), "another device's follow is not this map's");
}

#[test]
fn a_shader_reload_keeps_the_map_and_a_new_device_starts_over() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = SkyViewState::fresh(0);
    take(&run(&mut s, &dev, &frame()));
    let map = s.map;
    s.drop_programs(&dev);
    assert_eq!(dev.live("pipeline"), 0);
    assert_eq!(s.map, map);
    take(&run(&mut s, &dev, &frame()));
    assert_eq!(s.map, map, "the map is made once per device");
    let other = FakeDevice::new(2);
    take(&run(&mut s, &other, &frame()));
    assert_eq!(other.live("image"), 1);
    s.forget(2);
    assert_eq!(s.prog, Program::Wanted);
}
