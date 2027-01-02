//! The deferred path against a fake device: what it asks for, makes, uploads and dispatches, the counters' sample,
//! and how it answers a refusal.

use alloc::vec;
use alloc::vec::Vec;

use cx_core::alloy::pass::deferred::{SLOT_FILM, SLOT_WALK, STATS_PERIOD, SUN_BIT};
use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

fn frame() -> DeferredFrame {
    DeferredFrame { upload_gen: 1, cube_count: 0, mover_mode: 0, last_try: 1, ..DeferredFrame::default() }
}

fn targets(lights: i32) -> DeferredTargets {
    DeferredTargets { w: 100, h: 50, div: 2, lights, shadow_lights: 0, tiles_knob: 1, budget: 1, last_try: 1, ..DeferredTargets::default() }
}

fn load(s: &mut DeferredState, dev: &FakeDevice, need: u16) {
    for slot in 0..SLOTS as u8 {
        if need & (1 << slot) != 0 {
            assert_eq!(s.load_program(dev, slot, &[1; 8], &[], true), 0);
        }
    }
}

/// Begins a frame, loading what it asks for; the prologue's commands.
fn begin(s: &mut DeferredState, dev: &FakeDevice, f: &DeferredFrame, rig: &[f32], dyn_page: &[f32]) -> (DeferredBegin, Vec<Seen>) {
    let mut b = DeferredBegin::default();
    s.begin(dev, f, rig, dyn_page, &mut b);
    if b.out.status == status::NEED_PROGRAMS {
        load(s, dev, b.out.need);
        s.begin(dev, f, rig, dyn_page, &mut b);
    }
    let c = seen(b.out.bytes);
    (b, c)
}

#[derive(Debug, PartialEq, Clone)]
enum Seen {
    Update(u32, i64, usize),
    Zero(u32),
    Pipe(u32),
    Bind,
    Dispatch(i32, i32),
    Copy(u32, u32, i64),
    Label(alloc::string::String),
    EndLabel,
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
            Cmd::UpdateBuffer { head, bytes } => Seen::Update(head.buffer.0, head.offset, bytes.len()),
            Cmd::ZeroBuffer(z) => Seen::Zero(z.buffer.0),
            Cmd::SetPipeline(p) => Seen::Pipe(p.0),
            Cmd::BindSet { .. } => Seen::Bind,
            Cmd::Dispatch(d) => Seen::Dispatch(d.x, d.y),
            Cmd::CopyBuffer(c) => Seen::Copy(c.src.0, c.dst.0, c.bytes),
            Cmd::BeginLabel(l) => Seen::Label(alloc::string::String::from(l)),
            Cmd::EndLabel => Seen::EndLabel,
            Cmd::End => break,
            other => panic!("unexpected {other:?}"),
        });
    }
    v
}

fn labels(c: &[Seen]) -> Vec<&str> {
    c.iter().filter_map(|s| if let Seen::Label(l) = s { Some(l.as_str()) } else { None }).collect()
}

fn dispatches(c: &[Seen]) -> Vec<(i32, i32)> {
    c.iter().filter_map(|s| if let Seen::Dispatch(x, y) = s { Some((*x, *y)) } else { None }).collect()
}

/// One light record whose code puts a static light in cube slot `slot`.
fn static_light(slot: i32) -> [f32; 8] {
    [0.0, 0.0, 0.0, 5.0, 1.0, 1.0, 1.0, (256 + slot) as f32]
}

fn bind() -> Bindings<'static> {
    Bindings::default()
}

#[test]
fn the_first_frame_asks_for_the_base_stages_then_makes_the_counters_block_and_records() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = DeferredState::fresh(0);
    let mut b = DeferredBegin::default();
    s.begin(&dev, &frame(), &[], &[], &mut b);
    assert_eq!((b.out.status, b.out.need), (status::NEED_PROGRAMS, BASE));
    load(&mut s, &dev, b.out.need);
    let rig = static_light(0);
    s.begin(&dev, &frame(), &rig, &[], &mut b);
    assert_eq!((b.out.status, b.out.ready, b.walk, b.film), (status::READY, BASE, SLOT_WALK, SLOT_FILM));
    for l in ["vk deferred stats", "vk deferred stats readback", "vk deferred block", "vk light records"] {
        assert!(dev.has(l), "{l}");
    }
    let ids = b.out.ids;
    assert_eq!(
        seen(b.out.bytes),
        vec![Seen::Zero(ids.stats.0), Seen::Zero(ids.lights.0), Seen::Update(ids.lights.0, 0, 32)],
        "the fresh counters and records zeroed, then the records up"
    );
    assert_eq!(b.slot_light[0], 0.0);
    assert_eq!(b.slot_light[1], -1.0);
}

