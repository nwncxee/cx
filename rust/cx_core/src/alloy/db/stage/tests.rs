use alloc::vec;
use alloc::vec::Vec;

use super::*;
use crate::alloy::db::seats::{Gate, Seats, Sizes};

const N: usize = 4;

/// Four slots of a pass, all of them settled: slot `i` has part `i + 1` of object `i + 1`.
struct World {
    seats: Seats,
    parts: RecordTable,
    objects: RecordTable,
    part_obj: Vec<u32>,
    unseen: Vec<Unseen>,
    root: Vec<u32>,
    attach: Vec<u32>,
    flags: Vec<u16>,
    seam: Vec<u32>,
    slot: Vec<i32>,
    cls: Vec<u8>,
    dissolves: Vec<u8>,
    verdict: Vec<u8>,
    drawn: Vec<u8>,
    row: Vec<Row>,
    left: Vec<i32>,
    bone: Vec<i32>,
    lit: Vec<u8>,
    textures: Vec<i32>,
    record: Vec<Record>,
    params: Vec<Params>,
    sphere: Vec<[f32; 4]>,
    entered: Vec<i64>,
    composed: Vec<i32>,
    wet: Vec<u32>,
    bobs: Vec<u8>,
    authored: Vec<AtomicUsize>,
    ground: Vec<u8>,
    /// What slot 2 has otherwise than the others, with its gate.
    odd: fn(&mut Settled, &Gate),
    rest: Rest,
}

/// The pass's own numbers.
#[derive(Clone, Copy)]
struct Rest {
    epoch: i32,
    frame: i32,
    serial: i32,
    level_epoch: i32,
    any_wet: u8,
    any_bobs: u8,
    lighting: u8,
    levels: Levels,
}

impl World {
    fn new() -> Self {
        let mut objects = RecordTable::new(8, false, false);
        let mut parts = RecordTable::new(8, false, false);
        let ids: Vec<u32> = (0..N).map(|_| objects.alloc()).collect();
        (0..N).for_each(|_| {
            let _ = parts.alloc();
        });
        let of = |v: u32| core::iter::once(0).chain(ids.iter().map(move |_| v)).chain([0; 3]).collect::<Vec<u32>>();
        let own: Vec<u32> = core::iter::once(0).chain(ids.iter().copied()).chain([0; 3]).collect();
        let seats = Seats::new(Sizes { slots: N, recipes: 2, parts: 8, objects: 8 });
        for i in 0..N {
            seats.name(i, i as i32 + 1, 1);
        }
        let record = vec![Record { before: [0.0; 69], wet: 5.0, after: [0.0; 2] }; N];
        let params = vec![Params { before: [0.0; 17], wet: 5.0, after: [0.0; 4] }; N];
        Self {
            seats,
            parts,
            objects,
            part_obj: own.clone(),
            unseen: vec![Unseen::default(); 8],
            root: own,
            attach: of(0),
            flags: vec![0; 8],
            seam: vec![0; 8],
            slot: (0..N as i32).collect(),
            cls: vec![1; N],
            dissolves: vec![0; N],
            verdict: vec![9; N],
            drawn: vec![9; N],
            row: vec![Row::default(); N],
            left: vec![-1; N],
            bone: vec![-1; N],
            lit: vec![1; N],
            textures: vec![3; N],
            record,
            params,
            sphere: vec![[0.0, 0.0, 10.0, 1.0]; N],
            entered: vec![0; N],
            composed: vec![6; 8],
            wet: vec![0; 8],
            bobs: vec![0; 8],
            authored: (0..8).map(|_| AtomicUsize::new(0)).collect(),
            ground: vec![0; N],
            odd: |_, _| (),
            rest: Rest {
                epoch: 11,
                frame: 1,
                serial: 3,
                level_epoch: 4,
                any_wet: 0,
                any_bobs: 0,
                lighting: 1,
                levels: Levels {
                    eye: [0.0; 3],
                    scale: 1000.0,
                    px1: 500.0,
                    px2: 150.0,
                    char_px1: 100.0,
                    char_px2: 50.0,
                    bias: 1.0,
                    player: 0,
                    on: 1,
                    chars: 1,
                    player_full: 1,
                },
            },
        }
    }

