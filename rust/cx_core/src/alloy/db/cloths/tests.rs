use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use std::cell::{Cell as Held, RefCell};

use super::*;
use crate::alloy::db::skins::Many;

std::thread_local! {
    /// What was written for the card, by range, and the time.
    pub static SENT: RefCell<BTreeMap<i32, (Vec<V3>, Vec<[f32; 2]>)>> = const { RefCell::new(BTreeMap::new()) };
    pub static NOW: Held<i64> = const { Held::new(0) };
}

/// Ticks in a second.
pub const SECOND: i64 = 10_000_000;

fn ticks() -> i64 {
    NOW.get()
}

fn write(range: i32, at: &[V3], uv: Option<&[[f32; 2]]>) -> bool {
    SENT.with_borrow_mut(|s| s.insert(range, (at.to_vec(), uv.unwrap_or_default().to_vec())));
    true
}

/// What a model says of its cloth, kept where it lies for as long as the scene.
#[derive(Clone, Default)]
pub struct Sewn {
    pub nodes: Vec<Node>,
}

#[derive(Clone, Default)]
pub struct Node {
    pub place: V3,
    pub turn: [f32; 4],
    pub swings: bool,
    pub places: Vec<V3>,
    pub uv: Vec<[f32; 2]>,
    /// Displacement, tightness, period, and by vertex how little it swings.
    pub hang: Option<(f32, f32, f32, Vec<f32>)>,
    pub rig: Option<Rigged>,
}

/// Joints, each a distance below the one before, every vertex on one of them.
#[derive(Clone, Default)]
pub struct Rigged {
    pub class: u8,
    pub strand: bool,
    pub rest: Vec<V3>,
    pub parent: Vec<i32>,
    pub cap: Vec<f32>,
    pub drag: Vec<V3>,
    pub none: Vec<V3>,
    pub bone_joint: Vec<i32>,
    pub weights: Vec<[f32; 4]>,
    pub bones: Vec<u16>,
    /// The numbers of its cloth's shape, when it is as wide as a cloak.
    pub sheet: Vec<f32>,
}

pub fn many<T: Copy>(v: &[T]) -> Many<T> {
    Many { at: v.as_ptr(), n: v.len() as i32 }
}

/// What C# has and Rust keeps the address of. A box may not be moved once its address was given away, and this may.
pub struct Lasting<T>(*mut T);

impl<T> Lasting<T> {
    fn new(of: Box<T>) -> Self {
        Self(Box::into_raw(of))
    }
}

impl<T> core::ops::Deref for Lasting<T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: it came out of a box and goes with this.
        unsafe { &*self.0 }
    }
}

impl<T> core::ops::DerefMut for Lasting<T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: as above, and a check changes it only between two calls of the cloth.
        unsafe { &mut *self.0 }
    }
}

impl<T> Drop for Lasting<T> {
    fn drop(&mut self) {
        // SAFETY: as above, and nobody asks the cloth anything after it.
        drop(unsafe { Box::from_raw(self.0) });
    }
}

/// The cloth of a scene, and what it needs of it besides the step's.
#[expect(dead_code, reason = "columns that the cloth reads through its pointers and no check writes")]
pub struct Air {
    pub cloths: Box<Cloths>,
    pub visible: Vec<u8>,
    pub gust: Vec<f32>,
    pub class: Vec<u8>,
    pub mesh: Vec<i32>,
    pub recipe: Vec<i32>,
    pub slot: Vec<i32>,
    pub lo: Vec<V3>,
    pub hi: Vec<V3>,
    pub shape: Vec<*const Shape>,
    pub wind: Lasting<Wind>,
    pub impulses: Lasting<WorldImpulsesCore>,
    pub models: BTreeMap<u32, Rc<Sewn>>,
    /// The places C# gave out in the arena, by what is drawn from each: a part, and the number of its form. And how many there ever were.
    pub ranges: BTreeMap<i32, (i32, u32)>,
    pub given: i32,
    /// It has none to give.
    pub full: bool,
}

