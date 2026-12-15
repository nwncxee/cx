//! Live pure-Rust `RustService` implementations closing 3 managed `IExtenderService`s for
//! Phase 18 Slice 6 (`alloy_seam_assets`):
//! - `DebugStringRustService` (`managed/Alloy/DebugStringService.cs`)
//! - `DrawFunnelRustService` (`managed/Alloy/DrawFunnelService.cs`)
//! - `MovieRustService` (`managed/Alloy/MovieService.cs`)
//!
//! All mutable state lives inside 3 named lifetime owners (`LazyGlobal<SpinMutex<...State>>`)
//! plus `AtomicPtr<c_void>` callback slots (zero loose top-level `Atomic*` or `static mut`).

use alloc::vec;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::AtomicPtr;

use cx_core::alloy::assets::tables::{
    DEBUG_CAP_ACCEPTED, DEBUG_CAP_OVERFLOW, DEBUG_MAX_BYTES, DEBUG_MAX_STRINGS, DRAW_MODE_NONE,
    DebugCaptureOutcome, DebugPostRecord, DrawFunnelVerdict, MOVIE_STALE_PRESENTS,
    MovieDrawDecision, MoviePendingFrame, MoviePlateFit, debug_clamp_alpha, debug_layer_unchanged,
    debug_ring_admission, debug_sanitize_channel, debug_slice_text_len, draw_funnel_boot_verdict,
    draw_funnel_parse_mode, movie_age_present, movie_draw_decision, movie_is_on_screen,
    movie_plate_fit,
};

use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::service::{HostContext, RustService};
use crate::services::{read_trampoline, store_opt_fn};

/// `FramePhase.PrePresent` index in `FrameHost`.
pub const PHASE_PRE_PRESENT: usize = 1;
/// `FramePhase.PostPresent` index in `FrameHost`.
pub const PHASE_POST_PRESENT: usize = 2;

/// `FrameHost` priority for `"Alloy.debugstrings"` (`DebugStringService.cs:40`).
pub const DEBUG_STRING_PRE_PRESENT_PRIORITY: i32 = 60;
/// `FrameHost` priority for `"Movie.frame"` (`MovieService.cs:81`).
pub const MOVIE_PRE_PRESENT_PRIORITY: i32 = 90;
/// `FrameHost` priority for `"Movie.onscreen"` (`MovieService.cs:83`).
pub const MOVIE_POST_PRESENT_PRIORITY: i32 = 5;

/// Managed callback executed at `PrePresent` (priority 60) to flush captured debug strings.
pub type DebugDrawCb = unsafe extern "C" fn();

/// Managed callback executed at `PrePresent` (priority 90) to draw a pending movie frame.
pub type MovieDrawCb = unsafe extern "C" fn();

// ===========================================================================
// 1. DebugStringRustService (`managed/Alloy/DebugStringService.cs`)
// ===========================================================================

/// Snapshot returned when consuming the captured debug-string ring for one frame.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
#[repr(C)]
pub struct DebugConsumeResult {
    pub count: u32,
    pub overflowed: u8,
    pub _pad: [u8; 3],
}

struct DebugStringState {
    armed: bool,
    posts: Vec<DebugPostRecord>,
    text: Vec<u8>,
    count: usize,
    overflowed: bool,
    last_posts: Vec<DebugPostRecord>,
    last_text: Vec<u8>,
    last_count: i32,
    last_vw: i32,
    last_vh: i32,
    last_gui: f32,
}

impl DebugStringState {
    fn new() -> Self {
        let zero_rec = DebugPostRecord::default();
        Self {
            armed: false,
            posts: vec![zero_rec; DEBUG_MAX_STRINGS],
            text: vec![0u8; DEBUG_MAX_STRINGS * DEBUG_MAX_BYTES],
            count: 0,
            overflowed: false,
            last_posts: vec![zero_rec; DEBUG_MAX_STRINGS],
            last_text: vec![0u8; DEBUG_MAX_STRINGS * DEBUG_MAX_BYTES],
            last_count: -1,
            last_vw: 0,
            last_vh: 0,
            last_gui: 0.0,
        }
    }

