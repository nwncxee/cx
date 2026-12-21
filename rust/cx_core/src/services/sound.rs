//! Verus-verified Sound vertical state machines and pure `#![no_std]` DSP/mix helpers
//! (`managed/Services/Sound/{SoundService,SoundStreams,SoundScene,SoundCore}.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CATEGORIES: usize = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OUT_AUTO: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OUT_HEADPHONES: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OUT_SPEAKERS: i32 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MUTE_BG_OFF: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MUTE_BG_UNFOCUSED: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MUTE_BG_MINIMIZED: i32 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WINDOW_HIDDEN_FLAG: u32 = 0x0000_0008;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WINDOW_MINIMIZED_FLAG: u32 = 0x0000_0040;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WINDOW_INPUT_FOCUS_FLAG: u32 = 0x0000_0200;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WEV_SHOWN: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WEV_HIDDEN: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WEV_MINIMIZED: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WEV_MAXIMIZED: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WEV_RESTORED: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WEV_FOCUS_GAINED: u8 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WEV_FOCUS_LOST: u8 = 13;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_WIDE_LOOP: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP_GUI: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UI_VOLUME_MIN: f32 = 0.0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UI_VOLUME_MAX: f32 = 1.5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STREAM_CH_MUSIC: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STREAM_CH_BED: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FADE_RAMP: i32 = 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_INTERIOR: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_UNDERGROUND: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_NATURAL: u32 = 4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_GENERIC: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_MASONRY: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_CAVE: i32 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SETTLE_SECONDS: f64 = 1.0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESEND_SECONDS: f64 = 10.0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESEND_GROWTH: f32 = 1.1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMPTY_SECONDS: f64 = 15.0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_SAMPLE_EVERY: u32 = 15;

pub const CATEGORY_TARGETS_DB: [f32; CATEGORIES] = [-30.0, -26.0, -20.0, -22.0, -20.0, -22.0];

/// The mixer's knobs, as the host service hands them to `cx_host`'s `sound_core`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CxaConfig {
    pub enabled: i32,
    pub binaural: i32,
    pub occlusion: i32,
    pub reflections: i32,
    pub pathing: i32,
    pub rays: i32,
    pub bounces: i32,
    pub order: i32,
    pub duration: f32,
    pub reverb_gain: f32,
    pub air_scale: f32,
    pub curve: i32,
    pub rolloff: f32,
    pub taper: f32,
    pub pitch_variance: i32,
    pub detune: f32,
    pub random_start: i32,
    pub drift_db: f32,
    pub normalize: f32,
    pub cat_gain_db: [f32; CATEGORIES],
    pub cat_target_db: [f32; CATEGORIES],
    pub dup_cap: i32,
    pub shelf_db: f32,
    pub duck_db: f32,
    pub fix_3d: i32,
    pub compressor: i32,
}

/// What the engine's 3D start says about the voice it is about to play.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CxaMeta {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub near: f32,
    pub far: f32,
    pub variance: f32,
    pub group: i32,
    pub offset: i32,
    pub is_2d: i32,
}

/// The mixer's counters, for the `[sound]` log line.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CxaStats {
    pub voices: i32,
    pub blobs: i32,
    pub slot_refused: i32,
    pub capture_refused: i32,
    pub bus_rate: i32,
    pub bus_channels: i32,
    pub scene_tris: i32,
    pub probes: i32,
    pub bake_state: i32,
    pub bus_open: i32,
    pub frames: i64,
    pub render_ms_avg: f32,
    pub render_ms_max: f32,
    pub sim_ms_avg: f32,
    pub refl_ms_avg: f32,
    pub capture_ms_max: f32,
    pub underruns: i32,
    pub late_frames: i32,
    pub held_frames: i32,
    pub ring_low: i32,
    pub ring_lead: i32,
}

/// Resolve the active reverb mode: an area whose builder set `EnvAudio` (> 0) overrides
/// simulated room (1) / per-sound echoes (2) / smooth room (4) to Area Preset (3); Off (0) and Area Preset (3)
/// stay unchanged.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (env_row > 0 && (knob == 1 || knob == 2 || knob == 4)) ==> r == 3,
        !(env_row > 0 && (knob == 1 || knob == 2 || knob == 4)) ==> r == knob,
))]
pub fn reverb_mode(knob: i32, env_row: i32) -> i32 {
    if env_row > 0 && (knob == 1 || knob == 2 || knob == 4) {
        3
    } else {
        knob
    }
}