impl Air {
    pub fn new(objects: usize, parts: usize) -> Self {
        let (visible, gust, class) = (vec![1u8; objects], vec![0.5f32; objects], vec![0u8; objects]);
        let (mesh, recipe, slot) = (vec![0i32; parts], vec![-1i32; parts], vec![-1i32; parts]);
        let (lo, hi, shape) = (vec![[0.0f32; 3]; parts], vec![[0.0f32; 3]; parts], vec![core::ptr::null::<Shape>(); parts]);
        let (wind, impulses) = (Lasting::new(Wind::calm()), Lasting::new(Box::new(WorldImpulsesCore::new())));
        let at = Place {
            obj_visible: visible.as_ptr(), obj_gust: gust.as_ptr(), obj_class: class.as_ptr(), part_mesh: mesh.as_ptr(), part_recipe: recipe.as_ptr(), part_slot: slot.as_ptr(), part_lo: lo.as_ptr(),
            part_hi: hi.as_ptr(), part_shape: shape.as_ptr(), grid: core::ptr::null(), wind: wind.0, impulses: impulses.0, skinned: |_| true, write, ticks, tick_rate: SECOND,
        };
        let mut cloths = Box::new(Cloths::new(parts, at));
        let v = &mut *cloths.work.view;
        (v.dt, v.enabled, v.auto, v.sway, v.jiggle, v.swing, v.collide, v.skinning, v.wind_owned, v.blasts, v.wakes) = (1.0 / 32.0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1);
        (v.wind_gain, v.tilt, v.cage, v.strand, v.still, v.breeze, v.cloth_gain) = (1.0, 1.0, 1.0, 1.0, 0.01, 0.25, 1.0);
        Self { cloths, visible, gust, class, mesh, recipe, slot, lo, hi, shape, wind, impulses, models: BTreeMap::new(), ranges: BTreeMap::new(), given: 0, full: false }
    }

    /// C# hears what it was told: it gives out places in the arena and takes them back.
    pub fn hears(&mut self) {
        for s in self.cloths.work.said.clone() {
            if s.what == said::TAKE {
                self.given += 1;
                let got = if self.full { Got::NONE } else { Got { range: self.given, recipe: self.given, recipe_gen: 1 } };
                if self.cloths.ranged(s.part as usize, s.form, got) && !self.full {
                    self.recipe[s.part as usize] = got.recipe;
                    self.ranges.insert(got.range, (s.part, s.form));
                }
            } else {
                assert_eq!(self.ranges.remove(&s.got.range), Some((s.part, s.form)), "a place is given back once, by whoever has it");
                if self.recipe[s.part as usize] == s.got.recipe {
                    self.recipe[s.part as usize] = -1;
                }
            }
        }
        self.cloths.heard();
    }

    /// C# is asked what model `id` says of its cloth, which is that none of it swings unless a check said otherwise.
    pub fn state(&mut self, id: u32) {
        let m = self.models.get(&id).cloned().unwrap_or_default();
        let nodes: Vec<NodeIn> = m.nodes.iter().map(|n| NodeIn { turn: n.turn, place: n.place, swings: n.swings.into(), drawn: 1, pad: [0; 2], places: many(&n.places), uv: many(&n.uv) }).collect();
        let hangs: Vec<HangIn> = m.nodes.iter().enumerate().filter_map(|(k, n)| Some((k, n, n.hang.as_ref()?))).map(|(k, n, h)| stated(k as i32, h, n.rig.as_ref())).collect();
        // SAFETY: the models live as long as this does.
        unsafe { self.cloths.state(id, &nodes, &hangs) };
    }
}

fn stated(node: i32, (displacement, tightness, period, holds): &(f32, f32, f32, Vec<f32>), rig: Option<&Rigged>) -> HangIn {
    let none = Rigged::default();
    let r = rig.unwrap_or(&none);
    HangIn {
        node, displacement: *displacement, tightness: *tightness, period: *period, constraints: many(holds), rigged: rig.is_some().into(),
        rig: RigIn {
            class: r.class, shear: 0, strand: r.strand.into(), skinned: 1, columns: 1, segments: r.rest.len() as i32 - 1, omega: 6.0, zeta: 0.35, air: 1.0, cone: 1.2, arm: 1.0, rest_down: [0.0, 0.0, -1.0],
            hang: [0.0, 0.0, -1.0], rest: many(&r.rest), parent: many(&r.parent), cap: many(&r.cap), drag_diag: many(&r.drag), drag_off: many(&r.none), bone_joint: many(&r.bone_joint),
            weights: many(&r.weights), bones: many(&r.bones), sheet: many(&r.sheet),
        },
    }
}

mod air;
mod body;
mod forms;
mod hangs;
mod session;
mod stays;
mod strands;
mod walls;

use crate::alloy::db::posing::Shapes;
use crate::alloy::db::skins::BONES;
use crate::alloy::db::steps::tests::Town;
use crate::alloy::db::transforms::Mat;
use crate::alloy::db::posing::tests::Std;
use crate::alloy::sims::DANGLY_CLASS_SWING;

pub const FRAME: f32 = 1.0 / 32.0;

