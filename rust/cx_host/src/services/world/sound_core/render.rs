//! The render: one frame of every voice into the bus, the ring OpenAL's callback drains, and the thread that keeps
//! the ring ahead of it.

use core::ffi::c_void;
use core::sync::atomic::Ordering;

use cx_core::math::{ceil_f32, exp_f32, fmod_pos_f64, sin_f32, sqrt_f32};
use cx_core::services::sound_mix::{
    CAT_AMBIENT, CAT_COMBAT, GROUP_OWN_STEPS, ListenerFrame, MAX_REFL, MAX_SLOTS, MIX_PASS, OWN_STEPS_BLEND,
    OWN_STEPS_SEND, RING_FRAMES, ac_tune, compressor_want, db2lin, dist_gain, drift_cutoff, ipl_of, lfo_advance,
    listener_frame, lockstep, norm_db, pitch_exempt, rel_dir, room_send_occlusion, sample_at, smooth_k,
    underwater_channel, underwater_smooth, urand,
};

use super::ipl::{self, IPLCoordinateSpace3, IPLVector3};
use super::state::{CORE, PRIO_DEFAULT, PRIO_GIVEN_BACK, PRIO_TIER0, RenderPriv, SoundCoreState};
use super::{call, call_or, now};
use crate::platform::thread;

/// The speaker test: a noise burst from each of these, in the listener's frame (x right, -z ahead), one per second.
const TEST_DIRS: [[f32; 3]; 4] = [[0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0]];
/// How long the render may stay behind real time at a raised priority before it gives the raise back: a raised
/// thread that cannot keep up would otherwise hold a core the desktop needs, and the sound is broken anyway.
const BEHIND_SECONDS: f64 = 2.0;
const TAU: f32 = 6.283_185_3;

pub(super) fn space(f: ListenerFrame) -> IPLCoordinateSpace3 {
    IPLCoordinateSpace3 {
        right: IPLVector3::of(f.right),
        up: IPLVector3::of(f.up),
        ahead: IPLVector3::of(f.ahead),
        origin: IPLVector3::of(f.origin),
    }
}

/// A scene swap asked for the IRs back: the view stops naming them and the swap is told, lock or no lock. Runs at the
/// head of every frame and between frames, so a swap waits for at most the frame already running.
pub(super) fn refl_answer(core: &SoundCoreState, r: &mut RenderPriv) {
    if core.refl_freeze.load(Ordering::Acquire) && core.refl_hold.load(Ordering::Acquire) {
        r.view.refl_mode = 0;
        core.refl_hold.store(false, Ordering::Release);
    }
}