    fn reset(&mut self) {
        self.count = 0;
        self.overflowed = false;
        self.last_count = -1;
        self.last_vw = 0;
        self.last_vh = 0;
        self.last_gui = 0.0;
    }
}

static DEBUG_STATE: LazyGlobal<SpinMutex<DebugStringState>> = LazyGlobal::new();
static DEBUG_DRAW_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[inline]
fn debug_lock() -> &'static SpinMutex<DebugStringState> {
    DEBUG_STATE.get_or_init(|| SpinMutex::new(DebugStringState::new()))
}

/// Live `RustService` owning `DebugStringService`'s `PrePresent` frame hook and capture ring.
pub struct DebugStringRustService;

impl RustService for DebugStringRustService {
    fn name(&self) -> &'static str {
        "DebugString"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let ok = ctx.frames.register_native(
            PHASE_PRE_PRESENT,
            DEBUG_STRING_PRE_PRESENT_PRIORITY,
            on_debug_pre_present,
            0,
            "Alloy.debugstrings",
        );
        if !ok {
            return Err("DebugString: FrameHost already sealed");
        }
        debug_lock().lock().armed = true;
        ctx.log
            .info("DebugString: Rust capture ring & PrePresent hook armed");
        Ok(())
    }
}

unsafe extern "C" fn on_debug_pre_present(_ctx: usize) {
    if let Some(cb) = unsafe { read_trampoline::<DebugDrawCb>(&DEBUG_DRAW_CB) } {
        unsafe { cb() };
    }
}

/// Install or clear the managed `PrePresent` callback for `DebugStringRustService`.
pub fn debug_set_draw_callback(cb: Option<DebugDrawCb>) {
    store_opt_fn(&DEBUG_DRAW_CB, cb);
}

pub fn debug_is_armed() -> bool {
    debug_lock().lock().armed
}

pub fn debug_set_armed(armed: bool) {
    debug_lock().lock().armed = armed;
}

