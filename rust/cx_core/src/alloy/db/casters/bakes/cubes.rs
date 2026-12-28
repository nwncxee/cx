//! The cubes of the lights nearby. A light keeps the cube it has for as long as it is among the nearest, so that what was baked for it
//! is not baked again for another number; one that falls out fades before its cube is given away.
//!
//! What moves near a light is baked into a page of its own, six smaller faces, and the cube holds the rest. A light that moves itself has
//! all in its page.
//!
//! A cube begins some way off its light, or the lamp round a flame would shade it. What moves is no part of a lamp that stands by itself:
//! its page begins closer, but not that of a light that moves or is carried, for whoever carries it is in there. Who reads a page has to
//! know which it was baked with.

use core::cmp::Ordering;

use super::super::Casters;
use super::{Ask, BALLS, CUBES, Cube, FACES, Face, Page, View, asks, far2, maps, sets};
use crate::alloy::db::arena::layout::sqrt;
use crate::alloy::pass::lighting::caster_pass::{
    caster_charge_bake_index, caster_combined_mode_transition, caster_cube_bake_far, caster_cube_key_changed, caster_drain_reserve,
    caster_dyn_page_near, caster_hot_pad, caster_reuse_cube_tail, caster_select_dyn_bakes, caster_static_cap_holds, caster_view_stale,
};
use crate::alloy::pass::lighting::types::{
    CASTER_ALL_FACES, CASTER_DYN_BAKE_CAP, CASTER_DYN_FULL_NEAR, CASTER_DYN_HOLD_MAX, CASTER_NEVER_MOVED, CASTER_ROAM_EPSILON,
    CASTER_WHY_CUBE, CasterDynBakeInput, DYN_ACT_HOLD_BUDGET, DYN_ACT_HOLD_CADENCE, DYN_ACT_SKIP_CLEAN,
};
use crate::alloy::tails::core_math::{shadow_cube_face_basis, shadow_point_face_vp, shadow_sphere_in_frustum};
use crate::alloy::tails::types::MoverSpherePod as Sphere;

/// How much further than it reaches a light may be and still count as seen.
const SEEN_SLACK: f32 = 1.25;

/// What the cubes' pass came to, for who counts.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CubesDid {
    pub baked: i32,
    pub held: i32,
    /// Pages of what moves.
    pub moving: i32,
}

/// Whom a cube is of in this frame.
#[derive(Clone, Copy, PartialEq)]
enum Of {
    None,
    /// The light it had, which went and fades.
    Gone,
    Rank(usize),
}

/// The lights that get a cube, the nearest first.
struct Ranks {
    light: [usize; CUBES],
    d2: [f32; CUBES],
    n: usize,
}

/// A cube whose page may be baked.
#[derive(Clone, Copy, Default)]
struct Wish {
    ask: CasterDynBakeInput,
    now: i32,
    at: [f32; 3],
    far: f32,
    near: f32,
    roams: bool,
}

/// What the lights of one frame share.
struct Round {
    invalidate: bool,
    clean: bool,
    split: bool,
    pages: usize,
    /// Cubes nobody sees that are baked all the same, so that a turn of the camera does not find all of them empty.
    warm: i32,
    done: i32,
    whole: bool,
    wishes: [Wish; CUBES],
    wished: usize,
    did: CubesDid,
}

/// A light as it is now.
struct Light {
    rank: usize,
    slot: usize,
    at: [f32; 3],
    far: f32,
    id: isize,
    carried: bool,
    unseen: bool,
}

/// A box round movers. While it is round one alone, `r` is that one's radius, else below 0.
#[derive(Clone, Copy, Default)]
struct Around {
    lo: [f32; 3],
    hi: [f32; 3],
    r: f32,
}

