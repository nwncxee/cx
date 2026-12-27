//! The draw order: every seated slot once, by the key its batches are cut on, so that who draws alike stands together. A class is
//! one run of it. It is built when the seats' clocks say that somebody came, went or changed class, and in the frames between it
//! stands.
//!
//! The parts that move come and go in most fights; the still ones of an area do not. So their sorted keys are kept, and while none
//! of them changed only the movers are sorted again and merged in.
//!
//! The game thread makes every call. C# reads what is [lent](View) in between.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::Ordering::Relaxed;

use super::arena::shared::Head;
use super::box_grid::{Bounds, BoxGrid};
use super::db_table::INDEX_MASK;
use super::draw_recipe::MAX_RECIPES;
use super::kept::Kept;
use super::recipes::SharedView;
use super::seats::{MAX_SEATS, OBJ_STATIC, Seats};
use crate::alloy::renderer_batches::{feat_prim_key_of, sort_key_of};
use crate::alloy::renderer_scene::{merge_static_and_dyn_order, pack_order_key, radix_sort_order_keys};
use crate::graphics::tex_slots::shared::Cell;

/// Opaque, cutout, blended, water, additive, glass.
pub const CLASSES: usize = 6;
const SLOT: u64 = (1 << 18) - 1;
/// Shader features the packed key has room for: 13 bits of (feature, primitive), of which there are seven to a feature.
const PACKED: i32 = (1 << 13) / PRIMITIVES;
const PRIMITIVES: i32 = 7;
const _: () = assert!(MAX_SEATS as u64 <= SLOT + 1 && CLASSES <= 8);
/// `ShaderFeature.Skin`, which a posed part draws with; features from `CONTENT` on carry their own pose.
const SKIN: i32 = 1;
pub(crate) const CONTENT: i32 = 2;
pub(crate) const SKINNED: u16 = 1 << 5;

/// What C# writes of a slot when somebody sits down there, a row for each slot there can be.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Slots {
    /// Who is drawn there, 0 for nobody.
    pub held: *const isize,
    pub cls: *const u8,
    pub wash: *const u8,
    pub two_sided: *const u8,
    pub lit: *const u8,
    /// Its diffuse, as a number under 2^14.
    pub texture: *const i32,
    pub feat: *const [f32; 4],
    /// Below 0 for one that is not posed.
    pub bone: *const i32,
    /// Its box in the world; all zeros where nobody knows it.
    pub bounds: *const Bounds,
}

/// The scene database as the order reads it.
#[derive(Clone, Copy)]
pub struct Scene {
    pub part_obj: *const u32,
    pub obj_flags: *const u16,
    pub parts: usize,
    pub objects: usize,
}

/// What C# reads of the order, and moves where it says so.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Books {
    /// Moved by C# whenever a still part's key may have, or it left its slot.
    pub still_keys: i32,
    /// Slots in the order, and how many of them move, wear a skeleton and are lit.
    pub count: i32,
    pub moving: i32,
    pub skinned: i32,
    pub lit: i32,
    /// Still ones whose box was never filled, when the area index was last built.
    pub boxless: i32,
    /// Orders for which only the movers were sorted.
    pub merged: i32,
    /// Orders built for each reason: a still part, a mover, a class alone ([`Built`]).
    pub whole: i32,
    pub movers: i32,
    pub classes: i32,
    /// Where each class starts and ends.
    pub from: [i32; CLASSES],
    pub to: [i32; CLASSES],
}

/// Where C# reads the order in place, for as long as it lives.
#[repr(C)]
pub struct View {
    pub books: *mut Books,
    pub order: *const i32,
    /// Where each slot stands in the order.
    pub rank: *const i32,
    /// Who moves, and who wears a skeleton: the first as they stand in the order, the still ones first of the second.
    pub moving: *const i32,
    pub skinned: *const i32,
    /// The slots of the movers with a seat, and how many there are.
    pub seated: *const i32,
    pub seated_count: *const i32,
    pub slots: i32,
}

/// What an order was built for, from the least to the most.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Built {
    /// Nothing moved.
    Stands = 0,
    /// A class did: every slot is where it was.
    Classes = 1,
    /// A part that moves came or went.
    Movers = 2,
    /// A still one did, and the area index was built again.
    Whole = 3,
}

/// The still parts' share of the last order that was sorted whole.
struct Still {
    keys: Box<[u64]>,
    skinned: Box<[i32]>,
    count: usize,
    skins: usize,
    lit: i32,
    of_class: [i32; CLASSES],
    /// What they were sorted under: C#'s clock and the number of features. None when they were not kept.
    under: Option<(i32, i32)>,
}

