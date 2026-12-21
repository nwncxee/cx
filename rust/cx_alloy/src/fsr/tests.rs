//! The pass against a fake device: its images, the exposure it writes, the upscale it records and when the history
//! starts over. The dispatch's terms are held to the C# `Fsr.Command` it replaced, written out here.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

#[derive(Debug, PartialEq)]
enum Seen {
    Label(String),
    End,
    Upscale(UpscaleCmd),
}

fn seen(n: i32) -> Vec<Seen> {
    let mut w = vec![0u64; n as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
    let mut out = Vec::new();
    while let Some(c) = r.next().unwrap() {
        out.push(match c {
            Cmd::BeginLabel(t) => Seen::Label(String::from(t)),
            Cmd::EndLabel => Seen::End,
            Cmd::Upscale(u) => Seen::Upscale(u),
            other => panic!("unexpected {other:?}"),
        });
    }
    out
}

fn frame() -> FsrFrame {
    FsrFrame {
        color: ImageId(100),
        depth: ImageId(101),
        motion: ImageId(102),
        reactive: ImageId(103),
        render: [640, 360],
        display: [1280, 720],
        frame: [1280, 720],
        jitter_ndc: [0.002, -0.001],
        near: 0.1,
        far: 100.0,
        fov_y: 1.0,
        delta_s: 0.02,
        epoch: 5,
        clock_ready: 1,
        ..FsrFrame::default()
    }
}

fn begun(s: &mut FsrState, dev: &FakeDevice, f: &FsrFrame, exposure: f32) -> FsrOut {
    let mut o = FsrOut::default();
    s.begin(dev, f, exposure, &mut o);
    o
}

fn recorded(s: &mut FsrState, dev: &FakeDevice, f: &FsrFrame) -> FsrOut {
    let mut o = FsrOut::default();
    s.record(dev, f, &mut o);
    o
}

#[test]
fn the_mirrors_keep_their_sizes() {
    assert_eq!((size_of::<FsrFrame>(), size_of::<FsrOut>()), (80, 12));
}

#[test]
fn begin_makes_the_images_and_writes_the_exposure_once_until_it_changes() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FsrState::fresh(0);
    let o = begun(&mut s, &dev, &frame(), 1.5);
    assert_eq!(o.status, status::READY);
    assert!(dev.has("vk fsr output") && dev.has("vk fsr exposure"));
    let imgs = dev.s.borrow().images.clone();
    assert_eq!((imgs[0].1.w, imgs[0].1.h, imgs[0].1.fmt), (1280, 720, Format::Rgba16F as u8));
    assert_eq!((imgs[1].1.w, imgs[1].1.fmt), (1, Format::R32F as u8));
    let _ = begun(&mut s, &dev, &frame(), 1.5);
    assert_eq!(dev.s.borrow().uploads.len(), 1, "the same exposure is written once");
    let _ = begun(&mut s, &dev, &frame(), 2.0);
    dev.s.borrow_mut().moved = true;
    let _ = begun(&mut s, &dev, &frame(), 2.0);
    let ups = dev.s.borrow().uploads.clone();
    assert_eq!(ups.len(), 3, "a change and a move back write it again");
    assert_eq!(ups[2].1, 2.0f32.to_ne_bytes().to_vec());
    assert_eq!(dev.live("image"), 2);
}

#[test]
fn begin_skips_a_partial_or_orthographic_view() {
    let dev = FakeDevice::new(1);
    let mut s = FsrState::fresh(0);
    let mut f = frame();
    f.frame = [1920, 1080];
    assert_eq!(begun(&mut s, &dev, &f, 1.0).status, status::IDLE);
    f = frame();
    f.fov_y = 0.0;
    assert_eq!(begun(&mut s, &dev, &f, 1.0).status, status::IDLE);
    assert_eq!(dev.live("image"), 0);
}

#[test]
fn a_full_heap_asks_for_room_and_a_last_refusal_names_the_image() {
    let dev = FakeDevice::new(1);
    let mut s = FsrState::fresh(0);
    dev.refuse("vk fsr exposure", Refusal::NoRoom);
    assert_eq!(begun(&mut s, &dev, &frame(), 1.0).status, status::NEED_ROOM);
    let mut f = frame();
    f.last_try = 1;
    let o = begun(&mut s, &dev, &f, 1.0);
    assert_eq!((o.status, o.why), (status::FAILED, why::EXPOSURE));
    dev.s.borrow_mut().refuse.clear();
    assert_eq!(begun(&mut s, &dev, &f, 1.0).status, status::READY);
    assert_eq!(dev.live("image"), 2, "the output made before the refusal is kept");
}

#[test]
fn records_the_upscale_in_the_terms_the_csharp_command_gave_and_resets_once_an_area() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = FsrState::fresh(0);
    let f = frame();
    let b = begun(&mut s, &dev, &f, 1.0);
    let o = recorded(&mut s, &dev, &f);
    assert_eq!((o.status, o.reset, o.output), (status::RECORDED, 1, b.output));
    // C#: new(color, depth, motion, exposure, reactive, output, jx * rw * 0.5, jy * rh * 0.5, 1, 1, rw, rh, frameMs,
    // near, far, fovY, reset), frameMs = min(delta * 1000, 100)
    let want = UpscaleCmd {
        color: ImageId(100),
        depth: ImageId(101),
        motion: ImageId(102),
        exposure: s.exposure,
        reactive: ImageId(103),
        output: b.output,
        jitter_x: 0.002 * 640.0 * 0.5,
        jitter_y: -0.001 * 360.0 * 0.5,
        mv_scale_x: 1.0,
        mv_scale_y: 1.0,
        render_w: 640,
        render_h: 360,
        frame_ms: 0.02 * 1000.0,
        near: 0.1,
        far: 100.0,
        fov_y: 1.0,
        reset: 1,
        _pad: [0; 3],
    };
    assert_eq!(seen(o.bytes), vec![Seen::Label(String::from("fsr")), Seen::Upscale(want), Seen::End]);
    let again = recorded(&mut s, &dev, &f);
    let _ = seen(again.bytes);
    assert_eq!(again.reset, 0, "once an area");
    s.revoke();
    let after = recorded(&mut s, &dev, &f);
    let _ = seen(after.bytes);
    assert_eq!(after.reset, 1, "a revoke starts it over");
    let mut next = f;
    next.epoch = 6;
    let edge = recorded(&mut s, &dev, &next);
    let _ = seen(edge.bytes);
    assert_eq!(edge.reset, 1, "a new area starts it over");
}

#[test]
fn record_without_begin_fails_and_the_latch_answers_the_shim() {
    let dev = FakeDevice::new(1);
    let mut s = FsrState::fresh(0);
    assert_eq!(recorded(&mut s, &dev, &frame()).status, status::FAILED);
    assert!(s.take_reset(3) && !s.take_reset(3));
    s.revoke();
    assert!(s.take_reset(3));
    assert!(s.take_reset(4));
}

#[test]
fn another_device_starts_over_and_its_end_forgets() {
    let (one, two) = (FakeDevice::new(1), FakeDevice::new(2));
    let mut s = FsrState::fresh(0);
    let _ = begun(&mut s, &one, &frame(), 1.0);
    let _ = begun(&mut s, &two, &frame(), 1.0);
    assert_eq!((one.live("image"), two.live("image")), (2, 2));
    s.forget(2);
    assert!(s.out.is_null() && s.taken == 0);
}
