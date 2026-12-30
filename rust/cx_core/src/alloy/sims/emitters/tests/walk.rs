//! The walk over a small scene that lies where C# has its own: who sleeps is as if they had not, what is thrown is hung in the scene and taken
//! out of it, and what is said is said once and in the order of the walk.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec;
use alloc::vec::Vec;

use super::churn::Dice;
use super::{Std, frame};
use crate::alloy::core::world_impulses::WorldImpulsesCore;
use crate::alloy::db::emitter_models::{Facts, Models, Node, ch};
use crate::alloy::db::emitters::{Block, CHANNELS, Emitters};
use crate::alloy::db::kept::Kept;
use crate::alloy::db::piece_links::{LinkRows, Links, PieceCounts};
use crate::alloy::db::record_table::RecordTable;
use crate::alloy::sims::emitter_pool::STALE_FRAMES;
use crate::alloy::sims::emitters::follow::{CHUNK_IN_SCENE, Deed, deed};
use crate::alloy::sims::emitters::say::{Line, Say, line, verdict};
use crate::alloy::sims::emitters::vec3::{V3, len, rotate};
use crate::alloy::sims::emitters::walk::{Seen, sleep};
use crate::alloy::sims::emitters::world::index;
use crate::alloy::sims::emitters::{Look, Particle, Sim, Tell, World, flag, halt, mode, request_bursts};
use crate::graphics::tex_slots::{Failure, Image, TexSlots, slot_of};
use crate::graphics::tex_table::{STATE_IDLE, STATE_LOADING};

const PARTS: usize = if cfg!(miri) { 100 } else { 1500 };
const OBJECTS: usize = PARTS;
/// Emitters that are put into the scene, beside those that are thrown.
const LAMPS: usize = if cfg!(miri) { 4 } else { 20 };
const REFERENCE: u8 = 7;

/// Rows of a column, of whatever they are. Zeros are numbers for all of them.
struct Columns(Vec<Kept<[u64]>>);
impl Columns {
    fn of<T>(&mut self, n: usize) -> *mut T {
        // SAFETY: zeros are numbers.
        let c = unsafe { Kept::zeroed((n * size_of::<T>()).div_ceil(8)) };
        let at = Kept::<[u64]>::lent(&c).cast();
        self.0.push(c);
        at
    }
}

/// A column that only the walk may not write.
trait Column<T> {
    fn at(self) -> *mut T;
}
impl<T> Column<T> for *const T {
    fn at(self) -> *mut T {
        self.cast_mut()
    }
}
impl<T> Column<T> for *mut T {
    fn at(self) -> *mut T {
        self
    }
}
fn writes<T>(c: impl Column<T>) -> *mut T {
    c.at()
}

/// Writes row `i` of a column of the scene.
macro_rules! put {
    ($s:expr, $col:ident, $i:expr, $v:expr) => {{
        let i: usize = $i;
        assert!(i < PARTS);
        // SAFETY: every column has as many rows, and the test alone has them.
        unsafe { writes($s.w.$col).add(i).write($v) }
    }};
}

struct Scene {
    parts: Kept<RecordTable>,
    objects: Kept<RecordTable>,
    scenes: Kept<RecordTable>,
    emitters: Kept<Emitters>,
    models: Kept<Models>,
    _columns: Columns,
    w: World,
    sim: Sim,
    air: WorldImpulsesCore,
    here: u32,
    now: i32,
    /// By object the parts it has.
    has: BTreeMap<u32, Vec<u32>>,
    at: BTreeMap<u32, V3>,
    known: Vec<(Facts, Node, u32)>,
    /// What is thrown: the model that objects are made of, and those there are.
    shard: Option<Node>,
    thrown: BTreeSet<u32>,
    texes: BTreeSet<u32>,
    names: u32,
    /// The textures, in a test that has some, and else every texture is a number that nobody knows.
    shelf: Option<TexSlots>,
    /// How many are refused before one is given, for want of room.
    refuses: u32,
    lines: Vec<Line>,
    deeds: Vec<Deed>,
    halts: Vec<i32>,
}

fn node(mode: i32, rate: f32, flags: i32) -> Node {
    let mut n = Node { node: 1, mode, flags, pictured: 1, size_mid: 0.1, size_mid_y: 0.1, looped: 1, ..Node::default() };
    for (c, v) in [(ch::BIRTH_RATE, rate), (ch::LIFE_EXP, 1.0), (ch::VELOCITY, 1.0), (ch::SIZE_START, 0.1), (ch::SIZE_END, 0.1), (ch::X_SIZE, 0.0)] {
        n.rest[c] = v;
    }
    n
}

fn look(at: V3, fwd: V3) -> Look<'static> {
    let mut f = frame(0, 0.02);
    (f.has_eye, f.eye) = (true, at);
    Look { frame: f, scene: 0, culls: true, fwd, fovy: 60.0, aspect: 1.5, near: 0.1, far: 100.0, air: false, mist: false, dust: false, blows: [0.0; 3], only: 0 }
}

/// From the south, over the whole of the scene.
fn ahead() -> Look<'static> {
    look([0.0, -20.0, 0.0], [0.0, 1.0, 0.0])
}
fn away() -> Look<'static> {
    look([0.0, -20.0, 0.0], [0.0, -1.0, 0.0])
}

impl Scene {
    fn new() -> Self {
        let table = |n, pose| Kept::new(RecordTable::new(n, pose, false));
        let (parts, objects, mut scenes) = (table(PARTS, true), table(OBJECTS, false), table(8, false));
        let (emitters, models) = (Kept::new(Emitters::new(PARTS)), Kept::new(Models::new()));
        let here = scenes.alloc();
        let mut c = Columns(Vec::new());
        let w = World {
            parts: Kept::<RecordTable>::lent(&parts), objects: Kept::<RecordTable>::lent(&objects), scenes: Kept::<RecordTable>::lent(&scenes), emitters: Kept::<Emitters>::lent(&emitters),
            models: Kept::<Models>::lent(&models), textures: core::ptr::null(), part_count: PARTS, object_count: OBJECTS,
            part_obj: c.of(PARTS), part_model: c.of(PARTS), part_node: c.of(PARTS), part_parent: c.of(PARTS), part_kind: c.of(PARTS), part_ref_obj: c.of(PARTS),
            part_detonate: c.of(PARTS), part_scale: c.of(PARTS), part_world: c.of(PARTS), part_fade: c.of(PARTS), part_reveal: c.of(PARTS),
            obj_scene: c.of(OBJECTS), obj_model: c.of(OBJECTS), obj_visible: c.of(OBJECTS), obj_flags: c.of(OBJECTS), obj_world: c.of(OBJECTS), obj_rot: c.of(OBJECTS),
            obj_sphere: c.of(OBJECTS), obj_part_first: c.of(OBJECTS), obj_part_count: c.of(OBJECTS), obj_attach_part: c.of(OBJECTS), obj_run_root: c.of(OBJECTS), kid_parent: c.of(OBJECTS), composed: c.of(OBJECTS),
        };
        let mut sim = Sim::new(PARTS, PARTS, OBJECTS);
        sim.say().tell_whole(false);
        Self {
            parts, objects, scenes, emitters, models, _columns: c, w, sim, air: WorldImpulsesCore::default(), here, now: 0, has: BTreeMap::new(), at: BTreeMap::new(), known: Vec::new(), shard: None,
            thrown: BTreeSet::new(), texes: BTreeSet::new(), names: 0, shelf: None, refuses: 0, lines: Vec::new(), deeds: Vec::new(), halts: Vec::new(),
        }
    }

