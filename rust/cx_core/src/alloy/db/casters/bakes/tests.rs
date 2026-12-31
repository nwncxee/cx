//! Which views are baked, by what the queue holds after each pass.

extern crate std;

use super::super::tests::World;
use super::cover::fell;
use super::cubes::CubesDid;
use super::*;
use crate::alloy::tails::types::MoverSpherePod as Sphere;

extern "C" fn clears(_: i32, _: i32) -> i32 {
    1
}

extern "C" fn clears_nothing(_: i32, _: i32) -> i32 {
    -1
}

extern "C" fn has_room(_: i32) -> i32 {
    reserved::SAME
}

extern "C" fn has_none(_: i32) -> i32 {
    0
}

/// What a frame bakes by, with a sun that shines straight down and two cascades, 40 and 80 metres wide.
pub(in crate::alloy::db::casters) fn asked(clear: extern "C" fn(i32, i32) -> i32, reserve: extern "C" fn(i32) -> i32) -> Ask {
    Ask {
        clear,
        reserve,
        light_at: core::ptr::null(),
        light_reach: core::ptr::null(),
        light_id: core::ptr::null(),
        light_carried: core::ptr::null(),
        lights: 0,
        flags: asks::STAGED | asks::SELECTS | asks::ARMED | asks::SPLIT | asks::SUN_SPLIT | asks::EVENTS,
        frame: 2,
        sun_size: 1024,
        cube_size: 512,
        moving_size: 256,
        cascades: 2,
        cubes: 4,
        pages: 2,
        focus: [0.0; 3],
        sun: [0.0, 0.0, -1.0],
        sun_reach: 80.0,
        fits: 0,
        sun_full: 2,
        grass: 0,
        cube_reach: 0.0,
        near: 0.3,
        fade: 2,
        fade_cubes: 0,
        ranks: 64,
        full: 64,
        most_cubes: 0,
        hold: 2,
        px1: 4.0,
        px2: 2.0,
        bias: 1.0,
        eye: [0.0; 3],
        look_at: [0.0; 3],
        fovy: 60.0,
        aspect: 1.5,
        eye_near: 0.1,
        eye_far: 100.0,
    }
}

/// Three slots that stand, 10 metres apart, and what the frame bakes by.
struct Maps {
    w: World,
    ask: Ask,
    lights: Vec<([f32; 3], f32, isize)>,
    /// The lights somebody carries.
    carried: Vec<isize>,
}

impl Maps {
    fn new() -> Self {
        let w = World::standing(3);
        Self { w, ask: asked(clears, has_room), lights: Vec::new(), carried: Vec::new() }
    }

    /// The next frame, in which the slots of `touched` were built anew; the queue is empty.
    fn next(&mut self, touched: &[i32]) {
        self.w.next(touched);
        self.w.stage();
        self.ask.frame = self.w.pass.frame;
        let b = &mut self.w.list.bakes.shown;
        (b.queued, b.sun_ran, b.cubes_ran) = (0, 0, 0);
    }

    /// The frame is over: its views were recorded, and the list stood.
    fn over(&mut self) {
        self.w.list.passed(&self.ask, true);
        self.w.list.recorded(self.ask.frame);
    }

    /// A frame of the sun, and one of the cubes: how many of the still ones' views were baked in each.
    fn sun_after(&mut self, touched: &[i32]) -> i64 {
        self.next(touched);
        let was = self.w.list.bakes.shown.tally.sun_baked;
        self.sun();
        self.over();
        self.w.list.bakes.shown.tally.sun_baked - was
    }

    fn cubes_after(&mut self, touched: &[i32]) -> CubesDid {
        self.next(touched);
        let did = self.cubes();
        self.over();
        did
    }

    /// The first `n` slots are leaves of one texture, which is answered: when more of it arrives the holes are finer, and nothing else
    /// of them changes.
    fn leaves(&mut self, n: usize) -> u32 {
        let id = (0..n).map(|i| (self.w.cls[i] = 1, self.w.texture(i, 5, crate::graphics::tex_coverage::COV_CUTOUT, 200, 0)).1).max();
        self.w.pass.generation += 1;
        self.next(&[]);
        id.expect("one at least")
    }

    /// Slot `i` moves in the next frame.
    fn walks(&mut self, i: usize) {
        self.w.moves_at(i, self.w.pass.turn + 1);
    }

    /// The layers of the queue, by map and by who is drawn into them.
    fn queue(&self) -> Vec<(u8, i32, u8)> {
        let b = &self.w.list.bakes;
        b.target[..b.shown.queued as usize].iter().map(|t| (t.map, t.layer, t.set)).collect()
    }

    fn sun(&mut self) -> Vec<(u8, i32, u8)> {
        self.w.list.bake_sun(&self.ask);
        self.queue()
    }

    fn cubes(&mut self) -> CubesDid {
        let (at, reach): (Vec<_>, Vec<_>) = self.lights.iter().map(|l| (l.0, l.1)).unzip();
        let id: Vec<_> = self.lights.iter().map(|l| l.2).collect();
        let carried: Vec<_> = id.iter().map(|i| u8::from(self.carried.contains(i))).collect();
        self.ask.lights = id.len() as i32;
        self.ask.light_carried = carried.as_ptr();
        (self.ask.light_at, self.ask.light_reach, self.ask.light_id) = (at.as_ptr(), reach.as_ptr(), id.as_ptr());
        self.w.list.bake_cubes(&self.ask)
    }

    /// Whom each cube is read for.
    fn ids(&self) -> Vec<isize> {
        self.w.list.bakes.lit.cube_id[..4].to_vec()
    }
}

fn six(map: u8, of: i32, set: u8) -> Vec<(u8, i32, u8)> {
    (6 * of..6 * of + 6).map(|l| (map, l, set)).collect()
}

const SUN: [(u8, i32, u8); 2] = [(maps::SUN, 0, sets::STILL), (maps::SUN, 1, sets::STILL)];

#[test]
fn a_cascade_is_baked_when_who_stands_in_it_changed() {
    let mut m = Maps::new();
    assert_eq!((m.sun(), m.w.list.bakes.shown.cascades), (SUN.to_vec(), 2));
    m.next(&[]);
    assert_eq!(m.sun(), []);
    // Slot 0 starts to move: it leaves the still ones, and has a map of its own.
    m.w.moves(0);
    m.next(&[0]);
    let moving = [(maps::SUN_MOVING, 0, sets::MOVING), (maps::SUN_MOVING, 1, sets::MOVING)];
    assert_eq!(m.sun(), [SUN[0], moving[0], SUN[1], moving[1]]);
    m.next(&[]);
    assert_eq!(m.sun(), [SUN[0], SUN[1]], "once more for where it was, and nothing moves in the others");
    // The focus leaves the inner one's slack, which is a twentieth of 40, and the outer one's, an eightieth of 80.
    (0..4).for_each(|_| m.next(&[]));
    m.sun();
    m.next(&[]);
    m.ask.focus = [1.5, 0.0, 0.0];
    assert_eq!(m.sun(), [SUN[1]]);
    m.next(&[]);
    m.ask.focus = [2.5, 0.0, 0.0];
    assert_eq!(m.sun(), [SUN[0]]);
}

