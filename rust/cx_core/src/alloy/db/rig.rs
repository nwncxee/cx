//! The light rig: which lights a frame has, in what order, and where each stands, how far it reaches and in what colour.
//!
//! The lights come from two places, the light table of the scene database (a tile's lamps and those of placeables that stand) and the
//! parts that are lights, which are [filed](Rig::file) as they come and go. One [walk](Rig::walk) a frame makes the rows that the
//! clusters, the bake, the shadow maps and the fluids read. A frame in which no light changed keeps the rows of the last and only lets
//! the flames flicker; one in which a light changed that may move puts those behind the rows of the lights that stand; and when
//! something changed that no light says of itself, all of them are walked.
//!
//! What a light's model and its owner make of it is C#'s to tell, in one [`Fact`] a light. A walk that finds it has to look at more of
//! them than it was told of answers [`how::ASKS`], and is called once more.

mod admit;
mod audit;
mod fade;
#[cfg(test)]
mod churn_tests;
#[cfg(test)]
mod tests;

use alloc::vec;
use alloc::vec::Vec;

use super::db_table::INDEX_MASK;
use super::kept::Kept;
use super::record_table::RecordTable;
use admit::{Header, Light, Seen, Still};
use fade::Fades;

/// Rows a frame has room for, and lights that may be filed: several times what the light table and one light to an object come to.
pub const ROWS: usize = if cfg!(miri) { 64 } else { 1 << 17 };
/// Frames after which everything is walked whatever is known to stand.
const RESYNC: i32 = 300;

/// The scene database as the rig reads it. The columns have a row for every part, object or light there can be.
#[derive(Clone, Copy)]
pub struct Scene {
    pub parts: *const RecordTable,
    pub objects: *const RecordTable,
    pub lights: *const RecordTable,
    pub tiles: *const RecordTable,
    pub scenes: *const RecordTable,
    pub part_count: usize,
    pub object_count: usize,
    pub light_count: usize,
    pub part_obj: *const u32,
    pub part_world: *const [f32; 16],
    pub part_lit: *const i32,
    pub part_lit_anim: *const u8,
    pub part_lit_colour: *const [f32; 3],
    pub part_lit_radius: *const f32,
    pub part_lit_mul: *const f32,
    pub obj_visible: *const u8,
    pub obj_flags: *const u16,
    pub obj_scene: *const u32,
    /// Who holds an object.
    pub obj_attach_to: *const u32,
    pub lit_obj: *const u32,
    pub lit_part: *const i32,
    pub lit_tile: *const u32,
    pub lit_pos: *const [f32; 3],
    pub lit_colour: *const [f32; 3],
    pub lit_range: *const f32,
    pub lit_multiplier: *const f32,
    pub lit_shadow: *const u8,
    pub lit_ambient_only: *const u8,
    /// [`TILE_LIGHTS`] ids to a tile.
    pub tile_light_ids: *const u32,
}

/// Lights a tile may have.
pub const TILE_LIGHTS: usize = 8;

/// [`Pass::flags`].
pub mod flags {
    pub const HAVE_AREA: u32 = 1 << 0;
    pub const NIGHT: u32 = 1 << 1;
    /// A script has set the colour of the area's ambient light, or of its sun.
    pub const SUN_AMBIENT: u32 = 1 << 2;
    pub const SUN_DIFFUSE: u32 = 1 << 3;
    /// The bake asks to be told of every light.
    pub const WANTS: u32 = 1 << 4;
    /// The set of the bake is another than the one the rig was walked with.
    pub const BAKE_MOVED: u32 = 1 << 5;
    /// The bake was told of the lights that stand, and none of the others is in its set.
    pub const SYNCED: u32 = 1 << 6;
    /// The facts are of every light: those of the light table by row, and behind them those that are filed.
    pub const WHOLE: u32 = 1 << 7;
}

/// What a frame hands over.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Pass {
    /// The area's colours, for the time of day it is.
    pub ambient: [f32; 3],
    pub diffuse: [f32; 3],
    /// What a script made of them.
    pub sun_ambient: [f32; 3],
    pub sun_diffuse: [f32; 3],
    /// The engine's setting for how far all lights reach.
    pub radius_mult: f32,
    /// How deep flames flicker, and the time they do it by.
    pub flicker: f32,
    pub time: f32,
    pub overbright: f32,
    /// A light that reaches this far is the area's own.
    pub directional: f32,
    pub scene: u32,
    /// The one object whose lights light, or 0 for all.
    pub blind: u32,
    /// Frames a light takes to fade out.
    pub fade: i32,
    pub flags: u32,
}

