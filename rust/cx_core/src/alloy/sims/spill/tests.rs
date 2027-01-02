use std::vec;
use std::vec::Vec;

use super::field::{CELL, CELLS, FLOOR_PAGES, Floor, PAGE, ROW, SHEET, SHEET_DEPTH, Shown, Tri, calm, crevices, steep};
use super::prints::{Step, marks};
use super::sources::{Does, Sources, Stand};
use super::table::{FluidRow, Impact, MAX_ROWS, parse};
use super::view::View;
use super::wounds::{Struck, Swing, Wounds, hit_of, with_blood};
use super::blades::{BLOOD, Blades};
use super::drops::Drop;
use super::walls::Frame;
use super::{Ask, STEP, Spill};

const TABLE: &[u8] = b"2DA V2.0\r\nDEFAULT: ****\r\n\r\n   Model  Liters Power Pitch Viscosity Stickiness Dry Colour Note\r\n\
0  FX_Blood 2.5 6 -20 0.15 0.35 0 0x7A0A0A \"a b\"\r\n1 **** 9 9 9 9 9 9 9 x\r\n2 fx_oil lots nan 500 -3 2 **** red x\r\n3 fx_blood 1\r\n";

fn plain(rows: &[(f32, f32)]) -> Spill {
    let mut s = Spill::default();
    s.set_rows(rows.iter().map(|&(viscosity, stickiness)| FluidRow { viscosity, stickiness, dry: 0.0, ..FluidRow::default() }).collect());
    s
}

fn ask(object: u32, at: [f32; 3], liters: f32) -> Ask {
    Ask { object, row: 0, at, faces: [1.0, 0.0], liters: Some(liters), impact: None, pour: None }
}

/// Runs `secs`, capturing each floor asked for from `bed` (`None` is no floor).
fn run(s: &mut Spill, secs: f32, bed: &dyn Fn(f32, f32) -> Option<f32>) {
    let frame = STEP * 4.0;
    for _ in 0..(secs / frame) as usize {
        while let Some(a) = s.take_ask() {
            let mut d = Vec::with_capacity(SHEET * SHEET);
            for y in 0..SHEET {
                for x in 0..SHEET {
                    let z = bed(a.x + (x as f32 + 0.5) * CELL, a.y + (y as f32 + 0.5) * CELL).filter(|&z| z <= a.top);
                    d.push(z.map_or(0.0, |z| 1.0 - (a.top - z) / SHEET_DEPTH));
                }
            }
            assert!(s.land_sheet(a.id, Some(&d), &[], &[]));
        }
        s.advance(frame);
        s.run_ahead(400);
    }
}

/// Every wet cell's middle and film.
fn wet(s: &mut Spill) -> Vec<([f32; 2], f32)> {
    let mut out = [Shown::default(); CELLS];
    let mut all = Vec::new();
    s.again();
    for i in 0..FLOOR_PAGES {
        let Some((c, _)) = s.page_corner(i) else { continue };
        if s.show(i, &mut out).is_none() {
            continue;
        }
        for y in 0..PAGE {
            for x in 0..PAGE {
                let h = (out[(y + 1) * ROW + x + 1].packed & 0xFFFF) as f32 / 64_000.0;
                if h > 1e-4 {
                    all.push(([c[0] + (x as f32 + 0.5) * CELL, c[1] + (y as f32 + 0.5) * CELL], h));
                }
            }
        }
    }
    all
}

fn whole(s: &Spill, liters: f64) {
    let have = s.volume() + s.field.lost() + s.walls.fields().map(|w| w.lost()).sum::<f64>();
    assert!((have - liters * 1e-3).abs() < liters * 1e-3 * 0.01, "{liters} l poured, {} l there", have * 1e3);
}

#[test]
fn the_table_reads_rows_by_column_name_and_a_bad_cell_is_its_default() {
    let rows = parse(TABLE);
    assert_eq!(rows.len(), 4, "a row keeps the game's number, named or not");
    assert_eq!((rows[0].liters, rows[0].impact.power, rows[0].impact.pitch, rows[0].dry), (2.5, 6.0, -20.0, 0.0));
    assert_eq!(rows[0].colour.map(|c| (c * 255.0) as u8), [0x7A, 0x0A, 0x0A]);
    let (oil, stock) = (rows[2], FluidRow::default());
    assert_eq!((oil.liters, oil.impact.power, oil.impact.pitch), (stock.liters, stock.impact.power, 90.0));
    assert_eq!((oil.viscosity, oil.stickiness, oil.dry, oil.colour), (0.0, 1.0, stock.dry, stock.colour));
    let mut s = Spill::default();
    s.set_rows(rows);
    assert_eq!((s.row_of(b"FX_BLOOD"), s.row_of(b"fx_oil"), s.row_of(b"fx_bloo"), s.row_of(b"")), (Some(3), Some(2), None, None));
}

#[test]
fn a_hostile_table_neither_panics_nor_outgrows_a_byte() {
    for cut in 0..TABLE.len() {
        parse(&TABLE[..cut]);
    }
    let mut long = b"2DA V2.0\n\nModel\n".to_vec();
    (0..600).for_each(|_| long.extend_from_slice(b"0 a\n"));
    assert_eq!(parse(&long).len(), MAX_ROWS);
    assert!(parse(b"2DA V2.0\n\nLiters\n0 4\n").is_empty());
}

#[test]
fn a_puddle_on_a_flat_floor_is_round_keeps_its_volume_and_comes_to_rest() {
    round(0.15, 0.2);
}

#[test]
fn a_clinging_puddle_is_round_too() {
    round(0.25, 0.4);
    round(0.3, 0.7);
}

fn round(viscosity: f32, stickiness: f32) {
    let mut s = plain(&[(viscosity, stickiness)]);
    s.pour(&ask(7, [1.28, 1.28, 0.0], 1.0));
    run(&mut s, 14.0, &|_, _| Some(0.0));
    whole(&s, 1.0);
    let cells = wet(&mut s);
    let area = cells.len() as f32 * CELL * CELL;
    assert!((0.25..1.4).contains(&area), "{area} m2");
    // the farthest along the axes against along the diagonals: a scheme that knows only four neighbours makes a diamond
    let far = |ax: [f32; 2]| cells.iter().map(|(p, _)| ((p[0] - 1.28) * ax[0] + (p[1] - 1.28) * ax[1]).abs()).fold(0.0, f32::max);
    let (axis, diag) = (far([1.0, 0.0]).max(far([0.0, 1.0])), far([0.7071, 0.7071]).max(far([0.7071, -0.7071])));
    assert!((0.8..1.25).contains(&(axis / diag)), "axis {axis} m, diagonal {diag} m");
    run(&mut s, 30.0, &|_, _| Some(0.0));
    assert!(!s.busy(), "a settled puddle still costs its steps");
}

fn tiles(x: f32, y: f32) -> f32 {
    if x.rem_euclid(0.3) < 0.02 || y.rem_euclid(0.3) < 0.02 { -0.004 } else { 0.0 }
}

#[test]
fn the_joints_of_a_tiled_floor_fill_first() {
    let mut s = plain(&[(0.15, 0.2)]);
    s.pour(&ask(1, [1.1, 1.1, 0.0], 1.0));
    run(&mut s, 12.0, &|x, y| Some(tiles(x, y)));
    whole(&s, 1.0);
    let cells = wet(&mut s);
    let (joint, top): (Vec<_>, Vec<_>) = cells.iter().partition(|(p, _)| tiles(p[0], p[1]) < 0.0);
    let mean = |c: &[&([f32; 2], f32)]| c.iter().map(|v| v.1).sum::<f32>() / c.len().max(1) as f32;
    assert!(mean(&joint) > 2.0 * mean(&top), "{} mm in the joints, {} mm on the tiles", mean(&joint) * 1e3, mean(&top) * 1e3);
}

/// Stones of 31 cm with joints of 4 cm between them, 12 mm deep.
fn cobbles(x: f32, y: f32) -> f32 {
    let into = x.rem_euclid(0.35).min(y.rem_euclid(0.35));
    if into < 0.04 { -0.012 } else { 0.0 }
}

