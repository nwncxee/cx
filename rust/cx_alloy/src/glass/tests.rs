//! The glass copies against a fake device: what a layer copies, the images' make, resize and refusal, and a new device.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::TEST_SERIAL;
use crate::fake::FakeDevice;

const HDR: ImageId = ImageId(500);
const DEPTH: ImageId = ImageId(501);

#[derive(Debug, PartialEq)]
enum Seen {
    Copy(u32, u32),
    Mips(u32),
    Read(u32),
}

fn seen(bytes: i32) -> Vec<Seen> {
    let mut w = vec![0u64; bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
    let mut v = Vec::new();
    while let Some(c) = r.next().unwrap() {
        match c {
            Cmd::CopyImage(c) => v.push(Seen::Copy(c.src.0, c.dst.0)),
            Cmd::GenerateMips(i) => v.push(Seen::Mips(i.0)),
            Cmd::ReadImages { images, .. } => v.extend(images.iter().map(|i| Seen::Read(i.0))),
            Cmd::End => break,
            other => panic!("unexpected {other:?}"),
        }
    }
    v
}

fn layer(first: u8) -> GlassFrame {
    GlassFrame { hdr: HDR, depth: DEPTH, w: 640, h: 360, first, ..GlassFrame::default() }
}

#[test]
fn every_layer_copies_the_colour_and_the_first_the_depth() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = GlassState::fresh(0);
    let mut out = GlassOut::default();
    s.record(&dev, &layer(1), &mut out);
    let (c, d) = (out.col.0, out.depth.0);
    assert_eq!((out.status, out.mips), (status::RECORDED, 7));
    assert_eq!(seen(out.bytes), [Seen::Copy(HDR.0, c), Seen::Mips(c), Seen::Copy(DEPTH.0, d), Seen::Read(c)]);
    s.record(&dev, &layer(0), &mut out);
    assert_eq!((out.col.0, out.depth.0), (c, d), "the images are kept");
    assert_eq!(seen(out.bytes), [Seen::Copy(HDR.0, c), Seen::Mips(c), Seen::Read(c)]);
    let made = dev.s.borrow().images.clone();
    let what: Vec<_> = made.iter().map(|(label, d, lane)| (label.as_str(), d.mips, d.usage, lane.as_str())).collect();
    let chain = ImageUse::SAMPLED | ImageUse::COPY_SRC | ImageUse::COPY_DST;
    let drawn = ImageUse::DEPTH_TARGET | ImageUse::COPY_DST;
    assert_eq!(
        what,
        [("vk glass colour copy", 7, chain.bits(), "lane wide"), ("vk glass depth", 1, drawn.bits(), "")]
    );
}

#[test]
fn a_full_heap_asks_for_room_and_a_refusal_is_not_asked_again_at_that_size() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = GlassState::fresh(0);
    let mut out = GlassOut::default();
    dev.refuse("vk glass depth", Refusal::NoRoom);
    s.record(&dev, &layer(1), &mut out);
    assert_eq!((out.status, dev.live("image")), (status::NEED_ROOM, 0));
    s.record(&dev, &GlassFrame { last_try: 1, ..layer(1) }, &mut out);
    assert_eq!(out.status, status::FAILED);
    dev.s.borrow_mut().refuse.clear();
    s.record(&dev, &layer(1), &mut out);
    assert_eq!((out.status, dev.live("image")), (status::FAILED, 0));
    s.record(&dev, &GlassFrame { h: 480, ..layer(1) }, &mut out);
    assert_eq!(out.status, status::RECORDED, "a new size is asked again");
    seen(out.bytes);
}

#[test]
fn a_new_size_remakes_the_images_and_a_new_device_starts_over() {
    let _serial = TEST_SERIAL.lock();
    let (one, two) = (FakeDevice::new(1), FakeDevice::new(2));
    let mut s = GlassState::fresh(0);
    let mut out = GlassOut::default();
    for f in [layer(1), GlassFrame { w: 800, ..layer(1) }] {
        s.record(&one, &f, &mut out);
        seen(out.bytes);
    }
    assert_eq!(one.live("image"), 2, "the old pair is destroyed");
    s.record(&two, &layer(1), &mut out);
    seen(out.bytes);
    assert_eq!((one.live("image"), two.live("image")), (2, 2));
}

#[test]
fn a_frame_with_nothing_to_copy_is_idle() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = GlassState::fresh(0);
    let mut out = GlassOut::default();
    for f in [GlassFrame { w: 0, ..layer(1) }, GlassFrame { hdr: ImageId::NULL, ..layer(1) }] {
        s.record(&dev, &f, &mut out);
        assert_eq!(out.status, status::IDLE);
    }
    assert_eq!(dev.live("image"), 0);
}

#[test]
fn the_frame_and_answer_keep_their_c_sharp_sizes() {
    assert_eq!((size_of::<GlassFrame>(), size_of::<GlassOut>(), size_of::<Pane>()), (20, 20, 32));
}
