//! The walk: which lights come into the rows, and as what.

use super::{Candidate, Counts, Did, Fact, Flame, Holder, Pass, ROWS, RESYNC, Ref, Rig, Scene, StillRef, did, facts, flags, how};
use crate::alloy::db::arena::layout::sqrt;
use crate::alloy::db::db_table::{GEN_MASK, INDEX_MASK};
use crate::alloy::db::lights::{light_adjust, light_area_term_clamp, light_classify_admit, light_subtracts};
use crate::alloy::db::scene_db::{LIT_ANIM_COLOR, LIT_ANIM_MUL, LIT_ANIM_RADIUS, flicker_phase_from_id, flicker_wave};
use crate::alloy::db::types::{LIGHT_ADMIT_DIR, LIGHT_ADMIT_REJECT};

/// `ObjFlag.Tile | ObjFlag.Static`.
const STANDS: u16 = 1 << 1 | 1 << 2;
/// How far beside its pulse an animated value may lie and be read as one.
const SLACK: f32 = 0.02;
/// The sun travels downwards at least so steeply.
const DOWNWARD: f32 = -0.05;
/// Who holds a light is looked for up so many attachments, as `DbInputs.MaxAttachHops`.
pub(super) const HOPS: usize = 8;

/// A light as the scene database and its fact have it, its reach and strength steady if it is a flame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Light {
    pub id: i64,
    /// How often its row was handed on, of which [`Candidate::id`] makes its own.
    pub turn: u32,
    pub pos: [f32; 3],
    pub colour: [f32; 3],
    pub radius: f32,
    pub multiplier: f32,
    /// How much of its colour a flame keeps at its lowest, and where in its flicker it is; 1 for a light that is none.
    pub keep: f32,
    pub phase: f32,
    pub obj: u32,
    pub part: Option<usize>,
    pub enabled: bool,
    pub fixed: bool,
    pub tile: bool,
    /// It says itself that it is ambient, or it is a tile's own.
    pub says_ambient: bool,
    pub tiles_own: bool,
    pub shadow: bool,
    pub carried: bool,
}

/// What has to stay as it is for the rows to stand; the floats by their bits. A flame whose peak is what the lamp has at rest differs in
/// `keep` alone, and one that is handed over in who holds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Seen {
    id: i64,
    obj: u32,
    numbers: [u32; 9],
    how: u8,
}

impl Seen {
    fn of(l: &Option<Light>) -> Self {
        let Some(l) = l else { return Self::default() };
        let ([x, y, z], [r, g, b]) = (l.pos, l.colour);
        Self {
            id: l.id,
            obj: l.obj,
            numbers: [x, y, z, r, g, b, l.radius, l.multiplier, l.keep].map(f32::to_bits),
            how: [l.enabled, l.fixed, l.says_ambient, l.tiles_own, l.shadow, l.carried].iter().fold(1, |how, b| how << 1 | u8::from(*b)),
        }
    }
}

/// A light that stands, as it is taken again while only others change.
#[derive(Clone, Copy)]
pub(super) struct Still {
    id: i64,
    turn: u32,
    pos: [f32; 3],
    colour: [f32; 3],
    radius: f32,
    multiplier: f32,
    ambient: bool,
    casts: bool,
    carried: bool,
    blinded: bool,
}

/// What of a frame, beside the lights themselves, the rows hang on.
#[derive(Clone, Copy, Default)]
pub(super) struct Header {
    pub scene: u32,
    blind: u32,
    rev: u32,
    numbers: [f32; 3],
    /// What a script coloured, black as well.
    sun: [Option<[f32; 3]>; 2],
    area: Option<(bool, [[f32; 3]; 2])>,
    /// The light table: rows, those that live, and its marks. Nobody takes its marks, so that a row is marked says nothing new; when does.
    lights: ([i32; 2], [i64; 2]),
    tiles: [i32; 2],
}

impl Header {
    /// Not a number is never the same.
    fn stands(&self, o: &Self) -> bool {
        self.scene == o.scene
            && self.blind == o.blind
            && self.rev == o.rev
            && self.numbers == o.numbers
            && self.lights == o.lights
            && self.tiles == o.tiles
            && self.sun == o.sun
            && self.area == o.area
    }
}