impl Ranks {
    fn of(at: &[[f32; 3]], focus: [f32; 3], most: usize, reach: f32) -> Self {
        let mut s = Self { light: [0; CUBES], d2: [0.0; CUBES], n: 0 };
        let n = at.len().min(most);
        let most2 = if reach > 0.0 { reach * reach } else { f32::INFINITY };
        for (i, at) in at.iter().enumerate() {
            let d = far2(*at, focus);
            if d > most2 || (s.n == n && (n == 0 || d >= s.d2[n - 1])) {
                continue;
            }
            let mut k = if s.n < n { s.n } else { n - 1 };
            while k > 0 && s.d2[k - 1] > d {
                (s.light[k], s.d2[k]) = (s.light[k - 1], s.d2[k - 1]);
                k -= 1;
            }
            (s.light[k], s.d2[k]) = (i, d);
            s.n = (s.n + 1).min(n);
        }
        s
    }
}

/// Does the ball `[x, y, z, r]` reach the light's? `None` when one of the numbers is none.
#[inline(always)]
fn reaches([x, y, z, r]: [f32; 4], at: [f32; 3], far: f32) -> Option<bool> {
    let (dx, dy, dz, most) = (x - at[0], y - at[1], z - at[2], far + r);
    match (dx * dx + dy * dy + dz * dz).partial_cmp(&(most * most)) {
        None => None,
        Some(o) => Some(o != Ordering::Greater),
    }
}

/// Puts a ball among at most [`BALLS`] boxes: into one of its own while there is room, else into the one that grows least by it.
fn put(boxes: &mut [Around; BALLS], n: usize, s: &Sphere) -> usize {
    let (c, r) = ([s.cx, s.cy, s.cz], s.radius);
    let (lo, hi) = (c.map(|v| v - r), c.map(|v| v + r));
    if n < BALLS {
        boxes[n] = Around { lo, hi, r };
        return n + 1;
    }
    let len2 = |v: [f32; 3]| v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    let wide = |b: &Around| -> [f32; 3] { core::array::from_fn(|k| b.hi[k] - b.lo[k]) };
    let with = |b: &Around| Around {
        lo: core::array::from_fn(|k| b.lo[k].min(lo[k])),
        hi: core::array::from_fn(|k| b.hi[k].max(hi[k])),
        r: -1.0,
    };
    let (mut at, mut best) = (0, f32::MAX);
    for (i, b) in boxes.iter().enumerate() {
        let d = len2(wide(&with(b))) - len2(wide(b));
        if d < best {
            (best, at) = (d, i);
        }
    }
    boxes[at] = with(&boxes[at]);
    n
}

