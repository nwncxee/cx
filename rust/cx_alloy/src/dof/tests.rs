//! The pass against a fake device: what it makes, what it records, how the focus moves and what a read brings back.
//! The dispatch's terms are held to the C# `DepthOfField.Command` it replaced, written out here.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use cx_core::alloy::pass::dof::{BLUR_FRACTION, FOCUS_DYNAMIC, FOCUS_MOUSE, FOCUS_PITCH, FOCUS_PLAYER};
use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

#[derive(Debug, PartialEq)]
enum Seen {
    Label(String),
    End,
    Dof(DofCmd),
    Copy(CopyToBufferCmd),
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
            Cmd::DepthOfField(d) => Seen::Dof(d),
            Cmd::CopyImageToBuffer(c) => Seen::Copy(c),
            other => panic!("unexpected {other:?}"),
        });
    }
    out
}

const KNOBS: Knobs = Knobs { focus: FOCUS_PLAYER, dead_zone: 3.0, never_blur: false };

fn scene(cam_dist: f32, pitch_deg: f32) -> Scene {
    Scene { cam_dist, pitch_deg, ..Scene::default() }
}

fn frame(w: i32, h: i32) -> DofFrame {
    DofFrame {
        color: ImageId(100),
        depth: ImageId(101),
        w,
        h,
        near: 0.1,
        far: 100.0,
        dt: 1.0 / 60.0,
        scene: scene(8.0, 70.0),
        display: [w, h],
        depth_size: [w, h],
        last_try: 0,
        ..DofFrame::default()
    }
}

fn recorded(s: &mut DofState, dev: &FakeDevice, f: &DofFrame, k: &Knobs, amount: f32) -> DofOut {
    let mut o = DofOut::default();
    s.record(dev, f, k, amount, None, &mut o);
    o
}

fn asked(s: &mut DofState, dev: &FakeDevice, f: &DofFrame, focus: i32) -> DofOut {
    let mut o = DofOut::default();
    s.ask(dev, f, focus, &mut o);
    o
}

#[test]
fn the_mirrors_keep_their_sizes() {
    assert_eq!((size_of::<DofFrame>(), size_of::<DofOut>(), size_of::<Scene>()), (92, 64, 28));
}

#[test]
fn records_one_labelled_dispatch_in_the_terms_the_csharp_command_gave() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = DofState::fresh(0);
    let mut f = frame(640, 360);
    f.jitter_uv = [0.25, -0.5];
    let o = recorded(&mut s, &dev, &f, &KNOBS, 2.0);
    assert_eq!(o.status, status::RECORDED);
    assert!(dev.has("vk dof output"));
    let (_, d, alias) = dev.s.borrow().images[0].clone();
    assert_eq!((d.w, d.h, d.fmt, alias.as_str()), (640, 360, Format::Rgba16F as u8, ""));
    assert_eq!(d.usage, (ImageUse::SAMPLED | ImageUse::STORAGE | ImageUse::COLOR_TARGET | ImageUse::COPY_SRC).bits());
    // C#: new(color, depth, output, Dof.Amount.V / band.Reference * BlurFraction * height, band.Near, band.Far, a, b,
    // MinDistance, MaxDistance, jitterUv.X, jitterUv.Y), the band the focus rules give whole on a first frame
    let band = focus(&f.scene, &KNOBS);
    let (a, b) = ((100.0f64 * 0.1 / 99.9) as f32, (0.1f64 / 99.9) as f32);
    let want = DofCmd {
        color: ImageId(100),
        depth: ImageId(101),
        output: o.cmd.output,
        coc_scale: 2.0 / band.reference * BLUR_FRACTION * 360.0,
        focus_near: band.near,
        focus_far: band.far,
        depth_a: a,
        depth_b: b,
        depth_min: 5.0,
        depth_max: 45.0,
        jitter_uv_x: 0.25,
        jitter_uv_y: -0.5,
    };
    assert_eq!(o.cmd, want);
    assert!(!o.cmd.output.is_null());
    assert_eq!(seen(o.bytes), vec![Seen::Label(String::from("depth of field")), Seen::Dof(want), Seen::End]);
}

