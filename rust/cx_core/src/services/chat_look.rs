//! The chat drawn as the game's own: where the stock window and its input line sit, which part of them the pointer is
//! on, folding the window into its bar, and which piece of the game's art covers which pixels. Lengths are the game's
//! GUI pixels until multiplied by the GUI scale; screen coordinates run down.

use crate::math::scalar::floor_f32;

/// The window over the input line, which sits over the quickbar.
const WINDOW_W: f32 = 720.0;
const WINDOW_H: f32 = 78.0;
const WINDOW_UP: f32 = 56.0;
/// The bar along the window's top that stretches and folds it.
const BAR_H: f32 = 12.0;
/// What a folded window shows of it: the input line covers its last line.
const FOLDED_H: f32 = 11.0;
const STRIP_H: f32 = 23.0;
const STRIP_UP: f32 = 33.0;
const BUTTON: Rect = Rect { x: 1.0, y: 3.0, w: 72.0, h: 17.0 };
const STRIP_TEXT_X: f32 = 78.0;
/// The strip's gold line along the bottom: the quickbar's ends, each side of its middle, darken it.
const STRIP_EDGE: f32 = 3.0;
const STRIP_EDGE_DARK: f32 = 0.55;
const QUICKBAR_W: f32 = 800.0;
/// The height of the game's chat text with its Large Font on.
const LARGE_TEXT: f32 = 16.0;
const PORTRAIT_H: f32 = 25.0;
/// The channel list: the space over the first row and in all, how far it reaches down over the strip's own line.
const LIST_W: f32 = 160.0;
const LIST_TOP: f32 = 2.0;
const LIST_SPARE: f32 = 8.0;
const LIST_DROP: f32 = 2.0;
/// The arrows' side and the scrollbar's width; the thumb and its track are inset by TRACK_INSET on each side.
const ARROW: f32 = 16.0;
const TRACK_INSET: f32 = 2.0;
const THUMB_CAP: f32 = 2.0;
const THUMB_MIN: f32 = 3.0;
/// The bar's cut corners: how far in the slope starts, and how far down it ends.
const CUT_W: f32 = 8.0;
const CUT_H: f32 = 4.0;
const TRIANGLE_W: f32 = 11.0;
const TRIANGLE_H: f32 = 7.0;
/// The saved height counts in hundreds of GUI pixels up from the bottom of the screen.
const HEIGHT_UNIT: f32 = 100.0;

/// Lengths the window's text and the channel list are laid out with, in screen pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sizes {
    pub bar: f32,
    /// The height of a folded window.
    pub folded: f32,
    pub strip: f32,
    /// The window's own height.
    pub window: f32,
    /// Where text starts from the window's left, and what it keeps free at the right.
    pub text_x: f32,
    pub text_end: f32,
    /// A portrait, measured from the left of the window and the top of its line.
    pub portrait_x: f32,
    pub portrait_y: f32,
    pub portrait_w: f32,
    pub portrait_h: f32,
    pub frame: f32,
    /// Space under a line, and under one with a portrait.
    pub line_gap: f32,
    pub portrait_gap: f32,
    pub bottom_pad: f32,
    pub scroll_w: f32,
    pub list_row: f32,
    /// Where a row's text starts from the strip's left.
    pub list_text: f32,
}

/// The lengths at a GUI scale, for chat text `text` GUI pixels high: 16, or 14 with the game's Large Font off.
pub fn sizes(scale: f32, text: f32) -> Sizes {
    let s = scale_of(scale);
    let text = text_of(text);
    Sizes {
        bar: px(BAR_H * s),
        folded: px(FOLDED_H * s),
        strip: px(STRIP_H * s),
        window: px(WINDOW_H * s),
        text_x: px(30.0 * s),
        text_end: px(20.0 * s),
        portrait_x: px(7.0 * s),
        portrait_y: px(px(text - PORTRAIT_H * 0.5) * s),   // the middle of two lines
        portrait_w: px(16.0 * s),
        portrait_h: px(PORTRAIT_H * s),
        frame: px(s).max(1.0),
        line_gap: px(s),
        portrait_gap: px(3.0 * s),
        bottom_pad: px(2.0 * s),
        scroll_w: px(ARROW * s),
        list_row: px(text * s),
        list_text: px(7.0 * s),
    }
}

/// The window height behind the game's saved one (in GUI pixels), 0 when it saved none.
pub fn saved_height(setting: f32) -> f32 {
    if setting.is_finite() && setting > 0.0 { (setting * HEIGHT_UNIT - WINDOW_UP).max(BAR_H) } else { 0.0 }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// To the nearest whole pixel.
fn px(v: f32) -> f32 {
    floor_f32(v + 0.5)
}

fn scale_of(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 { scale } else { 1.0 }
}

fn text_of(text: f32) -> f32 {
    if text.is_finite() && text > 0.0 { text } else { LARGE_TEXT }
}

/// Which window of the game's layout: the only one, or the talk and the log half of the split one.
pub const PANE_WHOLE: u32 = 0;
pub const PANE_LEFT: u32 = 1;
pub const PANE_RIGHT: u32 = 2;

/// The stock chat window on a screen. `height` is in GUI pixels, 0 for the default.
pub fn stock_window(screen: [f32; 2], scale: f32, pane: u32, height: f32) -> Rect {
    let s = scale_of(scale);
    let bottom = px(screen[1] - WINDOW_UP * s);
    let tall = if height.is_finite() && height > 0.0 {
        px(height * s)
    } else {
        px(WINDOW_H * s)
    };
    let h = tall.max(px(BAR_H * s)).min(bottom.max(1.0));
    let whole = px(WINDOW_W * s).min(screen[0]);
    let half = px(whole * 0.5);
    let (x, w) = match pane {
        PANE_LEFT => (0.0, half),
        PANE_RIGHT => (half, whole - half),
        _ => (0.0, whole),
    };
    Rect { x, y: bottom - h, w, h }
}

/// The stock input line on a screen: its whole width, between the chat window and the quickbar.
pub fn stock_strip(screen: [f32; 2], scale: f32) -> Rect {
    let s = scale_of(scale);
    let top = px(screen[1] - (STRIP_UP + STRIP_H) * s);
    Rect { x: 0.0, y: top, w: screen[0], h: px(screen[1] - STRIP_UP * s) - top }
}

/// Where the pieces of an input line lie. The handles are empty on a line that cannot be moved.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StripParts {
    pub button: Rect,
    /// Moves the line.
    pub handle: Rect,
    /// Changes its width.
    pub edge: Rect,
    pub text_x0: f32,
    pub text_x1: f32,
    pub text_y: f32,
    /// The top left corner of the button's label.
    pub label_x: f32,
    pub label_y: f32,
}

