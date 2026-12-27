//! The core's entry points, in the shape the host service's dispatch table (`CxAudioApi`) takes them. Main
//! thread unless said otherwise.

use alloc::vec::Vec;
use core::ffi::{CStr, c_void};
use core::sync::atomic::Ordering;

use cx_core::services::sound::{CxaConfig, CxaMeta, CxaStats};
use cx_core::services::sound_mix::{AC_MATS, MAX_SLOTS, clampf};
use cx_core::services::sound_presets::preset_row;

use super::al::{self, AlFns};
use super::device::{al_current, bus_open, fx_apply, fx_tick, ring_fit, uw_apply_al};
use super::ipl::IplFns;
use super::shims;
use super::sim::{bake_main, sim_main};
use super::state::{CORE, PRIO_DEFAULT, PRIO_GIVEN_BACK, PRIO_NOT_STARTED, PRIO_TIER0};
use super::{call, call_or};
use crate::platform::image::sleep_ms;
use crate::platform::thread;
use crate::services::world::sound::CxAudioApi;

const SHUTDOWN_WAIT_MS: u32 = 500;

/// The dispatch table over this module.
pub fn table() -> CxAudioApi {
    CxAudioApi {
        shim: Some(shim),
        set_original: Some(set_original),
        config: Some(config),
        device: Some(device),
        test_tone: Some(test_tone),
        music: Some(music),
        rain: Some(rain),
        underwater: Some(underwater),
        al_live: Some(al_live),
        shutdown: Some(shutdown),
        resampler: Some(resampler),
        attach: Some(attach),
        tick: Some(tick),
        begin3d: Some(begin3d),
        end3d: Some(end3d),
        move_src: Some(move_src),
        character: Some(character),
        environment: Some(environment),
        preset_row: Some(preset_row_of),
        scene: Some(scene),
        stats: Some(stats),
        error: Some(error),
        describe: Some(describe),
        render_priority: Some(render_priority),
        ready: Some(ready),
    }
}

/// Resolves every Steam Audio and OpenAL entry point the core calls from the two loaded libraries. 0 on success;
/// else the 1-based index of the first missing one (Steam Audio's first, then OpenAL's), with the error set.
///
/// # Safety
/// `phonon` and `openal` are live loader handles (or null), and no hook is armed nor thread of the core started.
pub unsafe fn bind(phonon: *mut c_void, openal: *mut c_void) -> i32 {
    let core = &CORE;
    // SAFETY: the caller's contract.
    let (ipl, al) = unsafe { (core.ipl_mut(), core.al_mut()) };
    let missing = |lib: &[u8], name: &CStr| {
        let mut e = core.err.lock();
        e.set(lib);
        e.push(b" lacks ");
        e.push(name.to_bytes());
    };
    // SAFETY: the caller's contract.
    if let Err(i) = unsafe { ipl.bind(phonon) } {
        missing(b"phonon", IplFns::NAMES[i]);
        return i as i32 + 1;
    }
    // SAFETY: the caller's contract.
    if let Err(i) = unsafe { al.bind(openal) } {
        missing(b"OpenAL", AlFns::NAMES[i]);
        return (IplFns::NAMES.len() + i) as i32 + 1;
    }
    0
}

/// OpenAL's entry points, empty until [`bind`].
pub fn al_fns() -> &'static AlFns {
    CORE.al()
}

/// Starts "CX sound sim" and "CX sound bake". False when the OS refused a thread.
pub fn start_workers() -> bool {
    thread::spawn_detached(b"CX sound sim\0", sim_main) && thread::spawn_detached(b"CX sound bake\0", bake_main)
}

