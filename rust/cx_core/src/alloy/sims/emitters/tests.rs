use alloc::vec::Vec;

use super::motion::motion;
use super::step::{EPSILON, Hand};
use super::vec3::{V3, ZERO, about, arc, nearest, rotate, sub, up};
use super::{Ask, CHUNK_BORN, Frame, Kept, MAX_SLOTS, Maths, Particle, Sim, Slot, Tell, flag, halt, mode};
use crate::alloy::core::world_impulses::WorldImpulsesCore;
use crate::alloy::scene::emitter_sim::{emit_land_p2p, emit_land_standard, emit_should_defer_explosion_burst, emit_want_f32};
use crate::alloy::scene::types::Vec3F;
use crate::alloy::sims::emitter_pool::round_block_size;

mod churn;
mod walk;

struct Std;
impl Maths for Std {
    fn sin(x: f32) -> f32 {
        x.sin()
    }
    fn cos(x: f32) -> f32 {
        x.cos()
    }
    fn pow(x: f32, y: f32) -> f32 {
        x.powf(y)
    }
    fn sqrt(x: f32) -> f32 {
        x.sqrt()
    }
}

const STILL: [f32; 4] = [1.0, 0.0, 0.0, 0.0];

fn near(a: V3, b: V3) -> bool {
    sub(a, b).iter().all(|d| d.abs() < 1e-4)
}

fn ask(part: i32, mode: i32) -> Ask {
    Ask { part, mode, scale: 1.0, part_scale: 1.0, has_owner: 1, world_rot: STILL, owner_rot: STILL, ..Ask::default() }
}

fn frame(n: i32, dt: f32) -> Frame<'static> {
    Frame { frame: n, dt, steps: true, animates: true, first: true, last: true, again: false, has_eye: false, eye: ZERO, wind: None, stirs: false, strength: 0.0, gain: 0.0 }
}

fn sim() -> Sim {
    Sim::new(64, 64, 64)
}

fn sim_of(emitters: usize, parts: usize) -> Sim {
    Sim::new(emitters, parts, 64)
}

/// One frame, all of it.
fn step(s: &mut Sim, n: i32, dt: f32, asks: &[Ask]) {
    s.begin(n);
    assert_eq!(s.run::<Std>(&frame(n, dt), None, asks), halt::DONE);
}

fn slot(s: &Sim, part: i32) -> &Slot {
    s.slots.iter().find(|x| x.cap > 0 && x.part == part).expect("the part has a slot")
}

fn living(s: &Sim, part: i32) -> Vec<Particle> {
    let x = slot(s, part);
    (0..x.live).map(|i| s.records[s.index[(x.base + i) as usize] as usize - 1]).collect()
}

fn hand(slot: Slot, n: i32, f: impl FnOnce(&mut Hand)) -> (Slot, Vec<Particle>, Tell) {
    let (mut slot, mut tell, mut casts) = (slot, Tell::default(), Vec::new());
    let mut block: Vec<u32> = (1..=n as u32).collect();
    let mut records: Vec<Particle> = (0..n).map(|i| Particle { pos: [i as f32, 0.0, 0.0], ..Particle::default() }).collect();
    f(&mut Hand { slot: &mut slot, block: &mut block, records: &mut records, tell: &mut tell, casts: &mut casts, born: &mut [] });
    (slot, records, tell)
}

#[test]
fn turns_and_ways() {
    let half = core::f32::consts::FRAC_PI_2;
    let (x, y, z) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    assert!(near(up(STILL), z));
    assert!(near(up(about::<Std>(x, half)), [0.0, -1.0, 0.0]), "a quarter turn about X tips +Z to -Y");
    assert!(near(rotate(about::<Std>(z, half), x), y));
    assert!(near(rotate(arc::<Std>(x, y), x), y));
    assert!(near(rotate(arc::<Std>(x, [-1.0, 0.0, 0.0]), x), [-1.0, 0.0, 0.0]), "an arc between opposite ways is ambiguous, not no number");
    assert!(near(nearest(ZERO, [10.0, 0.0, 0.0], [3.0, 4.0, 0.0]), [3.0, 0.0, 0.0]));
    assert_eq!(nearest(ZERO, [10.0, 0.0, 0.0], [-5.0, 0.0, 0.0]), ZERO, "the nearest point is one of the way, not of its line");
}

