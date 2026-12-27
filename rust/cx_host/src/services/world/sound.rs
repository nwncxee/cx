//! Pure-Rust Steam Audio host service (`SoundService`, `SoundStreams`, `SoundExit`, `SoundScene`).
//!
//! Loading the OpenAL and Steam Audio libraries remains in the thin C# cold shell, while every engine hook,
//! stream-crossfade swap, teardown parking, acoustic-scene gate, and knob push runs here, over the mixer in
//! [`super::sound_core`].

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{
    AtomicBool, AtomicI32, AtomicI64, AtomicIsize, AtomicPtr, AtomicU32, AtomicU64, Ordering,
};

use cx_core::framework::frame_plan::PHASE_COUNT;
use cx_core::services::sound::{
    CATEGORY_TARGETS_DB, CxaConfig, CxaMeta, CxaStats, EMPTY_SECONDS, FADE_RAMP, MUTE_BG_OFF,
    SCENE_SAMPLE_EVERY, STREAM_CH_BED, area_material, db_to_lin, device_hrtf, device_layout,
    device_limiter, device_master, is_ui_sound_group, music_duck_level, rain_wet_scale,
    reverb_mode, scale_ui_gain, should_mute_background, should_override_2d_loop,
    sound_scene_should_send, step_window_state, stream_channel, stream_should_crossfade,
    voice_budget_bytes, window_state_from_flags,
};
use cx_core::ui::sound::{
    ACTION_PLAY_RAW, ACTION_SUBSTITUTE_CLOSE, ACTION_SUBSTITUTE_OPEN, ACTION_SUPPRESS, CUE_NONE,
    RES_TYPE_WAV, SAMPLE_RATE, classify_ui_cue, decide_ui_sound, synthesize_close, synthesize_open,
};

use crate::engine::abi::{ResRef, ResRefArg, VectorArg};
use crate::platform::clock;
use crate::engine::engine_gen::fns::{
    SoundInitializeFn, SoundPlayOn2DVoiceFn, SoundPlayOn3DVoiceFn, SoundSetEnvironmentFn,
    SoundShutDownFn, SoundSourceSetPositionFn, StreamFadeAndStopFn, WinMessageHandlerFn,
};
use crate::engine::engine_gen::views::{
    CExoSoundSourceInternal, CExoSoundStreamThread, CExoStreamingSoundSource,
    CExoStreamingSoundSourceInternal, CKeyTableEntry, CNWCAmbientSound, CNWCArea,
};
use crate::engine::engine_gen::{LayoutId, SymId};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::{HostContext, RustService};
use crate::platform::sync::SpinMutex;

mod carry;

const REQUIRED_BOOT_SYMS: [SymId; 2] = [SymId::SoundShutDown, SymId::ExoSoundStreamThread];
const REQUIRED_BOOT_CLASSES: [&str; 1] = ["CExoSoundStreamThread"];

const REQUIRED_SOUND_SYMS: [SymId; 14] = [
    SymId::SoundPlayOn3DVoice,
    SymId::SoundPlayOn2DVoice,
    SymId::SoundSourceSetPosition,
    SymId::SoundSetEnvironment,
    SymId::SoundInitialize,
    SymId::StreamFadeAndStop,
    SymId::StreamCtor,
    SymId::StreamReset,
    SymId::StreamStartFade,
    SymId::StreamIsPlaying,
    SymId::StreamStop,
    SymId::StreamGetVolume,
    SymId::StreamSetVolume,
    SymId::StreamSetLooping,
];

const REQUIRED_SOUND_CLASSES: [&str; 6] = [
    "CExoSoundSourceInternal",
    "C3DVoice",
    "C2DVoice",
    "CNWCAmbientSound",
    "CExoStreamingSoundSource",
    "CExoStreamingSoundSourceInternal",
];

/// What `push_character` reads. Missing, sound plays on and its simulation listens from the engine's listener.
const CHARACTER_CLASSES: [&str; 2] = ["CClientExoAppInternal", "CNWCObject"];

const POST_PRESENT_PHASE: usize = PHASE_COUNT - 1;
const STREAM_THREAD_CYCLE_MS: u32 = 20;
const WIN_MSG_CHAIN_PRIORITY: i32 = 200;

/// The mixer's entry points (`sound_core::api::table`), held as a table so tests can stand in for any of them.
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct CxAudioApi {
    pub shim: Option<unsafe extern "C" fn(which: i32) -> isize>,
    pub set_original: Option<unsafe extern "C" fn(which: i32, fn_ptr: isize)>,
    pub config: Option<unsafe extern "C" fn(cfg: *const CxaConfig)>,
    pub device: Option<unsafe extern "C" fn(hrtf: i32, limiter: i32, master: f32, channels: i32)>,
    pub test_tone: Option<unsafe extern "C" fn() -> i32>,
    pub music: Option<unsafe extern "C" fn(level: f32)>,
    pub rain: Option<unsafe extern "C" fn(wet: f32)>,
    pub underwater: Option<
        unsafe extern "C" fn(
            muffle: f32,
            music_src0: u32,
            music_src1: u32,
            amb_src0: u32,
            amb_src1: u32,
        ),
    >,
    pub al_live: Option<unsafe extern "C" fn() -> i32>,
    pub shutdown: Option<unsafe extern "C" fn() -> i32>,
    pub resampler: Option<unsafe extern "C" fn(name: *const u8) -> i32>,
    pub attach: Option<unsafe extern "C" fn()>,
    pub tick: Option<unsafe extern "C" fn()>,
    pub begin3d: Option<unsafe extern "C" fn(meta: *const CxaMeta)>,
    pub end3d: Option<unsafe extern "C" fn()>,
    pub move_src: Option<unsafe extern "C" fn(src: u32, x: f32, y: f32, z: f32)>,
    pub character: Option<unsafe extern "C" fn(pos: *const f32)>,
    pub environment: Option<unsafe extern "C" fn(row: i32)>,
    pub preset_row: Option<unsafe extern "C" fn(label: *const u8) -> i32>,
    pub scene: Option<
        unsafe extern "C" fn(
            verts: *const f32,
            nv: i32,
            tris: *const i32,
            nt: i32,
            bake: i32,
            material: i32,
        ) -> i32,
    >,
    pub stats: Option<unsafe extern "C" fn(s: *mut CxaStats)>,
    pub error: Option<unsafe extern "C" fn(buf: *mut u8, len: i32) -> i32>,
    pub describe: Option<unsafe extern "C" fn(buf: *mut u8, len: i32) -> i32>,
    pub render_priority: Option<unsafe extern "C" fn(buf: *mut u8, len: i32) -> i32>,
    pub ready: Option<unsafe extern "C" fn() -> i32>,
}

/// Cold managed callbacks for UI notices and Alloy static-scene gather/rain state.
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SoundHostCallbacks {
    pub notice: Option<unsafe extern "C" fn(sink_only: u8, msg: *const u8, len: usize) -> u8>,
    pub static_slot_count: Option<unsafe extern "C" fn() -> i32>,
    pub gather_and_send_scene: Option<unsafe extern "C" fn(first: u8, mat: i32, slots: i32)>,
    pub rain_density: Option<unsafe extern "C" fn() -> f32>,
    pub underwater_muffle: Option<unsafe extern "C" fn() -> f32>,
}

// ---- Sound knobs ----
static K_ENABLED: KnobRef = KnobRef::new(b"sound.enabled");
static K_OUTPUT: KnobRef = KnobRef::new(b"sound.output");
static K_LAYOUT: KnobRef = KnobRef::new(b"sound.layout");
static K_OCCLUSION: KnobRef = KnobRef::new(b"sound.occlusion");
static K_REVERB: KnobRef = KnobRef::new(b"sound.reverb");
static K_REVERB_DB: KnobRef = KnobRef::new(b"sound.reverblevel");
static K_RAIN_DB: KnobRef = KnobRef::new(b"sound.rainreverb");
static K_PATHING: KnobRef = KnobRef::new(b"sound.pathing");
static K_CURVE: KnobRef = KnobRef::new(b"sound.curve");
static K_AIR: KnobRef = KnobRef::new(b"sound.air");
static K_PLACE_LOOPS: KnobRef = KnobRef::new(b"sound.placeloops");
static K_FIX3D: KnobRef = KnobRef::new(b"sound.level3d");
static K_PITCH_VAR: KnobRef = KnobRef::new(b"sound.pitchvariance");
static K_RANDOM_START: KnobRef = KnobRef::new(b"sound.randomstart");
static K_DETUNE: KnobRef = KnobRef::new(b"sound.detune");
static K_DRIFT_DB: KnobRef = KnobRef::new(b"sound.drift");
static K_DUP_CAP: KnobRef = KnobRef::new(b"sound.copies");
static K_NORMALIZE: KnobRef = KnobRef::new(b"sound.normalize");
static K_SHELF_DB: KnobRef = KnobRef::new(b"sound.ambienttreble");
static K_DUCK_DB: KnobRef = KnobRef::new(b"sound.duck");
static K_CROSSFADE: KnobRef = KnobRef::new(b"sound.crossfade");
static K_AMBIENT: KnobRef = KnobRef::new(b"sound.ambient");
static K_FOOTSTEPS: KnobRef = KnobRef::new(b"sound.footsteps");
static K_COMBAT: KnobRef = KnobRef::new(b"sound.combat");
static K_SPELLS: KnobRef = KnobRef::new(b"sound.spells");
static K_VOICES: KnobRef = KnobRef::new(b"sound.voices");
static K_OTHER: KnobRef = KnobRef::new(b"sound.other");
static K_MASTER: KnobRef = KnobRef::new(b"sound.master");
static K_UI: KnobRef = KnobRef::new(b"sound.ui");
static K_MUTE_BG: KnobRef = KnobRef::new(b"sound.mutebg");
static K_COMPRESSOR: KnobRef = KnobRef::new(b"sound.compressor");
static K_LIMITER: KnobRef = KnobRef::new(b"sound.limiter");
static K_RAYS: KnobRef = KnobRef::new(b"sound.rays");
static K_BOUNCES: KnobRef = KnobRef::new(b"sound.bounces");
static K_DURATION: KnobRef = KnobRef::new(b"sound.duration");
static K_ORDER: KnobRef = KnobRef::new(b"sound.order");
static K_ROLLOFF: KnobRef = KnobRef::new(b"sound.rolloff");
static K_TAPER: KnobRef = KnobRef::new(b"sound.fade");
static K_VOICES_3D: KnobRef = KnobRef::new(b"sound.voices3d");
static K_VOICES_2D: KnobRef = KnobRef::new(b"sound.voices2d");
static K_UI_STOCK_SOUNDS: KnobRef = KnobRef::new(b"ui.stocksounds");

const MAX_UI_SOURCES: usize = 64;

struct SoundRuntimeState {
    api: CxAudioApi,
    cbs: SoundHostCallbacks,
    pending_failure: Option<String>,
    resampler_cstr: Vec<u8>,
    /// This build's layout can say where the player character stands.
    character_known: bool,
    // SoundScene cold tracking:
    scene_area: isize,
    scene_area_id: u32,
    scene_frame: u32,
    scene_count: i32,
    scene_sent: i32,
    scene_changed_at: i64,
    scene_sent_at: i64,
    scene_entered_at: i64,
    scene_said_empty: bool,
    scene_was_off: bool,
    ui_open_pcm: Option<Arc<[i16]>>,
    ui_close_pcm: Option<Arc<[i16]>>,
    // Live 2D GUI voice gain tracking (zero-alloc fixed table; cleared on alDeleteSources / teardown):
    ui_play_tid: u64,
    ui_sources: [(u32, f32); MAX_UI_SOURCES],
    ui_source_count: usize,
}

