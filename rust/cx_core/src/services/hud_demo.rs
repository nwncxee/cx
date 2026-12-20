//! Scripted previews of the action queue and effects panels: a looping timeline of samples fed
//! through a separate model instance, so the panel shows its real layout, animations, overflow
//! and tooltips with nothing queued and no effects. Nothing here reaches the game: the host
//! routes a previewing panel's clicks to the preview model and sends nothing.
//!
//! The host picks the rows (`AqDemoPicks`, `EfDemoPicks`) from the live 2DA tables; the script
//! only says when each one arrives, runs, is cancelled, flashes and leaves.

use super::action_queue::{ActionQueueModel, AqSample, OBJECT_INVALID};
use super::effects::{EfSample, EffectsModel};

/// Length of one loop of the queue script.
pub const AQ_DEMO_LOOP_MS: u64 = 15_000;
/// Length of one loop of the effects script.
pub const EF_DEMO_LOOP_MS: u64 = 15_000;
/// Rows the queue script holds at most.
pub const AQ_DEMO_ITEMS: usize = 15;
/// Icons the effects script shows at most.
pub const EF_DEMO_ITEMS: usize = 11;

/// actions.2da rows (with a name and an icon) and spells (likewise) the host found.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AqDemoPicks {
    pub actions: [u16; 4],
    pub n_actions: u32,
    pub spells: [u32; 4],
    pub n_spells: u32,
}

impl AqDemoPicks {
    /// Enough to run the script: at least one action.
    pub const fn usable(&self) -> bool {
        self.n_actions > 0
    }
}

/// effecticons.2da rows (with an icon and a name) the host found, with their name order keys.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct EfDemoPicks {
    pub icons: [u32; EF_DEMO_ITEMS],
    pub sort_keys: [u32; EF_DEMO_ITEMS],
    pub n: u32,
}

impl EfDemoPicks {
    pub const fn usable(&self) -> bool {
        self.n > 0
    }
}

/// The engine's CastSpell action (`action_carries_spell`).
const CAST_SPELL: u16 = 4;

#[derive(Copy, Clone)]
enum Role {
    /// The k-th picked spell (an action pick when there are none).
    Spell(u8),
    /// The k-th picked action.
    Action(u8),
    /// A special attack on the k-th picked action's row.
    Special(u8),
}

/// One queue row: when it arrives and leaves, and when a cancel is asked for (0 = never).
#[derive(Copy, Clone)]
struct AqItem {
    role: Role,
    arrive: u64,
    leave: u64,
    cancel: u64,
}

const fn it(role: Role, arrive: u64, leave: u64) -> AqItem {
    AqItem { role, arrive, leave, cancel: 0 }
}

/// The queue fills, its head runs and completes in turn, one queued row is cancelled, a special
/// attack joins, the queue runs past the panel's limits, and what is left is cleared at once.
const AQ_SCRIPT: [AqItem; AQ_DEMO_ITEMS] = [
    it(Role::Spell(0), 200, 2400),
    it(Role::Action(0), 500, 4200),
    it(Role::Spell(1), 800, 6400),
    AqItem { role: Role::Action(1), arrive: 1100, leave: 3000, cancel: 2600 },
    it(Role::Special(2), 1400, 8000),
    it(Role::Action(3), 1700, 9400),
    it(Role::Action(0), 1900, 10_800),
    it(Role::Spell(2), 2100, 12_200),
    it(Role::Action(1), 2300, 13_500),
    it(Role::Action(2), 2500, 13_500),
    it(Role::Spell(3), 2700, 13_500),
    it(Role::Action(3), 2900, 13_500),
    it(Role::Action(0), 3100, 13_500),
    it(Role::Action(1), 3300, 13_500),
    it(Role::Action(2), 3500, 13_500),
];

