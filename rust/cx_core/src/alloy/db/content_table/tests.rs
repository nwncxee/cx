use super::*;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec;

const STEPS: usize = if cfg!(miri) { 60 } else { 1_000_000 };
/// Times the whole table is held to the model on the way: what a run under Miri spends itself on.
const CHECKS: usize = if cfg!(miri) { 2 } else { 40 };

/// What a row should be, by whose it is.
struct Model {
    rows: BTreeMap<(i32, u32), i32>,
    lanes: BTreeMap<i32, u32>,
    free: BTreeSet<i32>,
    freed: i64,
    parking: bool,
    /// Rows given back and what they read as: since the last ask, and those of it.
    fresh: Vec<(i32, Row)>,
    asked: Vec<(i32, Row)>,
}

fn uniforms(n: u32) -> impl Iterator<Item = Uniform<'static>> + Clone {
    (0..n as i32).map(|lane| Uniform { name: &[b'p' as u16], kind: 0, lane })
}

fn none() -> impl Iterator<Item = Override<'static>> + Clone {
    core::iter::empty()
}

/// Every row, chain and span of `t` against the model.
fn agrees(t: &ContentTable, m: &Model) {
    let live: BTreeMap<_, _> = t.live_rows().map(|l| ((l.owner, l.obj), l.row)).collect();
    assert_eq!(live, m.rows);
    assert_eq!((t.used() as usize, t.freed()), (m.rows.len(), m.freed));
    assert_eq!(t.parked() as usize, m.fresh.len() + m.asked.len());
    let parked: BTreeMap<_, _> = m.fresh.iter().chain(&m.asked).copied().collect();
    for (&r, was) in &parked {
        assert_eq!((t.whose(r).unwrap().owner, t.row(r).unwrap()), (-1, was), "a record in flight reads another row");
    }
    let mut spans = vec![];
    for (&(owner, obj), &row) in &m.rows {
        if obj != 0 {
            assert_eq!(t.find(owner, obj), Some(row));
        }
        let r = t.row(row).unwrap();
        let lanes = m.lanes.get(&row).copied().unwrap_or(0);
        assert_eq!(r.lanes, lanes);
        if lanes != 0 {
            spans.push((r.at, r.at + span_of(lanes)));
        }
    }
    spans.extend(parked.values().filter(|r| r.lanes != 0).map(|r| (r.at, r.at + span_of(r.lanes))));
    spans.sort_unstable();
    assert!(spans.windows(2).all(|w| w[0].1 <= w[1].0), "two rows share lanes");
    assert!(spans.last().map_or(0, |s| s.1) <= t.spans().pool_top());
    let objects: BTreeSet<_> = m.rows.keys().filter(|k| k.1 != 0).map(|k| k.1).collect();
    let recipes: BTreeSet<_> = m.rows.keys().filter(|k| k.1 != 0).map(|k| k.0).collect();
    assert_eq!(t.object_counts(), [m.rows.keys().filter(|k| k.1 != 0).count(), objects.len(), recipes.len()]);
    for r in 0..t.room() as i32 {
        let l = t.whose(r).unwrap();
        assert!(l.owner >= 0 || parked.contains_key(&r) || (l.obj == 0 && *t.row(r).unwrap() == Row::default()), "a free row is not clear");
    }
}

