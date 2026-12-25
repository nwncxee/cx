//! Everything the sound core keeps: the tables the engine's threads, the render and the simulation share under one
//! lock, each thread's private half, and the atomics that cross threads with no lock at all.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicPtr, AtomicU8, AtomicU32, AtomicU64, Ordering};

use cx_core::services::sound::{CxaConfig, CxaMeta, CxaStats};
use cx_core::services::sound_mix::{Biquad, MAX_AMBI, MAX_BLOBS, MAX_REFL, MAX_SLOTS, Pcm, delay_line};
use cx_core::services::sound_reverb::Decay;

use super::al::{self, AlFns};
use super::ipl::{self, Handle, IPLDeviationModel, IPLReflectionEffectParams, IPLSimulationOutputs, IPLSpeakerLayout, IplFns};
use crate::platform::clock;
use crate::platform::sync::SpinMutex;
use crate::platform::thread::{OsLock, OsLockGuard, Wake};

/// OpenAL sources tracked for the underwater filter.
pub(super) const MAX_AL_SRCS: usize = 256;
/// How long a scene swap waits for the render to leave its reflection section before deferring the swap.
pub(super) const QUIESCE_SECONDS: f64 = 2.0;
/// Threads that may hold a pending 3D start at once: the main thread and AsyncSoundStream, with room to spare.
const PENDING_THREADS: usize = 4;

/// A captured sound. `refs` and `next_dead` are the lock's; the samples never change, so a holder reads them
/// with no lock.
pub(super) struct Blob {
    pub refs: i32,
    pub pcm: Pcm,
    pub next_dead: *mut Blob,
}

#[derive(Copy, Clone)]
pub(super) struct BlobRef {
    pub buf: u32,
    pub b: *mut Blob,
}

/// One engine 3D voice as the engine drives it (main/stream threads write, render and sim read -- all under the lock).
#[derive(Copy, Clone)]
pub(super) struct Slot {
    /// 0 = free (unless busy).
    pub src: u32,
    /// The render still holds resources for it (a tail ringing out).
    pub busy: bool,
    /// Bumps on every (re)start.
    pub start: u32,
    pub paused: bool,
    pub stopped: bool,
    pub blob: *mut Blob,
    pub looping: bool,
    pub offset: i32,
    pub group: i32,
    pub cat: usize,
    pub is_2d: bool,
    pub gain: f32,
    pub pitch: f32,
    pub near_d: f32,
    pub far_d: f32,
    pub pos: [f32; 3],
    pub drift_seed: u32,
    /// The simulation's latest answer, stamped with the start it was computed for.
    pub sim_start: u32,
    pub occlusion: f32,
    pub transmission: [f32; 3],
    /// Per-source reflections pool entry, -1 = the room send.
    pub refl_idx: i32,
    pub refl: IPLReflectionEffectParams,
    pub path_valid: bool,
    pub path_eq: [f32; 3],
    pub path_sh: [f32; MAX_AMBI],
}

impl Slot {
    pub const FREE: Slot = Slot {
        src: 0,
        busy: false,
        start: 0,
        paused: false,
        stopped: false,
        blob: core::ptr::null_mut(),
        looping: false,
        offset: 0,
        group: 0,
        cat: 0,
        is_2d: false,
        gain: 0.0,
        pitch: 0.0,
        near_d: 0.0,
        far_d: 0.0,
        pos: [0.0; 3],
        drift_seed: 0,
        sim_start: 0,
        occlusion: 0.0,
        transmission: [0.0; 3],
        refl_idx: -1,
        refl: ipl::zeroed(),
        path_valid: false,
        path_eq: [0.0; 3],
        path_sh: [0.0; MAX_AMBI],
    };

    #[inline]
    pub fn live(&self) -> bool {
        self.src != 0 && !self.stopped
    }
}

/// The render's private half of a slot.
#[derive(Copy, Clone)]
pub(super) struct Voice {
    pub start: u32,
    pub playing: bool,
    /// What still rings after the sound ended, played through GetTail: no effect runs over silence.
    pub tail_dry: bool,
    pub tail_path: bool,
    pub tail_refl: bool,
    pub tail_refl_idx: usize,
    pub tail_path_mix: f32,
    /// Its first frame: duplicate gains land at once, not over the smoothing.
    pub fresh: bool,
    pub blob: *mut Blob,
    pub phase: f64,
    pub gain_sm: f32,
    pub dup_sm: f32,
    pub lfo_phase: f32,
    pub lfo_rate: f32,
    pub lp_state: f32,
    pub shelf: Biquad,
    /// The gain `shelf` was designed for; 0 while it has no design.
    pub shelf_db: f32,
}

impl Voice {
    pub const IDLE: Voice = Voice {
        start: 0,
        playing: false,
        tail_dry: false,
        tail_path: false,
        tail_refl: false,
        tail_refl_idx: 0,
        tail_path_mix: 0.0,
        fresh: false,
        blob: core::ptr::null_mut(),
        phase: 0.0,
        gain_sm: 0.0,
        dup_sm: 0.0,
        lfo_phase: 0.0,
        lfo_rate: 0.0,
        lp_state: 0.0,
        shelf: Biquad::ZERO,
        shelf_db: 0.0,
    };

