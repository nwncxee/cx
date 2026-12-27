//! What of an area is still heard while the next one loads (`sound.crossfade`; the rules are
//! `cx_core::services::sound_carry`).
//!
//! **Streams** (music, the ambient bed). `CNWCArea::UnloadArea` fades both out through `FadeAndStop`, but the engine's mute,
//! which it starts at the same time, stops every stream that is fading out as soon as it is done, half a second in. So the
//! playing Internal goes to CX's spare handle with no fade armed on it, which the mute leaves playing, and its gain is
//! CX's.
//!
//! **Area-wide loops** (sound objects with no position). The engine stops each and deletes its source and buffer. CX starts
//! a source of its own on the same buffer, at the same sample, before the engine stops its own, and keeps the buffer from
//! being deleted until it is done with it.
//!
//! Only what the engine stops inside the message that swaps two areas is carried: a server switch, the main menu and the
//! exit unload an area from elsewhere.

use super::super::sound_core::{al, api};
use super::*;
use crate::engine::engine_gen::fns::HandleServerToPlayerAreaFn;
use cx_core::services::sound_carry::{
    Mode, Part, SILENT, SoundCarryState, SoundName, is_area_wide_loop, sound_name,
};

/// The area message that unloads one area and loads the next.
const AREA_CHANGE_MINOR: u8 = 1;
const AREA_MSG_PRIORITY: i32 = 50;

static CARRY: SpinMutex<SoundCarryState> = SpinMutex::new(SoundCarryState::new());
static SLOT_AREA_MSG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

/// The OpenAL calls a carried sound takes. Those CX hooks go through the sound core's shims, never through this module's
/// own wrappers, which take the lock.
#[derive(Copy, Clone)]
struct CarryAl {
    gen_sources: unsafe extern "C" fn(i32, *mut u32),
    sourcei: unsafe extern "C" fn(u32, i32, i32),
    get_sourcei: unsafe extern "C" fn(u32, i32, *mut i32),
    get_sourcef: unsafe extern "C" fn(u32, i32, *mut f32),
    get_error: unsafe extern "C" fn() -> i32,
    sourcef: AlSourcefFn,
    play: al::SourceFn,
    stop: al::SourceFn,
    delete_sources: AlDeleteSourcesFn,
    delete_buffers: al::DeleteNamesFn,
}

impl CarryAl {
    /// None while OpenAL has no context, or a hook of its did not land.
    fn live() -> Option<Self> {
        if cxa_al_live_now() == 0 {
            return None;
        }
        #[cfg(test)]
        if tests::STAND_IN.load(Ordering::Acquire) {
            return Some(tests::AL);
        }
        let f = api::al_fns();
        // SAFETY: each slot holds the shim of the export the type names.
        unsafe {
            Some(CarryAl {
                gen_sources: f.gen_sources?,
                sourcei: f.sourcei?,
                get_sourcei: f.get_sourcei?,
                get_sourcef: f.get_sourcef?,
                get_error: f.get_error?,
                sourcef: crate::services::read_trampoline(&CXA_AL_SOURCEF)?,
                play: crate::services::read_trampoline(&CXA_AL_SOURCE_PLAY)?,
                stop: crate::services::read_trampoline(&CXA_AL_SOURCE_STOP)?,
                delete_sources: crate::services::read_trampoline(&CXA_AL_DELETE_SOURCES)?,
                delete_buffers: crate::services::read_trampoline(&CXA_AL_DELETE_BUFFERS)?,
            })
        }
    }

    fn gain_of(&self, src: u32) -> f32 {
        let mut gain = 0.0;
        // SAFETY: a source name and a float to write.
        unsafe { (self.get_sourcef)(src, al::AL_GAIN, &mut gain) };
        gain
    }

    fn int_of(&self, src: u32, param: i32) -> i32 {
        let mut value = 0;
        // SAFETY: a source name and an int to write.
        unsafe { (self.get_sourcei)(src, param, &mut value) };
        value
    }

