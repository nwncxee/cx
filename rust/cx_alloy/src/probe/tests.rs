//! The probe against a fake device: what it asks for, what it makes, and what the filter records.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

/// The shipped stages' set 0, as the shim reflects them.
fn shipped(slot: u8) -> ProbeLayout {
    match slot {
        SLOT_BOX => ProbeLayout { storage_n: 2, storage_slots: [0, 1], ..ProbeLayout::NONE },
        SLOT_GGX => ProbeLayout {
            block_bytes: 16,
            loose_slot: 4,
            sampled_n: 1,
            sampled_slots: [0, 0],
            storage_n: 1,
            storage_slots: [0, 0],
            ..ProbeLayout::NONE
        },
        _ => ProbeLayout {
            block_bytes: 16,
            at_origin: 0,
            loose_slot: 4,
            zero_n: 1,
            zero_slots: [2, 0, 0, 0],
            sampled_n: 1,
            sampled_slots: [0, 0],
            buffer_n: 1,
            buffer_slots: [15, 0],
            ..ProbeLayout::NONE
        },
    }
}

fn ready(s: &mut ProbeState, dev: &FakeDevice, size: i32) -> ProbeOut {
    let mut out = ProbeOut::default();
    s.ensure(dev, size, false, &mut out);
    if out.status == status::NEED_PROGRAMS {
        assert_eq!(out.need, 0b111);
        for slot in 0..SLOTS {
            assert_eq!(s.load_program(dev, slot, &[1; 8], &shipped(slot), true), 0);
        }
        s.ensure(dev, size, false, &mut out);
    }
    out
}

fn frame() -> ProbeFrame {
    ProbeFrame { origin: [1.5, -2.0, 3.25], zero_ubo: BufferId(800) }
}

