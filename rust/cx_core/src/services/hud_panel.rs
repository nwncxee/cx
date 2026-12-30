//! Shared pieces of the CX action queue and effect panels: learned duration statistics, the
//! text-span convention the FFI snapshots use, fill directions, and the easing curves both
//! panels animate with (`action_queue.rs`, `effects.rs`).

use crate::anim::pose_math::smooth_cd;
use crate::math::scalar::{clamp_f32, exp_f32, max_f32, min_f32};

/// Text span into a snapshot's UTF-8 string buffer: `len == 0` means no text.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TextSpan {
    pub off: u32,
    pub len: u32,
}

/// Running statistics of observed durations in milliseconds. Holds only what was seen:
/// `count == 0` means nothing was observed and every other field is 0.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct DurationStats {
    pub count: u32,
    pub last_ms: u32,
    pub min_ms: u32,
    pub max_ms: u32,
    pub total_ms: u64,
}

impl DurationStats {
    pub const EMPTY: Self = Self { count: 0, last_ms: 0, min_ms: 0, max_ms: 0, total_ms: 0 };

    /// Record one observation.
    pub fn add(&mut self, ms: u32) {
        if self.count == 0 {
            self.min_ms = ms;
            self.max_ms = ms;
        } else {
            self.min_ms = self.min_ms.min(ms);
            self.max_ms = self.max_ms.max(ms);
        }
        self.count = self.count.saturating_add(1);
        self.last_ms = ms;
        self.total_ms = self.total_ms.saturating_add(ms as u64);
    }

    /// Mean of the observations, or 0 when there are none.
    pub fn mean_ms(&self) -> u32 {
        if self.count == 0 {
            0
        } else {
            (self.total_ms / self.count as u64).min(u32::MAX as u64) as u32
        }
    }
}

/// Fill direction of a panel: where the next item goes from the anchor (stable FFI ints).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum Direction {
    #[default]
    Right = 0,
    Left = 1,
    Down = 2,
    Up = 3,
}

impl Direction {
    /// Map a knob or FFI int; anything unknown is `Right`.
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Left,
            2 => Self::Down,
            3 => Self::Up,
            _ => Self::Right,
        }
    }

    /// True for `Right` and `Left`.
    pub const fn horizontal(self) -> bool {
        matches!(self, Self::Right | Self::Left)
    }

    /// True when the panel grows toward negative coordinates from its anchor.
    pub const fn negative(self) -> bool {
        matches!(self, Self::Left | Self::Up)
    }
}

/// Lay a span of length `len` at distance `at` from the anchor along a direction: the start
/// coordinate on that axis. A negative direction places the span so it ends `at` before the anchor.
pub fn along(dir_negative: bool, at: f32, len: f32) -> f32 {
    if dir_negative { -at - len } else { at }
}

/// Ease-out-back on `t` in 0..=1: overshoots a little past 1 before settling, the "pop".
pub fn back_out(t: f32) -> f32 {
    const C1: f32 = 1.70158;
    const C3: f32 = C1 + 1.0;
    let u = clamp_f32(t, 0.0, 1.0) - 1.0;
    1.0 + C3 * u * u * u + C1 * u * u
}

/// Cubic ease-out on `t` in 0..=1.
pub fn cubic_out(t: f32) -> f32 {
    let u = 1.0 - clamp_f32(t, 0.0, 1.0);
    1.0 - u * u * u
}

/// Move `x` toward `target` with time constant `tau_ms` over `dt_ms` (frame-rate independent).
pub fn approach(x: f32, target: f32, dt_ms: f32, tau_ms: f32) -> f32 {
    if !(tau_ms > 0.0) {
        return target;
    }
    if !(dt_ms > 0.0) {
        return x;
    }
    x + (target - x) * (1.0 - exp_f32(-dt_ms / tau_ms))
}

/// Advance an animation clock running from 0 to 1 over `dur_ms`, slowed by `motion`
/// (1 = authored speed, 0 = snap to the end).
pub fn advance(t: f32, dt_ms: f32, dur_ms: f32, motion: f32) -> f32 {
    if !(motion > 0.0) || !(dur_ms > 0.0) {
        return 1.0;
    }
    clamp_f32(t + dt_ms / (dur_ms * motion), 0.0, 1.0)
}

/// True when the point lies inside `[x, y, w, h]`.
pub fn rect_contains(r: [f32; 4], px: f32, py: f32) -> bool {
    px >= r[0] && py >= r[1] && px < r[0] + r[2] && py < r[1] + r[3]
}

/// Longest text [`plausible_action_name`] accepts, in bytes.
pub const ACTION_NAME_MAX: usize = 40;

/// Whether a TLK string reads as an action's name and not as a sentence.
///
/// The engine never reads `actions.2da`'s `STRING_REF` column, so nothing keeps it right: stock row 0
/// (`MoveToPoint`) names strref 6398, a battle cry. A name is short and carries no `!` or `?` and no closing
/// full stop; anything else is refused and the caller falls back to the row's `LABEL`.
pub fn plausible_action_name(text: &[u8]) -> bool {
    !text.is_empty()
        && text.len() <= ACTION_NAME_MAX
        && !text.iter().any(|&b| b == b'!' || b == b'?')
        && text.last() != Some(&b'.')
}

/// Icon cell edge both panels default to, in px at UI scale 1 (the knobs' default too).
pub const DEFAULT_ICON_PX: f32 = 40.0;
/// The way both panels grow until you pick one (the `direction` knobs' default too): queued actions
/// and further effects run right from the first, and wrapped lines start back at the anchor's side.
pub const DEFAULT_DIRECTION: Direction = Direction::Right;
/// Smallest and largest icon edge the size knobs offer.
pub const ICON_PX_MIN: i32 = 16;
pub const ICON_PX_MAX: i32 = 128;

/// How rows enter and leave: the user's pick from the panels' animation style row.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum AnimStyle {
    /// Rows appear and vanish at once.
    None = 0,
    Fade = 1,
    /// Rows slide in from further along the panel and out toward its start.
    Slide = 2,
    /// Rows grow in with a small overshoot and shrink out (the panels' first look).
    Pop = 3,
    SlideFade = 4,
}

impl AnimStyle {
    /// Unknown values read as `Pop`, the default.
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::None,
            1 => Self::Fade,
            2 => Self::Slide,
            4 => Self::SlideFade,
            _ => Self::Pop,
        }
    }
}

/// A row's animated look on top of its laid-out rect.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Look {
    pub alpha: f32,
    /// Displacement as a fraction of the row's extent along the panel's growth (positive = further along).
    pub offset: f32,
    pub scale: f32,
}

impl Look {
    pub const REST: Self = Self { alpha: 1.0, offset: 0.0, scale: 1.0 };
}

/// How a row looks `t` (0..=1) into its entrance.
pub fn enter_look(style: AnimStyle, t: f32) -> Look {
    let t = clamp_f32(t, 0.0, 1.0);
    let k = cubic_out(t);
    match style {
        AnimStyle::None => Look::REST,
        AnimStyle::Fade => Look { alpha: k, offset: 0.0, scale: 1.0 },
        AnimStyle::Slide => Look { alpha: 1.0, offset: 1.0 - k, scale: 1.0 },
        AnimStyle::Pop => Look { alpha: min_f32(1.0, t * 2.0), offset: 0.0, scale: 0.6 + 0.4 * back_out(t) },
        AnimStyle::SlideFade => Look { alpha: k, offset: 1.0 - k, scale: 1.0 },
    }
}

