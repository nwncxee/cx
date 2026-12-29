//! How long the picture of an area load stays for what the player would see missing: the textures of what is near them
//! ([`near`](crate::alloy::db::fold::near)) and the programs still being built. The load's cover (C# `LightmapBake.Hold`) and the
//! area-change effect ([`area_swap`](crate::ui::area_swap)) both go by it.
//!
//! It is armed when the server is told that the area is loaded, and runs from the first frame that shows the area with the player
//! in it. It is over as soon as nothing is missing, when nothing has come for [`STALL_MS`] ([`BUILD_STALL_MS`] while a program is
//! being built), and when it has taken all the time the player gives it (`ui.loadwait`), whatever the counts say by then
//! ([`verdict`]). The player may end it before that.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Milliseconds in which nothing came after which the rest is not waited for.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STALL_MS: u64 = 3_000;
/// The same while a program is being built. A driver takes up to 7 s over the first pipeline of a lit program (an RTX 3070 with the
/// driver's own cache off), and the count stands still until it has it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUILD_STALL_MS: u64 = 15_000;
/// Milliseconds that [`A_FEW`] missing things are given before a cover goes up for them. The game's own load screen still hides most
/// of the area for so long, and a cover that is gone again at once is a flicker.
pub const FLICKER_MS: u64 = 250;
pub const A_FEW: u32 = 8;
/// Milliseconds a picture may stand still before it has to say what it waits for.
pub const SILENT_MS: u64 = 1_000;

/// [`Waits::event`]: what this frame was to the wait.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NOTHING: u8 = 0;
pub const BEGAN: u8 = 1;
/// It is over: nothing is missing, nothing comes any more, or its time is up.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IN: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STALLED: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAP: u8 = 4;

/// Whether the wait is over, and why, with so much missing. Times are milliseconds: since it began, since something last came, and
/// the most it may take.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == NOTHING <==> ((textures > 0 || builds > 0) && waited < most
            && quiet < (if builds > 0 { BUILD_STALL_MS } else { STALL_MS })),
        r == IN <==> (textures == 0 && builds == 0),
        r == CAP ==> waited >= most,
))]
pub const fn verdict(textures: u32, builds: u32, waited: u64, quiet: u64, most: u64) -> u8 {
    let stall = if builds > 0 { BUILD_STALL_MS } else { STALL_MS };
    if textures == 0 && builds == 0 {
        IN
    } else if waited >= most {
        CAP
    } else if quiet >= stall {
        STALLED
    } else {
        NOTHING
    }
}

/// What a frame of a load saw.
#[derive(Clone, Copy, Debug, Default)]
pub struct Seen {
    /// A clock's milliseconds.
    pub now: u64,
    /// The frame shows the area, and the player is in it.
    pub placed: bool,
    /// Textures missing near the player, and draws and passes that sat the frame out for a build.
    pub textures: i32,
    pub builds: i32,
    /// Textures landed or failed since the start, wherever they are drawn.
    pub filed: i64,
    /// The most it may take, in milliseconds.
    pub most: u64,
}

