//! Active effects model behind the CX effects panel (`cx_host::services::hud::effects`).
//!
//! The host polls the engine's effect icons every frame (`CPanelPlayerStateBar` items: icon id,
//! whether the button plays the "flashing" animation) and hands them here. The model diffs them
//! into rows with stable ids, times them, notices refreshes, learns how long each icon lasts and
//! how long its flashing warning runs, keeps expired icons as fading ghosts, sorts, hides what the
//! user hid, animates and lays the rows out.
//!
//! Engine facts this relies on (`CPanelPlayerStateBar`, Linux nm 0x69f5a0 / Windows rva 0x895340):
//! AddEffect inserts a new button at the front and never dedupes, so one icon id can appear more
//! than once; SetEffectFlashing switches a button to the "flashing" animation and nothing switches
//! it back, so a present icon that stops flashing was replaced by a new button: a refresh.
//!
//! Nothing is invented: a remaining time exists only after a lifetime or flash lead was observed
//! for that icon, and it always carries `EF_HAS_ESTIMATE`.

use super::hud_panel::{
    AnimStyle, DEFAULT_DIRECTION, DEFAULT_ICON_PX, Direction, DurationStats, Overflow, TextSpan, UnitTrack, Viewport, advance, along, approach,
    Fit, Flow, badge_place, cubic_out, enter_look, exit_look, fit_count, pager_hit, plan_fit, reach, rect_contains, scroll_max,
    slide_smooth_s, strip_h, strip_place, style_ms, units_in, window_clip,
};
use crate::anim::pose_math::smooth_cd;
use crate::math::scalar::{clamp_f32, max_f32, min_f32, sin_f32};

/// Effect rows tracked at once (present, in grace and ghosts).
pub const EFFECT_CAP: usize = 128;
/// Icon ids with learned statistics.
pub const LEARN_CAP: usize = 64;
/// Icon ids the user can hide.
pub const HIDDEN_CAP: usize = 64;
/// A row missing from the engine for less than this is still the same instance if it returns.
pub const GRACE_MS: u64 = 400;
/// At least this many rows vanishing together in one poll, with nothing left, is a clear (an
/// area change or `RemoveAllEffects`), not expiry: nothing is learned from it.
pub const CLEAR_MIN: usize = 3;
/// Default entrance length.
pub const ENTER_MS: f32 = 260.0;
/// Arrival glow length.
pub const GLOW_MS: f32 = 900.0;
/// Default exit length (to the ghost, and from the ghost to nothing).
pub const EXIT_MS: f32 = 300.0;
/// Press squash length.
pub const PRESS_MS: f32 = 140.0;
/// Hover highlight time constant.
pub const HOVER_TAU_MS: f32 = 60.0;
/// Default reorder slide and scroll length.
pub const SLIDE_MS: f32 = 350.0;
/// Default period of the flashing pulse.
pub const FLASH_PERIOD_MS: f32 = 900.0;
/// Pulse a flashing row holds when the pulse is off (`pulse_ms == 0`).
pub const STEADY_PULSE: f32 = 0.5;
/// Alpha a lingering ghost settles at.
pub const GHOST_ALPHA: f32 = 0.4;
/// Text rows are this fraction of `row_h`, and at least `TEXT_LEAD` times the text size.
pub const TEXT_ROW: f32 = 0.7;
pub const TEXT_LEAD: f32 = 1.3;

/// Flag: the engine plays the "flashing" animation (the effect is about to end).
pub const EF_FLASHING: u32 = 1 << 0;
/// Flag: the model saw it arrive, so `age_ms` is its real age.
pub const EF_SINCE_KNOWN: u32 = 1 << 1;
/// Flag: the model saw the flashing start, so `flash_ms` is exact.
pub const EF_FLASH_START_SEEN: u32 = 1 << 2;
/// Flag: `remaining_ms`, `expected_ms` and `progress` come from observations.
pub const EF_HAS_ESTIMATE: u32 = 1 << 3;
/// Flag: the estimate comes from flash leads (it is flashing), not lifetimes.
pub const EF_EST_FROM_FLASH: u32 = 1 << 4;
/// Flag: older than any observed lifetime (or flash lead) of this icon.
pub const EF_OVERDUE: u32 = 1 << 5;
/// Flag: gone from the engine; a ghost lingering or fading out.
pub const EF_EXPIRED: u32 = 1 << 6;
/// Flag: missing from the engine for less than `GRACE_MS`.
pub const EF_GRACE: u32 = 1 << 7;
/// Flag: refreshed at least once (`refreshes` says how often).
pub const EF_REFRESHED: u32 = 1 << 8;
/// Flag: laid out and drawn this frame.
pub const EF_VISIBLE: u32 = 1 << 9;
/// Flag: left in a clear (see `CLEAR_MIN`).
pub const EF_CLEARED: u32 = 1 << 10;

/// Text slot: the effect's name (effecticons.2da StrRef, else Label).
pub const TEXT_NAME: usize = 0;
/// Text slot: the icon resref (effecticons.2da Icon).
pub const TEXT_ICON: usize = 1;
/// Text slots per row.
pub const TEXT_SLOTS: usize = 2;

/// Display mode (stable FFI ints).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum EfMode {
    /// A grid of icons.
    #[default]
    Icons = 0,
    /// Rows with icon, name and timings.
    List = 1,
    /// Rows with a remaining-time bar.
    Bars = 2,
    /// Compact text rows.
    Text = 3,
}

impl EfMode {
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::List,
            2 => Self::Bars,
            3 => Self::Text,
            _ => Self::Icons,
        }
    }

    const fn rows(self) -> bool {
        !matches!(self, Self::Icons)
    }
}

/// Sort order (stable FFI ints).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum EfSort {
    /// Oldest first.
    #[default]
    Arrival = 0,
    /// Newest first.
    NewestFirst = 1,
    /// By the host's name key, then arrival.
    Name = 2,
    /// Least estimated time left first, then flashing ones, then the rest by arrival.
    ExpiringFirst = 3,
}

impl EfSort {
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::NewestFirst,
            2 => Self::Name,
            3 => Self::ExpiringFirst,
            _ => Self::Arrival,
        }
    }
}

/// One engine effect button as the host read it.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct EfSample {
    /// effecticons.2da row (the button's id).
    pub icon_id: u32,
    /// Non-zero when the button plays the "flashing" animation.
    pub flashing: u8,
    pub _pad: [u8; 3],
    /// Name order key (`name_sort_key` of the effect's name); used by `EfSort::Name`.
    pub sort_key: u32,
}

/// Layout parameters, in pixels at the panel's scale.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct EfLayout {
    /// `EfMode` as an int.
    pub mode: u32,
    /// `EfSort` as an int.
    pub sort: u32,
    /// `Direction` as an int.
    pub direction: u32,
    /// Icon cell edge.
    pub cell_px: f32,
    /// List / Bars row height (Text rows are `TEXT_ROW` of it).
    pub row_h: f32,
    pub gap: f32,
    /// Row width in the row modes.
    pub width: f32,
    /// Rows per line before a new line starts (0 = one line): icon lines stack on the cross axis,
    /// row-mode lines are columns side by side.
    pub wrap: u32,
    /// Live rows in view at most (0 = no cap); `overflow` says what happens to the rest.
    pub max_visible: u32,
    /// How long an expired icon lingers as a ghost (0 = it just fades).
    pub linger_ms: u32,
    /// `Overflow` as an int.
    pub overflow: u32,
    /// `AnimStyle` as an int.
    pub anim_style: u32,
    /// Entrance length in ms (before `ui.motion`).
    pub enter_ms: f32,
    /// Exit length in ms (to the ghost, and from the ghost to nothing).
    pub exit_ms: f32,
    /// Reorder slide and scroll length in ms.
    pub slide_ms: f32,
    /// Period of the expiring pulse in ms; 0 holds it steady at `STEADY_PULSE`.
    pub pulse_ms: f32,
    /// Text size in px: Text rows are at least `TEXT_LEAD` of it, and it sizes the page indicator.
    pub text_px: f32,
    /// Space the rows and their strip may fill: min x, min y, max x, max y relative to the anchor
    /// (the screen, short of the quickbar, less the panel's own frame). An axis whose max is not
    /// past its min has no limit, so the zero default fits anything.
    pub room: [f32; 4],
    pub _pad: u32,
}

impl EfLayout {
    pub const DEFAULT: Self = Self {
        mode: EfMode::Icons as u32,
        sort: EfSort::Arrival as u32,
        direction: DEFAULT_DIRECTION as u32,
        cell_px: DEFAULT_ICON_PX,
        row_h: 35.0,
        gap: 3.0,
        width: 220.0,
        wrap: 8,
        max_visible: 0,
        linger_ms: 2000,
        overflow: Overflow::Grow as u32,
        anim_style: AnimStyle::Pop as u32,
        enter_ms: ENTER_MS,
        exit_ms: EXIT_MS,
        slide_ms: SLIDE_MS,
        pulse_ms: FLASH_PERIOD_MS,
        text_px: 14.0,
        room: [0.0; 4],
        _pad: 0,
    };
}