/// Map `sound.output` boot knob (`Auto=0`, `Headphones=1`, `Speakers=2`) to Steam Audio binaural mode.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        output_boot == OUT_HEADPHONES ==> r == 1,
        output_boot == OUT_SPEAKERS ==> r == 0,
        (output_boot != OUT_HEADPHONES && output_boot != OUT_SPEAKERS) ==> r == -1,
        -1 <= r && r <= 1,
))]
pub fn binaural_mode(output_boot: i32) -> i32 {
    if output_boot == OUT_HEADPHONES {
        1
    } else if output_boot == OUT_SPEAKERS {
        0
    } else {
        -1
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !enabled ==> r == -1,
        enabled ==> (-1 <= r && r <= 1),
))]
pub fn device_hrtf(enabled: bool, output_boot: i32) -> i32 {
    if !enabled {
        -1
    } else {
        binaural_mode(output_boot)
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (!enabled || output_boot == OUT_HEADPHONES) ==> r == 0,
        (enabled && output_boot != OUT_HEADPHONES) ==> r == layout_boot,
))]
pub fn device_layout(enabled: bool, output_boot: i32, layout_boot: i32) -> i32 {
    if enabled && output_boot != OUT_HEADPHONES {
        layout_boot
    } else {
        0
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 0 || r == 1,
        (!enabled || limiter) ==> r == 1,
        (enabled && !limiter) ==> r == 0,
))]
pub fn device_limiter(enabled: bool, limiter: bool) -> i32 {
    if !enabled || limiter { 1 } else { 0 }
}

/// True when `sound.mutebg` wants game audio muted for the window's live `(focused, minimized)` state.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        mode == MUTE_BG_UNFOCUSED ==> (r <==> (!focused || minimized)),
        mode == MUTE_BG_MINIMIZED ==> (r <==> minimized),
        (mode != MUTE_BG_UNFOCUSED && mode != MUTE_BG_MINIMIZED) ==> !r,
))]
pub fn should_mute_background(mode: i32, focused: bool, minimized: bool) -> bool {
    if mode == MUTE_BG_UNFOCUSED {
        !focused || minimized
    } else if mode == MUTE_BG_MINIMIZED {
        minimized
    } else {
        false
    }
}

/// Advance tracked `(focused, minimized)` window state on an `SDL_WINDOWEVENT` subtype byte.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        kind == SDL_WEV_FOCUS_GAINED ==> (r.0 && !r.1),
        kind == SDL_WEV_FOCUS_LOST ==> (!r.0 && r.1 == minimized),
        (kind == SDL_WEV_MINIMIZED || kind == SDL_WEV_HIDDEN) ==> (r.0 == focused && r.1),
        (kind == SDL_WEV_RESTORED || kind == SDL_WEV_MAXIMIZED || kind == SDL_WEV_SHOWN)
            ==> (r.0 == focused && !r.1),
        (kind != SDL_WEV_SHOWN
            && kind != SDL_WEV_HIDDEN
            && kind != SDL_WEV_MINIMIZED
            && kind != SDL_WEV_MAXIMIZED
            && kind != SDL_WEV_RESTORED
            && kind != SDL_WEV_FOCUS_GAINED
            && kind != SDL_WEV_FOCUS_LOST) ==> (r.0 == focused && r.1 == minimized),
))]
pub fn step_window_state(focused: bool, minimized: bool, kind: u8) -> (bool, bool) {
    match kind {
        SDL_WEV_FOCUS_GAINED => (true, false),
        SDL_WEV_FOCUS_LOST => (false, minimized),
        SDL_WEV_MINIMIZED | SDL_WEV_HIDDEN => (focused, true),
        SDL_WEV_RESTORED | SDL_WEV_MAXIMIZED | SDL_WEV_SHOWN => (focused, false),
        _ => (focused, minimized),
    }
}

