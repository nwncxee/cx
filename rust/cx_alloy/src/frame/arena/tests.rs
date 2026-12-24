//! The arena's rules. Oracle: offsets and bytes worked out by hand from the alignment and the sizes staged.

use std::vec;
use std::vec::Vec;

use cx_vk::error::Refusal;

use super::*;
use crate::fake::FakeDevice;

const PASS: usize = PB_PROBE_MIPS + 8;

/// An arena of its own on a check's buffer, 256-aligned.
fn open() -> (ArenaState, *mut ArenaHead) {
    let mut s = ArenaState::new();
    let p = s.open(0, BufferId(9), 256);
    assert!(!p.is_null());
    (s, p)
}

fn on<R>(s: &mut ArenaState, f: impl FnOnce(&mut ArenaHead) -> R) -> R {
    s.head(0, f).expect("the seat is open")
}

#[test]
fn blocks_land_on_the_alignment_and_an_empty_one_takes_none_of_the_room() {
    let (mut s, _) = open();
    let at = on(&mut s, |h| [h.stage(&[1; 5]), h.stage(&[2; 7]), h.stage(&[]), h.stage(&[3; 256]), h.used]);
    assert_eq!(at, [0, 256, 512, 512, 768]);
    on(&mut s, |h| assert_eq!((h.bytes_mut()[4], h.bytes_mut()[256], h.bytes_mut()[767]), (1, 2, 3)));
}

#[test]
fn an_alignment_that_is_none_opens_nothing() {
    let mut s = ArenaState::new();
    for align in [0, -256, 8, 24, i32::MIN] {
        assert!(s.open(0, BufferId(1), align).is_null(), "{align}");
    }
    assert!(s.head(0, |_| ()).is_none());
}

#[test]
fn a_block_whose_upload_was_dropped_is_staged_again() {
    let (mut s, _) = open();
    let (block, engine) = (vec![7u8; PASS], [5u8; 32]);
    on(&mut s, |h| {
        let uploaded = h.stage(&[1; 16]);
        let from = h.used;
        let (p, e) = (h.pass(&block, 3, 1.0, 0), h.engine(&engine));
        assert!(uploaded < from && p >= from && e > p);
        // given up past both: they are the ones an earlier upload carried
        h.abandon(h.used);
        assert_eq!((h.pass(&block, 3, 1.0, 0), h.engine(&engine)), (p, e));
        // given up from the engine block on: the pass block stays
        h.abandon(e);
        assert_eq!(h.pass(&block, 3, 1.0, 0), p);
        let again = h.engine(&engine);
        assert!(again > e, "the slice whose upload was dropped was handed out again");
        // given up whole: both again, past what was given up, for its room is not handed back
        h.abandon(from);
        assert_eq!((h.pass_at, h.engine_at), (-1, -1));
        let end = h.used;
        assert!(h.pass(&block, 3, 1.0, 0) >= end && h.engine(&engine) >= end);
    });
}

#[test]
fn another_queue_puts_the_pass_block_again_and_later_binds_share_that_copy() {
    let (mut s, _) = open();
    let block = vec![7u8; PASS];
    on(&mut s, |h| {
        let graphics = h.pass(&block, 3, 1.0, 0);
        let own = h.used;
        let other = h.pass(&block, 3, 1.0, own);
        assert!(graphics < own && other >= own);
        assert_eq!(h.pass(&block, 3, 1.0, own), other);
        assert_eq!(h.pass(&block, 3, 1.0, 0), other);
    });
}

#[test]
fn the_pass_block_follows_its_stamp_and_the_probe_and_carries_the_probes_mips() {
    let (mut s, _) = open();
    let block = vec![7u8; PASS];
    on(&mut s, |h| {
        let a = h.pass(&block, 3, 1.0, 0);
        let b = h.pass(&block, 4, 1.0, 0);
        let c = h.pass(&block, 4, 6.0, 0);
        assert!(a < b && b < c);
        assert_eq!(h.pass(&block, 4, 6.0, 0), c);
        let at = c as usize;
        let mut want = block.clone();
        want[PB_PROBE_MIPS..PB_PROBE_MIPS + 4].copy_from_slice(&6.0f32.to_ne_bytes());
        assert_eq!(&h.bytes_mut()[at..at + PASS], want);
    });
}