pub struct Order {
    books: Kept<Books>,
    order: Kept<[i32]>,
    rank: Kept<[i32]>,
    moving: Kept<[i32]>,
    skinned: Kept<[i32]>,
    /// The seats' clocks as they were at the last order: still, movers and any.
    seen: [i32; 3],
    keys: Box<[u64]>,
    other: Box<[u64]>,
    /// A bit per slot, set for one that moves.
    moves: Box<[u32]>,
    still: Still,
    /// Keys with more features than the packed one holds, for a server that has that many.
    wide: Vec<(u64, u64)>,
    scene: Scene,
    recipes: SharedView,
    arena: *const Head,
}

/// What a slot's row comes to.
struct Seen {
    cls: usize,
    lit: bool,
    skinned: bool,
    /// The part in it, which moves or not by its object.
    part: i32,
    /// The feature with its primitive, and the rest of the key with neither feature nor slot.
    feature: i32,
    sort: i32,
    wash: i32,
    texture: i32,
}

impl Order {
    /// # Safety
    /// What `scene`, `recipes` and `arena` point to is there for as long as the order, with a row for each of the parts and objects
    /// `scene` says and of the recipes there can be, and nobody writes it during a call.
    pub unsafe fn over(n: usize, scene: Scene, recipes: SharedView, arena: *const Head) -> Self {
        Self {
            books: Kept::new(Books { still_keys: 1, ..Books::default() }),
            order: Kept::all(0, n),
            rank: Kept::all(0, n),
            moving: Kept::all(0, n),
            skinned: Kept::all(0, n),
            seen: [0; 3],
            keys: vec![0; n].into(),
            other: vec![0; n].into(),
            moves: vec![0; n.div_ceil(32)].into(),
            still: Still {
                keys: vec![0; n].into(),
                skinned: vec![0; n].into(),
                count: 0,
                skins: 0,
                lit: 0,
                of_class: [0; CLASSES],
                under: None,
            },
            wide: Vec::new(),
            scene,
            recipes,
            arena,
        }
    }

    pub fn view(&self, seats: &Seats) -> View {
        View {
            books: self.books.lent(),
            order: self.order.lent(),
            rank: self.rank.lent(),
            moving: self.moving.lent(),
            skinned: self.skinned.lent(),
            seated: seats.movers().lent(),
            seated_count: seats.movers().lent_count(),
            slots: self.order.len() as i32,
        }
    }

    pub fn books(&self) -> &Books {
        &self.books
    }

    pub fn order(&self) -> &[i32] {
        &self.order[..self.books.count as usize]
    }

    /// The slots of a class. None where a check says one that ends before it starts.
    pub fn class(&self, cls: usize) -> &[i32] {
        self.order.get(self.books.from[cls] as usize..self.books.to[cls] as usize).unwrap_or(&[])
    }

    /// Where each slot stands in it.
    pub fn rank(&self) -> &[i32] {
        &self.rank
    }

    /// Who moves, as they stand in it.
    pub fn moving(&self) -> &[i32] {
        &self.moving[..self.books.moving as usize]
    }

    /// The vertex format recipe `r`, one there can be, is laid out in.
    #[inline]
    pub(super) fn format_of(&self, r: usize) -> i32 {
        // SAFETY: the recipes have a row for it, and a range names its row by its own low bits.
        unsafe {
            let range = (*self.recipes.range.add(r)).get();
            (*self.arena).row(range as u32 as usize).format(range as u32) as i32
        }
    }

    /// Does the part in slot `i` move? One of no object that can be named does.
    pub(super) fn mover(&self, part: i32) -> bool {
        let Some(p) = usize::try_from(part).ok().filter(|&p| p < self.scene.parts) else { return false };
        // SAFETY: a part the scene database has, and the object is compared with how many there are.
        unsafe {
            let o = (self.scene.part_obj.add(p).read() & INDEX_MASK) as usize;
            o >= self.scene.objects || self.scene.obj_flags.add(o).read() & OBJ_STATIC == 0
        }
    }

