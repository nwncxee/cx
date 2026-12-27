//! What is heard over an area change (`sound.crossfade`): the music, the ambient bed and the area-wide loops of the area
//! being left play on until the new area is heard, and then give way to it.
//!
//! The engine mutes everything over half a second when it unloads an area and brings it back over the same time once the
//! new one stands. A sound carried over is out of its reach: the gain here is what OpenAL is told, whatever the engine
//! asks for. Once the new area is heard ([`SoundCarryState::arrive`]) each carried sound is one of three things:
//!
//! - [`Mode::Alone`]: the new area does not play it. It fades out over [`FADE_MS`].
//! - [`Mode::Back`]: a stream the new area plays too. The engine has it again, and the gain it was left at is a floor under
//!   the engine's own until that has caught up, so it never stops.
//! - [`Mode::Twin`]: a loop the new area plays too, from a source of the engine's own, at the same place in the sample. The
//!   carried one gives what the engine's lacks, so the two make one steady sound.
//!
//! Pure: times are milliseconds of any one clock, sources and buffers are OpenAL's names.

/// Milliseconds a carried sound the new area does not play takes to go.
pub const FADE_MS: i64 = 1500;
/// Milliseconds the engine takes to bring its own volumes back after a load; what it plays again waits that long.
pub const RETURN_MS: i64 = 500;
/// Milliseconds a carried sound waits, once the new area is heard, for the engine to start the same one.
pub const GRACE_MS: i64 = 250;
/// Milliseconds after which a load that never ended is given up on.
pub const LOST_MS: i64 = 60_000;
/// The least gain worth carrying.
pub const SILENT: f32 = 0.001;
/// Two gains this close sound the same: no call is made for less.
const STEP: f32 = 0.0005;

/// Sounds carried at once, streams included.
pub const MAX_VOICES: usize = 10;
/// Area-wide loops known to be playing at once.
pub const MAX_LOOPS: usize = 24;

/// `prioritygroups.2da`'s rows for what a sound object plays without a position: one loop, and a single sound the engine
/// itself turns into a loop because nothing comes between its repeats.
const GROUP_AREA_WIDE_LOOP: u8 = 2;
const GROUP_AREA_WIDE: u8 = 19;

/// A sound's resref, lower case, NUL padded.
pub type SoundName = [u8; 16];

/// The name of the engine's `CResRef` bytes.
pub fn sound_name(raw: [u8; 16]) -> SoundName {
    let mut name = [0u8; 16];
    for (to, from) in name.iter_mut().zip(raw) {
        if from == 0 {
            break;
        }
        *to = from.to_ascii_lowercase();
    }
    name
}

/// A 2D voice of this priority group is an area's own loop.
pub fn is_area_wide_loop(group: u8, looping: bool) -> bool {
    looping && (group == GROUP_AREA_WIDE_LOOP || group == GROUP_AREA_WIDE)
}