fn take(out: &ProbeOut) -> Vec<u64> {
    let mut w = vec![0u64; out.bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    w
}

#[test]
fn the_mirrors_have_their_sizes() {
    assert_eq!(size_of::<ProbeLayout>(), 68);
    assert_eq!(size_of::<ProbeFrame>(), 16);
    assert_eq!(size_of::<ProbeOut>(), 12);
    assert_eq!(size_of::<ProbeView>(), 32);
}

#[test]
fn asks_for_the_stages_then_makes_the_cubes_once() {
    let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = ProbeState::fresh(0);
    let out = ready(&mut s, &dev, 128);
    assert_eq!(out.status, status::READY);
    let v = s.view(&dev);
    assert_eq!((v.size, v.mips, v.failed), (128, 8, 0));
    assert!(!v.cap.is_null() && !v.tex.is_null() && !v.depth.is_null() && !v.sh.is_null() && !v.smp.is_null());
    let img = |l: &str| dev.s.borrow().images.iter().find(|i| i.0 == l).map(|i| i.1).unwrap();
    let cap = img("vk probe capture");
    let want = (ImageKind::Cube as u8, Format::Rgba16F as u8, 128, 8, 1);
    assert_eq!((cap.kind, cap.fmt, cap.w, cap.mips, cap.layers), want);
    assert_eq!(cap.usage, (ImageUse::SAMPLED | ImageUse::STORAGE | ImageUse::COLOR_TARGET).bits());
    assert_eq!(img("vk probe").usage, (ImageUse::SAMPLED | ImageUse::STORAGE | ImageUse::COPY_SRC).bits());
    assert_eq!((img("vk probe depth").fmt, img("vk probe depth").mips), (Format::D32F as u8, 1));
    let live = dev.live("image");
    let mut again = ProbeOut::default();
    s.ensure(&dev, 64, false, &mut again);
    assert_eq!((again.status, dev.live("image"), s.view(&dev).size), (status::READY, live, 128), "the size latched");
}

#[test]
fn records_the_chain_the_levels_and_the_projection() {
    let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = ProbeState::fresh(0);
    ready(&mut s, &dev, 16);
    let v = s.view(&dev);
    assert_eq!(v.mips, 5);
    let mut out = ProbeOut::default();
    s.filter(&dev, &frame(), &mut out);
    assert_eq!((out.status, out.binds), (status::RECORDED, 10));
    let words = take(&out);
    let mut r = Reader::new(bytemuck::cast_slice(&words)).unwrap();
    match r.next().unwrap() {
        Some(Cmd::UpdateBuffer { head, bytes }) => {
            assert_eq!((head.buffer, bytes.len()), (s.block, 16));
            let f = |at: usize| f32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap());
            assert_eq!((f(0), f(4), f(8)), (1.5, -2.0, 3.25));
        }
        other => panic!("the projection's block goes first, got {other:?}"),
    }
    let progs: Vec<_> = s.progs.iter().map(|p| p.id().unwrap()).collect();
    assert!(matches!(r.next().unwrap(), Some(Cmd::SetPipeline(p)) if p == progs[0]));
    for mip in 1..5 {
        match r.next().unwrap() {
            Some(Cmd::BindSet { uniforms, storage, sampled, storage_images, .. }) => {
                assert!(uniforms.is_empty() && storage.is_empty() && sampled.is_empty());
                let got: Vec<_> = storage_images.iter().map(|i| (i.slot, i.image, i.mip)).collect();
                assert_eq!(got, [(0, v.cap, mip), (1, v.cap, mip - 1)]);
            }
            other => panic!("the box level's set, got {other:?}"),
        }
        let g = chain_groups(16, mip);
        assert!(matches!(r.next().unwrap(), Some(Cmd::Dispatch(d)) if (d.x, d.y, d.z) == (g, g, 6)));
    }
    assert!(matches!(r.next().unwrap(), Some(Cmd::SetPipeline(p)) if p == progs[1]));
    for mip in 0..5 {
        match r.next().unwrap() {
            Some(Cmd::BindSet { uniforms, sampled, storage_images, .. }) => {
                assert_eq!((uniforms.len(), uniforms[0].slot, uniforms[0].buffer), (1, 4, BufferId(800)));
                assert_eq!((sampled[0].slot, sampled[0].image, sampled[0].sampler), (0, v.cap, v.smp));
                assert_eq!((storage_images[0].image, storage_images[0].mip), (v.tex, mip));
            }
            other => panic!("the GGX level's set, got {other:?}"),
        }
        match r.next().unwrap() {
            Some(Cmd::PushConstants { head, bytes }) => {
                assert_eq!(head.offset, GLSL_PUSH_TAIL_AT);
                assert_eq!(i32::from_ne_bytes(bytes[..4].try_into().unwrap()), mip);
            }
            other => panic!("the level's push, got {other:?}"),
        }
        let g = chain_groups(16, mip);
        assert!(matches!(r.next().unwrap(), Some(Cmd::Dispatch(d)) if (d.x, d.y, d.z) == (g, g, 6)));
    }
    assert!(matches!(r.next().unwrap(), Some(Cmd::SetPipeline(p)) if p == progs[2]));
    match r.next().unwrap() {
        Some(Cmd::BindSet { uniforms, storage, sampled, .. }) => {
            let u: Vec<_> = uniforms.iter().map(|u| (u.slot, u.buffer, u.bytes)).collect();
            assert_eq!(u, [(4, s.block, 16), (2, BufferId(800), 0)]);
            assert_eq!((storage[0].slot, storage[0].buffer, storage[0].bytes), (15, v.sh, 160));
            assert_eq!(sampled[0].image, v.cap);
        }
        other => panic!("the projection's set, got {other:?}"),
    }
    assert!(matches!(r.next().unwrap(), Some(Cmd::Dispatch(d)) if (d.x, d.y, d.z) == (1, 1, 1)));
    assert!(matches!(r.next().unwrap(), Some(Cmd::ReadImages { images, .. }) if images == [v.tex]));
    assert!(r.next().unwrap().is_none());
}

#[test]
fn a_filter_before_ready_records_nothing() {
    let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = ProbeState::fresh(0);
    let mut out = ProbeOut::default();
    s.filter(&dev, &frame(), &mut out);
    assert_eq!(out.status, status::FAILED);
}