    /// The row of slot `i`, of `n` that the tables have; None when nobody is drawn there, or in a class there is not.
    #[inline]
    fn row(&self, seats: &Seats, s: &Slots, i: usize, features: i32) -> Option<Seen> {
        // SAFETY: the columns have a row for every slot, and a recipe is compared with how many there can be.
        unsafe {
            if s.held.add(i).read() == 0 {
                return None;
            }
            let cls = usize::from(s.cls.add(i).read());
            if cls >= CLASSES {
                return None;
            }
            let (part, recipe) = seats.tenant(i);
            let (mut format, mut skinned) = (0, false);
            if let Some(r) = usize::try_from(recipe).ok().filter(|&r| part >= 0 && r < MAX_RECIPES) {
                format = self.format_of(r);
                skinned = (*self.recipes.flags.add(r)).get() & SKINNED != 0;
            }
            let lit = s.lit.add(i).read() != 0;
            let own = (*s.feat.add(i))[0] as i32;
            let feature = if s.bone.add(i).read() >= 0 && own < CONTENT { SKIN } else { own };
            Some(Seen {
                cls,
                lit,
                skinned,
                part,
                feature: feat_prim_key_of(feature, 0, features - 1),
                sort: sort_key_of(s.two_sided.add(i).read() != 0, lit, format),
                wash: i32::from(s.wash.add(i).read()).min(3),
                texture: s.texture.add(i).read(),
            })
        }
    }

    /// Brings the order up to date with `seats`, and files the still parts in `grid` where one of them came or went. `features` is
    /// how many the shaders have now.
    ///
    /// # Safety
    /// The columns of `slots` have a row for each slot of `seats`.
    pub unsafe fn step(&mut self, seats: &mut Seats, grid: &mut BoxGrid, slots: &Slots, features: i32) -> Built {
        let c = seats.clocks();
        let now = [c.still.load(Relaxed), c.movers.load(Relaxed), c.set.load(Relaxed)];
        let was = core::mem::replace(&mut self.seen, now);
        let built = if was[2] == now[2] {
            self.seen = was;
            return Built::Stands;
        } else if was[0] != now[0] {
            Built::Whole
        } else if was[1] != now[1] {
            Built::Movers
        } else {
            Built::Classes
        };
        if built != Built::Whole && self.still.under == Some((self.books.still_keys, features)) {
            self.merge(seats, slots, features);
        } else {
            self.sort(seats, slots, features);
        }
        if built == Built::Whole {
            self.file(grid, slots.bounds);
        }
        let b = &mut *self.books;
        let times = match built {
            Built::Whole => &mut b.whole,
            Built::Movers => &mut b.movers,
            _ => &mut b.classes,
        };
        *times = times.wrapping_add(1);
        built
    }

    /// Sorts the movers and merges them into what is kept of the still ones.
    fn merge(&mut self, seats: &mut Seats, slots: &Slots, features: i32) {
        let mut of_class = self.still.of_class;
        let (mut lit, mut skins) = (self.still.lit, self.still.skins);
        self.skinned[..skins].copy_from_slice(&self.still.skinned[..skins]);
        let (mut n, mut first, mut diff) = (0, 0, 0);
        for m in (0..seats.movers().count()).rev() {
            let i = seats.movers().at(m);
            if !self.mover(seats.tenant(i).0) {
                seats.movers_mut().set(i, false);
                continue;
            }
            // seated, and its columns are not written yet: it stays a mover, for the pass after they are
            let Some(row) = self.row(seats, slots, i, features) else { continue };
            let key = row.packed(i);
            if n == 0 {
                first = key;
            }
            diff |= key ^ first;
            self.keys[n] = key;
            n += 1;
            of_class[row.cls] += 1;
            lit += i32::from(row.lit);
            if row.skinned {
                self.skinned[skins] = i as i32;
                skins += 1;
            }
        }
        let theirs = if radix_sort_order_keys(&mut self.keys, &mut self.other, n, diff, true) { &self.other } else { &self.keys };
        let b = &mut *self.books;
        let still = &self.still.keys[..self.still.count];
        let got = merge_static_and_dyn_order(
            still, &theirs[..n], &mut self.order, &mut self.rank, &mut self.moving, &of_class, &mut b.from, &mut b.to,
        );
        (b.count, b.moving, b.skinned, b.lit) = (got.order_count, got.dyn_count, skins as i32, lit);
        b.merged = b.merged.wrapping_add(1);
    }

