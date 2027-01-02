//! The cloak of a man: what its bones are written, and what they are again when it swings no more.

use super::*;
use crate::alloy::db::cloths::tests::strip;
use crate::alloy::db::skins::bone;
use crate::alloy::db::skins::tests::{Skinned, make, name, palette, wear};
use crate::alloy::db::steps::cloaks::{NONE, UNKNOWN};
use crate::alloy::db::transforms::{Quat, math};
use crate::alloy::sims::cloak::tests::{COLLAR, MAN};
use crate::math::{v3_add, v3_scale, v3_sub};

const STILL: Quat = [0.0, 0.0, 0.0, 1.0];
/// Its parts: the topmost, the collar, and the three chains one behind the other.
const PARTS: usize = 14;
const HEM: usize = 9;

/// A node: what it is under, its name, and where.
pub(in crate::alloy::db) type Node = (i32, u32, V3);

pub(in crate::alloy::db) fn body() -> Vec<Node> {
    let mut all = vec![(-1, 50, [0.0; 3]), (0, bone::PELVIS, [0.0, 0.02, 1.0]), (0, bone::NECK, [0.0, 0.02, 1.5])];
    for (side, arm, fore, thigh, shin, foot, hand) in [
        (-1.0, bone::LBICEP, bone::LFOREARM, bone::LTHIGH, bone::LSHIN, bone::LFOOT, bone::LHAND),
        (1.0, bone::RBICEP, bone::RFOREARM, bone::RTHIGH, bone::RSHIN, bone::RFOOT, bone::RHAND),
    ] {
        let n = all.len() as i32;
        all.extend([(0, arm, [0.2 * side, 0.02, 1.45]), (n, fore, [0.0, 0.0, -0.3])]);
        all.extend([(0, thigh, [0.1 * side, 0.02, 0.95]), (n + 2, shin, [0.0, 0.0, -0.45]), (n + 3, foot, [0.0, 0.0, -0.42]), (n + 1, hand, [0.0, 0.0, -0.25])]);
    }
    all
}

fn cloak() -> Vec<Node> {
    let mut all = vec![(-1, 51, [0.0; 3]), (0, bone::CLOAK, COLLAR)];
    for chain in MAN {
        for (b, at) in chain.into_iter().enumerate() {
            let n = all.len() as i32;
            all.push((if b == 0 { 1 } else { n - 1 }, bone::CLOAK + n as u32 - 1, at));
        }
    }
    all
}

pub(in crate::alloy::db) fn object(t: &mut Town, nodes: &[Node], skinned: bool) -> u32 {
    let mut m = Worn { nodes: nodes.iter().map(|&(up, n, at)| (up, n, at[2])).collect(), ..Worn::default() };
    if skinned {
        m = m.with(Skinned { node: 0, nodes: vec![-1; nodes.len() - 2], names: nodes[2..].iter().map(|n| name(n.1)).collect(), ..Skinned::default() });
    }
    let id = make(t, &Rc::new(m));
    for (k, n) in nodes.iter().enumerate() {
        t.x.set(t.x.w.part_pos, t.x.part(id, k), n.2);
    }
    id
}

/// A man in a cloak, who was there for a frame.
fn town(nodes: &[Node]) -> (Town, u32, u32) {
    town_of(&body(), nodes)
}

fn town_of(body: &[Node], nodes: &[Node]) -> (Town, u32, u32) {
    let mut t = Town::new(16, 128);
    let (man, worn) = (object(&mut t, body, false), object(&mut t, nodes, true));
    puts_on(&mut t, worn, man);
    t.frame(FRAME);
    (t, man, worn)
}

/// As the game does, which has a cloak play what its wearer plays.
fn puts_on(t: &mut Town, worn: u32, man: u32) {
    wear(t, worn, man, 0);
    let a = t.anim(1.0, 0.0, &[]);
    t.play(worn, a, run_flag::LOOP | run_flag::NO_FADE_IN);
}

/// He goes on along y at that speed.
fn goes(t: &mut Town, man: u32, speed: f32, frames: usize) {
    for _ in 0..frames {
        let [x, y, z] = t.x.at(man);
        t.x.goes(man, [x, y + speed * FRAME, z]);
        t.frame(FRAME);
    }
}

fn turns(t: &Town, worn: u32) -> Vec<Quat> {
    (0..PARTS).map(|k| t.x.w.part_rot(t.x.part(worn, k))).collect()
}

/// How far behind the collar the last bone of the middle is, more than it is at rest.
fn behind(t: &Town, worn: u32) -> f32 {
    let at = |k: usize| t.x.w.part_world(t.x.part(worn, k))[13];
    at(1) - at(HEM) + MAN[1].iter().map(|o| o[1]).sum::<f32>()
}

