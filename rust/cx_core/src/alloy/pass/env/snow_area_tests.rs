use super::*;

const DATE: SnowDate = SnowDate { year: 1372, month: 11, day: 9, hour: 15, hour_part: 0.0 };

fn rec(name: &str) -> [u8; 17] {
    let mut r = [0; 17];
    r[..name.len()].copy_from_slice(name.as_bytes());
    r
}

fn ask(area: &str, date: SnowDate) -> SnowAreaIn {
    SnowAreaIn { area: rec(area), tileset: rec("ttr01"), date, dt: 0.1, melt_sec: 150.0, snowing: 1, ..Default::default() }
}

/// A client that has just arrived.
fn arrive(s: &mut SnowArea, i: SnowAreaIn) -> SnowAreaNow {
    s.tick(&SnowAreaIn { settle: 1, ..i })
}

/// `sec` seconds of frames; the last answer.
fn stay(s: &mut SnowArea, i: SnowAreaIn, sec: f32) -> SnowAreaNow {
    let mut out = s.tick(&i);
    for _ in 0..(sec / i.dt) as usize {
        out = s.tick(&i);
    }
    out
}

fn later(d: SnowDate, hours: i32) -> SnowDate {
    let h = ((d.year * 12 + d.month - 1) * 28 + d.day - 1) * 24 + d.hour + hours;
    let day = h / 24;
    SnowDate { year: day / 336, month: day / 28 % 12 + 1, day: day % 28 + 1, hour: h % 24, hour_part: d.hour_part }
}

/// How much of each lay shows.
fn shown(n: &SnowAreaNow) -> [(u32, f32, f32); 2] {
    [(n.seed_a, n.wind_a, 1.0 - n.mix), (n.seed_b, n.wind_b, n.mix)]
}

/// The most any one lay's share of the ground changed from one frame to the next.
fn jump(was: &SnowAreaNow, now: &SnowAreaNow) -> f32 {
    let of = |n: &SnowAreaNow, l: (u32, f32, f32)| -> f32 {
        shown(n).iter().filter(|o| (o.0, o.1) == (l.0, l.1)).map(|o| o.2).sum()
    };
    shown(was).iter().chain(&shown(now)).map(|l| (of(was, *l) - of(now, *l)).abs()).fold(0.0, f32::max)
}

fn apart(a: f32, b: f32) -> f32 {
    let d = turn(a - b);
    d.min(TAU - d)
}

#[test]
fn the_amount_is_spread_over_the_days_and_usually_about_two_thirds() {
    // 25 hours apart, so that every hour of the day is seen
    let days: Vec<f32> = (0..4000).map(|d| automatic(&resref(b"area"), &later(DATE, d * 25)).cover).collect();
    let (lo, hi) = days.iter().fold((1.0f32, 0.0f32), |(l, h), c| (l.min(*c), h.max(*c)));
    assert!(lo >= 0.35 && lo < 0.45 && hi <= 0.95 && hi > 0.88, "{lo}..{hi}");
    let usual = days.iter().filter(|c| (0.6..0.8).contains(*c)).count();
    assert!((2200..3200).contains(&usual), "{usual} of 4000 hours lie between 0.6 and 0.8");
}

#[test]
fn neighbours_nearly_match_and_start_elsewhere_in_the_patterns() {
    for d in 0..200 {
        let date = later(DATE, d * 7);
        let (a, b) = (automatic(&resref(b"tundra_north"), &date), automatic(&resref(b"tundra_south"), &date));
        assert!((a.cover - b.cover).abs() <= 2.0 * COVER_NUDGE + 1e-6);
        assert_eq!(a.lays, b.lays);
        assert_ne!(a.offset, b.offset);
    }
}