/// Capture one `AurPrintString` post into the bounded 128-entry / 256-byte ring.
/// Sanitizes NaN/Inf color channels and clamps alpha into `[0, 1]`.
#[allow(clippy::too_many_arguments)]
pub fn debug_capture(
    bytes: &[u8],
    col: i32,
    row: i32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> DebugCaptureOutcome {
    let (stored_len, full_len) = debug_slice_text_len(bytes);
    let mut s = debug_lock().lock();
    let status = debug_ring_admission(s.count, full_len);
    if status != DEBUG_CAP_ACCEPTED {
        let first_overflow = if status == DEBUG_CAP_OVERFLOW && !s.overflowed {
            s.overflowed = true;
            1
        } else {
            0
        };
        return DebugCaptureOutcome {
            slot_idx: 0,
            stored_len: stored_len as u32,
            full_len: full_len as u32,
            status,
            first_overflow,
            _pad: [0; 2],
        };
    }
    let idx = s.count;
    let dst_off = idx * DEBUG_MAX_BYTES;
    if stored_len > 0 {
        s.text[dst_off..dst_off + stored_len].copy_from_slice(&bytes[..stored_len]);
    }
    s.posts[idx] = DebugPostRecord {
        col,
        row,
        len: stored_len as u32,
        full: full_len as u32,
        r: debug_sanitize_channel(r),
        g: debug_sanitize_channel(g),
        b: debug_sanitize_channel(b),
        a: debug_clamp_alpha(a),
    };
    s.count = idx + 1;
    DebugCaptureOutcome {
        slot_idx: idx as u32,
        stored_len: stored_len as u32,
        full_len: full_len as u32,
        status: DEBUG_CAP_ACCEPTED,
        first_overflow: 0,
        _pad: [0; 2],
    }
}

pub fn debug_count() -> usize {
    debug_lock().lock().count
}

pub fn debug_overflowed() -> bool {
    debug_lock().lock().overflowed
}

pub fn debug_get_post(idx: usize) -> Option<DebugPostRecord> {
    let s = debug_lock().lock();
    if idx < s.count {
        Some(s.posts[idx])
    } else {
        None
    }
}

pub fn debug_copy_text(idx: usize, out: &mut [u8]) -> usize {
    let s = debug_lock().lock();
    if idx >= s.count {
        return 0;
    }
    let len = (s.posts[idx].len as usize).min(DEBUG_MAX_BYTES);
    let n = len.min(out.len());
    let src_off = idx * DEBUG_MAX_BYTES;
    if n > 0 {
        out[..n].copy_from_slice(&s.text[src_off..src_off + n]);
    }
    n
}

/// Check whether the current pending capture matches the last baked frame (`vw`, `vh`, `gui`).
pub fn debug_is_unchanged(vw: i32, vh: i32, gui: f32) -> bool {
    let s = debug_lock().lock();
    if s.last_count < 0
        || s.last_vw != vw
        || s.last_vh != vh
        || !gui.is_finite()
        || s.last_gui.to_bits() != gui.to_bits()
    {
        return false;
    }
    debug_layer_unchanged(
        s.count,
        s.last_count,
        &s.posts,
        &s.last_posts,
        &s.text,
        &s.last_text,
    )
}

/// Snapshot current capture as the last baked frame, then clear the capture ring (zero-alloc hot path).
pub fn debug_commit_and_consume(vw: i32, vh: i32, gui: f32) -> DebugConsumeResult {
    let mut guard = debug_lock().lock();
    let s = &mut *guard;
    let count = s.count;
    let overflowed = s.overflowed;
    if count > 0 {
        s.last_posts[..count].copy_from_slice(&s.posts[..count]);
        for i in 0..count {
            let len = (s.posts[i].len as usize).min(DEBUG_MAX_BYTES);
            let off = i * DEBUG_MAX_BYTES;
            s.last_text[off..off + len].copy_from_slice(&s.text[off..off + len]);
        }
    }
    s.last_count = count as i32;
    s.last_vw = vw;
    s.last_vh = vh;
    s.last_gui = if gui.is_finite() { gui } else { 0.0 };
    s.count = 0;
    s.overflowed = false;
    DebugConsumeResult {
        count: count as u32,
        overflowed: u8::from(overflowed),
        _pad: [0; 3],
    }
}

pub fn debug_consume_only() -> DebugConsumeResult {
    let mut s = debug_lock().lock();
    let count = s.count;
    let overflowed = s.overflowed;
    s.count = 0;
    s.overflowed = false;
    DebugConsumeResult {
        count: count as u32,
        overflowed: u8::from(overflowed),
        _pad: [0; 3],
    }
}

pub fn debug_reset() {
    debug_lock().lock().reset();
}

// ===========================================================================
// 2. DrawFunnelRustService (`managed/Alloy/DrawFunnelService.cs`)
// ===========================================================================

struct DrawFunnelState {
    armed: bool,
    mode: u8,
    last_verdict: DrawFunnelVerdict,
}

impl DrawFunnelState {
    const fn new() -> Self {
        Self {
            armed: false,
            mode: DRAW_MODE_NONE,
            last_verdict: DrawFunnelVerdict {
                armed: 0,
                mode: DRAW_MODE_NONE,
                reason: 0,
                _pad: 0,
            },
        }
    }
}

static FUNNEL_STATE: LazyGlobal<SpinMutex<DrawFunnelState>> = LazyGlobal::new();

#[inline]
fn funnel_lock() -> &'static SpinMutex<DrawFunnelState> {
    FUNNEL_STATE.get_or_init(|| SpinMutex::new(DrawFunnelState::new()))
}

/// Live `RustService` owning `DrawFunnelService`'s boot draw-mode verdict & armed state.
pub struct DrawFunnelRustService;

impl RustService for DrawFunnelRustService {
    fn name(&self) -> &'static str {
        "DrawFunnel"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let s = funnel_lock().lock();
        if s.armed {
            ctx.log.info("DrawFunnel: Rust boot verdict armed");
        } else {
            ctx.log.info("DrawFunnel: Rust service initialized (standing down)");
        }
        Ok(())
    }
}

