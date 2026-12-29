//! Long sessions of lamps that come, go, move, change hands and are handed on, against a model that is told of each and works every frame
//! out from nothing: whose lamp it is, where, in what colour, how far it reaches, and which lists it is on.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use super::admit::HOPS;
use super::tests::{World, index, pass};
use super::*;
use crate::alloy::db::db_table::GEN_MASK;
use crate::alloy::db::lights::light_adjust;
use crate::alloy::db::scene_db::{LIT_ANIM_MUL, flicker_phase_from_id, flicker_wave};
use crate::alloy::scene::scene_ghost_scale_k;

const STATIC: u16 = 1 << 2;
const CREATURE: u16 = 1 << 3;
const FRAMES: usize = if cfg!(miri) { 60 } else { 6000 };

/// A lamp as whoever set it up knows it.
#[derive(Clone, Copy, Debug)]
struct Lamp {
    obj: u32,
    /// Its row and generation in the light table; or it is a part's.
    lit: Option<u32>,
    part: Option<usize>,
    pos: [f32; 3],
    colour: [f32; 3],
    reach: f32,
    strength: f32,
    ambient: bool,
    shadow: bool,
    /// It flickers, down to this share.
    flame: Option<f32>,
}

/// A row, floats by their bits.
type Row = (i64, [u32; 3], u32, [u32; 3], bool);
/// The area's ambient light and that of its sun, by their bits.
type Terms = [Option<[u32; 3]>; 2];

/// What the area's own lights have by themselves.
const SKY: [f32; 3] = [0.5, 0.75, 1.0];

struct Session {
    /// The rig reads it where it lies.
    w: Box<World>,
    rig: Rig,
    rand: u64,
    objects: Vec<u32>,
    /// The object the area's own two lights are of, and what C# was last told of them.
    sky: u32,
    terms: Terms,
    /// Which of the two a script has coloured.
    sun: u32,
    lamps: Vec<Lamp>,
    tiles: Vec<u32>,
    p: Pass,
    /// The bake's: who was last told, and whether it was told of all that stand and has none of the others.
    set: BTreeSet<i64>,
    synced: bool,
    past: BTreeMap<i64, Row>,
    ghosts: BTreeMap<i64, (Row, i32)>,
    hows: [usize; 5],
}

impl Session {
    fn new(seed: u64) -> Self {
        let w = Box::new(World::new());
        let rig = Rig::over(w.scene());
        let p = Pass { fade: 4, ..pass() };
        let mut s = Self {
            w,
            rig,
            rand: seed,
            objects: Vec::new(),
            sky: 0,
            terms: [None; 2],
            sun: 0,
            lamps: Vec::new(),
            tiles: Vec::new(),
            p,
            set: BTreeSet::new(),
            synced: false,
            past: BTreeMap::new(),
            ghosts: BTreeMap::new(),
            hows: [0; 5],
        };
        s.sky = s.w.object(0);
        for (ambient, pos) in [(1, [0.0; 3]), (0, [3.0, 0.0, 4.0])] {
            let l = s.w.row(s.sky, 0.0);
            (s.w.lit_pos[l], s.w.lit_colour[l], s.w.lit_range[l], s.w.lit_ambient[l]) = (pos, SKY, 5000.0, ambient);
        }
        s
    }

    fn roll(&mut self, n: usize) -> usize {
        self.rand ^= self.rand << 13;
        self.rand ^= self.rand >> 7;
        self.rand ^= self.rand << 17;
        (self.rand >> 16) as usize % n
    }

    fn some_colour(&mut self) -> [f32; 3] {
        // black, light that is taken away, and one so bright that its flicker is seen in its reach, are among them
        let of = [0.0, 0.25, 0.5, 1.0, -0.5, 2.0];
        let at = [self.roll(6), self.roll(4), self.roll(4)];
        at.map(|k| of[k])
    }