/// A strip of cloth `n` joints long, each a quarter of a metre below the one before, with two vertices to each.
pub fn strip(n: usize) -> Node {
    let rest: Vec<V3> = (0..n).map(|k| [0.0, 0.0, -0.25 * k as f32]).collect();
    let places: Vec<V3> = rest.iter().flat_map(|&[_, _, z]| [[-0.5, 0.0, z], [0.5, 0.0, z]]).collect();
    let holds = (0..2 * n).map(|v| if v < 2 { 255.0 } else { 0.0 }).collect();
    Node {
        turn: [0.0, 0.0, 0.0, 1.0], swings: true, uv: vec![[0.5; 2]; 2 * n], hang: Some((0.25, 1.0, 1.0, holds)),
        rig: Some(Rigged {
            class: DANGLY_CLASS_SWING, strand: false, parent: (0..n as i32).map(|k| k - 1).collect(), cap: (0..n).map(|k| if k == 0 { 0.0 } else { 0.5 }).collect(), drag: vec![[0.0, 1.0, 0.0]; n],
            none: vec![[0.0; 3]; n], bone_joint: (0..n as i32).collect(), weights: vec![[1.0, 0.0, 0.0, 0.0]; 2 * n], bones: (0..2 * n).flat_map(|v| [(v / 2) as u16, 0, 0, 0]).collect(), sheet: vec![], rest,
        }),
        places, ..Node::default()
    }
}

impl Town {
    /// An object at `at` whose first part is a dummy and whose others are `nodes`, in a model of as many parts that is the same for each of them.
    pub fn hang(&mut self, at: V3, nodes: Vec<Node>) -> u32 {
        let id = self.make(at, nodes.len() + 1);
        let model = self.p.w.part_model(self.x.part(id, 0));
        let mut all: Vec<Node> = core::iter::once(Node::default()).chain(nodes).collect();
        for (k, n) in all.iter_mut().enumerate() {
            // (as its file has it is as it was made)
            let p = self.x.part(id, k);
            (n.place, n.turn) = (self.x.w.part_pos(p), self.x.w.part_rot(p));
        }
        self.air.models.entry(model).or_insert_with(|| Rc::new(Sewn { nodes: all }));
        self.sways(id);
        // it is where it is, and nothing of it swung yet
        self.calls(|s, w| s.settle::<Std>(w, 1.0));
        id
    }

    /// C# finds that there is cloth in the tree of `id`.
    pub fn sways(&mut self, id: u32) {
        let w = self.w();
        self.s.scanned(&w, index(id), true, false, 0);
        self.s.moved(&w, index(id));
    }

    pub fn goes(&mut self, id: u32, to: V3) {
        let p = self.x.part(id, 0);
        self.p.set(self.p.w.part_pos, p, to);
        let w = self.w();
        self.s.moved(&w, index(id));
    }

    pub fn view(&mut self) -> &mut View {
        &mut self.air.cloths.work.view
    }

    /// The matrices of part `p`, none when it has none.
    pub fn bones(&mut self, p: usize) -> Vec<Mat> {
        let Cell { at, n } = self.air.cloths.part(p).map_or(Cell::default(), |h| h.cell);
        let w = self.w();
        cells::matrices(&w, at, n).to_vec()
    }

    pub fn cell(&self, p: usize) -> Cell {
        self.air.cloths.part(p).map_or(Cell::default(), |h| h.cell)
    }

    /// C# gives each form that waits for one the range `1000 + part`.
    pub fn gives_ranges(&mut self) -> Vec<Said> {
        let said = self.air.cloths.work.said.clone();
        for s in said.iter().filter(|s| s.what == said::TAKE) {
            assert!(self.air.cloths.ranged(s.part as usize, s.form, Got { range: 1000 + s.part, recipe: 0, recipe_gen: 1 }));
        }
        self.air.cloths.heard();
        said
    }

    /// The cloth of `id` goes on by `dt`, and nothing else of it does.
    pub fn sways_on(&mut self, id: u32, dt: f32) -> Walked {
        // (the wind of another walk)
        (self.view().dt, self.view().air_frame) = (dt, -1);
        let w = self.w();
        loop {
            match self.air.cloths.walk(&w, index(id), 0, Far::default()) {
                Ok(did) => break did,
                Err(need) => self.states(need.model),
            }
        }
    }
}

/// A row that C# calls too long ends where the table does, and nobody behind it or before it loses anything.
#[test]
fn a_row_of_parts_ends_with_the_table() {
    let mut t = Town::new(4, 16);
    let (one, two) = (t.hang([0.0; 3], vec![strip(3)]), t.hang([4.0, 0.0, 0.0], vec![strip(3)]));
    t.sways_on(one, FRAME);
    t.sways_on(two, FRAME);
    let [(a, p), (b, q)] = [one, two].map(|id| (t.x.part(id, 0), t.x.part(id, 1)));
    assert!(a < b && t.air.cloths.part(p).is_some() && t.air.cloths.part(q).is_some());
    let w = t.w();
    for first in [16, usize::MAX] {
        t.air.cloths.gone(&w, first, usize::MAX);
    }
    assert!(t.air.cloths.part(q).is_some());
    t.air.cloths.gone(&w, b, usize::MAX);
    assert_eq!((t.air.cloths.part(p).is_some(), t.air.cloths.part(q).is_none()), (true, true));
}