impl Default for EfLayout {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// One row of a snapshot. The host fills `text`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct EfRow {
    pub id: u32,
    pub icon_id: u32,
    /// `EF_*` bits.
    pub flags: u32,
    pub sort_key: u32,
    /// Since it arrived or was last refreshed (valid as a real age with `EF_SINCE_KNOWN`).
    pub age_ms: u32,
    /// Since the model first saw it.
    pub seen_ms: u32,
    /// Since it started flashing (0 when not flashing).
    pub flash_ms: u32,
    pub refreshes: u32,
    /// Estimated time left; valid with `EF_HAS_ESTIMATE`.
    pub remaining_ms: u32,
    /// Mean observed lifetime (or flash lead with `EF_EST_FROM_FLASH`); 0 = never observed.
    pub expected_ms: u32,
    /// Observations behind `expected_ms`.
    pub samples: u32,
    /// Time left as a fraction of `expected_ms`, 1 = fresh, 0 = due; 0 without an estimate.
    pub progress: f32,
    /// Eased rect relative to the panel anchor: x, y, w, h.
    pub rect: [f32; 4],
    pub alpha: f32,
    pub scale: f32,
    /// Arrival glow, 0..=1.
    pub glow: f32,
    /// Flashing pulse, 0..=1 (0 when not flashing).
    pub pulse: f32,
    pub hover: f32,
    pub press: f32,
    /// `TEXT_*` slots into the snapshot's string buffer (host).
    pub text: [TextSpan; TEXT_SLOTS],
}

/// Snapshot summary.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct EfFrame {
    pub rows: u32,
    /// Present (or in grace) rows, hidden ones included.
    pub live: u32,
    /// Present rows the hidden set keeps out of the layout.
    pub hidden: u32,
    /// Live rows past `max_visible`.
    pub overflow: u32,
    /// Expired rows still drawn.
    pub ghosts: u32,
    /// Samples that found no free slot since the last reset.
    pub dropped: u32,
    /// Extent of the laid-out rows relative to the anchor: min x, min y, max x, max y.
    pub bounds: [f32; 4],
    /// Where the "+N more" badge goes (zero size when `overflow == 0`).
    pub more_rect: [f32; 4],
    /// Page shown, from 0 (Pages overflow).
    pub page: u32,
    /// Pages there are (1 when nothing pages).
    pub pages: u32,
    /// Eased scroll in units (FadeScroll and Pages).
    pub scroll: f32,
    /// Furthest scroll; 0 when nothing scrolls.
    pub scroll_max: f32,
    /// Where the page indicator goes (zero size unless paging).
    pub pager_rect: [f32; 4],
    /// The window rows are cut to when the panel scrolls or pages: x, y, w, h (zero size otherwise).
    pub clip: [f32; 4],
}

/// Detail of one row for a tooltip.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct EfDetail {
    pub row: EfRow,
    /// Observed lifetimes of this icon.
    pub lifetime: DurationStats,
    /// Observed flash leads (flashing start to expiry) of this icon.
    pub flash_lead: DurationStats,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum State {
    Free,
    Present,
    Grace,
    Ghost,
}

#[derive(Copy, Clone, Debug)]
struct Entry {
    state: State,
    id: u32,
    icon_id: u32,
    sort_key: u32,
    seq: u32,
    first_seen: u64,
    baseline: u64,
    since_known: bool,
    flashing: bool,
    flash_since: u64,
    flash_seen_start: bool,
    refreshes: u32,
    missing_since: u64,
    clear_candidate: bool,
    cleared: bool,
    gone_at: u64,
    seen: bool,
    hidden: bool,
    /// Scroll unit (line, or row on a single line) it was laid out in.
    unit: u16,
    // animation
    placed: bool,
    visible: bool,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    tx: f32,
    ty: f32,
    w: f32,
    h: f32,
    enter: f32,
    glow: f32,
    exit_t: f32,
    ghost_ms: f32,
    fade_t: f32,
    press: f32,
    hover: f32,
}

impl Entry {
    const EMPTY: Self = Self {
        state: State::Free,
        id: 0,
        icon_id: 0,
        sort_key: 0,
        seq: 0,
        first_seen: 0,
        baseline: 0,
        since_known: false,
        flashing: false,
        flash_since: 0,
        flash_seen_start: false,
        refreshes: 0,
        missing_since: 0,
        clear_candidate: false,
        cleared: false,
        gone_at: 0,
        seen: false,
        hidden: false,
        unit: 0,
        placed: false,
        visible: false,
        x: 0.0,
        y: 0.0,
        vx: 0.0,
        vy: 0.0,
        tx: 0.0,
        ty: 0.0,
        w: 0.0,
        h: 0.0,
        enter: 0.0,
        glow: 0.0,
        exit_t: 0.0,
        ghost_ms: 0.0,
        fade_t: 0.0,
        press: 0.0,
        hover: 0.0,
    };

    fn live(&self) -> bool {
        matches!(self.state, State::Present | State::Grace)
    }
}

#[derive(Copy, Clone, Debug)]
struct Learned {
    used: bool,
    icon_id: u32,
    touched: u64,
    lifetime: DurationStats,
    lead: DurationStats,
}

impl Learned {
    const EMPTY: Self =
        Self { used: false, icon_id: 0, touched: 0, lifetime: DurationStats::EMPTY, lead: DurationStats::EMPTY };
}

/// Estimate for one entry.
#[derive(Copy, Clone, Debug, Default)]
struct Estimate {
    remaining: u32,
    expected: u32,
    samples: u32,
    from_flash: bool,
    overdue: bool,
}

/// The active effects model. Fixed capacity: it allocates nothing.
pub struct EffectsModel {
    entries: [Entry; EFFECT_CAP],
    learned: [Learned; LEARN_CAP],
    hidden: [u32; HIDDEN_CAP],
    hidden_len: usize,
    next_id: u32,
    seq: u32,
    now: u64,
    touch: u64,
    primed: bool,
    hover_id: u32,
    dropped: u32,
    layout: EfLayout,
    overflow: u32,
    more_rect: [f32; 4],
    pager_rect: [f32; 4],
    view: Viewport,
    track: UnitTrack<{ EFFECT_CAP + 1 }>,
    /// Rows grow toward negative coordinates along the main axis, which is y when `main_y`.
    main_neg: bool,
    main_y: bool,
}

impl Default for EffectsModel {
    fn default() -> Self {
        Self::new()
    }
}

impl EffectsModel {
    pub const fn new() -> Self {
        Self {
            entries: [Entry::EMPTY; EFFECT_CAP],
            learned: [Learned::EMPTY; LEARN_CAP],
            hidden: [0; HIDDEN_CAP],
            hidden_len: 0,
            next_id: 1,
            seq: 0,
            now: 0,
            touch: 0,
            primed: false,
            hover_id: 0,
            dropped: 0,
            layout: EfLayout::DEFAULT,
            overflow: 0,
            more_rect: [0.0; 4],
            pager_rect: [0.0; 4],
            view: Viewport::NEW,
            track: UnitTrack::NEW,
            main_neg: false,
            main_y: false,
        }
    }

    /// Forget every row (leaving the game). The next non-empty poll counts as already running
    /// (`EF_SINCE_KNOWN` off). Learned statistics and the hidden set survive.
    pub fn reset(&mut self) {
        self.entries = [Entry::EMPTY; EFFECT_CAP];
        self.primed = false;
        self.hover_id = 0;
        self.dropped = 0;
        self.overflow = 0;
        self.more_rect = [0.0; 4];
        self.pager_rect = [0.0; 4];
        self.view = Viewport::NEW;
    }

    /// Treat the next poll's rows as arrivals seen (`EF_SINCE_KNOWN`), as if an empty table had
    /// already been polled. The scripted preview starts every loop this way.
    pub fn mark_primed(&mut self) {
        self.primed = true;
    }

    /// Forget learned statistics too.
    pub fn forget_learned(&mut self) {
        self.learned = [Learned::EMPTY; LEARN_CAP];
    }

    /// Set the hidden icon ids from a comma (or space) separated list of decimal ids. Tokens that
    /// are not numbers are skipped; ids past `HIDDEN_CAP` are ignored. Returns the ids kept.
    pub fn set_hidden(&mut self, list: &[u8]) -> usize {
        self.hidden_len = 0;
        let mut acc: Option<u32> = None;
        let mut bad = false;
        for &c in list.iter().chain(core::iter::once(&b',')) {
            match c {
                b'0'..=b'9' => {
                    let d = (c - b'0') as u32;
                    acc = match acc.unwrap_or(0).checked_mul(10).and_then(|v| v.checked_add(d)) {
                        Some(v) => Some(v),
                        None => {
                            bad = true;
                            Some(0)
                        }
                    };
                }
                b',' | b' ' | b';' | b'\t' | b'\n' | b'\r' => {
                    if let Some(v) = acc.take()
                        && !bad
                        && self.hidden_len < HIDDEN_CAP
                        && !self.hidden[..self.hidden_len].contains(&v)
                    {
                        self.hidden[self.hidden_len] = v;
                        self.hidden_len += 1;
                    }
                    bad = false;
                }
                _ => bad = true,
            }
        }
        let n = self.hidden_len;
        for i in 0..EFFECT_CAP {
            let id = self.entries[i].icon_id;
            self.entries[i].hidden = self.is_hidden(id);
        }
        n
    }

