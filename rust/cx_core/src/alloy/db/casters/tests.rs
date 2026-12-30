extern crate std;

use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;

use super::staging::{Staged, content_cut, pack, stage_of, stages};
use super::*;
use crate::alloy::db::arena::layout::Fmt;
use crate::alloy::db::arena::shared::{Seen, Shared as Meshes};
use crate::alloy::db::recipe_class::HINT_BLENDED;
use crate::alloy::db::recipes::Recipes;
use crate::alloy::db::record_table::RecordTable;
use crate::alloy::db::seats::{Seats, Sizes};
use crate::graphics::tex_coverage::{COV_CUTOUT, COV_OPAQUE, COV_UNKNOWN};
use crate::graphics::tex_slots::shared::Lent;
use crate::graphics::tex_table::{STATE_FAILED, STATE_LOADING, STATE_RESIDENT};

mod sorted;

/// Slots of the world; its parts and objects are one more, for there is nobody at 0.
pub(super) const N: usize = 24;
const ROWS: usize = N + 1;
/// The recipe and the mesh range of slot `i` are `i + 1`.
const RECIPES: usize = ROWS;

std::thread_local! {
    static TABLES: (Rc<Recipes>, Rc<Meshes>, Rc<Lent>) = (Rc::new(Recipes::new()), Rc::new(Meshes::default()), Rc::new(Lent::new()));
}

#[expect(dead_code, reason = "some of it is only read through what the list was lent")]
/// Slot `i` has part `i + 1` of object `i + 1`, an opaque mesh of 30 + `i` indices, and a sphere of radius 1 at x = 10 `i`.
pub(super) struct World {
    pub seats: Seats,
    recipes: Rc<Recipes>,
    pub meshes: Rc<Meshes>,
    pub textures: Rc<Lent>,
    parts: RecordTable,
    objects: RecordTable,
    pub ids: Vec<u32>,
    part_obj: Kept<[u32]>,
    root: Kept<[u32]>,
    attach: Kept<[u32]>,
    pub flags: Kept<[u16]>,
    seam: Kept<[u32]>,
    pub own: Kept<[[u32; 4]]>,
    pub held: Kept<[isize]>,
    pub bone: Kept<[i32]>,
    pub slots: Kept<[i32]>,
    pub coverage: Kept<[u8]>,
    pub cloth: Kept<[u8]>,
    pub cloth_moved: Kept<[i32]>,
    pub authored: Kept<[AtomicUsize]>,
    pub env_map: Kept<[AtomicUsize]>,
    pub traits: Kept<[u8]>,
    pub touched: Kept<[AtomicI32]>,
    pub cls: Kept<[u8]>,
    pub feat: Kept<[[f32; 4]]>,
    pub sphere: Kept<[[f32; 4]]>,
    pub moved_at: Kept<[i32]>,
    pub casts: Kept<[u8]>,
    pub faded: Kept<[u8]>,
    columns: Kept<Columns>,
    pub pass: Pass,
    pub list: Casters,
    pub order: Vec<i32>,
}

fn all<T: Clone>(v: T, n: usize) -> Kept<[T]> {
    Kept::all(v, n)
}

fn none<T>(n: usize) -> Kept<[T]> {
    // SAFETY: only of numbers here.
    unsafe { Kept::zeroed(n) }
}

impl World {
    pub fn new() -> Self {
        let (recipes, meshes, textures) = TABLES.with(Clone::clone);
        let mut objects = RecordTable::new(ROWS, false, false);
        let mut parts = RecordTable::new(ROWS, false, false);
        let ids: Vec<u32> = core::iter::once(0).chain((0..N).map(|_| objects.alloc())).collect();
        (0..N).for_each(|_| _ = parts.alloc());
        let list = |v: &[u32]| {
            let mut k = all(0, ROWS);
            k.copy_from_slice(v);
            k
        };
        let (part_obj, root) = (list(&ids), list(&ids));
        let seats = Seats::new(Sizes { slots: N, recipes: RECIPES, parts: ROWS, objects: ROWS });
        let (attach, seam, flags, own) = (all(0, ROWS), all(0, ROWS), all(0, ROWS), all([0; 4], ROWS));
        let r = recipes.lent().view();
        for i in 0..N {
            seats.name(i, i as i32 + 1, i as i32 + 1);
            // SAFETY: a recipe of the table.
            unsafe {
                (*r.range.add(i + 1)).set(i as i32 + 1);
                (*r.textures.add(i + 1))[0].set(0);
                (*r.flags.add(i + 1)).set(0);
            }
            mesh(&meshes, i as i32 + 1, [30 + i as i32, 0, 0], Fmt::Static);
        }
        meshes.resident.iter().for_each(|r| r.store(1, Relaxed));
        let nothing: *const f32 = core::ptr::null();
        let (sphere, cls, feat) = (all([0.0; 4], N), all(OPAQUE, N), all([0.0, -1.0, 0.0, 0.0], N));
        let (casts, faded, moved_at) = (all(1, N), all(0, N), all(-9, N));
        // SAFETY: a struct of pointers, none of which is read unless it is set below.
        let mut columns: Columns = unsafe { core::mem::zeroed() };
        columns.cls = cls.lent();
        columns.feat = feat.lent();
        columns.cast_sphere = sphere.lent();
        columns.cast_ok = casts.lent();
        columns.cast_faded = faded.lent();
        columns.cast_moved_at = moved_at.lent();
        let columns = Kept::new(columns);
        let scene = Scene {
            parts: &parts,
            objects: &objects,
            part_count: ROWS,
            object_count: ROWS,
            part_obj: part_obj.lent(),
            obj_unseen: nothing.cast(),
            obj_root: root.lent(),
            obj_attach: attach.lent(),
            obj_flags: flags.lent(),
            obj_seam: seam.lent(),
            obj_tint: nothing.cast(),
            obj_emissive: nothing.cast(),
            obj_scene: nothing.cast(),
            obj_visible: nothing.cast(),
            obj_sphere: nothing.cast(),
            obj_lod_shown: nothing.cast(),
            part_world: nothing.cast(),
            part_alpha: nothing,
            part_fade: nothing,
            part_self_illum: nothing.cast(),
            part_reveal: nothing,
            part_enabled: nothing.cast(),
            part_merged: nothing.cast(),
            part_lod_tree: nothing.cast(),
            scenes: nothing.cast(),
            scene_is_world: nothing.cast(),
        };
        let (held, bone, slots, coverage) = (all(1, N), all(-1, N), all(0, N), all(0, N));
        let (cloth, cloth_moved, traits, touched) = (all(0, N), all(-9, N), all(0, 8), none(N));
        let (authored, env_map) = (none(ROWS), none(ROWS));
        let pass = Pass {
            columns: columns.lent(),
            held: held.lent(),
            bone: bone.lent(),
            slots: slots.lent(),
            coverage: coverage.lent(),
            cloth: cloth.lent(),
            cloth_moved: cloth_moved.lent(),
            authored: authored.lent(),
            env_map: env_map.lent(),
            traits: traits.lent(),
            touched: touched.lent(),
            touched_count: 0,
            features: 8,
            frame: 1,
            turn: 1,
            generation: 1,
            epoch: 1,
            hold: 0,
            least: 0.5,
            mask: 1,
            mask_holes: 0.25,
            mask_graded: 0.5,
            mask_dither: 1,
            player: 0,
            flags: flags::MASKS | flags::CHARACTERS | flags::MOVING_SOURCE,
        };
        // SAFETY: the world keeps all of it, and gives the list back before.
        let list = unsafe {
            Casters::over(Over {
                seats: seats.view(),
                scene: Scene { parts: core::ptr::null(), objects: core::ptr::null(), ..scene },
                recipes: recipes.lent().view(),
                arena: &raw const **meshes,
                textures: &raw const **textures,
                part_textures: own.lent(),
            })
        };
        let mut w = Self {
            seats,
            recipes,
            meshes,
            textures,
            parts,
            objects,
            ids,
            part_obj,
            root,
            attach,
            flags,
            seam,
            own,
            held,
            bone,
            slots,
            coverage,
            cloth,
            cloth_moved,
            authored,
            env_map,
            traits,
            touched,
            cls,
            feat,
            sphere,
            moved_at,
            casts,
            faded,
            columns,
            pass,
            list,
            order: Vec::new(),
        };
        (0..N).for_each(|i| w.sphere[i] = [10.0 * i as f32, 0.0, 0.0, 1.0]);
        w
    }

