//! **What models say of their emitters**: a row for each model that a part or an object is of, by which the walk over the emitters reads
//! what else only C# has.
//!
//! C# interns a model when it first writes it into a column of parts or objects, and counts there who names the row
//! ([`View::users`]). A row nobody names is kept, for an effect comes again; when many rows have gathered, those go. An id carries a
//! generation, so whoever kept one of a row that went asks and is told no.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::db_table::INDEX_MASK;
use super::kept::Kept;
use crate::alloy::scene::emitter_sim::emit_view_radius_of;

/// The numbers of an emitter that a track may drive and the walk reads, by the channel a track is filed under
/// ([`crate::alloy::tails::emitter_ch_of_type`]).
pub mod ch {
    pub const ALPHA_END: usize = 0;
    pub const ALPHA_START: usize = 1;
    pub const BIRTH_RATE: usize = 2;
    pub const BOUNCE_CO: usize = 3;
    pub const COLOR_START: usize = 5;
    pub const COMBINE_TIME: usize = 6;
    pub const DRAG: usize = 7;
    pub const FRAME_END: usize = 9;
    pub const FRAME_START: usize = 10;
    pub const GRAV: usize = 11;
    pub const LIFE_EXP: usize = 12;
    pub const MASS: usize = 13;
    pub const P2P_BEZIER2: usize = 14;
    pub const P2P_BEZIER3: usize = 15;
    pub const PARTICLE_ROT: usize = 16;
    pub const RAND_VEL: usize = 17;
    pub const SIZE_START: usize = 18;
    pub const SIZE_END: usize = 19;
    pub const SIZE_START_Y: usize = 20;
    pub const SIZE_END_Y: usize = 21;
    pub const SPREAD: usize = 22;
    pub const THRESHOLD: usize = 23;
    pub const VELOCITY: usize = 24;
    pub const X_SIZE: usize = 25;
    pub const Y_SIZE: usize = 26;
    pub const BLUR_LENGTH: usize = 27;
    pub const LIGHTNING_DELAY: usize = 28;
    pub const LIGHTNING_RADIUS: usize = 29;
    pub const LIGHTNING_SCALE: usize = 30;
    pub const DETONATE: usize = 31;
    pub const COUNT: usize = 32;
}

/// Rows there may be at once, each with a model in use: more than there are objects and parts to name one, for without an id a model is not posed.
pub const ROWS: usize = if cfg!(miri) { 32 } else { 1 << GEN_BITS };
/// Rows that gather before those nobody names go.
const GATHERED: usize = if cfg!(miri) { 8 } else { 4096 };
const GEN_BITS: u32 = 20;

/// What an emitter node says that no track changes, and its rest values.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Node {
    /// Its number in the model.
    pub node: i32,
    pub flags: i32,
    pub mode: i32,
    pub kind: i32,
    pub order: i32,
    /// It throws objects; a single particle of it begins again; it bears along its way; it names a texture.
    pub chunk: u8,
    pub looped: u8,
    pub trail: u8,
    pub pictured: u8,
    /// Whether the ground mist takes it, by its name.
    pub mist: u8,
    pub pad: [u8; 3],
    pub cone_cap: f32,
    pub blast_radius: f32,
    pub blast_length: f32,
    pub size_mid: f32,
    pub size_mid_y: f32,
    /// How far it reaches at rest and without wind; Rust's to work out.
    pub reach: f32,
    pub color_start: [f32; 3],
    /// By [`ch`]; of a colour its first number.
    pub rest: [f32; ch::COUNT],
}

/// What a model says of itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Facts {
    /// The hash of its name by which a blast spares the smoke it came with.
    pub hash: u32,
    /// It is an effect; its name says that it flies; it is the dust of a step.
    pub effect: u8,
    pub flies: u8,
    pub foot_dust: u8,
    pub has_lamp: u8,
    pub has_kin: u8,
    pub pad: [u8; 3],
    /// The colours of its first lamp that shines and of its first emitter that has one.
    pub lamp: [f32; 3],
    pub kin: [f32; 3],
}

/// Where C# reads the rows' ids and counts who names each. Neither ever moves.
#[repr(C)]
pub struct View {
    pub ids: *const u32,
    pub users: *mut i32,
    pub rows: i32,
}

