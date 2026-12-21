//! The colour cull against a fake device: what each operation makes, sends and dispatches, the bounds' delta
//! publish, and how it answers a refusal.

use alloc::vec;
use alloc::vec::Vec;

use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::fake::FakeDevice;
use crate::{TEST_SERIAL, status};

fn args(op: u8, groups_n: i32, draw_n: i32) -> CullArgs {
    let mut block = CullBlock { draw_n, compact_below: 0, sort_end: groups_n, ..CullBlock::ZERO };
    block.vp[0] = 1.0;
    CullArgs { op, block, groups: groups_n, draw_n, sphere_slots: draw_n, src_ver: -1, flags: FLAG_FIRST, ..CullArgs::default() }
}

/// Runs one operation to its end as the shim does: the four stages loaded when asked for.
fn run(s: &mut CullState, dev: &FakeDevice, a: &CullArgs, inp: &Inputs) -> CullOut {
    let mut out = CullOut::default();
    s.record(dev, a, inp, &mut out);
    if out.status == status::NEED_PROGRAMS {
        assert_eq!(out.need, 0b1111);
        for slot in 0..4 {
            assert_eq!(s.load_program(dev, slot, &[1; 8]), 0);
        }
        s.record(dev, a, inp, &mut out);
    }
    out
}

/// The recording, decoded into an owned summary: (kind, buffer, offset, bytes).
fn cmds(out: &CullOut) -> Vec<(&'static str, u32, i64, i64)> {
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
            Cmd::BindSet { storage, sampled, storage_images, .. } => {
                ("bind", 0, storage.len() as i64, (sampled.len() + storage_images.len()) as i64)
            }
            Cmd::Dispatch(d) => ("dispatch", 0, d.x as i64, d.y as i64),
            Cmd::End => break,
            other => panic!("unexpected {other:?}"),
        });
    }
    v
}

fn kinds(c: &[(&'static str, u32, i64, i64)], k: &str) -> usize {
    c.iter().filter(|c| c.0 == k).count()
}

struct Data {
    src: Vec<u8>,
    sph: Vec<u8>,
    boxes: Vec<u8>,
}

fn data(n: usize) -> Data {
    Data { src: vec![3; n * SRC_BYTES], sph: vec![1; n * SPHERE_BYTES], boxes: vec![2; n * BOX_BYTES] }
}

fn inputs<'a>(d: &'a Data, prev: &'a [i32], curr: &'a [i32]) -> Inputs<'a> {
    Inputs { src: &d.src, sph: &d.sph, boxes: &d.boxes, prev, curr }
}

fn frame(groups_n: i32, draw_n: i32, flags: u8) -> CullArgs {
    let mut a = args(OP_FRAME, groups_n, draw_n);
    a.flags |= flags | FLAG_PUBLISH | FLAG_FULL;
    a.box_n = draw_n;
    a
}

#[test]
fn a_frame_publishes_the_bounds_sends_the_list_and_runs_the_prepass() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CullState::fresh(0);
    let d = data(100);
    let out = run(&mut s, &dev, &frame(3, 100, 0), &inputs(&d, &[], &[]));
    assert_eq!((out.status, out.ok, out.view.ran, out.view.ready), (status::RECORDED, 1, 1, 1));
    let c = cmds(&out);
    assert_eq!(c[0], ("update", out.view.sph.0, 0, 1600), "the bounds whole");
    assert_eq!(c[1], ("update", out.view.boxes.0, 0, 3200), "and the boxes");
    assert_eq!(c[2], ("update", s.src.id.0, 0, 4000), "the list whole");
    assert_eq!(kinds(&c, "dispatch"), 2, "the cull and, with every batch sorting, the rank sort");
    assert_eq!(c.last(), Some(&("dispatch", 0, 2, 1)), "100 draws in groups of 64");
    assert_eq!(out.view.sph_slots, 100);
    assert!(dev.has("cull hi-Z verdicts") && !out.view.cmd[0].is_null() && out.view.cmd[3].is_null(), "no mirror set unasked");
    assert_eq!(out.binds, 2);
    assert_eq!(out.view.retest_pending, 0, "no pyramid yet: nothing to retest");
}