    /// The list is lent the tables again: a world that a function answers lies elsewhere than where it was made.
    fn lend(&mut self) {
        (self.list.of.scene.parts, self.list.of.scene.objects) = (&self.parts, &self.objects);
    }

    /// One frame's list of the slots of `order`, as the shadow slot has it.
    pub fn frame(&mut self) -> Did {
        self.lend();
        let order = core::mem::take(&mut self.order);
        // SAFETY: a pass of this world.
        let did = unsafe { self.list.refresh(&self.pass, &order) };
        self.order = order;
        self.pass.touched_count = 0;
        did
    }

    pub fn stage(&mut self) -> Staged {
        self.lend();
        // SAFETY: as above.
        unsafe { self.list.stage(&self.pass) }
    }

    /// The next frame, in which the slots of `touched` had their records changed.
    pub fn next(&mut self, touched: &[i32]) -> Did {
        self.pass.frame += 1;
        self.pass.turn += 1;
        for (to, slot) in self.touched.iter().zip(touched) {
            to.store(*slot, Relaxed);
        }
        self.pass.touched_count = touched.len() as i32;
        self.frame()
    }

    /// A world whose first `n` slots were collected in frame 1 and stood through frame 2.
    pub fn standing(n: i32) -> Self {
        let mut w = Self::new();
        w.order = (0..n).collect();
        assert_eq!(w.frame(), Did { how: how::WORLD, came: n, flips: 0, movers: n });
        w.stage();
        w.list.head.invalidate = 0;
        assert_eq!(w.next(&[]), Did::default());
        w.stage();
        w
    }

    /// Slot `i`'s record is built by the colour pass of this turn, after the shadow slot, and moved.
    pub fn moves(&mut self, i: usize) {
        self.moves_at(i, self.pass.turn);
    }

    pub fn moves_at(&mut self, i: usize, at: i32) {
        self.moved_at[i] = at;
        // SAFETY: a slot of the world.
        unsafe { (*self.seats.view().gate.add(i)).rec_frame.store(at, Relaxed) };
    }

    pub fn tenancy(&self, i: usize, n: i32) {
        // SAFETY: as above.
        unsafe { (*self.seats.view().gate.add(i)).enroll.store(n, Relaxed) };
    }

    /// A texture at `at` that landed, with so many holes and so much glass, and the diffuse of slot `i`.
    pub fn texture(&mut self, i: usize, at: usize, coverage: u8, holes: u8, graded: u8) -> u32 {
        let t = &self.textures;
        t.state[at].set(STATE_RESIDENT);
        t.slot_gen[at].set(1);
        t.name[at].set(900 + at as u32);
        t.preview[at].set(0);
        t.env_map[at].set(0);
        t.txi_blend[at].set(0);
        t.stream_watch[at].set(0);
        t.coverage[at].set(coverage);
        t.holes[at].set(holes);
        t.graded[at].set(graded);
        let id = 1 << 20 | at as u32;
        // SAFETY: a recipe of the table.
        unsafe { (*self.recipes.lent().view().textures.add(i + 1))[0].set(id) };
        id
    }

    /// The texture slot `i` wears, by where it is in the table.
    pub fn wears(&self, i: usize) -> usize {
        // SAFETY: a recipe of the table.
        unsafe { (*self.recipes.lent().view().textures.add(i + 1))[0].get() as usize & 0xf_ffff }
    }

    /// Slot `i` draws mesh range `id` from now on.
    pub fn draws(&self, i: usize, id: i32) {
        // SAFETY: as above.
        unsafe { (*self.recipes.lent().view().range.add(i + 1)).set(id) };
    }

    pub fn drawn_by(&self, i: usize) -> usize {
        // SAFETY: as above.
        unsafe { (*self.recipes.lent().view().range.add(i + 1)).get() as usize }
    }

    fn list_of(&self, k: usize) -> Vec<i32> {
        let (l, h) = (&self.list, &self.list.head);
        let (list, n) = [(&l.movers, h.movers), (&l.moving, h.moving), (&l.events, h.events)][k];
        list[..n as usize].iter().map(|i| l.rows[*i as usize].slot).collect()
    }

    /// The slots that moved or came, that are of the moving ones, and whose change the still ones' views have to see.
    pub fn who(&self) -> [Vec<i32>; 3] {
        [0, 1, 2].map(|k| self.list_of(k))
    }

    /// The staging as one draws it: for each batch its key, how many of it move, and the slots, -1 for a tombstone.
    pub fn batches(&self) -> Vec<(i64, i32, Vec<i32>)> {
        let l = &self.list;
        l.batches[..l.head.batches as usize]
            .iter()
            .map(|b| {
                let of = b.start as usize..(b.start + b.len) as usize;
                let slot = |d: usize| usize::try_from(l.row_of[d]).map_or(-1, |i| l.rows[i].slot);
                (b.key, b.moving, of.map(slot).collect())
            })
            .collect()
    }
}

pub(super) fn mesh(meshes: &Meshes, id: i32, count: [i32; 3], fmt: Fmt) {
    let first = [100 * id, 100 * id + 50, 100 * id + 80];
    meshes.row_made(id as usize).write(&Seen { id: id as u32, base: 7 * id, count, first, fmt, ..Seen::default() });
}

fn solid(fmt: Fmt) -> i64 {
    pack(stages::SOLID, cuts::CUTOUT, ARENA_VAO + fmt as i32, 0)
}

fn masked(cut: u8) -> i64 {
    pack(stages::MASK, cut, ARENA_VAO, 0)
}

#[test]
fn who_is_collected() {
    let mut w = World::new();
    w.order = vec![3, 0, 1, 2, 4, 5, 6, 7, -1, N as i32, 8];
    w.casts[0] = 0;
    w.held[1] = 0;
    w.cls[2] = BLENDED + 1;
    mesh(&w.meshes, 5, [0; 3], Fmt::Static);
    w.meshes.row_made(6).write(&Seen { id: 99, count: [3; 3], ..Seen::default() });
    w.seats.name(6, -1, -1);
    w.seats.name(7, 8, -1);
    let did = w.frame();
    assert_eq!((did.came, w.who()), (2, [vec![3, 8], vec![], vec![3, 8]]), "in the order they are drawn in");
    assert_eq!((w.list.head.count, w.list.head.counts.no_record), (2, 1));
    let r = w.list.rows[0];
    assert_eq!((r.slot, r.sphere, r.count, r.first, r.base, r.object), (3, [30.0, 0.0, 0.0, 1.0], 33, 400, 28, 4));
    assert!([3, 8].iter().all(|s| w.list.listed(*s)) && !w.list.listed(0));
}

