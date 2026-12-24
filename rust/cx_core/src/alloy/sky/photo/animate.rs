//! Photo mode's animation of the sky, the camera and the picture ([`film`]) and its color grading ([`color`]): the timeline's transport, "run time" with no keys at all, the speed of the sky's own motion,
//! and how the Sky tab edits a key. The keys and what lies between them are [`super::super::timeline`]'s.
//!
//! While it draws, the evaluated sky goes to the engine whole ([`DirectSky`]) and photo mode holds no line but the
//! switch, so nothing is written or parsed per frame. The same sky is written into the tab's own edit state, so every
//! control shows the moment under the playhead and every edit works as it always did: it is then stored in the key the
//! playhead stands on, and with none there in a new key, so a change is never lost and never lands in a moment that is
//! not on screen. What the player had before the first key is kept aside and comes back when the keys or the animation
//! go.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use super::super::engine::DirectSky;
use super::super::looks::writable;
use super::super::timeline::{CURVE_EASY, Curve, Ease, KEYS_MAX, Key, SkyClock, SkyNow, SkyState, Timeline, curve_of, wrap};
use super::super::{FIELDS, SKY_FLOATS, SkySession, off};
use super::{
    Photo, SCENE_COVER, SCENE_HOUR, SCENE_MOON_AZ, SCENE_MOON_EL, SCENE_PHASE, SCENE_RANGE, SCENE_SLOTS, SCENE_STARS,
    SCENE_STORM, SCENE_SUN_AZ, SCENE_SUN_EL, SCENE_TINT_R, clamp_to,
};
use crate::alloy::pass::grade::BaseCube;
use crate::alloy::pass::grade::mix::Look;
use crate::camera::film::{CamState, PIC_SLOTS, PicState};

mod color;
#[cfg(test)]
mod color_tests;
mod film;
#[cfg(test)]
mod film_tests;
pub use color::LookDue;
use color::Grading;
pub(super) use undo::History;
pub use undo::{COMMAND_STEP, FIELD_STEP, SCENE_STEP};
use undo::{COLOR_STEP, CURVE_STEP};

/// The transport.
pub const STOPPED: u32 = 0;
pub const PLAYING: u32 = 1;
/// Everything stands, the clouds and the stars too: a still for a photograph.
pub const PAUSED: u32 = 2;

/// What the end of the timeline does.
pub const MODE_LOOP: u32 = 0;
pub const MODE_BACK: u32 = 1;
pub const MODE_ONCE: u32 = 2;

/// [`Photo::anim_do`]'s commands: `arg` and `v` as each says.
pub const DO_ON: u32 = 0; // arg: 1 on, 0 off
pub const DO_PLAY: u32 = 1; // play, or pause what plays
pub const DO_STOP: u32 = 2;
pub const DO_SCRUB: u32 = 3; // v: seconds; arg: how near (ms) a key takes the playhead
pub const DO_MODE: u32 = 4; // arg: MODE_*
pub const DO_LENGTH: u32 = 5; // v: seconds
pub const DO_SPEED: u32 = 6; // v: times
pub const DO_RUN: u32 = 7; // v: game hours a second, below 0 back
pub const DO_MOTION: u32 = 8; // v: times
pub const DO_SELECT: u32 = 9; // arg: the key's index
pub const DO_MOVE: u32 = 10; // v: seconds, the selected key's new time
pub const DO_SET_KEY: u32 = 11;
pub const DO_DUPLICATE: u32 = 12;
pub const DO_DELETE: u32 = 13;
pub const DO_EASE: u32 = 14; // arg: Ease
pub const DO_DAYS: u32 = 15; // arg: whole days on the way to the next key
pub const DO_CLEAR: u32 = 16;
pub const DO_DAY_PASSES: u32 = 17;
pub const DO_STORM: u32 = 18;
pub const DO_LOOK: u32 = 19; // arg: the look's index
pub const DO_LANE: u32 = 20; // arg: LANE_*, the track the key commands act on
pub const DO_CAM_NEXT: u32 = 21; // v: seconds after the camera's last key, for a key where the camera is
pub const DO_CAM_PACE: u32 = 22; // the camera's keys retimed to one speed along the path
pub const DO_CAM_FLAGS: u32 = 23; // arg: CAM_* bits
pub const DO_CAM_HERE: u32 = 24; // the whole path moved to where the character stands
pub const DO_CAM_SHAKE: u32 = 25; // v: 0 to 1
pub const DO_CAM_LENS: u32 = 26; // arg: 0 the field of view, 1 the roll; v: degrees, into the selected camera key
pub const DO_PIC: u32 = 27; // arg: PIC_*; v: its value
pub const DO_ORBIT: u32 = 28; // the camera once round the character
pub const DO_PUSH_IN: u32 = 29; // and slowly in to them
pub const DO_RISE: u32 = 30; // and up over them
pub const DO_FIT: u32 = 31; // the timeline as long as its last key
pub const DO_FOCUS_ME: u32 = 32; // the picture's focus on the character, with some blur if there is none
pub const DO_REPLACE: u32 = 33; // as DO_SET_KEY, but only over the selected key or the one at the playhead
pub const DO_UNDO: u32 = 34;
pub const DO_REDO: u32 = 35;

/// The timeline's tracks.
pub const LANE_SKY: u32 = 0;
pub const LANE_CAM: u32 = 1;
pub const LANE_PIC: u32 = 2;
pub const LANE_LOOK: u32 = 3;
pub const LANES: u32 = 4;

/// The path keeps its places from the character, wherever they walk.
pub const CAM_FOLLOW: u32 = 1;
/// The camera keeps facing the character.
pub const CAM_FACE: u32 = 2;
/// A looping path is a ring: from its last key the camera flies on to the first, where an open one stands, then cuts.
pub const CAM_CLOSED: u32 = 4;
const CAM_BITS: u32 = CAM_FOLLOW | CAM_FACE | CAM_CLOSED;

