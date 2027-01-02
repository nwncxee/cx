//! What stands in the way of a banner, and what does not.

use super::*;

/// As `PartKind.Mesh`, `ObjKind.Model` and `HitTest.ClassDoor`.
const MESH: u8 = 1;
const MODEL: u8 = 1;
const DOOR: u8 = 8;

/// A wall two metres wide and high, two faces of it, that looks along +y.
struct Quad {
    _places: Vec<V3>,
    _faces: Vec<Face>,
    shape: Lasting<Shape>,
}

impl Quad {
    fn new() -> Self {
        let places = vec![[-1.0, 0.0, -1.0], [1.0, 0.0, -1.0], [1.0, 0.0, 1.0], [-1.0, 0.0, 1.0]];
        let faces = vec![Face { v: [0, 2, 1], rest: [0; 9] }, Face { v: [0, 3, 2], rest: [0; 9] }];
        let shape = Lasting::new(Box::new(Shape { faces: many(&faces), places: many(&places), lo: places[0], hi: places[2], drawn: 1, stamp: 0 }));
        Self { _places: places, _faces: faces, shape }
    }
}

struct Yard {
    t: Town,
    cloth: u32,
    p: usize,
    quad: Quad,
}

impl Yard {
    fn new() -> Self {
        NOW.set(1000 * SECOND);
        let mut t = Town::new(16, 64);
        let cloth = t.hang([4.0, 4.0, 3.0], vec![strip(3)]);
        t.frame(FRAME);
        let p = t.x.part(cloth, 1);
        Self { t, cloth, p, quad: Quad::new() }
    }

    /// A wall three centimetres behind it, and `by` off that.
    fn wall(&mut self, by: V3) -> u32 {
        let t = &mut self.t;
        let [.., x, y, z, _] = t.x.w.part_world(self.p);
        let at = [x + by[0], y - 0.03 + by[1], z + by[2]];
        let id = t.make(at, 1);
        let (p, w) = (t.x.part(id, 0), t.x.w);
        t.air.shape[p] = self.quad.shape.0;
        t.p.set(t.p.w.part_kind, p, MESH);
        t.x.set(w.obj_kind, index(id), MODEL);
        t.x.set(w.obj_sphere, index(id), [at[0], at[1], at[2], 2.0]);
        t.frame(FRAME);
        id
    }

    /// It hangs for `s` seconds more. How many faces it keeps clear of, none when it knows of none.
    fn hangs(&mut self, s: i64) -> Option<i32> {
        NOW.set(NOW.get() + s * SECOND);
        self.t.sways_on(self.cloth, FRAME);
        let wall = self.t.air.cloths.part(self.p)?.walls.as_ref()?;
        wall.ready.then_some(wall.faces.faces)
    }
}

#[test]
fn it_keeps_clear_of_the_wall_it_hangs_at() {
    let mut y = Yard::new();
    y.wall([0.0; 3]);
    assert_eq!(y.hangs(0), None, "not before it has hung there for a while");
    assert_eq!(y.hangs(1), Some(2));
    let was = y.t.x.w.part_world(y.p);
    let mut up = was;
    up[14] += 0.1;
    y.t.x.set(y.t.x.w.part_world, y.p, up);
    assert_eq!(y.hangs(0), None, "where it moves none hold it");
    y.t.x.set(y.t.x.w.part_world, y.p, was);
    y.hangs(0);
    assert_eq!(y.hangs(1), Some(2));
    y.t.view().collide = 0;
    y.hangs(0);
    assert!(y.t.air.cloths.part(y.p).unwrap().walls.is_none());
}

#[test]
fn a_creature_a_door_and_what_is_held_are_no_walls() {
    for (k, said) in ["a creature", "a door", "held by somebody", "not seen", "far off", "hidden", "of another scene", "without a mesh", "merged", "not drawn"].into_iter().enumerate() {
        let mut y = Yard::new();
        let id = y.wall(if k == 4 { [0.0, 20.0, 0.0] } else { [0.0; 3] });
        let (i, p) = (index(id), y.t.x.part(id, 0));
        let on = y.t.make([4.0, 4.0, 3.0], 1);
        let t = &mut y.t;
        match k {
            0 => t.creature(id),
            1 => t.air.class[i] = DOOR,
            2 => t.x.rides(id, on, 0, 0),
            3 => t.air.visible[i] = 0,
            5 => t.seen[p] = 0,
            6 => {
                let panel = t.panel();
                t.x.set(t.x.w.obj_scene, i, panel);
            }
            7 => t.air.shape[p] = core::ptr::null(),
            8 => t.p.set(t.p.w.part_merged, p, 1),
            9 => y.quad.shape.drawn = 0,
            _ => {}
        }
        y.hangs(0);
        assert_eq!(y.hangs(1), Some(0), "one that is {said}");
    }
}

/// What was placed there since is found within ten seconds, and what went is gone by then.
#[test]
fn they_are_looked_for_again_now_and_then() {
    let mut y = Yard::new();
    y.hangs(0);
    assert_eq!(y.hangs(1), Some(0));
    let id = y.wall([0.0; 3]);
    assert_eq!(y.hangs(1), Some(0));
    assert_eq!(y.hangs(10), Some(2));
    y.t.air.visible[index(id)] = 0;
    assert_eq!((y.hangs(1), y.hangs(10)), (Some(2), Some(0)));
    assert_eq!(y.t.view().gathers, 3);
}

