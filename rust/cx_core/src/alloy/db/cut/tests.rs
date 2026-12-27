use super::*;
use crate::alloy::db::recipe_class::{ADDITIVE, BLENDED, CUTOUT, GLASS, OPAQUE, WATER};
use alloc::vec;
use alloc::vec::Vec;

const N: usize = 12;

/// The rows of a pass, one to a slot, and all else the cut reads.
struct Sheet {
    verdict: Vec<u8>,
    rows: Vec<Row>,
    opens: Vec<u8>,
    coverage: Vec<u8>,
    maps: Vec<[i32; MAPS]>,
    fluid: Vec<u64>,
    fluid_words: i32,
    by_handle: bool,
}

fn row(slot: usize, class: u8) -> Row {
    Row { slot: slot as i32, cls: class, lit: 1, tid: 10, mode: 4, ..Row::default() }
}

impl Sheet {
    fn of(rows: Vec<Row>) -> Self {
        let n = rows.len();
        Self { verdict: vec![STAGED; n], rows, opens: vec![9; n], coverage: vec![0; N], maps: vec![[1; MAPS]; N], fluid: vec![0], fluid_words: 1, by_handle: true }
    }

    fn cut(&mut self, stretches: &mut [Stretch]) -> Vec<u8> {
        self.opens.fill(9);
        let (slots, words): (Vec<i32>, Vec<u64>) = self.rows.iter().map(|r| (r.slot, word::of(r))).unzip();
        let p = Pass {
            verdict: self.verdict.as_ptr(),
            slot: slots.as_ptr(),
            word: words.as_ptr(),
            row: self.rows.as_ptr(),
            opens: self.opens.as_mut_ptr(),
            coverage: self.coverage.as_ptr(),
            maps: self.maps.as_ptr(),
            fluid: if self.fluid[0] == 0 { null() } else { self.fluid.as_ptr() },
            stretches: stretches.as_mut_ptr(),
            stretch_count: stretches.len() as i32,
            ranks: self.rows.len() as i32,
            slots: self.maps.len() as i32,
            fluid_words: self.fluid_words,
            by_handle: self.by_handle.into(),
        };
        // SAFETY: the lists have a row for each rank and the columns one for each slot.
        unsafe { cut(&p) };
        self.opens.clone()
    }

    fn whole(&mut self) -> (Vec<u8>, Stretch) {
        let mut one = [over(0, self.rows.len(), false)];
        (self.cut(&mut one), one[0])
    }
}

fn over(from: usize, to: usize, fresh: bool) -> Stretch {
    Stretch { from: from as i32, to: to as i32, fresh: fresh.into(), ..Stretch::default() }
}

#[test]
fn each_term_cuts_by_itself_and_is_counted() {
    type Turn = fn(&mut Sheet);
    let terms: [(&str, u8, usize, Turn); 12] = [
        ("vertex array", OPAQUE, 0, |s| s.rows[1].vao = 1),
        ("feature", OPAQUE, 1, |s| s.rows[1].feat = 1),
        ("dissolve", CUTOUT, 2, |s| s.rows[1].dissolves = 1),
        ("blend", BLENDED, 3, |s| s.rows[1].blend = 1),
        ("primitive", OPAQUE, 5, |s| s.rows[1].mode = 5),
        ("light", BLENDED, 6, |s| s.rows[1].lit = 0),
        ("texture", OPAQUE, 7, |s| {
            s.by_handle = false;
            s.rows.iter_mut().for_each(|r| r.lit = 0);
            s.rows[1].tid = 11;
        }),
        ("map", BLENDED, 7, |s| {
            s.by_handle = false;
            s.rows.iter_mut().for_each(|r| r.lit = 0);
            s.maps[1][MAPS - 1] = 2;
        }),
        ("object", BLENDED, 8, |s| s.rows[1].gob = 1 << 32),
        ("coverage", CUTOUT, 9, |s| s.coverage[1] = 1),
        ("decal", BLENDED, 10, |s| s.rows[1].decal = 1),
        ("two sides", OPAQUE, 4, |s| s.rows[1].no_cull = 1),
    ];
    for (what, class, term, turn) in terms {
        let mut s = Sheet::of(vec![row(0, class), row(1, class), row(1, class)]);
        let (opens, all) = s.whole();
        assert_eq!((opens, all.batches, all.staged, all.by, all.cull_cuts), (vec![opens::MERGED, 0, 0], 1, 3, [0; CUT_TERM_COUNT], 0), "before {what}");
        turn(&mut s);
        s.rows[2] = s.rows[1];
        let (opens, all) = s.whole();
        assert_eq!(opens.iter().map(|&o| o != opens::NONE).collect::<Vec<_>>(), [true, true, false], "{what}");
        let mut by = [0; CUT_TERM_COUNT];
        by[term] = 1;
        assert_eq!((all.by, all.cull_cuts, all.batches), (by, i64::from(term == 4), 2), "{what}");
    }
    // the light and the texture go together where the unlit have theirs bound
    let mut s = Sheet::of(vec![row(0, OPAQUE), Row { lit: 0, ..row(1, OPAQUE) }]);
    s.by_handle = false;
    let (opens, all) = s.whole();
    assert_eq!((opens, all.by[6], all.by[7]), (vec![opens::MERGED, opens::BOUND], 1, 1));
}