/// Element `i` of a column.
///
/// # Safety
/// The column has more than `i`.
pub(super) unsafe fn at<T: Copy>(column: *const T, i: usize) -> T {
    // SAFETY: as said.
    unsafe { *column.add(i) }
}

fn index(id: u32) -> usize {
    (id & INDEX_MASK) as usize
}

impl Scene {
    /// The scene of object `id`, if it lives.
    ///
    /// # Safety
    /// As [`Rig::walk`], and so for all below.
    unsafe fn scene_of(&self, id: u32) -> Option<u32> {
        // SAFETY: a row of the table is one of its columns'.
        unsafe { ((*self.objects).valid(id) && index(id) < self.object_count).then(|| at(self.obj_scene, index(id))) }
    }

    pub(super) unsafe fn part_lives(&self, part: i32) -> Option<usize> {
        let part = usize::try_from(part).ok().filter(|p| *p < self.part_count)?;
        // SAFETY: as said.
        unsafe { (*self.parts).live_at(part) }.then_some(part)
    }

    unsafe fn light_lives(&self, lit: i32) -> Option<usize> {
        let lit = usize::try_from(lit).ok().filter(|l| *l < self.light_count)?;
        // SAFETY: as said.
        unsafe { (*self.lights).live_at(lit) }.then_some(lit)
    }

    /// The part of row `lit` of the light table: the one that names it back.
    pub(super) unsafe fn part_of(&self, lit: usize) -> Option<usize> {
        // SAFETY: as said; `lit` is a row.
        unsafe { self.part_lives(at(self.lit_part, lit)).filter(|p| at(self.part_lit, *p) == lit as i32) }
    }

    /// The row of the light table that part `part` is the part of.
    pub(super) unsafe fn lit_of(&self, part: usize) -> Option<usize> {
        // SAFETY: as said; `part` is a row.
        unsafe {
            let lit = self.light_lives(at(self.part_lit, part))?;
            (usize::try_from(at(self.lit_part, lit)) == Ok(part) && at(self.lit_obj, lit) == at(self.part_obj, part)).then_some(lit)
        }
    }

    /// Light `id` with what an animation wrote on its part in place of what it has at rest, steadied if that is a flame's pulse.
    unsafe fn posed(&self, mut l: Light, fact: &Fact, flicker: f32) -> Light {
        let Some(part) = l.part else { return l };
        // SAFETY: as said; `part` is a row.
        let anim = unsafe {
            let anim = at(self.part_lit_anim, part);
            if anim & LIT_ANIM_COLOR != 0 {
                l.colour = at(self.part_lit_colour, part);
            }
            if anim & LIT_ANIM_RADIUS != 0 {
                l.radius = at(self.part_lit_radius, part);
            }
            if anim & LIT_ANIM_MUL != 0 {
                l.multiplier = at(self.part_lit_mul, part);
            }
            anim
        };
        if flicker <= 0.0 {
            return l;
        }
        let mut keep = 1.0;
        for (bit, value, low, high) in [
            (LIT_ANIM_RADIUS, &mut l.radius, fact.reach_low, fact.reach_high),
            (LIT_ANIM_MUL, &mut l.multiplier, fact.strength_low, fact.strength_high),
        ] {
            if anim & bit != 0 && high > 0.0 && *value >= low * (1.0 - SLACK) && *value <= high * (1.0 + SLACK) {
                keep *= low / high;
                *value = high;
            }
        }
        if keep < 1.0 {
            (l.keep, l.phase) = (keep, flicker_phase_from_id(l.id));
        }
        l
    }