impl SoundRuntimeState {
    const fn new() -> Self {
        Self {
            api: CxAudioApi {
                shim: None,
                set_original: None,
                config: None,
                device: None,
                test_tone: None,
                music: None,
                rain: None,
                underwater: None,
                al_live: None,
                shutdown: None,
                resampler: None,
                attach: None,
                tick: None,
                begin3d: None,
                end3d: None,
                move_src: None,
                character: None,
                environment: None,
                preset_row: None,
                scene: None,
                stats: None,
                error: None,
                describe: None,
                render_priority: None,
                ready: None,
            },
            cbs: SoundHostCallbacks {
                notice: None,
                static_slot_count: None,
                gather_and_send_scene: None,
                rain_density: None,
                underwater_muffle: None,
            },
            pending_failure: None,
            resampler_cstr: Vec::new(),
            character_known: false,
            scene_area: 0,
            scene_area_id: 0,
            scene_frame: 0,
            scene_count: 0,
            scene_sent: 0,
            scene_changed_at: 0,
            scene_sent_at: 0,
            scene_entered_at: 0,
            scene_said_empty: false,
            scene_was_off: false,
            ui_open_pcm: None,
            ui_close_pcm: None,
            ui_play_tid: 0,
            ui_sources: [(0, 0.0); MAX_UI_SOURCES],
            ui_source_count: 0,
        }
    }

    fn track_ui_source(&mut self, src: u32, raw_gain: f32) {
        if src == 0 {
            return;
        }
        for slot in &mut self.ui_sources[..self.ui_source_count] {
            if slot.0 == src {
                slot.1 = raw_gain;
                return;
            }
        }
        if self.ui_source_count < MAX_UI_SOURCES {
            self.ui_sources[self.ui_source_count] = (src, raw_gain);
            self.ui_source_count += 1;
        } else {
            self.ui_sources[0] = (src, raw_gain);
        }
    }

    fn update_tracked_ui_source(&mut self, src: u32, raw_gain: f32) -> bool {
        if src == 0 {
            return false;
        }
        for slot in &mut self.ui_sources[..self.ui_source_count] {
            if slot.0 == src {
                slot.1 = raw_gain;
                return true;
            }
        }
        false
    }

    fn untrack_ui_source(&mut self, src: u32) {
        if src == 0 {
            return;
        }
        for i in 0..self.ui_source_count {
            if self.ui_sources[i].0 == src {
                self.ui_source_count -= 1;
                self.ui_sources[i] = self.ui_sources[self.ui_source_count];
                self.ui_sources[self.ui_source_count] = (0, 0.0);
                return;
            }
        }
    }

    fn clear_ui_sources(&mut self) {
        self.ui_play_tid = 0;
        self.ui_source_count = 0;
    }
}

static STATE: SpinMutex<SoundRuntimeState> = SpinMutex::new(SoundRuntimeState::new());

static ARMED: AtomicBool = AtomicBool::new(false);
static DESCRIBED: AtomicBool = AtomicBool::new(false);
static RESAMPLER_PUSHED: AtomicBool = AtomicBool::new(false);
static SAID_REFUSED: AtomicBool = AtomicBool::new(false);

static ROW_INTERIOR: AtomicI32 = AtomicI32::new(-1);
static ROW_EXTERIOR: AtomicI32 = AtomicI32::new(-1);
static LAST_ENV: AtomicI32 = AtomicI32::new(-1);
static RAIN_WET_BITS: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
static UW_MUFFLE_BITS: AtomicU32 = AtomicU32::new(0.0f32.to_bits());
static UW_MUSIC_SRC0: AtomicU32 = AtomicU32::new(0);
static UW_MUSIC_SRC1: AtomicU32 = AtomicU32::new(0);
static UW_AMB_SRC0: AtomicU32 = AtomicU32::new(0);
static UW_AMB_SRC1: AtomicU32 = AtomicU32::new(0);
static STATS_AT_TICKS: AtomicI64 = AtomicI64::new(0);

static APP_MANAGER_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static STREAM_THREAD_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static MAIN_WINDOW_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static RES_MAN_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

// OpenAL wrappers around the sound core's shims:
// - `alBufferData` (SH_BufferData = 0): one-shot 2D UI cue PCM substitution
// - `alSourcef` (SH_Sourcef = 2) & `alDeleteSources` (SH_DeleteSources = 6): `sound.ui` gain scaling
type AlBufferDataFn = unsafe extern "C" fn(u32, i32, *const c_void, i32, i32);
type AlSourcefFn = unsafe extern "C" fn(u32, i32, f32);
type AlDeleteSourcesFn = unsafe extern "C" fn(i32, *const u32);
const SH_BUFFER_DATA: usize = 0;
const SH_DELETE_BUFFERS: usize = 1;
const SH_SOURCEF: usize = 2;
const SH_SOURCE_PLAY: usize = 3;
const SH_SOURCE_STOP: usize = 4;
const SH_DELETE_SOURCES: usize = 6;
const AL_FORMAT_MONO16: i32 = 0x1101;
const AL_GAIN: i32 = 0x100A;
static AL_BUFFER_DATA_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_AL_BUFFER_DATA: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static AL_SOURCEF_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_AL_SOURCEF: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static AL_DELETE_SOURCES_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_AL_DELETE_SOURCES: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_AL_DELETE_BUFFERS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_AL_SOURCE_PLAY: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_AL_SOURCE_STOP: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);
static UI_PCM_TID: AtomicU64 = AtomicU64::new(0);
static UI_PCM_PTR: AtomicPtr<i16> = AtomicPtr::new(core::ptr::null_mut());
static UI_PCM_BYTES: AtomicI32 = AtomicI32::new(0);
static UI_PCM_RATE: AtomicI32 = AtomicI32::new(0);

// Window focus/minimized state for `sound.mutebg` (main thread). Defaults to focused & visible so
// audio is never muted blind when SDL cannot report window state.
static WIN_FOCUSED: AtomicBool = AtomicBool::new(true);
static WIN_MINIMIZED: AtomicBool = AtomicBool::new(false);
static BG_MUTED: AtomicBool = AtomicBool::new(false);

// Engine hook trampolines
static PLAY_3D_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static PLAY_2D_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SET_POS_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SET_ENV_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static INIT_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SHUTDOWN_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static FADE_STOP_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_WIN_MSG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

// Fast-path cached fn pointers mirrored from CxAudioApi on boot
static CXA_BEGIN3D: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_END3D: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_MOVE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_CHARACTER: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_AL_LIVE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_ENV: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_MUSIC: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_RAIN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_UNDERWATER: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_ATTACH: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_TICK: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CXA_READY: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

// SoundStreams spare handles (`CExoStreamingSoundSource` wrappers, process-lifetime)
static STREAM_SPARE: [AtomicIsize; 2] = [AtomicIsize::new(0), AtomicIsize::new(0)];
static STREAM_PARKED: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];

#[inline]
fn cache_hot_api(api: &CxAudioApi) {
    crate::services::store_opt_fn(&CXA_BEGIN3D, api.begin3d);
    crate::services::store_opt_fn(&CXA_END3D, api.end3d);
    crate::services::store_opt_fn(&CXA_MOVE, api.move_src);
    crate::services::store_opt_fn(&CXA_CHARACTER, api.character);
    crate::services::store_opt_fn(&CXA_AL_LIVE, api.al_live);
    crate::services::store_opt_fn(&CXA_ENV, api.environment);
    crate::services::store_opt_fn(&CXA_MUSIC, api.music);
    crate::services::store_opt_fn(&CXA_RAIN, api.rain);
    crate::services::store_opt_fn(&CXA_UNDERWATER, api.underwater);
    crate::services::store_opt_fn(&CXA_ATTACH, api.attach);
    crate::services::store_opt_fn(&CXA_TICK, api.tick);
    crate::services::store_opt_fn(&CXA_READY, api.ready);
}

#[inline]
fn cxa_al_live_now() -> i32 {
    if let Some(f) = unsafe { crate::services::read_trampoline::<unsafe extern "C" fn() -> i32>(&CXA_AL_LIVE) } {
        unsafe { f() }
    } else {
        0
    }
}

#[inline]
fn cxa_ready_now() -> i32 {
    if let Some(f) = unsafe { crate::services::read_trampoline::<unsafe extern "C" fn() -> i32>(&CXA_READY) } {
        unsafe { f() }
    } else {
        0
    }
}

#[inline]
unsafe fn current_area() -> CNWCArea {
    let module = unsafe { crate::services::live_module(&APP_MANAGER_SYM) };
    if module.is_null() {
        CNWCArea::new(0)
    } else {
        unsafe { module.current_area() }
    }
}

#[inline]
unsafe fn current_ambience() -> CNWCAmbientSound {
    let area = unsafe { current_area() };
    if area.is_null() {
        CNWCAmbientSound::new(0)
    } else {
        unsafe { area.ambient_sound() }
    }
}

fn show_notice(sink_only: bool, msg: &str) -> bool {
    let cb = STATE.lock().cbs.notice;
    if let Some(f) = cb {
        unsafe { f(u8::from(sink_only), msg.as_ptr(), msg.len()) != 0 }
    } else {
        false
    }
}

pub fn record_failure(why: &str) {
    let full = format!("CX sound is off: {why}. The game plays its stock audio.");
    ARMED.store(false, Ordering::Release);
    let _ = show_notice(false, &full);
    STATE.lock().pending_failure = Some(full);
}

// ---- Hot hooks (zero allocations) ----

#[inline]
unsafe fn meta_of(src: CExoSoundSourceInternal, is_2d: i32) -> CxaMeta {
    let pos = unsafe { src.position() };
    CxaMeta {
        x: pos.x,
        y: pos.y,
        z: pos.z,
        near: unsafe { src.near_dist() },
        far: unsafe { src.far_dist() },
        variance: unsafe { src.variance() },
        group: i32::from(unsafe { src.group() }),
        offset: unsafe { src.sample_offset() },
        is_2d,
    }
}

unsafe extern "C" fn on_play_3d(sound: isize, source: isize, voice: isize) {
    if let Some(begin) =
        unsafe { crate::services::read_trampoline::<unsafe extern "C" fn(*const CxaMeta)>(&CXA_BEGIN3D) }
    {
        let meta = unsafe { meta_of(CExoSoundSourceInternal::new(source), 0) };
        unsafe { begin(&meta) };
    }
    if let Some(orig) = unsafe { crate::services::read_trampoline::<SoundPlayOn3DVoiceFn>(&PLAY_3D_ORIG) } {
        unsafe { orig(sound, source, voice) };
    }
    if let Some(end) = unsafe { crate::services::read_trampoline::<unsafe extern "C" fn()>(&CXA_END3D) } {
        unsafe { end() };
    }
}

unsafe extern "C" fn on_play_2d(sound: isize, source: isize, voice: isize) {
    let src = CExoSoundSourceInternal::new(source);
    let group = if src.is_null() {
        0
    } else {
        unsafe { src.group() }
    };
    if !should_override_2d_loop(K_PLACE_LOOPS.bool_or(false), group) {
        let _ui_guard = if is_ui_sound_group(group) {
            Some(UiGainGuard::arm())
        } else {
            None
        };
        if let Some(orig) =
            unsafe { crate::services::read_trampoline::<SoundPlayOn2DVoiceFn>(&PLAY_2D_ORIG) }
        {
            unsafe { orig(sound, source, voice) };
            // SAFETY: the source the engine just played.
            unsafe { carry::on_loop_started(src) };
        }
        return;
    }
    if let Some(begin) =
        unsafe { crate::services::read_trampoline::<unsafe extern "C" fn(*const CxaMeta)>(&CXA_BEGIN3D) }
    {
        let meta = unsafe { meta_of(src, 1) };
        unsafe { begin(&meta) };
    }
    if let Some(orig) = unsafe { crate::services::read_trampoline::<SoundPlayOn2DVoiceFn>(&PLAY_2D_ORIG) } {
        unsafe { orig(sound, source, voice) };
    }
    if let Some(end) = unsafe { crate::services::read_trampoline::<unsafe extern "C" fn()>(&CXA_END3D) } {
        unsafe { end() };
    }
}

unsafe extern "C" fn on_set_position(source: isize, pos: VectorArg) {
    // Win64 passes `VectorArg` by pointer to caller stack which the callee can overwrite.
    let p = unsafe { pos.value() };
    let src = CExoSoundSourceInternal::new(source);
    let v3 = unsafe { src.voice3d() };
    let v2 = unsafe { src.voice2d() };
    let al = if !v3.is_null() {
        unsafe { v3.source() }
    } else if !v2.is_null() {
        unsafe { v2.source() }
    } else {
        0
    };
    if let Some(orig) = unsafe { crate::services::read_trampoline::<SoundSourceSetPositionFn>(&SET_POS_ORIG) }
    {
        unsafe { orig(source, pos) };
    }
    if al != 0
        && let Some(mv) = unsafe {
            crate::services::read_trampoline::<unsafe extern "C" fn(u32, f32, f32, f32)>(&CXA_MOVE)
        }
    {
        unsafe { mv(al, p.x, p.y, p.z) };
    }
}

