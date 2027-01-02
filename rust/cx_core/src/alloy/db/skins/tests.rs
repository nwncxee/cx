//! What a skinned part is drawn with, by examples small enough to be worked out by hand.

use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;

use super::math::{ONE, inverse, placed};
use super::*;
use crate::alloy::db::steps::ask;
use crate::alloy::db::steps::index;
use crate::alloy::db::steps::tests::{FRAME, Town};
use crate::alloy::db::transforms::{V3, flag};

/// The vertices of a mesh of a check.
#[derive(Default)]
pub struct Cloths {
    pub places: Vec<V3>,
    pub normals: Vec<V3>,
    pub tangents: Vec<[f32; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub bones: Vec<u16>,
}

/// The skin of a node, as C# has it.
#[derive(Default)]
pub struct Skinned {
    pub node: i32,
    pub by_node: bool,
    pub nodes: Vec<i32>,
    pub names: Vec<Name>,
    pub turns: Vec<[f32; 4]>,
    pub places: Vec<V3>,
    pub binds: Vec<Stated>,
    pub mesh: Option<Cloths>,
}

/// What a model says of its bones: of each node its parent, its name and how high it is over that.
#[derive(Default)]
pub struct Worn {
    pub nodes: Vec<(i32, u32, f32)>,
    pub skins: Vec<Skinned>,
    /// Its first node rests a quarter turned about x, and y is where z was.
    pub turned: bool,
}

/// The name of a check's node: with 100 more it is the same one in another case.
pub fn name(n: u32) -> Name {
    Name { spelt: n, same: n % 100 }
}

impl Worn {
    /// A chain of nodes, each one above the one before, as [`Town::make`] makes its parts.
    pub fn chain(names: &[u32]) -> Self {
        Self { nodes: names.iter().enumerate().map(|(k, &n)| (k as i32 - 1, n, if k == 0 { 0.0 } else { 1.0 })).collect(), ..Self::default() }
    }

    pub fn with(mut self, s: Skinned) -> Self {
        self.skins.push(s);
        self
    }