/// [`Photo::anim_do`]'s answers.
pub const REFUSED: u8 = 0;
pub const DONE: u8 = 1;
/// Run time has nothing to move: the sun, moon and stars are placed by hand.
pub const PLACED: u8 = 2;

const FULL: &str = "The timeline is full: delete a key first.";

/// The most real seconds one frame counts: after a stall the animation goes on, it does not leap.
const FRAME_MAX: f64 = 0.25;
const LENGTH_MIN: f64 = 1.0;
const LENGTH_MAX: f64 = 600.0;
/// Up to a day in ten seconds, either way.
const RUN_MAX: f64 = 2.4;
const SPEED_MIN: f64 = 0.1;
const SPEED_MAX: f64 = 8.0;
/// The clouds cross half the sky a second or two at this: past it they would only flicker.
const MOTION_MAX: f64 = 120.0;
const DAYS_MAX: u32 = 30;
/// Sky seconds and game hours a frame from which last frame's clouds are hardly kept (SKY_LAPSE.y 1).
const LAPSE_SECONDS: f64 = 1.5;
const LAPSE_HOURS: f64 = 0.02;

/// What the panel shows of the animation, as C# reads it.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AnimView {
    pub head: f64,
    pub length: f64,
    pub speed: f64,
    pub run: f64,
    pub motion: f64,
    pub sel_time: f64,
    pub on: u32,
    pub state: u32,
    pub mode: u32,
    pub keys: u32,
    /// The selected key's index, -1 for none.
    pub sel: i32,
    pub sel_ease: u32,
    pub sel_days: u32,
    /// "Run time" holds the hour (playing or paused, with no keys).
    pub running: u32,
    /// The track the key commands act on, `keys`, `sel` and what is said of the selected key with it.
    pub lane: u32,
    pub sky_keys: u32,
    pub cam_keys: u32,
    pub pic_keys: u32,
    /// `CAM_*`
    pub cam_flags: u32,
    /// The path has the camera: the player has not flown off it.
    pub cam_held: u32,
    /// The selected key's curve.
    pub sel_curve: Curve,
    /// The picture under the playhead.
    pub pic: [f32; PIC_SLOTS],
    pub shake: f32,
    /// The path's length in metres.
    pub cam_metres: f32,
    pub look_keys: u32,
    /// The key of this track that a stored moment replaces: the selected one, else the one at the playhead; -1 for none.
    pub target: i32,
    /// How many changes can be taken back, and brought back.
    pub undo: u32,
    pub redo: u32,
    /// Counts the moments stored by a key or a button, so the panel can say so.
    pub stored: u32,
    pub _pad: u32,
}

/// The tab's own edits: as they were before the timeline took the controls, and as a saved sky holds them.
#[derive(Clone)]
pub(super) struct Aside {
    pub(super) base: Option<String>,
    pub(super) vals: Vec<f32>,
    pub(super) touched: Vec<bool>,
    pub(super) scene: [f32; SCENE_SLOTS],
    pub(super) scene_touched: [bool; SCENE_SLOTS],
    pub(super) place: bool,
    pub(super) moon: Option<bool>,
    pub(super) tears: Option<(bool, f32)>,
}

/// The animation as a saved sky holds it: everything but what plays and where.
pub(super) struct Kept {
    pub(super) on: bool,
    pub(super) mode: u32,
    pub(super) length: f64,
    pub(super) speed: f64,
    pub(super) run: f64,
    pub(super) motion: f64,
    pub(super) keys: Vec<Put<SkyState>>,
    pub(super) cam: Vec<Put<CamState>>,
    pub(super) pic: Vec<Put<PicState>>,
    pub(super) cam_flags: u32,
    pub(super) shake: f32,
    /// The picture with no keys.
    pub(super) still: PicState,
    pub(super) look: Vec<Put<Look>>,
    /// The color look with no keys, and whether the player made it.
    pub(super) own_look: Look,
    pub(super) look_made: bool,
}

/// A key as a file holds it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Put<S> {
    pub(super) time: f64,
    pub(super) ease: Ease,
    pub(super) curve: Curve,
    pub(super) state: S,
}

impl<S: Clone> Put<S> {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn of(k: &Key<S>) -> Self {
        Self { time: k.time, ease: k.ease, curve: k.curve, state: k.state.clone() }
    }
}

/// Runs `$e` on the timeline's track `$lane`, whatever its keys are.
macro_rules! on_lane {
    ($line:expr, $lane:expr, $t:ident => $e:expr) => {
        match $lane {
            LANE_CAM => {
                let $t = &$line.cam;
                $e
            }
            LANE_PIC => {
                let $t = &$line.pic;
                $e
            }
            LANE_LOOK => {
                let $t = &$line.look;
                $e
            }
            _ => {
                let $t = &$line.sky;
                $e
            }
        }
    };
    (mut $line:expr, $lane:expr, $t:ident => $e:expr) => {
        match $lane {
            LANE_CAM => {
                let $t = &mut $line.cam;
                $e
            }
            LANE_PIC => {
                let $t = &mut $line.pic;
                $e
            }
            LANE_LOOK => {
                let $t = &mut $line.look;
                $e
            }
            _ => {
                let $t = &mut $line.sky;
                $e
            }
        }
    };
}

// below the macro it uses
mod undo;

pub(super) struct Anim {
    on: bool,
    state: u32,
    mode: u32,
    line: Timeline,
    /// The track the strip works on (`LANE_*`).
    lane: u32,
    /// The selected key's id, on that track; the playhead stands on it.
    sel: Option<u32>,
    head: f64,
    /// There-and-back's way back.
    back: bool,
    speed: f64,
    run: f64,
    /// "Run time": the hour now, and the hour slot as it was.
    hours: Option<f64>,
    hour_was: (f32, bool),
    motion: f64,
    clock: Option<SkyClock>,
    last: Option<f64>,
    aside: Option<Aside>,
    /// What shows was changed other than by time passing.
    stale: bool,
    /// The engine holds something of the animation's.
    fed: bool,
    drove: bool,
    now: SkyNow,
    direct: DirectSky,
    cam_flags: u32,
    /// The path has the camera while nothing plays too: it was scrubbed or a key was picked, and not flown off since.
    cam_held: bool,
    /// The hand's shake with no keys, and what a new key takes.
    shake: f32,
    /// Seconds played, for the shake: it goes on over a loop's seam.
    played: f64,
    /// The picture with no keys.
    still: PicState,
    grading: Grading,
    stored: u32,
}