/// [`Fact::flags`].
pub mod facts {
    /// There is such a light: its part has a node.
    pub const KNOWN: u32 = 1 << 0;
    /// It holds still, so that it may be baked.
    pub const STATIC: u32 = 1 << 1;
    /// A creature, a spell or a door holds it.
    pub const CARRIED: u32 = 1 << 2;
}

/// What C# knows of a light: the verdicts, and between which values an animation makes its reach and its strength pulse, 0 for none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Fact {
    pub flags: u32,
    pub reach_low: f32,
    pub reach_high: f32,
    pub strength_low: f32,
    pub strength_high: f32,
}

/// A light that is looked at each frame: a row of the light table, or a place among those that are filed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Ref {
    pub index: i32,
    pub tile: i32,
}

/// What a part's light has while no animation drives it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Rest {
    pub colour: [f32; 3],
    pub radius: f32,
    pub multiplier: f32,
    pub ambient: u8,
    pub shadow: u8,
}

/// How a frame came by its lights.
pub mod how {
    /// The rows of the last frame stand.
    pub const KEPT: i32 = 0;
    /// The lights that stand kept their rows, and the bake heard nothing of them.
    pub const REPLAYED: i32 = 1;
    /// The lights that stand were taken as they were, and the bake is to hear of all.
    pub const PARTIAL: i32 = 2;
    pub const WHOLE: i32 = 3;
    /// Nothing was done: the facts have to be of every light.
    pub const ASKS: i32 = 4;
}

/// A light the bake may take into its set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Candidate {
    /// The id its row has, and above its 32 bits whose turn it is to have that row: the next in it is another light to the bake, which
    /// remembers those that went.
    pub id: i64,
    pub pos: [f32; 3],
    pub reach: f32,
    pub colour: [f32; 3],
    /// Its row, below 0 for a light that does not light this frame.
    pub row: i32,
}

/// [`Did::flags`].
pub mod did {
    pub const AMBIENT: u32 = 1 << 0;
    pub const DIFFUSE: u32 = 1 << 1;
    pub const SUN: u32 = 1 << 2;
    /// The lights that went are not faded yet: one that is looked at each frame may be the bake's, and then the walk is made again.
    pub const FADE_LATER: u32 = 1 << 3;
}

/// What a walk came to.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Did {
    /// In the order of the walk, the first `still` of them lights that stand.
    pub candidates: *const Candidate,
    pub count: i32,
    pub still: i32,
    /// Lights the bake counts and has no other use for.
    pub plain: i32,
    pub how: i32,
    pub flags: u32,
    /// The area's own light, clamped and not yet through the gamma, the way to where it comes from and the way the sun travels.
    pub ambient: [f32; 3],
    pub diffuse: [f32; 3],
    pub to_light: [f32; 3],
    pub travel: [f32; 3],
}

impl Did {
    fn of(how: i32) -> Self {
        let no = [0.0; 3];
        Self {
            candidates: core::ptr::null(),
            count: 0,
            still: 0,
            plain: 0,
            how,
            flags: 0,
            ambient: no,
            diffuse: no,
            to_light: no,
            travel: no,
        }
    }
}

/// Of the last walk. `fixed` is C#'s: the lights the bake has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Counts {
    pub walked: i32,
    pub tile: i32,
    pub deduped: i32,
    pub admitted: i32,
    pub fixed: i32,
    pub skipped: i32,
    pub off: i32,
    pub no_reach: i32,
    pub no_strength: i32,
    pub black: i32,
    pub posed: i32,
    pub ambient: i32,
    pub diffuse: i32,
}

impl Counts {
    fn and(&self, o: &Self) -> Self {
        Self {
            walked: self.walked + o.walked,
            tile: self.tile + o.tile,
            deduped: self.deduped + o.deduped,
            admitted: self.admitted + o.admitted,
            fixed: 0,
            skipped: self.skipped + o.skipped,
            off: self.off + o.off,
            no_reach: self.no_reach + o.no_reach,
            no_strength: self.no_strength + o.no_strength,
            black: self.black + o.black,
            posed: self.posed + o.posed,
            ambient: self.ambient + o.ambient,
            diffuse: self.diffuse + o.diffuse,
        }
    }
}