    fn pass(&mut self) -> Pass {
        let r = self.rest;
        Pass {
            slot: self.slot.as_ptr(),
            cls: self.cls.as_ptr(),
            dissolves: self.dissolves.as_ptr(),
            verdict: self.verdict.as_mut_ptr(),
            drawn_dissolving: self.drawn.as_mut_ptr(),
            row: self.row.as_mut_ptr(),
            left: self.left.as_mut_ptr(),
            bone: self.bone.as_ptr(),
            lit: self.lit.as_ptr(),
            textures: self.textures.as_ptr(),
            record: self.record.as_ptr(),
            params: self.params.as_ptr(),
            sphere: self.sphere.as_ptr(),
            entered: self.entered.as_mut_ptr(),
            composed: self.composed.as_ptr(),
            wet: self.wet.as_ptr(),
            bobs: self.bobs.as_ptr(),
            authored: self.authored.as_ptr(),
            routed: self.slot.len() as i32,
            slots: N as i32,
            objects: 8,
            epoch: r.epoch,
            frame: r.frame,
            texture_serial: r.serial,
            level_epoch: r.level_epoch,
            any_wet: r.any_wet,
            any_bobs: r.any_bobs,
            lighting: r.lighting,
            levels: r.levels,
        }
    }

    fn stage(&self) -> Stage {
        let scene = Scene {
            parts: &self.parts,
            objects: &self.objects,
            part_count: 8,
            object_count: 8,
            part_obj: self.part_obj.as_ptr(),
            obj_unseen: self.unseen.as_ptr(),
            obj_root: self.root.as_ptr(),
            obj_attach: self.attach.as_ptr(),
            obj_flags: self.flags.as_ptr(),
            obj_seam: self.seam.as_ptr(),
        };
        // SAFETY: the world outlives the stage of one test's step.
        let stage = unsafe { Stage::over(self.seats.view(), scene) };
        for i in 0..N {
            let row = Row { slot: i as i32, item: i as i32 + 1, cls: 1, tid: 70 + i as i32, level: 9, ..Row::default() };
            let mut s = Settled {
                part_clock: 50,
                object_clock: 60,
                epoch: 11,
                enroll: 0,
                part: i as i32 + 1,
                composed: 6,
                level_epoch: 4,
                valid: 1,
                cls: 1,
                dissolves: 0,
                ground: self.ground[i],
                row: RowCell(row),
            };
            // SAFETY: a slot of the stage, and nobody else is in it.
            unsafe {
                let gate = &*self.seats.view().gate.add(i);
                gate.rec_gen.store(11, Relaxed);
                if i == 2 {
                    (self.odd)(&mut s, gate);
                }
                stage.settled().add(i).write(s);
            }
        }
        stage
    }

    /// Who is left to the full stage, one share after the other.
    fn walk(&mut self, shares: i32) -> Vec<(i32, bool)> {
        let stage = self.stage();
        let p = self.pass();
        let mut all = Vec::new();
        for w in 0..shares {
            // SAFETY: a pass of this world, and one share at a time.
            let did = unsafe { stage.share(&p, w, shares) };
            let cut = stage_chunk_bounds(p.routed, w, shares);
            assert_eq!((did.from, did.settled + did.left), (cut.from, cut.to - cut.from));
            all.extend(self.left[did.from as usize..][..did.left as usize].iter().map(|&l| (l >> 1, l & 1 != 0)));
        }
        all
    }
}

#[test]
fn who_changed_nothing_is_given_its_row_again() {
    for shares in 1..=5 {
        let mut w = World::new();
        assert_eq!(w.walk(shares), []);
        for i in 0..N {
            let want = Row { slot: i as i32, item: i as i32 + 1, cls: 1, tid: 70 + i as i32, level: 1, ..Row::default() };
            assert_eq!((w.row[i], w.verdict[i], w.drawn[i], w.entered[i]), (want, STAGED, 0, 1));
            // SAFETY: the seats of this world.
            assert_eq!(unsafe { &*w.seats.view().gate.add(i) }.rec_frame.load(Relaxed), 1);
        }
    }
}