#[test]
fn the_records_go_up_once_per_generation() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = DeferredState::fresh(0);
    let rig = [static_light(0), static_light(1)].concat();
    let (b, _) = begin(&mut s, &dev, &frame(), &rig, &[]);
    assert_eq!(b.out.status, status::READY);
    let (b, c) = begin(&mut s, &dev, &frame(), &rig, &[]);
    assert_eq!((b.out.status, b.out.bytes, c.len()), (status::READY, 0, 0), "nothing owed");
    let (b, c) = begin(&mut s, &dev, &DeferredFrame { upload_gen: 2, ..frame() }, &rig, &[]);
    assert_eq!(c, vec![Seen::Update(b.out.ids.lights.0, 0, 64)]);
    // a denser area grows the buffer: made again and zeroed
    let old = b.out.ids.lights;
    let big = [static_light(0); 20].concat();
    let (b, c) = begin(&mut s, &dev, &DeferredFrame { upload_gen: 3, ..frame() }, &big, &[]);
    assert_ne!(b.out.ids.lights, old);
    assert_eq!(c, vec![Seen::Zero(b.out.ids.lights.0), Seen::Update(b.out.ids.lights.0, 0, 640)]);
    assert_eq!(dev.live("buffer"), 4);
}

#[test]
fn light_rig_alone_uploads_without_building_a_stage() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = DeferredState::fresh(0);
    let rig = static_light(0);
    let o = s.light_rig(&dev, bytemuck::cast_slice(&rig), 4, true);
    assert_eq!(o.status, status::RECORDED);
    assert_eq!(seen(o.bytes), vec![Seen::Zero(o.ids.lights.0), Seen::Update(o.ids.lights.0, 0, 32)]);
    assert_eq!(dev.live("pipeline"), 0);
    let o = s.light_rig(&dev, bytemuck::cast_slice(&rig), 4, true);
    assert_eq!((o.status, o.bytes), (status::RECORDED, 0));
    let o = s.block(&dev, true);
    assert_eq!(o.status, status::READY);
    assert!(!o.ids.block.is_null());
}

#[test]
fn a_frame_without_point_light_or_sun_runs_nothing() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = DeferredState::fresh(0);
    begin(&mut s, &dev, &frame(), &[], &[]);
    let mut p = DeferredPlan::default();
    s.targets(&dev, &targets(0), &mut p);
    assert_eq!(p.out.status, status::IDLE);
    assert_eq!(dev.live("image"), 0);
    let mut o = DeferredOut::default();
    s.head(&DeferredView::default(), None, &mut o);
    assert_eq!(o.status, status::FAILED, "no frame targeted");
}

#[test]
fn the_point_lights_frame_makes_its_targets_and_dispatches_in_order() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = DeferredState::fresh(0);
    // a static light in slot 0 with a dynamic page: the debt runs
    let rig = static_light(0);
    let f = DeferredFrame { cube_count: 1, cubes_fresh: 1, mover_mode: 1, ..frame() };
    let (b, _) = begin(&mut s, &dev, &f, &rig, &[1.0]);
    assert_eq!(b.debt, 1);
    let mut p = DeferredPlan::default();
    let t = DeferredTargets { shadow_lights: 1, film: 1, reader: 1, ..targets(1) };
    s.targets(&dev, &t, &mut p);
    assert_eq!(p.out.status, status::READY);
    assert_eq!((p.any_point, p.shadow_on, p.record, p.film, p.sun), (1, 1, 1, 1, 0));
    assert_eq!((p.rw, p.rh, p.sh_res, p.tiles), (50, 25, 2, 2));
    assert_eq!(p.light_record, p.out.ids.light_rec);
    {
        let st = dev.s.borrow();
        let img = |l: &str| st.images.iter().find(|i| i.0 == l).cloned().unwrap();
        assert_eq!((img("vk light record").1.w, img("vk light record").1.h), (100, 50));
        assert_eq!(img("vk light record").1.fmt, Format::Rgba32Ui as u8);
        assert_eq!((img("vk mover occlusion").1.w, img("vk mover occlusion").1.h), (50, 25));
        assert_eq!(img("vk mover occlusion").1.fmt, Format::Rg16F as u8);
        assert_eq!((img("vk shadow record").1.w, img("vk shadow record").1.fmt), (50, Format::Rgba8 as u8));
        assert_eq!(img("vk shadow record key").2, LANE_SMALL);
        assert_eq!(img("vk shadow record key").1.fmt, Format::Rg32Ui as u8);
        assert!(!st.images.iter().any(|i| i.0 == "vk unused light record"));
    }
    let mut o = DeferredOut::default();
    s.head(&DeferredView { rect: [0, 0, 100, 50], ..DeferredView::default() }, None, &mut o);
    assert_eq!(o.status, status::RECORDED);
    let c = seen(o.bytes);
    assert_eq!(c, vec![Seen::Update(o.ids.block.0, 0, 256)], "the block alone: no sun, no sample");
    let b = bind();
    s.tail(Some(&b), Some(&b), Some(&b), Some(&b), &mut o);
    assert_eq!((o.status, o.binds, o.wrote, o.stats_gen), (status::RECORDED, 4, 1, 0));
    let c = seen(o.bytes);
    assert_eq!(labels(&c), ["def shadow", "def debt", "def walk", "def film"]);
    assert_eq!(dispatches(&c), [(7, 4), (4, 2), (7, 4), (7, 4)]);
    // the same frame again keeps every target
    let before = dev.live("image");
    begin(&mut s, &dev, &f, &rig, &[1.0]);
    s.targets(&dev, &t, &mut p);
    assert_eq!(dev.live("image"), before);
}