#[test]
fn nobody_touches_it_while_the_setting_is_off() {
    let (mut t, man, worn) = town(&cloak());
    goes(&mut t, man, 4.5, 40);
    assert_eq!((turns(&t, worn), t.s.head.cloaks_swung, t.s.rows[index(worn)].cloak), (vec![STILL; PARTS], 0, UNKNOWN));
    assert!(behind(&t, worn).abs() < 1e-3);
}

#[test]
fn it_streams_behind_him_and_is_the_animations_again() {
    let (mut t, man, worn) = town(&cloak());
    let rest = palette(&mut t, worn, 0).expect("it is skinned").1;
    t.s.head.cloaks = 1;
    goes(&mut t, man, 4.5, 90);
    assert_eq!(t.s.head.cloaks_swung, 90);
    assert!((0.3..1.3).contains(&behind(&t, worn)), "the hem is {} behind", behind(&t, worn));
    let now = turns(&t, worn);
    assert_eq!(now[..2], [STILL; 2], "what it hangs on is not its to turn");
    assert!(now[2..].iter().all(|&q| q != STILL));
    let drawn = palette(&mut t, worn, 0).expect("it is skinned").1;
    assert!((drawn[7][13] - rest[7][13] - t.x.at(man)[1]).abs() > 0.3 || drawn[7] != rest[7], "the skin is laid over the bones as they hang");
    // (had the turns of the swing not been taken back before each step, these would have added up)
    let k = usize::from(t.s.rows[index(worn)].cloak);
    assert!(k > usize::from(NONE) && t.s.cloaks.kept(k).iter().flatten().all(|&q| q == STILL));

    t.s.head.cloaks = 0;
    goes(&mut t, man, 4.5, 1);
    assert_eq!(turns(&t, worn), vec![STILL; PARTS]);
    assert!(behind(&t, worn).abs() < 1e-3, "and so it was composed");
    t.check();
}

#[test]
fn whoever_sits_down_has_it_as_the_animation_has_it() {
    let (mut t, man, worn) = town(&cloak());
    t.s.head.cloaks = 1;
    goes(&mut t, man, 4.5, 30);
    assert_ne!(turns(&t, worn), vec![STILL; PARTS]);
    t.x.set(t.x.w.part_pos, t.x.part(worn, 1), [COLLAR[0], COLLAR[1], 1.1]);
    goes(&mut t, man, 0.0, 15);
    assert_eq!(turns(&t, worn), vec![STILL; PARTS]);
    t.x.set(t.x.w.part_pos, t.x.part(worn, 1), COLLAR);
    goes(&mut t, man, 4.5, 30);
    assert_ne!(turns(&t, worn), vec![STILL; PARTS], "he got up");
}

#[test]
fn one_without_all_its_chains_is_left_alone() {
    let mut some = cloak();
    some.pop();
    let (mut t, man, worn) = town(&some);
    t.s.head.cloaks = 1;
    goes(&mut t, man, 4.5, 30);
    assert_eq!((t.s.head.cloaks_swung, t.s.rows[index(worn)].cloak), (0, NONE));
    // and so is one on somebody who has no legs
    let mut t = Town::new(16, 128);
    let (man, worn) = (object(&mut t, &body()[..7], false), object(&mut t, &cloak(), true));
    puts_on(&mut t, worn, man);
    t.s.head.cloaks = 1;
    goes(&mut t, man, 4.5, 30);
    assert_eq!((t.s.head.cloaks_swung, turns(&t, worn)), (0, vec![STILL; PARTS]));
}

/// The bones of the game's own man as he stands.
const MAN_BONES: [(u32, V3); 14] = [
    (bone::PELVIS, [0.0, 0.031, 1.207]), (bone::NECK, [0.0, -0.05, 1.676]),
    (bone::LBICEP, [-0.201, -0.049, 1.557]), (bone::LFOREARM, [-0.24, -0.027, 1.255]), (bone::LHAND, [-0.273, -0.005, 0.964]),
    (bone::RBICEP, [0.201, -0.049, 1.557]), (bone::RFOREARM, [0.24, -0.027, 1.255]), (bone::RHAND, [0.273, -0.005, 0.964]),
    (bone::LTHIGH, [-0.108, 0.007, 1.025]), (bone::LSHIN, [-0.077, -0.009, 0.564]), (bone::LFOOT, [-0.057, -0.076, 0.137]),
    (bone::RTHIGH, [0.108, 0.007, 1.025]), (bone::RSHIN, [0.077, -0.009, 0.564]), (bone::RFOOT, [0.057, -0.076, 0.137]),
];

