use super::*;
use alloc::format;
use alloc::string::String;
use alloc::vec;

const GRASS: u32 = 3;
const DIRT: u32 = 1;
const STONE: u32 = 4;
const WOOD: u32 = 5;
const DEEP: u32 = 17;

/// A level rectangle as the two faces of a floor.
fn floor(x: [f32; 2], y: [f32; 2], z: f32, surface: u32) -> [Face; 2] {
    let [a, b, c, d] = [[x[0], y[0], z], [x[1], y[0], z], [x[1], y[1], z], [x[0], y[1], z]];
    [Face { p: [a, b, c], surface }, Face { p: [a, c, d], surface }]
}

fn tile(id: i32, turns: i32, sides: [u32; 4]) -> Tile {
    Tile { id, turns, sides, corners: [0; 4] }
}

fn done(mut g: SnowGround) -> SnowGround {
    g.close();
    while !g.step(1000) {}
    g
}

/// The four channels at a place of the area, in metres.
fn at(g: &SnowGround, x: f32, y: f32) -> [f32; 4] {
    let t = |v: f32| ((v + MARGIN_M as f32) / g.texel_m()) as usize;
    let k = 4 * (t(y) * g.side() + t(x));
    core::array::from_fn(|c| f32::from(g.pixels().unwrap()[k + c]) / 255.0)
}

/// The mean of a channel over the area's tiles from `lo` to `hi`, and how far it spreads.
fn spread_of(g: &SnowGround, c: usize, lo: [f32; 2], hi: [f32; 2]) -> (f32, f32) {
    let steps = |a: f32, b: f32| (0..((b - a) * 2.0) as usize).map(move |k| a + k as f32 * 0.5 + 0.25);
    let v: Vec<f32> = steps(lo[1], hi[1]).flat_map(|y| steps(lo[0], hi[0]).map(move |x| (x, y))).map(|(x, y)| at(g, x, y)[c]).collect();
    let mean = v.iter().sum::<f32>() / v.len() as f32;
    (mean, sqrt_f32(v.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / v.len() as f32))
}

/// Four by four tiles of grass with a strip of dirt three metres wide from south to north through the second column.
fn country() -> SnowGround {
    let mut g = SnowGround::new(4, 4).unwrap();
    for y in 0..4 {
        for x in 0..4 {
            g.tile(x, y, tile(1, 0, if x == 1 { [says::ROAD, says::ROAD, 0, 0] } else { [0; 4] }));
        }
    }
    g.faces(&floor([0.0, 13.5], [0.0, 40.0], 0.0, GRASS));
    g.faces(&floor([13.5, 16.5], [0.0, 40.0], 0.0, DIRT));
    g.faces(&floor([16.5, 40.0], [0.0, 40.0], 0.0, GRASS));
    g
}

#[test]
fn a_map_fits_the_longer_side_and_stays_within_its_size() {
    assert_eq!(fit(4, 2), Some((240, 80)));
    assert_eq!(fit(32, 32), Some((1024, 360)));
    assert_eq!(fit(2, 64).map(|f| f.0), Some(SIDE_MAX));
    for none in [(0, 4), (4, -1), (65, 1), (i32::MAX, i32::MAX)] {
        assert_eq!(fit(none.0, none.1), None);
        assert!(SnowGround::new(none.0, none.1).is_none());
    }
}

#[test]
fn what_rides_on_the_snow_is_raised_by_what_stands_there() {
    let g = done(country());
    let of = |x: f32, cover: f32, roads: f32| g.stands([x, 17.0], cover, 0.1, roads);
    let open = of(25.0, 1.0, 1.0);
    assert!((0.08..0.18).contains(&open), "{open}");
    let (swept, left) = (of(15.0, 1.0, 1.0), of(15.0, 1.0, 0.0));
    assert!(swept < 0.8 * left && left > 0.8 * open, "a road is swept: {swept}, left alone {left}, a field {open}");
    assert!(of(25.0, 0.5, 1.0) < open && of(25.0, 0.0, 1.0) == 0.0);
    // past the map's edge, and before there is one, the ground is open
    let none = SnowGround::new(4, 4).unwrap();
    assert!((0.08..0.18).contains(&g.stands([-500.0, 1e9], 1.0, 0.1, 1.0)) && none.stands([5.0; 2], 1.0, 0.1, 1.0) > 0.08);
    assert!(none.stands([f32::NAN; 2], 1.0, 0.1, 1.0).is_finite());
}