    #[inline]
    pub fn active(&self) -> bool {
        self.playing || self.tail_dry || self.tail_path || self.tail_refl
    }
}

/// A voice's Steam Audio effects, made once.
#[derive(Copy, Clone)]
pub(super) struct VoiceFx {
    pub direct: Handle,
    pub binaural: Handle,
    pub panning: Handle,
    pub path: Handle,
}

/// What the first bus fixed: the format, and every Steam Audio object the render and the simulation use. Written by
/// the main thread before `ready` goes up and the render thread starts; read-only after.
pub(super) struct SaFixed {
    pub rate: i32,
    /// Samples a render frame.
    pub frame: usize,
    pub bus_ch: usize,
    pub binaural: bool,
    pub order: i32,
    pub ambi: usize,
    pub ctx: Handle,
    pub hrtf: Handle,
    pub layout: IPLSpeakerLayout,
    pub sim: Handle,
    /// Per voice: direct + pathing only -- a reflections-capable source carries ~12 MB of IR and energy buffers, so
    /// reflections run on a MAX_REFL pool that follows its assigned voices.
    pub src: [Handle; MAX_SLOTS],
    pub refl_src: [Handle; MAX_REFL],
    pub room: Handle,
    pub refl: [Handle; MAX_REFL],
    pub room_refl: Handle,
    pub mixer: Handle,
    pub decode: Handle,
    pub fx: [VoiceFx; MAX_SLOTS],
    pub test_bin: Handle,
    pub test_pan: Handle,
    /// A second, parametric simulator with one listener-centred source: it only estimates how long the space
    /// rings, for the designed reverb. The main simulator cannot answer that as well -- the mode that would
    /// (hybrid) cuts the tail off the very IRs the convolution modes play.
    pub rt_sim: Handle,
    pub rt_room: Handle,
    /// RING_FRAMES rendered frames, interleaved; the render thread writes, the callback reads.
    pub ring: *mut f32,
}

impl SaFixed {
    const NULL_FX: VoiceFx = VoiceFx {
        direct: core::ptr::null_mut(),
        binaural: core::ptr::null_mut(),
        panning: core::ptr::null_mut(),
        path: core::ptr::null_mut(),
    };

    pub const fn new() -> Self {
        SaFixed {
            rate: 0,
            frame: 0,
            bus_ch: 0,
            binaural: false,
            order: 0,
            ambi: 0,
            ctx: core::ptr::null_mut(),
            hrtf: core::ptr::null_mut(),
            layout: ipl::zeroed(),
            sim: core::ptr::null_mut(),
            src: [core::ptr::null_mut(); MAX_SLOTS],
            refl_src: [core::ptr::null_mut(); MAX_REFL],
            room: core::ptr::null_mut(),
            refl: [core::ptr::null_mut(); MAX_REFL],
            room_refl: core::ptr::null_mut(),
            mixer: core::ptr::null_mut(),
            decode: core::ptr::null_mut(),
            fx: [Self::NULL_FX; MAX_SLOTS],
            test_bin: core::ptr::null_mut(),
            test_pan: core::ptr::null_mut(),
            rt_sim: core::ptr::null_mut(),
            rt_room: core::ptr::null_mut(),
            ring: core::ptr::null_mut(),
        }
    }
}

/// A frame of deinterleaved samples Steam Audio reads and writes: `ch` channels of `n`, made once and never
/// freed while the core lives. Every access goes through the one allocation's raw pointer, so the channel pointers
/// handed to Steam Audio stay valid alongside the slices the mixer takes.
pub(super) struct Buf {
    base: *mut f32,
    ptrs: *mut *mut f32,
    ch: usize,
    n: usize,
}

impl Buf {
    pub const EMPTY: Buf = Buf { base: core::ptr::null_mut(), ptrs: core::ptr::null_mut(), ch: 0, n: 0 };

    pub fn new(ch: usize, n: usize) -> Option<Buf> {
        let mut data: Vec<f32> = Vec::new();
        let mut ptrs: Vec<*mut f32> = Vec::new();
        if ch == 0 || n == 0 || data.try_reserve_exact(ch * n).is_err() || ptrs.try_reserve_exact(ch).is_err() {
            return None;
        }
        data.resize(ch * n, 0.0);
        let base = Box::into_raw(data.into_boxed_slice()).cast::<f32>();
        for c in 0..ch {
            // SAFETY: c * n is inside the ch * n allocation.
            ptrs.push(unsafe { base.add(c * n) });
        }
        Some(Buf { base, ptrs: Box::into_raw(ptrs.into_boxed_slice()).cast::<*mut f32>(), ch, n })
    }

    /// Gives the allocation back. Nothing may hold a view of it.
    #[cfg(test)]
    pub fn free(&mut self) {
        if !self.base.is_null() {
            // SAFETY: base and ptrs are the boxed slices new leaked, with their lengths.
            unsafe {
                drop(Box::from_raw(core::ptr::slice_from_raw_parts_mut(self.base, self.ch * self.n)));
                drop(Box::from_raw(core::ptr::slice_from_raw_parts_mut(self.ptrs, self.ch)));
            }
        }
        *self = Buf::EMPTY;
    }

