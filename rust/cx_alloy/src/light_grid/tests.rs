//! The light grid against a fake device: what the build and the volume ask for, make, zero, send and dispatch, and
//! how they answer a refusal and a new device.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::TEST_SERIAL;
use crate::fake::FakeDevice;

fn cluster_frame() -> ClusterFrame {
    ClusterFrame {
        clusters: 16 * 9 * 24,
        head_words: 3,
        cap: 64,
        group: 64,
        mover_floats: 8,
        grid: [16, 9, 24],
        lights: 5,
        ran: 1,
        last_try: 1,
        _pad: [0; 10],
    }
}

fn volume_frame(baked: i32) -> VolumeFrame {
    VolumeFrame { key: [7; 10], dims: [20, 9, 17], live: 3, baked, cell_bits: 2.0f32.to_bits(), last_try: 1, ..VolumeFrame::default() }
}

#[derive(Debug, PartialEq, Clone)]
enum Seen {
    Update(u32, usize),
    Zero(u32),
    Pipe(u32),
    Bind,
    Dispatch(i32, i32, i32),
    Read(u32),
    Label,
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
            Cmd::UpdateBuffer { head, bytes } => Seen::Update(head.buffer.0, bytes.len()),
            Cmd::ZeroBuffer(z) => Seen::Zero(z.buffer.0),
            Cmd::SetPipeline(p) => Seen::Pipe(p.0),
            Cmd::BindSet { .. } => Seen::Bind,
            Cmd::Dispatch(d) => Seen::Dispatch(d.x, d.y, d.z),
            Cmd::ReadImages { images, .. } => Seen::Read(images[0].0),
            Cmd::BeginLabel(_) => Seen::Label,
            Cmd::EndLabel => Seen::EndLabel,
            Cmd::End => break,
            other => panic!("unexpected {other:?}"),
        });
    }
    v
}

const NO_BINDS: Bindings<'static> = Bindings { uniforms: &[], storage: &[], sampled: &[], storage_images: &[] };

/// Begins a build, loading the stage when asked.
fn begin(s: &mut LightGridState, dev: &FakeDevice, f: &ClusterFrame) -> LightGridOut {
    let mut o = LightGridOut::default();
    s.cluster_begin(dev, f, &mut o);
    if o.status == status::NEED_PROGRAMS {
        assert_eq!(o.need, 1 << SLOT_CLUSTER);
        assert_eq!(s.load_program(dev, SLOT_CLUSTER, &[1; 8], &[], true), 0);
        o = LightGridOut::default();
        s.cluster_begin(dev, f, &mut o);
    }
    o
}

fn record(s: &mut LightGridState, movers: &[f32], generation: i32) -> (LightGridOut, Vec<Seen>) {
    let mut o = LightGridOut::default();
    s.cluster_record(&NO_BINDS, movers, generation, &mut o);
    let c = seen(o.bytes);
    (o, c)
}

#[test]
fn the_first_build_zeroes_the_table_and_sends_the_movers_once() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = LightGridState::fresh(0);
    let f = cluster_frame();
    let o = begin(&mut s, &dev, &f);
    assert_eq!(o.status, status::READY);
    assert_eq!(dev.live("buffer"), 4);
    assert_eq!(s.view().fresh, 0, "the table is nobody's until the build records");
    let movers = [1.0f32; 8];
    let (o, c) = record(&mut s, &movers, 1);
    assert_eq!(o.status, status::RECORDED);
    let v = s.view();
    assert_eq!(
        c,
        vec![
            Seen::Zero(v.counts.0),
            Seen::Zero(v.idx.0),
            Seen::Zero(v.stats.0),
            Seen::Update(v.movers.0, 32),
            Seen::Pipe(c.iter().find_map(|x| if let Seen::Pipe(p) = x { Some(*p) } else { None }).unwrap()),
            Seen::Bind,
            Seen::Dispatch(groups(16 * 9 * 24, 64), 1, 1),
        ]
    );
    assert_eq!(v.fresh, 1);

    // the next frame: no zero, no resend at the same generation, nothing made
    assert_eq!(begin(&mut s, &dev, &f).status, status::READY);
    assert_eq!(s.view().fresh, 0);
    let (_, c) = record(&mut s, &movers, 1);
    assert!(matches!(c.as_slice(), [Seen::Pipe(_), Seen::Bind, Seen::Dispatch(..)]), "{c:?}");
    assert_eq!(dev.live("buffer"), 4);

    // a new generation is sent again
    assert_eq!(begin(&mut s, &dev, &f).status, status::READY);
    let (_, c) = record(&mut s, &movers, 2);
    assert_eq!(c[0], Seen::Update(v.movers.0, 32));
}