    /// A source that goes on with what `src` plays, from the same sample and at `gain`; 0 when OpenAL refused.
    fn go_on(&self, src: u32, buf: u32, gain: f32) -> u32 {
        let mut own = 0u32;
        // SAFETY: OpenAL's documented arguments; the error is read before the engine's own next check sees it.
        unsafe {
            (self.gen_sources)(1, &mut own);
            if own == 0 {
                let _ = (self.get_error)();
                return 0;
            }
            (self.sourcei)(own, al::AL_BUFFER, buf as i32);
            (self.sourcei)(own, al::AL_LOOPING, al::AL_TRUE);
            (self.sourcei)(own, al::AL_SOURCE_RELATIVE, al::AL_TRUE);
            (self.sourcef)(own, al::AL_GAIN, gain);
            (self.sourcei)(own, al::AL_SAMPLE_OFFSET, self.int_of(src, al::AL_SAMPLE_OFFSET));
            (self.play)(own);
            if (self.get_error)() != al::AL_NO_ERROR {
                self.delete(own, 0);
                return 0;
            }
        }
        own
    }

    /// Ends a carried loop, and the buffer the engine left to it.
    fn delete(&self, src: u32, buf: u32) {
        // SAFETY: names CX owns.
        unsafe {
            (self.stop)(src);
            (self.sourcei)(src, al::AL_BUFFER, 0);
            (self.delete_sources)(1, &src);
            if buf != 0 {
                (self.delete_buffers)(1, &buf);
            }
            let _ = (self.get_error)();
        }
    }
}

fn now_ms() -> i64 {
    clock::monotonic_ms() as i64
}

fn wanted() -> bool {
    ARMED.load(Ordering::Acquire) && K_ENABLED.bool_or(true) && K_CROSSFADE.bool_or(true)
}

/// # Safety
/// `at` is 0 or the first of a `CResRef`'s 16 bytes.
unsafe fn name_at(at: *const u8) -> SoundName {
    // SAFETY: the caller's contract.
    sound_name(unsafe { core::ptr::read_unaligned(at.cast::<[u8; 16]>()) })
}

fn stream_file(src: CExoStreamingSoundSource) -> SoundName {
    // SAFETY: a live handle; its Internal is checked before it is read.
    unsafe {
        match src.internal() {
            0 => [0; 16],
            internal => name_at(CExoStreamingSoundSourceInternal::new(internal).file_ptr()),
        }
    }
}

fn is_playing(src: CExoStreamingSoundSource) -> bool {
    // SAFETY: a live handle.
    !src.is_null() && unsafe { src.stream_is_playing() }.unwrap_or(0) != 0
}

// ---- the area change ----

unsafe extern "C" fn on_area_message(msg: isize, minor: u8) -> i32 {
    let swaps = minor == AREA_CHANGE_MINOR && wanted();
    if swaps {
        CARRY.lock().leave(now_ms());
    }
    // SAFETY: the slot holds the next layer of this hook's own signature.
    let r = match unsafe { crate::services::read_slot::<HandleServerToPlayerAreaFn>(&SLOT_AREA_MSG) } {
        Some(next) => unsafe { next(msg, minor) },
        None => 0,
    };
    if swaps {
        let n = CARRY.lock().left();
        if n > 0 {
            crate::runtime::log::global_info(&format!("sound: {n} sound(s) of the area left play on through the load"));
        }
    }
    r
}

/// Before the hooks are committed. Without the hook every area change sounds as the engine has it.
pub(super) fn arm(ctx: &mut HostContext<'_>) {
    // SAFETY: the handler has the symbol's signature.
    let slot = unsafe { ctx.hooks.chain_handle_server_to_player_area(on_area_message, AREA_MSG_PRIORITY) };
    SLOT_AREA_MSG.store(slot.cast(), Ordering::Release);
    if slot.is_null() {
        ctx.log.info("sound: the area message has no hook here -- an area's sounds stop when it is left");
    }
}

/// The new area starts its own sounds next.
pub(super) fn arrive() {
    CARRY.lock().arrive(now_ms());
}

// ---- streams ----

/// `FadeAndStop` on channel `ch`, whose handle `src` plays. True when nothing is left for the crossfade to do.
pub(super) fn on_fade(ch: usize, src: CExoStreamingSoundSource, spare: CExoStreamingSoundSource) -> bool {
    let Some(al) = CarryAl::live() else { return false };
    fade_with(&al, ch, src, spare)
}

