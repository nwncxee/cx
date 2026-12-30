//! A frame of the emitters: who is stepped, how each kind ages what it has and bears what is new.

use super::vec3::{V3, ZERO, across, add, arc, cross, div, len, len2, mul, neg, norm, rotate, sub};
use super::{Answer, Ask, At, Blast, Cast, Frame, Kept, Maths, Particle, Sim, Slot, Tell, Wake, flag, halt, mode, whole};
use crate::alloy::core::world_impulses::WorldImpulsesCore;
use crate::alloy::scene::emitter_sim::{emit_basis_from_quat, emit_blur_lerp, emit_land_p2p, emit_land_standard, emit_rnd, emit_rng_mix, emit_roll_step, emit_room, emit_should_defer_explosion_burst};
use crate::alloy::scene::types::{EMIT_MOVE_STANDARD, QuatWxyz, Vec3F};
use crate::alloy::db::mesh_bvh::f32_bits_to_ord;
use crate::alloy::sims::emitter_pool::{DrawKey, sort_draw_keys};

/// Below this a range is none: the engine divides into hundredths.
pub(super) const EPSILON: f32 = 0.01;
/// A hundredth, in which angles and ways are drawn.
pub(super) const CENTI: f32 = 0.01;

/// The kind of a projectile's wake, and what it is made of.
const WAKE_PROJECTILE: u8 = 1;

/// One emitter in the middle of its step: its slot, its block, and what it shares with the others.
pub(super) struct Hand<'a> {
    pub slot: &'a mut Slot,
    /// The block's entries.
    pub block: &'a mut [u32],
    pub records: &'a mut [Particle],
    pub tell: &'a mut Tell,
    pub casts: &'a mut alloc::vec::Vec<Cast>,
    /// The flags of the records' objects, none for sprites.
    pub born: &'a mut [u8],
}

