//! Timers on NUI elements (`timer.<id>=<JSON>`, `docs/ui-policy-contract.md`): the value's fields, the time left on the
//! client's own clock, the text it shows and the shape of its sweep. A timer tells nobody when it ends: the server
//! owns expiry.

use alloc::format;
use alloc::string::String;
use core::fmt::Write;

use super::overlay::{TextBuf, object, paint, ranged, switch, text};
use crate::math::scalar::{cos_f32, sin_f32};
use crate::services::panels::PaintVal;

/// The longest time a timer takes: 366 days.
pub const MAX_MS: f64 = 31_622_400_000.0;
/// The longest prefix and suffix, and the longest text shown at 0, in bytes.
pub const MAX_AFFIX: usize = 32;
pub const MAX_DONE: usize = 64;
/// Room for the longest line: a prefix, `8784:00:00` and a suffix.
pub const LINE_BYTES: usize = 96;

const WHITE: PaintVal = PaintVal::literal(0xFFFF_FFFF);
const BAR_BACK: PaintVal = PaintVal::literal(0x0000_0080);
/// `@accent2`: its place in `CX.Ui.Role`.
const BAR_FILL: PaintVal = PaintVal::of_role(8, 0xFF);
const DEFAULT_BAR_PX: f32 = 4.0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Format {
    /// `m:ss`, `h:mm:ss` from an hour on.
    Clock,
    /// Whole seconds.
    Seconds,
    /// The largest unit alone: `45s`, `3m`, `2h`, `1d`.
    Short,
    None,
}

/// Where the text stands in the element, as the renderer reads it.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Centre = 0,
    Top = 1,
    Bottom = 2,
    Left = 3,
    Right = 4,
    TopLeft = 5,
    TopRight = 6,
    BottomLeft = 7,
    BottomRight = 8,
}

/// The bar along an element's top or bottom edge, as long as the share of time left.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Bar {
    pub color: PaintVal,
    pub back: PaintVal,
    pub h: f32,
    pub top: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Timer {
    left_ms: u64,
    total_ms: u64,
    start_ms: u64,
    format: Format,
    prefix: String,
    suffix: String,
    done: String,
    pub at: Place,
    pub size: f32,
    pub color: PaintVal,
    pub shadow: bool,
    pub sweep: Option<PaintVal>,
    pub bar: Option<Bar>,
    paused: bool,
    up: bool,
    hide: bool,
}

impl Timer {
    /// Reads a value that arrived at `now` (ms); the error is the reason `/policy` shows.
    pub fn parse(src: &str, now: u64) -> Result<Self, String> {
        let n = object(src)?;
        let left = ranged(src, &n, "left", 0.0, MAX_MS)?.ok_or_else(|| String::from("left is required"))? as u64;
        let total = ranged(src, &n, "total", 0.0, MAX_MS)?.unwrap_or(0.0) as u64;
        let format = match text(&n, "format", 16)? {
            "" | "clock" => Format::Clock,
            "seconds" => Format::Seconds,
            "short" => Format::Short,
            "none" => Format::None,
            _ => return Err(String::from("format is clock, seconds, short or none")),
        };
        let at = match text(&n, "at", 16)? {
            "" | "c" => Place::Centre,
            "t" => Place::Top,
            "b" => Place::Bottom,
            "l" => Place::Left,
            "r" => Place::Right,
            "tl" => Place::TopLeft,
            "tr" => Place::TopRight,
            "bl" => Place::BottomLeft,
            "br" => Place::BottomRight,
            _ => return Err(String::from("at is c, t, b, l, r, tl, tr, bl or br")),
        };
        let up = match text(&n, "count", 16)? {
            "" | "down" => false,
            "up" => true,
            _ => return Err(String::from("count is down or up")),
        };
        let bar = match n.get_prop("bar") {
            None => None,
            Some(b) => {
                let raw = b.raw(src);
                let b = object(raw).map_err(|_| String::from("bar is an object"))?;
                Some(Bar {
                    color: paint(&b, "color").map_err(in_bar)?.unwrap_or(BAR_FILL),
                    back: paint(&b, "back").map_err(in_bar)?.unwrap_or(BAR_BACK),
                    h: ranged(raw, &b, "h", 1.0, 64.0).map_err(in_bar)?.map_or(DEFAULT_BAR_PX, |h| h as f32),
                    top: match text(&b, "at", 16).map_err(in_bar)? {
                        "" | "b" => false,
                        "t" => true,
                        _ => return Err(String::from("bar.at is b or t")),
                    },
                })
            }
        };
        Ok(Self {
            left_ms: left,
            total_ms: if total == 0 { left } else { total },
            start_ms: now,
            format,
            prefix: String::from(text(&n, "prefix", MAX_AFFIX)?),
            suffix: String::from(text(&n, "suffix", MAX_AFFIX)?),
            done: String::from(text(&n, "done", MAX_DONE)?),
            at,
            size: ranged(src, &n, "size", 0.25, 8.0)?.unwrap_or(1.0) as f32,
            color: paint(&n, "color")?.unwrap_or(WHITE),
            shadow: switch(src, &n, "shadow", true)?,
            sweep: paint(&n, "sweep")?,
            bar,
            paused: switch(src, &n, "paused", false)?,
            up,
            hide: switch(src, &n, "hide", false)?,
        })
    }