/// Part of an input line under the pointer (stable FFI ints).
pub const ZONE_NONE: u32 = 0;
pub const ZONE_BUTTON: u32 = 1;
pub const ZONE_FIELD: u32 = 2;
pub const ZONE_MOVE: u32 = 3;
pub const ZONE_WIDTH: u32 = 4;

/// Lays the input line's pieces into `strip`; `text` is the height of the game's chat text in GUI pixels.
pub fn strip_parts(strip: &Rect, scale: f32, text: f32, movable: bool) -> StripParts {
    let s = scale_of(scale);
    let right = strip.x + strip.w;
    let (edge_w, handle_w) = if movable { (px(6.0 * s), px(18.0 * s)) } else { (0.0, 0.0) };
    let edge = Rect { x: right - edge_w, y: strip.y, w: edge_w, h: strip.h };
    let handle = Rect { x: edge.x - handle_w, y: strip.y, w: handle_w, h: strip.h };
    let text_x0 = strip.x + px(STRIP_TEXT_X * s);
    StripParts {
        button: Rect {
            x: strip.x + px(BUTTON.x * s),
            y: strip.y + px(BUTTON.y * s),
            w: px(BUTTON.w * s),
            h: px(BUTTON.h * s),
        },
        handle,
        edge,
        text_x0,
        text_x1: (handle.x - px(4.0 * s)).max(text_x0),
        label_x: strip.x + px(6.0 * s),
        text_y: strip.y + floor_f32(3.5 * s),
        label_y: strip.y + floor_f32((BUTTON.y + (BUTTON.h - text_of(text)) * 0.5) * s),
    }
}

/// The channel list of `rows` channels: up from the strip, or down where the screen ends above it.
pub fn list_rect(strip: &Rect, scale: f32, rows: u32) -> Rect {
    let s = scale_of(scale);
    let h = px((LARGE_TEXT * rows as f32 + LIST_SPARE) * s);
    let up = strip.y + px(LIST_DROP * s) - h;
    Rect { x: strip.x + floor_f32(s), y: if up >= 0.0 { up } else { strip.y + strip.h }, w: px(LIST_W * s), h }
}

/// Top of the list's row `row`. The rows are as high as the text, the list always as for the larger one.
pub fn list_row_top(list: &Rect, scale: f32, text: f32, row: u32) -> f32 {
    let s = scale_of(scale);
    list.y + px(LIST_TOP * s) + row as f32 * px(text_of(text) * s)
}

/// Where the game puts its caret, a `|` of its font, for a pen `x`.
pub fn caret_x(x: f32, scale: f32) -> f32 {
    px(x - 1.0 / scale_of(scale))
}

/// The size letter of the portrait texture to draw `width` pixels wide, for one the game named with `given`: the
/// smallest that is not magnified. Only the two small sizes are swapped, the ones the game gives its chat.
pub fn portrait_letter(given: u8, width: f32) -> u8 {
    match given {
        b't' | b'T' | b's' | b'S' if width <= 16.0 => b't',
        b't' | b'T' | b's' | b'S' if width <= 32.0 => b's',
        b't' | b'T' | b's' | b'S' => b'm',
        _ => given,
    }
}

/// How much of `grow` pixels of new text at the end moves the text above it, for `content` pixels of text in a `view`
/// it fills from the top.
pub fn pushes(content: f32, view: f32, grow: f32) -> f32 {
    (content + grow - view).clamp(0.0, grow.max(0.0))
}

/// The piece of the input line at a point. The strip's height all belongs to the button left of the text, so a press
/// just past the button's outline still opens the list.
pub fn strip_zone(strip: &Rect, scale: f32, movable: bool, x: f32, y: f32) -> u32 {
    if !strip.has(x, y) {
        return ZONE_NONE;
    }
    let p = strip_parts(strip, scale, LARGE_TEXT, movable);
    if movable && p.edge.has(x, y) {
        ZONE_WIDTH
    } else if movable && p.handle.has(x, y) {
        ZONE_MOVE
    } else if x < p.button.x + p.button.w {
        ZONE_BUTTON
    } else {
        ZONE_FIELD
    }
}

/// A window's vertical extent and the height it unfolds to, 0 while it is not folded.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fold {
    pub y: f32,
    pub h: f32,
    pub open_h: f32,
}