impl Hand<'_> {
    /// Living particle `i`.
    #[inline]
    pub fn at(&mut self, i: i32) -> &mut Particle {
        &mut self.records[self.block[i as usize] as usize - 1]
    }

    #[inline]
    pub fn rnd(&mut self, n: i32) -> i32 {
        emit_rnd(&mut self.slot.rng, n)
    }

    #[inline]
    pub fn coin(&mut self) -> bool {
        self.slot.rng = emit_rng_mix(self.slot.rng);
        self.slot.rng & 1 != 0
    }

    /// The entry of the next particle, none when the block is full.
    pub fn take(&mut self) -> Option<i32> {
        if self.slot.live >= self.slot.cap {
            self.tell.cap_lost += 1;
            return None;
        }
        self.slot.live += 1;
        self.tell.born += 1;
        Some(self.slot.live - 1)
    }

    /// Particle `i` is over; those after it move up.
    fn kill(&mut self, i: i32) {
        self.block[i as usize..self.slot.live as usize].rotate_left(1);
        self.slot.live -= 1;
        self.tell.died += 1;
    }

    /// So many of `births` as the block has room for.
    pub fn room(&mut self, births: i32) -> i32 {
        let r = emit_room(self.slot.cap, self.slot.live, births);
        self.tell.cap_lost += r.lost;
        r.admitted
    }

    /// Everybody is older, and who is past its life is gone. A life below nothing is one without end.
    fn reap(&mut self, life: f32, dt: f32) {
        let mut w = 0;
        for i in 0..self.slot.live as usize {
            let p = &mut self.records[self.block[i] as usize - 1];
            if life >= 0.0 && p.age >= life {
                self.tell.died += 1;
                continue;
            }
            let next = p.age + dt;
            if next < 0.0 {
                (p.age, p.frame_time) = (0.0, 0.0);
            } else {
                p.age = next;
            }
            if w != i {
                self.block.swap(w, i);
            }
            w += 1;
        }
        self.slot.live = w as i32;
    }

    /// Where a blurred sprite's far end is follows its near one.
    fn blur(&mut self, ask: &Ask, dt: f32) {
        if ask.kind != 6 || ask.blur_length <= 0.0 {
            return;
        }
        for i in 0..self.slot.live {
            let p = self.at(i);
            p.prev_pos = of(emit_blur_lerp(to(p.prev_pos), to(p.pos), ask.blur_length, dt));
        }
    }

    fn spin(&mut self, ask: &Ask, dt: f32) {
        if ask.spin == 0.0 {
            return;
        }
        for i in 0..self.slot.live {
            let p = self.at(i);
            p.roll = emit_roll_step(p.roll, ask.spin, dt);
        }
    }

    /// Older, then blurred, then turned.
    fn age(&mut self, ask: &Ask, dt: f32) {
        self.reap(ask.life, dt);
        self.blur(ask, dt);
        self.spin(ask, dt);
    }

    fn fountain_births<M: Maths>(&mut self, ask: &Ask, m: &mut Kept, f: &Frame) -> bool {
        let rate = ask.birth_rate;
        if rate as i32 <= 0 {
            return false;
        }
        let spacing = 1.0 / rate;
        if ask.trail == 0 {
            let acc = m.spawn_acc + f.dt;
            if acc < spacing {
                m.spawn_acc = acc;
                return true;
            }
            for _ in 0..self.room(whole(acc * rate)) {
                self.spawn::<M>(ask, m, f, ask.scale);
            }
            m.spawn_acc = 0.0;
            return true;
        }
        // a trail: along the way the emitter went, evenly, what is left of it kept for the next frame
        let lead = add(sub(m.pos, m.prev_pos), m.leftover);
        let l = len::<M>(lead);
        let dir = if l > 0.0 { div(lead, l) } else { ZERO };
        let count = self.room(whole(rate * l));
        for i in 0..count {
            let before = self.slot.live;
            self.spawn::<M>(ask, m, f, ask.scale);
            if self.slot.live == before {
                break;
            }
            let first = self.slot.live < 2;
            let (start, leftover) = (m.pos, m.leftover);
            let prev = m.prev_pos;
            self.at(before).pos = if first { sub(start, mul(dir, l)) } else { add(sub(prev, leftover), mul(dir, (i + 1) as f32 * spacing)) };
        }
        m.leftover = sub(lead, mul(dir, count as f32 * spacing));
        true
    }

    /// One particle, begun again at its end when the node says so. Whether it moves: not in the frame it is born.
    fn single<M: Maths>(&mut self, ask: &Ask, m: &mut Kept, f: &Frame) -> bool {
        if ask.birth_rate as i32 == 0 {
            if self.slot.live > 0 {
                self.kill(0);
            }
            return false;
        }
        if self.slot.live == 0 {
            // a sprite, which is drawn scaled, is born scaled; the engine never does
            self.spawn::<M>(ask, m, f, if ask.chunk != 0 { 1.0 } else { ask.scale });
            return false;
        }
        let p = self.at(0);
        let age = p.age + f.dt;
        p.age = if if ask.life > 0.0 { age > ask.life && ask.looped != 0 } else { age < 0.0 } { 0.0 } else { age };
        p.roll = emit_roll_step(p.roll, ask.spin, f.dt);
        self.blur(ask, f.dt);
        true
    }

    /// A chain from the emitter to its target, broken anew every so often and carried stiffly in between.
    fn lightning<M: Maths>(&mut self, ask: &Ask, m: &mut Kept, dt: f32) {
        let mut want = ask.birth_rate as i32;
        if want <= 0 || ask.has_target == 0 {
            self.tell.no_target += i32::from(ask.has_target == 0 && want > 0);
            while self.slot.live > 0 {
                self.kill(self.slot.live - 1);
            }
            return;
        }
        if want > self.slot.cap {
            self.tell.cap_lost = self.tell.cap_lost.saturating_add(want - self.slot.cap);
            want = self.slot.cap;
        }
        m.mode_clock += dt;
        while self.slot.live < want {
            self.seed(ask, m);
        }
        while self.slot.live > want {
            self.kill(self.slot.live - 1);
        }
        for i in 0..self.slot.live {
            let p = self.at(i);
            // one that has not aged since it was placed begins
            if p.age == p.frame_time {
                (p.age, p.frame_time) = (0.0, 0.0);
            }
            p.age += dt;
        }
        self.blur(ask, dt);

        let tip = ask.target_pos;
        if m.mode_clock <= ask.bolt_delay {
            let delta = sub(tip, m.pos);
            let turn = arc::<M>(norm::<M>(m.bolt_last_delta), norm::<M>(delta));
            for i in 0..self.slot.live {
                let p = self.at(i);
                p.pos = add(m.pos, rotate(turn, sub(p.pos, m.bolt_last_pos)));
            }
            (m.bolt_last_delta, m.bolt_last_pos) = (delta, m.pos);
            return;
        }
        if ask.spawn_x == 0.0 && ask.spawn_y == 0.0 {
            self.at(0).pos = m.pos;
        } else {
            self.at(0).pos = self.place(ask, m, ask.scale);
        }
        let last = self.slot.live - 1;
        self.at(last).pos = tip;
        let span = sub(self.at(0).pos, self.at(last).pos);
        if span == ZERO {
            return;
        }
        m.mode_clock = 0.0;
        let axis = norm::<M>(span);
        let a = across::<M>(axis);
        let b = cross(axis, a);
        let mid = self.slot.live / 2;
        self.fractal(ask, a, b, mid, mid);
        let seg = len::<M>(span) / self.slot.live as f32 * 0.5;
        if self.slot.live > 2 && seg >= EPSILON {
            let amp = ask.part_scale * ask.zig_zag;
            for i in 1..last {
                let d = if self.coin() { a } else { neg(a) };
                let off = self.rnd((seg * 100.0) as i32) as f32 * CENTI;
                let p = self.at(i);
                p.pos = add(p.pos, mul(d, off * amp));
            }
        }
        (m.bolt_last_delta, m.bolt_last_pos) = (sub(tip, m.pos), m.pos);
    }

    /// The particle halfway between two that are placed is put between them and pushed aside, then those of either half.
    pub fn fractal(&mut self, ask: &Ask, a: V3, b: V3, mut mid: i32, mut half: i32) {
        let reach = (ask.bolt_radius * 100.0) as i32;
        loop {
            if mid - half < 0 || mid + half >= self.slot.live || mid <= 0 || mid >= self.slot.live {
                return;
            }
            let mut p = mul(add(self.at(mid - half).pos, self.at(mid + half).pos), 0.5);
            if ask.bolt_radius >= EPSILON {
                for d in [a, b] {
                    let d = if self.coin() { d } else { neg(d) };
                    p = add(p, mul(d, self.rnd(reach) as f32 * CENTI * ask.scale));
                }
            }
            self.at(mid).pos = p;
            if half == 0 {
                return;
            }
            half /= 2;
            self.fractal(ask, a, b, mid - half, half);
            mid += half;
        }
    }
}