impl Casters {
    /// The lights of the frame by their nearness to the focus. A light is read only when all six of its faces are good.
    pub fn bake_cubes(&mut self, a: &Ask) -> CubesDid {
        let cubes = usize::try_from(a.cubes).unwrap_or(0).min(CUBES);
        let n = usize::try_from(a.lights).unwrap_or(0);
        if n == 0 {
            return CubesDid::default();
        }
        // SAFETY: the caller's lights are as many as it says.
        let (at, reach, id, carried) = unsafe {
            (
                core::slice::from_raw_parts(a.light_at, n),
                core::slice::from_raw_parts(a.light_reach, n),
                core::slice::from_raw_parts(a.light_id, n),
                core::slice::from_raw_parts(a.light_carried, n),
            )
        };
        self.bakes.refused = false;
        let mut ranks = Ranks::of(at, a.focus, cubes, a.cube_reach);
        let spare = caster_drain_reserve(a.fade, a.fade_cubes, cubes as i32) as usize;
        ranks.n = ranks.n.min(cubes - spare);
        let of = self.seat_lights(a, &ranks, id, cubes);

        let b = &mut self.bakes;
        let span = (0..cubes).rev().find(|j| matches!(of[*j], Of::Rank(_)) || b.cube[*j].baked != 0).map_or(0, |j| j + 1);
        b.shown.cubes_ran = 1;
        if span > 0 && !b.reserve(a, span) {
            (b.shown.cubes, b.shown.cubes_whole) = (0, 0);
            self.head.invalidate = 1;
            return CubesDid::default();
        }
        for j in 0..cubes {
            // One of no reach is lit: a cube nobody has needs no more.
            (b.lit.cube[j][3], b.lit.cube_id[j], b.lit.cube_page[j]) = (0.0, 0, 0.0);
            if of[j] == Of::Gone && b.cube[j].baked != 0 {
                b.publish(j, b.cube[j].id);
            }
        }

        let mut invalidate = a.has(asks::INVALIDATE);
        if a.near != b.shown.near {
            (b.shown.near, invalidate) = (a.near, true);
        }
        b.shown.balls = b.shown.balls.wrapping_add(1);
        let clean = !invalidate
            && !a.has(asks::SEEN_ANEW)
            && self.steady(a)
            && self.head.events == 0
            && self.unchanged()
            && self.follows(|b| &b.cubes, a.frame);
        let pages = usize::try_from(a.pages).unwrap_or(0).min(CUBES);
        let mut round = Round {
            invalidate,
            clean,
            split: a.has(asks::SPLIT) && pages > 0,
            pages,
            warm: 1,
            done: 0,
            whole: true,
            wishes: [Wish::default(); CUBES],
            wished: 0,
            did: CubesDid::default(),
        };
        let mut seat_of = [CUBES; CUBES];
        for (j, of) in of[..cubes].iter().enumerate() {
            if let Of::Rank(rank) = *of {
                seat_of[rank] = j;
            }
        }
        // By rank, for a bake that fails ends the round: the light beside the player is not to pay for one far off.
        for rank in 0..ranks.n {
            let (slot, i) = (seat_of[rank], ranks.light[rank]);
            if slot == CUBES {
                continue;
            }
            let (at, far) = (at[i], reach[i]);
            let unseen = a.has(asks::CAMERA)
                && !shadow_sphere_in_frustum(
                    at, far * SEEN_SLACK, a.eye, a.look_at, a.fovy, a.aspect, a.eye_near, a.eye_far,
                );
            if !self.bake_light(a, &mut round, &Light { rank, slot, at, far, id: id[i], carried: carried[i] != 0, unseen }) {
                round.whole = false;
                break;
            }
        }
        self.bake_pages(a, &mut round);

        let b = &mut self.bakes;
        b.shown.cubes_whole = round.whole.into();
        let step = if a.fade > 0 { 1.0 / a.fade as f32 } else { 1.0 };
        for j in 0..cubes {
            let mut near = 1.0;
            if let (Of::Rank(rank), true) = (of[j], b.lit.cube_id[j] != 0) {
                b.cube[j].fade = (b.cube[j].fade + step).min(1.0);
                if a.cube_reach > 0.0 {
                    let from = a.cube_reach * 0.75;
                    let t = ((sqrt(ranks.d2[rank]) - from) / (a.cube_reach - from)).clamp(0.0, 1.0);
                    near = 1.0 - t * t * (3.0 - 2.0 * t);
                }
            }
            b.lit.cube_fade[j] = b.cube[j].fade * near;
        }
        b.shown.cubes = if round.done > 0 { span as i32 } else { 0 };
        if round.done > 0 {
            b.shown.cubes_at = a.frame;
        }
        b.shown.tally.lights += i64::from(round.done);
        round.did
    }