#[derive(Default)]
struct Row {
    facts: Facts,
    /// By node its place in `emitters` and 1, 0 for one that is no emitter.
    place: Box<[u16]>,
    emitters: Box<[Node]>,
    /// Of each emitter whether somebody asked, with the air on, if it is mist.
    asked: Box<[AtomicBool]>,
    /// The generation it has, or had last.
    turn: u32,
    /// Somebody names it for good.
    pinned: bool,
}

pub struct Models {
    rows: Vec<Row>,
    free: Vec<u32>,
    /// By row the id it goes by, 0 for one that is nobody's, and how many columns name it, which C# counts.
    ids: Kept<[u32]>,
    users: Kept<[i32]>,
    live: usize,
    sweep_at: usize,
}

const fn index(id: u32) -> usize {
    (id & INDEX_MASK) as usize
}

impl Default for Models {
    fn default() -> Self {
        Self::new()
    }
}

impl Models {
    pub fn new() -> Self {
        // SAFETY: zeros are numbers.
        let (ids, users) = unsafe { (Kept::zeroed(ROWS), Kept::zeroed(ROWS)) };
        // row 0 is no model's, so that a column of zeros names none
        Self { rows: alloc::vec![Row::default()], free: Vec::new(), ids, users, live: 0, sweep_at: GATHERED }
    }

    pub fn view(&self) -> View {
        View { ids: self.ids.lent(), users: self.users.lent(), rows: ROWS as i32 }
    }

    pub fn live(&self) -> usize {
        self.live
    }

    #[inline]
    pub fn valid(&self, id: u32) -> bool {
        id != 0 && self.ids.get(index(id)) == Some(&id)
    }

    #[inline]
    fn row(&self, id: u32) -> Option<&Row> {
        self.rows.get(index(id)).filter(|_| self.valid(id))
    }

    pub fn facts(&self, id: u32) -> Option<&Facts> {
        self.row(id).map(|r| &r.facts)
    }

    /// Emitter `node` of model `id`; none for a node that is no emitter or is not there.
    #[inline]
    pub fn emitter(&self, id: u32, node: i32) -> Option<&Node> {
        let r = self.row(id)?;
        r.emitters.get(r.place_of(node)?)
    }

    fn asked(&self, id: u32, node: i32) -> Option<&AtomicBool> {
        let r = self.row(id)?;
        r.asked.get(r.place_of(node)?)
    }

    /// Whether emitter `node` of model `id` was looked at while the air could take it.
    pub fn knows_mist(&self, id: u32, node: i32) -> bool {
        self.asked(id, node).is_some_and(|a| a.load(Relaxed))
    }

    /// It is looked at now.
    pub fn know_mist(&self, id: u32, node: i32) {
        if let Some(a) = self.asked(id, node) {
            a.store(true, Relaxed);
        }
    }

    /// The row stays for good.
    pub fn pin(&mut self, id: u32) {
        if self.valid(id) {
            self.rows[index(id)].pinned = true;
        }
    }

    /// A model of `nodes` nodes, of which `emitters` emit. 0 when there is no room for another.
    pub fn intern(&mut self, facts: Facts, nodes: usize, emitters: &[Node]) -> u32 {
        if self.live >= self.sweep_at || (self.free.is_empty() && self.rows.len() == ROWS) {
            self.sweep();
        }
        let i = if let Some(i) = self.free.pop() { i as usize } else {
            if self.rows.len() >= ROWS {
                return 0;
            }
            self.rows.push(Row::default());
            self.rows.len() - 1
        };
        let r = &mut self.rows[i];
        r.turn += 1;
        let id = r.turn << GEN_BITS | i as u32;
        (self.ids[i], self.users[i]) = (id, 0);
        self.live += 1;
        self.state(id, facts, nodes, emitters);
        id
    }

