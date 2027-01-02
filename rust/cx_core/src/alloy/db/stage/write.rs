//! The full stage of a part whose textures and colours are resolved: its record, its bounds, whether it casts, its batch row.
//!
//! C# resolves the parts a share left and names them again, in the order of the pass, each with what only it knows. One call
//! writes them all. What goes on a list of the whole pass (records to send, casters touched, bounds to send) goes on the
//! share's own piece of it, which the game thread appends once the workers are done: no two of them write one word of it.

use core::sync::atomic::AtomicU32;
use core::sync::atomic::Ordering::Relaxed;

use super::{Columns, FLAG_CREATURE, HOPS, NEVER_CULL, Pass, Record, Row, STAGED, Settled, Stage, wetted};
use crate::alloy::async_jobs::mesh_lod_box_flags;
use crate::alloy::db::arena::layout::sqrt;
use crate::alloy::db::arena::shared::Seen;
use crate::alloy::db::cut::word;
use crate::alloy::db::db_table::INDEX_MASK;
use crate::alloy::db::{glass, kind, recipe_class};
use crate::alloy::renderer_batches::{SNOW_LESS_MAX, SNOW_LESS_SHIFT, encode_feat_w, feat_w_with_snow};
use crate::alloy::renderer_scene::{SceneBox, move_levels, world_box_transform_and_diff};
use crate::alloy::scene::unseen_slot_mask;

const OPAQUE: u8 = 0;
const CUTOUT: u8 = 1;
const BLENDED: u8 = 2;

const TILE: u16 = 1 << 1;
const STATIC: u16 = 1 << 2;
const NO_SHADOW: u16 = 1 << 4;
const SKY: u16 = 1 << 7;
/// How an object bobs: straight up and down, or by a matrix of its own.
const RISES: u8 = 1;
const HIGHLIGHT_SHIFT: u32 = 1 << 18;
const HIGHLIGHT_ILLUM: u32 = 1 << 19;

const DANGLY: u16 = 1 << 4;
const SKINNED: u16 = 1 << 5;
const MORPHS: u16 = 1 << 6;
/// A see-through sheet facing up, which is how a tileset lays a road or a splotch over its ground; one that fades with its tile
/// is a roof.
const GROUND_SHEET: u16 = 1 << 3 | 1 << 13 | recipe_class::HINT_BLENDED;
const FADES: u16 = 1 << 9;

/// The bit of a slot mask that keeps shadows off a part.
const NO_SHADOW_BIT: i32 = 1 << 8;
const SLOT_BITS: i32 = 0x00FF_FFFF;
/// The bit of a part that reflects its environment map, and the bit of that map on an unlit one.
const REFLECTS_BIT: i32 = 1 << 6;
const REFLECTED_BIT: i32 = 1 << 5;
const SILHOUETTE_LEVELS: i32 = 255;
const SILHOUETTE_SHIFT: i32 = 13;
/// Triangles, as the engine names them.
const TRIANGLES: u32 = 4;
/// The first feature that is a content pair's.
const CONTENT: i32 = 2;
/// How far a caster turns or goes before its shadow is baked again.
const CASTER_STEP: f32 = 1e-2;
/// The radius of a caster whose mesh has no bounds: across one tile.
const NO_BOUNDS_RADIUS: f32 = 7.1;
const SMALL_PROP: f32 = 2.5;

/// What C# says of a part it resolved.
pub mod facts {
    /// A texture's name on its record moved: the record is sent.
    pub const RENAMED: u32 = 1 << 0;
    /// Its class, wash or environment did: the record counts as written.
    pub const RESTATED: u32 = 1 << 1;
    /// It is not drawn, and only [`RENAMED`] is asked.
    pub const NOT_DRAWN: u32 = 1 << 2;
    /// It is settled, and here to be audited.
    pub const SETTLED: u32 = 1 << 3;
    /// It dissolves, of a class past the blended.
    pub const DISSOLVES: u32 = 1 << 4;
    /// Its model is an effect.
    pub const EFFECT: u32 = 1 << 5;
    /// It is ground a decal sheet lies on.
    pub const GROUND: u32 = 1 << 6;
    /// It names no diffuse texture.
    pub const BARE: u32 = 1 << 7;
    /// It stands for the tiles of a whole block, which no lightmap is baked for.
    pub const PROXY: u32 = 1 << 8;
    /// Its content pair may move vertices.
    pub const DEFORMS: u32 = 1 << 9;
    /// Were it a mover, it would be drawn into the motion vectors, and with its pair's own cut.
    pub const JOINS: u32 = 1 << 10;
    pub const CUTS: u32 = 1 << 11;
    /// Its content pair casts for it though it is blended and posed.
    pub const CASTS: u32 = 1 << 12;
    /// Its part is gone, and only its seat is still there: it casts nothing.
    pub const GONE: u32 = 1 << 13;
    /// It is leaves or blades low over the ground, which hold next to no snow.
    pub const PLANT: u32 = 1 << 14;
}

/// One part to stage in full. C# writes `why` as 0; back, it has a bit for every reason the record was written ([`why`]), if
/// anybody wants to know.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Todo {
    pub rank: i32,
    pub facts: u32,
    /// The shader feature it draws with, posed or not.
    pub feat: i32,
    /// How far its rig swings from where it rests.
    pub slack: f32,
    pub why: u32,
}

/// Bits of [`Todo::why`], as C# names them.
mod why {
    pub const MODEL: u32 = 1 << 0;
    pub const PREV: u32 = 1 << 1;
    pub const DISSOLVE: u32 = 1 << 2;
    pub const ALPHA: u32 = 1 << 3;
    pub const AMBIENT: u32 = 1 << 4;
    pub const DIFFUSE: u32 = 1 << 5;
    pub const EMISSIVE: u32 = 1 << 6;
    pub const SLOTS: u32 = 1 << 7;
    pub const FEAT: u32 = 1 << 8;
    pub const STALE: u32 = 1 << 9;
    pub const REVEAL: u32 = 1 << 10;
    pub const WET: u32 = 1 << 11;
    /// Its textures or the class they give it, of a settled part alone.
    pub const NAMES: u32 = 1 << 12;
}

