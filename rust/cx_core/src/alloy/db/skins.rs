//! **Which bone moves which vertex.** A skinned part has a palette of 64 matrices ([`super::poses`]), one for each bone its vertices hang on: where
//! that bone is now, seen from where it was when the skin was laid over it. The card does the rest.
//!
//! A bone is a part of somebody's tree, told by its number in a model or by its name ([`facts`]), and seldom of the wearer's own: a glove's are the
//! hand's that wears it. Who it is is looked up once and kept in the part's table until a tree it was found in is another ([`palette`]).
//!
//! Where two pieces that are worn meet, each has the ring of vertices they share for itself, and neither file knows of the other's. So they are sewn
//! together when somebody is dressed ([`weave`]): what lies in one place at rest hangs on the same bones from then on, and shines alike.
//!
//! C# states a model's bones when it is asked to ([`Need`]), puts sewn pieces into the arena, and says what there is to be said ([`Said`]).

use alloc::boxed::Box;
use alloc::vec::Vec;

use super::poses::Palette;
use super::steps::World;
use super::transforms::{Mat, One, Rows};

mod facts;
mod math;
mod palette;
mod weave;

pub use facts::{Found, Many, Mesh, Name, NodeIn, SkinIn, Stated};
pub use weave::Sewn;

pub(in crate::alloy::db) use math::{inverse, least, most, placed};
use palette::{Table, View64};
use weave::{Cloth, Weave};

/// Bones of a palette.
pub const BONES: usize = super::poses::BONES;
/// The number C# has for the name "root", which it says before any other.
pub const ROOT: u32 = 1;
/// The numbers of the bones that somebody here looks for, in the order in which C# says their names, right after that one (`DbAnim.SkinNames.cs`).
pub mod bone {
    /// `cloak_g`, then `cl1_g` to `cl4_g`, `cm1_g` to `cm4_g` and `cr1_g` to `cr4_g`.
    pub const CLOAK: u32 = 2;
    pub const PELVIS: u32 = 15;
    pub const NECK: u32 = 16;
    pub const LBICEP: u32 = 17;
    pub const LFOREARM: u32 = 18;
    pub const RBICEP: u32 = 19;
    pub const RFOREARM: u32 = 20;
    pub const LTHIGH: u32 = 21;
    pub const LSHIN: u32 = 22;
    pub const LFOOT: u32 = 23;
    pub const RTHIGH: u32 = 24;
    pub const RSHIN: u32 = 25;
    pub const RFOOT: u32 = 26;
    pub const LHAND: u32 = 27;
    pub const RHAND: u32 = 28;
}
/// Whose a slot is that a part of the scene has.
pub const OWNER: i32 = -2;
/// Tables kept for whoever is dressed next.
const SPARE: usize = 64;
/// So many of the lines about one thing are said in a session; all are counted.
const SAID: i32 = 8;

/// A model whose bones C# has to state first: that of a part, or that of an object when there is no such part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Need {
    pub model: u32,
    pub part: i32,
    pub obj: i32,
}