#[test]
fn one_whose_place_nobody_knows_is_in_every_view() {
    let mut w = World::new();
    for (i, s) in [[0.0, 0.0, 0.0, f32::NAN], [f32::INFINITY, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0, 0.0]].into_iter().enumerate() {
        w.sphere[i] = s;
    }
    w.order = vec![0, 1, 2, 3];
    w.frame();
    let at: Vec<_> = w.list.rows[..4].iter().map(|r| r.sphere).collect();
    assert_eq!(at, [[0.0, 0.0, 0.0, NEVER_CULL], [0.0, 0.0, 0.0, NEVER_CULL], [0.0, 0.0, 0.0, NEVER_CULL], [30.0, 0.0, 0.0, 1.0]]);
    assert_eq!(w.list.head.counts.degenerate, 3);
}

#[test]
fn one_that_stands_is_listed_and_no_mover() {
    let mut w = World::standing(3);
    assert_eq!((w.list.head.count, w.who()), (3, [vec![], vec![], vec![]]));
    w.moves(1);
    let did = w.next(&[1]);
    assert_eq!((did.flips, w.who()), (1, [vec![1], vec![1], vec![1]]), "it starts, which the still ones' views have to see");
    w.moves(1);
    assert_eq!((w.next(&[1]).flips, w.who()), (0, [vec![1], vec![1], vec![]]), "it goes on");
    assert_eq!((w.next(&[]).flips, w.who()), (1, [vec![], vec![], vec![1]]), "it stopped, and nobody said so");
    assert_eq!((w.next(&[]).flips, w.who()), (0, [vec![], vec![], vec![]]));
    // one the fold staged ahead of the slot is met in that turn and in the next
    w.moves_at(1, w.pass.turn + 1);
    assert_eq!((w.next(&[1]).movers, w.next(&[]).movers, w.next(&[]).movers), (1, 1, 0));
}

#[test]
fn one_that_stopped_is_held_for_a_while() {
    let mut w = World::standing(2);
    w.pass.hold = 4;
    w.moves(0);
    w.next(&[0]);
    for held in 1..=4 {
        assert_eq!((w.next(&[]).flips, w.who(), w.list.head.held), (0, [vec![], vec![0], vec![]], 1), "frame {held}");
    }
    assert_eq!((w.next(&[]).flips, w.who(), w.list.head.held), (1, [vec![], vec![], vec![0]], 0));
    // one that moves in frame after frame may only be between two steps of an animation
    for _ in 0..2 {
        w.moves(0);
        w.next(&[0]);
    }
    let held = (0..).take_while(|_| w.next(&[]).flips == 0).count();
    assert_eq!(held, 180);
}

#[test]
fn a_creature_is_of_the_moving_ones_and_a_cloth_while_it_sways() {
    let mut w = World::new();
    w.order = vec![0, 1, 2, 3];
    // a rigid part of what a creature wears, a posed one, a cloth
    w.flags[4] = FLAG_CREATURE;
    w.attach[1] = w.ids[4];
    w.bone[1] = 5;
    (w.cloth[2], w.cloth_moved[2]) = (1, 0);
    w.frame();
    w.next(&[]);
    let rows = &w.list.rows;
    assert_eq!([0, 1, 2, 3].map(|i| (rows[i].object, rows[i].creature)), [(4, 1), (2, 1), (3, 0), (4, 1)]);
    assert_eq!(w.who(), [vec![1, 2], vec![0, 1, 2, 3], vec![]].map(|mut v| { v.sort_unstable(); v }), "0 and 3 stand");
    w.next(&[]);
    assert_eq!(w.who()[0], [1], "the cloth was measured three frames ago");
}

#[test]
fn only_those_are_looked_at_who_may_have_changed() {
    let mut w = World::standing(4);
    w.moves(2);
    w.next(&[2]);
    let seen = |w: &World| w.list.rows[..4].iter().map(|r| r.seen == w.pass.frame).collect::<Vec<_>>();
    w.list.head.counts.visited = 0;
    w.next(&[1, 1, 9, -4, i32::MAX]);
    assert_eq!((seen(&w), w.list.head.counts.visited), (vec![false, true, true, false], 2), "who was touched, and who moved before");
    w.pass.flags |= flags::REFRESH_ALL;
    w.next(&[]);
    assert_eq!((seen(&w), w.list.head.counts.visited), (vec![true; 4], 6));
    w.pass.flags ^= flags::REFRESH_ALL | flags::TOUCHED_MORE;
    w.next(&[]);
    assert_eq!(w.list.head.counts.visited, 10);
}

#[test]
fn one_turned_off_stays_and_draws_nothing() {
    let mut w = World::standing(3);
    w.casts[1] = 0;
    w.next(&[1]);
    assert_eq!((w.list.rows[1].off, w.list.head.ghosts, w.list.ghosts[0].cx), (1, 1, 10.0));
    assert!(w.list.listed(1) && w.stage().whole == 0 && w.list.source[w.list.rows[1].staged as usize].index_count == 0);
    w.next(&[1]);
    assert_eq!(w.list.head.ghosts, 0, "it went once");
    w.casts[1] = 1;
    assert_eq!((w.next(&[1]).came, w.list.rows[1].off, w.who()[2].clone()), (1, 0, vec![1]));
    w.stage();
    assert_eq!(w.list.source[w.list.rows[1].staged as usize].index_count, 31);
}

#[test]
fn a_row_turned_off_by_name_is_the_one_that_was_there() {
    let mut w = World::standing(3);
    // slot 0 is given away, and its new tenant sits in row 2 by the time the list is refreshed
    w.casts[0] = 0;
    (w.list.offs[0], w.list.head.offs) = (0, 1);
    w.list.seats[0].row = 2;
    w.next(&[]);
    assert_eq!((w.list.rows[0].off, w.list.rows[2].off, w.list.head.offs), (1, 0, 0));
    w.list.head.offs_more = 1;
    assert_eq!(w.next(&[]).how, how::POSED, "more than were noted");
    assert_eq!((w.list.head.offs_more, w.list.head.count), (0, 2));
}

#[test]
fn a_slot_of_another_tenancy_is_not_in_the_list() {
    let mut w = World::standing(2);
    w.tenancy(0, 5);
    assert!(!w.list.listed(0) && w.list.listed(1));
    w.next(&[0]);
    assert_eq!((w.list.rows[0].off, w.list.head.ghosts), (1, 1));
}

#[test]
fn why_a_list_is_collected() {
    let mut w = World::standing(2);
    w.pass.epoch += 1;
    assert_eq!(w.next(&[]).how, how::EPOCH);
    w.pass.frame += 1;
    assert_eq!(w.next(&[]).how, how::LATE);
    w.bone[1] = 3;
    assert_eq!(w.next(&[1]).how, how::POSED);
    w.bone[1] = -1;
    assert_eq!(w.next(&[1]).how, how::POSED);
    w.next(&[]);
    w.pass.generation += 1;
    assert_eq!(w.next(&[]).how, how::WORLD, "nobody was admitted, so somebody went");
    w.list.drop_list();
    assert_eq!((w.next(&[]).how, w.list.head.count), (how::WORLD, 2));
    assert_eq!(w.next(&[]).how, how::REFRESHED);
}

impl World {
    fn admits(&mut self, slots: &[i32]) {
        for s in slots {
            let at = self.list.admitted.count.fetch_add(1, Relaxed);
            self.list.admits[at as usize].store(*s, Relaxed);
        }
        self.pass.generation += 1;
    }
}

