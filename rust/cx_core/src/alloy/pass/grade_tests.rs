//! The grade against values worked out by hand, and its file against the `.cube` reader the game loads LUTs with.

use super::file::{Read, is_cube, is_look, name_of, name_refusal, read, sum, write};
use super::*;
use crate::alloy::pass::lut::{KIND_CUBE, lut_decode};

fn with(set: &[(usize, f32)]) -> Recipe {
    let mut r = Recipe::default();
    for &(i, v) in set {
        assert!(r.set(i, v));
        assert_eq!(r.v[i], v, "{} is in range", PARAMS[i].key);
    }
    r
}

fn grade(set: &[(usize, f32)], c: [f32; 3]) -> [f32; 3] {
    Grader::new(&with(set), None).apply(c)
}

#[track_caller]
fn near(got: [f32; 3], want: [f32; 3], tol: f32) {
    assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() <= tol), "got {got:?}, want {want:?}");
}

const SOME: [[f32; 3]; 7] =
    [[0.0; 3], [1.0; 3], [0.5; 3], [0.8, 0.3, 0.2], [0.1, 0.6, 0.9], [0.25, 0.75, 0.25], [1.0, 0.0, 1.0]];

fn cube_of(n: usize, f: impl Fn([f32; 3]) -> [f32; 3], head: &str) -> BaseCube {
    let mut s = format!("{head}LUT_3D_SIZE {n}\n");
    let k = (n - 1) as f32;
    for i in 0..n * n * n {
        let [r, g, b] = f([(i % n) as f32 / k, (i / n % n) as f32 / k, (i / (n * n)) as f32 / k]);
        s += &format!("{r} {g} {b}\n");
    }
    let mut t = Vec::new();
    let d = lut_decode(s.as_bytes(), KIND_CUBE, &mut t);
    BaseCube::new(&d, &t).unwrap()
}

use alloc::format;

#[test]
fn a_neutral_look_changes_nothing_to_the_bit() {
    for c in SOME {
        assert_eq!(grade(&[], c), c);
    }
    // a hue with no amount behind it is neutral too
    assert_eq!(grade(&[(P_TONES, 10.0), (P_TONES + 3, 200.0)], SOME[3]), SOME[3]);
    let mut t = Vec::new();
    let d = bake(&Look::default(), SIDE, &mut t, &mut Vec::new());
    assert_eq!((d.err, d.size, t.len()), (0, 33, 33 * 33 * 33 * TEXEL_BYTES));
    // half a texel in from each side: 1/66, and 32/33 of the way across
    assert!((d.scale[0] - 32.0 / 33.0).abs() < 1e-6 && (d.bias[2] - 1.0 / 66.0).abs() < 1e-6);
    let at = |r: usize, g: usize, b: usize| {
        let o = (b * 33 * 33 + g * 33 + r) * TEXEL_BYTES;
        [0, 2, 4, 6].map(|k| half_f32(u16::from_le_bytes([t[o + k], t[o + k + 1]])))
    };
    assert_eq!(at(16, 0, 32), [0.5, 0.0, 1.0, 1.0]);
    assert_eq!(at(0, 8, 4), [0.0, 0.25, 0.125, 1.0]);
}

#[test]
fn the_light_sliders_do_what_was_worked_out_by_hand() {
    // the square root, and the square
    near(grade(&[(P_BRIGHTNESS, 100.0)], [0.25; 3]), [0.5; 3], 1e-4);
    near(grade(&[(P_BRIGHTNESS, -100.0)], [0.5; 3]), [0.25; 3], 1e-4);
    // half of 0.5 to the power 2.5, and its mirror
    near(grade(&[(P_CONTRAST, 100.0)], [0.25, 0.5, 0.75]), [0.088_388, 0.5, 0.911_612], 1e-4);
    // a fifth of the way from the middle
    near(grade(&[(P_CONTRAST, -100.0)], [0.0, 0.5, 1.0]), [0.4, 0.5, 0.6], 1e-4);
    near(grade(&[(P_FADE, 100.0)], [0.0, 0.5, 1.0]), [0.3, 0.65, 1.0], 1e-5);
    for p in [P_BRIGHTNESS, P_CONTRAST] {
        for v in [-60.0, 60.0] {
            let ends = grade(&[(p, v)], [0.0, 0.5, 1.0]);
            assert!(p == P_CONTRAST && v < 0.0 || ends[0] == 0.0 && ends[2] == 1.0, "{p} {v}: {ends:?}");
        }
    }
}

