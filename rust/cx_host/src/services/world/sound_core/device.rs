//! The main thread's side of OpenAL: Steam Audio's one-time setup, the bus source the render feeds, the area preset
//! reverb, and the underwater filter on the sources OpenAL still plays.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ffi::{CStr, c_char, c_void};
use core::fmt::Write;
use core::sync::atomic::Ordering;

use cx_core::math::{ceil_f32, pow_f32};
use cx_core::services::sound_mix::{MAX_DURATION, MAX_ORDER, MAX_REFL, MAX_SLOTS, MIX_PASS, RING_FRAMES, clampf, ring_lead};
use cx_core::services::sound_presets::{EaxReverb, preset};
use cx_core::services::sound_reverb::{PRE_DELAY, REVERB_DESIGNED, decay_of, designed, follow, moved};

use super::al::{self, Handle};
use super::ipl;
use super::render::{bus_callback, render_main};
use super::state::{Buf, Delay, MAX_AL_SRCS, MainPriv, SoundCoreState, VoiceFx};
use super::{call, call_or, now};
use crate::platform::thread;

unsafe extern "C" fn sa_log(level: i32, message: *const c_char) {
    if level == ipl::LOGLEVEL_ERROR && !message.is_null() {
        // SAFETY: Steam Audio hands a NUL-terminated message.
        super::state::CORE.set_err(unsafe { CStr::from_ptr(message) }.to_bytes());
    }
}