/// What C# is told, in this order.
pub mod said {
    /// The sewn piece of a part is given back.
    pub const UNSEWN: i32 = 1;
    /// A bone by the name `name` is nowhere.
    pub const LOST: i32 = 2;
    /// There was no palette to be had.
    pub const NO_SLOT: i32 = 3;
    /// Whoever's tree `obj` is was sewn.
    pub const SEWN: i32 = 4;
    /// And was not, for too many pieces, for too many vertices, for a piece that cannot be read at rest.
    pub const MANY_PARTS: i32 = 5;
    pub const MANY_VERTICES: i32 = 6;
    pub const UNREAD: i32 = 7;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Said {
    pub what: i32,
    pub part: i32,
    pub obj: i32,
    /// [`Name::spelt`].
    pub name: u32,
    /// Vertices that are one now, between how many pairs of pieces; how many hung on other bones, shone otherwise, and are an edge that stays one.
    pub healed: i32,
    pub pairs: i32,
    pub gaps: i32,
    pub lines: i32,
    pub edges: i32,
    /// The widest angle between two that shone otherwise, in degrees.
    pub angle: f32,
}

/// What C# reads and writes of the whole.
#[derive(Debug)]
#[repr(C)]
pub struct View {
    /// By object, how often its tree was made anew.
    pub trees: *mut i32,
    /// By part, how many matrices of cloth that swings are its own, which lie in a slot with those of others.
    pub cells: *mut i32,
    pub said: *const Said,
    pub sewn: *mut Sewn,
    pub said_n: i32,
    pub sewn_n: i32,
    /// How long a frame may sew once it has sewn somebody.
    pub budget_ns: i64,
    // counted until C# has said them
    pub palettes: i32,
    pub no_bind: i32,
    pub no_slot: i32,
    /// How many lines were said of it.
    pub lost_said: i32,
    pub sewn_said: i32,
    pub no_slot_said: i32,
    pub named: i64,
    pub lost: i64,
    pub creatures: i64,
    pub vertices: i64,
    pub refused: i64,
    pub deferred: i64,
    /// Nobody else reads the palettes now, so they may move.
    pub quiet: u8,
    pub pad: [u8; 7],
}

pub struct Skins {
    view: One<View>,
    trees: Rows<i32>,
    cells: Rows<i32>,
    /// By the row of its id, what a model says of its bones.
    models: Vec<Option<Box<facts::Model>>>,
    /// The models C# was asked for in the call that is under way: none is asked for twice.
    asked: Vec<u32>,
    /// By part: where its bones are, and what it is sewn into.
    tables: Box<[Option<Box<Table>>]>,
    sewn: Box<[Option<Box<Cloth>>]>,
    /// Tables nobody has any more.
    spare: Vec<Box<Table>>,
    /// How many pieces were sewn in a session, by which one is told from another.
    pieces: u64,
    weave: Weave,
    said: Vec<Said>,
    out: Vec<Sewn>,
    /// Objects whose skins were laid and whose tree was sewn, as they were.
    #[cfg(test)]
    pub(super) done: Vec<(usize, bool)>,
}

// SAFETY: the pointers in its view are to its own memory, and nothing in it is shared.
unsafe impl Send for Skins {}

fn rows<T>(n: usize) -> Box<[Option<Box<T>>]> {
    (0..n).map(|_| None).collect()
}

impl Skins {
    pub fn new(objects: usize, parts: usize) -> Self {
        let (trees, cells) = (Rows::new(objects), Rows::new(parts));
        let view = View {
            trees: trees.lent(), cells: cells.lent(), said: core::ptr::null(), sewn: core::ptr::null_mut(), said_n: 0, sewn_n: 0, budget_ns: 2_000_000, palettes: 0, no_bind: 0, no_slot: 0, lost_said: 0, sewn_said: 0,
            no_slot_said: 0, named: 0, lost: 0, creatures: 0, vertices: 0, refused: 0, deferred: 0, quiet: 1, pad: [0; 7],
        };
        Self {
            view: One::new(view),
            trees,
            cells,
            models: Vec::new(),
            asked: Vec::new(),
            tables: rows(parts),
            sewn: rows(parts),
            spare: Vec::new(),
            pieces: 0,
            weave: Weave::default(),
            said: Vec::with_capacity(16),
            out: Vec::new(),
            #[cfg(test)]
            done: Vec::new(),
        }
    }

    /// Where C# finds its view; `self` stays where it is from now on.
    pub fn view(&mut self) -> *mut View {
        self.view.lent()
    }

    /// States what model `id` says of its bones.
    ///
    /// # Safety
    /// Everything of `skins` lies there, and the meshes for as long as anything in the scene is of the model.
    pub unsafe fn state(&mut self, id: u32, nodes: &[NodeIn], found: &[Found], skins: &[SkinIn]) {
        let at = super::steps::index(id);
        if id == 0 {
            return;
        }
        if at >= self.models.len() {
            self.models.resize_with(at + 1, || None);
        }
        // SAFETY: the caller's.
        self.models[at] = Some(Box::new(unsafe { facts::Model::new(id, nodes, found, skins) }));
    }