#[test]
fn a_cascade_that_was_not_baked_ends_the_sun() {
    let mut m = Maps::new();
    m.ask.flags &= !asks::STAGED;
    let shown = |m: &Maps| (m.w.list.bakes.shown.cascades, m.w.list.bakes.shown.sun_whole);
    assert_eq!((m.sun(), shown(&m)), (vec![], (0, 0)));
    m.ask.flags |= asks::STAGED;
    m.w.list.bakes.shown.queued = QUEUE as i32 - 1;
    m.w.list.bake_sun(&m.ask);
    assert_eq!((shown(&m), m.w.list.bakes.shown.full), ((1, 0), 1));
    // Nobody casts: the layer is cleared at once, unless the device refuses.
    let mut m = Maps::new();
    m.ask.flags &= !asks::SELECTS;
    assert_eq!((m.sun(), shown(&m)), (vec![], (2, 1)));
    let mut m = Maps::new();
    m.ask.flags &= !asks::SELECTS;
    m.ask.clear = clears_nothing;
    assert_eq!((m.sun(), shown(&m)), (vec![], (0, 0)));
}

#[test]
fn a_light_keeps_its_cube_and_fades_out_of_it() {
    let mut m = Maps::new();
    m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7), ([10.0, 0.0, 2.0], 5.0, 8)];
    assert_eq!(m.cubes(), CubesDid { baked: 2, held: 0, moving: 0 });
    assert_eq!((m.queue(), m.ids()), ([six(maps::CUBES, 0, sets::STILL), six(maps::CUBES, 1, sets::STILL)].concat(), vec![7, 8, 0, 0]));
    assert_eq!(m.w.list.bakes.lit.cube_fade[..3], [0.5, 0.5, 0.0]);
    // Another is nearest: whoever had a cube keeps it.
    m.next(&[]);
    m.lights = vec![([1.0, 0.0, 2.0], 5.0, 9), ([10.0, 0.0, 2.0], 5.0, 8), ([0.0, 0.0, 2.0], 5.0, 7)];
    assert_eq!((m.cubes().baked, m.queue(), m.ids()), (1, six(maps::CUBES, 2, sets::STILL), vec![7, 8, 9, 0]));
    // 7 goes out: its cube is read for two frames, darker, and is then nobody's.
    m.lights.pop();
    m.next(&[]);
    assert_eq!((m.cubes().baked, m.ids(), m.w.list.bakes.lit.cube_fade[0]), (0, vec![7, 8, 9, 0], 0.5));
    m.next(&[]);
    assert_eq!((m.cubes().baked, m.ids(), m.w.list.bakes.cube[0].id), (0, vec![0, 8, 9, 0], 0));
    assert_eq!((m.w.list.bakes.shown.cubes, m.w.list.bakes.shown.tally.turnovers), (3, 1));
}

/// What happens near a light while it is out is in its cube when it is back, and what happens elsewhere costs it nothing.
#[test]
fn a_light_that_was_out_for_a_moment_knows_what_happened() {
    let lamp = |id: isize| ([10.0 * (id - 7) as f32, 0.0, 2.0], 5.0, id);
    // It is the only one, and then it is one of two.
    for others in [vec![], vec![lamp(9)]] {
        let all = [vec![lamp(7)], others.clone()].concat();
        let mut m = Maps::new();
        m.ask.fade = 10;
        m.lights.clone_from(&all);
        (0..3).for_each(|_| _ = m.cubes_after(&[]));
        for (slot, bakes) in [(0, 1), (1, 0)] {
            m.lights.clone_from(&others);
            // Somebody goes: slot 0 stands by the lamp and 1 ten metres off.
            m.w.casts[slot] = 0;
            m.cubes_after(&[slot as i32]);
            m.lights.clone_from(&all);
            assert_eq!((m.cubes_after(&[]).baked, m.ids()[0]), (bakes, 7), "{slot}, {} others", others.len());
            assert_eq!(m.cubes_after(&[]).baked, 0);
        }
    }
}

#[test]
fn a_newcomer_takes_the_dimmest_of_those_that_fade() {
    let mut m = Maps::new();
    let light = |id: isize| ([id as f32, 0.0, 2.0], 5.0, id);
    m.ask.fade = 10;
    m.lights = (1..=4).map(light).collect();
    (0..6).for_each(|_| (m.next(&[]), _ = m.cubes()).1);
    // 3 went a frame before 2, so it is darker.
    for who in [[1, 2, 4].as_slice(), &[1, 4]] {
        m.lights = who.iter().map(|i| light(*i)).collect();
        (m.next(&[]), _ = m.cubes()).1;
    }
    assert_eq!(m.ids(), [1, 2, 3, 4], "they fade where they were");
    m.lights = [1, 4, 9].map(light).to_vec();
    (m.next(&[]), _ = m.cubes()).1;
    assert_eq!(m.ids(), [1, 2, 9, 4]);
}

#[test]
fn who_moves_near_a_light_has_a_page_and_with_none_left_the_cube() {
    let mut m = Maps::new();
    m.ask.pages = 1;
    m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7), ([10.0, 0.0, 2.0], 5.0, 8)];
    m.cubes();
    (m.w.moves(0), m.w.moves(1));
    m.next(&[0, 1]);
    // The first has the page. The second is of all, for its mover has nowhere else to go.
    let want = [six(maps::CUBES, 0, sets::STILL), six(maps::CUBES, 1, sets::ALL), six(maps::CUBES_MOVING, 0, sets::MOVING)].concat();
    assert_eq!((m.cubes(), m.queue()), (CubesDid { baked: 2, held: 0, moving: 1 }, want));
    let b = &m.w.list.bakes;
    assert_eq!((b.lit.cube_page[..2].to_vec(), b.page[0].cube, b.cube[1].combined), (vec![1.0, 0.0], 0, 1));
    assert!(b.lit.balls[0][3] > 1.0 && b.lit.balls[1][3] < 0.0);
    // Both stop, and are held to move for two frames; then the page is free, and the second is of the still ones again.
    let mut last = Vec::new();
    for _ in 0..5 {
        m.next(&[]);
        m.cubes();
        last.push(m.w.list.bakes.cube[1].combined);
    }
    assert_eq!((last.last(), m.w.list.bakes.page[0].cube), (Some(&0), -1));
}