/// Low bits of an entry of [`Pass::touched`]: the slot is above them.
pub mod touch {
    /// The box of still scenery moved.
    pub const STILL_BOX: i32 = 1 << 0;
    /// Whether it casts changed, and it does now.
    pub const FLIPPED: i32 = 1 << 1;
    pub const CASTS: i32 = 1 << 2;
    pub const SHIFT: i32 = 3;
}

/// The words of a record a sample shows.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glimpse {
    pub alpha: f32,
    pub ambient: [f32; 3],
    pub diffuse: f32,
    pub emissive: f32,
    pub slots: f32,
}

/// What a share wrote: how long its pieces of the pass's lists are, and counts.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wrote {
    pub dirty: i32,
    pub touched: i32,
    pub bounds: i32,
    pub stable: i32,
    pub dissolve: i32,
    /// Records written because the part moved, and for another reason.
    pub moved: i32,
    pub other: i32,
    /// Boxes that moved.
    pub boxes: i32,
    pub casts_on: i32,
    pub casts_off: i32,
    /// Lit records built anew, by receiver.
    pub tiles: i32,
    pub objects: i32,
    pub creatures: i32,
    /// Parts whose shadow began or ceased to fade with them.
    pub fades: i32,
    /// Settled parts whose audit wrote.
    pub misses: i32,
    /// The part whose record was written for no move, of the first there was, and its words before and after; 0 for `why` without.
    pub sample: i32,
    pub sample_why: u32,
    pub before: Glimpse,
    pub after: Glimpse,
}

/// The half of a record that a frame changes.
struct Frame {
    model: [f32; 16],
    dissolve: f32,
    alpha: f32,
    lit: bool,
    ambient: [f32; 3],
    diffuse: [f32; 3],
    emissive: [f32; 3],
    slots: f32,
    feat: [f32; 2],
}

/// The part one call is at.
#[derive(Clone, Copy)]
struct At {
    rank: usize,
    slot: usize,
    part: usize,
    recipe: usize,
    object: usize,
    lit: bool,
    posed: bool,
}

/// A share's piece of the pass's lists.
struct Out {
    dirty: *mut i32,
    touched: *mut i32,
    bounds: *mut i32,
    did: Wrote,
}

impl Out {
    /// # Safety
    /// A share marks a rank twice at most on each list, and its pieces have room for that.
    unsafe fn send(&mut self, slot: usize) {
        // SAFETY: as said.
        unsafe { self.dirty.add(self.did.dirty as usize).write(slot as i32) };
        self.did.dirty += 1;
    }
    /// # Safety
    /// As [`Self::send`].
    unsafe fn touch(&mut self, slot: usize, how: i32) {
        // SAFETY: as said.
        unsafe { self.touched.add(self.did.touched as usize).write((slot as i32) << touch::SHIFT | how) };
        self.did.touched += 1;
    }
    /// # Safety
    /// As [`Self::send`].
    unsafe fn bound(&mut self, slot: usize) {
        // SAFETY: as said.
        unsafe { self.bounds.add(self.did.bounds as usize).write(slot as i32) };
        self.did.bounds += 1;
    }
}

impl Stage {
    /// Writes the `n` parts at `p.todo[from..]`, in that order. `from` is the start of the share they were left by.
    ///
    /// # Safety
    /// As [`Stage::share`]: each part named is at a rank of that share, and once.
    pub unsafe fn write(&self, p: &Pass, from: i32, n: i32) -> Wrote {
        let (Ok(from), Ok(n)) = (usize::try_from(from), usize::try_from(n)) else { return Wrote::default() };
        if p.routed < 0 || from + n > p.routed as usize {
            return Wrote::default();
        }
        // SAFETY: a pass's lists have two entries for each rank, and a share those of its own ranks.
        let mut out = unsafe {
            Out { dirty: p.dirty.add(2 * from), touched: p.touched.add(2 * from), bounds: p.bounds.add(2 * from), did: Wrote::default() }
        };
        for k in from..from + n {
            // SAFETY: a part of this share.
            unsafe { self.write_one(p, &mut *p.todo.add(k), &mut out) };
        }
        out.did
    }

    /// The part `todo` names, or `None` when a table does not have what it names.
    ///
    /// # Safety
    /// As [`Self::write`].
    unsafe fn at(&self, p: &Pass, todo: &Todo) -> Option<At> {
        let rank = usize::try_from(todo.rank).ok().filter(|&r| r < p.routed as usize)?;
        // SAFETY: a rank of the pass.
        unsafe { self.at_slot(p, rank, p.slot.add(rank).read()) }
    }

    /// The part on `slot`, or `None` when a table does not have what it names.
    ///
    /// # Safety
    /// As [`Self::write`], but for `rank`, which is only passed on.
    unsafe fn at_slot(&self, p: &Pass, rank: usize, slot: i32) -> Option<At> {
        // SAFETY: what is compared with a table's length before it is used.
        unsafe {
            let slot = usize::try_from(slot).ok().filter(|&i| i < self.settled.len() && i < p.slots as usize)?;
            let part = usize::try_from((*self.seats.part.add(slot)).load(Relaxed)).ok().filter(|&r| r < self.scene.part_count)?;
            let recipe = usize::try_from((*self.seats.recipe.add(slot)).load(Relaxed)).ok().filter(|&r| r < self.seats.recipes as usize)?;
            let object = (self.scene.part_obj.add(part).read() & INDEX_MASK) as usize;
            if object >= self.scene.object_count || object >= p.objects as usize {
                return None;
            }
            Some(At { rank, slot, part, recipe, object, lit: p.lit.add(slot).read() != 0, posed: p.bone.add(slot).read() >= 0 })
        }
    }