fn slow(liters: f32) -> Spill {
    let mut s = Spill::default();
    s.set_rows(vec![FluidRow { viscosity: 0.25, stickiness: 0.2, edge: 1.2, pour: 10.0, radius: 0.12, dry: 0.0, ..FluidRow::default() }]);
    s.pour(&ask(1, [2.29, 2.29, 0.0], liters));
    s
}

#[test]
fn a_fluid_keeps_to_the_crevices_while_they_lead_on() {
    let mut s = slow(4.0);
    run(&mut s, 40.0, &|x, y| Some(cobbles(x, y)));
    whole(&s, 4.0);
    let cells = wet(&mut s);
    // the stone it is poured on gets wet, and those beside it may
    let past = |p: &[f32; 2]| !(1.75..2.8).contains(&p[0]) || !(1.75..2.8).contains(&p[1]);
    let wet = cells.iter().filter(|(p, _)| past(p));
    let (all, joint) = (wet.clone().count(), wet.filter(|(p, _)| cobbles(p[0], p[1]) < 0.0).count());
    assert!(joint > 2000 && (all - joint) * 50 < joint, "{joint} cells wet in the joints, {} on the stones", all - joint);
}

#[test]
fn a_fluid_climbs_the_stones_once_the_crevices_are_full() {
    let mut s = slow(9.0);
    // a basin a metre wide
    let inside = |x: f32, y: f32| (1.75..2.8).contains(&x) && (1.75..2.8).contains(&y);
    run(&mut s, 40.0, &|x, y| Some(if inside(x, y) { cobbles(x, y) } else { 0.2 }));
    whole(&s, 9.0);
    let tops = wet(&mut s).iter().filter(|(p, _)| inside(p[0], p[1]) && cobbles(p[0], p[1]) == 0.0).count();
    assert!(tops > 7500, "{tops} of 8649 cells of stone are wet");
}

#[test]
fn a_joint_is_a_crevice_and_a_slope_or_a_stair_is_none() {
    let sheet = |f: &dyn Fn(f32, f32) -> f32| crevices(&(0..SHEET * SHEET).map(|k| f((k % SHEET) as f32 * CELL, (k / SHEET) as f32 * CELL)).collect::<Vec<_>>());
    let edge = |k: usize| !(40..SHEET - 40).contains(&(k % SHEET)) || !(40..SHEET - 40).contains(&(k / SHEET));
    for flat in [sheet(&|x, y| x * 0.3 - y * 0.2), sheet(&|x, _| -0.15 * (x / 0.32).floor())] {
        assert!(flat.iter().enumerate().all(|(k, &g)| g == 0 || edge(k)));
    }
    let gap = sheet(&|x, y| cobbles(x + 0.005, y + 0.005));
    let at = |x: usize, y: usize| gap[y * SHEET + x];
    assert_eq!((at(142, 120), at(120, 120)), (100, -1));
    assert!(at(145, 120) < -50, "a stone's edge does not know its joint");
}

#[test]
fn thick_and_sticky_fluids_spread_less() {
    let area = |v, st| {
        let mut s = plain(&[(v, st)]);
        s.pour(&ask(1, [1.28, 1.28, 0.0], 1.0));
        run(&mut s, 6.0, &|x, _| Some(x * -0.08));
        whole(&s, 1.0);
        wet(&mut s).len()
    };
    let (water, syrup, tar) = (area(0.0, 0.0), area(1.0, 0.1), area(1.0, 0.9));
    assert!(water > 2 * syrup && syrup > tar, "water {water}, syrup {syrup}, tar {tar} cells");
}

#[test]
fn it_runs_down_stairs_onto_the_next_sheet_and_off_the_edge_of_the_world() {
    let mut s = plain(&[(0.0, 0.0)]);
    s.pour(&ask(1, [4.6, 1.0, 0.0], 6.0));
    // stairs down to the east, 15 cm a step, across the sheet's edge at 5.12 m; nothing past 6 m
    run(&mut s, 14.0, &|x, _| (x < 6.0).then(|| if x < 4.0 { 0.5 } else { -0.15 * ((x - 4.0) / 0.32).floor() }));
    whole(&s, 6.0);
    let far = wet(&mut s).iter().map(|c| c.0[0]).fold(0.0, f32::max);
    assert!(far > 5.6, "it stopped at {far} m");
    assert!(s.field.lost() > 0.0, "it stood at the edge of the world");
}

#[test]
fn a_throw_lands_where_it_was_aimed() {
    let middle = |power, direction, faces| {
        let mut s = plain(&[(0.15, 0.3)]);
        let impact = Impact { power, direction, pitch: 10.0, scatter: 8.0 };
        s.pour(&Ask { impact: Some(impact), faces, ..ask(1, [2.0, 2.0, 0.0], 0.5) });
        run(&mut s, 4.0, &|_, _| Some(0.0));
        whole(&s, 0.5);
        let c = wet(&mut s);
        let all: f32 = c.iter().map(|v| v.1).sum();
        [0, 1].map(|k| c.iter().map(|v| (v.0[k] - 2.0) * v.1).sum::<f32>() / all)
    };
    let (still, east, left) = (middle(0.0, 0.0, [1.0, 0.0]), middle(5.0, 0.0, [1.0, 0.0]), middle(5.0, 90.0, [1.0, 0.0]));
    assert!(still[0].abs() < 0.1 && still[1].abs() < 0.1, "{still:?}");
    assert!(east[0] > 0.6 && east[1].abs() < 0.3, "{east:?}");
    assert!(left[1] > 0.6 && left[0].abs() < 0.3, "{left:?}");
    assert!(middle(8.0, 0.0, [1.0, 0.0])[0] > east[0] + 0.3, "more power throws no farther");
}

#[test]
fn a_throw_at_a_wall_ends_at_its_foot() {
    let mut s = Spill::default();
    s.set_rows(vec![FluidRow { height: 0.1, dry: 0.0, ..FluidRow::default() }]);
    let impact = Impact { power: 7.0, direction: 0.0, pitch: 5.0, scatter: 5.0 };
    s.pour(&Ask { impact: Some(impact), ..ask(1, [2.0, 2.0, 0.0], 0.5) });
    run(&mut s, 4.0, &|x, _| Some(if x > 2.6 { 0.38 } else { 0.0 }));
    whole(&s, 0.5);
    let c = wet(&mut s);
    let past = c.iter().filter(|v| v.0[0] > 2.62).map(|v| v.1).sum::<f32>() / c.iter().map(|v| v.1).sum::<f32>();
    assert!(past < 0.1, "{past} of it went through the wall");
}

/// A wall over the sheet's top is hollow from above: the floor shows inside it.
#[test]
fn a_wall_the_capture_looks_into_still_holds_the_fluid() {
    let past = |walls: &[Tri]| {
        let mut s = plain(&[(0.0, 0.0)]);
        s.pour(&ask(1, [1.0, 1.0, 0.0], 1.5));
        for _ in 0..180 {
            while let Some(a) = s.take_ask() {
                let floor = 1.0 - a.top / SHEET_DEPTH;
                assert!(s.land_sheet(a.id, Some(&vec![floor; SHEET * SHEET]), walls, &[]));
            }
            s.advance(STEP * 4.0);
        }
        whole(&s, 1.5);
        wet(&mut s).iter().filter(|c| c.0[0] - 0.3 * c.0[1] > 1.32).count()
    };
    // askew, so its footprint is a staircase of cells
    let at = |y: f32, z: f32| [1.3 + 0.3 * y, y, z];
    let quad = [[at(-4.0, 0.0), at(5.0, 0.0), at(5.0, 3.0)], [at(-4.0, 0.0), at(5.0, 3.0), at(-4.0, 3.0)]];
    assert!(quad.iter().all(steep) && !steep(&[[0.0; 3], [1.0, 0.0, 0.2], [0.0, 1.0, 0.0]]));
    assert!(past(&[]) > 100);
    assert_eq!(past(&quad), 0, "it ran through the wall");
    let sill = quad.map(|t| t.map(|p| [p[0], p[1], p[2] + 1.0]));
    assert!(past(&sill) > 100, "what hangs over the floor stopped it");
}

