//! The shims hooked over the pinned OpenAL's exports. They run on whoever called AL: the main thread and
//! AsyncSoundStream.

use alloc::boxed::Box;
use core::ffi::c_void;
use core::sync::atomic::Ordering;

use cx_core::services::sound_mix::{
    MAX_BLOBS, MAX_SLOTS, PcmFormat, cat_of, decode_pcm, pitch_exempt, urand, variance_pitch, xs32,
};

use super::al::{self, Handle};
use super::device::bus_open;
use super::state::{Blob, BlobRef, CORE, Slot};
use super::{call, now};

/// The engine's buffer as a mono float blob, or null when the format is not PCM the core mixes.
///
/// # Safety
/// `data` is readable for `size` bytes when both are non-null/positive.
unsafe fn blob_make(fmt: i32, data: *const c_void, size: i32, rate: i32) -> *mut Blob {
    let fmt = match fmt {
        al::AL_FORMAT_MONO8 => PcmFormat::Mono8,
        al::AL_FORMAT_MONO16 => PcmFormat::Mono16,
        al::AL_FORMAT_STEREO8 => PcmFormat::Stereo8,
        al::AL_FORMAT_STEREO16 => PcmFormat::Stereo16,
        _ => return core::ptr::null_mut(),
    };
    if data.is_null() || size <= 0 {
        return core::ptr::null_mut();
    }
    // SAFETY: the caller's contract.
    let bytes = unsafe { core::slice::from_raw_parts(data.cast::<u8>(), size as usize) };
    match decode_pcm(fmt, bytes, rate) {
        Some(pcm) => Box::into_raw(Box::new(Blob { refs: 1, pcm, next_dead: core::ptr::null_mut() })),
        None => core::ptr::null_mut(),
    }
}

pub(super) unsafe extern "C" fn sh_buffer_data(buf: u32, fmt: i32, data: *const c_void, size: i32, freq: i32) {
    let core = &CORE;
    if core.pending().is_some() && core.ready.load(Ordering::Acquire) && core.enabled.load(Ordering::Acquire) {
        let t0 = now();
        // SAFETY: the engine's alBufferData arguments.
        let b = unsafe { blob_make(fmt, data, size, freq) };
        let ms = ((now() - t0) * 1000.0) as f32;
        let mut g = core.lock();
        if ms > g.stats.capture_ms_max {
            g.stats.capture_ms_max = ms;
        }
        let mut free = None;
        for i in 0..MAX_BLOBS {
            if g.blobs[i].buf == buf {
                let old = g.blobs[i].b;
                g.blob_unref(old);
                g.blobs[i] = BlobRef { buf: 0, b: core::ptr::null_mut() };
            }
            if g.blobs[i].buf == 0 && free.is_none() {
                free = Some(i);
            }
        }
        match free {
            Some(i) if !b.is_null() => {
                g.blobs[i] = BlobRef { buf, b };
                g.stats.blobs += 1;
            }
            _ => {
                g.blob_unref(b);
                g.stats.capture_refused += 1;
            }
        }
    }
    // SAFETY: the export's own signature and the caller's arguments.
    unsafe {
        if let Some(f) = core.original::<al::BufferDataFn>(al::SH_BUFFER_DATA) {
            f(buf, fmt, data, size, freq);
        }
    }
}

pub(super) unsafe extern "C" fn sh_delete_buffers(n: i32, bufs: *const u32) {
    let core = &CORE;
    if n > 0 && !bufs.is_null() {
        // SAFETY: alDeleteBuffers takes n names.
        let names = unsafe { core::slice::from_raw_parts(bufs, n as usize) };
        let mut g = core.lock();
        for &name in names {
            for i in 0..MAX_BLOBS {
                if name != 0 && g.blobs[i].buf == name {
                    let old = g.blobs[i].b;
                    g.blob_unref(old);
                    g.blobs[i] = BlobRef { buf: 0, b: core::ptr::null_mut() };
                    g.stats.blobs -= 1;
                }
            }
        }
    }
    // SAFETY: as in sh_buffer_data.
    unsafe {
        if let Some(f) = core.original::<al::DeleteNamesFn>(al::SH_DELETE_BUFFERS) {
            f(n, bufs);
        }
    }
}

pub(super) unsafe extern "C" fn sh_sourcef(src: u32, param: i32, mut value: f32) {
    let core = &CORE;
    if param == al::AL_GAIN {
        let mut g = core.lock();
        match g.slot_of(src) {
            Some(i) => {
                g.slots[i].gain = value;
                value = 0.0;
            }
            None => g.uw_track_src(src),
        }
    }
    // SAFETY: as in sh_buffer_data.
    unsafe {
        if let Some(f) = core.original::<al::SourcefFn>(al::SH_SOURCEF) {
            f(src, param, value);
        }
    }
}