    /// The first `ch` channels as Steam Audio's buffer.
    #[inline]
    pub fn view(&self, ch: usize) -> ipl::IPLAudioBuffer {
        ipl::IPLAudioBuffer {
            num_channels: if ch < self.ch { ch } else { self.ch } as i32,
            num_samples: self.n as i32,
            data: self.ptrs,
        }
    }

    #[inline]
    pub fn chan(&mut self, c: usize) -> &mut [f32] {
        assert!(c < self.ch);
        // SAFETY: channel c is n samples inside the allocation; &mut self keeps other slices of it away.
        unsafe { core::slice::from_raw_parts_mut(self.base.add(c * self.n), self.n) }
    }

    /// Sample `k` of channel `c`.
    #[inline]
    pub fn at(&self, c: usize, k: usize) -> f32 {
        assert!(c < self.ch && k < self.n);
        // SAFETY: inside the allocation.
        unsafe { *self.base.add(c * self.n + k) }
    }

    pub fn zero(&mut self) {
        if !self.base.is_null() {
            // SAFETY: the whole allocation.
            unsafe { core::ptr::write_bytes(self.base, 0, self.ch * self.n) };
        }
    }

    /// `self += src * g` over the channels both have.
    pub fn mix_from(&mut self, src: &Buf, g: f32) {
        let ch = if self.ch < src.ch { self.ch } else { src.ch };
        let n = if self.n < src.n { self.n } else { src.n };
        for c in 0..ch {
            // SAFETY: two distinct allocations (a Buf is never mixed into itself), each channel inside its own.
            let (d, s) = unsafe {
                (
                    core::slice::from_raw_parts_mut(self.base.add(c * self.n), n),
                    core::slice::from_raw_parts(src.base.add(c * src.n), n),
                )
            };
            for i in 0..n {
                d[i] += s[i] * g;
            }
        }
    }
}

/// A mono delay line, made once.
pub(super) struct Delay {
    base: *mut f32,
    len: usize,
    pos: usize,
    /// It holds signal: an idle line is cleared once, so an old send never plays into a new one.
    dirty: bool,
}

impl Delay {
    pub const NONE: Delay = Delay { base: core::ptr::null_mut(), len: 0, pos: 0, dirty: false };

    pub fn new(len: usize) -> Option<Delay> {
        if len == 0 {
            return Some(Delay::NONE);
        }
        let mut line: Vec<f32> = Vec::new();
        line.try_reserve_exact(len).ok()?;
        line.resize(len, 0.0);
        Some(Delay { base: Box::into_raw(line.into_boxed_slice()).cast::<f32>(), len, pos: 0, dirty: false })
    }