#[test]
fn speeds_take_the_scale_of_the_object() {
    let small = Ask { scale: 0.1, ..Ask::default() };
    assert_eq!(motion(&small), 0.1);
    assert_eq!(motion(&Ask { flags: flag::P2P, ..small }), 1.0, "a target sets the reach of what is aimed at it");
    assert_eq!(motion(&Ask { chunk: 1, ..small }), 1.0);
}

#[test]
fn a_bolt_is_broken_the_same_way_from_the_same_seed() {
    let ask = |r: f32| Ask { bolt_radius: r, scale: 1.0, ..Ask::default() };
    let broken = |r: f32| hand(Slot { cap: 9, live: 9, rng: 0x0123_4567, ..Slot::default() }, 9, |h| h.fractal(&ask(r), [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 4, 4)).1;
    let bolt = broken(1.0);
    assert!(bolt[4].pos[0] == 4.0 && (bolt[4].pos[1] != 0.0 || bolt[4].pos[2] != 0.0), "the middle goes aside, not along");
    assert_ne!(bolt[2].pos, [2.0, 0.0, 0.0], "and so do the halves");
    assert_eq!(bolt, broken(1.0));
    assert_eq!(broken(0.0)[4].pos, [4.0, 0.0, 0.0], "no radius is a straight bolt, not a division by nothing");
}

#[test]
fn every_birth_a_full_block_refuses_is_counted() {
    let (_, _, tell) = hand(Slot { cap: 4, live: 4, ..Slot::default() }, 4, |h| {
        assert_eq!(h.take(), None);
        assert_eq!(h.room(3), 0);
    });
    assert_eq!((tell.cap_lost, tell.born), (4, 0));
    let (_, _, tell) = hand(Slot { cap: 4, live: 1, ..Slot::default() }, 4, |h| assert_eq!((h.room(3), h.room(5)), (3, 3)));
    assert_eq!(tell.cap_lost, 2);
}

#[test]
fn a_block_has_room_for_what_its_emitter_can_bear() {
    assert_eq!(emit_want_f32(mode::SINGLE, 100.0, 10.0, 1.0), 1);
    assert_eq!(emit_want_f32(mode::LIGHTNING, 12.0, 3.0, 0.1), 12);
    assert!(emit_want_f32(mode::EXPLOSION, 50.0, 0.5, 0.016) >= 50, "the whole burst, though rate x life is a part of it");
    assert!(emit_want_f32(mode::FOUNTAIN, 10.0, 4.0, 0.1) >= 42);
    assert!(emit_want_f32(mode::FOUNTAIN, 10.0, 4.0, 1.0) > emit_want_f32(mode::FOUNTAIN, 10.0, 4.0, 0.016));
    assert!(emit_want_f32(mode::FOUNTAIN, 0.0, 0.0, 0.0) >= 1 && emit_want_f32(mode::LIGHTNING, 0.0, 0.0, 0.0) == 1);
    let max = MAX_SLOTS as u32;
    assert_eq!([1, 32, 33, MAX_SLOTS, 0, -5].map(|n| round_block_size(n, max)), [1, 32, 64, max, 1, 1]);
}

#[test]
#[cfg_attr(miri, ignore = "thousands of particles, and all of it safe code")]
fn a_block_is_as_large_as_what_lives_in_it() {
    let mut s = sim();
    let far = [3000.0, -4000.0, 0.0];
    step(&mut s, 1, 0.1, &[Ask { birth_rate: 10.0, life: 1.0, trail: 1, world_pos: far, owner_pos: far, ..ask(1, mode::FOUNTAIN) }]);
    assert_eq!(slot(&s, 1).cap, 16, "a trail has room for its way, and not for that from the world's origin");
    let ages = Ask { birth_rate: 100.0, life: 1e6, ..ask(2, mode::FOUNTAIN) };
    step(&mut s, 2, 0.1, &[ages]);
    assert_eq!((slot(&s, 2).cap, s.tell().cap_lost), (4096, 0));
    for n in 3..70 {
        step(&mut s, n, 1.0, &[ages]);
    }
    assert_eq!((slot(&s, 2).cap, slot(&s, 2).live, s.tell().cap_lost), (8192, 6710, 0), "and yet nobody is refused");
    for bad in [f32::INFINITY, f32::MAX] {
        step(&mut s, 80, 0.01, &[Ask { birth_rate: 10.0, life: bad, ..ask(3, mode::FOUNTAIN) }]);
        assert!(slot(&s, 3).cap <= 4096);
    }
}

#[test]
#[cfg_attr(miri, ignore = "thousands of particles, and all of it safe code")]
fn a_bolt_of_an_absurd_rate_has_no_more_than_the_most_links() {
    let bolt = |part, rate| Ask { birth_rate: rate, has_target: 1, target_pos: [1.0, 0.0, 0.0], bolt_delay: 9.0, ..ask(part, mode::LIGHTNING) };
    for rate in [1e7, 3e9, f32::MAX] {
        let mut s = sim();
        for n in 0..3 {
            step(&mut s, n, 0.1, &[bolt(1, rate), bolt(2, 6000.0)]);
        }
        let (absurd, sane) = (slot(&s, 1), slot(&s, 2));
        assert_eq!((absurd.live, absurd.cap, sane.live), (65_536, 65_536, 6000), "at a rate of {rate}");
        assert!(s.records.len() <= 1 << 18 && s.tell().cap_lost > 0, "{} records, {} lost", s.records.len(), s.tell().cap_lost);
    }
}

#[test]
fn what_lands_is_thrown_back_or_lies() {
    let v = |[x, y, z]: V3| Vec3F { x, y, z };
    let z = v([0.0, 0.0, 1.0]);
    // a step is taken as one of 0.033 s, never by less than half nor by more than itself
    for (dt, want) in [(1.0 / 60.0, 3.75), (0.05, 10.0 * 0.75 * 0.5 * (0.033 / 0.05)), (0.2, 1.875), (0.0, 3.75)] {
        let o = emit_land_standard(0.5, false, 0.0, v(ZERO), v([4.0, 0.0, -10.0]), z, dt);
        assert!((o.vel.x - 3.0).abs() < 1e-4 && (o.vel.z - want).abs() < 1e-4, "dt {dt}: {:?}", o.vel);
    }
    let o = emit_land_p2p(0.5, false, 0.0, v(ZERO), v([2.0, 0.0, -4.0]), z);
    assert!(near([o.vel.x, o.vel.y, o.vel.z], [1.0, 0.0, 2.0]) && o.landed == 0 && (o.pos.z - 0.005).abs() < 1e-5);
}

#[test]
fn a_burst_waits_for_its_texture_and_no_longer_than_half_a_second() {
    let waits = |chunk, asked, clock, pending, dt, wait| {
        let o = emit_should_defer_explosion_burst(chunk, asked, 6, clock, pending, dt, wait);
        (o.defer != 0).then_some(o.next_wait)
    };
    let once = waits(false, true, 0.0, true, 0.1, 0.0).unwrap();
    let twice = waits(false, true, 0.0, true, 0.2, once).unwrap();
    assert!(once > 0.09 && twice > 0.29);
    assert_eq!(waits(false, true, 0.0, false, 0.016, twice), None, "it has come");
    let long = waits(false, true, 0.0, true, 0.4, 0.0).unwrap();
    assert_eq!(waits(false, true, 0.0, true, 0.2, long), None, "it does not come");
    assert_eq!([waits(true, true, 0.0, true, 0.016, 0.0), waits(false, true, 1.0, true, 0.016, 0.0), waits(false, false, 0.0, true, 0.016, 0.0)], [None; 3]);
}

#[test]
fn a_burst_that_waits_keeps_its_wish_and_bursts_when_the_texture_is_there() {
    let mut s = sim();
    let mut a = Ask { birth_rate: 6.0, life: 5.0, detonate: 1, tex: 7, tex_pending: 1, ..ask(3, mode::EXPLOSION) };
    step(&mut s, 1, 0.1, &[a]);
    assert_eq!((s.answers[0].asked, slot(&s, 3).live, slot(&s, 3).tex), (1, 0, 7));
    (a.tex, a.tex_pending) = (0, 0);
    step(&mut s, 2, 0.1, &[a]);
    assert_eq!((s.answers[0].asked, slot(&s, 3).live, slot(&s, 3).tex_wait), (2, 6, 0.0));
    step(&mut s, 3, 0.1, &[a]);
    assert_eq!(slot(&s, 3).live, 6, "one wish is one burst, however long it is held");
}

#[test]
fn the_nearest_is_drawn_first_and_one_objects_by_their_order() {
    let mut s = sim();
    let at = |part, x: f32, obj, order| Ask { birth_rate: 1.0, owner_pos: [x, 0.0, 0.0], obj, order, ..ask(part, mode::SINGLE) };
    let drawn = |s: &Sim| s.drawn.iter().map(|k| s.slots[k.slot as usize].part).collect::<Vec<_>>();
    let mut asks = [at(1, 3.0, 1, 0), at(2, 1.0, 2, 0), at(3, 2.0, 9, 7), at(4, 2.0, 9, 2)];
    step(&mut s, 1, 0.1, &asks);
    assert_eq!(drawn(&s), [2, 4, 3, 1]);
    s.reset_all();
    asks[3].obj = 8;
    step(&mut s, 2, 0.1, &asks);
    assert_eq!(drawn(&s), [2, 3, 4, 1], "two objects as far away as each other stay in the walk's order");
}

#[test]
#[cfg_attr(miri, ignore = "a sine of Miri's is another one each time")]
fn a_walk_in_two_calls_is_one_walk() {
    let asks: Vec<Ask> = (1..9).map(|p| Ask { birth_rate: 30.0, life: 1.0, velocity: 1.0, spread: 0.5, rand_vel: 1.0, spin: 1.0, owner_pos: [p as f32, 0.0, 0.0], ..ask(p, mode::FOUNTAIN) }).collect();
    let (mut whole, mut parts) = (sim(), sim());
    for n in 1..20 {
        step(&mut whole, n, 0.05, &asks);
        parts.begin(n);
        let (a, b) = asks.split_at(3);
        assert_eq!(parts.run::<Std>(&Frame { last: false, ..frame(n, 0.05) }, None, a), halt::DONE);
        assert_eq!(parts.run::<Std>(&Frame { first: false, ..frame(n, 0.05) }, None, b), halt::DONE);
    }
    assert_eq!((&whole.slots, &whole.drawn), (&parts.slots, &parts.drawn));
    asks.iter().for_each(|a| assert_eq!(living(&whole, a.part), living(&parts, a.part)));
    assert_eq!(whole.tell(), parts.tell());
}

#[test]
fn a_blast_stirs_the_air_before_its_particles_are_born() {
    let mut s = sim();
    let bomb = Ask { birth_rate: 4.0, life: 1.0, detonate: 1, wind_strength: 3.0, world_pos: [1.0, 2.0, 3.0], ..ask(2, mode::EXPLOSION) };
    let asks = [Ask { birth_rate: 1.0, ..ask(1, mode::SINGLE) }, bomb, Ask { birth_rate: 1.0, ..ask(3, mode::SINGLE) }];
    let f = frame(1, 0.1);
    s.begin(1);
    assert_eq!(s.run::<Std>(&f, None, &asks), halt::BLAST);
    assert_eq!((s.blast.ask, s.blast.at, s.blast.projectile), (1, [1.0, 2.0, 3.0], 0));
    assert_eq!((slot(&s, 1).live, slot(&s, 2).live, s.answers[2].slot), (1, 0, -1));
    assert_eq!(s.run::<Std>(&Frame { again: true, ..f }, None, &asks), halt::DONE);
    assert_eq!((slot(&s, 2).live, slot(&s, 3).live, s.answers[1].asked), (4, 1, 2));
    s.begin(2);
    assert_eq!(s.run::<Std>(&frame(2, 0.1), None, &asks), halt::DONE, "who is still asked has gone off already");
    assert_eq!(slot(&s, 2).live, 4);
    // what C# never came back to is not gone on with
    let mut s = sim();
    assert_eq!(s.run::<Std>(&f, None, &asks), halt::BLAST);
    assert_eq!(s.run::<Std>(&f, None, &asks[..1]), halt::DONE);
    assert_eq!((s.answers.len(), s.at), (1, super::At::Ask(0)));
    assert_eq!(s.run::<Std>(&Frame { again: true, ..f }, None, &asks), halt::DONE, "nothing is left to go on with");
}

#[test]
fn a_projectile_leaves_a_wake() {
    let (mut s, mut air) = (sim(), WorldImpulsesCore::default());
    let at = |x: f32, projectile| Ask { wind_strength: 3.0, projectile, world_pos: [x, 0.0, 0.0], life: 1.0, ..ask(1, mode::EXPLOSION) };
    let f = |n| Frame { stirs: true, strength: 1.0, gain: 1.0, ..frame(n, 0.016) };
    s.run::<Std>(&f(1), Some(&mut air), &[at(0.0, 1)]);
    s.run::<Std>(&f(2), Some(&mut air), &[at(0.4, 1)]);
    assert_eq!((s.wakes.len(), s.wakes[0].was, s.wakes[0].now, air.any_wakes != 0), (1, [0.0; 3], [0.4, 0.0, 0.0], true));
    s.heard();
    s.run::<Std>(&f(3), Some(&mut air), &[Ask { on_creature: 1, ..at(0.8, 1) }]);
    assert!(s.wakes.is_empty(), "what a creature wears is no projectile");
}

#[test]
fn what_the_ground_cut_lies_where_it_was_cut() {
    let mut s = sim();
    let a = Ask { birth_rate: 1.0, life: 9.0, velocity: 0.0, gravity: 1.0, flags: flag::BOUNCE, scene: 1, world_pos: [0.0, 0.0, 1.0], ..ask(1, mode::SINGLE) };
    step(&mut s, 1, 0.1, &[a]);
    let mut n = 2;
    let casts = loop {
        s.begin(n);
        let why = s.run::<Std>(&frame(n, 0.1), None, &[a]);
        if why == halt::CASTS {
            break s.casts.len();
        }
        n += 1;
    };
    assert_eq!((casts, s.casts[0].ask, s.casts[0].hit), (1, 0, 0));
    (s.casts[0].hit, s.casts[0].point, s.casts[0].normal) = (1, [0.0, 0.0, 0.5], ZERO);
    assert_eq!(s.run::<Std>(&Frame { again: true, ..frame(n, 0.1) }, None, &[a]), halt::DONE);
    let p = living(&s, 1)[0];
    assert!(p.splat == 1 && near(p.pos, [0.0, 0.0, 0.52]) && near(p.splat_normal, [0.0, 0.0, 1.0]), "{p:?}");
    assert_eq!((s.tell().casts, s.tell().hits, s.tell().landed), (1, 1, 1));
    step(&mut s, n + 1, 0.1, &[a]);
    assert_eq!(living(&s, 1)[0].pos, p.pos, "what lies is not moved");
}

#[test]
#[cfg_attr(miri, ignore = "thousands of particles, and all of it safe code")]
fn growing_takes_everybody_along_and_a_dead_part_gives_all_back() {
    let mut s = sim();
    let bolt = |part, rate, tex| Ask { birth_rate: rate, life: 1.0, has_target: 1, target_pos: [1.0, 0.0, 0.0], bolt_delay: 9.0, tex, ..ask(part, mode::LIGHTNING) };
    step(&mut s, 1, 0.0, &[bolt(1, 8.0, 5), bolt(2, 100.0, 6)]);
    for (part, roll) in [(1, 42.0), (2, 99.0)] {
        let at = s.index[slot(&s, part).base as usize] as usize - 1;
        s.records[at].roll = roll;
    }
    let owns: Vec<u32> = living(&s, 1).iter().map(|p| p.own).collect();
    step(&mut s, 2, 0.0, &[bolt(1, 6000.0, 0), bolt(2, 100.0, 8)]);
    assert_eq!((s.grew.last().copied(), s.index.len(), s.released.as_slice()), (Some(s.records.len() as u32), s.records.len(), &[8][..]), "a texture nobody needed goes back");
    assert_eq!((living(&s, 1)[0].roll, living(&s, 1).len(), living(&s, 2)[0].roll), (42.0, 6000, 99.0));
    let own: Vec<u32> = living(&s, 1).iter().map(|p| p.own).collect();
    assert!(own.starts_with(&owns) && own.windows(2).all(|w| w[0] != w[1]), "the number of a particle goes with it");
    s.heard();
    let was = *slot(&s, 2);
    s.forget_part(2);
    assert_eq!(s.released, [6]);
    assert!(s.index[was.base as usize..(was.base + was.cap) as usize].iter().all(|&e| e == 0));
    let top = s.pool.slot_top;
    step(&mut s, 3, 0.0, &[bolt(3, 100.0, 0)]);
    assert_eq!(s.pool.slot_top, top, "the next emitter has the block that came back");
    s.begin_anew();
    assert_eq!((s.index.len(), s.records.len(), s.pool.tab_n, s.pool.slot_top), (0, 0, 0, 0));
}

#[test]
fn a_record_keeps_its_object_and_a_block_that_moves_takes_the_living_ones_along() {
    let mut s = sim();
    let gibs = |rate, life| Ask { birth_rate: rate, life, chunk: 1, ..ask(1, mode::FOUNTAIN) };
    step(&mut s, 1, 0.5, &[gibs(4.0, 9.0)]);
    let x = *slot(&s, 1);
    assert_eq!((x.live, x.chunk), (2, 1));
    let rec = |s: &Sim, i: i32| s.index[(slot(s, 1).base + i) as usize] as usize - 1;
    for i in 0..3 {
        let r = rec(&s, i);
        assert_eq!(s.chunk_flags[r] & CHUNK_BORN != 0, i < 2);
        (s.chunk_obj[r], s.chunk_flags[r]) = (100 + i as u32, 1);
    }
    step(&mut s, 2, 0.0, &[gibs(200.0, 9.0)]);
    assert_ne!(slot(&s, 1).base, x.base);
    assert_eq!([0, 1].map(|i| (s.chunk_obj[rec(&s, i)], s.chunk_flags[rec(&s, i)])), [(100, 1), (101, 1)]);
    assert_eq!(s.freed, [102], "the object of a record nobody lives in goes with its block");
    s.heard();
    s.forget_part(1);
    s.freed.sort_unstable();
    assert_eq!(s.freed, [100, 101]);
    assert!(s.chunk_obj.iter().all(|&o| o == 0));
}

#[test]
fn a_slot_that_says_what_cannot_be_is_counted() {
    let whole = || {
        let mut s = sim();
        step(&mut s, 1, 0.5, &[Ask { birth_rate: 8.0, life: 5.0, ..ask(1, mode::FOUNTAIN) }, Ask { birth_rate: 1.0, ..ask(2, mode::SINGLE) }]);
        s.forget_part(2);
        s
    };
    assert!(whole().sound(0) && whole().sound(1));
    let wrong: [fn(&mut Sim); 9] = [
        |s| s.slots[0].live = s.slots[0].cap + 1,
        |s| s.slots[0].part_gen += 1,
        |s| s.slots[0].base += 1,
        |s| s.slots[0].cap = i32::MAX,
        |s| s.pool.slot_of_part[1] = 0,
        |s| s.index[0] = 0,
        |s| s.index[0] = s.index[1],
        |s| s.index[0] = 1000,
        |s| (s.slots[0].part, s.slots[0].tex) = (-1, 4),
    ];
    for (k, f) in wrong.into_iter().enumerate().step_by(if cfg!(miri) { 3 } else { 1 }) {
        let mut s = whole();
        f(&mut s);
        assert!(!s.sound(0), "fault {k}");
        s.begin(2);
        s.reclaim();
        assert_eq!(s.tell().astray, 1);
    }
}

#[test]
fn a_map_entry_that_went_missing_is_found_again() {
    let mut s = sim();
    (1..9).for_each(|p| assert_eq!(s.find(p, 1, 1), Some(p as usize - 1)));
    s.pool.set_map_raw(3, 0);
    s.pool.set_map_raw(4, 1);
    assert_eq!((s.find(3, 1, 1), s.find(4, 1, 1), s.pool.tab_n), (Some(2), Some(3), 8));
    assert_eq!((s.find(4, 2, 1), s.find(-1, 1, 1)), (Some(3), None), "another object's part of that number is another emitter");
}

#[test]
fn a_full_table_lets_the_one_go_that_nobody_saw_for_longest() {
    let mut s = sim_of(4, 32);
    s.begin(1);
    (1..5).for_each(|p| assert!(s.find(p, 1, 1).is_some()));
    assert_eq!(s.find(9, 1, 1), None, "all were seen just now");
    s.begin(5);
    s.slots[0].seen = 5;
    assert_eq!(s.find(9, 1, 1), Some(1), "C# saw the first one, which it only writes into the slot");
    assert_eq!((s.pool.slot_of_part[2], s.tell().reclaimed), (0, 1));
}

#[test]
fn a_resting_emitter_that_is_looked_at_is_not_forgotten() {
    let mut s = sim();
    let a = Ask { birth_rate: 1.0, ..ask(1, mode::SINGLE) };
    step(&mut s, 1, 0.1, &[a]);
    assert!(!s.drawn.is_empty() && !s.answers.is_empty());
    for n in 2..400 {
        if n < 200 {
            s.slots[0].seen = n;
        }
        step(&mut s, n, 0.1, &[]);
        assert!(s.drawn.is_empty() && s.answers.is_empty());
        assert_eq!(s.slots[0].part, if n <= 199 + 120 { 1 } else { -1 }, "frame {n}");
    }
}

#[test]
fn numbers_that_are_none_do_no_harm() {
    let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, -1.0, 0.0];
    for (i, &x) in bad.iter().enumerate().take(if cfg!(miri) { 1 } else { bad.len() }) {
        for m in 0..4 {
            let mut s = sim();
            let a = Ask {
                birth_rate: if x.abs() > 1e6 || x.is_nan() { 20.0 } else { x }, life: x, velocity: x, rand_vel: x, spread: x, spin: x, gravity: x, scale: x, spawn_x: x, spawn_y: x, frame_end: x,
                cone_cap: x, zig_zag: x, bolt_radius: x, world_pos: [x; 3], has_target: 1, target_pos: [x; 3], flags: 0x7ff & !flag::BOUNCE, detonate: 1, ..ask(1, m)
            };
            for n in 1..4 {
                step(&mut s, n, if i % 2 == 0 { x } else { 0.1 }, &[a]);
            }
        }
    }
    assert!(EPSILON > 0.0 && Kept::default().seeded == 0);
}