#[test]
fn a_long_session_leaves_nothing_behind() {
    let mut t = ContentTable::new();
    t.set_cap(Some(700));
    let mut m = Model { rows: BTreeMap::new(), lanes: BTreeMap::new(), free: (0..700).collect(), freed: 0, parking: false, fresh: vec![], asked: vec![] };
    let mut seed = 11u32;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) % n
    };
    let mut pending = None;
    for step in 0..STEPS {
        let (recipe, obj) = (next(60) as i32, next(40));
        match next(12) {
            0..=4 => match (t.find_or_alloc(recipe, obj), m.rows.get(&(recipe, obj))) {
                (Ok(r), Some(&had)) => assert_eq!(r, had),
                (Ok(r), None) => {
                    assert_eq!(Some(r), m.free.pop_first(), "not the lowest free row");
                    m.rows.insert((recipe, obj), r);
                }
                (Err(_), had) => assert!(had.is_none() && m.free.is_empty()),
            },
            5 | 6 => {
                if let Some(&row) = m.rows.get(&(recipe, obj)) {
                    let lanes = [0, 1, 2, 5, 128, 129, 300, if step % 16 == 0 { 1024 } else { 7 }][next(8) as usize];
                    let to = t.fill(row, Some((recipe, obj)), Some(5), None, uniforms(lanes), none());
                    assert_eq!(to, Fill::Filled);
                    m.lanes.insert(row, lanes);
                    assert_eq!(t.fill(row, Some((recipe + 1, obj)), Some(6), None, uniforms(1), none()), Fill::Gone);
                }
            }
            7 => {
                t.free_object(obj);
                if obj != 0 {
                    drop_rows(&t, &mut m, |k| k.1 == obj);
                }
            }
            8 => {
                let row = m.rows.get(&(recipe, 0)).copied().unwrap_or(-1);
                t.free(row, recipe);
                drop_rows(&t, &mut m, |k| k.0 == recipe);
                t.free(row, recipe); // the paths that let a recipe go ask twice
            }
            9 => t.touch_object(obj),
            10 => match t.ask() {
                Some(ask) => {
                    assert!(m.asked.is_empty() && !m.fresh.is_empty());
                    m.asked = core::mem::take(&mut m.fresh);
                    t.passed(ask - 1); // an answer to another ask
                    pending = Some(ask);
                }
                None => assert!(m.fresh.is_empty() || !m.asked.is_empty()),
            },
            _ => {
                if let Some(ask) = pending.take() {
                    t.passed(ask);
                    give_back(&mut m, false);
                    t.passed(ask);
                } else if step % 1024 == 0 {
                    m.parking ^= true;
                    t.drawn(m.parking);
                    if !m.parking {
                        give_back(&mut m, true);
                    }
                }
            }
        }
        if step % (STEPS / CHECKS) == 0 {
            agrees(&t, &m);
        }
    }
    for recipe in 0..60 {
        let row = m.rows.get(&(recipe, 0)).copied().unwrap_or(-1);
        t.free(row, recipe);
        drop_rows(&t, &mut m, |k| k.0 == recipe);
    }
    agrees(&t, &m);
    t.drawn(false);
    give_back(&mut m, true);
    agrees(&t, &m);
    assert_eq!((t.used(), t.spans().pool_top(), t.spans().free_count(), t.snapshot_size()), (0, 0, 0, (32, 0)));
}

/// The rows `gone` names go; `t` has let go of them already.
fn drop_rows(t: &ContentTable, m: &mut Model, gone: impl Fn(&(i32, u32)) -> bool) {
    let rows: Vec<_> = m.rows.iter().filter(|(k, _)| gone(k)).map(|(k, r)| (*k, *r)).collect();
    for (k, r) in rows {
        m.rows.remove(&k);
        let lanes = m.lanes.remove(&r).unwrap_or(0);
        if m.parking {
            let was = *t.row(r).unwrap();
            assert_eq!(was.lanes, lanes);
            m.fresh.push((r, was));
        } else {
            m.free.insert(r);
            m.freed += 1;
        }
    }
}

fn give_back(m: &mut Model, all: bool) {
    let mut rows = core::mem::take(&mut m.asked);
    if all {
        rows.append(&mut m.fresh);
    }
    m.freed += rows.len() as i64;
    m.free.extend(rows.iter().map(|r| r.0));
}

