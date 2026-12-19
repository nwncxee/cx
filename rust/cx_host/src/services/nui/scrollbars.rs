//! Pure-Rust NUI scrollbar minimum thumb sizing, smooth wheel glide, auto-hide,
//! and hover-fade hooks
//! (`managed/Services/Nui/NuiScrollbars.cs`, `managed/Services/Nui/NuiScrollbarHide.cs`).

use alloc::format;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicIsize, AtomicPtr, AtomicU8, Ordering};

use cx_core::nui::scrollbars::{
    FADE_SLOTS, FadeSlot, GLIDE_SLOTS, GlideSlot, STATE_ACTIVED, acquire_fade_slot,
    acquire_glide_slot, aligned_cmd_offset, fade_advance_scaled, fits, floor_f32,
    glide_advance_scaled, grow_thumb, nk_cmd_color_count, scale_alpha_u8,
};
#[cfg(not(target_os = "windows"))]
use cx_core::nui::scrollbars::unpack_f32_pair;

use crate::engine::abi::{NkColor, ResRef, ResRefArg};
use crate::platform::clock;
use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::{self, NkDrawScrollbarFn, NkScrollbarBehaviorFn};
use crate::engine::engine_gen::views::{
    NkBuffer, NkCommand, NkCommandArc, NkCommandArcFilled, NkCommandBuffer, NkCommandCircle,
    NkCommandCircleFilled, NkCommandCurve, NkCommandImage, NkCommandLine, NkCommandPolygon,
    NkCommandPolygonFilled, NkCommandPolyline, NkCommandRect, NkCommandRectFilled,
    NkCommandRectMultiColor, NkCommandText, NkCommandTriangle, NkCommandTriangleFilled,
    NkContext, NkPanel,
};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::{read_trampoline, store_opt_fn};
use crate::platform::sync::{LazyGlobal, SpinMutex};

pub type NoticeCb = unsafe extern "C" fn(msg: *const u8, len: usize);

static K_ENABLED: KnobRef = KnobRef::new(b"nui.enabled");
static K_SMOOTH: KnobRef = KnobRef::new(b"nui.smooth");
static K_THUMB: KnobRef = KnobRef::new(b"nui.thumb");
static K_AUTOHIDE: KnobRef = KnobRef::new(b"nui.autohide");
static K_HOVERBARS: KnobRef = KnobRef::new(b"nui.hoverbars");
static K_NUI_SOUNDS: KnobRef = KnobRef::new(b"nui.sounds");
static K_UI_SOUNDS: KnobRef = KnobRef::new(b"ui.sounds");

/// Global `ui.motion` tier mirrored from managed (`0` Off, `1` Crisp, `2` Full).
static MOTION_MODE: AtomicU8 = AtomicU8::new(1);

/// Update the mirrored `ui.motion` tier (`0` Off, `1` Crisp, `2` Full).
pub fn set_motion_mode(mode: u8) {
    MOTION_MODE.store(mode.min(2), Ordering::Relaxed);
}

#[inline]
fn motion_rate_scale() -> f32 {
    match MOTION_MODE.load(Ordering::Relaxed) {
        0 => 0.0,
        2 => 1.0,
        _ => 2.0,
    }
}

#[inline]
pub(crate) fn motion_dur_scale() -> f32 {
    match MOTION_MODE.load(Ordering::Relaxed) {
        0 => 0.0,
        2 => 1.0,
        _ => 0.5,
    }
}

#[inline]
fn play_scroll_sound() {
    if !K_NUI_SOUNDS.bool_or(true) || !K_UI_SOUNDS.bool_or(true) {
        return;
    }
    if let Some(play) = fns::play_gui_sound() {
        let rr = ResRef::of_bytes(b"gui_scroll", true);
        unsafe { play(ResRefArg::of(&rr), 0) };
    }
}

// --- NuiScrollbars ---
static BEHAVIOR_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DRAW_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NOTICE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

struct ScrollbarsState {
    glides: [GlideSlot; GLIDE_SLOTS],
    latch_thumb: isize,
    latch_axis: usize,
    latch_pos: f32,
}

