//! The cloak of a man: what its bones are written, and what they are again when it swings no more.

use super::*;
use crate::alloy::db::skins::bone;
use crate::alloy::db::skins::tests::{Skinned, make, name, palette, wear};
use crate::alloy::db::steps::cloaks::{NONE, UNKNOWN};
use crate::alloy::db::transforms::Quat;
use crate::alloy::sims::cloak::tests::{COLLAR, MAN};

const STILL: Quat = [0.0, 0.0, 0.0, 1.0];
/// Its parts: the topmost, the collar, and the three chains one behind the other.
const PARTS: usize = 14;
const HEM: usize = 9;

/// A node: what it is under, its name, and where.
type Node = (i32, u32, V3);

fn body() -> Vec<Node> {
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

fn object(t: &mut Town, nodes: &[Node], skinned: bool) -> u32 {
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
    let mut t = Town::new(16, 128);
    let (man, worn) = (object(&mut t, &body(), false), object(&mut t, nodes, true));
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