/// How a row looks `t` (0..=1) into its exit. A plain slide keeps its alpha until the last third.
pub fn exit_look(style: AnimStyle, t: f32) -> Look {
    let t = clamp_f32(t, 0.0, 1.0);
    let k = cubic_out(t);
    match style {
        AnimStyle::None => Look { alpha: if t >= 1.0 { 0.0 } else { 1.0 }, offset: 0.0, scale: 1.0 },
        AnimStyle::Fade => Look { alpha: 1.0 - k, offset: 0.0, scale: 1.0 },
        AnimStyle::Slide => Look { alpha: min_f32(1.0, (1.0 - t) * 3.0), offset: -k, scale: 1.0 },
        AnimStyle::Pop => Look { alpha: 1.0 - k, offset: 0.0, scale: 1.0 - 0.2 * k },
        AnimStyle::SlideFade => Look { alpha: 1.0 - k, offset: -k, scale: 1.0 },
    }
}

/// An enter or exit length under `style`: `None` has none.
pub fn style_ms(style: AnimStyle, ms: f32) -> f32 {
    if style == AnimStyle::None { 0.0 } else { max_f32(ms, 0.0) }
}

/// Smooth time (seconds) of the critically damped slide for a slide duration in ms.
pub fn slide_smooth_s(slide_ms: f32) -> f32 {
    max_f32(slide_ms, 0.0) * 0.0004
}

/// What a panel does with rows past its line or count limits.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Overflow {
    /// Lay every row out, wrapping into new lines; the panel grows.
    Grow = 0,
    /// A fixed window over the rows: the wheel scrolls it, rows at an edge with more beyond fade.
    FadeScroll = 1,
    /// A fixed window turned a page at a time (wheel, arrows), with a page indicator.
    Pages = 2,
    /// Lay out the first rows and count the rest on a "+N" badge.
    Count = 3,
}

impl Overflow {
    /// Unknown values read as `Count`.
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Grow,
            1 => Self::FadeScroll,
            2 => Self::Pages,
            _ => Self::Count,
        }
    }
}

/// Hit-test result for the page indicator's back half.
pub const HIT_PAGE_PREV: u32 = 0xFFFF_FFFE;
/// Hit-test result for the page indicator's forward half.
pub const HIT_PAGE_NEXT: u32 = 0xFFFF_FFFD;
/// Alpha of the row at a window edge with more rows beyond it (`Overflow::FadeScroll`).
pub const EDGE_ALPHA: f32 = 0.3;

/// What a panel lays out of `n` rows. A unit is what the window scrolls by: one row on a
/// single line (`wrap == 0`), else one line.
///
/// Rows are laid in chunks of `chunk` (the most the window shows at once): a chunk fills
/// `wrap`-row lines and its last line may be short, and the next chunk starts a new line. So
/// any `units_vis` lines in a row hold at most `chunk` rows, and a page is one chunk.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Flow {
    pub mode: u32,
    /// Rows a line holds, 0 = one line: the wrap setting, cut to what the room and the cap allow.
    pub wrap: u32,
    /// Rows the window holds at most (the effective cap); every row when nothing caps.
    pub chunk: u32,
    /// Rows laid out (the rest count on the badge).
    pub laid: u32,
    /// Rows the "+N" badge counts.
    pub hidden: u32,
    pub units_total: u32,
    /// Units the window shows; equal to `units_total` when nothing scrolls.
    pub units_vis: u32,
}

/// Units (lines, or rows on one line) holding `items` rows at `wrap` per line in chunks of `chunk`.
pub const fn units_in(items: u32, wrap: u32, chunk: u32) -> u32 {
    if wrap == 0 {
        items
    } else if chunk == 0 {
        items.div_ceil(wrap)
    } else {
        (items / chunk) * chunk.div_ceil(wrap) + (items % chunk).div_ceil(wrap)
    }
}

impl Flow {
    /// The line row `k` sits on and its place along that line.
    pub const fn slot(&self, k: u32) -> (u32, u32) {
        if self.wrap == 0 {
            return (0, k);
        }
        let (c, r) = if self.chunk == 0 { (0, k) } else { (k / self.chunk, k % self.chunk) };
        let per_chunk = if self.chunk == 0 { 0 } else { self.chunk.div_ceil(self.wrap) };
        (c * per_chunk + r / self.wrap, r % self.wrap)
    }

    /// The unit row `k` sits in: its line, or the row itself on one line.
    pub const fn unit(&self, k: u32) -> u32 {
        if self.wrap == 0 { k } else { self.slot(k).0 }
    }
}

/// How many rows the room around a panel holds: rows a line holds and lines (each at least 1,
/// `u32::MAX` when nothing limits it).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Fit {
    pub per_line: u32,
    pub lines: u32,
}

impl Fit {
    /// No limit: the screen is unknown, or the panel has room for anything.
    pub const ANY: Self = Self { per_line: u32::MAX, lines: u32::MAX };
}

/// How far a panel may reach from its anchor toward one side: `room` is the space it may fill,
/// (min x, min y, max x, max y) relative to the anchor. An axis whose max is not past its min has
/// no limit (infinity); a side the anchor is already past has none (0).
pub fn reach(room: [f32; 4], axis_y: bool, neg: bool) -> f32 {
    let (lo, hi) = if axis_y { (room[1], room[3]) } else { (room[0], room[2]) };
    if !(hi > lo) {
        return f32::INFINITY;
    }
    max_f32(if neg { -lo } else { hi }, 0.0)
}

/// Items `item` px long, `gap` apart, that fit in `reach`: at least 1, `u32::MAX` when unlimited.
pub fn fit_count(reach: f32, item: f32, gap: f32) -> u32 {
    if !reach.is_finite() {
        return u32::MAX;
    }
    let n = (reach + gap) / max_f32(item + gap, 1e-3) + 1e-3;
    if n >= u32::MAX as f32 { u32::MAX } else { (n as u32).max(1) }
}

/// Plan `n` rows under `wrap` per line (0 = one line) and `mode`, in a room that holds `fit` rows,
/// or `fit_strip` once a strip (the page indicator or the "+N" badge) must fit too.
///
/// The cap is the fewer of `max_visible` (0 = none) and what fits, never under one row: Fade +
/// scroll and Pages show that many at once, Count lays that many and counts the rest. Grow does not
/// take `max_visible` (it shows every row) but does take the room: once that is full it counts
/// the rest like Count. A line holds `wrap` rows, or fewer when the room or the cap allow fewer;
/// a cap under `wrap` gives one short line. A scrolling window that already fits behaves as `Grow`.
pub fn plan_fit(n: u32, wrap: u32, max_visible: u32, mode: Overflow, fit: Fit, fit_strip: Fit) -> Flow {
    let user = if max_visible == 0 || mode == Overflow::Grow { u32::MAX } else { max_visible };
    let room = |f: Fit| -> (u32, u32) {
        if wrap == 0 {
            (0, f.per_line)
        } else {
            let per = wrap.min(f.per_line);
            (per, per.saturating_mul(f.lines))
        }
    };
    let (mut per, items) = room(fit);
    let mut cap = user.min(items).max(1);
    if mode != Overflow::FadeScroll && n > cap {
        let (p, items) = room(fit_strip);
        per = p;
        cap = user.min(items).max(1);
    }
    if per > 0 {
        per = per.min(cap);
    }
    let base = Flow { mode: mode as u32, wrap: per, chunk: cap, laid: n, hidden: 0, units_total: 0, units_vis: 0 };
    match mode {
        Overflow::Grow | Overflow::Count => {
            let laid = n.min(cap);
            let u = units_in(laid, per, cap);
            Flow { laid, hidden: n - laid, units_total: u, units_vis: u, ..base }
        }
        Overflow::FadeScroll | Overflow::Pages => {
            let total = units_in(n, per, cap);
            let vis = units_in(cap, per, cap);
            Flow { units_total: total, units_vis: total.min(vis), ..base }
        }
    }
}