/// Everything a settled slot is asked, one after the other: slot 2, of part 3 and object 3, changes and no other does.
#[test]
fn every_change_calls_for_the_full_stage() {
    type Change = fn(&mut World);
    let one: [(&str, Change); 18] = [
        ("another class", |w| w.cls[2] = 0),
        ("it dissolves", |w| w.dissolves[2] = 1),
        ("another part", |w| w.seats.name(2, 5, 1)),
        ("no part", |w| w.seats.name(2, -1, 1)),
        ("a part past the table", |w| w.seats.name(2, 8, 1)),
        ("no recipe", |w| w.seats.name(2, 3, -1)),
        ("posed", |w| w.bone[2] = 0),
        ("textures not final", |w| w.textures[2] = 0),
        ("textures of before", |w| w.textures[2] = 2),
        ("an object past the table", |w| w.part_obj[3] = 8),
        ("dimmed", |w| w.unseen[3].amount = 0.5),
        ("heard, not seen", |w| w.unseen[3].on = 1),
        ("composed anew", |w| w.composed[3] = 7),
        ("still wet when the water is gone", |w| w.record[2].wet = 21.0),
        ("in the water", |w| (w.rest.any_wet, w.wet[3]) = (1, 64)),
        ("bobs", |w| (w.rest.any_bobs, w.bobs[3]) = (1, 2)),
        ("rides on what bobs", |w| {
            (w.rest.any_bobs, w.bobs[1]) = (1, 1);
            w.root[3] = w.root[1];
            w.part_obj[1] = w.part_obj[2];
        }),
        ("a slot past the table", |w| w.slot[2] = N as i32),
    ];
    for (what, change) in one {
        let mut w = World::new();
        change(&mut w);
        assert_eq!(w.walk(2), [(2, false)], "{what}");
        assert_eq!((w.verdict[2], w.row[2]), (9, Row::default()), "{what}: nothing is said for it");
    }
    let marked = |parts: bool| {
        let mut w = World::new();
        let t = if parts { &mut w.parts } else { &mut w.objects };
        while t.head().mark <= 60 {
            t.mark(3, 1, |_| false);
        }
        w.walk(1)
    };
    assert_eq!((marked(true), marked(false)), (vec![(2, false)], vec![(2, false)]));
    let all: [(&str, Change); 5] = [
        ("another epoch", |w| w.rest.epoch = 12),
        ("another serial", |w| w.rest.serial = 4),
        ("no serial", |w| (w.rest.serial, w.textures) = (0, vec![0; N])),
        ("other mesh levels", |w| w.rest.level_epoch = 5),
        ("the lights are out", |w| w.rest.lighting = 0),
    ];
    for (what, change) in all {
        let mut w = World::new();
        change(&mut w);
        assert_eq!(w.walk(1).len(), N, "{what}");
    }
    // what the slot settled with, and what its gate says
    let odd: [(&str, fn(&mut Settled, &Gate)); 7] = [
        ("a tenancy newer than its record", |_, gate| gate.enroll.store(2, Relaxed)),
        ("a record of the tenancy before", |_, gate| gate.rec_enroll.store(2, Relaxed)),
        ("settled under the tenancy before", |s, gate| {
            gate.enroll.store(2, Relaxed);
            gate.rec_enroll.store(2, Relaxed);
            s.enroll = 0;
        }),
        ("a record of another epoch", |_, gate| gate.rec_gen.store(10, Relaxed)),
        ("settled in another epoch", |s, _| s.epoch = 10),
        ("never settled", |s, _| s.valid = 0),
        ("settled in another class", |s, _| s.cls = 0),
    ];
    for (what, change) in odd {
        let mut w = World::new();
        w.odd = change;
        assert_eq!(w.walk(1), [(2, false)], "{what}");
    }
    // a class that never settles, whatever is written there; the last that does; a part past the table on both sides
    for (cls, left) in [(3, vec![(2, false)]), (2, vec![])] {
        let mut w = World::new();
        w.cls[2] = cls;
        w.odd = if cls == 3 { |s, _| s.cls = 3 } else { |s, _| s.cls = 2 };
        assert_eq!(w.walk(1), left);
    }
    let mut w = World::new();
    w.seats.name(2, 8, 1);
    w.odd = |s, _| s.part = 8;
    assert_eq!(w.walk(1), [(2, false)]);
}

#[test]
fn what_does_not_call_for_it() {
    let same: [fn(&mut World); 5] = [
        |w| (w.lit, w.rest.lighting) = (vec![0; N], 0),
        |w| (w.lit[2], w.record[2].wet) = (0, 21.0),
        |w| (w.rest.any_wet, w.wet[3], w.record[2].wet) = (1, 64, 69.0),
        |w| (w.rest.any_wet, w.record[2].wet, w.params[2].wet) = (1, 21.0, 21.0),
        |w| (w.bobs[3], w.wet[3]) = (1, 64),
    ];
    for (k, change) in same.into_iter().enumerate() {
        let mut w = World::new();
        change(&mut w);
        assert_eq!(w.walk(1), [], "case {k}");
    }
}