    fn id(&self, l: &Lamp) -> i64 {
        match l.lit {
            Some(lit) => self.w.part_obj.len() as i64 + 1 + index(lit) as i64,
            None => l.part.expect("a part's") as i64 + 1,
        }
    }

    /// Whom C# tells the bake of: the light, and whose turn it is to have its row.
    fn who(&self, l: &Lamp) -> i64 {
        let turn = l.lit.map_or_else(|| self.w.parts.gen_word(l.part.expect("a part's")) & GEN_MASK, |lit| lit >> 20);
        self.id(l) | i64::from(turn) << 32
    }

    /// Does a creature hold `obj`, or hold who holds it?
    fn carried(&self, obj: u32) -> bool {
        let mut at = obj;
        for _ in 0..=HOPS {
            if !self.w.objects.valid(at) {
                break;
            }
            if self.w.obj_flags[index(at)] & CREATURE != 0 {
                return true;
            }
            at = self.w.obj_attach[index(at)];
        }
        false
    }

    fn fixed(&self, l: &Lamp) -> bool {
        self.w.obj_flags[index(l.obj)] & STATIC != 0 && !self.carried(l.obj)
    }

    fn light_up(&mut self) {
        let Some(k) = self.objects.len().checked_sub(1) else { return };
        let obj = self.objects[self.rand as usize % (k + 1)];
        let (pos, colour) = ([self.roll(9) as f32, self.roll(9) as f32, 1.0], self.some_colour());
        let (reach, strength) = ([0.0, 3.0, 5.0][self.roll(3)], [1.0, 2.0][self.roll(2)]);
        let mut l = Lamp {
            obj,
            lit: None,
            part: None,
            pos,
            colour,
            reach,
            strength,
            ambient: self.roll(6) == 0,
            shadow: self.roll(2) == 0,
            flame: None,
        };
        let both = self.roll(3);
        if both != 0 {
            let part = self.w.parts.alloc();
            if part == 0 {
                return;
            }
            let p = index(part);
            // whoever had the row is gone from it, as a part's own maker sees to
            self.rig.drop_part(p as i32);
            (self.w.part_obj[p], self.w.part_lit[p], self.w.part_anim[p]) = (obj, -1, 0);
            self.w.part_world[p][12..15].copy_from_slice(&pos);
            l.part = Some(p);
        }
        if both != 1 {
            let id = self.w.lights.alloc();
            if id == 0 {
                return self.unmake(&l);
            }
            let k = index(id);
            l.lit = Some(id);
            let w = &mut self.w;
            (w.lit_obj[k], w.lit_part[k], w.lit_tile[k]) = (obj, l.part.map_or(-1, |p| p as i32), 0);
            (w.lit_pos[k], w.lit_colour[k], w.lit_range[k], w.lit_mul[k]) = (pos, colour, reach, strength);
            (w.lit_shadow[k], w.lit_ambient[k]) = (l.shadow.into(), l.ambient.into());
            if let Some(p) = l.part {
                w.part_lit[p] = k as i32;
                self.rig.changed();
            }
        }
        if let Some(p) = l.part {
            let rest = Rest { colour, radius: reach, multiplier: strength, ambient: l.ambient.into(), shadow: l.shadow.into() };
            self.rig.file(p as i32, rest);
        }
        self.lamps.push(l);
    }

    /// What C# tells of a lamp.
    fn facts(&mut self, l: &Lamp) {
        let flags = facts::KNOWN | if self.fixed(l) { facts::STATIC } else { 0 } | if self.carried(l.obj) { facts::CARRIED } else { 0 };
        let pulse = l.flame.map_or((0.0, 0.0), |low| (l.strength * low, l.strength));
        let fact = Fact { flags, strength_low: pulse.0, strength_high: pulse.1, ..Fact::default() };
        if let Some(p) = l.part {
            self.w.part_fact[p] = fact;
        }
        if let Some(lit) = l.lit {
            self.w.lit_fact[index(lit)] = fact;
        }
    }