/// [`plan_fit`] with room for anything.
pub fn plan_flow(n: u32, wrap: u32, max_visible: u32, mode: Overflow) -> Flow {
    plan_fit(n, wrap, max_visible, mode, Fit::ANY, Fit::ANY)
}

/// Pages a window of `vis` units over `total` turns through (at least 1).
pub const fn page_count(total: u32, vis: u32) -> u32 {
    if vis == 0 || total <= vis { 1 } else { total.div_ceil(vis) }
}

/// Furthest scroll (in units) a window of `vis` over `total` reaches.
pub fn scroll_max(total: u32, vis: u32) -> f32 {
    total.saturating_sub(vis) as f32
}

/// Alpha of a unit at `pos` (its index less the scroll) in a window of `vis` units. A unit is
/// gone half a unit past either end; with `fade_before` / `fade_after` (more rows beyond that
/// end) the unit at the end fades to `EDGE_ALPHA`. Windows under three units do not edge-fade.
pub fn edge_alpha(pos: f32, vis: u32, fade_before: bool, fade_after: bool) -> f32 {
    let v = vis as f32;
    let tail = v - 1.0 - pos;
    let mut a = clamp_f32(1.0 + 2.0 * pos, 0.0, 1.0) * clamp_f32(1.0 + 2.0 * tail, 0.0, 1.0);
    if vis >= 3 {
        if fade_before {
            a *= EDGE_ALPHA + (1.0 - EDGE_ALPHA) * clamp_f32(pos, 0.0, 1.0);
        }
        if fade_after {
            a *= EDGE_ALPHA + (1.0 - EDGE_ALPHA) * clamp_f32(tail, 0.0, 1.0);
        }
    }
    a
}

/// A panel's scroll window: the plan, the eased scroll (in units) and the page.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Viewport {
    pub flow: Flow,
    pub scroll: f32,
    pub vel: f32,
    pub target: f32,
    pub page: u32,
}

impl Viewport {
    pub const NEW: Self = Self {
        flow: Flow { mode: 0, wrap: 0, chunk: 0, laid: 0, hidden: 0, units_total: 0, units_vis: 0 },
        scroll: 0.0,
        vel: 0.0,
        target: 0.0,
        page: 0,
    };

    fn mode(&self) -> Overflow {
        Overflow::from_u32(self.flow.mode)
    }

    /// True when the window holds fewer units than there are (FadeScroll or Pages).
    pub fn scrollable(&self) -> bool {
        matches!(self.mode(), Overflow::FadeScroll | Overflow::Pages) && self.flow.units_total > self.flow.units_vis
    }

    pub fn pages(&self) -> u32 {
        if self.mode() == Overflow::Pages { page_count(self.flow.units_total, self.flow.units_vis) } else { 1 }
    }

    /// Take a new plan; keeps the target and page inside it.
    pub fn set_flow(&mut self, flow: Flow) {
        self.flow = flow;
        self.clamp_target();
    }

    fn clamp_target(&mut self) {
        if !self.scrollable() {
            self.page = 0;
            self.target = 0.0;
            return;
        }
        if self.mode() == Overflow::Pages {
            self.page = self.page.min(self.pages() - 1);
            self.target = (self.page * self.flow.units_vis) as f32;
        } else {
            self.target = clamp_f32(self.target, 0.0, scroll_max(self.flow.units_total, self.flow.units_vis));
        }
    }

    /// Wheel `notches` (positive = toward later rows): a unit a notch, or a page a notch.
    /// False when the window does not scroll (the wheel is not taken).
    pub fn wheel(&mut self, notches: f32) -> bool {
        if !self.scrollable() {
            return false;
        }
        if self.mode() == Overflow::Pages {
            if notches != 0.0 {
                self.page_by(if notches > 0.0 { 1 } else { -1 });
            }
        } else {
            self.target += notches;
            self.clamp_target();
        }
        true
    }

    /// Turn `delta` pages, clamped; false when nothing pages.
    pub fn page_by(&mut self, delta: i32) -> bool {
        if !self.scrollable() || self.mode() != Overflow::Pages {
            return false;
        }
        let last = self.pages() as i64 - 1;
        self.page = (self.page as i64 + delta as i64).clamp(0, last) as u32;
        self.clamp_target();
        true
    }

    /// Ease the scroll toward its target over the slide duration; `motion` 0 snaps.
    pub fn tick(&mut self, dt_ms: f32, slide_ms: f32, motion: f32) {
        let time = slide_smooth_s(slide_ms) * motion;
        if !(time > 0.0) {
            self.scroll = self.target;
            self.vel = 0.0;
            return;
        }
        let (x, v) = smooth_cd(self.scroll, self.vel, self.target, max_f32(dt_ms, 0.0) / 1000.0, time);
        self.scroll = x;
        self.vel = v;
        if (self.scroll - self.target).abs() < 1e-3 && self.vel.abs() < 1e-3 {
            self.scroll = self.target;
            self.vel = 0.0;
        }
    }

    /// Alpha the window gives `unit` at the current scroll (1 when nothing scrolls).
    pub fn unit_alpha(&self, unit: u32) -> f32 {
        if !self.scrollable() {
            return 1.0;
        }
        let fades = self.mode() == Overflow::FadeScroll;
        let max = scroll_max(self.flow.units_total, self.flow.units_vis);
        edge_alpha(unit as f32 - self.scroll, self.flow.units_vis, fades && self.scroll > 0.01, fades && self.scroll < max - 0.01)
    }

    /// True when `unit` is in view enough to take a click.
    pub fn takes_hit(&self, unit: u32) -> bool {
        if !self.scrollable() {
            return true;
        }
        let pos = unit as f32 - self.scroll;
        pos > -0.5 && pos < self.flow.units_vis as f32 - 0.5
    }
}

/// Where each unit starts along the scroll axis (a distance from the anchor, growing away from
/// it), so a fractional scroll can slide rows of uneven size. `N` is the row capacity plus one.
#[derive(Copy, Clone, Debug)]
pub struct UnitTrack<const N: usize> {
    at: [f32; N],
    len: usize,
    /// Scrolls along y (else x).
    pub axis_y: bool,
    /// Units grow toward negative coordinates.
    pub neg: bool,
}

impl<const N: usize> UnitTrack<N> {
    pub const NEW: Self = Self { at: [0.0; N], len: 0, axis_y: false, neg: false };

    pub fn reset(&mut self, axis_y: bool, neg: bool) {
        self.len = 0;
        self.axis_y = axis_y;
        self.neg = neg;
    }

    /// Record unit `u` starting at `at` (the first row of a unit records it; later rows are ignored).
    pub fn start(&mut self, u: usize, at: f32) {
        if u < N && u == self.len {
            self.at[u] = at;
            self.len = u + 1;
        }
    }

    /// Close the track with the distance past the last unit.
    pub fn end(&mut self, at: f32) {
        if self.len < N {
            self.at[self.len] = at;
        }
    }

    /// Distance of fractional unit `s` from unit 0.
    pub fn distance(&self, s: f32) -> f32 {
        if self.len == 0 || !(s > 0.0) {
            return 0.0;
        }
        let last = self.len.min(N - 1);
        let i = (s as usize).min(last);
        let base = self.at[i];
        let next = if i + 1 <= last { self.at[i + 1] } else { base };
        let frac = s - i as f32;
        base + (next - base) * frac - self.at[0]
    }

