use super::*;
use alloc::collections::{BTreeMap, BTreeSet};

/// Parts by object: part `p` belongs to object `p % objects`.
struct Db {
    seat: Vec<i32>,
    home: Vec<Home>,
}

impl Homes for Db {
    fn object_of(&self, part: usize) -> Home {
        self.home[part % self.home.len()]
    }
    fn seat_of(&self, part: usize) -> i32 {
        self.seat[part]
    }
    fn set_seat(&mut self, part: usize, slot: i32) {
        self.seat[part] = slot;
    }
}

const SMALL: Sizes = Sizes { slots: 6, recipes: 4, parts: 9, objects: 3 };

fn world(n: Sizes) -> (Seats, Db) {
    let home = |object, flags| Home { object, lives: true, flags };
    let flags = [0, OBJ_STATIC, OBJ_STATIC | OBJ_TILE, OBJ_TILE];
    (Seats::new(n), Db { seat: vec![-1; n.parts], home: (0..n.objects).map(|o| home(o, flags[o % 4])).collect() })
}

fn clocks(s: &Seats) -> [i32; 5] {
    let c = &s.clocks;
    [&c.set, &c.still, &c.movers, &c.scenery, &c.tiles].map(Cell::get)
}

fn chain(s: &Seats, r: usize) -> Vec<i32> {
    let some = |i: i32| (i >= 0).then_some(i);
    core::iter::successors(some(s.first[r].get()), |&i| some(s.next[i as usize].get())).collect()
}

#[test]
fn a_slot_goes_back_to_the_next_part_under_a_tenancy_of_its_own() {
    let (mut s, mut db) = world(SMALL);
    let new = |i, still| Seated::New { slot: Slot(i), still };
    assert_eq!([0, 1, 2].map(|p| s.seat(&mut db, p, 3)), [new(0, false), new(1, true), new(2, true)]);
    assert_eq!((clocks(&s), chain(&s, 3)), ([4, 3, 2, 3, 2], [2, 1, 0].to_vec()));
    let was = s.tenancy(Slot(1));
    assert_eq!(s.seat(&mut db, 1, 3), Seated::Kept(Slot(1)));
    assert_eq!(s.seat(&mut db, 1, 0), Seated::Changed { slot: Slot(1), was: 3, still: true });
    assert_eq!((s.tenancy(Slot(1)), clocks(&s), chain(&s, 3), chain(&s, 0)), (was, [5, 4, 2, 4, 2], [2, 0].to_vec(), [1].to_vec()));

    // its object died and the row is a creature's by now: the seat was the world's all the same
    db.home[1] = Home { object: 1, lives: true, flags: 0 };
    assert_eq!(s.release(&mut db, 1), Some(Vacated { slot: Slot(1), still: true }));
    assert_eq!((s.release(&mut db, 1), clocks(&s), s.tenant(1)), (None, [6, 5, 2, 5, 2], (-1, -1)));
    s.release(&mut db, 0);
    assert_eq!([3, 4, 5].map(|p| s.seat(&mut db, p, 9)), [new(0, false), new(1, false), new(3, true)], "the last given back first");
    assert_ne!(s.tenancy(Slot(1)), was);
    assert_eq!((s.high(), s.lost(), s.wrong(&db, 0, 6)), (4, 0, Some((0, "it is in another recipe's chain"))), "no recipe has that number");
}

#[test]
fn a_full_table_refuses_and_a_stand_in_moves_no_tile() {
    let (mut s, mut db) = world(SMALL);
    s.stand_in(2, true);
    s.stand_in(99, true);
    for p in 0..6 {
        assert!(matches!(s.seat(&mut db, p, 0), Seated::New { .. }));
    }
    assert_eq!(clocks(&s)[4], 2, "part 5 is a static tile's and part 2 only looks like one");
    assert_eq!((s.seat(&mut db, 6, 0), s.seat(&mut db, 99, 0), s.release(&mut db, 99)), (Seated::Refused, Seated::Refused, None));
    assert_eq!((s.books.refused.get(), db.seat[6], s.books.live.get()), (1, -1, 6));
    // a part whose column names a slot that another sits in
    db.seat[7] = 3;
    assert_eq!((s.release(&mut db, 7), db.seat[7], s.tenant(3)), (None, -1, (3, 0)));
    s.release(&mut db, 3);
    assert_eq!(s.seat(&mut db, 7, 0), Seated::New { slot: Slot(3), still: true });
}

#[test]
fn a_tenancy_is_never_none() {
    assert_eq!([i32::MAX, -2, -1, 5].map(|n| Tenancy(n).next().0), [i32::MIN, -1, 1, 6]);
}

#[test]
fn who_churned_most_is_told_once() {
    let (mut s, mut db) = world(Sizes { slots: 8, recipes: 1, parts: 8, objects: 4 });
    for (p, times) in [(0, 1), (1, 3), (2, 2), (3, 3)] {
        for _ in 0..times {
            s.seat(&mut db, p, 0);
            s.release(&mut db, p);
        }
    }
    let counted = |s: &Seats| (s.books.still.get(), s.books.movers.get());
    assert_eq!((counted(&s), s.take_churn()), ((10, 8), Churn { object: [1, 3, 2], times: [6, 6, 4] }));
    assert_eq!((counted(&s), s.take_churn()), ((0, 0), Churn { object: [-1; 3], times: [0; 3] }));
}