/// Copies the shared tables into the view. False when the lock is taken: the frame replays the last view until the
/// lock is free, and any IR in it is safe because the hold stays up until refl_answer or a later snapshot lowers it.
pub(super) fn render_take(core: &SoundCoreState, r: &mut RenderPriv, bus_gen: u32) -> bool {
    let sa = core.sa();
    let ipl = core.ipl();
    {
        let mut g = if !r.view.taken {
            core.lock()
        } else {
            match core.try_lock() {
                Some(g) => g,
                None => {
                    r.pend_held += 1;
                    return false;
                }
            }
        };
        r.view.taken = true;
        r.view.stale = bus_gen != core.bus_gen.load(Ordering::Acquire);
        r.view.cfg = g.cfg;
        (r.view.cfg.duration, r.view.cfg.bounces) = ac_tune(g.cfg.duration, g.cfg.bounces, g.scene_mat);
        if g.test_req {
            g.test_req = false;
            r.test_at = 0;
        }
        r.view.music = g.music;
        r.view.underwater = g.underwater;
        r.view.cfg.reverb_gain *= g.rain;
        r.view.lp = g.lpos;
        r.view.lat = g.lat;
        r.view.lup = g.lup;
        r.view.snap = g.slots;
        for i in 0..MAX_SLOTS {
            let sl = g.slots[i];
            let v = &mut r.voices[i];
            if sl.src != 0 && sl.start != v.start && v.blob != sl.blob {
                g.blob_unref(v.blob);
                v.blob = sl.blob;
                g.blob_ref(v.blob);
            }
        }
        // reflections are decided, and the room's IR taken, under the same lock the scene swap freezes them with:
        // past this point no frame can pick up an IR the swap is about to reallocate
        let cfg = &r.view.cfg;
        r.view.refl_mode = if cfg.enabled != 0
            && !r.view.stale
            && !core.refl_freeze.load(Ordering::Acquire)
            && (cfg.reflections == 1 || cfg.reflections == 2)
        {
            cfg.reflections
        } else {
            0
        };
        r.view.room_valid = r.view.refl_mode >= 1 && g.room_valid;
        r.view.room_params = g.room_params;
        core.refl_hold.store(r.view.refl_mode >= 1, Ordering::Release);
    }
    for i in 0..MAX_SLOTS {
        let sl = r.view.snap[i];
        let v = &mut r.voices[i];
        if sl.src != 0 && sl.start != v.start {
            v.start = sl.start;
            v.playing = !v.blob.is_null();
            // SAFETY: the voice holds a reference to its blob.
            let frames = if v.blob.is_null() { 0 } else { unsafe { (*v.blob).pcm.samples.len() as i32 } };
            v.phase = if frames > 0 { (sl.offset.rem_euclid(frames)) as f64 } else { 0.0 };
            v.gain_sm = 0.0;
            v.dup_sm = 1.0;
            v.lp_state = 0.0;
            v.fresh = true;
            v.tail_dry = false;
            v.tail_path = false;
            v.tail_refl = false;
            // GetTail left its dry blocks behind
            for owner in &core.refl_owner {
                if owner.load(Ordering::Acquire) == i as i32 {
                    owner.store(-1, Ordering::Release);
                }
            }
            let mut seed = sl.drift_seed | 1;
            v.lfo_phase = urand(&mut seed) * TAU;
            v.lfo_rate = 0.05 + urand(&mut seed) * 0.15;
            v.shelf.clear();
            let fx = sa.fx[i];
            call!(ipl, direct_reset(fx.direct));
            call!(ipl, binaural_reset(fx.binaural));
            call!(ipl, panning_reset(fx.panning));
            call!(ipl, path_reset(fx.path));
        }
        if sl.src == 0 || sl.stopped {
            v.playing = false;
        }
    }
    true
}

/// Hands the frame's results to the shared tables; a frame that finds the lock taken leaves them for the next.
fn render_publish(core: &SoundCoreState, r: &mut RenderPriv, ms: f64) {
    let ms = ms as f32;
    if ms > r.pend_ms_max {
        r.pend_ms_max = ms;
    }
    r.pend_ms_sum += ms;
    r.pend_frames += 1;
    let Some(mut g) = core.try_lock() else { return };
    let mut live = 0;
    for i in 0..MAX_SLOTS {
        let v = &mut r.voices[i];
        let active = v.active();
        if v.playing {
            live += 1;
        }
        g.slots[i].busy = active;
        if !active && !v.blob.is_null() && (g.slots[i].src == 0 || g.slots[i].blob != v.blob) {
            g.blob_unref(v.blob);
            v.blob = core::ptr::null_mut();
        }
    }
    g.stats.voices = live;
    g.stats.frames += r.pend_frames as i64;
    g.stats.render_ms_avg += (r.pend_ms_sum / r.pend_frames as f32 - g.stats.render_ms_avg) * 0.01;
    if r.pend_ms_max > g.stats.render_ms_max {
        g.stats.render_ms_max = r.pend_ms_max;
    }
    g.stats.late_frames += r.pend_late;
    g.stats.held_frames += r.pend_held;
    r.pend_ms_max = 0.0;
    r.pend_ms_sum = 0.0;
    r.pend_frames = 0;
    r.pend_late = 0;
    r.pend_held = 0;
}