    #[cfg(test)]
    pub fn free(&mut self) {
        if !self.base.is_null() {
            // SAFETY: base is the boxed slice new leaked, with its length.
            unsafe { drop(Box::from_raw(core::ptr::slice_from_raw_parts_mut(self.base, self.len))) };
        }
        *self = Delay::NONE;
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    fn line(&mut self) -> &mut [f32] {
        if self.base.is_null() {
            return &mut [];
        }
        // SAFETY: the allocation new made, reached only through &mut self.
        unsafe { core::slice::from_raw_parts_mut(self.base, self.len) }
    }

    pub fn run(&mut self, buf: &mut [f32]) {
        let mut pos = self.pos;
        delay_line(self.line(), &mut pos, buf);
        self.pos = pos;
        self.dirty = true;
    }

    pub fn rest(&mut self) {
        if self.dirty {
            self.line().fill(0.0);
            self.dirty = false;
        }
    }
}

/// What a frame renders from: the shared tables as of the last time the render got the lock.
pub(super) struct RenderView {
    pub taken: bool,
    pub stale: bool,
    pub refl_mode: i32,
    pub room_valid: bool,
    pub cfg: CxaConfig,
    pub lp: [f32; 3],
    pub lat: [f32; 3],
    pub lup: [f32; 3],
    pub music: f32,
    pub underwater: f32,
    pub room_params: IPLReflectionEffectParams,
    pub snap: [Slot; MAX_SLOTS],
}

/// The render thread's own.
pub(super) struct RenderPriv {
    pub voices: [Voice; MAX_SLOTS],
    pub view: RenderView,
    pub input: Buf,
    pub dry: Buf,
    pub room_in: Buf,
    pub bus: Buf,
    pub tmp: Buf,
    pub amb: Buf,
    /// The room send's pre-delay (sound_reverb::PRE_DELAY).
    pub pre: Delay,
    /// Frames the room effect still has to ring after its last send.
    pub room_tail: i32,
    /// What publish could not hand over yet, the lock being taken.
    pub pend_ms_max: f32,
    pub pend_ms_sum: f32,
    pub pend_frames: i32,
    pub pend_late: i32,
    pub pend_held: i32,
    pub duck: f32,
    pub comp: f32,
    pub uw_smooth: f32,
    pub uw_lp1: [Biquad; 8],
    pub uw_lp2: [Biquad; 8],
    /// Samples into the speaker test, -1 = off.
    pub test_at: i32,
    pub test_seed: u32,
}

impl RenderPriv {
    pub const fn new() -> Self {
        RenderPriv {
            voices: [Voice::IDLE; MAX_SLOTS],
            view: RenderView {
                taken: false,
                stale: false,
                refl_mode: 0,
                room_valid: false,
                cfg: CFG_ZERO,
                lp: [0.0; 3],
                lat: [0.0; 3],
                lup: [0.0; 3],
                music: 0.0,
                underwater: 0.0,
                room_params: ipl::zeroed(),
                snap: [Slot::FREE; MAX_SLOTS],
            },
            input: Buf::EMPTY,
            dry: Buf::EMPTY,
            room_in: Buf::EMPTY,
            bus: Buf::EMPTY,
            tmp: Buf::EMPTY,
            amb: Buf::EMPTY,
            pre: Delay::NONE,
            room_tail: 0,
            pend_ms_max: 0.0,
            pend_ms_sum: 0.0,
            pend_frames: 0,
            pend_late: 0,
            pend_held: 0,
            duck: 1.0,
            comp: 1.0,
            uw_smooth: 0.0,
            uw_lp1: [Biquad::ZERO; 8],
            uw_lp2: [Biquad::ZERO; 8],
            test_at: -1,
            test_seed: 0x2545_f491,
        }
    }
}

/// The simulation thread's own.
pub(super) struct SimPriv {
    pub scene: Handle,
    pub mesh: Handle,
    pub probes: Handle,
    pub last_refl: f64,
    pub last_path: f64,
    pub last_rt: f64,
    pub snap: [Slot; MAX_SLOTS],
    pub outs: [IPLSimulationOutputs; MAX_SLOTS],
    pub quiesce_sec: f64,
    pub deviation: IPLDeviationModel,
}

impl SimPriv {
    pub const fn new() -> Self {
        SimPriv {
            scene: core::ptr::null_mut(),
            mesh: core::ptr::null_mut(),
            probes: core::ptr::null_mut(),
            last_refl: 0.0,
            last_path: 0.0,
            last_rt: 0.0,
            snap: [Slot::FREE; MAX_SLOTS],
            outs: [ipl::zeroed(); MAX_SLOTS],
            quiesce_sec: QUIESCE_SECONDS,
            deviation: ipl::zeroed(),
        }
    }
}

/// The main thread's own: the bus's OpenAL objects and the device-level choices.
pub(super) struct MainPriv {
    pub bus_buf: u32,
    pub fx_slot: u32,
    pub fx_effect: u32,
    pub bus_ctx: Handle,
    pub bus_dev: Handle,
    /// Latched until the bus is up: a refusal is said once, not retried every frame.
    pub bus_failed: bool,
    pub env_row: i32,
    /// The designed reverb as the effect slot last got it (None: the slot holds something else), what it is
    /// gliding to, and when it last moved.
    pub decay_sent: Option<Decay>,
    pub decay_now: Option<Decay>,
    pub decay_at: f64,
    /// AL_GAIN applied to the listener (saved so a recreated context inherits mute/master).
    pub dev_master: f32,
    pub dev_hrtf: i32,
    pub dev_limiter: i32,
    pub dev_mode: i32,
    pub describe: Text<512>,
}

impl MainPriv {
    pub const fn new() -> Self {
        MainPriv {
            bus_buf: 0,
            fx_slot: 0,
            fx_effect: 0,
            bus_ctx: core::ptr::null_mut(),
            bus_dev: core::ptr::null_mut(),
            bus_failed: false,
            env_row: -1,
            decay_sent: None,
            decay_now: None,
            decay_at: 0.0,
            dev_master: 1.0,
            dev_hrtf: al::ALC_DONT_CARE_SOFT,
            dev_limiter: al::ALC_TRUE,
            dev_mode: al::ALC_ANY_SOFT,
            describe: Text::new(),
        }
    }
}

/// A fixed line of text, cut at capacity.
#[derive(Copy, Clone)]
pub(super) struct Text<const N: usize> {
    pub buf: [u8; N],
    pub len: usize,
}

impl<const N: usize> Text<N> {
    pub const fn new() -> Self {
        Text { buf: [0; N], len: 0 }
    }

    pub fn set(&mut self, s: &[u8]) {
        self.len = 0;
        self.push(s);
    }

    pub fn push(&mut self, s: &[u8]) {
        let n = if s.len() < N - self.len { s.len() } else { N - self.len };
        self.buf[self.len..self.len + n].copy_from_slice(&s[..n]);
        self.len += n;
    }

    pub fn bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl<const N: usize> core::fmt::Write for Text<N> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.push(s.as_bytes());
        Ok(())
    }
}

