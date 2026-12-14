//! C ABI bridge for the Tier 1 & Tier 2 Rust engine performance services.

use alloc::format;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::runtime::service::RustService;
use cx_host::services::perf::ai_leaves as perf_ai_leaves;
use cx_host::services::perf::ai_leaves::{PerfAiLeavesService};
use cx_host::services::perf::area_walk as perf_area_walk;
use cx_host::services::perf::area_walk::{PerfAreaWalkService};
use cx_host::services::perf::net_gui as perf_net_gui;
use cx_host::services::perf::net_gui::{PerfNetGuiService};
use cx_host::services::perf::resman as perf_resman;
use cx_host::services::perf::resman::{PerfResManService};
use cx_host::services::perf::tables as perf_tables;
use cx_host::services::perf::twoda as perf_twoda;
use cx_host::services::perf::twoda::{PerfTwoDaService};

use crate::host::services::with_ffi_host_ctx;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static ARMED_MASK: AtomicU32 = AtomicU32::new(0);

/// Initialize all Tier 1 & Tier 2 engine performance acceleration services.
///
/// Returns a bitmask of armed subsystems (bit 0 = 2DA, bit 1 = ResMan, bit 2 = AI leaves,
/// bit 3 = TLK/Obj/GFF tables, bit 4 = walkmesh/area load, bit 5 = net/GUI).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_perf_engine_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u32 {
    if hooks.is_null() || frames.is_null() || hooks.addr() == frames.addr() {
        return 0;
    }
    if ACTIVE.load(Ordering::Acquire) {
        return ARMED_MASK.load(Ordering::Acquire);
    }

    let Some(mask) = (unsafe {
        with_ffi_host_ctx(hooks, frames, |ctx| {
            let mut bits = 0u32;

            let mut s_twoda = PerfTwoDaService;
            if s_twoda.initialize(ctx).is_ok() && perf_twoda::is_armed() {
                bits |= 1 << 0;
            }

            let mut s_resman = PerfResManService;
            if s_resman.initialize(ctx).is_ok() && perf_resman::is_armed() {
                bits |= 1 << 1;
            }

            let mut s_ai = PerfAiLeavesService;
            if s_ai.initialize(ctx).is_ok() && perf_ai_leaves::is_armed() {
                bits |= 1 << 2;
            }

            let tables_rep = perf_tables::init(ctx);
            perf_tables::refresh_knob_bindings();
            if (tables_rep.tlk_armed != 0
                || tables_rep.obj_armed != 0
                || tables_rep.gff_armed != 0)
                && perf_tables::is_armed()
            {
                bits |= 1 << 3;
            }

            let mut s_area = PerfAreaWalkService;
            if s_area.initialize(ctx).is_ok() && perf_area_walk::is_armed() {
                bits |= 1 << 4;
            }

            let mut s_net = PerfNetGuiService;
            if s_net.initialize(ctx).is_ok() && perf_net_gui::is_armed() {
                bits |= 1 << 5;
            }

            bits
        })
    }) else {
        return 0;
    };

    ARMED_MASK.store(mask, Ordering::Release);
    ACTIVE.store(mask != 0, Ordering::Release);
    mask
}

/// Refresh cached live knob bindings for engine performance services.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_perf_engine_refresh_knobs() {
    perf_tables::refresh_knob_bindings();
}

