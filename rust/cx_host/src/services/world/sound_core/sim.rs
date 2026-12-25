//! The simulation ("CX sound sim"): the scene swap and its handoff with the render, occlusion, reflections and
//! pathing for every voice; and the pathing bake ("CX sound bake").

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::Ordering;

use cx_core::math::sqrt_f32;
use cx_core::services::sound_mix::{AC_MATS, MAX_DURATION, MAX_PROBES, MAX_REFL, MAX_SLOTS, SIM_LIFT, ac_tune, ipl_of, listener_frame, sim_ear};
use cx_core::services::sound_reverb::REVERB_DESIGNED;

use super::ipl::{self, Handle, IPLVector3};
use super::render::space;
use super::state::{CORE, SimPriv, SoundCoreState};
use super::{call, call_or, now};
use crate::platform::image::sleep_ms;

const SIM_PERIOD_MS: u32 = 15;
const BAKE_IDLE_MS: u32 = 250;

/// Takes every simulator-owned IR out of the render's hands, for a caller about to commit the simulator, which
/// reallocates the state those IRs live in (phonon.h). The freeze stops the next frame from picking one up, the
/// cleared params stop every frame after it, and the wait lets the render answer once the frame that may already
/// be inside the reflection effect has finished. True once the render has handed reflections back; false on timeout
/// or exit latch, leaving the freeze up so the caller defers the swap instead of committing over live IRs.
pub(super) fn refl_quiesce(core: &SoundCoreState, sp: &SimPriv) -> bool {
    {
        let mut g = core.lock();
        core.refl_freeze.store(true, Ordering::Release);
        for s in g.slots.iter_mut() {
            s.refl_idx = -1;
            s.refl = ipl::zeroed();
        }
        g.room_valid = false;
        g.room_params = ipl::zeroed();
    }
    if core.render_live.load(Ordering::Acquire) {
        core.wake.post();
    }
    let t0 = now();
    while core.refl_hold.load(Ordering::Acquire) {
        if core.stopped() {
            return false;
        }
        if now() - t0 >= sp.quiesce_sec {
            core.set_err(b"the sound render did not hand its reflections back for the scene swap");
            return false;
        }
        sleep_ms(1);
    }
    !core.stopped()
}

/// Lets the render have reflections again, on the committed scene: every effect is reset first, since each holds
/// the partitioned state of an IR that no longer exists.
pub(super) fn refl_thaw(core: &SoundCoreState) {
    let sa = core.sa();
    let ipl = core.ipl();
    for i in 0..MAX_REFL {
        call!(ipl, reflection_reset(sa.refl[i]));
        core.refl_owner[i].store(-1, Ordering::Release);
    }
    call!(ipl, reflection_reset(sa.room_refl));
    call!(ipl, mixer_reset(sa.mixer));
    let _g = core.lock();
    core.refl_freeze.store(false, Ordering::Release);
}

/// Re-queues a scene swap whose quiesce wait timed out, unless shutting down or superseded by a newer send (which
/// keeps the bake flag sticky).
fn scene_requeue(core: &SoundCoreState, verts: Vec<f32>, tris: Vec<i32>, bake: bool, mat: usize) {
    let dropped;
    {
        let mut g = core.lock();
        if core.stopped() {
            dropped = (verts, tris);
        } else if g.pend_set {
            g.pend_bake = g.pend_bake || bake;
            dropped = (verts, tris);
        } else {
            g.pend_verts = verts;
            g.pend_tris = tris;
            g.pend_bake = bake;
            g.pend_mat = mat;
            g.pend_set = true;
            dropped = (Vec::new(), Vec::new());
        }
    }
    drop(dropped);
}

/// Re-queues a finished probe batch whose quiesce wait timed out, unless shutting down, superseded, or baked for an
/// area the player has since left (`area` is the area count it was baked under).
fn probes_requeue(core: &SoundCoreState, mut done: Handle, area: u32) {
    if done.is_null() {
        return;
    }
    let keep = {
        let mut g = core.lock();
        if !core.stopped() && g.bake_done.is_null() && area == g.area_gen {
            g.bake_done = done;
            g.bake_done_gen = area;
            true
        } else {
            false
        }
    };
    if !keep {
        call!(core.ipl(), probe_batch_release(&mut done));
    }
}