#[test]
fn a_light_that_moves_has_all_in_its_page() {
    let mut m = Maps::new();
    for x in [0.0, 0.5, 1.0] {
        m.lights = vec![([x, 0.0, 2.0], 5.0, 7)];
        m.next(&[]);
        m.cubes();
    }
    assert_eq!(m.queue(), six(maps::CUBES_MOVING, 0, sets::ALL));
    let b = &m.w.list.bakes;
    assert_eq!((b.cube[0].roams, b.cube[0].baked, b.lit.cube[0], b.lit.balls[0]), (1, 0, [1.0, 0.0, 2.0, 5.0], [1.0, 0.0, 2.0, 5.0]));
    // It stands: a whole cube again.
    (0..4).for_each(|_| (m.next(&[]), _ = m.cubes()).1);
    let b = &m.w.list.bakes;
    assert_eq!((b.cube[0].roams, b.cube[0].baked, b.cube[0].page), (0, 1, -1));
}

impl Seen {
    /// How far from its light a face begins: where the depth is -1.
    pub(in crate::alloy::db::casters) fn begins(&self) -> f32 {
        let over = |t: f32| {
            let p: [f32; 3] = core::array::from_fn(|i| self.focus[i] + self.dir[i] * t);
            [2, 3].map(|k| p[0] * self.vp[k] + p[1] * self.vp[4 + k] + p[2] * self.vp[8 + k] + self.vp[12 + k]).iter().sum::<f32>()
        };
        over(0.0) / (over(0.0) - over(1.0))
    }
}

#[test]
fn a_page_is_read_from_where_it_was_baked_from() {
    let mut m = Maps::new();
    (m.ask.near, m.ask.pages) = (1.0, 1);
    m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7)];
    let frame = |m: &mut Maps, walks: bool| {
        if walks {
            m.walks(0);
        }
        m.next(if walks { &[0] } else { &[] });
        m.cubes();
        m.over();
        let b = &m.w.list.bakes;
        let begins = |map| {
            let of = b.target[..b.shown.queued as usize].iter().zip(&*b.seen).filter(|(t, _)| t.map == map);
            of.map(|(_, s)| (s.begins() * 1000.0 + 0.5) as i32).collect::<Vec<_>>()
        };
        (begins(maps::CUBES), begins(maps::CUBES_MOVING), b.lit.cube_page[0], b.lit.cube_near[0])
    };
    let standing = frame(&mut m, true);
    assert_eq!(standing, (vec![1000; 6], vec![300; 6], 1.0, 0.3), "who is at the lamp casts from closer than the lamp does");
    // Somebody takes it up: nobody moved, but the page has the hand in it now, and all of its faces are of the other plane.
    m.carried = vec![7];
    assert_eq!(frame(&mut m, false), (vec![], vec![1000; 6], 1.0, 1.0));
    m.carried.clear();
    assert_eq!(frame(&mut m, true).1, [300; 6]);
    // The plane of the still cubes is another: it is no matter to a page of what moves near a lamp that stands, but all are baked again.
    m.ask.near = 0.5;
    assert_eq!(frame(&mut m, true), (vec![500; 6], vec![300; 6], 1.0, 0.3));
    m.carried = vec![7];
    assert_eq!(frame(&mut m, true).3, 0.5);
    // Another lamp has the page of the first.
    m.lights = vec![([0.5, 0.0, 2.0], 5.0, 8)];
    m.ask.fade = 0;
    assert_eq!(frame(&mut m, true).1, [300; 6]);
    let lit = &m.w.list.bakes.lit;
    assert_eq!((lit.cube_id[1], lit.cube_page[..2].to_vec(), lit.cube_near[1]), (8, vec![0.0, 1.0], 0.3));
}

/// Its cube is cleared once, and again when the maps were lost.
#[test]
fn the_cube_of_a_light_that_moves_is_cleared_with_the_maps() {
    std::thread_local!(static CLEARED: core::cell::Cell<i32> = const { core::cell::Cell::new(0) });
    extern "C" fn counts(map: i32, _: i32) -> i32 {
        assert_eq!(map, i32::from(maps::CUBES));
        CLEARED.set(CLEARED.get() + 1);
        1
    }
    let mut m = Maps::new();
    m.ask.clear = counts;
    let goes = |m: &mut Maps, x: f32| {
        m.lights = vec![([x, 0.0, 2.0], 5.0, 7)];
        m.next(&[]);
        m.cubes();
        CLEARED.replace(0)
    };
    assert_eq!([0.0, 0.5, 1.0, 1.5].map(|x| goes(&mut m, x)), [0, 0, 6, 0]);
    m.w.list.edge(edges::LOST);
    m.ask.flags |= asks::INVALIDATE;
    assert_eq!(goes(&mut m, 2.0), 6);
    m.ask.flags &= !asks::INVALIDATE;
    assert_eq!(goes(&mut m, 2.5), 0);
}

/// Another map took over what was baked, and an empty cube is not: nobody knows what is in its place there.
#[test]
fn the_cube_of_a_light_that_moves_is_cleared_in_another_map() {
    std::thread_local!(static CLEARED: core::cell::RefCell<Vec<i32>> = const { core::cell::RefCell::new(Vec::new()) });
    extern "C" fn notes(_: i32, layer: i32) -> i32 {
        CLEARED.with_borrow_mut(|c| c.push(layer));
        1
    }
    extern "C" fn has_another(_: i32) -> i32 {
        reserved::ANOTHER
    }
    let mut m = Maps::new();
    m.ask.clear = notes;
    let goes = |m: &mut Maps, x: f32, reserve: extern "C" fn(i32) -> i32| {
        m.ask.reserve = reserve;
        m.lights = vec![([10.0, 0.0, 2.0], 5.0, 8), ([x, 0.0, 2.0], 5.0, 7)];
        m.next(&[]);
        m.cubes();
        CLEARED.take()
    };
    for x in [0.0, 0.5, 1.0] {
        goes(&mut m, x, has_room);
    }
    let slot = (0..CUBES).find(|j| m.w.list.bakes.cube[*j].id == 7).expect("it has a cube") as i32;
    let its: Vec<i32> = (slot * FACES..(slot + 1) * FACES).collect();
    // It moves on: only a map that is another one is cleared, and the light that stands keeps what was taken over for it.
    assert_eq!([goes(&mut m, 1.5, has_room), goes(&mut m, 2.0, has_another), goes(&mut m, 2.5, has_room)], [vec![], its, vec![]]);
    let b = &m.w.list.bakes;
    assert_eq!((b.cube[slot as usize].roams, b.cube.iter().find(|c| c.id == 8).map(|c| c.baked)), (1, Some(1)));
}

#[test]
fn a_light_that_moves_and_has_no_page_is_baked_where_it_is() {
    let mut m = Maps::new();
    m.ask.pages = 1;
    for x in [0.0, 0.5, 1.0] {
        m.lights = vec![([x, 0.0, 2.0], 5.0, 7), ([10.0 + x, 0.0, 2.0], 5.0, 8)];
        m.next(&[]);
        m.cubes();
    }
    assert_eq!(m.queue(), [six(maps::CUBES, 1, sets::ALL), six(maps::CUBES_MOVING, 0, sets::ALL)].concat());
    let b = &m.w.list.bakes;
    assert_eq!((b.cube[1].roams, b.cube[1].baked, b.lit.cube_page[..2].to_vec()), (0, 1, vec![1.0, 0.0]));
}