#[test]
fn who_comes_is_put_behind_the_others() {
    let mut w = World::standing(2);
    w.order = vec![5, 0, 1, 4];
    w.casts[1] = 0;
    w.admits(&[5, 0, -7, N as i32, 4]);
    let did = w.next(&[1]);
    assert_eq!((did, w.list.head.count), (Did { how: how::ADMITTED, came: 2, flips: 0, movers: 2 }, 4));
    assert_eq!((w.who()[2].clone(), w.list.head.ghosts), (vec![5, 4], 1));
    let s = w.stage();
    assert_eq!((s.whole, s.from, s.count, s.changed_count), (0, 2, 4, 1));
    assert_eq!(w.batches(), [(solid(Fmt::Static), 0, vec![0, 1, 5, 4])]);
    w.next(&[]);
    assert_eq!((w.who(), w.stage().from), ([vec![], vec![], vec![]], -1));
}

#[test]
fn who_comes_twice_in_one_frame_is_taken_in_once() {
    let mut w = World::standing(2);
    w.order = vec![0, 1, 5];
    w.admits(&[5, 5]);
    let did = w.next(&[]);
    assert_eq!((did.how, did.came, w.list.head.count), (how::ADMITTED, 1, 3));
    w.stage();
    assert_eq!(w.batches(), [(solid(Fmt::Static), 0, vec![0, 1, 5])]);
}

#[test]
fn who_comes_cannot_always_be_taken_in() {
    let mut w = World::standing(2);
    w.order.push(2);
    w.admits(&[2]);
    w.list.admitted.more.store(1, Relaxed);
    assert_eq!((w.next(&[]).how, w.list.head.count), (how::WORLD, 3));
    w.order.push(3);
    w.admits(&[3]);
    w.pass.flags |= flags::FLIPS_COLLECT;
    assert_eq!((w.next(&[]).how, w.list.head.count), (how::WORLD, 4));
    assert_eq!(w.list.admitted.count.load(Relaxed), 0);
}

#[test]
fn whoever_went_is_a_ghost_where_it_was() {
    let mut w = World::standing(3);
    w.order = vec![0, 2];
    w.pass.generation += 1;
    w.next(&[]);
    assert_eq!((w.list.head.ghosts, w.list.ghosts[0].cx, w.list.head.invalidate), (1, 10.0, 0));
    w.order = vec![0];
    w.list.rows[1].sphere = [0.0; 4];
    w.pass.generation += 1;
    w.next(&[]);
    assert_eq!((w.list.head.ghosts, w.list.head.invalidate), (0, 1), "nobody knows where it stood");
    w.list.head.invalidate = 0;
    (0..=GHOSTS).for_each(|_| w.list.ghost([0.0, 0.0, 0.0, 1.0], false, false));
    assert_eq!((w.list.head.ghosts, w.list.head.invalidate), (GHOSTS as i32, 1));
}

/// The maps it stood in are told of where that was: they would keep its shadow. Those of what moves hear of it by the trail.
#[test]
fn one_that_leaves_where_it_stood_is_a_ghost_there() {
    let mut w = World::standing(3);
    w.pass.hold = 30;
    let ghosts = |w: &World| w.list.ghosts[..w.list.head.ghosts as usize].iter().map(|g| g.cx).collect::<Vec<_>>();
    let trail = |w: &World| w.list.trail.iter().map(|g| g.cx).collect::<Vec<_>>();
    w.sphere[1][0] = 10.25;
    w.moves(1);
    w.next(&[1]);
    assert_eq!((ghosts(&w), w.list.ghost_moved[0], trail(&w)), (vec![10.0], 0, vec![]), "however short its step is");
    w.stage();
    w.sphere[1][0] = 90.0;
    w.moves(1);
    w.next(&[1]);
    assert_eq!((ghosts(&w), trail(&w)), (vec![], vec![10.25]), "it goes on, however far");
    w.stage();
    w.next(&[]);
    assert_eq!((ghosts(&w), trail(&w)), (vec![], vec![]));
    w.stage();
    w.sphere[1][0] = 91.0;
    w.moves(1);
    w.next(&[1]);
    assert_eq!((ghosts(&w), w.list.ghost_moved[0], trail(&w)), (vec![90.0], 1, vec![]), "it stood, among those that move");
    w.stage();
    w.sphere[2][0] = 120.0;
    w.pass.epoch += 1;
    w.next(&[]);
    assert_eq!((ghosts(&w), w.list.ghost_moved[0]), (vec![20.0], 0), "in a collect too");
    // One whose place nobody knows is in every map.
    w.stage();
    w.sphere[2] = [f32::NAN; 4];
    w.next(&[2]);
    w.next(&[]);
    w.stage();
    w.sphere[2] = [120.0, 0.0, 0.0, 1.0];
    w.next(&[2]);
    assert_eq!((w.list.ghosts[0].radius, w.list.head.ghosts, w.list.head.invalidate), (NEVER_CULL, 1, 0));
}

/// A seat is given to another in a frame that collects: what the first cast is gone from where it stood, and the second is new.
#[test]
fn a_seat_handed_on_is_a_ghost_and_one_who_came() {
    let mut w = World::standing(3);
    // SAFETY: a slot of the world.
    unsafe { (*w.seats.view().gate.add(1)).enroll.store(7, Relaxed) };
    w.sphere[1] = [55.0, 0.0, 0.0, 1.0];
    w.pass.epoch += 1;
    let did = w.next(&[]);
    let ghosts = |w: &World| w.list.ghosts[..w.list.head.ghosts as usize].iter().map(|g| g.cx).collect::<Vec<_>>();
    assert_eq!((did.how, did.came, ghosts(&w), w.who()[2].clone()), (how::EPOCH, 1, vec![10.0], vec![1]));
    // One that moved as it went is missed where it was drawn.
    w.sphere[2] = [77.0, 0.0, 0.0, 1.0];
    w.order = vec![0, 1];
    w.pass.epoch += 1;
    w.next(&[]);
    assert_eq!((ghosts(&w), w.list.head.invalidate), (vec![20.0], 0));
    // Nobody knows where a list that was given up stood.
    w.list.release();
    w.order = vec![0];
    w.next(&[]);
    assert_eq!((ghosts(&w), w.list.head.invalidate), (vec![], 1));
}

#[test]
fn a_ghost_says_whether_only_the_moving_ones_views_had_it() {
    let mut w = World::standing(3);
    w.moves(0);
    w.next(&[0]);
    w.stage();
    (w.casts[0], w.casts[1]) = (0, 0);
    w.next(&[0, 1]);
    assert_eq!((w.list.head.ghosts, &w.list.ghost_moved[..2]), (2, &[1, 0][..]));
}

#[test]
fn events_of_the_moving_ones_go_behind_the_others() {
    let mut events = [1, 2, 1, 3];
    let still = list::still_first(&mut events, |i| i < 2);
    assert_eq!((still, &events[2..]), (2, &[1, 1][..]));
    assert!(events[..2].contains(&2) && events[..2].contains(&3));
    assert_eq!((list::still_first(&mut [], |_| true), list::still_first(&mut [5], |_| true)), (0, 0));
}