/// The shim that stands in for OpenAL export `which` (SH_* order); 0 for an unknown one.
unsafe extern "C" fn shim(which: i32) -> isize {
    (match which as usize {
        al::SH_BUFFER_DATA => shims::sh_buffer_data as *const () as usize,
        al::SH_DELETE_BUFFERS => shims::sh_delete_buffers as *const () as usize,
        al::SH_SOURCEF => shims::sh_sourcef as *const () as usize,
        al::SH_SOURCE_PLAY => shims::sh_source_play as *const () as usize,
        al::SH_SOURCE_STOP => shims::sh_source_stop as *const () as usize,
        al::SH_SOURCE_PAUSE => shims::sh_source_pause as *const () as usize,
        al::SH_DELETE_SOURCES => shims::sh_delete_sources as *const () as usize,
        al::SH_LISTENERFV => shims::sh_listenerfv as *const () as usize,
        al::SH_CREATE_CONTEXT => shims::sh_create_context as *const () as usize,
        al::SH_MAKE_CONTEXT_CURRENT => shims::sh_make_context_current as *const () as usize,
        _ => 0,
    }) as isize
}

/// Where funchook put the original of export `which`.
unsafe extern "C" fn set_original(which: i32, fn_ptr: isize) {
    if which >= 0 && (which as usize) < al::SH_COUNT {
        CORE.orig[which as usize].store(fn_ptr as *mut c_void, Ordering::Release);
    }
}

/// The knobs. Live, except what the first bus fixed (binaural vs panning, the ambisonic order).
unsafe extern "C" fn config(c: *const CxaConfig) {
    let core = &CORE;
    if c.is_null() || core.stopped() {
        return;
    }
    // SAFETY: the host passes its own config.
    let c = unsafe { *c };
    let mut back = [(0u32, 0.0f32); MAX_SLOTS];
    let mut n = 0;
    {
        let mut g = core.lock();
        let off = g.cfg.enabled != 0 && c.enabled == 0;
        g.cfg = c;
        core.enabled.store(c.enabled != 0, Ordering::Release);
        // switched off live: every voice this path owns goes back to OpenAL at the engine's gain, and plays on
        // vanilla
        if off {
            for i in 0..MAX_SLOTS {
                if g.slots[i].src != 0 {
                    back[n] = (g.slots[i].src, g.slots[i].gain);
                    n += 1;
                    let b = g.slots[i].blob;
                    g.blob_unref(b);
                    g.slots[i].blob = core::ptr::null_mut();
                    g.slots[i].src = 0;
                    g.slots[i].stopped = true;
                }
            }
        }
    }
    // SAFETY: the export's own signature.
    let sourcef = unsafe { core.original::<al::SourcefFn>(al::SH_SOURCEF) };
    for &(src, gain) in &back[..n] {
        if let Some(f) = sourcef {
            // SAFETY: the original alSourcef.
            unsafe {
                f(src, al::AL_GAIN, gain);
                f(src, al::AL_PITCH, 1.0);
            }
        }
        core.lock().uw_track_src(src);
    }
    // SAFETY: main thread; the only reference in this call.
    fx_apply(core, unsafe { core.main() });
    uw_apply_al(core);
}

/// The resampler OpenAL uses for the sources it still plays, by its exact AL_RESAMPLER_NAME_SOFT; "" = OpenAL's
/// default. Returns the index chosen, -1 for the default, -2 when the name is not offered (the default stays).
/// Needs a current context.
unsafe extern "C" fn resampler(name: *const u8) -> i32 {
    let core = &CORE;
    let al = core.al();
    core.resampler.store(-1, Ordering::Release);
    // SAFETY: a non-null name is NUL-terminated.
    if name.is_null() || unsafe { *name } == 0 || core.stopped() || al_current(core).is_null() {
        return -1;
    }
    let Some(get_stringi) = al.get_stringi else { return -1 };
    // SAFETY: as above.
    let want = unsafe { CStr::from_ptr(name.cast()) };
    let n = call_or!(0, al, get_integer(al::AL_NUM_RESAMPLERS_SOFT));
    for i in 0..n {
        // SAFETY: an index below AL_NUM_RESAMPLERS_SOFT.
        let r = unsafe { get_stringi(al::AL_RESAMPLER_NAME_SOFT, i) };
        // SAFETY: OpenAL's strings are NUL-terminated.
        if !r.is_null() && unsafe { CStr::from_ptr(r) } == want {
            core.resampler.store(i, Ordering::Release);
            return i;
        }
    }
    -2
}