/// Where his pelvis goes back the furthest.
const SEAT: [V3; 2] = [[-0.118, -0.138, 1.03], [0.118, -0.138, 1.03]];

/// How far `at` comes out through the cloth, on somebody who faces along y; below 0 while it is under it.
fn out_by(t: &Town, worn: u32, at: V3) -> f32 {
    // where each chain is as high up as that
    let chains: [V3; 3] = core::array::from_fn(|c| {
        let joint = |b: usize| math::place_of(&t.x.w.part_world(t.x.part(worn, 2 + c * 4 + b)));
        let b = (1..3).rev().find(|&b| joint(b)[2] > at[2]).unwrap_or(0);
        let (from, to) = (joint(b), joint(b + 1));
        v3_add(from, v3_scale(v3_sub(to, from), (at[2] - from[2]) / (to[2] - from[2])))
    });
    let side = usize::from(at[0] > chains[1][0]);
    let (a, b) = (chains[side], chains[side + 1]);
    a[1] + (b[1] - a[1]) * (at[0] - a[0]) / (b[0] - a[0]) - at[1]
}

/// (Hips were once no thicker than the one capsule from the pelvis to the neck, which those of the game's own bodies are, and wind laid the cloak into
/// them.)
#[test]
fn wind_does_not_lay_it_into_the_hips() {
    let mut man = vec![(-1, 50, [0.0; 3])];
    man.extend(MAN_BONES.map(|(name, at)| (0, name, at)));
    let (mut t, _, worn) = town_of(&man, &cloak());
    let mut worst = SEAT.map(|at| out_by(&t, worn, at));
    assert!(worst.iter().all(|&d| d < 0.0), "the animation has it over them: {worst:?}");
    t.s.head.cloaks = 1;
    t.air.wind.base = [0.0, 2.0, 0.0];
    for k in 1..=600 {
        t.view().pinned = k as f32 * FRAME;
        t.frame(FRAME);
        for (w, at) in worst.iter_mut().zip(SEAT) {
            *w = w.max(out_by(&t, worn, at));
        }
    }
    assert!(worst.iter().all(|&d| d < 0.01), "the hips come out of the cloak by {worst:?} m");
}

/// (In one of the game's own outfits the seat goes back 0.08 m further than in the others, and the animation of whoever stands has the cloak in it.)
#[test]
fn hips_hold_it_where_the_animation_has_it_in_them() {
    let mut man = vec![(-1, 50, [0.0; 3])];
    man.extend(MAN_BONES.map(|(name, at)| (0, name, at)));
    let ahead = |by: f32| {
        let mut worn = cloak();
        worn[1].2[1] += by;
        town_of(&man, &worn)
    };
    let most = |t: &Town, worn: u32| SEAT.iter().map(|&at| out_by(t, worn, at)).fold(f32::NEG_INFINITY, f32::max);
    let (t, _, worn) = ahead(0.0);
    let (mut t, _, worn) = ahead(0.015 - most(&t, worn));
    let mut was = most(&t, worn);
    assert!((was - 0.015).abs() < 1e-3, "the animation has the hips out of it: {was}");
    t.s.head.cloaks = 1;
    for k in 0..120 {
        t.frame(FRAME);
        let now = most(&t, worn);
        assert!((now - was).abs() < 1.2 * FRAME, "it leaps from {was} to {now} in frame {k}");
        was = now;
    }
    assert!(was < 0.0, "the hips come out of the cloak by {was} m");
}

#[test]
fn places_are_used_again() {
    let (mut t, man, worn) = town(&cloak());
    t.s.head.cloaks = 1;
    goes(&mut t, man, 4.5, 10);
    let was = t.s.rows[index(worn)].cloak;
    t.drop(worn);
    assert_eq!(t.s.rows[index(worn)].cloak, UNKNOWN);
    let next = object(&mut t, &cloak(), true);
    puts_on(&mut t, next, man);
    goes(&mut t, man, 4.5, 10);
    assert_eq!(t.s.rows[index(next)].cloak, was);
    // he has other parts from now on, and the cloak finds them
    let w = t.w();
    t.s.scanned(&w, index(next), false, true, 0);
    assert_eq!(t.s.rows[index(next)].cloak, UNKNOWN);
    goes(&mut t, man, 4.5, 10);
    assert_eq!(t.s.rows[index(next)].cloak, was);
}