#[test]
fn an_unchanged_versioned_list_is_not_sent_again_and_a_tail_goes_alone() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CullState::fresh(0);
    let d = data(100);
    let mut a = frame(2, 100, 0);
    a.src_ver = 7;
    cmds(&run(&mut s, &dev, &a, &inputs(&d, &[], &[])));
    a.flags = FLAG_FIRST;
    let c = cmds(&run(&mut s, &dev, &a, &inputs(&d, &[], &[])));
    assert!(!c.iter().any(|c| c.0 == "update" && c.1 == s.src.id.0), "same version: the list stays");
    a.src_ver = 8;
    a.dirty_from = 90;
    let c = cmds(&run(&mut s, &dev, &a, &inputs(&d, &[], &[])));
    assert!(c.contains(&("update", s.src.id.0, 90 * 40, 10 * 40)), "the tail alone");
}

#[test]
fn no_groups_publishes_but_does_not_cull() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CullState::fresh(0);
    let d = data(10);
    let out = run(&mut s, &dev, &frame(0, 10, 0), &inputs(&d, &[], &[]));
    assert_eq!((out.ok, out.view.ran, out.view.sph_slots), (1, 0, 10));
    assert_eq!(kinds(&cmds(&out), "dispatch"), 0);
    assert!(!dev.has("cull source"));
    let out = run(&mut s, &dev, &args(OP_COLOUR, 0, 0), &Inputs::default());
    assert_eq!((out.status, out.ok), (status::IDLE, 0), "colour has no set to make");
}

#[test]
fn a_delta_publish_sends_only_the_moved_runs_into_the_other_ring_slot() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CullState::fresh(0);
    let mut d = data(100);
    // two full frames: both ring slots hold the table
    for _ in 0..2 {
        cmds(&run(&mut s, &dev, &frame(2, 100, 0), &inputs(&d, &[], &[])));
    }
    d.sph[40 * 16] = 9;
    d.boxes[40 * 32] = 9;
    d.sph[70 * 16] = 9;
    let mut a = frame(2, 100, 0);
    a.flags &= !FLAG_FULL;
    let at = s.sph_at ^ 1;
    let c = cmds(&run(&mut s, &dev, &a, &inputs(&d, &[70], &[40, 70, -1])));
    let sph = s.sph[at].id.0;
    assert_eq!(s.sph_at, at);
    let ups: Vec<_> = c.iter().filter(|c| c.0 == "update" && (c.1 == sph || c.1 == s.boxes[at].id.0)).copied().collect();
    assert_eq!(ups, [("update", sph, 40 * 16, 16), ("update", sph, 70 * 16, 16), ("update", s.boxes[at].id.0, 40 * 32, 32)]);
    // an overflowed list scans the other ring slot against its mirror
    let mut a2 = frame(2, 100, 0);
    a2.flags |= FLAG_FULL;
    let at = s.sph_at ^ 1;
    let c = cmds(&run(&mut s, &dev, &a2, &inputs(&d, &[], &[])));
    let sph = s.sph[at].id.0;
    let ups: Vec<_> = c.iter().filter(|c| c.0 == "update" && c.1 == sph).copied().collect();
    assert_eq!(ups, [("update", sph, 40 * 16, 16), ("update", sph, 70 * 16, 16)], "the other slot still held two frames ago");
}

#[test]
fn a_full_publish_leaves_its_mirror_behind_so_the_next_delta_into_it_goes_whole() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CullState::fresh(0);
    let mut d = data(100);
    for _ in 0..2 {
        cmds(&run(&mut s, &dev, &frame(2, 100, 0), &inputs(&d, &[], &[])));
    }
    // a full publish alone (the caster check's): its slot's mirror is not brought level
    d.sph[10 * 16] = 7;
    let mut p = args(OP_PUBLISH, 0, 0);
    (p.sphere_slots, p.box_n) = (100, 100);
    let out = run(&mut s, &dev, &p, &inputs(&d, &[], &[]));
    assert_eq!(cmds(&out)[0].3, 1600, "whole");
    let full_at = s.sph_at;
    assert!(!s.sph_valid[full_at] && !s.box_valid[full_at]);
    let mut a = frame(2, 100, 0);
    a.flags &= !FLAG_FULL;
    cmds(&run(&mut s, &dev, &a, &inputs(&d, &[10], &[10])));
    assert_eq!(s.sph_at, full_at ^ 1);
    let c = cmds(&run(&mut s, &dev, &a, &inputs(&d, &[], &[])));
    assert_eq!(s.sph_at, full_at);
    let sph = s.sph[full_at].id.0;
    let ups: Vec<_> = c.iter().filter(|c| c.0 == "update" && c.1 == sph).copied().collect();
    assert_eq!(ups, [("update", sph, 0, 1600)], "its mirror was never levelled: sent whole, not as runs");
    assert!(s.sph_valid[full_at] && s.box_valid[full_at]);
}