#[test]
fn a_class_and_what_the_fluid_draws_cut_and_blame_no_term() {
    let mut s = Sheet::of([OPAQUE, CUTOUT, BLENDED, WATER, ADDITIVE].iter().enumerate().map(|(i, &c)| row(i, c)).collect());
    let (opens, all) = s.whole();
    assert_eq!((opens, all.by, all.batches), (vec![1, 1, 1, opens::BOUND, 1], [0; CUT_TERM_COUNT], 5));
    let mut s = Sheet::of((0..4).map(|i| row(i, WATER)).collect());
    assert_eq!(s.whole().0, [opens::BOUND, 0, 0, 0]);
    s.fluid[0] = 0b0110;
    let (opens, all) = s.whole();
    assert_eq!((opens, all.by), (vec![opens::BOUND, opens::BOUND, 0, opens::BOUND], [0; CUT_TERM_COUNT]));
    // two sides more on top of the fluid's own cut are not what cut it
    assert_eq!(all.cull_cuts, 0);
    s.rows[1].no_cull = 1;
    s.rows[2].no_cull = 1;
    assert_eq!(s.whole().1.cull_cuts, 0);
    s.fluid[0] = 0;
    assert_eq!(s.whole().1.cull_cuts, 2);
    // the fluid has no say about what is not water, and neither has coverage about what is not cut out
    let mut s = Sheet::of((0..4).map(|i| row(i, OPAQUE)).collect());
    (s.fluid[0], s.coverage[1]) = (0b0110, 1);
    assert_eq!(s.whole().1.batches, 1);
}

#[test]
fn each_glass_draw_is_a_batch_and_blames_no_term() {
    let mut s = Sheet::of([ADDITIVE, GLASS, GLASS, GLASS].iter().map(|&c| row(1, c)).collect());
    let (opens, all) = s.whole();
    assert_eq!((opens, all.batches, all.by, all.cull_cuts), (vec![opens::MERGED; 4], 4, [0; CUT_TERM_COUNT], 0));
    s.rows[2].no_cull = 1;
    s.verdict[1] = 0;
    let (opens, all) = s.whole();
    assert_eq!((opens, all.batches, all.by, all.cull_cuts), (vec![opens::MERGED, opens::LEFT_OUT, opens::MERGED, opens::MERGED], 3, [0; CUT_TERM_COUNT], 0));
}

#[test]
fn a_stretch_goes_on_with_the_batch_before_it_unless_it_is_fresh() {
    let mut s = Sheet::of((0..6).map(|i| row(i, OPAQUE)).collect());
    let mut all = [over(4, 6, false), over(0, 2, false), over(2, 2, true), over(2, 4, false)];
    assert_eq!(s.cut(&mut all), [0, 0, 1, 0, 1, 0], "what is forgotten before nobody is forgotten for the next");
    assert_eq!(all.map(|a| (a.staged, a.batches)), [(2, 1), (2, 0), (0, 0), (2, 1)]);
    assert!(all.iter().all(|a| a.by == [0; CUT_TERM_COUNT]), "nobody is to blame");
    // who is not staged is not drawn, opens nothing and joins nobody
    (s.verdict[4], s.verdict[1]) = (0, 2);
    s.rows[1].feat = 7;
    assert_eq!(s.cut(&mut all), [0, 3, 1, 0, 3, 1]);
    assert_eq!(all.map(|a| (a.staged, a.batches)), [(1, 1), (1, 0), (0, 0), (2, 1)], "and what was answered before is not added to");
}