/// Evaluate and persist the `DrawFunnelService` boot decision from knob mode bytes & prerequisites.
pub fn funnel_evaluate_boot(
    alloy_enabled: bool,
    mode_bytes: &[u8],
    symbols_resolved: bool,
) -> DrawFunnelVerdict {
    let mode_code = draw_funnel_parse_mode(mode_bytes);
    let verdict = draw_funnel_boot_verdict(alloy_enabled, mode_code, symbols_resolved);
    let mut s = funnel_lock().lock();
    s.mode = verdict.mode;
    s.armed = verdict.armed != 0;
    s.last_verdict = verdict;
    verdict
}

pub fn funnel_is_armed() -> bool {
    funnel_lock().lock().armed
}

pub fn funnel_set_armed(armed: bool) {
    funnel_lock().lock().armed = armed;
}

pub fn funnel_mode() -> u8 {
    funnel_lock().lock().mode
}

pub fn funnel_last_verdict() -> DrawFunnelVerdict {
    funnel_lock().lock().last_verdict
}

pub fn funnel_reset() {
    *funnel_lock().lock() = DrawFunnelState::new();
}

// ===========================================================================
// 3. MovieRustService (`managed/Alloy/MovieService.cs`)
// ===========================================================================

struct MovieState {
    armed: bool,
    stood: bool,
    warned_knob: bool,
    idle: u32,
    pending: MoviePendingFrame,
    frames_drawn: u64,
}

impl MovieState {
    const fn new() -> Self {
        Self {
            armed: false,
            stood: false,
            warned_knob: false,
            idle: MOVIE_STALE_PRESENTS,
            pending: MoviePendingFrame {
                self_ptr: 0,
                frame_w: 0,
                frame_h: 0,
                tex_w: 0,
                tex_h: 0,
                due: 0,
                _pad: [0; 7],
            },
            frames_drawn: 0,
        }
    }
}

static MOVIE_STATE: LazyGlobal<SpinMutex<MovieState>> = LazyGlobal::new();
static MOVIE_DRAW_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[inline]
fn movie_lock() -> &'static SpinMutex<MovieState> {
    MOVIE_STATE.get_or_init(|| SpinMutex::new(MovieState::new()))
}

/// Live `RustService` owning `MovieService`'s `PrePresent`/`PostPresent` hooks, pending frame,
/// and saturating `OnScreen` idle counter.
pub struct MovieRustService;

impl RustService for MovieRustService {
    fn name(&self) -> &'static str {
        "Movie"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let ok_pre = ctx.frames.register_native(
            PHASE_PRE_PRESENT,
            MOVIE_PRE_PRESENT_PRIORITY,
            on_movie_pre_present,
            0,
            "Movie.frame",
        );
        if !ok_pre {
            return Err("Movie: FrameHost already sealed (PrePresent)");
        }
        let ok_post = ctx.frames.register_native(
            PHASE_POST_PRESENT,
            MOVIE_POST_PRESENT_PRIORITY,
            on_movie_post_present,
            0,
            "Movie.onscreen",
        );
        if !ok_post {
            return Err("Movie: FrameHost already sealed (PostPresent)");
        }
        movie_lock().lock().armed = true;
        ctx.log
            .info("Movie: Rust PrePresent/PostPresent hooks & OnScreen state armed");
        Ok(())
    }
}

unsafe extern "C" fn on_movie_pre_present(_ctx: usize) {
    if let Some(cb) = unsafe { read_trampoline::<MovieDrawCb>(&MOVIE_DRAW_CB) } {
        unsafe { cb() };
    }
}

unsafe extern "C" fn on_movie_post_present(_ctx: usize) {
    let _ = movie_age_present_host();
}

pub fn movie_set_draw_callback(cb: Option<MovieDrawCb>) {
    store_opt_fn(&MOVIE_DRAW_CB, cb);
}

pub fn movie_is_armed() -> bool {
    movie_lock().lock().armed
}

pub fn movie_is_on_screen_host() -> bool {
    movie_is_on_screen(movie_lock().lock().idle)
}

pub fn movie_idle_count() -> u32 {
    movie_lock().lock().idle
}

pub fn movie_set_idle_count(idle: u32) {
    movie_lock().lock().idle = idle.min(MOVIE_STALE_PRESENTS);
}

pub fn movie_age_present_host() -> u32 {
    let mut s = movie_lock().lock();
    let next = movie_age_present(s.idle);
    s.idle = next;
    next
}