#[test]
fn a_grown_table_retires_the_old_bounds_until_the_next_publish() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CullState::fresh(0);
    let d = data(10);
    cmds(&run(&mut s, &dev, &frame(1, 10, 0), &inputs(&d, &[], &[])));
    cmds(&run(&mut s, &dev, &frame(1, 10, 0), &inputs(&d, &[], &[])));
    let at = s.sph_at ^ 1;
    let old = s.sph[at].id;
    let d = data(1000);
    cmds(&run(&mut s, &dev, &frame(1, 1000, 0), &inputs(&d, &[], &[])));
    assert_eq!(s.sph_retired, old, "the bake recorded earlier this frame still names it");
    cmds(&run(&mut s, &dev, &frame(1, 1000, 0), &inputs(&d, &[], &[])));
    assert!(s.sph_retired != old, "dropped on the next publish's first try");
}

#[test]
fn the_pyramid_is_reduced_level_by_level_and_feeds_the_retest() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CullState::fresh(0);
    let d = data(100);
    cmds(&run(&mut s, &dev, &frame(2, 100, FLAG_OCCLUDE | FLAG_RETEST), &inputs(&d, &[], &[])));
    let mut h = args(OP_HIZ, 0, 0);
    h.flags |= FLAG_OCCLUDE;
    (h.w, h.h, h.depth) = (64, 32, ImageId(77));
    let out = run(&mut s, &dev, &h, &Inputs::default());
    let c = cmds(&out);
    assert_eq!((s.pyr_w, s.pyr_h, s.pyr_levels), (32, 16, 6));
    assert_eq!(kinds(&c, "dispatch"), 6);
    assert_eq!(c[2], ("dispatch", 0, 4, 2), "level 0: 32x16 in 8x8 groups");
    assert_eq!(c.last(), Some(&("dispatch", 0, 1, 1)));
    // the next frame's prepass tests the stale pyramid and owes a retest
    let out = run(&mut s, &dev, &frame(2, 100, FLAG_OCCLUDE | FLAG_RETEST), &inputs(&d, &[], &[]));
    cmds(&out);
    assert_eq!(out.view.retest_pending, 1);
    assert_eq!((s.block.hiz, s.block.rej, s.block.pyr_size, s.block.max_lod), (1, 1, [32.0, 16.0], 5.0));
    let mut r = args(OP_RETEST, 0, 0);
    r.flags |= FLAG_OCCLUDE;
    let c = cmds(&run(&mut s, &dev, &r, &Inputs::default()));
    assert_eq!(kinds(&c, "dispatch"), 1, "the retest never sorts");
    assert_eq!(s.block.rej, 2);
    assert_eq!(s.block.hiz, 0, "no fresh pyramid yet this frame");
}

#[test]
fn a_resize_retires_the_pyramid_and_it_goes_on_the_next_reduce() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CullState::fresh(0);
    let d = data(10);
    cmds(&run(&mut s, &dev, &frame(1, 10, FLAG_OCCLUDE), &inputs(&d, &[], &[])));
    let mut h = args(OP_HIZ, 0, 0);
    h.flags |= FLAG_OCCLUDE;
    (h.w, h.h) = (64, 64);
    cmds(&run(&mut s, &dev, &h, &Inputs::default()));
    let first = s.pyr;
    (h.w, h.h) = (128, 64);
    cmds(&run(&mut s, &dev, &h, &Inputs::default()));
    assert_eq!(s.pyr_retired, first);
    assert!(!s.stale || s.fresh);
    cmds(&run(&mut s, &dev, &h, &Inputs::default()));
    assert!(s.pyr_retired.is_null());
    assert_eq!(dev.live("image"), 2, "the stand-in and one pyramid");
}