    /// # Safety
    /// As [`Self::write`].
    unsafe fn write_one(&self, p: &Pass, todo: &mut Todo, out: &mut Out) {
        // SAFETY: `at` compared everything with its table; the slot's columns and the rank's lists are this worker's.
        unsafe {
            let Some(at) = self.at(p, todo) else { return };
            let c = &*p.columns;
            let has = |bit: u32| todo.facts & bit != 0;
            if has(facts::RENAMED) {
                out.send(at.slot);
            }
            if has(facts::NOT_DRAWN) {
                return;
            }
            let i = at.slot;
            let cls = p.cls.add(at.rank).read();
            let dissolves = if cls <= BLENDED { p.dissolves.add(at.rank).read() != 0 } else { has(facts::DISSOLVES) };
            out.did.dissolve += i32::from(dissolves);
            let bare = if cls == BLENDED && has(facts::BARE) { NO_SHADOW_BIT } else { 0 };
            let f = self.frame(p, c, at, todo.feat, dissolves, c.slots.add(at.slot).read() | bare);

            let gate = &*self.seats.gate.add(i);
            let enroll = gate.enroll.load(Relaxed);
            let enrolled = gate.rec_enroll.load(Relaxed) != enroll;
            let stale = gate.rec_gen.load(Relaxed) != p.epoch || enrolled;
            let r = &mut *p.record.add(i);
            let (was_wet, was_hidden) = (r.ext[2][1], r.ext[2][3]);
            if stale {
                self.write_stable(p, c, at, r, todo.facts, &mut out.did);
            }
            // hidden and not revealed: a word nobody wrote is 0, which has to mean explored
            let hidden = 1.0 - self.scene.part_reveal.add(at.part).read();
            let reveal = was_hidden != hidden;
            r.ext[2][3] = hidden;
            let mut wet = false;
            if at.lit {
                let want = self.wetness(p, (*p.params.add(i)).ext[2][1], at.object);
                wet = was_wet != want;
                r.ext[2][1] = want;
            }
            // the step of a mover is told before the record takes its new place: what is only sent again is no mover
            let went = move_levels(&r.model, &f.model);
            let (caster_moved, moved, teleported) = (went.caster_moved != 0, went.mover_moved != 0, went.teleported != 0);
            let roll = gate.rec_frame.load(Relaxed) != p.frame;
            let was_settled = has(facts::SETTLED);
            let reasons = if p.track != 0 || was_settled {
                differs(r, &f, moved)
                    | if stale { why::STALE } else { 0 }
                    | if reveal { why::REVEAL } else { 0 }
                    | if wet { why::WET } else { 0 }
            } else {
                0
            };
            let told = p.track != 0 && reasons != 0 && (roll || reasons & !why::PREV != 0);
            if told && reasons & (why::MODEL | why::STALE) == 0 && out.did.sample_why == 0 {
                (out.did.sample, out.did.sample_why) = (at.part as i32, reasons);
                (out.did.before, out.did.after) = (glimpse(r), f.glimpse());
            }
            todo.why = if told { reasons } else { 0 };
            let fades = caster_fades(cast_alpha(r.dissolve, r.alpha), cast_alpha(f.dissolve, f.alpha));
            let written = write_frame(r, &f, roll, stale || teleported, moved) | stale | reveal | wet | has(facts::RESTATED);
            if written {
                let still_box = self.write_box(p, c, at, &f.model, out);
                self.write_bounds(p, c, at, todo, &f.model, out);
                out.touch(i, if still_box { touch::STILL_BOX } else { 0 });
                out.send(i);
                stamp_caster(p, c, i, &f.model, caster_moved || enrolled || fades, moved);
                if moved {
                    c.moved_at.add(i).write(p.frame);
                    out.did.moved += 1;
                } else {
                    out.did.other += 1;
                }
            } else {
                out.did.stable += 1;
            }
            gate.rec_gen.store(p.epoch, Relaxed);
            gate.rec_frame.store(p.frame, Relaxed);
            gate.rec_enroll.store(enroll, Relaxed);

            self.write_cast(p, c, at, enroll, todo.facts, out);
            p.drawn_dissolving.add(at.rank).write(dissolves.into());
            let row = self.row(p, c, at, todo, cls, dissolves);
            p.row.add(at.rank).write(row);
            let word = word::of(&row);
            p.word.add(at.rank).write(word);
            p.verdict.add(at.rank).write(STAGED);
            let named = has(facts::RENAMED) || has(facts::RESTATED);
            if was_settled && (written || named) {
                out.did.misses += 1;
                todo.why = reasons | if named { why::NAMES } else { 0 } | MISS;
            }
            self.settle(p, at, todo, &row, word, written, enroll);
        }
    }