#[test]
fn no_room_for_cubes_bakes_none_and_all_the_next_time() {
    let mut m = Maps::new();
    m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7)];
    m.ask.reserve = has_none;
    assert_eq!((m.cubes(), m.queue()), (CubesDid::default(), vec![]));
    let s = &m.w.list.bakes.shown;
    assert_eq!((s.cubes, s.cubes_ran, s.cubes_whole, m.w.list.head.invalidate), (0, 1, 0, 1));
}

#[test]
fn an_unseen_light_is_baked_one_a_frame() {
    let mut m = Maps::new();
    m.ask.flags |= asks::CAMERA;
    (m.ask.eye, m.ask.look_at) = ([0.0, 0.0, 50.0], [0.0, 0.0, 51.0]);
    m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7), ([10.0, 0.0, 2.0], 5.0, 8)];
    assert_eq!((m.cubes().baked, m.ids()), (1, vec![7, 0, 0, 0]));
    m.next(&[]);
    assert_eq!((m.cubes().baked, m.ids()), (1, vec![7, 8, 0, 0]));
    m.next(&[]);
    assert_eq!((m.cubes().baked, m.w.list.bakes.shown.tally.unseen), (0, 4));
}

#[test]
fn a_light_of_no_number_harms_nobody() {
    let mut m = Maps::new();
    let nan = f32::NAN;
    m.lights = vec![([nan; 3], 5.0, 7), ([0.0, 0.0, 2.0], nan, 8), ([f32::INFINITY; 3], f32::INFINITY, 0), ([0.0, 0.0, 2.0], 5.0, 9)];
    for f in 0..4 {
        m.w.moves(f % 3);
        m.next(&[(f % 3) as i32]);
        m.cubes();
    }
    assert!(m.ids().contains(&9));
    (m.ask.cubes, m.ask.pages, m.ask.lights) = (i32::MAX, i32::MAX, 0);
    m.lights = (0..CUBES as isize + 9).map(|i| ([i as f32 * 0.1, 0.0, 2.0], 5.0, i + 1)).collect();
    m.next(&[]);
    m.cubes();
    assert_eq!(m.w.list.bakes.shown.cubes, CUBES as i32);
}

#[test]
fn the_rain_s_view_waits_for_those_who_come() {
    let mut m = Maps::new();
    let down = [0.0, 0.0, -1.0];
    let cover = |m: &mut Maps| m.w.list.bake_cover(&m.ask, down, 40.0);
    assert_eq!((cover(&mut m), m.queue()), (fell::BAKED, vec![(maps::SUN, 2, sets::STILL)]));
    m.next(&[]);
    assert_eq!((cover(&mut m), m.w.list.bakes.cover.at), (fell::HELD, 3));
    // Slot 1 comes to stand elsewhere: the thirtieth frame since the bake shows it.
    m.w.moves(1);
    m.next(&[1]);
    assert_eq!((cover(&mut m), m.w.list.bakes.cover.came), (fell::HELD, 1));
    m.ask.frame = 31;
    assert_eq!(cover(&mut m), fell::HELD);
    m.ask.frame = 32;
    assert_eq!((cover(&mut m), m.w.list.bakes.cover.came), (fell::BAKED, 0));
    // A quarter of its range is its slack.
    m.ask.focus = [10.0, 0.0, 0.0];
    assert_eq!(cover(&mut m), fell::HELD);
    m.ask.focus = [10.5, 0.0, 0.0];
    assert_eq!(cover(&mut m), fell::BAKED);
    m.ask.flags = asks::INVALIDATE;
    assert_eq!((cover(&mut m), m.w.list.bakes.cover.vp, m.w.list.bakes.cover.baked), (fell::NOTHING, [0.0; 16], 0));
}

/// The sun, and one light, with a mover near it.
fn baked() -> Maps {
    let mut m = Maps::new();
    m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7)];
    m.w.moves(0);
    m.next(&[0]);
    (m.sun(), m.cubes());
    m
}

#[test]
fn after_an_edge_nothing_of_what_was_baked_is_read() {
    for (what, cascades, cubes) in [(edges::RELEASE, 0, 0), (edges::WORLD, 2, 0), (edges::LOST, 0, 0), (edges::FORGET, 0, 0)] {
        let mut m = baked();
        m.w.list.edge(what);
        let b = &m.w.list.bakes;
        assert_eq!((b.shown.cascades, b.shown.cubes, b.lit.cube_page[0]), (cascades, cubes, 0.0), "edge {what}");
        assert_eq!(b.cube[0].id, if what == edges::LOST { 7 } else { 0 });
    }
    let mut m = baked();
    m.w.list.edge(edges::FORGET);
    let t = &m.w.list.bakes.shown.tally;
    assert_eq!((t.why, t.sun_baked, t.baked), ([0; 6], 2, 1), "what was counted stays");
    let mut m = baked();
    m.w.list.edge(edges::RESIZED);
    m.next(&[]);
    assert_eq!(m.cubes().baked, 1);
}

#[test]
fn a_pass_that_did_not_run_bakes_all_of_its_views_when_it_does() {
    for (ran, want) in [((1, 1), (1, 1, 1)), ((0, 1), (0, 1, 1)), ((1, 0), (1, 0, 0))] {
        let mut m = baked();
        (m.w.list.bakes.shown.sun_ran, m.w.list.bakes.shown.cubes_ran) = ran;
        m.w.list.edge(edges::SPENT);
        let b = &m.w.list.bakes;
        assert_eq!((b.cascade[0].baked, b.cube[0].baked, b.page[0].baked), want);
        let mut m = baked();
        (m.w.list.bakes.shown.sun_ran, m.w.list.bakes.shown.cubes_ran) = ran;
        m.w.list.edge(edges::UNSEEN);
        let b = &m.w.list.bakes;
        assert_eq!((b.cascade[0].moving_baked, b.cube[0].baked, b.page[0].baked), (want.0, 1, want.2));
    }
}

