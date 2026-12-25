//! The core driven headless: Steam Audio replaced by counting stand-ins, OpenAL absent.

#[cfg(test)]
mod cases {
    use core::ffi::c_void;
    use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, Ordering};

    use cx_core::services::sound::CxaStats;
    use cx_core::services::sound_mix::{CAT_AMBIENT, MAX_REFL, PcmFormat, RING_FRAMES, decode_pcm, rel_dir};

    use super::super::al;
    use super::super::api;
    use super::super::device::listener_seed;
    use super::super::ipl::{self, Handle, IPLAudioBuffer, IPLReflectionEffectParams, IPLSimulationOutputs};
    use super::super::render::{bus_callback, refl_answer, render_frame, render_take, ring_fill};
    use super::super::sim::{bake_finish, bake_tick, blob_drain, refl_quiesce, sim_tick};
    use super::super::state::{Blob, Buf, CORE, RenderPriv, SimPriv, Slot};
    use crate::platform::sync::SpinMutex;
    use crate::services::world::sound::CxAudioApi;

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());

    const FRAME: usize = 512;
    const BUS_CH: usize = 2;
    /// The reverb-time simulator and its source, as the stand-ins tell them from the main simulator's.
    const RT_SIM: usize = 0x51;
    const RT_ROOM: usize = 0x52;
    /// The main simulator's listener-centred source.
    const ROOM: usize = 0x53;
    /// What the stand-in reverb-time simulation answers (seconds; low, mid, high).
    const RT60: [f32; 3] = [1.8, 1.5, 0.9];

    /// What the stand-ins counted.
    struct FakeIplState {
        direct: AtomicI32,
        binaural: AtomicI32,
        binaural_tail: AtomicI32,
        refl_apply: AtomicI32,
        refl_tail: AtomicI32,
        tails_left: AtomicI32,
        interp: AtomicI32,
        refl_reset: AtomicI32,
        mixer_reset: AtomicI32,
        sim_set_scene: AtomicI32,
        sim_commit: AtomicI32,
        sim_add_probes: AtomicI32,
        sim_remove_probes: AtomicI32,
        scene_create: AtomicI32,
        scene_release: AtomicI32,
        mesh_create: AtomicI32,
        mesh_release: AtomicI32,
        probe_release: AtomicI32,
        rt_set_scene: AtomicI32,
        rt_commit: AtomicI32,
        rt_run: AtomicI32,
        last_added_probes: AtomicPtr<c_void>,
        /// OpenAL's stand-ins: the last float each EAX reverb property got (by its AL_EAXREVERB_* number), the
        /// slot the bus last sent to (-1: never set) and that slot's gain, and whether the listener reads back as
        /// OpenAL's untouched default.
        effect_f: [AtomicU32; 0x18],
        send_slot: AtomicI32,
        slot_gain: AtomicU32,
        listener_default: AtomicBool,
        /// Where the simulators last listened from, and where the room's source last stood (Steam Audio's axes).
        ear: [AtomicU32; 3],
        room_at: [AtomicU32; 3],
    }

    static FAKE: FakeIplState = FakeIplState {
        direct: AtomicI32::new(0),
        binaural: AtomicI32::new(0),
        binaural_tail: AtomicI32::new(0),
        refl_apply: AtomicI32::new(0),
        refl_tail: AtomicI32::new(0),
        tails_left: AtomicI32::new(0),
        interp: AtomicI32::new(0),
        refl_reset: AtomicI32::new(0),
        mixer_reset: AtomicI32::new(0),
        sim_set_scene: AtomicI32::new(0),
        sim_commit: AtomicI32::new(0),
        sim_add_probes: AtomicI32::new(0),
        sim_remove_probes: AtomicI32::new(0),
        scene_create: AtomicI32::new(0),
        scene_release: AtomicI32::new(0),
        mesh_create: AtomicI32::new(0),
        mesh_release: AtomicI32::new(0),
        probe_release: AtomicI32::new(0),
        rt_set_scene: AtomicI32::new(0),
        rt_commit: AtomicI32::new(0),
        rt_run: AtomicI32::new(0),
        last_added_probes: AtomicPtr::new(core::ptr::null_mut()),
        effect_f: [const { AtomicU32::new(0) }; 0x18],
        send_slot: AtomicI32::new(-1),
        slot_gain: AtomicU32::new(0),
        listener_default: AtomicBool::new(false),
        ear: [const { AtomicU32::new(0) }; 3],
        room_at: [const { AtomicU32::new(0) }; 3],
    };

    fn n(c: &AtomicI32) -> i32 {
        c.load(Ordering::SeqCst)
    }

    fn bump(c: &AtomicI32) -> i32 {
        c.fetch_add(1, Ordering::SeqCst) + 1
    }

    type Ab = *mut IPLAudioBuffer;

    unsafe extern "C" fn fake_direct(_: Handle, _: *mut ipl::IPLDirectEffectParams, _: Ab, _: Ab) -> i32 {
        bump(&FAKE.direct);
        ipl::TAIL_COMPLETE
    }
    unsafe extern "C" fn fake_binaural(_: Handle, p: *mut ipl::IPLBinauralEffectParams, _: Ab, _: Ab) -> i32 {
        bump(&FAKE.binaural);
        // SAFETY: the render passes its own params.
        FAKE.interp.store(unsafe { (*p).interpolation }, Ordering::SeqCst);
        ipl::TAIL_REMAINING
    }
    unsafe extern "C" fn fake_binaural_tail(_: Handle, _: Ab) -> i32 {
        bump(&FAKE.binaural_tail);
        if FAKE.tails_left.fetch_sub(1, Ordering::SeqCst) - 1 > 0 { ipl::TAIL_REMAINING } else { ipl::TAIL_COMPLETE }
    }
    unsafe extern "C" fn fake_refl(_: Handle, _: *mut IPLReflectionEffectParams, _: Ab, _: Ab, _: Handle) -> i32 {
        bump(&FAKE.refl_apply);
        ipl::TAIL_REMAINING
    }
    unsafe extern "C" fn fake_refl_tail(_: Handle, _: Ab, _: Handle) -> i32 {
        if bump(&FAKE.refl_tail) < 3 { ipl::TAIL_REMAINING } else { ipl::TAIL_COMPLETE }
    }
    unsafe extern "C" fn fake_mixer(_: Handle, _: *mut IPLReflectionEffectParams, _: Ab) -> i32 {
        ipl::TAIL_COMPLETE
    }
    unsafe extern "C" fn fake_decode(_: Handle, _: *mut ipl::IPLAmbisonicsDecodeEffectParams, _: Ab, _: Ab) -> i32 {
        ipl::TAIL_COMPLETE
    }
    unsafe extern "C" fn fake_reset_refl(_: Handle) {
        bump(&FAKE.refl_reset);
    }
    unsafe extern "C" fn fake_reset_mixer(_: Handle) {
        bump(&FAKE.mixer_reset);
    }
    unsafe extern "C" fn fake_outputs(source: Handle, _: i32, o: *mut IPLSimulationOutputs) {
        // SAFETY: the simulation passes its own outputs.
        unsafe {
            if source as usize == RT_ROOM {
                (*o).reflections.reverb_times = RT60;
            } else {
                (*o).reflections.ir = 9 as Handle;
            }
        }
    }
    unsafe extern "C" fn fake_run_reflections(sim: Handle) {
        if sim as usize == RT_SIM {
            bump(&FAKE.rt_run);
        }
    }
    fn put(at: &[AtomicU32; 3], v: ipl::IPLVector3) {
        for (a, x) in at.iter().zip([v.x, v.y, v.z]) {
            a.store(x.to_bits(), Ordering::SeqCst);
        }
    }
    fn got(at: &[AtomicU32; 3]) -> [f32; 3] {
        core::array::from_fn(|i| f32::from_bits(at[i].load(Ordering::SeqCst)))
    }
    unsafe extern "C" fn fake_shared_inputs(_: Handle, _: i32, p: *mut ipl::IPLSimulationSharedInputs) {
        // SAFETY: the simulation passes its own inputs.
        put(&FAKE.ear, unsafe { (*p).listener.origin });
    }
    unsafe extern "C" fn fake_source_inputs(source: Handle, _: i32, p: *mut ipl::IPLSimulationInputs) {
        if source as usize == ROOM {
            // SAFETY: as above.
            put(&FAKE.room_at, unsafe { (*p).source.origin });
        }
    }
    unsafe extern "C" fn fake_scene_create(_: Handle, _: *mut ipl::IPLSceneSettings, out: *mut Handle) -> i32 {
        // SAFETY: the simulation passes its own handle slot.
        unsafe { *out = (0x100 + bump(&FAKE.scene_create)) as usize as Handle };
        ipl::STATUS_SUCCESS
    }
    unsafe extern "C" fn fake_scene_retain(sc: Handle) -> Handle {
        sc
    }
    unsafe extern "C" fn fake_release(count: &AtomicI32, h: *mut Handle) {
        // SAFETY: a release takes the address of the caller's handle.
        unsafe {
            if !h.is_null() && !(*h).is_null() {
                bump(count);
                *h = core::ptr::null_mut();
            }
        }
    }
    unsafe extern "C" fn fake_scene_release(sc: *mut Handle) {
        // SAFETY: as fake_release.
        unsafe { fake_release(&FAKE.scene_release, sc) }
    }
    unsafe extern "C" fn fake_mesh_create(_: Handle, _: *mut ipl::IPLStaticMeshSettings, out: *mut Handle) -> i32 {
        // SAFETY: as fake_scene_create.
        unsafe { *out = (0x200 + bump(&FAKE.mesh_create)) as usize as Handle };
        ipl::STATUS_SUCCESS
    }
    unsafe extern "C" fn fake_mesh_release(m: *mut Handle) {
        // SAFETY: as fake_release.
        unsafe { fake_release(&FAKE.mesh_release, m) }
    }
    unsafe extern "C" fn fake_sim_set_scene(sim: Handle, _: Handle) {
        bump(if sim as usize == RT_SIM { &FAKE.rt_set_scene } else { &FAKE.sim_set_scene });
    }
    unsafe extern "C" fn fake_sim_commit(sim: Handle) {
        bump(if sim as usize == RT_SIM { &FAKE.rt_commit } else { &FAKE.sim_commit });
    }
    unsafe extern "C" fn fake_sim_add_probes(_: Handle, pb: Handle) {
        bump(&FAKE.sim_add_probes);
        FAKE.last_added_probes.store(pb, Ordering::SeqCst);
    }
    unsafe extern "C" fn fake_sim_remove_probes(_: Handle, _: Handle) {
        bump(&FAKE.sim_remove_probes);
    }
    unsafe extern "C" fn fake_probe_release(pb: *mut Handle) {
        // SAFETY: as fake_release.
        unsafe { fake_release(&FAKE.probe_release, pb) }
    }

    unsafe extern "C" fn fake_current_context() -> Handle {
        1 as Handle
    }
    unsafe extern "C" fn fake_effecti(_: u32, _: i32, _: i32) {}
    unsafe extern "C" fn fake_effectf(_: u32, param: i32, value: f32) {
        FAKE.effect_f[param as usize].store(value.to_bits(), Ordering::SeqCst);
    }
    unsafe extern "C" fn fake_effectfv(_: u32, _: i32, _: *const f32) {}
    unsafe extern "C" fn fake_effect_sloti(_: u32, _: i32, _: i32) {}
    unsafe extern "C" fn fake_effect_slotf(_: u32, _: i32, value: f32) {
        FAKE.slot_gain.store(value.to_bits(), Ordering::SeqCst);
    }
    unsafe extern "C" fn fake_source3i(_: u32, _: i32, slot: i32, _: i32, _: i32) {
        FAKE.send_slot.store(slot, Ordering::SeqCst);
    }
    unsafe extern "C" fn fake_get_listenerfv(param: i32, out: *mut f32) {
        let orientation: [f32; 6] = if FAKE.listener_default.load(Ordering::SeqCst) {
            [0.0, 0.0, -1.0, 0.0, 1.0, 0.0]
        } else {
            [0.0, -1.0, 0.0, 0.0, 0.0, 1.0]
        };
        // SAFETY: the core passes 6 floats for the orientation and 3 for the position.
        unsafe {
            if param == al::AL_ORIENTATION {
                core::ptr::copy_nonoverlapping(orientation.as_ptr(), out, 6);
            } else {
                core::ptr::copy_nonoverlapping([3.0f32, 4.0, 5.0].as_ptr(), out, 3);
            }
        }
    }

    /// OpenAL's effect entry points on the stand-ins, with a slot, an effect and a bus source to act on.
    fn al_up() {
        for f in &FAKE.effect_f {
            f.store(0, Ordering::SeqCst);
        }
        FAKE.send_slot.store(-1, Ordering::SeqCst);
        FAKE.slot_gain.store(0, Ordering::SeqCst);
        // SAFETY: the test lock is held and no thread of the core runs; this thread stands in for the main thread.
        unsafe {
            let a = CORE.al_mut();
            a.alc_get_current_context = Some(fake_current_context);
            a.effecti = Some(fake_effecti);
            a.effectf = Some(fake_effectf);
            a.effectfv = Some(fake_effectfv);
            a.effect_sloti = Some(fake_effect_sloti);
            a.effect_slotf = Some(fake_effect_slotf);
            a.source3i = Some(fake_source3i);
            (CORE.main().fx_slot, CORE.main().fx_effect) = (3, 4);
        }
        CORE.lock().bus_src = 9;
    }

    fn effect_f(param: i32) -> f32 {
        f32::from_bits(FAKE.effect_f[param as usize].load(Ordering::SeqCst))
    }

    /// The core on the stand-ins for one test, and back to a fresh boot when it ends.
    struct Up {
        api: CxAudioApi,
        _lock: crate::platform::sync::SpinGuard<'static, ()>,
    }

    impl Drop for Up {
        fn drop(&mut self) {
            CORE.reset_for_test();
        }
    }

    /// The render's and the simulation's halves. A test is one thread standing in for both, and never holds two
    /// references from one accessor at once.
    fn r() -> &'static mut RenderPriv {
        // SAFETY: see above.
        unsafe { CORE.render() }
    }
    fn sp() -> &'static mut SimPriv {
        // SAFETY: see above.
        unsafe { CORE.sim() }
    }

    /// Stands the render up on the stand-ins: a mono voice and reflection path, a stereo HRTF bus.
    fn up() -> Up {
        let lock = TEST_LOCK.lock();
        CORE.reset_for_test();
        for c in [
            &FAKE.direct,
            &FAKE.binaural,
            &FAKE.binaural_tail,
            &FAKE.refl_apply,
            &FAKE.refl_tail,
            &FAKE.tails_left,
            &FAKE.interp,
            &FAKE.refl_reset,
            &FAKE.mixer_reset,
            &FAKE.sim_set_scene,
            &FAKE.sim_commit,
            &FAKE.sim_add_probes,
            &FAKE.sim_remove_probes,
            &FAKE.scene_create,
            &FAKE.scene_release,
            &FAKE.mesh_create,
            &FAKE.mesh_release,
            &FAKE.probe_release,
            &FAKE.rt_set_scene,
            &FAKE.rt_commit,
            &FAKE.rt_run,
        ] {
            c.store(0, Ordering::SeqCst);
        }
        FAKE.last_added_probes.store(core::ptr::null_mut(), Ordering::SeqCst);
        // SAFETY: the test lock is held and no thread of the core runs.
        unsafe {
            let s = CORE.sa_mut();
            (s.frame, s.rate, s.bus_ch, s.binaural, s.ambi, s.order) = (FRAME, 48000, BUS_CH, true, 1, 1);
            (s.rt_sim, s.rt_room) = (RT_SIM as Handle, RT_ROOM as Handle);
            let ring = vec![0.0f32; FRAME * RING_FRAMES as usize * BUS_CH].into_boxed_slice();
            s.ring = Box::into_raw(ring).cast::<f32>();
            let f = CORE.ipl_mut();
            f.direct_apply = Some(fake_direct);
            f.binaural_apply = Some(fake_binaural);
            f.binaural_tail = Some(fake_binaural_tail);
            f.reflection_apply = Some(fake_refl);
            f.reflection_tail = Some(fake_refl_tail);
            f.reflection_reset = Some(fake_reset_refl);
            f.mixer_apply = Some(fake_mixer);
            f.mixer_reset = Some(fake_reset_mixer);
            f.decode_apply = Some(fake_decode);
            f.source_outputs = Some(fake_outputs);
            f.sim_run_reflections = Some(fake_run_reflections);
            f.scene_create = Some(fake_scene_create);
            f.scene_retain = Some(fake_scene_retain);
            f.scene_release = Some(fake_scene_release);
            f.mesh_create = Some(fake_mesh_create);
            f.mesh_release = Some(fake_mesh_release);
            f.sim_set_scene = Some(fake_sim_set_scene);
            f.sim_commit = Some(fake_sim_commit);
            f.sim_add_probes = Some(fake_sim_add_probes);
            f.sim_remove_probes = Some(fake_sim_remove_probes);
            f.probe_batch_release = Some(fake_probe_release);
        }
        let rp = r();
        rp.input = Buf::new(1, FRAME).unwrap();
        rp.dry = Buf::new(1, FRAME).unwrap();
        rp.room_in = Buf::new(1, FRAME).unwrap();
        rp.amb = Buf::new(1, FRAME).unwrap();
        rp.bus = Buf::new(BUS_CH, FRAME).unwrap();
        rp.tmp = Buf::new(BUS_CH, FRAME).unwrap();
        CORE.wake.init();
        CORE.lead.store(4, Ordering::SeqCst);
        CORE.ring_low.store(i32::MAX, Ordering::SeqCst);
        {
            let mut g = CORE.lock();
            g.cfg.enabled = 1;
            g.cfg.duration = 2.0;
            g.cfg.reverb_gain = 1.0;
        }
        CORE.enabled.store(true, Ordering::SeqCst);
        CORE.bus_gen.store(1, Ordering::SeqCst);
        Up { api: api::table(), _lock: lock }
    }

    /// Starts a silent one-shot of `samples` samples on slot 0, the way the alSourcePlay shim would.
    fn start(samples: usize, refl_idx: i32) {
        let pcm = decode_pcm(PcmFormat::Mono16, &vec![0u8; samples * 2], 48000).unwrap();
        let b = Box::into_raw(Box::new(Blob { refs: 1, pcm, next_dead: core::ptr::null_mut() }));
        let mut sl = Slot::FREE;
        (sl.src, sl.start, sl.blob, sl.pitch, sl.gain, sl.near_d, sl.far_d) = (7, 1, b, 1.0, 1.0, 1.0, 30.0);
        sl.refl_idx = refl_idx;
        sl.sim_start = 1;
        if refl_idx >= 0 {
            sl.refl.ir = 1 as Handle;
        }
        CORE.lock().slots[0] = sl;
    }

    fn frame() {
        // SAFETY: the ring holds at least one frame.
        unsafe { render_frame(&CORE, r(), 1, CORE.sa().ring) };
    }

    fn tick() {
        sim_tick(&CORE, sp());
    }

    fn reflections(mode: i32) {
        CORE.lock().cfg.reflections = mode;
    }

    fn slot_busy() -> bool {
        CORE.lock().slots[0].busy
    }

    fn hold(up: bool) {
        CORE.refl_hold.store(up, Ordering::SeqCst);
    }

    fn frozen() -> bool {
        CORE.refl_freeze.load(Ordering::SeqCst)
    }

    /// Runs `f` on another thread while this one holds the lock: a try is only defined against another thread's
    /// hold.
    fn with_lock_taken<T: Send>(f: impl FnOnce() -> T + Send) -> T {
        let g = CORE.lock();
        let out = std::thread::scope(|s| s.spawn(f).join().unwrap());
        drop(g);
        out
    }

    const TRI_V: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    const TRI_I: [i32; 3] = [0, 1, 2];

    fn send_scene(u: &Up, empty: bool, bake: i32, mat: i32) -> i32 {
        // SAFETY: one triangle over three vertices, or nothing.
        unsafe {
            if empty {
                u.api.scene.unwrap()(core::ptr::null(), 0, core::ptr::null(), 0, bake, mat)
            } else {
                u.api.scene.unwrap()(TRI_V.as_ptr(), 3, TRI_I.as_ptr(), 1, bake, mat)
            }
        }
    }

    /// Oracle: call counts worked out by hand from one 100-sample one-shot inside a 512-sample frame, and a lead of
    /// 4 frames.
    #[test]
    fn a_finished_one_shot_runs_no_effect_over_silence() {
        let _u = up();
        reflections(1);
        start(100, -1);
        FAKE.tails_left.store(2, Ordering::SeqCst);
        ring_fill(&CORE, r(), 1);
        assert_eq!(CORE.ring_w.load(Ordering::SeqCst), 4 * FRAME as i64, "the render fills exactly its lead");
        assert_eq!((n(&FAKE.direct), n(&FAKE.binaural)), (1, 1));
        assert_eq!(n(&FAKE.binaural_tail), 2, "the HRTF's tail reads out through GetTail until it is done");
        assert_eq!(n(&FAKE.interp), ipl::HRTFINTERPOLATION_BILINEAR);
        assert!(!slot_busy(), "under the room reverb a finished voice frees its slot with its HRTF tail");
        assert!(CORE.primed.load(Ordering::SeqCst));
        assert_eq!(CORE.lock().stats.late_frames, 0, "the first fill is not a late frame");

        // the render's release frees nothing until the sim thread drains it
        let held = {
            let mut g = CORE.lock();
            g.slots[0].src = 0;
            let held = core::mem::replace(&mut g.slots[0].blob, core::ptr::null_mut());
            g.blob_unref(held);
            held
        };
        CORE.ring_r.store(FRAME as i64, Ordering::SeqCst);
        ring_fill(&CORE, r(), 1);
        assert!(r().voices[0].blob.is_null());
        assert_eq!(CORE.lock().dead_blobs, held, "the render queues the last release and frees nothing");
        blob_drain(&CORE);
        assert!(CORE.lock().dead_blobs.is_null());
    }

    /// A looping ambient outlives any change of the ambient treble: its shelf follows the setting it runs under, where
    /// one that started at 0 dB had no design and turned the loop silent.
    #[test]
    fn a_playing_loops_shelf_follows_the_ambient_treble() {
        let _u = up();
        start(FRAME * 4, -1);
        {
            let mut g = CORE.lock();
            g.slots[0].looping = true;
            g.slots[0].cat = CAT_AMBIENT;
            g.cfg.shelf_db = 0.0;
        }
        frame();
        assert!(r().voices[0].playing);
        assert_eq!(r().voices[0].shelf_db, 0.0);
        for db in [-6.0f32, 3.0] {
            CORE.lock().cfg.shelf_db = db;
            frame();
            let v = r().voices[0];
            assert_eq!(v.shelf_db, db);
            let dc = (v.shelf.b0 + v.shelf.b1 + v.shelf.b2) / (1.0 + v.shelf.a1 + v.shelf.a2);
            assert!((dc - 1.0).abs() < 1e-3, "a high shelf passes the lows whole, not {dc}");
        }
    }

    /// Oracle: 2048 samples ready and a 1536-sample callback leave 512, under one 1024-sample mix pass.
    #[test]
    fn the_ring_counts_low_water_late_frames_and_underruns() {
        let u = up();
        ring_fill(&CORE, r(), 1);
        let mut sink = vec![0.0f32; 1536 * BUS_CH];
        let bytes = (sink.len() * 4) as i32;
        let mut callback = |r_at: i64, w_at: i64| {
            CORE.ring_r.store(r_at, Ordering::SeqCst);
            CORE.ring_w.store(w_at, Ordering::SeqCst);
            // SAFETY: the sink holds `bytes` bytes; 1 is the bus generation.
            unsafe { bus_callback(1 as *mut c_void, sink.as_mut_ptr().cast(), bytes) };
        };
        callback(0, 2048);
        assert_eq!(CORE.ring_low.load(Ordering::SeqCst), 512);
        assert_eq!(CORE.underruns.load(Ordering::SeqCst), 0);
        CORE.ring_low.store(100, Ordering::SeqCst);
        callback(0, 2048);
        assert_eq!(CORE.ring_low.load(Ordering::SeqCst), 100, "the low-water mark only goes down");
        CORE.ring_low.store(512, Ordering::SeqCst);
        callback(0, 2048);
        ring_fill(&CORE, r(), 1);
        assert_eq!(CORE.lock().stats.late_frames, 1, "only the first frame started under one mix pass is late");
        let w = CORE.ring_w.load(Ordering::SeqCst);
        callback(w, w);
        assert_eq!(CORE.underruns.load(Ordering::SeqCst), 1, "an empty ring is an underrun");

        let mut st = CxaStats::default();
        // SAFETY: a writable CxaStats.
        unsafe { u.api.stats.unwrap()(&mut st) };
        assert_eq!((st.ring_lead, st.ring_low, st.underruns), (4, 0, 1));
        assert_eq!(CORE.ring_low.load(Ordering::SeqCst), i32::MAX, "a read restarts the low-water mark");
    }

    /// Oracle: the two gains written by hand on either side of the lock.
    #[test]
    fn a_taken_lock_replays_the_view_and_a_scene_swap_is_still_answered() {
        let _u = up();
        r().view.taken = true;
        r().view.refl_mode = 1;
        hold(true);
        r().view.snap[3].gain = 0.25;
        CORE.lock().slots[3].gain = 0.75;
        let held_before = r().pend_held;
        let took = with_lock_taken(|| render_take(&CORE, r(), 1));
        assert!(!took && r().pend_held == held_before + 1 && r().view.snap[3].gain == 0.25);
        assert!(CORE.refl_hold.load(Ordering::SeqCst), "the view stands, and so does its IR guard");
        assert!(render_take(&CORE, r(), 1) && r().view.snap[3].gain == 0.75, "the next free lock refreshes the view");

        CORE.refl_freeze.store(true, Ordering::SeqCst);
        assert!(render_take(&CORE, r(), 1) && r().view.refl_mode == 0 && !CORE.refl_hold.load(Ordering::SeqCst));
        hold(true);
        r().view.refl_mode = 1;
        with_lock_taken(|| refl_answer(&CORE, r()));
        assert!(!CORE.refl_hold.load(Ordering::SeqCst) && r().view.refl_mode == 0, "answered with the lock taken");
        hold(true);
        r().view.refl_mode = 1;
        with_lock_taken(frame);
        assert!(!CORE.refl_hold.load(Ordering::SeqCst) && r().view.refl_mode == 0, "answered by a lock-miss frame");
        CORE.refl_freeze.store(false, Ordering::SeqCst);
        hold(true);
        r().view.refl_mode = 1;
        refl_answer(&CORE, r());
        assert!(CORE.refl_hold.load(Ordering::SeqCst) && r().view.refl_mode == 1, "no swap asked: the guard stays");
    }

    /// Oracle: the stand-in's GetTail answers "remaining" twice and "complete" on its third call.
    #[test]
    fn a_per_source_tail_reads_out_through_get_tail() {
        let _u = up();
        reflections(2);
        start(100, 1);
        FAKE.tails_left.store(1, Ordering::SeqCst);
        ring_fill(&CORE, r(), 1);
        assert_eq!((n(&FAKE.refl_apply), n(&FAKE.refl_tail)), (1, 3), "no apply over silence");
        assert_eq!((n(&FAKE.direct), n(&FAKE.binaural)), (1, 1), "the direct path stops when the sound does");
        assert!(!slot_busy(), "the slot frees when the last tail is done");
    }

    /// Oracle: one GetTail per frame while the pool entry is the voice's, none after.
    #[test]
    fn a_tail_ends_when_its_pool_entry_moves_on_or_a_swap_takes_reflections() {
        {
            let _u = up();
            reflections(2);
            start(100, 1);
            frame();
            frame();
            assert!(n(&FAKE.refl_tail) == 1 && slot_busy(), "a voice still ringing keeps its slot");
            CORE.refl_owner[1].store(5, Ordering::SeqCst);
            frame();
            assert!(n(&FAKE.refl_tail) == 1 && !slot_busy(), "a pool entry given to another voice ends the tail");
        }
        let _u = up();
        reflections(2);
        start(100, 1);
        frame();
        CORE.refl_freeze.store(true, Ordering::SeqCst);
        frame();
        assert!(n(&FAKE.refl_tail) == 0 && !slot_busy(), "a scene swap ends the tail: its IR is about to go");
    }

    /// Oracle: the 2 s tail by hand, 2 * 48000 / 512 + 2 = 189 frames; the stand-in's IR token 9.
    #[test]
    fn the_rooms_echo_outlives_the_last_voice() {
        let _u = up();
        reflections(1);
        sp().scene = 1 as Handle;
        CORE.ready.store(true, Ordering::SeqCst);
        start(100, -1);
        tick();
        let room = || {
            let g = CORE.lock();
            (g.room_valid, g.room_params.ir as usize)
        };
        assert_eq!(room(), (true, 9), "a voice gets the room its IR");
        CORE.lock().slots[0].stopped = true;
        tick();
        assert_eq!(room(), (true, 9), "the last voice stopping leaves the room's IR in place");
        CORE.lock().slots[0].stopped = false;
        for _ in 0..300 {
            frame();
        }
        assert_eq!(n(&FAKE.refl_apply), 189, "the room rings for its tail after the last sound, then rests");
        reflections(3);
        tick();
        assert!(!room().0, "a reverb mode with no room takes the room away");
    }

    /// Oracle: one reset counted by the stand-in when the replayed voice next applies.
    #[test]
    fn a_stopped_voice_keeps_its_tail_and_a_replay_starts_clean() {
        let _u = up();
        reflections(2);
        start(8 * FRAME, 1);
        frame();
        {
            let mut g = CORE.lock();
            g.slots[0].stopped = true;
            g.slots[0].refl_idx = -1;
        }
        frame();
        assert_eq!((n(&FAKE.refl_apply), n(&FAKE.refl_tail)), (1, 1), "a stopped voice reads out its tail");
        frame();
        frame();
        let resets = n(&FAKE.refl_reset);
        {
            let mut g = CORE.lock();
            let sl = &mut g.slots[0];
            (sl.stopped, sl.refl_idx, sl.start, sl.sim_start) = (false, 1, 2, 2);
        }
        frame();
        assert_eq!(n(&FAKE.refl_reset), resets + 1, "GetTail never moved the effect's dry blocks");
    }

    /// Oracle: the handoff's contract in phonon.h -- a commit reallocates every IR, so none may stay reachable.
    #[test]
    fn a_scene_swap_takes_every_simulator_ir_out_of_the_renders_hands() {
        let _u = up();
        {
            let mut g = CORE.lock();
            g.slots[3].refl_idx = 2;
            g.slots[3].refl.ir = 1 as Handle;
            g.room_valid = true;
            g.room_params.ir = 1 as Handle;
        }
        assert!(refl_quiesce(&CORE, sp()) && frozen());
        let g = CORE.lock();
        assert!(g.slots[3].refl_idx < 0 && g.slots[3].refl.ir.is_null() && !g.room_valid && g.room_params.ir.is_null());
    }

    /// Oracle: the stand-ins' counts -- one scene and mesh built and released, nothing committed or reset, until
    /// the render lowers its hold; then one commit and MAX_REFL + 1 effect resets.
    #[test]
    fn a_quiesce_timeout_defers_the_scene_swap() {
        let u = up();
        let (old_scene, old_mesh, old_probes) = (0x90 as Handle, 0x91 as Handle, 0x92 as Handle);
        CORE.ready.store(true, Ordering::SeqCst);
        reflections(1);
        (sp().scene, sp().mesh, sp().probes) = (old_scene, old_mesh, old_probes);
        sp().quiesce_sec = 0.0;
        {
            let rp = r();
            rp.room_tail = 10;
            (rp.view.taken, rp.view.refl_mode, rp.view.room_valid) = (true, 1, true);
            rp.view.room_params.ir = 7 as Handle;
        }
        hold(true);
        assert_eq!(send_scene(&u, false, 1, 1), 1);
        tick();
        assert!(frozen(), "the timeout keeps reflections frozen");
        assert_eq!(
            (n(&FAKE.sim_commit), n(&FAKE.sim_set_scene), n(&FAKE.refl_reset), n(&FAKE.mixer_reset)),
            (0, 0, 0, 0),
            "and never commits or resets over live IRs"
        );
        assert_eq!((sp().scene, sp().mesh, sp().probes), (old_scene, old_mesh, old_probes));
        {
            let g = CORE.lock();
            assert!(g.bake_scene.is_null() && !g.room_valid, "no bake is published");
            assert!(g.pend_set && g.pend_bake && g.pend_mat == 1, "the swap is re-queued");
        }
        assert_eq!(
            (n(&FAKE.scene_create), n(&FAKE.scene_release), n(&FAKE.mesh_create), n(&FAKE.mesh_release)),
            (1, 1, 1, 1),
            "the uncommitted build is released"
        );
        tick();
        assert!(n(&FAKE.scene_create) == 1 && n(&FAKE.sim_commit) == 0 && frozen(), "later ticks wait passively");
        assert_eq!((n(&FAKE.rt_set_scene), n(&FAKE.rt_commit)), (0, 0));
        with_lock_taken(frame);
        assert!(!CORE.refl_hold.load(Ordering::SeqCst) && r().view.refl_mode == 0);
        assert_eq!(n(&FAKE.refl_apply), 0, "a lock-miss frame answers the freeze without touching the stale IR");
        tick();
        assert_eq!((n(&FAKE.sim_set_scene), n(&FAKE.sim_commit)), (1, 1));
        assert_eq!((n(&FAKE.rt_set_scene), n(&FAKE.rt_commit)), (1, 1), "the reverb-time simulator follows the scene");
        assert_eq!((n(&FAKE.refl_reset), n(&FAKE.mixer_reset)), (MAX_REFL as i32 + 1, 1));
        assert!(!frozen() && !sp().scene.is_null() && sp().scene != old_scene && sp().probes.is_null());
        {
            let g = CORE.lock();
            assert!(!g.bake_scene.is_null() && !g.pend_set && g.scene_mat == 1 && g.stats.scene_tris == 1);
        }
        with_lock_taken(frame);
        assert_eq!(n(&FAKE.refl_apply), 0, "a lock-miss frame after the thaw cannot replay the stale IR");
    }

    /// Oracle: the bake flag of the first send and the material of the second, both set by hand.
    #[test]
    fn superseding_a_deferred_scene_keeps_its_bake() {
        let u = up();
        CORE.ready.store(true, Ordering::SeqCst);
        sp().quiesce_sec = 0.0;
        hold(true);
        send_scene(&u, false, 1, 1);
        tick();
        {
            let g = CORE.lock();
            assert!(frozen() && g.pend_set && g.pend_bake, "scene A is deferred");
        }
        send_scene(&u, false, 0, 2);
        {
            let g = CORE.lock();
            assert!(g.pend_set && g.pend_bake && g.pend_mat == 2, "superseding keeps bake sticky");
        }
        hold(false);
        tick();
        let g = CORE.lock();
        assert!(!frozen() && g.scene_mat == 2 && !g.bake_scene.is_null());
    }

    /// Oracle: the two batch tokens written by hand, and the stand-ins' add/remove counts.
    #[test]
    fn a_probe_install_timeout_defers_the_batch() {
        let _u = up();
        let (old_probes, new_probes) = (0x92 as Handle, 0x93 as Handle);
        CORE.ready.store(true, Ordering::SeqCst);
        (sp().scene, sp().probes) = (0x90 as Handle, old_probes);
        sp().quiesce_sec = 0.0;
        {
            let mut g = CORE.lock();
            g.cfg.pathing = 1;
            g.bake_done = new_probes;
        }
        hold(true);
        tick();
        assert!(frozen() && sp().probes == old_probes && CORE.lock().bake_done == new_probes);
        assert_eq!(
            (n(&FAKE.sim_commit), n(&FAKE.sim_remove_probes), n(&FAKE.sim_add_probes), n(&FAKE.probe_release)),
            (0, 0, 0, 0)
        );
        hold(false);
        tick();
        assert!(!frozen() && sp().probes == new_probes && CORE.lock().bake_done.is_null());
        assert_eq!((n(&FAKE.sim_remove_probes), n(&FAKE.sim_add_probes), n(&FAKE.sim_commit)), (1, 1, 1));
    }

    /// Takes the queued bake the way the bake thread does, without baking.
    fn bake_thread_takes_it() {
        let mut g = CORE.lock();
        g.bake_scene = core::ptr::null_mut();
        g.baking = true;
    }

    /// Oracle: the area count each bake was queued under, read back from the core before the area changes.
    #[test]
    fn a_bake_that_ends_after_the_area_changed_is_dropped_at_publish() {
        let u = up();
        let probes_a = 0xa1 as Handle;
        CORE.ready.store(true, Ordering::SeqCst);
        CORE.lock().cfg.pathing = 1;
        send_scene(&u, false, 1, 1);
        tick();
        let gen_a = {
            let g = CORE.lock();
            assert!(!g.bake_scene.is_null() && g.bake_gen == g.area_gen, "A's bake carries A's area count");
            g.bake_gen
        };
        bake_thread_takes_it();
        send_scene(&u, true, 1, 0);
        tick();
        assert!(sp().scene.is_null() && CORE.lock().bake_scene.is_null(), "the edge clears and queues no bake");
        send_scene(&u, false, 1, 2);
        bake_finish(&CORE, probes_a, true, 36, gen_a);
        {
            let g = CORE.lock();
            assert!(g.bake_done.is_null() && g.stats.bake_state == 0 && !g.baking);
        }
        assert_eq!(n(&FAKE.probe_release), 1);
        tick();
        assert!(!sp().scene.is_null() && sp().probes.is_null() && n(&FAKE.sim_add_probes) == 0);
    }

    /// Oracle: as above, plus the batch tokens: only the area's own batch may reach the simulator.
    #[test]
    fn probes_published_for_the_last_area_never_attach() {
        let u = up();
        let (probes_a, probes_a2, probes_b) = (0xa1 as Handle, 0xa2 as Handle, 0xb1 as Handle);
        let publish = |batch: Handle, area: u32| {
            let mut g = CORE.lock();
            g.bake_done = batch;
            g.bake_done_gen = area;
        };
        CORE.ready.store(true, Ordering::SeqCst);
        CORE.lock().cfg.pathing = 1;
        send_scene(&u, false, 1, 1);
        tick();
        let gen_a = CORE.lock().bake_gen;
        bake_thread_takes_it();
        send_scene(&u, true, 1, 0);
        tick();
        send_scene(&u, false, 1, 2);
        bake_finish(&CORE, probes_a, true, 36, gen_a);
        assert!(CORE.lock().bake_done.is_null() && n(&FAKE.probe_release) == 1);
        // the same end landing a moment earlier, already published when B's edge arrives
        publish(probes_a2, gen_a);
        tick();
        {
            let g = CORE.lock();
            assert!(!g.bake_scene.is_null() && g.bake_gen == g.area_gen && g.bake_done.is_null());
        }
        assert!(!sp().scene.is_null() && sp().probes.is_null());
        assert_eq!((n(&FAKE.sim_add_probes), n(&FAKE.probe_release)), (0, 2));
        bake_thread_takes_it();
        publish(probes_a, gen_a);
        tick();
        assert!(sp().probes.is_null() && CORE.lock().bake_done.is_null());
        assert_eq!((n(&FAKE.sim_add_probes), n(&FAKE.probe_release)), (0, 3));

        // B's own bake attaches, and a same-area re-send (late placeables) keeps probes and a running bake
        let gen_b = CORE.lock().bake_gen;
        bake_finish(&CORE, probes_b, true, 36, gen_b);
        {
            let g = CORE.lock();
            assert!(g.bake_done == probes_b && g.stats.bake_state == 2 && g.stats.probes == 36);
        }
        tick();
        assert!(sp().probes == probes_b && n(&FAKE.sim_add_probes) == 1);
        assert_eq!(FAKE.last_added_probes.load(Ordering::SeqCst), probes_b);
        send_scene(&u, false, 0, 2);
        assert_eq!(CORE.lock().area_gen, gen_b, "a re-send is not an area edge");
        tick();
        assert!(sp().probes == probes_b && n(&FAKE.sim_remove_probes) == 0, "a re-send keeps the area's probes");
        CORE.lock().baking = true;
        bake_finish(&CORE, probes_a2, true, 36, gen_b);
        assert_eq!(CORE.lock().bake_done, probes_a2, "a bake ending after a same-area re-send still publishes");
        tick();
        assert!(sp().probes == probes_a2 && n(&FAKE.sim_add_probes) == 2);
    }

    /// Oracle: the exit latch is checked before the 2 s budget is.
    #[test]
    fn shutdown_aborts_the_quiesce_wait() {
        let _u = up();
        hold(true);
        CORE.stop.store(true, Ordering::SeqCst);
        let t0 = std::time::Instant::now();
        assert!(!refl_quiesce(&CORE, sp()));
        assert!(t0.elapsed().as_secs_f64() < 0.25);
    }

    /// Oracle: the scene token written by hand survives, and the stand-in counts no commit.
    #[test]
    fn re_enabling_after_a_deferred_teardown_thaws_with_the_scene_intact() {
        let _u = up();
        let old_scene = 0x90 as Handle;
        CORE.ready.store(true, Ordering::SeqCst);
        sp().scene = old_scene;
        sp().quiesce_sec = 0.0;
        CORE.lock().cfg.enabled = 0;
        hold(true);
        tick();
        assert!(frozen() && sp().scene == old_scene && n(&FAKE.sim_commit) == 0, "the teardown defers");
        CORE.lock().cfg.enabled = 1;
        hold(false);
        tick();
        assert!(!frozen() && sp().scene == old_scene && n(&FAKE.sim_commit) == 0);
    }

    /// Oracle: the values written by hand before the latch, which the unlatched calls then overwrite.
    #[test]
    fn the_exit_latch_makes_every_entry_point_a_no_op() {
        let u = up();
        let api = &u.api;
        // SAFETY: the test lock is held; this thread stands in for the main thread.
        let main = || unsafe { CORE.main() };
        main().env_row = 7;
        main().dev_master = 0.65;
        CORE.lock().music = 0.37;
        CORE.stop.store(true, Ordering::SeqCst);
        // SAFETY: plain values; no OpenAL is bound.
        unsafe {
            api.environment.unwrap()(42);
            api.music.unwrap()(1.0);
            api.underwater.unwrap()(0.9, 77, 88, 99, 0);
            api.character.unwrap()([1.0f32, 2.0, 3.0].as_ptr());
            api.device.unwrap()(-1, 1, 0.0, 0);
            assert_eq!((api.al_live.unwrap()(), api.ready.unwrap()(), api.test_tone.unwrap()()), (0, 0, 0));
            assert_eq!(send_scene(&u, false, 1, 1), 0);
        }
        assert!(!bake_tick(&CORE));
        {
            let g = CORE.lock();
            assert!(g.music == 0.37 && g.underwater == 0.0 && g.music_src[0] == 0 && !g.pend_set);
            assert_eq!(g.character, None);
        }
        assert!(main().env_row == 7 && main().dev_master == 0.65);
        CORE.stop.store(false, Ordering::SeqCst);
        // SAFETY: as above.
        unsafe {
            api.environment.unwrap()(-1);
            api.music.unwrap()(0.0);
            api.underwater.unwrap()(0.75, 11, 22, 33, 44);
            api.device.unwrap()(-1, 1, 0.0, 0);
        }
        {
            let g = CORE.lock();
            assert!(g.music == 0.0 && g.underwater == 0.75 && g.music_src == [11, 22]);
        }
        assert!(main().env_row == -1 && main().dev_master == 0.0);
        // SAFETY: as above.
        unsafe { api.device.unwrap()(-1, 1, 1.0, 0) };
        assert_eq!(main().dev_master, 1.0);
    }

    /// Oracle: the source names tracked by hand before any context was bound.
    #[test]
    fn the_underwater_tracker_keeps_early_sources_and_drops_a_dead_contexts() {
        let u = up();
        // SAFETY: plain values; no OpenAL is bound.
        unsafe { u.api.underwater.unwrap()(0.75, 11, 22, 33, 44) };
        let mut g = CORE.lock();
        g.uw_sync_ctx(0x1000 as Handle);
        assert!(g.al_srcs.contains(&33) && g.al_srcs.contains(&44), "the first bind keeps pre-tracked sources");
        g.uw_sync_ctx(0x2000 as Handle);
        assert!(g.al_srcs.iter().all(|s| *s == 0), "a switch of context clears the old one's sources");
    }

    /// Oracle: the pending start belongs to the thread that made it -- another thread sees none.
    #[test]
    fn a_pending_3d_start_is_its_own_threads() {
        let u = up();
        let meta = cx_core::services::sound::CxaMeta { group: 13, offset: 5, ..Default::default() };
        // SAFETY: a live meta.
        unsafe { u.api.begin3d.unwrap()(&meta) };
        assert_eq!(CORE.pending().map(|m| (m.group, m.offset)), Some((13, 5)));
        assert!(std::thread::scope(|s| s.spawn(|| CORE.pending().is_none()).join().unwrap()));
        // SAFETY: no arguments.
        unsafe { u.api.end3d.unwrap()() };
        assert!(CORE.pending().is_none());
    }

    /// Oracle: the shim index order of the hook list (alBufferData first, alcMakeContextCurrent last).
    #[test]
    fn every_hooked_export_has_a_shim() {
        let u = up();
        let shim = u.api.shim.unwrap();
        // SAFETY: plain indices.
        unsafe {
            let all: Vec<isize> = (0..10).map(|i| shim(i)).collect();
            assert!(all.iter().all(|p| *p != 0));
            let mut uniq = all.clone();
            uniq.sort_unstable();
            uniq.dedup();
            assert_eq!(uniq.len(), 10);
            assert_eq!((shim(-1), shim(10)), (0, 0));
        }
    }

    /// Oracle: the stand-in's RT60 token, and one reverb-time run for one tick with a voice playing; a mode whose
    /// reverb OpenAL makes convolves nothing.
    #[test]
    fn the_smooth_room_measures_the_space_and_convolves_nothing() {
        let _u = up();
        reflections(4);
        sp().scene = 1 as Handle;
        CORE.ready.store(true, Ordering::SeqCst);
        start(100, -1);
        tick();
        assert_eq!(CORE.lock().room_rt60, Some(RT60));
        assert_eq!(n(&FAKE.rt_run), 1);
        assert!(!CORE.lock().room_valid, "no room IR is kept for it");
        for _ in 0..4 {
            frame();
        }
        assert_eq!(n(&FAKE.refl_apply), 0);
        CORE.lock().slots[0].stopped = true;
        tick();
        assert_eq!(CORE.lock().room_rt60, Some(RT60), "the last answer stands while nothing plays");
        assert_eq!(n(&FAKE.rt_run), 1, "and nothing is traced for silence");
        reflections(1);
        tick();
        assert_eq!(CORE.lock().room_rt60, None, "another mode drops it");
    }

    /// Oracle: by hand from the stand-in RT60 (1.8, 1.5, 0.9) -- decay 1.5 s, HF ratio 0.9/1.5 = 0.6, LF ratio
    /// 1.8/1.5 = 1.2, the 20 ms pre-delay; then one time constant toward 3.0 s is 1.5 + 1.5 * 0.632 = 2.448.
    #[test]
    fn the_smooth_room_plays_openals_reverb_at_the_simulated_decay() {
        let u = up();
        al_up();
        // SAFETY: no arguments, or plain values; OpenAL is the stand-ins.
        let tick_main = || unsafe { u.api.tick.unwrap()() };
        reflections(4);
        tick_main();
        assert_eq!(FAKE.send_slot.load(Ordering::SeqCst), -1, "no answer from the simulation yet: nothing is sent");
        CORE.lock().room_rt60 = Some(RT60);
        tick_main();
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert!(near(effect_f(al::AL_EAXREVERB_DECAY_TIME), 1.5));
        assert!(near(effect_f(al::AL_EAXREVERB_DECAY_HFRATIO), 0.6));
        assert!(near(effect_f(al::AL_EAXREVERB_DECAY_LFRATIO), 1.2));
        assert!(near(effect_f(al::AL_EAXREVERB_REFLECTIONS_DELAY), 0.02));
        assert_eq!(FAKE.send_slot.load(Ordering::SeqCst), 3, "the bus sends to the effect slot");
        assert!(near(f32::from_bits(FAKE.slot_gain.load(Ordering::SeqCst)), 1.0));

        CORE.lock().room_rt60 = Some([3.0, 3.0, 3.0]);
        // SAFETY: the test lock is held; this thread stands in for the main thread.
        unsafe { CORE.main().decay_at -= 0.75 };
        tick_main();
        assert!(near(effect_f(al::AL_EAXREVERB_DECAY_TIME), 2.448), "a new space is a glide, not a cut");

        reflections(1);
        // SAFETY: a plain value.
        unsafe { u.api.rain.unwrap()(1.0) };
        assert_eq!(FAKE.send_slot.load(Ordering::SeqCst), al::AL_EFFECTSLOT_NULL, "another mode takes the send away");
    }

    /// Oracle: by hand -- a character at (10, 20, 1) hears from 1.8 m up, though the camera has pulled the engine's
    /// listener 3 m into the wall beside it; Steam Audio's axes are (x, z, -y).
    #[test]
    fn walls_and_echoes_are_heard_from_the_character() {
        let u = up();
        // SAFETY: the test lock is held and no thread of the core runs.
        unsafe {
            CORE.sa_mut().room = ROOM as Handle;
            CORE.ipl_mut().sim_shared_inputs = Some(fake_shared_inputs);
            CORE.ipl_mut().source_inputs = Some(fake_source_inputs);
        }
        CORE.ready.store(true, Ordering::SeqCst);
        let engine = [13.0f32, 20.0, 4.5];
        CORE.lock().lpos = engine;
        let feet = [10.0f32, 20.0, 1.0];
        // SAFETY: 3 floats.
        unsafe { u.api.character.unwrap()(feet.as_ptr()) };
        tick();
        assert_eq!((got(&FAKE.ear), got(&FAKE.room_at)), ([10.0, 2.8, -20.0], [10.0, 2.8, -20.0]));
        start(4800, -1);
        frame();
        assert_eq!(r().view.lp, engine, "direction and distance stay the engine's listener's");

        // SAFETY: null says there is no character.
        unsafe { u.api.character.unwrap()(core::ptr::null()) };
        tick();
        assert_eq!(got(&FAKE.ear), [13.0, 4.5, -20.0], "without a character, the engine's listener");
    }

    /// Oracle: by hand -- a listener facing south (at = -y, up = +z) has east (+x) on its LEFT; facing north, the
    /// core's boot default, it is on the right.
    #[test]
    fn a_late_hook_takes_the_listener_openal_already_has() {
        let _u = up();
        // SAFETY: the test lock is held and no thread of the core runs.
        unsafe { CORE.al_mut().get_listenerfv = Some(fake_get_listenerfv) };
        let east_x = || {
            let g = CORE.lock();
            rel_dir([g.lpos[0] + 10.0, g.lpos[1], g.lpos[2]], g.lpos, g.lat, g.lup)[0]
        };
        FAKE.listener_default.store(true, Ordering::SeqCst);
        listener_seed(&CORE);
        assert_eq!(CORE.lock().lat, [0.0, 1.0, 0.0], "an untouched context's default is not the engine's");
        assert!((east_x() - 1.0).abs() < 1e-5);
        FAKE.listener_default.store(false, Ordering::SeqCst);
        listener_seed(&CORE);
        {
            let g = CORE.lock();
            assert_eq!((g.lat, g.lup, g.lpos), ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [3.0, 4.0, 5.0]));
        }
        assert!((east_x() + 1.0).abs() < 1e-5);
    }
}