#[test]
fn a_strip_of_dirt_is_a_road_with_banks_and_the_open_is_not() {
    let g = done(country());
    for y in [3.0, 17.0, 33.0] {
        let [holds, drift, broken, heat] = at(&g, 15.0, y);
        assert!((0.25..0.5).contains(&holds), "packed, never bare: {holds} at {y}");
        assert!(broken > 0.9 && heat == 0.0 && (0.2..0.8).contains(&drift), "{broken} {drift}");
        let [holds, _, broken, _] = at(&g, 25.0, y);
        assert!(holds == 1.0 && broken == 0.0);
    }
    // what was swept lies along it: deeper there than a few metres on, and trodden
    let beside = spread_of(&g, 1, [17.0, 0.0], [17.6, 40.0]).0;
    let past = spread_of(&g, 1, [18.5, 0.0], [19.5, 40.0]).0;
    assert!(beside > past + 0.1, "{beside} {past}");
    assert!(spread_of(&g, 2, [17.0, 0.0], [17.6, 40.0]).0 > 0.3);
    // its edge wanders, and is soft
    let edge: Vec<f32> = (0..80).map(|k| at(&g, 16.5, k as f32 * 0.5 + 0.1)[0]).collect();
    assert!(edge.iter().any(|v| *v < 0.6) && edge.iter().any(|v| *v > 0.75), "{edge:?}");
}

#[test]
fn a_field_and_a_square_are_no_roads() {
    for surface in [DIRT, STONE, GRASS] {
        let mut g = SnowGround::new(2, 2).unwrap();
        g.faces(&floor([0.0, 20.0], [0.0, 20.0], 0.0, surface));
        let g = done(g);
        assert!((0..20).all(|k| at(&g, k as f32 + 0.5, 10.0)[0] == 1.0), "{surface}");
    }
}

#[test]
fn where_the_floor_does_not_tell_the_sides_do() {
    let of = |sides: [u32; 4], turns: i32, surface: u32| {
        let mut g = SnowGround::new(1, 1).unwrap();
        g.tile(0, 0, tile(7, turns, sides));
        g.faces(&floor([0.0, 10.0], [0.0, 10.0], 0.0, surface));
        let g = done(g);
        // middle, east, north, west, south
        [[5.0, 5.0], [9.0, 5.0], [5.0, 9.0], [1.0, 5.0], [5.0, 1.0]].map(|[x, y]| at(&g, x, y)[0] < 0.6)
    };
    const R: u32 = says::ROAD;
    assert_eq!(of([R, R, 0, 0], 0, DIRT), [true, false, true, false, true], "top to bottom");
    assert_eq!(of([R, R, 0, 0], 1, STONE), [true, true, false, true, false], "and turned");
    assert_eq!(of([R, 0, 0, 0], 1, STONE), [true, false, false, true, false], "a dead end, its top turned to the west");
    assert_eq!(of([R, 0, 0, R], 0, DIRT), [false, true, true, false, false], "round a corner, past the middle");
    assert_eq!(of([R, R, R, R], 2, GRASS), [true; 5], "a crossing nobody marked in the grass");
    assert_eq!(of([R, R, 0, 0], 0, DEEP), [false; 5], "nothing to walk on");
}

#[test]
fn the_topmost_floor_counts() {
    // a deck of wood over a brook, with its tile's road across, and a cellar of dirt under grass
    let mut g = SnowGround::new(2, 1).unwrap();
    g.tile(0, 0, tile(1, 0, [0, 0, says::ROAD, says::ROAD]));
    g.faces(&floor([0.0, 10.0], [0.0, 10.0], -2.0, DEEP));
    g.faces(&floor([0.0, 10.0], [2.0, 8.0], 1.0, WOOD));
    g.faces(&floor([12.0, 15.0], [0.0, 10.0], -3.0, DIRT));
    g.faces(&floor([10.0, 20.0], [0.0, 10.0], 0.0, GRASS));
    let g = done(g);
    assert!(at(&g, 5.0, 5.0)[0] < 0.5, "the bridge is part of the road");
    assert_eq!(at(&g, 13.5, 5.0)[0], 1.0, "what is under the grass is not seen");
}