impl Anim {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn new() -> Self {
        Self {
            on: false,
            state: STOPPED,
            mode: MODE_LOOP,
            line: Timeline { length: 60.0, ..Timeline::default() },
            lane: LANE_SKY,
            sel: None,
            head: 0.0,
            back: false,
            speed: 1.0,
            run: 0.4,
            hours: None,
            hour_was: (0.0, false),
            motion: 1.0,
            clock: None,
            last: None,
            aside: None,
            stale: true,
            fed: false,
            drove: false,
            now: SkyNow::default(),
            direct: DirectSky::default(),
            cam_flags: 0,
            cam_held: false,
            shake: 0.0,
            played: 0.0,
            still: PicState::default(),
            grading: Grading::default(),
            stored: 0,
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn keyed(&self) -> bool {
        self.on && !self.line.sky.keys().is_empty()
    }

    /// The selected sky key.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn selected(&self) -> Option<usize> {
        self.picked(LANE_SKY)
    }

    /// Track `lane`'s selected key.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn picked(&self, lane: u32) -> Option<usize> {
        if self.lane != lane {
            return None;
        }
        self.sel.and_then(|id| on_lane!(self.line, lane, t => t.index_of(id)))
    }

    /// What shows was changed: the next frame reads the timeline again though nothing plays.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn touch(&mut self) {
        (self.stale, self.grading.stale) = (true, true);
    }

    /// The ring a closed camera path is.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn ring(&self) -> Option<f64> {
        (self.mode == MODE_LOOP && self.cam_flags & CAM_CLOSED != 0).then_some(self.line.length)
    }

    /// Move the playhead by `dt` seconds of timeline.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn advance(&mut self, dt: f64) {
        let len = self.line.length;
        let mut t = self.head + if self.back { -dt } else { dt };
        match self.mode {
            MODE_LOOP => t = wrap(t, len),
            MODE_BACK => {
                // a frame longer than the timeline may turn more than once
                t = wrap(if self.back { 2.0 * len - self.head + dt } else { t }, 2.0 * len);
                self.back = t > len;
                if self.back {
                    t = 2.0 * len - t;
                }
            }
            _ => {
                if t >= len {
                    t = len;
                    self.state = STOPPED;
                }
            }
        }
        self.head = t;
    }
}

/// How little of the last frames' clouds to keep when a frame moves the sky by `secs` of its clock and `hours` of the
/// day: 0 at the ordinary pace.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(in crate::alloy::sky) fn lapse(secs: f64, hours: f64) -> f32 {
    let hours = if hours < 0.0 { -hours } else { hours } / LAPSE_HOURS;
    let secs = secs / LAPSE_SECONDS;
    (if secs > hours { secs } else { hours }).clamp(0.0, 1.0) as f32
}

impl Photo {
    /// The keys have the Sky tab's controls: they show the playhead's moment.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn anim_keyed(&self) -> bool {
        self.anim.keyed()
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn anim_on(&self) -> bool {
        self.active && self.anim.on
    }

    /// The animation draws the sky, not photo mode's lines.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn driving(&self) -> bool {
        self.anim_on() && self.sky && (self.anim.keyed() || self.anim.hours.is_some())
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn anim_view(&self) -> AnimView {
        let a = &self.anim;
        let sel = a.picked(a.lane);
        let key = sel.map(|i| on_lane!(a.line, a.lane, t => (t.keys()[i].time, t.keys()[i].ease, t.keys()[i].curve)));
        let days = a.selected().map_or(0, |i| a.line.sky.keys()[i].state.days);
        let count = |lane: u32| on_lane!(a.line, lane, t => t.keys().len()) as u32;
        let (undo, redo) = self.undos();
        AnimView {
            head: a.head,
            length: a.line.length,
            speed: a.speed,
            run: a.run,
            motion: a.motion,
            sel_time: key.map_or(0.0, |k| k.0),
            on: a.on as u32,
            state: a.state,
            mode: a.mode,
            keys: count(a.lane),
            sel: sel.map_or(-1, |i| i as i32),
            sel_ease: key.map_or(0, |k| k.1 as u32),
            sel_days: days,
            running: a.hours.is_some() as u32,
            lane: a.lane,
            sky_keys: count(LANE_SKY),
            cam_keys: count(LANE_CAM),
            pic_keys: count(LANE_PIC),
            cam_flags: a.cam_flags,
            cam_held: self.cam_drives() as u32,
            sel_curve: key.map_or(CURVE_EASY, |k| k.2),
            pic: self.pic_shown().0,
            shake: self.cam_shake(),
            cam_metres: self.cam_metres(),
            look_keys: count(LANE_LOOK),
            target: self.target().map_or(-1, |i| i as i32),
            undo: undo as u32,
            redo: redo as u32,
            stored: a.stored,
            _pad: 0,
        }
    }