#[test]
fn a_check_puts_the_table_back() {
    let (mut s, mut db) = world(SMALL);
    s.count(Counts { high: 2, live: 99, free: -1, avail: 0 });
    s.seat(&mut db, 0, 1);
    assert_eq!(db.seat[0], -1, "every slot was said to be taken");
    s.count(Counts { high: 2, ..Counts::default() });
    s.seat(&mut db, 0, 1);
    s.name(4, 8, 2);
    s.name(77, 8, 2);
    s.put_back(Counts::default());
    assert_eq!((s.high(), s.lost(), s.tenant(2), s.gate[2].enroll.get(), chain(&s, 1)), (0, 0, (-1, -1), 0, Vec::new()));
}

/// A million seatings and releases beside a map of who sits where.
#[test]
fn a_check_that_starts_with_free_slots_leaves_those_free() {
    let (mut s, mut db) = world(SMALL);
    for p in [0, 1] {
        s.seat(&mut db, p, 0);
    }
    for p in [0, 1] {
        s.release(&mut db, p);
    }
    let b = &s.books;
    let was = Counts { high: b.high.get(), live: b.live.get(), free: b.free.get(), avail: b.avail.get() };
    for p in 0..5 {
        s.seat(&mut db, p, 0);
    }
    for p in (0..5).rev() {
        s.release(&mut db, p);
    }
    s.put_back(was);
    let new = |i| Seated::New { slot: Slot(i), still: i > 0 };
    assert_eq!([0, 1, 2].map(|p| s.seat(&mut db, p, 0)), [0, 1, 2].map(new), "and none past the table's end");
    assert_eq!((s.high(), s.lost(), s.wrong(&db, 0, 6)), (3, 0, None));
}

#[test]
fn who_sits_where_is_as_the_map_says() {
    const STEPS: usize = if cfg!(miri) { 400 } else { 1_000_000 };
    let n = Sizes { slots: 24, recipes: 5, parts: 40, objects: 7 };
    let (mut s, mut db) = world(n);
    // the tenancy runs through its end and past none
    s.books.tenancy.set(-(STEPS as i32) / 8);
    let mut sits: BTreeMap<usize, (i32, i32, Tenancy)> = BTreeMap::new();
    let mut chains: Vec<Vec<i32>> = vec![Vec::new(); n.recipes];
    let mut had = BTreeSet::new();
    let (mut refused, mut seated) = (0, 0);
    let mut rng = 0x5eed_u64;
    let mut roll = |n: usize| {
        rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (rng >> 33) as usize % n
    };
    for step in 0..STEPS {
        // it fills, runs full for a while and empties, over and over
        let filling = step / 97 % 3 != 2;
        let (p, r) = (roll(n.parts), roll(n.recipes) as i32);
        if roll(4) == 0 {
            db.home[p % n.objects] = Home { object: p % n.objects, lives: roll(5) != 0, flags: [0, 2, 4, 6][roll(4)] };
        }
        let before = clocks(&s)[0];
        if filling || roll(3) == 0 {
            let got = s.seat(&mut db, p, r);
            let taken = sits.len();
            match sits.get_mut(&p) {
                Some((slot, was, t)) => {
                    let (slot, t) = (*slot, *t);
                    let want = if *was == r {
                        Seated::Kept(Slot(slot as u32))
                    } else {
                        let world = db.home[p % n.objects];
                        Seated::Changed { slot: Slot(slot as u32), was: *was, still: !world.lives || world.flags & OBJ_STATIC != 0 }
                    };
                    assert_eq!(got, want);
                    assert_eq!(s.tenancy(Slot(slot as u32)), t, "a kept slot is the same seating");
                    if *was != r {
                        chains[*was as usize].retain(|i| *i != slot);
                        chains[r as usize].insert(0, slot);
                        *was = r;
                    }
                }
                None if taken == n.slots => {
                    refused += 1;
                    assert_eq!(got, Seated::Refused);
                }
                None => {
                    let Seated::New { slot, .. } = got else { panic!("{got:?} with {taken} seated") };
                    assert!(sits.values().all(|v| v.0 != slot.number()), "a slot has one part");
                    let t = s.tenancy(slot);
                    assert!(t.0 != 0 && (cfg!(miri) || had.len() > 100_000 || had.insert(t.0)), "two seatings under one tenancy");
                    sits.insert(p, (slot.number(), r, t));
                    chains[r as usize].insert(0, slot.number());
                    seated += 1;
                }
            }
            assert_eq!(clocks(&s)[0] != before, !matches!(got, Seated::Kept(_) | Seated::Refused));
        } else {
            let got = s.release(&mut db, p);
            assert_eq!(got.map(|v| v.slot.number()), sits.get(&p).map(|v| v.0));
            if let Some((slot, r, _)) = sits.remove(&p) {
                chains[r as usize].retain(|i| *i != slot);
            }
        }
        assert_eq!((s.books.live.get() as usize, s.lost()), (sits.len(), 0));
        if step % 16 == 0 {
            assert_eq!(s.wrong(&db, 0, n.slots), None);
            assert!((0..n.recipes).all(|r| chain(&s, r) == chains[r]));
            assert!((0..n.parts).all(|p| db.seat[p] == sits.get(&p).map_or(-1, |v| v.0)));
        }
    }
    assert!(refused > 0 && seated > STEPS / 20, "{refused} refused, {seated} seated");
    for p in 0..n.parts {
        s.release(&mut db, p);
    }
    let b = &s.books;
    assert_eq!((b.live.get(), b.free.get(), b.high.get(), s.lost()), (0, n.slots as i32, n.slots as i32, 0));
    assert_eq!((b.seated.get(), b.released.get(), b.refused.get()), (seated as i32, seated as i32, refused));
    assert!((0..n.recipes).all(|r| s.first[r].get() < 0));
}
