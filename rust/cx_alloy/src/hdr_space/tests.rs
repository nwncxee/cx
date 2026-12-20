//! The bracket against a fake device: what it asks for, what it records and when it stands down.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::PipelineId;

use super::*;
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

fn armed(s: &mut HdrSpaceState, dev: &FakeDevice, max_inv: u32) -> HdrSpaceOut {
    let mut o = HdrSpaceOut::default();
    s.arm(dev, max_inv, &mut o);
    o
}

#[derive(Debug, PartialEq)]
enum Seen {
    Pipe(PipelineId),
    Store(ImageId),
    Push(i32),
    Dispatch(i32, i32, i32),
}

fn seen(n: i32) -> Vec<Seen> {
    let mut w = vec![0u64; n as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
    let mut out = Vec::new();
    while let Some(c) = r.next().unwrap() {
        out.push(match c {
            Cmd::SetPipeline(p) => Seen::Pipe(p),
            Cmd::BindSet { storage_images, .. } => Seen::Store(storage_images[0].image),
            Cmd::PushConstants { head, bytes } => {
                assert_eq!(head.offset, 0);
                Seen::Push(i32::from_ne_bytes(bytes[..4].try_into().unwrap()))
            }
            Cmd::Dispatch(d) => Seen::Dispatch(d.x, d.y, d.z),
            other => panic!("unexpected {other:?}"),
        });
    }
    out
}

#[test]
fn the_out_struct_keeps_its_size() {
    assert_eq!(size_of::<HdrSpaceOut>(), 12);
}

#[test]
fn asks_for_its_text_at_the_devices_side_then_records_both_directions() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = HdrSpaceState::fresh(0);
    assert_eq!(armed(&mut s, &dev, 1024), HdrSpaceOut { status: status::NEED_PROGRAMS, group: 16, ..HdrSpaceOut::default() });
    assert_eq!(s.load_program(&dev, SLOT_SPACE, &[1; 8], &[], true), 0);
    assert_eq!(armed(&mut s, &dev, 1024).status, status::READY);
    let pipe = s.prog.id().unwrap();
    for (to_display, word) in [(true, 1), (false, 0)] {
        let mut o = HdrSpaceOut::default();
        s.record(&dev, ImageId(7), 1920, 1080, to_display, &mut o);
        assert_eq!(o.status, status::RECORDED);
        assert_eq!(
            seen(o.bytes),
            [Seen::Pipe(pipe), Seen::Store(ImageId(7)), Seen::Push(word), Seen::Dispatch(120, 68, 1)]
        );
    }
}

#[test]
fn a_narrow_device_takes_the_8_side_and_rounds_up() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = HdrSpaceState::fresh(0);
    assert_eq!(armed(&mut s, &dev, 128).group, 8);
    assert_eq!(s.load_program(&dev, SLOT_SPACE, &[1; 8], &[], true), 0);
    let mut o = HdrSpaceOut::default();
    s.record(&dev, ImageId(3), 17, 9, true, &mut o);
    assert_eq!(seen(o.bytes).last(), Some(&Seen::Dispatch(3, 2, 1)));
}

#[test]
fn a_refusal_on_the_last_try_stands_down_until_a_reload() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = HdrSpaceState::fresh(0);
    armed(&mut s, &dev, 1024);
    dev.refuse("vk hdr space bracket", Refusal::BadArg);
    assert_ne!(s.load_program(&dev, SLOT_SPACE, &[1; 8], &[], false), 0);
    assert_eq!(armed(&mut s, &dev, 1024).status, status::NEED_PROGRAMS, "not the last try: wanted again");
    assert_ne!(s.load_program(&dev, SLOT_SPACE, &[], &[], true), 0);
    assert_eq!(armed(&mut s, &dev, 1024).status, status::FAILED);
    let mut o = HdrSpaceOut::default();
    s.record(&dev, ImageId(7), 64, 64, true, &mut o);
    assert_eq!(o.status, status::FAILED);
    s.drop_programs(&dev);
    assert_eq!(armed(&mut s, &dev, 1024).status, status::NEED_PROGRAMS);
}

#[test]
fn another_device_or_no_target_records_nothing() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (a, b) = (FakeDevice::new(1), FakeDevice::new(2));
    let mut s = HdrSpaceState::fresh(0);
    armed(&mut s, &a, 1024);
    assert_eq!(s.load_program(&a, SLOT_SPACE, &[1; 8], &[], true), 0);
    let mut o = HdrSpaceOut::default();
    s.record(&b, ImageId(7), 64, 64, true, &mut o);
    assert_eq!(o.status, status::FAILED);
    s.record(&a, ImageId(0), 64, 64, true, &mut o);
    assert_eq!(o.status, status::FAILED);
    assert_eq!(s.load_program(&a, 1, &[1; 8], &[], true), status::BAD_SLOT);
    s.forget(1);
    assert_eq!(armed(&mut s, &a, 1024).status, status::NEED_PROGRAMS);
}