/// A start: a mapped voice restarts (or resumes); the engine's 3D start becomes a voice here and its AL source goes
/// silent; anything else passes, with the chosen resampler.
pub(super) unsafe extern "C" fn sh_source_play(src: u32) {
    let core = &CORE;
    let al = core.al();
    // SAFETY: the exports' own signatures.
    let (play, sourcef) = unsafe {
        (core.original::<al::SourceFn>(al::SH_SOURCE_PLAY), core.original::<al::SourcefFn>(al::SH_SOURCEF))
    };
    let play = |src: u32| {
        if let Some(f) = play {
            // SAFETY: the original alSourcePlay.
            unsafe { f(src) };
        }
    };
    let mapped = {
        let mut g = core.lock();
        g.slot_of(src).map(|i| {
            let sl = &mut g.slots[i];
            let resume = sl.paused && !sl.stopped;
            sl.paused = false;
            if !resume {
                sl.start = sl.start.wrapping_add(1);
                sl.stopped = false;
                sl.offset = 0;
            }
            (i, resume)
        })
    };
    if let Some((i, resume)) = mapped {
        if !resume {
            // a restart (CExoSoundSourceInternal::Play's replay) re-sets AL_LOOPING just before it
            let mut looping = 0;
            call!(al, get_sourcei(src, al::AL_LOOPING, &mut looping));
            let mut g = core.lock();
            if g.slots[i].src == src {
                g.slots[i].looping = looping != 0;
            }
        }
        play(src);
        return;
    }
    if let Some(meta) = core.pending()
        && core.ready.load(Ordering::Acquire)
        && core.enabled.load(Ordering::Acquire)
        && core.bus_open.load(Ordering::Acquire)
    {
        let (mut buf, mut looping, mut gain) = (0i32, 0i32, 1.0f32);
        call!(al, get_sourcei(src, al::AL_BUFFER, &mut buf));
        call!(al, get_sourcei(src, al::AL_LOOPING, &mut looping));
        call!(al, get_sourcef(src, al::AL_GAIN, &mut gain));
        let mut pitch = 1.0f32;
        let mut offset = meta.offset;
        let mut g = core.lock();
        let b = if buf != 0 {
            g.blobs.iter().find(|r| r.buf == buf as u32).map_or(core::ptr::null_mut(), |r| r.b)
        } else {
            core::ptr::null_mut()
        };
        let free = if b.is_null() { None } else { (0..MAX_SLOTS).find(|&k| g.slots[k].src == 0 && !g.slots[k].busy) };
        if let Some(fs) = free {
            let cfg = g.cfg;
            let mut sl = Slot::FREE;
            sl.src = src;
            sl.start = g.slots[fs].start.wrapping_add(1);
            sl.blob = b;
            g.blob_ref(b);
            sl.looping = looping != 0;
            sl.group = meta.group;
            sl.cat = cat_of(meta.group);
            sl.is_2d = meta.is_2d != 0;
            sl.gain = gain;
            sl.near_d = meta.near;
            sl.far_d = meta.far;
            sl.pos = [meta.x, meta.y, meta.z];
            sl.drift_seed = xs32(&mut g.rng_main);
            // SAFETY: the blob is alive under the reference just taken.
            let frames = unsafe { (*b).pcm.samples.len() as u32 };
            if sl.looping {
                if cfg.detune > 0.0 {
                    pitch = 1.0 + (urand(&mut g.rng_main) * 2.0 - 1.0) * cfg.detune;
                }
                if cfg.random_start != 0 && offset == 0 && frames > 0 {
                    offset = (xs32(&mut g.rng_main) % frames) as i32;
                }
            } else if cfg.pitch_variance != 0 && !pitch_exempt(sl.group) {
                pitch = variance_pitch(meta.variance, &mut g.rng_main);
            }
            sl.pitch = pitch;
            sl.offset = offset;
            g.slots[fs] = sl;
            drop(g);
            if let Some(f) = sourcef {
                // SAFETY: the original alSourcef.
                unsafe {
                    f(src, al::AL_GAIN, 0.0);
                    if pitch != 1.0 {
                        f(src, al::AL_PITCH, pitch);
                    }
                }
            }
            if offset != meta.offset {
                call!(al, sourcei(src, al::AL_SAMPLE_OFFSET, offset));
            }
            play(src);
            return;
        }
        if b.is_null() {
            g.stats.capture_refused += 1;
        } else {
            g.stats.slot_refused += 1;
        }
    }
    let resampler = core.resampler.load(Ordering::Acquire);
    if resampler >= 0 {
        call!(al, sourcei(src, al::AL_SOURCE_RESAMPLER_SOFT, resampler));
    }
    let (uw, m0, m1, flt, bus) = {
        let mut g = core.lock();
        g.uw_track_src(src);
        (g.underwater, g.music_src[0], g.music_src[1], g.uw_filter, g.bus_src)
    };
    if src != bus {
        let want = if uw > 0.005 && flt != 0 && src != m0 && src != m1 { flt as i32 } else { al::AL_FILTER_NULL };
        call!(al, sourcei(src, al::AL_DIRECT_FILTER, want));
    }
    play(src);
}