/// A finished voice: what its effects still hold, read out through GetTail. The per-source IR's tail goes on only
/// while the pool entry is still this voice's and the scene swap has not taken reflections back.
fn render_tail(core: &SoundCoreState, r: &mut RenderPriv, i: usize, refl_mode: i32) {
    let sa = core.sa();
    let ipl = core.ipl();
    let fx = sa.fx[i];
    let mut out = r.tmp.view(sa.bus_ch);
    if r.voices[i].tail_dry {
        r.voices[i].tail_dry =
            call_or!(ipl::TAIL_COMPLETE, ipl, binaural_tail(fx.binaural, &mut out)) == ipl::TAIL_REMAINING;
        r.bus.mix_from(&r.tmp, 1.0);
    }
    if r.voices[i].tail_path {
        r.voices[i].tail_path = call_or!(ipl::TAIL_COMPLETE, ipl, path_tail(fx.path, &mut out)) == ipl::TAIL_REMAINING;
        let mix = r.voices[i].tail_path_mix;
        r.bus.mix_from(&r.tmp, mix);
    }
    if r.voices[i].tail_refl {
        let k = r.voices[i].tail_refl_idx;
        let mut amb = r.amb.view(sa.ambi);
        r.voices[i].tail_refl = refl_mode == 2
            && core.refl_owner[k].load(Ordering::Acquire) == i as i32
            && call_or!(ipl::TAIL_COMPLETE, ipl, reflection_tail(sa.refl[k], &mut amb, sa.mixer)) == ipl::TAIL_REMAINING;
    }
}