#[test]
fn a_material_may_say_it_is_a_road() {
    let of = |holds: f32, z: f32| {
        let mut g = SnowGround::new(1, 1).unwrap();
        g.faces(&floor([0.0, 10.0], [0.0, 10.0], 0.0, GRASS));
        g.marks(&floor([3.0, 7.0], [0.0, 10.0], z, 0), holds);
        at(&done(g), 5.0, 5.0)
    };
    assert!((0.25..0.5).contains(&of(0.375, 0.1)[0]));
    let [holds, _, broken, _] = of(0.75, 0.1);
    assert!((0.65..0.85).contains(&holds) && broken < 0.2, "a little less is no trodden road: {holds} {broken}");
    assert_eq!(of(1.0, 0.1)[0], 1.0);
    assert_eq!(of(0.375, 4.0)[0], 1.0, "a roof is not the floor under it");
}

#[test]
fn fires_and_doors_melt_what_is_near() {
    let of = |z: f32| {
        let mut g = SnowGround::new(2, 2).unwrap();
        g.faces(&floor([0.0, 20.0], [0.0, 20.0], 2.0, GRASS));
        g.fire([10.0, 10.0, 2.0 + z]);
        done(g)
    };
    let g = of(0.3);
    assert!(at(&g, 10.0, 10.0)[3] > 0.95 && at(&g, 10.0, 13.0)[3] == 0.0);
    assert!(at(&g, 11.9, 10.0)[2].max(at(&g, 10.0, 12.0)[2]) > 0.2, "feet about it");
    assert_eq!(at(&of(3.0), 10.0, 10.0)[3], 0.0, "a lamp on its post");
    assert_eq!(at(&of(-1.5), 10.0, 10.0)[3], 0.0, "a fire in the cellar");

    let set = b"[GENERAL]\r\nName=x\r\n[TILE3]\r\nModel=a\r\nX=9\r\n[TILE3DOOR0]\r\nType=0\r\nX=-1.5\r\nY=4.00\r\nZ=0.2\r\nOrientation=270\r\n\
                [TILE11DOOR0]\r\nX=5\r\n[tile11]\r\n";
    assert_eq!(hooks(set), vec![Hook { tile: 3, at: [-1.5, 4.0] }, Hook { tile: 11, at: [5.0, 0.0] }]);
    let mut g = SnowGround::new(2, 1).unwrap();
    assert_eq!(g.tileset(set), 2);
    g.tile(1, 0, tile(3, 1, [0; 4]));
    g.faces(&floor([0.0, 20.0], [0.0, 10.0], 0.0, GRASS));
    let g = done(g);
    // a quarter turn against the clock takes (-1.5, 4) to (-4, -1.5)
    let [holds, _, broken, heat] = at(&g, 11.0, 3.5);
    assert!(holds < 0.8 && broken > 0.9 && (0.2..0.4).contains(&heat), "{holds} {broken} {heat}");
    assert_eq!(at(&g, 13.5, 9.0), [1.0, at(&g, 13.5, 9.0)[1], 0.0, 0.0]);
}

#[test]
fn a_module_may_bring_its_own_floors() {
    let own = Surfaces::parse(
        b"2DA V2.0\r\n\r\n      Label  Walk  Sound Name\r\n0 Nothing 0 **** ****\r\n1 \"Forest Road\" 1 DT ****\r\n2 Lawn 1 GR ****\r\n\
          3 Ledge 1 **** ****\r\n4 Dirt 0 DT Dirt\r\n5 Terrace 1 **** Cobblestone\r\n",
    );
    assert_eq!([0, 1, 2, 3, 4, 5, 6, 9999].map(|k| own.of(k)), [0, kind::ROAD, kind::SOFT, kind::STONE, 0, kind::STONE, 0, 0]);
    // what is none leaves the game's own
    for bad in [&b""[..], b"2DA V2.0\n", b"2DA V2.0\n\n Label\n0 Grass\n", b"\xff\xfe\0\0", b"2DA V2.0\n\nLabel Walk\n0 Grass 0\n"] {
        let t = Surfaces::parse(bad);
        assert_eq!([0, DIRT, GRASS, STONE, WOOD, DEEP].map(|k| t.of(k)), [0, kind::DIRT, kind::SOFT, kind::STONE, kind::WOOD, 0]);
    }
    assert_eq!([word(b"Road"), word(b"street01"), word(b"Trees"), word(b"Grass"), word(b"")], [says::ROAD, says::ROAD, says::TREES, 0, 0]);
}