/// The numbers that C# reads in place. It writes them in checks alone, but for `counts.fixed`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Head {
    /// Frames that kept their rows.
    pub reused: i64,
    /// Rows, those of lights that are fading out behind the first `live`.
    pub count: i32,
    pub live: i32,
    /// Rows of lights that may cast a shadow.
    pub casters: i32,
    /// The scene the rows are of.
    pub scene: u32,
    /// Lights that are fading out.
    pub ghosts: i32,
    /// Light parts that are filed, and one tick for each that came, went or was tied to a row of the light table.
    pub filed: i32,
    pub rev: u32,
    /// Lights there was no room for.
    pub spilled: i32,
    /// Lights that are looked at each frame.
    pub refs: i32,
    /// The rows of the lights that stand are where a replay has them.
    pub in_place: i32,
    pub counts: Counts,
}

/// Where C# reads the rig: [`ROWS`] elements each, but for `index_of`, which has one for every part there can be.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct View {
    pub head: *mut Head,
    pub pos_range: *mut [f32; 4],
    pub colour: *mut [f32; 3],
    pub id: *mut i64,
    /// The cube of shadow maps a light has, below 0 for none.
    pub slot: *mut i32,
    /// A light's place in the set of the bake, below 0 for none.
    pub set_index: *mut i32,
    pub ambient: *mut u8,
    pub fixed: *mut u8,
    pub caster_id: *mut i64,
    pub caster_pos: *mut [f32; 3],
    pub caster_reach: *mut f32,
    pub caster_colour: *mut [f32; 3],
    pub caster_carried: *mut u8,
    /// The part of each light that is filed, and by part its place among them and 1, 0 for none.
    pub part: *mut i32,
    pub index_of: *mut i32,
    /// C# writes these before a walk: of the `refs` lights in `looked_at`, or of all.
    pub facts: *mut Fact,
    pub looked_at: *mut Ref,
    pub rows: i32,
    pub parts: i32,
}

struct Rows {
    pos_range: Kept<[[f32; 4]]>,
    colour: Kept<[[f32; 3]]>,
    id: Kept<[i64]>,
    slot: Kept<[i32]>,
    set_index: Kept<[i32]>,
    ambient: Kept<[u8]>,
    fixed: Kept<[u8]>,
}

struct Casters {
    id: Kept<[i64]>,
    pos: Kept<[[f32; 3]]>,
    reach: Kept<[f32]>,
    colour: Kept<[[f32; 3]]>,
    carried: Kept<[u8]>,
}

/// A row that flickers.
struct Flame {
    row: usize,
    caster: Option<usize>,
    colour: [f32; 3],
    radius: f32,
    multiplier: f32,
    keep: f32,
    phase: f32,
}

/// A light that stands, as it was filed: its object and part have to be who they were and unmarked since.
#[derive(Clone, Copy)]
struct StillRef {
    obj: u32,
    part: i32,
}

/// One that holds the object of a light that stands, or holds who does.
#[derive(Clone, Copy)]
struct Holder {
    of: u32,
    who: u32,
}

pub struct Rig {
    of: Scene,
    head: Kept<Head>,
    rows: Rows,
    casters: Casters,
    part: Kept<[i32]>,
    index_of: Kept<[i32]>,
    /// The generation word each part had when it was filed: a part that comes to live in its row is another light.
    whose: Vec<u32>,
    /// Whether the light table had it when C# spoke of it last.
    tied: Vec<bool>,
    rest: Vec<Rest>,
    facts: Kept<[Fact]>,
    looked_at: Kept<[Ref]>,
    /// What each of `looked_at` was in the frame the rows are of, and is in this one.
    was: Vec<Seen>,
    now: Vec<Option<Light>>,
    flames: Vec<Flame>,
    /// A flame's colour came to nothing, so it has no row to flicker and is looked for in the next frame.
    dark_flame: bool,
    still_refs: Vec<StillRef>,
    holders: Vec<Holder>,
    still: Vec<Still>,
    still_counts: Counts,
    /// Rows and casters the lights that stand have when they are in place.
    still_rows: (usize, usize),
    /// Lights of another scene, by their object.
    elsewhere: Vec<u32>,
    demoted: Demoted,
    candidates: Vec<Candidate>,
    header: Header,
    /// The marks there had been in the part table, in the object table and in that of the scenes when all was walked.
    marks: (i64, i64, i64),
    since: i32,
    /// The rig may be kept, and those that are demoted are of its scene.
    stands: bool,
    knows: bool,
    asked: bool,
    fades: Fades,
    /// The cubes the rows were bound to last, and to how many rows that came; `None` once the rows are others.
    bound: Option<i32>,
    cubes: Vec<i64>,
    audit: audit::Audit,
}