#[test]
fn a_record_is_written_whole() {
    let mut w = World::new();
    (w.order, w.bone[1]) = (vec![1, 0], 4);
    mesh(&w.meshes, 1, [30, 12, 6], Fmt::StaticUv);
    w.meshes.row_made(2).write(&Seen { id: 2, count: [31, 0, 0], first: [200, 0, 0], base: 14, fmt: Fmt::Skinned, ..Seen::default() });
    w.list.source.fill(Source { count1: 77, first1: 77, count2: 77, first2: 77, set_flag: 77, ..Source::default() });
    w.frame();
    let s = w.stage();
    assert_eq!((s.whole, s.count, s.from, s.changed_count), (1, 2, -1, 0));
    let posed = Source { index_count: 31, first_index: 200, base_vertex: 14, slot: 1, set_flag: 1, ..Source::default() };
    let still = Source {
        index_count: 30,
        first_index: 100,
        base_vertex: 7,
        batch: 1,
        out_base: 1,
        count1: 12,
        first1: 150,
        count2: 6,
        first2: 180,
        ..Source::default()
    };
    assert_eq!(w.list.source[..2], [posed, still]);
    assert_eq!(w.batches(), [(solid(Fmt::Skinned), 1, vec![1]), (solid(Fmt::StaticUv), 0, vec![0])]);
    assert_eq!((w.list.batches[1].vao, w.list.head.creatures), (ARENA_VAO + 2, 1));
}

#[test]
fn who_has_no_coarser_mesh() {
    let mut w = World::new();
    w.order = (0..5).collect();
    (1..=5).for_each(|id| mesh(&w.meshes, id, [30, 12, 6], Fmt::Static));
    // its model ships levels; the player; another character; one that draws a share of its cards
    w.authored[1].store(1, Relaxed);
    w.flags[2] = FLAG_CREATURE;
    w.flags[3] = FLAG_CREATURE;
    w.pass.player = 2;
    let gain = Seen { id: 4, count: [30, 12, 6], first: [0, 1, 2], gain: [2, 0], ..Seen::default() };
    w.meshes.row_made(4).write(&gain);
    let counts = |w: &mut World| {
        w.list.head.list += 1;
        w.stage();
        w.list.source[..5].iter().map(|s| (s.count1, s.count2)).collect::<Vec<_>>()
    };
    w.frame();
    assert_eq!(counts(&mut w), [(0, 0), (12, 6), (12, 6), (0, 6), (12, 6)]);
    w.pass.flags |= flags::PLAYER_WHOLE;
    assert_eq!(counts(&mut w), [(0, 0), (0, 0), (12, 6), (0, 6), (12, 6)]);
    w.pass.flags &= !flags::CHARACTERS;
    assert_eq!(counts(&mut w), [(0, 0), (0, 0), (0, 0), (0, 6), (12, 6)]);
}

#[test]
fn the_words_that_move_follow_the_row() {
    let mut w = World::standing(2);
    let d = |w: &World, i: usize| w.list.source[w.list.rows[i].staged as usize];
    w.moves(0);
    w.next(&[0]);
    let s = w.stage();
    assert_eq!((s.whole, s.changed_count, d(&w, 0).set_flag, w.list.batches[0].moving), (0, 1, 1, 1));
    // SAFETY: as many as it says, until the next staging.
    assert_eq!(unsafe { *s.changed }, w.list.rows[0].staged);
    w.casts[0] = 0;
    w.next(&[0]);
    assert_eq!((w.stage().changed_count, d(&w, 0).index_count, w.list.batches[0].moving), (1, 0, 1), "off, and still of the moving ones");
    w.casts[0] = 1;
    w.next(&[0]);
    assert_eq!((w.stage().changed_count, d(&w, 0).index_count, d(&w, 0).set_flag, w.list.batches[0].moving), (1, 30, 0, 0));
    w.next(&[]);
    assert_eq!(w.stage().changed_count, 0);
}

#[test]
fn a_word_that_was_missed_is_found() {
    let mut w = World::standing(3);
    w.list.rows[1].count = 5;
    while w.pass.frame & (AUDIT_EVERY - 1) != AUDIT_EVERY - 1 {
        w.next(&[]);
        assert_eq!((w.stage().changed_count, w.list.head.counts.stale), (0, 0));
    }
    w.next(&[]);
    assert_eq!((w.stage().changed_count, w.list.head.counts.stale, w.list.head.counts.audits), (1, 1, 1));
}

#[test]
fn a_view_of_the_moving_ones_walks_them_alone() {
    let mut w = World::standing(5);
    (w.moves(1), w.moves(3));
    w.next(&[1, 3]);
    assert_eq!(w.stage().moving, 2);
    let of = |w: &World, i: usize| w.list.source[w.list.rows[i].staged as usize];
    assert_eq!(w.list.moving_source[..2], [of(&w, 1), of(&w, 3)]);
    w.list.audit_moving(2);
    let found = |w: &World| (w.list.head.counts.source_missed, w.list.head.counts.source_extra);
    assert_eq!(found(&w), (0, 0));
    w.list.audit_moving(1);
    assert_eq!(found(&w), (1, 0), "one is missing");
    w.list.moving_source[1].set_flag = 0;
    w.list.audit_moving(2);
    assert_eq!(found(&w), (3, 1), "one is missing and one is too much");
    (w.moves(1), w.moves(2), w.moves(3));
    w.next(&[1, 2, 3]);
    let s = w.stage();
    assert_eq!((s.moving, s.half), (0, 1));
    // one that has no record is left out
    w.list.rows[1].staged = -1;
    assert_eq!(w.list.copy_moving(), Some(2));
}

#[test]
fn a_key_says_what_a_batch_is_drawn_with() {
    let key = pack(stages::CONTENT_BLENDED, cuts::ENV_ALPHA, ARENA_VAO + 3, 513);
    assert_eq!((stage_of(key), key >> 58 & 7, key >> 42 & 0xffff, key as u32), (3, 1, 4099, 513));
    assert_eq!(key & ((1 << 42) - (1 << 32)), 0, "nothing lies there, so nothing may sort by it");
    let up: Vec<i64> = [stages::SOLID, stages::MASK, stages::CONTENT, stages::CONTENT_BLENDED].map(|s| pack(s, 4, 4099, 7)).into();
    assert!(up.is_sorted() && masked(1) != masked(2));
}

#[test]
fn what_a_content_pair_is_cut_on() {
    use cuts::*;
    // opaque and whole or faded, whatever the material says
    assert_eq!([content_cut(true, false, false, COVERAGE, true), content_cut(true, true, false, CUTOUT, false)], [WHOLE, FADED]);
    let cut = |faded, blended| [COVERAGE, ENV_ALPHA, CUTOUT].map(|c| [content_cut(false, faded, blended, c, false), content_cut(false, faded, blended, c, true)]);
    assert_eq!(cut(false, false), [[COVERAGE; 2], [ENV_ALPHA, CUTOUT], [CUTOUT; 2]]);
    // one that blends or fades is as thick as its alpha
    assert_eq!([cut(false, true), cut(true, false), cut(true, true)], [[[COVERAGE; 2], [ENV_ALPHA, GRADED], [GRADED; 2]]; 3]);
}

/// The key slot 0 is staged by, with a texture of so many holes and so much glass.
fn key(f: impl FnOnce(&mut World), coverage: u8, holes: u8, graded: u8) -> Option<i64> {
    let mut w = World::new();
    w.order = vec![0];
    w.cls[0] = CUTOUT;
    w.texture(0, 5, coverage, holes, graded);
    f(&mut w);
    w.frame();
    w.stage();
    w.batches().first().map(|b| b.0)
}