#[test]
fn a_settled_slot_is_audited_in_its_turn() {
    let mut w = World::new();
    w.rest.frame = 62;
    assert_eq!(w.walk(1), [(2, true)]);
    assert_eq!((w.verdict[2], w.entered[2]), (9, 0));
    w.bone[2] = 0;
    assert_eq!(w.walk(1), [(2, false)], "who is not settled is not audited");
}

#[test]
fn the_level_is_the_eyes() {
    let mut w = World::new();
    let level = |w: &mut World| {
        assert_eq!(w.walk(1), []);
        w.row[2].level
    };
    // 1 unit of radius at 10: 200 pixels
    assert_eq!(level(&mut w), 1);
    w.rest.levels.eye[2] = 8.0;
    assert_eq!(level(&mut w), 0);
    w.rest.levels.eye = [100.0, 0.0, 10.0];
    assert_eq!(level(&mut w), 2);
    w.ground[2] = 1;
    assert_eq!(level(&mut w), 0, "ground under a sheet");
    w.part_obj[3] ^= INDEX_MASK + 1;
    assert_eq!(level(&mut w), 2, "ground of an object that is gone");
    w.part_obj[3] ^= INDEX_MASK + 1;
    w.ground[2] = 0;
    w.authored[3] = AtomicUsize::new(77);
    assert_eq!(level(&mut w), 0, "a model with levels of its own");
    w.authored[3] = AtomicUsize::new(0);
    assert_eq!(level(&mut w), 2);
    w.sphere[2][3] = NEVER_CULL;
    assert_eq!(level(&mut w), 0, "never culled");
    w.sphere[2][3] = 1.0;
    w.rest.levels.scale = 0.0;
    assert_eq!(level(&mut w), 0);
    w.rest.levels.scale = 1000.0;
    // 20 pixels: a character draws its last level below 50
    w.rest.levels.char_px2 = 10.0;
    for of in [3usize, 1] {
        // its own flag, that of what it is attached to, or that of its root
        w.flags[of] = 1;
        w.attach[3] = if of == 1 { w.root[1] } else { 0 };
        assert_eq!(level(&mut w), 1, "a creature by object {of}");
        w.flags[of] = 0;
    }
    w.attach[3] = 0;
    w.root[3] = w.part_obj[2];
    w.seam[2] = SEAM_CHARACTER;
    assert_eq!(level(&mut w), 1, "a character by its root");
    w.rest.levels.player = 2;
    assert_eq!(level(&mut w), 0, "the player's own");
    w.rest.levels.player_full = 0;
    assert_eq!(level(&mut w), 1);
    (w.rest.levels.player, w.rest.levels.player_full) = (1, 1);
    (w.seam[2], w.root[3], w.attach[3]) = (0, 0, w.root[1]);
    assert_eq!(level(&mut w), 0, "worn by the player");
    // a ring of attachments ends
    w.rest.levels.player = 0;
    (w.seam[2], w.root[3]) = (0, 0);
    w.attach[3] = w.part_obj[3];
    assert_eq!(level(&mut w), 2);
}

#[test]
fn the_structs_are_as_wide_as_they_should_be() {
    assert_eq!((size_of::<Row>(), size_of::<Settled>(), align_of::<Settled>()), (128, 192, 64));
    assert_eq!(core::mem::offset_of!(Settled, row), 64);
}

/// The full stage writes what a slot settled with: two at once do not meet, and a share on each of two threads is as good as one
/// after the other.
#[test]
fn shares_on_threads() {
    extern crate std;
    let mut w = World::new();
    w.bone[1] = 4;
    let stage = w.stage();
    let p = w.pass();
    struct Lent(Pass);
    // SAFETY: the shares of a pass write ranks of their own.
    unsafe impl Sync for Lent {}
    let p = &Lent(p);
    let stage = &stage;
    let did: Vec<Shared> = std::thread::scope(|s| {
        let of: Vec<_> = (0..4)
            .map(|w| {
                s.spawn(move || {
                    let p: &Lent = p;
                    // SAFETY: a share each.
                    unsafe { stage.share(&p.0, w, 4) }
                })
            })
            .collect();
        of.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(did.iter().map(|d| d.settled).sum::<i32>(), 3);
    assert_eq!((did[1].left, w.left[1]), (1, 2));
}