/// Objects that are kept out of the lights that stand, because one of theirs was seen to change, by their ids. One that is gone makes
/// room when all is walked, so there are never more than live.
struct Demoted {
    ids: Vec<u32>,
    /// By row of the object table, who of `ids` it is.
    at: Vec<u32>,
}

impl Demoted {
    fn has(&self, id: u32) -> bool {
        self.at.get((id & INDEX_MASK) as usize) == Some(&id)
    }

    fn add(&mut self, id: u32) {
        if !self.has(id) && let Some(at) = self.at.get_mut((id & INDEX_MASK) as usize) {
            *at = id;
            self.ids.push(id);
        }
    }

    /// Lets go of whoever is not to `stay`.
    fn keep(&mut self, stay: impl Fn(u32) -> bool) {
        self.ids.retain(|id| {
            let (at, stays) = (&mut self.at[(id & INDEX_MASK) as usize], stay(*id));
            if !stays && *at == *id {
                *at = 0;
            }
            // whoever has the row now is on the list himself
            stays && *at == *id
        });
    }
}

impl Rig {
    pub fn over(of: Scene) -> Self {
        // SAFETY: zero is a value of each of these.
        unsafe {
            Self {
                head: Kept::new(Head { rev: 1, ..Head::default() }),
                rows: Rows {
                    pos_range: Kept::zeroed(ROWS),
                    colour: Kept::zeroed(ROWS),
                    id: Kept::zeroed(ROWS),
                    slot: Kept::zeroed(ROWS),
                    set_index: Kept::zeroed(ROWS),
                    ambient: Kept::zeroed(ROWS),
                    fixed: Kept::zeroed(ROWS),
                },
                casters: Casters {
                    id: Kept::zeroed(ROWS),
                    pos: Kept::zeroed(ROWS),
                    reach: Kept::zeroed(ROWS),
                    colour: Kept::zeroed(ROWS),
                    carried: Kept::zeroed(ROWS),
                },
                part: Kept::zeroed(ROWS),
                index_of: Kept::zeroed(of.part_count),
                whose: Vec::new(),
                tied: Vec::new(),
                rest: Vec::new(),
                facts: Kept::zeroed(ROWS),
                looked_at: Kept::zeroed(ROWS),
                was: Vec::new(),
                now: Vec::new(),
                flames: Vec::new(),
                dark_flame: false,
                still_refs: Vec::new(),
                holders: Vec::new(),
                still: Vec::new(),
                still_counts: Counts::default(),
                still_rows: (0, 0),
                elsewhere: Vec::new(),
                demoted: Demoted { ids: Vec::new(), at: vec![0; of.object_count] },
                candidates: Vec::new(),
                header: Header::default(),
                marks: (0, 0, 0),
                since: 0,
                stands: false,
                knows: false,
                asked: false,
                fades: Fades::default(),
                bound: None,
                cubes: Vec::new(),
                audit: audit::Audit::default(),
                of,
            }
        }
    }

    pub fn view(&self) -> View {
        let (r, c) = (&self.rows, &self.casters);
        View {
            head: self.head.lent(),
            pos_range: r.pos_range.lent(),
            colour: r.colour.lent(),
            id: r.id.lent(),
            slot: r.slot.lent(),
            set_index: r.set_index.lent(),
            ambient: r.ambient.lent(),
            fixed: r.fixed.lent(),
            caster_id: c.id.lent(),
            caster_pos: c.pos.lent(),
            caster_reach: c.reach.lent(),
            caster_colour: c.colour.lent(),
            caster_carried: c.carried.lent(),
            part: self.part.lent(),
            index_of: self.index_of.lent(),
            facts: self.facts.lent(),
            looked_at: self.looked_at.lent(),
            rows: ROWS as i32,
            parts: self.of.part_count as i32,
        }
    }

    pub fn head(&self) -> &Head {
        &self.head
    }