#[test]
fn a_frame_without_a_reader_writes_the_stand_in() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = DeferredState::fresh(0);
    begin(&mut s, &dev, &frame(), &[], &[]);
    let mut p = DeferredPlan::default();
    s.targets(&dev, &targets(3), &mut p);
    assert_eq!((p.out.status, p.record, p.shadow_on, p.sh_res), (status::READY, 0, 0, 0));
    assert_eq!(p.light_record, p.out.ids.unused);
    assert!(dev.has("vk unused light record"));
    assert!(!dev.has("vk light record"));
    let mut o = DeferredOut::default();
    s.head(&DeferredView::default(), None, &mut o);
    let _ = seen(o.bytes);
    let b = bind();
    s.tail(None, None, Some(&b), None, &mut o);
    assert_eq!((o.status, o.binds, o.wrote), (status::RECORDED, 1, 0));
    assert_eq!(labels(&seen(o.bytes)), ["def walk"]);
}

#[test]
fn a_missing_binding_records_nothing() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = DeferredState::fresh(0);
    begin(&mut s, &dev, &frame(), &[], &[]);
    let mut p = DeferredPlan::default();
    s.targets(&dev, &DeferredTargets { film: 1, ..targets(3) }, &mut p);
    let mut o = DeferredOut::default();
    s.head(&DeferredView::default(), None, &mut o);
    let _ = seen(o.bytes);
    let b = bind();
    s.tail(None, None, Some(&b), None, &mut o);
    assert_eq!(o.status, status::FAILED, "the film runs and has no bindings");
}

#[test]
fn the_sun_runs_alone_when_no_point_light_needs_the_records() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = DeferredState::fresh(0);
    let o = s.ensure(&dev, BASE | SUN_BIT, true, true);
    assert_eq!((o.status, o.need), (status::NEED_PROGRAMS, BASE | SUN_BIT));
    load(&mut s, &dev, o.need);
    assert_eq!(s.ensure(&dev, BASE | SUN_BIT, true, true).ready, BASE | SUN_BIT);
    begin(&mut s, &dev, &frame(), &[], &[]);
    let mut p = DeferredPlan::default();
    s.targets(&dev, &DeferredTargets { sun: 1, ..targets(0) }, &mut p);
    assert_eq!((p.out.status, p.any_point, p.sun), (status::READY, 0, 1));
    assert_eq!(dev.live("image"), 0);
    let mut o = DeferredOut::default();
    s.head(&DeferredView::default(), None, &mut o);
    assert_eq!(o.status, status::FAILED, "the sun runs and has no bindings");
    begin(&mut s, &dev, &frame(), &[], &[]);
    s.targets(&dev, &DeferredTargets { sun: 1, ..targets(0) }, &mut p);
    let b = bind();
    s.head(&DeferredView::default(), Some(&b), &mut o);
    assert_eq!((o.status, o.binds), (status::RECORDED, 1));
    let c = seen(o.bytes);
    assert_eq!(labels(&c), ["deferred sun"]);
    assert_eq!(dispatches(&c), [(7, 4)]);
    s.tail(None, None, None, None, &mut o);
    assert_eq!(o.status, status::IDLE);
}

