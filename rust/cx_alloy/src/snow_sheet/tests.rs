//! The surface's stage against a fake device: what it asks for, what a frame records, and how a refusal, a reload and a new
//! device are answered.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::TEST_SERIAL;
use crate::fake::FakeDevice;

const EMPTY: Bindings<'static> = Bindings { uniforms: &[], storage: &[], sampled: &[], storage_images: &[] };

#[derive(Debug, PartialEq)]
enum Seen {
    Pipe(u32),
    Bind,
    Dispatch(i32, i32, i32),
    Read(Vec<u32>),
}

fn record(s: &mut SheetState, image: u32) -> (SheetOut, Vec<Seen>) {
    let (mut o, mut v) = (SheetOut::default(), Vec::new());
    s.record(&EMPTY, ImageId(image), &mut o);
    if o.bytes <= 0 {
        return (o, v);
    }
    let mut w = vec![0u64; o.bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
    while let Some(c) = r.next().unwrap() {
        v.push(match c {
            Cmd::SetPipeline(p) => Seen::Pipe(p.0),
            Cmd::BindSet { .. } => Seen::Bind,
            Cmd::Dispatch(d) => Seen::Dispatch(d.x, d.y, d.z),
            Cmd::ReadImages { images, .. } => Seen::Read(images.iter().map(|i| i.0).collect()),
            Cmd::End => break,
            other => panic!("unexpected {other:?}"),
        });
    }
    (o, v)
}

#[test]
fn a_frame_writes_every_vertex_and_hands_the_image_over() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = SheetState::fresh(0);
    assert_eq!(s.begin(&dev), status::NEED_PROGRAMS);
    assert_eq!(record(&mut s, 7).0.status, status::FAILED, "the stage is not loaded");
    assert_eq!(s.load_program(&dev, SLOT_VERTICES, &[1; 8], &[], true), 0);
    assert_eq!(s.begin(&dev), status::READY);
    let pipe = s.prog.id().unwrap().0;
    let (o, c) = record(&mut s, 7);
    assert_eq!(o.status, status::RECORDED);
    assert_eq!(c, [Seen::Pipe(pipe), Seen::Bind, Seen::Dispatch(32, 16, 1), Seen::Read(vec![7])]);
    assert_eq!(record(&mut s, 0).0.status, status::FAILED, "no image to write");
}

#[test]
fn a_refusal_stands_it_down_until_a_reload() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = SheetState::fresh(0);
    assert_ne!(s.load_program(&dev, SLOT_VERTICES, &[], &[], false), 0);
    assert_eq!(s.begin(&dev), status::NEED_PROGRAMS, "the shipped stage is still to try");
    assert_ne!(s.load_program(&dev, SLOT_VERTICES, &[], &[], true), 0);
    assert_eq!(s.begin(&dev), status::FAILED);
    s.drop_programs(&dev);
    assert_eq!(s.begin(&dev), status::NEED_PROGRAMS, "a reload lifts it");
    assert_eq!(s.load_program(&dev, SLOT_VERTICES, &[1; 8], &[], true), 0);
    // what the shim was refused, a draw's program or the image, takes the stage down with it
    s.stand_down(&dev);
    assert_eq!((s.begin(&dev), dev.live("pipeline")), (status::FAILED, 0));
    assert_eq!(record(&mut s, 7).0.status, status::FAILED);
    assert_eq!(s.load_program(&dev, 1, &[1; 8], &[], true), status::BAD_SLOT);
}

#[test]
fn a_new_device_starts_over_and_a_forgotten_one_is_let_go() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (a, b) = (FakeDevice::new(1), FakeDevice::new(2));
    let mut s = SheetState::fresh(0);
    assert_eq!(s.load_program(&a, SLOT_VERTICES, &[1; 8], &[], true), 0);
    assert_eq!(s.begin(&b), status::NEED_PROGRAMS, "the stage is the old device's");
    assert_eq!(a.live("pipeline"), 1, "nothing of the old device is destroyed through the new one");
    s.drop_programs(&a);
    s.forget(1);
    assert_eq!(s.key, 2, "the old device's end is not the new one's");
    s.forget(2);
    assert_eq!(s.key, 0);
}