pub(super) const CFG_ZERO: CxaConfig = CxaConfig {
    enabled: 0,
    binaural: 0,
    occlusion: 0,
    reflections: 0,
    pathing: 0,
    rays: 0,
    bounces: 0,
    order: 0,
    duration: 0.0,
    reverb_gain: 0.0,
    air_scale: 0.0,
    curve: 0,
    rolloff: 0.0,
    taper: 0.0,
    pitch_variance: 0,
    detune: 0.0,
    random_start: 0,
    drift_db: 0.0,
    normalize: 0.0,
    cat_gain_db: [0.0; 6],
    cat_target_db: [0.0; 6],
    dup_cap: 0,
    shelf_db: 0.0,
    duck_db: 0.0,
    fix_3d: 0,
    compressor: 0,
};

const STATS_ZERO: CxaStats = CxaStats {
    voices: 0,
    blobs: 0,
    slot_refused: 0,
    capture_refused: 0,
    bus_rate: 0,
    bus_channels: 0,
    scene_tris: 0,
    probes: 0,
    bake_state: 0,
    bus_open: 0,
    frames: 0,
    render_ms_avg: 0.0,
    render_ms_max: 0.0,
    sim_ms_avg: 0.0,
    refl_ms_avg: 0.0,
    capture_ms_max: 0.0,
    underruns: 0,
    late_frames: 0,
    held_frames: 0,
    ring_low: 0,
    ring_lead: 0,
};

/// The tables every thread shares, under the lock, which is only ever held for copies.
pub(super) struct Shared {
    pub blobs: [BlobRef; MAX_BLOBS],
    pub slots: [Slot; MAX_SLOTS],
    pub cfg: CxaConfig,
    pub lpos: [f32; 3],
    pub lat: [f32; 3],
    pub lup: [f32; 3],
    /// The player character's position (its feet); None while there is none.
    pub character: Option<[f32; 3]>,
    pub stats: CxaStats,
    pub rng_main: u32,
    /// The speaker test was asked for.
    pub test_req: bool,
    /// The area music's audible level, 0..1.
    pub music: f32,
    /// The reverb's wet scale while it rains.
    pub rain: f32,
    /// 0 dry .. 1 submerged camera low-pass muffle (all non-music audio).
    pub underwater: f32,
    /// Active + crossfading music AL sources, kept exempt from underwater dulling.
    pub music_src: [u32; 2],
    /// AL_FILTER_LOWPASS for the sources OpenAL still plays.
    pub uw_filter: u32,
    /// The context owning uw_filter and al_srcs.
    pub uw_ctx: Handle,
    pub al_srcs: [u32; MAX_AL_SRCS],
    pub bus_src: u32,
    /// Blobs no reference holds, waiting for the sim thread's drain.
    pub dead_blobs: *mut Blob,
    // the scene hand-off
    pub pend_verts: Vec<f32>,
    pub pend_tris: Vec<i32>,
    pub pend_set: bool,
    pub pend_bake: bool,
    pub pend_mat: usize,
    /// The installed scene's material.
    pub scene_mat: usize,
    /// Retained, waiting for the bake thread.
    pub bake_scene: Handle,
    pub bake_min: [f32; 3],
    pub bake_max: [f32; 3],
    /// Finished, waiting for the sim thread.
    pub bake_done: Handle,
    pub baking: bool,
    /// Which area the hand-offs belong to. Probes carry no area of their own, so a bake that ends after the player
    /// left would otherwise path the next area's sounds through the last one's walls. area_gen counts the scene
    /// sends that ask for a bake (the area edge's empty one and the area's first geometry); a bake keeps the count
    /// it was queued under, and its probes are dropped at publish and again at install once the count has moved on.
    pub area_gen: u32,
    pub bake_gen: u32,
    pub bake_done_gen: u32,
    /// The room's IR as the simulation last answered it.
    pub room_valid: bool,
    pub room_params: IPLReflectionEffectParams,
    /// How long the space around the listener rings (RT60 seconds; low, mid, high), for the designed reverb.
    pub room_rt60: Option<[f32; 3]>,
}

impl Shared {
    pub const fn new() -> Self {
        Shared {
            blobs: [BlobRef { buf: 0, b: core::ptr::null_mut() }; MAX_BLOBS],
            slots: [Slot::FREE; MAX_SLOTS],
            cfg: CFG_ZERO,
            lpos: [0.0; 3],
            lat: [0.0, 1.0, 0.0],
            lup: [0.0, 0.0, 1.0],
            character: None,
            stats: STATS_ZERO,
            rng_main: 0x0123_4567,
            test_req: false,
            music: 0.0,
            rain: 1.0,
            underwater: 0.0,
            music_src: [0; 2],
            uw_filter: 0,
            uw_ctx: core::ptr::null_mut(),
            al_srcs: [0; MAX_AL_SRCS],
            bus_src: 0,
            dead_blobs: core::ptr::null_mut(),
            pend_verts: Vec::new(),
            pend_tris: Vec::new(),
            pend_set: false,
            pend_bake: false,
            pend_mat: 0,
            scene_mat: 0,
            bake_scene: core::ptr::null_mut(),
            bake_min: [0.0; 3],
            bake_max: [0.0; 3],
            bake_done: core::ptr::null_mut(),
            baking: false,
            area_gen: 0,
            bake_gen: 0,
            bake_done_gen: 0,
            room_valid: false,
            room_params: ipl::zeroed(),
            room_rt60: None,
        }
    }