#[test]
fn a_full_arena_refuses_and_keeps_what_it_has() {
    let (mut s, _) = open();
    let block = vec![7u8; PASS];
    on(&mut s, |h| {
        let kept = h.pass(&block, 3, 1.0, 0);
        h.used = ARENA_CAP as i32 - 256;
        assert_eq!(h.stage(&[1; 256]), ARENA_CAP as i32 - 256);
        assert_eq!((h.stage(&[1]), h.used), (-1, ARENA_CAP as i32));
        // the block staged before it filled still answers; a new one does not fit, and is asked for again
        assert_eq!(h.pass(&block, 3, 1.0, 0), kept);
        assert_eq!((h.pass(&block, 4, 1.0, 0), h.pass_at), (-1, -1));
        // the engine block is not: it was refused for the frame
        assert_eq!((h.engine(&[1; 32]), h.engine_at), (-1, ENGINE_REFUSED));
        h.used = 0;
        assert_eq!(h.engine(&[1; 32]), ENGINE_REFUSED);
        // nor does a pass given up forget the refusal
        h.abandon(0);
        assert_eq!(h.engine_at, ENGINE_REFUSED);
        h.rewind();
        assert_eq!(h.engine(&[1; 32]), 0);
    });
}

#[test]
fn a_record_that_fills_the_arena_leaves_its_end_where_its_last_block_ended() {
    let (mut s, _) = open();
    on(&mut s, |h| h.used = ARENA_CAP as i32 - 512);
    let got = s.lend(0, ARENA_CAP as i32 - 512, |a| {
        [a.stage(&[1; 100]).map(|b| b.offset), a.stage(&[2; 256]).map(|b| b.offset), a.stage(&[3; 1]).map(|b| b.offset)]
    });
    let end = ARENA_CAP as i64;
    assert_eq!(got, Some([Some(end - 512), Some(end - 256), None]));
    on(&mut s, |h| assert_eq!(h.used, ARENA_CAP as i32));
}

/// What a program remembers of its slice, as the shim keeps it.
struct Held {
    at: i32,
    generation: i32,
}

#[test]
fn a_rewind_retires_every_programs_slice() {
    let (mut s, _) = open();
    let held: Vec<Held> = (0..3u8).map(|k| on(&mut s, |h| Held { at: h.stage(&[k; 64]), generation: h.generation })).collect();
    assert!(held.iter().all(|p| p.at >= 0));
    on(&mut s, |h| {
        h.pass(&[0; PASS], 1, 0.0, 0);
        h.engine(&[0; 32]);
        h.rewind();
        assert!(held.iter().all(|p| p.generation != h.generation));
        assert_eq!((h.used, h.pass_at, h.engine_at), (0, -1, -1));
    });
}

#[test]
fn a_pass_given_up_retires_the_slices_it_staged_and_an_empty_one_none() {
    let (mut s, _) = open();
    on(&mut s, |h| {
        let uploaded = Held { at: h.stage(&[1; 64]), generation: h.generation };
        // nothing was staged past the last upload: every slice stands
        h.abandon(h.used);
        assert_eq!(uploaded.generation, h.generation);
        let from = h.used;
        let dropped = Held { at: h.stage(&[2; 64]), generation: h.generation };
        assert!(uploaded.at >= 0 && dropped.at >= from);
        h.abandon(from);
        assert_ne!(dropped.generation, h.generation, "the slice no upload carries still answers");
        // asked for anew it lands in what the next pass uploads
        let end = h.used;
        assert!(h.stage_or(&[2; 64], -1) >= end);
    });
}

#[test]
fn a_lend_names_what_is_staged_or_nothing() {
    let (mut s, _) = open();
    on(&mut s, |h| h.stage(&[1; 300]));
    assert!(s.lend(0, 301, |_| ()).is_none(), "from past the end");
    assert!(s.lend(0, -1, |_| ()).is_none());
    assert!(s.lend(77, 0, |_| ()).is_none(), "no such device");
    assert_eq!(s.lend(0, 300, |a| a.stage(&[2; 4]).map(|b| (b.buffer, b.offset))), Some(Some((BufferId(9), 512))));
    on(&mut s, |h| assert_eq!(h.used, 516));
}

#[test]
fn a_device_that_goes_closes_its_arena_and_the_next_one_takes_the_seat() {
    let mut s = ArenaState::new();
    let d = FakeDevice::new(501);
    let p = s.open_on(&d, 64);
    assert!(d.has(LABEL) && d.live("buffer") == 1);
    let (was, buffer) = s.head(501, |h| { h.stage(&[1; 8]); (h.generation, h.buffer) }).unwrap();
    // opened again on the device it is on: the buffer a list names stays
    assert_eq!((s.open_on(&d, 64), d.live("buffer")), (p, 1));
    assert_eq!(s.head(501, |h| (h.buffer, h.used)), Some((buffer, 0)));
    s.head(501, |h| h.stage(&[1; 8]));
    s.forget(501);
    assert!(s.head(501, |_| ()).is_none() && s.lend(501, 0, |_| ()).is_none());
    // the pointer the shim holds reads a closed arena
    let h = unsafe { &mut *p };
    assert_eq!((h.cap, h.used, h.pass_at, h.engine_at, h.buffer), (0, 0, -1, -1, BufferId::NULL));
    assert!(h.generation > was);
    assert_eq!(h.stage(&[1]), -1);
    let closed = h.generation;
    let e = FakeDevice::new(502);
    assert_eq!(s.open_on(&e, 256), p, "the seat is used again, not leaked");
    assert_eq!(s.head(502, |h| (h.cap, h.align, h.generation > closed)), Some((ARENA_CAP as i32, 256, true)));
}