/// One frame into `dst` (interleaved, frame * bus_ch samples): the view refreshed if the lock is free, then every
/// voice rendered with none held.
///
/// # Safety
/// `dst` is writable for frame * bus_ch samples and nothing else reads it during the call.
pub(super) unsafe fn render_frame(core: &SoundCoreState, r: &mut RenderPriv, bus_gen: u32, dst: *mut f32) {
    let sa = core.sa();
    let ipl = core.ipl();
    let t0 = now();
    let n = sa.frame;
    let rate = sa.rate as f32;
    refl_answer(core, r);
    render_take(core, r, bus_gen);
    let cfg = r.view.cfg;
    let (lp, lat, lup) = (r.view.lp, r.view.lat, r.view.lup);
    let music = r.view.music;
    let (stale, refl_mode, room_valid) = (r.view.stale, r.view.refl_mode, r.view.room_valid);
    let room_params = r.view.room_params;
    let ir_size = ceil_f32(cfg.duration * rate) as i32;
    let listener = space(listener_frame(lp, lat, lup));

    r.bus.zero();
    if stale || cfg.enabled == 0 {
        for v in r.voices.iter_mut() {
            v.playing = false;
            v.tail_dry = false;
            v.tail_path = false;
            v.tail_refl = false;
        }
    }

    // duplicates: the dupCap nearest copies of one sound stay, the rest fade out; copies in lockstep sum by power
    let mut dist = [0.0f32; MAX_SLOTS];
    let mut phase0 = [0.0f64; MAX_SLOTS];
    let mut key = [0u64; MAX_SLOTS];
    for i in 0..MAX_SLOTS {
        phase0[i] = r.voices[i].phase;
        let b = r.voices[i].blob;
        // SAFETY: the voice holds a reference to its blob.
        key[i] = if b.is_null() { 0 } else { unsafe { (*b).pcm.key } };
        let p = r.view.snap[i].pos;
        let (dx, dy, dz) = (p[0] - lp[0], p[1] - lp[1], p[2] - lp[2]);
        dist[i] = sqrt_f32(dx * dx + dy * dy + dz * dz);
    }
    let mut culled = [false; MAX_SLOTS];
    for i in 0..MAX_SLOTS {
        let mut nearer = 0;
        if cfg.dup_cap > 0 && !r.voices[i].blob.is_null() && r.voices[i].playing {
            for j in 0..MAX_SLOTS {
                if j != i
                    && r.voices[j].playing
                    && !r.voices[j].blob.is_null()
                    && key[j] == key[i]
                    && (dist[j] < dist[i] || (dist[j] == dist[i] && j < i))
                {
                    nearer += 1;
                }
            }
        }
        culled[i] = cfg.dup_cap > 0 && nearer >= cfg.dup_cap;
    }
    // ambience steps back under combat, speech (prioritygroups' chat rows), and music as loud as the engine plays it
    let mut combat = false;
    for i in 0..MAX_SLOTS {
        if r.voices[i].playing && (r.view.snap[i].cat == CAT_COMBAT || pitch_exempt(r.view.snap[i].group)) {
            combat = true;
        }
    }
    let duck_target = if combat { db2lin(cfg.duck_db) } else { db2lin(cfg.duck_db * music) };
    let duck_k = smooth_k(n as f32, if combat { 0.1 } else { 1.5 }, rate);
    r.duck += (duck_target - r.duck) * duck_k;

    r.room_in.zero();
    let mut room_sent = false;
    for i in 0..MAX_SLOTS {
        if !r.voices[i].playing {
            render_tail(core, r, i, refl_mode);
            continue;
        }
        let sl = r.view.snap[i];
        let fx = sa.fx[i];
        let b = r.voices[i].blob;
        let mut dup_target = 1.0f32;
        if !b.is_null() {
            // SAFETY: the voice holds a reference to its blob.
            let (frames, brate) = unsafe { ((*b).pcm.samples.len() as i32, (*b).pcm.rate) };
            let mut locked = 1;
            for j in 0..MAX_SLOTS {
                if j != i
                    && !culled[j]
                    && r.voices[j].playing
                    && !r.voices[j].blob.is_null()
                    && key[j] == key[i]
                    && lockstep(phase0[i], phase0[j], frames, sl.looping, 0.01 * brate as f64)
                {
                    locked += 1;
                }
            }
            dup_target = if culled[i] { 0.0 } else { 1.0 / sqrt_f32(locked as f32) };
        }
        let v = &mut r.voices[i];
        v.dup_sm = if v.fresh { dup_target } else { v.dup_sm + (dup_target - v.dup_sm) * smooth_k(n as f32, 0.25, rate) };
        v.fresh = false;
        let mut g = 0.0f32;
        if !b.is_null() {
            // SAFETY: as above.
            let loud = unsafe { (*b).pcm.loud_db };
            g = sl.gain
                * (if cfg.fix_3d != 0 && !sl.is_2d { 2.0 } else { 1.0 })
                * db2lin(cfg.cat_gain_db[sl.cat] + norm_db(loud, cfg.cat_target_db[sl.cat], cfg.normalize))
                * v.dup_sm;
            if sl.cat == CAT_AMBIENT {
                g *= r.duck;
            }
            if sl.looping && cfg.drift_db > 0.0 {
                g *= db2lin(cfg.drift_db * sin_f32(v.lfo_phase));
            }
            if sl.paused {
                g = 0.0;
            }
        }
        v.lfo_phase = lfo_advance(v.lfo_phase, v.lfo_rate, n as i32, sa.rate);
        let input = r.input.chan(0);
        let g0 = v.gain_sm;
        let dg = (g - g0) / n as f32;
        if !b.is_null() && !sl.paused {
            // SAFETY: as above; the samples never change.
            let (pcm, brate) = unsafe { ((*b).pcm.samples.as_slice(), (*b).pcm.rate) };
            let frames = pcm.len() as f64;
            let step = brate as f64 / sa.rate as f64 * sl.pitch as f64;
            for (k, s) in input.iter_mut().enumerate() {
                *s = if v.playing { sample_at(pcm, sl.looping, v.phase) * (g0 + dg * k as f32) } else { 0.0 };
                v.phase += step;
                if v.phase >= frames {
                    if sl.looping {
                        v.phase = fmod_pos_f64(v.phase, frames);
                    } else {
                        v.playing = false;
                    }
                }
            }
        } else {
            input.fill(0.0);
        }
        v.gain_sm = g;
        if sl.looping && sl.cat == CAT_AMBIENT && cfg.shelf_db != 0.0 {
            // Designed here, not at the start: the setting moves under a loop that never restarts.
            if v.shelf_db != cfg.shelf_db {
                v.shelf.design_shelf(rate, 5000.0, cfg.shelf_db);
                v.shelf_db = cfg.shelf_db;
            }
            for s in input.iter_mut() {
                *s = v.shelf.run(*s);
            }
        }
        if sl.looping && cfg.drift_db > 0.0 {
            // cutoff wanders 8..16 kHz with the gain drift
            let a = 1.0 - exp_f32(-TAU * drift_cutoff(v.lfo_phase) / rate);
            for s in input.iter_mut() {
                v.lp_state += a * (*s - v.lp_state);
                *s = v.lp_state;
            }
        }

        // direct path
        let d = dist[i];
        let mut dp: ipl::IPLDirectEffectParams = ipl::zeroed();
        dp.flags = ipl::DIRECTFX_DISTANCE | ipl::DIRECTFX_AIR;
        dp.distance_attenuation = dist_gain(cfg.curve, d, sl.near_d, sl.far_d, cfg.rolloff, cfg.taper);
        dp.air_absorption = [1.0; 3];
        if cfg.air_scale > 0.0 && d > 0.01 {
            let mut am: ipl::IPLAirAbsorptionModel = ipl::zeroed();
            am.kind = ipl::AIRABSORPTION_DEFAULT;
            let scaled = [
                lp[0] + (sl.pos[0] - lp[0]) * cfg.air_scale,
                lp[1] + (sl.pos[1] - lp[1]) * cfg.air_scale,
                lp[2] + (sl.pos[2] - lp[2]) * cfg.air_scale,
            ];
            call!(
                ipl,
                air_absorption(
                    sa.ctx,
                    IPLVector3::of(ipl_of(scaled)),
                    IPLVector3::of(ipl_of(lp)),
                    &mut am,
                    dp.air_absorption.as_mut_ptr()
                )
            );
        }
        dp.directivity = 1.0;
        dp.occlusion = 1.0;
        dp.transmission = [1.0; 3];
        if cfg.occlusion != 0 && sl.sim_start == sl.start {
            dp.flags |= ipl::DIRECTFX_OCCLUSION;
            dp.occlusion = sl.occlusion;
            if cfg.occlusion > 1 {
                dp.flags |= ipl::DIRECTFX_TRANSMISSION;
                dp.transmission_type = ipl::TRANSMISSION_FREQDEPENDENT;
                dp.transmission = sl.transmission;
            }
        }
        let mut in_buf = r.input.view(1);
        let mut dry_buf = r.dry.view(1);
        let mut out = r.tmp.view(sa.bus_ch);
        call!(ipl, direct_apply(fx.direct, &mut dp, &mut in_buf, &mut dry_buf));
        let dir = IPLVector3::of(rel_dir(sl.pos, lp, lat, lup));
        if sa.binaural {
            let mut bp: ipl::IPLBinauralEffectParams = ipl::zeroed();
            bp.direction = dir;
            bp.spatial_blend = if sl.group == GROUP_OWN_STEPS { OWN_STEPS_BLEND } else { 1.0 };
            bp.hrtf = sa.hrtf;
            bp.interpolation = ipl::HRTFINTERPOLATION_BILINEAR;
            v.tail_dry = call_or!(ipl::TAIL_COMPLETE, ipl, binaural_apply(fx.binaural, &mut bp, &mut dry_buf, &mut out))
                == ipl::TAIL_REMAINING;
        } else {
            let mut pp = ipl::IPLPanningEffectParams { direction: dir };
            call!(ipl, panning_apply(fx.panning, &mut pp, &mut dry_buf, &mut out));
        }
        r.bus.mix_from(&r.tmp, 1.0);

        // reflections: an assigned per-source IR into the mixer, else a send to the room
        let ri = if refl_mode == 2 && sl.sim_start == sl.start { sl.refl_idx } else { -1 };
        if ri >= 0 && (ri as usize) < MAX_REFL && !sl.refl.ir.is_null() {
            let k = ri as usize;
            if core.refl_owner[k].load(Ordering::Acquire) != i as i32 {
                call!(ipl, reflection_reset(sa.refl[k]));
                core.refl_owner[k].store(i as i32, Ordering::Release);
            }
            let mut rp = sl.refl;
            rp.kind = ipl::REFLECTION_CONVOLUTION;
            rp.num_channels = sa.ambi as i32;
            rp.ir_size = ir_size;
            let mut amb = r.amb.view(sa.ambi);
            v.tail_refl =
                call_or!(ipl::TAIL_COMPLETE, ipl, reflection_apply(sa.refl[k], &mut rp, &mut in_buf, &mut amb, sa.mixer))
                    == ipl::TAIL_REMAINING;
            v.tail_refl_idx = k;
        } else if refl_mode >= 1 {
            let send = sqrt_f32(dist_gain(1, d, sl.near_d, sl.far_d, cfg.rolloff, cfg.taper))
                * (if sl.group == GROUP_OWN_STEPS { OWN_STEPS_SEND } else { 1.0 })
                * room_send_occlusion(dp.occlusion);
            let room = r.room_in.chan(0);
            let input = r.input.chan(0);
            for k in 0..n {
                room[k] += input[k] * send;
            }
            room_sent = true;
        }
        // pathing renders the direct path too while the source is in sight, so it only fills what occlusion took
        let path_mix = if cfg.occlusion != 0 { 1.0 - dp.occlusion } else { 0.0 };
        if cfg.pathing != 0 && sl.path_valid && sl.sim_start == sl.start && path_mix > 0.001 {
            let mut sh = sl.path_sh;
            let mut pp: ipl::IPLPathEffectParams = ipl::zeroed();
            pp.eq_coeffs = sl.path_eq;
            pp.sh_coeffs = sh.as_mut_ptr();
            pp.order = sa.order;
            pp.binaural = if sa.binaural { ipl::TRUE } else { ipl::FALSE };
            pp.hrtf = sa.hrtf;
            pp.listener = listener;
            pp.normalize_eq = ipl::TRUE;
            v.tail_path = call_or!(ipl::TAIL_COMPLETE, ipl, path_apply(fx.path, &mut pp, &mut in_buf, &mut out))
                == ipl::TAIL_REMAINING;
            v.tail_path_mix = path_mix;
            r.bus.mix_from(&r.tmp, path_mix);
        }
    }

    // the reflected field: the room IR plus every per-source IR, one decode. The room runs over silence for its
    // tail: its dry blocks must drain, or the next sound brings the old echo back
    if room_sent {
        r.room_tail = (cfg.duration * rate / n as f32) as i32 + 2 + r.pre.len().div_ceil(n) as i32;
    } else if r.room_tail > 0 {
        r.room_tail -= 1;
    }
    // the room send's pre-delay; an idle line is cleared, so an old send never plays into a new one
    if refl_mode >= 1 && r.room_tail > 0 {
        r.pre.run(r.room_in.chan(0));
    } else {
        r.pre.rest();
    }
    if refl_mode >= 1 {
        let mut amb = r.amb.view(sa.ambi);
        if room_valid && !room_params.ir.is_null() && r.room_tail > 0 {
            let mut rp = room_params;
            rp.kind = ipl::REFLECTION_CONVOLUTION;
            rp.num_channels = sa.ambi as i32;
            rp.ir_size = ir_size;
            let mut room_buf = r.room_in.view(1);
            call!(ipl, reflection_apply(sa.room_refl, &mut rp, &mut room_buf, &mut amb, sa.mixer));
        }
        let mut mp: ipl::IPLReflectionEffectParams = ipl::zeroed();
        mp.kind = ipl::REFLECTION_CONVOLUTION;
        mp.num_channels = sa.ambi as i32;
        mp.ir_size = ir_size;
        call!(ipl, mixer_apply(sa.mixer, &mut mp, &mut amb));
        let mut dcp: ipl::IPLAmbisonicsDecodeEffectParams = ipl::zeroed();
        dcp.order = sa.order;
        dcp.hrtf = sa.hrtf;
        dcp.orientation = listener;
        dcp.binaural = if sa.binaural { ipl::TRUE } else { ipl::FALSE };
        let mut out = r.tmp.view(sa.bus_ch);
        call!(ipl, decode_apply(sa.decode, &mut dcp, &mut amb, &mut out));
        r.bus.mix_from(&r.tmp, cfg.reverb_gain);
    }

    if r.test_at >= 0 {
        let seg = (r.test_at / sa.rate) as usize;
        if seg >= TEST_DIRS.len() {
            r.test_at = -1;
        } else {
            let on = (0.7 * rate) as i32;
            let input = r.input.chan(0);
            for (k, s) in input.iter_mut().enumerate() {
                let t = (r.test_at + k as i32) % sa.rate;
                let env = if t < on {
                    let edge = (if t < on - t { t } else { on - t }) as f32 / (0.01 * rate);
                    if edge < 1.0 { edge } else { 1.0 }
                } else {
                    0.0
                };
                *s = (urand(&mut r.test_seed) * 2.0 - 1.0) * 0.25 * env;
            }
            let mut in_buf = r.input.view(1);
            let mut out = r.tmp.view(sa.bus_ch);
            let dir = IPLVector3::of(TEST_DIRS[seg]);
            if sa.binaural {
                let mut bp: ipl::IPLBinauralEffectParams = ipl::zeroed();
                bp.direction = dir;
                bp.spatial_blend = 1.0;
                bp.hrtf = sa.hrtf;
                bp.interpolation = ipl::HRTFINTERPOLATION_BILINEAR;
                call!(ipl, binaural_apply(sa.test_bin, &mut bp, &mut in_buf, &mut out));
            } else {
                let mut pp = ipl::IPLPanningEffectParams { direction: dir };
                call!(ipl, panning_apply(sa.test_pan, &mut pp, &mut in_buf, &mut out));
            }
            r.bus.mix_from(&r.tmp, 1.0);
            r.test_at += n as i32;
        }
    }

    // underwater camera dulling: 24 dB/oct Butterworth low-pass on all 3D world SFX & reflections
    let (u, wet) = underwater_smooth(r.uw_smooth, r.view.underwater, n as i32, sa.rate);
    r.uw_smooth = u;
    if wet {
        let ch = if sa.bus_ch < 8 { sa.bus_ch } else { 8 };
        for c in 0..ch {
            underwater_channel(r.bus.chan(c), sa.rate, u, &mut r.uw_lp1[c], &mut r.uw_lp2[c]);
        }
    } else if u != 0.0 {
        r.uw_smooth = 0.0;
        for c in 0..8 {
            r.uw_lp1[c].clear();
            r.uw_lp2[c].clear();
        }
    }

    // a gentle bus compressor ahead of OpenAL's own output limiter: -12 dBFS, 3:1, 5 ms / 250 ms
    let (attack, release) = (smooth_k(1.0, 0.005, rate), smooth_k(1.0, 0.25, rate));
    // SAFETY: the caller's contract.
    let dst = unsafe { core::slice::from_raw_parts_mut(dst, n * sa.bus_ch) };
    for k in 0..n {
        let mut peak = 0.0f32;
        for c in 0..sa.bus_ch {
            let a = r.bus.at(c, k).abs();
            if a > peak {
                peak = a;
            }
        }
        let want = if cfg.compressor != 0 { compressor_want(peak) } else { 1.0 };
        r.comp += (want - r.comp) * (if want < r.comp { attack } else { release });
        for c in 0..sa.bus_ch {
            dst[k * sa.bus_ch + c] = r.bus.at(c, k) * r.comp;
        }
    }

    render_publish(core, r, (now() - t0) * 1000.0);
}

