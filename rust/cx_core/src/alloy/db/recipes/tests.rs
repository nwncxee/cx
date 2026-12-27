use super::*;
use crate::alloy::db::recipe_class::{CUTOUT, GLASS, OPAQUE};
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;

const ON: Routes = Routes { bumpy_water: true, glass: true };

const STEPS: usize = if cfg!(miri) { 80 } else { 1_000_000 };
/// Times the whole table is held to the model on the way: what a run under Miri spends itself on.
const CHECKS: usize = if cfg!(miri) { 2 } else { 60 };
const CAP: usize = 48;

fn text(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// What a recipe should be, by its slot.
#[derive(Clone, Debug, PartialEq)]
struct Want {
    key: Key,
    asked: Option<String>,
    dynamic: bool,
    orphan: bool,
    users: i32,
    generation: u32,
    filled: Terms2,
}

#[derive(Clone, Debug, PartialEq, Default)]
struct Terms2 {
    under: String,
    textures: [u32; 3],
    waits: Vec<usize>,
    refused: bool,
    row: i32,
}

struct World {
    t: Recipes,
    m: BTreeMap<usize, Want>,
    /// The last tenancy of each slot that went.
    gone: Vec<u32>,
    seed: u32,
    /// Rows and textures given out and not given back.
    rows: i32,
    textures: i64,
}

impl World {
    fn next(&mut self, n: usize) -> usize {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 8) as usize % n
    }

    /// Fills `r` with a material of the dice's and gives back what it held.
    fn fill(&mut self, r: usize, first: bool) {
        if !first {
            let gone = self.t.strip(r);
            self.back(gone);
        }
        let under = ["", "wood", "WOOD", "stein_\u{e4}", "STEIN_\u{c4}", "x"][self.next(6)];
        let mut t = Terms { row: -1, said: MESHED, src: 0, feat: self.next(4) as i32, ..Terms::default() };
        if t.feat >= CONTENT {
            t.row = 7;
            self.rows += 1;
        }
        let mut f = Terms2 { under: under.into(), row: t.row, ..Terms2::default() };
        for s in 0..3 {
            let id = self.next(6) as u32;
            t.textures[s] = id;
            f.textures[s] = id;
            self.textures += (id != 0) as i64;
            if id != 0 && self.next(3) == 0 {
                t.waits |= 1 << s;
                f.waits.push(r * TEXTURES + s);
            }
        }
        f.refused = self.next(9) == 0;
        t.refused = f.refused as u8;
        let d = Diffuse { coverage: self.next(4) as u8, ..Diffuse::default() };
        self.t.fill(r, &t, &text(under), d, ON);
        self.m.get_mut(&r).unwrap().filled = f;
    }

    fn back(&mut self, gone: Gone) {
        self.rows -= (gone.row >= 0) as i32;
        self.textures -= gone.textures.iter().filter(|&&t| t != 0).count() as i64;
    }

    fn release(&mut self, r: usize) {
        let w = self.m.remove(&r).unwrap();
        let gone = self.t.release(r);
        assert_eq!((gone.row, &gone.textures[..3]), (w.filled.row, &w.filled.textures[..]));
        self.back(gone);
        self.gone[r] = w.generation;
    }

    fn make(&mut self, key: Key, asked: Option<&str>, dynamic: bool) -> Option<usize> {
        let name = asked.map(text);
        let r = self.t.take(key, name.as_deref(), dynamic)?;
        let generation = self.t.slots().gen_of(r);
        assert_eq!(generation, self.gone[r].wrapping_add(1), "a hand-out that does not count");
        let w = Want { key, asked: asked.map(str::to_lowercase), dynamic, orphan: false, users: 0, generation, filled: Terms2::default() };
        assert!(self.m.insert(r, w).is_none(), "slot {r} was handed out twice");
        self.fill(r, true);
        Some(r)
    }

    fn agrees(&self) {
        let (t, m) = (&self.t, &self.m);
        let c = t.lent();
        let held: Vec<usize> = (0..t.slots().high()).filter(|&r| c.held[r].get() != 0).collect();
        assert_eq!(held, m.keys().copied().collect::<Vec<_>>());
        assert_eq!(c.head.count.get() as usize, m.len());
        for (&r, w) in m {
            assert_eq!((c.slot_gen[r].get(), t.slots().users_of(r) as i32), (w.generation, w.users));
            let ids: [u32; 3] = core::array::from_fn(|s| c.textures[r][s].get());
            assert_eq!((ids, c.row[r].get()), (w.filled.textures, w.filled.row));
            if !w.dynamic {
                let name = w.asked.as_deref().map(text);
                let is = t.find(w.key, name.as_deref());
                assert!(if w.orphan { is != Some(r) } else { is == Some(r) }, "node {:?} finds {is:?}, not {r}", w.key);
            }
        }
        let set = |it: &mut dyn Iterator<Item = usize>| {
            let mut v: Vec<usize> = it.collect();
            let n = v.len();
            v.sort_unstable();
            v.dedup();
            assert_eq!(v.len(), n, "one stands twice in a list");
            v
        };
        let of = |f: &dyn Fn(&Want) -> bool| m.iter().filter(|(_, w)| f(w)).map(|(&r, _)| r).collect::<Vec<_>>();
        for id in 1..6 {
            assert_eq!(set(&mut t.under_diffuse(id)), of(&|w| w.filled.textures[0] as usize == id));
        }
        for name in ["wood", "stein_\u{e4}", "x"] {
            assert_eq!(set(&mut t.under_material(&text(name))), of(&|w| w.filled.under.to_lowercase() == name));
        }
        let waits: Vec<usize> = m.values().flat_map(|w| w.filled.waits.clone()).collect();
        assert_eq!(set(&mut t.tex_waits().iter().map(|&o| o as usize)), set(&mut waits.into_iter()));
        assert_eq!(set(&mut t.refused().iter().map(|&r| r as usize)), of(&|w| w.filled.refused));
        let named = |on: bool| of(&|w| !w.dynamic && !w.orphan && w.asked.is_some() == on).len() as i32;
        assert_eq!((c.head.nodes.get(), c.head.nodes_with_material.get()), (named(false), named(true)));
    }
}