impl ScrollbarsState {
    const fn new() -> Self {
        Self {
            glides: [GlideSlot {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
                cur: 0.0,
                dest: 0.0,
                axis: 0,
                seen_ns: 0,
                live: false,
            }; GLIDE_SLOTS],
            latch_thumb: 0,
            latch_axis: 0,
            latch_pos: 0.0,
        }
    }
}

static SCROLL_STATE: LazyGlobal<SpinMutex<ScrollbarsState>> = LazyGlobal::new();

#[inline]
fn scroll_lock() -> &'static SpinMutex<ScrollbarsState> {
    SCROLL_STATE.get_or_init(|| SpinMutex::new(ScrollbarsState::new()))
}

// --- NuiScrollbarHide ---
static V_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static H_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static HIDE_NOTICE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static LAST_CTX: AtomicIsize = AtomicIsize::new(0);
static WARNED_UNKNOWN_CMD: AtomicBool = AtomicBool::new(false);

struct HideState {
    fades: [FadeSlot; FADE_SLOTS],
}

impl HideState {
    const fn new() -> Self {
        Self {
            fades: [FadeSlot {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
                alpha: 0.0,
                axis: 0,
                seen_ns: 0,
            }; FADE_SLOTS],
        }
    }
}

static HIDE_STATE: LazyGlobal<SpinMutex<HideState>> = LazyGlobal::new();

#[inline]
fn hide_lock() -> &'static SpinMutex<HideState> {
    HIDE_STATE.get_or_init(|| SpinMutex::new(HideState::new()))
}

#[inline]
fn now_ns() -> u64 {
    let ticks = clock::monotonic_ticks().max(0) as u64;
    let freq = clock::tick_frequency().max(1) as u64;
    if freq == 1_000_000_000 {
        ticks
    } else {
        ((ticks as u128 * 1_000_000_000) / freq as u128) as u64
    }
}

fn emit_notice(msg: &str) {
    if let Some(cb) = unsafe { read_trampoline::<NoticeCb>(&NOTICE_CB) } {
        unsafe { cb(msg.as_ptr(), msg.len()) };
    }
}

fn emit_hide_notice(msg: &str) {
    if let Some(cb) = unsafe { read_trampoline::<NoticeCb>(&HIDE_NOTICE_CB) }
        .or_else(|| unsafe { read_trampoline::<NoticeCb>(&NOTICE_CB) })
    {
        unsafe { cb(msg.as_ptr(), msg.len()) };
    }
}

/// Install `nk_scrollbar_behavior` and `nk_draw_scrollbar` hooks (`NuiScrollbars.Init`).
pub fn init_scrollbars(ctx: &mut HostContext<'_>, notice_cb: Option<NoticeCb>) -> bool {
    store_opt_fn(&NOTICE_CB, notice_cb);
    let _ = scroll_lock();
    if !crate::services::require_syms(
        ctx,
        &[SymId::NkScrollbarBehavior, SymId::NkDrawScrollbar],
        "NuiScrollbars",
    ) {
        let why = "nk_scrollbar_behavior or nk_draw_scrollbar did not resolve";
        ctx.log
            .always(&format!("NuiScrollbars: {why} -- NUI scrollbars stay stock"));
        emit_notice(&format!("NUI scrollbar fixes are off: {why}"));
        return false;
    }
    let b_orig = ctx.hooks.install_sym(
        SymId::NkScrollbarBehavior,
        on_behavior as *const () as usize as isize,
    );
    let d_orig = ctx.hooks.install_sym(
        SymId::NkDrawScrollbar,
        on_draw as *const () as usize as isize,
    );
    let b_ok = crate::services::store_trampoline(&BEHAVIOR_ORIG, b_orig);
    let d_ok = crate::services::store_trampoline(&DRAW_ORIG, d_orig);
    let ok = b_ok && d_ok;
    if !ok {
        let why = "nk_scrollbar_behavior or nk_draw_scrollbar did not hook";
        ctx.log
            .always(&format!("NuiScrollbars: {why} -- NUI scrollbars stay stock"));
        emit_notice(&format!("NUI scrollbar fixes are off: {why}"));
    }
    ok
}

