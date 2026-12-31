//! Long sessions in which anybody plays, stops, moves and destroys anything, above all while the game hears of something, against a model that is
//! written as one would tell it: it knows what everybody plays, how far that is, and which events are due.

use alloc::vec::Vec;

use super::tests::{ANIMATES, Heard, Said, Town};
use super::world::index;
use super::{EVENT_DONE, EVENT_KEY, EVENT_LOOP, EVENT_START, MAX_RUNS, run_flag};
use run_flag::{ADD_IN, FADE_NOW, FADE_OUT, INHERIT_TIME, LOOP, NO_FADE_IN, NO_REUSE, QUEUED};

/// The step counts in these, so that no sum of them is rounded.
const TICK: f32 = 1.0 / 64.0;

#[derive(Clone, Copy)]
struct Dice(u32);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 3) as usize % n
    }

    /// The same for the same event of a session, whoever asks.
    fn of(seed: u32, event: usize) -> Self {
        let mut d = Self((seed ^ (event as u32).wrapping_mul(0x9E37_79B9)) | 1);
        d.roll(2);
        d.roll(2);
        d
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Runs {
    a: usize,
    flags: i32,
    rate: f32,
    prev: f32,
    time: f32,
    blend: f32,
    fade: f32,
    done: bool,
}

/// What the game does in answer to an event, by the places of the objects among those there are.
#[derive(Clone, Copy, Debug)]
enum Act {
    Nothing,
    Play { who: usize, a: usize, flags: i32, speed: f32 },
    Stop(usize),
    Drop(usize),
    Step(usize, f32),
}

const FLAGS: [i32; 10] = [
    LOOP, LOOP | NO_FADE_IN, FADE_OUT, FADE_OUT | NO_FADE_IN, LOOP | INHERIT_TIME, ADD_IN, ADD_IN | FADE_OUT | NO_FADE_IN, LOOP | QUEUED, FADE_OUT | QUEUED | NO_REUSE, FADE_NOW,
];

fn act(d: &mut Dice, crowd: usize, anims: usize) -> Act {
    let who = d.roll(crowd.max(1));
    match d.roll(16) {
        0..=3 => Act::Play { who, a: d.roll(anims), flags: FLAGS[d.roll(FLAGS.len())], speed: [1.0, 1.0, 0.5, 2.0, -1.0][d.roll(5)] },
        4 => Act::Stop(who),
        5 => Act::Drop(who),
        6 => Act::Step(who, d.roll(16) as f32 * TICK),
        _ => Act::Nothing,
    }
}

/// How deep the game acts on what comes of its own acts.
const DEEP: usize = 3;

struct Model {
    seed: u32,
    said: Vec<Said>,
    /// Who there is, in the order they came in; what runs on each; whether it had its step.
    who: Vec<u32>,
    of: alloc::collections::BTreeMap<u32, (Vec<Runs>, bool)>,
    active: Vec<u32>,
    heard: Vec<(u32, usize, i32)>,
    deep: usize,
}

impl Model {
    fn lives(&self, id: u32) -> bool {
        self.of.contains_key(&id)
    }

    fn runs(&mut self, id: u32) -> &mut Vec<Runs> {
        &mut self.of.get_mut(&id).expect("it lives").0
    }

    fn steps(&mut self, id: u32) {
        if !self.active.contains(&id) {
            self.active.push(id);
        }
    }

    /// The game hears of something, and does something about it. Whether the object is there still.
    fn event(&mut self, id: u32, a: usize, which: i32) -> bool {
        if !self.lives(id) {
            return false;
        }
        self.heard.push((id, a, which));
        if self.deep < DEEP {
            self.deep += 1;
            let act = act(&mut Dice::of(self.seed, self.heard.len()), self.who.len(), self.said.len());
            self.acts(act);
            self.deep -= 1;
        }
        self.lives(id)
    }

    fn acts(&mut self, act: Act) {
        match act {
            Act::Nothing => {}
            Act::Play { who, a, flags, speed } => self.play(self.who[who], a, flags, speed),
            Act::Stop(who) => {
                let id = self.who[who];
                self.runs(id).clear();
            }
            Act::Drop(who) => self.drop(who),
            Act::Step(who, dt) => {
                let id = self.who[who];
                self.of.get_mut(&id).expect("it lives").1 = false;
                self.step(id, dt);
            }
        }
    }

    fn drop(&mut self, who: usize) {
        if self.who.len() < 2 {
            return;
        }
        let id = self.who.swap_remove(who);
        self.of.remove(&id);
        if let Some(k) = self.active.iter().position(|&i| i == id) {
            self.active.swap_remove(k);
        }
    }

    fn play(&mut self, id: u32, a: usize, flags: i32, speed: f32) {
        let same = self.runs(id).iter().rposition(|r| r.a == a).filter(|_| flags & NO_REUSE == 0);
        if let Some(k) = same
            && flags & FADE_NOW != 0
        {
            self.runs(id)[k].flags |= FADE_NOW | FADE_OUT;
            return;
        }
        let was = same.map(|k| self.runs(id).remove(k));
        let Said { length, fade, .. } = self.said[a];
        let start = if speed < 0.0 { length + 1e-5 } else { -1e-5 };
        let mut new = Runs { a, flags, rate: speed, prev: start, time: start, blend: 1.0, fade: 0.0, done: false };
        match was {
            Some(r) => (new.time, new.prev, new.blend, new.fade) = (r.time, r.time, r.blend, r.fade),
            None if flags & NO_FADE_IN == 0 => (new.blend, new.fade) = (0.0, fade),
            None => {}
        }
        let runs = self.runs(id);
        let k = if flags & ADD_IN != 0 { 0 } else { runs.iter().position(|r| r.flags & ADD_IN == 0 && (flags & QUEUED != 0 || r.flags & QUEUED == 0)).unwrap_or(runs.len()) };
        if runs.len() == MAX_RUNS {
            if k == MAX_RUNS {
                // there is no place for it, but it is as if there was
                self.steps(id);
                if flags & (ADD_IN | QUEUED) == 0 {
                    self.event(id, a, EVENT_START);
                }
                return;
            }
            runs.pop();
        }
        runs.insert(k, new);
        if flags & INHERIT_TIME != 0 && k + 1 < runs.len() {
            runs[k].time = runs[k + 1].time;
            return self.steps(id);
        }
        self.steps(id);
        if flags & (ADD_IN | QUEUED) != 0 {
            return;
        }
        while flags & INHERIT_TIME == 0 && self.runs(id).len() > k + 1 {
            let old = self.runs(id).remove(k + 1).a;
            if !self.event(id, old, EVENT_DONE) || self.runs(id).get(k).is_none_or(|r| r.a != a) {
                return;
            }
        }
        self.event(id, a, EVENT_START);
    }

    /// One frame.
    fn walk(&mut self, dt: f32) {
        self.of.values_mut().for_each(|o| o.1 = false);
        for k in (0..self.active.len()).rev() {
            let Some(&id) = self.active.get(k) else { continue };
            let goes_on = self.step(id, dt) && !self.runs(id).is_empty();
            if goes_on {
                continue;
            }
            if self.active.get(k) == Some(&id) {
                self.active.swap_remove(k);
            } else if let Some(k) = self.active.iter().position(|&i| i == id) {
                self.active.swap_remove(k);
            }
        }
    }

    fn step(&mut self, id: u32, dt: f32) -> bool {
        let Some((runs, had)) = self.of.get_mut(&id) else { return false };
        if *had || runs.is_empty() {
            return true;
        }
        *had = true;
        let last = runs.len() - 1;
        self.begins(id, last);
        if !self.lives(id) {
            return false;
        }
        for k in (0..self.runs(id).len()).rev() {
            if !self.advance(id, k, dt) {
                return false;
            }
        }
        true
    }

    /// One that waits, waits no more.
    fn begins(&mut self, id: u32, k: usize) {
        let r = &mut self.runs(id)[k];
        if r.flags & QUEUED != 0 {
            r.flags &= !QUEUED;
            let a = r.a;
            self.event(id, a, EVENT_START);
        }
    }

    /// Whether the object is there still.
    fn advance(&mut self, id: u32, k: usize, dt: f32) -> bool {
        let Some(&r) = self.runs(id).get(k) else { return true };
        if r.flags & QUEUED != 0 {
            return true;
        }
        let Said { length, marks, .. } = self.said[r.a].clone();
        let to = r.time + dt * r.rate;
        self.runs(id)[k].prev = r.time;
        if r.flags & FADE_OUT == 0 {
            let over = if to < 0.0 && r.rate <= 0.0 { length } else if to > length && r.rate >= 0.0 { -length } else { 0.0 };
            let around = |t: f32| if over > 0.0 { (t + over).max(0.0) } else if over < 0.0 { (t + over).min(length) } else { t };
            self.runs(id)[k].time = around(to);
            if over != 0.0 && r.flags & LOOP != 0 {
                self.runs(id)[k].time = to;
                if !self.event(id, r.a, EVENT_LOOP) {
                    return false;
                }
                match self.runs(id).get_mut(k) {
                    Some(now) if now.a == r.a => now.time = around(now.time),
                    _ => return true,
                }
            }
        } else if r.done {
            self.runs(id).remove(k);
            return self.event(id, r.a, EVENT_DONE);
        } else {
            let ends = to < 0.0 && r.rate <= 0.0 || to > length && r.rate >= 0.0;
            self.runs(id)[k].time = if !ends { to } else if to < 0.0 { 0.0 } else { length };
            if ends || r.flags & FADE_NOW != 0 {
                if k > 0 {
                    self.begins(id, k - 1);
                    if !self.lives(id) {
                        return false;
                    }
                }
                match self.runs(id).get_mut(k) {
                    Some(now) if now.a == r.a => {
                        let less = if now.fade > 0.0 { now.blend - 2.0 * dt / now.fade } else { 0.0 };
                        (now.blend, now.done) = (if now.fade > 0.0 { less.max(0.0) } else { 1.0 }, less <= 0.0);
                    }
                    _ => return true,
                }
            }
        }
        let now = &mut self.runs(id)[k];
        if !now.done && now.blend < 1.0 {
            let more = if now.fade > 0.0 { now.blend + dt / now.fade } else { now.blend + 1.0 };
            now.blend = more.min(1.0);
            if more >= 1.0 && now.flags & ADD_IN == 0 {
                self.runs(id).truncate(k + 1);
            }
        }
        // the marks between where it was and where it is
        let Runs { prev, time, rate, .. } = self.runs(id)[k];
        let mut due: Vec<usize> = Vec::new();
        let mut from_to = |lo: f32, hi: f32| {
            let mut all: Vec<usize> = (0..marks.len()).filter(|&m| if rate < 0.0 { lo <= marks[m] && marks[m] < hi } else { lo < marks[m] && marks[m] <= hi }).collect();
            if rate < 0.0 {
                all.reverse();
            }
            due.extend(all);
        };
        const ALL: f32 = f32::INFINITY;
        match (rate < 0.0, prev > time) {
            (false, false) => from_to(prev, time),
            (false, true) => {
                from_to(prev, ALL);
                from_to(-ALL, time);
            }
            (true, _) if prev < time => {
                from_to(-ALL, prev);
                from_to(time, ALL);
            }
            _ => from_to(time, prev),
        }
        due.into_iter().all(|m| self.event(id, r.a, EVENT_KEY + m as i32))
    }
}

/// The other side: the game of the town does what the model's does.
fn game(t: &mut Town, h: Heard) {
    let Heard::Event(..) = h else { return };
    if t.deep < DEEP {
        t.deep += 1;
        let n = t.events;
        let act = act(&mut Dice::of(t.seed, n), t.who.len(), t.said.len());
        does(t, act);
        t.deep -= 1;
    }
}

fn does(t: &mut Town, act: Act) {
    match act {
        Act::Nothing => {}
        Act::Play { who, a, flags, speed } => {
            t.play_as(t.who[who], a, flags, speed, 0.0);
        }
        Act::Stop(who) => t.stop(t.who[who]),
        Act::Drop(who) => {
            if t.who.len() > 1 {
                let id = t.who.swap_remove(who);
                t.drop(id);
            }
        }
        Act::Step(who, dt) => {
            let id = t.who[who];
            t.s.rows[index(id)].anim_at = 0;
            t.step(id, dt);
        }
    }
}

fn session(seed: u32, frames: usize) -> usize {
    let mut d = Dice(seed);
    let most = if cfg!(miri) { 5 } else { 12 };
    let mut t = Town::new(most + 2, 4 * most);
    t.seed = seed;
    t.game = Some(game);
    for _ in 0..if cfg!(miri) { 5 } else { 14 } {
        let marks: Vec<f32> = (0..d.roll(4)).map(|_| d.roll(140) as f32 * TICK).collect();
        t.anim((8 + d.roll(120)) as f32 * TICK, [0.0, 0.25, 0.5, 1.0][d.roll(4)], &marks);
    }
    let mut m = Model { seed, said: t.said.clone(), who: Vec::new(), of: Default::default(), active: Vec::new(), heard: Vec::new(), deep: 0 };
    let mut n = 0;
    for frame in 0..frames {
        while m.who.len() < 2 || m.who.len() < most && d.roll(8) == 0 {
            let id = t.make([0.0; 3], 1);
            assert_eq!(t.row(id).flags & ANIMATES, ANIMATES);
            t.who.push(id);
            m.who.push(id);
            m.of.insert(id, (Vec::new(), false));
        }
        for _ in 0..d.roll(3) {
            let act = act(&mut d, m.who.len(), m.said.len());
            does(&mut t, act);
            m.acts(act);
        }
        let dt = match d.roll(24) {
            0 => 0.0,
            1 => 200.0 * TICK,
            k => (k % 3 + 1) as f32 * TICK,
        };
        t.frame(dt);
        m.walk(dt);

        let heard: Vec<(u32, usize, i32)> = t.taken().into_iter().filter_map(|h| if let Heard::Event(id, a, which) = h { Some((id, a, which)) } else { None }).collect();
        assert_eq!(heard, m.heard[n..], "what the game heard in frame {frame} of {seed}");
        let quiet = n == m.heard.len();
        n = m.heard.len();
        assert_eq!(t.events, n);
        assert_eq!(t.who, m.who);
        for &id in &m.who {
            let is: Vec<Runs> = t.runs(id).into_iter().enumerate().map(|(k, a)| (a, *t.run(id, k))).map(|(a, r)| Runs { a, flags: r.flags, rate: r.rate, prev: r.prev, time: r.time, blend: r.blend, fade: r.fade, done: r.done != 0 }).collect();
            assert_eq!(is, m.of[&id].0, "what runs on {id:x} after frame {frame} of {seed}");
            if quiet
                && let [r] = is[..]
                && r.blend == 1.0
                && !r.done
                && r.flags & QUEUED == 0
                && r.time >= 0.0
                && r.time != r.prev
                && m.of[&id].1
            {
                assert!((t.height(id) - 4.0 * r.time).abs() < 1e-3, "{id:x} stands at {} where {r:?} has it at {}", t.height(id), 4.0 * r.time);
            }
        }
        t.check();
        assert!(t.s.hits.capacity() < 4096 && t.s.jobs.capacity() < 4096 && t.s.told.capacity() < 4096);
    }
    // the last who are there go, and nothing is left of anybody
    for id in core::mem::take(&mut t.who) {
        t.drop(id);
    }
    t.check();
    assert_eq!((t.s.clips.users(), t.s.active.len()), (0, 0));
    n
}

#[test]
fn a_long_session_is_as_the_model_tells_it() {
    if cfg!(miri) {
        session(5, 12);
        return;
    }
    let n: usize = (1..800).map(|seed| session(seed * 7919, 500)).sum();
    assert!(n > 300_000, "{n} events");
}

/// An animation that plays for a day is as far as one that began just now.
#[test]
fn hours_of_play_lose_nothing() {
    let mut t = Town::new(4, 8);
    let (id, a) = (t.make([0.0; 3], 1), t.anim(1.0, 0.0, &[0.5]));
    t.play(id, a, LOOP | NO_FADE_IN);
    t.taken();
    let hours = if cfg!(miri) { 0.0005 } else { 2.0 };
    let frames = (hours * 3600.0 * 64.0) as usize;
    let by = super::Input { dt: TICK, ..t.input() };
    for _ in 0..frames {
        t.walk_as(by);
        t.x.taken();
    }
    let heard = t.taken();
    let of = |which: i32| heard.iter().filter(|h| matches!(h, Heard::Event(_, _, w) if *w == which)).count();
    let seconds = frames / 64;
    assert!((seconds - 1..=seconds + 1).contains(&of(EVENT_KEY)) && (seconds - 1..=seconds + 1).contains(&of(EVENT_LOOP)), "{} marks in {seconds} s", of(EVENT_KEY));
}