/// A click on the bar: folds the window down to `folded_h`, its bottom still, or puts back the height it had. A window
/// dragged down to its bar by hand unfolds to `default_h`, and none unfolds past the top of the screen.
pub fn fold_toggle(f: &Fold, folded_h: f32, default_h: f32) -> Fold {
    let bottom = f.y + f.h;
    if f.open_h <= 0.0 && f.h > folded_h + 0.5 {
        return Fold { y: bottom - folded_h, h: folded_h, open_h: f.h };
    }
    let want = if f.open_h > folded_h + 0.5 { f.open_h } else { default_h };
    let h = want.max(folded_h).min(bottom.max(folded_h));
    Fold { y: bottom - h, h, open_h: 0.0 }
}

/// Top of the header over a window: above it, or where the screen ends there, under its bar.
pub fn header_top(window_y: f32, header_h: f32, bar_h: f32) -> f32 {
    if window_y >= header_h { window_y - header_h } else { window_y + bar_h }
}

/// Whether the header shows: from the pointer reaching the bar until it has left both, and through a drag.
pub fn header_shows(shown: bool, over_bar: bool, over_header: bool, dragging: bool) -> bool {
    dragging || over_bar || (shown && over_header)
}

/// Fields that say nothing about what the player chose: the channel last spoken on, and the anchor every save captures.
const OLD_IGNORED: [&str; 4] = ["sendch", "ap", "ax", "ay"];

/// What a first CX chat window saved before the game's layout was the default, for a player who never changed it.
const OLD_DEFAULT: [(&str, &str); 26] = [
    ("x", "60"),
    ("y", "40"),
    ("w", "520"),
    ("h", "300"),
    ("toggles", "7"),
    ("inputtop", "0"),
    ("anim", "1"),
    ("hold", "60"),
    ("fade", "6"),
    ("tau", "70"),
    ("outline", "0"),
    ("scale", "1"),
    ("tsfmt", "0"),
    ("tssrc", "0"),
    ("align", "0"),
    ("bgmode", "0"),
    ("bgopacity", "0.74"),
    ("bgangle", "90"),
    ("bgstart", "0"),
    ("bgend", "1"),
    ("autohide", "1"),
    ("autohideframe", "0"),
    ("locked", "0"),
    ("tellshere", "0"),
    ("t0.label", "All"),
    ("t0.mask", "ffffffff"),
];

/// What says where a window is and what it sends on, not how it is set up.
const PLACE: [&str; 8] = ["x", "y", "w", "h", "sendch", "ap", "ax", "ay"];

/// Whether two sets of saved windows, as `key=value` lines, are set up alike wherever the windows are.
pub fn same_setup(a: &str, b: &str) -> bool {
    fn fields(s: &str) -> impl Iterator<Item = (&str, &str)> {
        s.lines().filter_map(|l| l.split_once('=')).filter(|(k, _)| !PLACE.contains(&k.split_once('.').map_or(*k, |(_, f)| f)))
    }
    fields(a).count() == fields(b).count()
        && fields(a).all(|(k, v)| fields(b).any(|(l, w)| k == l && same_value(v, w)))
}

fn same_value(a: &str, b: &str) -> bool {
    match (a.parse::<f32>(), b.parse::<f32>()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Whether saved windows (`key=value` lines, keys as `w0.x`) are the one CX used to start with, unchanged. A second
/// window, a key it did not have, or a rectangle that is not all there is somebody's own layout.
pub fn is_old_default(saved: &str) -> bool {
    let mut rect = 0;
    for line in saved.lines().filter(|l| !l.is_empty()) {
        let Some((key, value)) = line.split_once('=') else { return false };
        let Some(field) = key.strip_prefix("w0.") else { return false };
        if OLD_IGNORED.contains(&field) {
            continue;
        }
        match OLD_DEFAULT.iter().find(|(k, _)| *k == field) {
            Some((_, was)) if same_value(value, was) => rect += matches!(field, "x" | "y" | "w" | "h") as u32,
            _ => return false,
        }
    }
    rect == 4
}

/// The game's sheets the stock chat is drawn from, in drawing order (stable FFI ints): `qb_but`, `gui_boxes_ingame`,
/// `gui_scrollbar`, `gui_chr_arrowbtn`, `gui_spl_btn_up`.
pub const SHEET_PROMPT: u32 = 0;
pub const SHEET_BOXES: u32 = 1;
pub const SHEET_THUMB: u32 = 2;
pub const SHEET_ARROWS: u32 = 3;
pub const SHEET_TRIANGLE: u32 = 4;

/// A piece of a sheet over a screen rect. `v0` belongs to `y0` and runs up from the sheet's bottom, so a UI mod's
/// larger sheet needs no other numbers. With `turned` set, `u` runs down the screen and `v` across it. `dark` is how
/// much darker than its sheet it draws, 0 for not at all.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ArtQuad {
    pub sheet: u32,
    pub turned: u32,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    pub dark: f32,
}

/// First columns of the boxes the stock chat uses in `gui_boxes_ingame`: each is an outline column, two fill columns
/// and an outline column again.
const BOX_BODY: f32 = 0.0;
const BOX_BAR: f32 = 4.0;
const BOX_CORNER: f32 = 8.0;
const BOX_BUTTON: f32 = 128.0;
const BOX_BUTTON_HOT: f32 = 132.0;
const BOX_LIST: f32 = 16.0;
const BOXES_W: f32 = 256.0;

/// Collects quads into a caller's buffer; `count` goes on past its end, so a short buffer shows.
struct Sink<'a> {
    out: &'a mut [ArtQuad],
    count: usize,
}

