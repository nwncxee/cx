//! Placing a model on the ground (`place.open=<JSON>`, `docs/ui-policy-contract.md`): the value's fields, where the ghost
//! stands and how it is turned, whether it is in range, and the text a click answers. The ghost itself is
//! `managed/Services/Place/PlaceGhost.cs`'s.

use alloc::format;
use alloc::string::String;
use core::fmt::Write;

use crate::nui::overlay::{TextBuf, number, object, ranged, text};

/// The longest model resref.
pub const MAX_RESREF: usize = 16;
/// The highest row an appearance names.
const MAX_ROW: f64 = 65_535.0;
const MIN_SCALE: f64 = 0.01;
const MAX_SCALE: f64 = 100.0;
const DEFAULT_SNAP: f64 = 15.0;
const MAX_RANGE: f64 = 1_000.0;
const MAX_COORD: f64 = 100_000.0;
/// What one wheel notch with shift lifts by, and the highest and lowest lift, in metres.
const LIFT_STEP: f64 = 0.05;
const MAX_LIFT: f64 = 50.0;
/// Room for the longest answer.
pub const LINE_BYTES: usize = 96;

/// What stands in as the ghost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Model {
    Resref(String),
    /// A row of `placeables.2da`.
    Appearance(u16),
}

/// Where the ghost stands: its feet with the lift added, and its turn in degrees, 0 up to 360.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Pose {
    pub at: [f64; 3],
    pub yaw: f64,
}

/// One placement, from `place.open` to its answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub model: Model,
    pub scale: f32,
    yaw: f64,
    snap: f64,
    /// Notches turned since the start, so many small steps add up without drift.
    turns: i32,
    lift: f64,
    range: Option<f64>,
    ground: Option<[f64; 3]>,
    player: Option<[f64; 3]>,
    /// The server named a start: it holds until the pointer moves away from `rest`.
    holding: bool,
    rest: Option<(i32, i32)>,
}

impl Placement {
    /// Reads a value; the error is the reason `/policy` shows.
    pub fn parse(src: &str) -> Result<Self, String> {
        let n = object(src)?;
        let name = text(&n, "model", MAX_RESREF)?;
        let model = match (n.get_prop("model").is_some(), n.get_prop("appearance")) {
            (true, Some(_)) => return Err(String::from("model and appearance are both given")),
            (false, None) => return Err(String::from("model or appearance is required")),
            (true, None) if resref_ok(name) => Model::Resref(name.to_ascii_lowercase()),
            (true, None) => return Err(format!("model is a name of 1 to {MAX_RESREF} letters, digits or _")),
            (false, Some(v)) => match number(src, v) {
                Some(f) if (0.0..=MAX_ROW).contains(&f) && f % 1.0 == 0.0 => Model::Appearance(f as u16),
                _ => return Err(format!("appearance is a whole number from 0 to {MAX_ROW}")),
            },
        };
        let coord = |name: &str| ranged(src, &n, name, -MAX_COORD, MAX_COORD);
        let ground = match (coord("x")?, coord("y")?, coord("z")?) {
            (Some(x), Some(y), Some(z)) => Some([x, y, z]),
            (None, None, None) => None,
            _ => return Err(String::from("x, y and z are given together")),
        };
        Ok(Self {
            model,
            scale: ranged(src, &n, "scale", MIN_SCALE, MAX_SCALE)?.unwrap_or(1.0) as f32,
            yaw: ranged(src, &n, "yaw", -360.0, 360.0)?.unwrap_or(0.0),
            snap: ranged(src, &n, "snap", 0.0, 180.0)?.unwrap_or(DEFAULT_SNAP),
            turns: 0,
            lift: ranged(src, &n, "lift", -MAX_LIFT, MAX_LIFT)?.unwrap_or(0.0),
            range: ranged(src, &n, "range", 0.0, MAX_RANGE)?,
            ground,
            player: None,
            holding: ground.is_some(),
            rest: None,
        })
    }

    /// Does the ghost follow the pointer, now at this pixel? Not while it holds the server's start.
    pub fn follows(&mut self, x: i32, y: i32) -> bool {
        if self.holding {
            let rest = *self.rest.get_or_insert((x, y));
            self.holding = rest == (x, y);
        }
        !self.holding
    }