    /// Key `i` of the track the strip works on: its time and easing.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn anim_key(&self, i: usize) -> Option<(f64, Ease)> {
        self.anim_lane_key(self.anim.lane, i)
    }

    /// Key `i` of track `lane`: its time and easing.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn anim_lane_key(&self, lane: u32, i: usize) -> Option<(f64, Ease)> {
        on_lane!(self.anim.line, lane, t => t.keys().get(i).map(|k| (k.time, k.ease)))
    }

    /// The key of the strip's track that a stored moment replaces: the selected one, else the one at the playhead.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn target(&self) -> Option<usize> {
        let a = &self.anim;
        a.picked(a.lane).or_else(|| on_lane!(a.line, a.lane, t => film::at_head(t.keys(), a.head)))
    }

    /// Selects the key the playhead stands on, if it stands on one; nothing while playing.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn pick_here(&mut self) {
        let a = &mut self.anim;
        a.sel = None;
        if a.state != PLAYING {
            a.sel = on_lane!(a.line, a.lane, t => film::at_head(t.keys(), a.head).map(|i| t.keys()[i].id));
        }
    }

    /// The selected key's curve, and with it the easing that follows it.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn anim_set_curve(&mut self, curve: Curve) -> bool {
        self.step(CURVE_STEP, |p| p.shape_key(curve))
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn shape_key(&mut self, curve: Curve) -> bool {
        let lane = self.anim.lane;
        let Some(i) = self.anim.picked(lane) else { return false };
        on_lane!(mut self.anim.line, lane, t => if let Some(k) = t.get_mut(i) {
            (k.ease, k.curve) = (Ease::Curve, curve_of(curve));
        });
        self.anim.touch();
        true
    }

    /// Key `i`'s whole sky.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn anim_key_state(&self, i: usize) -> Option<&SkyState> {
        self.anim.line.sky.keys().get(i).map(|k| &k.state)
    }

    /// One command of the strip's that takes nothing from the camera: `DO_*`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn anim_do(&mut self, s: &SkySession, cmd: u32, arg: i32, v: f64) -> u8 {
        self.anim_do_at(s, cmd, arg, v, &CamState::default())
    }

    /// One command of the strip's: `DO_*`. `here`: the camera now, its `from` where the character stands.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn anim_do_at(&mut self, s: &SkySession, cmd: u32, arg: i32, v: f64, here: &CamState) -> u8 {
        let step = match cmd {
            // these change nothing that was made
            DO_ON | DO_PLAY | DO_STOP | DO_SCRUB | DO_SELECT | DO_LANE => return self.command(s, cmd, arg, v, here),
            DO_UNDO | DO_REDO => return if self.undo(cmd == DO_UNDO) { DONE } else { REFUSED },
            DO_LENGTH | DO_SPEED | DO_RUN | DO_MOTION | DO_MOVE | DO_DAYS | DO_CAM_SHAKE | DO_CAM_LENS | DO_PIC => {
                COMMAND_STEP | cmd << 16 | arg as u32 & 0xffff
            }
            _ => 0,
        };
        let was = self.open_step(step);
        let done = self.command(s, cmd, arg, v, here);
        self.close_step(step, was, done != REFUSED);
        self.anim.stored += u32::from(done == DONE && matches!(cmd, DO_SET_KEY | DO_REPLACE | DO_CAM_NEXT));
        done
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn command(&mut self, s: &SkySession, cmd: u32, arg: i32, v: f64, here: &CamState) -> u8 {
        if !v.is_finite() {
            return REFUSED;
        }
        if cmd == DO_REPLACE && self.target().is_none() {
            self.error = String::from("There is no key here to replace: select one on the timeline first.");
            return REFUSED;
        }
        let lane = self.anim.lane;
        let ok = match cmd {
            DO_ON => {
                if arg == 0 {
                    self.halt();
                }
                self.anim.on = arg != 0;
                true
            }
            DO_PLAY => {
                if !self.anim_on() {
                    false
                } else if self.anim.state == PLAYING {
                    self.anim.state = PAUSED;
                    true
                } else {
                    let a = &mut self.anim;
                    let keys = [LANE_CAM, LANE_PIC, LANE_LOOK].iter().any(|l| on_lane!(a.line, *l, t => !t.keys().is_empty()));
                    if keys || (self.sky && a.keyed()) {
                        if a.mode == MODE_ONCE && a.head >= a.line.length {
                            a.head = 0.0;
                        }
                        a.sel = None;
                        a.cam_held = true;
                    } else if !self.sky {
                        return REFUSED;
                    } else if self.place {
                        return PLACED;
                    } else if a.hours.is_none() {
                        let hour = self.scene(s, SCENE_HOUR);
                        self.anim.hour_was = (self.scene[SCENE_HOUR], self.scene_touched[SCENE_HOUR]);
                        self.anim.hours = Some(hour as f64);
                        self.show_hour();
                    }
                    self.anim.state = PLAYING;
                    true
                }
            }
            DO_STOP => {
                self.halt();
                self.anim.head = 0.0;
                self.anim.cam_held = true;
                self.pick_here();
                true
            }
            DO_SCRUB => {
                let t = v.clamp(0.0, self.anim.line.length);
                let near = arg.max(0) as f64 / 1000.0;
                let dist = |k: f64| if k < t { t - k } else { k - t };
                let key = on_lane!(self.anim.line, lane, t => {
                    let key = t.keys().iter().filter(|k| dist(k.time) <= near);
                    key.min_by(|a, b| dist(a.time).total_cmp(&dist(b.time))).map(|k| (k.id, k.time))
                });
                self.hold_still();
                self.anim.cam_held = true;
                self.anim.sel = key.map(|(id, _)| id);
                self.anim.head = key.map_or(t, |(_, at)| at);
                true
            }
            DO_MODE => {
                self.anim.mode = (arg.max(0) as u32).min(MODE_ONCE);
                self.anim.back = false;
                true
            }
            DO_LENGTH => {
                // the keys keep their times: the speed is what stretches them
                self.anim.line.length = v.clamp(LENGTH_MIN, LENGTH_MAX).max(self.anim.line.end());
                self.anim.head = self.anim.head.min(self.anim.line.length);
                true
            }
            DO_SPEED => {
                self.anim.speed = v.clamp(SPEED_MIN, SPEED_MAX);
                true
            }
            DO_RUN => {
                self.anim.run = v.clamp(-RUN_MAX, RUN_MAX);
                true
            }
            DO_MOTION => {
                self.anim.motion = v.clamp(0.0, MOTION_MAX);
                true
            }
            DO_SELECT => self.select(arg.max(0) as usize),
            DO_MOVE => {
                let t = v.clamp(0.0, self.anim.line.length);
                let sel = self.anim.sel;
                let moved = sel.is_some_and(|id| on_lane!(mut self.anim.line, lane, k => k.move_to(id, t)));
                if moved {
                    self.anim.head = t;
                }
                moved
            }
            DO_SET_KEY | DO_REPLACE => match lane {
                LANE_CAM => self.cam_store(here),
                LANE_PIC => self.pic_store(self.pic_shown()),
                LANE_LOOK => self.look_store(self.look_shown()),
                // nothing shows the sky a key would keep
                _ => self.sky && self.store(s),
            },
            DO_DUPLICATE => {
                let a = &mut self.anim;
                let (Some(i), length) = (a.picked(lane), a.line.length) else { return REFUSED };
                let made = on_lane!(mut a.line, lane, t => {
                    let (time, ease, curve) = (t.keys()[i].time, t.keys()[i].ease, t.keys()[i].curve);
                    let step = length / 20.0;
                    let at = if time + step <= length { time + step } else { time - step };
                    let state = t.keys()[i].state.clone();
                    t.insert_curved(at, ease, curve, state).map(|id| (id, at.max(0.0)))
                });
                self.stand_on(lane, made)
            }
            DO_DELETE => {
                let sel = self.anim.sel.take();
                let gone = sel.is_some_and(|id| on_lane!(mut self.anim.line, lane, t => t.remove(id)));
                if gone && self.anim.line.is_empty() {
                    self.halt();
                    self.anim.head = 0.0;
                }
                gone
            }
            DO_EASE => {
                let Some(i) = self.anim.picked(lane) else { return REFUSED };
                on_lane!(mut self.anim.line, lane, t => if let Some(k) = t.get_mut(i) {
                    k.ease = Ease::of(arg.max(0) as u32);
                });
                true
            }
            DO_DAYS => {
                let Some(i) = self.anim.selected() else { return REFUSED };
                if let Some(k) = self.anim.line.sky.get_mut(i) {
                    k.state.days = (arg.max(0) as u32).min(DAYS_MAX);
                }
                true
            }
            DO_CLEAR => {
                self.halt();
                on_lane!(mut self.anim.line, lane, t => t.clear());
                self.anim.sel = None;
                self.anim.head = 0.0;
                true
            }
            // the sky's starts need the sky they are made from
            DO_DAY_PASSES => self.sky && self.day_passes(s),
            DO_STORM => self.sky && self.storm_rolls_in(s),
            DO_LOOK => self.sky && self.into_look(s, arg.max(0) as usize),
            DO_LANE => {
                let to = (arg.max(0) as u32).min(LANES - 1);
                if to != lane {
                    self.anim.lane = to;
                    self.pick_here();
                }
                true
            }
            _ => self.film_do(cmd, arg, v, here),
        };
        self.set_aside();
        self.anim.touch();
        if ok { DONE } else { REFUSED }
    }

    /// Runs one of the tab's edits. With keys on the timeline the change is stored in the selected key, else in a new
    /// one at the playhead; what plays is paused, so it is stored in the moment the player sees.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn edit<R>(&mut self, s: &SkySession, f: impl FnOnce(&mut Self, &SkySession) -> R) -> R {
        if !self.anim.keyed() {
            return f(self, s);
        }
        let was = core::mem::replace(&mut self.dirty, false);
        let r = f(self, s);
        if self.dirty {
            self.hold_still();
            if !self.store(s) {
                self.error = String::from(FULL);
            }
            self.anim.stale = true;
        }
        self.dirty |= was;
        r
    }

    /// [`Photo::edit`] as step `step` to undo ([`FIELD_STEP`], [`SCENE_STEP`], or 0 for one of its own).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn edit_step<R>(&mut self, s: &SkySession, step: u32, f: impl FnOnce(&mut Self, &SkySession) -> R) -> R {
        let was = self.open_step(step);
        let dirty = core::mem::replace(&mut self.dirty, false);
        let r = self.edit(s, f);
        let changed = self.dirty;
        self.dirty |= dirty;
        self.close_step(step, was, changed);
        r
    }

    /// [`Photo::set_base`] as an edit: between two keys nearly every field is held off its look, so a look picked there
    /// is taken whole.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn edit_base(&mut self, s: &SkySession, id: &str) -> bool {
        let between = self.anim.keyed() && self.anim.selected().is_none();
        self.edit_step(s, 0, |p, s| {
            let taken = p.set_base(s, id);
            if taken && between {
                p.touched.iter_mut().for_each(|t| *t = false);
                p.dirty = true;
            }
            taken
        })
    }

    /// Stop what plays where it is.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn hold_still(&mut self) {
        if self.anim.state == PLAYING {
            self.anim.state = PAUSED;
        }
    }

    /// Photo mode came up: the first frame starts the clock, so the time it was closed for never plays.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn wind_up(&mut self) {
        self.anim.last = None;
    }

    /// Stopped: run time gives the hour back.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn halt(&mut self) {
        self.anim.state = STOPPED;
        self.anim.back = false;
        if self.anim.hours.take().is_some() {
            (self.scene[SCENE_HOUR], self.scene_touched[SCENE_HOUR]) = self.anim.hour_was;
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn select(&mut self, i: usize) -> bool {
        let lane = self.anim.lane;
        let key = on_lane!(self.anim.line, lane, t => t.keys().get(i).map(|k| (k.id, k.time)));
        self.stand_on(lane, key)
    }

    /// Track `lane` and its key `key` (id and time) selected, the playhead on it; false for none.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn stand_on(&mut self, lane: u32, key: Option<(u32, f64)>) -> bool {
        let Some((id, t)) = key else { return false };
        self.hold_still();
        let a = &mut self.anim;
        (a.lane, a.sel, a.head, a.cam_held) = (lane, Some(id), t, true);
        true
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn add(&mut self, t: f64, ease: Ease, state: SkyState) -> bool {
        let key = self.anim.line.sky.insert(t, ease, state).map(|id| (id, t));
        self.stand_on(LANE_SKY, key)
    }

    /// What the tab shows into the selected key, else a key at the playhead, else a new one there.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn store(&mut self, s: &SkySession) -> bool {
        let head = self.anim.head;
        let here = |k: &f64| *k >= head - 0.02 && *k <= head + 0.02;
        let at = self.anim.selected().or_else(|| self.anim.line.sky.keys().iter().position(|k| here(&k.time)));
        let Some(i) = at else {
            if self.anim.line.sky.keys().len() >= KEYS_MAX {
                return false;
            }
            let state = self.shown_sky(s);
            // run time has said its hour: the key has it now, and the slot goes back to what it was
            if self.anim.hours.take().is_some() {
                (self.scene[SCENE_HOUR], self.scene_touched[SCENE_HOUR]) = self.anim.hour_was;
            }
            return self.add(head, Ease::Smooth, state);
        };
        let state = self.shown_sky(s);
        let Some(k) = self.anim.line.sky.get_mut(i) else { return false };
        k.state = SkyState { days: k.state.days, ..state };
        let key = Some((k.id, k.time));
        self.stand_on(LANE_SKY, key)
    }

    /// The sky the tab shows, whole.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn shown_sky(&self, s: &SkySession) -> SkyState {
        let mut vals = self.effective(s);
        for f in FIELDS.iter().filter(|f| writable(f)) {
            vals[f.offset..f.offset + f.width].iter_mut().for_each(|v| *v = clamp_to(f, *v));
        }
        let hour = self.scene(s, SCENE_HOUR);
        let (sun, moon, stars) = if self.place {
            let at = |i| self.scene(s, i);
            ([at(SCENE_SUN_AZ), at(SCENE_SUN_EL)], [at(SCENE_MOON_AZ), at(SCENE_MOON_EL)], at(SCENE_STARS))
        } else {
            s.engine().bodies_at(hour as f64)
        };
        let force = self.in_force(s);
        SkyState {
            base: self.base.clone(),
            vals,
            place: self.place,
            hour,
            days: 0,
            sun,
            moon,
            stars,
            phase: self.scene(s, SCENE_PHASE),
            moon_on: self.moon.unwrap_or(self.scene_touched[SCENE_PHASE] || force.phase >= 0.0),
            tears_on: self.tears.map_or(force.tears, |(on, _)| on),
            seed: self.tears.map_or(force.seed, |(_, seed)| seed),
            cover: self.scene(s, SCENE_COVER),
            storm: self.scene(s, SCENE_STORM),
            tint: [0, 1, 2].map(|c| self.scene(s, SCENE_TINT_R + c)),
        }
    }

    /// The evaluated sky into the tab's edit state. Allocates nothing.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn show_sky(&mut self, s: &SkySession, now: &SkyNow) {
        let st = &now.state;
        if self.base != st.base {
            self.base.clone_from(&st.base);
        }
        self.vals.copy_from_slice(&st.vals);
        let mut touched = core::mem::take(&mut self.touched);
        let base = self.base_vals(s);
        for (t, f) in touched.iter_mut().zip(FIELDS.iter()) {
            let r = f.offset..f.offset + f.width;
            *t = writable(f) && st.vals[r.clone()] != base[r];
        }
        self.touched = touched;
        self.place = st.place;
        let (sun, moon, stars) =
            if st.place { (st.sun, st.moon, st.stars) } else { s.engine().bodies_at(now.hours) };
        let v = &mut self.scene;
        v[SCENE_HOUR] = st.hour;
        [v[SCENE_SUN_AZ], v[SCENE_SUN_EL]] = sun;
        [v[SCENE_MOON_AZ], v[SCENE_MOON_EL]] = moon;
        v[SCENE_STARS] = stars;
        v[SCENE_PHASE] = st.phase;
        v[SCENE_COVER] = st.cover;
        v[SCENE_STORM] = st.storm;
        v[SCENE_TINT_R..SCENE_TINT_R + 3].copy_from_slice(&st.tint);
        for (v, (lo, hi, _)) in v.iter_mut().zip(SCENE_RANGE) {
            *v = v.clamp(lo, hi);
        }
        self.scene_touched = [true; SCENE_SLOTS];
        self.moon = Some(st.moon_on);
        self.tears = Some((st.tears_on, st.seed));
    }

    /// Run time's hour in the hour slot.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn show_hour(&mut self) {
        if let Some(h) = self.anim.hours {
            self.scene[SCENE_HOUR] = wrap(h, 24.0) as f32;
            self.scene_touched[SCENE_HOUR] = true;
        }
    }

    /// The tab's edits put aside when the keys take its controls, and back when they let go.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn set_aside(&mut self) {
        if self.anim.keyed() {
            if self.anim.aside.is_none() {
                self.anim.aside = Some(self.worn());
            }
        } else if let Some(a) = self.anim.aside.take() {
            self.wear(a);
        }
    }

    /// The tab's edits as they stand.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn worn(&self) -> Aside {
        Aside {
            base: self.base.clone(),
            vals: self.vals.clone(),
            touched: self.touched.clone(),
            scene: self.scene,
            scene_touched: self.scene_touched,
            place: self.place,
            moon: self.moon,
            tears: self.tears,
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn wear(&mut self, a: Aside) {
        (self.base, self.vals, self.touched) = (a.base, a.vals, a.touched);
        (self.scene, self.scene_touched, self.place) = (a.scene, a.scene_touched, a.place);
        (self.moon, self.tears) = (a.moon, a.tears);
        self.dirty = true;
    }

    /// The player's own edits, whatever the keys or run time show in the tab now.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn own(&self) -> Aside {
        let mut own = self.anim.aside.clone().unwrap_or_else(|| self.worn());
        if self.anim.aside.is_none() && self.anim.hours.is_some() {
            (own.scene[SCENE_HOUR], own.scene_touched[SCENE_HOUR]) = self.anim.hour_was;
        }
        own
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn kept(&self) -> Kept {
        let a = &self.anim;
        Kept {
            on: a.on,
            mode: a.mode,
            length: a.line.length,
            speed: a.speed,
            run: a.run,
            motion: a.motion,
            keys: a.line.sky.keys().iter().map(Put::of).collect(),
            cam: a.line.cam.keys().iter().map(Put::of).collect(),
            pic: a.line.pic.keys().iter().map(Put::of).collect(),
            cam_flags: a.cam_flags,
            shake: a.shake,
            still: a.still,
            look: a.line.look.keys().iter().map(Put::of).collect(),
            own_look: a.grading.own.clone(),
            look_made: a.grading.made,
        }
    }

    /// A saved sky in place of the tab's edits and the timeline, stopped at its start; numbers past their ranges are
    /// brought into them.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn put_back(&mut self, own: Aside, kept: Kept) {
        self.halt();
        self.anim.aside = None;
        self.wear(own);
        let a = &mut self.anim;
        a.line.sky.clear();
        for mut k in kept.keys {
            k.state.days = k.state.days.min(DAYS_MAX);
            a.line.sky.insert_curved(k.time.clamp(0.0, LENGTH_MAX), k.ease, k.curve, k.state);
        }
        a.line.cam.clear();
        for k in kept.cam {
            a.line.cam.insert_curved(k.time.clamp(0.0, LENGTH_MAX), k.ease, k.curve, k.state);
        }
        a.line.pic.clear();
        for k in kept.pic {
            a.line.pic.insert_curved(k.time.clamp(0.0, LENGTH_MAX), k.ease, k.curve, k.state);
        }
        a.line.look.clear();
        for k in kept.look {
            a.line.look.insert_curved(k.time.clamp(0.0, LENGTH_MAX), k.ease, k.curve, k.state);
        }
        (a.grading.own, a.grading.made) = (kept.own_look, kept.look_made);
        (a.cam_flags, a.shake, a.still) = (kept.cam_flags & CAM_BITS, kept.shake.clamp(0.0, 1.0), kept.still);
        a.line.length = kept.length.clamp(LENGTH_MIN, LENGTH_MAX).max(a.line.end());
        (a.on, a.mode, a.sel, a.head) = (kept.on, kept.mode.min(MODE_ONCE), None, 0.0);
        a.speed = kept.speed.clamp(SPEED_MIN, SPEED_MAX);
        a.run = kept.run.clamp(-RUN_MAX, RUN_MAX);
        a.motion = kept.motion.clamp(0.0, MOTION_MAX);
        a.touch();
        self.pick_here();
        self.set_aside();
    }

    /// One frame of the animation at monotonic second `now`: the playhead, the hour and the sky's clock move on, and the
    /// engine and the tab get the sky they make. A flag's worth of work while it is off.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn animate(&mut self, s: &mut SkySession, now: f64) {
        let last = self.anim.last.replace(now);
        let dt = last.map_or(0.0, |l| (now - l).clamp(0.0, FRAME_MAX));
        let playing = self.anim.state == PLAYING;
        // a hand shakes while the player flies too; a pause is a still
        if self.active && self.anim.state != PAUSED {
            self.anim.played += dt;
        }
        if self.anim_on() && playing && !self.anim.line.is_empty() {
            let step = dt * self.anim.speed;
            self.anim.advance(step);
        }
        if !self.anim_on() || !self.sky {
            if self.anim.fed {
                s.photo_direct(None);
                s.photo_clock(None, [0.0; 2]);
                self.anim.fed = false;
            }
            self.anim.clock = None;
            self.dirty |= core::mem::replace(&mut self.anim.drove, false);
            return;
        }
        self.anim.stale |= self.dirty;
        let hours_was = self.anim.now.hours;
        if self.anim.keyed() {
            if playing || self.anim.stale {
                self.keys_show(s);
            }
        } else if let Some(h) = self.anim.hours {
            // the hour slider moved under it: go on from there
            let at = if self.scene[SCENE_HOUR] == wrap(h, 24.0) as f32 { h } else { self.scene[SCENE_HOUR] as f64 };
            let at = if self.scene_touched[SCENE_HOUR] { at } else { h };
            let at = at + if playing { dt * self.anim.run } else { 0.0 };
            self.anim.hours = Some(at);
            self.anim.now.hours = at;
            self.show_hour();
            if playing || self.anim.stale {
                self.run_shows(s);
            }
        }
        self.anim.stale = false;
        let driving = self.driving();
        if !driving && self.anim.drove {
            s.photo_direct(None);
        }
        self.dirty |= driving != self.anim.drove;
        self.anim.drove = driving;
        // the sky's own motion: its clock is taken over the first time it is to run at another speed than the engine's,
        // and while the animation draws, which may change how fast the wind blows by it
        let speed = if self.anim.state == PAUSED { 0.0 } else { self.anim.motion };
        if self.anim.clock.is_none() && (speed != 1.0 || driving) {
            self.anim.clock = Some(SkyClock::from(last.unwrap_or(now)));
        }
        let step = self.anim.clock.as_mut().map_or(0.0, |c| c.run(dt, speed));
        let hours = if playing && driving { wrap(self.anim.now.hours - hours_was + 12.0, 24.0) - 12.0 } else { 0.0 };
        let fast = if speed > 1.0 { step } else { 0.0 };
        s.photo_clock(self.anim.clock.map(|c| c.seconds()), [fast as f32, lapse(fast, hours)]);
        self.anim.fed = true;
    }

    /// The timeline's sky at the playhead, to the engine and the tab.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn keys_show(&mut self, s: &mut SkySession) {
        let mut now = core::mem::take(&mut self.anim.now);
        let round = self.anim.mode == MODE_LOOP;
        match self.anim.selected() {
            // the key itself, whichever other stands at the same moment
            Some(i) => {
                now.state.copy(&self.anim.line.sky.keys()[i].state);
                now.hours = now.state.hour as f64;
            }
            None => {
                self.anim.line.at(self.anim.head, round, &mut now);
            }
        }
        self.show_sky(s, &now);
        let (st, d) = (&now.state, &mut self.anim.direct);
        d.vals.clear();
        d.vals.extend_from_slice(&st.vals);
        d.hours = Some(now.hours);
        d.sun = st.place.then_some(st.sun);
        d.moon = st.place.then_some(st.moon);
        d.stars = st.place.then_some(st.stars);
        d.phase = Some(if st.moon_on { st.phase } else { -1.0 });
        d.cover = Some(st.cover);
        d.storm = Some(st.storm);
        d.tint = Some(st.tint);
        d.tears = Some((st.tears_on, st.seed));
        s.photo_direct(Some(d));
        self.anim.now = now;
    }

    /// The tab's own sky at run time's hour, to the engine: what its lines would say, with the hour moving.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn run_shows(&mut self, s: &mut SkySession) {
        let mut d = core::mem::take(&mut self.anim.direct);
        d.vals.clear();
        d.vals.extend_from_slice(self.base_vals(s));
        d.vals.resize(SKY_FLOATS, 0.0);
        for (i, f) in FIELDS.iter().enumerate().filter(|(i, _)| self.touched[*i]) {
            debug_assert!(self.touched[i]);
            d.vals[f.offset..f.offset + f.width].copy_from_slice(&self.vals[f.offset..f.offset + f.width]);
        }
        let (v, t) = (&self.scene, &self.scene_touched);
        let at = |i: usize| t[i].then_some(v[i]);
        let pair = |a: usize, b: usize| (self.place && (t[a] || t[b])).then_some([v[a], v[b]]);
        d.hours = self.anim.hours;
        d.sun = pair(SCENE_SUN_AZ, SCENE_SUN_EL);
        d.moon = pair(SCENE_MOON_AZ, SCENE_MOON_EL);
        d.stars = if self.place { at(SCENE_STARS) } else { None };
        d.phase = if self.moon == Some(false) { Some(-1.0) } else { at(SCENE_PHASE) };
        // a slot the player has not moved is the server's, as its lines have it now
        let force = self.in_force(s);
        d.cover = Some(at(SCENE_COVER).unwrap_or(force.cover));
        d.storm = Some(at(SCENE_STORM).unwrap_or(force.storm));
        d.tint = Some(if t[SCENE_TINT_R] { [v[SCENE_TINT_R], v[SCENE_TINT_R + 1], v[SCENE_TINT_R + 2]] } else { force.tint });
        d.tears = self.tears;
        s.photo_direct(Some(&d));
        self.anim.direct = d;
    }

    // ---- the starting points: ordinary keys, made from the sky the tab shows ----

    /// The sky now, with Selune and her Tears given to a look that has none.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn sky_with_moon(&self, s: &SkySession) -> SkyState {
        let mut st = self.shown_sky(s);
        (st.moon_on, st.tears_on) = (true, true);
        for i in [off::MOONDISC, off::TEARS] {
            if st.vals[i] <= 0.0 {
                st.vals[i] = 1.0;
            }
        }
        st
    }

    /// The timeline replaced by `keys` over `length` seconds and set going, the sky's motion quickened with it.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn begin(&mut self, length: f64, mode: u32, keys: Vec<(f64, SkyState)>) -> bool {
        self.halt();
        let a = &mut self.anim;
        a.line.sky.clear();
        // a camera path that runs longer keeps its keys
        a.line.length = length.max(a.line.end());
        for (t, st) in keys {
            a.line.sky.insert(t, Ease::Smooth, st);
        }
        (a.on, a.lane, a.sel, a.head, a.mode, a.speed) = (true, LANE_SKY, None, 0.0, mode, 1.0);
        a.cam_held = true;
        a.motion = 10.0;
        a.state = PLAYING;
        true
    }

    /// "Day passes": round the clock in a minute, from the hour that shows.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn day_passes(&mut self, s: &SkySession) -> bool {
        let mut st = self.sky_with_moon(s);
        st.place = false;
        let from = st.hour as f64;
        let keys = [0.0, 6.0, 12.0, 18.0].map(|h| {
            let hour = wrap(from + h, 24.0);
            let (sun, moon, stars) = s.engine().bodies_at(hour);
            (h * 2.5, SkyState { hour: hour as f32, sun, moon, stars, ..st.clone() })
        });
        self.begin(60.0, MODE_LOOP, Vec::from(keys))
    }

    /// "Storm rolls in": clear, building, the full storm, clearing, and round to clear.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn storm_rolls_in(&mut self, s: &SkySession) -> bool {
        let mut st = self.shown_sky(s);
        if st.vals[off::CLOUDS] <= 0.0 {
            st.vals[off::CLOUDS] = 1.0;
        }
        let keys = [(0.0, 0.15, 0.0), (12.0, 0.65, 0.3), (22.0, 1.0, 1.0), (32.0, 1.0, 1.0), (42.0, 0.5, 0.15)];
        let keys = keys.map(|(t, cover, storm)| (t, SkyState { cover, storm, ..st.clone() }));
        self.begin(50.0, MODE_LOOP, Vec::from(keys))
    }

    /// "Into another look": the sky now, then look `i` in the same place and weather, there and back.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn into_look(&mut self, s: &SkySession, i: usize) -> bool {
        let Some(id) = s.engine().looks().looks().get(i).map(|l| l.id.clone()) else { return false };
        let Some(look) = s.engine().looks().get(&id).map(Vec::from) else { return false };
        let from = self.shown_sky(s);
        let to = SkyState { base: Some(id), vals: look, ..from.clone() };
        self.begin(12.0, MODE_BACK, vec![(1.0, from), (11.0, to)])
    }
}