#[test]
fn a_million_steps_leave_nothing_behind() {
    let mut w = World { t: Recipes::new(), m: BTreeMap::new(), gone: vec![u32::MAX - 2; MAX_RECIPES], seed: 5, rows: 0, textures: 0 };
    // three hand-outs from the end of the generations: they go round
    w.t.slots.slot_gen.fill(u32::MAX - 2);
    w.t.set_cap(CAP);
    let mut parts: Vec<i32> = vec![-1; 60];
    let mut stale: Vec<(usize, u32)> = vec![];
    for step in 0..STEPS {
        let key = Key { model: 1 + w.next(9) as u32, node_key: w.next(4) as i32 - 2 };
        match w.next(16) {
            0..=5 => {
                let asked = [None, None, Some(""), Some("wood"), Some("Wood")][w.next(5)];
                let r = w.t.find(key, asked.map(text).as_deref()).or_else(|| w.make(key, asked, false));
                assert!(r.is_some() || w.m.len() == CAP);
                let Some(r) = r else { continue };
                let got = &w.m[&r];
                assert_eq!((got.key, got.asked.as_deref(), got.orphan), (key, asked.map(str::to_lowercase).as_deref(), false));
                assign(&mut w, &mut parts, r as i32);
            }
            6 => {
                if let Some(r) = w.make(key, None, true) {
                    stale.push((r, w.m[&r].generation));
                    if step % 2 == 0 {
                        assign(&mut w, &mut parts, r as i32);
                    }
                }
            }
            7 | 8 => {
                // an id kept from long ago goes nowhere but where it went
                let n = stale.len().max(1);
                let k = w.next(n);
                let Some(&(r, g)) = stale.get(k) else { continue };
                stale.swap_remove(k);
                let mine = w.m.get(&r).filter(|x| x.generation == g).cloned();
                match (w.t.retire_dynamic(r, g), mine) {
                    (RETIRE_NOW, Some(x)) => {
                        assert_eq!(x.users, 0);
                        w.release(r);
                    }
                    (RETIRE_ORPHANED, Some(_)) => w.m.get_mut(&r).unwrap().orphan = true,
                    (how, mine) => assert!(how == 0 && mine.is_none(), "an old id retired slot {r}"),
                }
            }
            9 | 10 => assign(&mut w, &mut parts, -1),
            11 => {
                let mut from = 0;
                while let Some(r) = w.t.of_model(key.model, from) {
                    from = r + 1;
                    let x = &w.m[&r];
                    assert!(!x.orphan && x.key.model == key.model);
                    let users = x.users;
                    match w.t.retire(r) {
                        RETIRE_NOW if users == 0 => w.release(r),
                        RETIRE_ORPHANED if users != 0 => w.m.get_mut(&r).unwrap().orphan = true,
                        how => panic!("{how} for a recipe {users} parts draw"),
                    }
                }
                assert!(w.m.values().all(|x| x.orphan || x.key.model != key.model));
            }
            12 => {
                let n = w.m.len().max(1);
                let k = w.next(n);
                if let Some(&r) = w.m.keys().nth(k) {
                    w.fill(r, false);
                }
            }
            13 => {
                let id = 1 + w.next(5) as u32;
                let n = w.t.textures_landed(|t| t != id);
                let mut had = 0;
                for x in w.m.values_mut() {
                    let f = &mut x.filled;
                    let before = f.waits.len();
                    f.waits.retain(|&o| f.textures[o % TEXTURES] != id);
                    had += before - f.waits.len();
                }
                assert_eq!(n as usize, had);
            }
            14 => {
                if let Some(r) = w.t.refused_next() {
                    assert!(w.m[&r].filled.refused);
                    w.t.forget_refusal(r);
                    w.m.get_mut(&r).unwrap().filled.refused = false;
                }
            }
            _ => w.t.pump(),
        }
        if step % (STEPS / CHECKS) == 0 {
            w.agrees();
        }
    }
    for p in 0..parts.len() {
        let was = core::mem::replace(&mut parts[p], -1);
        leave(&mut w, was, -1);
    }
    let left: Vec<usize> = w.m.keys().copied().collect();
    for r in left {
        assert_eq!(w.t.retire(r), RETIRE_NOW);
        w.release(r);
    }
    w.agrees();
    let h = &w.t.lent().head;
    let ends = [&h.count, &h.tex_waits, &h.refused, &h.nodes, &h.nodes_with_material].map(|n| n.get());
    assert_eq!((ends, w.rows, w.textures, w.t.names.all.iter().map(|n| n.refs).sum::<u32>()), ([0; 5], 0, 0, 0));
    assert!(w.t.names.all.len() <= 8, "a name outlives its recipes");
}