/// Everything the render and the simulation will ever use, made once. False (with the error set) if Steam Audio
/// refuses.
///
/// # Safety
/// Main thread, before `ready`: no thread of the core runs yet.
pub(super) unsafe fn sa_init(core: &SoundCoreState, rate: i32, bus_ch: usize, binaural: bool) -> bool {
    let ipl = core.ipl();
    let order = clamp_order(core.lock().cfg.order);
    // SAFETY: the caller's contract.
    let (s, r) = unsafe { (core.sa_mut(), core.render()) };
    s.rate = rate;
    s.frame = if rate > 60000 { 1024 } else { 512 };
    s.bus_ch = bus_ch;
    s.binaural = binaural;
    s.order = order;
    s.ambi = ((order + 1) * (order + 1)) as usize;
    let ok = ipl::STATUS_SUCCESS;
    let mut cs: ipl::IPLContextSettings = ipl::zeroed();
    cs.version = ipl::STEAMAUDIO_VERSION;
    cs.log_callback = Some(sa_log);
    cs.simd_level = ipl::SIMDLEVEL_AVX2;
    if call_or!(1, ipl, context_create(&mut cs, &mut s.ctx)) != ok {
        core.set_err(b"iplContextCreate failed (phonon version mismatch?)");
        return false;
    }
    let mut audio = ipl::IPLAudioSettings { sampling_rate: rate, frame_size: s.frame as i32 };
    let mut hs: ipl::IPLHRTFSettings = ipl::zeroed();
    hs.kind = ipl::HRTFTYPE_DEFAULT;
    hs.volume = 1.0;
    hs.norm_type = ipl::HRTFNORMTYPE_NONE;
    if call_or!(1, ipl, hrtf_create(s.ctx, &mut audio, &mut hs, &mut s.hrtf)) != ok {
        core.set_err(b"iplHRTFCreate failed");
        return false;
    }
    s.layout = ipl::zeroed();
    s.layout.kind = match bus_ch {
        8 => ipl::SPEAKERLAYOUT_SURROUND_7_1,
        6 => ipl::SPEAKERLAYOUT_SURROUND_5_1,
        4 => ipl::SPEAKERLAYOUT_QUADRAPHONIC,
        _ => ipl::SPEAKERLAYOUT_STEREO,
    };
    let ir_size = ceil_f32(MAX_DURATION * rate as f32) as i32;
    for i in 0..MAX_SLOTS {
        let mut ds = ipl::IPLDirectEffectSettings { num_channels: 1 };
        let mut bs = ipl::IPLBinauralEffectSettings { hrtf: s.hrtf };
        let mut ps = ipl::IPLPanningEffectSettings { speaker_layout: s.layout };
        let mut pe: ipl::IPLPathEffectSettings = ipl::zeroed();
        pe.max_order = s.order;
        pe.spatialize = ipl::TRUE;
        pe.speaker_layout = s.layout;
        pe.hrtf = s.hrtf;
        let mut fx = VoiceFx {
            direct: core::ptr::null_mut(),
            binaural: core::ptr::null_mut(),
            panning: core::ptr::null_mut(),
            path: core::ptr::null_mut(),
        };
        if call_or!(1, ipl, direct_create(s.ctx, &mut audio, &mut ds, &mut fx.direct)) != ok
            || call_or!(1, ipl, binaural_create(s.ctx, &mut audio, &mut bs, &mut fx.binaural)) != ok
            || call_or!(1, ipl, panning_create(s.ctx, &mut audio, &mut ps, &mut fx.panning)) != ok
            || call_or!(1, ipl, path_create(s.ctx, &mut audio, &mut pe, &mut fx.path)) != ok
        {
            core.set_err(b"a per-voice Steam Audio effect failed to create");
            return false;
        }
        s.fx[i] = fx;
    }
    let mut rs = ipl::IPLReflectionEffectSettings {
        kind: ipl::REFLECTION_CONVOLUTION,
        ir_size,
        num_channels: s.ambi as i32,
    };
    for i in 0..MAX_REFL {
        if call_or!(1, ipl, reflection_create(s.ctx, &mut audio, &mut rs, &mut s.refl[i])) != ok {
            core.set_err(b"iplReflectionEffectCreate failed");
            return false;
        }
    }
    if call_or!(1, ipl, reflection_create(s.ctx, &mut audio, &mut rs, &mut s.room_refl)) != ok
        || call_or!(1, ipl, mixer_create(s.ctx, &mut audio, &mut rs, &mut s.mixer)) != ok
    {
        core.set_err(b"the reflection mixer failed to create");
        return false;
    }
    let mut dcs: ipl::IPLAmbisonicsDecodeEffectSettings = ipl::zeroed();
    dcs.speaker_layout = s.layout;
    dcs.hrtf = s.hrtf;
    dcs.max_order = s.order;
    if call_or!(1, ipl, decode_create(s.ctx, &mut audio, &mut dcs, &mut s.decode)) != ok {
        core.set_err(b"iplAmbisonicsDecodeEffectCreate failed");
        return false;
    }
    let bufs = (
        Buf::new(1, s.frame),
        Buf::new(1, s.frame),
        Buf::new(1, s.frame),
        Buf::new(bus_ch, s.frame),
        Buf::new(bus_ch, s.frame),
        Buf::new(s.ambi, s.frame),
    );
    let mut ring: Vec<f32> = Vec::new();
    let ring_len = s.frame * RING_FRAMES as usize * bus_ch;
    let pre = Delay::new((PRE_DELAY * rate as f32) as usize);
    let (Some(input), Some(dry), Some(room_in), Some(bus), Some(tmp), Some(amb), Some(pre), true) =
        (bufs.0, bufs.1, bufs.2, bufs.3, bufs.4, bufs.5, pre, ring.try_reserve_exact(ring_len).is_ok())
    else {
        core.set_err(b"the render ring failed to allocate");
        return false;
    };
    (r.input, r.dry, r.room_in, r.bus, r.tmp, r.amb, r.pre) = (input, dry, room_in, bus, tmp, amb, pre);
    ring.resize(ring_len, 0.0);
    s.ring = Box::into_raw(ring.into_boxed_slice()).cast::<f32>();
    core.ring_low.store(i32::MAX, Ordering::Release);
    let mut ss: ipl::IPLSimulationSettings = ipl::zeroed();
    ss.flags = ipl::SIM_DIRECT | ipl::SIM_REFLECTIONS | ipl::SIM_PATHING;
    ss.scene_type = ipl::SCENETYPE_DEFAULT;
    ss.reflection_type = ipl::REFLECTION_CONVOLUTION;
    ss.max_num_occlusion_samples = 16;
    ss.max_num_rays = 8192;
    ss.num_diffuse_samples = 32;
    ss.max_duration = MAX_DURATION;
    ss.max_order = s.order;
    // REFLECTION sources only -- phonon.h: "the maximum number of sources for which reflection simulations will be
    // run at any given time". The MAX_SLOTS direct/pathing sources added below do not count against it.
    ss.max_num_sources = MAX_REFL as i32 + 1;
    ss.num_threads = 2;
    ss.ray_batch_size = 1;
    ss.num_vis_samples = 4;
    ss.sampling_rate = rate;
    ss.frame_size = s.frame as i32;
    if call_or!(1, ipl, sim_create(s.ctx, &mut ss, &mut s.sim)) != ok {
        core.set_err(b"iplSimulatorCreate failed");
        return false;
    }
    let mut srs = ipl::IPLSourceSettings { flags: ipl::SIM_DIRECT | ipl::SIM_PATHING };
    let mut rfs = ipl::IPLSourceSettings { flags: ipl::SIM_REFLECTIONS };
    for i in 0..MAX_SLOTS + MAX_REFL + 1 {
        let (settings, out) = if i < MAX_SLOTS {
            (&mut srs, &mut s.src[i])
        } else if i < MAX_SLOTS + MAX_REFL {
            (&mut rfs, &mut s.refl_src[i - MAX_SLOTS])
        } else {
            (&mut rfs, &mut s.room)
        };
        if call_or!(1, ipl, source_create(s.sim, settings, out)) != ok {
            core.set_err(b"iplSourceCreate failed");
            return false;
        }
        call!(ipl, source_add(*out, s.sim));
    }
    call!(ipl, sim_commit(s.sim));
    // the reverb-time simulator: parametric, so it estimates decay times and builds no IR
    let mut rts: ipl::IPLSimulationSettings = ipl::zeroed();
    rts.flags = ipl::SIM_REFLECTIONS;
    rts.scene_type = ipl::SCENETYPE_DEFAULT;
    rts.reflection_type = ipl::REFLECTION_PARAMETRIC;
    rts.max_num_occlusion_samples = 1;
    rts.max_num_rays = 8192;
    rts.num_diffuse_samples = 32;
    rts.max_duration = MAX_DURATION;
    rts.max_order = s.order;
    rts.max_num_sources = 1;
    rts.num_threads = 1;
    rts.ray_batch_size = 1;
    rts.num_vis_samples = 1;
    rts.sampling_rate = rate;
    rts.frame_size = s.frame as i32;
    if call_or!(1, ipl, sim_create(s.ctx, &mut rts, &mut s.rt_sim)) != ok
        || call_or!(1, ipl, source_create(s.rt_sim, &mut rfs, &mut s.rt_room)) != ok
    {
        core.set_err(b"the reverb-time simulator failed to create");
        return false;
    }
    call!(ipl, source_add(s.rt_room, s.rt_sim));
    call!(ipl, sim_commit(s.rt_sim));
    for o in &core.refl_owner {
        o.store(-1, Ordering::Release);
    }
    let mut bs = ipl::IPLBinauralEffectSettings { hrtf: s.hrtf };
    let mut ps = ipl::IPLPanningEffectSettings { speaker_layout: s.layout };
    if call_or!(1, ipl, binaural_create(s.ctx, &mut audio, &mut bs, &mut s.test_bin)) != ok
        || call_or!(1, ipl, panning_create(s.ctx, &mut audio, &mut ps, &mut s.test_pan)) != ok
    {
        core.set_err(b"the speaker test's effects failed to create");
        return false;
    }
    core.ready.store(true, Ordering::Release);
    true
}