impl Sink<'_> {
    fn put(&mut self, q: ArtQuad) {
        if q.x1 <= q.x0 || q.y1 <= q.y0 {
            return;
        }
        if let Some(slot) = self.out.get_mut(self.count) {
            *slot = q;
        }
        self.count += 1;
    }

    /// One colour of a box: `column` 0 is the outline, 1 the fill.
    fn flat(&mut self, first: f32, column: f32, x0: f32, y0: f32, x1: f32, y1: f32) {
        let u = (first + if column == 0.0 { 0.5 } else { 2.0 }) / BOXES_W;
        // One texel, so no mip level mixes in the next column.
        self.put(ArtQuad { sheet: SHEET_BOXES, x0, y0, x1, y1, u0: u, v0: 0.5, u1: u, v1: 0.5, ..ArtQuad::default() });
    }

    fn boxed(&mut self, first: f32, r: &Rect, line: f32) {
        let (x1, y1) = (r.x + r.w, r.y + r.h);
        self.flat(first, 0.0, r.x, r.y, x1, r.y + line);
        self.flat(first, 0.0, r.x, y1 - line, x1, y1);
        self.flat(first, 0.0, r.x, r.y + line, r.x + line, y1 - line);
        self.flat(first, 0.0, x1 - line, r.y + line, x1, y1 - line);
        self.flat(first, 1.0, r.x + line, r.y + line, x1 - line, y1 - line);
    }
}

/// What a window in the game's look is drawn from, in screen pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowArt {
    pub rect: Rect,
    pub scale: f32,
    /// Height the input line takes of the window's bottom, 0 without one inside.
    pub strip_h: f32,
    /// Height of the text in sight and of all of it, and how far the view is from the top.
    pub view: f32,
    pub total: f32,
    pub top: f32,
}

/// Height of the bar on top of a window in the game's look.
pub fn bar_height(scale: f32) -> f32 {
    px(BAR_H * scale_of(scale))
}

/// The scrollbar's column in a window of the game's look, empty when the text area is too low for both arrows.
pub fn scroll_column(i: &WindowArt) -> Rect {
    let s = scale_of(i.scale);
    let (side, top) = (px(ARROW * s), i.rect.y + bar_height(s));
    let h = i.rect.y + i.rect.h - i.strip_h - top;
    if h < 2.0 * side {
        return Rect::default();
    }
    Rect { x: i.rect.x + i.rect.w - side, y: top, w: side, h }
}

/// Top and height of the scrollbar's thumb, sized and rounded as the game does; the whole track when all text is in
/// sight.
pub fn scroll_thumb(i: &WindowArt) -> [f32; 2] {
    let s = scale_of(i.scale);
    let c = scroll_column(i);
    if c.h <= 0.0 {
        return [0.0, 0.0];
    }
    let track = (c.h - 2.0 * c.w) / s;
    let seen = if i.total > i.view && i.total > 0.0 { i.view / i.total } else { 1.0 };
    let len = px(seen * track).max(THUMB_MIN).min(track.max(0.0));
    let range = i.total - i.view;
    let at = if range > 0.0 { (i.top / range).clamp(0.0, 1.0) } else { 0.0 };
    [c.y + c.w + px(px(at * (track - len)) * s), px(len * s)]
}

/// The most quads one window's art, one input line's or one list's takes.
pub const MAX_QUADS: usize = 192;
/// The most pieces of a scrollbar's thumb between its caps; a longer thumb has longer ones.
const THUMB_TILES: f32 = 160.0;

/// The window: its text area, its scrollbar, and the bar with its cut corners. Returns how many quads it takes.
pub fn window_art(i: &WindowArt, out: &mut [ArtQuad]) -> usize {
    let s = scale_of(i.scale);
    let line = px(s).max(1.0);
    let r = i.rect;
    let (right, bar) = (r.x + r.w, bar_height(s));
    let mut a = Sink { out, count: 0 };

    a.flat(BOX_BODY, 1.0, r.x, r.y + bar, right, r.y + r.h - i.strip_h);

    let c = scroll_column(i);
    if c.h > 0.0 {
        let (x0, x1) = (c.x + px(TRACK_INSET * s), right - px(TRACK_INSET * s));
        let (t0, t1) = (c.y + c.w, c.y + c.h - c.w);
        a.flat(BOX_BODY, 1.0, x0, t0, x1, t1);
        let arrow = |y0: f32, v0: f32| ArtQuad {
            sheet: SHEET_ARROWS, x0: c.x, y0, x1: right, y1: y0 + c.w, u0: 0.5, v0, u1: 1.0, v1: 1.0 - v0, ..ArtQuad::default()
        };
        a.put(arrow(c.y, 1.0));
        a.put(arrow(t1, 0.0));
        let [top, len] = scroll_thumb(i);
        let cap = px(THUMB_CAP * s).min(floor_f32(len * 0.5));
        let (from, to) = (top + cap, top + len - cap);
        let piece = |y0: f32, y1: f32, v0: f32, v1: f32| ArtQuad {
            sheet: SHEET_THUMB, x0, y0, x1, y1, u0: 0.125, v0, u1: 0.875, v1, ..ArtQuad::default()
        };
        a.put(piece(top, from, 1.0, 0.875));
        let tile = px(ARROW * s).max(floor_f32((to - from) / THUMB_TILES) + 1.0);
        let mut y = from;
        while y < to {
            let end = (y + tile).min(to);
            a.put(ArtQuad {
                sheet: SHEET_THUMB, turned: 1, x0, y0: y, x1, y1: end,
                u0: 0.0, v0: 0.125, u1: (end - y) / tile, v1: 0.875, ..ArtQuad::default()
            });
            y = end;
        }
        a.put(piece(to, top + len, 0.125, 0.0));
    }

    // Row by row down the slope of the cut corners, then the straight part.
    let row = |k: f32| r.y + px(k * s);
    let inset = |k: f32| px((CUT_W - CUT_W / CUT_H * k) * s);
    let slope = inset(0.0) - inset(1.0);
    let top = inset(0.0) + slope;
    a.flat(BOX_CORNER, 0.0, r.x + inset(0.0), r.y, r.x + top, r.y + line);
    a.flat(BOX_CORNER, 0.0, right - top, r.y, right - inset(0.0), r.y + line);
    a.flat(BOX_BAR, 0.0, r.x + top, r.y, right - top, r.y + line);
    let steps = CUT_H as u32;
    for k in 0..steps {
        let (y0, y1) = (r.y + line + px(k as f32 * s), r.y + line + px((k + 1) as f32 * s));
        let (out_x, in_x) = (inset((k + 1) as f32), inset(k as f32));
        a.flat(BOX_CORNER, 0.0, r.x + out_x, y0, r.x + in_x, y1);
        a.flat(BOX_CORNER, 0.0, right - in_x, y0, right - out_x, y1);
        a.flat(BOX_BAR, 1.0, r.x + in_x, y0, right - in_x, y1);
    }
    let (y0, y1) = (r.y + line + px(CUT_H * s), r.y + bar - line);
    a.flat(BOX_BAR, 0.0, r.x, y0, r.x + line, y1);
    a.flat(BOX_BAR, 0.0, right - line, y0, right, y1);
    a.flat(BOX_BAR, 1.0, r.x + line, y0, right - line, y1);
    a.flat(BOX_BAR, 0.0, r.x, y1, right, r.y + bar);

    let tx = r.x + px(r.w * 0.5 - 5.0 * s);
    a.put(ArtQuad {
        sheet: SHEET_TRIANGLE, x0: tx, y0: row(3.0), x1: tx + px(TRIANGLE_W * s), y1: row(3.0) + px(TRIANGLE_H * s),
        u0: 0.1875, v0: 0.75, u1: 0.875, v1: 0.3125, ..ArtQuad::default()
    });
    a.count
}