#[test]
fn a_row_given_back_waits_for_the_submit_that_may_name_it() {
    let mut t = ContentTable::new();
    t.set_cap(Some(3));
    t.drawn(true);
    let (a, b) = (t.alloc(1, 0).unwrap(), t.alloc(2, 7).unwrap());
    assert_eq!(t.fill(b, None, None, None, uniforms(3), none()), Fill::Filled);
    let was = *t.row(b).unwrap();
    t.free_object(7);
    assert_eq!((t.used(), t.parked(), t.freed(), t.find(2, 7), *t.row(b).unwrap()), (1, 1, 0, None, was));
    assert_eq!((t.snapshot_size().1, t.live_rows().count()), (2, 1), "the copy still holds it, a walk does not");
    let ask = t.ask().unwrap();
    t.free(a, 1); // after the ask: the next one's
    assert_eq!((t.alloc(3, 0), t.alloc(3, 0)), (Ok(2), Err(true)), "a parked row was handed on");
    assert_eq!(t.ask(), None);
    t.passed(ask);
    assert_eq!((t.parked(), t.freed(), t.alloc(4, 0)), (1, 1, Ok(b)));
    let ask = t.ask().unwrap();
    t.drawn(false); // the device went: nothing is under way, and its answer comes late
    assert_eq!((t.parked(), t.freed(), t.alloc(5, 0)), (0, 2, Ok(a)));
    t.passed(ask);
    assert_eq!((t.used(), t.parked()), (3, 0));
}

#[test]
fn the_copy_for_the_gpu_is_header_rows_and_lanes() {
    let mut t = ContentTable::new();
    let mut to = vec![7u8; 32];
    t.snapshot(&mut to);
    assert_eq!((t.snapshot_size(), &to[..]), ((32, 0), &[0u8; 32][..]));
    let mtr = Material::parse(b"parameter float p 2\n").unwrap();
    let (a, b) = (t.alloc(4, 0).unwrap(), t.alloc(4, 9).unwrap());
    assert_eq!(t.fill(b, None, None, Some(&mtr), uniforms(2), none()), Fill::Filled);
    assert!(t.set_palettes(b, 4, &[0, 5, 0, 0], 3) && !t.set_palettes(b, 4, &[0, 5, 0, 0], 3) && !t.set_palettes(b, 5, &[1; 4], 3));
    assert_eq!((a, b, t.lane(b, 1), t.lane(b, 2), t.lane(a, 0)), (0, 1, Some((true, [2.0, 0.0, 0.0, 0.0])), None, None));
    let (bytes, rows) = t.snapshot_size();
    assert_eq!((bytes, rows), (16 + 2 * 48 + 3 * 16, 2));
    let mut to = vec![7u8; bytes];
    t.snapshot(&mut to);
    let word = |at: usize| u32::from_ne_bytes(to[at..at + 4].try_into().unwrap());
    assert_eq!([word(0), word(4), word(8), word(12)], [2, 6, 0, 0]);
    let row = 16 + 48;
    assert_eq!([word(row), word(row + 8), word(row + 32), word(row + 36), word(row + 40)], [3, 5, 0, 2, 1]);
    assert_eq!([word(112), word(128), word(144)], [3, 2f32.to_bits(), 2f32.to_bits()]);
}

#[test]
fn a_full_table_and_a_full_pool_refuse_and_count() {
    let mut t = ContentTable::new();
    t.set_cap(Some(2));
    assert_eq!((t.alloc(1, 0), t.alloc(1, 1), t.alloc(1, 2), t.alloc(1, 3)), (Ok(0), Ok(1), Err(true), Err(false)));
    assert!(t.short(16));
    t.free(-1, 1);
    assert_eq!((t.used(), t.find_or_alloc(1, 0), t.alloc(2, 0)), (1, Ok(0), Ok(1)), "a material row that is not named stays");
    t.set_cap(None);
    assert_eq!((t.counts().spilled, t.cap()), (0, MAX_ROWS as i32));
    t.freeze_pool();
    assert_eq!(t.fill(0, None, Some(3), None, uniforms(1), none()), Fill::NoRoom { first: true });
    assert_eq!(t.fill(0, None, Some(4), None, uniforms(1), none()), Fill::NoRoom { first: false });
    assert_eq!((t.row(0).unwrap().lanes, t.whose(0).unwrap().filled, t.counts().pool_spilled), (0, 4, 2));
    assert_eq!(t.fill(-1, None, None, None, uniforms(1), none()), Fill::Gone);
}