    /// Whom each cube is of. One whose light went fades while no newcomer needs it, and is then free.
    fn seat_lights(&mut self, a: &Ask, ranks: &Ranks, id: &[isize], cubes: usize) -> [Of; CUBES] {
        let b = &mut self.bakes;
        let (mut of, mut seated) = ([Of::None; CUBES], [false; CUBES]);
        for rank in 0..ranks.n {
            let id = id[ranks.light[rank]];
            if id == 0 {
                continue;
            }
            if let Some(j) = (0..cubes).find(|j| b.cube[*j].id == id && of[*j] == Of::None) {
                (of[j], seated[rank]) = (Of::Rank(rank), true);
            }
        }
        for (of, c) in of[..cubes].iter_mut().zip(&*b.cube) {
            if *of == Of::None && c.fade > 0.0 && c.id != 0 && c.baked != 0 {
                *of = Of::Gone;
            }
        }
        let mut j = 0;
        for rank in (0..ranks.n).filter(|r| !seated[*r]) {
            while j < cubes && of[j] != Of::None {
                j += 1;
            }
            if j < cubes {
                of[j] = Of::Rank(rank);
                continue;
            }
            // None is free: the dimmest of those that fade.
            let mut dimmest: Option<usize> = None;
            for k in 0..cubes {
                if of[k] == Of::Gone && dimmest.is_none_or(|d| b.cube[k].fade < b.cube[d].fade) {
                    dimmest = Some(k);
                }
            }
            let Some(k) = dimmest else { break };
            b.free_cube(k);
            of[k] = Of::Rank(rank);
        }
        for (j, of) in of[..cubes].iter().enumerate() {
            match of {
                Of::Rank(_) => continue,
                Of::Gone => {
                    b.cube[j].fade -= if a.fade > 0 { 1.0 / a.fade as f32 } else { 1.0 };
                    if b.cube[j].fade > 0.0 {
                        continue;
                    }
                }
                Of::None => {}
            }
            b.free_cube(j);
        }
        of
    }