    /// An object at `at` whose parts are emitters, one for each of `nodes`; one that aims has a reference after it, which holds nothing.
    fn object(&mut self, at: V3, facts: Facts, nodes: &[Node]) -> u32 {
        let id = self.objects.alloc();
        assert!(id != 0, "there is room for another object");
        let o = index(id);
        put!(self, obj_visible, o, 1);
        put!(self, obj_flags, o, 0);
        put!(self, obj_rot, o, [0.0, 0.0, 0.0, 1.0]);
        put!(self, obj_run_root, o, 0);
        put!(self, obj_attach_part, o, -1);
        put!(self, kid_parent, o, 0);
        let many = nodes.len() * 2;
        let first = if many == 0 { 0 } else { self.parts.alloc_run(many).expect("there is room for its parts") };
        put!(self, obj_part_first, o, first as i32);
        put!(self, obj_part_count, o, many as i32);
        let mut ids = Vec::new();
        for (k, n) in nodes.iter().enumerate() {
            let (p, held) = (first + k * 2, first + k * 2 + 1);
            let model = self.model(facts, *n);
            put!(self, obj_model, o, model);
            for (i, kind, parent) in [(p, 0, -1), (held, REFERENCE, p as i32)] {
                put!(self, part_obj, i, id);
                put!(self, part_kind, i, kind);
                put!(self, part_parent, i, parent);
                put!(self, part_ref_obj, i, 0);
                put!(self, part_scale, i, 1.0);
                put!(self, part_fade, i, 1.0);
                put!(self, part_reveal, i, 1.0);
                put!(self, part_detonate, i, 0);
            }
            put!(self, part_model, p, model);
            put!(self, part_node, p, 1);
            self.emitters.file(p as i32);
            ids.push(p as u32);
        }
        self.has.insert(id, ids);
        self.goes(id, at, 1.0);
        self.hangs(id, self.here);
        id
    }

    /// The model that says this, which is the same one for whoever has it.
    fn model(&mut self, facts: Facts, n: Node) -> u32 {
        if let Some(k) = self.known.iter().find(|k| k.0 == facts && k.1 == n && self.models.valid(k.2)) {
            return k.2;
        }
        let id = self.models.intern(facts, 2, &[n]);
        self.known.push((facts, n, id));
        id
    }

    fn part(&self, obj: u32) -> usize {
        self.has[&obj][0] as usize
    }

    fn goes(&mut self, obj: u32, at: V3, scale: f32) {
        let mut m = [0.0; 16];
        (m[0], m[5], m[10], m[15]) = (scale, scale, scale, 1.0);
        m[12..15].copy_from_slice(&at);
        self.at.insert(obj, at);
        let o = index(obj);
        put!(self, obj_world, o, m);
        put!(self, obj_sphere, o, [at[0], at[1], at[2], 0.5]);
        // SAFETY: as in `put`.
        let was = unsafe { *self.w.composed.add(o) };
        put!(self, composed, o, was + 1);
        for p in self.has[&obj].clone() {
            put!(self, part_world, p as usize, m);
            self.parts.mark(p as usize, 1, |_| false);
        }
    }

    fn scale(&self, obj: u32) -> f32 {
        // SAFETY: as in `put`.
        unsafe { (*self.w.obj_world.add(index(obj)))[0] }
    }

    fn hangs(&mut self, obj: u32, scene: u32) {
        put!(self, obj_scene, index(obj), scene);
        self.scenes.mark(index(self.here), 1, |_| false);
    }

    fn aims(&mut self, obj: u32, target: u32) {
        let held = self.part(obj) + 1;
        put!(self, part_ref_obj, held, target);
        self.parts.mark(held, 16, |_| false);
    }

    /// An animation has a say in number `c` of `obj`.
    fn drives(&mut self, obj: u32, c: usize, to: f32) {
        let p = self.part(obj);
        if self.emitters.block_of(p).is_none() {
            // SAFETY: as in `put`.
            let (model, node) = unsafe { (*self.w.part_model.add(p), *self.w.part_node.add(p)) };
            let rest: Block = core::array::from_fn::<_, CHANNELS, _>(|c| [self.models.emitter(model, node).and_then(|n| n.rest.get(c).copied()).unwrap_or(0.0), 0.0, 0.0, 0.0]);
            self.emitters.open(p as i32, &rest, false);
        }
        let v = self.emitters.view();
        // SAFETY: the part has a block now, and nobody reads it while it is written, where C# writes too.
        unsafe {
            let k = *v.block_of.add(p) as usize - 1;
            (*(*v.chunks.add(k / v.chunk as usize)).add(k % v.chunk as usize))[c][0] = to;
        }
        self.parts.mark(p, 8, |_| false);
    }

    /// Object `id` is no more, and with it its parts, of which the simulation hears unless `unheard`.
    fn ends(&mut self, id: u32, unheard: bool) {
        for p in self.has.remove(&id).expect("it lives") {
            self.emitters.drop_part(p as i32);
            self.emitters.forget(p as i32);
            if !unheard {
                self.sim.forget_part(p as i32);
            }
        }
        // SAFETY: as in `put`.
        let first = unsafe { *self.w.obj_part_first.add(index(id)) };
        if first != 0 {
            self.parts.free_run(first as usize, |_| false);
        }
        self.objects.free(id, |_| false);
        self.at.remove(&id);
    }

    /// What is let go is let go once, and objects that were thrown end.
    fn hear(&mut self) {
        loop {
            for t in core::mem::take(&mut self.sim.released) {
                assert!(self.texes.remove(&t), "frame {}: texture {t} goes back twice", self.now);
                if let Some(all) = &mut self.shelf {
                    all.release(t);
                }
            }
            let freed = core::mem::take(&mut self.sim.freed);
            if freed.is_empty() {
                return;
            }
            for id in freed {
                assert!(self.thrown.remove(&id), "frame {}: object {id} goes twice", self.now);
                self.ends(id, false);
            }
        }
    }

    /// Does to the objects that are thrown what C# does.
    fn does(&mut self) {
        for d in core::mem::take(&mut self.sim.walk.deeds) {
            self.deeds.push(d);
            match d.what {
                deed::TAKE_OUT => self.hangs(d.obj, 0),
                deed::BEGIN | deed::PUT_IN => self.hangs(d.obj, d.scene),
                deed::MOVE => self.goes(d.obj, d.at, d.scale),
                deed::MAKE => {
                    let id = self.object(d.at, Facts::default(), &self.shard.map_or(vec![], |n| vec![n]));
                    self.thrown.insert(id);
                    self.sim.walk.thrown[index(id)] = id;
                    (self.sim.chunk_obj[d.rec as usize], self.sim.chunk_flags[d.rec as usize]) = (id, CHUNK_IN_SCENE);
                    self.sim.slots[d.slot as usize].chunk_active = 1;
                }
                what => panic!("there is no deed {what}"),
            }
        }
    }