/// Format a concise diagnostic status summary across all engine performance services into `dst`.
///
/// Returns the full UTF-8 byte length of the formatted string (truncated to `cap` in `dst`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_perf_engine_status(dst: *mut u8, cap: usize) -> usize {
    let s = if !ACTIVE.load(Ordering::Acquire) {
        alloc::string::String::from("off")
    } else {
        let t2 = perf_twoda::stats_snapshot();
        let rm = perf_resman::stats_snapshot();
        let ai = perf_ai_leaves::stats();
        let tb = perf_tables::stats_snapshot();
        let aw = perf_area_walk::stats();
        let ng = perf_net_gui::stats();

        let data_ops = t2
            .hits
            .saturating_add(rm.override_fast_hits)
            .saturating_add(rm.key_entry_hits)
            .saturating_add(rm.key_entry_fast_misses)
            .saturating_add(rm.manifest_fast_hits)
            .saturating_add(rm.encap_fast_hits)
            .saturating_add(tb.tlk_hits)
            .saturating_add(tb.obj_hits)
            .saturating_add(tb.gff_index_hits)
            .saturating_add(tb.gff_inline_scans);
        let world_ops = ai
            .lookat_npc_evals
            .saturating_add(ai.lookat_npc_throttled)
            .saturating_add(ai.noline_queries)
            .saturating_add(ai.setwind_skipped)
            .saturating_add(aw.height_hits)
            .saturating_add(aw.find_tri_hits)
            .saturating_add(aw.aabb_iter_calls)
            .saturating_add(aw.map_icons_deferred);
        let ui_net_ops = ng
            .crc_fast_calls
            .saturating_add(ng.uncompress_passed)
            .saturating_add(ng.gui_hit_hits)
            .saturating_add(ng.fb_hit_hits)
            .saturating_add(ng.bubble_sweep_calls);

        format!("active (data={data_ops} world={world_ops} ui/net={ui_net_ops})")
    };
    let bytes = s.as_bytes();
    if !dst.is_null() && cap > 0 && !bytes.is_empty() {
        let n = bytes.len().min(cap);
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, n) };
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_host::runtime::hooks::FunchookApi;
    use cx_host::platform::sync::{SpinGuard, SpinMutex};

    const PHASE_START: usize = 0;

    static TEST_SERIAL: SpinMutex<()> = SpinMutex::new(());

    struct PerfEngineTestGuard {
        _lock: SpinGuard<'static, ()>,
    }

    impl PerfEngineTestGuard {
        fn new() -> Self {
            let lock = TEST_SERIAL.lock();
            ACTIVE.store(false, Ordering::Release);
            ARMED_MASK.store(0, Ordering::Release);
            Self { _lock: lock }
        }
    }

    impl Drop for PerfEngineTestGuard {
        fn drop(&mut self) {
            ACTIVE.store(false, Ordering::Release);
            ARMED_MASK.store(0, Ordering::Release);
        }
    }

    #[test]
    fn ffi_init_rejects_null_and_aliased_pointers() {
        let _guard = PerfEngineTestGuard::new();
        let mut hooks = HookManager::new(FunchookApi::default());
        let mut frames = FrameHost::new();

        assert_eq!(
            unsafe { cxrs_perf_engine_init(core::ptr::null_mut(), core::ptr::null_mut()) },
            0
        );
        assert_eq!(
            unsafe { cxrs_perf_engine_init(&raw mut hooks, core::ptr::null_mut()) },
            0
        );
        assert_eq!(
            unsafe { cxrs_perf_engine_init(core::ptr::null_mut(), &raw mut frames) },
            0
        );

        let hooks_ptr = &raw mut hooks;
        let aliased_frames = hooks_ptr.cast::<FrameHost>();
        assert_eq!(unsafe { cxrs_perf_engine_init(hooks_ptr, aliased_frames) }, 0);
        assert!(!ACTIVE.load(Ordering::Acquire));
        assert_eq!(ARMED_MASK.load(Ordering::Acquire), 0);

        // Even when active, null/aliased arguments must still be rejected with 0.
        ARMED_MASK.store(0b0011_1111, Ordering::Release);
        ACTIVE.store(true, Ordering::Release);
        assert_eq!(unsafe { cxrs_perf_engine_init(hooks_ptr, aliased_frames) }, 0);
        assert_eq!(
            unsafe { cxrs_perf_engine_init(core::ptr::null_mut(), &raw mut frames) },
            0
        );

        ACTIVE.store(false, Ordering::Release);
        ARMED_MASK.store(0, Ordering::Release);
        let mut buf = [0u8; 16];
        let n = unsafe { cxrs_perf_engine_status(buf.as_mut_ptr(), buf.len()) };
        assert_eq!(n, 3);
        assert_eq!(&buf[..3], b"off");
    }

    #[test]
    fn ffi_status_handles_null_zero_cap_truncation_with_canary_and_full_buffer() {
        let _guard = PerfEngineTestGuard::new();

        // Inactive ("off") cases: null dst, zero cap, truncated cap with canary, and full buffer.
        assert_eq!(unsafe { cxrs_perf_engine_status(core::ptr::null_mut(), 0) }, 3);
        assert_eq!(unsafe { cxrs_perf_engine_status(core::ptr::null_mut(), 64) }, 3);

        let mut buf = [0xA5u8; 16];
        assert_eq!(unsafe { cxrs_perf_engine_status(buf.as_mut_ptr(), 0) }, 3);
        assert!(buf.iter().all(|&b| b == 0xA5));

        assert_eq!(unsafe { cxrs_perf_engine_status(buf.as_mut_ptr(), 2) }, 3);
        assert_eq!(&buf[..2], b"of");
        assert!(buf[2..].iter().all(|&b| b == 0xA5));

        buf.fill(0xA5);
        assert_eq!(unsafe { cxrs_perf_engine_status(buf.as_mut_ptr(), buf.len()) }, 3);
        assert_eq!(&buf[..3], b"off");
        assert!(buf[3..].iter().all(|&b| b == 0xA5));

        // Active formatting cases: null probe, zero cap, 2-byte truncation w/ canary, full buffer.
        ACTIVE.store(true, Ordering::Release);
        let expected_len = unsafe { cxrs_perf_engine_status(core::ptr::null_mut(), 0) };
        assert!(expected_len >= "active (data=0 world=0 ui/net=0)".len());
        assert_eq!(
            unsafe { cxrs_perf_engine_status(core::ptr::null_mut(), 64) },
            expected_len
        );

        let mut active_buf = [0x5Au8; 128];
        assert_eq!(
            unsafe { cxrs_perf_engine_status(active_buf.as_mut_ptr(), 0) },
            expected_len
        );
        assert!(active_buf.iter().all(|&b| b == 0x5A));

        assert_eq!(
            unsafe { cxrs_perf_engine_status(active_buf.as_mut_ptr(), 2) },
            expected_len
        );
        assert_eq!(&active_buf[..2], b"ac");
        assert!(active_buf[2..].iter().all(|&b| b == 0x5A));

        active_buf.fill(0x5A);
        let got = unsafe { cxrs_perf_engine_status(active_buf.as_mut_ptr(), active_buf.len()) };
        assert_eq!(got, expected_len);
        assert!(got <= active_buf.len());
        assert!(active_buf[got..].iter().all(|&b| b == 0x5A));
        let rendered = core::str::from_utf8(&active_buf[..got]).expect("valid utf-8 status");
        assert!(rendered.starts_with("active (data="), "got {rendered}");
        assert!(rendered.contains(" world="), "got {rendered}");
        assert!(rendered.contains(" ui/net="), "got {rendered}");
        assert!(rendered.ends_with(')'), "got {rendered}");
    }

    #[test]
    fn ffi_init_empty_symbols_reports_zero_mask_and_double_init_is_safe() {
        let _guard = PerfEngineTestGuard::new();

        // Pre-init knob refresh must be safe.
        cxrs_perf_engine_refresh_knobs();

        let mut hooks = HookManager::new(FunchookApi::default());
        let mut frames = FrameHost::new();

        // Empty build/symbol registries: every service stands down cleanly -> mask == 0, ACTIVE == false.
        let m1 = unsafe { cxrs_perf_engine_init(&raw mut hooks, &raw mut frames) };
        assert_eq!(m1, 0);
        assert!(!ACTIVE.load(Ordering::Acquire));
        assert_eq!(ARMED_MASK.load(Ordering::Acquire), 0);
        assert!(frames.ordered_entries(PHASE_START).is_empty());

        let mut buf = [0u8; 16];
        let n = unsafe { cxrs_perf_engine_status(buf.as_mut_ptr(), buf.len()) };
        assert_eq!(&buf[..n], b"off");

        // Double-init when empty remains safe and still reports 0.
        let m2 = unsafe { cxrs_perf_engine_init(&raw mut hooks, &raw mut frames) };
        assert_eq!(m2, 0);
        assert!(!ACTIVE.load(Ordering::Acquire));
        assert!(frames.ordered_entries(PHASE_START).is_empty());

        // Idempotency guard: once ACTIVE is true, subsequent init returns cached ARMED_MASK
        // without re-running service initialization.
        ARMED_MASK.store(0b0010_1101, Ordering::Release);
        ACTIVE.store(true, Ordering::Release);
        let m3 = unsafe { cxrs_perf_engine_init(&raw mut hooks, &raw mut frames) };
        assert_eq!(m3, 0b0010_1101);
        assert!(frames.ordered_entries(PHASE_START).is_empty());

        // Post-init knob refresh must also be safe.
        cxrs_perf_engine_refresh_knobs();
    }
}