    /// Model `id` is another than what was stated.
    pub fn forget(&mut self, id: u32) {
        if self.knows(id) {
            self.models[super::steps::index(id)] = None;
        }
    }

    pub fn knows(&self, id: u32) -> bool {
        self.models.get(super::steps::index(id)).is_some_and(|m| m.as_ref().is_some_and(|m| m.id == id))
    }
    /// A slot may be taken from the pool.
    pub fn is_quiet(&self) -> bool {
        self.view.quiet != 0
    }

    pub fn budget_ns(&self) -> i64 {
        self.view.budget_ns
    }

    /// Somebody waits for the next frame to be sewn.
    pub fn defers(&mut self) {
        self.view.deferred += 1;
    }

    /// C# is asked for a model. When it does not state that one, whoever is of it has no skin.
    pub fn wants(&mut self, n: Need) {
        self.asked.push(n.model);
    }

    /// A call is done or given up: what was not stated in it is asked for in the next.
    pub fn asks_anew(&mut self) {
        self.asked.clear();
    }

    fn say(&mut self, s: Said) {
        self.said.push(s);
        (self.view.said, self.view.said_n) = (self.said.as_ptr(), self.said.len() as i32);
    }

    /// C# heard all that it was told.
    pub fn heard(&mut self) {
        self.said.clear();
        self.view.said_n = 0;
    }

    /// The tree of object `i` is another one, and so is everybody's table who found a bone in it.
    pub fn tree(&mut self, i: usize) {
        if i < self.trees.len() {
            self.trees[i] = self.trees[i].wrapping_add(1);
        }
    }

    // ---- who has a palette ----

    /// Lays the skins of object `i` over their bones, from its `k`th part on; that is the one to go on with after C# stated a model.
    pub fn lay(&mut self, w: &World, i: usize, k: &mut usize) -> Result<(), Need> {
        let (first, n) = (w.x.obj_part_first(i), w.x.obj_part_count(i));
        while *k < usize::try_from(n).unwrap_or(0) {
            if let Ok(p) = usize::try_from(first + *k as i32)
                && p < w.p.part_count
            {
                self.lay_one(w, p)?;
            }
            *k += 1;
        }
        self.asks_anew();
        #[cfg(test)]
        self.done.push((i, false));
        Ok(())
    }

    fn lay_one(&mut self, w: &World, p: usize) -> Result<(), Need> {
        if !self.has_skin(w, p)? {
            return Ok(());
        }
        if !w.part_enabled(p) || w.p.part_merged(p) != 0 {
            self.bare(w, p);
            return Ok(());
        }
        let poses = w.poses();
        // (what a part has is the number of a bone: the first of its slot)
        let had = usize::try_from(w.bone_base(p)).ok().map(|b| b / BONES);
        // who finds no free slot is counted as that, and not for what his bones lack as well
        let Some(slot) = had.or_else(|| if self.view.quiet == 0 { None } else { poses.take(OWNER) }) else {
            self.no_slot();
            return Ok(());
        };
        let under = match self.seek(w, p) {
            Ok(Some(under)) => under,
            Ok(None) => {
                self.give(w, slot);
                w.put_bone_base(p, -1);
                self.view.no_bind += 1;
                return Ok(());
            }
            Err(need) => {
                if had.is_none() {
                    self.give(w, slot);
                }
                return Err(need);
            }
        };
        if let Some(to) = poses.solve(slot) {
            self.fill(w, p, to.as_matrices(), &under, Some((slot, had.is_none())));
        }
        w.put_bone_base(p, (slot * BONES) as i32);
        self.view.palettes += 1;
        w.p.mark_part(p, DEFORM);
        Ok(())
    }

    fn no_slot(&mut self) {
        self.view.no_slot += 1;
        if core::mem::replace(&mut self.view.no_slot_said, 1) == 0 {
            self.say(Said { what: said::NO_SLOT, ..Said::default() });
        }
    }