    /// The light of row `lit` of the light table.
    unsafe fn of_table(&self, lit: usize, fact: &Fact, flicker: f32) -> Option<Light> {
        // SAFETY: as said.
        unsafe {
            let lit = self.light_lives(lit as i32)?;
            let obj = at(self.lit_obj, lit);
            let tiles_own = at(self.lit_tile, lit) != 0;
            let l = Light {
                id: self.part_count as i64 + 1 + lit as i64,
                turn: (*self.lights).gen_word(lit),
                pos: at(self.lit_pos, lit),
                colour: at(self.lit_colour, lit),
                radius: at(self.lit_range, lit),
                multiplier: at(self.lit_multiplier, lit),
                keep: 1.0,
                phase: 0.0,
                obj,
                part: self.part_of(lit),
                enabled: !(*self.objects).valid(obj) || at(self.obj_visible, index(obj)) != 0,
                fixed: fact.flags & facts::STATIC != 0,
                tile: true,
                says_ambient: at(self.lit_ambient_only, lit) != 0,
                tiles_own,
                shadow: at(self.lit_shadow, lit) != 0,
                carried: fact.flags & facts::CARRIED != 0,
            };
            Some(self.posed(l, fact, flicker))
        }
    }
}

/// Of a light that is filed, what [`Rig::of_part`] finds.
enum Filed {
    Gone,
    /// The light table has it.
    Twice,
    Light(Light),
}

impl Rig {
    /// The `k`th light that is filed.
    unsafe fn of_part(&self, k: usize, fact: &Fact, flicker: f32) -> Filed {
        let Some(rest) = self.rest.get(k) else { return Filed::Gone };
        // SAFETY: as [`Rig::walk`].
        unsafe {
            let Some(part) = self.of.part_lives(self.part[k]) else { return Filed::Gone };
            if fact.flags & facts::KNOWN == 0 || (*self.of.parts).gen_word(part) != self.whose[k] {
                return Filed::Gone;
            }
            if self.of.lit_of(part).is_some() {
                return Filed::Twice;
            }
            let (obj, world) = (at(self.of.part_obj, part), at(self.of.part_world, part));
            let l = Light {
                id: part as i64 + 1,
                turn: self.whose[k],
                pos: [world[12], world[13], world[14]],
                colour: rest.colour,
                radius: rest.radius,
                multiplier: rest.multiplier,
                keep: 1.0,
                phase: 0.0,
                obj,
                part: Some(part),
                enabled: index(obj) < self.of.object_count && at(self.of.obj_visible, index(obj)) != 0,
                fixed: fact.flags & facts::STATIC != 0,
                tile: false,
                says_ambient: rest.ambient != 0,
                tiles_own: false,
                shadow: rest.shadow != 0,
                carried: fact.flags & facts::CARRIED != 0,
            };
            Filed::Light(self.of.posed(l, fact, flicker))
        }
    }

    /// The rows for a frame, as [the module](super) says. What a flag in [`Did::flags`] does not name keeps the value it had.
    ///
    /// # Safety
    /// The tables live and their columns have a row for all there can be, and nobody writes to them during the call.
    pub unsafe fn walk(&mut self, p: &Pass) -> Did {
        // SAFETY: as said.
        unsafe {
            let had = core::mem::take(&mut self.asked);
            if !had {
                self.audit();
            }
            let fits = had || self.fits(p);
            if p.flags & flags::WHOLE != 0 {
                return self.whole(p);
            }
            if had || !fits || p.flags & flags::WANTS != 0 {
                self.asked = true;
                return Did::of(how::ASKS);
            }
            self.look(p);
            let same = self.now.iter().zip(&self.was).all(|(now, was)| Seen::of(now) == *was);
            if same && !self.dark_flame && self.head.ghosts == 0 && self.flicker(p) {
                self.head.reused += 1;
                return Did::of(how::KEPT);
            }
            self.partly(p)
        }
    }

    fn header(&self, p: &Pass) -> Header {
        let has = |f| p.flags & f != 0;
        // SAFETY: the tables live.
        let (lights, tiles) = unsafe { ((*self.of.lights).head, (*self.of.tiles).head) };
        Header {
            scene: p.scene,
            blind: p.blind,
            rev: self.head.rev,
            numbers: [p.radius_mult, p.flicker, p.overbright],
            sun: [has(flags::SUN_AMBIENT).then_some(p.sun_ambient), has(flags::SUN_DIFFUSE).then_some(p.sun_diffuse)],
            area: has(flags::HAVE_AREA).then_some((has(flags::NIGHT), [p.diffuse, p.ambient])),
            lights: ([lights.high, lights.live], [lights.mark, lights.re_mark]),
            tiles: [tiles.high, tiles.live],
        }
    }