/// Builds the new scene (if non-empty) and swaps it into the simulator once the render has handed reflections back.
/// True when committed and thawed; false when the quiesce timed out or the exit latch fired, leaving the old
/// scene/probes intact and the freeze set so a later tick can retry safely. `area` is the area count the geometry
/// was dequeued under, which its bake carries.
fn scene_install(
    core: &SoundCoreState,
    sp: &mut SimPriv,
    verts: &[f32],
    tris: &[i32],
    bake: bool,
    mat: usize,
    area: u32,
) -> bool {
    let sa = core.sa();
    let ipl = core.ipl();
    let (nv, nt) = (verts.len() / 3, tris.len() / 3);
    let mut scene: Handle = core::ptr::null_mut();
    let mut mesh: Handle = core::ptr::null_mut();
    let (mut lo, mut hi) = ([1e30f32; 3], [-1e30f32; 3]);
    if nv > 0 && nt > 0 {
        let mut ss: ipl::IPLSceneSettings = ipl::zeroed();
        ss.kind = ipl::SCENETYPE_DEFAULT;
        let mut v: Vec<IPLVector3> = Vec::new();
        let mut mi: Vec<i32> = Vec::new();
        // one material for the area: tiles carry no acoustic material of their own
        let a = &AC_MATS[if mat < AC_MATS.len() { mat } else { 0 }];
        let mut material =
            ipl::IPLMaterial { absorption: a.absorption, scattering: a.scattering, transmission: a.transmission };
        if v.try_reserve_exact(nv).is_ok()
            && mi.try_reserve_exact(nt).is_ok()
            && call_or!(1, ipl, scene_create(sa.ctx, &mut ss, &mut scene)) == ipl::STATUS_SUCCESS
        {
            for i in 0..nv {
                let p = ipl_of([verts[i * 3], verts[i * 3 + 1], verts[i * 3 + 2]]);
                for k in 0..3 {
                    if p[k] < lo[k] {
                        lo[k] = p[k];
                    }
                    if p[k] > hi[k] {
                        hi[k] = p[k];
                    }
                }
                v.push(IPLVector3::of(p));
            }
            mi.resize(nt, 0);
            let mut ms: ipl::IPLStaticMeshSettings = ipl::zeroed();
            ms.num_vertices = nv as i32;
            ms.num_triangles = nt as i32;
            ms.num_materials = 1;
            ms.vertices = v.as_mut_ptr();
            ms.triangles = tris.as_ptr().cast_mut();
            ms.material_indices = mi.as_mut_ptr();
            ms.materials = &mut material;
            if call_or!(1, ipl, mesh_create(scene, &mut ms, &mut mesh)) == ipl::STATUS_SUCCESS {
                call!(ipl, mesh_add(mesh, scene));
                call!(ipl, scene_commit(scene));
            } else {
                call!(ipl, scene_release(&mut scene));
                scene = core::ptr::null_mut();
            }
        } else {
            scene = core::ptr::null_mut();
        }
    }
    // UNCONDITIONALLY, and before the release below: an area change sends an empty scene first, and skipping the
    // call there left the simulator naming a scene this function then released -- the simulator's own reference is
    // the only thing that kept it alive, which is not an invariant to lean on.
    if !refl_quiesce(core, sp) {
        if !mesh.is_null() {
            call!(ipl, mesh_release(&mut mesh));
        }
        if !scene.is_null() {
            call!(ipl, scene_release(&mut scene));
        }
        return false;
    }
    // one bake per area: a re-send (late placeables) keeps the probes the first one is baking.
    // Published only after the quiesce succeeds so a deferred swap never starts a duplicate bake.
    if bake && !scene.is_null() {
        let retained = call_or!(scene, ipl, scene_retain(scene));
        let mut old = {
            let mut g = core.lock();
            let old = g.bake_scene;
            g.bake_scene = retained;
            g.bake_gen = area;
            g.bake_min = lo;
            g.bake_max = hi;
            if g.baking {
                call!(ipl, path_bake_cancel(sa.ctx));
            }
            old
        };
        if !old.is_null() {
            call!(ipl, scene_release(&mut old));
        }
    }
    call!(ipl, sim_set_scene(sa.sim, scene));
    if bake && !sp.probes.is_null() {
        call!(ipl, sim_remove_probes(sa.sim, sp.probes));
        call!(ipl, probe_batch_release(&mut sp.probes));
        sp.probes = core::ptr::null_mut();
    }
    call!(ipl, sim_commit(sa.sim));
    // the reverb-time simulator follows the same scene; it hands the render nothing, so it needs no handoff
    call!(ipl, sim_set_scene(sa.rt_sim, scene));
    call!(ipl, sim_commit(sa.rt_sim));
    if !sp.mesh.is_null() {
        call!(ipl, mesh_release(&mut sp.mesh));
    }
    if !sp.scene.is_null() {
        call!(ipl, scene_release(&mut sp.scene));
    }
    sp.scene = scene;
    sp.mesh = mesh;
    refl_thaw(core);
    let mut g = core.lock();
    g.stats.scene_tris = if scene.is_null() { 0 } else { nt as i32 };
    g.scene_mat = if scene.is_null() { 0 } else { mat };
    g.room_rt60 = None;
    if bake {
        g.stats.probes = 0;
        g.stats.bake_state = 0;
    }
    true
}