fn fade_with(al: &CarryAl, ch: usize, src: CExoStreamingSoundSource, spare: CExoStreamingSoundSource) -> bool {
    let now = now_ms();
    let playing = stream_al_source(src);
    let level = al.gain_of(playing);
    // No engine call is made with the lock held: each sets gains, which takes it again.
    let (carried, leaving) = {
        let c = CARRY.lock();
        (c.stream(ch as u8), c.leaving())
    };
    if let Some(v) = carried {
        // One spare, two sounds that are to go: the quieter one goes at once.
        if v.gain(now) >= level {
            if leaving {
                CARRY.lock().hold_again(ch as u8, now);
            }
            // SAFETY: the engine's live handle.
            unsafe { src.stream_stop() };
            return true;
        }
        CARRY.lock().drop_stream(ch as u8);
    }
    // The engine fades it itself from here, or it is carried anew.
    CARRY.lock().forget(playing, now);
    if !leaving || level < SILENT {
        return false;
    }
    // SAFETY: two live handles, each with an Internal; the engine's lists are keyed by the Internal.
    unsafe {
        if is_playing(spare) {
            spare.stream_stop();
        }
        if !CARRY.lock().hold(playing, stream_file(src), Part::Stream(ch as u8), level) {
            return false;
        }
        let (old, idle) = (src.internal(), spare.internal());
        spare.set_internal(old);
        src.set_internal(idle);
        src.stream_set_looping(i32::from(ch as i32 == STREAM_CH_BED));
    }
    STREAM_PARKED[ch].store(true, Ordering::Release);
    true
}

/// The engine plays on `handle` what CX still carries: it gets the carried stream back in place of the one it began.
fn give_back(ch: usize, handle: CExoStreamingSoundSource) {
    let spare = CExoStreamingSoundSource::new(STREAM_SPARE[ch].load(Ordering::Acquire));
    if spare.is_null() || !is_playing(handle) || !CARRY.lock().stream_matches(ch as u8, stream_file(handle)) {
        return;
    }
    // SAFETY: two live handles; the spare's Internal is the carried stream, and what was begun stops in the spare, where
    // tick_streams frees it.
    unsafe {
        let volume = handle.stream_get_volume().unwrap_or(0);
        handle.stream_stop();
        let (begun, carried) = (handle.internal(), spare.internal());
        handle.set_internal(carried);
        spare.set_internal(begun);
        CARRY.lock().stream_back(ch as u8, now_ms());
        handle.stream_set_volume(volume);
    }
    crate::runtime::log::global_info(if ch as i32 == STREAM_CH_BED {
        "sound: both areas have the same ambience -- it plays on"
    } else {
        "sound: both areas have the same music -- it plays on"
    });
}

// ---- area-wide loops ----

/// A 2D voice of the engine's began.
///
/// # Safety
/// `src` is the engine's source, just played.
pub(super) unsafe fn on_loop_started(src: CExoSoundSourceInternal) {
    // SAFETY: the caller's contract.
    unsafe {
        if src.is_null() || !is_area_wide_loop(src.group(), src.looping() != 0) {
            return;
        }
        let voice = src.voice2d();
        if voice.is_null() || voice.source() == 0 {
            return;
        }
        if let Some(al) = CarryAl::live() {
            loop_started(&al, voice.source(), name_at(src.resref_ptr()));
        }
    }
}

fn loop_started(al: &CarryAl, src: u32, name: SoundName) {
    let carried = {
        let gain = al.gain_of(src);
        let mut c = CARRY.lock();
        c.track_loop(src, name);
        c.match_loop(name, src, gain, now_ms())
    };
    if let Some((own, gain)) = carried {
        // SAFETY: two live sources over the same sound: at the same sample the two sum to one.
        unsafe {
            (al.sourcei)(src, al::AL_SAMPLE_OFFSET, al.int_of(own, al::AL_SAMPLE_OFFSET));
            (al.sourcef)(own, al::AL_GAIN, gain);
        }
        crate::runtime::log::global_info("sound: both areas have the same area-wide loop -- it plays on");
    }
}

fn loop_stopping(al: &CarryAl, src: u32) {
    let Some(name) = ({
        let c = CARRY.lock();
        if c.leaving() && c.has_room() { c.loop_name(src) } else { None }
    }) else {
        return;
    };
    let (level, buf) = (al.gain_of(src), al.int_of(src, al::AL_BUFFER) as u32);
    if level < SILENT || buf == 0 {
        return;
    }
    let own = al.go_on(src, buf, level);
    if own != 0 {
        CARRY.lock().hold(own, name, Part::Loop { buf }, level);
    }
}