    fn walk(&mut self, f: &Look) -> Seen {
        self.now += 1;
        self.lines.clear();
        self.deeds.clear();
        self.halts.clear();
        self.sim.tell = Tell::default();
        let mut f = Look { scene: self.here, ..*f };
        loop {
            self.sim.heard();
            self.sim.begin(self.now);
            let why = self.sim.walk::<Std>(&f, &self.w, Some(&mut self.air));
            self.halts.push(why);
            self.lines.append(&mut self.sim.walk.lines);
            if why == halt::PICTURES {
                for k in 0..self.sim.walk.pictures.len() {
                    if self.refuses > 0 {
                        self.refuses -= 1;
                        self.sim.walk.pictures[k].tex = 0;
                        continue;
                    }
                    self.names += 1;
                    // each has one of its own, so that one that goes back twice, or never, is seen
                    let id = self.shelf.as_mut().map_or(self.names, |t| t.acquire(&[b'a'.into(), self.names as u16], 0, 0, false, 0).id);
                    self.texes.insert(id);
                    self.sim.walk.pictures[k].tex = id;
                }
            }
            self.does();
            self.hear();
            if why == halt::DONE {
                return self.sim.walk.seen;
            }
            f.frame.again = true;
        }
    }

    /// Whether its particles have something of its way.
    fn moves(&self, obj: u32) -> bool {
        // SAFETY: as in `put`.
        let n = self.models.emitter(unsafe { *self.w.part_model.add(self.part(obj)) }, 1).expect("a model that lives");
        n.trail != 0 || n.flags & (flag::INHERIT_LOCAL | flag::INHERIT_PART | flag::INHERIT_VEL) != 0
    }

    fn kind(&self, obj: u32) -> u8 {
        self.sim.sleeper(self.part(obj)).map_or(0, |s| s.kind)
    }

    fn living(&self, obj: u32) -> Vec<Particle> {
        let Some(s) = self.sim.slot_at(&self.w, self.part(obj)).map(|s| self.sim.slots[s]) else { return Vec::new() };
        (0..s.live).map(|i| self.sim.records[self.sim.index[(s.base + i) as usize] as usize - 1]).collect()
    }
}

/// One of each kind there is.
fn kinds() -> Vec<(Facts, Node)> {
    let (plain, effect, flies) = (Facts::default(), Facts { effect: 1, ..Facts::default() }, Facts { flies: 1, ..Facts::default() });
    let blasts = |n| Node { blast_radius: 3.0, blast_length: 1.0, ..n };
    let trail = |n| Node { trail: 1, ..n };
    let throws = |n| Node { chunk: 1, pictured: 0, ..n };
    vec![
        (plain, node(mode::FOUNTAIN, 1.0, 0)),
        (plain, node(mode::FOUNTAIN, 0.0, flag::WIND)),
        (plain, trail(node(mode::FOUNTAIN, 4.0, 0))),
        (plain, trail(node(mode::FOUNTAIN, 4.0, flag::INHERIT_LOCAL))),
        (plain, node(mode::EXPLOSION, 5.0, 0)),
        (plain, blasts(node(mode::EXPLOSION, 5.0, 0))),
        (flies, blasts(node(mode::EXPLOSION, 5.0, 0))),
        (plain, node(mode::LIGHTNING, 3.0, 0)),
        (plain, node(mode::SINGLE, 0.0, 0)),
        (plain, throws(node(mode::EXPLOSION, 3.0, 0))),
        (plain, node(mode::FOUNTAIN, 20.0, flag::WIND)),
        (plain, node(mode::FOUNTAIN, 8.0, flag::P2P)),
        (effect, node(mode::FOUNTAIN, 0.0, 0)),
        (plain, Node { mist: 1, ..node(mode::FOUNTAIN, 2.0, 0) }),
        (plain, node(mode::FOUNTAIN, 1.5, flag::INHERIT_PART)),
        (plain, throws(node(mode::SINGLE, 1.0, 0))),
    ]
}

/// What happens to a scene in a frame, from the same dice for both.
struct Life {
    dice: Dice,
    look: Look<'static>,
    /// Those that were put there, not thrown.
    lamps: Vec<u32>,
    ways: BTreeMap<u32, V3>,
}

impl Life {
    fn comes(&mut self, s: &mut Scene) {
        let (facts, n) = self.dice.pick(&kinds());
        let at = self.place();
        self.lamps.push(s.object(at, facts, &[n]));
    }

    fn place(&mut self) -> V3 {
        let mut of = || self.dice.of(400) as f32 * 0.05 - 10.0;
        [of(), of(), of() * 0.3]
    }

    fn happens(&mut self, s: &mut Scene) {
        if self.lamps.len() < LAMPS {
            self.comes(s);
        }
        for k in (0..self.lamps.len()).rev() {
            let (id, d) = (self.lamps[k], &mut self.dice);
            let p = s.part(id);
            if let Some(way) = self.ways.get(&id) {
                let at = core::array::from_fn(|i| s.at[&id][i] + way[i]);
                s.goes(id, at, s.scale(id));
            }
            match d.of(1600) {
                0..=3 => {
                    let unheard = d.one_in(2);
                    self.lamps.swap_remove(k);
                    self.ways.remove(&id);
                    s.ends(id, unheard);
                    s.hear();
                }
                4..=13 => {
                    let way = d.pick(&[[0.0; 3], [0.002, 0.0, 0.0], [0.05, 0.05, 0.0], [0.4, 0.0, 0.0]]);
                    self.ways.insert(id, way);
                }
                14..=15 => {
                    let at = self.place();
                    s.goes(id, at, s.scale(id));
                }
                16..=17 => {
                    // one that shrinks out of view goes on reaching as far as it did, which only looks for it too early
                    let (at, by) = (s.at[&id], d.pick(&[1.0, 3.0]));
                    s.goes(id, at, s.scale(id).max(by));
                }
                18..=27 => put!(s, part_detonate, p, 1),
                28..=37 => {
                    // one that is born along its way and has no rate is no twin: see `whoever_is_moved_without_a_rate_begins_anew_there`
                    let rate: f32 = d.pick(&[0.0, 0.6, 5.0, 60.0]);
                    s.drives(id, ch::BIRTH_RATE, if s.moves(id) { rate.max(2.0) } else { rate });
                }
                38..=45 => s.drives(id, ch::DETONATE, d.pick(&[0.0, 1.0])),
                46..=47 => s.drives(id, ch::VELOCITY, d.pick(&[0.0, 30.0])),
                48..=52 => {
                    s.emitters.forget(p as i32);
                    s.parts.mark(p, 8, |_| false);
                }
                53..=57 => put!(s, part_fade, p, d.pick(&[1.0, 1.0, 0.5])),
                58..=60 => put!(s, obj_visible, index(id), d.pick(&[1, 1, 0])),
                61..=64 => s.hangs(id, if d.one_in(3) { 0 } else { s.here }),
                65..=74 => {
                    let to = d.pick(&self.lamps);
                    s.aims(id, if d.one_in(3) { 0 } else { to });
                }
                75..=76 => {
                    let (facts, n) = d.pick(&kinds());
                    let model = s.model(facts, n);
                    s.emitters.forget(p as i32);
                    put!(s, part_model, p, model);
                    put!(s, obj_model, index(id), model);
                    s.parts.mark(p, 2, |_| false);
                }
                _ => {}
            }
        }
        let (d, f) = (&mut self.dice, &mut self.look);
        f.frame.dt = d.pick(&[0.016, 0.016, 0.033, 0.004, 0.0, 0.2]);
        (f.frame.steps, f.frame.animates) = (!d.one_in(40), !d.one_in(60));
        if d.one_in(50) {
            f.fwd = d.pick(&[[0.0, 1.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.2, 0.0], [0.0, -1.0, 0.0]]);
        }
        if d.one_in(90) {
            f.frame.eye = d.pick(&[[0.0, -20.0, 0.0], [0.0, -6.0, 0.0], [5.0, 0.0, 2.0]]);
        }
        if d.one_in(150) {
            f.blows = d.pick(&[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 6.0, 0.0]]);
        }
        if d.one_in(200) {
            (f.air, f.mist, f.dust) = (d.one_in(2), d.one_in(2), d.one_in(2));
        }
        if d.one_in(300) {
            f.culls ^= true;
        }
        if d.one_in(500) {
            s.sim.say().tell_whole(d.one_in(2));
        }
    }
}