#[test]
fn the_colour_sliders_move_colour_and_hold_brightness() {
    // 0.2126 * 0.8 + 0.7152 * 0.3 + 0.0722 * 0.2
    near(grade(&[(P_SATURATION, -100.0)], [0.8, 0.3, 0.2]), [0.399_08; 3], 1e-5);
    // twice as far from that grey, and no further than the ends
    near(grade(&[(P_SATURATION, 100.0)], [0.6, 0.5, 0.4]), [0.685_96, 0.485_96, 0.285_96], 1e-4);
    let warm = grade(&[(P_TEMPERATURE, 50.0)], [0.5; 3]);
    assert!(warm[0] > 0.52 && warm[2] < 0.48 && (luma(warm) - 0.5).abs() < 2e-3, "{warm:?}");
    let cold = grade(&[(P_TEMPERATURE, -50.0)], [0.5; 3]);
    assert!(cold[0] < 0.48 && cold[2] > 0.52 && (luma(cold) - 0.5).abs() < 2e-3, "{cold:?}");
    let pink = grade(&[(P_TINT, 50.0)], [0.5; 3]);
    assert!(pink[1] < 0.49 && pink[0] > 0.51 && pink[2] > 0.51, "{pink:?}");
    // vibrance lifts a weak colour by more of itself than a strong one
    let gain = |c: [f32; 3]| {
        let g = grade(&[(P_VIBRANCE, 50.0)], c);
        (g[0] - g[2]) / (c[0] - c[2])
    };
    assert!(gain([0.55, 0.5, 0.45]) > 1.4 && gain([0.9, 0.5, 0.1]) < 1.15);
    for i in [P_SATURATION, P_VIBRANCE, P_BANDS, P_BANDS + 1, P_BANDS + 2] {
        near(grade(&[(i, 80.0)], [0.4; 3]), [0.4; 3], 1e-6);
    }
}

#[test]
fn a_tone_colours_its_own_part_of_the_picture() {
    let blue_shadows = [(P_TONES, 240.0), (P_TONES + 1, 100.0)];
    // black takes the whole of it: pure blue less its own brightness, times 0.35, and no channel below 0
    near(grade(&blue_shadows, [0.0; 3]), [0.0, 0.0, 0.9278 * 0.35], 1e-4);
    near(grade(&blue_shadows, [1.0; 3]), [1.0; 3], 1e-6);
    // mid-grey takes a quarter
    near(grade(&blue_shadows, [0.5; 3]), [0.493_68, 0.493_68, 0.581_18], 1e-4);
    near(grade(&[(P_TONES + 8, -100.0)], [1.0; 3]), [0.75; 3], 1e-5);
    near(grade(&[(P_TONES + 8, -100.0)], [0.0; 3]), [0.0; 3], 1e-6);
    near(grade(&[(P_TONES + 5, 100.0)], [0.5; 3]), [0.625; 3], 1e-5);
}

#[test]
fn one_colour_moves_and_the_others_stay() {
    let red = P_BANDS;
    // weak enough that no turn of it leaves 0..1
    let (rose, leaf) = ([0.7, 0.4, 0.4], [0.2, 0.8, 0.2]);
    near(grade(&[(red + 1, -100.0)], rose), [luma(rose); 3], 1e-5);
    assert_eq!(grade(&[(red, 100.0), (red + 1, -100.0), (red + 2, 100.0)], leaf), leaf);
    // red turned 45 degrees is orange, as bright as it was
    let turned = grade(&[(red, 100.0)], rose);
    assert!(turned[1] > turned[2] + 0.2 && (luma(turned) - luma(rose)).abs() < 1e-4, "{turned:?}");
    let back = grade(&[(red, -100.0)], rose);
    assert!(back[2] > back[1] + 0.2, "{back:?}");
    let lit = grade(&[(red + 2, 100.0)], rose);
    assert!((luma(lit) - luma(rose) - 0.15).abs() < 1e-4, "{lit:?}");
    // round the wheel the bands hand over without a step
    let r = with(&[(red, 60.0), (red + 4, -50.0), (red + 9, 70.0), (red + 23, 40.0)]);
    let g = Grader::new(&r, None);
    let mut last = g.apply(wheel(0.0).map(|x| 0.2 + 0.5 * x));
    for i in 1..=3600 {
        let now = g.apply(wheel(i as f32 / 10.0).map(|x| 0.2 + 0.5 * x));
        near(now, last, 0.02);
        last = now;
    }
}