/// `CNWCArea::StartSounds` is its only caller, so this is also where an area begins to be heard.
unsafe extern "C" fn on_set_environment(sound: isize, row: u8) {
    carry::arrive();
    if let Some(orig) = unsafe { crate::services::read_trampoline::<SoundSetEnvironmentFn>(&SET_ENV_ORIG) } {
        unsafe { orig(sound, row) };
    }
    let mut r = i32::from(row);
    if r == 0 {
        let area = unsafe { current_area() };
        let interior = !area.is_null() && (unsafe { area.flags() } & 1) != 0;
        r = if interior {
            ROW_INTERIOR.load(Ordering::Acquire)
        } else {
            ROW_EXTERIOR.load(Ordering::Acquire)
        };
    }
    let prev = LAST_ENV.swap(i32::from(row), Ordering::AcqRel);
    let changed = (prev > 0) != (row > 0);
    if let Some(env_fn) =
        unsafe { crate::services::read_trampoline::<unsafe extern "C" fn(i32)>(&CXA_ENV) }
    {
        unsafe { env_fn(r) };
    }
    if changed {
        push();
    }
}

unsafe extern "C" fn on_initialize(sound: isize, provider: isize, mut n2d: u8, mut n3d: u8) -> i32 {
    if K_ENABLED.boot_bool_or(true) {
        (n2d, n3d) = voice_budget_bytes(
            true,
            K_VOICES_2D.boot_i32_or(24),
            K_VOICES_3D.boot_i32_or(32),
            n2d,
            n3d,
        );
    }
    crate::runtime::log::global_info(&format!(
        "sound: the engine's voice budget -- {n2d} interface + {n3d} positional"
    ));
    if let Some(orig) = unsafe { crate::services::read_trampoline::<SoundInitializeFn>(&INIT_ORIG) } {
        unsafe { orig(sound, provider, n2d, n3d) }
    } else {
        0
    }
}

// ---- SoundStreams (`SymId::StreamFadeAndStop` + `Park` + `Tick`) ----

fn ensure_spare(ch: usize) -> isize {
    let cur = STREAM_SPARE[ch].load(Ordering::Acquire);
    let ptr = if cur == 0 {
        let block = alloc::boxed::Box::into_raw(alloc::boxed::Box::new([0u64; 2])) as isize;
        match STREAM_SPARE[ch].compare_exchange(0, block, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => {
                unsafe { CExoStreamingSoundSource::new(block).stream_ctor(0) };
                block
            }
            Err(existing) => {
                unsafe { drop(alloc::boxed::Box::from_raw(block as *mut [u64; 2])) };
                existing
            }
        }
    } else {
        cur
    };
    if unsafe { CExoStreamingSoundSource::new(ptr).internal() } != 0 {
        ptr
    } else {
        0
    }
}

unsafe extern "C" fn on_fade_and_stop(handle: isize, ms: u32) {
    let enabled = K_ENABLED.bool_or(true);
    let crossfade = K_CROSSFADE.bool_or(true);
    let src = CExoStreamingSoundSource::new(handle);
    let (ch, spare_ptr) = if ms != 0 && enabled && crossfade {
        let amb = unsafe { current_ambience() };
        let (music_ptr, bed_ptr, amb_null, truncated) = if amb.is_null() {
            (0, 0, true, 0)
        } else {
            (
                unsafe { amb.music().ptr as usize },
                unsafe { amb.ambient().ptr as usize },
                false,
                unsafe { amb.truncated() },
            )
        };
        let ch = stream_channel(handle as usize, music_ptr, bed_ptr, amb_null, truncated);
        let al_live = ch >= 0 && cxa_al_live_now() != 0;
        let spare = if stream_should_crossfade(ms, enabled, crossfade, al_live, ch)
            && unsafe { src.stream_is_playing() }.unwrap_or(0) != 0
        {
            ensure_spare(ch as usize)
        } else {
            0
        };
        (ch, spare)
    } else {
        (-1, 0)
    };
    if spare_ptr == 0 {
        carry::forget(stream_al_source(src));
        if let Some(orig) = unsafe { crate::services::read_trampoline::<StreamFadeAndStopFn>(&FADE_STOP_ORIG) }
        {
            unsafe { orig(handle, ms) };
        }
        return;
    }

    let spare = CExoStreamingSoundSource::new(spare_ptr);
    if carry::on_fade(ch as usize, src, spare) {
        return;
    }
    if unsafe { spare.stream_is_playing() }.unwrap_or(0) != 0 {
        unsafe { spare.stream_stop() };
    }
    let vol = unsafe { src.stream_get_volume() }.unwrap_or(0);
    let spare_int = unsafe { spare.internal() };
    let src_int = unsafe { src.internal() };
    unsafe {
        spare.set_internal(src_int);
        src.set_internal(spare_int);
    }
    if let Some(orig) = unsafe { crate::services::read_trampoline::<StreamFadeAndStopFn>(&FADE_STOP_ORIG) } {
        unsafe { orig(spare.ptr, ms) };
    }
    STREAM_PARKED[ch as usize].store(true, Ordering::Release);
    unsafe {
        src.stream_set_looping(i32::from(ch == STREAM_CH_BED));
        src.stream_start_fade(FADE_RAMP, ms, 0, vol);
    }
}

fn park_streams(made: &mut i32) -> i32 {
    *made = 0;
    let mut parked = 0i32;
    if crate::engine::engine_gen::fns::stream_stop().is_none() {
        return 0;
    }
    for ch in 0..2usize {
        let sp = STREAM_SPARE[ch].load(Ordering::Acquire);
        if sp == 0 {
            continue;
        }
        *made += 1;
        STREAM_PARKED[ch].store(false, Ordering::Release);
        let src = CExoStreamingSoundSource::new(sp);
        if unsafe { src.internal() } == 0 {
            continue;
        }
        unsafe { src.stream_stop() };
        parked += 1;
    }
    parked
}

fn tick_streams() {
    if cxa_al_live_now() == 0 {
        return;
    }
    carry::tick();
    for ch in 0..2usize {
        if STREAM_PARKED[ch].load(Ordering::Acquire) {
            let sp = STREAM_SPARE[ch].load(Ordering::Acquire);
            if sp != 0 {
                let src = CExoStreamingSoundSource::new(sp);
                if unsafe { src.stream_is_playing() }.unwrap_or(0) == 0 {
                    unsafe { src.stream_reset(0) };
                    STREAM_PARKED[ch].store(false, Ordering::Release);
                }
            }
        }
    }
    let amb = unsafe { current_ambience() };
    let music = if amb.is_null() {
        CExoStreamingSoundSource::new(0)
    } else {
        unsafe { amb.music() }
    };
    let is_playing = if music.is_null() {
        0
    } else {
        unsafe { music.stream_is_playing() }.unwrap_or(0)
    };
    let vol = if music.is_null() || is_playing == 0 {
        0
    } else {
        unsafe { music.stream_get_volume() }.unwrap_or(0)
    };
    let level = music_duck_level(music.is_null(), is_playing, vol);
    if let Some(f) = unsafe { crate::services::read_trampoline::<unsafe extern "C" fn(f32)>(&CXA_MUSIC) } {
        unsafe { f(level) };
    }
}

// ---- SoundExit (`SymId::SoundShutDown`) ----

unsafe extern "C" fn on_shut_down(sound: isize) {
    SHUTTING_DOWN.store(true, Ordering::Release);
    UI_PCM_TID.store(0, Ordering::Release);
    STATE.lock().clear_ui_sources();
    let live = cxa_al_live_now();
    carry::shut_down();
    let mut made = 0i32;
    let parked = park_streams(&mut made);
    let mut flag = -1i32;
    let st_sym = STREAM_THREAD_SYM.load(Ordering::Acquire) as isize;
    if st_sym != 0 {
        let th = CExoSoundStreamThread::new(st_sym);
        unsafe { th.set_stop(1) };
        crate::platform::image::sleep_ms(STREAM_THREAD_CYCLE_MS);
        flag = unsafe { th.stop() };
    }
    let shutdown_fn = STATE.lock().api.shutdown;
    let idle = if let Some(f) = shutdown_fn {
        unsafe { f() }
    } else {
        0
    };
    crate::runtime::log::global_always(&format!(
        "sound: engine sound teardown -- AL live={live}, stream-thread stop flag={flag}, CX spares parked={parked}/{made}; parking CX audio and the engine's stream thread (CX audio threads out of the core: {idle})"
    ));
    if let Some(orig) = unsafe { crate::services::read_trampoline::<SoundShutDownFn>(&SHUTDOWN_ORIG) } {
        unsafe { orig(sound) };
    }
}

// ---- Background mute (WinMessageHandler observer + SDL flag sync) ----

fn refresh_window_state() {
    let kb_fn = crate::engine::engine_gen::fns::sdl_get_keyboard_focus();
    let flags_fn = crate::engine::engine_gen::fns::sdl_get_window_flags();
    let slot = MAIN_WINDOW_SYM.load(Ordering::Acquire) as usize;
    if slot != 0 {
        let win = unsafe { *(core::ptr::with_exposed_provenance::<isize>(slot)) };
        if win == 0 {
            return;
        }
        if let Some(get_flags) = flags_fn {
            let (flag_focused, minimized) = window_state_from_flags(unsafe { get_flags(win) });
            let focused = kb_fn.map_or(flag_focused, |f| unsafe { f() } != 0);
            WIN_FOCUSED.store(focused, Ordering::Release);
            WIN_MINIMIZED.store(minimized, Ordering::Release);
            return;
        }
        if let Some(get_kb) = kb_fn {
            let focused = unsafe { get_kb() } != 0;
            WIN_FOCUSED.store(focused, Ordering::Release);
            if focused {
                WIN_MINIMIZED.store(false, Ordering::Release);
            }
        }
        return;
    }
    if cxa_ready_now() == 0 {
        return;
    }
    if let Some(get_kb) = kb_fn {
        let kb_win = unsafe { get_kb() };
        let focused = kb_win != 0;
        WIN_FOCUSED.store(focused, Ordering::Release);
        if kb_win != 0
            && let Some(get_flags) = flags_fn
        {
            let (_, minimized) = window_state_from_flags(unsafe { get_flags(kb_win) });
            WIN_MINIMIZED.store(minimized, Ordering::Release);
        } else if focused {
            WIN_MINIMIZED.store(false, Ordering::Release);
        }
    }
}

fn sync_bg_mute() {
    if !ARMED.load(Ordering::Acquire) {
        return;
    }
    let want = K_ENABLED.bool_or(true)
        && should_mute_background(
            K_MUTE_BG.i32_or(MUTE_BG_OFF),
            WIN_FOCUSED.load(Ordering::Acquire),
            WIN_MINIMIZED.load(Ordering::Acquire),
        );
    if want != BG_MUTED.load(Ordering::Acquire) {
        push_device();
    }
}

unsafe extern "C" fn on_win_message(ev: isize) -> i32 {
    if ev != 0 {
        let raw = crate::platform::sdl::SdlRawEvent::new(ev);
        if unsafe { raw.ev_type() } == crate::platform::sdl::SDL_WINDOWEVENT {
            let (f, m) = step_window_state(
                WIN_FOCUSED.load(Ordering::Acquire),
                WIN_MINIMIZED.load(Ordering::Acquire),
                unsafe { raw.window_kind() },
            );
            WIN_FOCUSED.store(f, Ordering::Release);
            WIN_MINIMIZED.store(m, Ordering::Release);
            sync_bg_mute();
        }
    }
    if let Some(next) = unsafe { crate::services::read_slot::<WinMessageHandlerFn>(&SLOT_WIN_MSG) } {
        unsafe { next(ev) }
    } else {
        0
    }
}

// ---- Knob pushes ----