    /// The ground under the pointer.
    pub fn move_to(&mut self, at: [f32; 3]) {
        if let Some(at) = finite(at) {
            self.ground = Some(at);
        }
    }

    /// Where the player stands: the range is measured from there.
    pub fn player_at(&mut self, at: [f32; 3]) {
        if let Some(at) = finite(at) {
            self.player = Some(at);
        }
    }

    /// Turns by `notches` steps of the snap angle, counter-clockwise seen from above when positive.
    pub fn turn(&mut self, notches: i32) {
        self.turns = self.turns.saturating_add(notches);
    }

    /// Lifts by `notches` steps of 5 cm, up to the ceiling.
    pub fn raise(&mut self, notches: i32) {
        let steps = round(self.lift / LIFT_STEP * 1000.0) as f64 / 1000.0 + f64::from(notches);
        self.lift = (steps * LIFT_STEP).clamp(-MAX_LIFT, MAX_LIFT);
    }

    /// Where the ghost stands, or `None` until it has a place.
    pub fn pose(&self) -> Option<Pose> {
        let [x, y, z] = self.ground?;
        Some(Pose { at: [x, y, z + self.lift], yaw: wrap(self.yaw + f64::from(self.turns) * self.snap) })
    }

    /// Is the place the click would answer within range of the player? Always without a range, never while the
    /// player's own place is unknown.
    pub fn in_range(&self) -> bool {
        let Some(range) = self.range else {
            return true;
        };
        let (Some(pose), Some(p)) = (self.pose(), self.player) else {
            return false;
        };
        let d = [pose.at[0] - p[0], pose.at[1] - p[1], pose.at[2] - p[2]];
        d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= range * range
    }

    /// A left click: `<x>;<y>;<z>;<yaw>` into `out`, or false when the click does nothing.
    pub fn click(&self, out: &mut TextBuf<LINE_BYTES>) -> bool {
        let Some(pose) = self.pose().filter(|_| self.in_range()) else {
            return false;
        };
        let yaw = round(pose.yaw * 1000.0) % 360_000;
        let [x, y, z] = pose.at.map(|v| Milli(round(v * 1000.0)));
        out.len = 0;
        write!(out, "{x};{y};{z};{}", Milli(yaw)).is_ok()
    }
}

/// Thousandths, written with three decimals and a point whatever the machine's language.
struct Milli(i64);

impl core::fmt::Display for Milli {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let n = self.0.unsigned_abs();
        write!(f, "{}{}.{:03}", if self.0 < 0 { "-" } else { "" }, n / 1000, n % 1000)
    }
}

fn round(v: f64) -> i64 {
    (if v < 0.0 { v - 0.5 } else { v + 0.5 }) as i64
}

fn wrap(deg: f64) -> f64 {
    let r = deg % 360.0;
    if r < 0.0 { r + 360.0 } else { r }
}

fn finite(at: [f32; 3]) -> Option<[f64; 3]> {
    at.iter().all(|v| v.is_finite()).then(|| at.map(f64::from))
}