    /// Whether the lights that stand do, and nobody else came. Who of them does not is demoted.
    unsafe fn fits(&mut self, p: &Pass) -> bool {
        self.since += 1;
        if !self.stands || self.since >= RESYNC || !self.knows || p.flags & flags::BAKE_MOVED != 0 || !self.header.stands(&self.header(p)) {
            return false;
        }
        // SAFETY: as [`Rig::walk`].
        unsafe {
            if self.elsewhere.iter().any(|o| self.of.scene_of(*o) == Some(p.scene)) {
                return false;
            }
            let (parts, objects) = (&*self.of.parts, &*self.of.objects);
            if self.marks == (parts.head.mark, objects.head.mark, (*self.of.scenes).head.mark) {
                return true;
            }
            let mut stand = true;
            for r in &self.still_refs {
                let o = index(r.obj);
                // a scene that an object leaves is marked, and the object need not be
                let stands = self.of.scene_of(r.obj) == Some(p.scene)
                    && objects.marked_at(o) <= self.marks.1
                    && at(self.of.obj_flags, o) & STANDS != 0
                    && (r.part < 0
                        || self.of.part_lives(r.part).is_some_and(|p| parts.marked_at(p) <= self.marks.0 && at(self.of.part_lit_anim, p) == 0));
                if !stands {
                    stand = false;
                    if objects.valid(r.obj) {
                        self.demoted.add(r.obj);
                    }
                }
            }
            for h in &self.holders {
                if !(objects.valid(h.who) && objects.marked_at(index(h.who)) <= self.marks.1) {
                    stand = false;
                    if objects.valid(h.of) {
                        self.demoted.add(h.of);
                    }
                }
            }
            stand
        }
    }

    /// Looks at each light that may have changed.
    unsafe fn look(&mut self, p: &Pass) {
        self.now.clear();
        for k in 0..self.was.len() {
            let (r, fact) = (self.looked_at[k], self.facts[k]);
            let Ok(i) = usize::try_from(r.index) else {
                self.now.push(None);
                continue;
            };
            // SAFETY: as [`Rig::walk`].
            let l = unsafe {
                let l = if r.tile != 0 {
                    self.of.of_table(i, &fact, p.flicker)
                } else if let Filed::Light(l) = self.of_part(i, &fact, p.flicker) {
                    Some(l)
                } else {
                    None
                };
                l.filter(|l| self.of.scene_of(l.obj) == Some(p.scene))
            };
            self.now.push(l);
        }
    }

    /// Lets the flames of the rows that stand flicker. False when one of them has gone dark.
    fn flicker(&mut self, p: &Pass) -> bool {
        if p.flicker <= 0.0 {
            return true;
        }
        for f in &self.flames {
            let colour = flamed(f.colour, p, f.keep, f.phase);
            if colour == [0.0; 3] {
                self.dark_flame = true;
                return false;
            }
            let a = light_adjust(f.radius, f.multiplier, p.radius_mult, p.overbright, colour[0], colour[1], colour[2]);
            self.rows.colour[f.row] = [a.r, a.g, a.b];
            self.rows.pos_range[f.row][3] = a.adj_radius;
            if let Some(c) = f.caster {
                self.casters.colour[c] = [a.r, a.g, a.b];
                self.casters.reach[c] = a.adj_radius;
            }
        }
        true
    }

    fn begin(&mut self, p: &Pass) {
        self.fades.flickered(&self.rows, self.flames.iter().map(|f| f.row));
        self.flames.clear();
        self.candidates.clear();
        self.dark_flame = false;
        self.bound = None;
        let h = &mut *self.head;
        (h.count, h.live, h.casters, h.scene, h.in_place) = (0, 0, 0, p.scene, 0);
    }

