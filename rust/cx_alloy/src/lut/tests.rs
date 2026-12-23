//! The LUT's volumes and fade against a fake device.

use alloc::vec::Vec;

use cx_core::alloy::pass::lut::{KIND_CUBE, TEXEL_BYTES};
use cx_vk::error::Refusal;

use super::*;
use crate::fake::FakeDevice;

/// A size-`n` identity cube's text.
fn cube_text(n: usize) -> Vec<u8> {
    let mut s = format!("LUT_3D_SIZE {n}\n");
    let k = (n - 1) as f32;
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                s += &format!("{} {} {}\n", r as f32 / k, g as f32 / k, b as f32 / k);
            }
        }
    }
    s.into_bytes()
}

fn load(s: &mut LutState, name: &str, n: usize) -> u32 {
    let (d, texels) = decode(&cube_text(n), KIND_CUBE);
    assert_eq!(d.err, 0);
    s.insert(name.as_bytes(), &d, texels)
}

fn frame(want: u32, now: f64) -> LutFrame {
    LutFrame { now, want, strength: 1.0, fade: 0.2, content_gen: 1, ..LutFrame::default() }
}

fn prep(s: &mut LutState, dev: &FakeDevice, f: LutFrame) -> LutOut {
    let mut out = LutOut::default();
    s.prepare(dev, &f, &mut out);
    out
}

#[test]
fn the_first_cube_snaps_in_uploaded_once() {
    let dev = FakeDevice::new(1);
    let mut s = LutState::fresh(0);
    let a = load(&mut s, "warm", 4);
    assert_ne!(a, 0);
    let o = prep(&mut s, &dev, frame(a, 0.0));
    assert_eq!(o.status, status::READY);
    assert!(!o.cur.is_null() && o.prev.is_null());
    assert_eq!(o.cur_scale_w, [0.75, 0.75, 0.75, 1.0]);
    assert_eq!(o.cur_bias, [0.125, 0.125, 0.125, 0.0]);
    {
        let f = dev.s.borrow();
        let (label, d, _) = &f.images[0];
        assert_eq!(label, "vk lut warm");
        assert_eq!((d.kind, d.fmt, d.w, d.h, d.d), (ImageKind::Tex3D as u8, Format::Rgba16F as u8, 4, 4, 4));
        assert_eq!(f.uploads.len(), 1);
        assert_eq!(f.uploads[0].1.len(), 64 * TEXEL_BYTES);
    }
    let again = prep(&mut s, &dev, frame(a, 0.5));
    assert_eq!(again, o);
    assert_eq!((dev.live("image"), dev.s.borrow().uploads.len()), (1, 1));
}

#[test]
fn a_new_cube_crossfades_from_the_last() {
    let dev = FakeDevice::new(1);
    let mut s = LutState::fresh(0);
    let (a, b) = (load(&mut s, "a", 2), load(&mut s, "b", 3));
    prep(&mut s, &dev, frame(a, 0.0));
    let o = prep(&mut s, &dev, frame(b, 0.1));
    assert_eq!(o.status, status::READY);
    assert!((o.cur_scale_w[3] - 0.5).abs() < 1e-5 && (o.prev_scale_w[3] - 0.5).abs() < 1e-5, "{o:?}");
    assert_eq!(o.cur_scale_w[0], 2.0 / 3.0);
    assert_eq!(o.prev_scale_w[0], 0.5);
    let done = prep(&mut s, &dev, frame(b, 0.5));
    assert_eq!((done.cur_scale_w[3], done.prev.is_null()), (1.0, true));
}

#[test]
fn none_wanted_is_idle() {
    let dev = FakeDevice::new(1);
    let mut s = LutState::fresh(0);
    assert_eq!(prep(&mut s, &dev, frame(0, 0.0)).status, status::IDLE);
    assert_eq!(prep(&mut s, &dev, frame(77, 0.0)).status, status::IDLE);
    let bad = LutFrame { lane: 9, ..frame(0, 0.0) };
    assert_eq!(prep(&mut s, &dev, bad).status, status::BAD_SLOT);
}

#[test]
fn a_full_heap_asks_for_room_without_stepping_the_fade() {
    let dev = FakeDevice::new(1);
    let mut s = LutState::fresh(0);
    let (a, b) = (load(&mut s, "a", 2), load(&mut s, "b", 2));
    prep(&mut s, &dev, frame(a, 0.0));
    dev.refuse("vk lut b", Refusal::NoRoom);
    assert_eq!(prep(&mut s, &dev, frame(b, 0.1)).status, status::NEED_ROOM);
    dev.s.borrow_mut().refuse.clear();
    let o = prep(&mut s, &dev, frame(b, 0.1));
    assert!((o.cur_scale_w[3] - 0.5).abs() < 1e-5, "{o:?}");
}