    /// One light's cube. False when it could not be baked: those further away are not looked at.
    #[inline(always)]
    fn bake_light(&mut self, a: &Ask, p: &mut Round, l: &Light) -> bool {
        let &Light { rank, slot, at, far, id, carried, unseen } = l;
        let b = &mut self.bakes;
        // Written `!(far > near)` so that a reach that is no number has no cube either.
        #[allow(clippy::neg_cmp_op_on_partial_ord)]
        if !(far > a.near) {
            (b.cube[slot].baked, b.cube[slot].baked_at) = (0, -1);
            return true;
        }
        let was = b.cube[slot];
        let is_baked = was.baked != 0;
        let mut rekeyed = caster_cube_key_changed(is_baked, was.id as usize, was.at, was.far, id as usize, at, far);
        let bake_far = caster_cube_bake_far(is_baked, was.id as usize, was.far, id as usize, far);
        let mut off = false;
        if unseen {
            if is_baked || p.warm <= 0 {
                off = true;
                b.shown.tally.unseen += 1;
            } else {
                p.warm -= 1;
            }
        }

        let c = &mut b.cube[slot];
        if c.id != id {
            (c.moved_at, c.moved_before) = (CASTER_NEVER_MOVED, CASTER_NEVER_MOVED);
        }
        if far2(c.was_at, at) > CASTER_ROAM_EPSILON * CASTER_ROAM_EPSILON || c.id != id {
            c.was_at = at;
            if c.id == id {
                (c.moved_before, c.moved_at) = (c.moved_at, a.frame);
            }
        }
        // It moved in this moment and in the one before. Whether it is seen counts and not whether it is baked: it never is.
        let ranked = (rank as i64) < i64::from(a.ranks);
        let mut roams = p.split
            && !unseen
            && ranked
            && a.frame.wrapping_sub(c.moved_at) <= a.hold
            && c.moved_at.wrapping_sub(c.moved_before) <= a.hold.max(1);
        // What is in its cube is what was near when that was baked, and what is in the page of one that moves is near it now.
        let stands = if rekeyed { (at, bake_far) } else { (was.at, was.far) };
        let (mut from, mut reach) = if roams { (at, far) } else { stands };

        let (mut moving, mut n, mut boxes) = (roams, 0, [Around::default(); BALLS]);
        if p.split && !off && ranked {
            let spheres = usize::try_from(self.head.moving_spheres).unwrap_or(0).min(self.slots);
            for s in &self.clusters.moving[..spheres] {
                // One of no numbers counts as near.
                if reaches([s.cx, s.cy, s.cz, s.radius], from, reach) != Some(false) {
                    moving = true;
                    n = put(&mut boxes, n, s);
                }
            }
        }
        b.balls(slot, &boxes[..if roams { 0 } else { n }], from, reach, a.moving_size);

        let mut page = was.page;
        if page >= 0 && (off || !p.split || !moving) {
            b.free_page(page);
            page = -1;
        } else if !off && p.split && moving && page < 0 {
            if let Some(k) = b.page[..p.pages].iter().position(|p| p.cube < 0) {
                b.page[k] = Page { cube: slot as i32, faces: CASTER_ALL_FACES, held: 0, baked: 0, ..b.page[k] };
                page = k as i32;
            }
        }
        b.cube[slot].page = page;
        // No page is left: it is baked where it stands, as one that does not move.
        if roams && page < 0 {
            (roams, (from, reach)) = (false, stands);
        }
        let mode = caster_combined_mode_transition(p.split, moving, page, off, was.combined != 0);
        let combined = mode.combined != 0;
        if mode.force_rekey != 0 {
            rekeyed = true;
            b.cube[slot].combined = mode.combined;
        }

        // Did somebody it has to know of come, go or, when it holds them, move?
        let events = if combined { self.within(self.head.movers) } else { self.still_events(a) };
        let list = if combined { &self.movers[..events] } else { &self.events[..events] };
        let mut outside = !combined && !self.stirred;
        let mut look = |s: [f32; 4]| {
            let near = reaches(s, from, reach);
            outside &= near == Some(false);
            near == Some(true)
        };
        // One that was of the moving ones alone was in no other's cube, but it was in the page.
        let ghosts = self.within(self.head.ghosts).min(super::super::GHOSTS);
        let mut gone = self.ghosts[..ghosts].iter().zip(&self.ghost_moved[..ghosts]).zip(&self.ghost_slight[..ghosts]);
        let event = combined && self.stirred
            || list.iter().any(|i| look(self.rows[*i as usize].sphere))
            || gone.any(|((g, moved), slight)| {
                (combined || *slight == 0) && look([g.cx, g.cy, g.cz, g.radius]) && (combined || *moved == 0)
            });

        let b = &mut self.bakes;
        b.heard |= 1 << slot;
        let tail = caster_reuse_cube_tail(
            p.clean,
            combined,
            rekeyed,
            was.event != 0,
            event,
            was.held != 0 || off || roams || was.roams != 0,
            is_baked && was.at == at && was.far == bake_far,
            was.baked_at,
            a.frame,
        );
        b.shown.tally.cube_tails += i64::from(tail);
        let stale = caster_view_stale(p.invalidate, rekeyed, was.event != 0 && !tail, event);
        b.cube[slot].event = event.into();
        if off {
            if stale {
                (b.cube[slot].baked, b.cube[slot].baked_at) = (0, -1);
            }
            if b.cube[slot].baked != 0 {
                b.publish(slot, id);
            }
            p.done += 1;
            return true;
        }

        if roams {
            b.shown.tally.roamed += 1;
            let whole = was.roams != 0 && !p.invalidate || (0..FACES).all(|f| b.clear(a, maps::CUBES, slot as i32 * FACES + f));
            (b.cube[slot].baked, b.cube[slot].baked_at) = (0, -1);
            if !whole {
                return false;
            }
            b.cube[slot].roams = 1;
            (b.lit.cube[slot], b.lit.cube_id[slot]) = ([at[0], at[1], at[2], far], id);
        } else if !stale {
            b.cube[slot].roams = 0;
            b.shown.tally.stood += 1;
            b.publish(slot, id);
        } else if caster_static_cap_holds(a.most_cubes, p.did.baked, is_baked, rekeyed, p.invalidate, was.held) {
            let c = &mut b.cube[slot];
            (c.roams, c.event, c.held) = (0, 1, c.held + 1);
            b.shown.tally.held += 1;
            p.did.held += 1;
            b.publish(slot, id);
        } else {
            let t = &mut b.shown.tally;
            t.baked += 1;
            t.why[caster_charge_bake_index(CASTER_WHY_CUBE, p.invalidate, rekeyed)] += 1;
            p.did.baked += 1;
            let set = if combined { sets::ALL } else { sets::STILL };
            let cube = Face { map: maps::CUBES, size: a.cube_size, cube: slot as i32, at, near: a.near, far: bake_far, set, receiver: false };
            let whole = (0..FACES).all(|f| b.face(a, &cube, f));
            let c = &mut b.cube[slot];
            // One that lacks a face is none: all six are baked again.
            (c.roams, c.held, c.baked, c.baked_at) = (0, 0, whole.into(), if whole && !combined { a.frame } else { -1 });
            if !whole {
                return false;
            }
            (c.id, c.at, c.far) = (id, at, bake_far);
            b.publish(slot, id);
        }
        p.done += 1;

        if page >= 0 {
            // From where the cube is read.
            let c = &b.cube[slot];
            let (dat, dfar) = if roams { (at, far) } else { (c.at, c.far) };
            let same = outside && dat == from && dfar == reach;
            let now = if a.has(asks::EVENTS) && !roams {
                self.faces(dat, dfar, if same { events as i32 } else { 0 }, !same)
            } else {
                CASTER_ALL_FACES
            };
            let b = &mut self.bakes;
            let row = b.page[page as usize];
            let near = caster_dyn_page_near(a.near, roams || carried);
            // A face with another near plane than its neighbour is read wrong.
            let forced = p.invalidate || rekeyed || roams || a.has(asks::SEEN_ANEW) || near != row.near;
            let mask = if forced || row.baked == 0 { CASTER_ALL_FACES } else { now | row.faces };
            p.wishes[p.wished] = Wish {
                ask: CasterDynBakeInput {
                    rank: rank as i32, slot: slot as i32, page, bake_mask: mask, forced: forced.into(), valid: row.baked, _pad0: 0, _pad1: 0,
                },
                now, at: dat, far: dfar, near, roams,
            };
            p.wished += 1;
        }
        true
    }

