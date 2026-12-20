//! Action queue model behind the CX action queue panel (`cx_host::services::hud::action_queue`).
//!
//! The host polls the engine's queue buttons every frame (`CPanelActionQueue` Current plus its
//! queued list) and hands them here as samples. The model diffs them into rows with stable ids,
//! records when each was queued and when it started, notes how it left the queue, keeps a short
//! history, learns how long actions take, eases the rows' animations and lays them out.
//!
//! Nothing is assumed: an expected duration exists only after one was observed for that action
//! and spell, and every figure derived from one carries `ROW_HAS_ESTIMATE`.

use super::hud_panel::{
    AnimStyle, DEFAULT_DIRECTION, DEFAULT_ICON_PX, Direction, DurationStats, Overflow, TextSpan, UnitTrack, Viewport, advance, along, approach,
    Fit, badge_place, cubic_out, enter_look, exit_look, fit_count, pager_hit, plan_fit, plan_flow, reach, rect_contains, slide_smooth_s, strip_h,
    strip_place, style_ms, window_clip,
};
use crate::anim::pose_math::smooth_cd;
use crate::math::scalar::{clamp_f32, max_f32, min_f32};

/// Live and leaving rows the model tracks at once.
pub const QUEUE_CAP: usize = 64;
/// Finished actions the history ring keeps.
pub const HISTORY_CAP: usize = 32;
/// Distinct (action, spell) signatures with learned durations.
pub const SIG_CAP: usize = 64;
/// Spell notes waiting for their row to appear.
pub const NOTE_CAP: usize = 32;
/// `spell` value of a row that carries no spell.
pub const NO_SPELL: u32 = u32::MAX;
/// Engine invalid object id.
pub const OBJECT_INVALID: u32 = 0x7f00_0000;

/// Default entrance length.
pub const ENTER_MS: f32 = 220.0;
/// Default exit length (a leaving row is dropped when it ends).
pub const EXIT_MS: f32 = 320.0;
/// How long a press squash lasts.
pub const PRESS_MS: f32 = 140.0;
/// Hover highlight time constant.
pub const HOVER_TAU_MS: f32 = 60.0;
/// Default reorder slide and scroll length.
pub const SLIDE_MS: f32 = 300.0;
/// Focus mode: the current action's cell, in cells.
pub const FOCUS_BIG: f32 = 1.75;
/// Focus mode: a queued action's cell, in cells.
pub const FOCUS_SMALL: f32 = 0.7;

/// Row flag: the engine's Current slot holds this action.
pub const ROW_CURRENT: u32 = 1 << 0;
/// Row flag: queued by `AddSpecialAttack` (ahead of the plain actions).
pub const ROW_SPECIAL: u32 = 1 << 1;
/// Row flag: a cancel was sent for it and the server has not removed it yet.
pub const ROW_PENDING_CANCEL: u32 = 1 << 2;
/// Row flag: `pos` is the action's world position (types 0, 2, 4, 12, 19).
pub const ROW_HAS_POS: u32 = 1 << 3;
/// Row flag: `target` is an object id the action carries (not types 0 and 2).
pub const ROW_HAS_TARGET: u32 = 1 << 4;
/// Row flag: `expected_ms` and `progress` come from observed durations.
pub const ROW_HAS_ESTIMATE: u32 = 1 << 5;
/// Row flag: it has been the current action.
pub const ROW_STARTED: u32 = 1 << 6;
/// Row flag: it left the queue and is animating out; `exit` says how.
pub const ROW_LEAVING: u32 = 1 << 7;
/// Row flag: a history row (List mode).
pub const ROW_HISTORY: u32 = 1 << 8;
/// Row flag (host): the target object no longer exists on the client.
pub const ROW_TARGET_GONE: u32 = 1 << 9;
/// Row flag (host): `distance_m` holds the player's distance to the target or position.
pub const ROW_HAS_DISTANCE: u32 = 1 << 10;
/// Row flag: running longer than any observed run of this signature.
pub const ROW_OVERDUE: u32 = 1 << 11;
/// Row flag: `spell` is the spell id the server sent with the action.
pub const ROW_HAS_SPELL: u32 = 1 << 12;
/// Row flag: laid out and drawn this frame (false for rows past `max_visible`).
pub const ROW_VISIBLE: u32 = 1 << 13;

/// Text slot: the action's name (actions.2da).
pub const TEXT_NAME: usize = 0;
/// Text slot: the icon resref.
pub const TEXT_ICON: usize = 1;
/// Text slot: the spell's name.
pub const TEXT_SPELL: usize = 2;
/// Text slot: the target's name.
pub const TEXT_TARGET: usize = 3;
/// Text slots per row.
pub const TEXT_SLOTS: usize = 4;

/// Whether the PlayerInfo update reads a world position for this action type. Verified in
/// `HandleServerToPlayerUpdate_PlayerInfo` 'A' (Linux nm @0x7aa0d0 region, Windows rva 0x7b4f70):
/// types 0, 2, 4, 12 and 19 read three floats; the rest pass stale locals.
pub const fn action_has_position(kind: u16) -> bool {
    matches!(kind, 0 | 2 | 4 | 12 | 19)
}

/// Whether the update reads a target object id for this action type (all but 0 and 2).
pub const fn action_has_target(kind: u16) -> bool {
    kind != 0 && kind != 2
}

/// Whether the update reads a spell id after the position (types 4 and 19).
pub const fn action_carries_spell(kind: u16) -> bool {
    kind == 4 || kind == 19
}

/// How a row left the queue (stable FFI ints).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum AqExit {
    /// Still queued.
    #[default]
    None = 0,
    /// Left on its own after running.
    Completed = 1,
    /// Left after a cancel was sent for it.
    Cancelled = 2,
    /// Left together with other rows in one update (the queue was cleared).
    Cleared = 3,
    /// Left on its own without ever becoming the current action.
    Dropped = 4,
}

/// Display mode (stable FFI ints).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum AqMode {
    /// A line of icons, the current one full size.
    #[default]
    Strip = 0,
    /// Rows with names, timings and targets, then the history.
    List = 1,
    /// One large current action with the queue small beside it.
    Focus = 2,
    /// One line of text for the current action and a count of the rest.
    Ticker = 3,
}

impl AqMode {
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::List,
            2 => Self::Focus,
            3 => Self::Ticker,
            _ => Self::Strip,
        }
    }
}

/// One engine queue button as the host read it.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AqSample {
    pub kind: u16,
    pub group: u16,
    pub target: u32,
    pub pos: [f32; 3],
    /// Non-zero on a special attack.
    pub special: u8,
    /// Non-zero for the engine's Current button.
    pub current: u8,
    pub _pad: [u8; 2],
}

/// Layout parameters, in pixels at the panel's scale.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct AqLayout {
    /// `AqMode` as an int.
    pub mode: u32,
    /// `Direction` as an int.
    pub direction: u32,
    /// Icon cell edge.
    pub cell_px: f32,
    /// List / Ticker row height.
    pub row_h: f32,
    /// Space between cells or rows.
    pub gap: f32,
    /// List / Ticker row width.
    pub width: f32,
    /// Live rows in view at most (0 = no cap); `overflow` says what happens to the rest.
    pub max_visible: u32,
    /// History rows shown under the live ones in List mode.
    pub history: u32,
    /// Rows per line before a new line starts (0 = one line). Focus and Ticker ignore it.
    pub wrap: u32,
    /// `Overflow` as an int.
    pub overflow: u32,
    /// `AnimStyle` as an int.
    pub anim_style: u32,
    /// Entrance length in ms (before `ui.motion`).
    pub enter_ms: f32,
    /// Exit length in ms.
    pub exit_ms: f32,
    /// Reorder slide and scroll length in ms.
    pub slide_ms: f32,
    /// Text size in px, which sizes the page indicator.
    pub text_px: f32,
    /// Space the rows, their strip and the history may fill: min x, min y, max x, max y relative
    /// to the anchor (the screen, short of the quickbar, less the panel's own frame). An axis whose
    /// max is not past its min has no limit, so the zero default fits anything.
    pub room: [f32; 4],
    pub _pad: u32,
}

impl AqLayout {
    pub const DEFAULT: Self = Self {
        mode: AqMode::Strip as u32,
        direction: DEFAULT_DIRECTION as u32,
        cell_px: DEFAULT_ICON_PX,
        row_h: 32.0,
        gap: 4.0,
        width: 240.0,
        max_visible: 10,
        history: 5,
        wrap: 0,
        overflow: Overflow::Count as u32,
        anim_style: AnimStyle::Pop as u32,
        enter_ms: ENTER_MS,
        exit_ms: EXIT_MS,
        slide_ms: SLIDE_MS,
        text_px: 14.0,
        room: [0.0; 4],
        _pad: 0,
    };
}