/// Two of the same scene, in one of which nobody ever sleeps: whoever looks cannot tell them apart.
#[test]
fn a_sleeper_is_as_if_it_had_never_slept() {
    let (runs, frames) = if cfg!(miri) { (1, 10) } else { (4, 4000) };
    for seed in 0..runs {
        let mut twins = [(); 2].map(|()| {
            let mut s = Scene::new();
            s.shard = Some(node(mode::FOUNTAIN, 3.0, 0));
            (s, Life { dice: Dice::new(5 + seed * 977), look: ahead(), lamps: Vec::new(), ways: BTreeMap::new() })
        });
        let (mut slept, mut woke, mut most, mut made) = ([0u32; 7], 0, 0, 0);
        for n in 0..frames {
            let mut asleep = BTreeSet::new();
            let [a, b] = twins.each_mut().map(|(s, l)| {
                l.happens(s);
                (s, l)
            });
            for p in a.0.emitters.parts().iter().map(|&p| p as usize).collect::<Vec<_>>() {
                if let Some(z) = a.0.sim.sleeper(p) {
                    asleep.insert(p);
                    slept[z.kind as usize] += 1;
                    // one in view that has nothing to show does not measure again how far it would reach: here it does
                    if z.kind != sleep::CULLED && a.0.sim.ask_of::<Std>(&a.0.w, p, false, len::<Std>(a.1.look.blows)).is_none_or(|x| x.1 != z.radius) {
                        a.0.sim.walk.wake(p);
                    }
                }
                b.0.sim.walk.wake(p);
                // nobody is forgotten here: a sleeper is stamped as seen now and then, and some of those that do not sleep are not
                for s in [&mut *a.0, &mut *b.0] {
                    if let Some(k) = s.sim.slot_at(&s.w, p) {
                        s.sim.slots[k].seen = s.now;
                    }
                }
            }
            let seen = [a.0.walk(&a.1.look), b.0.walk(&b.1.look)];
            let (a, b) = (&a.0, &b.0);
            assert_eq!(seen[0], seen[1], "seed {seed}, frame {n}: whom it met");
            assert_eq!(a.sim.tell, b.sim.tell, "seed {seed}, frame {n}: what it counts");
            assert_eq!(a.lines, b.lines, "seed {seed}, frame {n}: what it says");
            assert_eq!(a.deeds, b.deeds, "seed {seed}, frame {n}: what becomes of the objects");
            for id in a.has.keys() {
                if cfg!(miri) {
                    // a sine of Miri's is another one each time
                    assert!(a.has[id].is_empty() || a.living(*id).len() == b.living(*id).len());
                } else if !a.has[id].is_empty() {
                    assert_eq!(a.living(*id), b.living(*id), "seed {seed}, frame {n}: the particles of {id}, who sleeps as {}", a.kind(*id));
                }
            }
            woke += asleep.iter().filter(|p| a.sim.sleeper(**p).is_none()).count();
            (most, made) = (most.max(a.sim.walk.sleepers()), made + a.deeds.iter().filter(|d| d.what == deed::MAKE).count());
        }
        for (s, life) in &mut twins {
            if !cfg!(miri) {
                assert!(slept[1..].iter().all(|&n| n > 0) && woke > 100 && made > 20, "seed {seed}: slept {slept:?}, woke {woke}, threw {made}");
            }
            assert!(most <= PARTS, "no more sleepers than there are parts");
            for id in core::mem::take(&mut life.lamps) {
                s.ends(id, true);
            }
            // nobody said that these are gone: they are found, one slot a frame
            for _ in 0..s.sim.pool.tab_n as i32 + if cfg!(miri) { 0 } else { STALE_FRAMES } {
                s.walk(&ahead());
            }
            assert_eq!((s.sim.slots.iter().filter(|x| x.part >= 0).count(), s.texes.len(), s.thrown.len(), s.has.len()), (0, 0, 0, 0), "seed {seed}");
            assert!(s.sim.index.iter().all(|&e| e == 0) && s.sim.chunk_obj.iter().all(|&o| o == 0));
        }
    }
}

/// What each kind sleeps as, and that it sleeps from its first frames on.
#[test]
fn whoever_has_nothing_to_do_sleeps() {
    let mut s = Scene::new();
    let plain = Facts::default();
    let expected = [
        (node(mode::FOUNTAIN, 0.0, 0), sleep::RATE0),
        (node(mode::EXPLOSION, 5.0, 0), sleep::IDLE),
        (node(mode::SINGLE, 0.0, 0), sleep::IDLE),
        (node(mode::LIGHTNING, 3.0, 0), sleep::NO_TARGET),
        (Node { trail: 1, ..node(mode::FOUNTAIN, 4.0, 0) }, sleep::TRAIL),
        (node(mode::FOUNTAIN, 1.0, 0), sleep::WAIT),
        (node(mode::FOUNTAIN, 40.0, 0), 0),
    ];
    let all = expected.map(|(n, _)| s.object([0.0; 3], plain, &[n]));
    for _ in 0..4 {
        s.walk(&ahead());
    }
    assert_eq!(all.map(|o| s.kind(o)), expected.map(|(_, k)| k));
    let seen = s.walk(&away());
    assert_eq!((seen.in_scene, seen.in_view, seen.out_of_view), (7, 0, 7));
    s.walk(&away());
    assert_eq!(all.map(|o| s.kind(o)), [sleep::CULLED; 7]);
    // hours pass, and they are still there when somebody looks
    s.now += 40_000_000;
    assert_eq!(s.walk(&ahead()).in_view, 7);
}

/// The engine may move an object and say nothing of its parts, and an animation a part and nothing of its object: each is heard by itself,
/// also of one that sleeps, in view or behind the camera.
#[test]
fn a_sleeper_is_where_it_was_moved_to() {
    let there = [0.0, -40.0, 0.0];
    for by_animation in [false, true] {
        let mut s = Scene::new();
        let o = s.object([0.0; 3], Facts::default(), &[node(mode::FOUNTAIN, 0.0, 0)]);
        let p = s.part(o);
        let moves = |s: &mut Scene, at: V3| {
            let mut m = [0.0; 16];
            (m[0], m[5], m[10], m[15]) = (1.0, 1.0, 1.0, 1.0);
            m[12..15].copy_from_slice(&at);
            put!(s, part_world, p, m);
            if by_animation {
                s.parts.mark(p, 1, |_| false);
            } else {
                // SAFETY: as in `put`.
                let was = unsafe { *s.w.composed.add(index(o)) };
                put!(s, composed, index(o), was + 1);
            }
        };
        let kinds = |s: &mut Scene| {
            let seen = [(); 2].map(|()| s.walk(&ahead()).in_view);
            (seen, s.kind(o))
        };
        assert_eq!(kinds(&mut s), ([1, 1], sleep::RATE0));
        moves(&mut s, there);
        assert_eq!(kinds(&mut s), ([0, 0], sleep::CULLED), "it went behind the camera, by an animation: {by_animation}");
        moves(&mut s, [1.0, 0.0, 0.0]);
        assert_eq!(kinds(&mut s), ([1, 1], sleep::RATE0), "and came back, by an animation: {by_animation}");
    }
}