/// Install `nk_do_scrollbarv` and `nk_do_scrollbarh` hooks (`NuiScrollbarHide.Init`).
pub fn init_hide(ctx: &mut HostContext<'_>, notice_cb: Option<NoticeCb>) -> bool {
    store_opt_fn(&HIDE_NOTICE_CB, notice_cb);
    let _ = hide_lock();
    if !crate::services::require_syms(
        ctx,
        &[SymId::NkDoScrollbarV, SymId::NkDoScrollbarH],
        "NuiScrollbarHide",
    ) {
        let why = "nk_do_scrollbarv or nk_do_scrollbarh did not resolve";
        ctx.log.always(&format!(
            "NuiScrollbarHide: {why} -- NUI scrollbars always show, as stock"
        ));
        emit_hide_notice(&format!("NUI scrollbar hiding is off: {why}"));
        return false;
    }
    #[cfg(target_os = "windows")]
    let (v_fn, h_fn) = (
        on_v_win as *const () as usize as isize,
        on_h_win as *const () as usize as isize,
    );
    #[cfg(not(target_os = "windows"))]
    let (v_fn, h_fn) = (
        on_v_sysv as *const () as usize as isize,
        on_h_sysv as *const () as usize as isize,
    );
    let v_orig = ctx.hooks.install_sym(SymId::NkDoScrollbarV, v_fn);
    let h_orig = ctx.hooks.install_sym(SymId::NkDoScrollbarH, h_fn);
    let v_ok = crate::services::store_trampoline(&V_ORIG, v_orig);
    let h_ok = crate::services::store_trampoline(&H_ORIG, h_orig);
    let ok = v_ok && h_ok;
    if !ok {
        let why = "nk_do_scrollbarv or nk_do_scrollbarh did not hook";
        ctx.log.always(&format!(
            "NuiScrollbarHide: {why} -- NUI scrollbars always show, as stock"
        ));
        emit_hide_notice(&format!("NUI scrollbar hiding is off: {why}"));
    }
    ok
}

#[inline]
unsafe fn read_rect4(ptr: isize) -> [f32; 4] {
    let p = ptr as *const f32;
    unsafe { [*p, *p.add(1), *p.add(2), *p.add(3)] }
}

#[inline]
unsafe fn write_rect4(ptr: isize, r: &[f32; 4]) {
    let p = ptr as *mut f32;
    unsafe {
        *p = r[0];
        *p.add(1) = r[1];
        *p.add(2) = r[2];
        *p.add(3) = r[3];
    }
}