// ---- the wrappers around the sound core's shims ----

/// The gain OpenAL is told where the engine asks for `value`.
pub(super) fn engine_gain(src: u32, value: f32) -> f32 {
    let (told, twin) = CARRY.lock().engine_gain(src, value, now_ms());
    if let Some((own, gain)) = twin
        && let Some(al) = CarryAl::live()
    {
        // SAFETY: a source CX still has.
        unsafe { (al.sourcef)(own, al::AL_GAIN, gain) };
    }
    told
}

pub(super) fn forget(src: u32) {
    CARRY.lock().forget(src, now_ms());
}

pub(super) unsafe extern "C" fn on_al_source_stop(src: u32) {
    // A statement of its own: in the condition the guard would live as long as the block, which takes the lock again.
    let leaving = CARRY.lock().leaving();
    if leaving && let Some(al) = CarryAl::live() {
        loop_stopping(&al, src);
    }
    // SAFETY: the export's own signature and the caller's argument.
    unsafe {
        if let Some(f) = crate::services::read_trampoline::<al::SourceFn>(&CXA_AL_SOURCE_STOP) {
            f(src);
        }
    }
}

pub(super) unsafe extern "C" fn on_al_delete_buffers(n: i32, bufs: *const u32) {
    // SAFETY: the export's own signature.
    let Some(delete) = (unsafe { crate::services::read_trampoline::<al::DeleteNamesFn>(&CXA_AL_DELETE_BUFFERS) }) else {
        return;
    };
    // SAFETY: alDeleteBuffers takes n names.
    let names = if n > 0 && !bufs.is_null() { unsafe { core::slice::from_raw_parts(bufs, n as usize) } } else { &[] };
    let kept = {
        let c = CARRY.lock();
        names.iter().any(|&b| c.owns_buffer(b))
    };
    if !kept {
        // SAFETY: the caller's arguments.
        unsafe { delete(n, bufs) };
        return;
    }
    for b in names {
        if !CARRY.lock().owns_buffer(*b) {
            // SAFETY: one name of the caller's.
            unsafe { delete(1, b) };
        }
    }
}

// ---- once a frame, and the exit ----

pub(super) fn tick() {
    let now = now_ms();
    if !wanted() || CARRY.lock().lost(unsafe { !current_area().is_null() }, now) {
        CARRY.lock().arrive(now);
    }
    let Some(al) = CarryAl::live() else { return };
    // SAFETY: main thread, as every caller of the engine's ambience.
    let amb = unsafe { current_ambience() };
    if !amb.is_null() && unsafe { amb.truncated() } == 0 {
        for (ch, handle) in unsafe { [amb.music(), amb.ambient()] }.into_iter().enumerate() {
            if CARRY.lock().stream(ch as u8).is_some() {
                give_back(ch, handle);
            }
        }
    }
    tick_with(&al, now);
}

fn tick_with(al: &CarryAl, now: i64) {
    let acts = CARRY.lock().tick(now);
    for act in acts.into_iter().flatten() {
        let v = act.voice;
        if let Some(gain) = act.gain {
            // SAFETY: a source CX still has.
            unsafe { (al.sourcef)(v.src, al::AL_GAIN, gain) };
        }
        match (act.over, v.part, v.mode) {
            (true, Part::Loop { buf }, _) => al.delete(v.src, buf),
            (true, Part::Stream(ch), Mode::Alone) => {
                let spare = STREAM_SPARE[usize::from(ch)].load(Ordering::Acquire);
                if spare != 0 {
                    // SAFETY: CX's own handle.
                    unsafe { CExoStreamingSoundSource::new(spare).stream_stop() };
                }
            }
            _ => {}
        }
    }
}

/// The engine is about to tear its sound down: CX's own sources and buffers go, and the streams are park_streams'.
pub(super) fn shut_down() {
    let voices = CARRY.lock().clear();
    if let Some(al) = CarryAl::live() {
        for v in voices.into_iter().flatten() {
            if let Part::Loop { buf } = v.part {
                al.delete(v.src, buf);
            }
        }
    }
}

