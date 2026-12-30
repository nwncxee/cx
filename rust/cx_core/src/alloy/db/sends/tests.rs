use super::*;
use alloc::vec;

/// Records of a table, and textures there are; those from [`LATE`] on have no place yet.
const N: usize = 64;
const TEXTURES: usize = 12;
const LATE: usize = 9;

/// The device: what it was sent, and what a draw there would sample.
struct Device {
    sends: Sends,
    keys: Keys,
    names: Vec<[u32; MAPS]>,
    place: [u32; TEXTURES],
    asked: Vec<u32>,
    places: Vec<[u32; MAPS]>,
}

impl Device {
    fn new() -> Self {
        let mut d = Self {
            sends: Sends::default(),
            keys: Keys { table: 1, moved: 1, white: 90, clear: 92, none: 91 },
            names: vec![[0; MAPS]; N],
            place: core::array::from_fn(|k| if k > 0 && k < LATE { 100 + k as u32 } else { 0 }),
            asked: Vec::new(),
            places: vec![[0; MAPS]; N],
        };
        for i in 0..N {
            d.names[i][0] = (1 + i % (LATE - 1)) as u32;
        }
        assert!(d.frame(&[], true));
        d
    }

    /// A frame; what was marked is on the device afterwards.
    fn frame(&mut self, marked: &[i32], all: bool) -> bool {
        self.asked.clear();
        let (place, asked) = (&self.place, &mut self.asked);
        let whole = self.sends.plan(self.keys, marked, all, &self.names, |name| {
            asked.push(name);
            place[name as usize]
        });
        let (records, textures) = self.sends.runs();
        if whole {
            self.places.copy_from_slice(self.sends.places());
        }
        for r in textures {
            let run = r.first as usize..(r.first + r.count) as usize;
            self.places[run.clone()].copy_from_slice(&self.sends.places()[run]);
        }
        for i in (0..N).filter(|&i| all || marked.contains(&(i as i32))) {
            assert!(whole || records.iter().any(|r| (r.first..r.first + r.count).contains(&(i as i32))), "record {i} is not sent");
            for k in 0..MAPS {
                let name = self.names[i][k] as usize;
                let want = match (k, name) {
                    _ if name != 0 && self.place[name] != 0 => self.place[name],
                    (0, 0) => self.keys.white,
                    (0, _) => self.keys.clear,
                    _ => self.keys.none,
                };
                assert_eq!(self.places[i][k], want, "map {k} of record {i}");
            }
        }
        whole
    }

    fn runs(&self) -> (Vec<(i32, i32)>, Vec<(i32, i32)>) {
        let (a, b) = self.sends.runs();
        let pairs = |r: &[Run]| r.iter().map(|r| (r.first, r.count)).collect();
        (pairs(a), pairs(b))
    }
}

#[test]
fn records_that_lie_together_go_as_one() {
    let mut d = Device::new();
    assert!(!d.frame(&[], false));
    assert_eq!(d.runs(), (vec![], vec![]));
    assert!(!d.frame(&[30, 5, -1, 5, N as i32, i32::MIN, i32::MAX, 18, 31], false));
    // 12 between 5 and 18, 11 between 18 and 30
    assert_eq!(d.runs(), (vec![(5, 27)], vec![]));
    d.frame(&[5, 19], false);
    assert_eq!(d.runs().0, [(5, 1), (19, 1)]);
    for i in [2, 19, 37] {
        d.names[i][3] = 1;
    }
    d.frame(&[2, 19, 37], false);
    assert_eq!(d.runs(), (vec![(2, 1), (19, 1), (37, 1)], vec![(2, 18), (37, 1)]));
}