#[test]
fn a_device_that_refuses_the_buffer_says_so_with_a_null_one() {
    let mut s = ArenaState::new();
    let d = FakeDevice::new(503);
    d.refuse(LABEL, Refusal::Driver);
    let p = s.open_on(&d, 256);
    assert!(!p.is_null() && s.head(503, |h| h.buffer.is_null()) == Some(true));
    assert!(s.lend(503, 0, |_| ()).is_none(), "nothing records over no buffer");
}

/// A pass that sits out is said once an episode, by what was refused: frames of it say nothing more, and 300 rewinds
/// with nothing refused end the episode. Oracle: the lines counted by hand.
#[test]
fn a_pass_that_sits_out_is_said_once_an_episode_with_its_reason() {
    let (mut s, _) = open();
    let (beams, halos) = (1, 2);
    let full = |s: &mut ArenaState| {
        on(s, |h| {
            h.used = ARENA_CAP as i32;
            assert_eq!(h.stage(&[1]), -1);
        });
    };
    full(&mut s);
    assert_eq!(on(&mut s, |h| h.sits(beams)), Some(Why::Full));
    for _ in 0..1000 {
        on(&mut s, ArenaHead::rewind);
        full(&mut s);
        assert_eq!(on(&mut s, |h| h.sits(beams)), None, "said again inside the episode");
    }
    // another pass, and another reason of the same one, are news of their own
    full(&mut s);
    assert_eq!(on(&mut s, |h| h.sits(halos)), Some(Why::Full));
    on(&mut s, ArenaHead::refused);
    assert_eq!(on(&mut s, |h| h.sits(beams)), Some(Why::Refused), "a wrong handle is not a lack of room");
    for _ in 0..299 {
        on(&mut s, ArenaHead::rewind);
    }
    full(&mut s);
    assert_eq!(on(&mut s, |h| h.sits(beams)), None, "299 quiet frames do not end it");
    for _ in 0..300 {
        on(&mut s, ArenaHead::rewind);
    }
    full(&mut s);
    assert_eq!(on(&mut s, |h| h.sits(beams)), Some(Why::Full), "300 do");
}

#[test]
fn the_reason_is_the_last_refusals_own() {
    let (mut s, _) = open();
    // nothing was refused for room, so the arena is not blamed
    assert_eq!(on(&mut s, |h| h.sits(0)), Some(Why::Refused));
    // the engine block is refused once a frame and remembered: a later pass meets the memory, not the arena
    on(&mut s, |h| h.used = ARENA_CAP as i32);
    assert_eq!(on(&mut s, |h| h.engine(&[1; 32])), -1);
    assert_eq!(on(&mut s, |h| h.sits(3)), Some(Why::Full));
    assert_eq!(on(&mut s, |h| (h.engine(&[1; 32]), h.sits(4))), (ENGINE_REFUSED, Some(Why::Full)));
    // a block refused inside a record says the same as one refused outside it
    let (mut s, _) = open();
    on(&mut s, |h| h.used = ARENA_CAP as i32);
    assert_eq!(s.lend(0, ARENA_CAP as i32, |a| a.stage(&[1]).is_none()), Some(true));
    assert_eq!(on(&mut s, |h| h.sits(5)), Some(Why::Full));
}

/// Every pass has bits of its own for either reason, and the head keeps the size its mirror has.
#[test]
fn every_sitter_has_a_line_of_its_own() {
    let (mut s, _) = open();
    for pass in 0..SITTERS.len() as u8 {
        on(&mut s, ArenaHead::refused);
        assert_eq!(on(&mut s, |h| h.sits(pass)), Some(Why::Refused), "{pass}");
        on(&mut s, |h| h.used = ARENA_CAP as i32);
        assert_eq!(on(&mut s, |h| h.stage(&[1])), -1);
        assert_eq!(on(&mut s, |h| h.sits(pass)), Some(Why::Full), "{pass}");
    }
    assert!(SITTERS.len() * 2 <= 32);
    assert_eq!(size_of::<ArenaHead>(), 56);
}