#[inline]
fn to(v: V3) -> Vec3F {
    Vec3F { x: v[0], y: v[1], z: v[2] }
}

#[inline]
fn of(v: Vec3F) -> V3 {
    [v.x, v.y, v.z]
}

/// The transform the particles are expressed in is this frame's, and what it was is kept to move them by. What an owner did is
/// measured against another record than what the emitter did.
fn rebase(ask: &Ask, m: &mut Kept) {
    let (local, of_part, owned) = (ask.flags & flag::INHERIT_LOCAL != 0, ask.flags & flag::INHERIT_PART != 0, ask.has_owner != 0);
    let mut delta = ZERO;
    if local && owned && m.seeded != 0 {
        delta = sub(ask.owner_pos, m.prev_world_pos);
    } else if m.seeded == 0 {
        (m.pos, m.orient) = (ask.world_pos, ask.world_rot);
        if owned && (of_part || local) {
            (m.prev_world_pos, m.prev_world_rot) = (ask.owner_pos, ask.owner_rot);
        }
        if of_part {
            (m.prev_world_pos, m.prev_world_rot) = (m.pos, m.orient);
        }
        m.seeded = 1;
    }
    m.prev_pos = if local { add(m.pos, delta) } else { m.pos };
    m.prev_rot = m.orient;
    if owned {
        (m.pos, m.orient) = (ask.world_pos, ask.world_rot);
    }
    let [w, x, y, z] = m.orient;
    let b = emit_basis_from_quat(QuatWxyz { w, x, y, z });
    (m.bx, m.by, m.bz) = (of(b.bx), of(b.by), of(b.bz));
}