    /// The part and the row of a lamp go, in either order.
    fn unmake(&mut self, l: &Lamp) {
        let first = self.roll(2);
        for k in 0..2 {
            if k == first {
                if let Some(lit) = l.lit {
                    self.w.lights.free(lit, |_| false);
                }
            } else if let Some(p) = l.part {
                self.rig.drop_part(p as i32);
                let id = p as u32 | (self.w.parts.gen_word(p) & 0xfff) << 20;
                assert!(self.w.parts.free(id, |_| false), "a lamp has its part until it goes");
            }
        }
    }

    fn put_out(&mut self, k: usize) {
        let l = self.lamps.swap_remove(k);
        self.unmake(&l);
    }

    /// Something happens.
    fn event(&mut self) {
        let (n, m) = (self.lamps.len(), self.objects.len());
        match self.roll(25) {
            0 if m < 20 => {
                let flags = [STATIC, STATIC, 0, CREATURE][self.roll(4)];
                let id = self.w.object(flags);
                if id != 0 {
                    self.objects.push(id);
                }
            }
            1 if m > 0 => {
                // an object goes, its lamps before it or after
                let at = self.roll(m);
                let obj = self.objects.swap_remove(at);
                let first = self.roll(2) == 0;
                if first {
                    assert!(self.w.objects.free(obj, |_| true));
                }
                while let Some(k) = self.lamps.iter().position(|l| l.obj == obj) {
                    self.put_out(k);
                }
                if !first {
                    assert!(self.w.objects.free(obj, |_| true));
                }
            }
            2..=4 => self.light_up(),
            5 if n > 0 => {
                let k = self.roll(n);
                self.put_out(k);
            }
            6..=8 if n > 0 => {
                // moved, or a posed one put back
                let k = self.roll(n);
                self.lamps[k].pos[0] += 1.0;
                let l = self.lamps[k];
                if let Some(lit) = l.lit {
                    self.w.lit_pos[index(lit)] = l.pos;
                    self.w.lights.mark(index(lit), 1, |_| false);
                }
                if let Some(p) = l.part {
                    self.w.part_world[p][12..15].copy_from_slice(&l.pos);
                    self.w.parts.mark(p, 1, |_| false);
                }
            }
            9 if n > 0 => {
                let (k, colour) = (self.roll(n), self.some_colour());
                if let Some(lit) = self.lamps[k].lit {
                    self.lamps[k].colour = colour;
                    self.w.lit_colour[index(lit)] = colour;
                    self.w.lights.mark(index(lit), 1, |_| false);
                }
            }
            10 | 11 if n > 0 => {
                // a flame starts or ends, whose peak is what the lamp has
                let k = self.roll(n);
                let Some(p) = self.lamps[k].part else { return };
                let l = &mut self.lamps[k];
                l.flame = if l.flame.is_some() { None } else { Some(0.5) };
                (self.w.part_anim[p], self.w.part_mul[p]) = (if l.flame.is_some() { LIT_ANIM_MUL } else { 0 }, l.strength);
                self.w.parts.mark(p, 1, |_| false);
            }
            12 | 20 | 21 if m > 0 => {
                // an object is taken by another, with whatever it holds itself, or put down
                let (a, by) = (self.roll(m), self.roll(m));
                let (a, by) = (self.objects[a], self.objects[by]);
                let mut at = by;
                while self.w.objects.valid(at) && at != a {
                    at = self.w.obj_attach[index(at)];
                }
                self.w.obj_attach[index(a)] = if at == a || self.roll(3) == 0 { 0 } else { by };
                self.w.objects.mark(index(a), 1, |_| true);
            }
            13 if m > 0 => {
                let o = index(self.objects[self.rand as usize % m]);
                self.w.visible[o] ^= 1;
                self.w.objects.mark(o, 1, |_| true);
            }
            14 if m > 0 => {
                let o = index(self.objects[self.rand as usize % m]);
                self.w.obj_scene[o] ^= 7 ^ 8;
                if self.roll(2) == 0 {
                    self.w.objects.mark(o, 1, |_| true);
                } else {
                    self.w.scenes.mark(1, 1, |_| false);
                }
            }
            15 if self.roll(4) == 0 => self.p.blind = if self.p.blind == 0 && m > 0 { self.objects[self.rand as usize % m] } else { 0 },
            16 if self.roll(8) == 0 => self.p.fade = [0, 4, 7][self.roll(3)],
            17 if self.roll(8) == 0 => self.p.radius_mult = [1.0, 1.5][self.roll(2)],
            18 if self.roll(12) == 0 => {
                // another area, whose lamps are not to be seen fading here
                self.p.scene = if self.p.scene == 7 { 8 } else { 7 };
                self.rig.revoke();
                (self.past.clear(), self.ghosts.clear());
            }
            22 if self.roll(8) == 0 => self.p.overbright = [0.0, 0.5, 1.0][self.roll(3)],
            23 if self.roll(8) == 0 => {
                // a script colours the area's light or lets go of it, black being a colour as any other
                let (k, set, black) = (self.roll(2), self.roll(3) != 0, self.roll(2) == 0);
                let c = if set && !black { [0.25, 0.5, self.roll(4) as f32 * 0.25] } else { [0.0; 3] };
                *[&mut self.p.sun_ambient, &mut self.p.sun_diffuse][k] = c;
                let bit = [flags::SUN_AMBIENT, flags::SUN_DIFFUSE][k];
                self.sun = if set { self.sun | bit } else { self.sun & !bit };
            }
            24 if self.roll(8) == 0 => {
                // the world ends and is there again as it was: none that fades is of it
                self.rig.revoke();
                (self.past.clear(), self.ghosts.clear());
            }
            19 if n > 0 && self.tiles.len() < 3 => {
                // a lamp becomes a tile's, and so ambient
                let k = self.roll(n);
                let Some(lit) = self.lamps[k].lit.filter(|l| self.w.lit_tile[index(*l)] == 0) else { return };
                let tile = self.w.tiles.alloc();
                self.w.tile_ids[index(tile) * TILE_LIGHTS + 2] = lit;
                self.w.lit_tile[index(lit)] = tile;
                self.w.lights.mark(index(lit), 1, |_| false);
                self.tiles.push(tile);
            }
            _ => {}
        }
    }