    /// The hidden ids, in the order given.
    pub fn hidden_ids(&self) -> &[u32] {
        &self.hidden[..self.hidden_len]
    }

    pub fn is_hidden(&self, icon_id: u32) -> bool {
        self.hidden[..self.hidden_len].contains(&icon_id)
    }

    /// Present (or in grace) rows.
    pub fn live_count(&self) -> usize {
        self.entries.iter().filter(|e| e.live()).count()
    }

    pub fn now_ms(&self) -> u64 {
        self.now
    }

    /// Diff one poll of the engine's effect buttons, in engine order (newest first), at `now_ms`.
    pub fn ingest(&mut self, samples: &[EfSample], now_ms: u64) {
        self.now = now_ms;
        let first = !self.primed && !samples.is_empty();
        if first {
            self.primed = true;
        }
        let present_before = self.entries.iter().filter(|e| e.state == State::Present).count();
        for e in self.entries.iter_mut() {
            e.seen = false;
        }
        // Oldest first, so the k-th copy of an icon matches the k-th oldest live row of it.
        for s in samples.iter().rev() {
            let mut hit: Option<usize> = None;
            for (i, e) in self.entries.iter().enumerate() {
                if e.live() && !e.seen && e.icon_id == s.icon_id && hit.is_none_or(|h| e.seq < self.entries[h].seq)
                {
                    hit = Some(i);
                }
            }
            let flashing = s.flashing != 0;
            let idx = match hit {
                Some(i) => i,
                None => match self.alloc() {
                    Some(i) => {
                        let id = self.next_id;
                        self.next_id = self.next_id.wrapping_add(1).max(1);
                        self.seq = self.seq.wrapping_add(1);
                        let hidden = self.is_hidden(s.icon_id);
                        self.entries[i] = Entry {
                            state: State::Present,
                            id,
                            icon_id: s.icon_id,
                            seq: self.seq,
                            first_seen: now_ms,
                            baseline: now_ms,
                            since_known: !first,
                            flashing,
                            flash_since: now_ms,
                            // Arriving already flashing: the start may predate us unless we saw it arrive.
                            flash_seen_start: flashing && !first,
                            hidden,
                            ..Entry::EMPTY
                        };
                        i
                    }
                    None => {
                        self.dropped = self.dropped.saturating_add(1);
                        continue;
                    }
                },
            };
            let e = &mut self.entries[idx];
            e.seen = true;
            e.sort_key = s.sort_key;
            e.state = State::Present;
            e.clear_candidate = false;
            if flashing && !e.flashing {
                e.flashing = true;
                e.flash_since = now_ms;
                e.flash_seen_start = true;
            } else if !flashing && e.flashing {
                // Nothing un-flashes a button: a new one replaced it. A refresh.
                e.flashing = false;
                e.flash_seen_start = false;
                e.refreshes = e.refreshes.saturating_add(1);
                e.baseline = now_ms;
                e.glow = 1.0;
                e.enter = 0.0;
            }
        }
        // Rows that just went missing.
        let newly_missing =
            self.entries.iter().filter(|e| e.state == State::Present && !e.seen).count();
        let cleared = newly_missing >= CLEAR_MIN && newly_missing == present_before;
        for e in self.entries.iter_mut() {
            if e.state == State::Present && !e.seen {
                e.state = State::Grace;
                e.missing_since = now_ms;
                e.clear_candidate = cleared;
            }
        }
        // Grace ran out: expired.
        for i in 0..EFFECT_CAP {
            let e = self.entries[i];
            if e.state != State::Grace || now_ms.saturating_sub(e.missing_since) < GRACE_MS {
                continue;
            }
            if !e.clear_candidate {
                let life = e.missing_since.saturating_sub(e.baseline);
                let lead = e.missing_since.saturating_sub(e.flash_since);
                let learn_life = e.since_known || e.refreshes > 0;
                let learn_lead = e.flashing && e.flash_seen_start;
                if learn_life || learn_lead {
                    self.learn(e.icon_id, learn_life.then_some(clamp_ms(life)), learn_lead.then_some(clamp_ms(lead)));
                }
            }
            let m = &mut self.entries[i];
            m.state = State::Ghost;
            m.gone_at = e.missing_since;
            m.cleared = e.clear_candidate;
            m.exit_t = 0.0;
            m.ghost_ms = 0.0;
            m.fade_t = 0.0;
            if self.hover_id == m.id {
                self.hover_id = 0;
            }
        }
    }

    fn alloc(&mut self) -> Option<usize> {
        if let Some(i) = self.entries.iter().position(|e| e.state == State::Free) {
            return Some(i);
        }
        let mut best: Option<usize> = None;
        for (i, e) in self.entries.iter().enumerate() {
            if e.state == State::Ghost && best.is_none_or(|b| e.gone_at < self.entries[b].gone_at) {
                best = Some(i);
            }
        }
        best
    }

    fn learn(&mut self, icon_id: u32, life: Option<u32>, lead: Option<u32>) {
        self.touch += 1;
        let touch = self.touch;
        let slot = match self.learned.iter().position(|l| l.used && l.icon_id == icon_id) {
            Some(i) => i,
            None => {
                let i = match self.learned.iter().position(|l| !l.used) {
                    Some(i) => i,
                    None => {
                        let mut oldest = 0;
                        for (i, l) in self.learned.iter().enumerate() {
                            if l.touched < self.learned[oldest].touched {
                                oldest = i;
                            }
                        }
                        oldest
                    }
                };
                self.learned[i] = Learned { used: true, icon_id, ..Learned::EMPTY };
                i
            }
        };
        let l = &mut self.learned[slot];
        l.touched = touch;
        if let Some(ms) = life {
            l.lifetime.add(ms);
        }
        if let Some(ms) = lead {
            l.lead.add(ms);
        }
    }

    /// Seed observations (tests, or a host restoring what it learned).
    pub fn learn_observation(&mut self, icon_id: u32, lifetime_ms: Option<u32>, flash_lead_ms: Option<u32>) {
        self.learn(icon_id, lifetime_ms, flash_lead_ms);
    }

    /// Observed lifetimes and flash leads of an icon (`count == 0` = none).
    pub fn learned(&self, icon_id: u32) -> (DurationStats, DurationStats) {
        self.learned
            .iter()
            .find(|l| l.used && l.icon_id == icon_id)
            .map(|l| (l.lifetime, l.lead))
            .unwrap_or((DurationStats::EMPTY, DurationStats::EMPTY))
    }

    fn estimate(&self, e: &Entry) -> Option<Estimate> {
        if !e.live() {
            return None;
        }
        let (life, lead) = self.learned(e.icon_id);
        let now = if e.state == State::Grace { e.missing_since } else { self.now };
        if e.flashing && lead.count > 0 {
            let el = now.saturating_sub(e.flash_since);
            let mean = lead.mean_ms() as u64;
            return Some(Estimate {
                remaining: clamp_ms(mean.saturating_sub(el)),
                expected: lead.mean_ms(),
                samples: lead.count,
                from_flash: true,
                overdue: e.flash_seen_start && el > lead.max_ms as u64,
            });
        }
        if (e.since_known || e.refreshes > 0) && life.count > 0 {
            let el = now.saturating_sub(e.baseline);
            let mean = life.mean_ms() as u64;
            return Some(Estimate {
                remaining: clamp_ms(mean.saturating_sub(el)),
                expected: life.mean_ms(),
                samples: life.count,
                from_flash: false,
                overdue: el > life.max_ms as u64,
            });
        }
        None
    }

    /// Hover a row (0 = none).
    pub fn set_hover(&mut self, id: u32) {
        self.hover_id = if self.find_live(id).is_some() { id } else { 0 };
    }

    pub fn hover_id(&self) -> u32 {
        self.hover_id
    }

    /// Squash a row as pressed; returns its icon id (what a click sends), or `None`.
    pub fn press(&mut self, id: u32) -> Option<u32> {
        let i = self.find_live(id)?;
        self.entries[i].press = 1.0;
        Some(self.entries[i].icon_id)
    }

    fn find_live(&self, id: u32) -> Option<usize> {
        if id == 0 {
            return None;
        }
        self.entries.iter().position(|e| e.live() && e.id == id)
    }

    /// Order key: smaller sorts first.
    fn key(&self, e: &Entry, sort: EfSort) -> (u8, u64, u64) {
        if e.state == State::Ghost {
            return (9, e.gone_at, e.seq as u64);
        }
        match sort {
            EfSort::Arrival => (0, e.seq as u64, 0),
            EfSort::NewestFirst => (0, u32::MAX as u64 - e.seq as u64, 0),
            EfSort::Name => (0, e.sort_key as u64, e.seq as u64),
            EfSort::ExpiringFirst => match self.estimate(e) {
                Some(est) => (0, est.remaining as u64, e.seq as u64),
                None if e.flashing => (1, e.flash_since, e.seq as u64),
                None => (2, e.seq as u64, 0),
            },
        }
    }