/// Mist is the ground mist's only as long as that is on, and the dust of steps its painter's only as long as there is one.
#[test]
fn what_nobody_else_draws_is_drawn_here() {
    let n = node(mode::FOUNTAIN, 50.0, 0);
    let cases = [(Facts::default(), Node { mist: 1, ..n }), (Facts { foot_dust: 1, ..Facts::default() }, n), (Facts::default(), n)];
    for (k, (facts, n)) in cases.into_iter().enumerate().take(if cfg!(miri) { 1 } else { 3 }) {
        // the air, the mist, the dust, and who takes the first and the second of the cases then
        for (air, mist, dust, taken) in [(false, false, false, [false; 3]), (true, false, false, [false; 3]), (true, true, false, [true, false, false]), (false, true, false, [false; 3]), (false, false, true, [false, true, false])] {
            let mut s = Scene::new();
            let o = s.object([0.0; 3], facts, &[n]);
            for _ in 0..3 {
                s.walk(&Look { air, mist, dust, ..ahead() });
            }
            assert_eq!(s.living(o).is_empty(), taken[k], "case {k}, air {air}, mist {mist}, dust {dust}");
        }
    }
}

/// The mist is told how far the emitter it takes reaches now, and not how far the file lets it.
#[test]
fn the_mist_lies_as_far_as_its_emitter_reaches() {
    let mut s = Scene::new();
    let o = s.object([1.0, 2.0, 0.0], Facts::default(), &[Node { mist: 1, ..node(mode::FOUNTAIN, 50.0, 0) }]);
    let misty = Look { air: true, mist: true, ..ahead() };
    let lies = |s: &mut Scene| {
        s.sim.walk.sources.clear();
        s.walk(&misty);
        let [at] = s.sim.walk.sources[..] else { panic!("{} sources", s.sim.walk.sources.len()) };
        (at.at, at.reach)
    };
    let small = lies(&mut s);
    assert_eq!(small, ([1.0, 2.0, 0.0], s.sim.ask_of::<Std>(&s.w, s.part(o), true, 0.0).expect("an emitter").1));
    s.goes(o, [3.0, 2.0, 0.0], 4.0);
    let large = lies(&mut s);
    assert_eq!((large.0, large.1 / small.1), ([3.0, 2.0, 0.0], 4.0), "it grows with its object");
}

#[test]
fn whoever_is_moved_without_a_rate_begins_anew_there() {
    let mut s = Scene::new();
    let o = s.object([0.0; 3], Facts::default(), &[Node { trail: 1, ..node(mode::FOUNTAIN, 4.0, 0) }]);
    s.walk(&ahead());
    s.drives(o, ch::BIRTH_RATE, 0.0);
    for _ in 0..3 {
        s.walk(&ahead());
    }
    assert_eq!(s.kind(o), sleep::RATE0);
    s.goes(o, [8.0, 0.0, 0.0], 1.0);
    s.walk(&ahead());
    assert_eq!(s.kind(o), sleep::RATE0, "its way is nothing to it");
    s.drives(o, ch::BIRTH_RATE, 4.0);
    s.walk(&ahead());
    assert_eq!(s.living(o).len(), 0, "no trail of 32 particles over the 8 it was carried");
    s.goes(o, [8.5, 0.0, 0.0], 1.0);
    s.walk(&ahead());
    assert_eq!(s.living(o).len(), 2, "4 to each of its length from there on");
}

/// How far an emitter is taken to reach. By hand, from what the engine's own radius is made of.
#[test]
fn an_emitter_reaches_as_far_as_what_it_throws() {
    let mut s = Scene::new();
    let mut n = node(mode::EXPLOSION, 1.0, flag::WIND);
    (n.rest, n.size_mid, n.size_mid_y) = ([0.0; ch::COUNT], 0.0, 0.0);
    (n.rest[ch::BIRTH_RATE], n.rest[ch::LIFE_EXP], n.rest[ch::VELOCITY]) = (1.0, 2.0, 1.0);
    let reach = |s: &Scene, o: u32, wind: f32| s.sim.ask_of::<Std>(&s.w, s.part(o), true, wind).expect("an emitter").1;
    let o = s.object([0.0; 3], Facts::default(), &[n]);
    assert_eq!([reach(&s, o, 0.0), reach(&s, o, 3.0)], [2.0, 8.0], "a wind of 3 adds to a speed of 1, for 2 seconds");
    s.goes(o, [0.0; 3], 2.0);
    assert_eq!(reach(&s, o, 0.0), 4.0, "it grows with the object");
    s.goes(o, [0.0; 3], 0.5);
    assert_eq!(reach(&s, o, 0.0), 2.0, "and does not shrink with it");
    s.drives(o, ch::VELOCITY, 4.0);
    assert_eq!(reach(&s, o, 3.0), 14.0, "what an animation says counts");

    let e = s.object([0.0; 3], Facts { effect: 1, ..Facts::default() }, &[n]);
    assert_eq!(reach(&s, e, 3.0), 1000.0);
    let aims = s.object([0.0; 3], Facts::default(), &[Node { flags: flag::P2P, ..n }]);
    assert_eq!(reach(&s, aims, 0.0), 2.0, "a target that is none does not count");
    let there = s.object([18.0, 24.0, 0.0], Facts::default(), &[]);
    s.aims(aims, there);
    assert_eq!(reach(&s, aims, 0.0), 30.0, "as far as what it aims at");
    s.ends(there, false);
    assert_eq!(reach(&s, aims, 0.0), 2.0);

    let c = s.object([0.0; 3], Facts::default(), &[Node { chunk: 1, pictured: 0, ..n }]);
    put!(s, part_detonate, s.part(c), 1);
    s.walk(&ahead());
    let shard = *s.thrown.first().expect("it threw one");
    s.goes(shard, [11.5, 0.0, 0.0], 1.0);
    assert_eq!(reach(&s, c, 0.0), 12.0, "as far as the end of what it threw");
    let row = s.part(c);
    s.ends(c, true);
    let next = s.object([0.0; 3], Facts::default(), &[Node { chunk: 1, pictured: 0, ..n }]);
    assert_eq!((s.part(next), reach(&s, next, 0.0)), (row, 2.0), "what the last of its row threw is not its own");
}

/// A particle is born by the turn of its emitter's part, which is told from where the axes of the part point, whichever way it is turned
/// most.
#[test]
fn an_emitter_is_turned_as_its_part_is() {
    let mut s = Scene::new();
    let o = s.object([0.0; 3], Facts::default(), &[node(mode::FOUNTAIN, 1.0, 0)]);
    for most in 0..4 {
        for lean in [0.0, 0.2, -0.45] {
            let mut q: [f32; 4] = [lean, lean * 0.7, -lean, lean * 0.3];
            q[most] = 1.0;
            let long = q.iter().map(|c| c * c).sum::<f32>().sqrt();
            let q = q.map(|c| c / long);
            let mut m = [0.0; 16];
            m[15] = 1.0;
            for (row, axis) in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].into_iter().enumerate() {
                m[row * 4..row * 4 + 3].copy_from_slice(&rotate(q, axis).map(|c| c * 2.0));
            }
            put!(s, part_world, s.part(o), m);
            let is = s.sim.ask_of::<Std>(&s.w, s.part(o), true, 0.0).expect("an emitter").0.world_rot;
            // the opposite of all four numbers is the same turn
            let same: f32 = (0..4).map(|k| is[k] * q[k]).sum();
            assert!((same.abs() - 1.0).abs() < 1e-5, "{q:?} was read as {is:?}");
        }
    }
}