pub(super) fn reset_for_test() {
    #[cfg(test)]
    tests::STAND_IN.store(false, Ordering::Release);
    SLOT_AREA_MSG.store(core::ptr::null_mut(), Ordering::Release);
    let _ = CARRY.lock().clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::knobs::bind_bool;

    const RAIN: SoundName = *b"sow_wt_rainlgti1";

    /// What the stand-in for OpenAL holds: 16 sources, by name.
    #[derive(Copy, Clone, Default, Debug, PartialEq)]
    struct FakeSource {
        made: bool,
        playing: bool,
        buf: i32,
        offset: i32,
        gain: f32,
    }
    struct FakeAlState {
        sources: [FakeSource; 16],
        deleted: [bool; 16],
    }
    static FAKE: SpinMutex<FakeAlState> =
        SpinMutex::new(FakeAlState { sources: [FakeSource { made: false, playing: false, buf: 0, offset: 0, gain: 0.0 }; 16], deleted: [false; 16] });

    unsafe extern "C" fn gen_sources(_: i32, out: *mut u32) {
        let mut f = FAKE.lock();
        let at = (1..16).find(|&i| !f.sources[i].made).unwrap();
        f.sources[at] = FakeSource { made: true, ..FakeSource::default() };
        unsafe { *out = at as u32 };
    }
    unsafe extern "C" fn sourcei(src: u32, param: i32, value: i32) {
        let s = &mut FAKE.lock().sources[src as usize];
        match param {
            al::AL_BUFFER => s.buf = value,
            al::AL_SAMPLE_OFFSET => s.offset = value,
            _ => {}
        }
    }
    unsafe extern "C" fn get_sourcei(src: u32, param: i32, out: *mut i32) {
        let s = FAKE.lock().sources[src as usize];
        unsafe { *out = if param == al::AL_BUFFER { s.buf } else { s.offset } };
    }
    unsafe extern "C" fn get_sourcef(src: u32, _: i32, out: *mut f32) {
        unsafe { *out = FAKE.lock().sources[src as usize].gain };
    }
    unsafe extern "C" fn get_error() -> i32 {
        al::AL_NO_ERROR
    }
    unsafe extern "C" fn sourcef(src: u32, _: i32, value: f32) {
        FAKE.lock().sources[src as usize].gain = value;
    }
    unsafe extern "C" fn play(src: u32) {
        FAKE.lock().sources[src as usize].playing = true;
    }
    unsafe extern "C" fn stop(src: u32) {
        FAKE.lock().sources[src as usize].playing = false;
    }
    unsafe extern "C" fn delete_sources(_: i32, srcs: *const u32) {
        FAKE.lock().sources[unsafe { *srcs } as usize] = FakeSource::default();
    }
    unsafe extern "C" fn delete_buffers(_: i32, bufs: *const u32) {
        FAKE.lock().deleted[unsafe { *bufs } as usize] = true;
    }

    /// OpenAL is the stand-in below, also where the hooks themselves ask for it.
    pub(super) static STAND_IN: AtomicBool = AtomicBool::new(false);
    unsafe extern "C" fn al_live() -> i32 {
        1
    }

    pub(super) const AL: CarryAl = CarryAl {
        gen_sources,
        sourcei,
        get_sourcei,
        get_sourcef,
        get_error,
        sourcef,
        play,
        stop,
        delete_sources,
        delete_buffers,
    };

    /// The engine's loop on source 1 over buffer 5, at sample 4321.
    fn up() {
        super::super::reset_for_test();
        let mut f = FAKE.lock();
        *f = FakeAlState { sources: [FakeSource::default(); 16], deleted: [false; 16] };
        f.sources[1] = FakeSource { made: true, playing: true, buf: 5, offset: 4321, gain: 0.7 };
        drop(f);
        CXA_AL_DELETE_BUFFERS.store(delete_buffers as *const () as *mut c_void, Ordering::Release);
        CXA_AL_DELETE_SOURCES.store(delete_sources as *const () as *mut c_void, Ordering::Release);
        CXA_AL_SOURCE_STOP.store(stop as *const () as *mut c_void, Ordering::Release);
        CXA_AL_LIVE.store(al_live as *const () as *mut c_void, Ordering::Release);
        STAND_IN.store(true, Ordering::Release);
        loop_started(&AL, 1, RAIN);
    }

    /// What ShutDownSource does with a 2D voice.
    fn engine_stops(src: u32, buf: u32) {
        unsafe {
            on_al_source_stop(src);
            on_al_delete_sources(1, &src);
            on_al_delete_buffers(1, &buf);
        }
    }

    fn source(i: usize) -> FakeSource {
        FAKE.lock().sources[i]
    }

    #[test]
    fn a_loop_of_the_area_left_goes_on_from_its_sample_until_it_has_faded() {
        let _lock = super::super::tests::TEST_LOCK.lock();
        up();
        CARRY.lock().leave(0);
        engine_stops(1, 5);
        assert_eq!(CARRY.lock().left(), 1);
        let carried = FakeSource { made: true, playing: true, buf: 5, offset: 4321, gain: 0.7 };
        assert_eq!(source(2), carried);
        assert!(!FAKE.lock().deleted[5], "its buffer is still played from");

        tick_with(&AL, 9_000);
        assert_eq!(source(2), carried);
        CARRY.lock().arrive(10_000);
        tick_with(&AL, 11_000);
        assert!(source(2).gain < 0.7 && source(2).gain > 0.0);
        tick_with(&AL, 12_000);
        assert_eq!(source(2), FakeSource::default());
        assert!(FAKE.lock().deleted[5]);
        super::super::reset_for_test();
    }

    #[test]
    fn a_loop_both_areas_have_is_joined_at_its_sample() {
        let _lock = super::super::tests::TEST_LOCK.lock();
        up();
        CARRY.lock().leave(0);
        engine_stops(1, 5);
        CARRY.lock().left();
        FAKE.lock().sources[2].offset = 999;
        // the new area's own, muted behind the load screen
        FAKE.lock().sources[3] = FakeSource { made: true, playing: true, buf: 6, offset: 0, gain: 0.0 };
        loop_started(&AL, 3, RAIN);
        assert_eq!(source(3).offset, 999);
        assert_eq!(engine_gain(3, 0.0), 0.0);
        // no frame passes, and the two are still one sound's worth
        assert_eq!(engine_gain(3, 0.25), 0.25);
        assert!((source(2).gain - 0.45).abs() < 1e-3);
        CARRY.lock().arrive(clock::monotonic_ms() as i64);
        assert_eq!(engine_gain(3, 0.7), 0.7);
        tick_with(&AL, clock::monotonic_ms() as i64);
        assert!(!source(2).made && FAKE.lock().deleted[5] && source(3).playing);
        super::super::reset_for_test();
    }

    #[test]
    fn a_loop_stopped_in_play_or_with_no_volume_is_let_go() {
        let _lock = super::super::tests::TEST_LOCK.lock();
        up();
        engine_stops(1, 5);
        assert!(!source(2).made && FAKE.lock().deleted[5]);
        up();
        FAKE.lock().sources[1].gain = 0.0;
        CARRY.lock().leave(0);
        engine_stops(1, 5);
        assert!(!source(2).made && FAKE.lock().deleted[5]);
        super::super::reset_for_test();
    }

    #[test]
    fn the_exit_leaves_no_source_or_buffer_of_cx() {
        let _lock = super::super::tests::TEST_LOCK.lock();
        up();
        CARRY.lock().leave(0);
        engine_stops(1, 5);
        assert!(source(2).playing);
        shut_down();
        assert!(!source(2).made && FAKE.lock().deleted[5]);
        super::super::reset_for_test();
    }

    unsafe extern "C" fn area_message(_: isize, _: u8) -> i32 {
        i32::from(CARRY.lock().leaving())
    }

    #[test]
    fn only_the_message_that_swaps_areas_carries_anything() {
        let _lock = super::super::tests::TEST_LOCK.lock();
        super::super::reset_for_test();
        let _ = bind_bool(b"sound.enabled", true, true);
        let _ = bind_bool(b"sound.crossfade", true, true);
        ARMED.store(true, Ordering::Release);
        let mut next = area_message as *const () as usize as isize;
        SLOT_AREA_MSG.store((&mut next as *mut isize).cast(), Ordering::Release);
        assert_eq!(unsafe { on_area_message(0, 4) }, 0);
        assert_eq!(unsafe { on_area_message(0, AREA_CHANGE_MINOR) }, 1);
        assert!(!CARRY.lock().leaving());
        let _ = bind_bool(b"sound.crossfade", false, false);
        assert_eq!(unsafe { on_area_message(0, AREA_CHANGE_MINOR) }, 0);
        let _ = bind_bool(b"sound.crossfade", true, true);
        super::super::reset_for_test();
    }
}
