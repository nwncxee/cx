//! The setup window of the main menu: its pages, the keyboard focus, and where every part of it sits. The window
//! (`CX.Services.Setup`) measures and draws the text and carries out the action a press or a key answers.

use crate::ui::chrome::round_ties_even_f32 as round;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

pub const PAGE_CHOOSE: u8 = 1;
pub const PAGE_ADJUST: u8 = 2;
pub const PAGE_RESTART: u8 = 3;

/// The setups of the first page, top to bottom; [`CARD_NONE`] while the player has picked none.
pub const CARD_FIXES: u8 = 0;
pub const CARD_GRAPHICS: u8 = 1;
pub const CARD_WINDOWS: u8 = 2;
pub const CARD_RECOMMENDED: u8 = 3;
pub const CARD_EVERYTHING: u8 = 4;
pub const CARDS: usize = 5;
pub const CARD_NONE: u8 = 255;

/// [`SetupModel::flags`]: this graphics card cannot run CX's renderer, so the setups with it cannot be picked.
pub const NO_GPU: u8 = 1;

/// [`SetupRow::flags`]: the row cannot be changed now; the row starts a section, whose title stands above it.
pub const ROW_OFF: u8 = 1;
pub const ROW_SECTION: u8 = 2;

/// What a press, a release or a key asks the window to do (stable FFI ints). `MOVED`: a card or a row changed.
pub const ACT_NONE: u8 = 0;
pub const ACT_USE: u8 = 1;
pub const ACT_ADJUST: u8 = 2;
pub const ACT_SKIP: u8 = 3;
pub const ACT_BACK: u8 = 4;
pub const ACT_QUIT: u8 = 5;
pub const ACT_LATER: u8 = 6;
pub const ACT_MOVED: u8 = 7;

/// Indexes into [`SetupLayout::rects`]. The buttons follow each other in the order of their actions.
pub const R_WINDOW: usize = 0;
pub const R_HEADER: usize = 1;
pub const R_INTRO: usize = 2;
pub const R_CARD: usize = 3;
pub const R_BUTTON: usize = 8;
pub const R_LIST: usize = 14;
pub const R_BAR: usize = 15;
pub const R_NOTE: usize = 16;
pub const R_FOOTER: usize = 17;
pub const RECTS: usize = 18;

const BUTTONS: usize = 6;
const USE: usize = 0;
const ADJUST: usize = 1;
const SKIP: usize = 2;
const BACK: usize = 3;
const QUIT: usize = 4;
const LATER: usize = 5;

/// What the pointer is over: a card, a button (its action), the scroll bar, or a choice of a row
/// (`HIT_ROW + row * 8 + choice`).
pub const HIT_NONE: i32 = -1;
pub const HIT_CARD: i32 = 0;
pub const HIT_BUTTON: i32 = 16;
pub const HIT_BAR: i32 = 32;
pub const HIT_ROW: i32 = 64;

const KEY_TAB: u32 = 0x09;
const KEY_RETURN: u32 = 0x0D;
const KEY_ESCAPE: u32 = 0x1B;
const KEY_SPACE: u32 = 0x20;
const KEY_RIGHT: u32 = 0x4000_004F;
const KEY_LEFT: u32 = 0x4000_0050;
const KEY_DOWN: u32 = 0x4000_0051;
const KEY_UP: u32 = 0x4000_0052;
const KEY_KP_ENTER: u32 = 0x4000_0058;

/// The size the layout is drawn for at scale 1, and the least screen it asks for.
const WIDTH: f32 = 780.0;
const HEIGHT: f32 = 584.0;
const ROOM: [f32; 2] = [820.0, 640.0];
const PAD: f32 = 18.0;
const GAP: f32 = 8.0;
const CARD_PAD: f32 = 9.0;
const BAR_W: f32 = 12.0;
const TOGGLE: [f32; 2] = [40.0, 20.0];

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectF {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl RectF {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        RectF { x0: round(x), y0: round(y), x1: round(x + w), y1: round(y + h) }
    }

    fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }
}

/// The window's state, in the window's own memory.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SetupModel {
    pub page: u8,
    pub card: u8,
    pub flags: u8,
    /// The keyboard was used last, so the focus is drawn.
    pub keys: u8,
    pub focus: u32,
    pub hover: i32,
    pub pressed: i32,
    pub scroll: f32,
    /// Where on the thumb the scroll bar is held.
    pub grab: f32,
}

/// One row of the second page: a switch (`choices` 0, `value` 0 or 1), or that many choices side by side.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SetupRow {
    pub choices: u8,
    pub value: u8,
    pub flags: u8,
    pub help_lines: u8,
    /// Width of all the choices together; unused by a switch.
    pub choices_w: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SetupRowRects {
    pub section: RectF,
    pub row: RectF,
    pub control: RectF,
}