#[test]
fn more_liters_pour_the_difference_and_the_same_again_pours_nothing() {
    let mut s = plain(&[(0.0, 0.0)]);
    for (liters, there) in [(1.0, 1.0), (1.0, 1.0), (1.5, 1.5), (0.5, 1.5)] {
        s.pour(&ask(3, [1.0, 1.0, 0.0], liters));
        run(&mut s, 1.0, &|_, _| Some(0.0));
        whole(&s, there);
    }
    s.forget(3);
    whole(&s, 1.5);
    s.pour(&ask(3, [1.0, 1.0, 0.0], 1.0));
    whole(&s, 2.5);
}

#[test]
fn a_film_dries_its_stain_fades_and_its_pages_go() {
    let mut s = Spill::default();
    s.set_rows(vec![FluidRow { dry: 2.0, ..FluidRow::default() }]);
    s.pour(&ask(1, [1.28, 1.28, 0.0], 0.2));
    run(&mut s, 3.0, &|_, _| Some(0.0));
    assert!((0..s.slots()).any(|i| s.page_corner(i).is_some()));
    run(&mut s, 12.0, &|_, _| Some(0.0));
    assert!((0..s.slots()).all(|i| s.page_corner(i).is_none()), "a dry floor keeps its pages");
}

#[test]
fn a_floor_that_never_lands_and_numbers_that_are_none_do_no_harm() {
    let mut s = plain(&[(0.0, 0.0)]);
    s.pour(&Ask { row: 9, ..ask(1, [0.0; 3], 1.0) });
    s.pour(&ask(1, [f32::NAN, 0.0, 0.0], 1.0));
    assert!(!s.busy());
    s.pour(&ask(1, [0.0; 3], 1.0));
    let a = s.take_ask().unwrap();
    assert!(!s.land_sheet(a.id, Some(&[0.5; 9]), &[], &[]) && !s.land_sheet(a.id + 1, None, &[], &[]));
    assert_eq!(s.take_ask().map(|b| b.id), Some(a.id), "a capture that failed is asked again");
    (0..2000).for_each(|_| _ = s.advance(1.0 / 60.0));
    s.advance(f32::NAN);
    assert_eq!(s.field.floor([0.0; 2], 0.1), Floor::Unknown);
}

#[test]
fn an_unseen_pool() {
    if std::env::var("SPILL_PICTURES").is_ok() {
        unseen();
    }
}

/// `SPILL_PICTURES=<folder> cargo test -p cx_core spill::tests::pictures` draws what the numbers above do not show.
#[test]
fn pictures() {
    let Ok(dir) = std::env::var("SPILL_PICTURES") else { return };
    type Bed = fn(f32, f32) -> Option<f32>;
    let beds: [(&str, Bed); 3] = [
        ("flat", |_, _| Some(0.0)),
        ("tiles", |x, y| Some(tiles(x, y))),
        ("slope", |x, y| Some(tiles(x, y) - 0.05 * x)),
    ];
    let throws = [("drop", 0.0, 0.0, 10.0), ("fling", 5.0, 10.0, 12.0), ("slam", 7.0, -60.0, 35.0)];
    for (bed_name, bed) in beds {
        for (throw, power, pitch, scatter) in throws {
            let mut s = plain(&[(0.15, 0.35)]);
            let impact = Impact { power, direction: 0.0, pitch, scatter };
            let z = bed(1.2, 2.56).unwrap();
            s.pour(&Ask { impact: Some(impact), ..ask(1, [1.2, 2.56, z], 1.5) });
            let t = std::time::Instant::now();
            run(&mut s, 8.0, &|x, y| bed(x, y));
            std::println!("{bed_name} {throw}: {:.0} ms for 8 s", t.elapsed().as_secs_f64() * 1e3);
            const S: usize = 512;
            let mut px: Vec<u8> = (0..S * S)
                .flat_map(|k| if bed_name != "flat" && tiles((k % S) as f32 * CELL + 0.005, (k / S) as f32 * CELL + 0.005) < 0.0 { [105; 3] } else { [185; 3] })
                .collect();
            for (p, h) in wet(&mut s) {
                let (x, y) = ((p[0] / CELL) as usize, (p[1] / CELL) as usize);
                if x < S && y < S {
                    let a = 1.0 - (-h / 0.0008).exp();
                    for (c, to) in px[(y * S + x) * 3..][..3].iter_mut().zip([110.0, 6.0, 8.0]) {
                        *c = (*c as f32 * (1.0 - a) + to * a) as u8;
                    }
                }
            }
            let mut file = std::format!("P6\n{S} {S}\n255\n").into_bytes();
            file.extend(px);
            std::fs::write(std::format!("{dir}/{bed_name}_{throw}.ppm"), file).unwrap();
        }
    }
    let joint = |y: f32, z: f32| if (y + if (z / 0.3).rem_euclid(2.0) < 1.0 { 0.0 } else { 0.25 }).rem_euclid(0.5) < 0.03 || z.rem_euclid(0.3) < 0.03 { -0.012 } else { 0.0 };
    for (name, relief) in [("smooth", (|_, _| 0.0) as fn(f32, f32) -> f32), ("bricks", joint)] {
        let mut s = thrown(0.7);
        let mut at = 0.0;
        for until in [0.7f32, 1.5, 4.0, 15.0] {
            let t = std::time::Instant::now();
            before_a_wall(&mut s, until - at, &relief);
            std::println!("wall {name} {until}: {:.0} ms for {:.1} s, busy {}, {} in the air, lost {}", t.elapsed().as_secs_f64() * 1e3, until - at, s.busy(), s.flying().len(), s.field.lost());
            at = until;
            const S: usize = 300;
            let mut px: Vec<u8> = (0..S * S).flat_map(|k| if relief((k % S) as f32 * CELL - 1.495, 2.995 - (k / S) as f32 * CELL) < 0.0 { [105; 3] } else { [185; 3] }).collect();
            for (p, h) in on_walls(&mut s) {
                let (x, y) = (((p[1] + 1.5) / CELL) as usize, ((3.0 - p[2]) / CELL) as usize);
                if x < S && y < S {
                    let a = 1.0 - (-h / 0.0004).exp();
                    for (c, to) in px[(y * S + x) * 3..][..3].iter_mut().zip([110.0, 6.0, 8.0]) {
                        *c = (*c as f32 * (1.0 - a) + to * a) as u8;
                    }
                }
            }
            let mut file = std::format!("P6\n{S} {S}\n255\n").into_bytes();
            file.extend(px);
            std::fs::write(std::format!("{dir}/wall_{name}_{until}.ppm"), file).unwrap();
        }
    }
    unseen();
}

/// What a pool nobody saw costs.
fn unseen() {
    let mut s = Spill::default();
    s.set_rows(vec![FluidRow { viscosity: 0.25, stickiness: 0.2, edge: 1.2, pour: 20.0, radius: 0.12, instant: 1, ..FluidRow::default() }]);
    s.pour(&ask(1, [2.29, 2.29, 0.0], 2.0));
    let (t, mut n) = (std::time::Instant::now(), 0);
    while s.busy() && n < 200 {
        run(&mut s, STEP * 4.0, &|x, y| Some(cobbles(x, y)));
        n += 1;
    }
    std::println!("2 l unseen: {:.0} ms, {n} calls, {} cells", t.elapsed().as_secs_f64() * 1e3, wet(&mut s).len());
}

/// A camera at `eye` looking down its nose at the ground, x right and y up the screen, 90 degrees wide and high.
fn down(eye: [f32; 3]) -> [f32; 16] {
    let mut m = [0.0; 16];
    (m[0], m[5], m[10], m[11]) = (1.0, 1.0, 0.01, -1.0);
    (m[12], m[13], m[14], m[15]) = (-eye[0], -eye[1], 0.1, eye[2]);
    m
}