#[test]
fn a_refused_volume_weighs_nothing_and_is_not_asked_again() {
    let dev = FakeDevice::new(1);
    let mut s = LutState::fresh(0);
    let a = load(&mut s, "a", 2);
    dev.refuse("vk lut a", Refusal::Unsupported);
    let last = LutFrame { last_try: 1, ..frame(a, 0.0) };
    assert_eq!(prep(&mut s, &dev, last).status, status::IDLE);
    dev.s.borrow_mut().refuse.clear();
    assert_eq!(prep(&mut s, &dev, frame(a, 0.1)).status, status::IDLE);
    assert_eq!(dev.live("image"), 0);
    // a new device asks again
    let other = FakeDevice::new(2);
    assert_eq!(prep(&mut s, &other, frame(a, 0.2)).status, status::READY);
}

#[test]
fn the_device_holds_eight_volumes_and_drops_the_oldest() {
    let dev = FakeDevice::new(1);
    let mut s = LutState::fresh(0);
    let ids: Vec<u32> = (0..10).map(|i| load(&mut s, &format!("c{i}"), 2)).collect();
    for (i, id) in ids.iter().enumerate() {
        let f = LutFrame { fade: 0.0, ..frame(*id, i as f64) };
        assert_eq!(prep(&mut s, &dev, f).status, status::READY);
    }
    assert_eq!(dev.live("image"), GPU_CACHE);
    assert!(!dev.has("vk lut c0") && !dev.has("vk lut c1") && dev.has("vk lut c9"));
}

#[test]
fn new_content_drops_the_volumes_and_the_fade() {
    let dev = FakeDevice::new(1);
    let mut s = LutState::fresh(0);
    let (a, b) = (load(&mut s, "a", 2), load(&mut s, "b", 2));
    prep(&mut s, &dev, frame(a, 0.0));
    let f = LutFrame { content_gen: 2, ..frame(b, 0.1) };
    let o = prep(&mut s, &dev, f);
    // the fade starts over: the first cube after it snaps in
    assert_eq!((o.cur_scale_w[3], o.prev.is_null()), (1.0, true));
    assert_eq!(dev.live("image"), 1);
    assert!(dev.has("vk lut b"));
}

#[test]
fn a_volume_moved_back_is_written_again() {
    let dev = FakeDevice::new(1);
    let mut s = LutState::fresh(0);
    let a = load(&mut s, "a", 2);
    prep(&mut s, &dev, frame(a, 0.0));
    dev.s.borrow_mut().moved = true;
    prep(&mut s, &dev, frame(a, 0.1));
    let f = dev.s.borrow();
    assert_eq!(f.uploads.len(), 2);
    assert_eq!(f.uploads[0], f.uploads[1]);
}

#[test]
fn a_dropped_cube_serves_on_from_its_volume() {
    let dev = FakeDevice::new(1);
    let mut s = LutState::fresh(0);
    let a = load(&mut s, "a", 2);
    let o = prep(&mut s, &dev, frame(a, 0.0));
    s.drop_cube(a);
    assert_eq!(prep(&mut s, &dev, frame(a, 0.1)), o);
    s.clear();
    assert_eq!(prep(&mut s, &dev, frame(a, 0.2)), o);
}

#[test]
fn lanes_keep_their_own_volumes() {
    let dev = FakeDevice::new(1);
    let mut s = LutState::fresh(0);
    let a = load(&mut s, "a", 2);
    let live = prep(&mut s, &dev, frame(a, 0.0));
    let check = prep(&mut s, &dev, LutFrame { lane: LANE_CHECK, content_gen: 7, ..frame(a, 0.0) });
    assert_ne!(live.cur, check.cur);
    s.release(&dev, LANE_CHECK);
    assert_eq!(dev.live("image"), 1);
    assert_eq!(prep(&mut s, &dev, frame(a, 0.1)), live);
    s.drop_on(&dev);
    assert_eq!(dev.live("image"), 0);
}

#[test]
fn a_new_device_starts_over_without_destroying() {
    let dev = FakeDevice::new(1);
    let mut s = LutState::fresh(0);
    let a = load(&mut s, "a", 2);
    prep(&mut s, &dev, frame(a, 0.0));
    s.forget(1);
    let other = FakeDevice::new(2);
    assert_eq!(prep(&mut s, &other, frame(a, 0.1)).status, status::READY);
    assert_eq!((dev.live("image"), other.live("image")), (1, 1));
}

