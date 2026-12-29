//! What the walk reads of the scene: parts, objects, their models and what drives them, each where it lies.

use super::vec3::{V3, add, dot, least, len, most, sub};
use super::{Ask, Maths, Quat, Sim, flag, mode};
use crate::alloy::db::db_table::INDEX_MASK;
use crate::alloy::db::emitter_models::{Facts, Models, Node, ch};
use crate::alloy::db::emitters::{Block, Emitters};
use crate::alloy::db::record_table::RecordTable;
use crate::alloy::scene::types::EMIT_EFFECT_RADIUS;
use crate::graphics::tex_slots::shared::{Cell, Shared};
use crate::graphics::tex_slots::slot_of;
use crate::graphics::tex_table::{STATE_FAILED, STATE_LOADING};

/// Rows as `System.Numerics` has them: the axes, then the place.
type Mat = [f32; 16];

/// `PartKind.Reference` and `ObjFlag.Creature`.
const REFERENCE: u8 = 7;
const CREATURE: u16 = 1;

/// The scene database as the walk reads it: columns of [`World::part_count`] and [`World::object_count`] rows, the tables behind them, who is an
/// emitter, what the models say, and the textures. Whoever makes one says that all of it lies there for as long as it is used, that the
/// thread that calls is the only one that writes it, but for the places a stage worker composes, and that a null `textures` is nobody's.
#[derive(Clone, Copy)]
pub struct World {
    pub parts: *const RecordTable,
    pub objects: *const RecordTable,
    pub scenes: *const RecordTable,
    pub emitters: *const Emitters,
    pub models: *mut Models,
    pub textures: *const Shared,
    pub part_count: usize,
    pub object_count: usize,
    pub part_obj: *const u32,
    pub part_model: *const u32,
    pub part_node: *const i32,
    pub part_parent: *const i32,
    pub part_kind: *const u8,
    pub part_ref_obj: *const u32,
    /// The one column that is written: whether the part is to go off.
    pub part_detonate: *mut u8,
    pub part_scale: *const f32,
    pub part_world: *const Mat,
    pub part_fade: *const f32,
    pub part_reveal: *const f32,
    pub obj_scene: *const u32,
    pub obj_model: *const u32,
    pub obj_visible: *const u8,
    pub obj_flags: *const u16,
    pub obj_world: *const Mat,
    /// `x`, `y`, `z`, `w`.
    pub obj_rot: *const [f32; 4],
    /// A centre and a radius.
    pub obj_sphere: *const [f32; 4],
    pub obj_part_first: *const i32,
    pub obj_part_count: *const i32,
    pub obj_attach_part: *const i32,
    pub obj_run_root: *const u32,
    pub kid_parent: *const u32,
    /// How often each object was composed.
    pub composed: *const i32,
}

/// Row `i` of a column that has `n`, or nothing.
#[inline(always)]
fn row<T: Copy + Default>(col: *const T, i: usize, n: usize) -> T {
    if i < n {
        // SAFETY: a column of a `World` has its rows.
        unsafe { col.add(i).read() }
    } else {
        T::default()
    }
}

#[inline]
pub(super) fn index(id: u32) -> usize {
    (id & INDEX_MASK) as usize
}

macro_rules! columns {
    ($count:ident: $($name:ident: $t:ty),*) => { $(
        #[inline]
        pub(super) fn $name(&self, i: usize) -> $t { row(self.$name, i, self.$count) }
    )* };
}

impl World {
    columns!(part_count: part_obj: u32, part_model: u32, part_node: i32, part_parent: i32, part_kind: u8, part_ref_obj: u32, part_scale: f32, part_fade: f32, part_reveal: f32);
    columns!(object_count: obj_scene: u32, obj_model: u32, obj_visible: u8, obj_flags: u16, obj_rot: [f32; 4], obj_sphere: [f32; 4], obj_part_first: i32, obj_part_count: i32, obj_attach_part: i32, obj_run_root: u32, kid_parent: u32, composed: i32);