#[test]
fn the_balls_hold_whoever_moves() {
    let mut m = Maps::new();
    // Twenty-two in a ring round the light, and among them one of twelve metres.
    let who: Vec<[f32; 4]> = (0..22u8)
        .map(|i| {
            let turn = f64::from(i) * 0.9;
            let (x, y) = (25.0 * crate::math::scalar::sin_f64(turn), 25.0 * crate::math::scalar::sin_f64(turn + core::f64::consts::FRAC_PI_2));
            [x as f32, y as f32, f32::from(i % 3), if i == 5 { 12.0 } else { 0.5 + f32::from(i % 4) * 0.25 }]
        })
        .collect();
    for (to, w) in m.w.list.clusters.moving.iter_mut().zip(&who) {
        *to = Sphere { cx: w[0], cy: w[1], cz: w[2], radius: w[3] };
    }
    m.w.list.head.moving_spheres = 22;
    m.lights = vec![([0.0; 3], 40.0, 7)];
    m.cubes();
    let balls = &m.w.list.bakes.lit.balls[..BALLS];
    let far = |a: &[f32; 4], b: &[f32; 4]| {
        f64::from((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt() as f32
    };
    for w in &who {
        assert!(balls.iter().any(|b| b[3] >= 0.0 && far(w, b) + w[3] <= b[3] + 1e-3), "{w:?} is in none");
    }
    // None is wider than the box round the widest, whose corner is the root of 3 away, and the room a soft edge takes at 40 metres.
    let pad = crate::alloy::pass::lighting::caster_pass::caster_hot_pad(40.0, 256);
    assert!(balls.iter().all(|b| b[3] <= 12.0 * 1.7321 * 1.001 + pad));
    // One alone is its own ball, and not its box's.
    m.next(&[]);
    m.w.list.clusters.moving[0] = Sphere { cx: 3.0, cy: 4.0, cz: 1.0, radius: 0.5 };
    m.w.list.head.moving_spheres = 1;
    m.cubes();
    let pad = crate::alloy::pass::lighting::caster_pass::caster_hot_pad(26f64.sqrt() as f32, 256);
    let balls = &m.w.list.bakes.lit.balls;
    assert!((balls[0][3] - 0.5 - pad).abs() < 1e-5 && balls[1][3] < 0.0);
}

#[test]
fn whoever_changed_is_baked_once_and_not_again_for_having_changed() {
    let mut m = Maps::new();
    let leaf = m.leaves(1);
    m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7)];
    (0..3).for_each(|_| (m.sun_after(&[]), _ = m.cubes_after(&[])).1);
    m.w.list.arrived(leaf);
    assert_eq!((m.sun_after(&[]), m.w.list.head.events), (2, 1));
    assert_eq!((m.sun_after(&[]), m.w.list.bakes.shown.tally.sun_tails), (0, 2), "it is in the map already");
    m.w.list.arrived(leaf);
    assert_eq!(m.cubes_after(&[]).baked, 1);
    assert_eq!((m.cubes_after(&[]).baked, m.w.list.bakes.shown.tally.cube_tails), (0, 1));
    // Were the views not recorded, or was there a frame without them, it is baked again.
    for lost in [|m: &mut Maps| m.w.list.recorded(-1), |m: &mut Maps| m.next(&[])] {
        m.w.list.arrived(leaf);
        assert_eq!(m.sun_after(&[]), 2);
        lost(&mut m);
        assert_eq!(m.sun_after(&[]), 2);
    }
}

#[test]
fn a_mover_that_went_costs_only_the_map_of_what_moves() {
    let mut m = Maps::new();
    m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7)];
    for _ in 0..5 {
        m.walks(0);
        m.sun_after(&[0]);
        m.cubes();
        m.over();
    }
    // Its ghost is of the moving ones alone.
    m.w.casts[0] = 0;
    assert_eq!((m.sun_after(&[0]), m.w.list.head.ghosts), (0, 1));
    assert_eq!((m.cubes().baked, m.w.list.bakes.cube[0].event), (0, 0), "nor a lamp's");
    // One that stood is missed where it stood.
    m.w.casts[1] = 0;
    assert_eq!((m.sun_after(&[1]), m.w.list.head.ghosts), (2, 1));
}

/// Two creatures stand side by side in the map of what moves, and one goes.
#[test]
fn a_creature_that_went_leaves_the_map_of_what_moves() {
    let mut m = Maps::new();
    (m.w.flags[1], m.w.flags[2]) = (super::super::FLAG_CREATURE, super::super::FLAG_CREATURE);
    m.w.pass.generation += 1;
    (0..3).for_each(|_| _ = m.sun_after(&[]));
    assert_eq!(m.queue(), [], "they stand");
    m.w.casts[0] = 0;
    assert_eq!((m.sun_after(&[0]), m.w.list.head.ghosts), (0, 1));
    assert_eq!(m.queue(), [(maps::SUN_MOVING, 0, sets::MOVING), (maps::SUN_MOVING, 1, sets::MOVING)]);
}

#[test]
fn one_cascade_a_frame_is_fitted_and_the_outermost_with_it() {
    let mut m = Maps::new();
    m.ask.cascades = 3;
    m.ask.fits = 1;
    m.sun_after(&[]);
    m.ask.focus = [30.0, 0.0, 0.0];
    let fitted = |m: &mut Maps| {
        m.next(&[]);
        let did = m.w.list.bake_sun(&m.ask);
        let at: Vec<_> = m.w.list.bakes.cascade[..3].iter().map(|c| c.centre[0]).collect();
        (did.fitted, at)
    };
    assert_eq!(fitted(&mut m), (2, vec![30.0, 0.0, 30.0]));
    assert_eq!(fitted(&mut m), (1, vec![30.0; 3]));
}

#[test]
fn a_cascade_that_is_baked_all_the_time_holds_all() {
    let mut m = Maps::new();
    let leaf = m.leaves(1);
    // A hundred and twenty frames are a window.
    let ends = |m: &mut Maps, often: i32| {
        (m.w.list.bakes.cascade[0].often, m.w.list.bakes.shown.window) = (often, 119);
        m.sun_after(&[]);
        let c = m.w.list.bakes.cascade[0];
        (c.combined, c.key_combined)
    };
    m.sun_after(&[]);
    for often in 1..4 {
        m.w.list.arrived(leaf);
        m.sun_after(&[]);
        assert_eq!(m.w.list.bakes.cascade[0].often, often + 1);
    }
    assert_eq!(ends(&mut m, 107), (0, 0));
    assert_eq!((ends(&mut m, 108), m.queue()[0]), ((1, 1), (maps::SUN, 0, sets::ALL)), "nine in ten");
    assert_eq!((m.sun_after(&[]), ends(&mut m, 60)), (0, (1, 1)), "half of them hold it");
    assert_eq!((ends(&mut m, 59), m.queue()[0]), ((0, 0), SUN[0]), "and it is baked anew without what moves");
}

#[test]
fn grass_alone_is_baked_one_frame_in_four() {
    let mut m = Maps::new();
    m.ask.grass = 1;
    let did: Vec<u32> = (0..9)
        .map(|_| {
            m.next(&[]);
            m.w.list.bake_sun(&m.ask).grass_moving
        })
        .collect();
    let first = 4 - m.ask.frame.wrapping_sub(9 - 1).rem_euclid(4);
    let want: Vec<u32> = (0..9).map(|f| u32::from(f == 0 || (f - first).rem_euclid(4) == 0)).collect();
    assert_eq!(did, want);
    // A camera that turned sees others: they are culled anew.
    (0..4).for_each(|_| _ = m.sun_after(&[]));
    let turned = |m: &mut Maps| {
        m.next(&[]);
        m.ask.frame = 1 + 4 * m.ask.frame;
        m.w.list.bake_sun(&m.ask).grass_moving
    };
    assert_eq!(turned(&mut m), 0);
    m.ask.flags |= asks::SEEN_ANEW;
    assert_eq!(turned(&mut m), 1);
}