fn clamp_order(order: i32) -> i32 {
    if order < 1 {
        1
    } else if order > MAX_ORDER {
        MAX_ORDER
    } else {
        order
    }
}

/// True while OpenAL has a current context.
pub(super) fn al_current(core: &SoundCoreState) -> Handle {
    call_or!(core::ptr::null_mut(), core.al(), alc_get_current_context())
}

fn alc_int(core: &SoundCoreState, dev: Handle, param: i32) -> i32 {
    let mut v = 0;
    call!(core.al(), alc_get_integerv(dev, param, 1, &mut v));
    v
}

fn effect_set(core: &SoundCoreState, effect: u32, r: &EaxReverb) {
    let al = core.al();
    call!(al, effecti(effect, al::AL_EFFECT_TYPE, al::AL_EFFECT_EAXREVERB));
    let floats = [
        (al::AL_EAXREVERB_DENSITY, r.density),
        (al::AL_EAXREVERB_DIFFUSION, r.diffusion),
        (al::AL_EAXREVERB_GAIN, r.gain),
        (al::AL_EAXREVERB_GAINHF, r.gain_hf),
        (al::AL_EAXREVERB_GAINLF, r.gain_lf),
        (al::AL_EAXREVERB_DECAY_TIME, r.decay_time),
        (al::AL_EAXREVERB_DECAY_HFRATIO, r.decay_hf_ratio),
        (al::AL_EAXREVERB_DECAY_LFRATIO, r.decay_lf_ratio),
        (al::AL_EAXREVERB_REFLECTIONS_GAIN, r.reflections_gain),
        (al::AL_EAXREVERB_REFLECTIONS_DELAY, r.reflections_delay),
        (al::AL_EAXREVERB_LATE_REVERB_GAIN, r.late_reverb_gain),
        (al::AL_EAXREVERB_LATE_REVERB_DELAY, r.late_reverb_delay),
        (al::AL_EAXREVERB_ECHO_TIME, r.echo_time),
        (al::AL_EAXREVERB_ECHO_DEPTH, r.echo_depth),
        (al::AL_EAXREVERB_MODULATION_TIME, r.modulation_time),
        (al::AL_EAXREVERB_MODULATION_DEPTH, r.modulation_depth),
        (al::AL_EAXREVERB_AIR_ABSORPTION_GAINHF, r.air_absorption_gain_hf),
        (al::AL_EAXREVERB_HFREFERENCE, r.hf_reference),
        (al::AL_EAXREVERB_LFREFERENCE, r.lf_reference),
        (al::AL_EAXREVERB_ROOM_ROLLOFF_FACTOR, r.room_rolloff_factor),
    ];
    for (param, value) in floats {
        call!(al, effectf(effect, param, value));
    }
    call!(al, effectfv(effect, al::AL_EAXREVERB_REFLECTIONS_PAN, r.reflections_pan.as_ptr()));
    call!(al, effectfv(effect, al::AL_EAXREVERB_LATE_REVERB_PAN, r.late_reverb_pan.as_ptr()));
    call!(al, effecti(effect, al::AL_EAXREVERB_DECAY_HFLIMIT, r.decay_hf_limit as i32));
}