    fn give(&self, w: &World, slot: usize) {
        if w.poses().owner_of(slot) == OWNER {
            w.poses().give(slot);
        }
    }

    /// Part `p` has no skin to lay any more, or another: its slot goes back, and where its bones were is forgotten.
    pub fn bare(&mut self, w: &World, p: usize) {
        self.drop_table(p);
        if p < self.cells.len()
            && self.cells[p] == 0
            && let Ok(at) = usize::try_from(w.bone_base(p))
        {
            self.give(w, at / BONES);
            w.put_bone_base(p, -1);
        }
    }

    fn drop_table(&mut self, p: usize) {
        if let Some(t) = self.tables.get_mut(p).and_then(Option::take) {
            if self.spare.len() < SPARE {
                self.spare.push(t);
            }
        }
    }

    /// The palette of part `p` as its bones are now, into `to`. Whether it has one.
    pub fn ask(&mut self, w: &World, p: usize, to: &mut Palette) -> Result<bool, Need> {
        let under = if p < w.p.part_count && w.p.part_lives(p) && self.has_skin(w, p)? { self.seek(w, p)? } else { None };
        self.asks_anew();
        if let Some(under) = &under {
            self.fill(w, p, to.as_matrices(), under, None);
        }
        Ok(under.is_some())
    }

    /// What is wrong about part `p`: it is gone and has something here still; its slot is not one that was taken for a part; it hangs on bones of
    /// neither its own tree nor that of whoever wears it. For the audit.
    pub fn amiss(&self, w: &World, p: usize) -> [bool; 3] {
        let (table, slot) = (self.tables[p].as_ref(), usize::try_from(w.bone_base(p)).ok().filter(|_| self.cells[p] == 0));
        if !w.p.part_lives(p) {
            return [table.is_some() || slot.is_some() || self.sewn[p].is_some(), false, false];
        }
        // (one of a tree that was made anew since is looked up again before it is used)
        let strays = table.filter(|t| w.x.lives(t.key.root) && self.trees[super::steps::index(t.key.root)] == t.key.made).is_some_and(|t| {
            t.bones[..t.slots.min(BONES)].iter().filter_map(|&b| usize::try_from(b).ok()).any(|b| w.p.part_obj(b) != t.key.root && w.p.part_obj(b) != w.p.part_obj(p))
        });
        [false, slot.is_some_and(|s| w.poses().owner_of(s / BONES) != OWNER), strays]
    }

    // ---- what is sewn ----

    /// What part `p` was sewn into is given back.
    pub fn unsew(&mut self, p: usize) -> bool {
        self.sewn.get_mut(p).and_then(Option::take).is_some()
    }

    /// C# draws with all that was sewn, as a check has it: by part what each vertex hangs on, if that is another than its file's.
    #[cfg(test)]
    pub(super) fn holds_all(&mut self) -> Vec<(usize, Vec<u16>, Vec<[f32; 4]>)> {
        self.out.iter_mut().for_each(|s| s.held = 1);
        // SAFETY: they are good until it is answered.
        self.out.iter().map(|s| unsafe { (s.part as usize, s.bones.all().into(), s.weights.all().into()) }).collect()
    }

    /// The part at which the `slot`th bone of part `p` was found when its table was made, and the pose it is bound in. For checks.
    pub fn bone_at(&self, p: usize, slot: usize) -> Option<(i32, Mat)> {
        self.tables.get(p)?.as_ref()?.bone(slot)
    }
}

/// `Dirty.Deform`: a mesh is drawn in another form where it stands.
const DEFORM: u32 = 1 << 9;

impl Palette {
    pub fn as_matrices(&mut self) -> &mut View64 {
        const { assert!(size_of::<Palette>() == size_of::<View64>() && align_of::<Palette>() >= align_of::<Mat>()) };
        // SAFETY: as many words, and every one of them is a float.
        unsafe { &mut *(&raw mut self.0).cast() }
    }
}

#[cfg(test)]
mod churn_tests;
#[cfg(test)]
pub(super) mod tests;