    pub fn slot_of(&self, src: u32) -> Option<usize> {
        if src == 0 {
            return None;
        }
        self.slots.iter().position(|s| s.src == src)
    }

    /// Takes a reference.
    pub fn blob_ref(&mut self, b: *mut Blob) {
        if !b.is_null() {
            // SAFETY: a non-null blob in the tables is alive, and its count is the lock's.
            unsafe { (*b).refs += 1 };
        }
    }

    /// Drops a reference. The last one only queues the free: callers hold the lock, and one of them is the render.
    pub fn blob_unref(&mut self, b: *mut Blob) {
        if b.is_null() {
            return;
        }
        // SAFETY: as in blob_ref; a blob reaches the dead list once, when its count reaches zero.
        unsafe {
            (*b).refs -= 1;
            if (*b).refs == 0 {
                (*b).next_dead = self.dead_blobs;
                self.dead_blobs = b;
            }
        }
    }

    pub fn uw_track_src(&mut self, src: u32) {
        if src == 0 || src == self.bus_src {
            return;
        }
        let mut empty = None;
        for (i, s) in self.al_srcs.iter().enumerate() {
            if *s == src {
                return;
            }
            if empty.is_none() && *s == 0 {
                empty = Some(i);
            }
        }
        if let Some(i) = empty {
            self.al_srcs[i] = src;
        }
    }

    pub fn uw_untrack_src(&mut self, src: u32) {
        if src == 0 {
            return;
        }
        if let Some(s) = self.al_srcs.iter_mut().find(|s| **s == src) {
            *s = 0;
        }
    }

    /// Binds the underwater tracker to `ctx`. Sources tracked before the first bind stay; a switch of context
    /// clears the handles the old one owned.
    pub fn uw_sync_ctx(&mut self, ctx: Handle) {
        if !self.uw_ctx.is_null() && ctx != self.uw_ctx {
            self.uw_filter = 0;
            self.al_srcs = [0; MAX_AL_SRCS];
        }
        self.uw_ctx = ctx;
    }
}

/// The lock, held: the shared tables.
pub(super) struct Locked<'a> {
    shared: &'a mut Shared,
    _guard: OsLockGuard<'a>,
}

impl Deref for Locked<'_> {
    type Target = Shared;
    fn deref(&self) -> &Shared {
        self.shared
    }
}

impl DerefMut for Locked<'_> {
    fn deref_mut(&mut self) -> &mut Shared {
        self.shared
    }
}

/// What the render thread was granted, as a code (the render writes it, the main thread reads it).
pub(super) const PRIO_NOT_STARTED: u8 = 0;
pub(super) const PRIO_DEFAULT: u8 = 1;
pub(super) const PRIO_GIVEN_BACK: u8 = 2;
pub(super) const PRIO_TIER0: u8 = 3;

/// The sound core's one owner.
pub(super) struct SoundCoreState {
    lk: OsLock,
    shared: UnsafeCell<Shared>,
    render: UnsafeCell<RenderPriv>,
    sim: UnsafeCell<SimPriv>,
    main: UnsafeCell<MainPriv>,
    sa: UnsafeCell<SaFixed>,
    ipl: UnsafeCell<IplFns>,
    al: UnsafeCell<AlFns>,
    /// The hooked exports' originals, by SH_* index.
    pub orig: [AtomicPtr<c_void>; al::SH_COUNT],
    pub err: SpinMutex<Text<256>>,
    pub wake: Wake,
    /// The exit latch: set once at the engine's sound teardown and never cleared. Every entry point becomes a no-op
    /// and CX's own threads leave their loops, so nothing is inside Steam Audio or OpenAL when the process
    /// finalizes.
    pub stop: AtomicBool,
    /// How many of CX's own threads (render, sim, bake) are inside the core right now, for the shutdown wait.
    pub inside: AtomicI32,
    /// The render thread is running, so its wake-up is initialised and worth posting.
    pub render_live: AtomicBool,
    /// The reflection handoff. An IR the render convolves is the simulator's own memory, so the render must be out
    /// of it while the scene is swapped: freeze (written under the lock) stands its reflections down from the next
    /// frame, hold says the render's view may name an IR, across frames. The render lowers hold without the lock,
    /// so a swap never waits on the lock the render could not get.
    pub refl_freeze: AtomicBool,
    pub refl_hold: AtomicBool,
    /// Steam Audio is up (SaFixed is written).
    pub ready: AtomicBool,
    /// Mirrors of cfg.enabled and stats.bus_open for the shims, which test them before taking the lock.
    pub enabled: AtomicBool,
    pub bus_open: AtomicBool,
    pub bus_gen: AtomicU32,
    /// Samples written / read, ever: one writer, one reader.
    pub ring_w: AtomicI64,
    pub ring_r: AtomicI64,
    /// Frames the render keeps ready (the main thread refits it on a device reset).
    pub lead: AtomicI32,
    /// About the fewest samples a callback left since the last read; i32::MAX = no callback.
    pub ring_low: AtomicI32,
    /// The ring has been full once: an empty one after that is an underrun.
    pub primed: AtomicBool,
    pub underruns: AtomicI32,
    /// AL_SOURCE_RESAMPLER_SOFT for the sources OpenAL still plays; -1 = its default.
    pub resampler: AtomicI32,
    /// Which voice each reflection pool entry's effect last ran for, -1 = none.
    pub refl_owner: [AtomicI32; MAX_REFL],
    pub render_prio: AtomicU8,
    /// The 3D voice the engine is about to start, per thread: it starts one on the main thread while
    /// AsyncSoundStream starts its streams, and only the former may take the pending meta.
    pend_tid: [AtomicU64; PENDING_THREADS],
    pend_meta: [UnsafeCell<CxaMeta>; PENDING_THREADS],
}