fn kind_of(role: Role, p: &AqDemoPicks) -> (u16, u32, bool) {
    let action = |k: u8| p.actions[k as usize % p.n_actions.max(1) as usize];
    match role {
        Role::Spell(k) if p.n_spells > 0 => (CAST_SPELL, p.spells[k as usize % p.n_spells as usize], false),
        Role::Spell(k) | Role::Action(k) => (action(k), u32::MAX, false),
        Role::Special(k) => (action(k), u32::MAX, true),
    }
}

/// Drives a preview action queue model through `AQ_SCRIPT`.
#[derive(Copy, Clone, Debug, Default)]
pub struct AqDemo {
    start: u64,
    lap: u64,
    running: bool,
}

impl AqDemo {
    pub const NEW: Self = Self { start: 0, lap: 0, running: false };

    /// Start over at `now_ms` with an empty model.
    pub fn start(&mut self, m: &mut ActionQueueModel, now_ms: u64) {
        m.reset();
        *self = Self { start: now_ms, lap: 0, running: true };
    }

    /// Script time within the loop.
    pub fn t(&self, now_ms: u64) -> u64 {
        now_ms.saturating_sub(self.start) % AQ_DEMO_LOOP_MS
    }

    /// Feed the model the script's samples for `now_ms`. Each loop starts with an empty model
    /// (learned durations survive, so later loops show estimates).
    pub fn drive(&mut self, m: &mut ActionQueueModel, p: &AqDemoPicks, now_ms: u64) {
        if !self.running {
            self.start(m, now_ms);
        }
        let lap = now_ms.saturating_sub(self.start) / AQ_DEMO_LOOP_MS;
        if lap != self.lap {
            self.lap = lap;
            m.reset();
        }
        if !p.usable() {
            m.ingest(&[], now_ms);
            return;
        }
        let t = self.t(now_ms);
        let mut out = [AqSample::default(); AQ_DEMO_ITEMS];
        let mut n = 0;
        for (i, item) in AQ_SCRIPT.iter().enumerate() {
            if t < item.arrive || t >= item.leave {
                continue;
            }
            let (kind, spell, special) = kind_of(item.role, p);
            let group = i as u16 + 1;
            let known = m.find(kind, group);
            if known.is_none() && spell != u32::MAX {
                m.note_spell(kind, group, spell);
            }
            if let Some(id) = known.filter(|_| item.cancel != 0 && t >= item.cancel) {
                m.request_cancel(id);
            }
            out[n] = AqSample {
                kind,
                group,
                target: OBJECT_INVALID,
                pos: [0.0; 3],
                special: special as u8,
                current: (n == 0) as u8,
                _pad: [0; 2],
            };
            n += 1;
        }
        m.ingest(&out[..n], now_ms);
    }
}

/// One effect icon: when it arrives, starts flashing (0 = never), stops flashing without leaving
/// (a refresh; 0 = never) and leaves.
#[derive(Copy, Clone)]
struct EfItem {
    arrive: u64,
    flash: u64,
    unflash: u64,
    leave: u64,
}

const fn ef(arrive: u64, flash: u64, unflash: u64, leave: u64) -> EfItem {
    EfItem { arrive, flash, unflash, leave }
}

/// Icons arrive one by one past the wrap; the third starts flashing, expires and lingers; the
/// sixth flashes and is refreshed; the rest leave together at the end.
const EF_SCRIPT: [EfItem; EF_DEMO_ITEMS] = [
    ef(200, 0, 0, 13_000),
    ef(450, 0, 0, 13_000),
    ef(700, 5000, 0, 8000),
    ef(950, 0, 0, 13_000),
    ef(1200, 0, 0, 13_000),
    ef(1450, 6000, 7500, 13_000),
    ef(1700, 0, 0, 13_000),
    ef(1950, 0, 0, 13_000),
    ef(2200, 0, 0, 13_000),
    ef(2450, 0, 0, 13_000),
    ef(2700, 0, 0, 13_000),
];