/// Opens the bus on the context the engine already made current -- the one the makeCurrent hook missed when the
/// engine's sound init ran before the hooks were in.
unsafe extern "C" fn attach() {
    let core = &CORE;
    if core.enabled.load(Ordering::Acquire) && !core.stopped() {
        let ctx = al_current(core);
        // SAFETY: main thread; the only reference in this call.
        bus_open(core, unsafe { core.main() }, ctx);
    }
}

/// Once a frame: what the core does on the main thread without being asked (the designed reverb following the
/// simulated space).
unsafe extern "C" fn tick() {
    let core = &CORE;
    if !core.stopped() && !al_current(core).is_null() {
        // SAFETY: main thread; the only reference in this call.
        fx_tick(core, unsafe { core.main() });
    }
}

/// The speaker layout asked of OpenAL by channel count; 0 = what the system reports.
fn output_mode(channels: i32) -> i32 {
    match channels {
        2 => al::ALC_STEREO_BASIC_SOFT,
        4 => al::ALC_QUAD_SOFT,
        6 => al::ALC_SURROUND_5_1_SOFT,
        8 => al::ALC_SURROUND_7_1_SOFT,
        _ => al::ALC_ANY_SOFT,
    }
}

/// Device-level choices: taken by the next context the engine makes, and by the live device through
/// alcResetDeviceSOFT when they changed; the listener gain whenever a context exists. `channels`: the speaker
/// layout (0 = the system's); the bus fixes its own at the first open.
unsafe extern "C" fn device(hrtf: i32, limiter: i32, master: f32, channels: i32) {
    let core = &CORE;
    if core.stopped() {
        return;
    }
    let al = core.al();
    // SAFETY: main thread; the only reference in this call.
    let m = unsafe { core.main() };
    let h = if hrtf < 0 {
        al::ALC_DONT_CARE_SOFT
    } else if hrtf != 0 {
        al::ALC_TRUE
    } else {
        al::ALC_FALSE
    };
    let l = if limiter != 0 { al::ALC_TRUE } else { al::ALC_FALSE };
    let mode = output_mode(channels);
    let changed = h != m.dev_hrtf || l != m.dev_limiter || mode != m.dev_mode;
    (m.dev_hrtf, m.dev_limiter, m.dev_mode, m.dev_master) = (h, l, mode, master);
    let live = !al_current(core).is_null();
    if changed && live && !m.bus_dev.is_null() && al.alc_reset_device.is_some() {
        let a = [al::ALC_HRTF_SOFT, h, al::ALC_OUTPUT_LIMITER_SOFT, l, al::ALC_OUTPUT_MODE_SOFT, mode, 0];
        call!(al, alc_reset_device(m.bus_dev, a.as_ptr()));
        ring_fit(core, m.bus_dev);
    }
    if live {
        call!(al, listenerf(al::AL_GAIN, master));
    }
}

/// The speaker test: a burst from ahead, right, behind and left of the listener. 0 when no bus plays it.
unsafe extern "C" fn test_tone() -> i32 {
    let core = &CORE;
    if core.stopped() {
        return 0;
    }
    let mut g = core.lock();
    let ok = g.stats.bus_open != 0 && g.cfg.enabled != 0;
    if ok {
        g.test_req = true;
    }
    ok as i32
}

/// 1 while OpenAL has a current context AND CX's audio has not been stood down: the engine's stream calls check AL
/// errors, and every one made after the engine drops its context at exit logs AL_INVALID_OPERATION.
unsafe extern "C" fn al_live() -> i32 {
    let core = &CORE;
    (!core.stopped() && !al_current(core).is_null()) as i32
}

/// The engine is tearing its sound down (CExoSoundInternal::ShutDown, before alcDestroyContext): CX's audio stands
/// down for good. Latches every entry point off, cancels a running path bake and waits, bounded, for CX's own
/// threads to leave the core -- so nothing of ours is inside Steam Audio or OpenAL while the process finalizes. 1
/// when they all left, 0 when the wait ran out. Once.
unsafe extern "C" fn shutdown() -> i32 {
    let core = &CORE;
    core.stop.store(true, Ordering::Release);
    {
        let g = core.lock();
        let ctx = core.sa().ctx;
        if g.baking && !ctx.is_null() {
            call!(core.ipl(), path_bake_cancel(ctx));
        }
    }
    if core.render_live.load(Ordering::Acquire) {
        core.wake.post();
    }
    let mut waited = 0;
    while waited < SHUTDOWN_WAIT_MS && core.inside.load(Ordering::Acquire) > 0 {
        sleep_ms(1);
        waited += 1;
    }
    (core.inside.load(Ordering::Acquire) == 0) as i32
}