#[test]
fn the_mirror_buys_its_set_on_the_frame_after_it_asks() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CullState::fresh(0);
    let d = data(10);
    cmds(&run(&mut s, &dev, &frame(1, 10, 0), &inputs(&d, &[], &[])));
    let mut m = args(OP_MIRROR, 0, 0);
    m.clip_z = 4.0;
    m.lod_scale = f32::NAN;
    let out = run(&mut s, &dev, &m, &Inputs::default());
    assert_eq!((out.status, out.ok, out.view.mirror_asked), (status::IDLE, 0, 1));
    cmds(&run(&mut s, &dev, &frame(1, 10, 0), &inputs(&d, &[], &[])));
    let out = run(&mut s, &dev, &m, &Inputs::default());
    assert_eq!((out.status, out.ok), (status::RECORDED, 1));
    assert!(!out.view.cmd[PHASE_MIRROR as usize].is_null());
    cmds(&out);
    assert_eq!((s.block.clip_z, s.block.lod_scale), (0.0, 0.0), "the mirror's terms stay out of the frame's block");
}

#[test]
fn a_refused_source_fails_the_frame_and_a_full_heap_asks_for_room() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CullState::fresh(0);
    let d = data(10);
    dev.refuse("cull source", cx_vk::error::Refusal::NoRoom);
    let mut a = frame(1, 10, 0);
    let out = run(&mut s, &dev, &a, &inputs(&d, &[], &[]));
    assert_eq!(out.status, status::NEED_ROOM);
    a.last_try = 1;
    let out = run(&mut s, &dev, &a, &inputs(&d, &[], &[]));
    assert_eq!((out.status, out.ok, out.view.ran), (status::IDLE, 0, 0));
    assert_eq!(s.last_src_ver, -1);
}

#[test]
fn a_refused_stage_fails_the_cull_for_good() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = CullState::fresh(0);
    s.fail(&dev);
    let out = run(&mut s, &dev, &frame(1, 10, 0), &inputs(&data(10), &[], &[]));
    assert_eq!((out.status, out.view.failed), (status::FAILED, 1));
}

#[test]
fn a_new_device_starts_over() {
    let _serial = TEST_SERIAL.lock();
    let mut s = CullState::fresh(0);
    let d = data(10);
    cmds(&run(&mut s, &FakeDevice::new(1), &frame(1, 10, 0), &inputs(&d, &[], &[])));
    let out = run(&mut s, &FakeDevice::new(2), &args(OP_COLOUR, 0, 0), &Inputs::default());
    assert_eq!((out.ok, out.view.ran, out.view.ready), (0, 0, 0));
}

#[test]
fn stage_clamps_the_spans_and_drops_an_infinite_fog_horizon() {
    let a = StageArgs {
        groups: 5,
        draw_n: 9,
        compact_below: 2,
        no_sort_from: -1,
        no_sort_to: -1,
        sort_end: -1,
        fog_cull: 1,
        fog_opaque: f32::INFINITY,
        radial: 1,
        lod_on: 0,
        px1: 50.0,
        hlod: 0,
        hlod_dist: 99.0,
        small_px: f32::NAN,
        ..StageArgs::default()
    };
    let b = stage(&a);
    assert_eq!((b.compact_below, b.sort_end, b.fog_cull, b.fog_origin[3]), (2, 5, 0.0, 1.0));
    assert_eq!((b.lod_px1, b.lod_px2, b.hlod_dist, b.small_px, b.clip_z), (0.0, 0.0, 0.0, 0.0, NO_CLIP_PLANE));
    assert_eq!(stage(&StageArgs { fog_cull: 1, fog_opaque: 80.0, ..a }).fog_cull, 80.0);
}

/// The detail thresholds come from `mesh_lod_cull_thresholds`: the world pair and the character pair under the
/// bias, `lod.playerfull` passed through, the character pair zero with `lod.chars` off and all of them with the
/// master off.
#[test]
fn stage_takes_the_world_and_character_thresholds_under_the_bias() {
    let a = StageArgs {
        groups: 1,
        draw_n: 1,
        lod_on: 1,
        px1: 100.0,
        px2: 40.0,
        chars_on: 1,
        player_full: 1,
        char_px1: 50.0,
        char_px2: 20.0,
        bias: 2.0,
        ..StageArgs::default()
    };
    let b = stage(&a);
    assert_eq!((b.lod_px1, b.lod_px2, b.char_lod_px1, b.char_lod_px2, b.player_full), (50.0, 20.0, 25.0, 10.0, 1));
    let b = stage(&StageArgs { chars_on: 0, player_full: 0, ..a });
    assert_eq!((b.lod_px1, b.char_lod_px1, b.char_lod_px2, b.player_full), (50.0, 0.0, 0.0, 0));
    let b = stage(&StageArgs { lod_on: 0, ..a });
    assert_eq!((b.lod_px1, b.lod_px2, b.char_lod_px1, b.char_lod_px2, b.player_full), (0.0, 0.0, 0.0, 0.0, 1));
}