/// Drives a preview effects model through `EF_SCRIPT`.
#[derive(Copy, Clone, Debug, Default)]
pub struct EfDemo {
    start: u64,
    lap: u64,
    running: bool,
}

impl EfDemo {
    pub const NEW: Self = Self { start: 0, lap: 0, running: false };

    pub fn start(&mut self, m: &mut EffectsModel, now_ms: u64) {
        m.reset();
        m.mark_primed();
        *self = Self { start: now_ms, lap: 0, running: true };
    }

    pub fn t(&self, now_ms: u64) -> u64 {
        now_ms.saturating_sub(self.start) % EF_DEMO_LOOP_MS
    }

    /// Feed the model the script's samples for `now_ms`.
    pub fn drive(&mut self, m: &mut EffectsModel, p: &EfDemoPicks, now_ms: u64) {
        if !self.running {
            self.start(m, now_ms);
        }
        let lap = now_ms.saturating_sub(self.start) / EF_DEMO_LOOP_MS;
        if lap != self.lap {
            self.lap = lap;
            m.reset();
            m.mark_primed();
        }
        let t = self.t(now_ms);
        let mut out = [EfSample::default(); EF_DEMO_ITEMS];
        let mut n = 0;
        // The engine lists its newest button first; `ingest` reads oldest first from the back.
        for (i, item) in EF_SCRIPT.iter().enumerate().rev() {
            if !p.usable() || t < item.arrive || t >= item.leave {
                continue;
            }
            let k = i % p.n as usize;
            let flashing = item.flash != 0 && t >= item.flash && (item.unflash == 0 || t < item.unflash);
            out[n] = EfSample { icon_id: p.icons[k], flashing: flashing as u8, _pad: [0; 3], sort_key: p.sort_keys[k] };
            n += 1;
        }
        m.ingest(&out[..n], now_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::super::action_queue::{AqExit, AqFrame, AqLayout, AqRow, ROW_PENDING_CANCEL, ROW_SPECIAL};
    use super::super::effects::{EF_EXPIRED, EF_FLASHING, EF_REFRESHED, EF_SINCE_KNOWN, EfFrame, EfLayout, EfRow};
    use super::*;

    const PICKS: AqDemoPicks = AqDemoPicks { actions: [0, 3, 12, 19], n_actions: 4, spells: [100, 101, 102, 103], n_spells: 4 };

    fn ef_picks() -> EfDemoPicks {
        EfDemoPicks { icons: core::array::from_fn(|i| i as u32 + 10), sort_keys: [0; EF_DEMO_ITEMS], n: EF_DEMO_ITEMS as u32 }
    }

    fn aq_at(ms: &[u64]) -> (ActionQueueModel, [AqRow; 64], AqFrame) {
        let mut m = ActionQueueModel::new();
        let mut d = AqDemo::NEW;
        d.start(&mut m, 1000);
        for &t in ms {
            d.drive(&mut m, &PICKS, 1000 + t);
            m.layout(&AqLayout::default());
            m.tick(16.0, 1.0);
        }
        let mut out = [AqRow::default(); 64];
        let f = m.rows(&mut out);
        (m, out, f)
    }

    #[test]
    fn the_queue_fills_and_runs_past_the_limit() {
        let (_, r, f) = aq_at(&[100, 300, 3600]);
        assert_eq!(f.live, 13, "rows 1, 2, 4 and 5..14 are queued at 3.6 s");
        assert_eq!(f.overflow, 3, "past the default ten");
        assert!(r[..f.rows as usize].iter().any(|r| r.flags & ROW_SPECIAL != 0));
    }

    #[test]
    fn the_head_completes_and_the_cancelled_row_leaves_cancelled() {
        let (m, _, _) = aq_at(&[300, 2300, 2500]);
        assert_eq!(m.history_at(0).unwrap().exit, AqExit::Completed as u8);
        let (_, r, f) = aq_at(&[300, 1200, 2700]);
        assert!(r[..f.rows as usize].iter().any(|r| r.flags & ROW_PENDING_CANCEL != 0), "cancel asked");
        let (m, _, _) = aq_at(&[300, 1200, 2700, 3100]);
        assert_eq!(m.history_at(0).unwrap().exit, AqExit::Cancelled as u8);
    }

    #[test]
    fn spells_carry_their_picks_and_a_loop_starts_empty() {
        let (_, r, f) = aq_at(&[300]);
        assert_eq!((f.live, r[0].spell), (1, 100));
        let (m, _, f) = aq_at(&[300, 3600, 13_600]);
        assert_eq!(f.live, 0);
        assert_eq!(m.history_at(0).unwrap().exit, AqExit::Cleared as u8);
        let (_, _, f) = aq_at(&[300, AQ_DEMO_LOOP_MS + 100]);
        assert_eq!(f.live, 0, "the next loop starts over");
    }

    #[test]
    fn without_spells_spell_rows_use_actions() {
        let p = AqDemoPicks { actions: [7, 0, 0, 0], n_actions: 1, spells: [0; 4], n_spells: 0 };
        let mut m = ActionQueueModel::new();
        let mut d = AqDemo::NEW;
        d.drive(&mut m, &p, 0);
        d.drive(&mut m, &p, 300);
        assert_eq!(m.find(7, 1).is_some(), true);
        let empty = AqDemoPicks::default();
        assert!(!empty.usable());
        d.drive(&mut m, &empty, 400);
        assert_eq!(m.live_count(), 0);
    }

    fn ef_at(ms: &[u64]) -> ([EfRow; 64], EfFrame) {
        let mut m = EffectsModel::new();
        let mut d = EfDemo::NEW;
        d.start(&mut m, 500);
        for &t in ms {
            d.drive(&mut m, &ef_picks(), 500 + t);
            m.layout(&EfLayout { linger_ms: 2000, ..EfLayout::default() });
            m.tick(16.0, 1.0);
        }
        let mut out = [EfRow::default(); 64];
        let f = m.rows(&mut out);
        (out, f)
    }

    #[test]
    fn effects_arrive_known_past_the_wrap() {
        let (r, f) = ef_at(&[300, 3000]);
        assert_eq!(f.live, 11);
        assert!(f.live > EfLayout::default().wrap);
        assert!(r[..f.rows as usize].iter().all(|r| r.flags & EF_SINCE_KNOWN != 0), "seen arriving");
    }

    #[test]
    fn one_expires_and_lingers_one_is_refreshed() {
        let (r, f) = ef_at(&[300, 3000, 5500]);
        let third = r[..f.rows as usize].iter().find(|r| r.icon_id == 12).unwrap();
        assert!(third.flags & EF_FLASHING != 0);
        let (r, f) = ef_at(&[300, 3000, 5500, 8100, 8600]);
        assert_eq!(f.ghosts, 1);
        assert!(r[..f.rows as usize].iter().any(|r| r.icon_id == 12 && r.flags & EF_EXPIRED != 0));
        let (r, f) = ef_at(&[300, 3000, 6100, 7600]);
        let sixth = r[..f.rows as usize].iter().find(|r| r.icon_id == 15).unwrap();
        assert!(sixth.flags & EF_REFRESHED != 0 && sixth.flags & EF_FLASHING == 0);
    }

    #[test]
    fn effects_clear_at_the_end_and_loop() {
        let (_, f) = ef_at(&[300, 3000, 13_100]);
        assert_eq!(f.live, 11, "gone from the table, still in grace");
        let (_, f) = ef_at(&[300, 3000, 13_100, 13_600]);
        assert_eq!((f.live, f.ghosts), (0, 11), "each one lingers as it leaves");
        let (_, f) = ef_at(&[300, 3000, EF_DEMO_LOOP_MS + 300]);
        assert_eq!(f.live, 1, "the next loop's first icon");
    }
}