/// One simulation tick.
pub(super) fn sim_tick(core: &SoundCoreState, sp: &mut SimPriv) {
    if !core.ready.load(Ordering::Acquire) || core.stopped() {
        return;
    }
    let sa = core.sa();
    let ipl = core.ipl();
    // A prior swap froze reflections and timed out while the render still held live IRs: do not rebuild scenes,
    // re-wait, commit, or write new reflection params until the render has lowered the hold.
    if core.refl_freeze.load(Ordering::Acquire) && core.refl_hold.load(Ordering::Acquire) {
        if core.render_live.load(Ordering::Acquire) {
            core.wake.post();
        }
        return;
    }
    let t0 = now();
    let (mut cfg, lp, lat, lup, pv, pt, set, bake, mat, mut done, done_gen, area);
    {
        let mut g = core.lock();
        cfg = g.cfg;
        (cfg.duration, cfg.bounces) = ac_tune(cfg.duration, cfg.bounces, g.scene_mat);
        // walls and echoes are the character's; the render keeps the engine's listener for direction and distance
        (lp, lat, lup) = (sim_ear(g.character, g.lpos), g.lat, g.lup);
        sp.snap = g.slots;
        set = g.pend_set;
        if set {
            pv = core::mem::take(&mut g.pend_verts);
            pt = core::mem::take(&mut g.pend_tris);
            bake = g.pend_bake;
            mat = g.pend_mat;
            g.pend_set = false;
        } else {
            (pv, pt, bake, mat) = (Vec::new(), Vec::new(), false, 0);
        }
        done = g.bake_done;
        done_gen = g.bake_done_gen;
        g.bake_done = core::ptr::null_mut();
        area = g.area_gen;
    }
    // Probes baked for an area the player has left. An area edge that lands after this read comes with a bake send
    // of its own, whose install takes the live probes down, so the read needs no second look.
    if !done.is_null() && done_gen != area {
        call!(ipl, probe_batch_release(&mut done));
        done = core::ptr::null_mut();
    }
    // master off stops the feature, not just the mix: the pending scene is dropped and an installed one torn down,
    // so no Steam Audio work (and no acoustic scene) outlives the toggle (ADR 0025)
    if cfg.enabled == 0 {
        drop((pv, pt));
        if !done.is_null() {
            call!(ipl, probe_batch_release(&mut done));
        }
        if !sp.scene.is_null() {
            scene_install(core, sp, &[], &[], true, 0, area);
        } else if core.refl_freeze.load(Ordering::Acquire) && !core.stopped() {
            refl_thaw(core);
        }
        return;
    }
    if set && !scene_install(core, sp, &pv, &pt, bake, mat, area) {
        scene_requeue(core, pv, pt, bake, mat);
        probes_requeue(core, done, done_gen);
        return;
    }
    if !done.is_null() {
        if !bake && !sp.scene.is_null() && cfg.pathing != 0 {
            if !refl_quiesce(core, sp) {
                probes_requeue(core, done, done_gen);
                return;
            }
            if !sp.probes.is_null() {
                call!(ipl, sim_remove_probes(sa.sim, sp.probes));
                call!(ipl, probe_batch_release(&mut sp.probes));
            }
            sp.probes = done;
            call!(ipl, sim_add_probes(sa.sim, sp.probes));
            call!(ipl, sim_commit(sa.sim));
            refl_thaw(core);
        } else {
            call!(ipl, probe_batch_release(&mut done));
        }
    }
    if core.stopped() {
        return;
    }
    // A deferred disable-teardown may have been cancelled by re-enabling before the render answered; now that the
    // hold is down, thaw so reflections resume cleanly.
    if core.refl_freeze.load(Ordering::Acquire) {
        refl_thaw(core);
    }
    let have_scene = !sp.scene.is_null();

    // the nearest playing voices own the per-source reflection pool; the rest share the room
    let mut order = [0usize; MAX_SLOTS];
    let mut n_ord = 0;
    let mut dist = [0.0f32; MAX_SLOTS];
    for i in 0..MAX_SLOTS {
        let p = sp.snap[i].pos;
        let (dx, dy, dz) = (p[0] - lp[0], p[1] - lp[1], p[2] - lp[2]);
        dist[i] = sqrt_f32(dx * dx + dy * dy + dz * dz);
        if sp.snap[i].live() {
            order[n_ord] = i;
            n_ord += 1;
        }
    }
    for a in 1..n_ord {
        let mut b = a;
        while b > 0 && dist[order[b]] < dist[order[b - 1]] {
            order.swap(b, b - 1);
            b -= 1;
        }
    }
    let mut refl_idx = [-1i32; MAX_SLOTS];
    if cfg.reflections == 2 && have_scene {
        let mut used = [false; MAX_REFL];
        let n = if n_ord < MAX_REFL { n_ord } else { MAX_REFL };
        for &s in &order[..n] {
            let was = sp.snap[s].refl_idx;
            if was >= 0 && (was as usize) < MAX_REFL && !used[was as usize] {
                refl_idx[s] = was;
                used[was as usize] = true;
            }
        }
        for &s in &order[..n] {
            if refl_idx[s] < 0
                && let Some(free) = used.iter().position(|u| !u)
            {
                refl_idx[s] = free as i32;
                used[free] = true;
            }
        }
    }

    let listener = space(listener_frame(lp, lat, lup));
    let mut sh: ipl::IPLSimulationSharedInputs = ipl::zeroed();
    sh.listener = listener;
    sh.num_rays = cfg.rays;
    sh.num_bounces = cfg.bounces;
    sh.duration = if cfg.duration < MAX_DURATION { cfg.duration } else { MAX_DURATION };
    sh.order = sa.order;
    sh.irradiance_min_distance = 1.0;
    call!(ipl, sim_shared_inputs(sa.sim, ipl::SIM_DIRECT | ipl::SIM_REFLECTIONS | ipl::SIM_PATHING, &mut sh));
    let want_direct = have_scene && cfg.occlusion != 0;
    let mut any_path = false;
    let deviation: *mut ipl::IPLDeviationModel = &mut sp.deviation;
    let unit_source = |origin: [f32; 3]| ipl::IPLCoordinateSpace3 {
        right: IPLVector3 { x: 1.0, y: 0.0, z: 0.0 },
        up: IPLVector3 { x: 0.0, y: 1.0, z: 0.0 },
        ahead: IPLVector3 { x: 0.0, y: 0.0, z: -1.0 },
        origin: IPLVector3::of(ipl_of(origin)),
    };
    for i in 0..MAX_SLOTS {
        let sl = sp.snap[i];
        let live = sl.live();
        let mut inp: ipl::IPLSimulationInputs = ipl::zeroed();
        if live && want_direct {
            inp.flags |= ipl::SIM_DIRECT;
        }
        if live && cfg.pathing != 0 && !sp.probes.is_null() {
            inp.flags |= ipl::SIM_PATHING;
            any_path = true;
        }
        if want_direct {
            inp.direct_flags =
                ipl::DIRECTSIM_OCCLUSION | (if cfg.occlusion > 1 { ipl::DIRECTSIM_TRANSMISSION } else { 0 });
        }
        inp.source = unit_source([sl.pos[0], sl.pos[1], sl.pos[2] + SIM_LIFT]);
        inp.distance_attenuation_model.kind = ipl::DISTANCE_INVERSE;
        inp.distance_attenuation_model.min_distance = if sl.near_d > 0.0 { sl.near_d } else { 1.0 };
        inp.air_absorption_model.kind = ipl::AIRABSORPTION_DEFAULT;
        inp.occlusion_type = ipl::OCCLUSION_VOLUMETRIC;
        inp.occlusion_radius = 0.75;
        inp.num_occlusion_samples = 16;
        inp.num_transmission_rays = 3;
        inp.reverb_scale = [1.0; 3];
        inp.pathing_probes = sp.probes;
        inp.vis_radius = 0.5;
        inp.vis_threshold = 0.1;
        inp.vis_range = 20.0;
        inp.pathing_order = sa.order;
        inp.enable_validation = ipl::TRUE;
        inp.find_alternate_paths = ipl::TRUE;
        inp.deviation_model = deviation;
        call!(ipl, source_inputs(sa.src[i], ipl::SIM_DIRECT | ipl::SIM_PATHING, &mut inp));
        if refl_idx[i] >= 0 {
            inp.flags = if live { ipl::SIM_REFLECTIONS } else { 0 };
            call!(ipl, source_inputs(sa.refl_src[refl_idx[i] as usize], ipl::SIM_REFLECTIONS, &mut inp));
        }
    }
    for k in 0..MAX_REFL {
        if refl_idx.iter().any(|x| *x == k as i32) {
            continue;
        }
        let mut inp: ipl::IPLSimulationInputs = ipl::zeroed();
        inp.deviation_model = deviation;
        call!(ipl, source_inputs(sa.refl_src[k], ipl::SIM_REFLECTIONS, &mut inp));
    }
    let room_mode = (cfg.reflections == 1 || cfg.reflections == 2) && have_scene;
    let room = room_mode && n_ord > 0;
    {
        let mut inp: ipl::IPLSimulationInputs = ipl::zeroed();
        inp.flags = if room { ipl::SIM_REFLECTIONS } else { 0 };
        inp.source = unit_source(lp);
        inp.distance_attenuation_model.kind = ipl::DISTANCE_DEFAULT;
        inp.air_absorption_model.kind = ipl::AIRABSORPTION_DEFAULT;
        inp.reverb_scale = [1.0; 3];
        inp.deviation_model = deviation;
        call!(ipl, source_inputs(sa.room, ipl::SIM_REFLECTIONS, &mut inp));
    }
    // the designed reverb: how long the space around the listener rings, from the parametric simulator
    let designed = cfg.reflections == REVERB_DESIGNED && have_scene;
    {
        let mut inp: ipl::IPLSimulationInputs = ipl::zeroed();
        inp.flags = if designed && n_ord > 0 { ipl::SIM_REFLECTIONS } else { 0 };
        inp.source = unit_source(lp);
        inp.distance_attenuation_model.kind = ipl::DISTANCE_DEFAULT;
        inp.air_absorption_model.kind = ipl::AIRABSORPTION_DEFAULT;
        inp.reverb_scale = [1.0; 3];
        inp.deviation_model = deviation;
        call!(ipl, source_inputs(sa.rt_room, ipl::SIM_REFLECTIONS, &mut inp));
        // the whole decay, whatever length the convolution modes' tail is set to
        let mut rsh = sh;
        rsh.duration = MAX_DURATION;
        call!(ipl, sim_shared_inputs(sa.rt_sim, ipl::SIM_REFLECTIONS, &mut rsh));
    }
    if want_direct {
        call!(ipl, sim_run_direct(sa.sim));
    }
    let r0 = now();
    let (mut ran_refl, mut ran_path) = (false, false);
    let mut rt60 = None;
    if designed && n_ord > 0 && r0 - sp.last_rt > 0.25 {
        call!(ipl, sim_run_reflections(sa.rt_sim));
        sp.last_rt = r0;
        ran_refl = true;
        let mut out: ipl::IPLSimulationOutputs = ipl::zeroed();
        call!(ipl, source_outputs(sa.rt_room, ipl::SIM_REFLECTIONS, &mut out));
        rt60 = Some(out.reflections.reverb_times);
    }
    if (room || cfg.reflections == 2) && have_scene && n_ord > 0 && r0 - sp.last_refl > 0.25 {
        call!(ipl, sim_run_reflections(sa.sim));
        sp.last_refl = r0;
        ran_refl = true;
    }
    if any_path && r0 - sp.last_path > 0.5 {
        call!(ipl, sim_run_pathing(sa.sim));
        sp.last_path = r0;
        ran_path = true;
    }
    let refl_ms = (now() - r0) * 1000.0;

    for i in 0..MAX_SLOTS {
        if sp.snap[i].live() {
            call!(ipl, source_outputs(sa.src[i], ipl::SIM_DIRECT | ipl::SIM_PATHING, &mut sp.outs[i]));
            if refl_idx[i] >= 0 {
                call!(ipl, source_outputs(sa.refl_src[refl_idx[i] as usize], ipl::SIM_REFLECTIONS, &mut sp.outs[i]));
            }
        }
    }
    let mut room_out: ipl::IPLSimulationOutputs = ipl::zeroed();
    if room {
        call!(ipl, source_outputs(sa.room, ipl::SIM_REFLECTIONS, &mut room_out));
    }
    let ms = (now() - t0) * 1000.0;
    let mut g = core.lock();
    for i in 0..MAX_SLOTS {
        let was = sp.snap[i];
        let out = sp.outs[i];
        let sl = &mut g.slots[i];
        if was.src == 0 || sl.src != was.src || sl.start != was.start {
            continue;
        }
        sl.sim_start = sl.start;
        sl.occlusion = if want_direct { out.direct.occlusion } else { 1.0 };
        sl.transmission = out.direct.transmission;
        sl.refl_idx = refl_idx[i];
        if refl_idx[i] >= 0 {
            sl.refl = out.reflections;
        }
        sl.path_valid = cfg.pathing != 0 && !sp.probes.is_null() && !out.pathing.sh_coeffs.is_null();
        if sl.path_valid {
            sl.path_eq = out.pathing.eq_coeffs;
            // SAFETY: phonon.h: shCoeffs holds (order + 1)^2 coefficients, the simulator's until its next run.
            let sh = unsafe { core::slice::from_raw_parts(out.pathing.sh_coeffs, sa.ambi) };
            sl.path_sh[..sa.ambi].copy_from_slice(sh);
        }
    }
    // with no voice left there is nothing to trace, but the echo still rings on the last IR
    g.room_valid = room_mode && (room || g.room_valid);
    if room {
        g.room_params = room_out.reflections;
    }
    // like the room's IR, the last answer stands while nothing plays
    if !designed {
        g.room_rt60 = None;
    } else if rt60.is_some() {
        g.room_rt60 = rt60;
    }
    g.stats.sim_ms_avg += (ms as f32 - g.stats.sim_ms_avg) * 0.05;
    if ran_refl || ran_path {
        g.stats.refl_ms_avg += (refl_ms as f32 - g.stats.refl_ms_avg) * 0.2;
    }
}