    // SAFETY, all of these: whoever made the `World` says that it lies there and that nobody changes it now.
    #[inline]
    pub(super) fn parts(&self) -> &RecordTable {
        unsafe { &*self.parts }
    }
    #[inline]
    pub(super) fn objects(&self) -> &RecordTable {
        unsafe { &*self.objects }
    }
    #[inline]
    pub(super) fn scenes(&self) -> &RecordTable {
        unsafe { &*self.scenes }
    }
    #[inline]
    pub(super) fn emitters(&self) -> &Emitters {
        unsafe { &*self.emitters }
    }
    #[inline]
    pub(super) fn models(&self) -> &Models {
        unsafe { &*self.models }
    }
    /// The rows of `ids` stay. Nothing that was read of the models may be held meanwhile.
    pub(super) fn pin_models(&self, ids: &mut alloc::vec::Vec<u32>) {
        for id in ids.drain(..) {
            // SAFETY: as above.
            unsafe { (*self.models).pin(id) };
        }
    }

    #[inline]
    pub(super) fn lives(&self, obj: u32) -> bool {
        self.objects().valid(obj)
    }

    /// The generation the part of a row has now.
    #[inline]
    pub(super) fn part_gen(&self, part: usize) -> u32 {
        self.parts().gen_word(part) & 0xfff
    }

    #[inline]
    pub(super) fn part_place(&self, part: usize) -> V3 {
        place(self.part_world, part, self.part_count)
    }

    #[inline]
    pub(super) fn obj_place(&self, o: usize) -> V3 {
        place(self.obj_world, o, self.object_count)
    }

    #[inline]
    pub(super) fn asked(&self, part: usize) -> bool {
        row(self.part_detonate, part, self.part_count) != 0
    }

    pub(super) fn ask_again(&self, part: usize, on: bool) {
        if part < self.part_count {
            // SAFETY: a column of a `World` has its rows, and this one is the caller's to write.
            unsafe { self.part_detonate.add(part).write(u8::from(on)) };
        }
    }

    /// An emitter pauses while its tile or its placeable fades with a roof or lies in the fog of war.
    #[inline]
    pub(super) fn faded(&self, part: usize) -> bool {
        self.part_fade(part) < 1.0 || self.part_reveal(part) < 1.0
    }

    /// The scale that placed the emitters of an object, its wearer's included.
    #[inline]
    pub(super) fn placed_scale<M: Maths>(&self, o: usize) -> f32 {
        // SAFETY: a column of a `World` has its rows.
        let x = if o < self.object_count { unsafe { self.obj_world.add(o).cast::<V3>().read() } } else { [0.0; 3] };
        let s = len::<M>(x);
        if s > 0.0 { s } else { 1.0 }
    }

    /// [`grown`] on object `o`.
    #[inline]
    pub(super) fn growth<M: Maths>(&self, o: usize) -> f32 {
        grown(self.placed_scale::<M>(o))
    }

    fn textures(&self) -> Option<&Shared> {
        // SAFETY: null, or there as long as the process.
        unsafe { self.textures.as_ref() }
    }
    /// The name texture `id` is drawn with, 0 while it is not there.
    pub(super) fn drawable(&self, id: u32) -> u32 {
        self.textures().filter(|t| t.names(id)).map_or(0, |t| t.name[slot_of(id)].get())
    }
    pub(super) fn tex_loading(&self, id: u32) -> bool {
        self.textures().is_some_and(|t| t.names(id) && t.state[slot_of(id)].get() == STATE_LOADING)
    }
    pub(super) fn tex_failed(&self, id: u32) -> bool {
        self.textures().is_some_and(|t| t.names(id) && t.state[slot_of(id)].get() == STATE_FAILED)
    }

    /// The object an emitter aims at, the first of those its references hold that lives, or 0; and whether it has a reference at all.
    pub(super) fn target(&self, part: usize, o: usize) -> (u32, bool) {
        let end = self.obj_part_first(o).saturating_add(self.obj_part_count(o)).clamp(0, self.part_count as i32) as usize;
        let mut refers = false;
        for c in part + 1..end {
            let above = self.part_parent(c);
            if above < part as i32 {
                break;
            }
            if above == part as i32 && self.part_kind(c) == REFERENCE {
                refers = true;
                let t = self.part_ref_obj(c);
                if self.lives(t) {
                    return (t, true);
                }
            }
        }
        (0, refers)
    }

    /// Whether a creature, or what one wears or holds, has this object.
    pub(super) fn on_creature(&self, obj: u32) -> bool {
        let creature = |id: u32| self.lives(id) && self.obj_flags(index(id)) & CREATURE != 0;
        self.lives(obj) && (creature(obj) || creature(self.obj_run_root(index(obj))) || creature(self.kid_parent(index(obj))))
    }