/// The input line: the prompt's black band between its two gold lines, and the channel button, lit under the pointer.
/// The game stretches the band 8400 GUI pixels wide and shows the part from 2920 on, and draws the quickbar's black,
/// see-through ends over its lower line: `over_quickbar` darkens it there.
pub fn strip_art(strip: &Rect, scale: f32, button_hot: bool, over_quickbar: bool, out: &mut [ArtQuad]) -> usize {
    let s = scale_of(scale);
    let u = |x: f32| (2920.0 + x / s) / 8400.0;
    let mut a = Sink { out, count: 0 };
    let v = |row: f32| 1.0 - row / 64.0;
    let piece = |x0: f32, x1: f32, y0: f32, y1: f32, row: [f32; 2], dark: f32| ArtQuad {
        sheet: SHEET_PROMPT, x0: strip.x + x0, y0, x1: strip.x + x1, y1, u0: u(x0), v0: v(row[0]), u1: u(x1), v1: v(row[1]), dark,
        ..ArtQuad::default()
    };
    let (end, edge) = (strip.y + strip.h, strip.y + strip.h - px(STRIP_EDGE * s));
    let side = if over_quickbar { px((strip.w - QUICKBAR_W * s) * 0.5).max(0.0) } else { 0.0 };
    let edge_rows = [STRIP_H - STRIP_EDGE, STRIP_H];
    a.put(piece(0.0, strip.w, strip.y, edge, [0.0, STRIP_H - STRIP_EDGE], 0.0));
    a.put(piece(0.0, side, edge, end, edge_rows, STRIP_EDGE_DARK));
    a.put(piece(side, strip.w - side, edge, end, edge_rows, 0.0));
    a.put(piece(strip.w - side, strip.w, edge, end, edge_rows, STRIP_EDGE_DARK));
    let button = strip_parts(strip, s, LARGE_TEXT, false).button;
    a.boxed(if button_hot { BOX_BUTTON_HOT } else { BOX_BUTTON }, &button, px(s).max(1.0));
    a.count
}