    /// Those that stand as they were, and the others anew.
    fn partly(&mut self, p: &Pass) -> Did {
        let replay = self.head.in_place != 0 && p.flags & flags::SYNCED != 0;
        let mut did = Did::of(if replay { how::REPLAYED } else { how::PARTIAL });
        self.begin(p);
        if replay {
            let (rows, casters) = self.still_rows;
            self.rows.slot[..rows].fill(-1);
            (self.head.count, self.head.live, self.head.casters) = (rows as i32, rows as i32, casters as i32);
        } else {
            for k in 0..self.still.len() {
                self.again(k, p, &mut did);
            }
            self.still_rows = (self.head.count as usize, self.head.casters as usize);
        }
        self.head.in_place = 1;
        did.still = self.candidates.len() as i32;
        let mut counts = Counts::default();
        for k in 0..self.now.len() {
            if let Some(l) = self.now[k] {
                self.admit(&l, p, false, &mut counts, &mut did);
            }
            self.was[k] = Seen::of(&self.now[k]);
        }
        self.head.counts = self.still_counts.and(&counts);
        self.close(p, did)
    }

    /// Every light there is.
    unsafe fn whole(&mut self, p: &Pass) -> Did {
        let mut did = Did::of(how::WHOLE);
        let knows = self.knows && self.header.scene == p.scene;
        // SAFETY: as [`Rig::walk`].
        self.demoted.keep(|id| knows && unsafe { (*self.of.objects).valid(id) });
        self.begin(p);
        self.still_refs.clear();
        self.holders.clear();
        self.still.clear();
        self.was.clear();
        self.elsewhere.clear();
        let (mut still, mut others) = (Counts::default(), Counts::default());
        // SAFETY: as [`Rig::walk`].
        unsafe {
            let high = usize::try_from((*self.of.lights).head.high).unwrap_or(0).min(ROWS);
            for lit in 1..high {
                let Some(l) = self.of.of_table(lit, &self.facts[lit], p.flicker) else { continue };
                let Some(scene) = self.of.scene_of(l.obj) else { continue };
                self.sort(&l, scene, Ref { index: lit as i32, tile: 1 }, p, (&mut still, &mut others), &mut did);
            }
            for k in 0..self.rest.len().min(ROWS - high) {
                let l = match self.of_part(k, &self.facts[high + k], p.flicker) {
                    Filed::Gone => continue,
                    Filed::Twice => {
                        still.deduped += 1;
                        continue;
                    }
                    Filed::Light(l) => l,
                };
                let Some(scene) = self.of.scene_of(l.obj) else {
                    still.skipped += 1;
                    continue;
                };
                self.sort(&l, scene, Ref { index: k as i32, tile: 0 }, p, (&mut still, &mut others), &mut did);
            }
            self.marks = ((*self.of.parts).head.mark, (*self.of.objects).head.mark, (*self.of.scenes).head.mark);
        }
        self.head.refs = self.was.len() as i32;
        self.head.counts = still.and(&others);
        self.still_counts = still;
        self.header = self.header(p);
        (self.stands, self.knows, self.since) = (true, true, 0);
        self.close(p, did)
    }

    /// Puts a light that a whole walk found among those that stand, or those that are looked at each frame.
    unsafe fn sort(&mut self, l: &Light, scene: u32, r: Ref, p: &Pass, counts: (&mut Counts, &mut Counts), did: &mut Did) {
        if scene != p.scene {
            if self.elsewhere.last() != Some(&l.obj) {
                self.elsewhere.push(l.obj);
            }
            return;
        }
        let o = index(l.obj);
        // SAFETY: as [`Rig::walk`]; the object and the part live.
        let stands = unsafe {
            l.fixed
                && at(self.of.obj_flags, o) & STANDS != 0
                && l.radius < p.directional
                && l.part.is_none_or(|p| at(self.of.part_lit_anim, p) == 0)
                && !self.demoted.has(l.obj)
        };
        if stands {
            self.still_refs.push(StillRef { obj: l.obj, part: l.part.map_or(-1, |p| p as i32) });
            // SAFETY: as said.
            unsafe { self.held(l.obj) };
            self.admit(l, p, true, counts.0, did);
        } else {
            self.looked_at[self.was.len()] = r;
            self.was.push(Seen::of(&Some(*l)));
            self.admit(l, p, false, counts.1, did);
        }
    }