#[test]
fn a_batch_says_whose_views_draw_it() {
    let bit = |set: u8| 1 << set;
    let mut w = World::standing(2);
    let sets = |w: &World| w.list.batches[0].sets;
    let (all, still, moving) = (bit(bakes::sets::ALL), bit(bakes::sets::STILL), bit(bakes::sets::MOVING));
    assert_eq!(sets(&w), all | still);
    w.moves(0);
    w.next(&[0]);
    w.stage();
    assert_eq!(sets(&w), all | still | moving);
    (w.moves(0), w.moves(1));
    w.next(&[0, 1]);
    w.stage();
    assert_eq!((sets(&w), w.list.batches[0].moving), (all | moving, 2));
    (w.list.head.list, w.list.head.staged_rows) = (9, -1);
    assert_eq!(w.stage().whole, 1);
    assert_eq!((sets(&w), w.list.batches[0].moving), (all | moving, 2), "staged anew it is the same");
}

#[test]
fn what_its_texture_cuts() {
    let solid = Some(solid(Fmt::Static));
    let cut = Some(masked(cuts::CUTOUT));
    assert_eq!(key(|_| (), COV_CUTOUT, 200, 0), cut);
    assert_eq!(key(|_| (), COV_CUTOUT, 0, 0), cut, "a cutout has holes, however few");
    assert_eq!(key(|_| (), COV_UNKNOWN, 0, 0), cut, "rather than a slab");
    assert_eq!(key(|w| w.pass.mask = 0, COV_CUTOUT, 200, 0), solid);
    assert_eq!(key(|w| w.pass.mask = -1, COV_CUTOUT, 200, 0), None);
    assert_eq!(key(|w| w.pass.mask = 2, COV_CUTOUT, 200, 0), cut);
    assert_eq!(key(|w| w.pass.mask = 2, COV_CUTOUT, 30, 0), solid, "too few of them");
    assert_eq!(key(|w| w.pass.flags = 0, COV_CUTOUT, 200, 0), solid);
    assert_eq!(key(|w| w.slots[0] = ENV_SLOT, COV_CUTOUT, 200, 0), Some(pack(stages::SOLID, cuts::ENV_ALPHA, ARENA_VAO, 0)), "its alpha is how much it reflects");
    assert_eq!(key(|w| w.env_map[1].store(1, Relaxed), COV_CUTOUT, 200, 0), solid);
    assert_eq!(key(|w| w.coverage[0] = 1, COV_CUTOUT, 200, 0), Some(masked(cuts::COVERAGE)));
    // a texture there is not any more
    assert_eq!(key(|w| w.textures.slot_gen[5].set(2), COV_CUTOUT, 200, 0), solid);
    assert_eq!(key(|w| _ = w.meshes.resident[0].swap(0, Relaxed), COV_CUTOUT, 200, 0), None, "its mesh is not on the device");
}

#[test]
fn what_glass_and_leaves_are_cut_on() {
    let (solid, cut) = (Some(solid(Fmt::Static)), Some(masked(cuts::CUTOUT)));
    let (blended, glass) = (crate::graphics::tex_coverage::COV_BLENDED, Some(masked(cuts::GRADED)));
    assert_eq!(key(|_| (), blended, 0, 200), glass);
    assert_eq!(key(|w| w.pass.mask_dither = 0, blended, 200, 200), glass, "holes it has too");
    assert_eq!(key(|w| w.cls[0] = BLENDED, COV_CUTOUT, 200, 0), glass, "a leaf that the draw blends");
    assert_eq!(key(|w| w.faded[0] = 1, COV_CUTOUT, 200, 0), cut, "a leaf that fades is still cut, and its object's fade alone thins it");
    assert_eq!(key(|w| w.coverage[0] = 1, blended, 200, 200), Some(masked(cuts::COVERAGE)));
    assert_eq!(key(|w| (w.slots[0], w.faded[0]) = (ENV_SLOT, 1), blended, 200, 200), Some(masked(cuts::ENV_ALPHA)));
    assert_eq!(key(|_| (), blended, 0, 100), solid);
    assert_eq!(key(|w| w.pass.mask_dither = 0, blended, 0, 200), solid);
    assert_eq!(key(|w| w.cls[0] = BLENDED, blended, 0, 0), glass);
    assert_eq!(key(|w| (w.cls[0], w.pass.mask) = (BLENDED, 0), blended, 0, 200), None);
    assert_eq!(key(|w| (w.cls[0], w.faded[0]) = (OPAQUE, 1), COV_CUTOUT, 0, 0), cut);
}

#[test]
fn what_its_content_pair_draws() {
    let of = |does: u8, f: fn(&mut World)| {
        key(
            |w| {
                w.traits[5] = does;
                w.feat[0][0] = 5.0;
                f(w);
            },
            COV_CUTOUT,
            200,
            0,
        )
    };
    let with = |stage, cut| Some(pack(stage, cut, ARENA_VAO, 5));
    let both = traits::CASTS | traits::CASTS_BLENDED;
    assert_eq!(of(both, |w| w.cls[0] = OPAQUE), with(stages::CONTENT, cuts::WHOLE));
    assert_eq!(of(both, |w| (w.cls[0], w.faded[0]) = (OPAQUE, 1)), with(stages::CONTENT, cuts::FADED));
    assert_eq!(of(both, |_| ()), with(stages::CONTENT, cuts::CUTOUT));
    assert_eq!(of(both, |w| w.cls[0] = BLENDED), with(stages::CONTENT_BLENDED, cuts::GRADED));
    assert_eq!(of(both, |w| w.faded[0] = 1), with(stages::CONTENT, cuts::GRADED));
    assert_eq!(of(both, |w| w.pass.mask = -1), None);
    assert_eq!(of(both, |w| w.pass.mask = 0), Some(solid(Fmt::Static)), "without masks the solid one draws it");
    assert_eq!(of(traits::CASTS_BLENDED, |_| ()), Some(masked(cuts::CUTOUT)), "it has no twin for that class");
    assert_eq!(of(traits::CASTS, |w| (w.cls[0], w.bone[0]) = (BLENDED, 1)), None, "nobody poses it");
    assert_eq!(of(both, |w| w.feat[0][0] = 9999.0), Some(masked(cuts::CUTOUT)), "a pair there is not");
}

#[test]
fn a_texture_on_its_way_is_watched() {
    let mut w = World::new();
    w.order = vec![0, 1, 2];
    for (i, cls) in [CUTOUT, BLENDED, CUTOUT].into_iter().enumerate() {
        w.cls[i] = cls;
        w.texture(i, 5 + i, COV_UNKNOWN, 0, 0);
    }
    (w.textures.name[5].set(0), w.textures.preview[6].set(1));
    w.frame();
    w.stage();
    assert_eq!([5, 6, 7].map(|t| w.textures.stream_watch[t].get()), [1, 2, 0]);
    assert_eq!(w.batches(), [(solid(Fmt::Static), 0, vec![0]), (masked(cuts::CUTOUT), 0, vec![2]), (masked(cuts::GRADED), 0, vec![1])]);
}

/// A page of baked light keeps the shadows it is made with, so it asks before.
#[test]
fn one_that_stands_waits_for_its_first_image() {
    let mut w = World::new();
    w.order = vec![0, 1];
    w.cls[1] = CUTOUT;
    w.texture(1, 5, COV_UNKNOWN, 0, 0);
    w.textures.state[5].set(STATE_LOADING);
    (w.frame(), w.next(&[]));
    assert!(!w.list.uncut(), "a preview is an image");
    w.textures.name[5].set(0);
    assert!(w.list.uncut());
    w.textures.state[5].set(STATE_FAILED);
    assert!(!w.list.uncut(), "none comes for one that failed");
    w.textures.state[5].set(STATE_LOADING);
    w.textures.slot_gen[5].set(2);
    assert!(!w.list.uncut(), "the texture is another's");
    w.textures.slot_gen[5].set(1);
    w.moves(1);
    w.next(&[1]);
    assert!(w.who()[1] == [1] && !w.list.uncut(), "who moves is in no page");
    (w.casts[1], w.moved_at[1]) = (0, -9);
    w.next(&[1]);
    assert!(w.list.rows[1].off != 0 && !w.list.uncut(), "nor who casts nothing any more");
}