    /// What there is to know of an emitter but for where it is and how far it reaches.
    #[inline]
    pub(super) fn glance(&self, part: usize, obj: u32) -> Option<Pre<'_>> {
        let (model, node_no) = (self.part_model(part), self.part_node(part));
        let node = self.models().emitter(model, node_no)?;
        if !self.lives(obj) {
            return None;
        }
        Some(Pre { part, obj, model, node_no, node, block: self.emitters().block_of(part), ..Pre::NONE })
    }
}

/// How much further than its model says an emitter reaches on an object of `scale`: sprites and speeds grow with it, wind and chunks do not
/// shrink.
#[inline]
pub(super) fn grown(scale: f32) -> f32 {
    most(1.0, scale)
}

#[inline]
fn place(col: *const Mat, i: usize, n: usize) -> V3 {
    if i < n {
        // SAFETY: a column of a `World` has its rows, and the place is the fourth of four rows of four.
        unsafe { col.add(i).cast::<f32>().add(12).cast::<V3>().read() }
    } else {
        [0.0; 3]
    }
}

/// An emitter that was looked at: enough to say whether it is in view.
#[derive(Clone, Copy)]
pub(super) struct Pre<'a> {
    pub part: usize,
    pub obj: u32,
    pub model: u32,
    pub node_no: i32,
    pub node: &'a Node,
    /// What an animation drives of it.
    pub block: Option<&'a Block>,
    pub pos: V3,
    pub radius: f32,
    /// What it aims at, 0 for nothing, and whether it has a reference that could hold something.
    pub target: u32,
    pub refers: bool,
    pub effect: bool,
    /// The scale that placed it: see [`World::placed_scale`].
    pub scale: f32,
    pub rate: f32,
    pub detonate: bool,
}

static NO_NODE: Node = Node {
    node: 0, flags: 0, mode: 0, kind: 0, order: 0, chunk: 0, looped: 0, trail: 0, pictured: 0, mist: 0, pad: [0; 3], cone_cap: 0.0, blast_radius: 0.0, blast_length: 0.0,
    size_mid: 0.0, size_mid_y: 0.0, reach: 0.0, color_start: [0.0; 3], rest: [0.0; ch::COUNT],
};

impl Pre<'_> {
    const NONE: Self = Self {
        part: 0, obj: 0, model: 0, node_no: 0, node: &NO_NODE, block: None, pos: [0.0; 3], radius: 0.0, target: 0, refers: false, effect: false, scale: 1.0, rate: 0.0, detonate: false,
    };

    #[inline]
    pub fn now(&self, c: usize) -> f32 {
        now(self.node, self.block, c)
    }

    pub fn has(&self, bit: i32) -> bool {
        self.node.flags & bit != 0
    }

    pub fn color_start(&self) -> V3 {
        match self.block {
            Some(b) => {
                let [x, y, z, _] = b[ch::COLOR_START];
                [x, y, z]
            }
            None => self.node.color_start,
        }
    }

    /// Whether what it aims at matters: only then its references are looked for.
    pub fn aims(&self) -> bool {
        self.has(flag::P2P) || self.node.mode == mode::LIGHTNING
    }
}

/// Number `c` of an emitter: what an animation makes of it, or what the model says.
#[inline]
pub(super) fn now(node: &Node, block: Option<&Block>, c: usize) -> f32 {
    match block {
        Some(b) => b[c][0],
        None => node.rest[c],
    }
}

/// The turn of a part's place in the world, by .NET's own way from a matrix; none when an axis has no length.
fn rotation<M: Maths>(m: &Mat) -> Quat {
    let [x, y, z] = [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]];
    let l = [x, y, z].map(len::<M>);
    if l.iter().any(|&l| l <= 0.0) {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let ([m11, m12, m13], [m21, m22, m23], [m31, m32, m33]) = (x.map(|v| v / l[0]), y.map(|v| v / l[1]), z.map(|v| v / l[2]));
    let trace = m11 + m22 + m33;
    if trace > 0.0 {
        let s = M::sqrt(trace + 1.0);
        let k = 0.5 / s;
        [s * 0.5, (m23 - m32) * k, (m31 - m13) * k, (m12 - m21) * k]
    } else if m11 >= m22 && m11 >= m33 {
        let s = M::sqrt(1.0 + m11 - m22 - m33);
        let k = 0.5 / s;
        [(m23 - m32) * k, 0.5 * s, (m12 + m21) * k, (m13 + m31) * k]
    } else if m22 > m33 {
        let s = M::sqrt(1.0 + m22 - m11 - m33);
        let k = 0.5 / s;
        [(m31 - m13) * k, (m21 + m12) * k, 0.5 * s, (m32 + m23) * k]
    } else {
        let s = M::sqrt(1.0 + m33 - m11 - m22);
        let k = 0.5 / s;
        [(m12 - m21) * k, (m31 + m13) * k, (m32 + m23) * k, 0.5 * s]
    }
}