#[test]
fn a_frame_the_rig_did_not_build_leaves_the_readers_on_the_stand_in() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = LightGridState::fresh(0);
    let mut f = cluster_frame();
    assert_eq!(begin(&mut s, &dev, &f).status, status::READY);
    record(&mut s, &[0.0; 8], 1);
    assert_eq!(s.view().fresh, 1);
    f.ran = 0;
    assert_eq!(begin(&mut s, &dev, &f).status, status::IDLE);
    assert_eq!(s.view().fresh, 0);
    let (o, _) = record(&mut s, &[0.0; 8], 1);
    assert_eq!(o.status, status::IDLE, "no record without a ready begin");
}

#[test]
fn a_refused_stage_or_table_stands_the_build_down_until_a_reload() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = LightGridState::fresh(0);
    let f = cluster_frame();
    let mut o = LightGridOut::default();
    s.cluster_begin(&dev, &f, &mut o);
    assert_eq!(o.status, status::NEED_PROGRAMS);
    assert_ne!(s.load_program(&dev, SLOT_CLUSTER, &[], &[], true), 0);
    s.cluster_begin(&dev, &f, &mut o);
    assert_eq!(o.status, status::FAILED);
    s.drop_programs(&dev);
    assert_eq!(begin(&mut s, &dev, &f).status, status::READY);

    // a table the device refuses for good: none of it is kept
    let dev2 = FakeDevice::new(2);
    dev2.refuse("vk froxel indices", Refusal::BadArg);
    let o = begin(&mut s, &dev2, &f);
    assert_eq!(o.status, status::FAILED);
    assert_eq!(dev2.live("buffer"), 0);
    assert_eq!(s.view().counts, BufferId::NULL);
}

#[test]
fn room_is_asked_for_before_the_last_try() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    dev.refuse("vk froxel indices", Refusal::NoRoom);
    let mut s = LightGridState::fresh(0);
    let mut f = cluster_frame();
    f.last_try = 0;
    assert_eq!(begin(&mut s, &dev, &f).status, status::NEED_ROOM);
    assert_eq!(dev.live("buffer"), 1, "what was made is kept for the next try");
}

#[test]
fn a_new_device_starts_over() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (a, b) = (FakeDevice::new(1), FakeDevice::new(2));
    let mut s = LightGridState::fresh(0);
    let f = cluster_frame();
    begin(&mut s, &a, &f);
    record(&mut s, &[0.0; 8], 1);
    let o = begin(&mut s, &b, &f);
    assert_eq!(o.status, status::READY);
    assert_eq!(b.live("buffer"), 4);
    let (_, c) = record(&mut s, &[0.0; 8], 1);
    assert_eq!(c.iter().filter(|x| matches!(x, Seen::Zero(_))).count(), 3, "the new table is zeroed");
    s.forget(2);
    assert_eq!(s.view(), LightGridView::default());
}

#[test]
fn a_release_destroys_the_table_and_the_next_begin_makes_it_again() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = LightGridState::fresh(0);
    let f = cluster_frame();
    begin(&mut s, &dev, &f);
    record(&mut s, &[0.0; 8], 1);
    s.release(&FakeDevice::new(2));
    assert_eq!(dev.live("buffer"), 4, "another device's release leaves this one's table");
    s.release(&dev);
    assert_eq!(dev.live("buffer"), 0);
    assert_eq!(s.view(), LightGridView::default());
    assert_eq!(begin(&mut s, &dev, &f).status, status::READY, "the stage is asked for and loaded again");
    let (_, c) = record(&mut s, &[0.0; 8], 1);
    assert_eq!(c.iter().filter(|x| matches!(x, Seen::Zero(_))).count(), 3, "the new table is zeroed");
    assert!(c.iter().any(|x| matches!(x, Seen::Update(..))), "the spheres go up again, though their generation held");
}