    /// The lamps that light, by id: rows, and casters with who carries them.
    #[allow(clippy::type_complexity)]
    fn expected(&self) -> (BTreeMap<i64, Row>, BTreeMap<i64, bool>, usize) {
        let (mut rows, mut casters, mut here) = (BTreeMap::new(), BTreeMap::new(), 0);
        for l in &self.lamps {
            if self.w.obj_scene[index(l.obj)] != self.p.scene {
                continue;
            }
            here += 1;
            let id = self.id(l);
            let wave = l.flame.map_or(1.0, |low| flicker_wave(self.p.time, flicker_phase_from_id(id), 1.0 - low));
            let lights = self.w.visible[index(l.obj)] != 0 && (self.p.blind == 0 || self.p.blind == l.obj);
            if !lights || l.reach <= 0.0 || l.colour == [0.0; 3] {
                continue;
            }
            let c = l.colour.map(|c| c * wave);
            let a = light_adjust(l.reach, l.strength, self.p.radius_mult, self.p.overbright, c[0], c[1], c[2]);
            let ambient = l.ambient || l.lit.is_some_and(|lit| self.w.lit_tile[index(lit)] != 0);
            let bits = |v: [f32; 3]| v.map(f32::to_bits);
            rows.insert(id, (id, bits(l.pos), a.adj_radius.to_bits(), bits([a.r, a.g, a.b]), ambient));
            if l.shadow && !ambient && c.iter().all(|c| *c >= 0.0) {
                casters.insert(id, self.carried(l.obj));
            }
        }
        (rows, casters, here)
    }