/// The reverb OpenAL makes, on an auxiliary slot the bus sends to: the EAX preset of the area's soundeax.2da row
/// (sound.reverb = Area preset), or the designed reverb at the simulated space's decay (Room (smooth)). Any other
/// mode takes the send away. The send is the mixed bus, so it is after occlusion by construction.
pub(super) fn fx_apply(core: &SoundCoreState, m: &mut MainPriv) {
    let al = core.al();
    if m.fx_slot == 0 || al.effecti.is_none() || al_current(core).is_null() {
        return;
    }
    let (cfg, rain, bus_src, rt60) = {
        let g = core.lock();
        (g.cfg, g.rain, g.bus_src, g.room_rt60)
    };
    let mode = if cfg.enabled != 0 { cfg.reflections } else { 0 };
    if mode != REVERB_DESIGNED {
        m.decay_now = None;
    } else if m.decay_now.is_none() {
        // the first answer lands at once; fx_tick glides to the later ones
        m.decay_now = rt60.and_then(decay_of);
        m.decay_at = now();
    }
    m.decay_sent = m.decay_now;
    let reverb = match mode {
        3 => preset(m.env_row).copied(),
        REVERB_DESIGNED => m.decay_now.map(designed),
        _ => None,
    };
    if let Some(r) = reverb {
        effect_set(core, m.fx_effect, &r);
        call!(al, effect_sloti(m.fx_slot, al::AL_EFFECTSLOT_EFFECT, m.fx_effect as i32));
        call!(al, effect_slotf(m.fx_slot, al::AL_EFFECTSLOT_GAIN, cfg.reverb_gain * rain));
    }
    if bus_src != 0 {
        let slot = if reverb.is_some() { m.fx_slot as i32 } else { al::AL_EFFECTSLOT_NULL };
        call!(al, source3i(bus_src, al::AL_AUXILIARY_SEND_FILTER, slot, 0, al::AL_FILTER_NULL));
    }
}