#[test]
fn a_pixel_finds_the_ground_it_shows() {
    let eye = [100.0, 200.0, 10.0];
    let v = View::new(&down(eye), eye, [0.01, 0.1], [200.0, 100.0]).unwrap();
    let p = v.page(3, [102.0, 201.0], [0.0, 0.01], &Frame::default()).unwrap();
    // the ground 10 m down spans 20 m over 200 pixels across and 100 up
    let at = |x: f32, y: f32| core::array::from_fn::<f32, 3, _>(|k| (p.ray[k] + x * p.ray_x[k] + y * p.ray_y[k]) * 10.0);
    let [x, y, z] = at(120.0, 55.0);
    assert!((x - 2.05).abs() < 1e-3 && (y - 1.1).abs() < 1e-3 && (z + 10.0).abs() < 1e-3, "{x} {y} {z}");
    assert!(p.rect[0] <= 120 && p.rect[2] >= 132 && p.rect[1] <= 55 && p.rect[3] >= 61 && p.rect[2] < 136, "{:?}", p.rect);
    assert_eq!((p.page[0], p.page[1], p.page[2]), (2.0, 1.0, 3.0));
    assert!(v.page(0, [130.0, 201.0], [0.0, 0.01], &Frame::default()).is_none(), "a page off the screen is dispatched");
    assert!(v.page(0, [102.0, 201.0], [12.0, 12.1], &Frame::default()).is_none(), "a page behind the eye is dispatched");
    assert_eq!(v.page(0, [99.5, 199.5], [9.9, 10.1], &Frame::default()).unwrap().rect, [0, 0, 200, 100], "a page round the eye covers the screen");
    assert!(View::new(&[0.0; 16], eye, [0.0; 2], [1.0; 2]).is_none());
    // what lies on a metre of snow shows further up and out than what lies on the ground
    let on = v.snowed(1.0).page(3, [102.0, 201.0], [0.0, 0.01], &Frame::default()).unwrap();
    assert_eq!((p.over, on.over), ([0.0; 4], [0.0, 0.0, 0.0, 1.0]));
    assert!(on.rect[2] > p.rect[2] && on.rect[3] > p.rect[3] && on.rect[..2] == p.rect[..2], "{:?} against {:?}", on.rect, p.rect);
    let wall = Frame { over: [0.0, -1.0], ..Frame::default() };
    let of = |v: View| v.page(0, [1.0, 1.0], [-0.1, 0.0], &wall).map(|p| p.over[3]);
    assert!(of(v.snowed(1.0)).is_none_or(|snow| snow == 0.0), "no snow stands out of a wall");
}

fn stand(x: f32, distance: f32) -> Stand {
    Stand { at: [x, 0.0, 0.0], faces: [0.0, 2.0], distance, in_view: true }
}

fn pours(d: Does) -> (Ask, bool) {
    let Does::Pours(a, s) = d else { panic!("{d:?} is no pour") };
    (a, s)
}

#[test]
fn an_object_pours_once_what_its_script_asked() {
    let rows = parse(b"2DA V2.0\n\n   Model Liters\n0  fx_wine 0.75\n");
    let mut s = Sources::new();
    assert!(s.mint(&rows, 7, b"FX_wine") && !s.mint(&rows, 8, b"plc_chair"));
    s.tick(60.0);
    assert_eq!(s.stand(7, &stand(1.0, 5.0), 0.1), Does::Waits);
    assert!(s.set(7, b"cxfluidliters", b"2.5") && s.set(7, b"CxFluidImpact", b"4 90 -30, 5") && !s.set(7, b"CxBuoyancy", b"1"));
    let (a, settled) = pours(s.stand(7, &stand(1.0, 5.0), 0.1));
    assert_eq!((a.liters, a.impact, a.faces, settled), (Some(2.5), Some(Impact { power: 4.0, direction: 90.0, pitch: -30.0, scatter: 5.0 }), [0.0, 1.0], false));
    assert_eq!(s.stand(7, &stand(1.0, 5.0), 0.1), Does::Waits);
    // an object that stood there before the table was read, its uniforms set already; told of twice it keeps them
    s.set(12, b"CxFluidLiters", b"4");
    assert_eq!(s.stand(12, &stand(12.0, 5.0), 1.0), Does::Draws);
    assert!(s.mint(&rows, 12, b"fx_wine") && s.mint(&rows, 12, b"fx_wine"));
    assert_eq!(pours(s.stand(12, &stand(12.0, 5.0), 1.0)).0.liters, Some(4.0));
    s.mint(&rows, 12, b"fx_wine");
    assert_eq!(s.stand(12, &stand(12.0, 5.0), 1.0), Does::Waits);
    s.died(12);
    // a script may ask for another row than the model's
    s.mint(&rows, 11, b"fx_wine");
    s.set(11, b"CxFluidRow", b"3");
    assert_eq!(pours(s.stand(11, &stand(9.0, 5.0), 1.0)).0.row, 3);
    s.died(11);
    // more of it is the same object's
    s.set(7, b"CxFluidLiters", b"3");
    assert_eq!(pours(s.stand(7, &stand(1.0, 5.0), 0.1)).0.object, a.object);
    // put away by the server far off and sent again: the same name, which the solver has poured
    s.stand(7, &stand(1.0, 40.0), 0.1);
    assert_eq!(s.died(7), None);
    s.mint(&rows, 9, b"fx_wine");
    let (b, settled) = pours(s.stand(9, &stand(1.0, 40.0), 1.0));
    assert!(b.object == a.object && settled);
    // another beside it in the same place is its own, and one destroyed in sight is forgotten
    s.mint(&rows, 10, b"fx_wine");
    let c = pours(s.stand(10, &stand(1.0, 5.0), 1.0)).0;
    assert_ne!(c.object, b.object);
    assert_eq!(s.died(10), Some(c.object));
    assert_eq!(s.stand(10, &stand(1.0, 5.0), 1.0), Does::Draws);
}

#[test]
fn what_comes_up_behind_the_player_s_back_lies_there_already() {
    let rows = parse(b"2DA V2.0\n\n   Model Liters\n0  fx_wine 0.75\n");
    let mut s = Sources::new();
    s.tick(100.0);
    let hidden = Stand { in_view: false, ..stand(1.0, 5.0) };
    s.mint(&rows, 7, b"fx_wine");
    assert!(pours(s.stand(7, &hidden, 1.0)).1);
    // more of it while they look on
    s.set(7, b"CxFluidLiters", b"2");
    assert!(!pours(s.stand(7, &stand(1.0, 5.0), 0.1)).1);
    // a glimpse of its place before it pours will do
    s.mint(&rows, 8, b"fx_wine");
    assert_eq!(s.stand(8, &stand(3.0, 5.0), 0.1), Does::Waits);
    assert!(!pours(s.stand(8, &Stand { at: [3.0, 0.0, 0.0], ..hidden }, 0.1)).1);
}

#[test]
fn what_stands_in_an_area_as_it_comes_up_lies_there_already() {
    let rows = parse(b"2DA V2.0\n\n   Model Liters\n0  fx_wine 0.75\n");
    let mut s = Sources::new();
    s.mint(&rows, 7, b"fx_wine");
    s.tick(100.0);
    assert!(!pours(s.stand(7, &stand(1.0, 5.0), 1.0)).1);
    s.restart(true);
    assert!(pours(s.stand(7, &stand(1.0, 5.0), 1.0)).1);
    s.rename(&[]);
    assert_eq!(s.stand(7, &stand(1.0, 5.0), 1.0), Does::Draws);
}

fn foot(walker: u32, n: u32, at: [f32; 2]) -> Step {
    Step { walker, foot: n % 2, kind: 1 + n % 2, at: [at[0], at[1], 0.0], along: [1.0, 0.0], long: 0.14, wide: 0.05 }
}