pub fn movie_record_show_frame(
    self_ptr: usize,
    frame_w: i32,
    frame_h: i32,
    tex_w: i32,
    tex_h: i32,
) {
    let mut s = movie_lock().lock();
    s.idle = 0;
    s.pending = MoviePendingFrame {
        self_ptr,
        frame_w,
        frame_h,
        tex_w,
        tex_h,
        due: 1,
        _pad: [0; 7],
    };
}

pub fn movie_take_pending() -> MoviePendingFrame {
    let mut s = movie_lock().lock();
    let p = s.pending;
    s.pending.due = 0;
    p
}

pub fn movie_peek_pending() -> MoviePendingFrame {
    movie_lock().lock().pending
}

pub fn movie_is_stood() -> bool {
    movie_lock().lock().stood
}

pub fn movie_set_stood(stood: bool) {
    movie_lock().lock().stood = stood;
}

pub fn movie_note_drawn() -> u64 {
    let mut s = movie_lock().lock();
    s.frames_drawn = s.frames_drawn.saturating_add(1);
    s.frames_drawn
}

pub fn movie_frames_drawn() -> u64 {
    movie_lock().lock().frames_drawn
}

#[allow(clippy::too_many_arguments)]
pub fn movie_evaluate_draw(
    pending: &MoviePendingFrame,
    has_screen_syms: bool,
    screen_w: i32,
    screen_h: i32,
    on_vulkan_null_gl: bool,
    screen_owner_armed: bool,
    knob_movie: bool,
) -> MovieDrawDecision {
    let mut s = movie_lock().lock();
    let mut d = movie_draw_decision(
        pending.due != 0,
        s.stood,
        has_screen_syms,
        screen_w,
        screen_h,
        pending.frame_w,
        pending.frame_h,
        pending.tex_w,
        pending.tex_h,
        on_vulkan_null_gl,
        screen_owner_armed,
        knob_movie,
    );
    if d.warn_knob_ignored != 0 {
        if s.warned_knob {
            d.warn_knob_ignored = 0;
        } else {
            s.warned_knob = true;
        }
    }
    d
}

pub fn movie_fit_plate(frame_w: i32, frame_h: i32, screen_w: i32, screen_h: i32) -> MoviePlateFit {
    movie_plate_fit(frame_w, frame_h, screen_w, screen_h)
}