#[test]
fn the_wheel_is_the_primaries_and_what_lies_between() {
    for (deg, c) in [
        (0.0, [1.0, 0.0, 0.0]),
        (60.0, [1.0, 1.0, 0.0]),
        (120.0, [0.0, 1.0, 0.0]),
        (240.0, [0.0, 0.0, 1.0]),
        (330.0, [1.0, 0.0, 0.5]),
        (360.0, [1.0, 0.0, 0.0]),
        (-30.0, [1.0, 0.0, 0.5]),
    ] {
        near(wheel(deg), c, 1e-5);
    }
    assert_eq!((band_mix(45.0).0, band_mix(45.0).1, band_mix(45.0).2), (1, 2, 0.5));
    assert_eq!((band_mix(350.0).0, band_mix(350.0).1), (7, 0));
}

#[test]
fn every_slider_at_either_end_stays_a_picture() {
    for i in 0..COUNT {
        for v in [PARAMS[i].lo, PARAMS[i].hi] {
            // hues say nothing without an amount
            let mut r = with(&[(P_TONES + 1, 100.0), (P_TONES + 4, 100.0), (P_TONES + 7, 100.0)]);
            r.set(i, v);
            let g = Grader::new(&r, None);
            for c in SOME {
                assert!(g.apply(c).iter().all(|x| (0.0..=1.0).contains(x)), "{} {v} {c:?}", PARAMS[i].key);
            }
        }
    }
    let mut r = Recipe::default();
    assert!(r.set(P_CONTRAST, 900.0) && r.v[P_CONTRAST] == 100.0);
    assert!(!r.set(P_CONTRAST, f32::NAN) && !r.set(COUNT, 1.0) && r.v[P_CONTRAST] == 100.0);
}

#[test]
fn the_table_is_whole_and_its_names_are_its_own() {
    let mut last = (0, 0);
    for (i, p) in PARAMS.iter().enumerate() {
        assert!(p.lo < p.hi && (p.lo..=p.hi).contains(&p.def) && !p.tip.is_empty(), "{}", p.key);
        assert!(!p.key.contains(' ') && PARAMS[..i].iter().all(|q| q.key != p.key), "{}", p.key);
        assert!((p.group, p.sub) >= last && usize::from(p.group) < GROUP_TITLES.len());
        last = (p.group, p.sub);
    }
    assert_eq!((PARAMS[P_BASE].key, PARAMS[P_BANDS].key, PARAMS[P_VIBRANCE].key), ("base_amount", "red_hue", "vibrance"));
    assert_eq!(PARAMS[P_TONES + 6].key, "highlight_hue");
    for (i, p) in PRESETS.iter().enumerate() {
        let mut r = with(&[(P_BANDS, 5.0), (P_BASE, 40.0)]);
        r.start = Some(Start { name: "x".into(), sum: 1 });
        r.curves[1].move_to(0, 0.0, 0.2);
        assert!(r.preset(i));
        // a preset replaces what the player had, and keeps the LUT under it
        assert!(r.v[P_BANDS] == 0.0 && r.curves[1].is_straight() && r.v[P_BASE] == 40.0 && r.start.is_some());
        for &(at, v) in p.set {
            assert!(r.v[at] == v && (PARAMS[at].lo..=PARAMS[at].hi).contains(&v), "{}", p.name);
        }
        assert_ne!(r, Recipe { start: r.start.clone(), ..with(&[(P_BASE, 40.0)]) }, "{}", p.name);
    }
    assert!(!Recipe::default().preset(PRESETS.len()));
}