/// What a carried sound is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The engine's own stream (its channel), kept in CX's spare handle.
    Stream(u8),
    /// A source of CX's over the buffer the engine left.
    Loop { buf: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Alone,
    Back,
    /// The engine's source that plays the same loop.
    Twin(u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voice {
    /// The OpenAL source whose gain is set here.
    pub src: u32,
    pub name: SoundName,
    pub part: Part,
    pub mode: Mode,
    /// The gain it was carried at.
    level: f32,
    /// The gain the engine last asked for: of this source, or of its twin.
    engine: f32,
    /// When it began to give way; None while the load lasts.
    from: Option<i64>,
    /// The gain OpenAL was last told.
    told: f32,
}

impl Voice {
    fn fade(&self, now: i64) -> f32 {
        let Some(from) = self.from else { return 1.0 };
        let wait = if self.mode == Mode::Alone { GRACE_MS } else { RETURN_MS };
        let gone = now.saturating_sub(from).saturating_sub(wait).clamp(0, FADE_MS);
        1.0 - gone as f32 / FADE_MS as f32
    }

    /// What OpenAL plays it at.
    pub fn gain(&self, now: i64) -> f32 {
        let fade = self.fade(now);
        match self.mode {
            Mode::Alone => self.level * fade,
            Mode::Back => (self.level * fade).max(self.engine),
            Mode::Twin(_) => (self.level - self.engine).max(0.0) * fade,
        }
    }

    fn done(&self, now: i64) -> bool {
        self.from.is_some()
            && (self.fade(now) <= 0.0 || (self.mode != Mode::Alone && self.engine >= self.level * self.fade(now)))
    }

    /// It goes on from the gain it has now, as `mode`.
    fn become_mode(&mut self, mode: Mode, engine: f32, now: i64) {
        self.level = self.gain(now);
        self.from = self.from.map(|_| now);
        self.mode = mode;
        self.engine = engine;
    }
}

/// What a tick asks of one voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Act {
    pub voice: Voice,
    /// The gain to tell OpenAL, when it is a new one.
    pub gain: Option<f32>,
    /// It is over, and no longer kept here: a loop's source and buffer are to be deleted, a stream alone is to be stopped,
    /// and one the engine has back is the engine's.
    pub over: bool,
}

/// Everything carried, and the loops that could be.
pub struct SoundCarryState {
    voices: [Option<Voice>; MAX_VOICES],
    loops: [(u32, SoundName); MAX_LOOPS],
    /// The engine is inside the message that swaps the areas: what it stops now is the area being left.
    leaving: bool,
    /// Since when the load runs; None once the new area is heard.
    left: Option<i64>,
}

impl Default for SoundCarryState {
    fn default() -> Self {
        Self::new()
    }
}

impl SoundCarryState {
    pub const fn new() -> Self {
        SoundCarryState { voices: [None; MAX_VOICES], loops: [(0, [0; 16]); MAX_LOOPS], leaving: false, left: None }
    }

    /// The engine starts to swap the areas.
    pub fn leave(&mut self, now: i64) {
        self.leaving = true;
        self.left = Some(now);
    }

    /// The swap is done; the load screen still stands. The number of sounds carried.
    pub fn left(&mut self) -> usize {
        self.leaving = false;
        self.voices.iter().flatten().filter(|v| v.from.is_none()).count()
    }

    pub fn leaving(&self) -> bool {
        self.leaving
    }

    /// The new area is heard from now on.
    pub fn arrive(&mut self, now: i64) {
        self.left = None;
        for v in self.voices.iter_mut().flatten() {
            v.from = v.from.or(Some(now));
        }
    }

    /// Whether a load that began has come to nothing: no area is left to be heard, or it took too long.
    pub fn lost(&self, has_area: bool, now: i64) -> bool {
        !self.leaving && self.left.is_some_and(|at| !has_area || now.saturating_sub(at) > LOST_MS)
    }

    pub fn has_room(&self) -> bool {
        self.voices.iter().any(Option::is_none)
    }

    /// Carries what `src` plays, at the gain it has. False when there is no room.
    pub fn hold(&mut self, src: u32, name: SoundName, part: Part, level: f32) -> bool {
        let Some(slot) = self.voices.iter_mut().find(|v| v.is_none()) else { return false };
        *slot = Some(Voice { src, name, part, mode: Mode::Alone, level, engine: 0.0, from: None, told: level });
        true
    }

    fn stream_mut(&mut self, ch: u8) -> Option<&mut Option<Voice>> {
        self.voices
            .iter_mut()
            .find(|v| matches!(v, Some(Voice { part: Part::Stream(c), mode: Mode::Alone, .. }) if *c == ch))
    }

    /// The stream in channel `ch`'s spare, if one is carried there.
    pub fn stream(&self, ch: u8) -> Option<Voice> {
        self.voices.iter().flatten().copied().find(|v| v.part == Part::Stream(ch) && v.mode == Mode::Alone)
    }

    /// Another load began while the stream still gave way: it is carried again, from the gain it has.
    pub fn hold_again(&mut self, ch: u8, now: i64) {
        if let Some(Some(v)) = self.stream_mut(ch) {
            v.level = v.gain(now);
            v.from = None;
        }
    }

    /// The spare of `ch` is wanted for something louder.
    pub fn drop_stream(&mut self, ch: u8) {
        if let Some(slot) = self.stream_mut(ch) {
            *slot = None;
        }
    }

    /// Whether the engine starting `name` on `ch` is the carried stream, which the engine is to have back instead. Only once
    /// the new area is heard: until then the engine may still change its mind.
    pub fn stream_matches(&self, ch: u8, name: SoundName) -> bool {
        name[0] != 0 && self.stream(ch).is_some_and(|v| v.from.is_some() && v.name == name)
    }

    /// The engine has the stream of `ch` back.
    pub fn stream_back(&mut self, ch: u8, now: i64) {
        if let Some(Some(v)) = self.stream_mut(ch) {
            v.become_mode(Mode::Back, 0.0, now);
        }
    }

    /// A 2D loop of an area began on `src`.
    pub fn track_loop(&mut self, src: u32, name: SoundName) {
        if src == 0 || name[0] == 0 {
            return;
        }
        if let Some(l) = self.loops.iter_mut().find(|l| l.0 == src || l.0 == 0) {
            *l = (src, name);
        }
    }

    /// The name of the area's loop `src` plays.
    pub fn loop_name(&self, src: u32) -> Option<SoundName> {
        self.loops.iter().find(|l| src != 0 && l.0 == src).map(|l| l.1)
    }

    /// The engine began `name` on `twin`, at `engine`: the carried source that plays the same, if any, which is its twin from
    /// now on, and the gain that source takes at once.
    pub fn match_loop(&mut self, name: SoundName, twin: u32, engine: f32, now: i64) -> Option<(u32, f32)> {
        let v = self.voices.iter_mut().flatten().find(|v| {
            matches!(v.part, Part::Loop { .. }) && v.mode == Mode::Alone && name[0] != 0 && v.name == name
        })?;
        v.become_mode(Mode::Twin(twin), engine, now);
        v.told = v.gain(now);
        Some((v.src, v.told))
    }

    /// The engine sets `src`'s gain: what OpenAL is to be told, and the carried twin of `src` with the gain it takes at the
    /// same moment. A frame later would not do: the end of a load can hold the main thread for seconds, and the two would
    /// sound on top of each other for as long.
    pub fn engine_gain(&mut self, src: u32, value: f32, now: i64) -> (f32, Option<(u32, f32)>) {
        for v in self.voices.iter_mut().flatten() {
            if v.mode == Mode::Twin(src) || v.src == src {
                v.engine = value;
                v.told = v.gain(now);
                return if v.src == src { (v.told, None) } else { (value, Some((v.src, v.told))) };
            }
        }
        (value, None)
    }

    /// The engine deletes `src`, or fades it out itself.
    pub fn forget(&mut self, src: u32, now: i64) {
        if src == 0 {
            return;
        }
        for l in self.loops.iter_mut().filter(|l| l.0 == src) {
            *l = (0, [0; 16]);
        }
        for slot in &mut self.voices {
            match slot {
                Some(v) if v.src == src => *slot = None,
                Some(v) if v.mode == Mode::Twin(src) => v.become_mode(Mode::Alone, 0.0, now),
                _ => {}
            }
        }
    }

    /// Whether a carried loop still plays from `buf`, so the engine may not delete it.
    pub fn owns_buffer(&self, buf: u32) -> bool {
        buf != 0 && self.voices.iter().flatten().any(|v| v.part == Part::Loop { buf })
    }

    /// One frame: what is to be done for each voice. Those that are over are gone from here.
    pub fn tick(&mut self, now: i64) -> [Option<Act>; MAX_VOICES] {
        let mut acts = [None; MAX_VOICES];
        for (slot, act) in self.voices.iter_mut().zip(&mut acts) {
            let Some(v) = slot else { continue };
            let (gain, over) = (v.gain(now), v.done(now));
            let news = (gain - v.told).abs() >= STEP || (over && gain != v.told);
            if news {
                v.told = gain;
            }
            if news || over {
                *act = Some(Act { voice: *v, gain: news.then_some(gain), over });
            }
            if over {
                *slot = None;
            }
        }
        acts
    }

    /// The engine tears its sound down: everything carried, which is no longer kept here.
    pub fn clear(&mut self) -> [Option<Voice>; MAX_VOICES] {
        core::mem::replace(self, Self::new()).voices
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAIN: SoundName = *b"sow_wt_rainlgti1";
    const WIND: SoundName = *b"windgrassloop\0\0\0";

    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-3, "{a} is not {b}");
    }

    /// A load from 1000 to 5000 ms with one loop carried.
    fn carried() -> SoundCarryState {
        let mut c = SoundCarryState::new();
        c.track_loop(7, RAIN);
        c.leave(1000);
        assert_eq!(c.loop_name(7), Some(RAIN));
        assert!(c.hold(70, RAIN, Part::Loop { buf: 3 }, 0.8));
        c.forget(7, 1000);
        assert_eq!(c.left(), 1);
        c
    }

    fn gain(c: &SoundCarryState, now: i64) -> f32 {
        c.voices.iter().flatten().next().map_or(0.0, |v| v.gain(now))
    }

    #[test]
    fn a_name_is_lower_case_and_ends_at_its_nul() {
        assert_eq!(sound_name(*b"SOW_wt_RainLgti1"), RAIN);
        assert_eq!(sound_name(*b"WindGrassLoop\0xy"), WIND);
    }

    #[test]
    fn only_an_areas_unplaced_loops_are_carried() {
        assert!(is_area_wide_loop(2, true));
        assert!(is_area_wide_loop(19, true));
        assert!(!is_area_wide_loop(2, false));
        assert!(!is_area_wide_loop(3, true));
        assert!(!is_area_wide_loop(9, true));
    }

    #[test]
    fn a_carried_sound_holds_its_gain_while_the_load_lasts() {
        let mut c = carried();
        assert!(c.tick(4900).iter().all(Option::is_none));
        near(gain(&c, 4900), 0.8);
        assert!(c.owns_buffer(3) && !c.owns_buffer(0));
    }

    #[test]
    fn what_the_new_area_lacks_fades_out_once_it_is_heard() {
        let mut c = carried();
        c.arrive(5000);
        near(gain(&c, 5000 + GRACE_MS), 0.8);
        near(gain(&c, 5000 + GRACE_MS + FADE_MS / 2), 0.4);
        let acts = c.tick(5000 + GRACE_MS + FADE_MS);
        let act = acts.iter().flatten().next().unwrap();
        assert!(act.over && act.voice.src == 70);
        assert!(!c.owns_buffer(3));
    }

    #[test]
    fn a_loop_both_areas_play_never_changes_level() {
        let mut c = carried();
        // the engine starts it muted, behind its load screen
        assert_eq!(c.match_loop(RAIN, 8, 0.0, 4000), Some((70, 0.8)));
        // and may hold it half way, with no frame in between, for as long as the load holds the main thread
        let (engine, twin) = c.engine_gain(8, 0.3, 4100);
        assert_eq!(engine, 0.3);
        near(twin.unwrap().1, 0.5);
        assert_eq!(c.engine_gain(8, 0.0, 4900), (0.0, Some((70, 0.8))));
        c.arrive(5000);
        for ms in (0..=RETURN_MS).step_by(50) {
            let engine = 0.8 * ms as f32 / RETURN_MS as f32;
            assert_eq!(c.engine_gain(8, engine, 5000 + ms).0, engine);
            near(engine + gain(&c, 5000 + ms), 0.8);
        }
        assert!(c.tick(5000 + RETURN_MS).iter().flatten().any(|a| a.over));
    }

    #[test]
    fn a_loop_the_new_area_plays_quieter_settles_to_it() {
        let mut c = carried();
        c.arrive(5000);
        assert_eq!(c.match_loop(RAIN, 8, 0.0, 5000), Some((70, 0.8)));
        c.engine_gain(8, 0.3, 5500);
        near(gain(&c, 5500), 0.5);
        near(gain(&c, 5500 + FADE_MS / 2), 0.25);
        assert!(c.tick(5500 + FADE_MS).iter().flatten().any(|a| a.over));
    }

    #[test]
    fn a_twin_that_goes_leaves_the_carried_one_alone() {
        let mut c = carried();
        c.match_loop(RAIN, 8, 0.0, 4000);
        c.forget(8, 4500);
        near(gain(&c, 4900), 0.8);
        assert_eq!(c.match_loop(WIND, 9, 0.0, 4900), None);
        assert_eq!(c.match_loop(RAIN, 9, 0.0, 4900), Some((70, 0.8)));
    }

    #[test]
    fn a_stream_the_engine_gets_back_never_drops_under_its_level() {
        let mut c = SoundCarryState::new();
        c.leave(0);
        assert!(c.hold(5, RAIN, Part::Stream(1), 0.6));
        c.left();
        // the engine's mute goes nowhere
        near(c.engine_gain(5, 0.0, 400).0, 0.6);
        assert!(!c.stream_matches(1, RAIN), "the engine may still change its mind");
        c.arrive(3000);
        assert!(c.stream_matches(1, RAIN) && !c.stream_matches(0, RAIN) && !c.stream_matches(1, WIND));
        c.stream_back(1, 3000);
        assert!(c.stream(1).is_none());
        near(c.engine_gain(5, 0.1, 3100).0, 0.6);
        near(c.engine_gain(5, 0.6, 3500).0, 0.6);
        assert!(c.tick(3500).iter().flatten().any(|a| a.over));
        // it is the engine's from here
        near(c.engine_gain(5, 0.2, 3600).0, 0.2);
    }

    #[test]
    fn a_stream_found_late_goes_on_from_where_its_fade_had_come() {
        let mut c = SoundCarryState::new();
        c.leave(0);
        c.hold(5, RAIN, Part::Stream(1), 0.6);
        c.left();
        c.arrive(1000);
        let half = 1000 + GRACE_MS + FADE_MS / 2;
        near(gain(&c, half), 0.3);
        c.stream_back(1, half);
        near(gain(&c, half), 0.3);
        near(c.engine_gain(5, 0.5, half + 100).0, 0.5);
    }

    #[test]
    fn a_second_load_carries_on_what_still_gave_way() {
        let mut c = SoundCarryState::new();
        c.leave(0);
        c.hold(5, RAIN, Part::Stream(1), 0.6);
        c.left();
        c.arrive(1000);
        let half = 1000 + GRACE_MS + FADE_MS / 2;
        c.leave(half);
        c.hold_again(1, half);
        assert_eq!(c.left(), 1);
        near(gain(&c, half + 9000), 0.3);
        c.arrive(half + 9000);
        near(gain(&c, half + 9000 + GRACE_MS + FADE_MS), 0.0);
    }

    #[test]
    fn a_load_that_ends_nowhere_is_given_up_on() {
        let mut c = SoundCarryState::new();
        assert!(!c.lost(false, 0));
        c.leave(0);
        assert!(!c.lost(false, 10), "the old area goes before the new one is made");
        c.left();
        assert!(c.lost(false, 20));
        assert!(!c.lost(true, LOST_MS));
        assert!(c.lost(true, LOST_MS + 1));
        c.arrive(LOST_MS + 1);
        assert!(!c.lost(false, LOST_MS + 2));
    }

    #[test]
    fn a_full_table_carries_no_more() {
        let mut c = SoundCarryState::new();
        c.leave(0);
        for i in 0..MAX_VOICES as u32 {
            assert!(c.has_room() && c.hold(i + 1, WIND, Part::Loop { buf: i + 1 }, 0.5));
        }
        assert!(!c.has_room() && !c.hold(99, WIND, Part::Loop { buf: 99 }, 0.5));
        assert_eq!(c.clear().iter().flatten().count(), MAX_VOICES);
        assert!(c.has_room());
    }
}