    /// The cubes that were not looked at in this frame, for their light is out, fades or came behind one that failed, hear of it here:
    /// their light may come back to them.
    pub(super) fn tell_cubes(&mut self, a: &Ask) {
        let heard = core::mem::take(&mut self.bakes.heard);
        for j in (0..CUBES).filter(|j| heard >> j & 1 == 0) {
            let c = self.bakes.cube[j];
            if let Some(p) = usize::try_from(c.page).ok().and_then(|p| self.bakes.page.get_mut(p)) {
                p.baked = 0;
            }
            if c.baked == 0 || c.event != 0 {
                continue;
            }
            let list = if c.combined != 0 { &self.movers[..self.within(self.head.movers)] } else { &self.events[..self.still_events(a)] };
            let ghosts = self.within(self.head.ghosts).min(super::super::GHOSTS);
            let near = |s| reaches(s, c.at, c.far) == Some(true);
            let event = c.combined != 0 && self.stirred
                || list.iter().any(|i| near(self.rows[*i as usize].sphere))
                || self.ghosts[..ghosts].iter().zip(&self.ghost_moved[..ghosts]).any(|(g, moved)| {
                    (c.combined != 0 || *moved == 0) && near([g.cx, g.cy, g.cz, g.radius])
                });
            self.bakes.cube[j].event = event.into();
        }
    }