#[test]
fn a_sun_that_turns_by_less_than_a_texel_stands() {
    let mut m = Maps::new();
    assert_eq!((m.sun_after(&[]), m.sun_after(&[])), (2, 0));
    m.ask.sun = [1e-5, 0.0, -1.0];
    assert_eq!((m.sun_after(&[]), m.w.list.bakes.cascade[0].dir), (0, [0.0, 0.0, -1.0]));
    m.ask.sun = [0.1, 0.0, -0.995];
    assert_eq!((m.sun_after(&[]), m.w.list.bakes.cascade[0].dir), (2, m.ask.sun));
}

#[test]
fn a_shadow_grows_faint_in_the_last_quarter() {
    let mut m = Maps::new();
    (m.ask.fade, m.ask.cube_reach) = (0, 20.0);
    m.lights = [14.0, 17.5, 20.0, 21.0].iter().zip(1..).map(|(x, id)| ([*x, 0.0, 0.0], 5.0, id)).collect();
    m.cubes();
    assert_eq!((m.ids(), m.w.list.bakes.lit.cube_fade[..3].to_vec()), (vec![1, 2, 3, 0], vec![1.0, 0.5, 0.0]));
}

#[test]
fn a_cube_past_the_budget_waits_and_is_baked_in_its_turn() {
    let mut m = Maps::new();
    let leaf = m.leaves(3);
    m.lights = (0..3).map(|i| ([10.0 * i as f32, 0.0, 2.0], 5.0, i + 1)).collect();
    m.cubes_after(&[]);
    m.cubes_after(&[]);
    m.ask.most_cubes = 1;
    m.w.list.arrived(leaf);
    // The nearest first, and nothing of the others is forgotten: no frame after it has an event.
    let did: Vec<_> = (0..6).map(|_| (m.cubes_after(&[]).baked, m.w.list.bakes.shown.tally.held)).collect();
    assert_eq!(did.iter().map(|d| d.0).sum::<i32>(), 3, "{did:?}");
    assert_eq!((did[0], did[5].0), ((1, 2), 0));
    assert_eq!(m.w.list.bakes.cube[..3].iter().map(|c| c.held).collect::<Vec<_>>(), [0; 3]);
}

#[test]
fn a_face_somebody_left_is_baked_once_more() {
    let mut m = Maps::new();
    m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7)];
    let faces = |m: &mut Maps, touched: &[i32]| {
        let was = m.w.list.bakes.shown.tally.faces;
        m.cubes_after(touched);
        let row = m.w.list.bakes.page[0];
        (m.w.list.bakes.shown.tally.faces - was, row.faces)
    };
    m.w.sphere[0] = [3.0, 0.0, 2.0, 0.5];
    m.walks(0);
    faces(&mut m, &[0]);
    m.walks(0);
    let (_, east) = faces(&mut m, &[0]);
    assert_eq!(east.count_ones(), 1);
    // It jumps to the other side, and the face it was in is baked once more, as any that somebody was in.
    m.w.sphere[0] = [-3.0, 0.0, 2.0, 0.5];
    m.walks(0);
    let (n, west) = faces(&mut m, &[0]);
    assert_eq!((n, west.count_ones(), west & east), (2, 1, 0));
    m.walks(0);
    assert_eq!(faces(&mut m, &[0]), (1, west));
    // Once it stands it is held to move; and when it jumps from there, only its ghost can say where it was.
    m.w.pass.hold = 30;
    m.walks(0);
    faces(&mut m, &[0]);
    (0..2).for_each(|_| _ = faces(&mut m, &[]));
    assert_eq!(faces(&mut m, &[]).0, 0);
    m.w.sphere[0] = [3.0, 0.0, 2.0, 0.5];
    m.walks(0);
    assert_eq!(faces(&mut m, &[0]).0, 2);
}

#[test]
fn a_cube_nobody_sees_is_baked_when_it_is_seen_if_somebody_changed() {
    let mut m = Maps::new();
    let leaf = m.leaves(1);
    m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7)];
    m.cubes_after(&[]);
    m.cubes_after(&[]);
    m.ask.flags |= asks::CAMERA;
    (m.ask.eye, m.ask.look_at) = ([0.0, 0.0, 50.0], [0.0, 0.0, 51.0]);
    m.w.list.arrived(leaf);
    assert_eq!((m.cubes_after(&[]).baked, m.ids()[0]), (0, 0), "what it holds is of before");
    m.ask.flags &= !asks::CAMERA;
    assert_eq!((m.cubes_after(&[]).baked, m.ids()[0]), (1, 7));
}

#[test]
fn a_flame_that_flickers_keeps_its_cube() {
    let mut m = Maps::new();
    let baked: Vec<_> = [10.0, 11.0, 13.0, 9.0, 14.0]
        .map(|far| {
            m.lights = vec![([0.0, 0.0, 2.0], far, 7)];
            m.cubes_after(&[]).baked
        })
        .to_vec();
    assert_eq!((baked, m.w.list.bakes.lit.cube[0][3]), (vec![1, 1, 0, 0, 1], 17.5));
}

#[test]
fn the_page_of_a_light_that_went_is_another_s() {
    let mut m = Maps::new();
    m.ask.pages = 1;
    for id in [7, 8, 9] {
        m.lights = vec![([0.0, 0.0, 2.0], 5.0, id)];
        m.w.moves(0);
        m.cubes_after(&[0]);
        m.w.moves(0);
        // Its shadow fades for a frame, and then it is nobody's.
        (0..4).for_each(|_| (m.w.moves(0), _ = m.cubes_after(&[0])).1);
        let b = &m.w.list.bakes;
        let j = b.cube.iter().position(|c| c.id == id).expect("it has a cube");
        assert_eq!((b.page[0].cube, b.lit.cube_page[j]), (j as i32, 1.0));
    }
}

#[test]
fn a_view_reaches_up_the_light_as_far_as_shadows_do() {
    let mut m = Maps::new();
    m.sun();
    let b = &m.w.list.bakes;
    assert_eq!(b.seen[..2].iter().map(|v| (v.reach, v.along)).collect::<Vec<_>>(), [(40.0, 120.0), (80.0, 160.0)]);
    m.next(&[]);
    m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7)];
    m.cubes();
    let v = m.w.list.bakes.seen[0];
    assert_eq!((v.reach, v.along, v.focus, v.point), (5.0, 5.0, [0.0, 0.0, 2.0], 1.0));
}