    /// Is it one that may be baked, once it holds still?
    fn bakes(&self, l: &Lamp) -> bool {
        let tiles = l.lit.is_some_and(|lit| self.w.lit_tile[index(lit)] != 0);
        let here = self.w.obj_scene[index(l.obj)] == self.p.scene && self.w.visible[index(l.obj)] != 0;
        here && !l.ambient && !tiles && l.reach > 0.0 && l.colour != [0.0; 3] && l.colour.iter().all(|c| *c >= 0.0)
    }

    /// Who fades: those of the last frame that are not there now, each for as long as it was told, unless there are too many.
    fn fade(&mut self, now: &BTreeMap<i64, Row>) {
        let frames = self.p.fade;
        self.ghosts.retain(|id, (_, left)| {
            *left = (*left - 1).min(frames);
            *left > 0 && !now.contains_key(id)
        });
        self.ghosts.extend(self.past.iter().filter(|(id, _)| !now.contains_key(id)).map(|(id, r)| (*id, (*r, frames))));
        if frames <= 0 || self.ghosts.len() > 16 {
            self.ghosts.clear();
        }
        self.past = now.clone();
    }

    /// The area's own light: a script's, or that of the lights themselves.
    fn area(&self) -> Terms {
        if self.p.scene != 7 || self.p.blind != 0 {
            return [None; 2];
        }
        [(flags::SUN_AMBIENT, self.p.sun_ambient), (flags::SUN_DIFFUSE, self.p.sun_diffuse)]
            .map(|(bit, c)| Some(if self.sun & bit != 0 { c } else { SKY }.map(f32::to_bits)))
    }

    /// A frame as `DbLights.Walk` makes it. The bake takes whom it is told of when all is walked, and has none of the others.
    fn frame(&mut self) {
        self.p.time += 0.05;
        self.w.folded();
        for k in 0..self.lamps.len() {
            let l = self.lamps[k];
            self.facts(&l);
        }
        self.p.flags = self.sun | if self.synced { flags::SYNCED } else { 0 } | if self.roll(40) == 0 { flags::WANTS } else { 0 };
        let mut did = self.w.frame(&mut self.rig, &self.p);
        // SAFETY: the rig has not been called since.
        let heard = |did: &Did| match did.count {
            0 => Vec::new(),
            n => unsafe { core::slice::from_raw_parts(did.candidates, n as usize) }.iter().map(|c| c.id).collect::<Vec<_>>(),
        };
        let told = heard(&did);
        if did.how == how::REPLAYED {
            if told.iter().any(|id| self.set.contains(id)) {
                self.w.tell(&self.rig.view(), true);
                // SAFETY: the columns live and have a row for all there is.
                did = unsafe { self.rig.walk(&Pass { flags: self.p.flags | flags::WHOLE, ..self.p }) };
            } else if did.flags & did::FADE_LATER != 0 {
                self.rig.fade(self.p.fade);
            }
        }
        match did.how {
            how::WHOLE => {
                self.set = heard(&did).into_iter().take(did.still as usize).collect();
                self.synced = false;
            }
            how::PARTIAL => self.synced = told[did.still as usize..].iter().all(|id| !self.set.contains(id)),
            _ => {}
        }
        if matches!(did.how, how::WHOLE | how::PARTIAL) {
            // nobody but them, whatever their rows were before
            let stand = self.lamps.iter().filter(|l| self.fixed(l) && self.bakes(l)).map(|l| self.who(l));
            assert_eq!(heard(&did).into_iter().collect::<BTreeSet<_>>(), stand.collect());
        }
        if did.how != how::KEPT {
            let of = |bit, c: [f32; 3]| (did.flags & bit != 0).then_some(c.map(f32::to_bits));
            self.terms = [of(did::AMBIENT, did.ambient), of(did::DIFFUSE, did.diffuse)];
        }
        assert_eq!(self.terms, self.area());
        self.hows[did.how as usize] += 1;
        self.compare();
    }