#[test]
fn two_clients_agree_however_long_each_has_been_there() {
    // one has lived through three days and another area, the other has only just logged in
    let (mut resident, mut newcomer) = (SnowArea::default(), SnowArea::default());
    arrive(&mut resident, ask("elsewhere", DATE));
    let mut last = SnowAreaNow::default();
    for h in 0..72 {
        last = stay(&mut resident, ask("Frost_Pass", later(DATE, h)), 120.0);
    }
    let fresh = arrive(&mut newcomer, ask("frost_pass", later(DATE, 71)));
    assert_eq!(last, fresh);
    assert!(fresh.lies == 1 && fresh.told == 0 && fresh.cover >= 0.35);
}

#[test]
fn nothing_jumps_at_an_hour_or_at_midnight() {
    let mut s = SnowArea::default();
    let mut was = arrive(&mut s, ask("frost_pass", later(DATE, 7)));
    for h in 7..80 {
        for m in 0..40 {
            let date = SnowDate { hour_part: m as f32 / 40.0, ..later(DATE, h) };
            let now = s.tick(&ask("frost_pass", date));
            assert!((now.cover - was.cover).abs() < 0.002, "the amount at hour {h} part {m}");
            assert!(jump(&was, &now) < 0.003, "the pattern at hour {h} part {m}: {was:?} {now:?}");
            assert!(apart(now.wind, was.wind) < 0.02, "the wind at hour {h} part {m}");
            was = now;
        }
    }
    // the clock moves an hour at a time: what is drawn still moves a little each frame
    for h in 80..140 {
        for _ in 0..30 {
            let now = s.tick(&ask("frost_pass", later(DATE, h)));
            assert!(jump(&was, &now) < 0.003 && apart(now.wind, was.wind) < 0.02, "the pattern at hour {h}");
            was = now;
        }
    }
}

#[test]
fn every_answer_is_finite_and_in_range_for_any_question() {
    let ints = [i32::MIN, -1, 0, 1, 12, 13, 23, 24, 28, 29, 1372, 32_767, 32_768, i32::MAX];
    let floats = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0, 0.5, 1e30];
    let mut s = SnowArea::default();
    for (n, year) in ints.iter().enumerate() {
        for month in ints {
            for day in ints {
                for hour in ints {
                    let f = floats[(n + day as usize % 7 + hour as usize % 7) % 7];
                    let o = s.tick(&SnowAreaIn {
                        area: [0xff; 17],
                        tileset: [0; 17],
                        date: SnowDate { year: *year, month, day, hour, hour_part: f },
                        dt: f,
                        melt_sec: f,
                        ground: f,
                        snowing: (hour & 1) as u8,
                        ..Default::default()
                    });
                    for v in [o.cover, o.mix, o.crust, o.roads] {
                        assert!((0.0..=1.0).contains(&v), "{o:?}");
                    }
                    for v in [o.wind, o.wind_a, o.wind_b] {
                        assert!((0.0..TAU).contains(&v), "{o:?}");
                    }
                    assert!(o.melt_sec.is_finite() && o.offset.iter().all(|v| (0.0..OFFSET_M).contains(v)), "{o:?}");
                }
            }
        }
    }
}

#[test]
fn clients_with_no_date_agree_too() {
    let none = SnowDate::default();
    let (mut a, mut b) = (SnowArea::default(), SnowArea::default());
    let odd = SnowDate { month: 77, ..DATE };
    assert_eq!(arrive(&mut a, ask("x", none)), arrive(&mut b, ask("x", odd)));
}