#[test]
fn a_band_photo_mode_holds_is_taken_whole_and_reaches_a_close_up() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = DofState::fresh(0);
    let f = frame(64, 64);
    let _ = seen(recorded(&mut s, &dev, &f, &KNOBS, 1.0).bytes);
    let mut o = DofOut::default();
    s.record(&dev, &f, &KNOBS, 2.0, Some(held(2.0, 1.0)), &mut o);
    let _ = seen(o.bytes);
    assert_eq!((o.cmd.focus_near, o.cmd.focus_far, o.cmd.depth_min, o.cmd.depth_max), (1.5, 2.5, HELD_MIN, 45.0));
    assert_eq!(o.cmd.coc_scale, 2.0 / 2.0 * BLUR_FRACTION * 64.0);
}

#[test]
fn the_focus_eases_after_the_first_frame_and_a_revoke_takes_it_whole() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = DofState::fresh(0);
    let mut f = frame(64, 64);
    let near = recorded(&mut s, &dev, &f, &KNOBS, 1.0);
    let _ = seen(near.bytes);
    f.scene.cam_dist = 30.0;
    let step = recorded(&mut s, &dev, &f, &KNOBS, 1.0);
    let _ = seen(step.bytes);
    let whole = focus(&f.scene, &KNOBS).far;
    assert!(step.cmd.focus_far > near.cmd.focus_far && step.cmd.focus_far < whole, "one frame eases part of the way");
    s.revoke();
    let after = recorded(&mut s, &dev, &f, &KNOBS, 1.0);
    let _ = seen(after.bytes);
    assert_eq!(after.cmd.focus_far, whole);
    assert_eq!(dev.live("image"), 1, "the output is made once");
}

#[test]
fn a_full_heap_asks_for_room_and_a_refusal_on_the_last_try_fails() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    dev.refuse("vk dof output", Refusal::NoRoom);
    let mut s = DofState::fresh(0);
    let mut f = frame(64, 64);
    assert_eq!(recorded(&mut s, &dev, &f, &KNOBS, 1.0).status, status::NEED_ROOM);
    f.last_try = 1;
    let o = recorded(&mut s, &dev, &f, &KNOBS, 1.0);
    assert_eq!((o.status, o.why), (status::FAILED, why::OUTPUT));
    dev.s.borrow_mut().refuse.clear();
    assert_eq!(recorded(&mut s, &dev, &f, &KNOBS, 1.0).status, status::RECORDED);
    let _ = encoded::record(|_| {});
}

#[test]
fn a_new_size_remakes_the_output_and_drop_destroys_everything() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = DofState::fresh(0);
    let a = recorded(&mut s, &dev, &frame(64, 64), &KNOBS, 1.0);
    let b = recorded(&mut s, &dev, &frame(32, 32), &KNOBS, 1.0);
    assert_ne!(a.cmd.output, b.cmd.output);
    assert_eq!(dev.live("image"), 1);
    let _ = asked(&mut s, &dev, &frame(32, 32), FOCUS_MOUSE);
    assert_eq!(dev.live("buffer"), 1);
    s.drop_on(&dev);
    assert_eq!((dev.live("image"), dev.live("buffer")), (0, 0));
    let _ = encoded::record(|_| {});
}