    /// Indices of drawn entries (live and not hidden, then ghosts) in display order.
    fn ordered(&self, sort: EfSort, out: &mut [u8; EFFECT_CAP]) -> usize {
        let mut n = 0;
        for (i, e) in self.entries.iter().enumerate() {
            if (e.live() || e.state == State::Ghost) && !e.hidden {
                out[n] = i as u8;
                n += 1;
            }
        }
        for a in 1..n {
            let mut b = a;
            while b > 0
                && self.key(&self.entries[out[b - 1] as usize], sort) > self.key(&self.entries[out[b] as usize], sort)
            {
                out.swap(b - 1, b);
                b -= 1;
            }
        }
        n
    }

    /// Lay the rows out in content space (targets; first placement snaps), and remember the
    /// linger time. The scroll window shifts rows when they are drawn.
    pub fn layout(&mut self, p: &EfLayout) {
        self.layout = *p;
        let mode = EfMode::from_u32(p.mode);
        let sort = EfSort::from_u32(p.sort);
        let dir = Direction::from_u32(p.direction);
        let cell = max_f32(p.cell_px, 1.0);
        let gap = max_f32(p.gap, 0.0);
        let row_h = if mode == EfMode::Text {
            max_f32(max_f32(p.row_h, 1.0) * TEXT_ROW, p.text_px * TEXT_LEAD)
        } else {
            max_f32(p.row_h, 1.0)
        };
        let width = max_f32(p.width, cell);
        let mut idx = [0u8; EFFECT_CAP];
        let n = self.ordered(sort, &mut idx);
        let live_drawn = idx[..n].iter().filter(|&&i| self.entries[i as usize].live()).count();
        let over = Overflow::from_u32(p.overflow);
        let wrap = p.wrap;
        let rows_mode = mode.rows();
        let rows_neg = matches!(dir, Direction::Up | Direction::Left);
        let (main_y, main_neg) = if rows_mode { (true, rows_neg) } else { (!dir.horizontal(), dir.negative()) };
        self.main_y = main_y;
        self.main_neg = main_neg;
        let (w, h) = if rows_mode { (width, row_h) } else { (cell, cell) };
        let (item_main, item_cross) = if main_y { (h, w) } else { (w, h) };
        let step = item_main + gap;
        let line_pitch = item_cross + gap;
        let item = if rows_mode { row_h } else { cell };
        // The room: a line runs along the main axis, lines stack on the positive cross axis, and the
        // strip (page indicator or badge) takes its height from whichever of them is vertical.
        let main_reach = reach(p.room, main_y, main_neg);
        let cross_reach = reach(p.room, !main_y, false);
        let strip = strip_h(item, p.text_px) + gap;
        let fit_in = |m: f32, c: f32| Fit { per_line: fit_count(m, item_main, gap), lines: fit_count(c, item_cross, gap) };
        let fit = fit_in(main_reach, cross_reach);
        let fit_strip = if main_y { fit_in(main_reach - strip, cross_reach) } else { fit_in(main_reach, cross_reach - strip) };
        // Count and Grow cap live rows (the badge counts those) and ghosts take what room is left; a
        // window scrolls over every drawn row.
        let flow = if matches!(over, Overflow::Count | Overflow::Grow) {
            let f = plan_fit(live_drawn as u32, wrap, p.max_visible, over, fit, fit_strip);
            let laid = (n as u32).min(f.chunk);
            let u = units_in(laid, f.wrap, f.chunk);
            Flow { laid, units_total: u, units_vis: u, ..f }
        } else {
            plan_fit(n as u32, wrap, p.max_visible, over, fit, fit_strip)
        };
        self.view.set_flow(flow);
        self.overflow = flow.hidden;
        let (axis_y, axis_neg) = if flow.wrap > 0 { (!main_y, false) } else { (main_y, main_neg) };
        self.track.reset(axis_y, axis_neg);
        let pitch = if flow.wrap > 0 { line_pitch } else { step };
        let slot = |k: u32| -> [f32; 4] {
            let (line, j) = flow.slot(k);
            let m = along(main_neg, j as f32 * step, item_main);
            let cross = line as f32 * line_pitch;
            if main_y { [cross, m, w, h] } else { [m, cross, w, h] }
        };
        let mut k = 0u32;
        for &ix in &idx[..n] {
            if k >= flow.laid {
                self.entries[ix as usize].visible = false;
                continue;
            }
            let r = slot(k);
            let u = flow.unit(k);
            self.track.start(u as usize, u as f32 * pitch);
            k += 1;
            let e = &mut self.entries[ix as usize];
            e.visible = true;
            e.unit = u as u16;
            e.tx = r[0];
            e.ty = r[1];
            e.w = r[2];
            e.h = r[3];
            if !e.placed {
                e.placed = true;
                e.x = r[0];
                e.y = r[1];
                e.vx = 0.0;
                e.vy = 0.0;
            }
        }
        self.track.end(flow.units_total as f32 * pitch);
        // Hidden rows are not drawn.
        for e in self.entries.iter_mut().filter(|e| e.hidden) {
            e.visible = false;
        }
        // The page indicator or the badge: a strip under the whole block (over it when the rows grow up).
        let left = !main_y && main_neg;
        let paged = self.view.pages() > 1;
        let strip = if paged || self.overflow > 0 {
            strip_place(self.window_bounds(), main_y && main_neg, left, item, p.text_px, gap)
        } else {
            [0.0; 4]
        };
        self.pager_rect = if paged { strip } else { [0.0; 4] };
        self.more_rect = if self.overflow > 0 { badge_place(strip, p.text_px, left) } else { [0.0; 4] };
    }

    /// Extent of the rows the scroll window shows at once (min x, min y, max x, max y), in
    /// content space; zero when nothing is laid out.
    fn window_bounds(&self) -> [f32; 4] {
        let vis = self.view.flow.units_vis;
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for e in self.entries.iter().filter(|e| e.state != State::Free && e.visible && (e.unit as u32) < vis) {
            grow(&mut b, [e.tx, e.ty, e.w, e.h]);
        }
        if b[0] <= b[2] { b } else { [0.0; 4] }
    }

    /// Wheel `notches` over the panel (positive = toward later rows). False when the panel does
    /// not scroll, so the wheel goes on to the game.
    pub fn wheel(&mut self, notches: f32) -> bool {
        self.view.wheel(notches)
    }

    /// Turn `delta` pages (Pages overflow); false when nothing pages.
    pub fn page_by(&mut self, delta: i32) -> bool {
        self.view.page_by(delta)
    }

    /// Advance animations by `dt_ms`; `motion` 1 = authored speed, 0 = snap.
    pub fn tick(&mut self, dt_ms: f32, motion: f32) {
        let dt = max_f32(dt_ms, 0.0);
        let snap = !(motion > 0.0);
        let p = self.layout;
        let linger = p.linger_ms as f32;
        let hover_id = self.hover_id;
        let style = AnimStyle::from_u32(p.anim_style);
        let (enter_ms, exit_ms) = (style_ms(style, p.enter_ms), style_ms(style, p.exit_ms));
        let slide = slide_smooth_s(p.slide_ms) * motion;
        self.view.tick(dt, p.slide_ms, motion);
        for e in self.entries.iter_mut() {
            if e.state == State::Free {
                continue;
            }
            if snap || !(slide > 0.0) {
                e.x = e.tx;
                e.y = e.ty;
                e.vx = 0.0;
                e.vy = 0.0;
            } else {
                let (x, vx) = smooth_cd(e.x, e.vx, e.tx, dt / 1000.0, slide);
                let (y, vy) = smooth_cd(e.y, e.vy, e.ty, dt / 1000.0, slide);
                e.x = x;
                e.vx = vx;
                e.y = y;
                e.vy = vy;
            }
            e.enter = advance(e.enter, dt, enter_ms, motion);
            e.glow = if snap { 0.0 } else { max_f32(0.0, e.glow - dt / (GLOW_MS * motion)) };
            e.press = if snap { 0.0 } else { max_f32(0.0, e.press - dt / (PRESS_MS * motion)) };
            let hov = if e.live() && e.id == hover_id { 1.0 } else { 0.0 };
            e.hover = if snap { hov } else { approach(e.hover, hov, dt, HOVER_TAU_MS * motion) };
            if e.state == State::Ghost {
                e.exit_t = advance(e.exit_t, dt, exit_ms, motion);
                let lingers = linger > 0.0 && !e.cleared;
                if lingers {
                    e.ghost_ms += dt;
                    if e.ghost_ms >= linger {
                        e.fade_t = advance(e.fade_t, dt, exit_ms, motion);
                    }
                }
                let done = if lingers { e.fade_t >= 1.0 } else { e.exit_t >= 1.0 };
                if done {
                    *e = Entry::EMPTY;
                }
            }
        }
    }