    /// The (dx, dy) that scrolling by `s` units moves every row.
    pub fn shift(&self, s: f32) -> [f32; 2] {
        let d = self.distance(s);
        let v = if self.neg { d } else { -d };
        if self.axis_y { [0.0, v] } else { [v, 0.0] }
    }
}

/// The page indicator's size (width, height) for rows `item` px deep and `text_px` text: room
/// for "‹ 2/3 ›".
pub fn pager_size(item: f32, text_px: f32) -> (f32, f32) {
    let text = max_f32(text_px, 6.0);
    let pt = max_f32(item * 0.6, text * 1.4);
    (max_f32(pt * 3.0, text * 4.5), pt)
}

/// Height of the strip that holds the page indicator or the "+N" badge.
pub fn strip_h(item: f32, text_px: f32) -> f32 {
    pager_size(item, text_px).1
}

/// The strip under the content block `window` (min x, min y, max x, max y) that holds the page
/// indicator or the "+N" badge (never both: only Pages pages, and it counts nothing), `gap` away:
/// over it instead when the content grows up (`up`). It spans the block's whole width, or what the
/// indicator needs when the block is narrower, widening away from the anchor's side (toward -x
/// when the content grows left, `left`). Zero when nothing is laid out.
pub fn strip_place(window: [f32; 4], up: bool, left: bool, item: f32, text_px: f32, gap: f32) -> [f32; 4] {
    if !(window[2] > window[0]) {
        return [0.0; 4];
    }
    let (pw, pt) = pager_size(item, text_px);
    let w = max_f32(window[2] - window[0], pw);
    let x = if left { window[2] - w } else { window[0] };
    let y = if up { window[1] - gap - pt } else { window[3] + gap };
    [x, y, w, pt]
}

/// Where the "+N" badge goes in `strip`: its start on the anchor's side, wide enough for "+99".
pub fn badge_place(strip: [f32; 4], text_px: f32, left: bool) -> [f32; 4] {
    if !(strip[2] > 0.0) {
        return [0.0; 4];
    }
    let w = min_f32(strip[2], max_f32(strip[3] * 2.0, max_f32(text_px, 6.0) * 3.0));
    let x = if left { strip[0] + strip[2] - w } else { strip[0] };
    [x, strip[1], w, strip[3]]
}

/// The clip rect (x, y, w, h) a panel that scrolls or pages draws its rows inside: the window
/// (min x, min y, max x, max y) the first units in view fill, so a row sliding in or out is cut at
/// its edge instead of drawing over the page indicator or the screen past it. Zero (no clip) when
/// the panel neither scrolls nor pages, or has nothing laid out.
pub fn window_clip(window: [f32; 4], scrolls: bool) -> [f32; 4] {
    let (w, h) = (window[2] - window[0], window[3] - window[1]);
    if scrolls && w > 0.0 && h > 0.0 { [window[0], window[1], w, h] } else { [0.0; 4] }
}

/// Where a panel nobody has placed puts its anchor (screen px): centred across a `vw` x `vh`
/// viewport on its rows `rows` (min x, min y, max x, max y, relative to the anchor), or on
/// `span_x` when a horizontal strip should hold still as it fills (it reaches `span_x` from the
/// anchor the way `dir` runs); `gap` above the middle when `above` (the action queue), `gap`
/// below it otherwise (the effects). Around the rows go `pad` on every side, `head` on top and
/// `foot` under them. When that box would cover `avoid` (x, y, w, h: the chat window's first
/// place), it moves sideways just clear of it, `gap` away, to whichever side moves it less and
/// still fits; it never crosses the middle, so the two panels keep their bands.
#[allow(clippy::too_many_arguments)]
pub fn home_anchor(
    vw: f32, vh: f32, rows: [f32; 4], span_x: f32, dir: Direction, pad: f32, head: f32, foot: f32, gap: f32, above: bool,
    avoid: [f32; 4],
) -> [f32; 2] {
    let (mut x0, mut x1) = (rows[0], rows[2]);
    if span_x > 0.0 {
        if dir == Direction::Left {
            x0 = min_f32(rows[0], -span_x);
        } else {
            x1 = max_f32(rows[2], span_x);
        }
    }
    let mut ax = vw * 0.5 - (x0 + x1) * 0.5;
    let ay = if above { vh * 0.5 - gap - pad - foot - rows[3] } else { vh * 0.5 + gap + head + pad - rows[1] };
    let (bx0, bx1) = (ax + x0 - pad, ax + x1 + pad);
    let (by0, by1) = (ay + rows[1] - pad - head, ay + rows[3] + pad + foot);
    let (cx0, cy0, cx1, cy1) = (avoid[0], avoid[1], avoid[0] + avoid[2], avoid[1] + avoid[3]);
    let covers = avoid[2] > 0.0 && avoid[3] > 0.0 && bx0 < cx1 && cx0 < bx1 && by0 < cy1 && cy0 < by1;
    if covers {
        let right = cx1 + gap - bx0;
        let left = bx1 - (cx0 - gap);
        let fits_right = bx1 + right <= vw;
        let fits_left = bx0 - left >= 0.0;
        if fits_right && (!fits_left || right <= left) {
            ax += right;
        } else if fits_left {
            ax -= left;
        }
    }
    [ax, ay]
}

/// The room a panel's rows may fill (its layout's `room`: min x, min y, max x, max y relative to
/// its anchor) on a `vw` x `vh` screen. Around the rows go `frame`: `pad` on every side, `head`
/// on top and `foot` under them. The panel stays on the screen and off every rect in `bars` (x, y,
/// w, h: the quickbar, or each of its loose rows; none when it is hidden, and a zero-size one is
/// none) that lies past the anchor, above or below it, across `span` (the panel's last x extent;
/// empty takes the whole width). The nearest such bar on each side is the limit.
///
/// A placed panel (`home` false) measures from `anchor`, which the room never moves. One at home
/// keeps a band `gap` above the middle (`above`, the action queue) or below it, and its anchor
/// follows its rows to keep that band, so either way along each axis it may fill the band's height
/// and the screen's width. Zero (no limit) without a screen.
#[allow(clippy::too_many_arguments)]
pub fn panel_room(
    vw: f32, vh: f32, home: bool, anchor: [f32; 2], frame: [f32; 3], gap: f32, above: bool, bars: &[[f32; 4]], span: [f32; 2],
) -> [f32; 4] {
    if !(vw > 0.0 && vh > 0.0) {
        return [0.0; 4];
    }
    let [pad, head, foot] = frame;
    let mid = vh * 0.5;
    let from = if !home {
        anchor[1]
    } else if above {
        mid - gap
    } else {
        mid + gap
    };
    let (mut top, mut bottom) = (0.0, vh);
    for bar in bars {
        let across = !(span[1] > span[0]) || (bar[0] < span[1] && span[0] < bar[0] + bar[2]);
        if bar[2] > 0.0 && bar[3] > 0.0 && across {
            if bar[1] >= from {
                bottom = min_f32(bottom, bar[1]);
            } else if bar[1] + bar[3] <= from {
                top = max_f32(top, bar[1] + bar[3]);
            }
        }
    }
    if home {
        let band = if above { mid - gap - top } else { bottom - mid - gap };
        let hx = max_f32(vw - 2.0 * pad, 1.0);
        let hy = max_f32(band - 2.0 * pad - head - foot, 1.0);
        return [-hx, -hy, hx, hy];
    }
    let x0 = min_f32(pad - anchor[0], 0.0);
    let y0 = min_f32(top + pad + head - anchor[1], 0.0);
    let mut x1 = max_f32(vw - pad - anchor[0], 0.0);
    let mut y1 = max_f32(bottom - pad - foot - anchor[1], 0.0);
    // An axis with no room at all is the smallest room, not none.
    if !(x1 > x0) {
        x1 = x0 + 1e-3;
    }
    if !(y1 > y0) {
        y1 = y0 + 1e-3;
    }
    [x0, y0, x1, y1]
}

