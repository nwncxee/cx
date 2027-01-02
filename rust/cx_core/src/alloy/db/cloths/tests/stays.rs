//! The solver at a wall, by itself: a banner and a vine that are rigged as the builder rigs them, and planes put by hand. Whatever is said of them is a
//! distance from such a plane.

use crate::alloy::db::cloths::near::{Faces, Hangs, Near};
use crate::alloy::db::skins::placed;
use crate::alloy::db::transforms::{Mat, V3};
use crate::alloy::sims::{DANGLY_CLASS_SWING, DanglyStateHeader, DanglyStepParams, Mat4F, Vec3F, dangly_joints_step};

struct Rig {
    rest: &'static [V3],
    parent: &'static [i32],
    cap: f32,
    diag: V3,
    off: V3,
    bone_joint: &'static [i32],
    verts: &'static [V3],
    weights: &'static [[f32; 4]],
    bones: &'static [u16],
    omega: f32,
    zeta: f32,
    air: f32,
    hang: V3,
    columns: u32,
}

/// Five by four vertices, 1.2 m wide and 1.5 m deep, pinned along its top: two columns of four segments.
const BANNER: Rig = Rig {
    rest: &[[0.3, 0.0, 0.0], [0.3, 0.0, -0.375], [0.3, 0.0, -0.75], [0.3, 0.0, -1.125], [0.3, 0.0, -1.5], [-0.3, 0.0, 0.0], [-0.3, 0.0, -0.375], [-0.3, 0.0, -0.75], [-0.3, 0.0, -1.125], [-0.3, 0.0, -1.5]],
    parent: &[-1, 0, 1, 2, 3, -1, 5, 6, 7, 8],
    cap: 0.168_235_3,
    diag: [0.0, 1.0, 0.0],
    off: [0.0; 3],
    bone_joint: &[-1, 1, 2, 3, 4, 6, 7, 8, 9],
    verts: &[[-0.6, 0.0, 0.0], [-0.3, 0.0, 0.0], [0.0, 0.0, 0.0], [0.3, 0.0, 0.0], [0.6, 0.0, 0.0], [-0.6, 0.0, -0.5], [-0.3, 0.0, -0.5], [0.0, 0.0, -0.5], [0.3, 0.0, -0.5], [0.6, 0.0, -0.5], [-0.6, 0.0, -1.0], [-0.3, 0.0, -1.0], [0.0, 0.0, -1.0], [0.3, 0.0, -1.0], [0.6, 0.0, -1.0], [-0.6, 0.0, -1.5], [-0.3, 0.0, -1.5], [0.0, 0.0, -1.5], [0.3, 0.0, -1.5], [0.6, 0.0, -1.5]],
    weights: &[[1.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [0.8333334, 0.16666663, 0.0, 0.0], [0.8333334, 0.16666663, 0.0, 0.0], [0.4166667, 0.4166667, 0.08333331, 0.08333331], [0.8333334, 0.16666663, 0.0, 0.0], [0.8333334, 0.16666663, 0.0, 0.0], [0.83333325, 0.16666675, 0.0, 0.0], [0.83333325, 0.16666675, 0.0, 0.0], [0.41666663, 0.41666663, 0.08333337, 0.08333337], [0.83333325, 0.16666675, 0.0, 0.0], [0.83333325, 0.16666675, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [0.5, 0.5, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]],
    bones: &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 6, 5, 0, 0, 6, 5, 0, 0, 2, 6, 5, 1, 2, 1, 0, 0, 2, 1, 0, 0, 7, 8, 0, 0, 7, 8, 0, 0, 3, 7, 4, 8, 3, 4, 0, 0, 3, 4, 0, 0, 8, 0, 0, 0, 8, 0, 0, 0, 4, 8, 0, 0, 4, 0, 0, 0, 4, 0, 0, 0],
    omega: 2.366_432,
    zeta: 0.063_386_57,
    air: 1.0,
    hang: [0.0, 0.0, -1.0],
    columns: 2,
};

/// A strand of vine as the cities have it: one quad, two metres long and turned off the axes, whose ends stand 12 cm to either side of its chain.
const VINE: Rig = Rig {
    rest: &[[-0.004999999, 0.0, 1.03], [-0.0033328852, 0.0, 0.6849074], [-0.0016657715, 0.0, 0.33981478], [1.3425015E-06, 0.0, -0.005277872], [0.001668456, 0.0, -0.3503704], [0.00333557, 0.0, -0.69546306], [0.005002684, 0.0, -1.0405557]],
    parent: &[-1, 0, 1, 2, 3, 4, 5],
    cap: 0.076_470_58,
    diag: [0.686_042_4, 0.313_941_54, 1.601_068_7e-5],
    off: [0.464_087_52, 0.003_314_213_4, 0.002_241_968],
    bone_joint: &[-1, 1, 2, 3, 4, 5, 6],
    verts: &[[0.11, -0.17, 1.03], [0.12, -0.17, -1.04], [-0.11, 0.17, -1.04], [-0.12, 0.17, 1.03], [-0.11, 0.17, -1.04], [0.12, -0.17, -1.04], [0.11, -0.17, 1.03], [-0.12, 0.17, 1.03]],
    weights: &[[1.0, 0.0, 0.0, 0.0]; 8],
    bones: &[0, 0, 0, 0, 6, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0, 6, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    omega: 3.082_207,
    zeta: 0.048_666_43,
    air: 0.820_971_97,
    hang: [0.004_830_861, 0.0, -0.999_988_4],
    columns: 1,
};

/// Where both hang.
const AT: V3 = [10.0, 10.0, 5.0];
const WORLD: Mat = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, AT[0], AT[1], AT[2], 1.0];

fn off_it(by: V3) -> V3 {
    core::array::from_fn(|k| AT[k] + by[k])
}

fn vecs(v: &[V3]) -> Vec<Vec3F> {
    v.iter().map(|&[x, y, z]| Vec3F { x, y, z }).collect()
}

/// A wall of 6 by 4 metres in the plane `y` from the banner, its front towards +y when `front`.
fn wall(near: &mut Near, y: f32, front: bool) {
    let [a, b, c, d] = [[-3.0, y, -3.0], [3.0, y, -3.0], [3.0, y, 1.0], [-3.0, y, 1.0]].map(off_it);
    if front {
        near.offer(a, c, b);
        near.offer(a, d, c);
    } else {
        near.offer(a, b, c);
        near.offer(a, c, d);
    }
}

fn kept(rig: &Rig, offer: impl FnOnce(&mut Near)) -> Faces {
    let mut near = Near::default();
    assert!(near.begin(&Hangs { rest: rig.rest, parent: rig.parent, bone_joint: rig.bone_joint, verts: rig.verts, weights: rig.weights, bones: rig.bones }, &WORLD));
    offer(&mut near);
    let mut to = Faces::NONE;
    near.finish(&mut to);
    to
}

/// It hangs in a gusting `wind` for ten seconds at sixty frames a second. Each frame `seen` has its joints and its matrices.
fn blows(rig: &Rig, walls: Option<&Faces>, wind: V3, mut seen: impl FnMut(usize, &[Vec3F], &[Mat4F])) {
    let (n, no) = (rig.rest.len(), Vec3F { x: 0.0, y: 0.0, z: 0.0 });
    let (rest, cap, diag, off) = (vecs(rig.rest), vec![rig.cap; n], vecs(&vec![rig.diag; n]), vecs(&vec![rig.off; n]));
    let (mut x, mut v, mut published, mut target, mut bones) = (vec![no; n], vec![no; n], vec![no; n], vec![no; n], vec![Mat4F { m: [0.0; 16] }; rig.bone_joint.len()]);
    let mut head = DanglyStateHeader { prev_scale: 1.0, ..DanglyStateHeader::default() };
    let none = Faces::NONE;
    let w = walls.unwrap_or(&none);
    for f in 0..if cfg!(miri) { 40 } else { 600 } {
        let p = DanglyStepParams {
            part_world: Mat4F { m: WORLD }, mean: vecs(&[wind])[0], point: no, time: f as f32 / 60.0, field: 1.0, dt: 1.0 / 60.0, wind_gain: 1.0, tilt: 1.0, cage: 1.5, strand_knob: 1.0, omega: rig.omega,
            zeta: rig.zeta, air_gain: rig.air, cone: 1.396_263_4, rest_down: vecs(&[[0.0, 0.0, -1.0]])[0], hang: vecs(&[rig.hang])[0], class_id: DANGLY_CLASS_SWING, shear: 0, rig_strand: 1, worn: 0,
            columns: rig.columns, segments: (n as u32) / rig.columns - 1,
        };
        dangly_joints_step(
            &p, &rest, rig.parent, &cap, &diag, &off, rig.bone_joint, &mut head, &mut x, &mut v, &mut published, &mut target, &w.plane, &w.edges[0], &w.edges[1], &w.edges[2], w.faces as usize, &w.first,
            &w.count, &w.pair_face, &w.pair_clear, w.pairs as usize, &[], &[], &[], 0, None, &mut bones,
        );
        seen(f, &x, &bones);
    }
}

/// The least and the greatest y, from where it hangs, that a vertex of the banner is drawn at after the first half second.
fn drawn(walls: Option<&Faces>, wind: V3) -> (f32, f32) {
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    blows(&BANNER, walls, wind, |f, _, bones| {
        for (k, v) in BANNER.verts.iter().enumerate().filter(|_| f >= if cfg!(miri) { 10 } else { 30 }) {
            let y: f32 = (0..4).map(|e| BANNER.weights[k][e] * placed(*v, &bones[usize::from(BANNER.bones[k * 4 + e])].m)[1]).sum();
            (lo, hi) = (lo.min(y), hi.max(y));
        }
    });
    (lo, hi)
}

/// Of a wall 3 cm behind it the two faces of its front are kept, and each joint may come to a centimetre of it. Its back, a face the banner hangs
/// behind, a floor below its reach and a face 20 m off are not.
#[test]
fn a_banner_keeps_the_wall_it_rests_in_front_of() {
    let to = kept(&BANNER, |n| {
        wall(n, -0.03, true);
        wall(n, -0.03, false);
        wall(n, 0.03, true);
        n.offer(off_it([-3.0, -3.0, -2.0]), off_it([3.0, -3.0, -2.0]), off_it([3.0, 3.0, -2.0]));
        n.offer(off_it([20.0, 0.0, 0.0]), off_it([21.0, 0.0, 0.0]), off_it([20.0, 1.0, 0.0]));
    });
    assert_eq!(to.faces, 2);
    assert!(to.pairs > 0 && to.pair_clear[..to.pairs as usize].iter().all(|c| (c - 0.01).abs() <= 1e-4));
    assert_eq!((to.count[0], to.count[5]), (0, 0), "a column's root never moves");
    let behind = kept(&BANNER, |n| {
        wall(n, 0.03, true);
        wall(n, -0.03, false);
    });
    assert_eq!(behind.faces, 0);
}

/// A wind of 6 m/s straight at the wall swings the banner through where it would be; no vertex is drawn past it or within 8 mm of it: a centimetre,
/// less what a segment that turns carries a vertex past its joint.
#[test]
fn a_wind_does_not_drive_a_banner_through_its_wall() {
    let to = kept(&BANNER, |n| wall(n, -0.03, true));
    let (free, _) = drawn(None, [0.0, -6.0, 0.0]);
    let (held, _) = drawn(Some(&to), [0.0, -6.0, 0.0]);
    assert!(free < if cfg!(miri) { -0.03 } else { -0.5 }, "{free}");
    assert!(held > -0.022, "{held}");
}

#[test]
fn a_wall_it_never_reaches_changes_nothing() {
    let to = kept(&BANNER, |n| wall(n, -0.03, true));
    let (free, held) = (drawn(None, [0.0, 6.0, 0.0]), drawn(Some(&to), [0.0, 6.0, 0.0]));
    assert!((free.0 - held.0).abs() < 1e-6 && (free.1 - held.1).abs() < 1e-6, "{free:?} {held:?}");
    assert!(free.1 > if cfg!(miri) { 0.03 } else { 0.5 }, "{free:?}");
}

/// The vine's chain hangs 6.5 cm in front of a wall that its far edge is sunk 5 cm into: it keeps its centimetre, and never crosses it.
#[test]
fn a_vine_with_an_edge_in_the_wall_still_keeps_clear_of_it() {
    let x = -0.07;
    let to = kept(&VINE, |n| {
        let [a, b, c, d] = [[x, -3.0, -3.0], [x, 3.0, -3.0], [x, 3.0, 2.0], [x, -3.0, 2.0]].map(off_it);
        n.offer(a, b, c);
        n.offer(a, c, d);
    });
    assert_eq!(to.faces, 2);
    assert!(to.pairs > 0 && to.pair_clear[..to.pairs as usize].iter().all(|c| (c - 0.01).abs() <= 1e-4));
    let mut low = f32::MAX;
    blows(&VINE, Some(&to), [-6.0, 0.0, 0.0], |_, at, _| low = at.iter().fold(low, |low, p| low.min(p.x - (AT[0] + x))));
    assert!(low > 0.0, "{low}");
}
