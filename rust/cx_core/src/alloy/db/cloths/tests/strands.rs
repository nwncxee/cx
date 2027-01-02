//! What is in the way of a strand: on somebody of rigid parts, and on somebody who is drawn as a skin.

use super::*;
use crate::alloy::db::anim::PART_KIND_SKIN;
use crate::alloy::db::cloths::facts::places;
use crate::alloy::db::cloths::strands::{Made, Offer, Strand};
use crate::alloy::db::skins::bone;
use crate::alloy::db::skins::tests::{Cloths as Vertices, Skinned, Worn, make, name, wear};
use crate::alloy::db::steps::tests::cloaks::{Node, body, object};
use crate::alloy::sims::{DANGLY_MAX_CAPSULES, Vec3F};
use crate::alloy::sims::types::DANGLY_BODY_MIN_RADIUS;
use crate::math::{v3_len, v3_sub};

/// His bones, and after them those of the trunk and the head, and a tail.
fn man() -> Vec<Node> {
    let mut all = body();
    all.extend([(1, bone::TORSO, [0.0, 0.0, 0.2]), (2, bone::HEAD, [0.0, 0.0, 0.1]), (1, 60, [0.0, -0.1, 0.0])]);
    all
}

const TAIL: u32 = 60;

fn town(pieces: impl FnOnce(&mut Town, u32)) -> (Town, u32) {
    let mut t = Town::new(16, 128);
    let id = object(&mut t, &man(), false);
    pieces(&mut t, id);
    t.frame(FRAME);
    (t, id)
}

/// The part that is his bone of that name.
fn on(t: &Town, id: u32, bone: u32) -> usize {
    t.x.part(id, man().iter().position(|n| n.1 == bone).expect("he has one"))
}

fn place(t: &Town, p: usize) -> V3 {
    crate::alloy::db::transforms::math::place_of(&t.x.w.part_world(p))
}

/// Something skinned whose vertices hang on those bones, each where it is in the world while he stands.
fn skin(t: &mut Town, id: u32, of: &[(u32, V3)]) -> usize {
    let mut names: Vec<u32> = of.iter().map(|v| v.0).collect();
    names.sort_unstable();
    names.dedup();
    let nodes = man();
    let mut m = Worn { nodes: nodes.iter().map(|&(up, n, at)| (up, n, at[2])).collect(), ..Worn::default() };
    if names[0] < bone::PELVIS {
        m.nodes.extend(names.iter().map(|&n| (0, n, 1.5)));
    }
    let slot = |v: &(u32, V3)| names.iter().position(|&n| n == v.0).unwrap() as u16;
    m = m.with(Skinned {
        node: 0,
        nodes: vec![-1; names.len()],
        names: names.iter().map(|&n| name(n)).collect(),
        mesh: Some(Vertices {
            places: of.iter().map(|v| v.1).collect(),
            normals: vec![[0.0, 0.0, 1.0]; of.len()],
            tangents: vec![[1.0, 0.0, 0.0, 1.0]; of.len()],
            weights: vec![[0.25, 0.75, 0.0, 0.0]; of.len()],
            // (a little of each hangs on the first as well, which has no more of it for that)
            bones: of.iter().flat_map(|v| [0, slot(v), 0, 0]).collect(),
        }),
        ..Skinned::default()
    });
    let piece = make(t, &Rc::new(m));
    for (k, n) in nodes.iter().enumerate() {
        t.x.set(t.x.w.part_pos, t.x.part(piece, k), n.2);
    }
    wear(t, piece, id, 0);
    t.x.part(piece, 0)
}

fn box_of(on: u32, lo: V3, hi: V3) -> Vec<(u32, V3)> {
    (0..8).map(|k| (on, core::array::from_fn(|i| if k >> i & 1 == 0 { lo[i] } else { hi[i] }))).collect()
}

