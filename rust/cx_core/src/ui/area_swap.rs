//! The area-change effect (`ui.areaswap`; C# `CX.Ui.AreaSwap`): what is drawn in place of the engine's load screen, from
//! what the frame saw. The picture itself is the look's (`cx_areachange`); this says when it stands and how far it is.
//!
//! **It holds nothing back from the engine**, and of itself it adds nothing to a load: the new area can come on the frame the
//! engine starts to fade its load screen out. It stays past that frame for one thing, what the player would see missing
//! there ([`load_wait`](crate::services::load_wait)), and that wait ends by itself, at the time the player gives it
//! (`ui.loadwait`) at the latest, or at any key of theirs. Should nobody end it, this lets go after [`OWED_S`].
//!
//! Once the new area comes the interface is over the effect, and [`ENTER_S`] later, as long as the engine's fade, the effect
//! is gone, by the clock and however few frames that was.
//!
//! One [`AreaSwapState::step`] a frame. A load with no recent world frame before it (a login) never starts the effect.

/// Seconds the look's `leave` runs over: the engine's own fade to its load screen.
pub const LEAVE_S: f32 = 0.5;
/// Seconds the new area takes to stand clear: the engine's own fade out of its load screen.
pub const ENTER_S: f32 = 0.5;
/// The most seconds it stays for what the new area is missing.
pub const OWED_S: f32 = 45.0;
/// Seconds the interface takes to go under the effect, and to come back over it.
pub const VEIL_S: f32 = 0.15;
pub const UNVEIL_S: f32 = 0.1;
/// Seconds with neither a load screen nor a world before the load is given up on: a disconnect.
pub const LOST_S: f32 = 0.5;
/// The oldest world frame, in seconds, that is still the area being left.
pub const FRESH_S: f32 = 1.0;
/// Seconds the shown progress takes to all but reach the bar's.
pub const EASE_S: f32 = 0.4;

/// [`AreaSwapState::phase`].
pub const IDLE: u8 = 0;
pub const LEAVING: u8 = 1;
pub const ENTERING: u8 = 2;

/// [`AreaSwapOut::event`]: what this step began.
pub const EVENT_NONE: u8 = 0;
pub const EVENT_LEFT: u8 = 1;
pub const EVENT_ARRIVED: u8 = 2;
pub const EVENT_DONE: u8 = 3;
pub const EVENT_LOST: u8 = 4;

/// Which picture (`ui.areaswap`): 0 is off, those between are the look's (`cx_areachange`), and [`STYLE_STILL`], drawn
/// without the look, moves nothing.
pub const STYLE_OFF: u8 = 0;
pub const STYLE_STILL: u8 = 6;

/// The effect between frames (C# mirror `RustAreaSwapState`, 64 bytes). Zero is idle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct AreaSwapState {
    /// Ticks at the load's start, at the new area's first frame (until it comes, at the first it could have come on, or 0), at
    /// the last world frame and at the last frame that saw a load screen or a world.
    pub left: i64,
    pub arrived: i64,
    pub world: i64,
    pub alive: i64,
    /// Ticks at the last step.
    pub last: i64,
    /// The load screen this effect, or none, has answered.
    pub panel: u64,
    /// The load screen whose area has come: the rest of its fade is not drawn over that area.
    pub done: u64,
    pub progress: f32,
    pub phase: u8,
    pub _pad: [u8; 3],
}

/// What a frame saw (C# mirror `RustAreaSwapIn`, 40 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct AreaSwapIn {
    pub now: i64,
    pub freq: i64,
    /// Which load screen the engine has up; 0 for none.
    pub panel: u64,
    /// Its bar, 0 to 1.
    pub progress: f32,
    /// The pass can draw.
    pub enabled: u8,
    /// The world was drawn this frame.
    pub world: u8,
    /// The load screen still waits for the player to be in the area; its fade out has not begun.
    pub waiting: u8,
    /// The style in force, and the player's own under a server's hold.
    pub style: u8,
    pub own: u8,
    /// The load is to be waited for past the area's first frame.
    pub owed: u8,
    pub _pad: [u8; 6],
}

impl AreaSwapIn {
    /// The style drawn: the one in force, but a player who asked for no motion gets none, whatever a server holds.
    fn wanted(&self) -> u8 {
        if self.own == STYLE_STILL { STYLE_STILL } else { self.style }
    }
}