    /// What this frame asks of the record, which samples the `maps`.
    ///
    /// # Safety
    /// As [`Self::write`].
    unsafe fn frame(&self, p: &Pass, c: &Columns, at: At, feature: i32, dissolves: bool, maps: i32) -> Frame {
        let s = &self.scene;
        // SAFETY: a slot, part, recipe and object of the tables.
        unsafe {
            let (i, part, o) = (at.slot, at.part, at.object);
            let mut model = s.part_world.add(part).read();
            if p.any_bobs != 0 {
                self.rock(p, o, &mut model);
            }
            let tint = self.tint(p, o);
            let (through, fade) = (s.part_alpha.add(part).read(), s.part_fade.add(part).read());
            let own = self.object_alpha(p, o, tint[3], at.lit);
            let alpha = through * fade * own;
            let feat = c.feat.add(i).read();
            let bone = p.bone.add(i).read();
            let mut f = Frame {
                model,
                dissolve: dissolve_word(dissolves, fade, through * own),
                alpha,
                lit: at.lit,
                ambient: [0.0; 3],
                diffuse: [0.0; 3],
                emissive: [0.0; 3],
                slots: 0.0,
                feat: [feature as f32, if at.posed { bone as f32 } else { feat[1] }],
            };
            if at.lit {
                let r = &self.recipes;
                let word = |k: usize, of: *const [AtomicU32; 4]| f32::from_bits((&*of.add(at.recipe))[k].load(Relaxed));
                let lit = s.part_self_illum.add(part).read();
                let glow = if self.untinted(p, o, HIGHLIGHT_ILLUM) { [0.0; 3] } else { s.obj_emissive.add(o).read() };
                f.ambient = core::array::from_fn(|k| word(k, r.ambient) * tint[k]);
                f.diffuse = core::array::from_fn(|k| word(k, r.diffuse) * tint[k]);
                // a glass material may turn its mesh's own light down, never the glow of an object that is pointed at
                let strength = (*p.params.add(i)).ext[2][0];
                let own = if c.cls.add(i).read() == recipe_class::GLASS && strength >= 0.0 { strength } else { 1.0 };
                f.emissive = core::array::from_fn(|k| lit[k] * own + glow[k]);
                let mask = maps | (*p.params.add(i)).slot_flags;
                let shade = unseen_slot_mask(self.dim(o).amount, SILHOUETTE_LEVELS, SILHOUETTE_SHIFT);
                f.slots = ((mask | shade) & SLOT_BITS) as f32;
            } else if maps & REFLECTS_BIT != 0 && feature < CONTENT {
                f.slots = (maps & (REFLECTS_BIT | REFLECTED_BIT)) as f32;
            }
            f
        }
    }

    /// Takes a part of object `o` along with whom it rides, who may rock on the water. It may be raised itself besides, as a marker
    /// round somebody's feet is by the snow they stand in.
    ///
    /// # Safety
    /// An object of the scene.
    unsafe fn rock(&self, p: &Pass, o: usize, m: &mut [f32; 16]) {
        // SAFETY: as said, and one the pass has.
        unsafe {
            let root = self.root(o);
            if root.max(o) >= p.objects as usize {
                return;
            }
            if o != root && p.bobs.add(o).read() == RISES {
                m[14] += p.bob_up.add(o).read();
            }
            match p.bobs.add(root).read() {
                0 => (),
                RISES => m[14] += p.bob_up.add(root).read(),
                _ => {
                    let by = &*p.bob_by.add(root);
                    for row in m.chunks_exact_mut(4) {
                        let [x, y, z, w] = [row[0], row[1], row[2], row[3]];
                        for (k, to) in row.iter_mut().enumerate() {
                            *to = x * by[k] + y * by[4 + k] + z * by[8 + k] + w * by[12 + k];
                        }
                    }
                }
            }
        }
    }

    /// # Safety
    /// An object of the scene, here and in the next four.
    unsafe fn untinted(&self, p: &Pass, o: usize, of: u32) -> bool {
        // SAFETY: as said.
        p.outline_only != 0 && unsafe { self.scene.obj_seam.add(o).read() } & of != 0
    }

    /// The colour an object is drawn with: where only the outline of a highlight is wanted, not the highlight's.
    unsafe fn tint(&self, p: &Pass, o: usize) -> [f32; 4] {
        // SAFETY: as said.
        let t = unsafe { self.scene.obj_tint.add(o).read() };
        // SAFETY: as said.
        if unsafe { self.untinted(p, o, HIGHLIGHT_SHIFT) } { [1.0, 1.0, 1.0, t[3]] } else { t }
    }

    /// The silhouette an object is part of: that of whom it rides.
    unsafe fn dim(&self, o: usize) -> super::Unseen {
        // SAFETY: as said.
        unsafe { self.scene.obj_unseen.add(self.root(o)).read() }
    }

    /// The alpha an object draws with, from the game's.
    unsafe fn object_alpha(&self, p: &Pass, o: usize, alpha: f32, lit: bool) -> f32 {
        // SAFETY: as said.
        unsafe { self.scene.object_alpha(o, alpha, lit, p.unseen_opacity, p.unseen_glow != 0) }
    }

    /// The word of a record of object `o` that says how wet it is.
    unsafe fn wetness(&self, p: &Pass, base: f32, o: usize) -> f32 {
        // SAFETY: as said.
        if p.any_wet == 0 { base } else { wetted(base, unsafe { self.water(p, o) }) }
    }