#[test]
fn a_slot_is_its_own_parts_and_not_that_of_the_next_of_the_row() {
    let mut s = Scene::new();
    let o = s.object([0.0; 3], Facts::default(), &[node(mode::FOUNTAIN, 50.0, 0)]);
    s.walk(&ahead());
    let part = s.part(o);
    let slot = s.sim.slot_at(&s.w, part).expect("it was stepped");
    s.sim.slots[slot].part_gen += 1;
    assert_eq!(s.sim.slot_at(&s.w, part), None);
    s.sim.slots[slot].part_gen -= 1;
    assert_eq!((s.sim.slot_at(&s.w, part), s.sim.slot_at(&s.w, 0), s.sim.slot_at(&s.w, PARTS + 7)), (Some(slot), None, None));
}

/// An emitter on an object that another throws is stepped where that object is in this frame.
#[test]
fn who_hangs_on_what_is_thrown_waits_until_it_is_there() {
    let mut s = Scene::new();
    s.shard = Some(node(mode::FOUNTAIN, 50.0, 0));
    let throws = Node { chunk: 1, pictured: 0, ..node(mode::SINGLE, 1.0, 0) };
    let o = s.object([0.0; 3], Facts::default(), &[throws]);
    s.walk(&ahead());
    let shard = *s.thrown.first().expect("it threw one");
    assert_eq!(s.deeds.iter().map(|d| d.what).collect::<Vec<_>>(), [deed::MAKE]);
    let seen = s.walk(&ahead());
    assert_eq!(seen.in_view, 2);
    assert!(s.halts.contains(&halt::DEEDS), "the walk stops before the one that hangs on it: {:?}", s.halts);
    assert_eq!(s.deeds.last().map(|d| (d.what, d.obj)), Some((deed::MOVE, shard)));
    let child = s.sim.slots[s.sim.slot_at(&s.w, s.part(shard)).expect("it was stepped")];
    assert_eq!(child.kept.pos, s.at[&shard], "where it is now, and not where it was");
    // its owner ends, and what it threw with it
    s.ends(o, false);
    s.hear();
    assert_eq!((s.thrown.len(), s.has.len()), (0, 0));
    assert_eq!(s.walk(&ahead()).in_scene, 0);
}

#[test]
fn what_is_thrown_is_in_the_scene_until_its_particle_dies() {
    let mut s = Scene::new();
    let mut n = Node { chunk: 1, pictured: 0, ..node(mode::EXPLOSION, 2.0, 0) };
    n.rest[ch::LIFE_EXP] = 0.05;
    let o = s.object([0.0; 3], Facts::default(), &[n]);
    let burst = |s: &mut Scene| {
        put!(s, part_detonate, s.part(o), 1);
        let mut did = Vec::new();
        for _ in 0..6 {
            s.walk(&ahead());
            did.push(s.deeds.iter().map(|d| d.what).collect::<Vec<_>>());
        }
        did
    };
    let (two, none) = (|d| vec![d; 2], Vec::new);
    assert_eq!(burst(&mut s), [two(deed::MAKE), two(deed::MOVE), two(deed::MOVE), two(deed::MOVE), two(deed::TAKE_OUT), none()]);
    let there = s.thrown.clone();
    // SAFETY: as in `put`.
    assert!(there.iter().all(|&id| unsafe { *s.w.obj_scene.add(index(id)) } == 0) && there.len() == 2);
    // the next burst has them again, and begins them anew
    let again = burst(&mut s);
    assert_eq!(again[0], [deed::BEGIN, deed::MOVE, deed::BEGIN, deed::MOVE]);
    assert_eq!(s.thrown, there);
}

/// One that ended unheard is found by the frame's look at one slot, and what it held goes back long before its slot is stale.
#[test]
fn whoever_ended_unheard_is_found() {
    let mut s = Scene::new();
    let throws = Node { chunk: 1, pictured: 0, ..node(mode::SINGLE, 1.0, 0) };
    let all = [node(mode::FOUNTAIN, 50.0, 0), throws, node(mode::FOUNTAIN, 50.0, 0)].map(|n| s.object([0.0; 3], Facts::default(), &[n]));
    s.walk(&ahead());
    assert_eq!((s.texes.len(), s.thrown.len()), (2, 1));
    for id in &all[..2] {
        s.ends(*id, true);
    }
    let mut astray = 0;
    for _ in 0..s.sim.pool.tab_n {
        s.walk(&ahead());
        astray += s.sim.tell.astray;
    }
    assert_eq!((astray, s.texes.len(), s.thrown.len()), (2, 1, 0));
    assert_eq!(s.living(all[2]).len(), 4, "and who is still there goes on: 50 a second for 4 frames of 0.02 s");
}

/// C# threw between two calls, or an area is left: nothing of the walk that was under way is gone on with, and no list is longer for it.
#[test]
fn a_walk_that_is_left_is_not_gone_on_with() {
    let mut s = Scene::new();
    s.shard = Some(node(mode::FOUNTAIN, 50.0, 0));
    let nodes = [Node { chunk: 1, pictured: 0, ..node(mode::SINGLE, 1.0, 0) }, node(mode::FOUNTAIN, 50.0, 0), node(mode::FOUNTAIN, 0.0, 0)];
    for area in 0..if cfg!(miri) { 2 } else { 4 } {
        let all = nodes.map(|n| s.object([0.0; 3], Facts::default(), &[n]));
        for _ in 0..3 {
            s.walk(&ahead());
        }
        let whole = s.walk(&ahead());
        assert_eq!((whole.in_scene, whole.in_view), (4, 4), "area {area}: the shard too, and one that sleeps in view");
        assert_eq!((s.kind(all[2]), s.sim.walk.sleepers()), (sleep::RATE0, 1), "area {area}");
        // two more come, one that wants a texture and one that has something said of it, and the walk is left where it asks for the first
        let late = [nodes[1], Node { blast_length: area as f32 + 1.0, ..nodes[2] }].map(|n| s.object([0.0; 3], Facts::default(), &[n]));
        s.now += 1;
        s.sim.heard();
        s.sim.begin(s.now);
        let mut f = Look { scene: s.here, ..ahead() };
        assert_eq!(s.sim.walk::<Std>(&f, &s.w, Some(&mut s.air)), halt::DEEDS, "before the shard");
        s.does();
        f.frame.again = true;
        s.sim.heard();
        assert_eq!(s.sim.walk::<Std>(&f, &s.w, Some(&mut s.air)), halt::PICTURES);
        let lies = |s: &Scene| [s.sim.walk.asks.len(), s.sim.walk.held.len(), s.sim.walk.pictures.len()];
        assert!(lies(&s).iter().all(|&n| n > 0), "area {area}: {:?}", lies(&s));
        if area % 2 == 0 {
            // the next frame is a whole one
            let next = s.walk(&ahead());
            assert_eq!((next.in_scene, next.in_view, s.texes.len()), (6, 6, 3), "area {area}");
        }
        s.sim.reset_all();
        s.hear();
        assert_eq!(lies(&s), [0; 3], "area {area}");
        assert_eq!((s.sim.walk.sleepers(), s.texes.len(), s.thrown.len()), (0, 0, 0), "area {area}");
        assert_eq!(s.sim.walk::<Std>(&f, &s.w, Some(&mut s.air)), halt::DONE, "area {area}: there is nothing to go on with");
        for id in late {
            s.ends(id, false);
        }
        for id in all {
            s.ends(id, false);
        }
    }
}