fn assign(w: &mut World, parts: &mut [i32], to: i32) {
    let p = w.next(parts.len());
    let was = core::mem::replace(&mut parts[p], to);
    leave(w, was, to);
}

fn leave(w: &mut World, was: i32, to: i32) {
    if was == to {
        return;
    }
    if let Some(x) = w.m.get_mut(&(to as usize)) {
        x.users += 1;
    }
    let went = w.t.assign(was, to);
    let Some(x) = w.m.get_mut(&(was as usize)) else { return assert_eq!(went, None) };
    x.users -= 1;
    let last = x.orphan && x.users == 0;
    assert_eq!(went, last.then_some(was as usize), "a recipe that is to go does so with the last part that draws it");
    if last {
        w.release(was as usize);
    }
}

#[test]
fn a_slot_rests_two_frames_and_a_full_table_says_so() {
    let mut t = Recipes::new();
    t.set_cap(2);
    let key = |n| Key { model: 3, node_key: n };
    let (a, b) = (t.take(key(1), None, false).unwrap(), t.take(key(!1), None, false).unwrap());
    assert_eq!((a, b, t.take(key(2), None, false), t.lent().head.spilled.get()), (0, 1, None, 1));
    assert_eq!((t.find(key(1), None), t.find(key(!1), None), t.lent().node[b].get()), (Some(a), Some(b), 1));
    assert_eq!((t.find(key(1), Some(&[])), t.of_model(3, 0), t.of_model(3, 1), t.of_model(3, 2), t.of_model(0, 0)), (None, Some(0), Some(1), None, None));
    assert_eq!(t.retire(a), RETIRE_NOW);
    t.release(a);
    let named = text("m");
    let c = t.take(key(1), Some(&named), false).unwrap();
    assert_eq!((c, t.find(key(1), None), t.find(key(1), Some(&text("M")))), (2, None, Some(c)), "a slot that has just gone was handed on");
    assert_eq!(t.retire(c), RETIRE_NOW);
    t.release(c);
    t.pump();
    assert_eq!(t.lent().held[a].get(), 0);
    t.pump();
    let again = t.take(key(1), Some(&named), false).unwrap();
    assert!([a, c].contains(&again) && t.lent().slot_gen[again].get() == 2);
}