    fn compare(&mut self) {
        let (rows, casters, here) = self.expected();
        self.fade(&rows);
        let (rig, h) = (&self.rig, &*self.rig.head);
        let row = |k: usize| {
            let [x, y, z, r] = rig.rows.pos_range[k];
            let c = rig.rows.colour[k].map(f32::to_bits);
            (rig.rows.id[k], [x, y, z].map(f32::to_bits), r.to_bits(), c, rig.rows.ambient[k] != 0)
        };
        let faint = |(id, (r, left)): (&i64, &(Row, i32))| {
            let (k, dim) = (scene_ghost_scale_k(*left, self.p.fade), |v: u32, k: f32| (f32::from_bits(v) * k).to_bits());
            (*id, (r.0, r.1, dim(r.2, k), r.3.map(|c| dim(c, k)), r.4))
        };
        let live = (0..h.live as usize).map(|k| (rig.rows.id[k], row(k))).collect::<BTreeMap<_, _>>();
        assert_eq!((live.len(), &live), (h.live as usize, &rows));
        let cast = (0..h.casters as usize).map(|k| (rig.casters.id[k], rig.casters.carried[k] != 0)).collect::<BTreeMap<_, _>>();
        assert_eq!((cast.len(), &cast), (h.casters as usize, &casters));
        for k in 0..h.casters as usize {
            let (_, pos, reach, colour, _) = rows[&rig.casters.id[k]];
            let as_caster = (rig.casters.pos[k].map(f32::to_bits), rig.casters.reach[k].to_bits(), rig.casters.colour[k].map(f32::to_bits));
            assert_eq!(as_caster, (pos, reach, colour));
        }
        let fading = (h.live as usize..h.count as usize).map(|k| (rig.rows.id[k], row(k))).collect::<BTreeMap<_, _>>();
        assert_eq!((h.ghosts as usize, fading), (self.ghosts.len(), self.ghosts.iter().map(faint).collect()));

        // each is on one list, and none stands that is looked at
        let looked_at = rig.was.iter().filter(|w| **w != Seen::default()).count();
        let here = here + if self.p.scene == 7 { 2 } else { 0 };
        assert_eq!((rig.still_refs.len() + looked_at, rig.was.len(), h.spilled), (here, h.refs as usize, 0));
        assert_eq!(h.filed as usize, self.lamps.iter().filter(|l| l.part.is_some()).count());
        assert!(rig.demoted.ids.len() <= self.w.obj_flags.len());
        // SAFETY: the columns live.
        unsafe { self.rig.audit_all() };
        assert_eq!((0..audit::KINDS).map(|k| self.rig.audited(k).expect("a kind").1).sum::<i32>(), 0);
    }

    fn all_goes(&mut self) {
        while !self.lamps.is_empty() {
            self.put_out(0);
        }
        for l in 1..3 {
            let id = l as u32 | (self.w.lights.gen_word(l) & 0xfff) << 20;
            assert!(self.w.lights.free(id, |_| false), "the area's own have the first rows");
        }
        for obj in core::mem::take(&mut self.objects).into_iter().chain([self.sky]) {
            assert!(self.w.objects.free(obj, |_| true));
        }
        (self.p.fade, self.p.blind) = (3, 0);
        (0..5).for_each(|_| _ = self.w.frame(&mut self.rig, &self.p));
        self.p.flags = flags::WANTS;
        self.w.frame(&mut self.rig, &self.p);
        let (r, h) = (&self.rig, &*self.rig.head);
        assert_eq!((h.count, h.live, h.casters, h.ghosts, h.filed, h.refs), (0, 0, 0, 0, 0, 0));
        assert_eq!((r.still.len(), r.still_refs.len(), r.elsewhere.len(), r.flames.len(), r.rest.len(), r.whose.len()), (0, 0, 0, 0, 0, 0));
        assert!(r.demoted.ids.is_empty() && r.demoted.at.iter().all(|a| *a == 0) && r.index_of.iter().all(|i| *i == 0));
    }
}