// SAFETY: every cell is reached under the discipline its accessor documents (the lock, one owning thread, or
// written before the threads that read it exist); the raw pointers inside are tokens of thread-safe libraries or
// allocations this state owns.
unsafe impl Sync for SoundCoreState {}

const META_ZERO: CxaMeta =
    CxaMeta { x: 0.0, y: 0.0, z: 0.0, near: 0.0, far: 0.0, variance: 0.0, group: 0, offset: 0, is_2d: 0 };

impl SoundCoreState {
    pub const fn new() -> Self {
        SoundCoreState {
            lk: OsLock::new(),
            shared: UnsafeCell::new(Shared::new()),
            render: UnsafeCell::new(RenderPriv::new()),
            sim: UnsafeCell::new(SimPriv::new()),
            main: UnsafeCell::new(MainPriv::new()),
            sa: UnsafeCell::new(SaFixed::new()),
            ipl: UnsafeCell::new(IplFns::NONE),
            al: UnsafeCell::new(AlFns::NONE),
            orig: [const { AtomicPtr::new(core::ptr::null_mut()) }; al::SH_COUNT],
            err: SpinMutex::new(Text::new()),
            wake: Wake::new(),
            stop: AtomicBool::new(false),
            inside: AtomicI32::new(0),
            render_live: AtomicBool::new(false),
            refl_freeze: AtomicBool::new(false),
            refl_hold: AtomicBool::new(false),
            ready: AtomicBool::new(false),
            enabled: AtomicBool::new(false),
            bus_open: AtomicBool::new(false),
            bus_gen: AtomicU32::new(0),
            ring_w: AtomicI64::new(0),
            ring_r: AtomicI64::new(0),
            lead: AtomicI32::new(0),
            ring_low: AtomicI32::new(0),
            primed: AtomicBool::new(false),
            underruns: AtomicI32::new(0),
            resampler: AtomicI32::new(-1),
            refl_owner: [const { AtomicI32::new(-1) }; MAX_REFL],
            render_prio: AtomicU8::new(PRIO_NOT_STARTED),
            pend_tid: [const { AtomicU64::new(0) }; PENDING_THREADS],
            pend_meta: [const { UnsafeCell::new(META_ZERO) }; PENDING_THREADS],
        }
    }