    /// Model `id` says this now.
    pub fn state(&mut self, id: u32, facts: Facts, nodes: usize, emitters: &[Node]) {
        if !self.valid(id) {
            return;
        }
        let mut place = alloc::vec![0u16; nodes].into_boxed_slice();
        let mut emitters: Box<[Node]> = emitters.into();
        for (k, n) in emitters.iter_mut().enumerate() {
            if let (Some(at), Ok(k)) = (usize::try_from(n.node).ok().and_then(|n| place.get_mut(n)), u16::try_from(k + 1)) {
                *at = k;
            }
            n.reach = n.reaches(|c| n.rest[c], 0.0);
        }
        let asked = emitters.iter().map(|n| AtomicBool::new(self.knows_mist(id, n.node))).collect();
        let r = &mut self.rows[index(id)];
        (r.facts, r.place, r.emitters, r.asked) = (facts, place, emitters, asked);
    }

    /// The rows that nobody names go, but for those that are pinned.
    pub fn sweep(&mut self) {
        for i in 1..self.rows.len() {
            let r = &mut self.rows[i];
            if self.ids[i] == 0 || r.pinned || self.users[i] > 0 {
                continue;
            }
            self.ids[i] = 0;
            *r = Row { turn: r.turn, ..Row::default() };
            self.live -= 1;
            // one that has had its last generation is not used again: an id kept from its first would name the next
            if r.turn < u32::MAX >> GEN_BITS {
                self.free.push(i as u32);
            }
        }
        self.sweep_at = GATHERED.max(self.live * 2);
    }
}

impl Row {
    /// Where emitter `node` lies.
    #[inline]
    fn place_of(&self, node: i32) -> Option<usize> {
        (*self.place.get(usize::try_from(node).ok()?)? as usize).checked_sub(1)
    }
}