/// The stain at a point.
fn stain(s: &mut Spill, at: [f32; 2]) -> f32 {
    let mut out = [Shown::default(); CELLS];
    for i in 0..s.slots() {
        let Some((c, _)) = s.page_corner(i) else { continue };
        let d = [at[0] - c[0], at[1] - c[1]].map(|v| (v / CELL) as i32);
        if d.iter().all(|v| (0..PAGE as i32).contains(v)) {
            s.again();
            if s.show(i, &mut out).is_some() {
                return (out[(d[1] as usize + 1) * ROW + d[0] as usize + 1].packed >> 16 & 0xFF) as f32 / 255.0;
            }
        }
    }
    0.0
}

/// A pool of `liters` walked out of from its middle, half a metre a step: how strong each mark is, from the first dry one on.
fn walked(liters: f32, edge: f32, bed: &dyn Fn(f32, f32) -> Option<f32>) -> Vec<f32> {
    let mut s = Spill::default();
    s.set_rows(vec![FluidRow { viscosity: 0.25, stickiness: 0.2, edge, dry: 0.0, ..FluidRow::default() }]);
    s.pour(&ask(1, [2.0, 2.0, 0.0], liters));
    run(&mut s, 8.0, bed);
    let had = s.volume() + s.field.lost();
    let edge = wet(&mut s).iter().fold(0.0f32, |m, (p, _)| m.max(p[0]));
    let mut out = Vec::new();
    for n in 0..36 {
        let at = [2.0 + 0.5 * n as f32, 2.0 + if n % 2 == 0 { -0.09 } else { 0.09 }];
        s.step(&foot(7, n, at));
        run(&mut s, 0.15, bed);
        if at[0] > edge + 0.3 {
            out.push(stain(&mut s, [at[0] + 0.05, at[1]]));
        }
    }
    let have = s.volume() + s.field.lost() + s.walls.fields().map(|w| w.lost()).sum::<f64>();
    assert!(have <= had * 1.0001 && have > had * 0.93, "{had} m3 walked in, {have} there after");
    out
}

#[test]
fn feet_carry_a_fluid_on_and_the_deeper_they_stood_the_farther() {
    // the marks of the foot that leaves the most: a small puddle wets only one
    let count = |liters: f32, edge: f32| {
        let m = walked(liters, edge, &|_, _| Some(0.0));
        let of = |k: usize| {
            let m: Vec<f32> = m.iter().skip(k).step_by(2).copied().collect();
            let n = m.iter().take_while(|v| **v > 0.5).count();
            assert!(m[..n].windows(2).all(|w| w[1] <= w[0] + 0.12), "a mark is stronger than the one before: {m:?}");
            assert!(m[n..].iter().all(|v| *v < 0.5), "marks come back: {m:?}");
            n
        };
        of(0).max(of(1))
    };
    let (thin, deep) = (count(0.1, 0.5), count(6.0, 8.0));
    assert!(thin >= 2 && deep > thin + 2 && deep < 30, "{thin} marks out of a thin film, {deep} out of a deep pool");
    assert!(marks(2e-4).0 < marks(2e-3).0 && marks(2e-3).0 < marks(2e-2).0 && marks(9.0) == (30.0, 1.0));
}

#[test]
fn a_foot_marks_the_stones_and_not_the_joints() {
    let bed = |x: f32, y: f32| Some(cobbles(x, y));
    let mut s = plain(&[(0.25, 0.2)]);
    s.pour(&ask(1, [0.2, 0.2, 0.0], 3.0));
    run(&mut s, 8.0, &bed);
    s.step(&foot(1, 0, [0.2, 0.2]));
    s.step(&foot(1, 0, [3.0, 3.71]));
    run(&mut s, 1.0, &bed);
    // the sole lies across the joint at 2.8 to 2.84, or past it on the stone
    s.step(&foot(1, 0, [4.24, 3.71]));
    run(&mut s, 1.0, &bed);
    assert!(stain(&mut s, [3.05, 3.71]) > 0.5, "no mark on the stone");
    assert!(stain(&mut s, [4.31, 3.71]) > 0.5 && stain(&mut s, [4.22, 3.71]) == 0.0, "the mark runs through the joint");
}

#[test]
fn a_step_presses_the_film_aside_and_a_dry_foot_marks_nothing() {
    let mut s = plain(&[(0.6, 0.3)]);
    s.pour(&ask(1, [2.0, 2.0, 0.0], 2.0));
    run(&mut s, 6.0, &|_, _| Some(0.0));
    let under = |s: &mut Spill| wet(s).iter().filter(|(p, _)| (p[0] - 2.04).abs() < 0.04 && (p[1] - 2.0).abs() < 0.03).map(|(_, h)| h).sum::<f32>();
    let had = under(&mut s);
    s.step(&foot(1, 0, [2.0, 2.0]));
    assert!(under(&mut s) < had * 0.5, "the film stands under the foot");
    s.step(&foot(2, 0, [6.0, 6.0]));
    run(&mut s, 0.5, &|_, _| Some(0.0));
    assert_eq!(stain(&mut s, [6.05, 6.0]), 0.0);
    for at in [[f32::NAN, 0.0], [f32::MAX, 0.0], [1e9, -1e9]] {
        s.step(&foot(1, 1, at));
        run(&mut s, 0.1, &|_, _| Some(0.0));
    }
}

#[test]
fn what_starts_on_the_ground_wells_up_and_only_what_falls_is_in_the_air() {
    let air = |height: f32, power: f32| {
        let mut s = Spill::default();
        let impact = Impact { power, direction: 0.0, pitch: 20.0, scatter: 5.0 };
        s.set_rows(vec![FluidRow { height, impact, pour: 2.0, dry: 0.0, ..FluidRow::default() }]);
        s.pour(&ask(1, [1.0, 1.0, 0.0], 1.0));
        let mut most = 0;
        for _ in 0..100 {
            run(&mut s, 0.04, &|_, _| Some(0.0));
            most = most.max(s.flying().len());
        }
        whole(&s, 1.0);
        most
    };
    assert_eq!((air(0.03, 0.0), air(0.2, 0.0)), (0, 0));
    assert!(air(0.8, 0.0) > 5 && air(0.03, 3.0) > 5);
}

#[test]
fn a_jittering_film_is_shown_smooth_and_never_under_its_bed() {
    // dry on the left, and one stone that stands out of the film
    let stone = 64 * ROW + 90;
    let bed: Vec<f32> = (0..CELLS).map(|k| if k == stone { 5.004 } else { 5.0 }).collect();
    let film: Vec<f32> = (0..CELLS).map(|k| if k % ROW < 40 { 0.0 } else if k == stone { 1e-4 } else { 0.002 + 0.0004 * ((k * 7 + k / ROW * 5) % 3) as f32 }).collect();
    let mut out = [Shown::default(); CELLS];
    out.iter_mut().enumerate().for_each(|(k, o)| o.surface = bed[k] + film[k]);
    let jumps = |out: &[Shown; CELLS]| (0..CELLS - 1).filter(|k| (45..80).contains(&(k % ROW))).map(|k| (out[k].surface - out[k + 1].surface).abs()).sum::<f32>();
    let before = jumps(&out);
    calm(&mut out, &bed, &film);
    assert!(jumps(&out) < 0.2 * before, "{} of {before}", jumps(&out));
    assert!((0..CELLS).all(|k| out[k].surface >= bed[k]) && out[10].surface == 5.0);
}

#[test]
fn the_model_of_a_hit_says_how_much_it_bleeds_and_of_what() {
    let l = |m: &[u8]| hit_of(m).map(|h| (h.liters, h.blood));
    assert!(l(b"vwp_s_blood_red").unwrap().0 < l(b"VWP_M_Blood_Red").unwrap().0 && l(b"vwp_m_blood_red").unwrap().0 < l(b"vwp_l_blood_red").unwrap().0);
    assert_eq!([b"vwp_l_blood_red", b"vwp_l_blood_grn", b"vwp_l_blood_yel"].map(|m| l(m).unwrap().1), [0, 1, 2]);
    assert!(l(b"vwp_l_low_red").unwrap().0 < l(b"vwp_l_blood_red").unwrap().0);
    for none in [&b"vwp_l_bldspark"[..], b"vwp_s_blood_red_x", b"vwp_x_blood_red", b"vwp_s_blood", b"plc_t01", b""] {
        assert_eq!(hit_of(none), None);
    }
}

