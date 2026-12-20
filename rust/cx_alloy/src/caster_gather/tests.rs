//! The caster cull against a fake device: what each operation makes, sends, zeroes and dispatches, and how it
//! answers a full heap.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

const SPH: BufferId = BufferId(900);

fn args(op: u8, n: i32) -> GatherArgs {
    GatherArgs { op, n, groups: 2, append_from: -1, cull: 1, sph: SPH, sph_n: n, ..GatherArgs::default() }
}

/// Runs one operation to its end as the shim does: programs loaded when asked for.
fn run(s: &mut CasterGatherState, dev: &FakeDevice, a: &GatherArgs, data: &[u8], dirty: &[i32]) -> GatherOut {
    let mut out = GatherOut::default();
    s.record(dev, a, data, dirty, &mut out);
    if out.status == status::NEED_PROGRAMS {
        assert_eq!(out.need, 0b11);
        assert_eq!(s.load_program(dev, SLOT_VIEW, &[1; 8]), 0);
        assert_eq!(s.load_program(dev, SLOT_LAYER, &[1; 8]), 0);
        s.record(dev, a, data, dirty, &mut out);
    }
    out
}

/// The recording, decoded into an owned summary: (kind, buffer, offset, bytes).
fn cmds(out: &GatherOut) -> Vec<(&'static str, u32, i64, i64)> {
    if out.status != status::RECORDED {
        return Vec::new();
    }
    let mut w = vec![0u64; out.bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
    let mut v = Vec::new();
    while let Some(c) = r.next().unwrap() {
        v.push(match c {
            Cmd::UpdateBuffer { head, bytes } => ("update", head.buffer.0, head.offset, bytes.len() as i64),
            Cmd::ZeroBuffer(z) => ("zero", z.buffer.0, z.offset, z.bytes),
            Cmd::SetPipeline(p) => ("pipeline", p.0, 0, 0),
            Cmd::BindSet { storage, .. } => ("bind", 0, 0, storage.len() as i64),
            Cmd::Dispatch(d) => ("dispatch", 0, d.x as i64, d.y as i64),
            Cmd::End => break,
            other => panic!("unexpected {other:?}"),
        });
    }
    v
}

fn staged(s: &mut CasterGatherState, dev: &FakeDevice, n: i32) {
    let bounds = vec![0u8; n as usize * SPHERE_BYTES];
    let src = vec![7u8; n as usize * SRC_BYTES];
    cmds(&run(s, dev, &args(OP_SPHERES, n), &bounds, &[]));
    let mut b = args(OP_BEGIN, n);
    b.flags = FLAG_FULL;
    let out = run(s, dev, &b, &src, &[]);
    assert_eq!((out.status, out.ok, out.upload), (status::RECORDED, 1, UPLOAD_SENT));
    cmds(&out);
}

#[test]
fn a_begin_sends_the_source_whole_and_zeroes_every_new_output() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CasterGatherState::fresh(0);
    cmds(&run(&mut s, &dev, &args(OP_SPHERES, 6), &[0; 96], &[]));
    let mut b = args(OP_BEGIN, 6);
    b.flags = FLAG_FULL;
    let out = run(&mut s, &dev, &b, &[1; 6 * 44], &[]);
    let c = cmds(&out);
    assert_eq!(c[0], ("update", s.src.id.0, 0, 264));
    assert_eq!(c.iter().filter(|c| c.0 == "zero").count(), 6, "three command and three count buffers");
    assert!(!s.active(), "armed, but no stage loaded yet");
    // the same frame again with nothing changed sends nothing at all
    let out = run(&mut s, &dev, &args(OP_BEGIN, 6), &[1; 6 * 44], &[]);
    assert_eq!((out.status, out.ok, out.upload), (status::IDLE, 1, UPLOAD_SKIPPED));
}

