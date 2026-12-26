//! Flipbooks and flashes on NUI elements (`flip.<id>=<JSON>`, `docs/ui-policy-contract.md`): which frame shows a given
//! time after the value arrived, and how much of the flash is left.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::overlay::{number, object, paint, ranged, switch};
use crate::nui::cx_windows::JsonKind;
use crate::services::panels::PaintVal;

pub const MAX_FRAMES: usize = 32;
/// The longest texture resref.
pub const MAX_RESREF: usize = 16;
const DEFAULT_MS: u32 = 80;
const MAX_MS: f64 = 60_000.0;
const DEFAULT_FLASH_MS: f64 = 400.0;

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Flash {
    pub color: PaintVal,
    pub ms: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Flip {
    /// Each frame's resref and how long it shows.
    frames: Vec<(String, u32)>,
    total_ms: u64,
    start_ms: u64,
    looped: bool,
    hold: bool,
    pub tint: PaintVal,
    flash: Option<Flash>,
}

impl Flip {
    /// Reads a value that arrived at `now` (ms); the error is the reason `/policy` shows.
    pub fn parse(src: &str, now: u64) -> Result<Self, String> {
        let n = object(src)?;
        let mut frames: Vec<(String, u32)> = Vec::new();
        if let Some(v) = n.get_prop("frames") {
            let JsonKind::Arr(list) = &v.kind else {
                return Err(String::from("frames is an array of texture names"));
            };
            if list.is_empty() || list.len() > MAX_FRAMES {
                return Err(format!("frames holds 1 to {MAX_FRAMES} textures"));
            }
            for f in list {
                match &f.kind {
                    JsonKind::Str(s) if resref_ok(s) => frames.push((s.clone(), DEFAULT_MS)),
                    _ => return Err(format!("a frame is a texture name of 1 to {MAX_RESREF} letters, digits, _ or -")),
                }
            }
        }
        if let Some(v) = n.get_prop("ms") {
            let ms = |v| match number(src, v) {
                Some(f) if (1.0..=MAX_MS).contains(&f) => Ok(f as u32),
                _ => Err(format!("ms is a number from 1 to {MAX_MS}, or one for each frame")),
            };
            match &v.kind {
                JsonKind::Arr(list) => {
                    if list.len() != frames.len() {
                        return Err(format!("ms has {} entries for {} frames", list.len(), frames.len()));
                    }
                    for (f, v) in frames.iter_mut().zip(list) {
                        f.1 = ms(v)?;
                    }
                }
                _ => {
                    let each = ms(v)?;
                    for f in &mut frames {
                        f.1 = each;
                    }
                }
            }
        }
        let flash = match n.get_prop("flash") {
            None => None,
            Some(v) => {
                let raw = v.raw(src);
                let f = object(raw).map_err(|_| String::from("flash is an object"))?;
                Some(Flash {
                    color: paint(&f, "color")
                        .map_err(in_flash)?
                        .ok_or_else(|| String::from("flash.color is required"))?,
                    ms: ranged(raw, &f, "ms", 1.0, MAX_MS).map_err(in_flash)?.unwrap_or(DEFAULT_FLASH_MS) as u32,
                })
            }
        };
        if frames.is_empty() && flash.is_none() {
            return Err(String::from("neither frames nor flash"));
        }
        Ok(Self {
            total_ms: frames.iter().map(|f| u64::from(f.1)).sum(),
            frames,
            start_ms: now,
            looped: switch(src, &n, "loop", false)?,
            hold: switch(src, &n, "hold", false)?,
            tint: paint(&n, "tint")?.unwrap_or(PaintVal::literal(0xFFFF_FFFF)),
            flash,
        })
    }

    /// The texture showing at `now`, or `None` before the first frame there is and after the last.
    pub fn frame(&self, now: u64) -> Option<&str> {
        let mut t = now.saturating_sub(self.start_ms);
        if self.looped && self.total_ms > 0 {
            t %= self.total_ms;
        }
        for (name, ms) in &self.frames {
            if t < u64::from(*ms) {
                return Some(name);
            }
            t -= u64::from(*ms);
        }
        if self.hold { self.frames.last().map(|f| f.0.as_str()) } else { None }
    }

    /// The flash's colour and how strong it still is, above 0 to 1, or `None` once it has faded.
    pub fn flash(&self, now: u64) -> Option<(PaintVal, f32)> {
        let f = self.flash?;
        let t = now.saturating_sub(self.start_ms);
        (t < u64::from(f.ms)).then(|| (f.color, 1.0 - t as f32 / f.ms as f32))
    }
}

fn in_flash(why: String) -> String {
    format!("flash.{why}")
}

fn resref_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_RESREF && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_play_once_and_end() {
        let f = Flip::parse(r#"{"frames":["a","b"],"ms":100}"#, 1000).unwrap();
        assert_eq!(f.frame(1000), Some("a"));
        assert_eq!(f.frame(1099), Some("a"));
        assert_eq!(f.frame(1100), Some("b"));
        assert_eq!(f.frame(1200), None);
    }

    #[test]
    fn hold_keeps_the_last_frame_and_loop_starts_over() {
        let hold = Flip::parse(r#"{"frames":["a","b"],"hold":1}"#, 0).unwrap();
        assert_eq!(hold.frame(80), Some("b"));
        assert_eq!(hold.frame(99_999), Some("b"));
        let looped = Flip::parse(r#"{"frames":["a","b"],"loop":1}"#, 0).unwrap();
        assert_eq!(looped.frame(160), Some("a"));
        assert_eq!(looped.frame(240), Some("b"));
    }

    #[test]
    fn each_frame_may_have_its_own_time() {
        let f = Flip::parse(r#"{"frames":["a","b","c"],"ms":[10,200,30]}"#, 0).unwrap();
        assert_eq!((f.frame(9), f.frame(10), f.frame(209), f.frame(210)), (Some("a"), Some("b"), Some("b"), Some("c")));
    }

    #[test]
    fn a_flash_fades_once() {
        let f = Flip::parse(r##"{"flash":{"color":"#ffffff","ms":400}}"##, 0).unwrap();
        assert_eq!(f.frame(0), None);
        assert_eq!(f.flash(0), Some((PaintVal::literal(0xFFFF_FFFF), 1.0)));
        assert_eq!(f.flash(300).unwrap().1, 0.25);
        assert_eq!(f.flash(400), None);
    }

    #[test]
    fn a_bad_value_says_why() {
        let why = |s: &str| Flip::parse(s, 0).unwrap_err();
        assert_eq!(why("{}"), "neither frames nor flash");
        assert_eq!(why(r#"{"frames":["a","b"],"ms":[1]}"#), "ms has 1 entries for 2 frames");
        assert!(why(r#"{"frames":["far_too_long_resref"]}"#).starts_with("a frame is a texture name"));
        assert!(why(r#"{"frames":[]}"#).starts_with("frames holds 1 to 32"));
        assert!(why(r#"{"frames":["a"],"ms":0}"#).starts_with("ms is a number"));
        assert_eq!(why(r#"{"flash":{"ms":4}}"#), "flash.color is required");
        let many = format!(r#"{{"frames":[{}]}}"#, ["\"a\""; 33].join(","));
        assert!(why(&many).starts_with("frames holds"));
    }
}