/// What the frame draws (C# mirror `RustAreaSwapOut`, 32 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct AreaSwapOut {
    /// The look's terms: seconds since the load began, the two halves 0 to 1 (`arrive` is 0 until the new area can be
    /// drawn), the bar, and this change's own number.
    pub time: f32,
    pub leave: f32,
    pub arrive: f32,
    pub progress: f32,
    pub seed: f32,
    /// How much of the interface the effect covers.
    pub veil: f32,
    /// Keep this frame's world picture.
    pub keep: u8,
    /// The kept world picture becomes the area being left.
    pub promote: u8,
    pub event: u8,
    /// The effect is drawn.
    pub shown: u8,
    /// The engine's load screen is not.
    pub hide: u8,
    /// Which picture.
    pub style: u8,
    pub _pad: [u8; 2],
}

/// A waiting frame's look terms (time, leave, arrive, progress) `dt` seconds on, for a picture drawn between two of the
/// game's own frames: what the next step would say of the same load.
pub fn waited(when: [f32; 4], dt: f32) -> [f32; 4] {
    let time = when[0] + dt;
    [time, ratio(time, LEAVE_S).max(when[1]), when[2], when[3]]
}

fn ratio(t: f32, over: f32) -> f32 {
    (t / over).clamp(0.0, 1.0)
}

impl AreaSwapState {
    /// The effect has the screen, so no other cover is needed.
    pub const fn covering(&self) -> bool {
        self.phase != IDLE
    }