/// A town with everything in it, fed front to back or back to front, and worked out so many rows at a time.
fn town(backwards: bool, rows: usize) -> Vec<u8> {
    let mut g = country();
    let mut faces: Vec<Face> = vec![];
    for k in 0..40 {
        let [x, y] = [(k * 7 % 37) as f32, (k * 11 % 36) as f32];
        faces.extend(floor([x, x + 2.3], [y, y + 3.1], (k % 3) as f32 * 0.5, [DIRT, STONE, GRASS, WOOD][k % 4]));
    }
    let mut fires: Vec<[f32; 3]> = (0..6).map(|k| [6.0 * k as f32, 30.0 - 4.0 * k as f32, 0.3 * k as f32]).collect();
    let mut marks: Vec<(Face, f32)> = faces[8..20].iter().map(|f| *f).zip([0.5, 0.25, 0.875].into_iter().cycle()).collect();
    if backwards {
        faces.reverse();
        fires.reverse();
        marks.reverse();
    }
    fires.iter().for_each(|f| g.fire(*f));
    faces.chunks(7).for_each(|f| g.faces(f));
    marks.iter().for_each(|(f, holds)| g.marks(&[*f], *holds));
    g.close();
    g.look([7, 8], [0.8, 2.1], 0.4, [120.0, -35.0]);
    while !g.step(rows) {
        assert!(g.pixels().is_none(), "half a map is none");
    }
    g.pixels().unwrap().to_vec()
}

#[test]
fn whatever_comes_first_and_however_long_it_takes_the_bytes_are_the_same() {
    let whole = town(false, usize::MAX);
    assert!(town(true, usize::MAX) == whole);
    assert!(town(true, 1) == whole);
    assert!(town(false, 37) == whole);
}

#[test]
fn drifts_keep_their_contrast_while_one_pattern_turns_into_the_next() {
    let mut g = SnowGround::new(32, 32).unwrap();
    g.look([1, 2], [0.3, 1.4], 0.0, [0.0; 2]);
    g.close();
    let mut maps = vec![];
    for k in 0..=4 {
        g.look([1, 2], [0.3, 1.4], k as f32 / 4.0, [0.0; 2]);
        while !g.step(usize::MAX) {}
        let (mean, spread) = spread_of(&g, 1, [0.0; 2], [320.0; 2]);
        assert!((0.42..0.58).contains(&mean) && (0.2..0.36).contains(&spread), "{k}: {mean} {spread}");
        maps.push(g.pixels().unwrap().to_vec());
    }
    let apart = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as f32).sum::<f32>() / a.len() as f32 * 4.0;
    assert!(apart(&maps[0], &maps[1]) < apart(&maps[0], &maps[4]), "it goes there by and by");
    // the next day starts where the last one ended, however its own wind blows, and a step too small to be one changes nothing
    assert!(g.look([2, 3], [1.4, 4.0], 0.0, [0.0; 2]));
    while !g.step(usize::MAX) {}
    assert!(g.pixels().unwrap() == maps[4]);
    assert!(!g.look([2, 3], [1.401, 4.0], 0.01, [0.0; 2]));
    assert!(g.pixels().is_some());
    let mut late = SnowGround::new(32, 32).unwrap();
    late.close();
    late.look([2, 3], [1.4, 4.0], 0.0, [0.0; 2]);
    while !late.step(5000) {}
    assert!(late.pixels() == g.pixels(), "who comes later has the same");
}

#[test]
fn drifts_lie_along_the_wind() {
    let change = |wind: f32| {
        let mut g = SnowGround::new(16, 16).unwrap();
        g.look([5, 6], [wind, wind + 1.0], 0.0, [0.0; 2]);
        let g = done(g);
        let step = |dx: f32, dy: f32| {
            (0..1600).map(|k| ((k % 40) as f32 * 3.7 + 3.0, (k / 40) as f32 * 3.7 + 3.0)).map(|(x, y)| (at(&g, x + dx, y + dy)[1] - at(&g, x, y)[1]).abs()).sum::<f32>()
        };
        (step(3.0, 0.0), step(0.0, 3.0))
    };
    let (along, over) = change(0.0);
    assert!(along * 1.3 < over, "{along} {over}");
    let (over, along) = change(core::f32::consts::FRAC_PI_2);
    assert!(along * 1.3 < over, "{along} {over}");
}

#[test]
fn past_the_area_roads_run_out_and_the_rim_is_even() {
    let g = done(country());
    assert!(at(&g, 15.0, -5.0)[0] < 0.6, "straight on");
    let n = g.side();
    for k in 0..n {
        for t in [k, k * n, n * n - 1 - k, n * n - 1 - k * n] {
            assert_eq!(g.pixels().unwrap()[4 * t..4 * t + 4], [255, 128, 0, 0]);
        }
    }
}