#[test]
fn ranks_and_slots_there_are_not_are_left_alone() {
    let mut s = Sheet::of([0, N, usize::MAX, i32::MAX as usize, 1].map(|i| Row { slot: i as i32, ..row(0, WATER) }).to_vec());
    s.fluid[0] = 1;
    assert_eq!(s.whole().0[0], opens::BOUND);
    s.rows.iter_mut().for_each(|r| r.cls = CUTOUT);
    s.coverage.push(1);
    let all = s.whole().1;
    assert_eq!((all.staged, all.batches), (5, 1), "nobody asks what is behind the columns");
    let mut all = [Stretch { from: -5, to: 99, ..Stretch::default() }, Stretch { from: 3, to: 1, ..Stretch::default() }, Stretch { from: i32::MAX, to: i32::MIN, ..Stretch::default() }];
    s.cut(&mut all);
    assert_eq!(all.map(|a| a.staged), [5, 0, 0]);
    // a slot past the fluid's last word is not the fluid's
    let mut s = Sheet::of(vec![row(1, WATER), row(69, WATER)]);
    s.fluid = vec![0b10, 0b10_0000];
    s.maps.resize(70, [1; MAPS]);
    s.coverage.resize(70, 0);
    assert_eq!(s.whole().1.batches, 2);
    s.fluid_words = 2;
    assert_eq!(s.whole().1.batches, 1);
}

/// Two words that are not wide are the same where the rows are, in all that a draw with its own textures is cut on.
#[test]
fn a_word_is_all_of_a_row_or_wide() {
    type Turn = fn(&mut Row);
    let fits: [Turn; 13] = [
        |_| {}, |r| r.feat = 1, |r| r.feat = (1 << 24) - 1, |r| r.blend = 1, |r| r.blend = (1 << 24) - 1, |r| r.vao = 1, |r| r.vao = 15,
        |r| r.cls = 7, |r| r.cls = CUTOUT, |r| r.lit = 0, |r| r.dissolves = 1, |r| r.no_cull = 1, |r| r.decal = 1,
    ];
    let words = fits.map(|f| {
        let mut r = row(3, OPAQUE);
        f(&mut r);
        word::of(&r)
    });
    for (i, a) in words.iter().enumerate() {
        assert_eq!(a & (word::WIDE | word::COVERAGE), 0, "{i}");
        assert!(words[..i].iter().all(|b| a != b), "{i}");
    }
    // no two of them share a bit, however large
    let most: [Turn; 8] = [
        |r| r.feat = (1 << 24) - 1, |r| r.blend = (1 << 24) - 1, |r| r.cls = 7, |r| r.vao = 15, |r| r.lit = 1, |r| r.dissolves = 1,
        |r| r.no_cull = 1, |r| r.decal = 1,
    ];
    let taken = most.iter().fold(0, |taken, f| {
        let mut r = Row { lit: 0, ..row(3, 0) };
        f(&mut r);
        assert_eq!(taken & word::of(&r), 0);
        taken | word::of(&r)
    });
    assert_eq!(taken.count_ones(), 24 + 24 + 3 + 4 + 4);
    let wide: [Turn; 13] = [
        |r| r.feat = -1, |r| r.feat = 1 << 24, |r| r.blend = -1, |r| r.blend = 1 << 24, |r| r.vao = 16, |r| r.vao = -1, |r| r.cls = 8,
        |r| r.mode = 5, |r| r.gob = 1, |r| r.lit = 2, |r| r.dissolves = 2, |r| r.no_cull = 2, |r| r.decal = 2,
    ];
    for (i, f) in wide.iter().enumerate() {
        let mut r = row(3, OPAQUE);
        f(&mut r);
        assert_eq!(word::of(&r), word::WIDE, "{i}");
    }
}