#[test]
fn the_nearest_word_wins_field_by_field() {
    let mut s = SnowArea::default();
    let rows = s.load_table(
        b"2DA V2.0\n\n   Area  Cover Seed Wind Roads Condition Melt\n\
          0  *      0.5   ****  0    0.1   0.9  600\n\
          1  TTR01  ****  ****  90   0.2   ****\n\
          2  pass   0.6   7     **** ****  ****  ****\n\
          3  \"Pass\" 0.7  ****  ****\n\
          4  bad-name 1 1 1 1 1 1\n",
    );
    assert_eq!(rows, 4);
    let o = arrive(&mut s, ask("PASS", DATE));
    assert_eq!((o.cover, o.seed_a, o.seed_b, o.mix), (0.7, pattern(7), pattern(7), 0.0));
    // from the east, so it blows west
    assert!(apart(o.wind, PI) < 1e-5 && o.roads == 0.2 && o.crust == 0.9 && o.melt_sec == 600.0 && o.told == 1);

    s.set_line("snow.ground", r#"{"cover":0.8,"roads":0.4,"melt":null}"#).unwrap();
    s.set_line("SNOW.Area.Pass", r#"{"roads":1}"#).unwrap();
    let o = arrive(&mut s, ask("pass", DATE));
    assert_eq!((o.cover, o.roads, o.melt_sec, o.changed), (0.8, 1.0, 600.0, 1));
    assert_eq!(s.tick(&ask("pass", DATE)).changed, 0);

    // an area nobody names, on another tileset, has the row for everywhere
    let o = arrive(&mut s, SnowAreaIn { tileset: rec("tin01"), ..ask("other", DATE) });
    assert_eq!((o.cover, o.roads, o.crust), (0.8, 0.4, 0.9));
}

#[test]
fn a_cell_out_of_range_is_brought_into_it_and_one_that_is_no_number_is_left_out() {
    let rows = read_rows(b"2DA V2.0\r\nDEFAULT: 1\r\n Note Cover AREA Melt Seed\r\n0 \"a b\" 7 x 1 3.9\r\n1 - lots y nan inf\r\n2 - 1\r\n");
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].asked[COVER], rows[0].asked[MELT], rows[0].asked[SEED]), (Some(1.0), Some(10.0), Some(3.0)));
    assert_eq!(rows[1].asked, Asked::default());
    assert!(read_rows(b"").is_empty() && read_rows(b"2DA V2.0").is_empty() && read_rows(&[0xff; 64]).is_empty());
}