/// The area music's audible level (0 silent .. 1 full), for the ambience duck. Per frame.
unsafe extern "C" fn music(level: f32) {
    let core = &CORE;
    if !core.stopped() {
        core.lock().music = clampf(level, 0.0, 1.0);
    }
}

/// The reverb's wet scale while it rains (1 dry .. 0): rain soaks up echoes. On change.
unsafe extern "C" fn rain(wet: f32) {
    let core = &CORE;
    if core.stopped() {
        return;
    }
    core.lock().rain = clampf(wet, 0.0, 1.0);
    // SAFETY: main thread; the only reference in this call.
    fx_apply(core, unsafe { core.main() });
}

/// Underwater camera dulling (0 dry .. 1 submerged): low-passes the Steam Audio bus and every non-music OpenAL
/// source (the active and crossfading ambient beds included), music untouched.
unsafe extern "C" fn underwater(muffle: f32, music_src0: u32, music_src1: u32, amb_src0: u32, amb_src1: u32) {
    let core = &CORE;
    if core.stopped() {
        return;
    }
    {
        let mut g = core.lock();
        g.underwater = clampf(muffle, 0.0, 1.0);
        g.music_src = [music_src0, music_src1];
        g.uw_track_src(amb_src0);
        g.uw_track_src(amb_src1);
    }
    uw_apply_al(core);
}

/// The engine's 3D start, bracketed by the PlaySourceOn3DVoice hook on the thread that makes it.
unsafe extern "C" fn begin3d(m: *const CxaMeta) {
    let core = &CORE;
    if !m.is_null() && !core.stopped() {
        // SAFETY: the hook passes its own meta.
        core.pending_begin(unsafe { &*m });
    }
}

unsafe extern "C" fn end3d() {
    CORE.pending_end();
}

/// CExoSoundSourceInternal::SetPosition for a playing 3D voice: the world position, not the z-negated one the
/// engine forwards to AL on this path.
unsafe extern "C" fn move_src(src: u32, x: f32, y: f32, z: f32) {
    let core = &CORE;
    if core.stopped() {
        return;
    }
    let mut g = core.lock();
    if let Some(i) = g.slot_of(src) {
        g.slots[i].pos = [x, y, z];
    }
}

/// The player character's position (3 floats, its feet), or null while there is none: where the simulation listens
/// from. Per frame.
unsafe extern "C" fn character(pos: *const f32) {
    let core = &CORE;
    if core.stopped() {
        return;
    }
    // SAFETY: a non-null `pos` carries 3 floats.
    let p = (!pos.is_null()).then(|| unsafe { [*pos, *pos.add(1), *pos.add(2)] });
    core.lock().character = p;
}

/// soundeax.2da's row for the area (CExoSound::SetEnvironment); -1 clears.
unsafe extern "C" fn environment(row: i32) {
    let core = &CORE;
    if core.stopped() {
        return;
    }
    // SAFETY: main thread; the only reference in this call.
    let m = unsafe { core.main() };
    m.env_row = row;
    fx_apply(core, m);
}

unsafe extern "C" fn preset_row_of(label: *const u8) -> i32 {
    if label.is_null() {
        return -1;
    }
    // SAFETY: a non-null label is NUL-terminated.
    preset_row(unsafe { CStr::from_ptr(label.cast()) }.to_bytes())
}