pub fn movie_reset() {
    *movie_lock().lock() = MovieState::new();
    movie_set_draw_callback(None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicU32, Ordering};
    use cx_core::alloy::assets::tables::{
        DEBUG_CAP_EMPTY, DRAW_MODE_BATCH, DRAW_MODE_STATS, DRAW_VERDICT_ALLOY_DISABLED,
        DRAW_VERDICT_ARMED, DRAW_VERDICT_MODE_NOT_BATCH, MOVIE_DECISION_DRAW_ALLOY,
        MOVIE_DECISION_FALLBACK_ENGINE, MOVIE_DECISION_STAND_BAD_DIMS,
    };

    use crate::platform::image::ImageIdentity;
    use crate::runtime::hooks::FunchookApi;
    use crate::runtime::log::NullLogSink;
    use crate::runtime::service::HostRuntime;

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());
    static DBG_TICKS: AtomicU32 = AtomicU32::new(0);
    static MOV_TICKS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn test_dbg_cb() {
        DBG_TICKS.fetch_add(1, Ordering::AcqRel);
    }

    unsafe extern "C" fn test_mov_cb() {
        MOV_TICKS.fetch_add(1, Ordering::AcqRel);
    }

    fn test_runtime() -> HostRuntime {
        let id = ImageIdentity {
            key: alloc::string::String::from(if cfg!(target_os = "windows") {
                "29431F05E0F2461A8BECCFC9E80D8F271"
            } else {
                "3e2500a82e0c32008d24c3e74bbff3021da5e1b7"
            }),
            image_lo: 0x0040_0000,
            image_hi: 0x0400_0000,
            pe_stamp: 0x68E4_08BC,
            base: 0x0040_0000,
        };
        HostRuntime::with_sources(
            &[(
                "builds/test.tsv",
                "name\t8193.37-17\nlinux\t3e2500a82e0c32008d24c3e74bbff3021da5e1b7\nwindows\t29431F05E0F2461A8BECCFC9E80D8F271\n",
            )],
            id,
            FunchookApi::default(),
        )
    }

    #[test]
    fn all_three_services_initialize_and_register_expected_frame_hooks() {
        let _g = TEST_LOCK.lock();
        debug_reset();
        funnel_reset();
        movie_reset();
        DBG_TICKS.store(0, Ordering::Release);
        MOV_TICKS.store(0, Ordering::Release);
        debug_set_draw_callback(Some(test_dbg_cb));
        movie_set_draw_callback(Some(test_mov_cb));

        let mut rt = test_runtime();
        let mut s_dbg = DebugStringRustService;
        let mut s_fun = DrawFunnelRustService;
        let mut s_mov = MovieRustService;
        assert_eq!(
            rt.init_services(&mut [&mut s_dbg, &mut s_fun, &mut s_mov], &NullLogSink),
            3
        );
        assert!(debug_is_armed());
        assert!(movie_is_armed());
        assert_eq!(
            rt.frames.ordered_names(PHASE_PRE_PRESENT),
            ["Alloy.debugstrings", "Movie.frame"]
        );
        assert_eq!(rt.frames.ordered_names(PHASE_POST_PRESENT), ["Movie.onscreen"]);
        rt.seal_frames();

        movie_record_show_frame(0x1234, 640, 480, 640, 480);
        assert!(movie_is_on_screen_host());

        rt.frames.run_phase(PHASE_PRE_PRESENT, None);
        assert_eq!(DBG_TICKS.load(Ordering::Acquire), 1);
        assert_eq!(MOV_TICKS.load(Ordering::Acquire), 1);

        // Two PostPresent phases age idle 0 -> 1 -> 2, clearing OnScreen!
        rt.frames.run_phase(PHASE_POST_PRESENT, None);
        assert!(movie_is_on_screen_host());
        rt.frames.run_phase(PHASE_POST_PRESENT, None);
        assert!(!movie_is_on_screen_host());

        debug_set_draw_callback(None);
        movie_reset();
        debug_reset();
        funnel_reset();
    }

    #[test]
    fn debug_string_capture_overflow_dirty_diff_and_consume() {
        let _g = TEST_LOCK.lock();
        debug_reset();

        assert_eq!(debug_capture(b"", 0, 0, 1.0, 1.0, 1.0, 1.0).status, DEBUG_CAP_EMPTY);

        let cap = debug_capture(b"hello", 2, 3, f32::NAN, 0.5, 1.0, 2.0);
        assert_eq!(cap.status, DEBUG_CAP_ACCEPTED);
        assert_eq!(debug_count(), 1);
        assert!(!debug_overflowed());
        let p = debug_get_post(0).unwrap();
        assert_eq!(p.col, 2);
        assert_eq!(p.row, 3);
        assert_eq!(p.r, 0.0); // NaN sanitized
        assert_eq!(p.a, 1.0); // clamped
        assert_eq!(p.len, 5);
        assert_eq!(p.full, 5);

        let mut buf = [0u8; 16];
        assert_eq!(debug_copy_text(0, &mut buf), 5);
        assert_eq!(&buf[..5], b"hello");

        assert!(!debug_is_unchanged(800, 600, 1.0));
        let c1 = debug_commit_and_consume(800, 600, 1.0);
        assert_eq!(c1.count, 1);
        assert_eq!(c1.overflowed, 0);
        assert_eq!(debug_count(), 0);

        // Same capture + viewport matches dirty-diff cache!
        assert_eq!(
            debug_capture(b"hello", 2, 3, 0.0, 0.5, 1.0, 1.0).status,
            DEBUG_CAP_ACCEPTED
        );
        assert!(debug_is_unchanged(800, 600, 1.0));
        assert!(!debug_is_unchanged(1024, 600, 1.0));
        let _ = debug_consume_only();

        // Fill ring past DEBUG_MAX_STRINGS -> overflowed latches true
        let long = [b'X'; 300];
        for i in 0..DEBUG_MAX_STRINGS {
            assert_eq!(
                debug_capture(&long, i as i32, 0, 1.0, 1.0, 1.0, 1.0).status,
                DEBUG_CAP_ACCEPTED
            );
        }
        let ov = debug_capture(b"overflow", 0, 0, 1.0, 1.0, 1.0, 1.0);
        assert_eq!(ov.status, DEBUG_CAP_OVERFLOW);
        assert_eq!(ov.first_overflow, 1);
        assert!(debug_overflowed());
        let truncated = debug_get_post(0).unwrap();
        assert_eq!(truncated.len as usize, DEBUG_MAX_BYTES);
        assert_eq!(truncated.full, 300);

        let c2 = debug_consume_only();
        assert_eq!(c2.count as usize, DEBUG_MAX_STRINGS);
        assert_eq!(c2.overflowed, 1);
        assert_eq!(debug_count(), 0);
        assert!(!debug_overflowed());
        debug_reset();
    }

    #[test]
    fn draw_funnel_boot_verdicts() {
        let _g = TEST_LOCK.lock();
        funnel_reset();

        let v1 = funnel_evaluate_boot(false, b"batch", true);
        assert_eq!(v1.armed, 0);
        assert_eq!(v1.reason, DRAW_VERDICT_ALLOY_DISABLED);
        assert!(!funnel_is_armed());

        let v2 = funnel_evaluate_boot(true, b"stats", true);
        assert_eq!(v2.armed, 0);
        assert_eq!(v2.mode, DRAW_MODE_STATS);
        assert_eq!(v2.reason, DRAW_VERDICT_MODE_NOT_BATCH);

        let v3 = funnel_evaluate_boot(true, b"batch", true);
        assert_eq!(v3.armed, 1);
        assert_eq!(v3.mode, DRAW_MODE_BATCH);
        assert_eq!(v3.reason, DRAW_VERDICT_ARMED);
        assert!(funnel_is_armed());
        assert_eq!(funnel_mode(), DRAW_MODE_BATCH);
        funnel_reset();
    }

    #[test]
    fn movie_on_screen_pending_dispatch_and_plate_fit() {
        let _g = TEST_LOCK.lock();
        movie_reset();

        assert!(!movie_is_on_screen_host());
        movie_record_show_frame(0xCAFE, 640, 480, 640, 480);
        assert!(movie_is_on_screen_host());
        let p = movie_take_pending();
        assert_eq!(p.due, 1);
        assert_eq!(p.self_ptr, 0xCAFE);
        assert_eq!(movie_peek_pending().due, 0);

        // First call with Vulkan + knob_movie=false warns once; second suppresses repeat warning
        let d1 = movie_evaluate_draw(&p, true, 1920, 1080, true, true, false);
        assert_eq!(d1.action, MOVIE_DECISION_DRAW_ALLOY);
        assert_eq!(d1.warn_knob_ignored, 1);
        let d2 = movie_evaluate_draw(&p, true, 1920, 1080, true, true, false);
        assert_eq!(d2.action, MOVIE_DECISION_DRAW_ALLOY);
        assert_eq!(d2.warn_knob_ignored, 0);

        let d_fb = movie_evaluate_draw(&p, true, 1920, 1080, false, true, false);
        assert_eq!(d_fb.action, MOVIE_DECISION_FALLBACK_ENGINE);

        let bad_p = MoviePendingFrame {
            self_ptr: 1,
            frame_w: 640,
            frame_h: 480,
            tex_w: 320,
            tex_h: 480,
            due: 1,
            _pad: [0; 7],
        };
        assert_eq!(
            movie_evaluate_draw(&bad_p, true, 1920, 1080, true, true, true).action,
            MOVIE_DECISION_STAND_BAD_DIMS
        );

        // MoviePlate::fit invalid & valid
        assert_eq!(movie_fit_plate(0, 480, 1920, 1080).valid, 0);
        let fit = movie_fit_plate(640, 480, 1920, 1080);
        assert_eq!(fit.valid, 1);
        assert!((fit.sx - 0.75).abs() < 1e-6);
        assert_eq!(fit.sy, 1.0);
        movie_reset();
    }
}