impl Default for AqLayout {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// One row of a snapshot. The host fills `distance_m`, `text` and the host flags.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AqRow {
    pub id: u32,
    pub kind: u16,
    pub group: u16,
    pub target: u32,
    /// `NO_SPELL` unless `ROW_HAS_SPELL`.
    pub spell: u32,
    pub pos: [f32; 3],
    /// `ROW_*` bits.
    pub flags: u32,
    /// `AqExit` as an int.
    pub exit: u8,
    pub _pad: [u8; 3],
    /// Time spent waiting before it started (or so far, if it has not).
    pub queued_for_ms: u32,
    /// Time it has been (or was) the current action.
    pub active_ms: u32,
    /// Mean observed duration of this action and spell; 0 = never observed.
    pub expected_ms: u32,
    /// Observations behind `expected_ms`.
    pub samples: u32,
    /// `active_ms / expected_ms`, capped at 1; 0 without an estimate.
    pub progress: f32,
    /// Eased rect relative to the panel anchor: x, y, w, h.
    pub rect: [f32; 4],
    pub alpha: f32,
    /// Draw scale around the rect's centre.
    pub scale: f32,
    /// Completion flash, 0..=1.
    pub glow: f32,
    pub hover: f32,
    pub press: f32,
    /// Metres from the player to the target (host); valid with `ROW_HAS_DISTANCE`.
    pub distance_m: f32,
    /// `TEXT_*` slots into the snapshot's string buffer (host).
    pub text: [TextSpan; TEXT_SLOTS],
}

/// Snapshot summary.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AqFrame {
    /// Rows written.
    pub rows: u32,
    /// Live (still queued) rows in the model.
    pub live: u32,
    /// Live rows past `max_visible` (the "+N more").
    pub overflow: u32,
    /// History rows written.
    pub history: u32,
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

/// Detail of one row for a tooltip: the learned statistics behind its estimate.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AqDetail {
    pub row: AqRow,
    /// Observed durations of this action and spell (`count == 0` = none).
    pub stats: DurationStats,
    /// Milliseconds since it was queued.
    pub age_ms: u32,
    pub _pad: u32,
}

/// A finished action.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AqHistory {
    pub id: u32,
    pub kind: u16,
    pub group: u16,
    pub target: u32,
    pub spell: u32,
    pub exit: u8,
    pub special: u8,
    pub _pad: [u8; 2],
    pub queued_for_ms: u32,
    pub active_ms: u32,
    pub ended_at_ms: u64,
}

#[derive(Copy, Clone, Debug)]
struct Entry {
    used: bool,
    id: u32,
    kind: u16,
    group: u16,
    target: u32,
    pos: [f32; 3],
    special: bool,
    current: bool,
    spell: u32,
    queued_at: u64,
    started_at: u64,
    started: bool,
    pending_cancel: bool,
    exit: AqExit,
    left_at: u64,
    order: u16,
    seen: bool,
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
    base_scale: f32,
    enter: f32,
    exit_t: f32,
    press: f32,
    hover: f32,
}

impl Entry {
    const EMPTY: Self = Self {
        used: false,
        id: 0,
        kind: 0,
        group: 0,
        target: OBJECT_INVALID,
        pos: [0.0; 3],
        special: false,
        current: false,
        spell: NO_SPELL,
        queued_at: 0,
        started_at: 0,
        started: false,
        pending_cancel: false,
        exit: AqExit::None,
        left_at: 0,
        order: 0,
        seen: false,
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
        base_scale: 1.0,
        enter: 0.0,
        exit_t: 0.0,
        press: 0.0,
        hover: 0.0,
    };

    fn live(&self) -> bool {
        self.used && self.exit == AqExit::None
    }
}

#[derive(Copy, Clone, Debug)]
struct Sig {
    used: bool,
    kind: u16,
    spell: u32,
    touched: u64,
    stats: DurationStats,
}

impl Sig {
    const EMPTY: Self = Self { used: false, kind: 0, spell: NO_SPELL, touched: 0, stats: DurationStats::EMPTY };
}

#[derive(Copy, Clone, Debug)]
struct Note {
    used: bool,
    kind: u16,
    group: u16,
    spell: u32,
}

impl Note {
    const EMPTY: Self = Self { used: false, kind: 0, group: 0, spell: NO_SPELL };
}

/// The action queue model. Fixed capacity: it allocates nothing.
pub struct ActionQueueModel {
    entries: [Entry; QUEUE_CAP],
    history: [AqHistory; HISTORY_CAP],
    history_head: usize,
    history_len: usize,
    sigs: [Sig; SIG_CAP],
    notes: [Note; NOTE_CAP],
    note_head: usize,
    next_id: u32,
    now: u64,
    touch: u64,
    hover_id: u32,
    dropped_samples: u32,
    layout: AqLayout,
    overflow: u32,
    more_rect: [f32; 4],
    pager_rect: [f32; 4],
    view: Viewport,
    track: UnitTrack<{ QUEUE_CAP + 1 }>,
    /// Rows grow toward negative coordinates along the main axis, which is y when `main_y`.
    main_neg: bool,
    main_y: bool,
}

impl Default for ActionQueueModel {
    fn default() -> Self {
        Self::new()
    }
}

impl ActionQueueModel {
    pub const fn new() -> Self {
        Self {
            entries: [Entry::EMPTY; QUEUE_CAP],
            history: [AqHistory {
                id: 0,
                kind: 0,
                group: 0,
                target: OBJECT_INVALID,
                spell: NO_SPELL,
                exit: 0,
                special: 0,
                _pad: [0; 2],
                queued_for_ms: 0,
                active_ms: 0,
                ended_at_ms: 0,
            }; HISTORY_CAP],
            history_head: 0,
            history_len: 0,
            sigs: [Sig::EMPTY; SIG_CAP],
            notes: [Note::EMPTY; NOTE_CAP],
            note_head: 0,
            next_id: 1,
            now: 0,
            touch: 0,
            hover_id: 0,
            dropped_samples: 0,
            layout: AqLayout::DEFAULT,
            overflow: 0,
            more_rect: [0.0; 4],
            pager_rect: [0.0; 4],
            view: Viewport::NEW,
            track: UnitTrack::NEW,
            main_neg: false,
            main_y: false,
        }
    }

    /// Forget the queue, the history and pending notes (leaving the game). Learned durations
    /// survive: they describe the rules, not the session.
    pub fn reset(&mut self) {
        self.entries = [Entry::EMPTY; QUEUE_CAP];
        self.history_head = 0;
        self.history_len = 0;
        self.notes = [Note::EMPTY; NOTE_CAP];
        self.note_head = 0;
        self.hover_id = 0;
        self.overflow = 0;
        self.more_rect = [0.0; 4];
        self.pager_rect = [0.0; 4];
        self.view = Viewport::NEW;
    }

    /// Forget learned durations too.
    pub fn forget_learned(&mut self) {
        self.sigs = [Sig::EMPTY; SIG_CAP];
    }

    /// Live (still queued) rows.
    pub fn live_count(&self) -> usize {
        self.entries.iter().filter(|e| e.live()).count()
    }

    /// Samples that found no free slot since the last reset.
    pub fn dropped_samples(&self) -> u32 {
        self.dropped_samples
    }

    /// The clock the model last saw.
    pub fn now_ms(&self) -> u64 {
        self.now
    }

    /// Remember the spell the server sent with an action, for the row that (kind, group) will
    /// make. A live row with that key and no spell takes it at once.
    pub fn note_spell(&mut self, kind: u16, group: u16, spell: u32) {
        if spell == NO_SPELL {
            return;
        }
        for e in self.entries.iter_mut() {
            if e.live() && e.kind == kind && e.group == group && e.spell == NO_SPELL {
                e.spell = spell;
                return;
            }
        }
        for n in self.notes.iter_mut() {
            if n.used && n.kind == kind && n.group == group {
                n.spell = spell;
                return;
            }
        }
        self.notes[self.note_head] = Note { used: true, kind, group, spell };
        self.note_head = (self.note_head + 1) % NOTE_CAP;
    }

    fn take_note(&mut self, kind: u16, group: u16) -> u32 {
        for n in self.notes.iter_mut() {
            if n.used && n.kind == kind && n.group == group {
                n.used = false;
                return n.spell;
            }
        }
        NO_SPELL
    }

    /// Diff one poll of the engine queue, in engine order (Current first), at `now_ms`.
    pub fn ingest(&mut self, samples: &[AqSample], now_ms: u64) {
        self.now = now_ms;
        for e in self.entries.iter_mut() {
            e.seen = false;
        }
        for (i, s) in samples.iter().enumerate() {
            let order = i.min(u16::MAX as usize) as u16;
            let hit = self
                .entries
                .iter()
                .position(|e| e.live() && !e.seen && e.kind == s.kind && e.group == s.group);
            let idx = match hit {
                Some(idx) => idx,
                None => match self.alloc() {
                    Some(idx) => {
                        let spell = self.take_note(s.kind, s.group);
                        let id = self.next_id;
                        self.next_id = self.next_id.wrapping_add(1).max(1);
                        self.entries[idx] = Entry {
                            used: true,
                            id,
                            kind: s.kind,
                            group: s.group,
                            spell,
                            queued_at: now_ms,
                            ..Entry::EMPTY
                        };
                        idx
                    }
                    None => {
                        self.dropped_samples = self.dropped_samples.saturating_add(1);
                        continue;
                    }
                },
            };
            let e = &mut self.entries[idx];
            e.seen = true;
            e.order = order;
            e.target = s.target;
            e.pos = s.pos;
            e.special = s.special != 0;
            e.current = s.current != 0;
            if e.current && !e.started {
                e.started = true;
                e.started_at = now_ms;
            }
        }
        let vanished = self.entries.iter().filter(|e| e.live() && !e.seen).count();
        for i in 0..QUEUE_CAP {
            let e = self.entries[i];
            if !e.live() || e.seen {
                continue;
            }
            let exit = if e.pending_cancel {
                AqExit::Cancelled
            } else if vanished >= 2 {
                AqExit::Cleared
            } else if e.started {
                AqExit::Completed
            } else {
                AqExit::Dropped
            };
            let active = if e.started { now_ms.saturating_sub(e.started_at) } else { 0 };
            let waited = if e.started { e.started_at } else { now_ms }.saturating_sub(e.queued_at);
            if exit == AqExit::Completed {
                self.learn(e.kind, e.spell, clamp_ms(active));
            }
            self.push_history(AqHistory {
                id: e.id,
                kind: e.kind,
                group: e.group,
                target: e.target,
                spell: e.spell,
                exit: exit as u8,
                special: e.special as u8,
                _pad: [0; 2],
                queued_for_ms: clamp_ms(waited),
                active_ms: clamp_ms(active),
                ended_at_ms: now_ms,
            });
            let m = &mut self.entries[i];
            m.exit = exit;
            m.left_at = now_ms;
            m.current = false;
            if self.hover_id == m.id {
                self.hover_id = 0;
            }
        }
    }