/// The colour a blast stirs up, and how much it glows: that of a lamp of its model, its own, or that of another emitter of it.
fn blast_tint(f: &Facts, own: V3) -> (V3, f32) {
    let (high, low) = (most(own[0], most(own[1], own[2])), least(own[0], least(own[1], own[2])));
    if f.has_lamp != 0 {
        (f.lamp, 1.0)
    } else if high > 0.12 && high - low > 0.08 {
        (own, 1.0)
    } else if f.has_kin != 0 {
        (f.kin, 0.9)
    } else {
        ([0.0; 3], 0.25)
    }
}

impl Sim {
    /// The slot of the part a row has now.
    #[inline]
    pub(super) fn slot_at(&self, w: &World, part: usize) -> Option<usize> {
        let s = (*self.pool.slot_of_part.get(part)? as usize).checked_sub(1)?;
        let slot = self.slots.get(s)?;
        (slot.part == part as i32 && slot.part_gen == w.part_gen(part)).then_some(s)
    }

    /// Emitter `part` at `pos`: what it aims at, how far it reaches there and what it is about to do.
    pub(super) fn look<'w, M: Maths>(&self, w: &'w World, part: usize, obj: u32, pos: V3, wind: f32) -> Option<Pre<'w>> {
        let mut p = w.glance(part, obj)?;
        p.pos = pos;
        p.effect = w.models().facts(w.obj_model(index(obj))).is_some_and(|f| f.effect != 0);
        if p.aims() {
            (p.target, p.refers) = w.target(part, index(obj));
        }
        p.scale = w.placed_scale::<M>(index(obj));
        p.radius = self.reach::<M>(w, &p, if p.has(flag::WIND) { wind } else { 0.0 });
        p.rate = p.now(ch::BIRTH_RATE);
        p.detonate = p.now(ch::DETONATE) != 0.0 || w.asked(part);
        Some(p)
    }

    fn reach<M: Maths>(&self, w: &World, p: &Pre, wind: f32) -> f32 {
        if p.effect {
            return EMIT_EFFECT_RADIUS;
        }
        if p.target != 0 {
            return len::<M>(sub(p.pos, w.obj_place(index(p.target))));
        }
        let flown = match p.block {
            Some(_) => p.node.reaches(|c| p.now(c), wind),
            None if wind > 0.0 => p.node.reach + wind * most(p.node.rest[ch::LIFE_EXP], 0.0),
            None => p.node.reach,
        };
        let thrown = if p.node.chunk != 0 { self.thrown_reach::<M>(w, p.part, p.pos) } else { 0.0 };
        most(flown * grown(p.scale), thrown)
    }

    /// How far the furthest object that `part` threw reaches from `pos`.
    fn thrown_reach<M: Maths>(&self, w: &World, part: usize, pos: V3) -> f32 {
        let Some(slot) = self.slot_at(w, part).map(|s| &self.slots[s]) else { return 0.0 };
        if slot.chunk == 0 {
            return 0.0;
        }
        let block = self.index.get(slot.base as usize..(slot.base + slot.live) as usize).unwrap_or(&[]);
        block.iter().filter_map(|&r| self.chunk_obj.get((r as usize).wrapping_sub(1))).filter(|&&id| w.lives(id)).fold(0.0, |far, &id| {
            let [x, y, z, r] = w.obj_sphere(index(id));
            most(far, len::<M>(sub(pos, [x, y, z])) + r)
        })
    }

    /// What emitter `p` is stepped by, as `EmitterDef`, the block of its channels and its part have it. `whole` also says what the step of
    /// one of its kind never reads.
    pub(super) fn fill<M: Maths>(&self, w: &World, p: &Pre, whole: bool) -> Ask {
        let (n, o, part) = (p.node, index(p.obj), p.part);
        let at = |c: usize| p.now(c);
        let when = |says: bool, c: usize| if whole || says { at(c) } else { 0.0 };
        let (bolt, aimed, curved, bounces) = (n.mode == mode::LIGHTNING, p.has(flag::P2P), p.has(flag::P2P_BEZIER), p.has(flag::BOUNCE));
        let scale = w.part_scale(part);
        // SAFETY: a column of a `World` has its rows, and an emitter that was looked at has a part.
        let world = |col: *const Mat, i: usize| unsafe { col.add(i).read() };
        let place = world(w.part_world, part);
        let (target_pos, target_rot) = if p.target != 0 {
            (w.obj_place(index(p.target)), rotation::<M>(&world(w.obj_world, index(p.target))))
        } else {
            Default::default()
        };
        let [x, y, z, s] = w.obj_rot(o);
        Ask {
            part: part as i32,
            obj: p.obj,
            scene: w.obj_scene(o),
            part_gen: w.part_gen(part),
            owner_gen: p.obj >> 20,
            model: w.models().facts(p.model).map_or(0, |f| f.hash),
            flags: n.flags,
            mode: n.mode,
            kind: n.kind,
            order: n.order as i16,
            chunk: n.chunk,
            looped: n.looped,
            trail: n.trail,
            has_owner: 1,
            has_target: u8::from(p.target != 0),
            faded: u8::from(w.faded(part)),
            detonate: u8::from(p.detonate),
            cone_cap: n.cone_cap,
            wind_strength: n.blast_radius,
            wind_length: n.blast_length,
            birth_rate: p.rate,
            life: at(ch::LIFE_EXP),
            velocity: at(ch::VELOCITY),
            rand_vel: at(ch::RAND_VEL),
            spread: at(ch::SPREAD),
            spin: at(ch::PARTICLE_ROT),
            gravity: at(ch::MASS),
            bounce: when(bounces, ch::BOUNCE_CO),
            combine_time: when(aimed && curved, ch::COMBINE_TIME),
            drag: when(aimed && !curved, ch::DRAG),
            pull: when(aimed && !curved, ch::GRAV),
            bezier2: when(aimed && curved, ch::P2P_BEZIER2),
            bezier3: when(aimed && curved, ch::P2P_BEZIER3),
            dead_space: when(aimed && !curved, ch::THRESHOLD),
            spawn_x: at(ch::X_SIZE),
            spawn_y: at(ch::Y_SIZE),
            blur_length: when(n.kind == 6, ch::BLUR_LENGTH),
            bolt_delay: when(bolt, ch::LIGHTNING_DELAY),
            bolt_radius: when(bolt, ch::LIGHTNING_RADIUS),
            zig_zag: when(bolt, ch::LIGHTNING_SCALE),
            frame_start: at(ch::FRAME_START),
            frame_end: when(p.has(flag::RANDOM), ch::FRAME_END),
            size_start: when(bounces && n.chunk != 0, ch::SIZE_START),
            scale: p.scale,
            part_scale: if (whole || bolt) && scale > 0.0 { scale } else { 1.0 },
            world_pos: p.pos,
            world_rot: rotation::<M>(&place),
            owner_pos: w.obj_place(o),
            owner_rot: [s, x, y, z],
            target_pos,
            target_rot,
            ..Ask::default()
        }
    }

    /// What a blast of emitter `p` does to the air.
    pub(super) fn stirring(&self, w: &World, p: &Pre, a: &mut Ask) {
        let Some(f) = w.models().facts(p.model) else { return };
        a.on_creature = u8::from(w.on_creature(p.obj));
        a.projectile = f.flies;
        (a.tint, a.glow) = blast_tint(f, p.color_start());
    }
}

/// How far in front of a plane `at` is.
#[inline]
pub(super) fn depth(plane: &[f32; 4], at: V3) -> f32 {
    dot([plane[0], plane[1], plane[2]], at) + plane[3]
}

/// Further behind a plane than `r`.
#[inline]
pub(super) fn beyond(plane: &[f32; 4], at: V3, r: f32) -> bool {
    depth(plane, at) < -r
}

/// The place a trail's or a slow fountain's way begins at in this frame.
#[inline]
pub(super) fn carried(pos: V3, owner: V3, owner_was: V3) -> V3 {
    add(pos, sub(owner, owner_was))
}