#[test]
fn a_delta_sends_coalesced_spans_and_the_appended_tail() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CasterGatherState::fresh(0);
    staged(&mut s, &dev, 20);
    let src = vec![2u8; 24 * SRC_BYTES];
    let mut b = args(OP_BEGIN, 20);
    let c = cmds(&run(&mut s, &dev, &b, &src, &[9, 3, 4, 15]));
    assert_eq!(c, [("update", s.src.id.0, 3 * 44, 7 * 44), ("update", s.src.id.0, 15 * 44, 44)], "a gap of four rides along");
    b.n = 22;
    b.append_from = 20;
    let c = cmds(&run(&mut s, &dev, &b, &src, &[]));
    assert_eq!(c[0], ("update", s.src.id.0, 0, 22 * 44), "outgrown: remade half as big again and sent whole");
    b.n = 24;
    b.append_from = 22;
    let c = cmds(&run(&mut s, &dev, &b, &src, &[]));
    assert_eq!(c, [("update", s.src.id.0, 22 * 44, 2 * 44)], "the tail alone; the buffer had room");
    assert_eq!(s.src_count, 24);
}

#[test]
fn a_begin_without_bounds_sits_out_and_owes_the_source() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CasterGatherState::fresh(0);
    staged(&mut s, &dev, 4);
    let mut b = args(OP_BEGIN, 4);
    b.sph = BufferId::NULL;
    let out = run(&mut s, &dev, &b, &[0; 4 * 44], &[1]);
    assert_eq!((out.status, out.ok), (status::IDLE, 0));
    assert!(s.src_dirty && !s.active());
    let out = run(&mut s, &dev, &args(OP_BEGIN, 4), &[0; 4 * 44], &[]);
    assert_eq!(cmds(&out)[0], ("update", s.src.id.0, 0, 4 * 44), "the owed source goes up whole");
}

#[test]
fn a_view_rotates_its_pair_fills_the_block_and_dispatches_its_groups() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CasterGatherState::fresh(0);
    let out = run(&mut s, &dev, &args(OP_VIEW, 0), &[], &[]);
    assert_eq!((out.status, out.ok), (status::IDLE, 0), "nothing staged");
    staged(&mut s, &dev, 70);
    let before = s.commands();
    let mut v = args(OP_VIEW, 0);
    v.flags = FLAG_POINT | FLAG_RX;
    v.reach = 5.0;
    v.set = 2;
    let out = run(&mut s, &dev, &v, &[], &[]);
    assert_eq!((out.status, out.binds, out.dyn_used), (status::RECORDED, 1, 0));
    assert_ne!(s.commands(), before);
    assert_eq!((out.view.commands, out.view.active), (s.commands(), 1), "the published copy rides the answer");
    let c = cmds(&out);
    assert_eq!(c[0], ("zero", s.counts().0, 0, (2 + 4) * 4));
    assert_eq!(c[1].0, "update");
    assert_eq!(c[3], ("bind", 0, 0, 5));
    assert_eq!(c[4], ("dispatch", 0, 2, 1), "70 casters are two groups");
    let b = s.block;
    assert_eq!((b.draw_n, b.view_n, b.point, b.rx, b.set, b.groups, b.sph_n, b.reach), (70, 0, 1, 1, 2, 2, 0, 5.0));
}

#[test]
fn a_view_reads_the_dynamic_source_only_when_one_stands() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CasterGatherState::fresh(0);
    staged(&mut s, &dev, 70);
    let mut v = args(OP_VIEW, 0);
    v.flags = FLAG_DYN;
    assert_eq!(run(&mut s, &dev, &v, &[], &[]).dyn_used, 0);
    let out = run(&mut s, &dev, &args(OP_DYNAMIC, 3), &[0; 3 * 44], &[]);
    assert_eq!((out.ok, s.dynamic_ready()), (1, true));
    cmds(&out);
    let out = run(&mut s, &dev, &v, &[], &[]);
    assert_eq!(out.dyn_used, 1);
    assert_eq!(s.block.draw_n, 3);
    cmds(&out);
    s.stand(true);
    assert!(!s.dynamic_ready() && s.draw_n == 70);
}

#[test]
fn a_layered_dispatch_sizes_for_the_widest_chunk_and_binds_the_table() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CasterGatherState::fresh(0);
    staged(&mut s, &dev, 10);
    let mut l = args(OP_LAYER, 2);
    l.max_views = 4;
    let out = run(&mut s, &dev, &l, &[0; 2 * VIEW_BYTES], &[]);
    assert_eq!(out.status, status::RECORDED);
    assert!(s.layer_commands().0 != 0 && s.views().0 != 0);
    assert!(s.ly_cmd.iter().all(|h| h.cap >= 10 * 4 * CMD_BYTES));
    let c = cmds(&out);
    assert_eq!(c.last(), Some(&("dispatch", 0, 1, 2)));
    assert!(c.contains(&("bind", 0, 0, 6)));
    assert_eq!((s.block.view_n, s.block.reach, s.block.set), (2, 0.0, 0));
}

