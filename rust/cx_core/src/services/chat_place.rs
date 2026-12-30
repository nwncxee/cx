//! Where the game has its chat: the stock windows and the input line on a screen, so CX's own can stand in their place,
//! and which saved chat windows are a default nobody changed. Lengths are the game's GUI pixels until multiplied by the
//! GUI scale; screen coordinates run down.

use crate::math::scalar::floor_f32;

/// The window over the input line, which sits over the quickbar.
const WINDOW_W: f32 = 720.0;
const WINDOW_H: f32 = 78.0;
const WINDOW_UP: f32 = 56.0;
/// The lowest the game lets the player drag it: the bar along its top.
const WINDOW_MIN: f32 = 12.0;
const STRIP_H: f32 = 23.0;
const STRIP_UP: f32 = 33.0;
/// The saved height counts in hundreds of GUI pixels up from the bottom of the screen.
const HEIGHT_UNIT: f32 = 100.0;
/// The parts of CX's input line that move it and that change its width, in screen pixels at scale 1.
const MOVE_W: f32 = 18.0;
const EDGE_W: f32 = 6.0;

/// The window height behind the game's saved one (in GUI pixels), 0 when it saved none.
pub fn saved_height(setting: f32) -> f32 {
    if setting.is_finite() && setting > 0.0 { (setting * HEIGHT_UNIT - WINDOW_UP).max(WINDOW_MIN) } else { 0.0 }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// To the nearest whole pixel.
fn px(v: f32) -> f32 {
    floor_f32(v + 0.5)
}

fn scale_of(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 { scale } else { 1.0 }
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
    let h = tall.max(px(WINDOW_MIN * s)).min(bottom.max(1.0));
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

/// The handles at the right end of an input line of its own.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StripHandles {
    /// Moves the line.
    pub grip: Rect,
    /// Changes its width.
    pub edge: Rect,
}

pub fn strip_handles(strip: &Rect, scale: f32) -> StripHandles {
    let s = scale_of(scale);
    let (grip_w, edge_w) = (px(MOVE_W * s), px(EDGE_W * s));
    let edge = Rect { x: strip.x + strip.w - edge_w, y: strip.y, w: edge_w, h: strip.h };
    StripHandles { grip: Rect { x: edge.x - grip_w, y: strip.y, w: grip_w, h: strip.h }, edge }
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

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;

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
    fn the_handles_end_the_input_line() {
        let line = rect(10.0, 1019.0, 720.0, 28.0);
        let h = strip_handles(&line, 1.0);
        assert_eq!((h.grip, h.edge), (rect(706.0, 1019.0, 18.0, 28.0), rect(724.0, 1019.0, 6.0, 28.0)));
        let h = strip_handles(&line, 1.5);
        assert_eq!((h.grip.w, h.edge.w, h.edge.x + h.edge.w), (27.0, 9.0, 730.0));
        assert_eq!(strip_handles(&line, f32::NAN), strip_handles(&line, 1.0));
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

    #[test]
    fn a_layout_is_untouched_until_more_than_its_place_differs() {
        let game = "w0.x=0\nw0.y=946\nw0.input=bar\nw0.pane=left\nw0.t0.label=All\n";
        assert!(same_setup("w0.x=0\nw0.y=600\nw0.sendch=1\nw0.pane=left\nw0.input=bar\nw0.t0.label=All\n", game));
        assert!(!same_setup("w0.x=0\nw0.input=bar\nw0.t0.label=All\n", game), "a moved window has no pane");
        assert!(!same_setup("w0.input=bar\nw0.pane=left\nw0.t0.label=Talk\n", game));
        assert!(!same_setup(&["w1.input=bar\n", game].concat(), game));
        assert!(!same_setup("", game));
    }
}