    /// The half of the record that stays as it is for as long as the slot is this part's and nothing was thrown away.
    ///
    /// # Safety
    /// As [`Self::write`].
    unsafe fn write_stable(&self, p: &Pass, c: &Columns, at: At, r: &mut Record, said: u32, did: &mut Wrote) {
        let (effect, plant) = (said & facts::EFFECT != 0, said & facts::PLANT != 0);
        // SAFETY: as [`Self::frame`].
        unsafe {
            let i = at.slot;
            (r.cos, r.sin) = (c.cos.add(i).read(), c.sin.add(i).read());
            r.feat[2] = (*c.feat.add(i))[2];
            let dangly = self.flags(at.recipe) & DANGLY != 0;
            r.feat[3] = encode_feat_w(dangly, self.mesh(at.recipe).fmt.uv_sets());
            if !at.lit {
                return;
            }
            // tileset, object or creature: who receives contact shadows and snow, and how. An effect is no surface for either
            let tile = self.scene.obj_flags.add(at.object).read() & TILE != 0;
            let sheet = tile && self.flags(at.recipe) & (GROUND_SHEET | FADES) == GROUND_SHEET;
            let held = (*p.params.add(i)).slot_flags | if plant { SNOW_LESS_MAX << SNOW_LESS_SHIFT } else { 0 };
            r.feat[3] = feat_w_with_snow(r.feat[3], held, sheet);
            r.emissive[3] = if tile {
                did.tiles += 1;
                1.0
            } else if effect || self.creature(at.part) {
                did.creatures += 1;
                -1.0
            } else {
                did.objects += 1;
                0.0
            };
            let m = &*p.params.add(i);
            r.pbr = [m.specularity, m.roughness, m.metallicness];
            r.custom = m.custom;
            r.ext = m.ext;
            if c.cls.add(i).read() == recipe_class::GLASS {
                [r.ext[0], r.ext[1]] = glass::lanes(&m.glass, m.ext[0][1]);
                r.custom = glass::look(&m.look);
                // a posed mesh is not in its box
                if self.flags(at.recipe) & SKINNED == 0
                    && let Some(body) = glass::body(&m.look, &self.bounds(at.recipe))
                {
                    glass::stand(body, &mut r.custom, &mut r.ext[0]);
                }
            } else {
                r.ext[0][2] = glass::coat(m.ext[0][2], &m.look);
            }
            (r.ambient[3], r.diffuse[3]) = (m.displacement[0], m.displacement[1]);
        }
    }

    /// Is `part` a creature's, or on something one wears or holds?
    ///
    /// # Safety
    /// A part of the scene.
    unsafe fn creature(&self, part: usize) -> bool {
        let s = &self.scene;
        // SAFETY: an id the table calls valid names a row of it.
        unsafe {
            let mut id = s.part_obj.add(part).read();
            for _ in 0..HOPS {
                if !(*s.objects).valid(id) {
                    return false;
                }
                let o = (id & INDEX_MASK) as usize;
                if s.obj_flags.add(o).read() & FLAG_CREATURE != 0 {
                    return true;
                }
                id = s.obj_attach.add(o).read();
            }
            false
        }
    }

    /// # Safety
    /// A recipe of the table, here and in the next.
    unsafe fn flags(&self, recipe: usize) -> u16 {
        // SAFETY: as said.
        unsafe { (*self.recipes.flags.add(recipe)).load(Relaxed) }
    }

    /// The box of the recipe's mesh in its model, the low corner first.
    unsafe fn bounds(&self, recipe: usize) -> [f32; 6] {
        // SAFETY: as said.
        let b = unsafe { &*self.recipes.bounds.add(recipe) };
        core::array::from_fn(|k| f32::from_bits(b[k].load(Relaxed)))
    }

    /// What the arena says of the range the recipe draws: nobody's, which has no triangle, for none.
    unsafe fn mesh(&self, recipe: usize) -> Seen {
        // SAFETY: as said; the arena's head outlives the stage.
        let (range, arena) = unsafe { ((*self.recipes.range.add(recipe)).load(Relaxed), &*self.arena) };
        let Ok(id) = u32::try_from(range) else { return Seen::default() };
        loop {
            match arena.row(id as usize).read() {
                Some(v) if v.id == id => return v,
                Some(_) => return Seen::default(),
                None => core::hint::spin_loop(),
            }
        }
    }

    /// The slot's world box, and the same for the cull, which keeps its tags. Whether it was still scenery's and moved.
    ///
    /// # Safety
    /// As [`Self::write`].
    unsafe fn write_box(&self, p: &Pass, c: &Columns, at: At, m: &[f32; 16], out: &mut Out) -> bool {
        // SAFETY: as [`Self::frame`].
        unsafe {
            let [x0, y0, z0, x1, y1, z1] = self.bounds(at.recipe);
            let own = SceneBox { min_x: x0, min_y: y0, min_z: z0, max_x: x1, max_y: y1, max_z: z1 };
            let held = &mut *c.world_box.add(at.slot);
            let still = self.still(p, at);
            let to = world_box_transform_and_diff(&own, m, held, still);
            let mut still_moved = false;
            if to.changed != 0 {
                still_moved = to.static_moved != 0;
                *held = to.box_out;
                out.did.boxes += 1;
            }
            let b = &to.box_out;
            let cull = &mut *c.cull_box.add(at.slot);
            let want = if to.valid_model_box != 0 {
                [b.min_x, b.min_y, b.min_z, cull[3], b.max_x, b.max_y, b.max_z, cull[7]]
            } else {
                [1.0, 0.0, 0.0, cull[3], -1.0, 0.0, 0.0, cull[7]]
            };
            if *cull != want {
                *cull = want;
                out.bound(at.slot);
            }
            still_moved
        }
    }

    /// Is the part one of a tile or of a thing that stands still, and not afloat?
    ///
    /// # Safety
    /// As [`Self::write`].
    unsafe fn still(&self, p: &Pass, at: At) -> bool {
        // SAFETY: as [`Self::frame`].
        unsafe {
            self.scene.obj_flags.add(at.object).read() & (TILE | STATIC) != 0
                && !(p.any_bobs != 0 && {
                    let root = self.root(at.object);
                    root < p.objects as usize && p.bobs.add(root).read() != 0
                })
        }
    }