/// Each frame, main thread: the designed reverb follows the simulated space, and the effect is only touched when
/// it has moved by enough to hear.
pub(super) fn fx_tick(core: &SoundCoreState, m: &mut MainPriv) {
    if m.fx_slot == 0 {
        return;
    }
    let (on, rt60) = {
        let g = core.lock();
        (g.cfg.enabled != 0 && g.cfg.reflections == REVERB_DESIGNED, g.room_rt60)
    };
    if !on {
        return;
    }
    let t = now();
    m.decay_now = match (m.decay_now, rt60.and_then(decay_of)) {
        (Some(cur), Some(target)) => Some(follow(cur, target, (t - m.decay_at) as f32)),
        // no space to follow (no scene, or one just swapped in): no reverb until the simulation answers
        (_, target) => target,
    };
    m.decay_at = t;
    let changed = match (m.decay_sent, m.decay_now) {
        (Some(a), Some(b)) => moved(a, b),
        (None, None) => false,
        _ => true,
    };
    if changed {
        fx_apply(core, m);
    }
}

/// Takes the listener OpenAL already has. The core learns the listener from the engine's alListenerfv calls, and
/// the engine skips a call whose value has not changed: hooks that land after its sound init (the attach path)
/// would otherwise leave the core facing north until the camera next turns -- with the camera facing south, every
/// sound on the wrong side.
pub(super) fn listener_seed(core: &SoundCoreState) {
    let Some(get) = core.al().get_listenerfv else { return };
    let (mut o, mut p) = ([0.0f32; 6], [0.0f32; 3]);
    // SAFETY: AL_ORIENTATION writes 6 floats (at, up), AL_POSITION 3.
    unsafe {
        get(al::AL_ORIENTATION, o.as_mut_ptr());
        get(al::AL_POSITION, p.as_mut_ptr());
    }
    // a context the engine has not written to answers OpenAL's own default, which is not in the engine's axes
    const AL_DEFAULT: [f32; 6] = [0.0, 0.0, -1.0, 0.0, 1.0, 0.0];
    if o == AL_DEFAULT || !o.iter().chain(p.iter()).all(|v| v.is_finite()) {
        return;
    }
    let mut g = core.lock();
    g.lat = [o[0], o[1], o[2]];
    g.lup = [o[3], o[4], o[5]];
    g.lpos = p;
}

/// Updates the EFX low-pass on every tracked non-music OpenAL source (2D rain/ambient beds, 2D voices/SFX, and
/// stock 3D sources when CX sound is off). Music sources stay untouched.
pub(super) fn uw_apply_al(core: &SoundCoreState) {
    let al = core.al();
    if al.gen_filters.is_none() || al.filteri.is_none() || al.filterf.is_none() || al.sourcei.is_none() {
        return;
    }
    let Some(is_source) = al.is_source else { return };
    let ctx = al_current(core);
    if ctx.is_null() {
        return;
    }
    let mut snap = [0u32; MAX_AL_SRCS];
    let mut n = 0;
    let (u, m0, m1, bus, mut filter);
    {
        let mut g = core.lock();
        g.uw_sync_ctx(ctx);
        (u, m0, m1, bus, filter) = (g.underwater, g.music_src[0], g.music_src[1], g.bus_src, g.uw_filter);
        for s in g.al_srcs {
            if s != 0 {
                snap[n] = s;
                n += 1;
            }
        }
    }
    if u > 0.005 {
        if filter == 0 {
            call!(al, gen_filters(1, &mut filter));
            if filter != 0 {
                call!(al, filteri(filter, al::AL_FILTER_TYPE, al::AL_FILTER_LOWPASS));
                core.lock().uw_filter = filter;
            }
        }
        if filter != 0 {
            let uc = clampf(u, 0.0, 1.0);
            call!(al, filterf(filter, al::AL_LOWPASS_GAIN, 1.0 - 0.38 * uc));
            call!(al, filterf(filter, al::AL_LOWPASS_GAINHF, pow_f32(0.006, pow_f32(uc, 0.75))));
        }
    }
    let flt = if u > 0.005 && filter != 0 { filter as i32 } else { al::AL_FILTER_NULL };
    for &src in &snap[..n] {
        // SAFETY: alIsSource takes any name.
        if unsafe { is_source(src) } == 0 {
            core.lock().uw_untrack_src(src);
            continue;
        }
        let want = if src == bus || src == m0 || src == m1 { al::AL_FILTER_NULL } else { flt };
        call!(al, sourcei(src, al::AL_DIRECT_FILTER, want));
    }
    for m in [m0, m1] {
        // SAFETY: as above.
        if m != 0 && unsafe { is_source(m) } != 0 {
            call!(al, sourcei(m, al::AL_DIRECT_FILTER, al::AL_FILTER_NULL));
        }
    }
}

