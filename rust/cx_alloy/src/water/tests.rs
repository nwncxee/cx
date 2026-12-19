//! The water snapshot against a fake device: what each mode copies and hands over, the class's gate, the pair's
//! make, resize and refusal, and a new device.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::Format;

use super::*;
use crate::TEST_SERIAL;
use crate::fake::FakeDevice;

const HDR: ImageId = ImageId(500);
const DEPTH: ImageId = ImageId(501);

#[derive(Debug, PartialEq)]
enum Seen {
    Copy(u32, u32, i32, i32),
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
        match c {
            Cmd::CopyImage(c) => {
                assert_eq!((c.from, c.to, c.d), (ImageRegion::default(), ImageRegion::default(), 1));
                v.push(Seen::Copy(c.src.0, c.dst.0, c.w, c.h));
            }
            Cmd::ReadImages { images, .. } => v.push(Seen::Read(images.iter().map(|i| i.0).collect())),
            Cmd::End => break,
            other => panic!("unexpected {other:?}"),
        }
    }
    v
}

fn frame(mode: u8, w: i32, h: i32) -> WaterFrame {
    WaterFrame { hdr: HDR, depth: DEPTH, w, h, mode, ..WaterFrame::default() }
}

/// The class's frame: stock water with its program and the noise.
fn class() -> WaterFrame {
    WaterFrame { class: 1, any_stock: 1, stock_prog: 1, noise: 1, env: 1, ..frame(CLASS, 64, 32) }
}

#[test]
fn the_class_copies_both_halves_over_the_frame_and_hands_them_over() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = WaterState::fresh(0);
    let mut out = WaterOut::default();
    s.record(&dev, &class(), &mut out);
    assert_eq!(out.status, status::RECORDED);
    assert_eq!(out.noise_ready, 1);
    let (c, d) = (out.col.0, out.dep.0);
    assert_eq!(
        seen(out.bytes),
        vec![Seen::Copy(HDR.0, c, 64, 32), Seen::Copy(DEPTH.0, d, 64, 32), Seen::Read(vec![c, d])]
    );
    assert!(!out.snap.is_null() && !out.noise.is_null() && out.snap != out.noise);
    let made = dev.s.borrow().images.clone();
    assert_eq!(made.len(), 2);
    let (col, dep) = (&made[0], &made[1]);
    assert_eq!((col.0.as_str(), col.1.fmt, col.2.as_str()), ("vk water colour copy", Format::Rgba16F as u8, "lane wide"));
    assert_eq!((dep.0.as_str(), dep.1.fmt, dep.2.as_str()), ("vk water depth copy", Format::D32F as u8, "lane record"));
    for (_, d, _) in &made {
        assert_eq!(d.usage, (ImageUse::SAMPLED | ImageUse::COPY_DST).bits());
        assert_eq!((d.w, d.h, d.mips, d.samples), (64, 32, 1, 1));
    }
}

#[test]
fn a_drip_frame_copies_the_depth_alone() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = WaterState::fresh(0);
    let mut out = WaterOut::default();
    s.record(&dev, &frame(COPY_DEPTH | READ, 16, 16), &mut out);
    assert_eq!(out.status, status::RECORDED);
    assert_eq!(out.noise_ready, 0);
    let d = out.dep.0;
    assert_eq!(seen(out.bytes), vec![Seen::Copy(DEPTH.0, d, 16, 16), Seen::Read(vec![d])]);
    // without READ nothing is handed over
    s.record(&dev, &frame(COPY_COLOUR, 16, 16), &mut out);
    assert_eq!(seen(out.bytes), vec![Seen::Copy(HDR.0, out.col.0, 16, 16)]);
}

#[test]
fn the_class_gate_takes_hosted_content_without_noise_and_idles_without_water() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = WaterState::fresh(0);
    let mut out = WaterOut::default();
    let mut f = class();
    f.noise = 0;
    s.record(&dev, &f, &mut out);
    assert_eq!((out.status, out.noise_ready), (status::IDLE, 0));
    assert_eq!(dev.live("image"), 0, "an idle frame makes nothing");
    f.any_hosted = 1;
    s.record(&dev, &f, &mut out);
    assert_eq!((out.status, out.noise_ready), (status::RECORDED, 0));
    seen(out.bytes);
    f.noise = 1;
    f.stock_prog = 0;
    f.any_hosted = 0;
    s.record(&dev, &f, &mut out);
    assert_eq!(out.status, status::IDLE);
}