    pub fn lock(&self) -> Locked<'_> {
        let guard = self.lk.lock();
        // SAFETY: the lock is held for as long as the reference lives.
        Locked { shared: unsafe { &mut *self.shared.get() }, _guard: guard }
    }

    /// `None` when another thread holds the lock.
    pub fn try_lock(&self) -> Option<Locked<'_>> {
        let guard = self.lk.try_lock()?;
        // SAFETY: as in lock.
        Some(Locked { shared: unsafe { &mut *self.shared.get() }, _guard: guard })
    }

    /// # Safety
    /// The render thread (or, before it starts and in tests, the one thread standing in for it), with no other
    /// reference from this accessor alive.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn render(&self) -> &mut RenderPriv {
        unsafe { &mut *self.render.get() }
    }

    /// # Safety
    /// The simulation thread, with no other reference from this accessor alive.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn sim(&self) -> &mut SimPriv {
        unsafe { &mut *self.sim.get() }
    }

    /// # Safety
    /// The main thread (the one that drives OpenAL's context), with no other reference from this accessor alive.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn main(&self) -> &mut MainPriv {
        unsafe { &mut *self.main.get() }
    }

    /// What the first bus fixed. Meaningful once `ready` is up.
    pub fn sa(&self) -> &SaFixed {
        // SAFETY: written only through sa_mut, before any reader exists.
        unsafe { &*self.sa.get() }
    }

    /// # Safety
    /// Before `ready` goes up (or in tests, with no thread of the core running).
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn sa_mut(&self) -> &mut SaFixed {
        unsafe { &mut *self.sa.get() }
    }

    pub fn ipl(&self) -> &IplFns {
        // SAFETY: written only through ipl_mut, before any reader exists.
        unsafe { &*self.ipl.get() }
    }

    /// # Safety
    /// At bind, before the hooks are armed and any thread of the core starts (or in tests, likewise).
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn ipl_mut(&self) -> &mut IplFns {
        unsafe { &mut *self.ipl.get() }
    }

    pub fn al(&self) -> &AlFns {
        // SAFETY: as in ipl.
        unsafe { &*self.al.get() }
    }

    /// # Safety
    /// As in ipl_mut.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn al_mut(&self) -> &mut AlFns {
        unsafe { &mut *self.al.get() }
    }

    #[inline]
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    pub fn set_err(&self, msg: &[u8]) {
        self.err.lock().set(msg);
    }

    fn pending_index(&self, tid: u64) -> Option<usize> {
        self.pend_tid.iter().position(|t| t.load(Ordering::Acquire) == tid)
    }

    /// Marks the calling thread as about to start the 3D voice `meta` describes.
    pub fn pending_begin(&self, meta: &CxaMeta) {
        let tid = clock::current_tid();
        let at = self.pending_index(tid).or_else(|| {
            self.pend_tid
                .iter()
                .position(|t| t.compare_exchange(0, tid, Ordering::AcqRel, Ordering::Acquire).is_ok())
        });
        if let Some(i) = at {
            // SAFETY: entry i is this thread's while its id is stored there, and only its owner reads or writes it.
            unsafe { *self.pend_meta[i].get() = *meta };
        }
    }

    pub fn pending_end(&self) {
        if let Some(i) = self.pending_index(clock::current_tid()) {
            self.pend_tid[i].store(0, Ordering::Release);
        }
    }

    /// The calling thread's pending 3D start, if it has one.
    pub fn pending(&self) -> Option<CxaMeta> {
        // SAFETY: as in pending_begin.
        self.pending_index(clock::current_tid()).map(|i| unsafe { *self.pend_meta[i].get() })
    }

    /// The original of hooked export `which`, as `F` (one of al's signature aliases).
    ///
    /// # Safety
    /// `F` is that export's signature.
    pub unsafe fn original<F: Copy>(&self, which: usize) -> Option<F> {
        debug_assert!(core::mem::size_of::<F>() == core::mem::size_of::<*mut c_void>());
        let p = self.orig[which].load(Ordering::Acquire);
        // SAFETY: the caller's contract; a function pointer is pointer-sized.
        if p.is_null() { None } else { Some(unsafe { core::mem::transmute_copy::<*mut c_void, F>(&p) }) }
    }

    /// Everything back to a fresh boot, freeing what the core allocated. No thread of the core may be running.
    #[cfg(test)]
    pub fn reset_for_test(&self) {
        {
            let mut g = self.lock();
            for i in 0..MAX_SLOTS {
                let b = g.slots[i].blob;
                g.blob_unref(b);
            }
            for i in 0..MAX_BLOBS {
                let b = g.blobs[i].b;
                g.blob_unref(b);
            }
            // SAFETY: the tests' contract: no render thread.
            let r = unsafe { self.render() };
            for v in r.voices.iter() {
                g.blob_unref(v.blob);
            }
            for b in [&mut r.input, &mut r.dry, &mut r.room_in, &mut r.bus, &mut r.tmp, &mut r.amb] {
                b.free();
            }
            r.pre.free();
            *r = RenderPriv::new();
        }
        super::sim::blob_drain(self);
        // SAFETY: the tests' contract: no thread of the core is running.
        unsafe {
            let sa = self.sa_mut();
            if !sa.ring.is_null() {
                let len = sa.frame * cx_core::services::sound_mix::RING_FRAMES as usize * sa.bus_ch;
                drop(Box::from_raw(core::ptr::slice_from_raw_parts_mut(sa.ring, len)));
            }
            *sa = SaFixed::new();
            *self.sim() = SimPriv::new();
            *self.main() = MainPriv::new();
            *self.ipl_mut() = IplFns::NONE;
            *self.al_mut() = AlFns::NONE;
        }
        *self.lock() = Shared::new();
        for o in &self.orig {
            o.store(core::ptr::null_mut(), Ordering::Release);
        }
        *self.err.lock() = Text::new();
        self.stop.store(false, Ordering::Release);
        self.inside.store(0, Ordering::Release);
        self.render_live.store(false, Ordering::Release);
        self.refl_freeze.store(false, Ordering::Release);
        self.refl_hold.store(false, Ordering::Release);
        self.ready.store(false, Ordering::Release);
        self.enabled.store(false, Ordering::Release);
        self.bus_open.store(false, Ordering::Release);
        self.bus_gen.store(0, Ordering::Release);
        self.ring_w.store(0, Ordering::Release);
        self.ring_r.store(0, Ordering::Release);
        self.lead.store(0, Ordering::Release);
        self.ring_low.store(0, Ordering::Release);
        self.primed.store(false, Ordering::Release);
        self.underruns.store(0, Ordering::Release);
        self.resampler.store(-1, Ordering::Release);
        for o in &self.refl_owner {
            o.store(-1, Ordering::Release);
        }
        self.render_prio.store(PRIO_NOT_STARTED, Ordering::Release);
        for t in &self.pend_tid {
            t.store(0, Ordering::Release);
        }
    }
}

pub(super) static CORE: SoundCoreState = SoundCoreState::new();