/// The banner hangs still at a wall it would blow through.
#[test]
fn it_does_not_blow_through() {
    let deepest = |wall: bool| {
        let mut y = Yard::new();
        if wall {
            y.wall([0.0; 3]);
        }
        y.hangs(0);
        y.hangs(1);
        y.t.air.wind.base = [0.0, -1.5, 0.0];
        let mut low = f32::INFINITY;
        for _ in 0..if cfg!(miri) { 40 } else { 400 } {
            y.hangs(0);
            let (rest, bones) = (strip(3).places, y.t.bones(y.p));
            for (v, at) in rest.iter().enumerate() {
                low = low.min(crate::alloy::db::skins::placed(*at, &bones[v / 2])[1]);
            }
        }
        low
    };
    let (with, without) = (deepest(true), deepest(false));
    assert!(without < -0.06, "the wind blows it no further than {without}");
    assert!(with > -0.035, "it goes {with} into the wall, which is three centimetres behind it");
}

/// One that is turned inside out by its own size still has its front in front.
#[test]
fn a_mirrored_wall_is_a_wall() {
    let mut y = Yard::new();
    let id = y.wall([0.0; 3]);
    let p = y.t.x.part(id, 0);
    let mut world = y.t.x.w.part_world(p);
    world[0] = -world[0];
    y.t.x.set(y.t.x.w.part_world, p, world);
    y.hangs(0);
    assert_eq!(y.hangs(1), Some(2));
}

#[test]
fn it_is_no_wall_to_itself() {
    let mut y = Yard::new();
    let (i, w) = (index(y.cloth), y.t.x.w);
    let [.., a, b, c, _] = w.part_world(y.p);
    y.t.air.shape[y.p] = y.quad.shape.0;
    y.t.p.set(y.t.p.w.part_kind, y.p, MESH);
    y.t.x.set(w.obj_kind, i, MODEL);
    y.t.x.set(w.obj_sphere, i, [a, b, c, 2.0]);
    y.hangs(0);
    assert_eq!(y.hangs(1), Some(0));
}

/// A look that takes a millisecond is the only one of a sixtieth of a second; the next one waits, and has its turn.
#[test]
fn they_look_one_after_the_other() {
    let mut y = Yard::new();
    let other = y.t.hang([4.0, 4.0, 3.0], vec![strip(3)]);
    y.t.frame(FRAME);
    let v = y.t.view();
    (v.held_at, v.held_each) = (1000 * SECOND, 0);
    let both = |y: &mut Yard, on: i64| {
        y.t.view().held_at += on;
        [y.cloth, other].map(|id| {
            y.t.sways_on(id, FRAME);
            let p = y.t.x.part(id, 1);
            y.t.air.cloths.part(p).unwrap().walls.as_ref().unwrap().ready
        })
    };
    assert_eq!(both(&mut y, 0), [false; 2]);
    y.t.view().held_each = SECOND / 1000;
    assert_eq!(both(&mut y, SECOND), [true, false]);
    assert_eq!(both(&mut y, SECOND / 20), [true; 2]);
}

/// A mesh offers as many faces as it may, and that there were more is counted.
#[test]
fn a_mesh_of_very_many_faces_is_cut_short() {
    let most = super::super::walls::MESH_FACES;
    for (n, cut) in [(most, 0), (most + 1, 1)] {
        let mut y = Yard::new();
        // (on edge to it, so that none of them is kept)
        let faces = vec![Face { v: [0, 0, 2], rest: [0; 9] }; n];
        y.quad.shape.faces = many(&faces);
        y.wall([0.0; 3]);
        y.hangs(0);
        assert_eq!((y.hangs(1), y.t.view().wall_truncated), (Some(0), cut));
    }
}

/// A wall of very many faces is the same to the cloth whether each is looked at or its boxes were kept, and one that is another mesh by now is found anew.
#[test]
fn a_mesh_that_is_known_again_is_the_same_wall() {
    let n = if cfg!(miri) { 12 } else { 60 };
    let fine = |y: f32| {
        let places: Vec<V3> = (0..=n).flat_map(|r| (0..=n).map(move |c| [c as f32 * 2.0 / n as f32 - 1.0, y, r as f32 * 2.0 / n as f32 - 1.0])).collect();
        let at = |r: i32, c: i32| r * (n + 1) + c;
        let faces: Vec<Face> = (0..n).flat_map(|r| (0..n).flat_map(move |c| [[at(r, c), at(r + 1, c + 1), at(r, c + 1)], [at(r, c), at(r + 1, c), at(r + 1, c + 1)]])).map(|v| Face { v, rest: [0; 9] }).collect();
        (places, faces)
    };
    let (near, far) = (fine(0.0), fine(-0.01));
    let mut y = Yard::new();
    y.wall([0.0; 3]);
    let mut looks = |(places, faces): &(Vec<V3>, Vec<Face>), stamp: u64| {
        *y.quad.shape = Shape { faces: many(faces), places: many(places), lo: [-1.0, -0.01, -1.0], hi: [1.0, 0.0, 1.0], drawn: 1, stamp };
        y.hangs(11);
        let f = &y.t.air.cloths.part(y.p).unwrap().walls.as_ref().unwrap().faces;
        let planes: Vec<[u32; 4]> = f.plane[..f.faces as usize].iter().map(|p| [p.x, p.y, p.z, p.w].map(f32::to_bits)).collect();
        (planes, f.pair_face[..f.pairs as usize].to_vec(), f.pair_clear[..f.pairs as usize].iter().map(|c| c.to_bits()).collect::<Vec<_>>())
    };
    looks(&near, 0);
    let (one, other) = (looks(&near, 0), looks(&far, 0));
    assert!(one != other && !one.0.is_empty());
    for (mesh, stamp, want) in [(&near, 1, &one), (&near, 1, &one), (&far, 2, &other), (&near, 1, &one), (&near, 3, &one)] {
        assert!(looks(mesh, stamp) == *want, "number {stamp}");
    }
}