#[test]
fn a_curve_goes_through_its_points_and_no_further() {
    let mut c = Curve::STRAIGHT;
    let mut s = [0.0f32; 101];
    c.sample(&mut s);
    assert!(s.iter().enumerate().all(|(i, v)| (v - i as f32 / 100.0).abs() < 1e-6) && c.is_straight());
    assert_eq!(c.add(0.5, 0.8), Some(1));
    assert_eq!(c.add(0.25, 0.1), Some(1));
    assert_eq!(c.points(), [[0.0, 0.0], [0.25, 0.1], [0.5, 0.8], [1.0, 1.0]]);
    c.sample(&mut s);
    assert!((s[25] - 0.1).abs() < 1e-6 && (s[50] - 0.8).abs() < 1e-6 && s[0] == 0.0 && s[100] == 1.0);
    assert!(s.windows(2).all(|w| w[1] >= w[0] - 1e-6), "points that only rise make a curve that only rises");
    // a dip stays between the points either side of it
    assert!(c.move_to(2, 0.5, 0.05));
    c.sample(&mut s);
    assert!(s[25..=50].iter().all(|v| (0.05 - 1e-6..=0.1 + 1e-6).contains(v)));

    assert_eq!(c.add(0.51, 0.3), None, "too close to the one beside it");
    assert_eq!((c.add(0.0, 0.3), c.add(1.0, 0.3), c.add(f32::NAN, 0.3)), (None, None, None));
    assert!(c.move_to(1, 0.9, 2.0) && c.points()[1] == [0.48, 1.0], "a point does not pass the next: {:?}", c.points());
    assert!(c.move_to(0, 0.4, 0.3) && c.points()[0] == [0.0, 0.3], "an end keeps its place across");
    assert!(!c.move_to(4, 0.5, 0.5) && !c.remove(0) && !c.remove(3));
    assert!(c.remove(1) && c.points() == [[0.0, 0.3], [0.5, 0.05], [1.0, 1.0]]);
    while c.points().len() < CURVE_MAX {
        let n = c.points().len();
        assert!(c.add(0.5 + 0.05 * n as f32, 0.5).is_some());
    }
    assert_eq!(c.add(0.1, 0.5), None, "full");
}

#[test]
fn curves_grade_every_channel_then_their_own() {
    let mut r = Recipe::default();
    r.curves[0].add(0.5, 0.25);
    r.curves[3] = Curve::of(&[[0.0, 1.0], [1.0, 0.0]]).unwrap();
    let got = Grader::new(&r, None).apply([0.5; 3]);
    near(got, [0.25, 0.25, 0.75], 1e-5);
}

#[test]
fn a_starting_lut_is_sampled_as_the_volume_is() {
    let swap = cube_of(2, |[r, g, b]| [b, r, g], "");
    near(swap.sample([0.2, 0.5, 0.8]), [0.8, 0.2, 0.5], 1e-4);
    let mut r = Recipe::default();
    near(Grader::new(&r, Some(&swap)).apply([0.2, 0.5, 0.8]), [0.8, 0.2, 0.5], 1e-4);
    r.set(P_BASE, 50.0);
    near(Grader::new(&r, Some(&swap)).apply([0.2, 0.5, 0.8]), [0.5, 0.35, 0.65], 1e-4);
    r.set(P_BASE, 0.0);
    assert_eq!(Grader::new(&r, Some(&swap)).apply([0.2, 0.5, 0.8]), [0.2, 0.5, 0.8]);
    // the sliders work on what it made
    let grey = with(&[(P_SATURATION, -100.0)]);
    near(Grader::new(&grey, Some(&swap)).apply([0.2, 0.5, 0.8]), [luma([0.8, 0.2, 0.5]); 3], 1e-4);

    let dom = cube_of(2, |c| c, "DOMAIN_MIN 0.2 0.2 0.2\nDOMAIN_MAX 0.8 0.8 0.8\n");
    near(dom.sample([0.2, 0.5, 0.95]), [0.0, 0.5, 1.0], 1e-3);
    // every corner and the middle of each cell
    let bent = cube_of(5, |[r, g, b]| [r * r, g * b, 1.0 - b], "");
    near(bent.sample([0.25, 0.5, 0.75]), [0.0625, 0.375, 0.25], 1e-3);
    near(bent.sample([0.125, 1.0, 1.0]), [0.031_25, 1.0, 0.0], 1e-3);
    assert!(BaseCube::new(&LutDecodeOut::default(), &[]).is_none());
}