    /// Sorts every slot, and keeps the still ones' keys.
    fn sort(&mut self, seats: &mut Seats, slots: &Slots, features: i32) {
        let packed = features <= PACKED;
        let (mut of_class, mut lit, mut skins) = ([0; CLASSES], 0, 0);
        self.still.under = packed.then_some((self.books.still_keys, features));
        (self.still.of_class, self.still.lit, self.still.skins) = ([0; CLASSES], 0, 0);
        let high = seats.high().min(self.order.len());
        self.moves[..high.div_ceil(32)].fill(0);
        self.wide.clear();
        if packed {
            seats.movers_mut().clear();
        }
        let (mut n, mut first, mut diff) = (0, 0, 0);
        for i in 0..high {
            let Some(row) = self.row(seats, slots, i, features) else {
                if packed && self.mover(seats.tenant(i).0) {
                    seats.movers_mut().set(i, true);
                }
                continue;
            };
            if packed {
                let key = row.packed(i);
                if n == 0 {
                    first = key;
                }
                diff |= key ^ first;
                self.keys[n] = key;
            } else {
                self.wide.push(row.wide(i));
            }
            n += 1;
            of_class[row.cls] += 1;
            lit += i32::from(row.lit);
            if row.skinned {
                self.skinned[skins] = i as i32;
                skins += 1;
            }
            if self.mover(row.part) {
                self.moves[i / 32] |= 1 << (i % 32);
                if packed {
                    seats.movers_mut().set(i, true);
                }
            } else {
                let s = &mut self.still;
                s.of_class[row.cls] += 1;
                s.lit += i32::from(row.lit);
                if row.skinned {
                    s.skinned[s.skins] = i as i32;
                    s.skins += 1;
                }
            }
        }
        // the keys are in the order of their slots, which is all the lowest bits say
        let there = packed && radix_sort_order_keys(&mut self.keys, &mut self.other, n, diff, false);
        self.wide.sort_unstable();
        let (mut still, mut moving) = (0, 0);
        for k in 0..n {
            let key = if !packed { self.wide[k].1 } else if there { self.other[k] } else { self.keys[k] };
            let slot = (key & SLOT) as usize;
            self.order[k] = slot as i32;
            self.rank[slot] = k as i32;
            if self.moves[slot / 32] >> (slot % 32) & 1 != 0 {
                self.moving[moving] = slot as i32;
                moving += 1;
            } else {
                self.still.keys[still] = key;
                still += 1;
            }
        }
        self.still.count = still;
        let b = &mut *self.books;
        (b.count, b.moving, b.skinned, b.lit) = (n as i32, moving as i32, skins as i32, lit);
        let mut at = 0;
        for (c, n) in of_class.iter().enumerate() {
            b.from[c] = at;
            at += n;
            b.to[c] = at;
        }
    }

    /// Files every still slot in `grid` anew.
    fn file(&mut self, grid: &mut BoxGrid, bounds: *const Bounds) {
        grid.begin();
        self.books.boxless = 0;
        for k in 0..self.books.count as usize {
            let i = self.order[k] as usize;
            if self.moves[i / 32] >> (i % 32) & 1 != 0 {
                continue;
            }
            // SAFETY: a slot of the order is one the columns have.
            let b = unsafe { bounds.add(i).read() };
            // what is refused is counted by the grid; a slot never is, for it was made for all there can be
            let _ = if has_box(&b) {
                grid.add(i as i32, &b)
            } else {
                self.books.boxless += i32::from(b == Bounds::default());
                grid.add_unboxed(i as i32)
            };
        }
    }

    /// For a check that has no seats: slot `slot` stands at `rank`.
    pub fn put(&mut self, rank: usize, slot: i32) {
        if (0..self.order.len() as i32).contains(&slot) && rank < self.order.len() {
            self.order[rank] = slot;
        }
    }

    /// The same, of where a class starts and ends.
    pub fn put_class(&mut self, cls: usize, from: i32, to: i32) {
        let ends = 0..=self.order.len() as i32;
        if cls < CLASSES && ends.contains(&from) && ends.contains(&to) {
            (self.books.from[cls], self.books.to[cls]) = (from, to);
        }
    }
}

impl Seen {
    fn packed(&self, slot: usize) -> u64 {
        pack_order_key(slot as i32, self.cls as u8, self.wash, self.sort, self.feature, self.texture)
    }

    /// The same terms in the same order, where the feature may be any.
    fn wide(&self, slot: usize) -> (u64, u64) {
        let above = pack_order_key(0, self.cls as u8, self.wash, self.sort, 0, 0) >> 32;
        (above << 32 | self.feature as u32 as u64, pack_order_key(slot as i32, 0, 0, 0, 0, self.texture))
    }
}

/// Does `b` bound anything? A side of no width does: a wall or a floor along an axis. One all zeros was never filled.
pub fn has_box(b: &Bounds) -> bool {
    (0..3).all(|k| b.max[k] >= b.min[k]) && *b != Bounds::default()
}

#[cfg(test)]
pub(super) mod tests;