pub(super) unsafe extern "C" fn sh_source_stop(src: u32) {
    let core = &CORE;
    {
        let mut g = core.lock();
        if let Some(i) = g.slot_of(src) {
            g.slots[i].stopped = true;
        }
    }
    // SAFETY: as in sh_buffer_data.
    unsafe {
        if let Some(f) = core.original::<al::SourceFn>(al::SH_SOURCE_STOP) {
            f(src);
        }
    }
}

pub(super) unsafe extern "C" fn sh_source_pause(src: u32) {
    let core = &CORE;
    {
        let mut g = core.lock();
        if let Some(i) = g.slot_of(src) {
            g.slots[i].paused = true;
        }
    }
    // SAFETY: as in sh_buffer_data.
    unsafe {
        if let Some(f) = core.original::<al::SourceFn>(al::SH_SOURCE_PAUSE) {
            f(src);
        }
    }
}

pub(super) unsafe extern "C" fn sh_delete_sources(n: i32, srcs: *const u32) {
    let core = &CORE;
    if n > 0 && !srcs.is_null() {
        // SAFETY: alDeleteSources takes n names.
        let names = unsafe { core::slice::from_raw_parts(srcs, n as usize) };
        let mut g = core.lock();
        for &name in names {
            g.uw_untrack_src(name);
            if let Some(i) = g.slot_of(name) {
                let b = g.slots[i].blob;
                g.blob_unref(b);
                g.slots[i].blob = core::ptr::null_mut();
                g.slots[i].src = 0;
                g.slots[i].stopped = true;
            }
        }
    }
    // SAFETY: as in sh_buffer_data.
    unsafe {
        if let Some(f) = core.original::<al::DeleteNamesFn>(al::SH_DELETE_SOURCES) {
            f(n, srcs);
        }
    }
}

pub(super) unsafe extern "C" fn sh_listenerfv(param: i32, v: *const f32) {
    let core = &CORE;
    if !v.is_null() && (param == al::AL_POSITION || param == al::AL_ORIENTATION) {
        // SAFETY: AL_POSITION carries 3 floats, AL_ORIENTATION 6 (at, up).
        let f = |i: usize| unsafe { *v.add(i) };
        let mut g = core.lock();
        if param == al::AL_POSITION {
            g.lpos = [f(0), f(1), f(2)];
        } else {
            g.lat = [f(0), f(1), f(2)];
            g.lup = [f(3), f(4), f(5)];
        }
    }
    // SAFETY: as in sh_buffer_data.
    unsafe {
        if let Some(f) = core.original::<al::ListenerfvFn>(al::SH_LISTENERFV) {
            f(param, v);
        }
    }
}

/// The engine's NULL attribute list, replaced by CX's: HRTF and the output limiter are device-level choices the
/// engine never makes, and a context made with them needs no reset afterwards.
pub(super) unsafe extern "C" fn sh_create_context(dev: Handle, attrs: *const i32) -> Handle {
    let core = &CORE;
    // SAFETY: the export's own signature.
    let Some(f) = (unsafe { core.original::<al::CreateContextFn>(al::SH_CREATE_CONTEXT) }) else {
        return core::ptr::null_mut();
    };
    if !attrs.is_null() {
        // SAFETY: the caller's arguments.
        return unsafe { f(dev, attrs) };
    }
    // SAFETY: the engine makes its context on the main thread, and no other reference is alive across this read.
    let m = unsafe { core.main() };
    let a = [
        al::ALC_HRTF_SOFT,
        m.dev_hrtf,
        al::ALC_OUTPUT_LIMITER_SOFT,
        m.dev_limiter,
        al::ALC_OUTPUT_MODE_SOFT,
        m.dev_mode,
        0,
    ];
    // SAFETY: a zero-terminated attribute list.
    unsafe { f(dev, a.as_ptr()) }
}

pub(super) unsafe extern "C" fn sh_make_context_current(ctx: Handle) -> u8 {
    let core = &CORE;
    // SAFETY: the export's own signature.
    let Some(f) = (unsafe { core.original::<al::MakeContextCurrentFn>(al::SH_MAKE_CONTEXT_CURRENT) }) else {
        return 0;
    };
    // SAFETY: the caller's argument.
    let r = unsafe { f(ctx) };
    if r != 0 && !ctx.is_null() && core.enabled.load(Ordering::Acquire) {
        // SAFETY: the engine switches contexts on the main thread only.
        bus_open(core, unsafe { core.main() }, ctx);
    }
    r
}