/// The area's static geometry, NWN world space, copied. The sim thread swaps it in at its next tick; 0 triangles
/// clears the scene. `bake`: the area's first send, which (re)starts the pathing bake.
unsafe extern "C" fn scene(verts: *const f32, nv: i32, tris: *const i32, nt: i32, bake: i32, material: i32) -> i32 {
    let core = &CORE;
    if core.stopped() {
        return 0;
    }
    let (mut v, mut t): (Vec<f32>, Vec<i32>) = (Vec::new(), Vec::new());
    if nv > 0 && nt > 0 && !verts.is_null() && !tris.is_null() {
        let (nvf, nti) = (nv as usize * 3, nt as usize * 3);
        if v.try_reserve_exact(nvf).is_err() || t.try_reserve_exact(nti).is_err() {
            return 0;
        }
        // SAFETY: the host passes nv vertices of 3 floats and nt triangles of 3 indices.
        unsafe {
            v.extend_from_slice(core::slice::from_raw_parts(verts, nvf));
            t.extend_from_slice(core::slice::from_raw_parts(tris, nti));
        }
    }
    let bake = bake != 0;
    let old = {
        let mut g = core.lock();
        // bake is sticky while a set waits: a send that overtakes the area edge's must not swallow the edge's probe
        // teardown, or the new area paths through the last one's probes
        g.pend_bake = if g.pend_set { g.pend_bake || bake } else { bake };
        if bake {
            g.area_gen = g.area_gen.wrapping_add(1);
        }
        let old = (core::mem::replace(&mut g.pend_verts, v), core::mem::replace(&mut g.pend_tris, t));
        g.pend_set = true;
        g.pend_mat = if material >= 0 && (material as usize) < AC_MATS.len() { material as usize } else { 0 };
        old
    };
    drop(old);
    1
}

unsafe extern "C" fn stats(out: *mut CxaStats) {
    let core = &CORE;
    if out.is_null() {
        return;
    }
    let mut s = {
        let mut g = core.lock();
        let s = g.stats;
        g.stats.render_ms_max = 0.0;
        g.stats.capture_ms_max = 0.0;
        s
    };
    s.ring_low = core.ring_low.swap(i32::MAX, Ordering::AcqRel);
    s.ring_lead = core.lead.load(Ordering::Acquire);
    s.underruns = core.underruns.load(Ordering::Acquire);
    // SAFETY: the host passes a writable CxaStats.
    unsafe { *out = s };
}

/// Copies `text` into `buf` as a C string, cut to fit; the length written, without the terminator.
unsafe fn put_text(buf: *mut u8, len: i32, text: &[u8]) -> i32 {
    if buf.is_null() || len <= 0 {
        return 0;
    }
    let n = if text.len() < len as usize - 1 { text.len() } else { len as usize - 1 };
    // SAFETY: the caller's buffer holds len bytes, and n + 1 <= len.
    unsafe {
        core::ptr::copy_nonoverlapping(text.as_ptr(), buf, n);
        *buf.add(n) = 0;
    }
    n as i32
}

unsafe extern "C" fn error(buf: *mut u8, len: i32) -> i32 {
    let e = *CORE.err.lock();
    // SAFETY: the caller's buffer.
    unsafe { put_text(buf, len, e.bytes()) }
}

/// What the OS granted the render thread, for the [sound] line.
unsafe extern "C" fn render_priority(buf: *mut u8, len: i32) -> i32 {
    let text: &[u8] = match CORE.render_prio.load(Ordering::Acquire) {
        PRIO_NOT_STARTED => b"not started",
        PRIO_DEFAULT => b"default priority (the OS refused every raise)",
        PRIO_GIVEN_BACK => b"default priority (raise given back: the render fell behind real time)",
        code => thread::audio_tiers().get((code - PRIO_TIER0) as usize).map_or(b"?", |t| t.name.as_bytes()),
    };
    // SAFETY: the caller's buffer.
    unsafe { put_text(buf, len, text) }
}

unsafe extern "C" fn ready() -> i32 {
    (!CORE.stopped() && CORE.ready.load(Ordering::Acquire)) as i32
}

/// What OpenAL says it is, filled when the bus opens; "" before.
unsafe extern "C" fn describe(buf: *mut u8, len: i32) -> i32 {
    // SAFETY: main thread; the only reference in this call. The caller's buffer.
    unsafe { put_text(buf, len, CORE.main().describe.bytes()) }
}