fn struck(body: u32) -> Struck {
    Struck { at: [2.3, 2.0, 1.2], faces: [0.0, 1.0], mid: [2.0, 2.0], from: [2.2, 2.0, 1.1], body, part: 4 }
}

#[test]
fn a_wound_throws_once_then_drips_from_its_part_until_it_runs_dry() {
    let rows = with_blood(vec![]);
    let mut w = Wounds::new();
    let mut out = Vec::new();
    assert!(w.mint(&rows, 0, 5, b"vwp_m_blood_grn", None) && !w.mint(&rows, 0, 6, b"plc_t01", None));
    assert_eq!(w.fresh(0), None, "it threw before its effect was in its place");
    w.pass(0.06);
    assert_eq!(w.fresh(0), Some(5));
    w.strike(5, &struck(9), &mut out);
    assert_eq!((w.fresh(0), w.open(0)), (None, Some((9, 4))));
    let sum = |d: &[Drop]| d.iter().map(|d| d.volume).sum::<f32>();
    let thrown = sum(&out);
    assert!(out.iter().all(|d| d.row == 1) && out.iter().map(|d| d.speed[0]).sum::<f32>() > 0.0, "it flies into the creature");
    // the creature walks off, out of sight for a while
    let (mut t, mut last) = (0.0f32, 0.0f32);
    while w.pass(0.05) {
        let n = out.len();
        let from = [2.2 + t, 2.0, 1.1];
        w.bleed(0, (!(2.0..3.0).contains(&t)).then_some(from), 0.05, &mut out);
        assert!(!(2.0..3.0).contains(&t) || out.len() == n);
        for d in &out[n..] {
            assert!((d.at[0] - from[0] - 0.1).abs() < 0.05 && d.at[2] <= 1.2 && d.at[2] > 1.0, "{d:?} drips beside its wound");
            last = t;
        }
        t += 0.05;
    }
    assert!((5.0..14.5).contains(&last), "it dripped for {last} s");
    let all = sum(&out);
    assert!(thrown > 0.3 * 2e-4 && all > 0.7 * 2e-4 && all < 1.02 * 2e-4, "{all} m3 of 200 ml, {thrown} of it thrown");
}

#[test]
fn a_module_row_says_what_a_hit_bleeds_and_a_creature_that_is_gone_stops() {
    let rows = with_blood(parse(b"2DA V2.0\n\n  Model Liters\n0 vwp_s_blood_red 0.5\n"));
    let (mut w, mut out) = (Wounds::new(), Vec::new());
    for o in 1..=5 {
        w.mint(&rows, 1, o, b"vwp_s_blood_red", None);
    }
    w.mint(&rows, 1, 6, b"vwp_s_blood_yel", None);
    w.pass(0.06);
    for o in 1..=5 {
        w.strike(o, &struck(9), &mut out);
    }
    assert!(out.iter().all(|d| d.row == 0));
    assert_eq!((w.open(2), w.open(3)), (Some((9, 4)), None), "a creature keeps three wounds");
    out.clear();
    // one on the ground has nobody to drip from
    w.strike(6, &struck(0), &mut out);
    assert!(out.iter().all(|d| d.row == 3) && w.open(3).is_none());
    assert!((out.iter().map(|d| d.volume).sum::<f32>() - 8e-5).abs() < 1e-7);
    w.gone(9);
    assert!(!w.pass(0.05));
}

#[test]
fn drops_thrown_one_by_one_fly_before_their_floor_is_known_and_land_on_it() {
    let mut s = Spill::default();
    s.set_rows(with_blood(vec![]).into_iter().map(|r| FluidRow { dry: 0.0, ..r }).collect());
    let d = |at: [f32; 3], row: u8| Drop { at, speed: [0.3, 0.0, 0.0], volume: 1e-6, row, ..Drop::NONE };
    (0..40).for_each(|i| s.toss(d([1.0 + 0.02 * i as f32, 1.0, 1.1], 0)));
    s.toss(d([f32::NAN, 1.0, 1.0], 0));
    s.toss(d([1.0, 1.0, 1.0], 9));
    s.advance(STEP * 4.0);
    assert!(s.busy() && s.flying().len() == 40 && s.flying().iter().all(|d| d.at[2] < 1.1));
    let mut was = s.flying()[0].at[2];
    for _ in 0..18 {
        s.advance(STEP * 4.0);
        let now = s.flying()[0].at[2];
        assert!(now < was - 0.005, "it hung in the air, waiting for its floor");
        was = now;
    }
    assert!(was < -0.5);
    run(&mut s, 2.0, &|_, _| Some(0.0));
    whole(&s, 0.04);
    let lies = wet(&mut s);
    let mid = lies.iter().map(|w| w.0[0] * w.1).sum::<f32>() / lies.iter().map(|w| w.1).sum::<f32>();
    assert!(s.flying().is_empty() && (mid - 1.53).abs() < 0.08, "it landed at {mid}, not where it came down");
}

#[test]
fn what_nobody_saw_come_is_there_spread_and_leaves_what_moves_alone() {
    let mut out = [Shown::default(); CELLS];
    let mut both = plain(&[(0.1, 0.1)]);
    both.pour(&ask(1, [1.0, 1.0, 0.0], 0.5));
    let mut alone = plain(&[(0.1, 0.1)]);
    alone.pour(&ask(1, [1.0, 1.0, 0.0], 0.5));
    for s in [&mut both, &mut alone] {
        run(s, 0.6, &|_, _| Some(0.0));
    }
    both.pour_unseen(&ask(2, [9.0, 9.0, 0.0], 1.0));
    let far = |s: &Spill, i: usize| s.page_corner(i).is_some_and(|(c, _)| c[0] > 5.0);
    let (mut waited, mut first) = (0, 0.0);
    while waited < 60 && first == 0.0 {
        run(&mut both, STEP * 4.0, &|_, _| Some(0.0));
        run(&mut alone, STEP * 4.0, &|_, _| Some(0.0));
        assert!(both.flying().iter().all(|d| d.at[0] < 5.0));
        for i in (0..both.slots()).filter(|&i| far(&both, i)).collect::<Vec<_>>() {
            if both.show(i, &mut out).is_some() {
                first += out.iter().map(|o| (o.packed & 0xFFFF) as f32 / 64_000.0).sum::<f32>();
            }
        }
        waited += 1;
    }
    assert!(waited < 40 && first > 0.0, "not there after {waited} frames");
    let near = |s: &mut Spill| wet(s).into_iter().filter(|w| w.0[0] < 5.0).collect::<Vec<_>>();
    assert_eq!(near(&mut both), near(&mut alone), "the other puddle moved with it");
    let area = |s: &mut Spill| wet(s).iter().filter(|w| w.0[0] > 5.0).count() as f32;
    let was = area(&mut both);
    run(&mut both, 6.0, &|_, _| Some(0.0));
    assert!((area(&mut both) / was - 1.0).abs() < 0.12, "it still spreads: {was} cells, then {}", area(&mut both));
    whole(&both, 1.5);
}

#[test]
fn a_row_may_have_nobody_see_it_poured() {
    let rows = parse(b"2DA V2.0\n\n   Model Liters Instant\n0  fx_a 1 1\n1 fx_b 1 0\n2 fx_c 1 ****\n3 fx_d 1 x\n");
    assert_eq!(rows.iter().map(|r| r.instant).collect::<Vec<_>>(), [1, 0, 0, 0]);
    let mut s = Spill::default();
    s.set_rows(rows);
    s.pour(&ask(1, [1.0, 1.0, 0.0], 0.5));
    let mut shown = Vec::new();
    for _ in 0..30 {
        run(&mut s, STEP * 4.0, &|_, _| Some(0.0));
        assert!(s.flying().is_empty());
        shown.push(wet(&mut s).len() as f32);
    }
    let first = shown.iter().copied().find(|&n| n > 0.0).unwrap_or(0.0);
    assert!(first > 0.0 && first > 0.9 * shown[29], "it is shown while it spreads: {shown:?}");
}