/// OpenAL's mixer thread: copies what the render thread has ready -- no lock, no Steam Audio, no waiting.
pub(super) unsafe extern "C" fn bus_callback(user: *mut c_void, data: *mut c_void, bytes: i32) -> i32 {
    let core = &CORE;
    let sa = core.sa();
    let total = if bytes > 0 { bytes as usize } else { 0 };
    let sample = core::mem::size_of::<f32>() * sa.bus_ch;
    if sample == 0
        || sa.ring.is_null()
        || user as usize as u32 != core.bus_gen.load(Ordering::Acquire)
        || core.stopped()
    {
        // SAFETY: OpenAL hands a buffer of `bytes` bytes.
        unsafe { core::ptr::write_bytes(data.cast::<u8>(), 0, total) };
        return bytes;
    }
    let out = data.cast::<f32>();
    let want = (total / sample) as i64;
    let mut done = 0i64;
    let cap = (sa.frame * RING_FRAMES as usize) as i64;
    let mut r = core.ring_r.load(Ordering::Relaxed);
    let w = core.ring_w.load(Ordering::Acquire);
    while done < want && r < w {
        let at = r % cap;
        let mut k = want - done;
        if k > w - r {
            k = w - r;
        }
        if k > cap - at {
            k = cap - at;
        }
        // SAFETY: [at, at + k) is inside the ring and behind the writer; [done, done + k) is inside the buffer.
        unsafe {
            core::ptr::copy_nonoverlapping(
                sa.ring.add(at as usize * sa.bus_ch),
                out.add(done as usize * sa.bus_ch),
                k as usize * sa.bus_ch,
            );
        }
        done += k;
        r += k;
    }
    core.ring_r.store(r, Ordering::Release);
    let left = (w - r) as i32;
    if left < core.ring_low.load(Ordering::Acquire) {
        core.ring_low.store(left, Ordering::Release);
    }
    if done < want {
        // SAFETY: the rest of the buffer.
        unsafe { core::ptr::write_bytes(out.add(done as usize * sa.bus_ch), 0, (want - done) as usize * sa.bus_ch) };
        if core.primed.load(Ordering::Acquire) {
            core.underruns.fetch_add(1, Ordering::AcqRel);
        }
    }
    core.wake.post();
    bytes
}