impl Node {
    /// How far its particles come in their life, by the numbers they have now, in a wind of `wind`.
    #[inline]
    pub fn reaches(&self, now: impl Fn(usize) -> f32, wind: f32) -> f32 {
        emit_view_radius_of(
            now(ch::MASS), now(ch::LIFE_EXP), now(ch::VELOCITY), now(ch::RAND_VEL), wind,
            now(ch::SIZE_START), now(ch::SIZE_END), now(ch::SIZE_START_Y), now(ch::SIZE_END_Y), self.size_mid, self.size_mid_y,
        )
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;

    use super::*;

    fn node(node: i32, rate: f32) -> Node {
        let mut n = Node { node, ..Node::default() };
        n.rest[ch::BIRTH_RATE] = rate;
        n
    }

    fn named(hash: u32) -> Facts {
        Facts { hash, ..Facts::default() }
    }

    #[test]
    fn an_emitter_is_found_by_its_node() {
        let mut m = Models::new();
        let id = m.intern(named(7), 6, &[node(2, 1.5), node(5, 2.5), node(99, 9.0)]);
        let rate = |m: &Models, id, k| m.emitter(id, k).map(|n| n.rest[ch::BIRTH_RATE]);
        assert_eq!([0, 2, 5, 6, 99, -1].map(|k| rate(&m, id, k)), [None, Some(1.5), Some(2.5), None, None, None], "only nodes the model has");
        assert_eq!([0, 1, id + 1, id | 1 << 31].map(|x| m.valid(x)), [false; 4], "nothing, no generation, no row, another generation");
        assert_eq!(rate(&m, 0, 2), None);
        m.know_mist(id, 2);
        assert_eq!([2, 5, 0, 77].map(|k| m.knows_mist(id, k)), [true, false, false, false]);
        [(id, 3), (id, -1), (0, 2), (id, 77)].into_iter().for_each(|(id, k)| m.know_mist(id, k));
        // it says something else, under the name it had
        m.state(id, named(8), 3, &[node(1, 4.0)]);
        assert_eq!((rate(&m, id, 1), rate(&m, id, 2), m.facts(id).map(|f| f.hash)), (Some(4.0), None, Some(8)));
        m.state(id + 1, named(9), 3, &[]);
        assert_eq!(m.live(), 1);
        m.know_mist(id, 1);
        m.state(id, named(8), 3, &[node(1, 5.0), node(2, 5.0)]);
        assert_eq!([1, 2].map(|k| m.knows_mist(id, k)), [true, false], "what was found out of a node stays");
    }

    #[test]
    fn it_reaches_as_far_as_a_particle_flies() {
        let mut n = node(1, 0.0);
        (n.rest[ch::VELOCITY], n.rest[ch::LIFE_EXP], n.size_mid) = (3.0, 2.0, 0.0);
        let mut m = Models::new();
        let id = m.intern(Facts::default(), 2, &[n]);
        assert_eq!(m.emitter(id, 1).map(|n| n.reach), Some(6.0), "three metres a second for two seconds");
        assert_eq!(n.reaches(|c| n.rest[c], 1.0), 8.0, "and a metre more a second with the wind");
    }

    /// Models come, are named, let go and come again; nobody ever reads another's by an id it kept.
    #[test]
    fn a_long_session_of_models() {
        let mut m = Models::new();
        let users = m.view().users;
        // by model its id and who names it
        let (mut has, mut seed, mut most) = (BTreeMap::<u32, (u32, i32)>::new(), 5u64, 0);
        let mut gone: Vec<u32> = Vec::new();
        // how many are named, and the most there were at once
        let (mut named_now, mut named_most) = (0usize, 0);
        let kinds = if cfg!(miri) { 40 } else { 9000 };
        for step in 0..if cfg!(miri) { 300 } else { 200_000 } {
            (seed ^= seed << 13, seed ^= seed >> 7, seed ^= seed << 17);
            let k = (seed >> 20) as u32 % kinds;
            let id = match has.get(&k).filter(|(id, _)| m.valid(*id)) {
                Some(&(id, _)) => id,
                None => {
                    gone.extend(has.get(&k).map(|h| h.0));
                    let id = m.intern(named(k), 3, &[node(1, k as f32)]);
                    assert_ne!(id, 0);
                    has.insert(k, (id, 0));
                    id
                }
            };
            assert_eq!((m.facts(id).map(|f| f.hash), m.emitter(id, 1).map(|n| n.rest[ch::BIRTH_RATE])), (Some(k), Some(k as f32)));
            let named = &mut has.get_mut(&k).expect("just there").1;
            let by = if *named > 0 && seed >> 60 < 12 { -1 } else { i32::from(seed >> 60 < 4) };
            named_now -= usize::from(*named > 0);
            *named += by;
            named_now += usize::from(*named > 0);
            named_most = named_most.max(named_now);
            // SAFETY: the row of a live id, and C# writes it so.
            unsafe { *users.add(index(id)) += by };
            most = most.max(m.live());
            if step % 100 == 0 {
                assert!(has.values().all(|&(id, n)| n == 0 || m.valid(id)), "what somebody names stays");
                assert!(gone.iter().rev().take(50).all(|&id| !m.valid(id)));
            }
        }
        assert!(most <= GATHERED.max(2 * named_most), "{most} rows at once, of which {named_most} were named");
        for (id, _) in has.values() {
            // SAFETY: as above.
            unsafe { *users.add(index(*id)) = 0 };
        }
        let &(kept, _) = has.values().find(|(id, _)| m.valid(*id)).expect("some are there");
        m.pin(kept);
        (m.pin(0), m.pin(3));
        m.sweep();
        assert_eq!((m.live(), m.valid(kept)), (1, true), "but for the one that is wanted for good");
    }

    #[test]
    fn a_row_serves_no_more_tenants_than_there_are_generations() {
        let mut m = Models::new();
        let (first, mut last) = (m.intern(Facts::default(), 0, &[]), 0);
        // most of them were there before Miri looks on
        let before = if cfg!(miri) { 4000 } else { 0 };
        m.rows[index(first)].turn += before;
        for _ in before..4096 {
            m.sweep();
            last = m.intern(Facts::default(), 0, &[]);
            assert!(!m.valid(first) && m.valid(last));
        }
        assert_eq!(index(last), 2, "the first row is used up");
    }

    #[test]
    fn a_full_table_says_so() {
        let mut m = Models::new();
        for _ in 1..ROWS {
            let id = m.intern(Facts::default(), 0, &[]);
            m.users[index(id)] = 1;
        }
        assert_eq!(m.intern(Facts::default(), 0, &[]), 0);
        m.users[3] = 0;
        assert_eq!(index(m.intern(Facts::default(), 0, &[])), 3);
    }
}