#[test]
fn a_refused_stage_stands_the_probe_down_until_a_reload() {
    let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = ProbeState::fresh(0);
    let mut out = ProbeOut::default();
    s.ensure(&dev, 32, false, &mut out);
    assert_eq!(s.load_program(&dev, SLOT_BOX, &[1; 8], &shipped(SLOT_BOX), true), 0);
    assert_ne!(s.load_program(&dev, SLOT_GGX, &[], &shipped(SLOT_GGX), false), 0);
    s.ensure(&dev, 32, false, &mut out);
    assert_eq!((out.status, out.need), (status::NEED_PROGRAMS, 0b110), "an override's refusal asks again");
    assert_ne!(s.load_program(&dev, SLOT_GGX, &[], &shipped(SLOT_GGX), true), 0);
    s.ensure(&dev, 32, false, &mut out);
    assert_eq!(out.status, status::FAILED);
    assert_eq!(dev.live("pipeline"), 0, "the stages went with the stand-down");
    assert_eq!(s.view(&dev).failed, 1);
    s.ensure(&dev, 32, false, &mut out);
    assert_eq!(out.status, status::FAILED);
    s.drop_programs(&dev);
    s.ensure(&dev, 32, false, &mut out);
    assert_eq!((out.status, out.need), (status::NEED_PROGRAMS, 0b111));
    assert_eq!(s.load_program(&dev, 3, &[1; 8], &shipped(0), true), status::BAD_SLOT);
}

#[test]
fn a_layout_the_pass_cannot_bind_is_refused() {
    let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = ProbeState::fresh(0);
    let mut l = shipped(SLOT_SH);
    l.storage_n = 3;
    assert_eq!(s.load_program(&dev, SLOT_SH, &[1; 8], &l, true), Refusal::BadArg.code());
    let mut l = shipped(SLOT_SH);
    l.at_origin = 8;
    assert!(!l.usable(), "uOrigin runs past a 16-byte block");
    l.block_bytes = 300;
    assert!(!l.usable());
    assert!(shipped(0).usable() && shipped(1).usable() && shipped(2).usable());
}

#[test]
fn room_then_a_refused_target() {
    let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = ProbeState::fresh(0);
    dev.refuse("vk probe", Refusal::NoRoom);
    let out = ready(&mut s, &dev, 32);
    assert_eq!(out.status, status::NEED_ROOM);
    let mut out = ProbeOut::default();
    s.ensure(&dev, 32, true, &mut out);
    assert_eq!(out.status, status::FAILED, "no room on the last try is a refusal");
    assert_eq!(s.view(&dev).failed, 1);
}

#[test]
fn a_cube_that_moved_back_revokes_or_cancels() {
    let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut t = ProbeTrack::default();
    assert_eq!(t.follow(&dev, ImageId(5), ImageId::NULL), 0);
    dev.s.borrow_mut().moved = true;
    assert_eq!(t.follow(&dev, ImageId(5), ImageId::NULL), FOLLOW_REVOKE | FOLLOW_CANCEL);
    dev.s.borrow_mut().moved = true;
    assert_eq!(t.follow(&dev, ImageId::NULL, ImageId(6)), FOLLOW_CANCEL);
    dev.s.borrow_mut().moved = true;
    assert_eq!(t.follow(&dev, ImageId::NULL, ImageId::NULL), 0, "no cube, nothing to lose");
}

#[test]
fn another_device_starts_over_and_forget_drops_it() {
    let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (a, b) = (FakeDevice::new(1), FakeDevice::new(2));
    let mut s = ProbeState::fresh(0);
    ready(&mut s, &a, 16);
    assert!(!s.view(&a).tex.is_null());
    dev_moved(&a);
    assert_eq!(s.follow(&b), 0, "another device's follow reads nothing");
    assert!(s.view(&b).tex.is_null());
    s.forget(2);
    assert_eq!(s.key, 0);
}

fn dev_moved(d: &FakeDevice) {
    d.s.borrow_mut().moved = true;
}