/// Where a panel's rows and their backdrop (the body) go along the screen's height, and which side its header (the
/// drag strip, with the preview tag) is on: the body's top, and true when the header hangs below it.
///
/// The header sits above the body while there is room. A body that comes as near the top of the screen as `reach`,
/// too near for a header above it, goes flush with the edge and carries its header underneath, so the header never
/// holds the panel off the top. A panel too tall for either keeps the header above and gives way to it. `held` is the
/// side the header is on while the pointer drags it, which stays; off the screen it is out of the way.
pub fn place_head(body_y: f32, body_h: f32, head: f32, reach: f32, vh: f32, held: Option<bool>) -> (f32, bool) {
    let last = max_f32(vh - body_h, 0.0);
    let y = max_f32(min_f32(body_y, last), 0.0);
    // The half pixel takes in a place that was saved with the header against the edge.
    let y = if y <= reach + 0.5 { 0.0 } else { y };
    if let Some(below) = held {
        return (y, below);
    }
    if head <= 0.0 || y >= head {
        return (y, false);
    }
    if y + body_h + head <= vh { (y, true) } else { (min_f32(head, last), false) }
}

/// The page indicator's halves: `HIT_PAGE_PREV` in the first, `HIT_PAGE_NEXT` in the second.
pub fn pager_hit(r: [f32; 4], x: f32, y: f32) -> u32 {
    if r[2] <= 0.0 || !rect_contains(r, x, y) {
        return 0;
    }
    if x < r[0] + r[2] * 0.5 { HIT_PAGE_PREV } else { HIT_PAGE_NEXT }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_header_never_holds_a_panel_off_the_top() {
        use super::place_head;
        // Room above: the header is there and the body stays put.
        assert_eq!(place_head(300.0, 40.0, 6.0, 6.0, 720.0, None), (300.0, false));
        // Where the header used to stop against the edge, and anywhere nearer: flush, the header underneath.
        for y in [-20.0, 0.0, 3.0, 6.0] {
            assert_eq!(place_head(y, 40.0, 6.0, 6.0, 720.0, None), (0.0, true));
        }
        assert_eq!(place_head(6.6, 40.0, 6.0, 6.0, 720.0, None), (6.6, false));
        // Locked, with no header: the same place, so locking a panel does not move it.
        assert_eq!(place_head(6.0, 40.0, 0.0, 6.0, 720.0, None), (0.0, false));
        // The bottom edge, and a panel with no room for a header under it.
        assert_eq!(place_head(900.0, 40.0, 6.0, 6.0, 720.0, None), (680.0, false));
        assert_eq!(place_head(0.0, 714.0, 6.0, 6.0, 720.0, None), (0.0, true));
        assert_eq!(place_head(0.0, 716.0, 6.0, 6.0, 720.0, None), (4.0, false));
        assert_eq!(place_head(0.0, 800.0, 6.0, 6.0, 720.0, None), (0.0, false));
        // Dragged: the side holds until the release, whichever edge the body reaches.
        assert_eq!(place_head(2.0, 40.0, 6.0, 6.0, 720.0, Some(false)), (0.0, false));
        assert_eq!(place_head(900.0, 40.0, 6.0, 6.0, 720.0, Some(true)), (680.0, true));
    }

    #[test]
    fn a_sentence_is_not_an_action_name() {
        // Stock dialog.tlk: 6398 is what actions.2da row 0 names, 6400 and 1072 are rows 1 and 7.
        assert!(!super::plausible_action_name(b"You will rue the day you invited my attack!"));
        assert!(super::plausible_action_name(b"Pick Up"));
        assert!(super::plausible_action_name(b"Talk To"));
        assert!(!super::plausible_action_name(b""));
        assert!(!super::plausible_action_name(b"Done."));
        assert!(!super::plausible_action_name(&[b'a'; 41]));
    }

    use super::*;

    #[test]
    fn stats_hold_only_observations() {
        let mut s = DurationStats::EMPTY;
        assert_eq!(s.mean_ms(), 0);
        s.add(300);
        s.add(100);
        s.add(200);
        assert_eq!((s.count, s.last_ms, s.min_ms, s.max_ms, s.mean_ms()), (3, 200, 100, 300, 200));
    }

    #[test]
    fn direction_maps_unknown_to_right() {
        assert_eq!(Direction::from_u32(3), Direction::Up);
        assert_eq!(Direction::from_u32(99), Direction::Right);
        assert!(Direction::Left.negative() && Direction::Left.horizontal());
        assert!(!Direction::Down.negative() && !Direction::Down.horizontal());
    }

    #[test]
    fn along_mirrors_negative_directions() {
        assert_eq!(along(false, 10.0, 4.0), 10.0);
        assert_eq!(along(true, 10.0, 4.0), -14.0);
    }

    #[test]
    fn curves_start_and_end_where_they_should() {
        assert!((back_out(0.0)).abs() < 1e-5);
        assert!((back_out(1.0) - 1.0).abs() < 1e-5);
        assert!(back_out(0.7) > 1.0, "the pop overshoots");
        assert!((cubic_out(1.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn advance_snaps_without_motion_and_clamps() {
        assert_eq!(advance(0.0, 16.0, 200.0, 0.0), 1.0);
        assert!((advance(0.0, 100.0, 200.0, 1.0) - 0.5).abs() < 1e-6);
        assert!((advance(0.0, 100.0, 200.0, 2.0) - 0.25).abs() < 1e-6);
        assert_eq!(advance(0.9, 100.0, 200.0, 1.0), 1.0);
    }

    #[test]
    fn approach_converges_and_snaps_without_tau() {
        let mut x = 0.0;
        for _ in 0..200 {
            x = approach(x, 1.0, 16.0, 80.0);
        }
        assert!((x - 1.0).abs() < 1e-3);
        assert_eq!(approach(0.0, 1.0, 16.0, 0.0), 1.0);
    }

    #[test]
    fn rect_contains_is_half_open() {
        let r = [10.0, 10.0, 5.0, 5.0];
        assert!(rect_contains(r, 10.0, 10.0));
        assert!(!rect_contains(r, 15.0, 12.0));
    }

    #[test]
    fn enter_looks_per_style_at_half_way() {
        assert_eq!(enter_look(AnimStyle::None, 0.0), Look::REST);
        assert_eq!(enter_look(AnimStyle::Fade, 0.5), Look { alpha: 0.875, offset: 0.0, scale: 1.0 });
        assert_eq!(enter_look(AnimStyle::Slide, 0.5), Look { alpha: 1.0, offset: 0.125, scale: 1.0 });
        let pop = enter_look(AnimStyle::Pop, 0.5);
        assert_eq!(pop.alpha, 1.0);
        assert!((pop.scale - 1.035_079).abs() < 1e-5, "0.6 + 0.4 x back_out(0.5) = 1.0876975");
        assert_eq!(enter_look(AnimStyle::Pop, 0.25).alpha, 0.5);
        assert_eq!(enter_look(AnimStyle::SlideFade, 0.5), Look { alpha: 0.875, offset: 0.125, scale: 1.0 });
        for s in [AnimStyle::Fade, AnimStyle::Slide, AnimStyle::Pop, AnimStyle::SlideFade] {
            let end = enter_look(s, 1.0);
            assert!((end.alpha - 1.0).abs() < 1e-6 && end.offset.abs() < 1e-6 && (end.scale - 1.0).abs() < 1e-5, "{s:?} rests at 1");
        }
        assert_eq!(enter_look(AnimStyle::Fade, 0.0).alpha, 0.0);
        assert_eq!(enter_look(AnimStyle::Slide, 0.0).offset, 1.0);
        assert!((enter_look(AnimStyle::Pop, 0.0).scale - 0.6).abs() < 1e-6);
    }

    #[test]
    fn exit_looks_per_style_at_half_way() {
        assert_eq!(exit_look(AnimStyle::None, 0.5), Look::REST);
        assert_eq!(exit_look(AnimStyle::None, 1.0).alpha, 0.0);
        assert_eq!(exit_look(AnimStyle::Fade, 0.5), Look { alpha: 0.125, offset: 0.0, scale: 1.0 });
        assert_eq!(exit_look(AnimStyle::Slide, 0.5), Look { alpha: 1.0, offset: -0.875, scale: 1.0 });
        assert!((exit_look(AnimStyle::Slide, 0.9).alpha - 0.3).abs() < 1e-5, "a slide fades in its last third");
        assert_eq!(exit_look(AnimStyle::Pop, 0.5), Look { alpha: 0.125, offset: 0.0, scale: 0.825 });
        assert_eq!(exit_look(AnimStyle::SlideFade, 0.5), Look { alpha: 0.125, offset: -0.875, scale: 1.0 });
        assert_eq!(AnimStyle::from_u32(4), AnimStyle::SlideFade);
        assert_eq!(AnimStyle::from_u32(77), AnimStyle::Pop);
        assert_eq!(style_ms(AnimStyle::None, 300.0), 0.0);
        assert_eq!(style_ms(AnimStyle::Fade, 300.0), 300.0);
    }

    #[test]
    fn flow_plans_each_overflow_mode() {
        let m = u32::MAX;
        assert_eq!(plan_flow(12, 0, 5, Overflow::Grow), Flow { mode: 0, wrap: 0, chunk: m, laid: 12, hidden: 0, units_total: 12, units_vis: 12 });
        assert_eq!(plan_flow(12, 4, 5, Overflow::Count), Flow { mode: 3, wrap: 4, chunk: 5, laid: 5, hidden: 7, units_total: 2, units_vis: 2 });
        assert_eq!(plan_flow(12, 0, 0, Overflow::Count).hidden, 0, "no cap counts nothing");
        assert_eq!(plan_flow(12, 0, 5, Overflow::FadeScroll), Flow { mode: 1, wrap: 0, chunk: 5, laid: 12, hidden: 0, units_total: 12, units_vis: 5 });
        assert_eq!(plan_flow(12, 4, 8, Overflow::Pages), Flow { mode: 2, wrap: 4, chunk: 8, laid: 12, hidden: 0, units_total: 3, units_vis: 2 });
        assert_eq!(plan_flow(4, 0, 5, Overflow::FadeScroll).units_vis, 4, "a window that fits grows");
        assert_eq!(plan_flow(0, 3, 5, Overflow::Pages).units_total, 0);
        assert_eq!((units_in(9, 4, 0), units_in(9, 0, 0), units_in(12, 8, 4)), (3, 9, 3));
    }

    #[test]
    fn a_cap_counts_rows_not_lines() {
        // Eight a line, four shown: one line of four, never a whole line of eight.
        for mode in [Overflow::Pages, Overflow::FadeScroll] {
            let f = plan_flow(12, 8, 4, mode);
            assert_eq!((f.wrap, f.chunk, f.units_total, f.units_vis), (4, 4, 3, 1), "{mode:?}");
        }
        let c = plan_flow(12, 8, 4, Overflow::Count);
        assert_eq!((c.wrap, c.laid, c.hidden, c.units_total), (4, 4, 8, 1));
        // Four a line, six shown: a line of four and a short line of two, then the next chunk.
        let p = plan_flow(14, 4, 6, Overflow::Pages);
        assert_eq!((p.wrap, p.chunk, p.units_total, p.units_vis), (4, 6, 5, 2));
        let slots: [(u32, u32); 8] = core::array::from_fn(|k| p.slot(k as u32 + 3));
        assert_eq!(slots, [(0, 3), (1, 0), (1, 1), (2, 0), (2, 1), (2, 2), (2, 3), (3, 0)]);
        assert_eq!((p.slot(12), p.slot(13)), ((4, 0), (4, 1)), "the last chunk: two rows on its first line");
        // Any two lines in a row hold six or fewer.
        let mut per_line = [0u32; 5];
        for k in 0..14 {
            per_line[p.slot(k).0 as usize] += 1;
        }
        assert_eq!(per_line, [4, 2, 4, 2, 2]);
        assert!(per_line.windows(2).all(|w| w[0] + w[1] <= 6));
    }

    #[test]
    fn the_room_caps_every_mode() {
        // Room for three a line and two lines; the strip takes one line away.
        let fit = Fit { per_line: 3, lines: 2 };
        let strip = Fit { per_line: 3, lines: 1 };
        let g = plan_fit(10, 8, 0, Overflow::Grow, fit, strip);
        assert_eq!((g.wrap, g.laid, g.hidden, g.units_total), (3, 3, 7, 1), "Grow counts once the room is full");
        let g = plan_fit(5, 8, 2, Overflow::Grow, fit, strip);
        assert_eq!((g.wrap, g.laid, g.hidden), (3, 5, 0), "Grow ignores the cap and fits five in two lines");
        let c = plan_fit(10, 8, 5, Overflow::Count, fit, strip);
        assert_eq!((c.laid, c.hidden), (3, 7), "the badge strip leaves one line");
        let s = plan_fit(10, 8, 0, Overflow::FadeScroll, fit, strip);
        assert_eq!((s.wrap, s.chunk, s.units_total, s.units_vis), (3, 6, 4, 2), "no strip: both lines scroll");
        let p = plan_fit(10, 8, 0, Overflow::Pages, fit, strip);
        assert_eq!((p.wrap, p.chunk, p.units_total, p.units_vis), (3, 3, 4, 1));
        let one = plan_fit(10, 0, 0, Overflow::Count, Fit { per_line: 1, lines: 1 }, Fit { per_line: 1, lines: 1 });
        assert_eq!((one.laid, one.hidden), (1, 9), "never under one row");
        let fits = plan_fit(4, 0, 0, Overflow::Count, Fit { per_line: 4, lines: 1 }, Fit { per_line: 3, lines: 1 });
        assert_eq!((fits.laid, fits.hidden), (4, 0), "no strip when everything fits");
    }

    #[test]
    fn reach_reads_each_side_of_the_room() {
        let room = [-100.0, -50.0, 300.0, 200.0];
        assert_eq!((reach(room, false, true), reach(room, true, true), reach(room, false, false), reach(room, true, false)), (100.0, 50.0, 300.0, 200.0));
        assert_eq!(reach([0.0; 4], true, false), f32::INFINITY, "no room given: no limit");
        assert_eq!(reach([10.0, 0.0, 300.0, 200.0], false, true), 0.0, "past that side already");
        assert_eq!(fit_count(128.0, 40.0, 4.0), 3);
        assert_eq!(fit_count(127.0, 40.0, 4.0), 2);
        assert_eq!(fit_count(10.0, 40.0, 4.0), 1, "at least one");
        assert_eq!(fit_count(f32::INFINITY, 40.0, 4.0), u32::MAX);
    }

    #[test]
    fn page_count_and_scroll_max() {
        assert_eq!(page_count(12, 5), 3);
        assert_eq!(page_count(10, 5), 2);
        assert_eq!(page_count(3, 5), 1);
        assert_eq!(page_count(3, 0), 1);
        assert_eq!(scroll_max(12, 5), 7.0);
        assert_eq!(scroll_max(3, 5), 0.0);
    }

    #[test]
    fn edge_alphas_fade_the_ends_with_more_beyond() {
        assert_eq!(edge_alpha(0.0, 5, false, false), 1.0);
        assert_eq!(edge_alpha(0.0, 5, true, false), EDGE_ALPHA);
        assert_eq!(edge_alpha(4.0, 5, false, true), EDGE_ALPHA);
        assert_eq!(edge_alpha(2.0, 5, true, true), 1.0);
        assert!((edge_alpha(0.5, 5, true, false) - 0.65).abs() < 1e-6, "half a unit in: half way to 1");
        assert_eq!(edge_alpha(-0.5, 5, false, false), 0.0, "half a unit out is gone");
        assert_eq!(edge_alpha(-0.25, 5, false, false), 0.5);
        assert_eq!(edge_alpha(4.5, 5, false, false), 0.0);
        assert_eq!(edge_alpha(0.0, 2, true, true), 1.0, "two-unit windows do not edge-fade");
    }

    fn vp(n: u32, wrap: u32, max: u32, mode: Overflow) -> Viewport {
        let mut v = Viewport::NEW;
        v.set_flow(plan_flow(n, wrap, max, mode));
        v
    }

    #[test]
    fn scrolling_clamps_and_eases() {
        let mut v = vp(12, 0, 5, Overflow::FadeScroll);
        assert!(v.scrollable());
        assert!(v.wheel(3.0));
        assert_eq!(v.target, 3.0);
        assert!(v.wheel(10.0));
        assert_eq!(v.target, 7.0, "clamped to total - visible");
        assert!(v.wheel(-20.0));
        assert_eq!(v.target, 0.0);
        v.wheel(2.0);
        v.tick(16.0, 300.0, 1.0);
        assert!(v.scroll > 0.0 && v.scroll < 2.0, "eases toward the target");
        for _ in 0..200 {
            v.tick(16.0, 300.0, 1.0);
        }
        assert_eq!(v.scroll, 2.0, "settles exactly");
        v.wheel(1.0);
        v.tick(16.0, 300.0, 0.0);
        assert_eq!(v.scroll, 3.0, "no motion snaps");
        let mut g = vp(12, 0, 5, Overflow::Grow);
        assert!(!g.scrollable() && !g.wheel(1.0) && g.target == 0.0);
        let mut c = vp(12, 0, 5, Overflow::Count);
        assert!(!c.wheel(1.0));
    }

    #[test]
    fn pages_turn_and_clamp() {
        let mut v = vp(12, 0, 5, Overflow::Pages);
        assert_eq!(v.pages(), 3);
        assert!(v.page_by(1));
        assert_eq!((v.page, v.target), (1, 5.0));
        v.wheel(4.0);
        assert_eq!((v.page, v.target), (2, 10.0), "a wheel notch turns one page");
        v.page_by(5);
        assert_eq!(v.page, 2);
        v.wheel(-1.0);
        assert_eq!(v.page, 1);
        v.set_flow(plan_flow(6, 0, 5, Overflow::Pages));
        assert_eq!((v.page, v.target), (1, 5.0), "page kept while it exists");
        v.set_flow(plan_flow(4, 0, 5, Overflow::Pages));
        assert_eq!((v.page, v.target), (0, 0.0), "back to one page");
        assert_eq!(vp(12, 0, 5, Overflow::FadeScroll).pages(), 1);
    }

    #[test]
    fn unit_alpha_and_hits_follow_the_scroll() {
        let mut v = vp(12, 0, 5, Overflow::FadeScroll);
        v.tick(16.0, 0.0, 1.0);
        assert_eq!(v.unit_alpha(0), 1.0, "at the start nothing is before");
        assert_eq!(v.unit_alpha(4), EDGE_ALPHA);
        assert_eq!(v.unit_alpha(5), 0.0);
        assert!(v.takes_hit(4) && !v.takes_hit(5));
        v.wheel(2.0);
        v.tick(16.0, 0.0, 1.0);
        assert_eq!(v.unit_alpha(2), EDGE_ALPHA);
        assert_eq!(v.unit_alpha(1), 0.0);
        assert!(!v.takes_hit(1) && v.takes_hit(2) && v.takes_hit(6) && !v.takes_hit(7));
        let mut p = vp(12, 0, 5, Overflow::Pages);
        p.page_by(1);
        p.tick(16.0, 0.0, 1.0);
        assert_eq!(p.unit_alpha(5), 1.0, "pages do not edge-fade");
        assert_eq!(p.unit_alpha(4), 0.0);
        assert!(p.takes_hit(5) && !p.takes_hit(4) && !p.takes_hit(10));
    }

    #[test]
    fn unit_track_shifts_by_uneven_units() {
        let mut t = UnitTrack::<8>::NEW;
        t.reset(false, false);
        t.start(0, 0.0);
        t.start(1, 74.0);
        t.start(1, 99.0);
        t.start(2, 106.0);
        t.end(138.0);
        assert_eq!(t.shift(0.0), [0.0, 0.0]);
        assert_eq!(t.shift(1.0), [-74.0, 0.0]);
        assert_eq!(t.shift(1.5), [-90.0, 0.0]);
        assert_eq!(t.shift(3.0), [-138.0, 0.0]);
        t.reset(true, true);
        t.start(0, 0.0);
        t.start(1, 36.0);
        t.end(72.0);
        assert_eq!(t.shift(1.0), [0.0, 36.0], "negative growth scrolls toward +y");
    }

    #[test]
    fn the_strip_sits_under_the_whole_block() {
        let win = [0.0, 0.0, 128.0, 40.0];
        assert_eq!(pager_size(40.0, 14.0), (72.0, 24.0));
        assert_eq!(strip_place(win, false, false, 40.0, 14.0, 4.0), [0.0, 44.0, 128.0, 24.0]);
        assert_eq!(strip_place(win, true, false, 40.0, 14.0, 4.0), [0.0, -28.0, 128.0, 24.0]);
        assert_eq!(strip_place([0.0, 0.0, 40.0, 40.0], false, false, 40.0, 14.0, 4.0), [0.0, 44.0, 72.0, 24.0], "at least the indicator");
        assert_eq!(strip_place([-40.0, 0.0, 0.0, 40.0], false, true, 40.0, 14.0, 4.0), [-72.0, 44.0, 72.0, 24.0], "widens away from the anchor");
        assert_eq!(strip_place([0.0; 4], false, false, 40.0, 14.0, 4.0), [0.0; 4]);
        assert_eq!(badge_place([0.0, 44.0, 128.0, 24.0], 14.0, false), [0.0, 44.0, 48.0, 24.0]);
        assert_eq!(badge_place([-72.0, 44.0, 72.0, 24.0], 14.0, true), [-48.0, 44.0, 48.0, 24.0]);
    }

    #[test]
    fn both_panels_grow_right_by_default() {
        assert_eq!(DEFAULT_DIRECTION, Direction::Right);
        assert_eq!(DEFAULT_DIRECTION as u32, 0);
    }

    #[test]
    fn only_a_panel_that_moves_clips() {
        assert_eq!(window_clip([0.0, 0.0, 128.0, 40.0], true), [0.0, 0.0, 128.0, 40.0]);
        assert_eq!(window_clip([-84.0, 0.0, 40.0, 40.0], true), [-84.0, 0.0, 124.0, 40.0]);
        assert_eq!(window_clip([0.0, 0.0, 128.0, 40.0], false), [0.0; 4]);
        assert_eq!(window_clip([0.0; 4], true), [0.0; 4]);
    }

    #[test]
    fn the_room_is_the_screen_less_the_frame_and_the_quickbar() {
        // Pad 4, a 6 px grip, gap 24; the quickbar 400 x 60 at the bottom middle of 1280 x 720.
        let bar = [440.0, 660.0, 400.0, 60.0];
        let none = [0.0; 4];
        // At home the queue has the 336 px over the middle, less pad twice and the grip.
        assert_eq!(panel_room(1280.0, 720.0, true, [0.0; 2], [4.0, 6.0, 0.0], 24.0, true, &[], [0.0; 2]), [-1272.0, -322.0, 1272.0, 322.0]);
        // The effects at home: from 384 down to the bar's top at 660, less a 16 px foot too.
        assert_eq!(panel_room(1280.0, 720.0, true, [0.0; 2], [4.0, 6.0, 16.0], 24.0, false, &[bar], [0.0; 2]), [-1272.0, -246.0, 1272.0, 246.0]);
        // Placed at (100, 500) to the bar's left: the screen's bottom is the limit.
        let placed = |span: [f32; 2]| panel_room(1280.0, 720.0, false, [100.0, 500.0], [4.0, 6.0, 16.0], 24.0, false, &[bar], span);
        assert_eq!(placed([90.0, 300.0]), [-96.0, -490.0, 1176.0, 200.0]);
        // Over the bar: its top is.
        assert_eq!(placed([400.0, 600.0]), [-96.0, -490.0, 1176.0, 140.0]);
        // A quickbar along the top limits a panel under it from above.
        let top = [440.0, 0.0, 400.0, 60.0];
        assert_eq!(panel_room(1280.0, 720.0, false, [640.0, 300.0], [4.0, 6.0, 0.0], 24.0, true, &[top], [600.0, 700.0]), [-636.0, -230.0, 636.0, 416.0]);
        // An anchor inside the bar's band ignores the bar: the screen holds.
        assert_eq!(panel_room(1280.0, 720.0, false, [640.0, 680.0], [4.0, 6.0, 16.0], 24.0, false, &[bar], [600.0, 700.0])[3], 20.0);
        // No room left below is the least room, never no limit.
        let tight = panel_room(1280.0, 720.0, false, [640.0, 719.0], [4.0, 6.0, 16.0], 24.0, false, &[none], [0.0; 2]);
        assert_eq!((tight[3] > tight[1], reach(tight, true, false)), (true, 0.0));
        // Loose rows: each limits the side it lies on; the nearest wins and one off the span is no limit.
        let rows = [[100.0, 660.0, 300.0, 60.0], [100.0, 600.0, 300.0, 50.0], [900.0, 560.0, 300.0, 50.0], [440.0, 0.0, 400.0, 60.0]];
        assert_eq!(panel_room(1280.0, 720.0, false, [200.0, 300.0], [4.0, 6.0, 16.0], 24.0, false, &rows, [150.0, 350.0]), [-196.0, -290.0, 1076.0, 280.0]);
        assert_eq!(panel_room(1280.0, 720.0, false, [200.0, 300.0], [4.0, 6.0, 16.0], 24.0, false, &rows, [800.0, 1000.0]), [-196.0, -230.0, 1076.0, 240.0]);
        // At home below the middle the nearest row under it sets the band: 560 - 384, less pad twice, grip and foot.
        assert_eq!(panel_room(1280.0, 720.0, true, [0.0; 2], [4.0, 6.0, 16.0], 24.0, false, &rows, [0.0; 2]), [-1272.0, -146.0, 1272.0, 146.0]);
        assert_eq!(panel_room(0.0, 720.0, true, [0.0; 2], [4.0, 6.0, 0.0], 24.0, true, &[], [0.0; 2]), [0.0; 4]);
    }

    /// The chat window's first place (`ChatService`'s default main window).
    const CHAT: [f32; 4] = [60.0, 40.0, 520.0, 300.0];

    fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
        a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
    }

    #[test]
    fn the_queue_steps_right_of_the_chat_at_720p() {
        // One 40 px cell, an eleven-cell nominal strip, pad 4, grip 6, gap 24.
        let a = home_anchor(1280.0, 720.0, [0.0, 0.0, 40.0, 40.0], 480.0, Direction::Right, 4.0, 6.0, 0.0, 24.0, true, CHAT);
        assert_eq!(a, [608.0, 292.0], "centred it would start at x 400, under the chat's right half");
        let boxed = [a[0] - 4.0, a[1] - 10.0, 488.0, 54.0];
        assert_eq!(boxed, [604.0, 282.0, 488.0, 54.0]);
        assert!(!overlaps(boxed, CHAT));
        assert!(boxed[1] + boxed[3] <= 360.0 - 24.0, "still above the middle");
        // A 240 px list row moves the same way.
        let l = home_anchor(1280.0, 720.0, [0.0, 0.0, 240.0, 32.0], 0.0, Direction::Right, 4.0, 6.0, 0.0, 24.0, true, CHAT);
        assert_eq!(l, [608.0, 300.0]);
    }

    #[test]
    fn the_effects_stay_centred_below_the_middle() {
        // Eight 40 px icons a line with a 3 px gap: 341 px.
        let e = home_anchor(1280.0, 720.0, [0.0, 0.0, 341.0, 40.0], 0.0, Direction::Right, 4.0, 6.0, 0.0, 24.0, false, CHAT);
        assert_eq!(e, [469.5, 394.0]);
        assert!(!overlaps([e[0] - 4.0, e[1] - 10.0, 349.0, 54.0], CHAT));
    }

    #[test]
    fn a_big_screen_keeps_both_centred() {
        let a = home_anchor(1920.0, 1080.0, [0.0, 0.0, 40.0, 40.0], 480.0, Direction::Right, 4.0, 6.0, 0.0, 24.0, true, CHAT);
        assert_eq!(a, [720.0, 472.0]);
        let left = home_anchor(1920.0, 1080.0, [-40.0, 0.0, 0.0, 40.0], 480.0, Direction::Left, 4.0, 6.0, 0.0, 24.0, true, CHAT);
        assert_eq!(left, [1200.0, 472.0], "a leftward strip centres on its span too");
    }

    #[test]
    fn a_box_that_fits_neither_side_stays_put() {
        let a = home_anchor(600.0, 720.0, [0.0, 0.0, 40.0, 40.0], 480.0, Direction::Right, 4.0, 6.0, 0.0, 24.0, true, CHAT);
        assert_eq!(a, [60.0, 292.0]);
        let none = home_anchor(1280.0, 720.0, [0.0, 0.0, 40.0, 40.0], 480.0, Direction::Right, 4.0, 6.0, 0.0, 24.0, true, [0.0; 4]);
        assert_eq!(none, [400.0, 292.0], "nothing to avoid");
    }

    #[test]
    fn pager_halves() {
        let r = [0.0, 0.0, 80.0, 20.0];
        assert_eq!(pager_hit(r, 10.0, 5.0), HIT_PAGE_PREV);
        assert_eq!(pager_hit(r, 70.0, 5.0), HIT_PAGE_NEXT);
        assert_eq!(pager_hit(r, 90.0, 5.0), 0);
        assert_eq!(pager_hit([0.0; 4], 0.0, 0.0), 0);
    }
}