    fn alloc(&mut self) -> Option<usize> {
        if let Some(i) = self.entries.iter().position(|e| !e.used) {
            return Some(i);
        }
        // Full: the leaving row that left first gives its slot up.
        let mut best: Option<usize> = None;
        for (i, e) in self.entries.iter().enumerate() {
            if e.used && e.exit != AqExit::None && best.is_none_or(|b| e.left_at < self.entries[b].left_at) {
                best = Some(i);
            }
        }
        best
    }

    fn push_history(&mut self, h: AqHistory) {
        self.history[self.history_head] = h;
        self.history_head = (self.history_head + 1) % HISTORY_CAP;
        self.history_len = (self.history_len + 1).min(HISTORY_CAP);
    }

    /// History, newest first.
    pub fn history_at(&self, i: usize) -> Option<AqHistory> {
        if i >= self.history_len {
            return None;
        }
        let idx = (self.history_head + HISTORY_CAP - 1 - i) % HISTORY_CAP;
        Some(self.history[idx])
    }

    /// History rows held.
    pub fn history_len(&self) -> usize {
        self.history_len
    }

    fn learn(&mut self, kind: u16, spell: u32, ms: u32) {
        self.touch += 1;
        let touch = self.touch;
        if let Some(s) = self.sigs.iter_mut().find(|s| s.used && s.kind == kind && s.spell == spell) {
            s.stats.add(ms);
            s.touched = touch;
            return;
        }
        let slot = match self.sigs.iter().position(|s| !s.used) {
            Some(i) => i,
            None => {
                let mut oldest = 0;
                for (i, s) in self.sigs.iter().enumerate() {
                    if s.touched < self.sigs[oldest].touched {
                        oldest = i;
                    }
                }
                oldest
            }
        };
        let mut stats = DurationStats::EMPTY;
        stats.add(ms);
        self.sigs[slot] = Sig { used: true, kind, spell, touched: touch, stats };
    }

    /// Observed durations of an action and spell (`count == 0` = none).
    pub fn learned(&self, kind: u16, spell: u32) -> DurationStats {
        self.sigs
            .iter()
            .find(|s| s.used && s.kind == kind && s.spell == spell)
            .map(|s| s.stats)
            .unwrap_or(DurationStats::EMPTY)
    }

    /// Seed one observation (tests, or a host restoring what it learned).
    pub fn learn_observation(&mut self, kind: u16, spell: u32, ms: u32) {
        self.learn(kind, spell, ms);
    }

    fn find_live(&self, id: u32) -> Option<usize> {
        if id == 0 {
            return None;
        }
        self.entries.iter().position(|e| e.live() && e.id == id)
    }

    /// Mark a live row cancelled and return the (type, group) to send, or `None`.
    pub fn request_cancel(&mut self, id: u32) -> Option<(u16, u16)> {
        let i = self.find_live(id)?;
        let e = &mut self.entries[i];
        e.pending_cancel = true;
        e.press = 1.0;
        Some((e.kind, e.group))
    }

    /// Mark the row and every live row queued after it cancelled; write their keys last to first
    /// (the order to send them in) and return how many were written.
    pub fn cancel_after(&mut self, id: u32, out: &mut [(u16, u16)]) -> usize {
        let Some(i) = self.find_live(id) else {
            return 0;
        };
        let from = self.entries[i].order;
        self.cancel_where(out, |e| e.order >= from)
    }

    /// Mark every live row cancelled; write their keys last to first and return the count.
    pub fn cancel_all(&mut self, out: &mut [(u16, u16)]) -> usize {
        self.cancel_where(out, |_| true)
    }

    fn cancel_where(&mut self, out: &mut [(u16, u16)], pick: impl Fn(&Entry) -> bool) -> usize {
        let mut idx = [0u8; QUEUE_CAP];
        let n = self.sorted_live(&mut idx);
        let mut w = 0;
        for k in (0..n).rev() {
            let e = &mut self.entries[idx[k] as usize];
            if !pick(e) {
                continue;
            }
            if w >= out.len() {
                break;
            }
            e.pending_cancel = true;
            out[w] = (e.kind, e.group);
            w += 1;
        }
        w
    }

    /// Indices of live entries in queue order.
    fn sorted_live(&self, out: &mut [u8; QUEUE_CAP]) -> usize {
        let mut n = 0;
        for (i, e) in self.entries.iter().enumerate() {
            if e.live() {
                out[n] = i as u8;
                n += 1;
            }
        }
        // Insertion sort: n is small and the order is nearly sorted frame to frame.
        for a in 1..n {
            let mut b = a;
            while b > 0 && self.entries[out[b - 1] as usize].order > self.entries[out[b] as usize].order {
                out.swap(b - 1, b);
                b -= 1;
            }
        }
        n
    }

    /// Squash a row as pressed.
    pub fn press(&mut self, id: u32) {
        if let Some(i) = self.find_live(id) {
            self.entries[i].press = 1.0;
        }
    }

    /// Hover a row (0 = none).
    pub fn set_hover(&mut self, id: u32) {
        self.hover_id = if self.find_live(id).is_some() { id } else { 0 };
    }

    /// The hovered row id, 0 for none.
    pub fn hover_id(&self) -> u32 {
        self.hover_id
    }