pub fn push() {
    if !ARMED.load(Ordering::Acquire) {
        return;
    }
    let cfg_fn = STATE.lock().api.config;
    let Some(f) = cfg_fn else {
        return;
    };
    let output_boot = K_OUTPUT.boot_i32_or(0);
    let env_row = LAST_ENV.load(Ordering::Acquire);
    let cfg = CxaConfig {
        enabled: i32::from(K_ENABLED.bool_or(true)),
        binaural: cx_core::services::sound::binaural_mode(output_boot),
        occlusion: K_OCCLUSION.i32_or(2),
        reflections: reverb_mode(K_REVERB.i32_or(1), env_row),
        pathing: i32::from(K_PATHING.bool_or(false)),
        rays: K_RAYS.i32_or(1024),
        bounces: K_BOUNCES.i32_or(16),
        order: K_ORDER.boot_i32_or(1),
        duration: K_DURATION.f32_or(1.0),
        reverb_gain: db_to_lin(K_REVERB_DB.f32_or(-6.0)),
        air_scale: K_AIR.f32_or(2.0),
        curve: K_CURVE.i32_or(1),
        rolloff: K_ROLLOFF.f32_or(1.0),
        taper: K_TAPER.f32_or(0.75),
        pitch_variance: i32::from(K_PITCH_VAR.bool_or(true)),
        detune: K_DETUNE.f32_or(0.03),
        random_start: i32::from(K_RANDOM_START.bool_or(true)),
        drift_db: K_DRIFT_DB.f32_or(1.5),
        normalize: K_NORMALIZE.f32_or(0.5),
        cat_gain_db: [
            K_AMBIENT.f32_or(0.0),
            K_FOOTSTEPS.f32_or(0.0),
            K_COMBAT.f32_or(0.0),
            K_SPELLS.f32_or(0.0),
            K_VOICES.f32_or(0.0),
            K_OTHER.f32_or(0.0),
        ],
        cat_target_db: CATEGORY_TARGETS_DB,
        dup_cap: K_DUP_CAP.i32_or(2),
        shelf_db: K_SHELF_DB.f32_or(-3.0),
        duck_db: K_DUCK_DB.f32_or(-4.0),
        fix_3d: i32::from(K_FIX3D.bool_or(true)),
        compressor: i32::from(K_COMPRESSOR.bool_or(true)),
    };
    unsafe { f(&cfg) };
}

pub fn push_device() {
    if !ARMED.load(Ordering::Acquire) {
        return;
    }
    let dev_fn = STATE.lock().api.device;
    let Some(f) = dev_fn else {
        return;
    };
    let on = K_ENABLED.bool_or(true);
    let output_boot = K_OUTPUT.boot_i32_or(0);
    let layout_boot = K_LAYOUT.boot_i32_or(0);
    let limiter = K_LIMITER.bool_or(true);
    let master = K_MASTER.f32_or(1.0);
    let bg_muted = on
        && should_mute_background(
            K_MUTE_BG.i32_or(MUTE_BG_OFF),
            WIN_FOCUSED.load(Ordering::Acquire),
            WIN_MINIMIZED.load(Ordering::Acquire),
        );
    BG_MUTED.store(bg_muted, Ordering::Release);
    unsafe {
        f(
            device_hrtf(on, output_boot),
            device_limiter(on, limiter),
            device_master(on, master, bg_muted),
            device_layout(on, output_boot, layout_boot),
        );
    }
}

pub fn set_resampler(name: &[u8]) {
    let mut g = STATE.lock();
    g.resampler_cstr.clear();
    let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
    g.resampler_cstr.extend_from_slice(&name[..end]);
    g.resampler_cstr.push(0);
    drop(g);
    push_resampler_current();
}

pub fn push_resampler_current() {
    if !ARMED.load(Ordering::Acquire) || cxa_ready_now() == 0 {
        return;
    }
    let enabled = K_ENABLED.bool_or(true);
    let (resamp_fn, name_cstr) = {
        let g = STATE.lock();
        let name = if enabled && !g.resampler_cstr.is_empty() {
            g.resampler_cstr.clone()
        } else {
            alloc::vec![0u8]
        };
        (g.api.resampler, name)
    };
    let Some(f) = resamp_fn else {
        return;
    };
    let r = unsafe { f(name_cstr.as_ptr()) };
    if r == -2 {
        let len = name_cstr.len().saturating_sub(1);
        let label = core::str::from_utf8(&name_cstr[..len]).unwrap_or("");
        crate::runtime::log::global_always(&format!(
            "sound: this OpenAL offers no resampler named '{label}' -- its default stays"
        ));
    }
    RESAMPLER_PUSHED.store(true, Ordering::Release);
}

pub fn push_ui_volume() {
    if !ARMED.load(Ordering::Acquire)
        || SHUTTING_DOWN.load(Ordering::Acquire)
        || cxa_al_live_now() == 0
    {
        return;
    }
    let mut snap = [(0u32, 0.0f32); MAX_UI_SOURCES];
    let count = {
        let st = STATE.lock();
        let n = st.ui_source_count.min(MAX_UI_SOURCES);
        snap[..n].copy_from_slice(&st.ui_sources[..n]);
        n
    };
    if count == 0 {
        return;
    }
    let enabled = K_ENABLED.bool_or(true);
    let ui_vol = K_UI.f32_or(1.0);
    let Some(cxa) = (unsafe { crate::services::read_trampoline::<AlSourcefFn>(&CXA_AL_SOURCEF) })
    else {
        return;
    };
    for &(src, raw_gain) in &snap[..count] {
        unsafe { cxa(src, AL_GAIN, scale_ui_gain(raw_gain, enabled, ui_vol)) };
    }
}

pub fn master() {
    push();
    push_device();
    push_resampler_current();
    push_ui_volume();
}

pub fn test_tone() -> bool {
    if !ARMED.load(Ordering::Acquire) {
        let _ = show_notice(
            false,
            "CX sound: the speaker test needs CX sound on and the game's audio running",
        );
        return false;
    }
    let f = STATE.lock().api.test_tone;
    let ok = f.map(|cb| unsafe { cb() != 0 }).unwrap_or(false);
    if !ok {
        let _ = show_notice(
            false,
            "CX sound: the speaker test needs CX sound on and the game's audio running",
        );
        false
    } else {
        let _ = show_notice(
            false,
            "CX sound: speaker test -- ahead, right, behind, left",
        );
        true
    }
}

// ---- Per-frame tick (PostPresent, priority 40) ----

fn push_rain() {
    let density_fn = STATE.lock().cbs.rain_density;
    let d = density_fn.map(|f| unsafe { f() }).unwrap_or(0.0);
    let wet = rain_wet_scale(K_RAIN_DB.f32_or(-9.0), d);
    let prev = f32::from_bits(RAIN_WET_BITS.load(Ordering::Acquire));
    if (wet - prev).abs() < 0.01 || cxa_al_live_now() == 0 {
        return;
    }
    RAIN_WET_BITS.store(wet.to_bits(), Ordering::Release);
    if let Some(f) = unsafe { crate::services::read_trampoline::<unsafe extern "C" fn(f32)>(&CXA_RAIN) } {
        unsafe { f(wet) };
    }
}

fn stream_al_source(src: CExoStreamingSoundSource) -> u32 {
    if src.is_null() {
        return 0;
    }
    let internal = unsafe { src.internal() };
    if internal == 0 {
        return 0;
    }
    unsafe { CExoStreamingSoundSourceInternal::new(internal).source() }
}

/// Tells the core where the player character stands: walls and echoes are worked out from there, not from the
/// engine's listener, which the camera pulls off the character.
fn push_character() {
    if !STATE.lock().character_known {
        return;
    }
    let Some(f) = (unsafe {
        crate::services::read_trampoline::<unsafe extern "C" fn(*const f32)>(&CXA_CHARACTER)
    }) else {
        return;
    };
    let me = unsafe { crate::services::live_player_creature(&APP_MANAGER_SYM) };
    if me.is_null() {
        unsafe { f(core::ptr::null()) };
        return;
    }
    let p = unsafe { me.position() };
    unsafe { f([p.x, p.y, p.z].as_ptr()) };
}