fn volume(s: &mut LightGridState, dev: &FakeDevice, f: &VolumeFrame) -> LightGridOut {
    let mut o = LightGridOut::default();
    s.volume(dev, f, &mut o);
    if o.status == status::NEED_PROGRAMS {
        assert_eq!(o.need, 1 << SLOT_VOLUME);
        assert_eq!(s.load_program(dev, SLOT_VOLUME, &[1; 8], &[], true), 0);
        o = LightGridOut::default();
        s.volume(dev, f, &mut o);
    }
    o
}

fn fill(s: &mut LightGridState) -> (LightGridOut, Vec<Seen>) {
    let mut o = LightGridOut::default();
    s.fill(&NO_BINDS, &mut o);
    let c = seen(o.bytes);
    (o, c)
}

#[test]
fn the_volume_fills_once_per_set_and_again_when_its_terms_move() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    let mut s = LightGridState::fresh(0);
    let mut f = volume_frame(4);
    let o = volume(&mut s, &dev, &f);
    assert_eq!((o.status, o.fill), (status::READY, 1));
    assert!(dev.has("vk light volume"));
    assert_eq!(o.view.filled, 0);
    let (o, c) = fill(&mut s);
    assert_eq!(o.status, status::RECORDED);
    let vol = s.view().volume.0;
    assert!(matches!(c.as_slice(), [Seen::Label, Seen::Pipe(_), Seen::Bind, Seen::Dispatch(3, 2, 3), Seen::Read(v), Seen::EndLabel] if *v == vol), "{c:?}");
    assert_eq!((s.view().filled, s.view().fills), (1, 1));

    // the same set: sampled, not written
    let o = volume(&mut s, &dev, &f);
    assert_eq!((o.status, o.fill), (status::READY, 0));
    assert_eq!(fill(&mut s).0.status, status::IDLE);

    // a moved term writes the same image again
    f.key[3] = 9;
    let o = volume(&mut s, &dev, &f);
    assert_eq!((o.status, o.fill), (status::READY, 1));
    fill(&mut s);
    assert_eq!(s.view().volume.0, vol);

    // moved back to device memory empty: written again
    dev.s.borrow_mut().moved = true;
    assert_eq!(volume(&mut s, &dev, &f).fill, 1);
    fill(&mut s);

    // a new grid is a new image; nothing baked lets it go
    f.dims = [21, 9, 17];
    assert_eq!(volume(&mut s, &dev, &f).fill, 1);
    assert_ne!(s.view().volume.0, vol);
    assert_eq!(dev.live("image"), 1);
    let o = volume(&mut s, &dev, &volume_frame(0));
    assert_eq!(o.status, status::IDLE);
    assert_eq!(dev.live("image"), 0);
    assert_eq!(s.view().volume, ImageId::NULL);
}

#[test]
fn a_refused_volume_walks_every_light_until_the_size_changes() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    dev.refuse("vk light volume", Refusal::BadArg);
    let mut s = LightGridState::fresh(0);
    let mut f = volume_frame(4);
    assert_eq!(volume(&mut s, &dev, &f).status, status::IDLE);
    dev.s.borrow_mut().refuse.clear();
    assert_eq!(volume(&mut s, &dev, &f).status, status::IDLE, "the refused size is not asked again");
    f.dims = [8, 8, 8];
    assert_eq!(volume(&mut s, &dev, &f).status, status::READY);

    // a refused stage leaves every light walked too, and asks nothing more
    let dev2 = FakeDevice::new(2);
    let mut o = LightGridOut::default();
    s.volume(&dev2, &f, &mut o);
    assert_eq!(o.status, status::NEED_PROGRAMS);
    assert_ne!(s.load_program(&dev2, SLOT_VOLUME, &[], &[], true), 0);
    s.volume(&dev2, &f, &mut o);
    assert_eq!(o.status, status::IDLE);
    assert_eq!(dev2.live("image"), 0);
}

#[test]
fn the_volume_asks_for_room_before_its_last_try() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dev = FakeDevice::new(1);
    dev.refuse("vk light volume", Refusal::NoRoom);
    let mut s = LightGridState::fresh(0);
    let mut f = volume_frame(4);
    f.last_try = 0;
    assert_eq!(volume(&mut s, &dev, &f).status, status::NEED_ROOM);
    f.last_try = 1;
    assert_eq!(volume(&mut s, &dev, &f).status, status::IDLE, "the last try's refusal stands");
}