    pub fn step(&mut self, i: &AreaSwapIn) -> AreaSwapOut {
        let mut out = AreaSwapOut::default();
        let style = i.wanted();
        if i.enabled == 0 || style == STYLE_OFF || i.freq <= 0 {
            *self = Self::default();
            return out;
        }
        let world = i.world != 0;
        let secs = |from: i64| (i.now.saturating_sub(from).max(0) as f64 / i.freq as f64) as f32;
        let dt = secs(self.last);
        self.last = i.now;
        out.keep = world as u8;
        if world || i.panel != 0 {
            self.alive = i.now;
        }

        let new_panel = i.panel != 0 && i.panel != self.panel;
        if i.panel == 0 || new_panel && !world {
            self.panel = i.panel;
        }
        match self.phase {
            IDLE | ENTERING if new_panel && !world && self.world != 0 && secs(self.world) < FRESH_S => {
                (self.phase, self.left, self.arrived, self.progress) = (LEAVING, i.now, 0, 0.0);
                (out.promote, out.event) = (1, EVENT_LEFT);
            }
            // a load after the one waited for
            LEAVING if new_panel && !world => self.arrived = 0,
            LEAVING if world && (i.waiting == 0 || i.panel == 0) => {
                if self.arrived == 0 {
                    self.arrived = i.now;
                }
                if i.owed == 0 || secs(self.arrived) >= OWED_S {
                    (self.phase, self.arrived) = (ENTERING, i.now);
                    out.event = EVENT_ARRIVED;
                }
            }
            LEAVING if secs(self.alive) >= LOST_S => {
                self.phase = IDLE;
                out.event = EVENT_LOST;
            }
            ENTERING if secs(self.arrived) >= ENTER_S => {
                (self.phase, self.done) = (IDLE, i.panel);
                out.event = EVENT_DONE;
            }
            _ => {}
        }
        if world {
            self.world = i.now;
        }

        if i.panel != self.done {
            self.done = 0;
        }
        out.time = secs(self.left);
        out.hide = (self.covering() || world && self.done != 0) as u8;
        if self.phase == IDLE {
            return out;
        }
        let bar = if self.phase == ENTERING { 1.0 } else { i.progress.clamp(0.0, 1.0) };
        self.progress += (bar - self.progress).max(0.0) * ratio(dt * 3.0, EASE_S);
        (out.shown, out.style) = (1, style);
        out.leave = ratio(out.time, LEAVE_S);
        out.progress = self.progress;
        out.seed = (self.left.rem_euclid(1021) as f32) / 1021.0;
        out.veil = ratio(out.time, VEIL_S);
        if self.phase == ENTERING {
            let t = secs(self.arrived);
            out.arrive = ratio(t, ENTER_S).max(1.0 / 256.0);
            out.veil = out.veil.min(1.0 - ratio(t, UNVEIL_S));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREQ: i64 = 1000;

    fn at(ms: i64, panel: u64, world: bool) -> AreaSwapIn {
        AreaSwapIn { now: 10_000 + ms, freq: FREQ, panel, enabled: 1, style: 1, own: 1, world: world as u8, ..AreaSwapIn::default() }
    }

    fn left() -> AreaSwapState {
        let mut s = AreaSwapState::default();
        assert_eq!(s.step(&at(0, 0, true)).keep, 1);
        let o = s.step(&at(16, 7, false));
        assert_eq!((o.promote, o.event, o.keep, o.shown, o.time, o.leave, o.arrive, o.veil), (1, EVENT_LEFT, 0, 1, 0.0, 0.0, 0.0, 0.0));
        s
    }

    #[test]
    fn a_change_leaves_waits_and_arrives() {
        let mut s = left();
        let mid = s.step(&at(266, 7, false));
        assert_eq!((mid.promote, mid.event, mid.leave, mid.veil), (0, EVENT_NONE, 0.5, 1.0), "the old picture is taken once");
        let long = s.step(&at(30_016, 7, false));
        assert_eq!((long.shown, long.time, long.leave, long.arrive, long.veil), (1, 30.0, 1.0, 0.0, 1.0), "a long load keeps it up");
        let first = s.step(&at(31_000, 7, true));
        assert_eq!((first.event, first.keep, first.arrive), (EVENT_ARRIVED, 1, 1.0 / 256.0));
        assert_eq!((s.step(&at(31_250, 7, true)).arrive, s.covering()), (0.5, true));
        let done = s.step(&at(31_500, 7, true));
        assert_eq!((done.event, done.shown, done.hide, s.covering()), (EVENT_DONE, 0, 1, false), "the last of the fade is not seen");
        assert_eq!(s.step(&at(31_516, 7, false)).hide, 0, "with no area to see the load screen is");
        s.step(&at(31_532, 0, true));
        assert_eq!(s.step(&at(31_548, 7, true)).hide, 0, "nor is another load's hidden");
    }

    #[test]
    fn the_new_area_comes_as_the_engine_stops_waiting() {
        let mut s = left();
        let early = AreaSwapIn { waiting: 1, ..at(900, 7, true) };
        let o = s.step(&early);
        assert_eq!((o.event, o.arrive, o.keep, o.veil, o.hide), (EVENT_NONE, 0.0, 1, 1.0, 1), "an area still being filled stays covered");
        assert_eq!(s.step(&at(1000, 7, true)).event, EVENT_ARRIVED);
        let mut s = left();
        assert_eq!(s.step(&AreaSwapIn { panel: 0, ..early }).event, EVENT_ARRIVED, "a load screen that is gone waits for nothing");
    }

    #[test]
    fn it_stays_for_what_the_new_area_is_missing_and_not_for_ever() {
        let owed = |ms, panel, world| AreaSwapIn { owed: 1, ..at(ms, panel, world) };
        let mut s = left();
        for (ms, panel) in [(1000, 7), (1400, 7), (1600, 0), (9000, 0)] {
            let o = s.step(&owed(ms, panel, true));
            assert_eq!((o.event, o.shown, o.arrive, o.veil, o.hide), (EVENT_NONE, 1, 0.0, 1.0, 1), "{ms} ms");
        }
        let o = s.step(&at(9016, 0, true));
        assert_eq!((o.event, o.arrive, o.veil), (EVENT_ARRIVED, 1.0 / 256.0, 1.0));
        assert_eq!(s.step(&at(9516, 0, true)).event, EVENT_DONE);

        let mut s = left();
        s.step(&owed(1000, 7, true));
        assert_eq!(s.step(&owed(45_999, 0, true)).event, EVENT_NONE);
        assert_eq!(s.step(&owed(46_000, 0, true)).event, EVENT_ARRIVED, "45 s after it could have come");

        let mut s = left();
        s.step(&owed(1000, 7, true));
        s.step(&owed(40_000, 9, false));
        s.step(&owed(41_000, 9, true));
        assert_eq!(s.step(&owed(50_000, 0, true)).event, EVENT_NONE, "the next load has its own 45 s");

        let mut s = left();
        s.step(&owed(1000, 7, false));
        assert_eq!(s.step(&owed(1500, 0, false)).event, EVENT_LOST, "a load that ends nowhere is owed nothing");
    }

    /// With nothing missing, whatever the load screen does and however the frames fall, the interface is clear a tenth of a
    /// second after the new area's first frame and the effect is gone at half a second.
    #[test]
    fn it_never_outlasts_the_engines_own_fade() {
        for panel_ms in [0, 100, 500, 5000] {
            for gap in [7, 40, 90, 480, 900] {
                let mut s = left();
                s.step(&at(1000, 7, true));
                for ms in (1..).map(|n| n * gap).take_while(|ms| *ms < 3000) {
                    let o = s.step(&at(1000 + ms, if ms < panel_ms { 7 } else { 0 }, true));
                    assert!(ms < 100 || o.veil == 0.0, "the interface is covered {ms} ms after arriving");
                    assert_eq!(o.shown == 1, ms < 500, "{ms} ms after arriving, frames {gap} ms apart");
                }
            }
        }
    }

    #[test]
    fn the_load_screen_it_answered_starts_nothing_more() {
        let mut s = left();
        s.step(&at(1000, 7, true));
        s.step(&at(1600, 7, true));
        assert_eq!((s.step(&at(1616, 7, false)).event, s.phase), (EVENT_NONE, IDLE), "a frame without a world, its load screen still up");
        s.step(&at(1632, 7, true));
        assert_eq!(s.step(&at(1648, 9, false)).event, EVENT_LEFT, "another load's does");
        s.step(&at(2000, 9, true));
        s.step(&at(2100, 0, true));
        assert_eq!(s.step(&at(2116, 9, false)).event, EVENT_LEFT, "and so does the same one once it had gone, mid-arrival");
    }

    #[test]
    fn a_picture_drawn_between_two_steps_is_the_next_one_early() {
        let mut s = left();
        for ms in [66, 216, 616, 1216] {
            let of = |o: AreaSwapOut| [o.time, o.leave, o.arrive, o.progress];
            let a = of(s.step(&at(ms, 7, false)));
            let (early, b) = (waited(a, 0.05), of(s.step(&at(ms + 50, 7, false))));
            assert!(early.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4), "{early:?} {b:?}");
        }
    }

    #[test]
    fn a_login_and_an_old_world_frame_start_nothing() {
        let mut s = AreaSwapState::default();
        assert_eq!((s.step(&at(0, 7, false)).shown, s.phase), (0, IDLE));
        assert_eq!(s.step(&at(10, 7, true)).hide, 0);
        assert_eq!((s.step(&at(20, 7, false)).event, s.phase), (EVENT_NONE, IDLE), "its load screen fading over the first frames");
        s.step(&at(30, 0, true));
        assert_eq!((s.step(&at(1500, 7, false)).event, s.phase), (EVENT_NONE, IDLE));
    }

    #[test]
    fn a_load_screen_over_a_last_world_frame_leaves_after_it() {
        let mut s = AreaSwapState::default();
        s.step(&at(0, 0, true));
        assert_eq!(s.step(&at(16, 7, true)).event, EVENT_NONE);
        assert_eq!(s.step(&at(32, 7, false)).event, EVENT_LEFT);
    }

    #[test]
    fn a_load_that_ends_nowhere_lets_go() {
        let mut s = left();
        s.step(&at(1000, 7, false));
        assert_eq!(s.step(&at(1400, 0, false)).event, EVENT_NONE);
        assert_eq!((s.step(&at(1500, 0, false)).event, s.covering()), (EVENT_LOST, false));
    }

    #[test]
    fn progress_follows_the_bar_and_never_falls() {
        let mut s = left();
        let bar = |ms, progress| AreaSwapIn { progress, ..at(ms, 7, false) };
        let a = s.step(&bar(66, 0.5)).progress;
        assert!(a > 0.0 && a < 0.5, "{a}");
        assert_eq!(s.step(&bar(1000, 0.5)).progress, 0.5);
        assert_eq!(s.step(&bar(2000, 0.2)).progress, 0.5);
        assert_eq!(s.step(&bar(3000, f32::INFINITY)).progress, 1.0);
    }

    #[test]
    fn a_server_picks_the_style_but_not_over_a_player_who_wants_no_motion() {
        let mut s = left();
        let of = |s: &mut AreaSwapState, style, own| s.step(&AreaSwapIn { style, own, ..at(100, 7, false) }).style;
        assert_eq!([(3, 3), (3, 0), (4, 2)].map(|(style, own)| of(&mut s, style, own)), [3, 3, 4]);
        assert_eq!(of(&mut s, 3, STYLE_STILL), STYLE_STILL);
        assert_eq!(of(&mut s, STYLE_OFF, STYLE_STILL), STYLE_STILL);
    }

    #[test]
    fn turned_off_it_forgets() {
        let mut s = left();
        assert_eq!(s.step(&AreaSwapIn { style: STYLE_OFF, own: STYLE_OFF, ..at(100, 7, false) }), AreaSwapOut::default());
        let mut s = left();
        assert_eq!(s.step(&AreaSwapIn { enabled: 0, ..at(100, 7, false) }), AreaSwapOut::default());
        assert_eq!(s, AreaSwapState::default());
    }
}