/// What a frame of the sun put into the queue, by map and cascade.
fn sun_maps(m: &mut Maps, touched: &[i32]) -> Vec<(u8, i32)> {
    m.sun_after(touched);
    m.queue().iter().map(|q| (q.0, q.1)).collect()
}

/// The outer cascades' map of what moves is baked in every other frame. What happens in the frame between waits for the next: a creature
/// that goes takes its shadow with it from there too, whichever frame it goes in.
#[test]
fn what_happens_in_a_frame_that_is_left_out_waits() {
    for parity in 0..2 {
        let mut m = Maps::new();
        m.ask.sun_full = 1;
        (m.w.flags[1], m.w.flags[2]) = (super::super::FLAG_CREATURE, super::super::FLAG_CREATURE);
        m.w.pass.generation += 1;
        (0..4 + parity).for_each(|_| _ = m.sun_after(&[]));
        assert_eq!(m.queue(), [], "they stand");
        m.w.casts[0] = 0;
        let baked = [sun_maps(&mut m, &[0]), sun_maps(&mut m, &[])].concat();
        assert_eq!(baked.iter().filter(|q| **q == (maps::SUN_MOVING, 1)).count(), 1, "{parity}: {baked:?}");
        assert_eq!((sun_maps(&mut m, &[]), sun_maps(&mut m, &[])), (vec![], vec![]), "once");
    }
}

/// One that stands and casts otherwise all at once, in a frame that looks at whoever was touched and in one that collects. A class
/// that cuts it as before changes nothing.
#[test]
fn who_casts_otherwise_is_baked_again() {
    use super::super::tests::mesh;
    use crate::alloy::db::arena::layout::Fmt;
    use crate::graphics::tex_coverage::COV_CUTOUT;
    let changes: [(&str, fn(&mut World)); 5] = [
        ("nothing", |_| ()),
        ("texture", |w| _ = w.texture(0, 9, COV_CUTOUT, 200, 0)),
        ("mesh", |w| mesh(&w.meshes, 1, [77, 0, 0], Fmt::Static)),
        ("class", |w| w.cls[0] = 0),
        ("coverage", |w| w.coverage[0] = 1),
    ];
    for (what, change) in changes.into_iter().take(if cfg!(miri) { 3 } else { 5 }) {
        for collects in [false, true] {
            let mut m = Maps::new();
            m.leaves(3);
            m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7)];
            (0..4).for_each(|_| (m.sun_after(&[]), _ = m.cubes_after(&[])).1);
            change(&mut m.w);
            m.w.pass.generation += 1;
            m.w.pass.epoch += i32::from(collects);
            let was = m.w.list.bakes.shown.tally.sun_baked;
            let baked = m.cubes_after(&[0]).baked;
            assert_eq!(m.w.list.head.collected_at == m.w.pass.frame, collects);
            m.sun();
            let sun = m.w.list.bakes.shown.tally.sun_baked - was;
            let want = i32::from(!["nothing", "class"].contains(&what));
            assert_eq!((baked, sun), (want, 2 * i64::from(want)), "{what}, collected {collects}");
            mesh(&m.w.meshes, 1, [30, 0, 0], Fmt::Static);
        }
    }
}

/// One that stands at the lamp's edge and is somewhere else in the next frame: how many cubes of the still ones that costs.
fn jumps(radius: f32, from: f32, to: f32, far: f32) -> i32 {
    let mut m = Maps::new();
    m.lights = vec![([200.0, 0.0, 0.0], far, 7)];
    m.w.sphere[0] = [200.0 + from, 0.0, 0.0, radius];
    m.walks(0);
    m.cubes_after(&[0]);
    let rest = if cfg!(miri) { 5 } else { 40 };
    (0..rest).for_each(|_| _ = m.cubes_after(&[]));
    m.w.sphere[0][0] = 200.0 + to;
    m.walks(0);
    let first = m.cubes_after(&[0]).baked;
    first + (0..rest).map(|_| m.cubes_after(&[]).baked).sum::<i32>()
}

#[test]
fn one_that_stood_leaves_the_maps_it_was_in_however_short_the_step() {
    for (radius, from, to) in [(9.9, 12.9, 21.4), (1.0, 9.0, 12.5), (1.0, 10.9, 11.1), (5.0, 10.0, 15.9)] {
        assert_eq!(jumps(radius, from, to, 10.0), 1, "{radius}: {from} to {to}");
    }
    assert_eq!(jumps(1.0, 12.0, 13.0, 10.0), 0, "it was in none");
}

/// Three small things that fly past lamps faster than they are wide have none of the still maps to leave.
#[test]
fn what_flies_costs_no_map_of_who_stands() {
    let mut m = Maps::new();
    m.lights = (0..4).map(|k| ([100.0 + 6.0 * k as f32, 3.0, 0.0], 15.0, 7 + k as isize)).collect();
    m.ask.focus = [110.0, 0.0, 0.0];
    let frame = |m: &mut Maps, k: i32| {
        (0..3).for_each(|i| (m.w.sphere[i] = [90.0 + 2.0 * k as f32, i as f32, 0.0, 0.2], m.walks(i)).1);
        m.next(&[0, 1, 2]);
        m.sun();
        let did = m.cubes();
        m.over();
        did.baked
    };
    (0..4).for_each(|k| _ = frame(&mut m, k));
    let was = m.w.list.bakes.shown.tally.sun_baked;
    let cubes: i32 = (4..24).map(|k| frame(&mut m, k)).sum();
    assert_eq!((cubes, m.w.list.bakes.shown.tally.sun_baked - was), (0, 0));
}

/// What is slight bakes nothing by moving, not even the maps of what moves: the flame of a torch, whether it stirs in each frame or in
/// every third.
#[test]
fn a_flame_that_stirs_costs_no_map() {
    for every in [1, 3] {
        let mut m = Maps::new();
        m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7)];
        (m.w.pass.hold, m.ask.hold, m.w.pass.least) = (30, 30, 0.5);
        let frame = |m: &mut Maps, k: i32| {
            let stirs = k % every == 0;
            if stirs {
                m.w.sphere[0] = [0.1 * (k / every % 2) as f32, 0.0, 1.0, 0.2];
                m.walks(0);
            }
            m.next(if stirs { &[0] } else { &[] });
            m.sun();
            m.cubes();
            m.over();
        };
        (1..10).for_each(|k| frame(&mut m, k));
        let was = m.w.list.bakes.shown.tally;
        (10..40).for_each(|k| frame(&mut m, k));
        let is = m.w.list.bakes.shown.tally;
        assert_eq!((is.baked - was.baked, is.sun_baked - was.sun_baked, is.pages - was.pages, is.sun_moving - was.sun_moving), (0, 0, 0, 0), "{every}");
    }
}