fn resref_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_RESREF && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(src: &str) -> Placement {
        Placement::parse(src).unwrap()
    }

    fn answer(p: &Placement) -> Option<String> {
        let mut b = TextBuf::new();
        p.click(&mut b).then(|| String::from(core::str::from_utf8(b.as_bytes()).unwrap()))
    }

    #[test]
    fn a_model_or_an_appearance_is_enough() {
        let p = open(r#"{"model":"PLC_Chair"}"#);
        assert_eq!((p.model.clone(), p.scale), (Model::Resref("plc_chair".into()), 1.0));
        assert_eq!(p.pose(), None);
        assert_eq!(answer(&p), None);
        assert_eq!(open(r#"{"appearance":179,"scale":1.5}"#).model, Model::Appearance(179));
    }

    #[test]
    fn a_click_answers_the_place_and_the_turn() {
        let mut p = open(r#"{"model":"a","yaw":30}"#);
        p.move_to([12.3, -4.5, 0.25]);
        assert_eq!(answer(&p).as_deref(), Some("12.300;-4.500;0.250;30.000"));
    }

    #[test]
    fn the_wheel_turns_by_the_snap_angle_and_wraps() {
        let mut p = open(r#"{"model":"a","x":0,"y":0,"z":0}"#);
        p.turn(1);
        assert_eq!(p.pose().unwrap().yaw, 15.0);
        p.turn(-2);
        assert_eq!(p.pose().unwrap().yaw, 345.0);
        p.turn(25);
        assert_eq!(p.pose().unwrap().yaw, 0.0);
        let mut fixed = open(r#"{"model":"a","x":0,"y":0,"z":0,"yaw":-90,"snap":0}"#);
        fixed.turn(3);
        assert_eq!(fixed.pose().unwrap().yaw, 270.0);
    }

    #[test]
    fn a_turn_just_short_of_full_is_not_written_as_360() {
        let p = open(r#"{"model":"a","x":0,"y":0,"z":0,"yaw":359.9999}"#);
        assert_eq!(answer(&p).as_deref(), Some("0.000;0.000;0.000;0.000"));
    }

    #[test]
    fn many_lifts_add_up_without_drift_and_stop_at_the_ceiling() {
        let mut p = open(r#"{"model":"a","x":1,"y":2,"z":3,"lift":0.5}"#);
        for _ in 0..100 {
            p.raise(1);
        }
        assert_eq!(answer(&p).as_deref(), Some("1.000;2.000;8.500;0.000"));
        for _ in 0..110 {
            p.raise(-1);
        }
        assert_eq!(answer(&p).as_deref(), Some("1.000;2.000;3.000;0.000"));
        p.raise(i32::MAX);
        assert_eq!(p.pose().unwrap().at[2], 53.0);
    }

    #[test]
    fn out_of_range_a_click_does_nothing() {
        let mut p = open(r#"{"model":"a","range":5}"#);
        p.move_to([3.0, 4.0, 0.0]);
        assert!(!p.in_range(), "the player's place is unknown");
        p.player_at([0.0, 0.0, 0.0]);
        assert!(p.in_range() && answer(&p).is_some());
        p.move_to([3.1, 4.0, 0.0]);
        assert!(!p.in_range() && answer(&p).is_none());
        p.player_at([1.0, 1.0, 0.0]);
        assert!(p.in_range());
        assert!(open(r#"{"model":"a"}"#).in_range(), "no range is no limit");
    }

    #[test]
    fn a_start_holds_until_the_pointer_moves() {
        let mut p = open(r#"{"model":"a","x":1,"y":2,"z":3}"#);
        assert!(!p.follows(100, 100));
        assert!(!p.follows(100, 100));
        assert!(p.follows(101, 100));
        assert!(p.follows(100, 100), "once let go it stays with the pointer");
        assert!(open(r#"{"model":"a"}"#).follows(5, 5));
    }

    #[test]
    fn a_place_that_is_no_number_is_left_out() {
        let mut p = open(r#"{"model":"a"}"#);
        p.move_to([f32::NAN, 0.0, 0.0]);
        assert_eq!(p.pose(), None);
    }

    #[test]
    fn a_bad_value_says_why() {
        let why = |s: &str| Placement::parse(s).unwrap_err();
        assert_eq!(why("{}"), "model or appearance is required");
        assert_eq!(why(r#"{"model":"a","appearance":1}"#), "model and appearance are both given");
        assert_eq!(why(r#"{"model":"a b"}"#), "model is a name of 1 to 16 letters, digits or _");
        assert_eq!(why(r#"{"model":""}"#), "model is a name of 1 to 16 letters, digits or _");
        assert_eq!(why(r#"{"appearance":1.5}"#), "appearance is a whole number from 0 to 65535");
        assert_eq!(why(r#"{"model":"a","x":1,"y":2}"#), "x, y and z are given together");
        assert_eq!(why(r#"{"model":"a","scale":0}"#), "scale is a number from 0.01 to 100");
        assert_eq!(why(r#"{"model":"a","snap":"15"}"#), "snap is a number from 0 to 180");
        assert_eq!(why("open"), "not valid JSON");
    }
}