#[test]
fn a_desk_put_where_the_floor_was_known_holds_what_is_poured_on_it() {
    let mut s = plain(&[(0.1, 0.1)]);
    s.pour(&ask(1, [1.0, 1.0, 0.0], 0.05));
    run(&mut s, 3.0, &|_, _| Some(0.0));
    s.wipe([1.0, 1.0], 1.0);
    run(&mut s, 3.0, &|_, _| Some(0.0));
    assert!(!s.lies() && s.field.floor([1.5, 1.0], 0.5) == Floor::At(0.0));
    let desk = |x: f32, y: f32| Some(if (1.0..2.0).contains(&x) && (0.5..1.5).contains(&y) { 0.9 } else { 0.0 });
    s.pour(&ask(2, [1.5, 1.0, 0.9], 0.3));
    run(&mut s, 4.0, &desk);
    assert!(matches!(s.field.floor([1.5, 1.0], 1.0), Floor::At(z) if z > 0.89), "it fell through the desk");
    // and more than it holds runs over its edge
    s.pour(&ask(3, [1.5, 1.0, 0.9], 6.0));
    run(&mut s, 6.0, &desk);
    whole(&s, 6.35);
    assert!(wet(&mut s).iter().any(|w| w.0[0] < 0.95), "nothing ran over the edge");
}

#[test]
fn a_puddle_nobody_saw_spread_lies_as_one_that_was_seen() {
    let stones = |x: f32, y: f32| {
        let (u, v) = ((x * 4.0).rem_euclid(1.0), (y * 4.0).rem_euclid(1.0));
        let edge = u.min(1.0 - u).min(v).min(1.0 - v);
        if x > 2.5 { Some(0.3) } else { Some(-0.012 * (1.0 - (edge / 0.09).min(1.0))) }
    };
    let lies = |unseen: bool| {
        let mut s = Spill::default();
        let impact = Impact { power: 2.0, direction: 0.0, pitch: 40.0, scatter: 30.0 };
        s.set_rows(vec![FluidRow { viscosity: 0.25, stickiness: 0.2, edge: 1.2, pour: 0.5, dry: 0.0, impact, ..FluidRow::default() }]);
        let ask = ask(1, [2.0, 2.0, 0.0], 0.3);
        if unseen { s.pour_unseen(&ask) } else { s.pour(&ask) }
        run(&mut s, 0.2, &stones);
        assert_eq!(wet(&mut s).is_empty(), !unseen, "it is not there at once, or the other is");
        run(&mut s, 20.0, &stones);
        whole(&s, 0.3);
        assert!(!s.hides(), "it is not shown yet");
        wet(&mut s)
    };
    let (unseen, seen) = (lies(true), lies(false));
    // one had longer to creep in the joints than the other
    let cells = |w: &[([f32; 2], f32)]| w.iter().map(|w| w.0.map(|v| (v / CELL).floor() as i32)).collect::<std::collections::HashSet<_>>();
    let (a, b) = (cells(&unseen), cells(&seen));
    let both = a.intersection(&b).count() as f32 / a.union(&b).count() as f32;
    assert!(a.len() > 500 && both > 0.93, "{} cells where nobody looked, {} where somebody did, {both} of them in both", a.len(), b.len());
}

/// A wall 3 m along x that looks back at the origin, over a floor at 0, with `relief` m of its own by the place along it and
/// up; run for `secs`.
fn before_a_wall(s: &mut Spill, secs: f32, relief: &dyn Fn(f32, f32) -> f32) {
    let wall = [[3.0, 9.0, 0.0], [3.0, -9.0, 0.0], [3.0, -9.0, 3.0]];
    let upper = [[3.0, 9.0, 0.0], [3.0, -9.0, 3.0], [3.0, 9.0, 3.0]];
    let frame = STEP * 4.0;
    for _ in 0..(secs / frame) as usize {
        while let Some(a) = s.take_ask() {
            let at = |x: usize, y: usize| [a.x + (x as f32 + 0.5) * CELL, a.y + (y as f32 + 0.5) * CELL];
            let f = Frame { origin: a.origin, over: a.over };
            let stands = |k: usize| {
                let [x, y] = at(k % SHEET, k / SHEET);
                if a.over == [0.0; 2] {
                    return (x < 3.0).then_some(0.0);
                }
                assert!(a.over[0] < -0.99, "{:?} is no way out of that wall", a.over);
                let w = f.world([x, y, 0.0]);
                (w[2] < 3.0).then(|| f.local([3.0 - relief(w[1], w[2]), w[1], w[2]])[2])
            };
            let d: Vec<f32> = (0..SHEET * SHEET).map(|k| stands(k).map_or(0.0, |z| 1.0 - (a.top - z) / SHEET_DEPTH)).collect();
            let walls: &[Tri] = if a.over == [0.0; 2] { &[wall, upper] } else { &[] };
            assert!(s.land_sheet(a.id, Some(&d), walls, &[]));
        }
        s.advance(frame);
    }
}

/// Every wet cell of the walls: its place in the world and its film.
fn on_walls(s: &mut Spill) -> Vec<([f32; 3], f32)> {
    let mut out = [Shown::default(); CELLS];
    let mut all = Vec::new();
    s.again();
    for i in FLOOR_PAGES..s.slots() {
        let Some((c, f)) = s.page_corner(i) else { continue };
        if s.show(i, &mut out).is_none() {
            continue;
        }
        for k in (0..CELLS).filter(|k| (1..=PAGE).contains(&(k % ROW)) && (1..=PAGE).contains(&(k / ROW))) {
            let h = (out[k].packed & 0xFFFF) as f32 / 64_000.0;
            if h > 5e-5 {
                all.push((f.world([c[0] + (k % ROW) as f32 * CELL - 0.5 * CELL, c[1] + (k / ROW) as f32 * CELL - 0.5 * CELL, out[k].surface]), h));
            }
        }
    }
    all
}

fn thrown(liters: f32) -> Spill {
    let mut s = Spill::default();
    s.set_rows(vec![FluidRow { viscosity: 0.25, stickiness: 0.2, edge: 1.2, pour: 0.3, dry: 0.0, soak: 0.0, ..FluidRow::default() }]);
    let impact = Impact { power: 7.0, direction: 0.0, pitch: 12.0, scatter: 12.0 };
    s.pour(&Ask { impact: Some(impact), ..ask(1, [0.0, 0.0, 1.0], liters) });
    s
}

#[test]
fn what_is_thrown_at_a_wall_sticks_to_it_runs_down_and_gathers_at_its_foot() {
    let mut s = thrown(0.4);
    before_a_wall(&mut s, 1.0, &|_, _| 0.0);
    whole(&s, 0.4);
    let hit = on_walls(&mut s);
    let sum = |w: &[([f32; 3], f32)]| w.iter().map(|w| w.1).sum::<f32>() * CELL * CELL * 1e3;
    let high = |w: &[([f32; 3], f32)]| w.iter().map(|w| w.0[2] * w.1).sum::<f32>() / w.iter().map(|w| w.1).sum::<f32>();
    assert!(sum(&hit) > 0.1 && hit.iter().all(|w| (w.0[0] - 3.0).abs() < 0.02 && w.0[2] > 0.0), "{} l hang on it", sum(&hit));
    let was = high(&hit);
    before_a_wall(&mut s, 12.0, &|_, _| 0.0);
    whole(&s, 0.4);
    let rest = on_walls(&mut s);
    assert!(sum(&rest) < 0.9 * sum(&hit) && sum(&rest) > 0.02, "{} l of {} are left on it", sum(&rest), sum(&hit));
    assert!(high(&rest) < was - 0.04, "it ran from {was} to {}", high(&rest));
    let foot: f32 = wet(&mut s).iter().filter(|w| w.0[0] > 2.5).map(|w| w.1).sum::<f32>() * CELL * CELL * 1e3;
    assert!(foot > 0.03, "{foot} l stand at its foot");
}