    /// Writes down who holds object `of`, and who holds that one: C# finds by them that a creature has it, and none of them says so of `of`.
    unsafe fn held(&mut self, of: u32) {
        let mut who = of;
        for _ in 0..HOPS {
            // SAFETY: as [`Rig::walk`]; `who` lives.
            let next = unsafe { at(self.of.obj_attach_to, index(who)) };
            // SAFETY: as said.
            if next == who || unsafe { self.of.scene_of(next) }.is_none() {
                return;
            }
            who = next;
            self.holders.push(Holder { of, who });
        }
    }

    /// Fades out who went, unless the bake has a word in it.
    fn close(&mut self, p: &Pass, mut did: Did) -> Did {
        (did.candidates, did.count) = (self.candidates.as_ptr(), self.candidates.len() as i32);
        if did.how == how::REPLAYED && did.count != 0 {
            // if the bake takes one of them all is walked once more, with the lights as the last frame had them
            did.flags |= did::FADE_LATER;
            self.asked = true;
        } else {
            self.fade(p.fade);
        }
        did
    }

    /// One light into the rows: whether it lights at all, whether it is the area's own, how far it reaches in what colour, and whether the
    /// bake is to hear of it. `stands` keeps it for the frames in which only others change.
    fn admit(&mut self, l: &Light, p: &Pass, stands: bool, counts: &mut Counts, did: &mut Did) {
        counts.walked += 1;
        counts.tile += i32::from(l.tile);
        if !l.enabled {
            (counts.skipped, counts.off) = (counts.skipped + 1, counts.off + 1);
            return;
        }
        // one object's lights alone light then, and the area's own do not; the bake hears of each still
        let blinded = p.blind != 0 && l.obj != p.blind;
        let flame = l.keep < 1.0;
        let colour = if flame { flamed(l.colour, p, l.keep, l.phase) } else { l.colour };
        match light_classify_admit(true, l.radius, l.multiplier, colour[0], colour[1], colour[2], p.directional) {
            LIGHT_ADMIT_DIR => {
                if !blinded {
                    area(l, colour, p, counts, did);
                }
                return;
            }
            LIGHT_ADMIT_REJECT => {
                counts.skipped += 1;
                let lights = |v: f32| v > 0.0 && v.is_finite();
                *(if !lights(l.radius) {
                    &mut counts.no_reach
                } else if !lights(l.multiplier) {
                    &mut counts.no_strength
                } else {
                    &mut counts.black
                }) += 1;
                // SAFETY: a part that lives has a row.
                counts.posed += i32::from(l.part.is_some_and(|p| unsafe { at(self.of.part_lit_anim, p) } != 0));
                self.dark_flame |= flame && l.radius > 0.0 && l.multiplier > 0.0 && l.colour != [0.0; 3];
                return;
            }
            _ => {}
        }
        let ambient = l.says_ambient || l.tiles_own;
        let casts = l.shadow && !ambient;
        let row = self.lit(
            &Still {
                id: l.id,
                turn: l.turn,
                pos: l.pos,
                colour,
                radius: l.radius,
                multiplier: l.multiplier,
                ambient,
                casts,
                carried: casts && l.carried,
                blinded,
            },
            l.fixed,
            stands,
            p,
            did,
        );
        if blinded {
            return;
        }
        counts.admitted += 1;
        if flame && let (Some(row), caster) = row {
            self.flames.push(Flame { row, caster, colour: l.colour, radius: l.radius, multiplier: l.multiplier, keep: l.keep, phase: l.phase });
        }
    }

    /// The `k`th of the lights that stand, once more.
    fn again(&mut self, k: usize, p: &Pass, did: &mut Did) {
        let s = self.still[k];
        self.lit(&s, true, false, p, did);
    }