/// By object the first piece it owns, the next of its owner's, and its owner.
struct Pieces<'a>(&'a RecordTable, [[u32; 3]; 40]);
impl LinkRows for Pieces<'_> {
    fn rows(&self) -> usize {
        self.1.len()
    }
    fn valid(&self, id: u32) -> bool {
        self.0.valid(id)
    }
    fn head(&self, i: usize) -> u32 {
        self.1[i][0]
    }
    fn next(&self, i: usize) -> u32 {
        self.1[i][1]
    }
    fn owner(&self, i: usize) -> u32 {
        self.1[i][2]
    }
    fn set_head(&mut self, i: usize, id: u32) {
        self.1[i][0] = id;
    }
    fn set_next(&mut self, i: usize, id: u32) {
        self.1[i][1] = id;
    }
    fn set_owner(&mut self, i: usize, id: u32) {
        self.1[i][2] = id;
    }
}

/// The event is heard by what the engine has registered: each emitter that bursts, of the object itself or appended to it.
#[test]
fn an_event_sets_off_what_bursts_and_nothing_else() {
    let mut s = Scene::new();
    let (bursts, burns, plain) = (node(mode::EXPLOSION, 5.0, 0), node(mode::FOUNTAIN, 5.0, 0), Facts::default());
    let body = s.object([0.0; 3], plain, &[bursts, burns, bursts]);
    let [appended, onto_that, held, elsewhere] = [(); 4].map(|()| s.object([0.0; 3], plain, &[bursts]));
    let chain: Vec<u32> = (0..9).map(|_| s.object([0.0; 3], plain, &[bursts])).collect();
    // `held` is what the reference of the first emitter holds
    put!(s, obj_attach_part, index(held), s.part(body) as i32 + 1);
    s.aims(body, held);
    // the last emitter came with the model of a reference: it hangs below a part of another model
    let grown = s.has[&body][2] as usize;
    put!(s, part_parent, grown, s.part(body) as i32);
    put!(s, part_model, grown, s.model(Facts { hash: 1, ..plain }, bursts));
    let mut counts = PieceCounts::default();
    let sets_off = |s: &Scene, links: &mut Links<'_, Pieces>, obj: u32| {
        request_bursts(&s.w, links, obj);
        // SAFETY: as in `put`.
        let all: Vec<usize> = (0..PARTS).filter(|&p| unsafe { s.w.part_detonate.add(p).replace(0) } != 0).collect();
        all
    };
    let mut links = Links { rows: Pieces(&s.objects, [[0; 3]; 40]), counts: &mut counts };
    for (to, piece) in [(body, appended), (appended, onto_that), (body, held)] {
        links.link(to, piece).expect("nobody owns it");
    }
    let of = |all: &[u32]| all.iter().map(|&o| s.part(o)).collect::<Vec<_>>();
    assert_eq!(sets_off(&s, &mut links, body), of(&[body, appended, onto_that]));
    assert_eq!(sets_off(&s, &mut links, held), of(&[held]), "it hears its own");
    assert_eq!(sets_off(&s, &mut links, elsewhere), of(&[elsewhere]));
    for id in [0, body + (1 << 20), OBJECTS as u32 + 5] {
        assert_eq!(sets_off(&s, &mut links, id), of(&[]), "nobody is {id}");
    }
    for pair in chain.windows(2) {
        links.link(pair[0], pair[1]).expect("nobody owns it");
    }
    assert_eq!(sets_off(&s, &mut links, chain[0]), of(&chain[..8]), "a composition is that deep at most");
    // a list that comes round, as no link makes one
    links.rows.set_next(index(held), appended);
    links.rows.set_next(index(appended), held);
    assert_eq!(sets_off(&s, &mut links, body), of(&[body, appended, onto_that]));
    assert_eq!(counts, PieceCounts { rings: 1, ..PieceCounts::default() });
}

#[test]
fn a_line_is_said_once_and_in_the_order_of_the_walk() {
    let mut s = Scene::new();
    let (lit, dark) = (node(mode::FOUNTAIN, 100.0, 0), node(mode::FOUNTAIN, 0.0, 0));
    // the first is stepped, so that the second, who is not, has to wait for it with what it says
    let all = [lit, dark, lit, dark].map(|n| s.object([0.0; 3], Facts::default(), &[n]));
    let hidden = s.object([0.0; 3], Facts::default(), &[lit]);
    put!(s, obj_visible, index(hidden), 0);
    let astray = s.object([0.0; 3], Facts::default(), &[lit]);
    s.hangs(astray, 0);
    s.sim.say().tell_whole(true);
    s.walk(&ahead());
    let part = |o: u32| s.part(o) as i32;
    let said: Vec<_> = s.lines.iter().map(|l| (l.what, l.verdict, l.part)).collect();
    let whole = |o| (line::WHOLE, 0, part(o));
    assert_eq!(said[..2], [(line::CENSUS, verdict::NOWHERE, part(astray)), (line::SKIPPED, 0, part(astray))]);
    // told of whole it is stepped, whoever it is
    assert_eq!(said.iter().filter(|l| l.0 == line::WHOLE).copied().collect::<Vec<_>>(), all.map(whole));
    assert_eq!(said.iter().filter(|l| l.0 == line::CENSUS && l.1 == verdict::HIDDEN).count(), 1);
    assert_eq!(said.iter().filter(|l| l.0 == line::CENSUS && l.1 == verdict::RATE0).map(|l| l.2).collect::<Vec<_>>(), [part(all[1])], "two of a model are one line");
    s.sim.say().tell_whole(false);
    s.walk(&ahead());
    let known: Vec<_> = s.lines.iter().filter(|l| l.what == line::CENSUS && l.verdict == verdict::RATE0).collect();
    assert!(known.is_empty(), "{known:?}");
}

/// No line of the census is one too many, however many models there are, and what is said of a part that is handed on is said anew.
#[test]
#[cfg_attr(miri, ignore = "more models than there are there")]
fn the_census_ends() {
    let mut s = Scene::new();
    let mut lines = 0;
    for part in 0..3 {
        let many = |k| Node { blast_length: (part * 100 + k) as f32, ..node(mode::FOUNTAIN, 0.0, 0) };
        let ids: Vec<u32> = (0..100).map(|k| s.object([0.0; 3], Facts::default(), &[many(k)])).collect();
        s.walk(&ahead());
        lines += s.lines.iter().filter(|l| l.what == line::CENSUS).count();
        for id in ids {
            s.ends(id, false);
        }
        s.hear();
        s.models.sweep();
    }
    assert_eq!(lines, Say::MOST);
    let id = s.object([0.0; 3], Facts::default(), &[node(mode::FOUNTAIN, 0.0, 0)]);
    s.walk(&ahead());
    s.walk(&ahead());
    assert_eq!(s.kind(id), sleep::RATE0, "whoever comes after the last line sleeps all the same");
}

// ---- textures that are there, or late, or never come ----

/// A scene whose textures come when the test says so.
fn pictured() -> Scene {
    let mut s = Scene::new();
    let shelf = TexSlots::new();
    s.w.textures = shelf.lent();
    s.shelf = Some(shelf);
    s
}

impl Scene {
    fn shelf(&mut self) -> &mut TexSlots {
        self.shelf.as_mut().expect("a scene with textures")
    }