#[test]
fn a_film_on_a_wall_keeps_to_its_joints_and_a_few_drops_stay_where_they_hit() {
    let joint = |y: f32, z: f32| if y.rem_euclid(0.3) < 0.04 || z.rem_euclid(0.3) < 0.04 { -0.012 } else { 0.0 };
    let mut s = thrown(0.7);
    before_a_wall(&mut s, 7.0, &joint);
    let all = on_walls(&mut s);
    let mean = |inside: bool| {
        let of: Vec<f32> = all.iter().filter(|w| (joint(w.0[1], w.0[2]) < 0.0) == inside).map(|w| w.1).collect();
        of.iter().sum::<f32>() / of.len().max(1) as f32
    };
    assert!(mean(true) > 1.25 * mean(false), "{} mm in the joints, {} mm on the stones", mean(true) * 1e3, mean(false) * 1e3);
    let mut s = plain(&[(0.25, 0.2)]);
    (0..5).for_each(|i| s.toss(one(8e-8, [2.0, 0.3 * i as f32, 1.0], [5.0, 0.0, 1.0])));
    before_a_wall(&mut s, 6.0, &|_, _| 0.0);
    let all = on_walls(&mut s);
    assert!((5..60).contains(&all.len()) && all.iter().all(|w| w.0[2] > 0.8), "{all:?}");
}

fn one(volume: f32, at: [f32; 3], speed: [f32; 3]) -> Drop {
    Drop { at, speed, volume, row: 0, ..Drop::NONE }
}

#[test]
fn the_air_stops_a_fine_drop_and_hardly_a_heavy_one() {
    let mut s = plain(&[(0.1, 0.1)]);
    (0..2).for_each(|i| s.toss(one([4e-10, 4e-7][i], [1.0, 1.0 + i as f32, 0.0], [3.0, 0.0, 0.0])));
    run(&mut s, 1.0, &|_, _| None);
    let f = s.flying();
    assert!(f[0].at[0] - 1.0 < 1.3 && f[1].at[0] - 1.0 > 2.4, "{f:?}");
    assert!(f[0].speed[2] > -3.5 && f[1].speed[2] < -7.0, "{f:?}");
}

#[test]
fn a_late_call_makes_the_film_wait_and_not_what_is_in_the_air() {
    let fell = |dt: f32, n: usize| {
        let mut s = plain(&[(0.1, 0.1)]);
        s.toss(one(4e-7, [1.0, 1.0, 0.0], [1.0, 0.0, 0.0]));
        run(&mut s, 0.1, &|_, _| None);
        (0..n).for_each(|_| _ = s.advance(dt));
        s.flying()[0].at[2] - s.behind() * s.flying()[0].speed[2].abs()
    };
    assert!((fell(0.2, 1) - fell(0.02, 10)).abs() < 0.02, "{} and {}", fell(0.2, 1), fell(0.02, 10));
}

#[test]
fn sand_drinks_a_puddle_that_stone_keeps_and_its_stain_goes_sooner() {
    let lies = |kind: u8, secs: f32| {
        let mut s = Spill::default();
        s.set_rows(vec![FluidRow { dry: 200.0, soak: 0.0, ..FluidRow::default() }]);
        s.pour(&ask(1, [1.28, 1.28, 0.0], 0.5));
        s.advance(STEP);
        while let Some(a) = s.take_ask() {
            assert!(s.land_sheet(a.id, Some(&vec![1.0 - a.top / SHEET_DEPTH; SHEET * SHEET]), &[], &[kind; 256]));
        }
        run(&mut s, secs, &|_, _| Some(0.0));
        (s.volume(), s.lies())
    };
    let (stone, sand) = (lies(255, 25.0), lies(2, 25.0));
    assert!(stone.0 > 2.5e-4 && sand.0 < 0.1 * stone.0 && sand.1, "{stone:?} {sand:?}");
    let (dirt, sand) = (lies(3, 7.0), lies(2, 7.0));
    assert!(dirt.0 > 1.1 * sand.0, "{dirt:?} {sand:?}");
    assert_eq!((lies(2, 90.0).1, lies(255, 90.0).1), (false, true));
}

#[test]
fn a_swing_that_draws_blood_leaves_it_on_the_weapon_until_it_dries_or_is_washed_off() {
    let rows = with_blood(vec![]);
    let (mut w, mut out) = (Wounds::new(), Vec::new());
    w.mint(&rows, 0, 5, b"vwp_l_blood_red", Some(Swing { who: 77, off: true }));
    w.mint(&rows, 0, 6, b"vwp_l_blood_red", None);
    assert_eq!(w.drew(), None, "the blow has not landed");
    w.pass(0.06);
    (5..7).for_each(|o| w.strike(o, &struck(9), &mut out));
    let drew = w.drew().unwrap();
    assert_eq!((drew.by, w.drew()), (Swing { who: 77, off: true }, None));
    let mut b = Blades::new();
    b.smear(3, &rows[drew.row as usize], drew.liters);
    let of = |b: &Blades| b.word(0).map(|(o, w)| (o, w >> 4 & 31, w >> 9 & 31, w & 15));
    let first = of(&b).unwrap();
    assert!(b.word(0).unwrap().1 & BLOOD != 0 && first.0 == 3 && first.1 > 4 && first.2 == 31 && first.3 == 0);
    b.pass(50.0);
    assert_eq!(of(&b).unwrap().2, 0, "it is wet for good");
    b.smear(3, &rows[0], 0.1);
    assert!(of(&b).unwrap().1 > first.1 && of(&b).unwrap().2 == 31 && b.word(1).is_none());
    b.wash(0, 30.0);
    b.pass(0.1);
    assert!(b.word(0).is_none());
    b.smear(3, &rows[0], 0.1);
    b.gone(3);
    assert!(b.word(0).is_none());
}

#[test]
fn what_is_new_finds_room_however_much_lies_there() {
    let mut s = plain(&[(0.0, 0.0)]);
    let at = |i: u32| [2.5 + 8.0 * (i % 8) as f32, 2.5 + 8.0 * (i / 8) as f32, 0.0];
    let near = |s: &mut Spill, i: u32| wet(s).iter().filter(|(p, _)| (p[0] - at(i)[0]).abs() < 1.0 && (p[1] - at(i)[1]).abs() < 1.0).count();
    for i in 0..44 {
        s.pour(&ask(i, at(i), 0.1));
        run(&mut s, 0.8, &|_, _| Some(0.0));
    }
    // more puddles than there are sheets: the last lies, and what made way for it is the oldest
    run(&mut s, 1.5, &|_, _| Some(0.0));
    assert!(near(&mut s, 43) > 100 && near(&mut s, 42) > 100 && near(&mut s, 30) > 100);
    assert_eq!(near(&mut s, 0), 0);
    // and what lies about is nothing to it that is in the air
    s.pour(&Ask { impact: Some(Impact { power: 4.0, direction: 0.0, pitch: 80.0, scatter: 5.0 }), pour: Some(0.2), ..ask(44, at(44), 0.1) });
    run(&mut s, 0.4, &|_, _| Some(0.0));
    assert!(!s.flying().is_empty());
}

#[test]
fn a_turn_shows_no_more_than_asked_and_every_page_in_the_end() {
    let mut s = plain(&[(0.0, 0.0)]);
    for i in 0..6 {
        s.pour(&ask(i, [1.28 + 1.28 * i as f32, 1.28, 0.0], 0.3));
    }
    run(&mut s, 1.0, &|_, _| Some(0.0));
    let (mut out, mut due, mut seen) = ([Shown::default(); CELLS], Vec::new(), Vec::new());
    s.again();
    let all = (0..s.slots()).filter(|&i| s.page_corner(i).is_some()).count();
    assert!(all > 6);
    for _ in 0..all.div_ceil(3) {
        s.due(&mut due, 3);
        assert!(!due.is_empty() && due.len() <= 3);
        for &i in &due {
            assert!(s.show(i, &mut out).is_some());
            seen.push(i);
        }
    }
    s.due(&mut due, 3);
    seen.sort_unstable();
    seen.dedup();
    assert_eq!((seen.len(), due.len()), (all, 0));
}