fn push_underwater() {
    if cxa_al_live_now() == 0 {
        return;
    }
    let muffle_fn = STATE.lock().cbs.underwater_muffle;
    let raw = muffle_fn.map(|f| unsafe { f() }).unwrap_or(0.0);
    let muffle = if raw.is_finite() {
        raw.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let amb = unsafe { current_ambience() };
    let (m0, a0) = if amb.is_null() {
        (0, 0)
    } else {
        (
            stream_al_source(unsafe { amb.music() }),
            stream_al_source(unsafe { amb.ambient() }),
        )
    };
    let sp0 = STREAM_SPARE[0].load(Ordering::Acquire);
    let m1 = if sp0 != 0 {
        stream_al_source(CExoStreamingSoundSource::new(sp0))
    } else {
        0
    };
    let sp1 = STREAM_SPARE[1].load(Ordering::Acquire);
    let a1 = if sp1 != 0 {
        stream_al_source(CExoStreamingSoundSource::new(sp1))
    } else {
        0
    };
    let prev = f32::from_bits(UW_MUFFLE_BITS.load(Ordering::Acquire));
    let prev_m0 = UW_MUSIC_SRC0.load(Ordering::Acquire);
    let prev_m1 = UW_MUSIC_SRC1.load(Ordering::Acquire);
    let prev_a0 = UW_AMB_SRC0.load(Ordering::Acquire);
    let prev_a1 = UW_AMB_SRC1.load(Ordering::Acquire);
    let changed = (muffle - prev).abs() >= 0.01
        || (muffle == 0.0 && prev != 0.0)
        || (muffle > 0.0 && (m0 != prev_m0 || m1 != prev_m1 || a0 != prev_a0 || a1 != prev_a1));
    if !changed {
        return;
    }
    UW_MUFFLE_BITS.store(muffle.to_bits(), Ordering::Release);
    UW_MUSIC_SRC0.store(m0, Ordering::Release);
    UW_MUSIC_SRC1.store(m1, Ordering::Release);
    UW_AMB_SRC0.store(a0, Ordering::Release);
    UW_AMB_SRC1.store(a1, Ordering::Release);
    if let Some(f) = unsafe {
        crate::services::read_trampoline::<unsafe extern "C" fn(f32, u32, u32, u32, u32)>(&CXA_UNDERWATER)
    } {
        unsafe { f(muffle, m0, m1, a0, a1) };
    }
}

fn tick_scene() {
    let now = clock::monotonic_ticks();
    let freq = clock::tick_frequency().max(1) as f64;
    if !K_ENABLED.bool_or(true) {
        STATE.lock().scene_was_off = true;
        return;
    }
    let (slot_cb, gather_cb, scene_fn, should_step) = {
        let mut st = STATE.lock();
        if st.scene_was_off {
            st.scene_was_off = false;
            st.scene_sent = 0;
            st.scene_changed_at = now;
        }
        st.scene_frame = st.scene_frame.wrapping_add(1);
        let step = st.scene_frame % SCENE_SAMPLE_EVERY == 0;
        (
            st.cbs.static_slot_count,
            st.cbs.gather_and_send_scene,
            st.api.scene,
            step,
        )
    };
    if !should_step {
        return;
    }

    let area = unsafe { current_area() };
    let area_id = if area.is_null() {
        0
    } else {
        unsafe { area.id() }
    };
    let area_changed = {
        let mut st = STATE.lock();
        if area.ptr != st.scene_area || (!area.is_null() && area_id != st.scene_area_id) {
            st.scene_area = area.ptr;
            st.scene_area_id = area_id;
            st.scene_count = 0;
            st.scene_sent = 0;
            st.scene_changed_at = now;
            st.scene_entered_at = now;
            st.scene_said_empty = false;
            true
        } else {
            false
        }
    };
    if area_changed && let Some(f) = scene_fn {
        unsafe { f(core::ptr::null(), 0, core::ptr::null(), 0, 1, 0) };
    }
    if area.is_null() {
        return;
    }

    let n = slot_cb.map(|f| unsafe { f() }).unwrap_or(0);
    let mut log_empty_scene = false;
    let (should_send, first) = {
        let mut st = STATE.lock();
        if n != st.scene_count {
            st.scene_count = n;
            st.scene_changed_at = now;
        }
        if n == 0 {
            let since_entered = (now - st.scene_entered_at) as f64 / freq;
            if !st.scene_said_empty && since_entered > EMPTY_SECONDS {
                st.scene_said_empty = true;
                log_empty_scene = true;
            }
            (false, false)
        } else {
            let since_changed = (now - st.scene_changed_at) as f64 / freq;
            let since_sent = (now - st.scene_sent_at) as f64 / freq;
            (
                sound_scene_should_send(st.scene_sent, n, since_changed, since_sent),
                st.scene_sent == 0,
            )
        }
    };

    if log_empty_scene {
        crate::runtime::log::global_info(
            "sound: this area has no Alloy geometry to trace (is alloy.enabled off?) -- walls, reverb and sound around corners are off here; direction and distance still work",
        );
        return;
    }
    if !should_send {
        return;
    }
    let mat = area_material(
        if area.is_null() {
            0
        } else {
            unsafe { area.flags() }
        },
        area.is_null(),
    );
    if let Some(send) = gather_cb {
        unsafe { send(u8::from(first), mat, n) };
        let mut st = STATE.lock();
        st.scene_sent = n;
        st.scene_sent_at = clock::monotonic_ticks();
    }
}

fn cxa_text_call(f: Option<unsafe extern "C" fn(*mut u8, i32) -> i32>, cap: usize) -> String {
    let Some(cb) = f else {
        return String::new();
    };
    let mut buf = alloc::vec![0u8; cap];
    let n = unsafe { cb(buf.as_mut_ptr(), cap as i32) };
    if n <= 0 {
        // Check for NUL-terminated output (cxa_render_priority returns NUL-terminated without len guarantee).
        let nul = buf.iter().position(|&b| b == 0).unwrap_or(0);
        if nul == 0 {
            return String::new();
        }
        return String::from_utf8_lossy(&buf[..nul]).into_owned();
    }
    let len = (n as usize).min(cap);
    let end = buf[..len].iter().position(|&b| b == 0).unwrap_or(len);
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

pub unsafe extern "C" fn on_tick(_ctx: usize) {
    let pending = {
        let st = STATE.lock();
        st.pending_failure.clone()
    };
    if let Some(msg) = pending
        && show_notice(true, &msg)
    {
        STATE.lock().pending_failure = None;
    }
    if !ARMED.load(Ordering::Acquire) {
        return;
    }
    refresh_window_state();
    if K_ENABLED.bool_or(true)
        && let Some(attach) = unsafe { crate::services::read_trampoline::<unsafe extern "C" fn()>(&CXA_ATTACH) }
    {
        unsafe { attach() };
    }
    if let Some(tick) = unsafe { crate::services::read_trampoline::<unsafe extern "C" fn()>(&CXA_TICK) } {
        unsafe { tick() };
    }
    if !DESCRIBED.load(Ordering::Acquire) && cxa_ready_now() != 0 {
        DESCRIBED.store(true, Ordering::Release);
        push_device();
        let (desc_fn, err_fn) = {
            let st = STATE.lock();
            (st.api.describe, st.api.error)
        };
        let d = cxa_text_call(desc_fn, 512);
        let e = cxa_text_call(err_fn, 256);
        crate::runtime::log::global_always(&format!("sound: OpenAL {d}"));
        if !e.is_empty() {
            let _ = show_notice(false, &format!("CX sound: {e}"));
        }
        if !d.contains("ALSOFT 1.25.2") {
            let _ = show_notice(
                false,
                "CX sound: the game's OpenAL is not the pinned OpenAL Soft 1.25.2 -- positional audio may misbehave",
            );
        }
    }
    sync_bg_mute();
    if !RESAMPLER_PUSHED.load(Ordering::Acquire) {
        push_resampler_current();
    }
    tick_scene();
    tick_streams();
    push_rain();
    push_underwater();
    push_character();

    let now = clock::monotonic_ticks();
    let prev = STATS_AT_TICKS.load(Ordering::Acquire);
    let period = clock::tick_frequency().saturating_mul(10);
    if now - prev < period {
        return;
    }
    STATS_AT_TICKS.store(now, Ordering::Release);
    let (stats_fn, prio_fn) = {
        let st = STATE.lock();
        (st.api.stats, st.api.render_priority)
    };
    let Some(sf) = stats_fn else {
        return;
    };
    let mut s = CxaStats::default();
    unsafe { sf(&mut s) };
    let total_refused = s.slot_refused.saturating_add(s.capture_refused);
    if total_refused > 0 && !SAID_REFUSED.swap(true, Ordering::AcqRel) {
        let why = if s.slot_refused > 0 {
            "more sounds at once than CX's 64 voices"
        } else {
            "a sound format CX does not read"
        };
        let _ = show_notice(
            false,
            &format!(
                "CX sound: {total_refused} positional sound(s) played the stock way -- {why} (see [sound] in cx.log)"
            ),
        );
    }
    let prio = cxa_text_call(prio_fn, 32);
    let low_str = if s.ring_low == i32::MAX || s.bus_rate == 0 {
        String::from("-")
    } else {
        format!("{:.1} ms", (s.ring_low as f32) * 1000.0 / (s.bus_rate as f32))
    };
    let bus_str = if s.bus_open != 0 {
        format!("{} Hz x{}", s.bus_rate, s.bus_channels)
    } else {
        String::from("closed")
    };
    let last_env = LAST_ENV.load(Ordering::Acquire);
    let rmode = reverb_mode(K_REVERB.i32_or(1), last_env);
    crate::runtime::log::global_info(&format!(
        "[sound] voices {}, captured {}, refused {} slot / {} capture; capture max {:.2} ms; render {:.2} ms/frame (max {:.2}, {} underruns, {} late, {} held), ring lead {} frames, low {}, thread {}; sim {:.2} ms, reflections {:.1} ms; scene {} tris, {} probes (bake {}); bus {}; authored env row {}, reverb mode {}",
        s.voices,
        s.blobs,
        s.slot_refused,
        s.capture_refused,
        s.capture_ms_max,
        s.render_ms_avg,
        s.render_ms_max,
        s.underruns,
        s.late_frames,
        s.held_frames,
        s.ring_lead,
        low_str,
        prio,
        s.sim_ms_avg,
        s.refl_ms_avg,
        s.scene_tris,
        s.probes,
        s.bake_state,
        bus_str,
        last_env,
        rmode
    ));
}

// ---- UI sound volume (`alSourcef` + `alDeleteSources` wrappers around the sound core's shims) ----

struct UiGainGuard {
    prev_tid: u64,
}

impl UiGainGuard {
    fn arm() -> Self {
        let tid = crate::platform::image::current_thread_id();
        let mut st = STATE.lock();
        let prev_tid = st.ui_play_tid;
        st.ui_play_tid = tid;
        Self { prev_tid }
    }
}

impl Drop for UiGainGuard {
    fn drop(&mut self) {
        STATE.lock().ui_play_tid = self.prev_tid;
    }
}

unsafe extern "C" fn on_al_sourcef(src: u32, param: i32, value: f32) {
    let out_val = if param == AL_GAIN {
        let tid = crate::platform::image::current_thread_id();
        let is_ui = {
            let mut st = STATE.lock();
            if st.ui_play_tid != 0 && st.ui_play_tid == tid {
                st.track_ui_source(src, value);
                true
            } else if st.ui_source_count > 0 {
                st.update_tracked_ui_source(src, value)
            } else {
                false
            }
        };
        if is_ui {
            scale_ui_gain(value, K_ENABLED.bool_or(true), K_UI.f32_or(1.0))
        } else {
            carry::engine_gain(src, value)
        }
    } else {
        value
    };
    if let Some(cxa) = unsafe { crate::services::read_trampoline::<AlSourcefFn>(&CXA_AL_SOURCEF) } {
        unsafe { cxa(src, param, out_val) };
    } else if let Some(orig) =
        unsafe { crate::services::read_trampoline::<AlSourcefFn>(&AL_SOURCEF_ORIG) }
    {
        unsafe { orig(src, param, out_val) };
    }
}

unsafe extern "C" fn on_al_delete_sources(n: i32, srcs: *const u32) {
    if n > 0 && !srcs.is_null() {
        let slice = unsafe { core::slice::from_raw_parts(srcs, n as usize) };
        for &src in slice {
            carry::forget(src);
        }
        let mut st = STATE.lock();
        if st.ui_source_count > 0 {
            for &src in slice {
                st.untrack_ui_source(src);
            }
        }
    }
    if let Some(cxa) =
        unsafe { crate::services::read_trampoline::<AlDeleteSourcesFn>(&CXA_AL_DELETE_SOURCES) }
    {
        unsafe { cxa(n, srcs) };
    } else if let Some(orig) =
        unsafe { crate::services::read_trampoline::<AlDeleteSourcesFn>(&AL_DELETE_SOURCES_ORIG) }
    {
        unsafe { orig(n, srcs) };
    }
}

// ---- UI sound PCM substitution (`alBufferData` wrapper + `play_ui_sound`) ----

unsafe extern "C" fn on_al_buffer_data(
    buf: u32,
    fmt: i32,
    data: *const c_void,
    size: i32,
    freq: i32,
) {
    let armed_tid = UI_PCM_TID.load(Ordering::Acquire);
    if armed_tid != 0 && armed_tid == crate::platform::image::current_thread_id() {
        let ptr = UI_PCM_PTR.load(Ordering::Acquire);
        let bytes = UI_PCM_BYTES.load(Ordering::Acquire);
        let rate = UI_PCM_RATE.load(Ordering::Acquire);
        if UI_PCM_TID
            .compare_exchange(armed_tid, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
            && !ptr.is_null()
            && bytes > 0
            && rate > 0
            && let Some(orig) = unsafe { crate::services::read_trampoline::<AlBufferDataFn>(&AL_BUFFER_DATA_ORIG) }
        {
            unsafe { orig(buf, AL_FORMAT_MONO16, ptr.cast::<c_void>(), bytes, rate) };
            return;
        }
    }
    if let Some(cxa) = unsafe { crate::services::read_trampoline::<AlBufferDataFn>(&CXA_AL_BUFFER_DATA) } {
        unsafe { cxa(buf, fmt, data, size, freq) };
    } else if let Some(orig) =
        unsafe { crate::services::read_trampoline::<AlBufferDataFn>(&AL_BUFFER_DATA_ORIG) }
    {
        unsafe { orig(buf, fmt, data, size, freq) };
    }
}

struct UiPcmGuard {
    tid: u64,
}

impl UiPcmGuard {
    fn arm(ptr: *const i16, bytes: i32, rate: i32) -> Self {
        let tid = crate::platform::image::current_thread_id();
        UI_PCM_PTR.store(ptr.cast_mut(), Ordering::Relaxed);
        UI_PCM_BYTES.store(bytes, Ordering::Relaxed);
        UI_PCM_RATE.store(rate, Ordering::Relaxed);
        UI_PCM_TID.store(tid, Ordering::Release);
        Self { tid }
    }
}

impl Drop for UiPcmGuard {
    fn drop(&mut self) {
        let _ = UI_PCM_TID.compare_exchange(self.tid, 0, Ordering::AcqRel, Ordering::Acquire);
    }
}

fn ensure_ui_cue(is_open: bool) -> Arc<[i16]> {
    {
        let st = STATE.lock();
        let cached = if is_open {
            &st.ui_open_pcm
        } else {
            &st.ui_close_pcm
        };
        if let Some(buf) = cached {
            return Arc::clone(buf);
        }
    }
    let built: Arc<[i16]> = Arc::from(if is_open {
        synthesize_open()
    } else {
        synthesize_close()
    });
    let mut st = STATE.lock();
    let slot = if is_open {
        &mut st.ui_open_pcm
    } else {
        &mut st.ui_close_pcm
    };
    Arc::clone(slot.get_or_insert(built))
}

fn al_buffer_shim_live() -> bool {
    !AL_BUFFER_DATA_ORIG.load(Ordering::Acquire).is_null()
}

fn winning_wav_kind(resref: &[u8]) -> u8 {
    if resref.is_empty()
        || resref.len() > 16
        || !crate::engine::builds::has_offset(LayoutId::KeyEntryResId)
    {
        return 0;
    }
    let Some(get_key) = crate::engine::engine_gen::fns::res_man_get_key_entry() else {
        return 0;
    };
    let mut slot = RES_MAN_SYM.load(Ordering::Acquire) as usize;
    if slot == 0 {
        let resolved = crate::engine::symbols::resolve_sym(SymId::ExoResMan);
        if resolved == 0 {
            return 0;
        }
        RES_MAN_SYM.store(
            core::ptr::with_exposed_provenance_mut(resolved as usize),
            Ordering::Release,
        );
        slot = resolved as usize;
    }
    let resman = unsafe { *(core::ptr::with_exposed_provenance::<isize>(slot)) };
    if resman == 0 {
        return 0;
    }
    let mut rr = ResRef::of_bytes(resref, true);
    let mut table_out: isize = 0;
    let mut entry_out: isize = 0;
    let ok = unsafe { get_key(resman, &mut rr, RES_TYPE_WAV, &mut table_out, &mut entry_out, 0) };
    if ok == 0 || entry_out == 0 {
        return 0;
    }
    let entry = CKeyTableEntry::new(entry_out);
    (unsafe { core::ptr::read_unaligned(entry.res_id_ptr()) } & 0xFF) as u8
}

/// The engine's `CExoSound`, or 0 before it starts its sound.
fn exo_sound() -> isize {
    let at = crate::engine::symbols::resolve_sym(SymId::ExoSound);
    if at <= 0 {
        return 0;
    }
    // SAFETY: the symbol resolved to the address of a pointer-sized global.
    unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(at as usize)) }
}

fn play_gui_sound_raw(resref: &[u8]) {
    // PlayGuiSound hands the global on unchecked, so a cue asked for at library load (a self-check in the client) crashed
    if exo_sound() == 0 {
        return;
    }
    let Some(play) = crate::engine::engine_gen::fns::play_gui_sound() else {
        return;
    };
    let rr = ResRef::of_bytes(resref, true);
    unsafe { play(ResRefArg::of(&rr), 0) };
}

fn play_ui_sound_with<Fk, Fp>(resref: &[u8], use_stock: bool, kind_fn: Fk, mut play_fn: Fp)
where
    Fk: FnOnce(&[u8]) -> u8,
    Fp: FnMut(&[u8]),
{
    if resref.is_empty() {
        return;
    }
    let cue = classify_ui_cue(resref);
    let winning_kind = if cue == CUE_NONE || use_stock {
        0
    } else {
        kind_fn(resref)
    };
    let action = decide_ui_sound(
        cue,
        winning_kind,
        al_buffer_shim_live(),
        SHUTTING_DOWN.load(Ordering::Acquire),
        use_stock,
    );
    match action {
        ACTION_PLAY_RAW => play_fn(resref),
        ACTION_SUBSTITUTE_OPEN | ACTION_SUBSTITUTE_CLOSE => {
            let is_open = action == ACTION_SUBSTITUTE_OPEN;
            let pcm = ensure_ui_cue(is_open);
            let bytes = (pcm.len().saturating_mul(core::mem::size_of::<i16>())) as i32;
            let _guard = UiPcmGuard::arm(pcm.as_ptr(), bytes, SAMPLE_RATE);
            play_fn(if is_open { b"gui_open" } else { b"gui_close" });
        }
        ACTION_SUPPRESS | _ => {}
    }
}

/// Play a client UI sound cue via `PlayGuiSound`, substituting stock `gui_open`/`gui_close`
/// with synthesized parchment/latch PCM unless `ui.stocksounds` is enabled or a content override
/// provides them.
pub fn play_ui_sound(resref: &[u8]) {
    let use_stock = K_UI_STOCK_SOUNDS.bool_or(false);
    play_ui_sound_with(resref, use_stock, winning_wav_kind, play_gui_sound_raw);
}

// ---- Lifecycle entrypoints ----

pub struct SoundBootService;

impl RustService for SoundBootService {
    fn name(&self) -> &'static str {
        "SoundService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
        APP_MANAGER_SYM.store(
            core::ptr::with_exposed_provenance_mut(app_mgr as usize),
            Ordering::Release,
        );
        let main_win = ctx.symbols.resolve(ctx.builds, SymId::MainWindow);
        MAIN_WINDOW_SYM.store(
            core::ptr::with_exposed_provenance_mut(main_win as usize),
            Ordering::Release,
        );
        let res_man = ctx.symbols.resolve(ctx.builds, SymId::ExoResMan);
        RES_MAN_SYM.store(
            core::ptr::with_exposed_provenance_mut(res_man as usize),
            Ordering::Release,
        );
        // SoundExit arms unconditionally when its symbols resolve so exit never floods AL errors.
        if crate::services::require_syms(ctx, &REQUIRED_BOOT_SYMS, "sound teardown")
            && crate::services::require_classes(ctx, &REQUIRED_BOOT_CLASSES, "sound teardown")
        {
            let st_addr = ctx.symbols.resolve(ctx.builds, SymId::ExoSoundStreamThread);
            STREAM_THREAD_SYM.store(
                core::ptr::with_exposed_provenance_mut(st_addr as usize),
                Ordering::Release,
            );
            let orig = ctx.hooks.install_sym(
                SymId::SoundShutDown,
                on_shut_down as *const () as usize as isize,
            );
            let _ = crate::services::store_trampoline(&SHUTDOWN_ORIG, orig);
        }

        STATE.lock().character_known =
            crate::services::require_classes(ctx, &CHARACTER_CLASSES, "sound from the character's ears");

        let _ = ctx
            .frames
            .register_native(POST_PRESENT_PHASE, 40, on_tick, 0, "SoundService");

        if !crate::services::require_syms(ctx, &REQUIRED_SOUND_SYMS, "sound")
            || !crate::services::require_classes(ctx, &REQUIRED_SOUND_CLASSES, "sound")
        {
            return Err("sound symbols or layout rows missing");
        }
        Ok(())
    }
}