#[test]
fn every_three_hundredth_frame_zeroes_and_copies_the_counters_and_reads_the_walk_back() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = DeferredState::fresh(0);
    let mut sample_gen = 0;
    for n in 1..=STATS_PERIOD {
        let (b, _) = begin(&mut s, &dev, &frame(), &[], &[]);
        assert_eq!(b.sample, u8::from(n == STATS_PERIOD));
        let mut p = DeferredPlan::default();
        s.targets(&dev, &targets(2), &mut p);
        let mut o = DeferredOut::default();
        s.head(&DeferredView::default(), None, &mut o);
        let c = seen(o.bytes);
        assert_eq!(c.contains(&Seen::Zero(o.ids.stats.0)), n == STATS_PERIOD);
        let bd = bind();
        s.tail(None, None, Some(&bd), None, &mut o);
        let c = seen(o.bytes);
        let copied = c.iter().any(|x| matches!(x, Seen::Copy(_, _, 48)));
        assert_eq!(copied, n == STATS_PERIOD);
        if copied {
            sample_gen = o.stats_gen;
        }
    }
    assert_eq!(sample_gen, STATS_PERIOD);
    // a stale sample is ignored; the right one lands
    s.stats_landed(sample_gen + 1, true, |_, _| panic!("not read"));
    s.stats_landed(sample_gen, true, |_, dst| {
        let w: &mut [u32] = bytemuck::cast_slice_mut(dst);
        w[WALK_WORD] = 10;
        w[WALK_WORD + 1] = 20;
        w[WALK_WORD + 2] = 3;
        true
    });
    assert_eq!(s.walked(), [10, 20, 3]);
    s.stats_landed(sample_gen, true, |_, _| panic!("landed twice"));
}

#[test]
fn a_refused_base_stage_stands_the_path_down_until_a_reload() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = DeferredState::fresh(0);
    dev.refuse("vk deferred walk", Refusal::Driver);
    let o = s.ensure(&dev, BASE, true, true);
    assert_eq!(s.load_program(&dev, SLOT_SHADOW, &[1; 8], &[], true), 0);
    assert_ne!(s.load_program(&dev, SLOT_WALK, &[1; 8], &[], false), 0);
    assert_eq!(s.ensure(&dev, BASE, true, true).need, 0b1110, "a refusal with text left to try asks again");
    assert_ne!(s.load_program(&dev, SLOT_WALK, &[1; 8], &[], true), 0);
    assert_eq!(o.status, status::NEED_PROGRAMS);
    assert_eq!(s.ensure(&dev, BASE, true, true).status, status::FAILED);
    assert_eq!(dev.live("pipeline"), 0, "the built stages went with it");
    let mut b = DeferredBegin::default();
    s.begin(&dev, &frame(), &[], &[], &mut b);
    assert_eq!(b.out.status, status::FAILED);
    s.drop_programs(&dev);
    dev.s.borrow_mut().refuse.clear();
    let (b, _) = begin(&mut s, &dev, &frame(), &[], &[]);
    assert_eq!(b.out.status, status::READY);
}

#[test]
fn a_refused_optional_stage_keeps_the_shipped_walk() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = DeferredState::fresh(0);
    dev.refuse("vk deferred film with wave lockstep", Refusal::Driver);
    let f = DeferredFrame { wave_ops: 1, wave_knob: 1, escape: 1, ..frame() };
    let mut b = DeferredBegin::default();
    s.begin(&dev, &f, &[], &[], &mut b);
    assert_eq!(b.out.need, BASE | (1 << SLOT_INLOOP) | (1 << SLOT_WAVE) | (1 << SLOT_WAVE_FILM));
    for slot in 0..SLOTS as u8 {
        let r = s.load_program(&dev, slot, &[1; 8], &[], true);
        assert_eq!(r == 0, slot != SLOT_WAVE_FILM, "slot {slot}");
    }
    s.begin(&dev, &f, &[], &[], &mut b);
    assert_eq!(b.out.status, status::READY);
    assert_eq!((b.walk, b.film), (SLOT_INLOOP, SLOT_FILM), "the pair goes together; the escape taps every light");
    assert!(!dev.has("vk deferred walk with wave lockstep"));
    let (b, _) = begin(&mut s, &dev, &DeferredFrame { escape: 0, ..f }, &[], &[]);
    assert_eq!((b.walk, b.film), (SLOT_WALK, SLOT_FILM));
}

#[test]
fn the_wave_pair_walks_when_both_built() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = DeferredState::fresh(0);
    let (b, _) = begin(&mut s, &dev, &DeferredFrame { wave_ops: 1, wave_knob: 1, ..frame() }, &[], &[]);
    assert_eq!((b.walk, b.film), (SLOT_WAVE, SLOT_WAVE_FILM));
}