fn edit_to(s: &mut LutState, n: usize) -> Vec<u8> {
    let (d, mut texels) = decode(&cube_text(n), KIND_CUBE);
    let kept = texels.clone();
    s.edit(&d, &mut texels);
    kept
}

#[test]
fn the_edited_cube_is_written_over_its_own_volume_once_a_change() {
    let dev = FakeDevice::new(1);
    let mut s = LutState::fresh(0);
    let want = LutFrame { fade: 0.0, ..frame(EDIT, 0.0) };
    assert_eq!(prep(&mut s, &dev, want).status, status::IDLE, "nothing edited yet");
    let first = edit_to(&mut s, 3);
    let o = prep(&mut s, &dev, want);
    assert_eq!((o.status, o.cur_scale_w[3], o.prev.is_null()), (status::READY, 1.0, true));
    prep(&mut s, &dev, want);
    // the same size with other numbers in it: written into the image it has, at full weight at once
    let (d, _) = decode(&cube_text(3), KIND_CUBE);
    let mut second = first.iter().rev().copied().collect::<Vec<u8>>();
    let sent = second.clone();
    s.edit(&d, &mut second);
    assert_eq!(second, first, "the old buffer comes back for the next bake");
    assert_eq!(prep(&mut s, &dev, LutFrame { now: 0.1, ..want }), o);
    prep(&mut s, &dev, LutFrame { now: 0.2, ..want });
    let f = dev.s.borrow();
    assert_eq!(f.uploads.iter().map(|u| (u.0, &u.1)).collect::<Vec<_>>(), [(o.cur.0, &first), (o.cur.0, &sent)]);
    assert_eq!(f.images.len(), 1);
}

#[test]
fn a_refused_edited_cube_is_asked_for_again_at_the_next_change() {
    let dev = FakeDevice::new(1);
    let mut s = LutState::fresh(0);
    edit_to(&mut s, 2);
    dev.refuse("vk lut photo mode", Refusal::Unsupported);
    let last = LutFrame { last_try: 1, ..frame(EDIT, 0.0) };
    assert_eq!(prep(&mut s, &dev, last).status, status::IDLE);
    dev.s.borrow_mut().refuse.clear();
    assert_eq!(prep(&mut s, &dev, frame(EDIT, 0.1)).status, status::IDLE, "the same look is not asked for twice");
    edit_to(&mut s, 2);
    assert_eq!(prep(&mut s, &dev, frame(EDIT, 0.2)).status, status::READY);
}

#[test]
fn the_edited_cube_outlives_the_content_and_takes_another_size() {
    let dev = FakeDevice::new(1);
    let mut s = LutState::fresh(0);
    edit_to(&mut s, 2);
    prep(&mut s, &dev, frame(EDIT, 0.0));
    s.clear();
    let o = prep(&mut s, &dev, LutFrame { content_gen: 2, ..frame(EDIT, 0.1) });
    assert_eq!((o.status, dev.live("image")), (status::READY, 1));
    edit_to(&mut s, 4);
    let o = prep(&mut s, &dev, LutFrame { content_gen: 2, ..frame(EDIT, 0.2) });
    assert_eq!((o.status, o.cur_scale_w[0], dev.live("image")), (status::READY, 0.75, 1));
    dev.s.borrow_mut().moved = true;
    prep(&mut s, &dev, LutFrame { content_gen: 2, ..frame(EDIT, 0.3) });
    assert_eq!(dev.s.borrow().uploads.last().unwrap().1.len(), 64 * TEXEL_BYTES);
    // each lane notices the change for itself
    edit_to(&mut s, 4);
    let n = dev.s.borrow().uploads.len();
    prep(&mut s, &dev, LutFrame { content_gen: 2, ..frame(EDIT, 0.4) });
    prep(&mut s, &dev, LutFrame { lane: LANE_CHECK, ..frame(EDIT, 0.4) });
    assert_eq!(dev.s.borrow().uploads.len(), n + 2);
}

#[test]
fn a_bad_asset_names_nothing() {
    let mut s = LutState::fresh(0);
    let (d, texels) = decode(b"LUT_3D_SIZE 2\n", KIND_CUBE);
    assert_ne!(d.err, 0);
    assert_eq!(s.insert(b"x", &d, texels), 0);
}

#[test]
fn mirrors_keep_their_sizes() {
    assert_eq!(core::mem::size_of::<LutFrame>(), 32);
    assert_eq!(core::mem::size_of::<LutOut>(), 76);
    assert_eq!(core::mem::size_of::<LutLoadOut>(), 52);
    assert_eq!(core::mem::size_of::<LutDecodeOut>(), 48);
}