    /// The rows of a light that lights, if it has any, and what the bake hears of it.
    fn lit(&mut self, s: &Still, fixed: bool, keep: bool, p: &Pass, did: &mut Did) -> (Option<usize>, Option<usize>) {
        if keep {
            self.still.push(*s);
        }
        let [r, g, b] = s.colour;
        let a = light_adjust(s.radius, s.multiplier, p.radius_mult, p.overbright, r, g, b);
        let colour = [a.r, a.g, a.b];
        // a light that takes light away is neither baked nor in need of a shadow
        let takes = light_subtracts(a.r, a.g, a.b);
        let row = if s.blinded { None } else { self.row(s.id, s.pos, a.adj_radius, colour, s.ambient) };
        if row.is_some() {
            self.head.live = self.head.count;
        }
        if !takes && fixed && !s.ambient {
            let row = row.map_or(-1, |r| r as i32);
            self.candidates.push(Candidate { id: s.id | i64::from(s.turn & GEN_MASK) << 32, pos: s.pos, reach: a.adj_radius, colour, row });
        } else if !takes {
            did.plain += 1;
        }
        let caster = if s.blinded || takes || !s.casts { None } else { self.caster(s.id, s.pos, a.adj_radius, colour, s.carried) };
        (row, caster)
    }

    /// A row more, unless there is no room.
    pub(super) fn row(&mut self, id: i64, pos: [f32; 3], reach: f32, colour: [f32; 3], ambient: bool) -> Option<usize> {
        let k = usize::try_from(self.head.count).ok().filter(|k| *k < ROWS);
        let Some(k) = k else {
            self.head.spilled += 1;
            return None;
        };
        let r = &mut self.rows;
        r.pos_range[k] = [pos[0], pos[1], pos[2], reaching(reach)];
        r.colour[k] = colour;
        r.id[k] = id;
        (r.ambient[k], r.fixed[k]) = (ambient.into(), 0);
        (r.slot[k], r.set_index[k]) = (-1, -1);
        self.head.count += 1;
        Some(k)
    }

    fn caster(&mut self, id: i64, pos: [f32; 3], reach: f32, colour: [f32; 3], carried: bool) -> Option<usize> {
        let k = usize::try_from(self.head.casters).ok().filter(|k| *k < ROWS)?;
        let c = &mut self.casters;
        (c.id[k], c.pos[k], c.reach[k], c.colour[k], c.carried[k]) = (id, pos, reaching(reach), colour, carried.into());
        self.head.casters += 1;
        Some(k)
    }
}

fn reaching(reach: f32) -> f32 {
    if !reach.is_finite() || reach < 0.0 { 0.0 } else { reach }
}

/// A flame's colour at the time of the frame.
fn flamed(colour: [f32; 3], p: &Pass, keep: f32, phase: f32) -> [f32; 3] {
    let depth = (1.0 - keep) * p.flicker;
    // not a number stays none, for which the wave has its own answer
    let wave = flicker_wave(p.time, phase, if depth > 1.0 { 1.0 } else { depth });
    colour.map(|c| c * wave)
}

/// The area's own light: what a script last coloured it, else what the area says, else what the light does.
fn area(l: &Light, colour: [f32; 3], p: &Pass, counts: &mut Counts, did: &mut Did) {
    let own = |set, scripted: [f32; 3], area: [f32; 3]| {
        let c = if p.flags & set != 0 {
            scripted
        } else if p.flags & flags::HAVE_AREA == 0 || area == [0.0; 3] {
            colour
        } else {
            area
        };
        c.map(light_area_term_clamp)
    };
    if l.says_ambient {
        did.ambient = own(flags::SUN_AMBIENT, p.sun_ambient, p.ambient);
        did.flags |= did::AMBIENT;
        counts.ambient += 1;
        return;
    }
    let [x, y, z] = l.pos;
    let squared = x * x + y * y + z * z;
    if squared <= 1e-8 {
        return;
    }
    did.diffuse = own(flags::SUN_DIFFUSE, p.sun_diffuse, p.diffuse);
    did.flags |= did::DIFFUSE;
    counts.diffuse += 1;
    let far = sqrt(squared);
    did.to_light = [x / far, y / far, z / far];
    let travel = did.to_light.map(|v| -v);
    if l.radius > p.directional && travel[2] < DOWNWARD {
        did.travel = travel;
        did.flags |= did::SUN;
    }
}