unsafe extern "C" fn on_behavior(
    state: isize,
    input: isize,
    has: i32,
    track: isize,
    thumb: isize,
    empty0: isize,
    empty1: isize,
    offset: f32,
    target: f32,
    step: f32,
    axis: i32,
) -> f32 {
    scroll_lock().lock().latch_thumb = 0;
    let Some(orig) = (unsafe { read_trampoline::<NkScrollbarBehaviorFn>(&BEHAVIOR_ORIG) }) else {
        return offset;
    };
    if !K_ENABLED.bool_or(true) || input == 0 {
        return unsafe {
            orig(
                state, input, has, track, thumb, empty0, empty1, offset, target, step, axis,
            )
        };
    }

    let p = if axis == 0 { 1usize } else { 0usize };
    let l = p + 2;
    let s = unsafe { read_rect4(track) };
    let mut c = unsafe { read_rect4(thumb) };
    let mut e0 = unsafe { read_rect4(empty0) };
    let mut e1 = unsafe { read_rect4(empty1) };
    let range = target - s[l];

    let grown = grow_thumb(
        K_THUMB.f32_or(2.0),
        &s,
        &mut c,
        &mut e0,
        &mut e1,
        p,
        l,
        offset,
        target,
        range,
    );
    if grown.is_some() {
        unsafe {
            write_rect4(thumb, &c);
            write_rect4(empty0, &e0);
            write_rect4(empty1, &e1);
        }
    }

    let ctx = NkContext::new(input);
    let delta_ptr = ctx.delta_ptr();
    let saved_delta = unsafe { *delta_ptr.add(p) };
    if let Some((_, span, _)) = grown
        && span > 1.0
    {
        unsafe { *delta_ptr.add(p) = saved_delta * (range / span) * (s[l] / target) };
    }

    let wheel_ptr = ctx.wheel_ptr();
    let saved_wheel = unsafe { *wheel_ptr.add(p) };
    let left_down = unsafe { ctx.left_down() };
    let left_clicked = unsafe { ctx.left_clicked() };
    let rate_scale = motion_rate_scale();
    let t_now = now_ns();
    {
        let mut st = scroll_lock().lock();
        let idx = acquire_glide_slot(&mut st.glides, &s, axis, t_now);
        let g = &mut st.glides[idx];
        if g.live && (rate_scale <= 0.0 || floor_f32(g.cur) != offset) {
            g.live = false;
        }
        let based = if g.live { g.cur } else { offset };
        let glide = K_SMOOTH.bool_or(true)
            && rate_scale > 0.0
            && range > 0.0
            && has != 0
            && saved_wheel != 0.0
            && left_down == 0
            && left_clicked == 0;
        if glide {
            let base_dest = if g.live { g.dest } else { based };
            g.dest = (base_dest + step * -saved_wheel).clamp(0.0, range);
            if !g.live {
                g.seen_ns = t_now.saturating_sub(16_666_667);
            }
            g.cur = based;
            g.live = true;
            unsafe { *wheel_ptr.add(p) = 0.0 };
        }
    }

    let mut r = unsafe {
        orig(
            state, input, has, track, thumb, empty0, empty1, offset, target, step, axis,
        )
    };
    unsafe {
        *delta_ptr.add(p) = saved_delta;
        *wheel_ptr.add(p) = saved_wheel;
    }

    let state_bits = unsafe { *(state as *const u32) };
    let clicked_step = left_clicked != 0 && r != offset;
    {
        let mut st = scroll_lock().lock();
        let idx = acquire_glide_slot(&mut st.glides, &s, axis, t_now);
        let g = &mut st.glides[idx];
        if g.live && (r != offset || (state_bits & STATE_ACTIVED) != 0) {
            g.live = false;
        } else if g.live {
            r = glide_advance_scaled(g, range, now_ns(), rate_scale);
        }

        if let Some((start, span, len)) = grown {
            let frac = if range > 0.0 {
                (r / range).clamp(0.0, 1.0)
            } else {
                0.0
            };
            if (state_bits & STATE_ACTIVED) != 0 {
                unsafe { *ctx.clicked_ptr().add(p) = start + frac * span + len * 0.5 };
            }
            st.latch_thumb = thumb;
            st.latch_axis = p;
            st.latch_pos = start + frac * span;
        }
    }
    if clicked_step {
        play_scroll_sound();
    }
    r
}

unsafe extern "C" fn on_draw(
    output: isize,
    state: u32,
    style: isize,
    track: isize,
    thumb: isize,
) {
    let latched = {
        let mut st = scroll_lock().lock();
        let res = if st.latch_thumb == thumb && thumb != 0 {
            Some((st.latch_axis, st.latch_pos))
        } else {
            None
        };
        st.latch_thumb = 0;
        res
    };
    if let Some((ax, pos)) = latched {
        unsafe { *((thumb as *mut f32).add(ax)) = pos };
    }
    if let Some(orig) = unsafe { read_trampoline::<NkDrawScrollbarFn>(&DRAW_ORIG) } {
        unsafe { orig(output, state, style, track, thumb) };
    }
}

#[cfg(not(target_os = "windows"))]
type DoScrollbarSysVFn = unsafe extern "C" fn(
    isize,
    isize,
    f64,
    f64,
    i32,
    f32,
    f32,
    f32,
    f32,
    isize,
    isize,
    isize,
) -> f32;

#[cfg(target_os = "windows")]
type DoScrollbarWinFn = unsafe extern "C" fn(
    isize,
    isize,
    *mut f32,
    i32,
    f32,
    f32,
    f32,
    f32,
    isize,
    isize,
    isize,
) -> f32;