/// The answer, whatever has to be stated for it first. There are `n` capsules before it.
fn asks(t: &mut Town, of: Strand, offers: &[Offer], n: usize) -> Body {
    for _ in 0..8 {
        let (w, mut all) = (t.w(), bag(n));
        match all.in_the_way(&w, &of, offers) {
            Ok(()) => return all,
            Err(need) => t.states(need.model),
        }
    }
    panic!("it asks on and on");
}

fn bag(n: usize) -> Body {
    let mut all = Body::NONE;
    (0..n).for_each(|k| _ = all.put(Vec3F { x: k as f32, y: 0.0, z: 0.0 }, Vec3F { x: k as f32, y: 0.0, z: 1.0 }, 0.1, false));
    all
}

/// The capsules from the `n`-th on.
fn after(all: &Body, n: usize) -> Vec<(V3, V3, f32)> {
    (n..all.n).map(|k| (places(&all.a)[k], places(&all.b)[k], all.r[k])).collect()
}

fn strand(t: &Town, id: u32, bone: u32, wide: bool) -> Strand {
    Strand { wearer: id, part: on(t, id, bone), mid: [0.0, -0.2, -0.3], wide }
}

/// Every part of his is a rigid one: with each comes the capsule that was made of it.
fn rigid(t: &Town, id: u32) -> Vec<Offer> {
    man().iter().filter(|n| (bone::PELVIS..=bone::HEAD).contains(&n.1)).enumerate().map(|(k, n)| Offer { part: on(t, id, n.1), made: Made::Capsule(k) }).collect()
}

#[test]
fn a_body_of_rigid_parts_keeps_the_capsules_it_had() {
    let (mut t, id) = town(|_, _| {});
    let offers = rigid(&t, id);
    let n = offers.len();
    for (bone, wide) in [(bone::HEAD, false), (bone::HEAD, true), (TAIL, false), (TAIL, true), (bone::NECK, false), (bone::NECK, true)] {
        let of = strand(&t, id, bone, wide);
        let way = asks(&mut t, of, &offers, n);
        assert_eq!((after(&way, 0), way.dropped), (after(&bag(n), 0), 0), "{bone} {wide}");
        assert_eq!(way.back.is_some(), wide && bone == bone::NECK, "hair and a tail are no cloak, however wide");
    }
}

#[test]
fn a_sheet_knows_the_legs_and_which_way_is_back() {
    let (mut t, id) = town(|_, _| {});
    let offers = rigid(&t, id);
    let of = strand(&t, id, bone::TORSO, true);
    let way = asks(&mut t, of, &offers, offers.len());
    let legs = [bone::LTHIGH, bone::LSHIN, bone::LFOOT, bone::RTHIGH, bone::RSHIN, bone::RFOOT].map(|b| on(&t, id, b));
    for (k, o) in offers.iter().enumerate() {
        assert_eq!(way.firm >> k & 1 != 0, legs.contains(&o.part), "{o:?}");
    }
    let back = way.back.expect("it is a sheet");
    assert!(v3_len(v3_sub(back, [0.0, -1.0, 0.0])) < 1e-3, "{back:?}");
}

#[test]
fn where_he_is_a_skin_his_bones_say_where_the_limbs_are() {
    let mut piece = 0;
    let (mut t, id) = town(|t, id| piece = skin(t, id, &box_of(bone::PELVIS, [-0.01, 0.0, 1.0], [0.01, 0.02, 1.02])));
    // he has a left thigh of his own, and no more
    let offers = [Offer { part: on(&t, id, bone::LTHIGH), made: Made::Nothing }, Offer { part: piece, made: Made::Skin }];
    let of = strand(&t, id, bone::HEAD, false);
    let way = asks(&mut t, of, &offers, 3);
    assert!(way.n > 3 && way.n < 3 + 10 && way.back.is_none(), "{}", way.n);
    let all = after(&way, 3);
    assert!(all.iter().all(|l| l.2 >= DANGLY_BODY_MIN_RADIUS));
    let from = |b: u32| all.iter().filter(|l| v3_len(v3_sub(l.0, place(&t, on(&t, id, b)))) < 1e-4).count();
    // (the one across the hips begins at the left thigh too)
    assert_eq!((from(bone::LTHIGH), from(bone::RTHIGH), from(bone::RSHIN), from(bone::PELVIS)), (1, 1, 1, 1));
    assert_eq!(after(&way, 0)[..3], after(&bag(3), 0), "what there was is left alone");
}