    /// The texture of an emitter, 0 while it has none.
    fn tex(&self, obj: u32) -> u32 {
        self.sim.slot_at(&self.w, self.part(obj)).map_or(0, |s| self.sim.slots[s].tex)
    }

    fn comes(&mut self, tex: u32) {
        self.shelf().land(tex, &Image { name: 7, handle: 8, bytes: 64, ..Image::default() }, &mut |_| false);
    }

    /// The emitter is told to go off, as an event of its animation does.
    fn told(&mut self, obj: u32) {
        let part = self.part(obj);
        self.w.ask_again(part, true);
        self.parts.mark(part, 8, |_| false);
    }

    /// What the walk says of an emitter whose particles nobody sees.
    fn plain(&self) -> Vec<(i32, u32)> {
        self.lines.iter().filter(|l| l.what == line::PLAIN).map(|l| (l.part, l.tex)).collect()
    }
}

/// A burst has its particles for a second or so: one that went off before its texture is there would be over unseen.
#[test]
fn a_burst_waits_for_its_texture() {
    let mut s = pictured();
    let o = s.object([0.0; 3], Facts::default(), &[node(mode::EXPLOSION, 5.0, 0)]);
    s.told(o);
    let part = s.part(o);
    for _ in 0..4 {
        s.walk(&ahead());
        assert_eq!((s.living(o).len(), s.w.asked(part), s.kind(o)), (0, true, 0), "it still wants to, and is awake for it");
    }
    let tex = s.tex(o);
    assert!(tex != 0 && s.w.tex_loading(tex) && s.names == 1, "it was asked for once");
    s.comes(tex);
    s.walk(&ahead());
    assert_eq!((s.living(o).len(), s.w.asked(part), s.tex(o), s.names), (5, false, tex, 1));
    assert_eq!(s.plain(), []);
}

/// What shows while the whole picture loads is enough to go off with.
#[test]
fn a_burst_does_not_wait_for_more_than_a_preview() {
    let mut s = pictured();
    let o = s.object([0.0; 3], Facts::default(), &[node(mode::EXPLOSION, 5.0, 0)]);
    s.told(o);
    s.walk(&ahead());
    let tex = s.tex(o);
    s.shelf().land_preview(tex, &Image { name: 7, handle: 8, bytes: 64, ..Image::default() }, &mut |_| false);
    assert_eq!(s.shelf().lent().state[slot_of(tex)].load(core::sync::atomic::Ordering::Relaxed), STATE_LOADING);
    s.walk(&ahead());
    assert_eq!(s.living(o).len(), 5);
}

/// A texture that cannot be read is not waited for, and it is said whose particles go unseen.
#[test]
fn a_burst_whose_texture_fails_goes_off_and_says_so() {
    let mut s = pictured();
    let o = s.object([0.0; 3], Facts::default(), &[node(mode::EXPLOSION, 5.0, 0)]);
    s.told(o);
    s.walk(&ahead());
    let tex = s.tex(o);
    assert_eq!((s.living(o).len(), s.plain()), (0, vec![]), "it is only late");
    s.shelf().fail(slot_of(tex), Failure::ForGood, 0, &mut |_| false);
    s.walk(&ahead());
    assert_eq!((s.living(o).len(), s.plain()), (5, vec![(s.part(o) as i32, tex)]));
}

/// A texture that never comes does not keep a burst for ever.
#[test]
fn a_burst_waits_half_a_second_at_most() {
    let mut s = pictured();
    let o = s.object([0.0; 3], Facts::default(), &[node(mode::EXPLOSION, 5.0, 0)]);
    s.told(o);
    let mut f = ahead();
    f.frame.dt = 0.125;
    let waits = (0..40).take_while(|_| {
        s.walk(&f);
        s.living(o).is_empty()
    });
    assert_eq!(waits.count(), 3, "it goes with the step that makes it half a second");
}

/// An emitter that goes on has its texture from its first step, whether it is there or not, and is drawn when it comes; it gives it back when
/// its part goes, and the next part of the row takes its own.
#[test]
fn a_texture_is_taken_once_and_given_back_once() {
    let mut s = pictured();
    let burns = node(mode::FOUNTAIN, 50.0, 0);
    let o = s.object([0.0; 3], Facts::default(), &[burns]);
    for _ in 0..3 {
        s.walk(&ahead());
        assert_eq!(s.plain(), [], "late is not lost");
    }
    let (tex, part) = (s.tex(o), s.part(o));
    let refs = |s: &Scene, t: u32| s.shelf.as_ref().expect("textures").lent().refs[slot_of(t)].load(core::sync::atomic::Ordering::Relaxed);
    assert_eq!((s.names, refs(&s, tex), s.living(o).is_empty(), s.w.drawable(tex)), (1, 1, false, 0));
    s.comes(tex);
    s.walk(&ahead());
    assert_eq!((s.w.drawable(tex), s.tex(o), s.names), (7, tex, 1));
    s.ends(o, false);
    s.hear();
    assert_eq!((refs(&s, tex), s.texes.len()), (0, 0));
    assert_eq!(s.shelf().lent().state[slot_of(tex)].load(core::sync::atomic::Ordering::Relaxed), STATE_IDLE);
    let next = s.object([0.0; 3], Facts::default(), &[burns]);
    assert_eq!(s.part(next), part, "the row is handed on");
    s.walk(&ahead());
    s.walk(&ahead());
    assert!(s.tex(next) != tex && s.names == 2 && refs(&s, tex) == 0);
}

/// An emitter that was refused its texture for want of room asks again after its step, and in every frame until it has one.
#[test]
fn a_texture_that_was_refused_is_asked_for_again() {
    for refuses in 1..=4 {
        let mut s = pictured();
        s.refuses = refuses;
        let o = s.object([0.0; 3], Facts::default(), &[node(mode::FOUNTAIN, 100.0, 0)]);
        let mut frames = 0;
        while s.tex(o) == 0 {
            s.walk(&ahead());
            assert!(!s.living(o).is_empty() && s.plain().is_empty() == (s.tex(o) != 0), "it burns, and is said to go unseen");
            frames += 1;
            assert!(frames < 6, "refused {refuses} times");
        }
        assert_eq!((frames, s.names, s.texes.len()), (refuses, 1, 1), "twice in its first frame, once in each after it");
        s.walk(&ahead());
        assert_eq!((s.names, s.texes.contains(&s.tex(o))), (1, true), "and once it has one it asks no more");
    }
}

/// The slot of a texture that is gone may have another: the old id names neither.
#[test]
fn a_texture_that_is_gone_is_not_the_next_one_of_its_slot() {
    let mut s = pictured();
    let first = s.shelf().acquire(&[1], 0, 0, false, 0).id;
    s.comes(first);
    assert_eq!((s.w.drawable(first), s.w.tex_loading(first), s.w.tex_failed(first)), (7, false, false));
    s.shelf().retire(slot_of(first));
    let next = s.shelf().acquire(&[2], 0, 0, false, 0).id;
    assert_eq!(slot_of(next), slot_of(first));
    assert_eq!([s.w.tex_loading(first), s.w.tex_loading(next)], [false, true]);
    s.comes(next);
    assert_eq!([s.w.drawable(first), s.w.drawable(next)], [0, 7]);
    s.shelf().fail(slot_of(next), Failure::ForGood, 0, &mut |_| false);
    assert_eq!([s.w.tex_failed(first), s.w.tex_failed(next)], [false, true]);
}