/// Frees the blobs the last unref queued, with the lock let go first. Sim thread.
pub(super) fn blob_drain(core: &SoundCoreState) {
    let mut b = {
        let mut g = core.lock();
        core::mem::replace(&mut g.dead_blobs, core::ptr::null_mut())
    };
    while !b.is_null() {
        // SAFETY: a blob on the dead list was leaked from a Box and has no reference left.
        let dead = unsafe { Box::from_raw(b) };
        b = dead.next_dead;
    }
}

/// "CX sound sim": one simulation tick every 15 ms, until the exit latch. The in-core count is what the shutdown
/// waits on, so the thread is never inside Steam Audio once that returns.
pub(super) fn sim_main() {
    let core = &CORE;
    // SAFETY: this is the simulation thread, and the only caller of the accessor while it runs.
    let sp = unsafe { core.sim() };
    while !core.stopped() {
        core.inside.fetch_add(1, Ordering::AcqRel);
        blob_drain(core);
        sim_tick(core, sp);
        core.inside.fetch_sub(1, Ordering::AcqRel);
        sleep_ms(SIM_PERIOD_MS);
    }
}

unsafe extern "C" fn bake_progress(_progress: f32, _user: *mut c_void) {}

/// Hands a finished bake to the sim thread, or drops it: `ok` is whether it produced paths, `n` its probe count
/// and `area` the area count its scene was queued under. Dropped when a newer bake is already waiting, and when the
/// area has changed since -- an area edge queues no bake of its own until the new area's geometry is built, so
/// "nothing newer waits" does not mean the probes still belong to the area the listener stands in.
pub(super) fn bake_finish(core: &SoundCoreState, mut batch: Handle, ok: bool, n: i32, area: u32) {
    let mut replaced: Handle = core::ptr::null_mut();
    {
        let mut g = core.lock();
        let superseded = !g.bake_scene.is_null();
        let stale = area != g.area_gen;
        g.baking = false;
        if ok && !superseded && !stale {
            replaced = g.bake_done;
            g.bake_done = batch;
            g.bake_done_gen = area;
            batch = core::ptr::null_mut();
            g.stats.probes = n;
            g.stats.bake_state = 2;
        } else if !superseded {
            g.stats.bake_state = if !stale && n == 0 { 3 } else { 0 };
        }
    }
    if !replaced.is_null() {
        call!(core.ipl(), probe_batch_release(&mut replaced));
    }
    if !batch.is_null() {
        call!(core.ipl(), probe_batch_release(&mut batch));
    }
}