/// Decode SDL2's `SDL_GetWindowFlags` bitmask into `(focused, minimized)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 <==> ((flags & SDL_WINDOW_INPUT_FOCUS_FLAG) != 0),
        r.1 <==> ((flags & (SDL_WINDOW_MINIMIZED_FLAG | SDL_WINDOW_HIDDEN_FLAG)) != 0),
))]
pub fn window_state_from_flags(flags: u32) -> (bool, bool) {
    (
        (flags & SDL_WINDOW_INPUT_FOCUS_FLAG) != 0,
        (flags & (SDL_WINDOW_MINIMIZED_FLAG | SDL_WINDOW_HIDDEN_FLAG)) != 0,
    )
}

/// True when a 2D voice plays an area-wide placed loop and `sound.placeloops` wants it positional.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> (place_loops && group == AREA_WIDE_LOOP),
))]
pub fn should_override_2d_loop(place_loops: bool, group: u8) -> bool {
    place_loops && group == AREA_WIDE_LOOP
}

/// True when `prioritygroups.2da` row `group` is the `GUI` row (interface clicks, NUI cues,
/// and inventory item pickup/drop sounds).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> (group == GROUP_GUI),
))]
pub fn is_ui_sound_group(group: u8) -> bool {
    group == GROUP_GUI
}

/// Classify `StreamFadeAndStop` target pointer against `CNWCAmbientSound::{music, ambient}`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == -1 || r == STREAM_CH_MUSIC || r == STREAM_CH_BED,
        (amb_null || truncated != 0) ==> r == -1,
        r == STREAM_CH_MUSIC ==> (!amb_null && truncated == 0 && handle == music_ptr),
        r == STREAM_CH_BED ==> (!amb_null && truncated == 0 && handle != music_ptr && handle == bed_ptr),
))]
pub fn stream_channel(
    handle: usize,
    music_ptr: usize,
    bed_ptr: usize,
    amb_null: bool,
    truncated: i32,
) -> i32 {
    if amb_null || truncated != 0 {
        return -1;
    }
    if handle == music_ptr {
        STREAM_CH_MUSIC
    } else if handle == bed_ptr {
        STREAM_CH_BED
    } else {
        -1
    }
}

/// Gate condition for swapping a stream into its crossfade spare (`ms > 0`, knobs on, live bus, valid channel).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> (ms > 0 && enabled && crossfade && al_live && (ch == STREAM_CH_MUSIC || ch == STREAM_CH_BED)),
))]
pub fn stream_should_crossfade(
    ms: u32,
    enabled: bool,
    crossfade: bool,
    al_live: bool,
    ch: i32,
) -> bool {
    ms != 0
        && enabled
        && crossfade
        && al_live
        && (ch == STREAM_CH_MUSIC || ch == STREAM_CH_BED)
}

/// Compute engine 2D/3D voice budget passed into `CExoSoundInternal::Initialize`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !enabled_boot ==> (r.0 == orig_2d && r.1 == orig_3d),
        enabled_boot ==> (r.0 == (voices2d_boot as u8) && r.1 == (voices3d_boot as u8)),
))]
pub fn voice_budget_bytes(
    enabled_boot: bool,
    voices2d_boot: i32,
    voices3d_boot: i32,
    orig_2d: u8,
    orig_3d: u8,
) -> (u8, u8) {
    if enabled_boot {
        (voices2d_boot as u8, voices3d_boot as u8)
    } else {
        (orig_2d, orig_3d)
    }
}

/// Classify `CNWCArea` acoustic material from ARE flags (`Generic=0`, `Masonry=1`, `Cave=2`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == MAT_GENERIC || r == MAT_MASONRY || r == MAT_CAVE,
        area_null ==> r == MAT_GENERIC,
))]
pub fn area_material(area_flags: u32, area_null: bool) -> i32 {
    if area_null {
        return MAT_GENERIC;
    }
    if (area_flags & FLAG_NATURAL) != 0 {
        if (area_flags & (FLAG_INTERIOR | FLAG_UNDERGROUND)) != 0 {
            MAT_CAVE
        } else {
            MAT_GENERIC
        }
    } else if (area_flags & FLAG_UNDERGROUND) != 0 {
        MAT_MASONRY
    } else {
        MAT_GENERIC
    }
}