#[test]
fn a_mouse_focus_reads_the_texel_under_it_once_at_a_time() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = DofState::fresh(0);
    let mut f = frame(200, 100);
    f.depth_size = [100, 50];
    f.mouse = [50, 20];
    assert_eq!(asked(&mut s, &dev, &f, FOCUS_PLAYER).status, status::IDLE, "Player reads nothing");
    assert_eq!(asked(&mut s, &dev, &f, FOCUS_PITCH).status, status::IDLE, "Pitch reads nothing");
    let o = asked(&mut s, &dev, &f, FOCUS_MOUSE);
    assert_eq!((o.status, o.ticket), (status::RECORDED, 1));
    assert!(dev.has("vk dof focus read"));
    let copies = seen(o.bytes);
    assert_eq!(copies.len(), 3);
    for (i, c) in copies.iter().enumerate() {
        let Seen::Copy(c) = c else { panic!("a copy") };
        let got = (c.src, c.from.x, c.from.y, c.w, c.h, c.dst, c.offset);
        assert_eq!(got, (f.depth, 25, 10, 1, 1, o.read, i as i64 * 4));
    }
    assert_eq!(asked(&mut s, &dev, &f, FOCUS_MOUSE).status, status::IDLE, "one read in flight");
    assert!(!s.landed(7, true, [0.5; 3]), "a stale read is not taken");
    // reversed depth of 8 m: (far * near / z - near) / (far - near)
    let d8 = (100.0 * 0.1 / 8.0 - 0.1) / 99.9;
    assert!(s.landed(1, true, [d8, d8, f32::NAN]));
    assert!((s.mouse_depth() - 8.0).abs() < 1e-3);
    assert_eq!(s.ahead[2], 0.0, "a read with no distance keeps the last");
    f.scene.dialog = 1;
    assert_eq!(asked(&mut s, &dev, &f, FOCUS_DYNAMIC).status, status::IDLE, "a conversation reads nothing");
}

#[test]
fn context_loss_starts_the_focus_over_and_keeps_the_device_objects() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = DofState::fresh(0);
    let f = frame(64, 64);
    let r = recorded(&mut s, &dev, &f, &KNOBS, 1.0);
    let _ = seen(r.bytes);
    let a = asked(&mut s, &dev, &f, FOCUS_MOUSE);
    let _ = seen(a.bytes);
    s.reset();
    assert!(!s.landed(a.ticket, true, [0.5; 3]), "a read from before is not heard");
    assert!(!s.has_band && s.mouse_depth() == 0.0);
    let again = asked(&mut s, &dev, &f, FOCUS_MOUSE);
    let _ = seen(again.bytes);
    assert_eq!((again.status, again.read), (status::RECORDED, a.read), "the read buffer is kept");
    let r2 = recorded(&mut s, &dev, &f, &KNOBS, 1.0);
    let _ = seen(r2.bytes);
    assert_eq!(r2.cmd.output, r.cmd.output, "the output is kept");
    assert_eq!((dev.live("image"), dev.live("buffer")), (1, 1));
}

#[test]
fn the_live_frame_focuses_on_what_landed() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = DofState::fresh(0);
    let mut f = frame(64, 64);
    let k = Knobs { focus: FOCUS_MOUSE, ..KNOBS };
    let o = asked(&mut s, &dev, &f, FOCUS_MOUSE);
    let _ = seen(o.bytes);
    let d30 = (100.0 * 0.1 / 30.0 - 0.1) / 99.9;
    assert!(s.landed(o.ticket, true, [d30; 3]));
    f.landed = 1;
    let r = recorded(&mut s, &dev, &f, &k, 1.0);
    let _ = seen(r.bytes);
    // the mouse rule: the read plus a metre, then half the dead zone
    assert!((r.cmd.focus_far - 32.5).abs() < 0.01, "{}", r.cmd.focus_far);
}

#[test]
fn another_device_starts_over_and_its_end_forgets() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (one, two) = (FakeDevice::new(1), FakeDevice::new(2));
    let mut s = DofState::fresh(0);
    let a = recorded(&mut s, &one, &frame(64, 64), &KNOBS, 1.0);
    let b = recorded(&mut s, &two, &frame(64, 64), &KNOBS, 1.0);
    assert_eq!((one.live("image"), two.live("image")), (1, 1));
    assert_eq!((a.status, b.status), (status::RECORDED, status::RECORDED));
    s.forget(2);
    assert!(s.out.is_null());
    let _ = encoded::record(|_| {});
}