    /// Lay the rows out: computes each row's target rect and base scale in content space (before
    /// the scroll window shifts it). A row seen for the first time is placed at its target;
    /// afterwards `tick` slides it there.
    pub fn layout(&mut self, p: &AqLayout) {
        self.layout = *p;
        let mode = AqMode::from_u32(p.mode);
        let dir = Direction::from_u32(p.direction);
        let cell = max_f32(p.cell_px, 1.0);
        let gap = max_f32(p.gap, 0.0);
        let row_h = max_f32(p.row_h, 1.0);
        let width = max_f32(p.width, cell);
        let mut idx = [0u8; QUEUE_CAP];
        let n = self.sorted_live(&mut idx);
        let rows_mode = matches!(mode, AqMode::List | AqMode::Ticker);
        // List and Ticker only run down or up.
        let list_neg = matches!(dir, Direction::Up | Direction::Left);
        let (main_y, main_neg) = if rows_mode { (true, list_neg) } else { (!dir.horizontal(), dir.negative()) };
        let wrap = if matches!(mode, AqMode::Strip | AqMode::List) { p.wrap } else { 0 };
        let over = Overflow::from_u32(p.overflow);
        let (item_w, item_h) = if rows_mode { (width, row_h) } else { (cell, cell) };
        let (item_main, item_cross) = if main_y { (item_h, item_w) } else { (item_w, item_h) };
        let item = if rows_mode { row_h } else { cell };
        // The room: a line runs along the main axis, lines stack on the positive cross axis, and the
        // strip (page indicator or badge) takes its height from whichever of them is vertical.
        let main_reach = reach(p.room, main_y, main_neg);
        let cross_reach = reach(p.room, !main_y, false);
        let strip = strip_h(item, p.text_px) + gap;
        let fit_in = |m: f32, c: f32| -> Fit {
            if mode == AqMode::Focus {
                // The current action large, then small ones.
                let rest = m - cell * FOCUS_BIG - gap;
                let small = cell * FOCUS_SMALL;
                let per_line = if !m.is_finite() {
                    u32::MAX
                } else if rest >= small {
                    fit_count(rest, small, gap).saturating_add(1)
                } else {
                    1
                };
                Fit { per_line, lines: 1 }
            } else {
                Fit { per_line: fit_count(m, item_main, gap), lines: fit_count(c, item_cross, gap) }
            }
        };
        let fit = fit_in(main_reach, cross_reach);
        let fit_strip = if main_y { fit_in(main_reach - strip, cross_reach) } else { fit_in(main_reach, cross_reach - strip) };
        // Ticker shows one row: it scrolls or pages through the rest, or counts them.
        let flow = match (mode, over) {
            (AqMode::Ticker, Overflow::FadeScroll | Overflow::Pages) => plan_flow(n as u32, 0, 1, over),
            (AqMode::Ticker, _) => plan_flow(n as u32, 0, 1, Overflow::Count),
            _ => plan_fit(n as u32, wrap, p.max_visible, over, fit, fit_strip),
        };
        self.view.set_flow(flow);
        self.overflow = flow.hidden;
        self.main_y = main_y;
        self.main_neg = main_neg;
        // A single line scrolls along its own axis; wrapped lines stack and scroll on the positive cross axis.
        let (axis_y, axis_neg) = if flow.wrap > 0 { (!main_y, false) } else { (main_y, main_neg) };
        self.track.reset(axis_y, axis_neg);
        let line_pitch = if rows_mode { width + gap } else { cell + gap };
        // (w, h, base scale, step along the main axis)
        let slot = |k: usize| -> (f32, f32, f32, f32) {
            match mode {
                // Every icon is full size; the current one carries a ring when drawn.
                AqMode::Strip => (cell, cell, 1.0, cell),
                AqMode::Focus => {
                    let s = if k == 0 { FOCUS_BIG } else { FOCUS_SMALL };
                    (cell * s, cell * s, 1.0, cell * s)
                }
                AqMode::List | AqMode::Ticker => (width, row_h, 1.0, row_h),
            }
        };
        // (x, y, unit, unit start along the scroll axis) of slot `k`; `at` is the running main-axis offset.
        let place = |k: usize, at: f32, w: f32, h: f32, step: f32| -> (f32, f32, u32, f32) {
            let (u, main, cross, start) = if flow.wrap > 0 {
                let (line, j) = flow.slot(k as u32);
                (line, j as f32 * (step + gap), line as f32 * line_pitch, line as f32 * line_pitch)
            } else {
                (k as u32, at, 0.0, at)
            };
            let m = along(main_neg, main, if main_y { h } else { w });
            let (x, y) = if main_y { (cross, m) } else { (m, cross) };
            (x, y, u, start)
        };
        let laid = flow.laid as usize;
        let mut at = 0.0f32;
        for (k, &ix) in idx[..n].iter().enumerate() {
            let i = ix as usize;
            if k >= laid {
                self.entries[i].visible = false;
                continue;
            }
            let (w, h, scale, step) = slot(k);
            let (tx, ty, u, start) = place(k, at, w, h, step);
            self.track.start(u as usize, start);
            at += step + gap;
            let e = &mut self.entries[i];
            e.visible = true;
            e.unit = u as u16;
            e.tx = tx;
            e.ty = ty;
            e.w = w;
            e.h = h;
            e.base_scale = scale;
            if !e.placed {
                e.placed = true;
                e.x = tx;
                e.y = ty;
                e.vx = 0.0;
                e.vy = 0.0;
            }
        }
        self.track.end(if flow.wrap > 0 { flow.units_total as f32 * line_pitch } else { at });
        // The page indicator or the "+N" badge: a strip under the whole block (over it when the rows
        // grow up), in every mode.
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
        for e in self.entries.iter().filter(|e| e.live() && e.visible && (e.unit as u32) < vis) {
            b[0] = min_f32(b[0], e.tx);
            b[1] = min_f32(b[1], e.ty);
            b[2] = max_f32(b[2], e.tx + e.w);
            b[3] = max_f32(b[3], e.ty + e.h);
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

    /// Id of the live row for an engine (kind, group) pair.
    pub fn find(&self, kind: u16, group: u16) -> Option<u32> {
        self.entries.iter().find(|e| e.live() && e.kind == kind && e.group == group).map(|e| e.id)
    }

    /// Advance animations by `dt_ms`. `motion` scales their length: 1 = authored, 0 = snap.
    pub fn tick(&mut self, dt_ms: f32, motion: f32) {
        let dt = max_f32(dt_ms, 0.0);
        let snap = !(motion > 0.0);
        let hover_id = self.hover_id;
        let p = self.layout;
        let style = AnimStyle::from_u32(p.anim_style);
        let (enter_ms, exit_ms) = (style_ms(style, p.enter_ms), style_ms(style, p.exit_ms));
        let slide = slide_smooth_s(p.slide_ms) * motion;
        self.view.tick(dt, p.slide_ms, motion);
        for e in self.entries.iter_mut() {
            if !e.used {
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
            e.press = if snap { 0.0 } else { max_f32(0.0, e.press - dt / (PRESS_MS * motion)) };
            let hov = if e.live() && e.id == hover_id { 1.0 } else { 0.0 };
            e.hover = if snap { hov } else { approach(e.hover, hov, dt, HOVER_TAU_MS * motion) };
            if e.exit != AqExit::None {
                e.exit_t = advance(e.exit_t, dt, exit_ms, motion);
                if e.exit_t >= 1.0 {
                    *e = Entry::EMPTY;
                }
            }
        }
    }

    fn row_of(&self, e: &Entry) -> AqRow {
        let now = self.now;
        let stats = self.learned(e.kind, e.spell);
        let end = if e.exit == AqExit::None { now } else { e.left_at };
        let active = if e.started { end.saturating_sub(e.started_at) } else { 0 };
        let waited = if e.started { e.started_at } else { end }.saturating_sub(e.queued_at);
        let mut flags = 0u32;
        if e.current {
            flags |= ROW_CURRENT;
        }
        if e.special {
            flags |= ROW_SPECIAL;
        }
        if e.pending_cancel {
            flags |= ROW_PENDING_CANCEL;
        }
        if action_has_position(e.kind) {
            flags |= ROW_HAS_POS;
        }
        if action_has_target(e.kind) && e.target != OBJECT_INVALID {
            flags |= ROW_HAS_TARGET;
        }
        if e.started {
            flags |= ROW_STARTED;
        }
        if e.exit != AqExit::None {
            flags |= ROW_LEAVING;
        }
        if e.spell != NO_SPELL {
            flags |= ROW_HAS_SPELL;
        }
        if e.visible {
            flags |= ROW_VISIBLE;
        }
        let (expected, progress) = if stats.count > 0 {
            flags |= ROW_HAS_ESTIMATE;
            let mean = max_f32(stats.mean_ms() as f32, 1.0);
            let p = if e.started { min_f32(active as f32 / mean, 1.0) } else { 0.0 };
            if e.started && active > stats.max_ms as u64 {
                flags |= ROW_OVERDUE;
            }
            (stats.mean_ms(), p)
        } else {
            (0, 0.0)
        };
        let style = AnimStyle::from_u32(self.layout.anim_style);
        let look = enter_look(style, e.enter);
        let mut alpha = look.alpha;
        let mut offset = look.offset;
        let mut scale = e.base_scale * look.scale * (1.0 + 0.06 * e.hover) * (1.0 - 0.08 * e.press);
        let mut glow = 0.0;
        let mut dy = 0.0;
        let k = cubic_out(e.exit_t);
        if e.exit == AqExit::Completed {
            glow = 1.0 - k;
        }
        if e.exit != AqExit::None && style != AnimStyle::Pop {
            let out = exit_look(style, e.exit_t);
            alpha *= out.alpha;
            scale *= out.scale;
            offset += out.offset;
        } else {
            // Pop leaves each way in its own manner.
            match e.exit {
                AqExit::None => {}
                AqExit::Completed => {
                    alpha *= 1.0 - k;
                    scale *= 1.0 + 0.25 * k;
                }
                AqExit::Cancelled => {
                    alpha *= 1.0 - k;
                    scale *= 1.0 - 0.4 * k;
                    dy = e.h * 0.5 * k;
                }
                AqExit::Cleared => {
                    alpha *= 1.0 - k;
                    scale *= 1.0 - 0.1 * k;
                }
                AqExit::Dropped => {
                    alpha *= 1.0 - k;
                    scale *= 1.0 - 0.2 * k;
                }
            }
        }
        if e.pending_cancel && e.exit == AqExit::None {
            alpha *= 0.5;
        }
        if !e.visible && e.exit == AqExit::None {
            alpha = 0.0;
        }
        alpha *= self.view.unit_alpha(e.unit as u32);
        let along_main = offset * if self.main_y { e.h } else { e.w } * if self.main_neg { -1.0 } else { 1.0 };
        let [sx, sy] = self.track.shift(self.view.scroll);
        let (ox, oy) = if self.main_y { (0.0, along_main) } else { (along_main, 0.0) };
        AqRow {
            id: e.id,
            kind: e.kind,
            group: e.group,
            target: e.target,
            spell: e.spell,
            pos: e.pos,
            flags,
            exit: e.exit as u8,
            _pad: [0; 3],
            queued_for_ms: clamp_ms(waited),
            active_ms: clamp_ms(active),
            expected_ms: expected,
            samples: stats.count,
            progress,
            rect: [e.x + sx + ox, e.y + sy + oy + dy, e.w, e.h],
            alpha: clamp_f32(alpha, 0.0, 1.0),
            scale: max_f32(scale, 0.0),
            glow,
            hover: e.hover,
            press: e.press,
            distance_m: 0.0,
            text: [TextSpan::default(); TEXT_SLOTS],
        }
    }

    /// Write the rows in draw order: live rows in queue order, then leaving rows, then (List
    /// mode) up to `history` history rows under the live ones. Returns the summary.
    pub fn rows(&self, out: &mut [AqRow]) -> AqFrame {
        let v = &self.view;
        let mut f = AqFrame {
            overflow: self.overflow,
            more_rect: self.more_rect,
            page: v.page,
            pages: v.pages(),
            scroll: v.scroll,
            scroll_max: if v.scrollable() { super::hud_panel::scroll_max(v.flow.units_total, v.flow.units_vis) } else { 0.0 },
            pager_rect: self.pager_rect,
            ..AqFrame::default()
        };
        let vis = v.flow.units_vis;
        let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let mut idx = [0u8; QUEUE_CAP];
        let n = self.sorted_live(&mut idx);
        f.live = n as u32;
        let mut w = 0usize;
        for &ix in &idx[..n] {
            let e = &self.entries[ix as usize];
            if w >= out.len() {
                break;
            }
            out[w] = self.row_of(e);
            // The window: rows at their content place, as the first units of the scroll show them.
            if e.visible && (e.unit as u32) < vis {
                grow(&mut bounds, [e.tx, e.ty, e.w, e.h]);
            }
            w += 1;
        }
        if self.overflow > 0 {
            grow(&mut bounds, self.more_rect);
        }
        if self.pager_rect[2] > 0.0 {
            grow(&mut bounds, self.pager_rect);
        }
        for e in self.entries.iter().filter(|e| e.used && e.exit != AqExit::None) {
            if w >= out.len() {
                break;
            }
            out[w] = self.row_of(e);
            w += 1;
        }
        let moves = v.pages() > 1 || v.scrollable();
        f.clip = window_clip(self.window_bounds(), moves);
        let p = self.layout;
        // History sits under the window and its badge, but not while the live rows scroll or page:
        // the window then holds the queue alone and the indicator closes the panel.
        if AqMode::from_u32(p.mode) == AqMode::List && p.history > 0 && !moves {
            let dir = Direction::from_u32(p.direction);
            let neg = matches!(dir, Direction::Up | Direction::Left);
            let row_h = max_f32(p.row_h, 1.0);
            let gap = max_f32(p.gap, 0.0);
            let width = max_f32(p.width, max_f32(p.cell_px, 1.0));
            // Under the window and its badge, as many as the room has left: the live rows come first.
            let mut at = if bounds[0] <= bounds[2] { max_f32(if neg { -bounds[1] } else { bounds[3] }, 0.0) + gap * 3.0 } else { 0.0 };
            let room = reach(p.room, true, neg);
            let fits = if room.is_finite() { max_f32((room - at + gap) / (row_h + gap) + 1e-3, 0.0) as usize } else { usize::MAX };
            let shown = (p.history as usize).min(self.history_len).min(fits);
            for i in 0..shown {
                if w >= out.len() {
                    break;
                }
                let Some(h) = self.history_at(i) else { break };
                let stats = self.learned(h.kind, h.spell);
                let rect = [0.0, along(neg, at, row_h), width, row_h];
                grow(&mut bounds, rect);
                at += row_h + gap;
                let mut flags = ROW_HISTORY | ROW_VISIBLE;
                if h.special != 0 {
                    flags |= ROW_SPECIAL;
                }
                if action_has_position(h.kind) {
                    flags |= ROW_HAS_POS;
                }
                if action_has_target(h.kind) && h.target != OBJECT_INVALID {
                    flags |= ROW_HAS_TARGET;
                }
                if h.spell != NO_SPELL {
                    flags |= ROW_HAS_SPELL;
                }
                if h.active_ms > 0 || h.exit == AqExit::Completed as u8 {
                    flags |= ROW_STARTED;
                }
                if stats.count > 0 {
                    flags |= ROW_HAS_ESTIMATE;
                }
                out[w] = AqRow {
                    id: h.id,
                    kind: h.kind,
                    group: h.group,
                    target: h.target,
                    spell: h.spell,
                    pos: [0.0; 3],
                    flags,
                    exit: h.exit,
                    _pad: [0; 3],
                    queued_for_ms: h.queued_for_ms,
                    active_ms: h.active_ms,
                    expected_ms: stats.mean_ms(),
                    samples: stats.count,
                    progress: 0.0,
                    rect,
                    alpha: 0.55,
                    scale: 1.0,
                    glow: 0.0,
                    hover: 0.0,
                    press: 0.0,
                    distance_m: 0.0,
                    text: [TextSpan::default(); TEXT_SLOTS],
                };
                w += 1;
                f.history += 1;
            }
        }
        f.rows = w as u32;
        f.bounds = if bounds[0] <= bounds[2] { bounds } else { [0.0; 4] };
        f
    }

    /// Detail of a live or leaving row by id.
    pub fn detail(&self, id: u32) -> Option<AqDetail> {
        let e = self.entries.iter().find(|e| e.used && e.id == id)?;
        Some(AqDetail {
            row: self.row_of(e),
            stats: self.learned(e.kind, e.spell),
            age_ms: clamp_ms(self.now.saturating_sub(e.queued_at)),
            _pad: 0,
        })
    }

    /// The live row under a point (anchor-relative), 0 for none. Leaving and hidden rows do not take clicks.
    /// The page indicator's halves answer `HIT_PAGE_PREV` / `HIT_PAGE_NEXT`; rows scrolled out of
    /// the window take no click.
    pub fn hit_test(&self, x: f32, y: f32) -> u32 {
        let pager = pager_hit(self.pager_rect, x, y);
        if pager != 0 {
            return pager;
        }
        let [sx, sy] = self.track.shift(self.view.scroll);
        let mut idx = [0u8; QUEUE_CAP];
        let n = self.sorted_live(&mut idx);
        for &ix in &idx[..n] {
            let e = &self.entries[ix as usize];
            if e.visible && self.view.takes_hit(e.unit as u32) && rect_contains([e.x + sx, e.y + sy, e.w, e.h], x, y) {
                return e.id;
            }
        }
        0
    }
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

    fn s(kind: u16, group: u16, current: bool) -> AqSample {
        AqSample { kind, group, target: 0x10, pos: [1.0, 2.0, 3.0], special: 0, current: current as u8, _pad: [0; 2] }
    }

    fn rows(m: &ActionQueueModel) -> ([AqRow; 96], AqFrame) {
        let mut out = [AqRow::default(); 96];
        let f = m.rows(&mut out);
        (out, f)
    }

    #[test]
    fn diff_keeps_ids_and_times_stable() {
        let mut m = ActionQueueModel::new();
        m.ingest(&[s(4, 1, true), s(3, 2, false)], 1000);
        let (r, f) = rows(&m);
        assert_eq!(f.live, 2);
        let (a, b) = (r[0].id, r[1].id);
        assert_ne!(a, b);
        m.ingest(&[s(4, 1, true), s(3, 2, false)], 1500);
        let (r, _) = rows(&m);
        assert_eq!((r[0].id, r[1].id), (a, b));
        assert_eq!(r[0].active_ms, 500);
        assert!(r[0].flags & ROW_STARTED != 0);
        assert_eq!(r[1].queued_for_ms, 500);
        assert_eq!(r[1].active_ms, 0);
    }

    #[test]
    fn completed_alone_learns_a_duration_and_estimates_after() {
        let mut m = ActionQueueModel::new();
        m.note_spell(4, 7, 99);
        m.ingest(&[s(4, 7, true)], 0);
        let (r, _) = rows(&m);
        assert_eq!(r[0].spell, 99);
        assert!(r[0].flags & ROW_HAS_ESTIMATE == 0, "nothing observed yet");
        assert_eq!(r[0].expected_ms, 0);
        m.ingest(&[], 2000);
        assert_eq!(m.history_at(0).unwrap().exit, AqExit::Completed as u8);
        assert_eq!(m.learned(4, 99).count, 1);
        m.note_spell(4, 8, 99);
        m.ingest(&[s(4, 8, true)], 3000);
        m.ingest(&[s(4, 8, true)], 4000);
        let (r, _) = rows(&m);
        let live = r.iter().find(|r| r.flags & ROW_LEAVING == 0 && r.id != 0).unwrap();
        assert!(live.flags & ROW_HAS_ESTIMATE != 0);
        assert_eq!(live.expected_ms, 2000);
        assert_eq!(live.samples, 1);
        assert!((live.progress - 0.5).abs() < 1e-6);
    }

    #[test]
    fn several_vanishing_at_once_are_cleared_and_not_learned() {
        let mut m = ActionQueueModel::new();
        m.ingest(&[s(1, 1, true), s(2, 2, false), s(3, 3, false)], 0);
        m.ingest(&[], 500);
        for i in 0..3 {
            assert_eq!(m.history_at(i).unwrap().exit, AqExit::Cleared as u8);
        }
        assert_eq!(m.learned(1, NO_SPELL).count, 0);
    }

    #[test]
    fn requested_cancel_exits_cancelled_and_queued_vanish_is_dropped() {
        let mut m = ActionQueueModel::new();
        m.ingest(&[s(1, 1, true), s(2, 2, false)], 0);
        let (r, _) = rows(&m);
        assert_eq!(m.request_cancel(r[1].id), Some((2, 2)));
        m.ingest(&[s(1, 1, true)], 100);
        assert_eq!(m.history_at(0).unwrap().exit, AqExit::Cancelled as u8);
        m.ingest(&[s(1, 1, true), s(5, 5, false)], 200);
        m.ingest(&[s(1, 1, true)], 300);
        assert_eq!(m.history_at(0).unwrap().exit, AqExit::Dropped as u8);
    }

    #[test]
    fn reused_key_is_a_new_row() {
        let mut m = ActionQueueModel::new();
        m.ingest(&[s(1, 1, true)], 0);
        let first = rows(&m).0[0].id;
        m.ingest(&[], 100);
        m.ingest(&[s(1, 1, true)], 200);
        let (r, _) = rows(&m);
        let live = r.iter().find(|r| r.id != 0 && r.flags & ROW_LEAVING == 0).unwrap();
        assert_ne!(live.id, first);
    }

    #[test]
    fn cancel_after_and_all_go_last_to_first() {
        let mut m = ActionQueueModel::new();
        m.ingest(&[s(1, 1, true), s(2, 2, false), s(3, 3, false), s(4, 4, false)], 0);
        let (r, _) = rows(&m);
        let mut out = [(0u16, 0u16); 8];
        let n = m.cancel_after(r[1].id, &mut out);
        assert_eq!(&out[..n], &[(4, 4), (3, 3), (2, 2)]);
        let n = m.cancel_all(&mut out);
        assert_eq!(&out[..n], &[(4, 4), (3, 3), (2, 2), (1, 1)]);
        assert_eq!(m.cancel_after(12345, &mut out), 0);
    }

    #[test]
    fn leaving_rows_animate_out_and_free_their_slot() {
        let mut m = ActionQueueModel::new();
        m.ingest(&[s(1, 1, true)], 0);
        m.layout(&AqLayout::default());
        m.ingest(&[], 10);
        m.tick(EXIT_MS * 0.5, 1.0);
        let (r, f) = rows(&m);
        assert_eq!(f.live, 0);
        assert!(r[0].flags & ROW_LEAVING != 0);
        assert!(r[0].alpha < 1.0 && r[0].glow > 0.0);
        m.tick(EXIT_MS, 1.0);
        assert_eq!(rows(&m).1.rows, 0);
    }

    #[test]
    fn zero_motion_snaps_everything() {
        let mut m = ActionQueueModel::new();
        m.ingest(&[s(1, 1, true), s(2, 2, false)], 0);
        m.layout(&AqLayout::default());
        m.tick(0.0, 0.0);
        let (r, _) = rows(&m);
        assert_eq!(r[0].alpha, 1.0);
        assert!((r[0].scale - 1.0).abs() < 1e-5);
        assert!((r[1].scale - 1.0).abs() < 1e-5, "a queued icon is as big as the current one");
    }

    #[test]
    fn strip_lays_out_along_each_direction() {
        let mut m = ActionQueueModel::new();
        m.ingest(&[s(1, 1, true), s(2, 2, false)], 0);
        let mut p = AqLayout { cell_px: 40.0, gap: 4.0, ..AqLayout::default() };
        for (d, second) in [(0u32, [44.0, 0.0]), (1, [-84.0, 0.0]), (2, [0.0, 44.0]), (3, [0.0, -84.0])] {
            let mut m2 = ActionQueueModel::new();
            m2.ingest(&[s(1, 1, true), s(2, 2, false)], 0);
            p.direction = d;
            m2.layout(&p);
            let (r, _) = rows(&m2);
            assert_eq!([r[1].rect[0], r[1].rect[1]], second, "direction {d}");
        }
        m.layout(&p);
    }

    #[test]
    fn overflow_counts_hidden_rows_and_places_the_badge() {
        let mut m = ActionQueueModel::new();
        let samples: [AqSample; 5] = core::array::from_fn(|i| s(i as u16, i as u16, i == 0));
        m.ingest(&samples, 0);
        m.layout(&AqLayout { max_visible: 3, ..AqLayout::default() });
        let (r, f) = rows(&m);
        assert_eq!(f.overflow, 2);
        assert!(r[3].flags & ROW_VISIBLE == 0 && r[3].alpha == 0.0);
        assert_eq!(f.more_rect, [0.0, 44.0, 48.0, 24.0], "under the three shown, at the anchor's end");
    }

    #[test]
    fn list_mode_appends_history_rows() {
        let mut m = ActionQueueModel::new();
        m.ingest(&[s(1, 1, true)], 0);
        m.ingest(&[], 100);
        m.ingest(&[s(2, 2, true)], 200);
        m.layout(&AqLayout { mode: AqMode::List as u32, history: 5, ..AqLayout::default() });
        m.tick(1000.0, 1.0);
        let (r, f) = rows(&m);
        assert_eq!(f.history, 1);
        let h = r[..f.rows as usize].iter().find(|r| r.flags & ROW_HISTORY != 0).unwrap();
        assert_eq!(h.exit, AqExit::Completed as u8);
        assert!(h.rect[1] > 0.0);
    }

    #[test]
    fn ticker_shows_one_and_counts_the_rest() {
        let mut m = ActionQueueModel::new();
        m.ingest(&[s(1, 1, true), s(2, 2, false), s(3, 3, false)], 0);
        m.layout(&AqLayout { mode: AqMode::Ticker as u32, ..AqLayout::default() });
        let (_, f) = rows(&m);
        assert_eq!(f.overflow, 2);
    }

    #[test]
    fn hit_test_finds_visible_live_rows_only() {
        let mut m = ActionQueueModel::new();
        m.ingest(&[s(1, 1, true), s(2, 2, false)], 0);
        m.layout(&AqLayout::default());
        let (r, _) = rows(&m);
        assert_eq!(m.hit_test(50.0, 10.0), r[1].id);
        assert_eq!(m.hit_test(-5.0, 10.0), 0);
        m.ingest(&[s(1, 1, true)], 10);
        assert_eq!(m.hit_test(50.0, 10.0), 0, "a leaving row takes no click");
    }

    #[test]
    fn overdue_flags_runs_past_every_observation() {
        let mut m = ActionQueueModel::new();
        m.learn_observation(7, NO_SPELL, 1000);
        m.ingest(&[s(7, 1, true)], 0);
        m.ingest(&[s(7, 1, true)], 1500);
        let (r, _) = rows(&m);
        assert!(r[0].flags & ROW_OVERDUE != 0);
        assert_eq!(r[0].progress, 1.0);
    }

    #[test]
    fn full_queue_counts_dropped_samples() {
        let mut m = ActionQueueModel::new();
        let many: [AqSample; QUEUE_CAP + 3] = core::array::from_fn(|i| s(i as u16, 0, i == 0));
        m.ingest(&many, 0);
        assert_eq!(m.live_count(), QUEUE_CAP);
        assert_eq!(m.dropped_samples(), 3);
    }

    #[test]
    fn history_ring_keeps_the_newest() {
        let mut m = ActionQueueModel::new();
        for i in 0..(HISTORY_CAP as u64 + 5) {
            m.ingest(&[s(i as u16, 0, true)], i * 10);
            m.ingest(&[], i * 10 + 5);
            m.tick(EXIT_MS + 1.0, 1.0);
        }
        assert_eq!(m.history_len(), HISTORY_CAP);
        assert_eq!(m.history_at(0).unwrap().kind, HISTORY_CAP as u16 + 4);
    }

    #[test]
    fn reset_keeps_learned_durations() {
        let mut m = ActionQueueModel::new();
        m.learn_observation(1, NO_SPELL, 500);
        m.ingest(&[s(1, 1, true)], 0);
        m.reset();
        assert_eq!(m.live_count(), 0);
        assert_eq!(m.history_len(), 0);
        assert_eq!(m.learned(1, NO_SPELL).count, 1);
        m.forget_learned();
        assert_eq!(m.learned(1, NO_SPELL).count, 0);
    }

    #[test]
    fn signatures_evict_the_least_recent() {
        let mut m = ActionQueueModel::new();
        for k in 0..(SIG_CAP as u16 + 1) {
            m.learn_observation(k, NO_SPELL, 10);
        }
        assert_eq!(m.learned(0, NO_SPELL).count, 0);
        assert_eq!(m.learned(SIG_CAP as u16, NO_SPELL).count, 1);
    }

    #[test]
    fn position_and_target_follow_the_wire_format() {
        assert!(action_has_position(0) && action_has_position(19) && !action_has_position(1));
        assert!(!action_has_target(0) && !action_has_target(2) && action_has_target(4));
        assert!(action_carries_spell(4) && action_carries_spell(19) && !action_carries_spell(12));
    }

    fn many(n: usize) -> ActionQueueModel {
        let mut m = ActionQueueModel::new();
        let samples: [AqSample; 12] = core::array::from_fn(|i| s(i as u16 + 1, i as u16 + 1, i == 0));
        m.ingest(&samples[..n], 0);
        m
    }

    fn id_at(m: &ActionQueueModel, k: usize) -> u32 {
        rows(m).0[k].id
    }

    #[test]
    fn strip_wraps_into_lines_below() {
        let mut m = many(5);
        m.layout(&AqLayout { wrap: 2, max_visible: 0, ..AqLayout::default() });
        let (r, f) = rows(&m);
        assert_eq!([r[1].rect[0], r[1].rect[1]], [44.0, 0.0]);
        assert_eq!([r[2].rect[0], r[2].rect[1]], [0.0, 44.0], "third row starts the second line");
        assert_eq!([r[4].rect[0], r[4].rect[1]], [0.0, 88.0]);
        assert_eq!(f.bounds, [0.0, 0.0, 84.0, 128.0]);
        let mut v = many(5);
        v.layout(&AqLayout { wrap: 2, max_visible: 0, direction: Direction::Down as u32, ..AqLayout::default() });
        assert_eq!(rows(&v).0[2].rect[..2], [44.0, 0.0], "vertical lines stack rightward");
        let mut l = many(5);
        l.layout(&AqLayout { wrap: 2, max_visible: 0, direction: Direction::Left as u32, ..AqLayout::default() });
        let (r, _) = rows(&l);
        assert_eq!(r[0].rect[..2], [-40.0, 0.0]);
        assert_eq!(r[2].rect[..2], [-40.0, 44.0], "a wrapped line starts back at the anchor's side");
    }

    #[test]
    fn list_wraps_into_columns() {
        let mut m = many(5);
        m.layout(&AqLayout { mode: AqMode::List as u32, wrap: 2, max_visible: 0, history: 0, ..AqLayout::default() });
        let (r, _) = rows(&m);
        assert_eq!(r[1].rect[..2], [0.0, 36.0]);
        assert_eq!(r[2].rect[..2], [244.0, 0.0], "a column is the row width plus the gap");
    }

    #[test]
    fn count_mode_wraps_the_badge_too() {
        let mut m = many(6);
        m.layout(&AqLayout { wrap: 2, max_visible: 3, ..AqLayout::default() });
        let (r, f) = rows(&m);
        assert_eq!(f.overflow, 3);
        assert_eq!(r[3].alpha, 0.0);
        assert_eq!(f.more_rect, [0.0, 88.0, 48.0, 24.0], "the badge sits under both lines");
    }

    #[test]
    fn fade_scroll_keeps_a_window_and_scrolls_it() {
        let mut m = many(6);
        let p = AqLayout { overflow: Overflow::FadeScroll as u32, max_visible: 3, ..AqLayout::default() };
        m.layout(&p);
        m.tick(1000.0, 0.0);
        let (r, f) = rows(&m);
        assert_eq!(f.overflow, 0, "nothing is counted away");
        assert_eq!(f.bounds, [0.0, 0.0, 128.0, 40.0], "three cells wide");
        assert_eq!(f.scroll_max, 3.0);
        assert_eq!(r[2].alpha, super::super::hud_panel::EDGE_ALPHA, "the last in view fades: more beyond");
        assert_eq!(r[3].alpha, 0.0);
        assert!(m.wheel(2.0));
        m.layout(&p);
        m.tick(16.0, 0.0);
        let (r, f) = rows(&m);
        assert_eq!(f.scroll, 2.0);
        assert_eq!(r[2].rect[0], 0.0, "row 2 now leads the window");
        assert_eq!(r[1].alpha, 0.0);
        assert_eq!(m.hit_test(10.0, 10.0), r[2].id);
        assert_eq!(m.hit_test(100.0, 10.0), r[4].id);
        let mut g = many(6);
        g.layout(&AqLayout { overflow: Overflow::Grow as u32, max_visible: 3, ..AqLayout::default() });
        assert!(!g.wheel(1.0), "a growing panel leaves the wheel to the game");
    }

    #[test]
    fn scroll_eases_over_the_slide_length() {
        let mut m = many(6);
        let p = AqLayout { overflow: Overflow::FadeScroll as u32, max_visible: 3, slide_ms: 300.0, ..AqLayout::default() };
        m.layout(&p);
        m.wheel(1.0);
        m.tick(16.0, 1.0);
        let f = rows(&m).1;
        assert!(f.scroll > 0.0 && f.scroll < 1.0, "eased, not snapped: {}", f.scroll);
    }

    #[test]
    fn pages_turn_with_an_indicator_after_the_window() {
        let mut m = many(7);
        let p = AqLayout { overflow: Overflow::Pages as u32, max_visible: 3, ..AqLayout::default() };
        m.layout(&p);
        m.tick(16.0, 0.0);
        let (r, f) = rows(&m);
        assert_eq!((f.page, f.pages), (0, 3));
        assert_eq!(f.pager_rect, [0.0, 44.0, 128.0, 24.0], "under the three cells, as wide as they are");
        assert_eq!(r[2].alpha, 1.0, "pages do not edge-fade");
        let mid = f.pager_rect[1] + 1.0;
        assert_eq!(m.hit_test(f.pager_rect[0] + 1.0, mid), super::super::hud_panel::HIT_PAGE_PREV);
        assert_eq!(m.hit_test(f.pager_rect[0] + f.pager_rect[2] - 1.0, mid), super::super::hud_panel::HIT_PAGE_NEXT);
        assert!(m.page_by(1));
        m.tick(16.0, 0.0);
        let (r, f) = rows(&m);
        assert_eq!(f.page, 1);
        assert_eq!(r[3].rect[0], 0.0);
        assert_eq!(m.hit_test(10.0, 10.0), r[3].id);
        m.page_by(9);
        m.tick(16.0, 0.0);
        let (r, f) = rows(&m);
        assert_eq!(f.page, 2);
        assert_eq!(r[6].rect[0], 0.0, "the last page holds the seventh row alone");
        assert_eq!(m.hit_test(50.0, 10.0), 0, "nothing past the last row");
    }

    #[test]
    fn ticker_pages_one_row_at_a_time() {
        let mut m = many(3);
        m.layout(&AqLayout { mode: AqMode::Ticker as u32, overflow: Overflow::Pages as u32, ..AqLayout::default() });
        m.tick(16.0, 0.0);
        let f = rows(&m).1;
        assert_eq!((f.pages, f.overflow), (3, 0));
        assert_eq!(f.pager_rect, [0.0, 36.0, 240.0, 19.6], "under the row, as wide as it");
        let mut g = many(3);
        g.layout(&AqLayout { mode: AqMode::Ticker as u32, overflow: Overflow::Grow as u32, ..AqLayout::default() });
        assert_eq!(rows(&g).1.overflow, 2, "a ticker that would grow counts instead");
    }

    /// One finished action in the history, then `live` queued ones.
    fn with_history(live: usize) -> ActionQueueModel {
        let mut m = ActionQueueModel::new();
        m.ingest(&[s(9, 9, true)], 0);
        m.ingest(&[], 100);
        let samples: [AqSample; 6] = core::array::from_fn(|i| s(i as u16 + 1, i as u16 + 1, i == 0));
        m.ingest(&samples[..live], 200);
        m
    }

    fn list(overflow: Overflow, max_visible: u32) -> AqLayout {
        AqLayout { mode: AqMode::List as u32, overflow: overflow as u32, max_visible, history: 3, text_px: 10.0, ..AqLayout::default() }
    }

    fn within(r: [f32; 4], c: [f32; 4]) -> bool {
        r[0] >= c[0] && r[1] >= c[1] && r[0] + r[2] <= c[0] + c[2] && r[1] + r[3] <= c[1] + c[3]
    }

    fn meets(a: [f32; 4], b: [f32; 4]) -> bool {
        a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
    }

    #[test]
    fn list_pages_keep_rows_in_the_window_and_the_pager_after_it() {
        let mut m = with_history(4);
        let p = list(Overflow::Pages, 2);
        m.layout(&p);
        m.tick(1000.0, 0.0);
        for page in 0..2 {
            let (r, f) = rows(&m);
            assert_eq!((f.page, f.pages), (page, 2));
            assert_eq!(f.clip, [0.0, 0.0, 240.0, 68.0], "two 32 px rows and a 4 px gap");
            assert_eq!(f.pager_rect, [0.0, 72.0, 240.0, 19.2], "its own strip, a gap past the window");
            assert_eq!(f.history, 0, "history hides while the queue pages");
            assert!(!meets(f.pager_rect, f.clip));
            for row in r[..f.rows as usize].iter().filter(|r| r.alpha > 0.0) {
                assert!(within(row.rect, f.clip), "page {page}: row {:?} leaves the window", row.rect);
                assert!(!meets(row.rect, f.pager_rect), "page {page}: row {:?} under the pager", row.rect);
            }
            assert_eq!(f.bounds, [0.0, 0.0, 240.0, 91.2]);
            m.page_by(1);
            m.tick(16.0, 0.0);
        }
        // Mid-turn the rows slide, but the window they are cut to holds still.
        m.page_by(-1);
        m.tick(16.0, 1.0);
        let f = rows(&m).1;
        assert!(f.scroll > 0.0 && f.scroll < 2.0, "still turning: {}", f.scroll);
        assert_eq!(f.clip, [0.0, 0.0, 240.0, 68.0]);
    }

    #[test]
    fn list_fade_scroll_clips_and_hides_history() {
        let mut m = with_history(4);
        m.layout(&list(Overflow::FadeScroll, 2));
        m.tick(1000.0, 0.0);
        let (r, f) = rows(&m);
        assert_eq!(f.scroll_max, 2.0);
        assert_eq!(f.clip, [0.0, 0.0, 240.0, 68.0]);
        assert_eq!(f.history, 0);
        assert_eq!(f.pager_rect, [0.0; 4], "scrolling has no indicator");
        for row in r[..f.rows as usize].iter().filter(|r| r.alpha > 0.0) {
            assert!(within(row.rect, f.clip), "row {:?} leaves the window", row.rect);
        }
    }

    #[test]
    fn history_sits_under_a_list_that_fits() {
        let mut m = with_history(2);
        m.layout(&list(Overflow::Count, 0));
        m.tick(1000.0, 0.0);
        let (r, f) = rows(&m);
        assert_eq!(f.clip, [0.0; 4], "nothing moves, nothing is cut");
        assert_eq!(f.history, 1);
        let h = r[..f.rows as usize].iter().find(|r| r.flags & ROW_HISTORY != 0).unwrap();
        assert_eq!(h.rect, [0.0, 80.0, 240.0, 32.0], "three gaps under the second row");
        assert_eq!(f.bounds, [0.0, 0.0, 240.0, 112.0]);
    }

    #[test]
    fn strip_pages_clip_along_the_line() {
        let mut m = many(7);
        m.layout(&AqLayout { overflow: Overflow::Pages as u32, max_visible: 3, ..AqLayout::default() });
        m.tick(16.0, 0.0);
        let (r, f) = rows(&m);
        assert_eq!(f.clip, [0.0, 0.0, 128.0, 40.0]);
        assert!(!meets(f.pager_rect, f.clip));
        for row in r[..f.rows as usize].iter().filter(|r| r.alpha > 0.0) {
            assert!(within(row.rect, f.clip));
        }
    }

    #[test]
    fn the_default_direction_is_shared() {
        assert_eq!(AqLayout::DEFAULT.direction, DEFAULT_DIRECTION as u32);
    }

    #[test]
    fn each_animation_style_enters_as_it_says() {
        for (style, alpha, dx) in [
            (AnimStyle::Fade, 0.875, 0.0),
            (AnimStyle::Slide, 1.0, 0.125 * 40.0),
            (AnimStyle::SlideFade, 0.875, 0.125 * 40.0),
            (AnimStyle::None, 1.0, 0.0),
        ] {
            let mut m = ActionQueueModel::new();
            m.layout(&AqLayout { anim_style: style as u32, enter_ms: 200.0, ..AqLayout::default() });
            m.ingest(&[s(1, 1, true)], 0);
            m.layout(&AqLayout { anim_style: style as u32, enter_ms: 200.0, ..AqLayout::default() });
            m.tick(100.0, 1.0);
            let r = rows(&m).0[0];
            assert!((r.alpha - alpha).abs() < 1e-5, "{style:?} alpha {}", r.alpha);
            assert!((r.rect[0] - dx).abs() < 1e-4, "{style:?} x {}", r.rect[0]);
        }
    }

    #[test]
    fn style_none_leaves_at_once_and_slide_leaves_backward() {
        let mut m = ActionQueueModel::new();
        m.layout(&AqLayout { anim_style: AnimStyle::None as u32, ..AqLayout::default() });
        m.ingest(&[s(1, 1, true)], 0);
        m.ingest(&[], 10);
        m.tick(1.0, 1.0);
        assert_eq!(rows(&m).1.rows, 0, "no exit to play");
        let mut m = ActionQueueModel::new();
        let p = AqLayout { anim_style: AnimStyle::Slide as u32, exit_ms: 200.0, ..AqLayout::default() };
        m.ingest(&[s(1, 1, true)], 0);
        m.layout(&p);
        m.tick(1000.0, 1.0);
        m.ingest(&[], 10);
        m.tick(100.0, 1.0);
        let r = rows(&m).0[0];
        assert!((r.rect[0] + 0.875 * 40.0).abs() < 1e-4, "slides back by cubic_out(0.5) of a cell: {}", r.rect[0]);
        assert!(r.glow > 0.0, "a completed row still flashes");
    }

    #[test]
    fn find_names_a_live_row() {
        let m = many(3);
        assert_eq!(m.find(2, 2), Some(id_at(&m, 1)));
        assert_eq!(m.find(7, 7), None);
    }

    /// Six queued actions laid with `mode` going `dir`, four shown two to a line (Strip, List),
    /// rows 30 deep, text 10: the frame.
    fn strip_case(mode: AqMode, dir: Direction, over: Overflow) -> ([AqRow; 96], AqFrame) {
        let mut m = many(6);
        m.layout(&AqLayout {
            mode: mode as u32,
            direction: dir as u32,
            overflow: over as u32,
            max_visible: 4,
            wrap: 2,
            history: 0,
            row_h: 30.0,
            text_px: 10.0,
            ..AqLayout::default()
        });
        m.tick(16.0, 0.0);
        rows(&m)
    }

    #[test]
    fn the_strip_sits_under_the_block_in_every_mode_and_direction() {
        // (mode, direction, strip, badge). Icons are 40 px with gap 4 (an 84 px block of two
        // lines); their strip is 24 deep (0.6 x 40), the badge 48. Rows are 30 deep and 240 wide,
        // two columns make 484; their strip is 18 deep (0.6 x 30), the badge 36.
        let cases: [(AqMode, Direction, [f32; 4], [f32; 4]); 8] = [
            (AqMode::Strip, Direction::Right, [0.0, 88.0, 84.0, 24.0], [0.0, 88.0, 48.0, 24.0]),
            (AqMode::Strip, Direction::Left, [-84.0, 88.0, 84.0, 24.0], [-48.0, 88.0, 48.0, 24.0]),
            (AqMode::Strip, Direction::Down, [0.0, 88.0, 84.0, 24.0], [0.0, 88.0, 48.0, 24.0]),
            (AqMode::Strip, Direction::Up, [0.0, -112.0, 84.0, 24.0], [0.0, -112.0, 48.0, 24.0]),
            (AqMode::List, Direction::Down, [0.0, 68.0, 484.0, 18.0], [0.0, 68.0, 36.0, 18.0]),
            (AqMode::List, Direction::Up, [0.0, -86.0, 484.0, 18.0], [0.0, -86.0, 36.0, 18.0]),
            (AqMode::Ticker, Direction::Down, [0.0, 34.0, 240.0, 18.0], [0.0, 34.0, 36.0, 18.0]),
            (AqMode::Ticker, Direction::Up, [0.0, -52.0, 240.0, 18.0], [0.0, -52.0, 36.0, 18.0]),
        ];
        for (mode, dir, strip, badge) in cases {
            let (r, f) = strip_case(mode, dir, Overflow::Count);
            let shown = if mode == AqMode::Ticker { 1 } else { 4 };
            assert_eq!((f.overflow, f.pager_rect), (6 - shown, [0.0; 4]), "{mode:?} {dir:?}");
            assert_eq!(f.more_rect, badge, "{mode:?} {dir:?} badge");
            let vis = r[..f.live as usize].iter().filter(|r| r.flags & ROW_VISIBLE != 0);
            assert!(vis.clone().count() == shown as usize, "{mode:?} {dir:?}: max 4 shows 4");
            assert!(vis.clone().all(|r| !meets(r.rect, strip)), "{mode:?} {dir:?}: the strip touches no row");
            let (_, f) = strip_case(mode, dir, Overflow::Pages);
            assert_eq!(f.pager_rect, strip, "{mode:?} {dir:?} pager");
        }
    }

    #[test]
    fn focus_puts_its_strip_under_the_big_icon() {
        let (r, f) = strip_case(AqMode::Focus, Direction::Right, Overflow::Count);
        assert_eq!(f.overflow, 2);
        let bottom = r[..4].iter().map(|r| r.rect[1] + r.rect[3]).fold(f32::MIN, f32::max);
        assert_eq!(bottom, 70.0, "the current action is 1.75 x 40");
        assert_eq!(f.more_rect, [0.0, 74.0, 48.0, 24.0]);
    }

    #[test]
    fn the_room_caps_what_is_shown_and_drops_history_first() {
        let fit = |live: usize, room: [f32; 4]| {
            let mut m = with_history(live);
            m.layout(&AqLayout { row_h: 30.0, gap: 4.0, room, ..list(Overflow::Count, 0) });
            let (r, f) = rows(&m);
            let live = r[..f.rows as usize].iter().filter(|r| r.flags & ROW_VISIBLE != 0 && r.flags & ROW_HISTORY == 0).count();
            let hist = r[..f.rows as usize].iter().filter(|r| r.flags & ROW_HISTORY != 0).count();
            (live, hist, f.overflow, r[0].rect)
        };
        // Two rows end at 64; the history starts 3 gaps on, at 76, and needs 30.
        assert_eq!(fit(2, [0.0; 4]), (2, 1, 0, [0.0, 0.0, 240.0, 30.0]), "no room set: everything");
        assert_eq!(fit(2, [0.0, 0.0, 0.0, 106.0]), (2, 1, 0, [0.0, 0.0, 240.0, 30.0]), "just room for the history");
        assert_eq!(fit(2, [0.0, 0.0, 0.0, 105.0]), (2, 0, 0, [0.0, 0.0, 240.0, 30.0]), "the history goes first");
        // 60 px holds one row and its 18 px strip: the second row is counted.
        assert_eq!(fit(2, [0.0, 0.0, 0.0, 60.0]), (1, 0, 1, [0.0, 0.0, 240.0, 30.0]), "then live rows, the anchor unmoved");
        // Growing up, the same room above the anchor.
        let mut m = with_history(2);
        m.layout(&AqLayout { direction: Direction::Up as u32, row_h: 30.0, gap: 4.0, room: [0.0, -105.0, 0.0, 0.0], ..list(Overflow::Count, 0) });
        let (r, f) = rows(&m);
        assert_eq!(r[..f.rows as usize].iter().filter(|r| r.flags & ROW_HISTORY != 0).count(), 0);
        assert_eq!(r[0].rect, [0.0, -30.0, 240.0, 30.0]);
    }

    #[test]
    fn the_room_caps_a_strip_and_focus() {
        // 130 px to the right holds three 40 px icons with 4 px gaps.
        let mut m = many(6);
        m.layout(&AqLayout { room: [0.0, 0.0, 130.0, 0.0], ..AqLayout::default() });
        let f = rows(&m).1;
        assert_eq!((f.overflow, f.more_rect), (3, [0.0, 44.0, 48.0, 24.0]));
        // Focus: the 70 px current action, then 28 px ones 4 apart: 130 px holds one of those
        // (102), 134 would hold two.
        let mut m = many(6);
        m.layout(&AqLayout { mode: AqMode::Focus as u32, room: [0.0, 0.0, 130.0, 0.0], ..AqLayout::default() });
        assert_eq!(rows(&m).1.overflow, 4);
        m.layout(&AqLayout { mode: AqMode::Focus as u32, room: [0.0, 0.0, 134.0, 0.0], ..AqLayout::default() });
        assert_eq!(rows(&m).1.overflow, 3);
        // Max wins when it is lower than the room.
        let mut m = many(6);
        m.layout(&AqLayout { max_visible: 2, room: [0.0, 0.0, 130.0, 0.0], ..AqLayout::default() });
        assert_eq!(rows(&m).1.overflow, 4);
    }

}