    fn row_of(&self, e: &Entry) -> EfRow {
        let now = self.now;
        let at = if e.state == State::Ghost {
            e.gone_at
        } else if e.state == State::Grace {
            e.missing_since
        } else {
            now
        };
        let mut flags = 0u32;
        if e.flashing {
            flags |= EF_FLASHING;
        }
        if e.since_known {
            flags |= EF_SINCE_KNOWN;
        }
        if e.flashing && e.flash_seen_start {
            flags |= EF_FLASH_START_SEEN;
        }
        if e.refreshes > 0 {
            flags |= EF_REFRESHED;
        }
        if e.state == State::Ghost {
            flags |= EF_EXPIRED;
        }
        if e.state == State::Grace {
            flags |= EF_GRACE;
        }
        if e.cleared {
            flags |= EF_CLEARED;
        }
        if e.visible {
            flags |= EF_VISIBLE;
        }
        let (remaining, expected, samples, progress) = match self.estimate(e) {
            Some(est) => {
                flags |= EF_HAS_ESTIMATE;
                if est.from_flash {
                    flags |= EF_EST_FROM_FLASH;
                }
                if est.overdue {
                    flags |= EF_OVERDUE;
                }
                let p = if est.expected > 0 { est.remaining as f32 / est.expected as f32 } else { 0.0 };
                (est.remaining, est.expected, est.samples, clamp_f32(p, 0.0, 1.0))
            }
            None => (0, 0, 0, 0.0),
        };
        let pulse = if e.flashing && e.live() { pulse_at(now.saturating_sub(e.flash_since), self.layout.pulse_ms) } else { 0.0 };
        let style = AnimStyle::from_u32(self.layout.anim_style);
        let look = enter_look(style, e.enter);
        let mut alpha = look.alpha;
        let mut offset = look.offset;
        let mut scale = look.scale * (1.0 + 0.06 * e.hover) * (1.0 - 0.08 * e.press);
        if e.state == State::Ghost {
            if self.layout.linger_ms > 0 && !e.cleared {
                // Settle at the ghost alpha, linger, then leave in the chosen style.
                let k = cubic_out(e.exit_t);
                alpha *= 1.0 - k * (1.0 - GHOST_ALPHA);
                if style == AnimStyle::Pop {
                    scale *= 1.0 - 0.1 * k;
                }
                if e.fade_t > 0.0 {
                    let out = exit_look(style, e.fade_t);
                    alpha *= out.alpha;
                    scale *= out.scale;
                    offset += out.offset;
                }
            } else {
                let out = exit_look(style, e.exit_t);
                alpha *= out.alpha;
                scale *= out.scale;
                offset += out.offset;
            }
        }
        if !e.visible {
            alpha = 0.0;
        }
        alpha *= self.view.unit_alpha(e.unit as u32);
        let along_main = offset * if self.main_y { e.h } else { e.w } * if self.main_neg { -1.0 } else { 1.0 };
        let [sx, sy] = self.track.shift(self.view.scroll);
        let (ox, oy) = if self.main_y { (0.0, along_main) } else { (along_main, 0.0) };
        EfRow {
            id: e.id,
            icon_id: e.icon_id,
            flags,
            sort_key: e.sort_key,
            age_ms: clamp_ms(at.saturating_sub(e.baseline)),
            seen_ms: clamp_ms(at.saturating_sub(e.first_seen)),
            flash_ms: if e.flashing { clamp_ms(at.saturating_sub(e.flash_since)) } else { 0 },
            refreshes: e.refreshes,
            remaining_ms: remaining,
            expected_ms: expected,
            samples,
            progress,
            rect: [e.x + sx + ox, e.y + sy + oy, e.w, e.h],
            alpha: clamp_f32(alpha, 0.0, 1.0),
            scale: max_f32(scale, 0.0),
            glow: e.glow,
            pulse,
            hover: e.hover,
            press: e.press,
            text: [TextSpan::default(); TEXT_SLOTS],
        }
    }

    /// Write the drawn rows in display order (live, then ghosts). Hidden rows are left out.
    pub fn rows(&self, out: &mut [EfRow]) -> EfFrame {
        let v = &self.view;
        let mut f = EfFrame {
            overflow: self.overflow,
            more_rect: self.more_rect,
            dropped: self.dropped,
            page: v.page,
            pages: v.pages(),
            scroll: v.scroll,
            scroll_max: if v.scrollable() { scroll_max(v.flow.units_total, v.flow.units_vis) } else { 0.0 },
            pager_rect: self.pager_rect,
            clip: window_clip(self.window_bounds(), v.pages() > 1 || v.scrollable()),
            ..EfFrame::default()
        };
        let vis = v.flow.units_vis;
        let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let mut idx = [0u8; EFFECT_CAP];
        let n = self.ordered(EfSort::from_u32(self.layout.sort), &mut idx);
        f.live = self.entries.iter().filter(|e| e.live()).count() as u32;
        f.hidden = self.entries.iter().filter(|e| e.live() && e.hidden).count() as u32;
        let mut w = 0usize;
        for &ix in &idx[..n] {
            if w >= out.len() {
                break;
            }
            let e = &self.entries[ix as usize];
            if e.state == State::Ghost {
                f.ghosts += 1;
            }
            // The window: rows at their content place, as the first units of the scroll show them.
            if e.visible && (e.unit as u32) < vis {
                grow(&mut bounds, [e.tx, e.ty, e.w, e.h]);
            }
            out[w] = self.row_of(e);
            w += 1;
        }
        if self.overflow > 0 {
            grow(&mut bounds, self.more_rect);
        }
        if self.pager_rect[2] > 0.0 {
            grow(&mut bounds, self.pager_rect);
        }
        f.rows = w as u32;
        f.bounds = if bounds[0] <= bounds[2] { bounds } else { [0.0; 4] };
        f
    }

    /// Detail of a drawn row by id.
    pub fn detail(&self, id: u32) -> Option<EfDetail> {
        let e = self.entries.iter().find(|e| e.state != State::Free && e.id == id)?;
        let (lifetime, flash_lead) = self.learned(e.icon_id);
        Some(EfDetail { row: self.row_of(e), lifetime, flash_lead })
    }

    /// The live visible row under a point (anchor-relative), 0 for none. The page indicator's
    /// halves answer `HIT_PAGE_PREV` / `HIT_PAGE_NEXT`; rows scrolled out of the window take no click.
    pub fn hit_test(&self, x: f32, y: f32) -> u32 {
        let pager = pager_hit(self.pager_rect, x, y);
        if pager != 0 {
            return pager;
        }
        let [sx, sy] = self.track.shift(self.view.scroll);
        for e in self.entries.iter() {
            if e.live() && e.visible && self.view.takes_hit(e.unit as u32) && rect_contains([e.x + sx, e.y + sy, e.w, e.h], x, y) {
                return e.id;
            }
        }
        0
    }
}

/// Order key of a name: its first four bytes, ASCII-lowercased, big-endian. Sorting by it sorts
/// by the name's first four letters.
pub fn name_sort_key(name: &[u8]) -> u32 {
    let mut k = 0u32;
    for i in 0..4 {
        let c = name.get(i).copied().unwrap_or(0).to_ascii_lowercase();
        k = (k << 8) | c as u32;
    }
    k
}

/// The expiring pulse `since_ms` into flashing, at `period_ms` (0 = steady).
pub fn pulse_at(since_ms: u64, period_ms: f32) -> f32 {
    if !(period_ms > 0.0) {
        return STEADY_PULSE;
    }
    let t = since_ms as f32 / period_ms;
    0.5 + 0.5 * sin_f32(t * core::f32::consts::TAU)
}

/// Widen `b` (min x, min y, max x, max y) to hold rect `r`.
fn grow(b: &mut [f32; 4], r: [f32; 4]) {
    b[0] = min_f32(b[0], r[0]);
    b[1] = min_f32(b[1], r[1]);
    b[2] = max_f32(b[2], r[0] + r[2]);
    b[3] = max_f32(b[3], r[1] + r[3]);
}

