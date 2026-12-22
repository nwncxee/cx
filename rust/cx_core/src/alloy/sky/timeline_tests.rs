//! The timeline's arithmetic: what lies between two keys for each kind of value, through several keys, round the ring,
//! and the sky's clock.

use alloc::string::String;
use alloc::vec::Vec;

use super::looks::packed_defaults;
use super::timeline::*;
use super::*;

fn base() -> SkyState {
    SkyState { vals: packed_defaults(), ..SkyState::default() }
}

fn line(length: f64, keys: Vec<(f64, Ease, SkyState)>) -> Timeline {
    let mut t = Timeline { length, ..Timeline::default() };
    for (at, ease, st) in keys {
        t.sky.insert(at, ease, st).unwrap();
    }
    t
}

fn at(t: &Timeline, secs: f64, round: bool) -> SkyNow {
    let mut out = SkyNow::default();
    assert!(t.at(secs, round, &mut out));
    assert!(out.state.vals.iter().all(|v| v.is_finite()));
    out
}

fn with(f: impl FnOnce(&mut SkyState)) -> SkyState {
    let mut s = base();
    f(&mut s);
    s
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn no_key_is_no_sky_and_one_key_is_that_sky_at_every_moment() {
    let mut out = SkyNow::default();
    assert!(!line(10.0, Vec::new()).at(3.0, true, &mut out));
    let only = with(|s| s.hour = 7.25);
    let t = line(10.0, [(4.0, Ease::Smooth, only.clone())].into());
    for (secs, round) in [(0.0, false), (4.0, true), (9.0, true), (9.0, false)] {
        let n = at(&t, secs, round);
        assert_eq!((&n.state, n.hours), (&only, 7.25));
    }
}

#[test]
fn numbers_and_colours_blend_as_the_schema_says_and_named_values_switch_half_way() {
    let (lerp, colour, pick) = (off::CLOUD_WIND_KMS, off::TEARS_SHARD_COL, off::CLOUD_COVER_KNOTS);
    let a = with(|s| (s.vals[lerp], s.vals[colour], s.vals[pick]) = (0.0, 0.0, 0.25));
    let b = with(|s| (s.vals[lerp], s.vals[colour], s.vals[pick]) = (0.08, 1.0, 0.5));
    let t = line(10.0, [(0.0, Ease::Linear, a.clone()), (10.0, Ease::Linear, b.clone())].into());
    let v = at(&t, 5.0, false).state.vals;
    assert!(close(v[lerp] as f64, 0.04));
    assert!(close(v[colour] as f64, 0.5f64.powf(1.0 / 2.2)), "a colour blends decoded: {}", v[colour]);
    assert_eq!(at(&t, 4.9, false).state.vals[pick], 0.25);
    assert_eq!(at(&t, 5.1, false).state.vals[pick], 0.5);
    // the keys themselves are met exactly, whatever stands around them
    assert_eq!(at(&t, 0.0, false).state, a);
    assert_eq!(at(&t, 10.0, false).state, b);
}

#[test]
fn a_value_nobody_varies_stays_exactly_what_it_is() {
    let odd = with(|s| {
        s.vals[off::TEARS_MIST_COL] = 0.123_456_7;
        s.cover = 0.3;
    });
    let keys = [0.0, 3.0, 7.0].map(|t| (t, Ease::Smooth, SkyState { hour: t as f32, ..odd.clone() }));
    let t = line(10.0, keys.into());
    for i in 0..200 {
        let n = at(&t, i as f64 * 0.05, true);
        assert_eq!(n.state.vals, odd.vals);
        assert_eq!((n.state.cover, n.state.phase, n.state.tint), (0.3, 0.5, [1.0; 3]));
    }
}

#[test]
fn smooth_passes_through_a_key_without_stopping_and_never_past_one() {
    let k = |c: f32| with(|s| s.cover = c);
    let t = line(9.0, [(0.0, Ease::Smooth, k(0.0)), (3.0, Ease::Smooth, k(0.5)), (6.0, Ease::Smooth, k(0.8)), (9.0, Ease::Smooth, k(0.2))].into());
    let c = |s: f64| at(&t, s, false).state.cover as f64;
    let speed = |s: f64| (c(s + 0.01) - c(s - 0.01)) / 0.02;
    assert!(speed(3.0) > 0.05, "through the second key at speed: {}", speed(3.0));
    assert!((speed(2.97) - speed(3.03)).abs() < 0.02, "one curve: {} {}", speed(2.97), speed(3.03));
    let top = (0..=900).map(|i| c(i as f64 * 0.01)).fold(0.0, f64::max);
    assert!(top <= 0.8 + 1e-6, "never past the highest key: {top}");
    assert!(speed(6.0).abs() < 0.01, "and level where it turns round");
}

#[test]
fn linear_keeps_one_speed_and_hold_stands_then_cuts() {
    let k = |c: f32| with(|s| s.cover = c);
    let t = line(9.0, [(0.0, Ease::Linear, k(0.0)), (4.0, Ease::Hold, k(0.4)), (8.0, Ease::Smooth, k(1.0))].into());
    let c = |s: f64| at(&t, s, false).state.cover;
    assert!(close(c(1.0) as f64, 0.1) && close(c(3.0) as f64, 0.3));
    assert_eq!((c(4.0), c(7.999), c(8.0)), (0.4, 0.4, 1.0));
}

#[test]
fn a_feature_only_one_key_has_fades_by_its_amount_with_its_own_values() {
    let without = with(|s| s.vals[off::AURORA] = 0.0);
    let f = FIELDS.iter().find(|f| f.group == Group::Aurora && f.blend == Blend::Lerp && f.offset != off::AURORA).unwrap();
    let mut with_it = with(|s| s.vals[off::AURORA] = 2.0);
    with_it.vals[f.offset] = f.range.unwrap().1;
    let t = line(10.0, [(0.0, Ease::Linear, without.clone()), (10.0, Ease::Linear, with_it.clone())].into());
    let v = at(&t, 2.5, false).state.vals;
    assert!(close(v[off::AURORA] as f64, 0.5), "the amount rises from nothing");
    assert_eq!(v[f.offset], with_it.vals[f.offset], "and what rises is the aurora of the key that has one");
    // a layer's switch fades the same way, and going out as coming in
    let bare = with(|s| s.vals[off::CLOUDS] = 0.0);
    let t = line(10.0, [(0.0, Ease::Linear, base()), (10.0, Ease::Linear, bare)].into());
    assert!(close(at(&t, 7.5, false).state.vals[off::CLOUDS] as f64, 0.25));
}

#[test]
fn a_planet_only_one_key_has_fades_in_place_and_leaves_the_others_alone() {
    let bare = with(|s| (s.vals[off::KARPRI], s.vals[off::TORIL]) = (0.0, 1.0));
    let both = with(|s| {
        (s.vals[off::KARPRI], s.vals[off::KARPRI_SIZE], s.vals[off::KARPRI_PLACE]) = (2.0, 40.0, 300.0);
        (s.vals[off::TORIL], s.vals[off::TORIL_SIZE]) = (1.0, bare.vals[off::TORIL_SIZE] + 10.0);
    });
    let from = bare.vals[off::TORIL_SIZE];
    let t = line(10.0, [(0.0, Ease::Linear, bare), (10.0, Ease::Linear, both)].into());
    let v = at(&t, 2.5, false).state.vals;
    assert!(close(v[off::KARPRI] as f64, 0.5), "its amount rises from nothing");
    assert_eq!((v[off::KARPRI_SIZE], v[off::KARPRI_PLACE]), (40.0, 300.0), "where the key that has it puts it");
    assert!(close(v[off::TORIL_SIZE] as f64, from as f64 + 2.5), "one both keys have goes on changing");
}

#[test]
fn a_moon_switched_off_between_keys_fades_with_her_light_and_her_tears() {
    let off_key = with(|s| (s.moon_on, s.tears_on, s.phase) = (false, false, 0.1));
    let t = line(10.0, [(0.0, Ease::Linear, base()), (10.0, Ease::Linear, off_key.clone())].into());
    let n = at(&t, 7.5, false).state;
    let whole = base().vals;
    for i in [off::MOONDISC, off::SKY_MOON_ILLUM, off::TEARS] {
        assert!(close(n.vals[i] as f64, whole[i] as f64 * 0.25), "{i}: {} of {}", n.vals[i], whole[i]);
    }
    assert!(n.moon_on && n.tears_on);
    assert_eq!(n.phase, 0.5, "her phase is the key's that shows her");
    let end = at(&t, 10.0, false).state;
    assert!(!end.moon_on && end.vals == off_key.vals, "at the key the switch says it, as a line would");
}

#[test]
fn bearings_go_the_short_way_and_heights_do_not_flip() {
    let placed = |az: f32, el: f32| with(|s| (s.place, s.sun, s.moon, s.stars) = (true, [az, el], [az, el], az));
    let t = line(10.0, [(0.0, Ease::Linear, placed(350.0, 80.0)), (10.0, Ease::Linear, placed(30.0, -20.0))].into());
    let n = at(&t, 5.0, false).state;
    assert!(close(n.sun[0] as f64, 10.0) && close(n.sun[1] as f64, 30.0), "{:?}", n.sun);
    assert_eq!((n.moon, n.stars), (n.sun, n.sun[0]));
    let mut last = 80.0f32;
    for i in 1..=100 {
        let el = at(&t, i as f64 * 0.1, false).state.sun[1];
        assert!(el < last, "straight down");
        last = el;
    }
}

#[test]
fn a_key_by_the_hour_meets_one_by_hand_where_the_hour_has_the_sun() {
    let hour = with(|s| (s.hour, s.sun) = (6.0, [90.0, 0.0]));
    let hand = with(|s| (s.place, s.sun) = (true, [120.0, 40.0]));
    let t = line(10.0, [(0.0, Ease::Linear, hour), (10.0, Ease::Linear, hand)].into());
    let first = at(&t, 0.0, false).state;
    assert!(!first.place && first.hour == 6.0);
    let n = at(&t, 0.01, false).state;
    assert!(n.place && close(n.sun[0] as f64, 90.03) && close(n.sun[1] as f64, 0.04), "{:?}", n.sun);
}

#[test]
fn the_hour_and_the_phase_only_run_forward_and_days_can_pass() {
    let k = |hour: f32, phase: f32, days: u32| with(|s| (s.hour, s.phase, s.days) = (hour, phase, days));
    let t = line(10.0, [(0.0, Ease::Linear, k(22.0, 0.9, 0)), (4.0, Ease::Linear, k(4.0, 0.1, 2)), (8.0, Ease::Linear, k(4.0, 0.1, 0))].into());
    let n = at(&t, 2.0, false);
    assert!(close(n.hours, 25.0) && close(n.state.hour as f64, 1.0), "past midnight: {}", n.hours);
    assert!(close(n.state.phase as f64, 0.0) || close(n.state.phase as f64, 1.0), "past new: {}", n.state.phase);
    let n = at(&t, 6.0, false);
    assert!(close(n.hours, 28.0 + 24.0) && close(n.state.hour as f64, 4.0), "one of two days gone: {}", n.hours);
    assert!(close(at(&t, 8.0, false).hours, 76.0));
}

#[test]
fn keys_put_in_any_order_or_at_one_time_are_kept_in_time_order() {
    let k = |c: f32| with(|s| s.cover = c);
    let mut t = line(10.0, [(6.0, Ease::Linear, k(0.6)), (2.0, Ease::Linear, k(0.2)), (6.0, Ease::Linear, k(0.9))].into());
    assert_eq!(t.sky.keys().iter().map(|k| k.time).collect::<Vec<_>>(), [2.0, 6.0, 6.0]);
    assert!(close(at(&t, 5.999, false).state.cover as f64, 0.6), "up to the first of the two");
    assert_eq!(at(&t, 6.0, false).state.cover, 0.9, "then the one put there last: a cut");
    let id = t.sky.keys()[0].id;
    assert!(t.sky.move_to(id, 8.0) && t.sky.index_of(id) == Some(2));
    assert_eq!(t.sky.end(), 8.0);
    assert!(t.sky.remove(id) && !t.sky.remove(id) && !t.sky.move_to(id, 1.0));
    assert!(t.sky.insert(f64::NAN, Ease::Smooth, base()).is_none());
    while t.sky.insert(1.0, Ease::Smooth, base()).is_some() {}
    assert_eq!(t.sky.keys().len(), KEYS_MAX);
}

/// A day in quarters round a ring: the steadiest speed and no step at the seam.
#[test]
fn a_looping_day_has_no_seam() {
    let keys = [6.0f32, 12.0, 18.0, 0.0];
    let keys = core::array::from_fn::<_, 4, _>(|i| (i as f64 * 15.0, Ease::Smooth, with(|s| s.hour = keys[i])));
    let t = line(60.0, keys.into());
    let mut last = at(&t, 59.95, true).state.hour as f64;
    for i in 0..1200 {
        let h = at(&t, i as f64 * 0.05, true).state.hour as f64;
        let step = (h - last).rem_euclid(24.0);
        assert!((step - 0.02).abs() < 1e-3, "at {}: {step}", i as f64 * 0.05);
        last = h;
    }
    // the same day closed by hand, its first key again at the end
    let mut shut = t.clone();
    shut.sky.insert(60.0, Ease::Smooth, with(|s| s.hour = 6.0)).unwrap();
    for i in 0..600 {
        let (a, b) = (at(&t, i as f64 * 0.1, true).state.hour, at(&shut, i as f64 * 0.1, true).state.hour);
        assert!(close(a as f64, b as f64), "{i}: {a} {b}");
    }
}

/// Every float of the sky over a loop of quite different keys: no frame steps by more than its neighbours' share.
#[test]
fn nothing_pops_through_a_loop() {
    let storm = with(|s| (s.cover, s.storm, s.hour) = (1.0, 1.0, 14.0));
    let fire = with(|s| {
        s.vals = LookSet::shipped().get("avernus").unwrap().into();
        s.base = Some(String::from("avernus"));
        s.tears_on = false;
    });
    let t = line(9.0, [(0.0, Ease::Smooth, base()), (3.0, Ease::Smooth, storm), (6.0, Ease::Smooth, fire)].into());
    let dt = 1.0 / 60.0;
    let mut last = at(&t, 9.0 - dt, true).state;
    for i in 0..540 {
        let n = at(&t, i as f64 * dt, true).state;
        for g in [off::CLOUDS, off::MOTES, off::VEINS, off::TEARS, off::MOONDISC, off::STARS] {
            assert!((n.vals[g] - last.vals[g]).abs() < 0.02, "amount {g} at frame {i}");
        }
        assert!((n.cover - last.cover).abs() < 0.02 && (n.storm - last.storm).abs() < 0.02);
        for f in FIELDS.iter().filter(|f| f.blend != Blend::Pick && f.group == Group::Atmosphere) {
            let (lo, hi) = f.range.unwrap();
            for c in f.offset..f.offset + f.width {
                let step = (n.vals[c] - last.vals[c]).abs() / (hi - lo);
                // a colour coming up from black rises steeply in display terms: it is dark there
                let most = if f.blend == Blend::Colour { 0.12 } else { 0.03 };
                assert!(step < most, "{} at frame {i}: {step}", f.name);
            }
        }
        last = n;
    }
}

#[test]
fn the_skys_clock_is_continuous_at_any_speed_and_past_midnight() {
    let mut c = SkyClock::from(86_399.5);
    assert_eq!(c.seconds(), 86_399.5);
    let mut last = c.seconds();
    for (i, speed) in [1.0, 60.0, 0.0, 0.25, 120.0, 1.0].iter().cycle().take(600).enumerate() {
        let step = c.run(1.0 / 60.0, *speed);
        assert!((c.seconds() - last - speed / 60.0).abs() < 1e-6, "frame {i} moves by its own share");
        assert_eq!(step, speed / 60.0);
        last = c.seconds();
    }
    assert!(last > 86_400.0, "it counts on where the engine's own clock wraps");
    assert_eq!((c.run(1.0, -3.0), c.run(f64::NAN, 1.0), c.seconds()), (0.0, 0.0, last));
    // far on it steps back by whole days, so what cycles in a day reads on
    let mut c = SkyClock::from(0.25);
    let mut run = 0.0;
    while run < CLOCK_MAX {
        run += c.run(0.25, 100.0);
    }
    assert!(c.seconds() < 86_400.0 && close((run + 0.25 - c.seconds()) % 86_400.0, 0.0));
    assert_eq!(SkyClock::from(f64::NAN).seconds(), 0.0);
}