    /// The pages of what moves, those that waited longest first: the near ones at once, and of the others so many a frame.
    fn bake_pages(&mut self, a: &Ask, p: &mut Round) {
        let b = &mut self.bakes;
        let n = p.wished;
        let (mut asked, mut held, mut act) = ([CasterDynBakeInput::default(); CUBES], [0; CUBES], [0; CUBES]);
        for (to, w) in asked.iter_mut().zip(&p.wishes[..n]) {
            *to = w.ask;
        }
        for (to, row) in held.iter_mut().zip(&*b.page) {
            *to = row.held;
        }
        caster_select_dyn_bakes(
            &asked[..n], &held, a.full, a.frame, CASTER_DYN_BAKE_CAP, CASTER_DYN_FULL_NEAR, CASTER_DYN_HOLD_MAX, &mut act[..n],
        );
        let mut refused = false;
        for (w, act) in p.wishes[..n].iter().zip(act) {
            let (page, slot, mask) = (w.ask.page as usize, w.ask.slot as usize, w.ask.bake_mask);
            match act {
                DYN_ACT_SKIP_CLEAN => (b.page[page].faces, b.page[page].held) = (w.now, 0),
                DYN_ACT_HOLD_CADENCE | DYN_ACT_HOLD_BUDGET => {
                    b.page[page].faces = mask;
                    b.shown.tally.pages_held += 1;
                    if act == DYN_ACT_HOLD_BUDGET {
                        b.page[page].held = b.page[page].held.saturating_add(1);
                    }
                }
                // One before it had no room for a face, and so it has none for this one: what it is to have it gets in the next frame.
                _ if refused => {
                    b.page[page].faces = mask;
                    continue;
                }
                _ => {
                    let mut whole = true;
                    let set = if w.roams { sets::ALL } else { sets::MOVING };
                    let cube = Face {
                        map: maps::CUBES_MOVING, size: a.moving_size, cube: w.ask.page, at: w.at, near: w.near, far: w.far, set, receiver: true,
                    };
                    for f in (0..FACES).filter(|f| mask >> f & 1 != 0) {
                        b.shown.tally.faces += 1;
                        whole = b.face(a, &cube, f);
                        if !whole {
                            break;
                        }
                    }
                    let row = &mut b.page[page];
                    row.faces = if whole { w.now } else { mask };
                    if !whole {
                        // One that lacks a face is none, as a cube is.
                        row.baked = 0;
                        (p.whole, refused) = (false, true);
                        continue;
                    }
                    (row.baked, row.held, row.near) = (1, 0, w.near);
                    b.shown.tally.pages += i64::from(mask != 0);
                    p.did.moving += i32::from(mask != 0);
                }
            }
            (b.lit.cube_page[slot], b.lit.cube_near[slot]) = ((page + 1) as f32, b.page[page].near);
        }
    }
}

impl super::Bakes {
    /// Light `id` is read from cube `j` as it was when that was baked: the depths in it are of then.
    fn publish(&mut self, j: usize, id: isize) {
        let Cube { at: [x, y, z], far, .. } = self.cube[j];
        (self.lit.cube[j], self.lit.cube_id[j]) = ([x, y, z, far], id);
    }

    /// Face `f` of a cube.
    pub(super) fn face(&mut self, a: &Ask, c: &Face, f: i32) -> bool {
        let vp = shadow_point_face_vp(c.at, f, c.near, c.far);
        let view = View {
            map: c.map, size: c.size, layer: c.cube * FACES + f, vp: &vp, dir: shadow_cube_face_basis(f).0, focus: c.at, reach: c.far,
            margin: 0.0, point: true, set: c.set, receiver: c.receiver, detail: c.map != maps::LIGHTMAP,
        };
        self.bake(a, view)
    }

    /// The balls round what moves near a light, each with the room a shadow's soft edge takes. Of no boxes the first is all the light
    /// reaches.
    fn balls(&mut self, slot: usize, boxes: &[Around], at: [f32; 3], far: f32, size: i32) {
        let t = &mut self.shown.tally;
        let to = &mut self.lit.balls[slot * BALLS..][..BALLS];
        if boxes.is_empty() {
            t.hot_roams += 1;
            to.fill([at[0], at[1], at[2], -1.0]);
            to[0][3] = far;
            return;
        }
        t.hot_cubes += 1;
        t.hot_balls += boxes.len() as i64;
        for (to, b) in to.iter_mut().zip(boxes) {
            let h: [f32; 3] = core::array::from_fn(|k| (b.hi[k] - b.lo[k]) * 0.5);
            let [x, y, z]: [f32; 3] = core::array::from_fn(|k| b.lo[k] + h[k]);
            let r = if b.r >= 0.0 { b.r } else { sqrt(h[0] * h[0] + h[1] * h[1] + h[2] * h[2]) };
            let d2 = far2([x, y, z], at);
            let r = r + caster_hot_pad(sqrt(d2), size);
            *to = [x, y, z, r];
            t.hot_within += i64::from(d2 <= 2.0 * r * r);
        }
        for to in &mut to[boxes.len()..] {
            to[3] = -1.0;
        }
    }
}