impl Sim {
    /// Steps `asks` from where the last call stopped. See [`halt`] for what it answers.
    pub fn run<M: Maths>(&mut self, f: &Frame, mut air: Option<&mut WorldImpulsesCore>, asks: &[Ask]) -> i32 {
        if !f.again {
            // whatever C# left unfinished, for it threw between two calls, is not gone on with
            self.at = At::Ask(0);
        } else if self.answers.len() != asks.len() {
            return halt::DONE;
        }
        if f.first && !f.again {
            self.drawn.clear();
        }
        loop {
            let k = match self.at {
                At::Landing => {
                    self.land(f, asks);
                    break;
                }
                At::Ask(0) => {
                    self.answers.clear();
                    self.answers.resize(asks.len(), Answer::NONE);
                    self.casts.clear();
                    0
                }
                At::Ask(k) | At::Burst(k) => k,
            };
            if k >= asks.len() {
                if self.casts.is_empty() {
                    break;
                }
                self.at = At::Landing;
                return halt::CASTS;
            }
            let bursts = self.at == At::Burst(k);
            if !self.one::<M>(f, air.as_deref_mut(), k, &asks[k], bursts) {
                self.at = At::Burst(k);
                return halt::BLAST;
            }
            self.at = At::Ask(k + 1);
        }
        self.at = At::Ask(0);
        if f.last {
            sort_draw_keys(&mut self.drawn);
            if f.steps {
                self.reclaim();
            }
        }
        halt::DONE
    }

    /// The slot of `ask`, found, opened and looked at.
    fn slot_of<M: Maths>(&mut self, ask: &Ask) -> Option<usize> {
        let found = self.find(ask.part, ask.part_gen, ask.owner_gen);
        if ask.tex != 0 {
            match found {
                Some(s) if self.slots[s].tex == 0 => self.slots[s].tex = ask.tex,
                _ => self.released.push(ask.tex),
            }
        }
        let s = found?;
        if self.slots[s].opened == 0 && !self.open::<M>(s, ask) {
            self.reset_slot(s);
            return None;
        }
        (self.slots[s].part >= 0).then_some(s)
    }

    /// Ask `k`. False when the air is to be stirred first, by [`Sim::blast`]; `bursts` when it has been.
    fn one<M: Maths>(&mut self, f: &Frame, air: Option<&mut WorldImpulsesCore>, k: usize, ask: &Ask, bursts: bool) -> bool {
        let s = if bursts { self.answers[k].slot as usize } else {
            let Some(s) = self.slot_of::<M>(ask) else {
                self.tell.full += 1;
                return true;
            };
            self.slots[s].seen = f.frame;
            self.pool.touch_seen(s);
            s
        };
        self.answers[k].slot = s as i32;
        let mut m = self.slots[s].kept;
        if f.steps && f.animates {
            if ask.taken != 0 {
                self.slots[s].live = 0;
            } else if !self.advance::<M>(f, air, k, ask, s, &mut m, bursts) {
                self.slots[s].kept = m;
                return false;
            }
        } else {
            self.tell.held += i32::from(f.steps);
        }
        let slot = &mut self.slots[s];
        if slot.part < 0 {
            self.answers[k].slot = -1;
            return true;
        }
        slot.kept = m;
        if slot.chunk == 0 && slot.live > 0 {
            slot.dist = len2(sub(f.eye, ask.owner_pos));
            self.tell.emitters += 1;
            self.tell.particles += slot.live;
            self.drawn.push(DrawKey { slot: s as u32, dist_ord: f32_bits_to_ord(slot.dist.to_bits()), gob: slot.gob, order: slot.order, _pad0: 0, _pad1: 0 });
        }
        true
    }