/// Pure `no_std` `f64` exponential `exp(x)` using range reduction `x = k * ln(2) + r` (`|r| <= ln(2)/2`).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn exp_f64(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x > 709.78 {
        return f64::INFINITY;
    }
    if x < -745.13 {
        return 0.0;
    }
    const LN2_HI: f64 = 6.931_471_803_691_238_164_90e-01;
    const LN2_LO: f64 = 1.908_214_929_270_587_700_02e-10;
    const INV_LN2: f64 = core::f64::consts::LOG2_E;

    let kd = x * INV_LN2;
    let k = if kd >= 0.0 {
        (kd + 0.5) as i64
    } else {
        (kd - 0.5) as i64
    };
    let kf = k as f64;
    let r = (x - kf * LN2_HI) - kf * LN2_LO;

    // 11-term Taylor polynomial over |r| <= 0.347 gives full IEEE-754 f64 accuracy.
    let mut sum = 1.0f64;
    let mut term = 1.0f64;
    let mut i = 1i32;
    while i <= 11 {
        term *= r / (i as f64);
        sum += term;
        i += 1;
    }

    // Scale by 2^k safely (split if near subnormal range).
    if k >= -1022 && k <= 1023 {
        let scale = f64::from_bits(((k + 1023) as u64) << 52);
        sum * scale
    } else if k < -1022 {
        let k1 = -512i64;
        let k2 = k - k1;
        let s1 = f64::from_bits(((k1 + 1023) as u64) << 52);
        let s2 = f64::from_bits(((k2.max(-1022) + 1023) as u64) << 52);
        (sum * s1) * s2
    } else {
        f64::INFINITY
    }
}

/// Pure `no_std` `10^x` in `f32`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn pow10_f32(x: f32) -> f32 {
    exp_f64((x as f64) * core::f64::consts::LN_10) as f32
}

/// Convert decibels to linear amplitude (`10^(db / 20)`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn db_to_lin(db: f32) -> f32 {
    pow10_f32(db / 20.0)
}

/// Effective listener master gain: `0.0` while background-muted (and enabled), `master` when enabled
/// and audible, or `1.0` (stock default) when CX sound is disabled.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn device_master(enabled: bool, master: f32, bg_muted: bool) -> f32 {
    if !enabled {
        1.0
    } else if bg_muted {
        0.0
    } else {
        master
    }
}

/// Scale a 2D GUI voice's OpenAL `AL_GAIN` by `sound.ui` (`[0.0, 1.5]`), returning `raw_gain`
/// untouched when CX sound is disabled or `ui_volume == 1.0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn scale_ui_gain(raw_gain: f32, enabled: bool, ui_volume: f32) -> f32 {
    if !enabled || !raw_gain.is_finite() || raw_gain <= 0.0 {
        return raw_gain;
    }
    let vol = if ui_volume.is_finite() {
        ui_volume.clamp(UI_VOLUME_MIN, UI_VOLUME_MAX)
    } else {
        1.0
    };
    if vol == 1.0 {
        raw_gain
    } else {
        raw_gain * vol
    }
}

/// Normalized music level `[0, 1]` fed to ambience ducking.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn music_duck_level(music_null: bool, is_playing: i32, volume: u8) -> f32 {
    if music_null || is_playing == 0 {
        0.0
    } else {
        (volume as f32) / 127.0
    }
}

/// Wet reverb scale in rain (`10^(rain_db * density / 20)`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn rain_wet_scale(rain_db: f32, density: f32) -> f32 {
    pow10_f32((rain_db * density) / 20.0)
}