/// The screen, and what the text measures at the scale [`fit_scale`] gave: line heights, line counts, button widths.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SetupIn {
    pub vw: f32,
    pub vh: f32,
    pub scale: f32,
    pub body_h: f32,
    pub small_h: f32,
    pub title_h: f32,
    pub intro_lines: u32,
    pub note_lines: u32,
    pub card_lines: [u32; CARDS],
    pub buttons_w: [f32; BUTTONS],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SetupLayout {
    pub rects: [RectF; RECTS],
    pub content_h: f32,
    pub view_h: f32,
    pub scale: f32,
}

impl Default for SetupLayout {
    fn default() -> Self {
        SetupLayout { rects: [RectF::default(); RECTS], content_h: 0.0, view_h: 0.0, scale: 1.0 }
    }
}

/// The GUI scale the window is drawn at: the game's, made smaller where the screen has no room for it.
pub fn fit_scale(vw: f32, vh: f32, gui: f32) -> f32 {
    let room = (vw / ROOM[0]).min(vh / ROOM[1]);
    let want = if gui.is_finite() { gui.clamp(1.0, 8.0) } else { 1.0 };
    if room.is_finite() { want.min(room).max(0.5) } else { want }
}

/// Room for text at that scale: the window's own lines, a card's lines, a row's help.
pub fn text_widths(scale: f32) -> [f32; 3] {
    let inner = WIDTH - 2.0 * PAD;
    [inner * scale, (inner - 62.0) * scale, (inner - BAR_W - 250.0) * scale]
}

/// The setup a card with CX's graphics needs a graphics card that can run them.
pub fn card_enabled(flags: u8, card: u8) -> bool {
    let graphics = matches!(card, CARD_GRAPHICS | CARD_RECOMMENDED | CARD_EVERYTHING);
    (card as usize) < CARDS && !(graphics && flags & NO_GPU != 0)
}

/// A window that opens: a new player starts on the recommended setup, or on the best one their graphics card can run;
/// one who has a setup starts on none.
pub fn open(first_run: bool, no_gpu: bool) -> SetupModel {
    let card = match (first_run, no_gpu) {
        (false, _) => CARD_NONE,
        (true, true) => CARD_WINDOWS,
        (true, false) => CARD_RECOMMENDED,
    };
    SetupModel {
        page: PAGE_CHOOSE,
        card,
        flags: if no_gpu { NO_GPU } else { 0 },
        keys: 0,
        focus: 0,
        hover: HIT_NONE,
        pressed: HIT_NONE,
        scroll: 0.0,
        grab: 0.0,
    }
}

/// The quality level for a graphics card, as an index into low, medium, high: its kind as the Vulkan probe ranks it
/// (3 discrete, 2 integrated, 1 virtual, 0 anything else, more for a card nothing asked) and its own memory.
pub fn suggest_preset(kind: u8, local_bytes: u64) -> u8 {
    match kind {
        0..=2 => 0,
        3 if local_bytes < 3584 << 20 => 1,
        _ => 2,
    }
}

/// Frames the main menu must stand before the window comes up over it.
const STEADY: u32 = 20;

/// One frame at or away from the main menu: the count to keep, and whether the window opens now. `ready`: the
/// player is to be asked and the text can be drawn.
pub fn opens(steady: u32, at_menu: bool, ready: bool) -> (u32, bool) {
    let n = if at_menu { steady.saturating_add(1).min(STEADY) } else { 0 };
    (n, ready && n == STEADY)
}

/// The next stop of the focus among `count`, round the end.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        count > 0 ==> r < count,
        count == 0 ==> r == 0,
        cur < count && !back ==> r as int == (if cur + 1 == count { 0int } else { cur + 1 }),
        cur < count && back ==> r as int == (if cur == 0 { count - 1 } else { cur - 1 }),
))]
pub const fn step_focus(cur: u32, count: u32, back: bool) -> u32 {
    if count == 0 {
        0
    } else if cur >= count {
        count - 1
    } else if back {
        if cur == 0 { count - 1 } else { cur - 1 }
    } else if cur + 1 == count {
        0
    } else {
        cur + 1
    }
}

/// Focus stops of a page: the cards are one, every row is one, and then the buttons in their order here.
fn stops(m: &SetupModel, rows: &[SetupRow]) -> u32 {
    match m.page {
        PAGE_CHOOSE => 4,
        PAGE_ADJUST => rows.len() as u32 + 2,
        _ => 2,
    }
}

/// The button the focus is on, or none while it is on the cards or a row.
fn focused_button(m: &SetupModel, rows: &[SetupRow]) -> Option<usize> {
    let row_stops = rows.len() as u32;
    match m.page {
        PAGE_CHOOSE => [None, Some(USE), Some(ADJUST), Some(SKIP)][m.focus.min(3) as usize],
        PAGE_ADJUST if m.focus >= row_stops => Some(if m.focus == row_stops { USE } else { BACK }),
        PAGE_ADJUST => None,
        _ => Some(if m.focus == 0 { QUIT } else { LATER }),
    }
}