    /// Who is alive ages and flies, and only then is anybody born: the other way round a newborn would fly a step it was not there for.
    #[allow(clippy::too_many_arguments)]
    fn advance<M: Maths>(&mut self, f: &Frame, air: Option<&mut WorldImpulsesCore>, k: usize, ask: &Ask, s: usize, m: &mut Kept, bursts: bool) -> bool {
        if !bursts {
            if ask.faded != 0 {
                self.tell.faded += 1;
                self.answers[k].faded = 1;
                return true;
            }
            rebase(ask, m);
            if !self.grow::<M>(s, ask, m, f.dt) {
                return true;
            }
            if ask.chunk != 0 {
                self.chunk_table();
            }
        }
        let slot = &mut self.slots[s];
        let (from, to) = (slot.base as usize, (slot.base + slot.cap) as usize);
        let born = if slot.chunk != 0 { &mut self.chunk_flags[..] } else { &mut [] };
        let mut hand = Hand { slot, block: &mut self.index[from..to], records: &mut self.records, tell: &mut self.tell, casts: &mut self.casts, born };
        match hand.slot.mode {
            mode::FOUNTAIN => {
                m.birthing = u8::from(ask.birth_rate > 0.0);
                hand.age(ask, f.dt);
                hand.fly::<M>(ask, m, f, air.as_deref(), k);
                if !hand.fountain_births::<M>(ask, m, f) {
                    hand.tell.rate0 += 1;
                    self.answers[k].rate0 = 1;
                }
            }
            mode::EXPLOSION => {
                if !bursts {
                    hand.age(ask, f.dt);
                    hand.fly::<M>(ask, m, f, air.as_deref(), k);
                    let moved = if m.seeded != 0 { len2(sub(m.pos, m.prev_pos)) } else { 0.0 };
                    let min = 7.5 * f.dt;
                    let fast = m.seeded != 0 && f.dt > 1e-4 && moved > min * min && moved <= 36.0;
                    m.fast_steps = if fast { m.fast_steps.saturating_add(1) } else { 0 };
                    let projectile = ask.on_creature == 0 && (ask.projectile != 0 || m.fast_steps >= 2);
                    if ask.wind_strength > 0.0 && moved > 1e-4 && projectile {
                        if let Some(air) = air {
                            air.add_wake(f.stirs, m.prev_pos, m.pos, 1.35, 1.15, ask.tint, 0.75, 1.0, WAKE_PROJECTILE, 6.0);
                        }
                        self.wakes.push(Wake { was: m.prev_pos, now: m.pos });
                    }
                    let n = ask.birth_rate as i32;
                    let asked = ask.detonate != 0;
                    let ready = asked && n > 0 && m.mode_clock < 1.0;
                    if ready && ask.chunk == 0 {
                        let wait = emit_should_defer_explosion_burst(false, asked, n, m.mode_clock, ask.tex_pending != 0, f.dt, hand.slot.tex_wait);
                        if wait.defer != 0 {
                            hand.slot.tex_wait = wait.next_wait;
                            self.answers[k].asked = 1;
                            return true;
                        }
                        hand.slot.tex_wait = 0.0;
                    }
                    if ready && ask.wind_strength != 0.0 {
                        self.blast = Blast {
                            ask: k as i32, obj: ask.obj, model: ask.model, at: m.pos, strength: ask.wind_strength, length: ask.wind_length, tint: ask.tint, glow: ask.glow,
                            projectile: u8::from(projectile),
                        };
                        return false;
                    }
                }
                if ask.detonate != 0 && m.mode_clock < 1.0 {
                    for _ in 0..hand.room(ask.birth_rate as i32) {
                        hand.spawn::<M>(ask, m, f, ask.scale);
                    }
                }
                m.mode_clock = if ask.detonate != 0 { 1.0 } else { 0.0 };
                self.answers[k].asked = 2;
            }
            mode::LIGHTNING => hand.lightning::<M>(ask, m, f.dt),
            _ => {
                if hand.single::<M>(ask, m, f) {
                    hand.fly::<M>(ask, m, f, air.as_deref(), k);
                }
            }
        }
        true
    }

    /// What the ground answered about each way: who hit it is thrown back, or lies.
    fn land(&mut self, f: &Frame, asks: &[Ask]) {
        for c in &self.casts {
            let (Some(ask), Some(p)) = (asks.get(c.ask as usize), self.records.get_mut(c.rec as usize)) else { continue };
            if c.hit == 0 {
                continue;
            }
            self.tell.hits += 1;
            let normal = if len2(c.normal) > 1e-12 { c.normal } else { [0.0, 0.0, 1.0] };
            let chunk = ask.chunk != 0;
            let o = if self.slots[self.answers[c.ask as usize].slot as usize].mover == EMIT_MOVE_STANDARD {
                emit_land_standard(ask.bounce, chunk, ask.size_start, to(c.point), to(p.vel), to(normal), f.dt)
            } else {
                emit_land_p2p(ask.bounce, chunk, ask.size_start, to(c.point), to(p.vel), to(normal))
            };
            (p.pos, p.vel) = (of(o.pos), of(o.vel));
            if o.landed != 0 {
                self.tell.landed += 1;
                p.splat = 1;
                p.quat = [o.quat.w, o.quat.x, o.quat.y, o.quat.z];
                p.splat_normal = of(o.splat_normal);
            }
        }
    }
}