#[test]
fn a_server_is_followed_without_a_jump_and_released_back_to_automatic() {
    let mut s = SnowArea::default();
    let i = ask("pass", DATE);
    let auto = arrive(&mut s, i);
    let mut was = auto;
    let mut run = |s: &mut SnowArea, i: SnowAreaIn| {
        for _ in 0..1500 {
            let now = s.tick(&i);
            assert!(jump(&was, &now) < 0.003, "{was:?} {now:?}");
            assert!((now.roads - was.roads).abs() < 0.006 && apart(now.wind, was.wind) < 0.02);
            was = now;
        }
        was
    };
    s.set_line("snow.ground", r#"{"cover":0.2,"seed":41,"wind":10,"roads":0}"#).unwrap();
    let held = run(&mut s, i);
    assert_eq!((held.cover, held.seed_a, held.seed_b, held.roads), (0.2, pattern(41), pattern(41), 0.0));
    s.set_line("snow.ground", r#"{"wind":200}"#).unwrap();
    let wind = run(&mut s, i);
    assert!(wind.seed_a == auto.seed_a && apart(wind.wind, turn(-PI / 2.0 - 200f32.to_radians())) < 1e-5);
    s.set_line("snow.ground", "").unwrap();
    assert_eq!((run(&mut s, i), s.held()), (auto, 0));
}

#[test]
fn a_line_that_cannot_be_read_is_refused_and_the_last_one_stays() {
    let mut s = SnowArea::default();
    s.set_line("snow.ground", r#"{"cover":0.4}"#).unwrap();
    for (key, value, why) in [
        ("snow.ground", "0.5", "not a JSON object"),
        ("snow.ground", "{", "not a JSON object"),
        ("snow.ground", r#"{"cover":1.5}"#, "outside 0..1"),
        ("snow.ground", r#"{"cover":"deep"}"#, "not a finite number"),
        ("snow.ground", r#"{"seed":1.5}"#, "whole number"),
        ("snow.ground", r#"{"depth":1}"#, "unknown field depth"),
        ("snow.ground", r#"{"melt":60,"melt":90}"#, "given twice"),
        ("snow.area.", r#"{"cover":1}"#, "1..16 letters"),
        ("snow.area.no such area", r#"{"cover":1}"#, "1..16 letters"),
        ("snow.deep", "1", "no such key"),
    ] {
        let refused = s.set_line(key, value).unwrap_err();
        assert!(refused.contains(why), "{key}={value}: {refused}");
    }
    assert_eq!((arrive(&mut s, ask("x", DATE)).cover, s.held()), (0.4, 1));
    for n in 0..MAX_LIVE_AREAS {
        s.set_line(&format!("snow.area.a{n}"), r#"{"cover":1}"#).unwrap();
    }
    assert!(s.set_line("snow.area.more", r#"{"cover":1}"#).unwrap_err().contains("held already"));
    s.set_line("snow.area.a3", r#"{"cover":0.1}"#).unwrap();
}

#[test]
fn a_release_takes_the_keys_under_its_prefix() {
    let mut s = SnowArea::default();
    for (prefix, left) in [("snow.area.north", 2), ("snow.area.", 1), ("snow.g", 2), ("SNOW.", 0), ("", 0), ("sky.", 3), ("snow.ground.more", 3)] {
        s.set_line("snow.ground", r#"{"cover":0.4}"#).unwrap();
        s.set_line("snow.area.north_1", "{}").unwrap();
        s.set_line("snow.area.south_1", "{}").unwrap();
        s.release(prefix);
        assert_eq!(s.held(), left, "after releasing {prefix:?}");
    }
}

#[test]
fn snow_lies_where_none_falls_only_where_a_server_names_the_place() {
    let clear = |area: &str| SnowAreaIn { snowing: 0, ..ask(area, DATE) };
    let mut s = SnowArea::default();
    let o = arrive(&mut s, clear("pass"));
    assert_eq!((o.lies, o.cover), (0, 0.0));
    // a tileset's row and the row for everywhere say how much settles when it snows, never that it lies
    s.load_table(b"2DA V2.0\n\n Area Cover\n0 * 0.5\n1 ttr01 0.6\n2 glacier 0.9\n");
    assert_eq!(arrive(&mut s, clear("pass")).lies, 0);
    let o = arrive(&mut s, ask("pass", DATE));
    assert_eq!((o.cover, o.told), (0.6, 0));
    let o = arrive(&mut s, clear("glacier"));
    assert_eq!((o.lies, o.cover, o.crust), (1, 0.9, AGED));
    // wherever the player is, but not into the inn
    s.set_line("snow.ground", r#"{"cover":0.3}"#).unwrap();
    assert_eq!(arrive(&mut s, clear("pass")).cover, 0.3);
    assert_eq!(arrive(&mut s, SnowAreaIn { indoors: 1, ..clear("inn") }).lies, 0);
    s.set_line("snow.area.inn", r#"{"cover":0.2}"#).unwrap();
    assert_eq!(arrive(&mut s, SnowAreaIn { indoors: 1, ..clear("inn") }).cover, 0.2);
    // a server that wants none gets none, even while it snows
    s.set_line("snow.area.pass", r#"{"cover":0}"#).unwrap();
    assert_eq!(arrive(&mut s, ask("pass", DATE)).cover, 0.0);
}

#[test]
fn snow_is_powder_while_it_falls_and_crusts_as_it_ages() {
    let mut s = SnowArea::default();
    let falling = SnowAreaIn { ground: 0.6, ..ask("pass", DATE) };
    assert_eq!(arrive(&mut s, falling).crust, 0.0);
    let clear = SnowAreaIn { snowing: 0, ..falling };
    let soon = stay(&mut s, clear, 20.0).crust;
    assert!(soon > 0.1 && soon < 0.3, "{soon}");
    assert_eq!(stay(&mut s, clear, 120.0).crust, AGED);
    // new snow on bare ground is powder at once, on old snow it takes a while
    assert!(s.tick(&falling).crust > 0.6);
    assert_eq!(s.tick(&SnowAreaIn { ground: 0.0, ..falling }).crust, 0.0);
}