/// The rect index of the button the focus is on, or -1: for the window to draw it.
pub fn focus_rect(m: &SetupModel, rows: &[SetupRow]) -> i32 {
    focused_button(m, rows).map_or(-1, |b| (R_BUTTON + b) as i32)
}

/// A button that cannot be pressed: "Use this" before a card is picked.
pub fn button_enabled(m: &SetupModel, button: usize) -> bool {
    !(m.page == PAGE_CHOOSE && button == USE && !card_enabled(m.flags, m.card))
}

/// Turns to `page` with the focus on its first stop.
pub fn go(m: &mut SetupModel, page: u8) {
    *m = SetupModel { page, focus: 0, hover: HIT_NONE, pressed: HIT_NONE, scroll: 0.0, grab: 0.0, ..*m };
}

/// Where everything is on this frame, and the scroll kept inside its range. `out_rows` takes a rect set per row.
pub fn layout(m: &mut SetupModel, i: &SetupIn, rows: &[SetupRow], out_rows: &mut [SetupRowRects]) -> SetupLayout {
    let s = i.scale;
    let mut l = SetupLayout { scale: s, ..SetupLayout::default() };
    let w = (WIDTH * s).min(i.vw);
    let header_h = i.title_h + 18.0 * s;
    let button_h = i.body_h + 14.0 * s;
    let footer_h = button_h + 20.0 * s;
    let intro_h = i.intro_lines as f32 * i.body_h;
    let note_h = if i.note_lines > 0 { i.note_lines as f32 * i.small_h + GAP * s } else { 0.0 };
    let card_h = |c: usize| 2.0 * CARD_PAD * s + i.body_h + 2.0 * s + i.card_lines[c] as f32 * i.small_h;
    let cards_h: f32 = (0..CARDS).map(|c| card_h(c) + GAP * s).sum();
    let top = header_h + 12.0 * s + intro_h + 10.0 * s;
    let h = match m.page {
        PAGE_RESTART => top + note_h + 10.0 * s + footer_h,
        PAGE_CHOOSE => (top + cards_h + note_h + footer_h).max(HEIGHT * s),
        _ => HEIGHT * s,
    }
    .min(i.vh);
    // The height the cards leave is theirs, so the page has no hole above its last line.
    let spare = ((h - top - cards_h - note_h - footer_h) / CARDS as f32).clamp(0.0, 30.0 * s);
    let (x, y) = ((i.vw - w) * 0.5, (i.vh - h) * 0.5);
    let (left, right) = (x + PAD * s, x + w - PAD * s);
    l.rects[R_WINDOW] = RectF::new(x, y, w, h);
    l.rects[R_HEADER] = RectF::new(x, y, w, header_h);
    l.rects[R_INTRO] = RectF::new(left, y + header_h + 12.0 * s, right - left, intro_h);
    let foot = y + h - footer_h;
    l.rects[R_FOOTER] = RectF::new(x, foot, w, footer_h);
    l.rects[R_NOTE] = RectF::new(left, foot - note_h, right - left, note_h);

    // The answer that goes on stands at the right end, the one that leaves at the left.
    let (forward, away): (&[usize], &[usize]) = match m.page {
        PAGE_CHOOSE => (&[USE, ADJUST], &[SKIP]),
        PAGE_ADJUST => (&[USE], &[BACK]),
        _ => (&[QUIT, LATER], &[]),
    };
    let by = foot + 10.0 * s;
    let mut bx = right;
    for &b in forward {
        l.rects[R_BUTTON + b] = RectF::new(bx - i.buttons_w[b], by, i.buttons_w[b], button_h);
        bx -= i.buttons_w[b] + GAP * s;
    }
    for &b in away {
        l.rects[R_BUTTON + b] = RectF::new(left, by, i.buttons_w[b], button_h);
    }

    match m.page {
        PAGE_CHOOSE => {
            let mut cy = y + top;
            for c in 0..CARDS {
                l.rects[R_CARD + c] = RectF::new(left, cy, right - left, card_h(c) + spare);
                cy += card_h(c) + spare + GAP * s;
            }
        }
        PAGE_ADJUST => {
            let list = RectF::new(left, y + top, right - left, foot - GAP * s - note_h - (y + top));
            l.rects[R_LIST] = list;
            l.view_h = (list.y1 - list.y0).max(0.0);
            let row_h = |r: &SetupRow| {
                let sec = if r.flags & ROW_SECTION != 0 { i.body_h + 16.0 * s } else { 0.0 };
                (sec, (i.body_h + r.help_lines as f32 * i.small_h).max(TOGGLE[1] * s) + 12.0 * s)
            };
            l.content_h = round(rows.iter().map(|r| row_h(r).0 + row_h(r).1).sum::<f32>() + 6.0 * s);
            m.scroll = clamp_scroll(m.scroll, &l);
            let row_right = list.x1 - BAR_W * s - 4.0 * s;
            let mut ry = list.y0 - m.scroll;
            for (r, o) in rows.iter().zip(out_rows.iter_mut()) {
                let (sec, rh) = row_h(r);
                o.section = RectF::new(list.x0, ry, row_right - list.x0, sec);
                ry += sec;
                o.row = RectF::new(list.x0, ry, row_right - list.x0, rh);
                let (cw, ch) = if r.choices == 0 { (TOGGLE[0] * s, TOGGLE[1] * s) } else { (r.choices_w, i.body_h + 8.0 * s) };
                o.control = RectF::new(row_right - 10.0 * s - cw, ry + (rh - ch) * 0.5, cw, ch);
                ry += rh;
            }
            if l.content_h > l.view_h {
                l.rects[R_BAR] = RectF::new(list.x1 - BAR_W * s, list.y0, BAR_W * s, l.view_h);
            }
        }
        _ => {}
    }
    l
}