    /// The sphere the cull tests, and the one shadows are baked by.
    ///
    /// # Safety
    /// As [`Self::write`].
    unsafe fn write_bounds(&self, p: &Pass, c: &Columns, at: At, todo: &Todo, m: &[f32; 16], out: &mut Out) {
        // SAFETY: as [`Self::frame`].
        unsafe {
            let i = at.slot;
            let flags = self.flags(at.recipe);
            let row = |k: usize| sqrt(m[k] * m[k] + m[k + 1] * m[k + 1] + m[k + 2] * m[k + 2]);
            let scale = larger(row(0), larger(row(4), row(8)));
            let to = |v: [f32; 3]| [0, 1, 2].map(|k| v[0] * m[k] + v[1] * m[4 + k] + v[2] * m[8 + k] + m[12 + k]);
            let radius = c.radius.add(i).read();
            let exempt = at.posed || flags & DANGLY != 0 || todo.facts & facts::DEFORMS != 0 || !(radius > 0.0);
            let cull = &mut *c.cull_box.add(i);
            if exempt {
                p.sphere.add(i).write([0.0, 0.0, 0.0, NEVER_CULL]);
                *cull = [1.0, 0.0, 0.0, cull[3], -1.0, 0.0, 0.0, 0.0];
            } else {
                let [x, y, z] = to([c.centre_x.add(i).read(), c.centre_y.add(i).read(), c.centre_z.add(i).read()]);
                let r = radius * scale;
                p.sphere.add(i).write([x, y, z, r]);
                let tags = self.tags(p, at, r);
                let b = &*c.world_box.add(i);
                if cull[0] > cull[4] && filled(b) {
                    *cull = [b.min_x, b.min_y, b.min_z, cull[3], b.max_x, b.max_y, b.max_z, tags];
                } else {
                    cull[7] = tags;
                }
            }
            // that of a caster is where it is for the exempt too, and a skin's reaches as far as a pose may
            let [x, y, z] = to([c.box_x.add(i).read(), c.box_y.add(i).read(), c.box_z.add(i).read()]);
            let bare = c.box_radius.add(i).read() * scale;
            let mut r = bare;
            if flags & DANGLY != 0 && at.posed {
                r += todo.slack * scale;
            } else if flags & SKINNED != 0 {
                r = larger(r + 2.0, 3.0);
            }
            if !(r > 0.0) {
                r = NO_BOUNDS_RADIUS;
            }
            c.cast_slack.add(i).write(if bare > 0.0 { r - bare } else { 0.0 });
            c.cast_sphere.add(i).write([x, y, z, r]);
            out.bound(i);
        }
    }

    /// The tags of a cull box: a character's, the player's, or small clutter's.
    ///
    /// # Safety
    /// As [`Self::write`].
    unsafe fn tags(&self, p: &Pass, at: At, radius: f32) -> f32 {
        let s = &self.scene;
        // SAFETY: as [`Self::frame`].
        unsafe {
            let own = self.scene.character(at.part, p.levels.player);
            let small = own.is_none()
                && radius > 0.0
                && radius <= SMALL_PROP
                && s.obj_flags.add(at.object).read() & (TILE | FLAG_CREATURE | SKY) == 0
                && !((*s.obj_sphere.add(at.object))[3] > SMALL_PROP)
                && {
                    let root = s.obj_root.add(at.object).read();
                    !((*s.objects).valid(root) && (*s.obj_sphere.add((root & INDEX_MASK) as usize))[3] > SMALL_PROP)
                }
                && !self.creature(at.part);
            mesh_lod_box_flags(own.is_some(), own == Some(true), small) as f32
        }
    }

    /// Whether the part casts, by its record's tenant, its scene and what it looks like.
    ///
    /// # Safety
    /// As [`Self::write`].
    unsafe fn write_cast(&self, p: &Pass, c: &Columns, at: At, enroll: i32, facts: u32, out: &mut Out) {
        let i = at.slot;
        // SAFETY: as [`Self::frame`].
        unsafe {
            let (mut fading, mut faded) = (false, false);
            let casts = enroll != 0 && facts & facts::GONE == 0 && self.shown(at) && {
                fading = self.scene.part_fade.add(at.part).read() < 1.0;
                let cls = c.cls.add(i).read();
                let tint = (*self.scene.obj_tint.add(at.object))[3];
                let alpha = self.scene.part_alpha.add(at.part).read() * self.object_alpha(p, at.object, tint, at.lit);
                faded = alpha < 1.0 && cls <= CUTOUT;
                let tree = self.scene.part_lod_tree.add(at.part).read();
                let lod_hidden = tree != 0 && i32::from(tree) != i32::from(self.scene.obj_lod_shown.add(at.object).read()) + 1;
                // one that fades before the camera is still there, and so is its shadow: else that comes and goes as the camera turns
                // a decal lies on terrain that casts, and off a slope's by centimetres: it would shade what it lies on
                !(tint <= 0.0 || alpha <= 0.0 || lod_hidden || c.decal.add(i).read() != 0)
                    && (cls <= CUTOUT || cls == BLENDED && (!at.posed || facts & facts::CASTS != 0))
            };
            let casts_was = c.cast_ok.add(i).read() != 0;
            if fading != (c.fading.add(i).read() != 0) || faded != (c.cast_faded.add(i).read() != 0) || casts != casts_was {
                c.cast_key.add(i).write(0);
            }
            c.fading.add(i).write(fading.into());
            if faded != (c.cast_faded.add(i).read() != 0) {
                c.cast_faded.add(i).write(faded.into());
                out.did.fades += 1;
            }
            if casts != casts_was {
                c.cast_ok.add(i).write(casts.into());
                *(if casts { &mut out.did.casts_on } else { &mut out.did.casts_off }) += 1;
                out.touch(i, touch::FLIPPED | if casts { touch::CASTS } else { 0 });
            }
        }
    }

    /// Is the part there to be seen in a scene of the world, by what casts a shadow?
    ///
    /// # Safety
    /// As [`Self::write`].
    unsafe fn shown(&self, at: At) -> bool {
        let s = &self.scene;
        // SAFETY: as [`Self::frame`]; a scene the table calls valid is a row of it.
        unsafe {
            let id = s.obj_scene.add(at.object).read();
            (*s.objects).valid(s.part_obj.add(at.part).read())
                && (*s.scenes).valid(id)
                && s.scene_is_world.add((id & INDEX_MASK) as usize).read() != 0
                && s.obj_flags.add(at.object).read() & (NO_SHADOW | SKY) == 0
                && s.obj_visible.add(at.object).read() != 0
                && s.part_enabled.add(at.part).read() != 0
                && s.part_merged.add(at.part).read() == 0
        }
    }