/// Whether `SoundScene` should send or re-send the static area mesh to Steam Audio.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn sound_scene_should_send(
    sent: i32,
    n: i32,
    since_changed_s: f64,
    since_sent_s: f64,
) -> bool {
    if n <= 0 || since_changed_s < SETTLE_SECONDS {
        return false;
    }
    sent == 0 || ((n as f32) >= (sent as f32) * RESEND_GROWTH && since_sent_s >= RESEND_SECONDS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverb_and_material_and_streams_behave_as_expected() {
        assert_eq!(reverb_mode(1, 11), 3);
        assert_eq!(reverb_mode(2, 11), 3);
        assert_eq!(reverb_mode(1, 0), 1);
        assert_eq!(reverb_mode(2, 0), 2);
        assert_eq!(reverb_mode(0, 11), 0);
        assert_eq!(reverb_mode(3, 0), 3);
        assert_eq!(reverb_mode(4, 0), 4);
        assert_eq!(reverb_mode(4, 11), 3);

        assert_eq!(binaural_mode(OUT_AUTO), -1);
        assert_eq!(binaural_mode(OUT_HEADPHONES), 1);
        assert_eq!(binaural_mode(OUT_SPEAKERS), 0);
        assert_eq!(device_hrtf(false, OUT_HEADPHONES), -1);
        assert_eq!(device_layout(true, OUT_SPEAKERS, 6), 6);
        assert_eq!(device_layout(true, OUT_HEADPHONES, 6), 0);
        assert_eq!(device_limiter(true, false), 0);
        assert_eq!(device_limiter(false, false), 1);

        assert_eq!(area_material(0, true), MAT_GENERIC);
        assert_eq!(area_material(FLAG_NATURAL | FLAG_INTERIOR, false), MAT_CAVE);
        assert_eq!(area_material(FLAG_NATURAL, false), MAT_GENERIC);
        assert_eq!(area_material(FLAG_UNDERGROUND, false), MAT_MASONRY);
        assert_eq!(area_material(FLAG_INTERIOR, false), MAT_GENERIC);

        assert_eq!(stream_channel(10, 10, 20, false, 0), STREAM_CH_MUSIC);
        assert_eq!(stream_channel(20, 10, 20, false, 0), STREAM_CH_BED);
        assert_eq!(stream_channel(10, 10, 20, true, 0), -1);
        assert_eq!(stream_channel(10, 10, 20, false, 1), -1);
        assert_eq!(stream_channel(30, 10, 20, false, 0), -1);

        assert!(stream_should_crossfade(500, true, true, true, STREAM_CH_MUSIC));
        assert!(!stream_should_crossfade(0, true, true, true, STREAM_CH_MUSIC));
        assert!(!stream_should_crossfade(500, true, false, true, STREAM_CH_MUSIC));
        assert!(!stream_should_crossfade(500, true, true, true, -1));

        assert!((db_to_lin(0.0) - 1.0).abs() < 1e-6);
        assert!((db_to_lin(-20.0) - 0.1).abs() < 1e-6);
        assert!((db_to_lin(20.0) - 10.0).abs() < 1e-5);
        assert!((db_to_lin(-6.0) - 0.501_187_2).abs() < 1e-5);
        assert!((rain_wet_scale(-9.0, 1.0) - 0.354_813_4).abs() < 1e-5);

        assert!(!sound_scene_should_send(0, 0, 5.0, 20.0));
        assert!(!sound_scene_should_send(0, 100, 0.5, 20.0));
        assert!(sound_scene_should_send(0, 100, 1.0, 0.0));
        assert!(!sound_scene_should_send(100, 105, 2.0, 12.0));
        assert!(!sound_scene_should_send(100, 120, 2.0, 5.0));
        assert!(sound_scene_should_send(100, 111, 2.0, 10.0));
    }

    #[test]
    fn background_mute_modes_and_window_state_transitions() {
        // Off mode never mutes regardless of focus or minimization.
        for focused in [false, true] {
            for minimized in [false, true] {
                assert!(!should_mute_background(MUTE_BG_OFF, focused, minimized));
                assert!(!should_mute_background(99, focused, minimized));
                assert!(!should_mute_background(-1, focused, minimized));
            }
        }
        // Unfocused mode mutes when unfocused or minimized; audible only when focused & not minimized.
        assert!(!should_mute_background(MUTE_BG_UNFOCUSED, true, false));
        assert!(should_mute_background(MUTE_BG_UNFOCUSED, false, false));
        assert!(should_mute_background(MUTE_BG_UNFOCUSED, false, true));
        assert!(should_mute_background(MUTE_BG_UNFOCUSED, true, true));

        // Minimized mode mutes only when minimized/hidden.
        assert!(!should_mute_background(MUTE_BG_MINIMIZED, true, false));
        assert!(!should_mute_background(MUTE_BG_MINIMIZED, false, false));
        assert!(should_mute_background(MUTE_BG_MINIMIZED, false, true));
        assert!(should_mute_background(MUTE_BG_MINIMIZED, true, true));

        // Device master gain respects enabled flag and background mute.
        assert_eq!(device_master(true, 0.75, false), 0.75);
        assert_eq!(device_master(true, 0.75, true), 0.0);
        assert_eq!(device_master(true, 1.35, false), 1.35);
        assert_eq!(device_master(false, 0.75, false), 1.0);
        assert_eq!(device_master(false, 0.75, true), 1.0);

        // SDL window event transitions.
        assert_eq!(step_window_state(true, false, SDL_WEV_FOCUS_LOST), (false, false));
        assert_eq!(step_window_state(false, false, SDL_WEV_MINIMIZED), (false, true));
        assert_eq!(step_window_state(false, true, SDL_WEV_RESTORED), (false, false));
        assert_eq!(step_window_state(false, false, SDL_WEV_FOCUS_GAINED), (true, false));
        assert_eq!(step_window_state(false, true, SDL_WEV_FOCUS_GAINED), (true, false));
        assert_eq!(step_window_state(true, false, SDL_WEV_HIDDEN), (true, true));
        assert_eq!(step_window_state(true, true, SDL_WEV_SHOWN), (true, false));
        assert_eq!(step_window_state(false, true, SDL_WEV_MAXIMIZED), (false, false));
        assert_eq!(step_window_state(true, false, 3), (true, false)); // EXPOSED unchanged
        assert_eq!(step_window_state(false, true, 5), (false, true)); // RESIZED unchanged

        // SDL_GetWindowFlags decoding.
        assert_eq!(window_state_from_flags(SDL_WINDOW_INPUT_FOCUS_FLAG), (true, false));
        assert_eq!(window_state_from_flags(0), (false, false));
        assert_eq!(window_state_from_flags(SDL_WINDOW_MINIMIZED_FLAG), (false, true));
        assert_eq!(window_state_from_flags(SDL_WINDOW_HIDDEN_FLAG), (false, true));
        assert_eq!(
            window_state_from_flags(SDL_WINDOW_INPUT_FOCUS_FLAG | SDL_WINDOW_MINIMIZED_FLAG),
            (true, true)
        );
    }

    #[test]
    fn ui_sound_group_and_gain_scaling() {
        for g in 0u8..=21 {
            assert_eq!(is_ui_sound_group(g), g == GROUP_GUI);
        }
        assert!((scale_ui_gain(0.7, true, 1.0) - 0.7).abs() < 1e-6);
        assert_eq!(scale_ui_gain(0.7, true, 0.0), 0.0);
        assert!((scale_ui_gain(0.8, true, 0.5) - 0.4).abs() < 1e-6);
        assert!((scale_ui_gain(0.8, true, 1.5) - 1.2).abs() < 1e-6);
        assert_eq!(scale_ui_gain(0.8, true, -0.5), 0.0);
        assert!((scale_ui_gain(0.8, true, 3.0) - 1.2).abs() < 1e-6);
        assert!((scale_ui_gain(0.8, true, f32::NAN) - 0.8).abs() < 1e-6);
        assert!((scale_ui_gain(0.8, true, f32::INFINITY) - 0.8).abs() < 1e-6);
        assert!((scale_ui_gain(0.7, false, 0.0) - 0.7).abs() < 1e-6);
        assert!((scale_ui_gain(0.7, false, 0.25) - 0.7).abs() < 1e-6);
        assert_eq!(scale_ui_gain(0.0, true, 1.5), 0.0);
    }

    #[test]
    fn cxa_struct_sizes_are_pinned() {
        assert_eq!(core::mem::size_of::<CxaConfig>(), 144);
        assert_eq!(core::mem::size_of::<CxaMeta>(), 36);
        assert_eq!(core::mem::size_of::<CxaStats>(), 88);
    }
}