/// A frame with skin or strands asks for the walk that lights them and for no other; cloth, which every walk lights, for none. What
/// the G-buffer may hold is in the block, and a walk that did not build leaves the frame the one it had.
#[test]
fn a_frame_with_skin_or_strands_takes_the_walk_that_lights_them() {
    let _serial = TEST_SERIAL.lock();
    let [cloth, skin, strand] = [kind::CLOTH, kind::SKIN, kind::STRAND].map(kind::bit);
    for (kinds, wave, walk) in [
        (0, 1, SLOT_WAVE),
        (cloth, 0, SLOT_WALK),
        (skin, 0, SLOT_KIND),
        (strand | cloth, 1, SLOT_KIND_WAVE),
    ] {
        let dev = FakeDevice::new(1);
        let mut s = DeferredState::fresh(0);
        let f = DeferredFrame { kinds, wave_ops: wave, wave_knob: 1, ..frame() };
        let (b, _) = begin(&mut s, &dev, &f, &[], &[]);
        assert_eq!(b.walk, walk, "{kinds}");
        let built = b.out.ready & (1 << SLOT_KIND | 1 << SLOT_KIND_WAVE);
        assert_eq!(built, (1 << walk) & (1 << SLOT_KIND | 1 << SLOT_KIND_WAVE), "{kinds}");
    }
    let dev = FakeDevice::new(1);
    dev.refuse("vk deferred walk for skin and strands", Refusal::Driver);
    let mut s = DeferredState::fresh(0);
    let (f, mut b) = (DeferredFrame { kinds: skin, ..frame() }, DeferredBegin::default());
    s.begin(&dev, &f, &[], &[], &mut b);
    assert_eq!(b.out.need, BASE | 1 << SLOT_KIND);
    load(&mut s, &dev, BASE);
    assert_ne!(s.load_program(&dev, SLOT_KIND, &[1; 8], &[], true), 0);
    s.begin(&dev, &f, &[], &[], &mut b);
    assert_eq!((b.out.status, b.walk), (status::READY, SLOT_WALK), "the surface keeps the light it has without a mark");
}

#[test]
fn a_target_without_room_asks_for_it_and_a_refused_one_stands_down() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = DeferredState::fresh(0);
    begin(&mut s, &dev, &frame(), &[], &[]);
    dev.refuse("vk light record", Refusal::NoRoom);
    let mut p = DeferredPlan::default();
    let t = DeferredTargets { reader: 1, last_try: 0, ..targets(2) };
    s.targets(&dev, &t, &mut p);
    assert_eq!(p.out.status, status::NEED_ROOM);
    s.targets(&dev, &DeferredTargets { last_try: 1, ..t }, &mut p);
    assert_eq!(p.out.status, status::FAILED);
    let mut b = DeferredBegin::default();
    s.begin(&dev, &frame(), &[], &[], &mut b);
    assert_eq!(b.out.status, status::FAILED);
}

#[test]
fn a_refused_light_buffer_stands_down() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = DeferredState::fresh(0);
    dev.refuse("vk light records", Refusal::Driver);
    let (b, _) = begin(&mut s, &dev, &frame(), &[], &[]);
    assert_eq!(b.out.status, status::FAILED);
    assert_eq!(s.ensure(&dev, BASE, true, true).status, status::FAILED);
}

#[test]
fn a_new_device_starts_over_and_forget_lets_go() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = DeferredState::fresh(0);
    begin(&mut s, &dev, &frame(), &[], &[]);
    let other = FakeDevice::new(2);
    let mut b = DeferredBegin::default();
    s.begin(&other, &frame(), &[], &[], &mut b);
    assert_eq!(b.out.status, status::NEED_PROGRAMS);
    s.forget(2);
    assert_eq!(s.key, 0);
}

#[test]
fn the_block_is_std140() {
    assert_eq!(size_of::<DeferredBlock>(), 256);
    assert_eq!(core::mem::offset_of!(DeferredBlock, eye), 192);
    assert_eq!(core::mem::offset_of!(DeferredBlock, tiles), 204);
    assert_eq!(core::mem::offset_of!(DeferredBlock, rect), 208);
    assert_eq!(core::mem::offset_of!(DeferredBlock, sh_size), 224);
    assert_eq!(core::mem::offset_of!(DeferredBlock, light_count), 232);
    assert_eq!(core::mem::offset_of!(DeferredBlock, sh_res), 236);
    assert_eq!(core::mem::offset_of!(DeferredBlock, layers), 240);
}