    pub fn state(&self, to: &mut Skins, id: u32) {
        let nodes: Vec<NodeIn> = self.nodes.iter().map(|&(parent, n, up)| NodeIn { parent, name: name(n), scale: 1.0, turn: if self.turned && parent < 0 { [-HALF, 0.0, 0.0, HALF] } else { [0.0, 0.0, 0.0, 1.0] }, place: [0.0, 0.0, up] }).collect();
        let mut found: Vec<Found> = Vec::new();
        for (k, n) in self.nodes.iter().enumerate() {
            // (the first of a name is the one that is found by it)
            if n.1 != 0 && found.iter().all(|f| f.same != name(n.1).same) {
                found.push(Found { same: name(n.1).same, node: k as i32 });
            }
        }
        let skins: Vec<SkinIn> = self.skins.iter().map(|s| {
            let empty = Mesh { places: Many::NONE, normals: Many::NONE, tangents: Many::NONE, weights: Many::NONE, bones: Many::NONE };
            let mesh = s.mesh.as_ref().map_or(empty, |m| Mesh {
                places: Many::of(&m.places), normals: Many::of(&m.normals), tangents: Many::of(&m.tangents), weights: Many::of(&m.weights), bones: Many::of(&m.bones),
            });
            SkinIn {
                node: s.node, by_node: s.by_node.into(), nodes: Many::of(&s.nodes), names: Many::of(&s.names), turns: Many::of(&s.turns), places: Many::of(&s.places), binds: Many::of(&s.binds),
                drawn: s.mesh.is_some().into(), mesh,
            }
        }).collect();
        // SAFETY: whoever makes one keeps it for as long as the town.
        unsafe { to.state(id, &nodes, &found, &skins) };
    }
}

const HALF: f32 = core::f32::consts::FRAC_1_SQRT_2;

fn by_name(node: i32, names: &[u32]) -> Skinned {
    Skinned { node, nodes: vec![-1; names.len()], names: names.iter().map(|&n| name(n)).collect(), ..Skinned::default() }
}

fn by_number(node: i32, nodes: &[i32]) -> Skinned {
    Skinned { node, nodes: nodes.to_vec(), ..Skinned::default() }
}

/// An object of model `m`, whose skins are laid with the next frame.
pub fn make(t: &mut Town, m: &Rc<Worn>) -> u32 {
    let model = t.bones.iter().find(|b| Rc::ptr_eq(b.1, m)).map(|b| *b.0);
    let model = model.unwrap_or_else(|| t.p.chain(&m.nodes.iter().map(|n| n.1).collect::<Vec<_>>()));
    t.bones.insert(model, m.clone());
    let id = t.make([0.0; 3], m.nodes.len());
    is_of(t, id, model, m);
    id
}

/// The parts that `id` has are those of model `m`.
pub fn is_of(t: &mut Town, id: u32, model: u32, m: &Worn) {
    t.p.set(t.p.w.obj_model, index(id), model);
    for (k, &(up, _, high)) in m.nodes.iter().enumerate() {
        let p = t.x.part(id, k);
        t.x.set(t.x.w.part_obj, p, id);
        t.x.set(t.x.w.part_rot, p, [0.0, 0.0, 0.0, 1.0]);
        t.x.set(t.x.w.part_scale, p, 1.0);
        t.p.set(t.p.w.part_model, p, model);
        t.p.set(t.p.w.part_node, p, k as i32);
        t.p.set(t.p.w.part_merged, p, 0);
        t.x.set(t.x.w.part_parent, p, if up < 0 { -1 } else { (p - k) as i32 + up });
        t.x.set(t.x.w.part_pos, p, [0.0, 0.0, high]);
        (t.seen[p], t.base[p]) = (1, -1);
    }
    t.skinned(id, !m.skins.is_empty());
}

/// As when somebody puts `piece` on.
pub fn wear(t: &mut Town, piece: u32, on: u32, k: usize) {
    t.wear(piece, on, k);
    let w = t.w();
    t.s.moved(&w, index(piece));
    t.s.sew_due(&w, piece);
}

/// The palette that part `k` of `id` has, and which slot.
pub fn palette(t: &mut Town, id: u32, k: usize) -> Option<(usize, View64)> {
    let at = usize::try_from(t.base[t.x.part(id, k)]).ok()?;
    assert_eq!(at % BONES, 0);
    Some((at / BONES, *t.poses.solve(at / BONES).expect("a slot").as_matrices()))
}

/// How high over where it lies in its mesh the vertex is held that hangs on slot `b` alone.
fn lifted(t: &mut Town, id: u32, k: usize, b: usize) -> f32 {
    palette(t, id, k).expect("a palette").1[b][14]
}

fn moves(t: &mut Town, id: u32, k: usize, up: f32) {
    let p = t.x.part(id, k);
    t.x.set(t.x.w.part_pos, p, [0.0, 0.0, up]);
    let w = t.w();
    t.s.moved(&w, index(id));
}

/// Slots that somebody of the scene has.
pub fn taken(t: &Town) -> usize {
    (0..t.base.len()).filter(|&s| t.poses.owner_of(s) == OWNER).count()
}

#[test]
fn bones_told_by_number_are_the_wearers_own() {
    let m = Rc::new(Worn::chain(&[2, 3, 4]).with(by_number(0, &[1, 2, -1, 9])));
    let mut t = Town::new(8, 32);
    let id = make(&mut t, &m);
    t.frame(FRAME);
    assert_eq!(palette(&mut t, id, 0), Some((0, [ONE; BONES])), "at rest nothing moves");
    assert_eq!((t.base[t.x.part(id, 1)], t.skins.view.palettes, t.skins.view.named), (-1, 1, 0));
    moves(&mut t, id, 1, 3.0);
    t.frame(FRAME);
    assert_eq!([0, 1, 2, 3].map(|b| lifted(&mut t, id, 0, b)), [2.0, 2.0, 0.0, 0.0]);
    let p = t.x.part(id, 0);
    assert_eq!([0, 1, 2, 3, 4].map(|b| t.skins.bone_at(p, b).map(|b| b.0)), [Some(p as i32 + 1), Some(p as i32 + 2), Some(-1), Some(-1), None]);
    // a part of another model is none of its nodes
    t.p.set(t.p.w.part_model, p + 2, 99);
    t.skins.tree(index(id));
    moves(&mut t, id, 1, 3.0);
    t.frame(FRAME);
    assert_eq!([0, 1].map(|b| t.skins.bone_at(p, b).unwrap().0), [p as i32 + 1, -1]);
}

/// The file has binds for its first two nodes alone, and the third is no bone for that.
#[test]
fn a_node_without_a_bind_is_no_bone() {
    let m = Rc::new(Worn::chain(&[2, 3, 4]).with(Skinned { turns: vec![[0.0, 0.0, 0.0, 1.0]; 2], places: vec![[0.0, 0.0, -2.0]; 2], ..by_number(0, &[1, 2]) }));
    let mut t = Town::new(8, 32);
    let id = make(&mut t, &m);
    t.frame(FRAME);
    let p = t.x.part(id, 0);
    assert_eq!([0, 1].map(|b| t.skins.bone_at(p, b).unwrap().0), [p as i32 + 1, -1]);
    assert_eq!([0, 1].map(|b| lifted(&mut t, id, 0, b)), [-1.0, 0.0]);
}

#[test]
fn a_map_by_node_is_of_whom_it_is_worn_by() {
    // (the glove says of the body's second node that it is its slot 0, and of its first that it is its slot 1)
    let glove = Rc::new(Worn::chain(&[7]).with(Skinned { by_node: true, nodes: vec![1, 0, -1], turns: vec![[0.0, 0.0, 0.0, 1.0]; 2], places: vec![[0.0; 3], [0.0, 0.0, 0.5]], ..by_number(0, &[]) }));
    let body = Rc::new(Worn::chain(&[2, 3, 4]));
    let mut t = Town::new(8, 32);
    let (b, g) = (make(&mut t, &body), make(&mut t, &glove));
    wear(&mut t, g, b, 2);
    t.frame(FRAME);
    let (at, second) = (t.x.part(g, 0), t.x.part(b, 1));
    assert_eq!(t.skins.bone_at(at, 0).unwrap().0, second as i32);
    t.p.set(t.p.w.part_node, second, 7);
    t.skins.tree(index(b));
    moves(&mut t, b, 2, 1.0);
    t.frame(FRAME);
    assert_eq!(t.skins.bone_at(at, 0).unwrap().0, -1, "the tree was made anew where it was, and has no such node");
    t.p.set(t.p.w.part_node, second, 1);
    t.skins.tree(index(b));
    moves(&mut t, b, 2, 1.0);
    t.frame(FRAME);
    // it lies two over the body's first and one over its second part
    assert_eq!([0, 1].map(|s| lifted(&mut t, g, 0, s)), [0.5 + 1.0 - 2.0, -2.0]);
    t.x.leaves(g);
    t.x.set(t.x.w.obj_seam_flags, index(g), 0);
    let w = t.w();
    t.s.moved(&w, index(g));
    t.frame(FRAME);
    assert_eq!([0, 1].map(|s| lifted(&mut t, g, 0, s)), [0.0, 0.0], "by itself it has one node, which is bound to where it is");
    let p = t.x.part(g, 0) as i32;
    assert_eq!([0, 1].map(|s| t.skins.bone_at(p as usize, s).unwrap().0), [-1, p]);
}

#[test]
fn bones_told_by_name_are_looked_for_on_whoever_wears_it() {
    let body = Rc::new(Worn::chain(&[2, 3, 4]));
    let glove = Rc::new(Worn::chain(&[5, 3]).with(by_name(0, &[103, 5, 101, 66, 0])));
    let mut t = Town::new(8, 32);
    let (b, g) = (make(&mut t, &body), make(&mut t, &glove));
    wear(&mut t, g, b, 2);
    t.frame(FRAME);
    let (on, own, at) = (t.x.part(b, 0) as i32, t.x.part(g, 0) as i32, t.x.part(g, 0));
    assert_eq!([0, 1, 2, 3, 4].map(|s| t.skins.bone_at(at, s).unwrap().0), [on + 1, own, on, -1, -1], "the body's before its own, whatever the case; the root; nobody's; none");
    assert_eq!((t.skins.view.named, t.skins.view.lost), (2, 1), "no name at all is not one that was lost");
    assert_eq!(palette(&mut t, g, 0), Some((0, [ONE; BONES])));
    moves(&mut t, b, 1, 1.5);
    t.frame(FRAME);
    let p = palette(&mut t, g, 0).unwrap().1;
    assert_eq!([0, 1, 2].map(|s| placed([0.0; 3], &p[s])[2]), [0.0, 0.0, -0.5], "the hand went up, and the glove with it; what hangs on the root stayed");
    assert_eq!(t.skins.view.lost, 1, "the table is made once");
    // on another part it rests elsewhere, and so it is bound anew
    t.x.rides(g, b, 1, 0);
    let w = t.w();
    t.s.moved(&w, index(g));
    t.frame(FRAME);
    assert_eq!(([0, 1, 2].map(|s| t.skins.bone_at(at, s).unwrap().1[14]), t.skins.view.lost), ([0.0, 0.0, 1.0], 2));
}

/// A bind that the file states is kept, and one it does not state is worked out of how both lie at rest.
#[test]
fn a_bind_is_the_files_when_it_has_one() {
    let mut up = ONE;
    up[14] = 7.0;
    let m = Rc::new(Worn::chain(&[2, 3]).with(Skinned { binds: vec![Stated { there: 1, bind: up }, Stated { there: 0, bind: up }], ..by_name(0, &[3, 3, 3]) }));
    let mut t = Town::new(8, 32);
    let id = make(&mut t, &m);
    moves(&mut t, id, 1, 4.0);
    t.frame(FRAME);
    assert_eq!([0, 1, 2].map(|b| lifted(&mut t, id, 0, b)), [11.0, 3.0, 3.0]);
}

#[test]
fn another_tree_has_other_bones() {
    let (body, other) = (Rc::new(Worn::chain(&[2, 3])), Rc::new(Worn::chain(&[3, 2])));
    let glove = Rc::new(Worn::chain(&[5]).with(by_name(0, &[3])));
    let mut t = Town::new(8, 32);
    let (b, spare, g) = (make(&mut t, &body), make(&mut t, &other), make(&mut t, &glove));
    wear(&mut t, g, b, 0);
    t.frame(FRAME);
    let at = t.x.part(g, 0);
    assert_eq!(t.skins.bone_at(at, 0).unwrap().0, t.x.part(b, 1) as i32);
    // the body is of the other model from now on, with its parts in the rows that those before them had
    let model = t.p.w.obj_model(index(spare));
    is_of(&mut t, b, model, &other);
    t.skins.tree(index(b));
    let w = t.w();
    t.s.moved(&w, index(b));
    t.frame(FRAME);
    assert_eq!(t.skins.bone_at(at, 0).unwrap().0, t.x.part(b, 0) as i32);
}

#[test]
fn who_is_not_seen_has_no_palette() {
    let m = Rc::new(Worn::chain(&[2, 3]).with(by_number(0, &[1])).with(by_number(1, &[0])));
    let mut t = Town::new(8, 32);
    let id = make(&mut t, &m);
    let parts = [0, 1].map(|k| t.x.part(id, k));
    let again = |t: &mut Town| {
        let w = t.w();
        t.s.moved(&w, index(id));
        t.frame(FRAME);
        (parts.map(|p| t.base[p]), taken(t))
    };
    assert_eq!(again(&mut t), ([0, 64], 2));
    t.seen[parts[0]] = 0;
    assert_eq!(again(&mut t), ([-1, 64], 1));
    t.p.set(t.p.w.part_merged, parts[1], 1);
    assert_eq!(again(&mut t), ([-1, -1], 0));
    t.seen[parts[0]] = 1;
    assert_eq!(again(&mut t), ([0, -1], 1), "the slot is free for the next");
    // what cloth has put there is cloth's
    t.base[parts[1]] = 77;
    t.air.cloths.cut(parts[1], 8);
    let w = t.w();
    parts.iter().for_each(|&p| t.skins.bare(&w, p));
    assert_eq!((parts.map(|p| t.base[p]), taken(&t)), ([-1, 77], 0));
    assert!(t.skins.tables.iter().all(Option::is_none) && t.skins.spare.len() == 2);
}

#[test]
fn a_flat_part_has_no_palette() {
    let m = Rc::new(Worn::chain(&[2, 3]).with(by_number(0, &[1])));
    let mut t = Town::new(8, 32);
    let id = make(&mut t, &m);
    t.frame(FRAME);
    assert_eq!((t.base[t.x.part(id, 0)], taken(&t)), (0, 1));
    let p = t.x.part(id, 0);
    t.x.set(t.x.w.part_scale, p, 0.0);
    let w = t.w();
    t.s.moved(&w, index(id));
    t.frame(FRAME);
    assert_eq!((t.base[p], taken(&t), t.skins.view.no_bind), (-1, 0, 1));
}

#[test]
fn nothing_is_taken_while_somebody_reads() {
    let m = Rc::new(Worn::chain(&[2, 3]).with(by_number(0, &[1])));
    let mut t = Town::new(8, 32);
    let first = make(&mut t, &m);
    t.frame(FRAME);
    t.skins.view.quiet = 0;
    let late = [make(&mut t, &m), make(&mut t, &m)];
    moves(&mut t, first, 1, 2.0);
    t.frame(FRAME);
    assert_eq!((lifted(&mut t, first, 0, 0), taken(&t), t.skins.view.no_slot, t.skins.view.no_slot_said), (1.0, 1, 2, 1), "who has one is moved as ever");
    t.skins.view.quiet = 1;
    for id in late {
        moves(&mut t, id, 1, 2.0);
    }
    t.frame(FRAME);
    assert_eq!((taken(&t), late.map(|id| lifted(&mut t, id, 0, 0))), (3, [1.0; 2]));
}

/// A session has so many slots and no more. Who finds none is counted as that, and the bones he lacks are not looked for.
#[test]
#[cfg_attr(miri, ignore = "takes every slot there is")]
fn who_finds_no_slot_is_counted_once() {
    let m = Rc::new(Worn::chain(&[2, 3]).with(by_name(0, &[3, 77])));
    let mut t = Town::new(8, 32);
    let all: Vec<usize> = core::iter::from_fn(|| t.poses.take(-2)).collect();
    let id = make(&mut t, &m);
    t.frame(FRAME);
    let counts = |t: &Town| (t.skins.view.no_slot, t.skins.view.lost, t.skins.view.no_bind, t.skins.view.palettes);
    assert_eq!(counts(&t), (1, 0, 0, 0));
    t.poses.give(all[all.len() / 2]);
    moves(&mut t, id, 1, 2.0);
    t.frame(FRAME);
    assert_eq!((counts(&t), palette(&mut t, id, 0).map(|p| p.0)), ((1, 1, 0, 1), Some(all[all.len() / 2])));
}

/// A palette has 64; who was in the slot before leaves nothing behind.
#[test]
fn what_lies_behind_the_bones_stays_where_it_is() {
    let wide = Rc::new(Worn::chain(&[2, 3]).with(by_number(0, &[1; 70])));
    let slim = Rc::new(Worn::chain(&[2, 3]).with(by_number(0, &[1; 2])));
    let mut t = Town::new(8, 32);
    let a = make(&mut t, &wide);
    moves(&mut t, a, 1, 3.0);
    t.frame(FRAME);
    let at = t.x.part(a, 0);
    assert!(palette(&mut t, a, 0).unwrap().1.iter().all(|m| m[14] == 2.0));
    t.skins.tree(index(a));
    moves(&mut t, a, 1, 3.0);
    t.frame(FRAME);
    assert_eq!(t.skins.tables[at].as_ref().unwrap().more.len(), 6, "it was made twice, and has them once");
    assert_eq!((t.skins.bone_at(at, 69).unwrap().0, t.skins.bone_at(at, 70)), (at as i32 + 1, None));
    let w = t.w();
    t.skins.bare(&w, at);
    t.drop(a);
    let b = make(&mut t, &slim);
    moves(&mut t, b, 1, 3.0);
    t.frame(FRAME);
    let (slot, p) = palette(&mut t, b, 0).unwrap();
    assert_eq!((slot, [p[0][14], p[1][14]]), (0, [2.0; 2]));
    assert!(p[2..].iter().all(|m| *m == ONE));
}

/// A ring of four, each over the middle of the one before, on `bone`; `turn` is where it shines to.
fn ring(node: i32, names: &[u32], bone: u16, up: f32, turn: V3) -> Skinned {
    let places = [[0.0, 0.0, up], [1.0, 0.0, up], [1.0, 1.0, up], [0.0, 5.0, 5.0 + up]].to_vec();
    let bones = (0..4).flat_map(|_| [bone, 0, 0, 0]).collect();
    Skinned { mesh: Some(Cloths { places, normals: vec![turn; 4], tangents: vec![[1.0, 0.0, 0.0, -1.0]; 4], weights: vec![[1.0, 0.0, 0.0, 0.0]; 4], bones }), ..by_name(node, names) }
}

fn dressed(t: &mut Town, [body, top]: [&Rc<Worn>; 2], k: usize) -> [u32; 2] {
    let (b, g) = (make(t, body), make(t, top));
    wear(t, g, b, k);
    [b, g]
}

/// The top's ring lies on the body's: three vertices are one, and the fourth is not. What the body's hangs on, the top's does from then on.
#[test]
fn what_lies_in_one_place_at_rest_stays_together() {
    let body = Rc::new(Worn::chain(&[2, 3, 4]).with(ring(0, &[3, 4], 0, 1.0, [0.0, 0.0, 1.0])));
    let mut top = ring(0, &[4, 103], 0, 0.0, [0.0, 0.6, 0.8]);
    top.mesh.as_mut().unwrap().places[3] = [9.0; 3];
    let top = Rc::new(Worn::chain(&[5]).with(top));
    let mut t = Town::new(8, 32);
    let [b, g] = dressed(&mut t, [&body, &top], 1);
    t.frame(FRAME);
    assert_eq!((t.skins.view.creatures, t.skins.view.vertices, t.skins.view.refused), (1, 6, 0), "three of each shine alike now");
    let (pb, pg) = (t.x.part(b, 0), t.x.part(g, 0));
    let c = t.skins.sewn[pg].as_ref().expect("it was sewn");
    assert_eq!(c.names[..], [name(4), name(103)]);
    assert!(t.skins.sewn[pb].is_some());
    moves(&mut t, b, 2, 4.0);
    moves(&mut t, b, 1, 2.0);
    t.frame(FRAME);
    let p = palette(&mut t, g, 0).unwrap().1;
    assert_eq!([p[0][14], p[1][14]], [3.0, 0.0], "each slot is the bone it was");
    // what was worn goes, and what the other had of it with it
    let w = t.w();
    t.s.sew_due(&w, b);
    t.x.leaves(g);
    t.x.set(t.x.w.obj_seam_flags, index(g), 0);
    t.p.set(t.p.w.piece_head, index(b), 0);
    t.frame(FRAME);
    assert!(t.skins.sewn[pb].is_none());
    assert!(t.skins.unsew(pg) && !t.skins.unsew(pg));
}

/// What [`Skins::sew`] hands over, before C# takes it.
fn sewn(t: &mut Town, root: u32) -> Vec<(i32, Vec<V3>, Vec<[f32; 4]>, Vec<[f32; 4]>, Vec<u16>, Vec<Name>)> {
    let w = t.w();
    while let Err(n) = t.skins.sew(&w, root) {
        t.bones[&n.model].clone().state(&mut t.skins, n.model);
    }
    // SAFETY: they are good until it is answered.
    unsafe { t.skins.out.iter().map(|s| (s.part, s.normals.all().to_vec(), s.tangents.all().to_vec(), s.weights.all().to_vec(), s.bones.all().to_vec(), s.names.all().to_vec())).collect() }
}

#[test]
fn one_vertex_hangs_and_shines_as_the_other() {
    let body = Rc::new(Worn::chain(&[2, 3, 4]).with(ring(0, &[3, 4], 1, 1.0, [0.0, 0.0, 1.0])));
    let top = Rc::new(Worn::chain(&[5]).with(ring(0, &[3], 0, 0.0, [0.0, 0.0, 1.0])));
    let mut t = Town::new(8, 32);
    let [b, g] = dressed(&mut t, [&body, &top], 1);
    let found = sewn(&mut t, b);
    let [(part, normals, tangents, weights, bones, names)] = &found[..] else { panic!("one piece is another than its file's: {found:?}") };
    assert_eq!((*part, normals.len(), tangents.len()), (t.x.part(g, 0) as i32, 0, 0), "it shines as it did");
    assert_eq!((&weights[..], &names[..]), (&[[1.0, 0.0, 0.0, 0.0]; 4][..], &[name(3), name(4)][..]));
    assert_eq!(bones[..], [1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0], "a bone that it had not got a slot of its own");
    // an edge stays one, though what makes it hangs together
    let edge = Rc::new(Worn::chain(&[5]).with(ring(0, &[3], 0, 0.0, [0.0, 1.0, 0.0])));
    let [b, _] = dressed(&mut t, [&body, &edge], 1);
    let found = sewn(&mut t, b);
    assert_eq!((found.len(), found[0].1.len(), t.skins.weave.edges, t.skins.weave.gaps, t.skins.weave.lines), (1, 0, 8, 4, 0));
    // a little turned they meet in the middle, and the tangent lies in the new plane
    let bent = Rc::new(Worn::chain(&[5]).with(ring(0, &[4], 0, 0.0, [0.6, 0.0, 0.8])));
    let [b, _] = dressed(&mut t, [&body, &bent], 1);
    let found = sewn(&mut t, b);
    assert_eq!((found.len(), t.skins.weave.lines, t.skins.weave.gaps), (2, 8, 0));
    for (_, normals, tangents, weights, ..) in &found {
        let (n, t) = (normals[0], tangents[0]);
        assert!(weights.is_empty() && (n[0] - 0.316_227_8).abs() < 1e-6 && (n[2] - 0.948_683_3).abs() < 1e-6, "{n:?}");
        assert!((n[0] * t[0] + n[1] * t[1] + n[2] * t[2]).abs() < 1e-6 && t[3] == -1.0);
    }
}

#[test]
fn whoever_wears_too_much_is_left_as_he_is() {
    let body = Rc::new(Worn::chain(&[2, 3]).with(ring(0, &[3], 0, 1.0, [0.0, 0.0, 1.0])));
    let top = Rc::new(Worn::chain(&[5]).with(ring(0, &[3], 0, 0.0, [0.0, 0.6, 0.8])));
    let mut t = Town::new(64, 128);
    let b = make(&mut t, &body);
    for _ in 1..weave::PARTS {
        let g = make(&mut t, &top);
        wear(&mut t, g, b, 1);
    }
    t.frame(FRAME);
    assert_eq!((t.skins.view.creatures, t.skins.view.refused), (1, 0), "as many as there may be");
    let g = make(&mut t, &top);
    wear(&mut t, g, b, 1);
    t.frame(FRAME);
    assert_eq!((t.skins.view.creatures, t.skins.view.refused, t.skins.view.sewn_said), (1, 1, 2));
    assert!(t.skins.sewn.iter().all(Option::is_none));
    // one that lies nowhere at all at rest is left out, and the others are sewn
    let mut flat = Worn::chain(&[5]).with(ring(0, &[3], 0, 0.0, [0.0, 0.0, 1.0]));
    flat.skins[0].mesh.as_mut().unwrap().weights.pop();
    let (flat, b) = (Rc::new(flat), make(&mut t, &body));
    for m in [&flat, &top] {
        let g = make(&mut t, m);
        wear(&mut t, g, b, 1);
    }
    t.frame(FRAME);
    assert_eq!((t.skins.view.creatures, t.skins.view.refused), (2, 2));
    // C# has no room for it
    let sewn = t.skins.sewn.iter().flatten().count();
    (t.full, t.skins.pieces) = (true, 0);
    dressed(&mut t, [&body, &top], 1);
    t.frame(FRAME);
    assert_eq!((t.skins.view.creatures, t.skins.pieces, t.skins.sewn.iter().flatten().count()), (3, 0, sewn));
}

/// What the file states of a bind goes along to the other piece, as seen from there; so does the turn of a piece that rests turned. Shares are
/// made to add up, and a bone that has one of nought holds nothing.
#[test]
fn a_bind_goes_along_with_the_bone() {
    let mut up = ONE;
    up[14] = -2.0;
    let mut ours = ring(0, &[3, 4, 2], 0, 1.0, [0.0, 0.0, 1.0]);
    ours.binds = vec![Stated { there: 1, bind: up }, Stated { there: 0, bind: ONE }, Stated { there: 0, bind: ONE }];
    let m = ours.mesh.as_mut().unwrap();
    (m.weights, m.bones) = (vec![[0.5, 0.25, 0.0, 0.0]; 4], [0, 1, 2, 2].repeat(4));
    let body = Rc::new(Worn::chain(&[2, 3, 4]).with(ours));
    // (the same name, which it has with another bind)
    let mut theirs = ring(0, &[3], 0, 0.0, [0.0, 0.0, 1.0]);
    let m = theirs.mesh.as_mut().unwrap();
    // at rest y is z and z is -y
    m.places.iter_mut().for_each(|p| *p = [p[0], -p[2], p[1]]);
    m.normals = vec![[0.0, -0.8, 0.6]; 4];
    let top = Rc::new(Worn { turned: true, ..Worn::chain(&[5]).with(theirs) });
    let mut t = Town::new(8, 32);
    let [b, g] = dressed(&mut t, [&body, &top], 1);
    let found = sewn(&mut t, b);
    let top = found.iter().find(|f| f.0 == t.x.part(g, 0) as i32).expect("it was sewn");
    assert_eq!((&top.5[..], &top.4[..4]), (&[name(3), name(3), name(4)][..], &[1, 2, 0, 0][..]));
    assert!((top.3[0][0] - 2.0 / 3.0).abs() < 1e-6 && (top.3[0][1] - 1.0 / 3.0).abs() < 1e-6 && top.3[0][2..] == [0.0; 2]);
    // both are turned to the middle of the two, each as it lies itself
    let ours = found.iter().find(|f| f.0 != top.0).expect("and the other").1[0];
    let n = top.1[0];
    assert!((ours[1] - n[2]).abs() < 1e-6 && (ours[2] + n[1]).abs() < 1e-6 && ours[1] > 0.3 && ours[2] > 0.9, "{ours:?} {n:?}");
    let binds = unsafe { t.skins.out.iter().find(|s| s.part == top.0).unwrap().binds.all() };
    assert_eq!(binds.iter().map(|b| b.there).collect::<Vec<_>>(), [0, 1, 0]);
    // what it holds it holds where the body's own vertex is held: the top rests one higher than the body
    let places = unsafe { t.skins.weave.pieces[1].mesh.places.all() };
    let (at, own) = (placed(places[0], &binds[1].bind), placed([0.0, 0.0, 1.0], &up));
    assert!((0..3).all(|k| (at[k] - own[k]).abs() < 1e-6), "{at:?} {own:?}");
}

/// A name that two nodes have tells only the first of them, and one that hung on the other would stay behind.
#[test]
fn bones_told_by_number_are_sewn_by_their_names() {
    let mesh = |up| ring(0, &[], 0, up, [0.0, 0.0, 1.0]).mesh;
    let top = Rc::new(Worn::chain(&[5]).with(ring(0, &[3], 0, 0.0, [0.0, 0.0, 1.0])));
    let of = |names: &[u32]| Rc::new(Worn::chain(names).with(Skinned { mesh: mesh(1.0), ..by_number(0, &[2]) }));
    let mut t = Town::new(16, 64);
    let [b, g] = dressed(&mut t, [&of(&[2, 3, 4]), &top], 1);
    let found = sewn(&mut t, b);
    assert_eq!((found.len(), found[0].0, &found[0].5[..]), (1, t.x.part(g, 0) as i32, &[name(3), name(4)][..]));
    let [b, _] = dressed(&mut t, [&of(&[2, 4, 104]), &top], 1);
    assert_eq!((sewn(&mut t, b).len(), t.skins.view.refused), (0, 1));
}

#[test]
fn a_frame_sews_no_longer_than_it_may() {
    let body = Rc::new(Worn::chain(&[2, 3]).with(ring(0, &[3], 0, 1.0, [0.0, 0.0, 1.0])));
    let top = Rc::new(Worn::chain(&[5]).with(ring(0, &[3], 0, 0.0, [0.0, 0.6, 0.8])));
    let mut t = Town::new(16, 64);
    t.skins.view.budget_ns = 0;
    for _ in 0..3 {
        dressed(&mut t, [&body, &top], 1);
    }
    let after = [0; 4].map(|_| {
        t.frame(FRAME);
        (t.skins.view.creatures, t.skins.view.deferred)
    });
    assert_eq!(after, [(1, 2), (2, 3), (3, 3), (3, 3)], "one a frame, and each in its turn");
}

/// The top's ring hangs on a bone of its own, which the body does not have: it is the body's bone that both hang on, though the top's has more.
#[test]
fn nobody_hangs_on_a_bone_that_he_does_not_have() {
    let body = Rc::new(Worn::chain(&[2, 3]).with(ring(0, &[3], 0, 1.0, [0.0, 0.0, 1.0])));
    let mut own = ring(0, &[8, 3], 0, 0.0, [0.0, 0.0, 1.0]);
    let m = own.mesh.as_mut().unwrap();
    (m.weights, m.bones) = (vec![[0.5, 0.5, 0.0, 0.0]; 4], [0, 1, 0, 0].repeat(4));
    let top = Rc::new(Worn::chain(&[5, 8]).with(own));
    let mut t = Town::new(8, 32);
    let [b, g] = dressed(&mut t, [&body, &top], 1);
    let found = sewn(&mut t, b);
    let [(part, _, _, weights, bones, _)] = &found[..] else { panic!("{found:?}") };
    assert_eq!((*part, weights[0], bones[..4].to_vec()), (t.x.part(g, 0) as i32, [1.0, 0.0, 0.0, 0.0], vec![1, 0, 0, 0]));
    // and when nobody has one that all know, each keeps its own
    let bare = Rc::new(Worn::chain(&[2, 3]).with(ring(0, &[77], 0, 1.0, [0.0, 0.0, 1.0])));
    let [b, _] = dressed(&mut t, [&bare, &top], 1);
    assert_eq!((sewn(&mut t, b).len(), t.skins.view.refused), (0, 0));
    let mut bent = ring(0, &[8], 0, 0.0, [0.6, 0.0, 0.8]);
    bent.mesh.as_mut().unwrap().tangents.clear();
    let bent = Rc::new(Worn::chain(&[5, 8]).with(bent));
    let bare = Rc::new(Worn::chain(&[2, 3]).with(ring(0, &[77], 0, 1.0, [0.0, 0.0, 1.0])));
    let [b, _] = dressed(&mut t, [&bare, &bent], 1);
    let found = sewn(&mut t, b);
    assert!(found.len() == 2 && found.iter().all(|f| f.1.len() == 4 && f.3.is_empty() && f.4.is_empty()), "but they shine alike: {found:?}");
}

/// A palette has room for so many bones: the one that sewing adds may be the last of them, and when there is none left the seam stays.
#[test]
fn a_sewn_piece_may_need_every_bone_there_is() {
    let body = Rc::new(Worn::chain(&[2, 3]).with(ring(0, &[3], 0, 1.0, [0.0, 0.0, 1.0])));
    for (own, bones) in [(BONES - 1, Some(BONES)), (BONES, None)] {
        let names: Vec<u32> = (5..5 + own as u32).collect();
        let top = Rc::new(Worn::chain(&[5]).with(ring(0, &names, 0, 0.0, [0.0, 0.0, 1.0])));
        let mut t = Town::new(8, 32);
        let [b, g] = dressed(&mut t, [&body, &top], 1);
        let found = sewn(&mut t, b);
        assert_eq!(found.iter().map(|f| (f.0, f.5.len(), f.4[0])).collect::<Vec<_>>(), bones.map(|n| (t.x.part(g, 0) as i32, n, n as u16 - 1)).into_iter().collect::<Vec<_>>());
    }
}

/// A top that is due for sewing by itself, as one is that was taken for the body of what hangs deep down on it, has its turn after the body had it.
#[test]
fn what_is_put_on_does_not_take_its_seam_apart() {
    let body = Rc::new(Worn::chain(&[2, 3]).with(ring(0, &[3], 0, 1.0, [0.0, 0.0, 1.0])));
    let top = Rc::new(Worn::chain(&[5]).with(ring(0, &[3], 0, 0.0, [0.0, 0.6, 0.8])));
    let mut t = Town::new(16, 64);
    for first in [false, true] {
        let made = if first { [&top, &body].map(|m| make(&mut t, m)) } else { [&body, &top].map(|m| make(&mut t, m)) };
        let (b, g) = if first { (made[1], made[0]) } else { (made[0], made[1]) };
        let w = t.w();
        t.s.sew_due(&w, g);
        wear(&mut t, g, b, 1);
        t.frame(FRAME);
        t.frame(FRAME);
        let parts = [b, g].map(|id| t.x.part(id, 0));
        assert!(parts.iter().all(|&p| t.skins.sewn[p].is_some()), "the top was made first: {first}");
    }
    let had = t.skins.view.creatures;
    t.frame(FRAME);
    assert_eq!(t.skins.view.creatures, had, "and that is the end of it");

    // the body is not due itself: the top's being due is the body's from now on
    let (b, g) = (make(&mut t, &body), make(&mut t, &top));
    t.frame(FRAME);
    wear(&mut t, g, b, 1);
    t.sews(b, false);
    t.sews(g, true);
    t.frame(FRAME);
    t.frame(FRAME);
    assert!([b, g].map(|id| t.x.part(id, 0)).iter().all(|&p| t.skins.sewn[p].is_some()));
}

/// A bone, a slot and a part that are not whose they should be, each found as what it is.
#[test]
fn the_audit_finds_what_is_anothers() {
    let m = Rc::new(Worn::chain(&[2, 3]).with(by_name(0, &[3])));
    let mut t = Town::new(8, 32);
    let [a, b] = [make(&mut t, &m), make(&mut t, &m)];
    t.frame(FRAME);
    let (p, q) = (t.x.part(a, 0), t.x.part(b, 0));
    let found = |t: &mut Town| {
        let w = t.w();
        t.s.audit_all(&w);
        t.audited()
    };
    assert_eq!(found(&mut t), []);
    let was = core::mem::replace(&mut t.skins.tables[p].as_mut().unwrap().bones[0], q as i32 + 1);
    assert_eq!(found(&mut t), [(9, 1)]);
    t.skins.tree(index(a));
    assert_eq!(found(&mut t), [], "it is looked up anew");
    t.skins.tables[p].as_mut().unwrap().bones[0] = was;
    let slot = t.base[p] as usize / BONES;
    t.poses.give(slot);
    assert_eq!(found(&mut t), [(8, 1)]);
    t.air.cloths.cut(p, 2);
    assert_eq!(found(&mut t), [(11, 1)], "as a skin's it is not looked at, but no cloth hangs there");
    t.drop(b);
    assert_eq!(found(&mut t), [(7, 1), (11, 1)]);
}

/// C# may not know the models of several any more: each is asked for once, and they have no skin.
#[test]
fn models_nobody_states_are_not_asked_for_in_turn() {
    let m = [&[2, 3][..], &[5], &[6]].map(|names| Rc::new(Worn::chain(names).with(ring(0, &[3], 0, 0.0, [0.0, 0.0, 1.0]))));
    let mut t = Town::new(8, 32);
    let [b, g] = dressed(&mut t, [&m[0], &m[1]], 1);
    let hat = make(&mut t, &m[2]);
    wear(&mut t, hat, b, 1);
    let of = [b, g, hat].map(|id| t.p.w.obj_model(index(id)));
    let w = t.w();
    let none = |t: &mut Town, call: &mut dyn FnMut(&mut Skins) -> Result<bool, Need>| {
        let mut asked = vec![];
        while let Err(n) = call(&mut t.skins) {
            t.skins.wants(n);
            asked.push(n.model);
            assert!(asked.len() < 8, "it asks without end: {asked:?}");
        }
        asked.sort_unstable();
        asked
    };
    assert_eq!(none(&mut t, &mut |s| s.sew(&w, b)), of);
    assert_eq!(none(&mut t, &mut |s| s.sew(&w, b)), of, "and the next time again");
    // one who is known himself, and nobody around him
    m[2].state(&mut t.skins, of[2]);
    t.x.settle();
    let (part, mut to) = (t.x.part(hat, 0), Palette([0; BONES * 16]));
    assert_eq!(none(&mut t, &mut |s| s.ask(&w, part, &mut to)), of[..1]);
    // who waits for that holds no slot meanwhile: the next that is taken is the first there is
    assert_eq!(t.skins.lay(&w, index(hat), &mut 0).map_err(|n| n.model), Err(of[0]));
    assert_eq!(t.poses.take(-2), Some(0));
}

/// What C# did not know when it was asked it is asked for with the next that is laid, and a model it states late gives its skin then.
#[test]
fn a_model_that_is_stated_late_has_its_skin() {
    let m = Rc::new(Worn::chain(&[2, 3]).with(by_number(0, &[1])));
    let mut t = Town::new(8, 32);
    let id = make(&mut t, &m);
    t.x.settle();
    let (w, i, model) = (t.w(), index(id), t.p.w.obj_model(index(id)));
    for _ in 0..2 {
        let need = t.skins.lay(&w, i, &mut 0).expect_err("it is asked for");
        assert_eq!(need.model, model);
        t.skins.wants(need);
        assert_eq!(t.skins.lay(&w, i, &mut 0), Ok(()));
        assert!(palette(&mut t, id, 0).is_none());
    }
    m.state(&mut t.skins, model);
    assert_eq!(t.skins.lay(&w, i, &mut 0), Ok(()));
    assert!(palette(&mut t, id, 0).is_some());
}

/// C# is asked once for what a model says, and one that it does not state has no skin.
#[test]
fn a_model_is_stated_once() {
    let m = Rc::new(Worn::chain(&[2, 3]).with(by_number(0, &[1])));
    let mut t = Town::new(8, 32);
    let id = make(&mut t, &m);
    let (w, model, part) = (t.w(), t.p.w.obj_model(index(id)), t.x.part(id, 0));
    let need = Need { model, part: part as i32, obj: -1 };
    let mut to = Palette([0; BONES * 16]);
    assert_eq!(t.skins.ask(&w, part, &mut to), Err(need));
    t.skins.wants(need);
    assert_eq!(t.skins.ask(&w, part, &mut to), Ok(false));
    m.state(&mut t.skins, model);
    assert!(t.skins.knows(model));
    t.frame(FRAME);
    assert_eq!(t.skins.ask(&w, part, &mut to), Ok(true));
    assert_eq!(t.skins.ask(&w, t.x.part(id, 1), &mut to), Ok(false));
    m.state(&mut t.skins, model + (1 << 20));
    assert_eq!(t.skins.ask(&w, part, &mut to), Err(need), "another one has its row, and it is asked for anew");
    m.state(&mut t.skins, model);
    t.skins.forget(model + (1 << 20));
    assert!(t.skins.knows(model), "that was another one in its row");
    t.skins.forget(model);
    assert!(!t.skins.knows(model) && !t.skins.knows(0) && !t.skins.knows(u32::MAX));
    assert_ne!(ask::BONES, ask::SEWN);
    assert_eq!(inverse(&ONE), Some(ONE));
    assert!(t.row(id).flags & flag::SKIN_DUE == 0);
}