/// The device's speaker count for panning; 2 for HRTF. ALC_OUTPUT_MODE_SOFT says what OpenAL is driving.
fn device_channels(core: &SoundCoreState, dev: Handle) -> usize {
    match alc_int(core, dev, al::ALC_OUTPUT_MODE_SOFT) {
        al::ALC_QUAD_SOFT => 4,
        al::ALC_SURROUND_5_1_SOFT | al::ALC_SURROUND_6_1_SOFT => 6,
        al::ALC_SURROUND_7_1_SOFT => 8,
        _ => 2,
    }
}

/// Fits the render's lead to the device's mix period, which ALC_REFRESH gives as rate / period (alc.cpp:2403,
/// 1.25.2).
pub(super) fn ring_fit(core: &SoundCoreState, dev: Handle) {
    let sa = core.sa();
    let refresh = alc_int(core, dev, al::ALC_REFRESH);
    let period = if refresh > 0 { sa.rate / refresh } else { MIX_PASS };
    let lead = ring_lead(sa.frame as i32, period);
    if 2 * period > lead * sa.frame as i32 {
        core.set_err(b"the device's mix period is longer than the sound ring can cover");
    }
    core.lead.store(lead, Ordering::Release);
}

fn c_text(p: *const c_char) -> &'static [u8] {
    if p.is_null() {
        b"?"
    } else {
        // SAFETY: OpenAL's strings are NUL-terminated and live as long as the library.
        unsafe { CStr::from_ptr(p) }.to_bytes()
    }
}

