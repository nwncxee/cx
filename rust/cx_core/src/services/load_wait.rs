//! How long the picture of an area load stays for what the player would see missing: the textures of what is near them
//! ([`near`](crate::alloy::db::fold::near)) and the programs still being built. The load's cover (C# `LightmapBake.Hold`) and the
//! area-change effect ([`area_swap`](crate::ui::area_swap)) both go by it.
//!
//! It is armed when the server is told that the area is loaded, and runs from the first frame that shows the area with the player
//! in it. It is over as soon as nothing is missing, when nothing has come for [`STALL_MS`] ([`BUILD_STALL_MS`] while a program is
//! being built), and when it has taken all the time the player gives it (`ui.loadwait`), whatever the counts say by then
//! ([`verdict`]). The player may end it before that.
//!
//! Where no picture is up when it begins, one goes up if what is missing is [`worth`] it, and only before the player sees the
//! area ([`UNSEEN_MS`]): after that there is nothing left to wait with, and the rest comes in view.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Milliseconds in which nothing came after which the rest is not waited for.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STALL_MS: u64 = 3_000;
/// The same while a program is being built. A driver takes up to 7 s over the first pipeline of a lit program (an RTX 3070 with the
/// driver's own cache off), and the count stands still until it has it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUILD_STALL_MS: u64 = 15_000;
/// Milliseconds from the area's first frame in which a picture may go up: the game's own load screen, which fades out over 500,
/// still hides most of the area. Later it would come down over an area that the player sees and may be walking in.
pub const UNSEEN_MS: u64 = 250;
/// So many textures come in view without a picture.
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
/// It is over because no picture is up: what is missing was not worth one, or whatever was up is gone.
pub const SEEN: u8 = 5;

/// Whether so much missing is worth a picture. A build always is: a draw that waits for one is not there at all, and it may be
/// all the ground of the area. A texture has something plain in its place.
pub const fn worth(textures: u32, builds: u32) -> bool {
    builds > 0 || textures > A_FEW
}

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
    /// A picture is before the player: the load's cover, or the area-change effect.
    pub picture: bool,
    /// Textures missing near the player, and draws and passes that sat the frame out for a build. A frame that does not show the
    /// area says nothing about its draws: the last one that did still stands.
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
    /// Where none is up, one goes up.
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
        let builds = if s.placed { s.builds } else { self.builds };
        if s.filed != self.filed || s.textures < self.textures || builds < self.builds {
            self.came = s.now;
        }
        (self.textures, self.builds, self.filed) = (s.textures, builds, s.filed);
        let count = |n: i32| u32::try_from(n).unwrap_or(0);
        let (textures, builds) = (count(s.textures), count(builds));
        let left = textures.saturating_add(builds);
        self.most = self.most.max(left);
        let waited = s.now.saturating_sub(self.began);
        let mut over = verdict(textures, builds, waited, s.now.saturating_sub(self.came), s.most);
        if over == NOTHING && !s.picture && waited >= UNSEEN_MS {
            over = SEEN;
        }
        let stays = over == NOTHING;
        if !stays {
            self.end();
            event = over;
        }
        Waits {
            time: waited as f32 / 1000.0,
            done: 1.0 - left as f32 / self.most.max(1) as f32,
            textures: self.textures,
            builds: self.builds,
            stays: stays.into(),
            cover: (stays && worth(textures, builds)).into(),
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
        Seen { now: 5_000 + now, placed: true, picture: true, textures, builds, filed, most: MOST }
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
    fn a_frame_without_the_area_leaves_its_builds_as_they_were() {
        let mut w = armed();
        w.step(&seen(0, 0, 3, 0));
        let o = w.step(&Seen { placed: false, ..seen(16, 0, 0, 0) });
        assert_eq!((o.stays, o.builds), (1, 3));
        assert_eq!(w.step(&seen(32, 0, 0, 0)).event, IN);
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
    fn a_picture_goes_up_for_one_build_or_for_more_than_a_few_textures() {
        let first = |textures, builds| {
            let o = armed().step(&Seen { picture: false, ..seen(0, textures, builds, 0) });
            (o.stays, o.cover)
        };
        assert_eq!([first(8, 0), first(9, 0), first(0, 1), first(0, 0)], [(1, 0), (1, 1), (1, 1), (0, 0)]);
    }

    /// The game's load screen is half gone after the quarter of a second.
    #[test]
    fn none_goes_up_over_an_area_that_the_player_sees() {
        let bare = |ms, textures| Seen { picture: false, ..seen(ms, textures, 0, 0) };
        let mut w = armed();
        w.step(&bare(0, 3));
        assert_eq!((w.step(&bare(249, 9)).cover, w.owed()), (1, true), "more is found missing in time");
        let o = w.step(&bare(250, 900));
        assert_eq!((o.event, o.stays, o.cover, w.owed()), (SEEN, 0, 0, false));

        let mut w = armed();
        w.step(&seen(0, 900, 0, 0));
        assert_eq!(w.step(&seen(2_900, 900, 0, 0)).stays, 1, "one that is up stays");
        assert_eq!(w.step(&bare(2_916, 900)).event, SEEN, "and nothing takes the place of one that is gone");
    }

    #[test]
    fn a_picture_that_stands_still_says_what_it_waits_for() {
        let says = |ms| {
            let mut w = armed();
            w.step(&seen(0, 1, 0, 0));
            w.step(&seen(ms, 1, 0, 1)).says
        };
        assert_eq!([says(999), says(1_000)], [0, 1]);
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
            let (mut w, mut s, mut came) = (armed(), Seen { placed: true, picture: roll(9) > 0, most, ..Seen::default() }, 0);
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
                assert!(s.picture || s.now < 250, "{s:?} stays, and nothing hides the area");
                s.now += 1 + roll(700);
            }
            assert!(!w.owed());
        }
    }
}
