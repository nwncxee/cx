use super::*;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec;

const STEPS: usize = if cfg!(miri) { 60 } else { 300_000 };
/// Times the whole table is held to the model on the way: what a run under Miri spends itself on.
const CHECKS: usize = if cfg!(miri) { 2 } else { 40 };

/// What a row should be, by whose it is.
struct Model {
    rows: BTreeMap<(i32, u32), i32>,
    lanes: BTreeMap<i32, u32>,
    free: BTreeSet<i32>,
    freed: i64,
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
    spans.sort_unstable();
    assert!(spans.windows(2).all(|w| w[0].1 <= w[1].0), "two rows share lanes");
    assert!(spans.last().map_or(0, |s| s.1) <= t.spans().pool_top());
    let objects: BTreeSet<_> = m.rows.keys().filter(|k| k.1 != 0).map(|k| k.1).collect();
    let recipes: BTreeSet<_> = m.rows.keys().filter(|k| k.1 != 0).map(|k| k.0).collect();
    assert_eq!(t.object_counts(), [m.rows.keys().filter(|k| k.1 != 0).count(), objects.len(), recipes.len()]);
    for r in 0..t.room() as i32 {
        let l = t.whose(r).unwrap();
        assert!(l.owner >= 0 || (l.obj == 0 && *t.row(r).unwrap() == Row::default()), "a free row is not clear");
    }
}

#[test]
fn a_long_session_leaves_nothing_behind() {
    let mut t = ContentTable::new();
    t.set_cap(Some(700));
    let mut m = Model { rows: BTreeMap::new(), lanes: BTreeMap::new(), free: (0..700).collect(), freed: 0 };
    let mut seed = 11u32;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) % n
    };
    for step in 0..STEPS {
        let (recipe, obj) = (next(60) as i32, next(40));
        match next(10) {
            0..=4 => match (t.find_or_alloc(recipe, obj), m.rows.get(&(recipe, obj))) {
                (Ok(r), Some(&had)) => assert_eq!(r, had),
                (Ok(r), None) => {
                    assert_eq!(Some(r), m.free.pop_first(), "not the lowest free row");
                    m.rows.insert((recipe, obj), r);
                }
                (Err(_), had) => assert!(had.is_none() && m.rows.len() == 700),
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
                    drop_rows(&mut m, |k| k.1 == obj);
                }
            }
            8 => {
                let row = m.rows.get(&(recipe, 0)).copied().unwrap_or(-1);
                t.free(row, recipe);
                drop_rows(&mut m, |k| k.0 == recipe);
                t.free(row, recipe); // the paths that let a recipe go ask twice
            }
            _ => t.touch_object(obj),
        }
        if step % (STEPS / CHECKS) == 0 {
            agrees(&t, &m);
        }
    }
    for recipe in 0..60 {
        let row = m.rows.get(&(recipe, 0)).copied().unwrap_or(-1);
        t.free(row, recipe);
        drop_rows(&mut m, |k| k.0 == recipe);
    }
    agrees(&t, &m);
    assert_eq!((t.used(), t.spans().pool_top(), t.spans().free_count(), t.snapshot_size()), (0, 0, 0, (32, 0)));
}

fn drop_rows(m: &mut Model, gone: impl Fn(&(i32, u32)) -> bool) {
    let rows: Vec<_> = m.rows.iter().filter(|(k, _)| gone(k)).map(|(k, r)| (*k, *r)).collect();
    m.freed += rows.len() as i64;
    for (k, r) in rows {
        m.rows.remove(&k);
        m.lanes.remove(&r);
        m.free.insert(r);
    }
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