pub fn boot_init(ctx: &mut HostContext<'_>, cbs: SoundHostCallbacks) -> bool {
    let api = super::sound_core::api::table();
    {
        let mut st = STATE.lock();
        st.api = api;
        st.cbs = cbs;
    }
    cache_hot_api(&api);
    let mut svc = SoundBootService;
    svc.initialize(ctx).is_ok()
}

pub fn arm(
    ctx: &mut HostContext<'_>,
    al_targets: &[usize],
    al_names: &[&str],
    resampler: &[u8],
) -> bool {
    let (shim_fn, set_orig_fn, preset_fn) = {
        let st = STATE.lock();
        (st.api.shim, st.api.set_original, st.api.preset_row)
    };
    let (Some(shim_cb), Some(set_orig_cb)) = (shim_fn, set_orig_fn) else {
        record_failure("audio shim table is missing");
        return false;
    };

    for i in 0..al_targets.len() {
        let target = al_targets[i] as isize;
        let cxa_handler = unsafe { shim_cb(i as i32) };
        let install_handler = match i {
            SH_BUFFER_DATA => {
                CXA_AL_BUFFER_DATA.store(
                    core::ptr::with_exposed_provenance_mut(cxa_handler as usize),
                    Ordering::Release,
                );
                on_al_buffer_data as *const () as usize as isize
            }
            SH_SOURCEF => {
                CXA_AL_SOURCEF.store(
                    core::ptr::with_exposed_provenance_mut(cxa_handler as usize),
                    Ordering::Release,
                );
                on_al_sourcef as *const () as usize as isize
            }
            SH_DELETE_SOURCES => {
                CXA_AL_DELETE_SOURCES.store(
                    core::ptr::with_exposed_provenance_mut(cxa_handler as usize),
                    Ordering::Release,
                );
                on_al_delete_sources as *const () as usize as isize
            }
            SH_DELETE_BUFFERS => {
                CXA_AL_DELETE_BUFFERS.store(
                    core::ptr::with_exposed_provenance_mut(cxa_handler as usize),
                    Ordering::Release,
                );
                carry::on_al_delete_buffers as *const () as usize as isize
            }
            SH_SOURCE_PLAY => {
                CXA_AL_SOURCE_PLAY.store(
                    core::ptr::with_exposed_provenance_mut(cxa_handler as usize),
                    Ordering::Release,
                );
                cxa_handler
            }
            SH_SOURCE_STOP => {
                CXA_AL_SOURCE_STOP.store(
                    core::ptr::with_exposed_provenance_mut(cxa_handler as usize),
                    Ordering::Release,
                );
                carry::on_al_source_stop as *const () as usize as isize
            }
            _ => cxa_handler,
        };
        let mut rc = 0;
        let tramp = ctx.hooks.install_at(target, install_handler, &mut rc);
        if tramp <= 0 {
            match i {
                SH_BUFFER_DATA => CXA_AL_BUFFER_DATA.store(core::ptr::null_mut(), Ordering::Release),
                SH_SOURCEF => CXA_AL_SOURCEF.store(core::ptr::null_mut(), Ordering::Release),
                SH_DELETE_SOURCES => {
                    CXA_AL_DELETE_SOURCES.store(core::ptr::null_mut(), Ordering::Release)
                }
                _ => {}
            }
            let name = al_names.get(i).copied().unwrap_or("OpenAL");
            record_failure(&format!("could not hook {name}"));
            return false;
        }
        match i {
            SH_BUFFER_DATA => {
                let _ = crate::services::store_trampoline(&AL_BUFFER_DATA_ORIG, tramp);
            }
            SH_SOURCEF => {
                let _ = crate::services::store_trampoline(&AL_SOURCEF_ORIG, tramp);
            }
            SH_DELETE_SOURCES => {
                let _ = crate::services::store_trampoline(&AL_DELETE_SOURCES_ORIG, tramp);
            }
            _ => {}
        }
        unsafe { set_orig_cb(i as i32, tramp) };
    }

    let play3 = ctx.hooks.install_sym(
        SymId::SoundPlayOn3DVoice,
        on_play_3d as *const () as usize as isize,
    );
    let play2 = ctx.hooks.install_sym(
        SymId::SoundPlayOn2DVoice,
        on_play_2d as *const () as usize as isize,
    );
    let set_pos = ctx.hooks.install_sym(
        SymId::SoundSourceSetPosition,
        on_set_position as *const () as usize as isize,
    );
    let set_env = ctx.hooks.install_sym(
        SymId::SoundSetEnvironment,
        on_set_environment as *const () as usize as isize,
    );
    let init = ctx.hooks.install_sym(
        SymId::SoundInitialize,
        on_initialize as *const () as usize as isize,
    );
    let fade = ctx.hooks.install_sym(
        SymId::StreamFadeAndStop,
        on_fade_and_stop as *const () as usize as isize,
    );

    let ok_play3 = crate::services::store_trampoline(&PLAY_3D_ORIG, play3);
    let ok_play2 = crate::services::store_trampoline(&PLAY_2D_ORIG, play2);
    let ok_set_pos = crate::services::store_trampoline(&SET_POS_ORIG, set_pos);
    let ok_set_env = crate::services::store_trampoline(&SET_ENV_ORIG, set_env);
    let ok_init = crate::services::store_trampoline(&INIT_ORIG, init);
    let ok_fade = crate::services::store_trampoline(&FADE_STOP_ORIG, fade);

    if !(ok_play3 && ok_play2 && ok_set_pos && ok_set_env && ok_init && ok_fade) {
        record_failure("an exosound hook did not install");
        return false;
    }

    if let Some(pf) = preset_fn {
        ROW_INTERIOR.store(
            unsafe { pf(b"CASTLE_MEDIUMROOM\0".as_ptr()) },
            Ordering::Release,
        );
        ROW_EXTERIOR.store(unsafe { pf(b"PLAIN\0".as_ptr()) }, Ordering::Release);
    }

    {
        let mut st = STATE.lock();
        st.resampler_cstr.clear();
        let end = resampler
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(resampler.len());
        st.resampler_cstr.extend_from_slice(&resampler[..end]);
        st.resampler_cstr.push(0);
    }

    carry::arm(ctx);

    let win_slot = unsafe {
        ctx.hooks
            .chain_win_message_handler(on_win_message, WIN_MSG_CHAIN_PRIORITY)
    };
    SLOT_WIN_MSG.store(win_slot.cast(), Ordering::Release);

    ARMED.store(true, Ordering::Release);
    refresh_window_state();
    push();
    push_device();
    ctx.log.info(
        "sound: armed -- positional voices render through Steam Audio 4.8.1 on OpenAL Soft 1.25.2 (docs/audio.md)",
    );
    true
}