#[test]
fn a_full_heap_asks_for_room_and_a_retry_still_zeroes_what_it_made() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CasterGatherState::fresh(0);
    cmds(&run(&mut s, &dev, &args(OP_SPHERES, 4), &[0; 64], &[]));
    dev.refuse("gather counts", Refusal::NoRoom);
    let mut b = args(OP_BEGIN, 4);
    b.flags = FLAG_FULL;
    let out = run(&mut s, &dev, &b, &[0; 4 * 44], &[]);
    assert_eq!((out.status, out.room), (status::NEED_ROOM, 32));
    dev.s.borrow_mut().refuse.clear();
    let out = run(&mut s, &dev, &b, &[0; 4 * 44], &[]);
    let c = cmds(&out);
    assert_eq!(c[0].0, "update");
    assert_eq!(c.iter().filter(|c| c.0 == "zero").count(), 6, "the command buffer made before the refusal too");
    // the last try refused: the begin sits out, the bake does not stand down
    dev.refuse("gather source", Refusal::NoRoom);
    b.n = 400;
    b.last_try = 1;
    let out = run(&mut s, &dev, &b, &[0; 400 * 44], &[]);
    assert_eq!((out.status, out.ok, s.failed()), (status::IDLE, 0, false));
}

#[test]
fn a_refused_stage_stands_the_bake_down_and_a_new_device_starts_over() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CasterGatherState::fresh(0);
    dev.refuse(LABELS[1], Refusal::Driver);
    assert_eq!(s.load_program(&dev, SLOT_VIEW, &[1; 8]), 0);
    assert_ne!(s.load_program(&dev, SLOT_LAYER, &[1; 8]), 0);
    assert!(s.failed() && !s.ready(&dev));
    let mut out = GatherOut::default();
    s.record(&dev, &args(OP_VIEW, 0), &[], &[], &mut out);
    assert_eq!(out.status, status::FAILED);
    let other = FakeDevice::new(2);
    staged(&mut s, &other, 3);
    assert!(!s.failed() && !s.ready(&other), "a new device forgets the refusal; its stages load on the first view");
    cmds(&run(&mut s, &other, &args(OP_VIEW, 0), &[], &[]));
    assert!(s.ready(&other));
    s.fail(&other);
    assert!(s.failed());
    s.forget(2);
    assert!(!s.failed());
}

#[test]
fn the_bounds_delta_keeps_the_slots_it_already_sent() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CasterGatherState::fresh(0);
    let all = vec![0u8; 40 * SPHERE_BYTES];
    cmds(&run(&mut s, &dev, &args(OP_SPHERES, 40), &all, &[]));
    let mut full = args(OP_SPHERES, 30);
    full.flags = FLAG_FULL;
    cmds(&run(&mut s, &dev, &full, &all, &[]));
    assert_eq!(s.cast_slots, 30);
    let c = cmds(&run(&mut s, &dev, &args(OP_SPHERES, 32), &all, &[1, 9, 31]));
    assert_eq!(c, [("update", s.cast.id.0, 16, 9 * 16), ("update", s.cast.id.0, 30 * 16, 2 * 16)]);
    cmds(&run(&mut s, &dev, &args(OP_SPHERES, 20), &all, &[2]));
    assert_eq!(s.cast_slots, 32);
}

#[test]
fn the_want_of_bounds_is_said_first_then_every_600() {
    let mut s = CasterGatherState::fresh(0);
    assert_eq!(s.note_no_bounds(), 1);
    assert!((0..599).all(|_| s.note_no_bounds() == 0));
    assert_eq!(s.note_no_bounds(), 601);
}

#[test]
fn the_block_matches_the_glsl_offsets() {
    let b = GatherBlock::default();
    let at = |p: *const u8| p as usize - (&b as *const GatherBlock as usize);
    assert_eq!(size_of::<GatherBlock>(), 168);
    assert_eq!(at(b.focus.as_ptr().cast()), 96);
    assert_eq!(at((&b.lod_r1 as *const f32).cast()), 128);
    assert_eq!(at((&b.sph_n as *const i32).cast()), 164);
    assert_eq!((size_of::<GatherArgs>(), size_of::<GatherOut>(), size_of::<GatherView>()), (172, 48, 24));
}