fn clamp_scroll(scroll: f32, l: &SetupLayout) -> f32 {
    let most = (l.content_h - l.view_h).max(0.0);
    if scroll.is_finite() { scroll.clamp(0.0, most) } else { 0.0 }
}

/// Which of `n` equal parts of `r` the point `x` is in.
fn part(r: &RectF, n: u8, x: f32) -> u8 {
    let w = (r.x1 - r.x0) / n.max(1) as f32;
    (((x - r.x0) / w.max(1.0)) as u8).min(n.saturating_sub(1))
}

/// What is under the point: [`HIT_NONE`] also for what cannot be pressed.
pub fn hit(m: &SetupModel, l: &SetupLayout, rows: &[SetupRow], rects: &[SetupRowRects], x: f32, y: f32) -> i32 {
    for b in 0..BUTTONS {
        if l.rects[R_BUTTON + b].has(x, y) && button_enabled(m, b) {
            return HIT_BUTTON + b as i32;
        }
    }
    if m.page == PAGE_CHOOSE {
        for c in 0..CARDS {
            if l.rects[R_CARD + c].has(x, y) && card_enabled(m.flags, c as u8) {
                return HIT_CARD + c as i32;
            }
        }
    }
    if m.page != PAGE_ADJUST {
        return HIT_NONE;
    }
    if l.rects[R_BAR].has(x, y) {
        return HIT_BAR;
    }
    if !l.rects[R_LIST].has(x, y) {
        return HIT_NONE;
    }
    for (n, (r, o)) in rows.iter().zip(rects).enumerate() {
        if r.flags & ROW_OFF != 0 || !o.row.has(x, y) {
            continue;
        }
        if r.choices == 0 {
            return HIT_ROW + n as i32 * 8;
        }
        if o.control.has(x, y) {
            return HIT_ROW + n as i32 * 8 + part(&o.control, r.choices, x) as i32;
        }
    }
    HIT_NONE
}

/// The bar's thumb: its top and length on the track.
pub fn thumb(m: &SetupModel, l: &SetupLayout) -> (f32, f32) {
    let track = l.rects[R_BAR].y1 - l.rects[R_BAR].y0;
    if l.content_h <= l.view_h || track <= 0.0 {
        return (l.rects[R_BAR].y0, track.max(0.0));
    }
    let len = (track * l.view_h / l.content_h).max(24.0 * l.scale).min(track);
    let at = m.scroll / (l.content_h - l.view_h);
    (l.rects[R_BAR].y0 + (track - len) * at, len)
}

/// The pointer moved: what it is over, and the bar it holds.
pub fn motion(m: &mut SetupModel, l: &SetupLayout, rows: &[SetupRow], rects: &[SetupRowRects], x: f32, y: f32) {
    if m.pressed == HIT_BAR {
        let (_, len) = thumb(m, l);
        let travel = l.rects[R_BAR].y1 - l.rects[R_BAR].y0 - len;
        if travel > 0.0 {
            let at = (y - m.grab - l.rects[R_BAR].y0) / travel;
            m.scroll = clamp_scroll(at * (l.content_h - l.view_h), l);
        }
        return;
    }
    m.hover = hit(m, l, rows, rects, x, y);
}