#[test]
fn what_lands_reaches_the_recipes_filed_under_it() {
    let mut t = Recipes::new();
    let unknown = Diffuse::default();
    let terms = |id, said| Terms { textures: core::array::from_fn(|s| if s == 0 { id } else { 0 }), said, feat: 5, row: -1, ..Terms::default() };
    let r: Vec<usize> = (0..3).map(|k| t.take(Key { model: 1, node_key: k }, None, false).unwrap()).collect();
    for (&r, (id, said)) in r.iter().zip([(4, MESHED), (4, 0), (5, MESHED | HINTED)]) {
        assert!(!t.fill(r, &terms(id, said), &text("Mat"), unknown, ON).moved);
    }
    let class = |t: &Recipes| r.iter().map(|&r| t.lent().class[r].get()).collect::<Vec<_>>();
    assert_eq!(class(&t), [CUTOUT; 3]);
    assert_eq!(t.diffuse_landed(4, Diffuse { coverage: 3, ..unknown }, ON), 1, "a proxy keeps its look");
    assert_eq!((class(&t), t.take_want(), t.take_want()), (vec![BLENDED, CUTOUT, CUTOUT], Some((5, 1)), None));
    let h = &t.lent().head;
    assert_eq!((h.moved_named.get(), h.moved[0].get(), h.reclassified.get(), h.content_serial.get()), (1, 0, 1, 4));
    assert_eq!(t.diffuse_landed(4, Diffuse { coverage: 3, ..unknown }, ON), 0, "nothing moved");
    assert_eq!(t.under_material(&text("MAT")).collect::<Vec<_>>(), [2, 1, 0]);
    let late = Late { content: 9, said: COVERAGE | HINTED, faces: 1, pad: 0 };
    let l = t.look_again(r[0], Some(&late), Diffuse { coverage: 1, ..unknown }, ON);
    assert_eq!((l, t.lent().content[0].get()), (Looked { moved: true, blended: false, covered: true }, 9));
    assert_eq!(t.lent().said[0].get(), MESHED | COVERAGE, "a late material moves its own terms alone");
    t.look_again(r[2], None, Diffuse { coverage: 1, ..unknown }, ON);
    assert_eq!(t.lent().class[2].get(), OPAQUE);
    t.give(r[1], 0, 5, true);
    assert_eq!((t.under_diffuse(5).collect::<Vec<_>>(), t.under_diffuse(4).collect::<Vec<_>>()), (vec![1, 2], vec![0]));
    assert_eq!((t.under_material(&text("mat")).next(), t.tex_waits()), (Some(1), &[TEXTURES as u32][..]));
    assert_eq!((t.diffuse_landed(MAX_SLOTS, unknown, ON), t.diffuse_landed(0, unknown, ON)), (0, 0));
}

#[test]
fn a_pair_wanted_in_two_ways_is_built_in_both() {
    let mut t = Recipes::new();
    let soft = Diffuse { coverage: 3, ..Diffuse::default() };
    for (k, (feat, said)) in [(5, MESHED), (6, MESHED), (5, MESHED | COVERAGE), (5, MESHED)].into_iter().enumerate() {
        let r = t.take(Key { model: 1, node_key: k as i32 }, None, false).unwrap();
        t.fill(r, &Terms { said, feat, row: -1, ..Terms::default() }, &[], soft, Routes::default());
    }
    assert_eq!(t.lent().head.wants.get(), 2);
    assert_eq!([t.take_want(), t.take_want(), t.take_want()], [Some((5, 3)), Some((6, 1)), None]);
}