fn full_look() -> Recipe {
    let mut r = with(&[(P_CONTRAST, 20.5), (P_TEMPERATURE, -33.0), (P_TONES, 300.0), (P_TONES + 1, 12.0), (P_BANDS + 5, -7.0)]);
    r.curves[0].add(0.3, 0.35);
    r.curves[2].move_to(1, 1.0, 0.9);
    r
}

#[test]
fn a_look_comes_back_from_its_file_as_it_was() {
    let mut r = full_look();
    r.start = Some(Start { name: "lut_swamp".into(), sum: 0xabc });
    let text = write("dusk", &r, None);
    assert_eq!(read(text.as_bytes()), Read::Look(r.clone(), 0));
    assert!(is_look(text.as_bytes()) && is_cube(&text.as_bytes()[..4096]), "the head says what it is");
    // a tool or a transfer that changes only the line endings changes nothing
    let crlf = text.replace('\n', "\r\n");
    assert_eq!(read(crlf.as_bytes()), Read::Look(r.clone(), 0));
    // a later build's line is left out and counted
    let newer = text.replacen("# contrast 20.5\n", "# contrast 20.5\n# sparkle 3\n# tint warm\n", 1);
    assert_eq!(read(newer.as_bytes()), Read::Look(r, 2));
    let plain = write("plain", &Recipe::default(), None);
    assert_eq!(read(plain.as_bytes()), Read::Look(Recipe::default(), 0));
}

#[test]
fn a_file_changed_since_no_longer_vouches_for_its_sliders() {
    let text = write("dusk", &full_look(), None);
    let cut = text.rfind("\n0.").unwrap();
    assert_eq!(read(format!("{}\n1 1 1\n", &text[..cut]).as_bytes()), Read::Changed);
    assert_eq!(read(text.replacen("# cube ", "# cuba ", 1).as_bytes()), Read::Changed);
    assert_eq!(read(text.replacen("TITLE", "# more\nTITLE", 1).as_bytes()), Read::Changed);
    assert_eq!(read(b"LUT_3D_SIZE 2\n"), Read::Foreign);
    assert_eq!(read(b""), Read::Foreign);
    assert_eq!(read(b"# cx_color_look 12\n"), Read::Foreign);
}

#[test]
fn the_game_loads_the_file_as_what_the_player_saw() {
    let swap = Arc::new(cube_of(3, |[r, g, b]| [b, r, g], ""));
    let r = full_look();
    let look = Look { recipe: r.clone(), base: Some(swap.clone()), others: Vec::new() };
    let (mut seen, mut loaded) = (Vec::new(), Vec::new());
    let mut room = vec![[9.0; 3]; 7];
    let b = bake(&look, SIDE, &mut seen, &mut room);
    let d = lut_decode(write("dusk", &r, Some(&swap)).as_bytes(), KIND_CUBE, &mut loaded);
    assert_eq!((d.err, d.size, d.scale, d.bias), (0, b.size, b.scale, b.bias));
    assert_eq!(seen.len(), loaded.len());
    let v = |t: &[u8], o: usize| half_f32(u16::from_le_bytes([t[o], t[o + 1]]));
    let worst = (0..seen.len()).step_by(2).map(|o| (v(&seen, o) - v(&loaded, o)).abs()).fold(0.0, f32::max);
    assert!(worst < 6e-4, "{worst}");
}

#[test]
fn names_are_what_the_game_can_find() {
    assert_eq!(name_of(" Dusk over-Waterdeep "), "dusk_over_waterdeep");
    assert_eq!(name_refusal("dusk_2"), None);
    assert_eq!(name_refusal("abcdefghijklmnop"), None);
    for bad in ["", "abcdefghijklmnopq", "a/b", "../x", "a.b", "d\u{fb}sk", "none", "nul", "com1"] {
        assert!(name_refusal(bad).is_some(), "{bad}");
    }
}

#[test]
fn the_sum_is_fnv_1a_without_carriage_returns() {
    // from the published test vectors
    assert_eq!((sum(b""), sum(b"a"), sum(b"foobar")), (0xcbf2_9ce4_8422_2325, 0xaf63_dc4c_8601_ec8c, 0x8594_4171_f739_67e8));
    assert_eq!(sum(b"a\r\nb"), sum(b"a\nb"));
}