/// Renders until the ring holds its lead, at most a ring's worth of frames a call, so a render slower than real time
/// still comes back to the stop latch and the wait. A frame that starts with less than one mix pass left is a near
/// miss. True when the ring holds its lead; false when the render could not keep up.
pub(super) fn ring_fill(core: &SoundCoreState, r: &mut RenderPriv, bus_gen: u32) -> bool {
    let sa = core.sa();
    let n = sa.frame as i64;
    let mut w = core.ring_w.load(Ordering::Relaxed);
    let mut kept = false;
    for _ in 0..RING_FRAMES {
        let level = w - core.ring_r.load(Ordering::Acquire);
        if level >= core.lead.load(Ordering::Acquire) as i64 * n {
            kept = true;
            break;
        }
        if core.primed.load(Ordering::Relaxed) && level < MIX_PASS as i64 {
            r.pend_late += 1;
        }
        let at = (w % (n * RING_FRAMES as i64)) as usize;
        // SAFETY: one frame at `at` is inside the ring, ahead of the reader by the lead's one free frame.
        unsafe { render_frame(core, r, bus_gen, sa.ring.add(at * sa.bus_ch)) };
        w += n;
        core.ring_w.store(w, Ordering::Release);
    }
    core.primed.store(true, Ordering::Release);
    kept
}