#[test]
fn the_pair_is_kept_across_frames_and_made_again_at_a_new_size() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = WaterState::fresh(0);
    let mut out = WaterOut::default();
    s.record(&dev, &class(), &mut out);
    seen(out.bytes);
    let first = (out.col, out.dep);
    s.record(&dev, &class(), &mut out);
    seen(out.bytes);
    assert_eq!((out.col, out.dep), first);
    let mut f = class();
    f.w = 128;
    s.record(&dev, &f, &mut out);
    seen(out.bytes);
    assert_ne!(out.col, first.0);
    assert_eq!(dev.live("image"), 2, "the old pair is destroyed");
    assert_eq!(dev.live("sampler"), 2, "the samplers are made once");
}

#[test]
fn a_full_heap_asks_for_room_and_a_refusal_is_not_asked_again_at_that_size() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = WaterState::fresh(0);
    let mut out = WaterOut::default();
    dev.refuse("vk water depth copy", Refusal::NoRoom);
    s.record(&dev, &class(), &mut out);
    assert_eq!(out.status, status::NEED_ROOM);
    assert_eq!(dev.live("image"), 0, "the half made is given back");
    let mut f = class();
    f.last_try = 1;
    s.record(&dev, &f, &mut out);
    assert_eq!(out.status, status::FAILED);
    dev.s.borrow_mut().refuse.clear();
    s.record(&dev, &class(), &mut out);
    assert_eq!(out.status, status::FAILED, "refused at this size: not asked again");
    assert_eq!(dev.live("image"), 0);
    f = class();
    f.h = 48;
    s.record(&dev, &f, &mut out);
    assert_eq!(out.status, status::RECORDED, "a new size is asked again");
    seen(out.bytes);
}

#[test]
fn a_refused_sampler_fails_the_snapshot_and_is_asked_again() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = WaterState::fresh(0);
    let mut out = WaterOut::default();
    dev.refuse("sampler", Refusal::Unsupported);
    s.samplers(&dev, &mut out);
    assert_eq!(out.status, status::FAILED);
    s.record(&dev, &class(), &mut out);
    assert_eq!(out.status, status::FAILED);
    dev.s.borrow_mut().refuse.clear();
    s.samplers(&dev, &mut out);
    assert_eq!(out.status, status::READY);
    assert!(!out.snap.is_null() && !out.noise.is_null());
}

#[test]
fn a_new_device_starts_over_without_touching_the_old_ids() {
    let _serial = TEST_SERIAL.lock();
    let one = FakeDevice::new(1);
    let two = FakeDevice::new(2);
    let mut s = WaterState::fresh(0);
    let mut out = WaterOut::default();
    s.record(&one, &class(), &mut out);
    seen(out.bytes);
    s.record(&two, &class(), &mut out);
    seen(out.bytes);
    assert_eq!((one.live("image"), two.live("image")), (2, 2));
    s.forget(2);
    s.record(&two, &class(), &mut out);
    seen(out.bytes);
    assert_eq!(two.live("image"), 4, "a forgotten device's ids are not destroyed through the new one");
}

#[test]
fn nothing_to_copy_is_idle() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = WaterState::fresh(0);
    let mut out = WaterOut::default();
    s.record(&dev, &frame(READ, 16, 16), &mut out);
    assert_eq!(out.status, status::IDLE);
    s.record(&dev, &frame(CLASS, 0, 16), &mut out);
    assert_eq!(out.status, status::IDLE);
    let mut f = frame(CLASS, 16, 16);
    f.hdr = ImageId::NULL;
    s.record(&dev, &f, &mut out);
    assert_eq!(out.status, status::IDLE);
    assert_eq!(dev.live("image"), 0);
}

#[test]
fn the_frame_and_answer_keep_their_c_sharp_sizes() {
    assert_eq!(size_of::<WaterFrame>(), 24);
    assert_eq!(size_of::<WaterOut>(), 24);
}