/// The fog bank is the wall's reach and the bank's shape while the volume draws a radial area fog, and zero with
/// the volume off, with no player to measure from (a NaN distance too) or with no area fog.
#[test]
fn stage_fills_the_fog_bank_only_under_a_radial_volume() {
    use cx_core::alloy::pass::lighting::{fog_bank_for, fog_cull_reach};
    let a = StageArgs {
        groups: 1,
        draw_n: 1,
        vfog_on: 1,
        fog_on: 1,
        fog_start: 15.0,
        fog_end: 60.0,
        haze: 0.2,
        to_player: 10.0,
        intensity: 1.0,
        top: 15.0,
        ..StageArgs::default()
    };
    let r = fog_cull_reach(true, 15.0, 60.0, 0.2, 10.0, 1.0);
    let k = fog_bank_for(15.0, true, 60.0);
    assert!(r.span > 0.0);
    assert_eq!(stage(&a).fog_bank, [r.base, r.span, k.floor, k.scale]);
    assert_eq!(stage(&StageArgs { vfog_on: 0, ..a }).fog_bank, [0.0; 4]);
    assert_eq!(stage(&StageArgs { to_player: -1.0, ..a }).fog_bank, [0.0; 4]);
    assert_eq!(stage(&StageArgs { to_player: f32::NAN, ..a }).fog_bank, [0.0; 4]);
    assert_eq!(stage(&StageArgs { fog_on: 0, ..a }).fog_bank, [0.0; 4]);
}

#[test]
fn the_block_matches_its_std140_layout() {
    assert_eq!(core::mem::size_of::<CullBlock>(), 356);
    assert_eq!(BLOCK_BYTES, core::mem::size_of::<CullBlock>().next_multiple_of(16));
    assert_eq!(core::mem::offset_of!(CullBlock, planes), 128);
    assert_eq!(core::mem::offset_of!(CullBlock, fog_bank), 256);
    assert_eq!(core::mem::offset_of!(CullBlock, pyr_size), 272);
    assert_eq!(core::mem::offset_of!(CullBlock, draw_n), 300);
    assert_eq!(core::mem::offset_of!(CullBlock, lod_px1), 328);
    assert_eq!(core::mem::offset_of!(CullBlock, char_lod_px1), 344);
    assert_eq!(core::mem::offset_of!(CullBlock, player_full), 352);
}

/// Mirrors a moving table: 4096 slots, a mover every 32 with a twin four on. Each pair goes as one run (the gap
/// rides along), nothing else goes, the mirror ends level, and a second call finds nothing.
#[test]
fn moved_bounds_go_up_as_runs_and_level_the_mirror() {
    let _serial = TEST_SERIAL.lock();
    for listed in [true, false] {
        let n = 4096usize;
        let mut was = vec![0u8; n * 16];
        let mut now = was.clone();
        let mut list = Vec::new();
        for i in (0..n).step_by(32) {
            for s in [i, i + 4] {
                now[s * 16] = 1;
                list.push(s as i32);
            }
        }
        let l = if listed { Some(&list[..]) } else { None };
        let mut sent = 0;
        let rec = encoded::record(|e| sent = upload_moved(e, BufferId(5), &now, &mut was, 16, l));
        assert_eq!(sent, 128 * 5);
        assert_eq!(was, now);
        let c = cmds(&CullOut { status: status::RECORDED, bytes: rec.unwrap() as i32, ..CullOut::default() });
        assert_eq!(c.len(), 128);
        assert_eq!(c[1], ("update", 5, 32 * 16, 5 * 16));
        let again = encoded::record(|e| sent = upload_moved(e, BufferId(5), &now, &mut was, 16, l));
        assert_eq!(sent, 0);
        encoded::take(&mut vec![0u8; again.unwrap()]);
    }
}