#[test]
fn a_texture_is_asked_for_once_for_as_long_as_it_stands() {
    let mut d = Device::new();
    d.names[7] = [1, 2, 0, 3, 0, 0, 0, 0];
    d.frame(&[7], false);
    assert_eq!((d.asked.clone(), d.runs().1), (vec![1, 2, 3], vec![(7, 1)]));
    d.frame(&[7], false);
    assert_eq!((d.asked.len(), d.runs()), (0, (vec![(7, 1)], vec![])));
    // one that waits is asked for again until it has room, which nobody has to say
    d.names[7][1] = LATE as u32;
    d.frame(&[7], false);
    d.frame(&[7], false);
    assert_eq!((d.asked.clone(), d.runs().1), (vec![1, LATE as u32, 3], vec![]));
    d.place[LATE] = 77;
    d.frame(&[7], false);
    assert_eq!(d.runs().1, [(7, 1)]);
    d.frame(&[7], false);
    assert_eq!(d.asked, []);
    d.place[1] = 0;
    d.keys.moved += 1;
    d.frame(&[7], false);
    assert_eq!((d.asked.clone(), d.runs().1), (vec![1, LATE as u32, 3], vec![(7, 1)]));
}

#[test]
fn whatever_the_places_hang_on_asks_anew() {
    let turns: [fn(&mut Keys); 5] = [|k| k.moved += 1, |k| k.white += 5, |k| k.clear += 5, |k| k.none += 5, |k| k.table += 1];
    for turn in turns {
        let mut d = Device::new();
        turn(&mut d.keys);
        if d.keys.table != 1 {
            d.places.fill([0; MAPS]);
        }
        d.frame(&[3], false);
        assert_eq!(d.asked.len(), 1);
        d.frame(&[3], false);
        assert_eq!(d.asked.len(), 0);
    }
    // the turns begin again, and what was known in the first of them is not known now
    let mut d = Device::new();
    d.sends.turn = u32::MAX;
    d.keys.moved += 1;
    d.frame(&[3], false);
    assert_eq!((d.sends.turn, d.asked.len(), d.sends.known[4].turn), (1, 1, 0));
}

/// The device is lost, or its table has to grow, again and again, while nothing else changes.
#[test]
fn a_table_made_anew_holds_nothing_of_the_one_before() {
    let mut d = Device::new();
    for _ in 0..3 {
        d.keys.table += 1;
        d.places.fill([0; MAPS]);
        assert!(d.frame(&[], true));
        assert!(d.places.iter().all(|p| !p.contains(&0)));
    }
}

#[test]
fn more_than_half_goes_whole() {
    let mut d = Device::new();
    let half: Vec<i32> = (0..N as i32 / 2).collect();
    assert!(!d.frame(&half, false));
    assert!(!d.frame(&[&half[..], &half[..]].concat(), false), "a record that is marked twice is one");
    let more: Vec<i32> = (0..=N as i32 / 2).collect();
    d.names[60][0] = 2;
    assert!(d.frame(&more, false));
    assert_eq!((d.runs(), d.places[60][0]), ((vec![], vec![]), 102));
    d.sends.forget();
    assert_eq!((d.sends.places().len(), d.sends.runs()), (0, (&[][..], &[][..])));
}

#[test]
fn a_table_that_has_more_records_is_looked_at_anew() {
    let keys = Keys { white: 90, none: 91, ..Keys::default() };
    let mut s = Sends::default();
    for n in [2, 9] {
        assert!(s.plan(keys, &[], true, &vec![[0; MAPS]; n], |_| 0));
        assert_eq!((s.places().len(), s.places()[n - 1]), (n, [90, 91, 91, 91, 91, 91, 91, 91]));
    }
}

/// Records and textures change in any order; what was marked is on the device after every frame.
#[test]
fn a_long_session_leaves_what_every_record_asked_for() {
    let mut d = Device::new();
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut any = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 20) as usize % n
    };
    for _ in 0..if cfg!(miri) { 30 } else { 20_000 } {
        let marked: Vec<i32> = (0..any(9)).map(|_| any(N + 4) as i32 - 2).collect();
        for &i in marked.iter().filter(|&&i| (0..N as i32).contains(&i)) {
            if any(2) == 0 {
                d.names[i as usize][any(MAPS)] = any(TEXTURES) as u32;
            }
        }
        let mut all = false;
        match any(12) {
            0 => {
                d.place[1 + any(TEXTURES - 1)] = any(3) as u32 * (200 + any(50) as u32);
                d.keys.moved += 1;
                // who samples it is marked by whoever moved it
                all = true;
            }
            1 => {
                d.keys.table += 1;
                d.places.fill([0; MAPS]);
                all = true;
            }
            _ => {}
        }
        d.frame(&marked, all);
    }
}