/// Opens the bus on `ctx` (current on this thread): one relative, unspatialized source over a callback buffer the
/// render's ring feeds. The first open also brings Steam Audio and the render thread up.
pub(super) fn bus_open(core: &SoundCoreState, m: &mut MainPriv, ctx: Handle) {
    let al = core.al();
    let Some(buffer_callback) = al.buffer_callback else { return };
    if ctx.is_null() || ctx == m.bus_ctx || m.bus_failed || core.stopped() {
        return;
    }
    m.bus_failed = true;
    let dev = call_or!(core::ptr::null_mut(), al, alc_get_contexts_device(ctx));
    let has = |name: &CStr| call_or!(0, al, is_extension_present(name.as_ptr())) != 0;
    if !has(c"AL_SOFT_callback_buffer") || !has(c"AL_EXT_FLOAT32") || !has(c"AL_SOFT_direct_channels_remix") {
        core.set_err(
            b"this OpenAL lacks AL_SOFT_callback_buffer / AL_EXT_FLOAT32 / AL_SOFT_direct_channels_remix -- not CX's pinned build",
        );
        return;
    }
    let mut rate = alc_int(core, dev, al::ALC_FREQUENCY);
    if rate <= 0 {
        rate = 48000;
    }
    let want = core.lock().cfg.binaural;
    let binaural = if want < 0 { alc_int(core, dev, al::ALC_HRTF_SOFT) == al::ALC_TRUE } else { want != 0 };
    let ch = if binaural { 2 } else { device_channels(core, dev) };
    if !core.ready.load(Ordering::Acquire) {
        // SAFETY: ready is down, so neither the render nor the simulation is inside the core's Steam Audio state.
        if !unsafe { sa_init(core, rate, ch, binaural) } {
            return;
        }
        ring_fit(core, dev);
        core.wake.init();
        if !thread::spawn_detached(b"CX sound render\0", render_main) {
            core.ready.store(false, Ordering::Release);
            core.set_err(b"the render thread failed to start");
            return;
        }
        core.render_live.store(true, Ordering::Release);
    } else {
        ring_fit(core, dev);
    }
    let sa = core.sa();
    let fmt = match sa.bus_ch {
        8 => al::AL_FORMAT_71CHN32,
        6 => al::AL_FORMAT_51CHN32,
        4 => al::AL_FORMAT_QUAD32,
        _ => al::AL_FORMAT_STEREO_FLOAT32,
    };
    let bus_gen = {
        let _g = core.lock();
        core.bus_gen.fetch_add(1, Ordering::AcqRel) + 1
    };
    let mut src = 0u32;
    call!(al, gen_buffers(1, &mut m.bus_buf));
    // SAFETY: the callback outlives the buffer (the core is never unloaded), and its user word is the generation.
    unsafe { buffer_callback(m.bus_buf, fmt, sa.rate, bus_callback, bus_gen as usize as *mut c_void) };
    call!(al, gen_sources(1, &mut src));
    core.lock().bus_src = src;
    call!(al, sourcei(src, al::AL_BUFFER, m.bus_buf as i32));
    call!(al, sourcei(src, al::AL_SOURCE_RELATIVE, al::AL_TRUE));
    call!(al, source3f(src, al::AL_POSITION, 0.0, 0.0, 0.0));
    call!(al, sourcei(src, al::AL_DIRECT_CHANNELS_SOFT, al::AL_REMIX_UNMATCHED_SOFT));
    call!(al, sourcei(src, al::AL_SOURCE_SPATIALIZE_SOFT, al::AL_FALSE));
    // SAFETY: the originals' signatures.
    unsafe {
        if let Some(f) = core.original::<al::SourcefFn>(al::SH_SOURCEF) {
            f(src, al::AL_GAIN, 1.0);
        }
    }
    if al.gen_effect_slots.is_some() && call_or!(0, al, alc_is_extension_present(dev, c"ALC_EXT_EFX".as_ptr())) != 0 {
        call!(al, gen_effect_slots(1, &mut m.fx_slot));
        call!(al, gen_effects(1, &mut m.fx_effect));
    }
    fx_apply(core, m);
    // SAFETY: as above.
    unsafe {
        if let Some(f) = core.original::<al::SourceFn>(al::SH_SOURCE_PLAY) {
            f(src);
        }
    }
    let err = call_or!(al::AL_NO_ERROR, al, get_error());
    m.bus_ctx = ctx;
    m.bus_dev = dev;
    listener_seed(core);
    call!(al, listenerf(al::AL_GAIN, m.dev_master));
    let hrtf_on = alc_int(core, dev, al::ALC_HRTF_SOFT) == al::ALC_TRUE;
    let mode = alc_int(core, dev, al::ALC_OUTPUT_MODE_SOFT);
    let name = c_text(call_or!(core::ptr::null(), al, alc_get_string(dev, al::ALC_ALL_DEVICES_SPECIFIER)));
    let ver = c_text(call_or!(core::ptr::null(), al, get_string(al::AL_VERSION)));
    let rend = c_text(call_or!(core::ptr::null(), al, get_string(al::AL_RENDERER)));
    m.describe.set(b"device '");
    m.describe.push(name);
    m.describe.push(b"', AL_VERSION '");
    m.describe.push(ver);
    m.describe.push(b"', renderer '");
    m.describe.push(rend);
    let _ = write!(
        m.describe,
        "', {} Hz, OpenAL HRTF {}, output mode 0x{:x}; Steam Audio {} bus, {} channel(s), frame {}",
        sa.rate,
        if hrtf_on { "on" } else { "off" },
        mode as u32,
        if sa.binaural { "HRTF (binaural)" } else { "panning" },
        sa.bus_ch,
        sa.frame
    );
    let open = err == al::AL_NO_ERROR;
    {
        let mut g = core.lock();
        g.stats.bus_open = open as i32;
        g.stats.bus_rate = sa.rate;
        g.stats.bus_channels = sa.bus_ch as i32;
    }
    core.bus_open.store(open, Ordering::Release);
    if open {
        m.bus_failed = false;
    } else {
        core.set_err(b"the bus source refused to start (alGetError after alSourcePlay)");
    }
}