#[test]
fn glass_comes_and_goes_with_its_switch() {
    let mut t = Recipes::new();
    let mut params = [0.0; PARAMS];
    params[TRANSMISSION] = 0.9;
    let r: Vec<usize> = [params, [0.0; PARAMS]]
        .iter()
        .enumerate()
        .map(|(k, &params)| {
            let r = t.take(Key { model: 1, node_key: k as i32 }, None, false).unwrap();
            t.fill(r, &Terms { said: MESHED, row: -1, params, ..Terms::default() }, &[], Diffuse::default(), ON);
            r
        })
        .collect();
    let class = |t: &Recipes| [t.lent().class[r[0]].get(), t.lent().class[r[1]].get()];
    assert_eq!(class(&t), [GLASS, CUTOUT]);
    let off = Routes { glass: false, ..ON };
    assert_eq!([t.look_again(r[0], None, Diffuse::default(), off).moved, t.look_again(r[1], None, Diffuse::default(), off).moved], [true, false]);
    assert_eq!(class(&t), [CUTOUT; 2]);
    assert!(t.look_again(r[0], None, Diffuse::default(), ON).moved);
    assert_eq!(class(&t), [GLASS, CUTOUT]);
}

#[test]
fn moves_past_the_list_are_said_and_not_named() {
    let mut t = Recipes::new();
    (0..MOVED + 1).for_each(|r| t.note_moved(r));
    let h = &t.lent().head;
    assert_eq!((h.moved_named.get(), h.moved[MOVED - 1].get(), h.moved_more.get()), (MOVED as i32, MOVED as i32 - 1, 1));
    t.moved_none();
    assert_eq!((t.lent().head.moved_named.get(), t.lent().head.moved_more.get()), (0, 0));
}

#[test]
fn a_name_is_one_whatever_its_case() {
    for (a, b) in [("aZ_1", "Az_1"), ("\u{e9}", "\u{c9}"), ("\u{ff}", "\u{178}"), ("\u{df}", "\u{df}")] {
        assert!(same(&text(a), &text(b)) && hash(&text(a)) == hash(&text(b)), "{a} {b}");
    }
    // a long s and a dotless i are capitals of no letter of ASCII, though Unicode makes S and I of them
    for (a, b) in [("\u{17f}", "s"), ("\u{17f}", "S"), ("\u{131}", "i"), ("\u{131}", "I")] {
        assert!(!same(&text(a), &text(b)), "{a} {b}");
        let mut t = Recipes::new();
        let key = Key { model: 1, node_key: 1 };
        let r = t.take(key, Some(&text(a)), false);
        assert_eq!((t.find(key, Some(&text(b))), t.find(key, Some(&text(a)))), (None, r), "a node under {b} is answered with {a}'s recipe");
    }
    assert!(!same(&text("\u{df}"), &text("SS")) && !same(&text("a"), &text("@")) && !same(&[0xd800], &[0xd801]));
}

#[test]
fn a_table_set_aside_comes_back_as_it_was() {
    let mut t = Recipes::new();
    let key = Key { model: 2, node_key: 4 };
    let r = t.take(key, None, false).unwrap();
    t.fill(r, &Terms { feat: 3, row: 8, ..Terms::default() }, &text("m"), Diffuse::default(), ON);
    let at = t.lent().row.as_ptr();
    let had = t.set_aside();
    assert_eq!((t.find(key, None), t.lent().head.count.get(), t.lent().row[r].get(), t.lent().held[r].get()), (None, 0, -1, 0));
    assert_eq!((t.take(key, Some(&[]), false), t.lent().slot_gen[r].get(), t.lent().row.as_ptr()), (Some(0), 1, at));
    t.put_back(had);
    assert_eq!((t.find(key, None), t.lent().row[r].get(), t.lent().row.as_ptr()), (Some(r), 8, at));
    assert_eq!(t.under_material(&text("M")).next(), Some(r));
}