#[cfg(not(target_os = "windows"))]
unsafe extern "C" fn on_v_sysv(
    state: isize,
    output: isize,
    xy: f64,
    wh: f64,
    has: i32,
    offset: f32,
    target: f32,
    step: f32,
    inc: f32,
    style: isize,
    input: isize,
    font: isize,
) -> f32 {
    unsafe {
        do_sysv(
            &V_ORIG, 0, state, output, xy, wh, has, offset, target, step, inc, style, input, font,
        )
    }
}

#[cfg(not(target_os = "windows"))]
unsafe extern "C" fn on_h_sysv(
    state: isize,
    output: isize,
    xy: f64,
    wh: f64,
    has: i32,
    offset: f32,
    target: f32,
    step: f32,
    inc: f32,
    style: isize,
    input: isize,
    font: isize,
) -> f32 {
    unsafe {
        do_sysv(
            &H_ORIG, 1, state, output, xy, wh, has, offset, target, step, inc, style, input, font,
        )
    }
}

#[cfg(not(target_os = "windows"))]
#[allow(clippy::too_many_arguments)]
unsafe fn do_sysv(
    orig_cell: &AtomicPtr<c_void>,
    axis: i32,
    state: isize,
    output: isize,
    xy: f64,
    wh: f64,
    has: i32,
    offset: f32,
    target: f32,
    step: f32,
    inc: f32,
    style: isize,
    input: isize,
    font: isize,
) -> f32 {
    let Some(orig) = (unsafe { read_trampoline::<DoScrollbarSysVFn>(orig_cell) }) else {
        return offset;
    };
    let (x, y) = unpack_f32_pair(xy);
    let (w, h) = unpack_f32_pair(wh);
    if let Some(alpha) = unsafe { check_skip(axis, output, x, y, w, h, target, style, input) } {
        let before = unsafe { mark_cmd_buf(output) };
        let r = unsafe {
            orig(
                state, output, xy, wh, has, offset, target, step, inc, style, input, font,
            )
        };
        if alpha < 1.0 {
            unsafe { scale_cmd_buf(output, before, alpha) };
        }
        r
    } else {
        0.0
    }
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_v_win(
    state: isize,
    output: isize,
    scroll: *mut f32,
    has: i32,
    offset: f32,
    target: f32,
    step: f32,
    inc: f32,
    style: isize,
    input: isize,
    font: isize,
) -> f32 {
    unsafe {
        do_win(
            &V_ORIG, 0, state, output, scroll, has, offset, target, step, inc, style, input, font,
        )
    }
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_h_win(
    state: isize,
    output: isize,
    scroll: *mut f32,
    has: i32,
    offset: f32,
    target: f32,
    step: f32,
    inc: f32,
    style: isize,
    input: isize,
    font: isize,
) -> f32 {
    unsafe {
        do_win(
            &H_ORIG, 1, state, output, scroll, has, offset, target, step, inc, style, input, font,
        )
    }
}

#[cfg(target_os = "windows")]
#[allow(clippy::too_many_arguments)]
unsafe fn do_win(
    orig_cell: &AtomicPtr<c_void>,
    axis: i32,
    state: isize,
    output: isize,
    scroll: *mut f32,
    has: i32,
    offset: f32,
    target: f32,
    step: f32,
    inc: f32,
    style: isize,
    input: isize,
    font: isize,
) -> f32 {
    let Some(orig) = (unsafe { read_trampoline::<DoScrollbarWinFn>(orig_cell) }) else {
        return offset;
    };
    let (x, y, w, h) = unsafe { (*scroll, *scroll.add(1), *scroll.add(2), *scroll.add(3)) };
    if let Some(alpha) = unsafe { check_skip(axis, output, x, y, w, h, target, style, input) } {
        let before = unsafe { mark_cmd_buf(output) };
        let r = unsafe {
            orig(
                state, output, scroll, has, offset, target, step, inc, style, input, font,
            )
        };
        if alpha < 1.0 {
            unsafe { scale_cmd_buf(output, before, alpha) };
        }
        r
    } else {
        0.0
    }
}

/// Returns `None` if auto-hidden (`0.0` return), or `Some(alpha)` to draw with.
#[allow(clippy::too_many_arguments)]
unsafe fn check_skip(
    axis: i32,
    output: isize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    target: f32,
    style: isize,
    input: isize,
) -> Option<f32> {
    if !K_ENABLED.bool_or(true) {
        return Some(1.0);
    }
    if input != 0 {
        LAST_CTX.store(input, Ordering::Release);
    }
    if K_AUTOHIDE.bool_or(true) && fits(axis, w, h, target) {
        return None;
    }
    let ctx_ptr = LAST_CTX.load(Ordering::Acquire);
    if !K_HOVERBARS.bool_or(false) || ctx_ptr == 0 {
        return Some(1.0);
    }
    let ctx = NkContext::new(ctx_ptr);
    if style != ctx.style_scroll_v().ptr && style != ctx.style_scroll_h().ptr {
        return Some(1.0);
    }
    let want = unsafe { wanted(ctx_ptr, axis, output, x, y, w, h) };
    let t_now = now_ns();
    let mut st = hide_lock().lock();
    let idx = acquire_fade_slot(&mut st.fades, x, y, w, h, axis, t_now);
    let alpha = fade_advance_scaled(&mut st.fades[idx], want, t_now, motion_dur_scale());
    Some(alpha)
}

unsafe fn wanted(ctx_ptr: isize, axis: i32, output: isize, x: f32, y: f32, w: f32, h: f32) -> bool {
    let ctx = NkContext::new(ctx_ptr);
    let mouse = ctx.mouse_pos_ptr();
    let (mx, my) = unsafe { (*mouse, *mouse.add(1)) };
    if unsafe { ctx.left_down() } != 0 {
        let clicked = ctx.clicked_ptr();
        let (cx, cy) = unsafe { (*clicked, *clicked.add(1)) };
        if cx >= x && cx < x + w && cy >= y && cy < y + h {
            return true;
        }
    }
    let panel = unsafe { NkCommandBuffer::new(output).layout() };
    if panel == 0 {
        return true;
    }
    let b = NkPanel::new(panel).bounds_ptr();
    let (bx, by, bw, bh) = unsafe { (*b, *b.add(1), *b.add(2), *b.add(3)) };
    let x0 = bx.min(x);
    let y0 = by.min(y);
    let mut x1 = (bx + bw).max(x + w);
    let mut y1 = (by + bh).max(y + h);
    if axis == 0 {
        y1 += unsafe { ctx.bar_size_y() };
    } else {
        x1 += unsafe { ctx.bar_size_x() };
    }
    mx >= x0 && mx < x1 && my >= y0 && my < y1
}

/// 8-byte aligned next command offset in `output`'s backing buffer.
///
/// # Safety
/// `output` must point to a valid `nk_command_buffer` with non-null `base`.
pub unsafe fn mark_cmd_buf(output: isize) -> u64 {
    let buf = NkBuffer::new(unsafe { NkCommandBuffer::new(output).base() });
    let ptr = unsafe { buf.memory() } as u64;
    let allocated = unsafe { buf.allocated() };
    aligned_cmd_offset(ptr, allocated)
}

/// Scale alpha of every Nuklear command appended to `output` since byte offset `from`.
///
/// # Safety
/// `output` must point to a valid `nk_command_buffer` whose backing `nk_buffer` holds valid commands up to `end`.
pub unsafe fn scale_cmd_buf(output: isize, from: u64, alpha: f32) {
    let cb = NkCommandBuffer::new(output);
    let buf = NkBuffer::new(unsafe { cb.base() });
    let end = unsafe { cb.end() };
    let mut off = from;
    while off < end {
        let mem = unsafe { buf.memory() };
        let cmd_ptr = mem + off as isize;
        let cmd = NkCommand::new(cmd_ptr);
        let cmd_type = unsafe { cmd.r#type() };
        let count = nk_cmd_color_count(cmd_type);
        if count < 0 {
            if !WARNED_UNKNOWN_CMD.swap(true, Ordering::AcqRel) {
                crate::runtime::log::global_always(&format!(
                    "NuiScrollbarHide: unknown nuklear command type {cmd_type} -- that bar draws at full opacity"
                ));
            }
            return;
        }
        let color_base: *mut NkColor = match cmd_type {
            2 => NkCommandLine::new(cmd_ptr).color_ptr(),
            3 => NkCommandCurve::new(cmd_ptr).color_ptr(),
            4 => NkCommandRect::new(cmd_ptr).color_ptr(),
            5 => NkCommandRectFilled::new(cmd_ptr).color_ptr(),
            6 => NkCommandRectMultiColor::new(cmd_ptr).left_ptr(),
            7 => NkCommandCircle::new(cmd_ptr).color_ptr(),
            8 => NkCommandCircleFilled::new(cmd_ptr).color_ptr(),
            9 => NkCommandArc::new(cmd_ptr).color_ptr(),
            10 => NkCommandArcFilled::new(cmd_ptr).color_ptr(),
            11 => NkCommandTriangle::new(cmd_ptr).color_ptr(),
            12 => NkCommandTriangleFilled::new(cmd_ptr).color_ptr(),
            13 => NkCommandPolygon::new(cmd_ptr).color_ptr(),
            14 => NkCommandPolygonFilled::new(cmd_ptr).color_ptr(),
            15 => NkCommandPolyline::new(cmd_ptr).color_ptr(),
            16 => NkCommandText::new(cmd_ptr).background_ptr(),
            17 => NkCommandImage::new(cmd_ptr).color_ptr(),
            _ => core::ptr::null_mut(),
        };
        if !color_base.is_null() {
            for k in 0..count as usize {
                let c_ptr = unsafe { color_base.add(k) };
                let mut c = unsafe { core::ptr::read_unaligned(c_ptr) };
                c.a = scale_alpha_u8(c.a, alpha);
                unsafe { core::ptr::write_unaligned(c_ptr, c) };
            }
        }
        let next = unsafe { cmd.next() };
        if next <= off {
            return;
        }
        off = next;
    }
}

/// Offsets table for testing [`scale_cmd_buf_with_offsets`] independently of embedded build TSVs (Miri).
#[derive(Copy, Clone, Debug)]
pub struct CmdScaleOffsets {
    pub cb_base: isize,
    pub cb_end: isize,
    pub buf_mem: isize,
    pub buf_alloc: isize,
    pub cmd_type: isize,
    pub cmd_next: isize,
    pub rect_filled_color: isize,
    pub rect_multi_left: isize,
    pub text_bg: isize,
    pub image_color: isize,
}

/// Testable command-buffer alpha scaler that re-reads buffer memory pointer per command using explicit offsets.
///
/// # Safety
/// All pointers and offsets must refer to valid initialized synthetic Nuklear buffers.
pub unsafe fn scale_cmd_buf_with_offsets(
    output: isize,
    from: u64,
    alpha: f32,
    offs: &CmdScaleOffsets,
) {
    let base = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(
            (output + offs.cb_base) as usize,
        ))
    };
    let end = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u64>(
            (output + offs.cb_end) as usize,
        ))
    };
    let mut off = from;
    while off < end {
        let mem = unsafe {
            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(
                (base + offs.buf_mem) as usize,
            ))
        };
        let cmd_ptr = mem + off as isize;
        let cmd_type = unsafe {
            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<i32>(
                (cmd_ptr + offs.cmd_type) as usize,
            ))
        };
        let count = nk_cmd_color_count(cmd_type);
        if count < 0 {
            return;
        }
        let color_off = match cmd_type {
            5 => offs.rect_filled_color,
            6 => offs.rect_multi_left,
            16 => offs.text_bg,
            17 => offs.image_color,
            _ => -1,
        };
        if color_off >= 0 {
            let color_base =
                core::ptr::with_exposed_provenance_mut::<NkColor>((cmd_ptr + color_off) as usize);
            for k in 0..count as usize {
                let c_ptr = unsafe { color_base.add(k) };
                let mut c = unsafe { core::ptr::read_unaligned(c_ptr) };
                c.a = scale_alpha_u8(c.a, alpha);
                unsafe { core::ptr::write_unaligned(c_ptr, c) };
            }
        }
        let next = unsafe {
            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u64>(
                (cmd_ptr + offs.cmd_next) as usize,
            ))
        };
        if next <= off {
            return;
        }
        off = next;
    }
}