#[test]
fn a_skirt_is_in_the_way_as_far_as_it_goes_and_goes_with_its_bone() {
    let mut piece = 0;
    // (the check's models say of a bone only how high it is)
    let (mut t, id) = town(|t, id| piece = skin(t, id, &box_of(bone::RTHIGH, [-0.1, -0.35, 0.5], [0.1, 0.05, 0.95])));
    let offers = [Offer { part: piece, made: Made::Skin }];
    let widest = |t: &mut Town| {
        let of = strand(t, id, bone::HEAD, false);
        let way = asks(t, of, &offers, 0);
        assert!(way.firm >> (way.n - 1) & 1 != 0, "a skirt is a leg's");
        *after(&way, 0).last().unwrap()
    };
    // 0.2 wide, 0.4 deep and 0.45 high about the thigh, which is 0.1 to the right of the middle and 0.02 before it
    let (a, b, r) = widest(&mut t);
    assert!((r - 0.1).abs() < 1e-4, "{r}");
    let mid: V3 = core::array::from_fn(|k| (a[k] + b[k]) * 0.5);
    assert!(v3_len(v3_sub(mid, [0.1, -0.13, 0.725])) < 1e-3, "{mid:?}");
    let thigh = on(&t, id, bone::RTHIGH);
    t.x.set(t.x.w.part_pos, thigh, [0.1, 0.32, 0.95]);
    let w = t.w();
    t.s.moved(&w, index(id));
    t.frame(FRAME);
    let (c, ..) = widest(&mut t);
    assert!((c[1] - a[1] - 0.3).abs() < 1e-3, "{a:?} {c:?}");
}

#[test]
fn a_cloak_of_the_games_is_in_nobodys_way() {
    let mut piece = 0;
    let (mut t, id) = town(|t, id| piece = skin(t, id, &box_of(bone::CLOAK + 4, [-0.3, -0.3, 0.3], [0.3, -0.1, 1.4])));
    let of = strand(&t, id, bone::NECK, false);
    let way = asks(&mut t, of, &[Offer { part: piece, made: Made::Skin }], 2);
    assert_eq!((after(&way, 0), way.dropped), (after(&bag(2), 0), 0));
}

#[test]
fn there_are_no_more_than_there_is_room_for() {
    let mut piece = 0;
    let (mut t, id) = town(|t, id| piece = skin(t, id, &box_of(bone::RTHIGH, [-0.1, -0.35, 0.5], [0.1, 0.05, 0.95])));
    let of = strand(&t, id, bone::HEAD, false);
    let way = asks(&mut t, of, &[Offer { part: piece, made: Made::Skin }], DANGLY_MAX_CAPSULES - 1);
    assert!(way.n == DANGLY_MAX_CAPSULES && way.dropped > 0, "{} {}", way.n, way.dropped);
}

/// He is drawn as a skin and wears a banner as wide as a cloak on his neck.
struct Dressed {
    t: Town,
    id: u32,
    cloak: u32,
    p: usize,
    piece: usize,
    _shape: Box<Shape>,
}