/// Resolves the mixer's entry points from the loaded Steam Audio and OpenAL libraries, before [`arm`]. A library
/// that is not the pinned build stands sound down, with the missing export named.
///
/// # Safety
/// `phonon` and `openal` are live OS loader handles, or null.
pub unsafe fn bind(phonon: *mut c_void, openal: *mut c_void) -> bool {
    // SAFETY: the caller's contract; nothing is armed before bind.
    if unsafe { super::sound_core::api::bind(phonon, openal) } == 0 {
        return true;
    }
    let err_fn = STATE.lock().api.error;
    record_failure(&format!(
        "the audio libraries are not the pinned builds ({})",
        cxa_text_call(err_fn, 256)
    ));
    false
}

/// Starts the mixer's simulation and bake threads, once [`arm`] has succeeded.
pub fn start_workers() -> bool {
    if super::sound_core::api::start_workers() {
        return true;
    }
    record_failure("the sound simulation threads failed to start");
    false
}

/// Hands the area's static geometry (NWN world space; `nv` vertices of 3 floats, `nt` triangles of 3 indices) to
/// the mixer, which copies it. `bake`: the area's first send.
///
/// # Safety
/// `verts` and `tris` are readable for the counts given.
pub unsafe fn send_scene(verts: *const f32, nv: i32, tris: *const i32, nt: i32, bake: bool, material: i32) -> bool {
    let scene_fn = STATE.lock().api.scene;
    // SAFETY: the caller's contract.
    scene_fn.is_some_and(|f| unsafe { f(verts, nv, tris, nt, bake as i32, material) } != 0)
}