/// "CX sound render": keeps the ring its lead ahead of the callback, until the exit latch. It raises itself after the
/// first fill: RTKit's round trip can block, and OpenAL is already reading the ring.
pub(super) fn render_main() {
    let core = &CORE;
    // SAFETY: this is the render thread, and the only caller of the accessor while it runs.
    let r = unsafe { core.render() };
    let (mut raised, mut dropped) = (false, false);
    let mut behind_since = 0.0f64;
    while !core.stopped() {
        core.inside.fetch_add(1, Ordering::AcqRel);
        let kept = ring_fill(core, r, core.bus_gen.load(Ordering::Acquire));
        refl_answer(core, r);
        core.inside.fetch_sub(1, Ordering::AcqRel);
        if !raised {
            raised = true;
            // Drop the reflection hold between frames before the walk: RTKit's D-Bus round trip can block for up
            // to a second, and a scene swap during startup should not stall waiting on it.
            r.view.refl_mode = 0;
            core.refl_hold.store(false, Ordering::Release);
            let code = match thread::prio_walk(thread::audio_tiers()) {
                Some(i) => PRIO_TIER0 + i as u8,
                None => PRIO_DEFAULT,
            };
            core.render_prio.store(code, Ordering::Release);
        }
        if kept {
            behind_since = 0.0;
        } else if behind_since == 0.0 {
            behind_since = now();
        } else if !dropped && now() - behind_since > BEHIND_SECONDS {
            dropped = true;
            thread::prio_drop();
            core.render_prio.store(PRIO_GIVEN_BACK, Ordering::Release);
        }
        core.wake.wait(5);
    }
    r.view.refl_mode = 0;
    core.refl_hold.store(false, Ordering::Release);
}