/// Every batch is one key from end to end, two that touch differ in it unless something is drawn between them, and the count of each
/// term is that of the plain question asked of the two draws at each cut.
#[test]
fn any_pass_is_cut_where_two_neighbours_differ() {
    let mut seed = 0x9e37_79b9_u32;
    let mut roll = move |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed % n
    };
    let mut cuts = 0;
    for round in 0..if cfg!(miri) { 40 } else { 20_000 } {
        let n = roll(N as u32) as usize + 1;
        let mut s = Sheet::of(vec![]);
        s.by_handle = roll(2) != 0;
        s.fluid[0] = u64::from(roll(1 << N));
        for i in 0..N {
            s.coverage[i] = (roll(4) == 0).into();
            s.maps[i][roll(MAPS as u32) as usize] += i32::from(roll(4) == 0);
        }
        for _ in 0..n {
            let mut one = |n: u32| u8::from(roll(n) == 0);
            let (lit, dissolves, no_cull, decal, far) = (1 - one(4), one(6), one(5), one(7), one(6));
            let (class, slot, tid, feat) = (roll(5) as u8 / 2 + 1, roll(N as u32) as i32, 10 + roll(6) as i32 / 5, roll(6) as i32 / 5);
            let mut r = Row { slot, cls: class, lit, dissolves, no_cull, decal, tid, feat, blend: far.into(), ..row(0, 0) };
            // now and then what no word has room for
            match roll(40) {
                0 => r.feat = -1,
                1 => r.feat = 1 << 24,
                2 => r.blend = 1 << 24,
                3 => r.vao = 16,
                4 => r.vao = -1,
                5 => r.mode = 5,
                6 => r.gob = 1 << 32,
                7 => r.vao = 15,
                _ => {}
            }
            s.rows.push(r);
            s.verdict.push((roll(5) != 0).into());
        }
        s.opens = vec![9; n];
        let mid = roll(n as u32 + 1) as usize;
        let fresh = roll(2) != 0;
        let mut two = [over(0, mid, false), over(mid, n, fresh)];
        let opens = s.cut(&mut two);
        type Key = ([i32; 6], [u8; 6], [i32; MAPS], isize);
        let key = |k: usize| -> Key {
            let (r, i) = (s.rows[k], s.rows[k].slot as usize);
            let own = r.cls == WATER || r.lit == 0 && !s.by_handle;
            (
                [r.vao, r.feat, r.blend, r.cls.into(), if own { r.tid } else { -2 }, r.mode as i32],
                [r.lit, r.dissolves, r.no_cull, r.decal, u8::from(r.cls == CUTOUT && s.coverage[i] != 0), u8::from(r.cls == WATER && s.fluid[0] >> i & 1 != 0)],
                if own { s.maps[i] } else { [0; MAPS] },
                r.gob,
            )
        };
        let mut before: Option<usize> = None;
        let mut by = [[0; CUT_TERM_COUNT]; 2];
        for k in 0..n {
            let part = usize::from(k >= mid);
            if k == mid && fresh {
                before = None;
            }
            if s.verdict[k] == 0 {
                assert_eq!(opens[k], opens::LEFT_OUT, "round {round}");
                continue;
            }
            let (now, was) = (key(k), before.map(&key));
            assert_eq!(opens[k] != opens::NONE, was != Some(now), "round {round}, rank {k}");
            let own = s.rows[k].cls == WATER || s.rows[k].lit == 0 && !s.by_handle;
            assert!(opens[k] == opens::NONE || (opens[k] == opens::BOUND) == own, "round {round}, rank {k}");
            if let Some(was) = was.filter(|w| w.0[3] == now.0[3] && *w != now && now.0[3] <= i32::from(BLENDED)) {
                let differ = [
                    was.0[0] != now.0[0], was.0[1] != now.0[1], was.1[1] != now.1[1], was.0[2] != now.0[2], was.1[2] != now.1[2],
                    was.0[5] != now.0[5], was.1[0] != now.1[0], was.0[4] != now.0[4] || was.2 != now.2, was.3 != now.3, was.1[4] != now.1[4],
                    was.1[3] != now.1[3],
                ];
                differ.iter().zip(&mut by[part]).for_each(|(&d, n)| *n += i64::from(d));
                cuts += 1;
            }
            before = Some(k);
        }
        assert_eq!([two[0].by, two[1].by], by, "round {round}");
        assert_eq!(two.map(|t| t.batches).iter().sum::<i32>(), opens.iter().filter(|&&o| o == opens::MERGED || o == opens::BOUND).count() as i32);
    }
    assert!(cfg!(miri) || cuts > 10_000, "{cuts}");
}