/// A card that says it is seen through draws nothing before its picture is there. Beside it one that does not say so, one whose
/// picture failed, which stock draws white, and one that reflects by its alpha.
#[test]
fn a_card_that_is_not_drawn_yet_casts_nothing() {
    let mut w = World::new();
    w.order = (0..4).collect();
    for (i, state) in [STATE_LOADING, STATE_LOADING, STATE_FAILED, STATE_LOADING].into_iter().enumerate() {
        w.cls[i] = CUTOUT;
        w.texture(i, 5 + i, COV_UNKNOWN, 0, 0);
        w.textures.name[5 + i].set(0);
        w.textures.state[5 + i].set(state);
        // SAFETY: a recipe of the table.
        unsafe { (*w.recipes.lent().view().flags.add(i + 1)).set(if i == 1 { 0 } else { HINT_BLENDED }) };
    }
    w.env_map[4].store(1, Relaxed);
    w.frame();
    w.stage();
    assert_eq!(w.batches(), [(solid(Fmt::Static), 0, vec![1, 2, 3])]);
    assert_eq!(w.textures.stream_watch[5].get(), 2, "whatever comes has it cast");
    // an opaque picture after all
    let id = w.texture(0, 5, COV_OPAQUE, 0, 0);
    w.list.arrived(id);
    w.next(&[]);
    w.stage();
    assert_eq!(w.batches(), [(solid(Fmt::Static), 0, vec![1, 2, 3, 0])]);
}

#[test]
fn a_texture_that_arrives_moves_its_casters() {
    let mut w = World::new();
    w.order = (0..12).collect();
    let id = w.texture(2, 5, COV_CUTOUT, 200, 0);
    w.cls[2] = CUTOUT;
    w.textures.name[5].set(0);
    w.frame();
    w.stage();
    w.next(&[]);
    w.stage();
    w.textures.name[5].set(905);
    (w.list.arrived(id), w.list.arrived(id), w.list.arrived(0));
    assert_eq!(w.list.arrived, [id]);
    w.next(&[]);
    assert_eq!((w.who(), w.list.arrived.len()), ([vec![2], vec![], vec![2]], 0));
    let s = w.stage();
    assert_eq!((s.whole, s.from, s.count, s.changed_count), (0, 12, 13, 1));
    assert_eq!(w.batches(), [(solid(Fmt::Static), 0, vec![0, 1, -1, 3, 4, 5, 6, 7, 8, 9, 10, 11]), (masked(0), 0, vec![2])]);
    let h = &w.list.head;
    assert_eq!((h.masked, h.tombstones, h.tails, w.list.source[2].index_count), (1, 1, 1, 0));
    // the whole image after the preview: the batch stays, and the holes may be finer
    w.list.arrived(id);
    w.next(&[]);
    assert_eq!((w.who()[2].clone(), w.stage().from, w.list.head.staged), (vec![2], -1, 13));
}

#[test]
fn too_many_that_change_their_batch_are_staged_anew() {
    let mut w = World::standing(4);
    (0..4).for_each(|i| w.list.events[i] = 0);
    for i in 0..MOVES as i32 {
        assert!(w.list.changes.move_mask(i) && w.list.changes.move_mask(i));
    }
    assert!(!w.list.changes.move_mask(MOVES as i32) && !w.list.changes.move_mask(0));
    let s = w.stage();
    assert_eq!((s.whole, s.count), (1, 4));
    assert!(w.list.changes.masks.is_empty() && !w.list.changes.more_masks);
    // and more words than are noted one by one
    (0..=TRACKED).for_each(|d| w.list.changes.record(d));
    assert!(w.list.changes.more && w.list.changes.records.len() == TRACKED);
}

/// A leaf is hidden while its texture arrives: it comes back with the holes it has, and is no event before.
#[test]
fn a_texture_that_arrives_cuts_one_that_is_off() {
    let mut w = World::new();
    w.order = (0..12).collect();
    let id = w.texture(2, 5, COV_CUTOUT, 200, 0);
    w.cls[2] = CUTOUT;
    w.textures.name[5].set(0);
    w.frame();
    w.stage();
    w.casts[2] = 0;
    w.next(&[2]);
    w.stage();
    w.textures.name[5].set(905);
    w.list.arrived(id);
    w.next(&[]);
    assert_eq!((w.who()[2].clone(), w.stage().whole), (vec![], 0));
    w.casts[2] = 1;
    w.next(&[2]);
    w.stage();
    assert_eq!((w.who()[2].clone(), w.batches().last().cloned()), (vec![2], Some((masked(0), 0, vec![2]))));
}

/// It is hidden, and shown again in a frame that collects: the maps have been baked without it since.
#[test]
fn who_was_off_comes_back_in_a_collect() {
    let mut w = World::standing(3);
    w.casts[1] = 0;
    w.next(&[1]);
    w.next(&[]);
    w.casts[1] = 1;
    w.pass.epoch += 1;
    let did = w.next(&[]);
    assert_eq!((did.how, did.came, w.who()[2].clone()), (how::EPOCH, 1, vec![1]));
}

/// The range of its mesh is given to another while it is off: it comes back with the one it has now.
#[test]
fn a_mesh_that_moved_while_its_caster_was_off() {
    let mut w = World::standing(3);
    w.casts[1] = 0;
    w.next(&[1]);
    w.stage();
    w.meshes.row_made(2).write(&Seen { id: 2, first: [900, 0, 0], base: 77, count: [45, 0, 0], ..Seen::default() });
    w.pass.generation += 1;
    w.admits(&[1]);
    w.next(&[1]);
    w.stage();
    w.casts[1] = 1;
    let did = w.next(&[1]);
    w.stage();
    let d = w.list.row_of[..3].iter().position(|i| w.list.rows[*i as usize].slot == 1).expect("it is staged");
    let r = w.list.source[d];
    assert_eq!((did.how, did.came, r.index_count, r.first_index, r.base_vertex), (how::REFRESHED, 1, 45, 900, 77));
}

#[test]
fn who_comes_behind_fills_the_last_batch() {
    let mut w = World::standing(1);
    (3..5).for_each(|i| {
        w.cls[i] = CUTOUT;
        w.texture(i, 5, COV_CUTOUT, 200, 0);
    });
    w.slots[4] = ENV_SLOT;
    w.textures.env_map[5].set(0);
    w.pass.mask_graded = 0.0;
    w.order = (0..5).collect();
    w.admits(&[3, 1]);
    w.next(&[]);
    assert_eq!((w.stage().from, w.batches()), (1, vec![(solid(Fmt::Static), 0, vec![0, 1]), (masked(cuts::GRADED), 0, vec![3])]));
    w.admits(&[2]);
    w.next(&[]);
    assert_eq!((w.stage().from, w.batches().len(), w.list.head.tails), (3, 3, 2), "no batch before the last takes one more");
    assert_eq!(w.list.source[3].out_base, 3);
}