/// A press of the left button. Cards and rows change at once; a button acts on its release.
pub fn press(m: &mut SetupModel, l: &SetupLayout, rows: &mut [SetupRow], rects: &[SetupRowRects], x: f32, y: f32) -> u8 {
    let h = hit(m, l, rows, rects, x, y);
    m.keys = 0;
    m.hover = h;
    m.pressed = h;
    if h == HIT_BAR {
        let (top, len) = thumb(m, l);
        m.grab = if y >= top && y < top + len { y - top } else { len * 0.5 };
        motion(m, l, rows, rects, x, y);
    } else if h >= HIT_ROW {
        let (n, choice) = ((h - HIT_ROW) as usize / 8, (h - HIT_ROW) as u8 % 8);
        m.focus = n as u32;
        let r = &mut rows[n];
        let want = if r.choices == 0 { 1 - r.value.min(1) } else { choice };
        return set(r, want);
    } else if (HIT_CARD..HIT_CARD + CARDS as i32).contains(&h) {
        m.focus = 0;
        return pick(m, h as u8);
    }
    ACT_NONE
}

fn set(r: &mut SetupRow, want: u8) -> u8 {
    if r.value == want {
        return ACT_NONE;
    }
    r.value = want;
    ACT_MOVED
}

fn pick(m: &mut SetupModel, card: u8) -> u8 {
    if m.card == card {
        return ACT_NONE;
    }
    m.card = card;
    ACT_MOVED
}

fn act(m: &SetupModel, button: usize) -> u8 {
    if button_enabled(m, button) { button as u8 + ACT_USE } else { ACT_NONE }
}

/// The left button let go: a button acts when it is still under the pointer.
pub fn release(m: &mut SetupModel, l: &SetupLayout, rows: &[SetupRow], rects: &[SetupRowRects], x: f32, y: f32) -> u8 {
    let was = core::mem::replace(&mut m.pressed, HIT_NONE);
    m.hover = hit(m, l, rows, rects, x, y);
    if (HIT_BUTTON..HIT_BUTTON + BUTTONS as i32).contains(&was) && m.hover == was { act(m, (was - HIT_BUTTON) as usize) } else { ACT_NONE }
}

/// The wheel: `dy` notches, up is positive.
pub fn wheel(m: &mut SetupModel, l: &SetupLayout, dy: f32) {
    if m.page == PAGE_ADJUST && m.pressed != HIT_BAR {
        m.scroll = clamp_scroll(m.scroll - dy * 60.0 * l.scale, l);
    }
}

/// A key. Tab goes round every stop, the arrows move among cards, rows and buttons, Enter and Space press, Escape
/// leaves the page by its harmless answer.
pub fn key(m: &mut SetupModel, l: &SetupLayout, rows: &mut [SetupRow], rects: &[SetupRowRects], sdl: u32, shift: bool) -> u8 {
    m.pressed = HIT_NONE;
    if sdl == KEY_ESCAPE {
        return match m.page {
            PAGE_CHOOSE => ACT_SKIP,
            PAGE_ADJUST => ACT_BACK,
            _ => ACT_LATER,
        };
    }
    m.keys = 1;
    let button = focused_button(m, rows);
    let count = stops(m, rows);
    let answer = match sdl {
        KEY_TAB => {
            m.focus = step_focus(m.focus, count, shift);
            ACT_NONE
        }
        KEY_UP | KEY_DOWN if m.page == PAGE_CHOOSE && button.is_none() => pick(m, next_card(m, sdl == KEY_UP)),
        KEY_UP | KEY_DOWN => {
            // Stops at the ends: an arrow held down does not come round again.
            let up = sdl == KEY_UP;
            if (up && m.focus > 0) || (!up && m.focus + 1 < count) {
                m.focus = step_focus(m.focus, count, up);
            }
            ACT_NONE
        }
        KEY_LEFT | KEY_RIGHT if m.page == PAGE_ADJUST && button.is_none() => match rows.get_mut(m.focus as usize) {
            Some(r) if r.flags & ROW_OFF == 0 => {
                let last = r.choices.max(2) - 1;
                let v = r.value.min(last);
                set(r, if sdl == KEY_LEFT { v.saturating_sub(1) } else { (v + 1).min(last) })
            }
            _ => ACT_NONE,
        },
        // The first button of a page stands furthest right, so the arrow that points at the next one is the left one.
        KEY_LEFT | KEY_RIGHT if button.is_some() => {
            let first = count - if m.page == PAGE_CHOOSE { 3 } else { 2 };
            if sdl == KEY_LEFT && m.focus + 1 < count {
                m.focus += 1;
            } else if sdl == KEY_RIGHT && m.focus > first {
                m.focus -= 1;
            }
            ACT_NONE
        }
        KEY_RETURN | KEY_KP_ENTER | KEY_SPACE => match button {
            Some(b) => act(m, b),
            None if m.page == PAGE_CHOOSE && sdl != KEY_SPACE => act(m, USE),
            None => match rows.get_mut(m.focus as usize) {
                Some(r) if m.page == PAGE_ADJUST && r.flags & ROW_OFF == 0 => {
                    let n = r.choices.max(2);
                    set(r, (r.value.min(n - 1) + 1) % n)
                }
                _ => ACT_NONE,
            },
        },
        _ => ACT_NONE,
    };
    if m.page == PAGE_ADJUST {
        reveal(m, l, rects);
    }
    answer
}