/// A cloak and a banner in a wind that turns between two walks: how the cloak hangs after the second, and how it would had it not turned. Whoever came
/// last goes on first.
fn in_a_turn(banner_first: bool, held: bool) -> [Vec<Quat>; 2] {
    [true, false].map(|turns_round| {
        let mut t = Town::new(16, 128);
        if !banner_first {
            t.hang([9.0, 0.0, 3.0], vec![strip(3)]);
        }
        let (man, worn) = (object(&mut t, &body(), false), object(&mut t, &cloak(), true));
        puts_on(&mut t, worn, man);
        if banner_first {
            t.hang([9.0, 0.0, 3.0], vec![strip(3)]);
        }
        t.s.head.cloaks = 1;
        t.air.wind.base = [0.0, 1.0, 0.0];
        if held {
            t.view().pinned = 3.0;
        }
        goes(&mut t, man, 4.5, 10);
        if turns_round {
            t.air.wind.base = [2.0, 0.0, 0.0];
        }
        t.frame(FRAME);
        turns(&t, worn)
    })
}

/// A walk begins with the wind of the last one, and has its own from when cloth first asked for it. A held clock has no wind of the last one.
#[test]
fn it_has_the_wind_of_the_cloth_before_it() {
    for (banner_first, held, turned) in [(true, false, true), (false, false, false), (false, true, true)] {
        let [now, not] = in_a_turn(banner_first, held);
        assert_eq!(now != not, turned, "a banner goes first: {banner_first}, the clock is held: {held}");
    }
}

/// C# has somebody step or play between two walks: the wind is looked at then, and the walk after it has the wind that it found.
#[test]
fn whoever_calls_looks_at_the_wind() {
    type Calls = fn(&mut Town, u32);
    let calls: [(&str, bool, Calls); 4] = [
        ("step", true, |t, id| {
            // (as though it had not been stepped in this walk)
            t.s.rows[index(id)].anim_at = 0;
            t.step(id, FRAME);
        }),
        ("alone", true, |t, id| _ = t.calls(|s, w| s.alone::<Std>(w, id, FRAME, 1.0))),
        ("play", false, |t, id| _ = t.play(id, 0, run_flag::LOOP)),
        ("none", true, |_, _| ()),
    ];
    for (name, turned, call) in calls {
        let [now, not] = [true, false].map(|turns_round| {
            let (mut t, man, worn) = town(&cloak());
            t.s.head.cloaks = 1;
            t.air.wind.base = [0.0, 1.0, 0.0];
            goes(&mut t, man, 4.5, 10);
            // (what is called for comes before the wind turns when it is a play, whose wind the walk then has)
            let round = |t: &mut Town| t.air.wind.base = if turns_round { [2.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
            if name == "play" {
                call(&mut t, worn);
                round(&mut t);
                t.frame(FRAME);
            } else {
                round(&mut t);
                call(&mut t, worn);
                if name == "none" {
                    t.frame(FRAME);
                }
            }
            turns(&t, worn)
        });
        assert_eq!(now != not, turned, "{name}");
    }
}

#[test]
fn the_wind_on_it_is_as_strong_as_it_is_set() {
    let hem = |gain: f32| {
        let (mut t, man, worn) = town(&cloak());
        t.s.head.cloaks = 1;
        t.air.wind.base = [0.0, -1.5, 0.0];
        t.view().wind_gain = gain;
        goes(&mut t, man, 0.0, 30);
        behind(&t, worn)
    };
    let (calm, windy, double) = (hem(0.0), hem(1.0), hem(2.0));
    assert!(calm < windy && windy < double, "{calm} {windy} {double}");
}

/// Something that hangs off a cloak goes on in the same step, after the cloak did.
#[test]
fn cloth_on_a_cloak_goes_on_with_it() {
    let mut nodes = cloak();
    nodes.push((HEM as i32, 90, [0.0; 3]));
    let mut t = Town::new(16, 128);
    let (man, worn) = (object(&mut t, &body(), false), object(&mut t, &nodes, true));
    t.creature(man);
    puts_on(&mut t, worn, man);
    let (model, last) = (t.p.w.obj_model(index(worn)), t.x.part(worn, PARTS));
    let sewn = (0..nodes.len()).map(|k| if k == PARTS { strip(3) } else { cloths::tests::Node { turn: STILL, place: nodes[k].2, ..Default::default() } }).collect();
    t.air.models.insert(model, Rc::new(cloths::tests::Sewn { nodes: sewn }));
    let w = t.w();
    t.s.scanned(&w, index(worn), true, true, 0);
    t.s.head.cloaks = 1;
    t.hung.clear();
    goes(&mut t, man, 4.5, 30);
    assert_eq!((t.s.head.cloaks_swung, t.hung.len()), (30, 30), "each once a walk");
    assert!((0.1..1.5).contains(&behind(&t, worn)));
    assert!(t.cell(last).n >= 3, "by its joints");
    assert!(t.bones(last).iter().flatten().all(|v| v.is_finite()));
    t.check();
}