    /// Milliseconds left at `now`.
    pub fn left(&self, now: u64) -> u64 {
        if self.paused {
            self.left_ms
        } else {
            self.left_ms.saturating_sub(now.saturating_sub(self.start_ms))
        }
    }

    /// The share of the whole time still left, 0 to 1. The whole is `total`, or what was left on arrival.
    pub fn share(&self, now: u64) -> f32 {
        if self.total_ms == 0 {
            return 0.0;
        }
        let s = self.left(now) as f64 / self.total_ms as f64;
        if s > 1.0 { 1.0 } else { s as f32 }
    }

    /// Is nothing drawn any more?
    pub fn hidden(&self, now: u64) -> bool {
        self.hide && self.left(now) == 0
    }

    /// The text at `now`; empty when it shows none.
    pub fn line(&self, now: u64) -> TextBuf<LINE_BYTES> {
        let mut out = TextBuf::new();
        // Every part is bounded by `parse`, so the line fits and no write fails.
        let _ = self.write_line(now, &mut out);
        out
    }

    fn write_line(&self, now: u64, out: &mut TextBuf<LINE_BYTES>) -> core::fmt::Result {
        let left = self.left(now);
        if left == 0 {
            if self.hide {
                return Ok(());
            }
            if !self.done.is_empty() {
                return out.write_str(&self.done);
            }
        }
        if self.format == Format::None {
            return Ok(());
        }
        // Time left rounds up, so 0 shows only once it is over; time passed rounds down for the same reason.
        let secs = if self.up {
            self.total_ms.saturating_sub(left) / 1000
        } else {
            left.div_ceil(1000)
        };
        out.write_str(&self.prefix)?;
        match self.format {
            Format::Clock if secs >= 3600 => write!(out, "{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)?,
            Format::Clock => write!(out, "{}:{:02}", secs / 60, secs % 60)?,
            Format::Seconds => write!(out, "{secs}")?,
            Format::Short => {
                let (n, unit) = short(secs, self.up);
                write!(out, "{n}{unit}")?;
            }
            Format::None => {}
        }
        out.write_str(&self.suffix)
    }
}

fn in_bar(why: String) -> String {
    format!("bar.{why}")
}

/// Seconds as one count of the largest unit that holds them, rounded the way the timer runs: `3541` left is `1h`.
fn short(secs: u64, up: bool) -> (u64, char) {
    let units = |size: u64| if up { secs / size } else { secs.div_ceil(size) };
    if secs < 60 {
        (secs, 's')
    } else if units(60) < 60 {
        (units(60), 'm')
    } else if units(3600) < 24 {
        (units(3600), 'h')
    } else {
        (units(86_400), 'd')
    }
}

/// The most points [`sweep`] writes: the centre, both ends of the arc and four corners.
pub const SWEEP_POINTS: usize = 7;

/// The shade over the share of time left, as a fan: the box's centre, then its outline clockwise from where the time
/// has got to round to twelve o'clock. Time passed clears it clockwise from the top. Answers how many points.
pub fn sweep(x: f32, y: f32, w: f32, h: f32, share: f32, out: &mut [[f32; 2]; SWEEP_POINTS]) -> usize {
    if share.is_nan() || share <= 0.0 || w <= 0.0 || h <= 0.0 {
        return 0;
    }
    let from = if share >= 1.0 { 0.0 } else { 1.0 - share };
    let (cx, cy) = (x + w * 0.5, y + h * 0.5);
    let on_edge = |turn: f32| {
        let a = turn * core::f32::consts::TAU;
        let (s, c) = (sin_f32(a), cos_f32(a));
        let (ax, ay) = (if s < 0.0 { -s } else { s }, if c < 0.0 { -c } else { c });
        let far = if ax > ay { ax } else { ay };
        [cx + s / far * w * 0.5, cy - c / far * h * 0.5]
    };
    out[0] = [cx, cy];
    out[1] = on_edge(from);
    let mut n = 2;
    let corners = [(0.125, [x + w, y]), (0.375, [x + w, y + h]), (0.625, [x, y + h]), (0.875, [x, y])];
    for (turn, p) in corners {
        if turn > from {
            out[n] = p;
            n += 1;
        }
    }
    out[n] = [cx, y];
    n + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(src: &str, at: u64) -> String {
        let t = Timer::parse(src, 1000).unwrap();
        String::from_utf8(t.line(1000 + at).as_bytes().to_vec()).unwrap()
    }

    #[test]
    fn a_clock_rounds_up_and_grows_hours() {
        assert_eq!(line(r#"{"left":65000}"#, 0), "1:05");
        assert_eq!(line(r#"{"left":65000}"#, 1), "1:05");
        assert_eq!(line(r#"{"left":65000}"#, 5000), "1:00");
        assert_eq!(line(r#"{"left":3600000}"#, 0), "1:00:00");
        assert_eq!(line(r#"{"left":3600000}"#, 1000), "59:59");
        assert_eq!(line(r#"{"left":1000}"#, 999), "0:01");
        assert_eq!(line(r#"{"left":1000}"#, 1000), "0:00");
    }

    #[test]
    fn seconds_and_short_round_up() {
        assert_eq!(line(r#"{"left":4200,"format":"seconds"}"#, 0), "5");
        assert_eq!(line(r#"{"left":45000,"format":"short"}"#, 0), "45s");
        assert_eq!(line(r#"{"left":121000,"format":"short"}"#, 0), "3m");
        assert_eq!(line(r#"{"left":3541000,"format":"short"}"#, 0), "1h");
        assert_eq!(line(r#"{"left":7200000,"format":"short"}"#, 0), "2h");
        assert_eq!(line(r#"{"left":86400000,"format":"short"}"#, 0), "1d");
    }

    #[test]
    fn done_replaces_the_whole_line_at_zero_and_hide_empties_it() {
        let src = r#"{"left":1000,"prefix":"in ","suffix":"!","done":"Ready"}"#;
        assert_eq!(line(src, 0), "in 0:01!");
        assert_eq!(line(src, 1000), "Ready");
        let hide = r#"{"left":1000,"done":"Ready","hide":true}"#;
        assert_eq!(line(hide, 5000), "");
        assert!(Timer::parse(hide, 0).unwrap().hidden(1000));
        assert_eq!(line(r#"{"left":1000,"format":"none","done":"Ready"}"#, 0), "");
        assert_eq!(line(r#"{"left":1000,"format":"none","done":"Ready"}"#, 1000), "Ready");
    }

    #[test]
    fn counting_up_shows_the_time_passed_and_stops_at_the_total() {
        let src = r#"{"left":60000,"total":90000,"count":"up"}"#;
        assert_eq!(line(src, 0), "0:30");
        assert_eq!(line(src, 1999), "0:31");
        assert_eq!(line(src, 500_000), "1:30");
    }

    #[test]
    fn a_paused_timer_stands_still() {
        let t = Timer::parse(r#"{"left":5000,"total":10000,"paused":true}"#, 0).unwrap();
        assert_eq!((t.left(9000), t.share(9000)), (5000, 0.5));
    }

    #[test]
    fn the_share_is_of_the_total_or_of_what_was_left_on_arrival() {
        let t = Timer::parse(r#"{"left":5000}"#, 0).unwrap();
        assert_eq!((t.share(0), t.share(2500), t.share(9000)), (1.0, 0.5, 0.0));
        let more = Timer::parse(r#"{"left":5000,"total":1000}"#, 0).unwrap();
        assert_eq!(more.share(0), 1.0);
        assert_eq!(Timer::parse(r#"{"left":0}"#, 0).unwrap().share(0), 0.0);
    }

    #[test]
    fn a_clock_that_runs_backwards_does_not_add_time() {
        assert_eq!(Timer::parse(r#"{"left":5000}"#, 1000).unwrap().left(10), 5000);
    }

    #[test]
    fn a_bad_value_says_which_field() {
        let why = |s: &str| Timer::parse(s, 0).unwrap_err();
        assert_eq!(why("5"), "not a JSON object");
        assert_eq!(why("{"), "not valid JSON");
        assert_eq!(why("{}"), "left is required");
        assert!(why(r#"{"left":-1}"#).starts_with("left is a number"));
        assert_eq!(why(r#"{"left":1,"format":"hex"}"#), "format is clock, seconds, short or none");
        assert_eq!(why(r#"{"left":1,"at":"middle"}"#), "at is c, t, b, l, r, tl, tr, bl or br");
        assert!(why(r#"{"left":1,"bar":{"color":"red"}}"#).starts_with("bar.color is a colour"));
        assert_eq!(why(r#"{"left":1,"bar":3}"#), "bar is an object");
    }

    #[test]
    fn a_bar_takes_its_own_fields() {
        let t = Timer::parse(r##"{"left":1,"bar":{"color":"#102030","h":6,"at":"t"}}"##, 0).unwrap();
        let bar = t.bar.unwrap();
        assert_eq!((bar.color, bar.h, bar.top), (PaintVal::literal(0x1020_30FF), 6.0, true));
        assert_eq!(bar.back, BAR_BACK);
    }

    #[test]
    fn the_longest_line_fits() {
        let affix = "x".repeat(MAX_AFFIX);
        let src = format!(r#"{{"left":31622400000,"prefix":"{affix}","suffix":"{affix}"}}"#);
        assert_eq!(line(&src, 0), format!("{affix}8784:00:00{affix}"));
    }

    fn near(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01
    }

    #[test]
    fn a_sweep_covers_the_box_then_clears_clockwise_from_the_top() {
        let mut p = [[0.0; 2]; SWEEP_POINTS];
        assert_eq!(sweep(0.0, 0.0, 20.0, 10.0, 1.0, &mut p), 7);
        assert!(near(p[1], [10.0, 0.0]) && near(p[2], [20.0, 0.0]) && near(p[6], [10.0, 0.0]));

        assert_eq!(sweep(0.0, 0.0, 20.0, 10.0, 0.5, &mut p), 5, "half: from the bottom up the left side");
        assert!(near(p[1], [10.0, 10.0]) && near(p[2], [0.0, 10.0]) && near(p[3], [0.0, 0.0]));

        assert_eq!(sweep(0.0, 0.0, 20.0, 10.0, 0.0, &mut p), 0);
    }
}