#[test]
fn a_long_session_lights_who_is_there() {
    let mut hows = [0; 5];
    for seed in 1..=if cfg!(miri) { 1 } else { 6 } {
        let mut s = Session::new(0x9e37_79b9_7f4a_7c15 ^ seed << 20);
        for f in 0..FRAMES {
            // calm stretches, in which lights are kept, and wild ones
            for _ in 0..if f / 50 % 3 == 0 { usize::from(s.roll(6) == 0) } else { s.roll(4) } {
                s.event();
            }
            s.frame();
        }
        s.all_goes();
        hows.iter_mut().zip(s.hows).for_each(|(a, b)| *a += b);
    }
    assert!(cfg!(miri) || hows[..4].iter().all(|n| *n > 300), "kept, replayed, in part, whole: {hows:?}");
}

/// The next that lives in the row of one that was kept out of the lights that stand is not kept out, however many there were.
#[test]
fn who_was_seen_to_change_makes_room() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let p = pass();
    for _ in 0..if cfg!(miri) { 3 } else { 200 } {
        let obj = w.object(STATIC);
        let l = w.row(obj, 1.0);
        w.folded();
        w.frame(&mut rig, &p);
        assert_eq!((rig.still_refs.len(), rig.head.refs), (1, 0), "a new one stands");
        w.objects.mark(index(obj), 1, |_| true);
        w.frame(&mut rig, &p);
        assert_eq!((rig.still_refs.len(), rig.head.refs, rig.demoted.ids.len()), (0, 1, 1));
        let id = l as u32 | (w.lights.gen_word(l) & 0xfff) << 20;
        assert!(w.lights.free(id, |_| false) && w.objects.free(obj, |_| true));
    }
    w.frame(&mut rig, &p);
    assert_eq!(rig.demoted.ids.len(), 0);
}

/// A part's row goes to another without the rig hearing of it: the light of the first is out, and the second is filed as what it is.
#[test]
fn a_row_that_is_handed_on_is_another_light() {
    let mut w = World::new();
    let mut rig = Rig::over(w.scene());
    let (a, b) = (w.object(0), w.object(0));
    let (p, l) = (w.lamp(&mut rig, a, 1.0), w.row(b, 2.0));
    // the row of the light table has a part that names another row
    (w.lit_part[l], w.part_anim[p], w.part_mul[p]) = (p as i32, LIT_ANIM_MUL, 9.0);
    w.frame(&mut rig, &pass());
    assert_eq!(rig.rows.colour[0], [1.0; 3], "it is not driven by that part's animation");
    let id = p as u32 | (w.parts.gen_word(p) & 0xfff) << 20;
    assert!(w.parts.free(id, |_| false));
    let next = index(w.parts.alloc());
    assert_eq!((next, w.frame(&mut rig, &pass()).how), (p, how::PARTIAL));
    assert_eq!(rig.head.live, 1);
    // SAFETY: the columns live.
    unsafe { rig.audit_all() };
    assert_eq!([0, 1, 2, 3, 4].map(|k| rig.audited(k).expect("a kind").1), [1, 0, 1, 0, 0]);
    (w.part_obj[p], w.part_anim[p]) = (b, 0);
    rig.file(p as i32, Rest { colour: [0.25; 3], radius: 3.0, multiplier: 1.0, ambient: 0, shadow: 0 });
    w.frame(&mut rig, &pass());
    assert_eq!((rig.head.live, rig.rows.colour[1], rig.head.filed), (2, [0.25; 3], 1));
    // the part is that of the row now, which then goes without it
    (w.part_lit[p], w.lit_obj[l]) = (l as i32, b);
    rig.file(p as i32, Rest::default());
    // SAFETY: as said.
    unsafe { rig.audit_all() };
    assert_eq!(rig.audited(4), Some(("filed parts whose light is gone", 0)));
    let id = l as u32 | (w.lights.gen_word(l) & GEN_MASK) << 20;
    assert!(w.lights.free(id, |_| false));
    // SAFETY: as said.
    unsafe { rig.audit_all() };
    assert_eq!(rig.audited(4), Some(("filed parts whose light is gone", 1)));
}