fn clamp_ms(ms: u64) -> u32 {
    ms.min(u32::MAX as u64) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(icon: u32, flashing: bool) -> EfSample {
        EfSample { icon_id: icon, flashing: flashing as u8, _pad: [0; 3], sort_key: 0 }
    }

    fn rows(m: &EffectsModel) -> ([EfRow; 64], EfFrame) {
        let mut out = [EfRow::default(); 64];
        let f = m.rows(&mut out);
        (out, f)
    }

    /// A primed model: one icon seen at t=0 so later arrivals are `since_known`.
    fn primed() -> EffectsModel {
        let mut m = EffectsModel::new();
        m.ingest(&[s(999, false)], 0);
        m
    }

    #[test]
    fn first_poll_is_not_since_known_later_ones_are() {
        let mut m = EffectsModel::new();
        m.ingest(&[s(1, false)], 0);
        m.ingest(&[s(2, false), s(1, false)], 100);
        m.layout(&EfLayout::default());
        let (r, f) = rows(&m);
        assert_eq!(f.live, 2);
        assert!(r[0].flags & EF_SINCE_KNOWN == 0 && r[0].icon_id == 1);
        assert!(r[1].flags & EF_SINCE_KNOWN != 0 && r[1].icon_id == 2);
    }

    #[test]
    fn duplicates_are_a_multiset() {
        let mut m = primed();
        m.ingest(&[s(5, false), s(999, false)], 100);
        m.ingest(&[s(5, false), s(5, false), s(999, false)], 200);
        assert_eq!(m.live_count(), 3);
        m.layout(&EfLayout::default());
        let (r, _) = rows(&m);
        let fives: [&EfRow; 2] = {
            let mut it = r.iter().filter(|r| r.icon_id == 5);
            [it.next().unwrap(), it.next().unwrap()]
        };
        assert_ne!(fives[0].id, fives[1].id);
        assert_eq!(fives[0].seen_ms, 100, "the older copy keeps its row");
    }

    #[test]
    fn expiry_learns_lifetime_and_flash_lead() {
        let mut m = primed();
        m.ingest(&[s(7, false), s(999, false)], 1000);
        m.ingest(&[s(7, true), s(999, false)], 5000);
        m.ingest(&[s(999, false)], 7000);
        m.ingest(&[s(999, false)], 7000 + GRACE_MS);
        let (life, lead) = m.learned(7);
        assert_eq!((life.count, life.last_ms), (1, 6000));
        assert_eq!((lead.count, lead.last_ms), (1, 2000));
    }

    #[test]
    fn unknown_start_learns_nothing_about_lifetime() {
        let mut m = EffectsModel::new();
        m.ingest(&[s(7, false), s(8, false)], 0);
        m.ingest(&[s(8, false)], 100);
        m.ingest(&[s(8, false)], 100 + GRACE_MS);
        assert_eq!(m.learned(7).0.count, 0);
    }

    #[test]
    fn grace_keeps_the_instance() {
        let mut m = primed();
        m.ingest(&[s(7, false), s(999, false)], 100);
        let id = { m.layout(&EfLayout::default()); rows(&m).0.iter().find(|r| r.icon_id == 7).unwrap().id };
        m.ingest(&[s(999, false)], 200);
        m.ingest(&[s(7, false), s(999, false)], 200 + GRACE_MS - 1);
        let (r, _) = rows(&m);
        let row = r.iter().find(|r| r.icon_id == 7).unwrap();
        assert_eq!(row.id, id);
        assert!(row.flags & EF_GRACE == 0);
        assert_eq!(m.learned(7).0.count, 0);
    }

    #[test]
    fn unflashing_is_a_refresh() {
        let mut m = primed();
        m.ingest(&[s(7, false), s(999, false)], 100);
        m.ingest(&[s(7, true), s(999, false)], 500);
        m.ingest(&[s(7, false), s(999, false)], 600);
        m.layout(&EfLayout::default());
        let (r, _) = rows(&m);
        let row = r.iter().find(|r| r.icon_id == 7).unwrap();
        assert_eq!(row.refreshes, 1);
        assert!(row.flags & EF_REFRESHED != 0 && row.flags & EF_FLASHING == 0);
        assert_eq!(row.age_ms, 0);
        assert_eq!(row.seen_ms, 500);
    }

    #[test]
    fn estimates_need_observations_and_are_flagged() {
        let mut m = primed();
        m.ingest(&[s(7, false), s(999, false)], 1000);
        m.layout(&EfLayout::default());
        let (r, _) = rows(&m);
        assert!(r.iter().find(|r| r.icon_id == 7).unwrap().flags & EF_HAS_ESTIMATE == 0);
        m.learn_observation(7, Some(10_000), Some(3_000));
        m.ingest(&[s(7, false), s(999, false)], 5000);
        let (r, _) = rows(&m);
        let row = r.iter().find(|r| r.icon_id == 7).unwrap();
        assert!(row.flags & EF_HAS_ESTIMATE != 0 && row.flags & EF_EST_FROM_FLASH == 0);
        assert_eq!(row.remaining_ms, 6000);
        assert!((row.progress - 0.6).abs() < 1e-6);
        m.ingest(&[s(7, true), s(999, false)], 6000);
        m.ingest(&[s(7, true), s(999, false)], 7000);
        let (r, _) = rows(&m);
        let row = r.iter().find(|r| r.icon_id == 7).unwrap();
        assert!(row.flags & EF_EST_FROM_FLASH != 0 && row.flags & EF_FLASH_START_SEEN != 0);
        assert_eq!(row.remaining_ms, 2000);
    }

    #[test]
    fn a_clear_learns_nothing_and_does_not_linger() {
        let mut m = primed();
        m.ingest(&[s(1, false), s(2, false), s(999, false)], 100);
        m.ingest(&[], 1000);
        m.ingest(&[], 1000 + GRACE_MS);
        assert_eq!(m.learned(1).0.count, 0);
        m.layout(&EfLayout::default());
        let (r, f) = rows(&m);
        assert_eq!(f.ghosts, 3);
        assert!(r[0].flags & EF_CLEARED != 0);
        m.tick(EXIT_MS + 1.0, 1.0);
        assert_eq!(rows(&m).1.rows, 0);
    }

    #[test]
    fn ghosts_linger_then_fade() {
        let mut m = primed();
        m.ingest(&[s(7, false), s(999, false)], 100);
        m.ingest(&[s(999, false)], 200);
        m.ingest(&[s(999, false)], 200 + GRACE_MS);
        m.layout(&EfLayout { linger_ms: 1000, ..EfLayout::default() });
        m.tick(500.0, 1.0);
        let (_, f) = rows(&m);
        assert_eq!(f.ghosts, 1);
        m.tick(600.0, 1.0);
        m.tick(EXIT_MS + 1.0, 1.0);
        assert_eq!(rows(&m).1.ghosts, 0);
    }

    #[test]
    fn zero_linger_fades_straight_away() {
        let mut m = primed();
        m.ingest(&[s(7, false), s(999, false)], 100);
        m.ingest(&[s(999, false)], 200);
        m.ingest(&[s(999, false)], 200 + GRACE_MS);
        m.layout(&EfLayout { linger_ms: 0, ..EfLayout::default() });
        m.tick(0.0, 0.0);
        assert_eq!(rows(&m).1.ghosts, 0);
    }

    #[test]
    fn hidden_ids_parse_and_count() {
        let mut m = primed();
        assert_eq!(m.set_hidden(b" 7, x, 12;7,99999999999,3a "), 2);
        assert_eq!(m.hidden_ids(), &[7, 12]);
        m.ingest(&[s(7, false), s(999, false)], 100);
        m.layout(&EfLayout::default());
        let (r, f) = rows(&m);
        assert_eq!((f.rows, f.hidden, f.live), (1, 1, 2));
        assert_eq!(r[0].icon_id, 999);
    }

    #[test]
    fn sorts() {
        let mut m = primed();
        let mut a = s(1, false);
        a.sort_key = name_sort_key(b"Zeta");
        let mut b = s(2, false);
        b.sort_key = name_sort_key(b"alpha");
        m.ingest(&[a, s(999, false)], 100);
        m.ingest(&[b, a, s(999, false)], 200);
        let order = |m: &mut EffectsModel, sort: EfSort| {
            m.layout(&EfLayout { sort: sort as u32, ..EfLayout::default() });
            let (r, f) = rows(m);
            let mut ids = [0u32; 3];
            for (i, row) in r[..f.rows as usize].iter().enumerate() {
                ids[i] = row.icon_id;
            }
            ids
        };
        assert_eq!(order(&mut m, EfSort::Arrival), [999, 1, 2]);
        assert_eq!(order(&mut m, EfSort::NewestFirst), [2, 1, 999]);
        assert_eq!(order(&mut m, EfSort::Name), [999, 2, 1]);
        m.learn_observation(1, Some(1000), None);
        m.learn_observation(2, Some(5000), None);
        assert_eq!(order(&mut m, EfSort::ExpiringFirst), [1, 2, 999]);
    }

    #[test]
    fn icons_wrap_per_line_in_each_direction() {
        let mut m = primed();
        let five: [EfSample; 4] = core::array::from_fn(|i| s(i as u32 + 1, false));
        m.ingest(&five, 100);
        let p = EfLayout { wrap: 3, cell_px: 10.0, gap: 0.0, direction: 0, ..EfLayout::default() };
        m.layout(&p);
        let (r, _) = rows(&m);
        assert_eq!([r[3].rect[0], r[3].rect[1]], [0.0, 10.0]);
        let mut m2 = primed();
        m2.ingest(&five, 100);
        m2.layout(&EfLayout { direction: 1, ..p });
        let (r, _) = rows(&m2);
        assert_eq!([r[1].rect[0], r[1].rect[1]], [-20.0, 0.0]);
        assert_eq!([r[3].rect[0], r[3].rect[1]], [-10.0, 10.0], "a wrapped line starts back at the anchor's side");
        let mut m3 = primed();
        m3.ingest(&five, 100);
        m3.layout(&EfLayout { direction: 2, ..p });
        let (r, _) = rows(&m3);
        assert_eq!([r[3].rect[0], r[3].rect[1]], [10.0, 0.0]);
    }

    #[test]
    fn text_rows_are_shorter() {
        let mut m = primed();
        m.layout(&EfLayout { mode: EfMode::Text as u32, row_h: 20.0, text_px: 0.0, ..EfLayout::default() });
        let (r, _) = rows(&m);
        assert!((r[0].rect[3] - 14.0).abs() < 1e-5);
        m.layout(&EfLayout { mode: EfMode::Text as u32, row_h: 20.0, text_px: 20.0, ..EfLayout::default() });
        let (r, _) = rows(&m);
        assert!((r[0].rect[3] - 26.0).abs() < 1e-5, "large text makes the rows taller");
    }

    #[test]
    fn overflow_and_hit_test() {
        let mut m = primed();
        let four: [EfSample; 4] = core::array::from_fn(|i| s(i as u32 + 1, false));
        m.ingest(&four, 100);
        m.layout(&EfLayout {
            max_visible: 2,
            overflow: Overflow::Count as u32,
            direction: 0,
            cell_px: 10.0,
            gap: 0.0,
            ..EfLayout::default()
        });
        let (r, f) = rows(&m);
        assert_eq!(f.overflow, 3);
        assert_eq!(f.more_rect, [0.0, 10.0, 42.0, 19.6], "under the two shown, never beside them");
        assert_eq!(m.hit_test(15.0, 5.0), r[1].id);
        assert_eq!(m.hit_test(35.0, 5.0), 0);
        assert_eq!(m.press(r[1].id), Some(r[1].icon_id));
    }

    #[test]
    fn flashing_pulses() {
        let mut m = primed();
        m.ingest(&[s(7, true), s(999, false)], 100);
        m.ingest(&[s(7, true), s(999, false)], 100 + (FLASH_PERIOD_MS as u64) / 4);
        m.layout(&EfLayout::default());
        let (r, _) = rows(&m);
        let row = r.iter().find(|r| r.icon_id == 7).unwrap();
        assert!(row.pulse > 0.95);
    }

    #[test]
    fn reset_keeps_learning_and_hidden() {
        let mut m = primed();
        m.set_hidden(b"4");
        m.learn_observation(3, Some(100), None);
        m.reset();
        assert_eq!(m.live_count(), 0);
        assert_eq!(m.learned(3).0.count, 1);
        assert_eq!(m.hidden_ids(), &[4]);
    }

    #[test]
    fn full_table_drops_and_counts() {
        let mut m = EffectsModel::new();
        let many: [EfSample; EFFECT_CAP + 2] = core::array::from_fn(|i| s(i as u32, false));
        m.ingest(&many, 0);
        assert_eq!(m.live_count(), EFFECT_CAP);
        assert_eq!(rows(&m).1.dropped, 2);
    }

    #[test]
    fn learned_table_evicts_least_recent() {
        let mut m = EffectsModel::new();
        for i in 0..=LEARN_CAP as u32 {
            m.learn_observation(i, Some(1), None);
        }
        assert_eq!(m.learned(0).0.count, 0);
        assert_eq!(m.learned(LEARN_CAP as u32).0.count, 1);
    }

    #[test]
    fn name_key_orders_by_first_letters() {
        assert!(name_sort_key(b"Bless") < name_sort_key(b"haste"));
        assert_eq!(name_sort_key(b"AB"), name_sort_key(b"ab"));
    }

    fn with(n: usize) -> EffectsModel {
        let mut m = primed();
        let mut samples = [s(0, false); 13];
        for (i, x) in samples.iter_mut().enumerate().take(n) {
            *x = s(i as u32 + 1, false);
        }
        samples[n] = s(999, false);
        m.ingest(&samples[..=n], 100);
        m
    }

    fn icons(overflow: Overflow, max: u32, wrap: u32) -> EfLayout {
        EfLayout { overflow: overflow as u32, max_visible: max, wrap, direction: 0, cell_px: 10.0, gap: 0.0, ..EfLayout::default() }
    }

    #[test]
    fn a_window_that_moves_clips_its_rows() {
        let mut m = with(11);
        m.layout(&icons(Overflow::FadeScroll, 8, 4));
        m.tick(16.0, 0.0);
        let (r, f) = rows(&m);
        assert_eq!(f.clip, [0.0, 0.0, 40.0, 20.0], "two lines of four");
        for row in r[..f.rows as usize].iter().filter(|r| r.alpha > 0.0) {
            let c = f.clip;
            assert!(row.rect[0] >= c[0] && row.rect[1] >= c[1] && row.rect[0] + row.rect[2] <= c[0] + c[2] && row.rect[1] + row.rect[3] <= c[1] + c[3]);
        }
        let mut p = with(5);
        p.layout(&icons(Overflow::Pages, 2, 0));
        p.tick(16.0, 0.0);
        let f = rows(&p).1;
        assert_eq!(f.clip, [0.0, 0.0, 20.0, 10.0]);
        assert_eq!(f.pager_rect, [0.0, 10.0, 63.0, 19.6], "under the window, as wide as the indicator needs");
        let mut g = with(5);
        g.layout(&icons(Overflow::Grow, 2, 0));
        assert_eq!(rows(&g).1.clip, [0.0; 4], "a growing panel is never cut");
        assert_eq!(EfLayout::DEFAULT.direction, DEFAULT_DIRECTION as u32);
    }

    #[test]
    fn grow_ignores_the_cap() {
        let mut m = with(6);
        m.layout(&icons(Overflow::Grow, 2, 4));
        let (r, f) = rows(&m);
        assert_eq!(f.overflow, 0);
        assert_eq!(f.bounds, [0.0, 0.0, 40.0, 20.0], "seven icons at four a line");
        assert_eq!(r[6].rect[..2], [20.0, 10.0]);
    }

    #[test]
    fn fade_scroll_over_wrapped_lines() {
        let mut m = with(11);
        let p = icons(Overflow::FadeScroll, 8, 4);
        m.layout(&p);
        m.tick(16.0, 0.0);
        let (r, f) = rows(&m);
        assert_eq!(f.bounds, [0.0, 0.0, 40.0, 20.0], "two lines of four in view");
        assert_eq!(f.scroll_max, 1.0, "twelve rows make three lines");
        assert_eq!(r[8].alpha, 0.0);
        assert!(m.wheel(1.0));
        m.tick(16.0, 0.0);
        let (r, f) = rows(&m);
        assert_eq!(f.scroll, 1.0);
        assert_eq!(r[4].rect[..2], [0.0, 0.0], "the second line leads");
        assert_eq!(m.hit_test(5.0, 15.0), r[8].id);
    }

    #[test]
    fn pages_in_list_mode_put_the_indicator_under_the_window() {
        let mut m = with(5);
        let p = EfLayout {
            mode: EfMode::List as u32,
            overflow: Overflow::Pages as u32,
            max_visible: 2,
            wrap: 0,
            direction: Direction::Down as u32,
            row_h: 20.0,
            gap: 0.0,
            width: 100.0,
            text_px: 10.0,
            ..EfLayout::default()
        };
        m.layout(&p);
        m.tick(16.0, 0.0);
        let f = rows(&m).1;
        assert_eq!((f.pages, f.page), (3, 0));
        assert_eq!(f.pager_rect, [0.0, 40.0, 100.0, 14.0]);
        assert_eq!(m.hit_test(10.0, 45.0), super::super::hud_panel::HIT_PAGE_PREV);
        assert!(m.page_by(1));
        m.tick(16.0, 0.0);
        let (r, f) = rows(&m);
        assert_eq!(f.page, 1);
        assert_eq!(r[2].rect[1], 0.0);
        assert_eq!(m.hit_test(10.0, 5.0), r[2].id);
    }

    #[test]
    fn count_shows_no_more_than_the_cap_ghosts_included() {
        let mut m = with(3);
        m.ingest(&[s(2, false), s(3, false), s(999, false)], 200);
        m.ingest(&[s(2, false), s(3, false), s(999, false)], 200 + GRACE_MS);
        m.layout(&icons(Overflow::Count, 2, 0));
        let (r, f) = rows(&m);
        assert_eq!((f.overflow, f.ghosts), (1, 1));
        assert_eq!(r[..f.rows as usize].iter().filter(|r| r.flags & EF_VISIBLE != 0).count(), 2, "two shown, the ghost too is held back");
        assert_eq!(f.more_rect, [0.0, 10.0, 42.0, 19.6], "the badge sits under the two icons");
        let mut g = with(3);
        g.ingest(&[s(2, false), s(3, false)], 200);
        g.ingest(&[s(2, false), s(3, false)], 200 + GRACE_MS);
        g.layout(&icons(Overflow::Count, 3, 0));
        let (r, f) = rows(&g);
        assert_eq!((f.overflow, f.ghosts), (0, 2));
        assert_eq!(r[..f.rows as usize].iter().filter(|r| r.flags & EF_VISIBLE != 0).count(), 3, "room left under the cap goes to one ghost");
    }

    #[test]
    fn pulse_speed_and_off() {
        assert_eq!(pulse_at(0, 900.0), 0.5);
        assert!((pulse_at(225, 900.0) - 1.0).abs() < 1e-5);
        assert!((pulse_at(225, 1800.0) - (0.5 + 0.5 * core::f32::consts::FRAC_1_SQRT_2)).abs() < 1e-4);
        assert_eq!(pulse_at(225, 0.0), STEADY_PULSE);
        let mut m = primed();
        m.ingest(&[s(7, true), s(999, false)], 100);
        m.ingest(&[s(7, true), s(999, false)], 400);
        m.layout(&EfLayout { pulse_ms: 0.0, ..EfLayout::default() });
        let row = rows(&m).0.into_iter().find(|r| r.icon_id == 7).unwrap();
        assert_eq!(row.pulse, STEADY_PULSE);
    }

    #[test]
    fn fade_style_enters_without_scaling() {
        let mut m = primed();
        let p = EfLayout { anim_style: AnimStyle::Fade as u32, enter_ms: 200.0, ..EfLayout::default() };
        m.ingest(&[s(7, false), s(999, false)], 100);
        m.layout(&p);
        m.tick(100.0, 1.0);
        let row = rows(&m).0.into_iter().find(|r| r.icon_id == 7).unwrap();
        assert!((row.alpha - 0.875).abs() < 1e-5);
        assert_eq!(row.scale, 1.0);
    }

    /// Six live effects laid with `mode` going `dir`, four shown two to a line, gap 2: the strip
    /// (page indicator under Pages, badge under Count) and the visible rows.
    fn strip_case(mode: EfMode, dir: Direction, over: Overflow) -> ([EfRow; 64], EfFrame) {
        let mut m = with(5);
        m.layout(&EfLayout {
            mode: mode as u32,
            direction: dir as u32,
            overflow: over as u32,
            max_visible: 4,
            wrap: 2,
            cell_px: 10.0,
            row_h: 10.0,
            width: 50.0,
            gap: 2.0,
            text_px: 10.0,
            ..EfLayout::default()
        });
        m.tick(16.0, 0.0);
        rows(&m)
    }

    #[test]
    fn the_strip_sits_under_the_block_in_every_mode_and_direction() {
        // (mode, direction, strip, badge): icons 10 px with gap 2 make a 22 px block; the strip
        // is 14 px (1.4 x the 10 px text) and at least 45 wide (4.5 x the text), the badge 30.
        let cases: [(EfMode, Direction, [f32; 4], [f32; 4]); 8] = [
            (EfMode::Icons, Direction::Right, [0.0, 24.0, 45.0, 14.0], [0.0, 24.0, 30.0, 14.0]),
            (EfMode::Icons, Direction::Left, [-45.0, 24.0, 45.0, 14.0], [-30.0, 24.0, 30.0, 14.0]),
            (EfMode::Icons, Direction::Down, [0.0, 24.0, 45.0, 14.0], [0.0, 24.0, 30.0, 14.0]),
            (EfMode::Icons, Direction::Up, [0.0, -38.0, 45.0, 14.0], [0.0, -38.0, 30.0, 14.0]),
            // Rows 50 wide, two columns 52 apart: a block 102 wide.
            (EfMode::List, Direction::Down, [0.0, 24.0, 102.0, 14.0], [0.0, 24.0, 30.0, 14.0]),
            (EfMode::List, Direction::Up, [0.0, -38.0, 102.0, 14.0], [0.0, -38.0, 30.0, 14.0]),
            (EfMode::Bars, Direction::Right, [0.0, 24.0, 102.0, 14.0], [0.0, 24.0, 30.0, 14.0]),
            (EfMode::Bars, Direction::Left, [0.0, -38.0, 102.0, 14.0], [0.0, -38.0, 30.0, 14.0]),
        ];
        for (mode, dir, strip, badge) in cases {
            let (r, f) = strip_case(mode, dir, Overflow::Count);
            assert_eq!((f.overflow, f.pager_rect), (2, [0.0; 4]), "{mode:?} {dir:?}");
            assert_eq!(f.more_rect, badge, "{mode:?} {dir:?} badge");
            let shown: [[f32; 4]; 4] = core::array::from_fn(|k| r[k].rect);
            assert!(r[..f.rows as usize].iter().filter(|r| r.flags & EF_VISIBLE != 0).count() == 4, "{mode:?} {dir:?}: max 4 shows 4");
            assert!(shown.iter().all(|s| !meets(*s, strip)), "{mode:?} {dir:?}: the strip touches no row");
            let (_, f) = strip_case(mode, dir, Overflow::Pages);
            assert_eq!((f.pages, f.pager_rect), (2, strip), "{mode:?} {dir:?} pager");
        }
    }

    fn meets(a: [f32; 4], b: [f32; 4]) -> bool {
        a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
    }

    /// Eight effects, icons 10 px with gap 2 going `dir`, in `room`.
    fn fitted(dir: Direction, over: Overflow, max: u32, wrap: u32, room: [f32; 4]) -> (EffectsModel, [EfRow; 64], EfFrame) {
        let mut m = with(7);
        m.layout(&EfLayout {
            direction: dir as u32,
            overflow: over as u32,
            max_visible: max,
            wrap,
            cell_px: 10.0,
            gap: 2.0,
            text_px: 10.0,
            room,
            ..EfLayout::default()
        });
        m.tick(16.0, 0.0);
        let (r, f) = rows(&m);
        (m, r, f)
    }

    fn shown(r: &[EfRow], f: &EfFrame) -> usize {
        r[..f.rows as usize].iter().filter(|r| r.flags & EF_VISIBLE != 0 && r.alpha > 0.0).count()
    }

    #[test]
    fn the_room_caps_what_is_shown() {
        // 58 px down: five icons fit (5 x 12 - 2), three with the 16 px strip under them.
        let down = [0.0, 0.0, 0.0, 58.0];
        let (_, r, f) = fitted(Direction::Down, Overflow::Count, 0, 0, down);
        assert_eq!((shown(&r, &f), f.overflow), (3, 5));
        assert_eq!(f.more_rect, [0.0, 36.0, 30.0, 14.0], "the badge ends at 50, inside the 58");
        let (_, r, f) = fitted(Direction::Down, Overflow::Grow, 0, 0, down);
        assert_eq!((shown(&r, &f), f.overflow), (3, 5), "a full screen makes Grow count");
        let (_, r, f) = fitted(Direction::Down, Overflow::Count, 2, 0, down);
        assert_eq!((shown(&r, &f), f.overflow), (2, 6), "a lower max wins");
        let (_, _, f) = fitted(Direction::Down, Overflow::FadeScroll, 0, 0, down);
        assert_eq!((f.overflow, f.clip), (0, [0.0, 0.0, 10.0, 58.0]), "a scrolling window fills the room");
        let (_, _, f) = fitted(Direction::Down, Overflow::Pages, 0, 0, down);
        assert_eq!((f.pages, f.pager_rect), (3, [0.0, 36.0, 45.0, 14.0]), "pages of three with the indicator inside the room");
        // The same room above an anchor that grows up.
        let (_, r, f) = fitted(Direction::Up, Overflow::Count, 0, 0, [0.0, -58.0, 0.0, 0.0]);
        assert_eq!((shown(&r, &f), f.more_rect), (3, [0.0, -50.0, 30.0, 14.0]));
        // Lines: 34 px across hold three, 34 px down three lines, so all eight fit three to a line.
        let (_, r, f) = fitted(Direction::Right, Overflow::Count, 0, 8, [0.0, 0.0, 34.0, 34.0]);
        assert_eq!((shown(&r, &f), f.overflow, r[7].rect), (8, 0, [12.0, 24.0, 10.0, 10.0]));
        // 33 px down holds two lines, too few: one line and the strip under it.
        let (_, r, f) = fitted(Direction::Right, Overflow::Count, 0, 8, [0.0, 0.0, 34.0, 33.0]);
        assert_eq!((shown(&r, &f), f.overflow), (3, 5));
        assert_eq!(f.more_rect, [0.0, 12.0, 30.0, 14.0]);
        // Room for nothing still shows one.
        let (_, r, f) = fitted(Direction::Down, Overflow::Count, 0, 0, [0.0, 0.0, 0.0, 4.0]);
        assert_eq!((shown(&r, &f), f.overflow), (1, 7));
        // No room set: nothing is capped.
        let (_, r, f) = fitted(Direction::Down, Overflow::Grow, 0, 0, [0.0; 4]);
        assert_eq!((shown(&r, &f), f.overflow), (8, 0));
    }

    #[test]
    fn the_room_never_moves_the_anchor() {
        for room in [[0.0; 4], [0.0, 0.0, 0.0, 58.0], [0.0, 0.0, 0.0, 4.0]] {
            let (_, r, _) = fitted(Direction::Down, Overflow::Count, 0, 0, room);
            assert_eq!(r[0].rect, [0.0, 0.0, 10.0, 10.0], "the first icon stays at the anchor in {room:?}");
            let (_, r, _) = fitted(Direction::Up, Overflow::Count, 0, 0, [-room[2], -room[3], 0.0, 0.0]);
            assert_eq!(r[0].rect, [0.0, -10.0, 10.0, 10.0], "and just above it going up");
        }
    }

}