    /// What the cut into batches needs of the draw.
    ///
    /// # Safety
    /// As [`Self::write`].
    unsafe fn row(&self, p: &Pass, c: &Columns, at: At, todo: &Todo, cls: u8, dissolves: bool) -> Row {
        let has = |bit: u32| todo.facts & bit != 0;
        // SAFETY: as [`Self::frame`].
        unsafe {
            let i = at.slot;
            let feat = (*c.feat.add(i))[0] as i32;
            let (src, dst, wash, decal) = (c.src.add(i).read(), c.dst.add(i).read(), c.wash.add(i).read(), c.decal.add(i).read());
            let blends = cls != OPAQUE && cls != CUTOUT;
            let whole = has(facts::GROUND) || (*p.authored.add(at.object)).load(Relaxed) != 0;
            // the light of still geometry is baked: a mover would keep that of where it stood, and a copy of what bends its shape
            let still = self.scene.obj_flags.add(at.object).read() & (STATIC | SKY) == STATIC;
            let bakeable = at.lit && still && !has(facts::PROXY) && self.flags(at.recipe) & (DANGLY | SKINNED | MORPHS) == 0;
            let mesh = self.mesh(at.recipe);
            let range = (*self.recipes.range.add(at.recipe)).load(Relaxed);
            let dangly = !at.posed && c.dangly_at.add(i).read() == p.frame && p.dangly_frame == p.frame;
            let went = c.moved_at.add(i).read() == p.frame;
            let moved = if at.posed {
                went || self.pose_moved(p, p.bone.add(i).read())
            } else {
                dangly || went && c.moves.add(i).read() != 0
            };
            let mut row = Row {
                slot: i as i32,
                entry: c.entry.add(i).read(),
                index_count: c.index_count.add(i).read(),
                base_vertex: c.base_vertex.add(i).read(),
                vao: mesh.fmt as i32,
                item: at.part as i32,
                tid: c.tid.add(i).read(),
                slots: c.slots.add(i).read(),
                feat,
                blend: i32::from(wash) << 16 | if blends { i32::from(src) << 8 | i32::from(dst) } else { 0 },
                level: if whole { 0 } else { self.level(p, i, at.part) },
                range: if range >= 0 { range } else { -1 },
                index_at: c.index_at.add(i).read(),
                mode: TRIANGLES,
                cls,
                src,
                dst,
                wash,
                lit: at.lit.into(),
                dissolves: dissolves.into(),
                no_cull: c.no_cull.add(i).read(),
                has_gob: (self.scene.obj_flags.add(at.object).read() & TILE == 0).into(),
                moved: moved.into(),
                posed: at.posed.into(),
                dangly: dangly.into(),
                decal: (cls == BLENDED && decal != 0).into(),
                precomputed: 1,
                base_only: whole.into(),
                bakeable: bakeable.into(),
                joins: (moved && has(facts::JOINS)).into(),
                cuts: (moved && has(facts::JOINS) && has(facts::CUTS)).into(),
                // the words of glass are its own, and say nothing of a kind
                kind: if at.lit && c.cls.add(i).read() != recipe_class::GLASS { kind::of(&(*p.params.add(i)).ext[1]) } else { 0 },
                ..Row::default()
            };
            if range >= 0 && !whole {
                // a level that draws a share of its cards is for a stage that pays them back in opacity
                let leaves = cls == BLENDED && at.lit && feat < CONTENT && p.leaves != 0;
                let level = |k: usize| match mesh.gain[k] {
                    1.. if !leaves => (0, 0, 0),
                    gain => (mesh.first[k + 1] as isize * 2, mesh.count[k + 1], gain),
                };
                (row.index_at1, row.index_count1, row.gain1) = level(0);
                (row.index_at2, row.index_count2, row.gain2) = level(1);
            }
            row
        }
    }

    /// Is the pose at `bone` another one than the last frame's?
    ///
    /// # Safety
    /// As [`Self::write`].
    unsafe fn pose_moved(&self, p: &Pass, bone: i32) -> bool {
        let slot = bone / 64;
        // SAFETY: a slot both halves of the pair have.
        bone >= 0 && slot < p.poses && unsafe { *p.pose_now.add(slot as usize) != *p.pose_before.add(slot as usize) }
    }

    /// Keeps the row of a part whose stage rewrote nothing, for as long as nothing it was asked with moves. A mover, a posed or
    /// dangly part and one that is dimmed stay out, so that a settled row always follows a frame whose previous matrix rolled. So does
    /// one afloat: nobody marks it when the water lets go.
    ///
    /// # Safety
    /// As [`Self::write`].
    #[expect(clippy::too_many_arguments, reason = "what the stage of the part came to")]
    unsafe fn settle(&self, p: &Pass, at: At, todo: &Todo, row: &Row, word: u64, written: bool, enroll: i32) {
        // SAFETY: as [`Self::frame`].
        unsafe {
            let s = &mut *self.settled[at.slot].get();
            let changes = written || row.moved | row.posed | row.dangly != 0 || self.dimmed(at.object) || self.afloat(p, at.object);
            // the fold may have written the record first in this frame, and left it a step to forget in the next
            let rests = || (*p.record.add(at.slot)).prev == (*p.record.add(at.slot)).model;
            if changes || p.textures.add(at.slot).read() != p.texture_serial || !rests() {
                s.valid = 0;
                return;
            }
            *s = Settled {
                part_clock: p.part_clock,
                object_clock: p.object_clock,
                epoch: p.epoch,
                enroll,
                part: row.item,
                composed: p.composed.add(at.object).read(),
                level_epoch: p.level_epoch,
                valid: 1,
                cls: row.cls,
                dissolves: row.dissolves,
                ground: (todo.facts & facts::GROUND != 0).into(),
                word,
                row: super::RowCell(*row),
            };
        }
    }
}