/// A door goes from whole to half and back, a step in each of 60 frames, by the sun and by a lamp: the maps of those that stand are baked
/// when it begins and when it has ended and been held for a while, and what follows it is the map of what moves.
#[test]
#[cfg_attr(miri, ignore = "counts the bakes of five hundred frames, and calls nothing the others here do not")]
fn one_that_fades_is_of_those_that_move_until_it_is_done() {
    let mut m = Maps::new();
    m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7)];
    (m.w.pass.hold, m.ask.hold) = (30, 30);
    let frame = |m: &mut Maps, touched: &[i32]| {
        m.next(touched);
        m.sun();
        m.cubes();
        m.over();
    };
    m.w.texture(0, 5, crate::graphics::tex_coverage::COV_OPAQUE, 0, 0);
    m.w.pass.generation += 1;
    (0..40).for_each(|_| frame(&mut m, &[]));
    for whole in [false, true] {
        let was = m.w.list.bakes.shown.tally;
        for k in 0..60 {
            // One that is whole again is cut by nothing.
            if k == if whole { 59 } else { 0 } {
                m.w.faded[0] = u8::from(!whole);
                m.w.pass.generation += 1;
            }
            m.walks(0);
            frame(&mut m, &[0]);
        }
        let fades = m.w.list.bakes.shown.tally;
        (0..200).for_each(|_| frame(&mut m, &[]));
        let stood = m.w.list.bakes.shown.tally;
        let baked = |a: &Tally, b: &Tally| (b.baked - a.baked, b.sun_baked - a.sun_baked, b.pages - a.pages, b.sun_moving - a.sun_moving);
        assert_eq!((baked(&was, &fades), baked(&fades, &stood)), ((1, 2, 60, 120), (1, 2, 2, 2)), "whole again {whole}");
    }
}

/// A crowd that stood among those that move goes on in one frame, more of them than there is room for ghosts, as when a game that was
/// paused does: whoever stands is in other maps.
#[test]
fn a_crowd_that_goes_on_costs_no_map_of_who_stands() {
    let mut m = Maps::new();
    m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7)];
    (m.w.pass.hold, m.ask.hold) = (30, 30);
    let frame = |m: &mut Maps, touched: &[i32], crowd: bool| {
        touched.iter().for_each(|i| m.w.moves(*i as usize));
        m.next(touched);
        if crowd {
            (0..=super::super::GHOSTS).for_each(|_| m.w.list.ghost([90.0, 0.0, 0.0, 1.0], true, false));
        }
        m.sun();
        m.cubes();
        m.over();
        let t = m.w.list.bakes.shown.tally;
        (t.baked, t.sun_baked, t.pages, t.sun_moving)
    };
    (0..3).for_each(|_| _ = frame(&mut m, &[0], false));
    (0..3).for_each(|_| _ = frame(&mut m, &[], false));
    let was = frame(&mut m, &[], false);
    let is = frame(&mut m, &[], true);
    assert_eq!((is.0 - was.0, is.1 - was.1, is.2 - was.2, is.3 - was.3), (0, 0, 1, 2));
    assert_eq!(m.w.list.head.invalidate, 0);
}

/// A lamp was carried here a moment ago, its flame is smaller than when its cube was baked, and no page is left for it: who walks where
/// the light no longer reaches is in the cube all the same, for that is as wide as it was.
#[test]
fn a_cube_hears_of_all_that_is_in_it() {
    let mut m = Maps::new();
    (m.ask.pages, m.ask.hold, m.w.pass.hold) = (1, 30, 30);
    // The nearer lamp has the page, for who walks at it.
    (m.w.sphere[0], m.w.sphere[1]) = ([51.5, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]);
    let frame = |m: &mut Maps| {
        (m.walks(0), m.walks(1));
        m.cubes_after(&[0, 1]).baked
    };
    for x in [40.0, 40.5, 41.0] {
        m.lights = vec![([x, 0.0, 2.0], 12.0, 7), ([0.0, 0.0, 2.0], 5.0, 8)];
        frame(&mut m);
    }
    m.lights[0].1 = 9.0;
    for _ in 0..3 {
        assert_eq!((frame(&mut m), m.w.list.bakes.cube[1].far, m.w.list.bakes.cube[1].combined), (1, 12.0, 1));
    }
}

/// The queue fills in the middle of a frame. Whatever was not drawn for that is drawn in the next, and not only what comes behind it.
#[test]
fn what_had_no_room_is_baked_in_the_next_frame() {
    let near = |m: &mut Maps, room: usize, bake: fn(&mut Maps)| {
        (m.w.sphere[0][0], m.w.sphere[1][0]) = (0.5, 10.5);
        (m.walks(0), m.walks(1));
        m.next(&[0, 1]);
        m.w.list.bakes.shown.queued = (QUEUE - room) as i32;
        bake(m);
        m.over();
        // Nobody moves in the next, and each map that had none is drawn.
        m.next(&[]);
        bake(m);
        m.queue().iter().map(|q| (q.0, q.1)).collect::<Vec<_>>()
    };
    let walking = || {
        let mut m = Maps::new();
        (m.ask.hold, m.w.pass.hold) = (30, 30);
        m.lights = vec![([0.0, 0.0, 2.0], 4.0, 7), ([10.0, 0.0, 2.0], 4.0, 8)];
        for _ in 0..4 {
            (m.walks(0), m.walks(1));
            m.next(&[0, 1]);
            (m.sun(), _ = m.cubes()).1;
            m.over();
        }
        m
    };
    let maps = near(&mut walking(), 0, |m| _ = m.sun());
    assert_eq!(maps.iter().filter(|q| q.0 == maps::SUN_MOVING).count(), 2, "{maps:?}");
    // The first lamp's page gets two faces, and the second's none.
    let maps = near(&mut walking(), 2, |m| _ = m.cubes());
    let of = |page: i32| maps.iter().filter(|q| q.0 == maps::CUBES_MOVING && q.1 / 6 == page).count();
    assert!(of(0) == 6 && of(1) > 0, "{maps:?}");
}

/// Two lamps and one page, and a mover that jumps from the one to the other: the page is the other's, and is drawn whole for it at once,
/// though pages wait for their frame here.
#[test]
fn a_page_that_is_passed_on_is_baked_for_whom_it_is_passed_to() {
    for stays in 3..7 {
        let mut m = Maps::new();
        (m.ask.pages, m.ask.full) = (1, 0);
        m.lights = vec![([0.0, 0.0, 2.0], 5.0, 7), ([100.0, 0.0, 2.0], 5.0, 8)];
        let at = |m: &mut Maps, x: f32| {
            m.w.sphere[0] = [x, 0.0, 0.0, 1.0];
            m.walks(0);
            m.cubes_after(&[0]);
            let b = &m.w.list.bakes;
            (b.cube[b.page[0].cube as usize].id, m.queue().iter().filter(|q| q.0 == maps::CUBES_MOVING).count())
        };
        (0..stays).for_each(|_| assert_eq!(at(&mut m, 0.0).0, 7));
        assert_eq!(at(&mut m, 100.0), (8, 6), "after {stays} frames");
    }
}