/// What the picture is to do (C# mirror `LoadProgress.Waits`, 20 bytes). All 0 outside a wait.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Waits {
    /// Seconds since it began.
    pub time: f32,
    /// How much of what was missing has come, 0 to 1.
    pub done: f32,
    pub textures: i32,
    pub builds: i32,
    /// The picture that is up stays.
    pub stays: u8,
    /// Where none is up, one is worth it.
    pub cover: u8,
    /// It has to say what it waits for.
    pub says: u8,
    pub event: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Phase {
    #[default]
    Idle,
    Armed,
    Going,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LoadWait {
    phase: Phase,
    /// When it began, and when something last came.
    began: u64,
    came: u64,
    /// The last frame's counts, and the most that was missing in any.
    textures: i32,
    builds: i32,
    filed: i64,
    most: u32,
}

impl LoadWait {
    pub const fn new() -> Self {
        Self { phase: Phase::Idle, began: 0, came: 0, textures: 0, builds: 0, filed: 0, most: 0 }
    }

    /// An area is loaded, and is about to be shown.
    pub fn arm(&mut self) {
        *self = Self { phase: Phase::Armed, ..Self::new() };
    }

    /// It is over, or does not come to be.
    pub fn end(&mut self) {
        self.phase = Phase::Idle;
    }

    /// Armed or under way: a picture that stands before the area is shown is to stand for that too.
    pub fn owed(&self) -> bool {
        self.phase != Phase::Idle
    }

    pub fn going(&self) -> bool {
        self.phase == Phase::Going
    }

    /// One frame.
    pub fn step(&mut self, s: &Seen) -> Waits {
        let mut event = NOTHING;
        if self.phase == Phase::Armed && s.placed {
            *self = Self { phase: Phase::Going, began: s.now, came: s.now, textures: s.textures, builds: s.builds, filed: s.filed, most: 0 };
            event = BEGAN;
        }
        if self.phase != Phase::Going {
            return Waits::default();
        }
        if s.filed != self.filed || s.textures < self.textures || s.builds < self.builds {
            self.came = s.now;
        }
        (self.textures, self.builds, self.filed) = (s.textures, s.builds, s.filed);
        let count = |n: i32| u32::try_from(n).unwrap_or(0);
        let (textures, builds) = (count(s.textures), count(s.builds));
        let left = textures.saturating_add(builds);
        self.most = self.most.max(left);
        let waited = s.now.saturating_sub(self.began);
        let over = verdict(textures, builds, waited, s.now.saturating_sub(self.came), s.most);
        let stays = over == NOTHING;
        if !stays {
            self.end();
            event = over;
        }
        Waits {
            time: waited as f32 / 1000.0,
            done: 1.0 - left as f32 / self.most.max(1) as f32,
            textures: s.textures,
            builds: s.builds,
            stays: stays.into(),
            cover: (stays && (left > A_FEW || waited >= FLICKER_MS)).into(),
            says: (stays && waited >= SILENT_MS).into(),
            event,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOST: u64 = 20_000;

    fn seen(now: u64, textures: i32, builds: i32, filed: i64) -> Seen {
        Seen { now: 5_000 + now, placed: true, textures, builds, filed, most: MOST }
    }

    fn armed() -> LoadWait {
        let mut w = LoadWait::new();
        w.arm();
        w
    }

    #[test]
    fn it_runs_from_the_areas_first_frame_until_nothing_is_missing() {
        let mut w = armed();
        for ms in [0, 9_000, 40_000] {
            assert_eq!(w.step(&Seen { placed: false, ..seen(ms, 0, 0, 0) }), Waits::default(), "the area is not shown yet");
            assert!(w.owed() && !w.going());
        }
        let first = w.step(&seen(50_000, 30, 10, 7));
        assert_eq!((first.event, first.stays, first.time, first.done, first.textures, first.builds), (BEGAN, 1, 0.0, 0.0, 30, 10));
        let mid = w.step(&seen(52_000, 0, 10, 40));
        assert_eq!((mid.event, mid.stays, mid.time, mid.done), (NOTHING, 1, 2.0, 0.75));
        let last = w.step(&seen(52_016, 0, 0, 40));
        assert_eq!((last.event, last.stays, last.done, w.owed()), (IN, 0, 1.0, false), "at once");
        assert_eq!(w.step(&seen(52_032, 9, 9, 41)), Waits::default(), "what is asked for later is not this load's");
    }

    #[test]
    fn an_area_that_is_all_there_waits_no_frame() {
        let mut w = armed();
        let o = w.step(&seen(0, 0, 0, 3));
        assert_eq!((o.event, o.stays, o.time, w.owed()), (IN, 0, 0.0, false));
    }

    /// Whatever comes counts: a texture of what is far off, one of what is near, a program.
    #[test]
    fn it_is_over_three_seconds_after_the_last_thing_came() {
        let mut w = armed();
        w.step(&seen(0, 5, 1, 0));
        for (ms, textures, builds, filed) in [(2_900, 5, 0, 0), (5_800, 5, 0, 1), (8_700, 4, 0, 1), (11_000, 6, 0, 1), (11_699, 6, 0, 1)] {
            assert_eq!(w.step(&seen(ms, textures, builds, filed)).stays, 1, "{ms} ms");
        }
        let o = w.step(&seen(11_700, 6, 0, 1));
        assert_eq!((o.event, o.stays, w.owed()), (STALLED, 0, false), "that more is missing is nothing come");
    }

    /// The first pipeline of a lit program was seen to take 3.0 to 7.2 s, in which no count moves.
    #[test]
    fn a_program_is_given_fifteen_seconds_where_a_texture_is_given_three() {
        let over = |textures, builds| {
            let mut w = armed();
            w.step(&seen(0, textures, builds, 0));
            (1..200).map(|n| n * 100).find(|&ms| w.step(&seen(ms, textures, builds, 0)).event == STALLED)
        };
        assert_eq!([over(3, 0), over(3, 1), over(0, 1)], [Some(3_000), Some(15_000), Some(15_000)]);
        let mut w = armed();
        w.step(&seen(0, 3, 1, 0));
        assert_eq!(w.step(&seen(7_200, 3, 0, 0)).stays, 1, "it is built, and the textures have three seconds from then");
        assert_eq!((w.step(&seen(10_199, 3, 0, 0)).stays, w.step(&seen(10_200, 3, 0, 0)).event), (1, STALLED));
    }

    #[test]
    fn one_that_is_ended_does_not_come_back() {
        for going in [false, true] {
            let mut w = armed();
            if going {
                w.step(&seen(0, 5, 0, 0));
            }
            w.end();
            assert_eq!((w.step(&seen(16, 5, 0, 1)), w.owed()), (Waits::default(), false));
        }
    }

    #[test]
    fn a_few_missing_things_are_no_flicker_and_a_still_picture_speaks() {
        let at = |textures, builds, ms| {
            let mut w = armed();
            w.step(&seen(0, textures, builds, 0));
            let o = w.step(&seen(ms, textures, builds, 1));
            (o.cover, o.says)
        };
        assert_eq!([at(8, 0, 249), at(8, 0, 250), at(5, 4, 16), at(900, 0, 999), at(1, 0, 1_000)], [(0, 0), (1, 0), (1, 0), (1, 0), (1, 1)]);
    }

    /// No counts, however wrong, keep it past the time it is given, or past the last thing that came by more than they are given.
    #[test]
    fn it_always_ends() {
        let mut rng = 0x10ad_u64;
        let mut roll = |n: u64| {
            rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (rng >> 33) % n
        };
        for _ in 0..if cfg!(miri) { 20 } else { 5_000 } {
            let (most, busy) = (roll(46) * 1_000, roll(3));
            let (mut w, mut s, mut came) = (armed(), Seen { placed: true, most, ..Seen::default() }, 0);
            loop {
                let was = s;
                match roll(3 + busy) {
                    0 => (s.textures, s.builds) = (i32::MIN + roll(9) as i32, i32::MAX - roll(9) as i32),
                    1 => s.textures = roll(40) as i32 - 3,
                    2 => s.builds = roll(40) as i32 - 3,
                    _ => s.filed += 1,
                }
                if s.filed != was.filed || s.textures < was.textures || s.builds < was.builds {
                    came = s.now;
                }
                if w.step(&s).stays == 0 {
                    break;
                }
                let given = if s.builds > 0 { 15_000 } else { 3_000 };
                assert!(s.now < most && s.now < came + given, "{s:?} stays, though the last thing came at {came}");
                s.now += 1 + roll(700);
            }
            assert!(!w.owed());
        }
    }
}