/// Bit of [`Todo::why`]: a settled part's audit wrote.
pub const MISS: u32 = 1 << 31;

impl Frame {
    fn glimpse(&self) -> Glimpse {
        Glimpse { alpha: self.alpha, ambient: self.ambient, diffuse: self.diffuse[0], emissive: self.emissive[0], slots: self.slots }
    }
}

fn glimpse(r: &Record) -> Glimpse {
    let [x, y, z, _] = r.ambient;
    Glimpse { alpha: r.alpha, ambient: [x, y, z], diffuse: r.diffuse[0], emissive: r.emissive[0], slots: r.slots }
}

/// Which words of `r` are not what `f` asks.
fn differs(r: &Record, f: &Frame, moved: bool) -> u32 {
    let three = |a: &[f32; 4], b: &[f32; 3]| a[..3] != b[..];
    let mut m = if moved { why::MODEL } else { 0 };
    let mut say = |yes: bool, bit: u32| m |= if yes { bit } else { 0 };
    say(!moved && r.prev != r.model, why::PREV);
    say(r.dissolve != f.dissolve, why::DISSOLVE);
    say(r.alpha != f.alpha, why::ALPHA);
    if f.lit {
        say(three(&r.ambient, &f.ambient), why::AMBIENT);
        say(three(&r.diffuse, &f.diffuse), why::DIFFUSE);
        say(three(&r.emissive, &f.emissive), why::EMISSIVE);
    }
    say(r.slots != f.slots, why::SLOTS);
    say(r.feat[..2] != f.feat[..], why::FEAT);
    m
}

/// Writes the words of `f` that `r` does not have, and says whether there were any. `roll` for the first time in a frame: the last
/// place is then the last frame's. `fresh` for one that has no past.
fn write_frame(r: &mut Record, f: &Frame, roll: bool, fresh: bool, moved: bool) -> bool {
    let mut m = false;
    if moved {
        if roll {
            r.prev = r.model;
        }
        r.model = f.model;
        m = true;
    } else if roll && r.prev != r.model {
        r.prev = r.model;
        m = true;
    }
    if fresh {
        r.prev = f.model;
    }
    let mut put = |to: &mut f32, v: f32| {
        if *to != v {
            *to = v;
            m = true;
        }
    };
    put(&mut r.dissolve, f.dissolve);
    put(&mut r.alpha, f.alpha);
    if f.lit {
        for k in 0..3 {
            put(&mut r.ambient[k], f.ambient[k]);
            put(&mut r.diffuse[k], f.diffuse[k]);
            put(&mut r.emissive[k], f.emissive[k]);
        }
    }
    put(&mut r.slots, f.slots);
    put(&mut r.feat[0], f.feat[0]);
    put(&mut r.feat[1], f.feat[1]);
    m
}

/// Does a caster get another alpha, which its shadow is as thick as? It is of those that move for as long as it fades: the maps of those
/// that stand are baked when it begins and when it ended, and not for every step of it. One of no alpha casts nothing.
pub(in crate::alloy::db) fn caster_fades(was: f32, now: f32) -> bool {
    was > 0.0 && was != now
}

/// The word of a record that says whether the keyhole cuts the part: 1 where it does, else 0. While the part fades before the camera
/// it holds half its `own` alpha too, past the 1 or below the 0, for its shadow does not fade with it. What asks for the keyhole alone
/// takes any word up to 0 for no and one that is 1 as an integer for yes, and so need not know: an alpha of 2 or more, or below 0, which
/// a model or a script may give, is held to what leaves it so.
fn dissolve_word(dissolves: bool, fade: f32, own: f32) -> f32 {
    let own = own.clamp(0.0, 1.99);
    match (dissolves, fade < 1.0) {
        (true, true) => 1.0 + own * 0.5,
        (true, false) => 1.0,
        (false, true) => 0.0 - own * 0.5,
        (false, false) => 0.0,
    }
}

/// The alpha a record's shadow is as thick as, from its dissolve word and the alpha it draws with (`CxCastAlpha` in
/// `cx_castalpha.glsl`).
fn cast_alpha(word: f32, alpha: f32) -> f32 {
    if word < 0.0 {
        word * -2.0
    } else if word > 1.0 {
        (word - 1.0) * 2.0
    } else {
        alpha
    }
}

/// Notes where slot `i` stands for the shadow bake, when it is somebody new there, went a step, fades, or has crept as far as a step
/// since it was noted last.
///
/// # Safety
/// A slot of `c`, which is the caller's.
unsafe fn stamp_caster(p: &Pass, c: &Columns, i: usize, now: &[f32; 16], went: bool, moved: bool) {
    // SAFETY: as said.
    unsafe {
        let at = &mut *c.cast_model.add(i);
        if went || moved && at.iter().zip(now).any(|(a, b)| !((a - b).abs() <= CASTER_STEP)) {
            *at = *now;
            c.cast_moved_at.add(i).write(p.frame);
        }
    }
}

/// The larger, and what is no number before one that is.
fn larger(a: f32, b: f32) -> f32 {
    if a > b || a.is_nan() { a } else { b }
}

/// Has the box bounds? One nobody filled is all zeros; a flat one has.
fn filled(b: &SceneBox) -> bool {
    b.max_x >= b.min_x
        && b.max_y >= b.min_y
        && b.max_z >= b.min_z
        && [b.min_x, b.min_y, b.min_z, b.max_x, b.max_y, b.max_z] != [0.0; 6]
}

pub mod fold;

#[cfg(test)]
mod tests;