/// The next card up or down that can be picked; from none, the first in that direction. The ends stop it.
fn next_card(m: &SetupModel, up: bool) -> u8 {
    let step = if up { -1 } else { 1 };
    let mut c = match m.card {
        CARD_NONE => if up { CARDS as i32 } else { -1 },
        card => card as i32,
    };
    loop {
        c += step;
        if !(0..CARDS as i32).contains(&c) {
            return m.card;
        }
        if card_enabled(m.flags, c as u8) {
            return c as u8;
        }
    }
}

/// Scrolls the focused row, and the title above it, into view.
fn reveal(m: &mut SetupModel, l: &SetupLayout, rects: &[SetupRowRects]) {
    let Some(o) = rects.get(m.focus as usize) else { return };
    let list = &l.rects[R_LIST];
    let top = if o.section.y1 > o.section.y0 { o.section.y0 } else { o.row.y0 };
    if top < list.y0 {
        m.scroll = clamp_scroll(m.scroll - (list.y0 - top), l);
    } else if o.row.y1 > list.y1 {
        m.scroll = clamp_scroll(m.scroll + (o.row.y1 - list.y1), l);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1280x720 screen at scale 1, with lines and buttons as the shipped face measures them.
    fn screen() -> SetupIn {
        SetupIn {
            vw: 1280.0,
            vh: 720.0,
            scale: 1.0,
            body_h: 16.0,
            small_h: 14.0,
            title_h: 21.0,
            intro_lines: 1,
            note_lines: 1,
            card_lines: [2; CARDS],
            buttons_w: [100.0; BUTTONS],
        }
    }

    struct Win {
        m: SetupModel,
        i: SetupIn,
        rows: Vec<SetupRow>,
        rects: Vec<SetupRowRects>,
        l: SetupLayout,
    }

    impl Win {
        fn new(m: SetupModel, rows: Vec<SetupRow>) -> Win {
            let rects = vec![SetupRowRects::default(); rows.len()];
            let mut w = Win { m, i: screen(), rows, rects, l: SetupLayout::default() };
            w.lay();
            w
        }

        fn lay(&mut self) {
            self.l = layout(&mut self.m, &self.i, &self.rows, &mut self.rects);
        }

        fn key(&mut self, sdl: u32) -> u8 {
            let a = key(&mut self.m, &self.l, &mut self.rows, &self.rects, sdl, false);
            self.lay();
            a
        }

        fn click(&mut self, r: RectF) -> (u8, u8) {
            let (x, y) = ((r.x0 + r.x1) * 0.5, (r.y0 + r.y1) * 0.5);
            let down = press(&mut self.m, &self.l, &mut self.rows, &self.rects, x, y);
            (down, release(&mut self.m, &self.l, &self.rows, &self.rects, x, y))
        }
    }

    fn switches(n: usize) -> Vec<SetupRow> {
        vec![SetupRow { help_lines: 1, ..SetupRow::default() }; n]
    }

    #[test]
    fn a_new_player_starts_on_recommended_and_enter_takes_it() {
        let mut w = Win::new(open(true, false), vec![]);
        assert_eq!(w.m.card, CARD_RECOMMENDED);
        assert_eq!(w.key(KEY_RETURN), ACT_USE);
        assert_eq!(w.key(KEY_ESCAPE), ACT_SKIP);
    }

    #[test]
    fn a_player_with_a_setup_starts_on_none_and_cannot_use_none() {
        let mut w = Win::new(open(false, false), vec![]);
        assert_eq!(w.m.card, CARD_NONE);
        assert_eq!(w.key(KEY_RETURN), ACT_NONE);
        assert_eq!(w.click(w.l.rects[R_BUTTON + USE]), (ACT_NONE, ACT_NONE));
        assert_eq!(w.click(w.l.rects[R_BUTTON + ADJUST]), (ACT_NONE, ACT_ADJUST));
        assert_eq!(w.click(w.l.rects[R_BUTTON + SKIP]), (ACT_NONE, ACT_SKIP));
        assert_eq!(w.click(w.l.rects[R_CARD + 4]), (ACT_MOVED, ACT_NONE));
        assert_eq!((w.m.card, w.key(KEY_RETURN)), (CARD_EVERYTHING, ACT_USE));
    }

    #[test]
    fn without_a_graphics_card_only_the_two_setups_without_graphics_are_left() {
        let mut w = Win::new(open(true, true), vec![]);
        assert_eq!(w.m.card, CARD_WINDOWS);
        assert_eq!(w.click(w.l.rects[R_CARD + 3]), (ACT_NONE, ACT_NONE));
        assert_eq!((w.key(KEY_DOWN), w.m.card), (ACT_NONE, CARD_WINDOWS));
        assert_eq!((w.key(KEY_UP), w.m.card), (ACT_MOVED, CARD_FIXES));
        assert_eq!((w.key(KEY_UP), w.m.card), (ACT_NONE, CARD_FIXES));
        let none = Win::new(open(false, true), vec![]);
        assert_eq!((next_card(&none.m, false), next_card(&none.m, true)), (CARD_FIXES, CARD_WINDOWS));
    }

    #[test]
    fn tab_goes_round_cards_and_buttons_and_the_arrows_follow_the_screen() {
        let mut w = Win::new(open(true, false), vec![]);
        let mut seen = vec![];
        for _ in 0..4 {
            w.key(KEY_TAB);
            seen.push(focus_rect(&w.m, &w.rows));
        }
        assert_eq!(seen, [8, 9, 10, -1]);
        w.key(KEY_TAB);
        assert_eq!((w.key(KEY_LEFT), focus_rect(&w.m, &w.rows)), (ACT_NONE, 9));
        assert_eq!(w.key(KEY_SPACE), ACT_ADJUST);
        w.key(KEY_RIGHT);
        w.key(KEY_RIGHT);
        assert_eq!(focus_rect(&w.m, &w.rows), 8);
        let r = &w.l.rects;
        assert!(r[R_BUTTON + SKIP].x1 < r[R_BUTTON + ADJUST].x0 && r[R_BUTTON + ADJUST].x1 < r[R_BUTTON + USE].x0);
    }

    #[test]
    fn the_first_page_fits_every_screen_the_game_runs_on() {
        for (vw, vh) in [(1024.0, 768.0), (1280.0, 720.0), (1920.0, 1080.0), (2560.0, 1080.0), (3840.0, 2160.0)] {
            for gui in [1.0, 1.5, 2.0, 4.0] {
                let s = fit_scale(vw, vh, gui);
                let i = SetupIn {
                    vw, vh, scale: s, body_h: 16.0 * s, small_h: 14.0 * s, title_h: 21.0 * s,
                    intro_lines: 2, note_lines: 2, buttons_w: [100.0 * s; BUTTONS], ..screen()
                };
                let l = layout(&mut open(true, false), &i, &[], &mut []);
                let r = &l.rects;
                assert!(r[R_WINDOW].x0 >= 0.0 && r[R_WINDOW].y0 >= 0.0 && r[R_WINDOW].x1 <= vw && r[R_WINDOW].y1 <= vh, "{vw}x{vh} at {gui}");
                assert!(r[R_CARD + 4].y1 <= r[R_NOTE].y0 + 1.0, "{vw}x{vh} at {gui}: {:?} over {:?}", r[R_CARD + 4], r[R_NOTE]);
                assert!((0..4).all(|c| r[R_CARD + c].y1 < r[R_CARD + c + 1].y0));
            }
        }
        let i = SetupIn { card_lines: [1, 1, 2, 2, 1], ..screen() };
        let r = layout(&mut open(true, false), &i, &[], &mut []).rects;
        assert!((0.0..=GAP + 1.0).contains(&(r[R_NOTE].y0 - r[R_CARD + 4].y1)), "short cards leave no hole: {:?} over {:?}", r[R_CARD + 4], r[R_NOTE]);
        assert_eq!((fit_scale(1280.0, 720.0, 1.0), fit_scale(1280.0, 720.0, 2.0), fit_scale(3840.0, 2160.0, 2.0)), (1.0, 1.125, 2.0));
        assert_eq!(fit_scale(1920.0, 1080.0, f32::NAN), 1.0);
    }

    #[test]
    fn a_switch_turns_by_click_and_key_and_a_row_of_choices_by_its_part() {
        let mut rows = switches(3);
        rows[1] = SetupRow { choices: 4, value: 2, help_lines: 1, choices_w: 240.0, flags: ROW_SECTION };
        rows[2].flags = ROW_OFF;
        let mut m = open(true, false);
        go(&mut m, PAGE_ADJUST);
        let mut w = Win::new(m, rows);
        assert_eq!(w.click(w.rects[0].row), (ACT_MOVED, ACT_NONE));
        assert_eq!(w.rows[0].value, 1);
        assert_eq!((w.key(KEY_LEFT), w.key(KEY_LEFT), w.rows[0].value), (ACT_MOVED, ACT_NONE, 0));
        assert_eq!((w.key(KEY_SPACE), w.rows[0].value), (ACT_MOVED, 1));

        let c = w.rects[1].control;
        assert_eq!(c.x1 - c.x0, 240.0);
        assert_eq!(press(&mut w.m, &w.l, &mut w.rows, &w.rects, c.x0 + 5.0, c.y0 + 2.0), ACT_MOVED);
        assert_eq!((w.rows[1].value, w.m.focus), (0, 1));
        assert_eq!(press(&mut w.m, &w.l, &mut w.rows, &w.rects, c.x1 - 5.0, c.y0 + 2.0), ACT_MOVED);
        assert_eq!((w.rows[1].value, w.key(KEY_RIGHT), w.key(KEY_RETURN), w.rows[1].value), (3, ACT_NONE, ACT_MOVED, 0));
        assert_eq!(press(&mut w.m, &w.l, &mut w.rows, &w.rects, w.rects[1].row.x0 + 5.0, c.y0 + 2.0), ACT_NONE);

        assert_eq!(w.click(w.rects[2].row), (ACT_NONE, ACT_NONE));
        w.m.focus = 2;
        assert_eq!((w.key(KEY_SPACE), w.key(KEY_RIGHT), w.rows[2].value), (ACT_NONE, ACT_NONE, 0));
        assert_eq!(w.key(KEY_ESCAPE), ACT_BACK);
    }

    #[test]
    fn a_long_list_scrolls_by_wheel_bar_and_focus_and_stays_inside() {
        let mut m = open(true, false);
        go(&mut m, PAGE_ADJUST);
        let mut w = Win::new(m, switches(30));
        let most = w.l.content_h - w.l.view_h;
        assert!(most > 0.0 && w.l.rects[R_BAR].x1 > w.l.rects[R_BAR].x0);
        assert!(w.rects[0].row.x1 <= w.l.rects[R_BAR].x0);
        wheel(&mut w.m, &w.l, -1.0);
        assert_eq!(w.m.scroll, 60.0);
        wheel(&mut w.m, &w.l, 9.0);
        assert_eq!(w.m.scroll, 0.0);

        for n in 1..30 {
            w.key(KEY_DOWN);
            assert_eq!(w.m.focus, n);
            let (row, list) = (w.rects[n as usize].row, w.l.rects[R_LIST]);
            assert!(row.y0 >= list.y0 - 1.0 && row.y1 <= list.y1 + 1.0, "row {n}: {row:?} in {list:?}");
        }
        let bar = w.l.rects[R_BAR];
        press(&mut w.m, &w.l, &mut w.rows, &w.rects, bar.x0 + 2.0, bar.y0 + 1.0);
        assert_eq!(w.m.scroll, 0.0);
        motion(&mut w.m, &w.l, &w.rows, &w.rects, 0.0, 5000.0);
        assert_eq!(w.m.scroll, most);
        assert_eq!(release(&mut w.m, &w.l, &w.rows, &w.rects, 0.0, 5000.0), ACT_NONE);
        assert_eq!(w.m.pressed, HIT_NONE);
    }

    #[test]
    fn a_button_acts_on_its_release_and_not_when_the_pointer_left_it() {
        let mut m = open(true, false);
        go(&mut m, PAGE_RESTART);
        let mut w = Win::new(m, vec![]);
        assert_eq!(w.click(w.l.rects[R_BUTTON + QUIT]), (ACT_NONE, ACT_QUIT));
        let q = w.l.rects[R_BUTTON + QUIT];
        press(&mut w.m, &w.l, &mut w.rows, &w.rects, q.x0 + 2.0, q.y0 + 2.0);
        assert_eq!(release(&mut w.m, &w.l, &w.rows, &w.rects, q.x0 - 30.0, q.y0 + 2.0), ACT_NONE);
        assert_eq!((w.key(KEY_LEFT), w.key(KEY_RETURN), w.key(KEY_ESCAPE)), (ACT_NONE, ACT_LATER, ACT_LATER));
    }

    #[test]
    fn a_weak_graphics_card_is_offered_less_and_an_unknown_one_the_shipped_level() {
        const GIB: u64 = 1 << 30;
        assert_eq!([suggest_preset(2, 12 * GIB), suggest_preset(1, 8 * GIB), suggest_preset(0, 0)], [0, 0, 0]);
        assert_eq!([suggest_preset(3, 2 * GIB), suggest_preset(3, 4 * GIB), suggest_preset(3, 24 * GIB)], [1, 2, 2]);
        assert_eq!(suggest_preset(255, 0), 2);
    }

    #[test]
    fn the_window_waits_for_a_steady_main_menu() {
        let mut n = 0;
        for frame in 1..=20 {
            let (next, open) = opens(n, true, true);
            assert_eq!(open, frame == 20);
            n = next;
        }
        assert!(!opens(n, true, false).1 && opens(n, true, true).1);
        assert_eq!(opens(n, false, true), (0, false));
    }

    #[test]
    fn the_focus_never_leaves_its_stops() {
        for count in 0..6 {
            for cur in 0..8 {
                for back in [false, true] {
                    let r = step_focus(cur, count, back);
                    assert!(r < count.max(1), "{cur} of {count}");
                }
            }
        }
    }
}