/// The opened channel list's plate.
pub fn list_art(rect: &Rect, scale: f32, out: &mut [ArtQuad]) -> usize {
    let mut a = Sink { out, count: 0 };
    a.boxed(BOX_LIST, rect, px(scale_of(scale)).max(1.0));
    a.count
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use alloc::vec::Vec;

    // Expected places are read off screenshots of the stock chat at 1920x1080, GUI scale 1.
    const HD: [f32; 2] = [1920.0, 1080.0];

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn the_window_and_its_input_line_sit_where_the_game_puts_them() {
        assert_eq!(stock_window(HD, 1.0, PANE_WHOLE, 0.0), rect(0.0, 946.0, 720.0, 78.0));
        assert_eq!(stock_strip(HD, 1.0), rect(0.0, 1024.0, 1920.0, 23.0));
        assert_eq!(stock_window(HD, 1.0, PANE_LEFT, 0.0), rect(0.0, 946.0, 360.0, 78.0));
        assert_eq!(stock_window(HD, 1.0, PANE_RIGHT, 0.0), rect(360.0, 946.0, 360.0, 78.0));
    }

    #[test]
    fn everything_grows_with_the_gui_scale_and_stays_on_the_screen() {
        assert_eq!(stock_window(HD, 2.0, PANE_WHOLE, 0.0), rect(0.0, 812.0, 1440.0, 156.0));
        assert_eq!(stock_strip(HD, 2.0), rect(0.0, 968.0, 1920.0, 46.0));
        let small = stock_window([1280.0, 720.0], 2.0, PANE_WHOLE, 0.0);
        assert_eq!((small.x, small.w, small.y + small.h), (0.0, 1280.0, 608.0));
        let (l, r) = (stock_window([1280.0, 720.0], 2.0, PANE_LEFT, 0.0), stock_window([1280.0, 720.0], 2.0, PANE_RIGHT, 0.0));
        assert_eq!((l.w, r.x, r.x + r.w), (640.0, 640.0, 1280.0));
    }

    #[test]
    fn a_saved_height_moves_the_top_edge() {
        // 3.86: the top edge 386 pixels above the bottom of the screen.
        assert_eq!(stock_window(HD, 1.0, PANE_WHOLE, saved_height(3.86)), rect(0.0, 694.0, 720.0, 330.0));
        assert_eq!(stock_window(HD, 1.0, PANE_WHOLE, saved_height(0.2)).h, 12.0);
        assert_eq!(stock_window(HD, 1.0, PANE_WHOLE, saved_height(99.0)), rect(0.0, 0.0, 720.0, 1024.0));
        assert_eq!((saved_height(0.0), saved_height(-1.0), saved_height(f32::NAN)), (0.0, 0.0, 0.0));
        assert_eq!(stock_window(HD, 1.0, PANE_WHOLE, f32::NAN).h, 78.0);
    }

    #[test]
    fn two_lines_of_talk_fill_the_text_area_as_in_the_game() {
        // A portrait's frame spans x 6 to 24; two lines of 16 with a gap of 3 and one of 1 with a gap of 1, and 2 below.
        let z = sizes(1.0, 16.0);
        assert_eq!((z.portrait_x - z.frame, z.portrait_x + z.portrait_w + z.frame), (6.0, 24.0));
        assert_eq!((z.portrait_h + 2.0 * z.frame, z.text_x), (27.0, 30.0));
        assert_eq!(z.bar + (16.0 + z.line_gap) + (32.0 + z.portrait_gap) + z.bottom_pad, 66.0);
        assert_eq!((sizes(2.0, 16.0).strip, sizes(2.0, 16.0).window, sizes(0.0, 0.0)), (46.0, 156.0, z));
        assert_eq!([1.0, 1.5, 2.0].map(|s| sizes(s, 16.0).portrait_y), [4.0, 6.0, 8.0]);
        // With the Large Font off a portrait is 2 px under the top of its two lines of 14.
        assert_eq!((sizes(1.0, 14.0).portrait_y, sizes(1.0, 14.0).list_row), (2.0, 14.0));
    }

    #[test]
    fn the_channel_list_sits_on_the_strip_as_in_the_game() {
        // Five channels, as measured on the stock chat: x 1 to 160 and y 938 to 1025 at scale 1, y 867 to 998 at 1.5.
        let one = list_rect(&stock_strip(HD, 1.0), 1.0, 5);
        assert_eq!(one, rect(1.0, 938.0, 160.0, 88.0));
        assert_eq!(list_rect(&stock_strip(HD, 1.5), 1.5, 5), rect(1.0, 867.0, 240.0, 132.0));
        assert_eq!([0, 4].map(|k| list_row_top(&one, 1.0, 16.0, k)), [940.0, 1004.0]);
        assert_eq!([0, 4].map(|k| list_row_top(&one, 1.0, 14.0, k)), [940.0, 996.0]);
        assert_eq!(list_rect(&rect(50.0, 40.0, 400.0, 23.0), 1.0, 5), rect(51.0, 63.0, 160.0, 88.0), "no room above: down");
    }

    #[test]
    fn the_label_starts_where_the_game_has_it() {
        let at = |s: f32, text: f32| {
            let r = stock_strip(HD, s);
            let p = strip_parts(&r, s, text, false);
            (p.label_x, p.label_y - r.y, p.text_y - r.y)
        };
        assert_eq!([1.0, 1.5, 2.0].map(|s| at(s, 16.0)), [(6.0, 3.0, 3.0), (9.0, 5.0, 5.0), (12.0, 7.0, 7.0)]);
        assert_eq!(at(1.0, 14.0), (6.0, 4.0, 3.0), "the smaller label is in the middle of its button");
    }

    #[test]
    fn the_caret_stands_where_the_game_has_it() {
        // Measured with nothing typed, where the text starts at 78 GUI pixels.
        assert_eq!([1.0, 1.5, 2.0, 3.0].map(|s| caret_x(78.0 * s, s)), [77.0, 116.0, 156.0, 234.0]);
    }

    #[test]
    fn the_art_of_a_window_as_tall_as_the_screen_fits() {
        let count = |h: f32, scale: f32| {
            let i = WindowArt { rect: rect(0.0, 0.0, 720.0, h), scale, strip_h: 0.0, view: h - 12.0, total: h - 11.0, top: 0.0 };
            window_art(&i, &mut [])
        };
        assert!(count(2160.0, 1.0) > 100, "a thumb in pieces of 16 px");
        for h in [78.0, 1080.0, 2160.0, 4320.0, 20000.0] {
            for s in [0.5, 1.0, 1.5, 3.0] {
                assert!(count(h, s) <= MAX_QUADS, "{h} px at {s}: {}", count(h, s));
            }
        }
    }

    #[test]
    fn a_portrait_is_the_smallest_size_that_is_not_magnified() {
        assert_eq!([16.0, 24.0, 32.0, 48.0, 200.0].map(|w| portrait_letter(b't', w)), *b"tssmm");
        assert_eq!([b'm', b'l', b'h', b'_'].map(|g| portrait_letter(g, 16.0)), *b"mlh_", "a larger one stays");
    }

    #[test]
    fn new_text_moves_the_old_only_once_the_view_is_full() {
        assert_eq!([pushes(20.0, 66.0, 17.0), pushes(60.0, 66.0, 17.0), pushes(66.0, 66.0, 17.0), pushes(300.0, 66.0, 17.0)], [0.0, 11.0, 17.0, 17.0]);
    }

    #[test]
    fn the_input_line_splits_into_button_field_and_handles() {
        let strip = stock_strip(HD, 1.0);
        let fixed = strip_parts(&strip, 1.0, 16.0, false);
        assert_eq!(fixed.button, rect(1.0, 1027.0, 72.0, 17.0));
        assert_eq!(fixed.text_x0, 78.0);
        let at = |x: f32, movable: bool| strip_zone(&strip, 1.0, movable, x, 1035.0);
        assert_eq!((at(0.0, false), at(40.0, false), at(76.0, false), at(1919.0, false)), (ZONE_BUTTON, ZONE_BUTTON, ZONE_FIELD, ZONE_FIELD));
        assert_eq!((at(1919.0, true), at(1905.0, true), at(1800.0, true)), (ZONE_WIDTH, ZONE_MOVE, ZONE_FIELD));
        assert_eq!(strip_zone(&strip, 1.0, true, 300.0, 1023.0), ZONE_NONE);
        assert_eq!(strip_zone(&strip, 1.0, true, 300.0, 1047.0), ZONE_NONE);
    }

    #[test]
    fn a_click_on_the_bar_folds_and_a_second_unfolds() {
        let low = sizes(1.0, 16.0).folded;
        let open = Fold { y: 800.0, h: 224.0, open_h: 0.0 };
        let folded = fold_toggle(&open, low, 78.0);
        assert_eq!(folded, Fold { y: 1013.0, h: 11.0, open_h: 224.0 });
        assert_eq!(fold_toggle(&folded, low, 78.0), open);
        let dragged_shut = Fold { y: 1013.0, h: 11.0, open_h: 0.0 };
        assert_eq!(fold_toggle(&dragged_shut, low, 78.0), Fold { y: 946.0, h: 78.0, open_h: 0.0 });
        let near_top = Fold { y: 31.0, h: 11.0, open_h: 200.0 };
        assert_eq!(fold_toggle(&near_top, low, 78.0), Fold { y: 0.0, h: 42.0, open_h: 0.0 });
    }

    #[test]
    fn the_header_shows_from_the_bar_until_the_pointer_leaves_both() {
        assert!(header_shows(false, true, false, false));
        assert!(!header_shows(false, false, true, false));
        assert!(header_shows(true, false, true, false));
        assert!(!header_shows(true, false, false, false));
        assert!(header_shows(false, false, false, true));
        assert_eq!(header_top(946.0, 28.0, 12.0), 918.0);
        assert_eq!(header_top(10.0, 28.0, 12.0), 22.0);
    }

    const SAVED: &str = "w0.x=60\nw0.y=40\nw0.w=520\nw0.h=300\nw0.toggles=7\nw0.inputtop=0\nw0.sendch=0\nw0.anim=1\nw0.hold=60\nw0.fade=6\nw0.tau=70\nw0.outline=0\nw0.scale=1\nw0.tsfmt=0\nw0.tssrc=0\nw0.align=0\nw0.bgmode=0\nw0.bgopacity=0.74\nw0.bgangle=90\nw0.bgstart=0\nw0.bgend=1\nw0.autohide=1\nw0.autohideframe=0\nw0.locked=0\nw0.tellshere=0\nw0.ap=topleft\nw0.ax=60\nw0.ay=40\nw0.t0.label=All\nw0.t0.mask=ffffffff\n";

    #[test]
    fn an_untouched_first_window_is_told_from_any_other() {
        assert!(is_old_default(SAVED));
        assert!(is_old_default(&SAVED.replace("sendch=0", "sendch=4")), "the channel last spoken on is no choice of layout");
        assert!(is_old_default("w0.x=60\nw0.y=40.0\nw0.w=520\nw0.h=300"), "an older file with fewer keys");
        for (was, now) in [
            ("w0.x=60", "w0.x=61"), ("w0.h=300", "w0.h=420"), ("toggles=7", "toggles=6"), ("bgopacity=0.74", "bgopacity=0.5"),
            ("label=All", "label=Everything"), ("mask=ffffffff", "mask=0000074f"), ("locked=0", "locked=1"), ("anim=1", "anim=0"),
        ] {
            assert!(!is_old_default(&SAVED.replace(was, now)), "{now} is a change");
        }
        for extra in ["w1.x=60", "w0.font=16", "w0.typeface=Arial", "w0.anchor=bottomleft", "w0.t1.label=Combat", "w0.t0.filter.1=ends:x", "junk"] {
            assert!(!is_old_default(&(String::from(SAVED) + extra)), "{extra} is a change");
        }
        assert!(!is_old_default(""));
        assert!(!is_old_default("w0.x=60\nw0.y=40"));
    }

    fn drawn(i: &WindowArt) -> Vec<ArtQuad> {
        let mut out = [ArtQuad::default(); 64];
        let n = window_art(i, &mut out);
        assert!(n <= 64);
        out[..n].to_vec()
    }

    fn idle() -> WindowArt {
        WindowArt { rect: stock_window(HD, 1.0, PANE_WHOLE, 0.0), scale: 1.0, strip_h: 0.0, view: 62.0, total: 100.0, top: 38.0 }
    }

    #[test]
    fn the_scrollbar_is_the_games() {
        let q = drawn(&idle());
        let arrows: Vec<_> = q.iter().filter(|q| q.sheet == SHEET_ARROWS).collect();
        assert_eq!((arrows[0].x0, arrows[0].y0, arrows[0].y1), (704.0, 958.0, 974.0));
        assert_eq!((arrows[1].x0, arrows[1].y0, arrows[1].y1), (704.0, 1008.0, 1024.0));
        assert_eq!((arrows[0].v0, arrows[1].v0), (1.0, 0.0), "the lower arrow is the upper one upside down");
        // 21 of the track's 34 pixels, resting on the lower arrow.
        assert_eq!(scroll_thumb(&idle()), [987.0, 21.0]);
        assert_eq!(scroll_thumb(&WindowArt { top: 0.0, ..idle() }), [974.0, 21.0]);
        assert_eq!(scroll_thumb(&WindowArt { total: 10.0, top: 0.0, ..idle() }), [974.0, 34.0], "all text in sight fills the track");
        assert_eq!(scroll_thumb(&WindowArt { total: 1.0e6, top: 1.0e6, ..idle() })[1], 3.0);
        let thumb: Vec<_> = q.iter().filter(|q| q.sheet == SHEET_THUMB).collect();
        assert_eq!((thumb.first().unwrap().y0, thumb.last().unwrap().y1), (987.0, 1008.0));
        assert!(thumb.windows(2).all(|p| p[0].y1 == p[1].y0), "no gap and no overlap down the thumb");
        assert_eq!((thumb[0].x0, thumb[0].x1), (706.0, 718.0));
        assert!(thumb[1..thumb.len() - 1].iter().all(|q| q.turned == 1 && q.v0 < q.v1), "lit from the right");
    }

    #[test]
    fn a_window_too_low_for_its_arrows_draws_none() {
        let folded = WindowArt { rect: rect(0.0, 1012.0, 720.0, 12.0), ..idle() };
        assert!(drawn(&folded).iter().all(|q| q.sheet != SHEET_ARROWS && q.sheet != SHEET_THUMB));
        assert_eq!(scroll_thumb(&folded), [0.0, 0.0]);
        assert!(drawn(&folded).iter().any(|q| q.sheet == SHEET_TRIANGLE), "the bar stays");
    }

    #[test]
    fn the_bar_has_cut_corners_and_a_triangle_in_the_middle() {
        let q = drawn(&idle());
        let covers = |x: f32, y: f32| q.iter().filter(|q| x >= q.x0 && x < q.x1 && y >= q.y0 && y < q.y1).count();
        assert_eq!((covers(300.5, 946.5), covers(715.5, 946.5), covers(715.5, 947.5)), (1, 0, 0));
        assert_eq!((covers(715.5, 948.5), covers(715.5, 949.5), covers(719.5, 952.5), covers(719.5, 957.5)), (1, 1, 1, 1));
        assert_eq!((covers(0.5, 946.5), covers(4.5, 948.5), covers(0.5, 952.5)), (0, 1, 1));
        let t = q.iter().find(|q| q.sheet == SHEET_TRIANGLE).unwrap();
        assert_eq!((t.x0, t.y0, t.x1, t.y1), (355.0, 949.0, 366.0, 956.0));
    }

    #[test]
    fn the_input_line_uses_the_part_of_the_band_the_game_shows() {
        let mut out = [ArtQuad::default(); 16];
        let n = strip_art(&stock_strip(HD, 1.0), 1.0, false, true, &mut out);
        assert_eq!(n, 9);
        assert_eq!((out[0].y0, out[0].y1, out[0].v0, out[0].v1), (1024.0, 1044.0, 1.0, 0.6875));
        // The stock chat's lower line is dim up to x 559 and from 1360 on, beside the quickbar's twelve buttons.
        let edge: Vec<_> = out[1..4].iter().map(|q| (q.x0, q.x1, q.dark)).collect();
        assert_eq!(edge, [(0.0, 560.0, 0.55), (560.0, 1360.0, 0.0), (1360.0, 1920.0, 0.55)]);
        assert!(out[1..4].iter().all(|q| (q.y0, q.y1, q.v0, q.v1) == (1044.0, 1047.0, 0.6875, 0.640625)));
        // The band's 128 columns: the screen's left edge falls in column 44, a 1920 pixel screen's right edge in 73.
        assert_eq!(((out[0].u0 * 128.0) as i32, (out[0].u1 * 128.0) as i32), (44, 73));
        assert!(out[4..n].iter().all(|q| q.sheet == SHEET_BOXES && q.x0 >= 1.0 && q.x1 <= 73.0 && q.y0 >= 1027.0 && q.y1 <= 1044.0));
        assert_eq!(strip_art(&stock_strip(HD, 1.0), 1.0, true, false, &mut out[..2]), 7, "a short buffer is told, not overrun");
        assert_eq!((out[1].x0, out[1].x1, out[1].dark), (0.0, 1920.0, 0.0), "a line that was moved is whole");
        assert_eq!(list_art(&rect(0.0, 900.0, 160.0, 88.0), 1.0, &mut out), 5);
    }

    #[test]
    fn a_layout_is_untouched_until_more_than_its_place_differs() {
        let game = "w0.x=0\nw0.y=946\nw0.look=game\nw0.pane=whole\nw0.t0.label=All\n";
        assert!(same_setup("w0.x=0\nw0.y=600\nw0.sendch=1\nw0.pane=whole\nw0.look=game\nw0.t0.label=All\n", game));
        assert!(!same_setup("w0.x=0\nw0.look=game\nw0.t0.label=All\n", game), "a moved window has no pane");
        assert!(!same_setup("w0.look=game\nw0.pane=whole\nw0.t0.label=Talk\n", game));
        assert!(!same_setup(&["w1.look=game\n", game].concat(), game));
        assert!(!same_setup("", game));
    }

}