/// One bake if one is waiting: probes on a floor grid over the area, paths between every pair in sight. True when
/// it did work.
pub(super) fn bake_tick(core: &SoundCoreState) -> bool {
    if !core.ready.load(Ordering::Acquire) || core.stopped() {
        return false;
    }
    let sa = core.sa();
    let ipl = core.ipl();
    let (mut scene, lo, hi, area);
    {
        let mut g = core.lock();
        if g.bake_scene.is_null() || g.cfg.pathing == 0 || g.cfg.enabled == 0 {
            return false;
        }
        scene = core::mem::replace(&mut g.bake_scene, core::ptr::null_mut());
        (lo, hi, area) = (g.bake_min, g.bake_max, g.bake_gen);
        g.baking = true;
        g.stats.bake_state = 1;
    }
    let mut arr: Handle = core::ptr::null_mut();
    let mut batch: Handle = core::ptr::null_mut();
    let (mut ok, mut n) = (false, 0);
    if call_or!(1, ipl, probe_array_create(sa.ctx, &mut arr)) == ipl::STATUS_SUCCESS
        && call_or!(1, ipl, probe_batch_create(sa.ctx, &mut batch)) == ipl::STATUS_SUCCESS
    {
        let mut gp: ipl::IPLProbeGenerationParams = ipl::zeroed();
        gp.kind = ipl::PROBEGEN_UNIFORMFLOOR;
        // at most ~MAX_PROBES over the floor: a 32x32-tile area at 4 m is ~6400 probes, and the path bake's memory
        // and time grow with pairs in range -- an unbounded bake held gigabytes and never finished
        let floor_area = (hi[0] - lo[0]) * (hi[2] - lo[2]);
        let fit = sqrt_f32(floor_area / MAX_PROBES as f32);
        gp.spacing = if fit > 4.0 { fit } else { 4.0 };
        gp.height = 1.6;
        // the unit cube centred on the origin, scaled and moved onto the scene's bounds (+2 m of headroom)
        gp.transform[0][0] = hi[0] - lo[0] + 1.0;
        gp.transform[0][3] = (hi[0] + lo[0]) * 0.5;
        gp.transform[1][1] = hi[1] - lo[1] + 4.0;
        gp.transform[1][3] = (hi[1] + lo[1]) * 0.5 + 2.0;
        gp.transform[2][2] = hi[2] - lo[2] + 1.0;
        gp.transform[2][3] = (hi[2] + lo[2]) * 0.5;
        gp.transform[3][3] = 1.0;
        call!(ipl, probe_array_generate(arr, scene, &mut gp));
        call!(ipl, probe_batch_add_array(batch, arr));
        call!(ipl, probe_batch_commit(batch));
        n = call_or!(0, ipl, probe_batch_count(batch));
        if n > 0 {
            let mut bp: ipl::IPLPathBakeParams = ipl::zeroed();
            bp.scene = scene;
            bp.probe_batch = batch;
            bp.identifier.kind = ipl::BAKED_PATHING;
            bp.identifier.variation = ipl::BAKED_VARIATION_DYNAMIC;
            bp.num_samples = 1;
            bp.radius = 0.5;
            bp.threshold = 0.1;
            bp.vis_range = 20.0;
            bp.path_range = 30.0;
            bp.num_threads = 1;
            call!(ipl, path_bake(sa.ctx, &mut bp, Some(bake_progress), core::ptr::null_mut()));
            ok = true;
        }
    }
    if !arr.is_null() {
        call!(ipl, probe_array_release(&mut arr));
    }
    call!(ipl, scene_release(&mut scene));
    bake_finish(core, batch, ok, n, area);
    true
}

/// "CX sound bake": one bake pass at a time, idling a quarter second between looks, until the exit latch.
pub(super) fn bake_main() {
    let core = &CORE;
    while !core.stopped() {
        core.inside.fetch_add(1, Ordering::AcqRel);
        let did = bake_tick(core);
        core.inside.fetch_sub(1, Ordering::AcqRel);
        if !did {
            sleep_ms(BAKE_IDLE_MS);
        }
    }
}