#[test]
fn snow_lies_thinner_under_trees() {
    let of = |corners: [u32; 4]| {
        let mut g = SnowGround::new(8, 8).unwrap();
        (0..64).for_each(|k| g.tile(k % 8, k / 8, Tile { id: 1, turns: 0, sides: [0; 4], corners }));
        spread_of(&done(g), 1, [0.0; 2], [80.0; 2]).0
    };
    let (open, wood) = (of([0; 4]), of([says::TREES; 4]));
    assert!((0.05..0.2).contains(&(open - wood)), "{open} {wood}");
    // one wooded corner, the top left, is turned with its tile
    let mut g = SnowGround::new(1, 1).unwrap();
    g.tile(0, 0, Tile { id: 1, turns: 1, sides: [0; 4], corners: [says::TREES, 0, 0, 0] });
    assert_eq!(g.trees, [1, 0, 0, 0]);
}

#[test]
fn nothing_it_is_fed_breaks_it() {
    let mut g = SnowGround::new(2, 2).unwrap();
    for bad in [f32::NAN, f32::INFINITY, -1e30, 1e9] {
        g.faces(&[Face { p: [[bad, 0.0, 0.0], [1.0, bad, 0.0], [5.0, 5.0, bad]], surface: GRASS }]);
        g.marks(&[Face { p: [[bad; 3]; 3], surface: 0 }], bad);
        g.fire([bad, 0.0, bad]);
        g.look([u32::MAX, 0], [bad, -bad], bad, [bad, -bad]);
    }
    g.faces(&[Face { p: [[3.0; 3]; 3], surface: u32::MAX }, Face { p: [[3.0; 3]; 3], surface: GRASS }]);
    g.fire([-500.0, 900.0, 0.0]);
    g.tile(-1, 0, Tile::default());
    g.tile(0, 7, Tile::default());
    g.tile(0, 0, tile(i32::MIN, i32::MIN, [u32::MAX; 4]));
    g.tileset(b"[TILE99999999999DOOR0]\nX=1\n[TILE1DOOR0]\nX=nan\nY=1e9\n[TILEDOOR0]\nX=2\n[TILE");
    assert!(!g.step(5), "it is still fed");
    let mut g = done(g);
    let (was, n) = (g.pixels().unwrap().to_vec(), g.side());
    assert_eq!(was.len(), n * n * 4);
    // and what comes too late changes nothing
    g.faces(&floor([0.0, 20.0], [0.0, 20.0], 0.0, DIRT));
    g.tile(0, 0, tile(1, 0, [says::ROAD; 4]));
    g.close();
    assert!(g.step(10) && g.pixels().unwrap() == was);
    let said: Vec<String> = vec![format!("{:?}", hooks(b"[TILE1DOOR0]\nX=nan\nY=1e9\n"))];
    assert_eq!(said[0], "[Hook { tile: 1, at: [0.0, 5.0] }]");
}

#[test]
fn what_lies_between_the_drifts_nodes_has_no_corners() {
    let of = |v: [f32; 4], t: f32| curve(t).iter().zip(v).map(|(w, v)| w * v).sum::<f32>();
    let v = [0.3, -1.0, 2.0, 0.5, -0.7];
    let (left, right) = ([v[0], v[1], v[2], v[3]], [v[1], v[2], v[3], v[4]]);
    assert!((of([1.0; 4], 0.37) - 1.0).abs() < 1e-6, "even stays even");
    assert!((of(left, 1.0) - of(right, 0.0)).abs() < 1e-6, "one piece goes on where the other ends");
    let slopes = [of(left, 1.0) - of(left, 0.99), of(right, 0.01) - of(right, 0.0)].map(|d| d / 0.01);
    assert!((slopes[0] - slopes[1]).abs() < 0.05, "and as steep: {slopes:?}");

    // in the map: the slope turns no more sharply on the lines of the nodes than between them, where the light would show it
    let mut g = SnowGround::new(8, 8).unwrap();
    g.look([7, 7], [0.6, 0.6], 0.0, [0.0; 2]);
    g.close();
    let g = done(g);
    let (n, px) = (g.side(), g.pixels().unwrap());
    let drift = |x: usize, y: usize| i32::from(px[4 * (y * n + x) + 1]);
    let mut turns = [0i32; FIELD_STEP];
    for y in 60..n - 60 {
        for x in 60..n - 60 {
            turns[x % FIELD_STEP] += (drift(x - 1, y) - 2 * drift(x, y) + drift(x + 1, y)).abs();
        }
    }
    let (least, most) = (turns.iter().min().unwrap(), turns.iter().max().unwrap());
    assert!(*most < least * 3 / 2, "{turns:?}");
}