#[test]
fn movers_are_gathered_by_whom_they_belong_to() {
    let mut w = World::new();
    let rows: [(i32, u8, [f32; 4]); 15] = [
        (4, 1, [10.0, 0.0, 1.0, 0.6]),
        (4, 1, [10.0, 0.0, 1.8, 0.3]),
        (4, 1, [9.4, 0.2, 1.2, 0.35]),
        (4, 1, [10.8, -0.3, 1.1, 0.5]),
        // a flame of the same object, and one of its own
        (4, 0, [100.0, 0.0, 0.0, 0.1]),
        (7, 0, [2.0, 2.0, 1.0, 0.1]),
        (8, 0, [50.0, 0.0, 1.0, 1.0]),
        (9, 1, [-6.0, 4.0, 1.0, 0.2]),
        (9, 1, [-5.5, 4.2, 1.4, 0.4]),
        // nobody's
        (-1, 1, [0.0, 8.0, 1.0, 0.5]),
        (0, 1, [0.0, -8.0, 1.0, 0.5]),
        // two that lie apart, and one within the first
        (12, 1, [0.0, 0.0, 5.0, 0.5]),
        (12, 1, [14.0, 0.0, 5.0, 0.5]),
        (12, 1, [0.3, 0.0, 5.0, 0.2]),
        (4, 1, [f32::NAN, 0.0, 0.0, 0.5]),
    ];
    for (i, (object, creature, sphere)) in rows.into_iter().enumerate() {
        w.list.rows[i] = Caster { object, creature, sphere, ..Caster::default() };
        (w.list.moving[i], w.list.movers[i]) = (i as i32, i as i32);
    }
    (w.list.head.moving, w.list.head.movers) = (15, 15);
    for turn in 0..2 {
        w.list.gather_spheres(0.5);
        let h = &w.list.head;
        assert_eq!((h.moving_spheres, h.event_spheres, h.counts.not_finite), (7, 7, turn + 1));
        let spheres = &w.list.clusters.moving[..7];
        assert!(spheres.iter().all(|s| s.radius <= clusters::WIDEST && s.cx < 60.0));
        for i in [0, 1, 2, 3, 6, 7, 8, 9, 10, 11, 12, 13] {
            let [x, y, z, r] = rows[i].2;
            let within = |s: &Sphere| ((x - s.cx).powi(2) + (y - s.cy).powi(2) + (z - s.cz).powi(2)).sqrt() + r <= s.radius + 1e-4;
            assert!(spheres.iter().any(within), "{i} is in one of them");
        }
        // the numbering of the gatherings comes round
        w.list.clusters.gathering = -1;
    }
    // a posed one that is nobody's is an event however small, and does not move by that
    w.list.rows[5].skinned = 1;
    w.list.gather_spheres(0.5);
    assert_eq!((w.list.head.moving_spheres, w.list.head.event_spheres), (7, 8));
}

/// While no shadow is baked nobody looks for the casters of what arrives, and a session has no end of textures.
#[test]
fn what_arrives_and_is_not_looked_at_has_an_end() {
    let mut w = World::standing(3);
    w.stage();
    (0..ARRIVALS as u32).for_each(|k| w.list.arrived(100_000 + k));
    assert_eq!((w.list.arrived.len(), w.list.head.count, w.list.head.invalidate), (ARRIVALS, 3, 0));
    w.list.arrived(100_000);
    assert_eq!((w.list.arrived.len(), w.list.head.count), (ARRIVALS, 3), "it is known already");
    w.list.arrived(7);
    assert_eq!((w.list.arrived.clone(), w.list.head.count, w.list.head.invalidate), (vec![7], 0, 1));
    assert_eq!((w.next(&[]).how, w.list.head.count), (how::WORLD, 3));
    assert!(w.list.arrived.is_empty());
}

/// Another texture is put on one that stands: it is cut by that one, and the maps it stands in are baked again. One that fades is not told
/// of here.
#[test]
fn who_wears_another_texture_is_baked_again() {
    let mut w = World::standing(3);
    w.texture(1, 5, COV_CUTOUT, 200, 0);
    w.pass.generation += 1;
    assert_eq!((w.next(&[1]).how, w.who()[2].clone(), w.list.rows[1].texture), (how::ADMITTED, vec![1], 1 << 20 | 5));
    w.stage();
    assert_eq!(w.batches().iter().map(|b| b.2.clone()).collect::<Vec<_>>(), [vec![0, 2], vec![1]]);
    // One with holes of its own in the place of the other: the batches are the same, and the shadow is not.
    w.texture(1, 6, COV_CUTOUT, 200, 0);
    w.pass.generation += 1;
    w.next(&[1]);
    assert_eq!((w.who()[2].clone(), w.list.rows[1].texture), (vec![1], 1 << 20 | 6));
    w.pass.generation += 1;
    w.next(&[1]);
    assert_eq!(w.who()[2], [], "nothing is new");
    w.faded[1] = 1;
    w.pass.generation += 1;
    w.next(&[1]);
    assert_eq!(w.who()[2], []);
}

/// What the audit counts, one of each kind: whoever is told of nothing and yet changed.
#[test]
fn what_speaks_of_who_is_gone_is_counted() {
    let found = |w: &mut World| {
        w.lend();
        // SAFETY: a pass of this world.
        unsafe { w.list.audit_all(&w.pass) };
        (0..).map_while(|k| w.list.audited(k)).map(|f| f.1).collect::<Vec<_>>()
    };
    let mut w = World::standing(3);
    w.texture(0, 5, COV_CUTOUT, 200, 0);
    w.pass.generation += 1;
    w.next(&[]);
    assert_eq!(found(&mut w), [0; 8]);
    w.tenancy(1, 9);
    assert_eq!(found(&mut w), [1, 0, 0, 0, 0, 0, 0, 0], "of who has the seat now nothing is asked");
    w.tenancy(1, 0);
    w.casts[2] = 0;
    w.objects.free(w.ids[3], |_| false);
    assert_eq!(found(&mut w), [0, 1, 1, 0, 0, 0, 0, 0]);
    (0..2).for_each(|_| mesh(&w.meshes, 1, [31, 0, 0], Fmt::Static));
    mesh(&w.meshes, 2, [0, 0, 0], Fmt::Static);
    w.texture(0, 6, COV_CUTOUT, 200, 0);
    let b = &mut w.list.bakes;
    (b.cube[4].page, b.page[1].cube) = (1, 3);
    (b.shown.cubes, b.cube[0].id, b.lit.cube_id[0], b.lit.cube_id[1]) = (1, 7, 8, 9);
    assert_eq!(found(&mut w), [0, 1, 1, 1, 1, 1, 2, 1], "the cube past the last that is read is nobody's matter");
    // Who is off is not drawn, whatever it speaks of.
    w.next(&[2]);
    assert_eq!(found(&mut w)[1..3], [0, 0]);
}

/// A walk takes so many frames, and is told of when it is done.
#[test]
fn a_walk_of_the_audit_is_as_long_as_it_is() {
    let mut w = World::standing(3);
    w.tenancy(1, 9);
    let told = |w: &World| w.list.audited(0).map(|f| f.1);
    // Two frames are behind it.
    for _ in 2..audit::SHARES {
        assert_eq!(told(&w), Some(0));
        w.lend();
        w.list.audit(&w.pass);
    }
    assert_eq!((told(&w), w.list.audited(audit::KINDS)), (Some(1), None));
}

/// A picture that arrives in the very frame somebody puts it on is told of once, and has nobody taken for one that moves.
#[test]
fn a_picture_that_arrives_as_it_is_put_on_is_told_of_once() {
    for collects in [false, true] {
        let mut w = World::standing(3);
        let id = w.texture(1, 5, COV_CUTOUT, 200, 0);
        w.list.arrived(id);
        w.pass.generation += 1;
        w.pass.epoch += i32::from(collects);
        w.next(&[1]);
        assert_eq!(w.who(), [vec![1], vec![], vec![1]], "collected {collects}");
    }
}