    /// Part `part` is a light. One that is filed already stays as it is, unless another lives in its row now.
    pub fn file(&mut self, part: i32, rest: Rest) {
        let Some(at) = usize::try_from(part).ok().filter(|p| *p < self.of.part_count) else { return };
        // SAFETY: the tables live as long as the rig.
        let (whose, tied) = unsafe { ((*self.of.parts).gen_word(at), self.of.lit_of(at).is_some()) };
        if let Some(k) = usize::try_from(self.index_of[at] - 1).ok().filter(|k| *k < self.rest.len()) {
            self.tied[k] = tied;
            if self.whose[k] != whose {
                (self.whose[k], self.rest[k]) = (whose, rest);
                self.changed();
            }
            return;
        }
        let k = self.rest.len();
        if k == ROWS {
            self.head.spilled += 1;
            return;
        }
        self.part[k] = part;
        self.rest.push(rest);
        self.whose.push(whose);
        self.tied.push(tied);
        self.index_of[at] = k as i32 + 1;
        self.head.filed = k as i32 + 1;
        self.changed();
    }

    /// Part `part` is no light any more. The last that was filed takes its place.
    pub fn drop_part(&mut self, part: i32) {
        let Some(at) = usize::try_from(part).ok().filter(|p| *p < self.of.part_count) else { return };
        let Some(k) = usize::try_from(self.index_of[at] - 1).ok().filter(|k| *k < self.rest.len()) else { return };
        self.index_of[at] = 0;
        self.rest.swap_remove(k);
        self.whose.swap_remove(k);
        self.tied.swap_remove(k);
        let last = self.rest.len();
        if k != last {
            let moved = self.part[last];
            self.part[k] = moved;
            self.index_of[moved as usize] = k as i32 + 1;
        }
        self.head.filed = last as i32;
        self.changed();
    }

    /// Something changed that no light says of itself, a part that was tied to a row of the light table say: the next walk is a whole
    /// one.
    pub fn changed(&mut self) {
        self.head.rev = self.head.rev.wrapping_add(1);
    }

    /// Nobody is filed any more.
    pub fn drop_all(&mut self) {
        for k in 0..self.rest.len() {
            self.index_of[self.part[k] as usize] = 0;
        }
        self.rest.clear();
        self.whose.clear();
        self.tied.clear();
        (self.head.filed, self.head.spilled) = (0, 0);
        self.changed();
    }

    /// The next walk is a whole one; with `all`, it forgets who was demoted too.
    pub fn forget(&mut self, all: bool) {
        (self.stands, self.since) = (false, 0);
        self.knows &= !all;
    }

    /// The lights of the last frame were another area's: none of them fades out in this one, and the rows of those that did go with the
    /// next walk.
    pub fn revoke(&mut self) {
        self.fades.clear();
        self.head.ghosts = 0;
        self.forget(false);
    }

    /// Gives each row the place of its light among `cubes`, below 0 for none; how many have one. A light is among them once.
    pub fn bind(&mut self, cubes: &[i64]) -> i32 {
        // rows that a check puts in place of these are of no scene
        if let Some(bound) = self.bound.filter(|_| self.head.scene != 0 && self.cubes == cubes) {
            return bound;
        }
        const CELLS: usize = 256;
        let cell = |id: i64| ((id as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 56) as usize;
        // by cell, a place among the cubes and 1; half of them stay free, so that a search ends
        let mut at = [0u8; CELLS];
        let find = |at: &[u8; CELLS], id: i64| {
            let mut c = cell(id);
            while at[c] != 0 && cubes[at[c] as usize - 1] != id {
                c = (c + 1) % CELLS;
            }
            c
        };
        for (k, id) in cubes.iter().enumerate().take(CELLS / 2).filter(|(_, id)| **id != 0) {
            let c = find(&at, *id);
            if at[c] == 0 {
                at[c] = k as u8 + 1;
            }
        }
        let n = usize::try_from(self.head.count).unwrap_or(0).min(ROWS);
        let mut bound = 0;
        for (slot, id) in self.rows.slot[..n].iter_mut().zip(&self.rows.id[..n]) {
            *slot = i32::from(at[find(&at, *id)]) - 1;
            bound += i32::from(*slot >= 0);
        }
        self.cubes.clear();
        self.cubes.extend_from_slice(cubes);
        self.bound = Some(bound);
        bound
    }

    /// Lets the lights fade that the last walk did not find any more, over `frames`, and puts them behind the rows.
    pub fn fade(&mut self, frames: i32) {
        self.asked = false;
        self.bound = None;
        let n = usize::try_from(self.head.count).unwrap_or(0).min(ROWS);
        self.head.ghosts = self.fades.step(&self.rows, n, frames) as i32;
        for k in 0..self.head.ghosts as usize {
            let g = self.fades.shown(k, frames);
            self.row(g.id, g.pos, g.reach, g.colour, g.ambient);
        }
    }
}