pub fn reset_for_test() {
    ARMED.store(false, Ordering::Release);
    DESCRIBED.store(false, Ordering::Release);
    RESAMPLER_PUSHED.store(false, Ordering::Release);
    SAID_REFUSED.store(false, Ordering::Release);
    ROW_INTERIOR.store(-1, Ordering::Release);
    ROW_EXTERIOR.store(-1, Ordering::Release);
    LAST_ENV.store(-1, Ordering::Release);
    RAIN_WET_BITS.store(1.0f32.to_bits(), Ordering::Release);
    UW_MUFFLE_BITS.store(0.0f32.to_bits(), Ordering::Release);
    UW_MUSIC_SRC0.store(0, Ordering::Release);
    UW_MUSIC_SRC1.store(0, Ordering::Release);
    UW_AMB_SRC0.store(0, Ordering::Release);
    UW_AMB_SRC1.store(0, Ordering::Release);
    STATS_AT_TICKS.store(0, Ordering::Release);
    APP_MANAGER_SYM.store(core::ptr::null_mut(), Ordering::Release);
    STREAM_THREAD_SYM.store(core::ptr::null_mut(), Ordering::Release);
    MAIN_WINDOW_SYM.store(core::ptr::null_mut(), Ordering::Release);
    RES_MAN_SYM.store(core::ptr::null_mut(), Ordering::Release);
    AL_BUFFER_DATA_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    CXA_AL_BUFFER_DATA.store(core::ptr::null_mut(), Ordering::Release);
    AL_SOURCEF_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    CXA_AL_SOURCEF.store(core::ptr::null_mut(), Ordering::Release);
    AL_DELETE_SOURCES_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    CXA_AL_DELETE_SOURCES.store(core::ptr::null_mut(), Ordering::Release);
    CXA_AL_DELETE_BUFFERS.store(core::ptr::null_mut(), Ordering::Release);
    CXA_AL_SOURCE_PLAY.store(core::ptr::null_mut(), Ordering::Release);
    CXA_AL_SOURCE_STOP.store(core::ptr::null_mut(), Ordering::Release);
    carry::reset_for_test();
    SHUTTING_DOWN.store(false, Ordering::Release);
    UI_PCM_TID.store(0, Ordering::Release);
    UI_PCM_PTR.store(core::ptr::null_mut(), Ordering::Release);
    UI_PCM_BYTES.store(0, Ordering::Release);
    UI_PCM_RATE.store(0, Ordering::Release);
    WIN_FOCUSED.store(true, Ordering::Release);
    WIN_MINIMIZED.store(false, Ordering::Release);
    BG_MUTED.store(false, Ordering::Release);
    PLAY_3D_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    PLAY_2D_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    SET_POS_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    SET_ENV_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    INIT_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    SHUTDOWN_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    FADE_STOP_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    SLOT_WIN_MSG.store(core::ptr::null_mut(), Ordering::Release);
    cache_hot_api(&CxAudioApi::default());
    *STATE.lock() = SoundRuntimeState::new();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::knobs::{bind_bool, bind_f32, bind_i32};
    use cx_core::services::sound::{
        MUTE_BG_MINIMIZED, MUTE_BG_OFF, MUTE_BG_UNFOCUSED, SDL_WEV_FOCUS_GAINED,
        SDL_WEV_FOCUS_LOST, SDL_WEV_HIDDEN, SDL_WEV_MAXIMIZED, SDL_WEV_MINIMIZED, SDL_WEV_RESTORED,
        SDL_WEV_SHOWN,
    };

    pub(super) static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());
    static LAST_MASTER_BITS: AtomicU32 = AtomicU32::new(0);
    static DEVICE_CALLS: AtomicU32 = AtomicU32::new(0);
    static NEXT_WIN_CALLS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn fake_device(_hrtf: i32, _limiter: i32, master: f32, _channels: i32) {
        LAST_MASTER_BITS.store(master.to_bits(), Ordering::Release);
        DEVICE_CALLS.fetch_add(1, Ordering::AcqRel);
    }

    unsafe extern "C" fn fake_next_win(_ev: isize) -> i32 {
        NEXT_WIN_CALLS.fetch_add(1, Ordering::AcqRel);
        7
    }

    fn send_window_event(kind: u8) -> i32 {
        let mut buf = [0u8; crate::platform::sdl::SDL_EVENT_SIZE];
        buf[0..4].copy_from_slice(&crate::platform::sdl::SDL_WINDOWEVENT.to_ne_bytes());
        buf[0x0C] = kind;
        unsafe { on_win_message(buf.as_ptr() as isize) }
    }

    fn last_master() -> f32 {
        f32::from_bits(LAST_MASTER_BITS.load(Ordering::Acquire))
    }

    #[test]
    fn background_mute_responds_to_window_events_and_restores_master_gain() {
        let _lock = TEST_LOCK.lock();
        reset_for_test();
        LAST_MASTER_BITS.store(0, Ordering::Release);
        DEVICE_CALLS.store(0, Ordering::Release);
        NEXT_WIN_CALLS.store(0, Ordering::Release);

        let _ = bind_bool(b"sound.enabled", true, true);
        let _ = bind_f32(b"sound.master", 0.75, 0.75);
        let _ = bind_i32(b"sound.mutebg", MUTE_BG_OFF, MUTE_BG_OFF);

        STATE.lock().api.device = Some(fake_device);
        let mut next_slot: isize = fake_next_win as *const () as usize as isize;
        SLOT_WIN_MSG.store((&mut next_slot as *mut isize).cast(), Ordering::Release);
        ARMED.store(true, Ordering::Release);

        push_device();
        assert_eq!(last_master(), 0.75);
        assert_eq!(DEVICE_CALLS.load(Ordering::Acquire), 1);

        // Mode Off: focus loss and minimization pass through without muting.
        assert_eq!(send_window_event(SDL_WEV_FOCUS_LOST), 7);
        assert_eq!(send_window_event(SDL_WEV_MINIMIZED), 7);
        assert_eq!(NEXT_WIN_CALLS.load(Ordering::Acquire), 2);
        assert_eq!(DEVICE_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(last_master(), 0.75);

        // Switching to When unfocused while already backgrounded mutes immediately.
        let _ = bind_i32(b"sound.mutebg", MUTE_BG_UNFOCUSED, MUTE_BG_UNFOCUSED);
        push_device();
        assert_eq!(last_master(), 0.0);
        assert_eq!(DEVICE_CALLS.load(Ordering::Acquire), 2);

        // Restoring without focus stays muted under When unfocused; gaining focus restores 0.75.
        assert_eq!(send_window_event(SDL_WEV_RESTORED), 7);
        assert_eq!(last_master(), 0.0);
        assert_eq!(DEVICE_CALLS.load(Ordering::Acquire), 2);
        assert_eq!(send_window_event(SDL_WEV_FOCUS_GAINED), 7);
        assert_eq!(last_master(), 0.75);
        assert_eq!(DEVICE_CALLS.load(Ordering::Acquire), 3);

        // Unrelated event (EXPOSED = 3) neither mutates gain nor blocks forwarding.
        assert_eq!(send_window_event(3), 7);
        assert_eq!(DEVICE_CALLS.load(Ordering::Acquire), 3);

        // Mode When minimized: losing focus alone stays audible; minimizing mutes; maximizing/restoring unmutes.
        let _ = bind_i32(b"sound.mutebg", MUTE_BG_MINIMIZED, MUTE_BG_MINIMIZED);
        push_device();
        let calls_before = DEVICE_CALLS.load(Ordering::Acquire);
        assert_eq!(send_window_event(SDL_WEV_FOCUS_LOST), 7);
        assert_eq!(last_master(), 0.75);
        assert_eq!(DEVICE_CALLS.load(Ordering::Acquire), calls_before);

        assert_eq!(send_window_event(SDL_WEV_MINIMIZED), 7);
        assert_eq!(last_master(), 0.0);
        assert_eq!(DEVICE_CALLS.load(Ordering::Acquire), calls_before + 1);

        assert_eq!(send_window_event(SDL_WEV_MAXIMIZED), 7);
        assert_eq!(last_master(), 0.75);
        assert_eq!(DEVICE_CALLS.load(Ordering::Acquire), calls_before + 2);

        // HIDDEN / SHOWN follow the same minimized path.
        assert_eq!(send_window_event(SDL_WEV_HIDDEN), 7);
        assert_eq!(last_master(), 0.0);
        assert_eq!(send_window_event(SDL_WEV_SHOWN), 7);
        assert_eq!(last_master(), 0.75);

        // Master off restores stock gain (1.0) and stops muting on background events.
        let _ = bind_bool(b"sound.enabled", false, false);
        master();
        assert_eq!(last_master(), 1.0);
        let calls_off = DEVICE_CALLS.load(Ordering::Acquire);
        assert_eq!(send_window_event(SDL_WEV_MINIMIZED), 7);
        assert_eq!(last_master(), 1.0);
        assert_eq!(DEVICE_CALLS.load(Ordering::Acquire), calls_off);

        // Null event forwards cleanly without panicking.
        assert_eq!(unsafe { on_win_message(0) }, 7);

        // Restore defaults for other tests.
        let _ = bind_bool(b"sound.enabled", true, true);
        let _ = bind_f32(b"sound.master", 1.0, 1.0);
        let _ = bind_i32(b"sound.mutebg", MUTE_BG_OFF, MUTE_BG_OFF);
        reset_for_test();
    }

    static TEST_ORIG_CALLS: AtomicU32 = AtomicU32::new(0);
    static TEST_CXA_CALLS: AtomicU32 = AtomicU32::new(0);
    static TEST_LAST_FMT: AtomicI32 = AtomicI32::new(0);
    static TEST_LAST_SIZE: AtomicI32 = AtomicI32::new(0);
    static TEST_LAST_FREQ: AtomicI32 = AtomicI32::new(0);

    unsafe extern "C" fn fake_orig_al_buf(
        _buf: u32,
        fmt: i32,
        _data: *const c_void,
        size: i32,
        freq: i32,
    ) {
        TEST_ORIG_CALLS.fetch_add(1, Ordering::AcqRel);
        TEST_LAST_FMT.store(fmt, Ordering::Release);
        TEST_LAST_SIZE.store(size, Ordering::Release);
        TEST_LAST_FREQ.store(freq, Ordering::Release);
    }

    unsafe extern "C" fn fake_cxa_al_buf(
        buf: u32,
        fmt: i32,
        data: *const c_void,
        size: i32,
        freq: i32,
    ) {
        TEST_CXA_CALLS.fetch_add(1, Ordering::AcqRel);
        unsafe { fake_orig_al_buf(buf, fmt, data, size, freq) };
    }

    #[test]
    fn ui_sound_override_substitutes_only_stock_open_and_close_under_miri() {
        let _lock = TEST_LOCK.lock();
        reset_for_test();
        TEST_ORIG_CALLS.store(0, Ordering::Release);
        TEST_CXA_CALLS.store(0, Ordering::Release);
        TEST_LAST_FMT.store(0, Ordering::Release);
        TEST_LAST_SIZE.store(0, Ordering::Release);
        TEST_LAST_FREQ.store(0, Ordering::Release);

        let dummy_stock: [i16; 4] = [1, 2, 3, 4];
        let mut played = Vec::<Vec<u8>>::new();

        // Unarmed shim: stock gui_open/gui_close suppressed (no smooch), gui_button plays raw.
        play_ui_sound_with(b"gui_open", false, |_| 1, |rr| played.push(rr.to_vec()));
        play_ui_sound_with(b"gui_close", false, |_| 1, |rr| played.push(rr.to_vec()));
        play_ui_sound_with(b"gui_button", false, |_| 1, |rr| played.push(rr.to_vec()));
        assert_eq!(played, alloc::vec![b"gui_button".to_vec()]);

        // Unarmed shim with ui.stocksounds on: stock gui_open/gui_close play raw.
        play_ui_sound_with(b"gui_open", true, |_| 1, |rr| played.push(rr.to_vec()));
        play_ui_sound_with(b"gui_close", true, |_| 1, |rr| played.push(rr.to_vec()));
        assert_eq!(
            played,
            alloc::vec![
                b"gui_button".to_vec(),
                b"gui_open".to_vec(),
                b"gui_close".to_vec(),
            ]
        );

        // Arm the Rust alBufferData wrapper.
        AL_BUFFER_DATA_ORIG.store(
            fake_orig_al_buf as *const () as *mut c_void,
            Ordering::Release,
        );
        CXA_AL_BUFFER_DATA.store(
            fake_cxa_al_buf as *const () as *mut c_void,
            Ordering::Release,
        );

        // Stock gui_open substitutes synthesized mono16 PCM and auto-consumes on first alBufferData.
        play_ui_sound_with(
            b"gui_open",
            false,
            |_| 1,
            |rr| {
                played.push(rr.to_vec());
                unsafe {
                    on_al_buffer_data(1, 0x1103, dummy_stock.as_ptr().cast(), 8, 22050);
                    on_al_buffer_data(2, 0x1103, dummy_stock.as_ptr().cast(), 8, 22050);
                }
            },
        );
        assert_eq!(TEST_ORIG_CALLS.load(Ordering::Acquire), 2);
        assert_eq!(TEST_CXA_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(TEST_LAST_SIZE.load(Ordering::Acquire), 8);

        // Verify the first substituted call itself directly.
        TEST_ORIG_CALLS.store(0, Ordering::Release);
        TEST_CXA_CALLS.store(0, Ordering::Release);
        play_ui_sound_with(
            b"GUI_CLOSE",
            false,
            |_| 1,
            |rr| {
                assert_eq!(rr, b"gui_close");
                unsafe {
                    on_al_buffer_data(3, 0x1103, dummy_stock.as_ptr().cast(), 8, 22050);
                }
            },
        );
        assert_eq!(TEST_ORIG_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(TEST_CXA_CALLS.load(Ordering::Acquire), 0);
        assert_eq!(TEST_LAST_FMT.load(Ordering::Acquire), AL_FORMAT_MONO16);
        assert_eq!(
            TEST_LAST_SIZE.load(Ordering::Acquire),
            (cx_core::ui::sound::CLOSE_SAMPLES * 2) as i32
        );
        assert_eq!(TEST_LAST_FREQ.load(Ordering::Acquire), SAMPLE_RATE);

        // ui.stocksounds bypasses substitution even on stock BIF and forwards through the sound core.
        TEST_ORIG_CALLS.store(0, Ordering::Release);
        TEST_CXA_CALLS.store(0, Ordering::Release);
        play_ui_sound_with(
            b"gui_open",
            true,
            |_| 1,
            |rr| {
                assert_eq!(rr, b"gui_open");
                unsafe {
                    on_al_buffer_data(4, 0x1103, dummy_stock.as_ptr().cast(), 8, 22050);
                }
            },
        );
        assert_eq!(TEST_CXA_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(TEST_LAST_SIZE.load(Ordering::Acquire), 8);

        // Content override (KindLoose = 3) bypasses substitution and forwards through the sound core.
        TEST_ORIG_CALLS.store(0, Ordering::Release);
        TEST_CXA_CALLS.store(0, Ordering::Release);
        play_ui_sound_with(
            b"gui_open",
            false,
            |_| 3,
            |rr| {
                assert_eq!(rr, b"gui_open");
                unsafe {
                    on_al_buffer_data(4, 0x1103, dummy_stock.as_ptr().cast(), 8, 22050);
                }
            },
        );
        assert_eq!(TEST_CXA_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(TEST_LAST_SIZE.load(Ordering::Acquire), 8);

        // Mismatched thread ID passes straight through to the sound core without consuming the override.
        let armed = ensure_ui_cue(true);
        UI_PCM_PTR.store(armed.as_ptr().cast_mut(), Ordering::Relaxed);
        UI_PCM_BYTES.store((armed.len() * 2) as i32, Ordering::Relaxed);
        UI_PCM_RATE.store(SAMPLE_RATE, Ordering::Relaxed);
        let foreign_tid = crate::platform::image::current_thread_id().wrapping_add(1).max(1);
        UI_PCM_TID.store(foreign_tid, Ordering::Release);
        TEST_CXA_CALLS.store(0, Ordering::Release);
        unsafe {
            on_al_buffer_data(5, 0x1103, dummy_stock.as_ptr().cast(), 8, 22050);
        }
        assert_eq!(TEST_CXA_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(UI_PCM_TID.load(Ordering::Acquire), foreign_tid);
        UI_PCM_TID.store(0, Ordering::Release);

        // Past exit latch: suppressed completely (even with ui.stocksounds on).
        SHUTTING_DOWN.store(true, Ordering::Release);
        let mut called_after_exit = false;
        play_ui_sound_with(b"gui_open", false, |_| 1, |_| called_after_exit = true);
        play_ui_sound_with(b"gui_open", true, |_| 1, |_| called_after_exit = true);
        play_ui_sound_with(b"gui_button", false, |_| 1, |_| called_after_exit = true);
        assert!(!called_after_exit);

        reset_for_test();
    }

    static TEST_SF_CALLS: AtomicU32 = AtomicU32::new(0);
    static TEST_SF_SRC: AtomicU32 = AtomicU32::new(0);
    static TEST_SF_PARAM: AtomicI32 = AtomicI32::new(0);
    static TEST_SF_VAL_BITS: AtomicU32 = AtomicU32::new(0);
    static TEST_DEL_CALLS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn fake_cxa_al_sourcef(src: u32, param: i32, value: f32) {
        TEST_SF_CALLS.fetch_add(1, Ordering::AcqRel);
        TEST_SF_SRC.store(src, Ordering::Release);
        TEST_SF_PARAM.store(param, Ordering::Release);
        TEST_SF_VAL_BITS.store(value.to_bits(), Ordering::Release);
    }

    unsafe extern "C" fn fake_cxa_al_delete_sources(_n: i32, _srcs: *const u32) {
        TEST_DEL_CALLS.fetch_add(1, Ordering::AcqRel);
    }

    unsafe extern "C" fn fake_al_live_yes() -> i32 {
        1
    }

    fn last_sf_val() -> f32 {
        f32::from_bits(TEST_SF_VAL_BITS.load(Ordering::Acquire))
    }

    #[test]
    fn ui_volume_scales_only_tracked_gui_sources_and_updates_live_under_miri() {
        let _lock = TEST_LOCK.lock();
        reset_for_test();
        TEST_SF_CALLS.store(0, Ordering::Release);
        TEST_SF_SRC.store(0, Ordering::Release);
        TEST_SF_PARAM.store(0, Ordering::Release);
        TEST_SF_VAL_BITS.store(0, Ordering::Release);
        TEST_DEL_CALLS.store(0, Ordering::Release);

        let _ = bind_bool(b"sound.enabled", true, true);
        let _ = bind_f32(b"sound.ui", 0.5, 0.5);

        CXA_AL_SOURCEF.store(
            fake_cxa_al_sourcef as *const () as *mut c_void,
            Ordering::Release,
        );
        CXA_AL_DELETE_SOURCES.store(
            fake_cxa_al_delete_sources as *const () as *mut c_void,
            Ordering::Release,
        );
        CXA_AL_LIVE.store(
            fake_al_live_yes as *const () as *mut c_void,
            Ordering::Release,
        );
        ARMED.store(true, Ordering::Release);

        // Non-GUI 2D/3D source passes through untouched.
        unsafe { on_al_sourcef(10, AL_GAIN, 0.8) };
        assert_eq!(TEST_SF_SRC.load(Ordering::Acquire), 10);
        assert!((last_sf_val() - 0.8).abs() < 1e-6);

        // Inside GROUP_GUI PlaySourceOn2DVoice: AL_GAIN is scaled, non-AL_GAIN passes untouched.
        {
            let _guard = UiGainGuard::arm();
            unsafe { on_al_sourcef(42, 0x1003, 1.25) }; // AL_PITCH untouched
            assert_eq!(TEST_SF_PARAM.load(Ordering::Acquire), 0x1003);
            assert!((last_sf_val() - 1.25).abs() < 1e-6);

            unsafe { on_al_sourcef(42, AL_GAIN, 0.8) };
            assert_eq!(TEST_SF_SRC.load(Ordering::Acquire), 42);
            assert_eq!(TEST_SF_PARAM.load(Ordering::Acquire), AL_GAIN);
            assert!((last_sf_val() - 0.4).abs() < 1e-6);
        }

        // Subsequent engine SetVolume on the still-playing GUI source stays scaled.
        unsafe { on_al_sourcef(42, AL_GAIN, 0.6) };
        assert!((last_sf_val() - 0.3).abs() < 1e-6);

        // Live slider drag re-applies sound.ui against stored raw_gain (0.6), not double-scaled!
        let _ = bind_f32(b"sound.ui", 0.25, 0.25);
        push_ui_volume();
        assert_eq!(TEST_SF_SRC.load(Ordering::Acquire), 42);
        assert!((last_sf_val() - 0.15).abs() < 1e-6);

        // Mute to 0 silences live GUI source.
        let _ = bind_f32(b"sound.ui", 0.0, 0.0);
        push_ui_volume();
        assert_eq!(last_sf_val(), 0.0);

        // Master sound.enabled off restores stock raw gain (0.6).
        let _ = bind_bool(b"sound.enabled", false, false);
        master();
        assert!((last_sf_val() - 0.6).abs() < 1e-6);
        let _ = bind_bool(b"sound.enabled", true, true);
        let _ = bind_f32(b"sound.ui", 0.5, 0.5);

        // Foreign thread ID never scales a non-GUI source.
        let foreign_tid = crate::platform::image::current_thread_id().wrapping_add(1).max(1);
        STATE.lock().ui_play_tid = foreign_tid;
        unsafe { on_al_sourcef(99, AL_GAIN, 0.9) };
        assert!((last_sf_val() - 0.9).abs() < 1e-6);
        STATE.lock().ui_play_tid = 0;

        // Deleting source 42 untracks it; later reuse of ID 42 for non-GUI sound is unscaled.
        let del = [42u32];
        unsafe { on_al_delete_sources(1, del.as_ptr()) };
        assert_eq!(TEST_DEL_CALLS.load(Ordering::Acquire), 1);
        unsafe { on_al_sourcef(42, AL_GAIN, 0.7) };
        assert!((last_sf_val() - 0.7).abs() < 1e-6);

        // Null / non-positive alDeleteSources arguments are safe under Miri.
        unsafe {
            on_al_delete_sources(0, core::ptr::null());
            on_al_delete_sources(-1, core::ptr::null());
        }

        // Restore defaults for other tests.
        let _ = bind_bool(b"sound.enabled", true, true);
        let _ = bind_f32(b"sound.ui", 1.0, 1.0);
        reset_for_test();
    }
}