impl Dressed {
    fn new() -> Self {
        let mut piece = 0;
        let (mut t, id) = town(|t, id| piece = skin(t, id, &box_of(bone::RTHIGH, [-0.1, -0.35, 0.5], [0.1, 0.05, 0.95])));
        t.creature(id);
        let shape = Box::new(Shape { faces: many(&[]), places: many(&[]), lo: [0.0; 3], hi: [0.0; 3], drawn: 1, stamp: 0 });
        t.p.set(t.p.w.part_kind, piece, PART_KIND_SKIN);
        t.air.shape[piece] = &raw const *shape;
        let mut n = strip(5);
        let rig = n.rig.as_mut().unwrap();
        // (its cloth lies about its one chain as if that were everywhere)
        (rig.strand, rig.sheet) = (true, vec![0.0; 55]);
        let cloak = t.hang([0.0, -0.3, 0.0], vec![n]);
        t.wear(cloak, id, man().iter().position(|n| n.1 == bone::NECK).unwrap());
        t.frame(FRAME);
        let p = t.x.part(cloak, 1);
        Self { t, id, cloak, p, piece, _shape: shape }
    }

    fn body(&self) -> &Body {
        self.t.air.cloths.part(self.p).unwrap().body.as_deref().expect("he is in its way")
    }

    fn joints(&self) -> Vec<Vec3F> {
        self.t.air.cloths.part(self.p).unwrap().joints.as_ref().unwrap().x.to_vec()
    }
}

/// It is out of his limbs and his skirt, and knows that it is a sheet, and where they were a step ago while they are the same ones and move.
#[test]
fn a_sheet_on_somebody_drawn_as_a_skin_keeps_out_of_him() {
    let mut d = Dressed::new();
    let n = d.body().n;
    assert!(n > 8 && d.body().firm != 0, "{n}");
    assert!(d.body().back.expect("it is a sheet")[1] < -0.9);
    for k in 1..4 {
        d.t.goes(d.id, [0.0, 0.05 * k as f32, 0.0]);
        d.t.frame(FRAME);
    }
    let b = d.body();
    assert_eq!((b.moved, b.n), (true, n));
    for (now, was) in b.a[..n].iter().zip(&b.was_a).chain(b.b[..n].iter().zip(&b.was_b)) {
        assert!((now.y - was.y - 0.05).abs() < 1e-4, "{was:?} {now:?}");
    }
    // (he was composed at the end of the last frame, which it finds in the first of these)
    (0..2).for_each(|_| _ = d.t.sways_on(d.cloak, FRAME));
    assert_eq!((d.body().moved, d.body().n), (false, n), "he stands");
    d.t.seen[d.piece] = 0;
    d.t.goes(d.id, [0.0, 0.2, 0.0]);
    d.t.frame(FRAME);
    assert_eq!((d.body().moved, d.body().n), (false, 0), "nothing of him is drawn");
    d.t.seen[d.piece] = 1;
    d.t.sways_on(d.cloak, FRAME);
    assert_eq!((d.body().moved, d.body().n), (false, n), "they are others");
}

/// What his skin is made of is asked for before anything swings, and once: when C# does not know, he has none.
#[test]
fn a_model_is_asked_for_before_anything_swings() {
    for states in [true, false] {
        let mut d = Dressed::new();
        let (n, was, model) = (d.body().n, d.joints(), d.t.p.w.part_model(d.piece));
        d.t.air.cloths.work.with(d.p, |_, h| h.body = None);
        d.t.skins.forget(model);
        let (w, i) = (d.t.w(), index(d.cloak));
        d.t.view().strands = 0;
        d.t.goes(d.id, [0.0, 0.05, 0.0]);
        (d.t.view().dt, d.t.view().air_frame) = (FRAME, -1);
        let need = d.t.air.cloths.walk(&w, i, 0, Far::default()).expect_err("it is asked for");
        assert_eq!((need.model, d.joints(), d.t.view().strands), (model, was.clone(), 0));
        if states {
            d.t.states(model);
        }
        d.t.air.cloths.walk(&w, i, 0, Far::default()).expect("it is asked for once");
        assert!(d.joints() != was && d.t.view().strands == 1);
        assert_eq!(d.body().n, if states { n } else { 0 });
    }
}
